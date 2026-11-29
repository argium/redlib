//! A strict stand-in for Reddit's OAuth and API hosts for offline integration tests.
//!
//! It listens on loopback and answers only the requests a test declares. Replies are consumed in the
//! order they are declared, and each can say what the request must look like (method, path, `Host`,
//! the bearer token or Basic credentials, the body). Anything else is recorded as unexpected.
//! [`FakeReddit::finish`] fails the test if a request was unexpected or a declared reply was never
//! used, so a test cannot pass by accident through a request it did not mean to make. It never
//! forwards a request anywhere.
//!
//! The replies come from recordings of real Reddit traffic with identifying strings replaced; see
//! `tests/fixtures/reddit/README.md` for each source and what it does and does not show. A reply that
//! is an injected fault rather than a recording says so where it is declared.

use hyper::service::{make_service_fn, service_fn};
use hyper::{Body, Method, Request, Response, Server};
use std::convert::Infallible;
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

/// What the fake sends for one request, and what that request must look like.
pub struct Reply {
	method: Method,
	path_and_query: &'static str,
	/// The `Host` header the request must carry. Requests to the auth host cannot be checked this way
	/// over loopback, because Redlib addresses the fake by IP there.
	host: Option<&'static str>,
	/// The exact bearer token the request must present, when it is checked.
	bearer: Option<&'static str>,
	/// Whether the request must carry `Authorization: Basic ...`.
	basic_auth: bool,
	/// A prefix the request body must start with.
	body_prefix: Option<&'static str>,
	status: u16,
	headers: Vec<(&'static str, &'static str)>,
	body: &'static str,
}

impl Reply {
	/// A `200` JSON reply to a `GET` on Reddit's API host (`oauth.reddit.com`) with a bearer token.
	/// The headers are those recorded with a real 200 (PRAW cassette
	/// `TestSubreddits.test_premium__with_premium`, 2020-06-27). Remaining quota is above Redlib's
	/// refresh threshold, so such a reply never starts a token refresh.
	pub fn json(path_and_query: &'static str, body: &'static str) -> Self {
		Self {
			method: Method::GET,
			path_and_query,
			host: Some("oauth.reddit.com"),
			bearer: None,
			basic_auth: false,
			body_prefix: None,
			status: 200,
			headers: vec![
				("content-type", "application/json; charset=UTF-8"),
				("server", "snooserv"),
				("x-ratelimit-remaining", "423.0"),
				("x-ratelimit-reset", "411"),
				("x-ratelimit-used", "177"),
			],
			body,
		}
	}

	/// A reply to a `POST` on the auth host, which must carry Basic credentials.
	pub fn auth_post(path_and_query: &'static str, status: u16, body: &'static str) -> Self {
		Self {
			method: Method::POST,
			path_and_query,
			host: None,
			bearer: None,
			basic_auth: true,
			body_prefix: None,
			status,
			headers: Vec::new(),
			body,
		}
	}

	/// Requires the request to present exactly this bearer token.
	pub fn expecting_bearer(mut self, token: &'static str) -> Self {
		self.bearer = Some(token);
		self
	}

	/// Requires the request body to start with `prefix`.
	pub fn expecting_body_starting_with(mut self, prefix: &'static str) -> Self {
		self.body_prefix = Some(prefix);
		self
	}

	/// Replaces the status code.
	pub fn with_status(mut self, status: u16) -> Self {
		self.status = status;
		self
	}

	/// Replaces all response headers.
	pub fn with_headers(mut self, headers: &[(&'static str, &'static str)]) -> Self {
		self.headers = headers.to_vec();
		self
	}
}

struct Entry {
	reply: Reply,
	used: bool,
}

#[derive(Default)]
struct State {
	entries: Vec<Entry>,
	unexpected: Vec<String>,
}

pub struct FakeReddit {
	pub address: SocketAddr,
	state: Arc<Mutex<State>>,
	served: Arc<Notify>,
	server: tokio::task::JoinHandle<()>,
}

impl FakeReddit {
	/// Starts the fake on a free loopback port. Must be called inside a Tokio runtime.
	pub fn start(replies: Vec<Reply>) -> Self {
		let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port is available");
		let address = listener.local_addr().unwrap();
		listener.set_nonblocking(true).unwrap();

		let state = Arc::new(Mutex::new(State {
			entries: replies.into_iter().map(|reply| Entry { reply, used: false }).collect(),
			unexpected: Vec::new(),
		}));
		let served = Arc::new(Notify::new());
		let (handler_state, handler_served) = (Arc::clone(&state), Arc::clone(&served));
		let make_service = make_service_fn(move |_| {
			let (state, served) = (Arc::clone(&handler_state), Arc::clone(&handler_served));
			async move { Ok::<_, Infallible>(service_fn(move |request| answer(request, Arc::clone(&state), Arc::clone(&served)))) }
		});
		let server = tokio::spawn(async move {
			let _ = Server::from_tcp(listener).unwrap().serve(make_service).await;
		});

		Self { address, state, served, server }
	}

	/// The base URL to send requests to.
	pub fn base_url(&self) -> String {
		format!("http://{}", self.address)
	}

	/// How many replies for `method` and `path_and_query` have been used.
	pub fn times_used(&self, method: &Method, path_and_query: &str) -> usize {
		let state = self.state.lock().unwrap();
		state
			.entries
			.iter()
			.filter(|entry| entry.used && entry.reply.method == *method && entry.reply.path_and_query == path_and_query)
			.count()
	}

	/// Whether the fake answered a request for `path_and_query`.
	pub fn was_requested(&self, path_and_query: &str) -> bool {
		let state = self.state.lock().unwrap();
		state.entries.iter().any(|entry| entry.used && entry.reply.path_and_query == path_and_query)
	}

	/// Waits until `count` replies for `method` and `path_and_query` have been used. Fails the test
	/// after `limit` so a missing request cannot hang it.
	pub async fn wait_until_used(&self, method: &Method, path_and_query: &str, count: usize, limit: Duration) {
		let waiting = async {
			loop {
				let notified = self.served.notified();
				if self.times_used(method, path_and_query) >= count {
					return;
				}
				notified.await;
			}
		};
		if tokio::time::timeout(limit, waiting).await.is_err() {
			panic!("expected {count} {method} {path_and_query} requests, saw {}", self.times_used(method, path_and_query));
		}
	}

	/// Fails unless every request was declared and every declared reply was used.
	pub fn finish(self) {
		let state = self.state.lock().unwrap();
		let unused: Vec<_> = state
			.entries
			.iter()
			.filter(|entry| !entry.used)
			.map(|entry| format!("{} {}", entry.reply.method, entry.reply.path_and_query))
			.collect();
		assert!(state.unexpected.is_empty(), "the fake Reddit saw unexpected requests: {:?}", state.unexpected);
		assert!(unused.is_empty(), "declared replies were never requested: {unused:?}");
		self.server.abort();
	}
}

async fn answer(request: Request<Body>, state: Arc<Mutex<State>>, served: Arc<Notify>) -> Result<Response<Body>, Infallible> {
	let (parts, body) = request.into_parts();
	let body = hyper::body::to_bytes(body).await.unwrap_or_default();
	let body = String::from_utf8_lossy(&body).into_owned();
	let path_and_query = parts.uri.path_and_query().map_or("", |value| value.as_str()).to_string();
	let header = |name: &str| parts.headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or_default().to_string();

	let mut state = state.lock().unwrap();
	// The next unused reply declared for this method and path.
	let next = state
		.entries
		.iter()
		.position(|entry| !entry.used && entry.reply.method == parts.method && entry.reply.path_and_query == path_and_query);
	let outcome = match next {
		None => Err("no reply declared (or all of them already used)".to_string()),
		Some(index) => {
			let reply = &state.entries[index].reply;
			let mut problems = Vec::new();
			if let Some(host) = reply.host {
				if header("host") != host {
					problems.push(format!("Host was {:?}, expected {host:?}", header("host")));
				}
			}
			if let Some(token) = reply.bearer {
				if header("authorization") != format!("Bearer {token}") {
					problems.push("the bearer token was not the expected one".to_string());
				}
			} else if reply.host.is_some() && !header("authorization").starts_with("Bearer ") {
				problems.push("no bearer token".to_string());
			}
			if reply.basic_auth && !header("authorization").starts_with("Basic ") {
				problems.push("no Basic credentials".to_string());
			}
			if let Some(prefix) = reply.body_prefix {
				if !body.starts_with(prefix) {
					problems.push(format!("the body did not start with {prefix:?}: {body:?}"));
				}
			}
			if problems.is_empty() {
				Ok(index)
			} else {
				Err(problems.join("; "))
			}
		}
	};

	let response = match outcome {
		Ok(index) => {
			state.entries[index].used = true;
			let reply = &state.entries[index].reply;
			let mut builder = Response::builder().status(reply.status);
			for (name, value) in &reply.headers {
				builder = builder.header(*name, *value);
			}
			builder.body(Body::from(reply.body)).unwrap()
		}
		Err(problem) => {
			state.unexpected.push(format!("{} {path_and_query}: {problem}", parts.method));
			Response::builder().status(500).body(Body::from("unexpected request")).unwrap()
		}
	};
	drop(state);
	served.notify_waiters();
	Ok(response)
}
