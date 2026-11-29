//! A strict stand-in for Reddit's OAuth API for offline integration tests.
//!
//! It listens on loopback, answers only the requests a test declares, and records anything else
//! (a wrong path, method, host or missing bearer token) as unexpected. [`FakeReddit::finish`] fails
//! the test if a request was unexpected or a declared reply was never used, so a test cannot pass
//! by accident through a request it did not mean to make. It never forwards a request anywhere.
//!
//! The replies come from recordings of real Reddit API traffic with identifying strings replaced; see
//! `tests/fixtures/reddit/README.md` for each source and what it does and does not show.

use hyper::service::{make_service_fn, service_fn};
use hyper::{Body, Method, Request, Response, Server};
use std::collections::HashSet;
use std::convert::Infallible;
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};

/// One canned reply for a `GET` to an exact path and query.
pub struct Reply {
	pub path_and_query: &'static str,
	pub status: u16,
	pub body: &'static str,
}

impl Reply {
	/// A `200` JSON reply.
	pub fn json(path_and_query: &'static str, body: &'static str) -> Self {
		Self {
			path_and_query,
			status: 200,
			body,
		}
	}
}

#[derive(Default)]
struct Record {
	used: HashSet<&'static str>,
	unexpected: Vec<String>,
}

pub struct FakeReddit {
	pub address: SocketAddr,
	replies: Vec<Reply>,
	record: Arc<Mutex<Record>>,
	server: tokio::task::JoinHandle<()>,
}

impl FakeReddit {
	/// Starts the fake on a free loopback port. Must be called inside a Tokio runtime.
	pub fn start(replies: Vec<Reply>) -> Self {
		let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port is available");
		let address = listener.local_addr().unwrap();
		listener.set_nonblocking(true).unwrap();

		let record = Arc::new(Mutex::new(Record::default()));
		let table: Arc<Vec<(&'static str, u16, &'static str)>> = Arc::new(replies.iter().map(|reply| (reply.path_and_query, reply.status, reply.body)).collect());
		let served = Arc::clone(&record);
		let make_service = make_service_fn(move |_| {
			let table = Arc::clone(&table);
			let record = Arc::clone(&served);
			async move { Ok::<_, Infallible>(service_fn(move |request| answer(request, Arc::clone(&table), Arc::clone(&record)))) }
		});
		let server = tokio::spawn(async move {
			let _ = Server::from_tcp(listener).unwrap().serve(make_service).await;
		});

		Self { address, replies, record, server }
	}

	/// The base URL to send Reddit API requests to.
	pub fn base_url(&self) -> String {
		format!("http://{}", self.address)
	}

	/// Whether the fake answered the request for `path_and_query`.
	pub fn was_requested(&self, path_and_query: &str) -> bool {
		self.record.lock().unwrap().used.contains(path_and_query)
	}

	/// Fails unless every request was declared and every declared reply was used.
	pub fn finish(self) {
		let record = self.record.lock().unwrap();
		let unused: Vec<_> = self.replies.iter().map(|reply| reply.path_and_query).filter(|path| !record.used.contains(path)).collect();
		assert!(record.unexpected.is_empty(), "the fake Reddit saw unexpected requests: {:?}", record.unexpected);
		assert!(unused.is_empty(), "declared replies were never requested: {unused:?}");
		self.server.abort();
	}
}

async fn answer(request: Request<Body>, table: Arc<Vec<(&'static str, u16, &'static str)>>, record: Arc<Mutex<Record>>) -> Result<Response<Body>, Infallible> {
	let path_and_query = request.uri().path_and_query().map_or("", |value| value.as_str()).to_string();
	let host = request.headers().get("host").and_then(|value| value.to_str().ok()).unwrap_or_default();
	let authorised = request
		.headers()
		.get("authorization")
		.and_then(|value| value.to_str().ok())
		.is_some_and(|value| value.starts_with("Bearer "));

	let note = |problem: &str| record.lock().unwrap().unexpected.push(format!("{} {path_and_query}: {problem}", request.method()));
	let declared = table.iter().find(|(path, _, _)| *path == path_and_query);

	// Reddit's API host is oauth.reddit.com and it requires a bearer token (OAuth2).
	let reply = match declared {
		Some((path, status, body)) if request.method() == Method::GET && authorised && host == "oauth.reddit.com" => {
			record.lock().unwrap().used.insert(path);
			(*status, *body)
		}
		Some(_) => {
			note("declared path, but the method, bearer token or Host header was wrong");
			(500, "unexpected request")
		}
		None => {
			note("no reply declared");
			(500, "unexpected request")
		}
	};
	Ok(
		Response::builder()
			.status(reply.0)
			.header("content-type", "application/json; charset=UTF-8")
			// Headers and values as recorded for a 200 from oauth.reddit.com (PRAW cassette
			// TestSubreddits.test_premium__with_premium, 2020-06-27). Remaining quota is above Redlib's
			// refresh threshold, so a reply never starts a token refresh.
			.header("server", "snooserv")
			.header("x-ratelimit-remaining", "423.0")
			.header("x-ratelimit-reset", "411")
			.header("x-ratelimit-used", "177")
			.body(Body::from(reply.1))
			.unwrap(),
	)
}
