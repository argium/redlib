use crate::dbg_msg;
use crate::oauth::{force_refresh_token, token_daemon, Oauth, OauthBackendImpl};
use crate::server::RequestExt;
use crate::single_flight::SingleFlight;
use crate::utils::{format_url, Post};
use arc_swap::ArcSwap;
use cached::proc_macro::cached;
use cached::{Cached, TimedSizedCache};
use futures_lite::future::block_on;
use futures_lite::{future::Boxed, FutureExt};
use hyper::{body::Buf, header, Body, Request as HyperRequest, Response as HyperResponse};
use log::{error, info, trace, warn};
use percent_encoding::{percent_encode, CONTROLS};
use serde_json::Value;
use std::borrow::Cow;
use std::result::Result;
use std::sync::atomic::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64};
use std::sync::LazyLock;
use std::time::Duration;
use wreq::dns::{Addrs, Name, Resolve, Resolving};
use wreq::redirect::Policy;
use wreq::{header as wreq_header, Client as WreqClient, Method, Response as WreqResponse};
use wreq_util::{Emulation, Platform, Profile};

const REDDIT_URL_BASE: &str = "https://oauth.reddit.com";
const REDDIT_URL_BASE_HOST: &str = "oauth.reddit.com";

const REDDIT_SHORT_URL_BASE: &str = "https://redd.it";
const REDDIT_SHORT_URL_BASE_HOST: &str = "redd.it";

const ALTERNATIVE_REDDIT_URL_BASE: &str = "https://www.reddit.com";
const ALTERNATIVE_REDDIT_URL_BASE_HOST: &str = "www.reddit.com";
const ALTERNATIVE_REDDIT_DNS_HOST: &str = "dualstack.reddit.map.fastly.net";

pub static CLIENT: LazyLock<WreqClient> = LazyLock::new(build_client);

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
// Applies to Reddit API and GitHub calls. wreq restarts it after each chunk
// but checks it before reading the next one, so it also fires when the
// consumer stops reading. Media proxying overrides it with MEDIA_READ_TIMEOUT.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
// Long enough that a visitor can pause a proxied video without the upstream
// stream being cut off, while a dead upstream is still eventually released.
const MEDIA_READ_TIMEOUT: Duration = Duration::from_secs(60 * 60);

pub static OAUTH_CLIENT: LazyLock<ArcSwap<Oauth>> = LazyLock::new(initial_oauth_client);

/// Authenticates with Reddit and starts the token refresh daemon.
fn initial_oauth_client() -> ArcSwap<Oauth> {
	// An offline test that points the client at a fake Reddit must not authenticate with the real one.
	#[cfg(test)]
	if FAKE_UPSTREAM.get().is_some() {
		return ArcSwap::new(Oauth::offline_for_tests().into());
	}

	let client = block_on(Oauth::new());
	client.record_token_expiry();
	tokio::spawn(token_daemon());
	ArcSwap::new(client.into())
}

pub static OAUTH_RATELIMIT_REMAINING: AtomicU16 = AtomicU16::new(99);

pub static OAUTH_IS_ROLLING_OVER: AtomicBool = AtomicBool::new(false);

/// Unix time (seconds) when the installed OAuth token stops working; `0` until one is installed.
/// `/healthz` reads this instead of touching `OAUTH_CLIENT`, which is private to the OAuth module.
pub static OAUTH_TOKEN_EXPIRES_AT: AtomicU64 = AtomicU64::new(0);

const URL_PAIRS: [(&str, &str); 2] = [
	(ALTERNATIVE_REDDIT_URL_BASE, ALTERNATIVE_REDDIT_URL_BASE_HOST),
	(REDDIT_SHORT_URL_BASE, REDDIT_SHORT_URL_BASE_HOST),
];

#[derive(Debug)]
struct RedditDnsResolver;

// Keep the original request host for TLS/SNI and HTTP while resolving its
// addresses through Fastly's dual-stack alias.
fn reddit_dns_name(name: &str) -> &str {
	if name.eq_ignore_ascii_case(ALTERNATIVE_REDDIT_URL_BASE_HOST) {
		ALTERNATIVE_REDDIT_DNS_HOST
	} else {
		name
	}
}

impl Resolve for RedditDnsResolver {
	fn resolve(&self, name: Name) -> Resolving {
		let dns_name = reddit_dns_name(name.as_str()).to_owned();

		Box::pin(async move {
			tokio::net::lookup_host((dns_name, 0))
				.await
				.map(|addresses| Box::new(addresses) as Addrs)
				.map_err(Into::into)
		})
	}
}

pub fn build_client() -> WreqClient {
	build_client_with_timeouts(CONNECT_TIMEOUT, READ_TIMEOUT, true)
}

fn build_client_with_timeouts(connect_timeout: Duration, read_timeout: Duration, use_env_proxy: bool) -> WreqClient {
	// Keeping this list short to aid in privacy.
	// The more emulations, the more unique a fingerprint each instance has.
	// But some emulations should increase evasiveness.
	let emulation = [Profile::Chrome145, Profile::Firefox147];
	let emulation_platform = [Platform::Android, Platform::Windows];

	let rand = fastrand::usize(..);
	let emulation = Emulation::builder()
		.profile(emulation[rand % emulation.len()])
		.platform(emulation_platform[rand % emulation_platform.len()])
		.build();

	info!("Building Wreq client with random emulation");
	let mut builder = WreqClient::builder()
		.emulation(emulation)
		.redirect(Policy::none())
		.dns_resolver(RedditDnsResolver)
		.connect_timeout(connect_timeout)
		.read_timeout(read_timeout);
	if !use_env_proxy {
		builder = builder.no_proxy();
	}
	builder.build().expect("Should always be able to build a client")
}

/// Gets the canonical path for a resource on Reddit. This is accomplished by
/// making a `HEAD` request to Reddit at the path given in `path`.
///
/// This function returns `Ok(Some(path))`, where `path`'s value is identical
/// to that of the value of the argument `path`, if Reddit responds to our
/// `HEAD` request with a 2xx-family HTTP code. It will also return an
/// `Ok(Some(String))` if Reddit responds to our `HEAD` request with a
/// `Location` header in the response, and the HTTP code is in the 3xx-family;
/// the `String` will contain the path as reported in `Location`. The return
/// value is `Ok(None)` if Reddit responded with a 3xx, but did not provide a
/// `Location` header. An `Err(String)` is returned if Reddit responds with a
/// 429, or if we were unable to decode the value in the `Location` header.
#[cached(size = 1024, time = 600, result = true)]
#[async_recursion::async_recursion]
pub async fn canonical_path(path: String, tries: i8) -> Result<Option<String>, String> {
	if tries == 0 {
		return Ok(None);
	}

	// for each URL pair, try the HEAD request
	let res = {
		// for url base and host in URL_PAIRS, try reddit_short_head(path.clone(), true, url_base, url_base_host) and if it succeeds, set res. else, res = None
		let mut res = None;
		for (url_base, url_base_host) in URL_PAIRS {
			res = reddit_short_head(path.clone(), true, url_base, url_base_host).await.ok();
			if let Some(res) = &res {
				if !res.status().is_client_error() {
					break;
				}
			}
		}
		res
	};

	let res = res.ok_or_else(|| "Unable to make HEAD request to Reddit.".to_string())?;
	let status = res.status().as_u16();
	let policy_error = res.headers().get(wreq_header::RETRY_AFTER).is_some();

	match status {
		// If Reddit responds with a 2xx, then the path is already canonical.
		200..=299 => Ok(Some(path)),

		// If Reddit responds with a 301, then the path is redirected.
		301 => match res.headers().get(wreq_header::LOCATION) {
			Some(val) => {
				let Ok(original) = val.to_str() else {
					return Err("Unable to decode Location header.".to_string());
				};

				// We need to strip the .json suffix from the original path.
				// In addition, we want to remove share parameters.
				// Cut it off here instead of letting it propagate all the way
				// to main.rs
				let stripped_uri = original.strip_suffix(".json").unwrap_or(original).split('?').next().unwrap_or_default();

				// The reason why we now have to format_url, is because the new OAuth
				// endpoints seem to return full paths, instead of relative paths.
				// So we need to strip the .json suffix from the original path, and
				// also remove all Reddit domain parts with format_url.
				// Otherwise, it will literally redirect to Reddit.com.
				let uri = comments_logical_path(&format_url(stripped_uri));

				// Decrement tries and try again
				canonical_path(uri, tries - 1).await
			}
			None => Ok(None),
		},

		// If Reddit responds with anything other than 3xx (except for the 2xx and 301
		// as above), return a None.
		300..=399 => Ok(None),

		// Rate limiting
		429 => Err("Too many requests.".to_string()),

		// Special condition rate limiting - https://github.com/redlib-org/redlib/issues/229
		403 if policy_error => Err("Too many requests.".to_string()),

		_ => Ok(
			res
				.headers()
				.get(wreq_header::LOCATION)
				.map(|val| percent_encode(val.as_bytes(), CONTROLS).to_string().trim_start_matches(REDDIT_URL_BASE).to_string()),
		),
	}
}

/// Starts a GET for proxied media (/img, /vid, /hls), whose body is streamed
/// to the visitor at the visitor's pace.
fn media_get(client: &WreqClient, uri: wreq::Uri) -> wreq::RequestBuilder {
	client.get(uri).read_timeout(MEDIA_READ_TIMEOUT)
}

/// Sends a media request, giving up if the upstream has not sent response
/// headers within `header_timeout`. The long media read timeout set by
/// [`media_get`] would otherwise also apply to that wait.
async fn send_media(builder: wreq::RequestBuilder, header_timeout: Duration) -> Result<WreqResponse, String> {
	tokio::time::timeout(header_timeout, builder.send())
		.await
		.map_err(|_| format!("Upstream media server sent no response headers within {header_timeout:?}"))?
		.map_err(|e| e.to_string())
}

pub async fn proxy(req: HyperRequest<Body>, format: &str) -> Result<HyperResponse<Body>, String> {
	let mut url = format!("{format}?{}", req.uri().query().unwrap_or_default());

	// For each parameter in request
	for (name, value) in &req.params() {
		// Fill the parameter value in the url
		url = url.replace(&format!("{{{name}}}"), value);
	}

	// First parameter is target URL (mandatory).
	let wreq_uri = wreq::Uri::try_from(url).map_err(|_| "Couldn't parse URL".to_string())?;

	let mut builder = media_get(&CLIENT, wreq_uri);

	// Copy useful headers from original request
	for &key in &["Range", "If-Modified-Since", "Cache-Control"] {
		if let Some(value) = req.headers().get(key) {
			builder = builder.header(key, value.as_bytes());
		}
	}

	// Add User-Agent header of the currently spoofed device
	{
		let client = OAUTH_CLIENT.load_full();
		builder = builder.header("User-Agent", client.user_agent());
	}

	// This is needed or Reddit will redirect us to a /media landing page that just renders the image.
	builder = builder.header(wreq_header::ACCEPT, "*/*");

	send_media(builder, READ_TIMEOUT).await.map(|mut res| {
		let headers = res.headers_mut();

		let mut rm = |key: &str| headers.remove(key);

		rm("access-control-expose-headers");
		rm("server");
		rm("vary");
		rm("etag");
		rm("x-cdn");
		rm("x-cdn-client-region");
		rm("x-cdn-name");
		rm("x-cdn-server-region");
		rm("x-reddit-cdn");
		rm("x-reddit-video-features");
		rm("Nel");
		rm("Report-To");

		res.into_hyper_response()
	})
}

/// Where Reddit API requests go. Tests can point this at a loopback fake with
/// [`use_fake_upstream`]; production always uses Reddit.
#[cfg(not(test))]
fn upstream_base() -> &'static str {
	REDDIT_URL_BASE
}

#[cfg(test)]
static FAKE_UPSTREAM: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

#[cfg(test)]
fn upstream_base() -> &'static str {
	FAKE_UPSTREAM.get().copied().unwrap_or(REDDIT_URL_BASE)
}

/// The fake Reddit this process's requests go to, if a test set one.
#[cfg(test)]
pub(crate) fn fake_upstream() -> Option<&'static str> {
	FAKE_UPSTREAM.get().copied()
}

/// Sends this process's Reddit API requests to `base` (for example `http://127.0.0.1:4000`).
/// It can be set once per process; offline tests that use it run in their own process.
#[cfg(test)]
pub(crate) fn use_fake_upstream(base: &str) {
	FAKE_UPSTREAM
		.set(Box::leak(base.to_string().into_boxed_str()))
		.expect("the fake upstream is set once per process");
}

/// Makes a GET request to Reddit at `path`. By default, this will honor HTTP
/// 3xx codes Reddit returns and will automatically redirect.
fn reddit_get(path: String, quarantine: bool) -> Boxed<Result<WreqResponse, String>> {
	request(&Method::GET, path, true, quarantine, upstream_base(), REDDIT_URL_BASE_HOST)
}

/// Makes a HEAD request to Reddit at `path, using the short URL base. This will not follow redirects.
fn reddit_short_head(path: String, quarantine: bool, base_path: &'static str, host: &'static str) -> Boxed<Result<WreqResponse, String>> {
	request(&Method::HEAD, path, false, quarantine, base_path, host)
}

// /// Makes a HEAD request to Reddit at `path`. This will not follow redirects.
// fn reddit_head(path: String, quarantine: bool) -> Boxed<Result<Response<Body>, String>> {
// 	request(&Method::HEAD, path, false, quarantine, false)
// }
// Unused - reddit_head is only ever called in the context of a short URL

/// Makes a request to Reddit. If `redirect` is `true`, `request_with_redirect`
/// will recurse on the URL that Reddit provides in the Location HTTP header
/// in its response.
fn request(method: &'static Method, path: String, redirect: bool, quarantine: bool, base_path: &'static str, host: &'static str) -> Boxed<Result<WreqResponse, String>> {
	// Keep the logical path unchanged for caches and diagnostics. Reddit blocks
	// literal anonymous comments routes, so only rewrite the outgoing URL.
	let transport_path = comments_transport_path(&path);
	let url = format!("{base_path}{transport_path}");

	let mut headers: Vec<(String, String)> = vec![
		("Host".into(), host.into()),
		(
			"Cookie".into(),
			if quarantine {
				"_options=%7B%22pref_quarantine_optin%22%3A%20true%2C%20%22pref_gated_sr_optin%22%3A%20true%7D".into()
			} else {
				"".into()
			},
		),
	];

	{
		let client = OAUTH_CLIENT.load_full();
		for (key, value) in client.headers_map.clone() {
			headers.push((key, value));
		}
	}

	// shuffle headers: https://github.com/redlib-org/redlib/issues/324
	fastrand::shuffle(&mut headers);

	let mut builder = CLIENT.request(method.clone(), &url);

	for (key, value) in headers {
		builder = builder.header(key, value);
	}

	async move {
		match builder.send().await {
			Ok(response) => {
				// Reddit may respond with a 3xx. Decide whether or not to
				// redirect based on caller params.
				if response.status().is_redirection() {
					if !redirect {
						return Ok(response);
					};
					let location_header = response.headers().get(wreq::header::LOCATION);
					if location_header.and_then(|h| h.to_str().ok()) == Some(ALTERNATIVE_REDDIT_URL_BASE) {
						return Err("Reddit response was invalid".to_string());
					}
					return request(
						method,
						location_header
							.map(|val| {
								// We need to make adjustments to the URI
								// we get back from Reddit. Namely, we
								// must:
								//
								//     1. Remove the authority (e.g.
								//     https://www.reddit.com) that may be
								//     present, so that we recurse on the
								//     path (and query parameters) as
								//     required.
								//
								//     2. Percent-encode the path.
								let new_path = percent_encode(val.as_bytes(), CONTROLS)
									.to_string()
									.trim_start_matches(REDDIT_URL_BASE)
									.trim_start_matches(ALTERNATIVE_REDDIT_URL_BASE)
									.to_string();
								format!("{new_path}{}raw_json=1", if new_path.contains('?') { "&" } else { "?" })
							})
							.unwrap_or_default()
							.to_string(),
						true,
						quarantine,
						base_path,
						host,
					)
					.await;
				};

				Ok(response)
			}
			Err(e) => {
				dbg_msg!("{method} {REDDIT_URL_BASE}{path}: {}", e);

				Err(e.to_string())
			}
		}
	}
	.boxed()
}

/// Encode one separator in comments API routes to avoid Reddit's anonymous
/// request block while leaving every other path and the query string intact.
fn comments_transport_path(path: &str) -> Cow<'_, str> {
	let base = path.split('?').next().unwrap_or(path);
	let (separator, tail) = if let Some(tail) = base.strip_prefix("/comments/") {
		("/comments".len(), tail)
	} else if let Some(scoped) = base.strip_prefix("/r/") {
		let Some((subreddit, rest)) = scoped.split_once('/') else {
			return Cow::Borrowed(path);
		};
		let Some(tail) = rest.strip_prefix("comments/") else {
			return Cow::Borrowed(path);
		};
		if subreddit.is_empty() {
			return Cow::Borrowed(path);
		}
		("/r/".len() + subreddit.len(), tail)
	} else {
		return Cow::Borrowed(path);
	};

	let tail = tail.strip_suffix(".json").unwrap_or(tail).trim_end_matches('/');
	let mut segments = tail.split('/');
	let Some(post_id) = segments.next() else {
		return Cow::Borrowed(path);
	};
	let _slug = segments.next();
	let comment_id = segments.next();

	if post_id.is_empty() || comment_id.is_some_and(str::is_empty) || segments.next().is_some() {
		return Cow::Borrowed(path);
	}

	Cow::Owned(format!("{}%2F{}", &path[..separator], &path[separator + 1..]))
}

/// Remove the comments-route separator encoding if Reddit reflects our
/// transport-only rewrite in a redirect.
fn comments_logical_path(path: &str) -> String {
	let path = path.replace("/comments%2F", "/comments/").replace("/comments%2f", "/comments/");

	let Some(scoped) = path.strip_prefix("/r/") else {
		return path;
	};
	let Some((subreddit, tail)) = scoped.split_once("%2Fcomments/").or_else(|| scoped.split_once("%2fcomments/")) else {
		return path;
	};
	if subreddit.is_empty() || subreddit.contains('/') {
		return path;
	}
	format!("/r/{subreddit}/comments/{tail}")
}

/// Explains a Reddit response whose body is empty or not JSON. Returns the
/// message to show and whether the OAuth token should be rolled over, which
/// only helps when the token itself is rate limited. `None` means the failure
/// is a plain parse error.
fn upstream_failure(status: u16, body_is_empty: bool, ratelimit_remaining: Option<f32>, reset: Option<&str>) -> Option<(String, bool)> {
	let rate_limited = status == 429 || ratelimit_remaining.is_some_and(|remaining| remaining <= 0.0);
	if rate_limited {
		let reset = reset.map(|reset| format!(" Rate limit will reset in: {reset}")).unwrap_or_default();
		return Some((format!("Reddit rate limit exceeded. Try refreshing in a few seconds.{reset}"), true));
	}
	match status {
		403 => Some((
			"Reddit blocked this request (HTTP 403). This instance may be rate limited or blocked by Reddit.".to_string(),
			false,
		)),
		500..=599 => Some(("Reddit is having issues, check if there's an outage".to_string(), false)),
		_ if body_is_empty => Some((format!("Reddit returned an empty response (HTTP {status})"), false)),
		_ => None,
	}
}

/// Reads Reddit's rate-limit headers independently: a zero remaining header
/// must still be honoured even if reset or used is absent.
fn parse_ratelimit_headers(headers: &wreq_header::HeaderMap) -> (Option<f32>, Option<String>, Option<String>) {
	let header = |name| headers.get(name).and_then(|val| val.to_str().ok()).map(str::to_owned);
	let remaining = header("x-ratelimit-remaining").and_then(|val| val.parse::<f32>().ok());
	let reset = header("x-ratelimit-reset");
	let used = header("x-ratelimit-used");
	(remaining, reset, used)
}

/// Classifies a parsed Reddit JSON body alongside its HTTP status. Returns the
/// response value or `(error_message, should_refresh_token)`.
fn classify_json_body(status: u16, json: Value, ratelimit_remaining: Option<f32>, reset: Option<&str>, path: &str) -> Result<Value, (String, bool)> {
	if let Some(data) = json.get("data") {
		if data.get("is_suspended").and_then(Value::as_bool) == Some(true) {
			return Err(("suspended".into(), false));
		}
	}

	if json["error"].is_i64() {
		if json["message"] == "Unauthorized" {
			return Err(("OAuth token has expired. Please refresh the page!".to_string(), true));
		}
		if let Some(reason @ ("quarantined" | "gated" | "private" | "banned")) = json["reason"].as_str() {
			return Err((reason.to_string(), false));
		}
	}

	// Rate-limited and generic 403/5xx responses can still carry a JSON body (e.g.
	// `{"message": "Too Many Requests", "error": 429}`). Check status after the
	// specific 401/quarantined/gated/private/banned reasons above so those keep
	// their tailored error pages.
	if status == 429 || status == 403 || (500..=599).contains(&status) {
		if let Some(failure) = upstream_failure(status, false, ratelimit_remaining, reset) {
			return Err(failure);
		}
	}

	if json["error"].is_i64() {
		return Err((format!("Reddit error {} \"{}\": {} | {path}", json["error"], json["reason"], json["message"]), false));
	}

	Ok(json)
}

/// How long one fetch from Reddit may take in total. The client's read timeout restarts after
/// every chunk, so on its own a slow trickle of bytes could hold the fetch (and everyone
/// waiting on it) open indefinitely.
const JSON_DEADLINE: Duration = Duration::from_secs(20);

/// Concurrent `json` calls for one path wait on a single fetch. Unlike `#[cached(sync_writes)]`
/// this keeps an entry only while the fetch runs, so a stream of distinct paths cannot grow it.
static JSON_FLIGHTS: LazyLock<SingleFlight<(String, bool), Result<Value, String>>> = LazyLock::new(SingleFlight::new);

/// Bounded 30-second cache of successful Reddit JSON responses. Written inside the elected
/// `SingleFlight` work so a caller arriving right as a flight finishes sees the cached entry
/// instead of starting a duplicate upstream fetch.
static JSON_CACHE: LazyLock<std::sync::Mutex<TimedSizedCache<(String, bool), Value>>> =
	LazyLock::new(|| std::sync::Mutex::new(TimedSizedCache::with_size_and_lifespan(100, Duration::from_secs(30))));

/// Fetches `key` through `cache` and `flights`, caching `Ok` values before the flight entry
/// is removed so no window exists for a duplicate upstream fetch.
async fn cached_single_flight<K, V, E, Fut>(
	cache: &std::sync::Mutex<TimedSizedCache<K, V>>,
	flights: &SingleFlight<K, Result<V, E>>,
	key: K,
	fetch: impl FnOnce() -> Fut,
) -> Result<V, E>
where
	K: std::hash::Hash + Eq + Clone,
	V: Clone,
	E: Clone,
	Fut: std::future::Future<Output = Result<V, E>>,
{
	if let Some(value) = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).cache_get(&key).cloned() {
		return Ok(value);
	}
	flights
		.run(key.clone(), async move {
			// Recheck once elected in case a preceding leader populated the cache while we queued.
			if let Some(value) = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).cache_get(&key).cloned() {
				return Ok(value);
			}
			let result = fetch().await;
			if let Ok(value) = &result {
				cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).cache_set(key, value.clone());
			}
			result
		})
		.await
}

/// Fails `work` with an error once `limit` has passed.
async fn within<T>(limit: Duration, work: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
	tokio::time::timeout(limit, work)
		.await
		.unwrap_or_else(|_| Err(format!("Reddit did not answer within {} seconds. Try refreshing in a few seconds.", limit.as_secs())))
}

/// Make a request to a Reddit API and parse the JSON response. Concurrent calls for the same
/// path share one upstream request instead of each spending a rate-limit slot, and share its
/// error too; successful results are cached for 30 seconds.
pub async fn json(path: String, quarantine: bool) -> Result<Value, String> {
	let key = (path.clone(), quarantine);
	cached_single_flight(&JSON_CACHE, &JSON_FLIGHTS, key, || within(JSON_DEADLINE, fetch_json(path, quarantine))).await
}

async fn fetch_json(path: String, quarantine: bool) -> Result<Value, String> {
	// Closure to quickly build errors
	let err = |msg: &str, e: String, path: String| -> Result<Value, String> {
		// eprintln!("{} - {}: {}", url, msg, e);
		Err(format!("{msg}: {e} | {path}"))
	};

	// First, handle rolling over the OAUTH_CLIENT if need be.
	let current_rate_limit = OAUTH_RATELIMIT_REMAINING.load(Ordering::SeqCst);
	let is_rolling_over = OAUTH_IS_ROLLING_OVER.load(Ordering::SeqCst);
	if current_rate_limit < 10 && !is_rolling_over {
		warn!("Rate limit {current_rate_limit} is low. Spawning force_refresh_token()");
		tokio::spawn(force_refresh_token());
	}
	#[allow(deprecated)] // try_update is newer than the project's MSRV.
	let _ = OAUTH_RATELIMIT_REMAINING.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |remaining| remaining.checked_sub(1));

	// Fetch the url...
	match reddit_get(path.clone(), quarantine).await {
		Ok(response) => {
			let status = response.status();

			let (ratelimit_remaining, reset, used) = parse_ratelimit_headers(response.headers());
			if let Some(val) = ratelimit_remaining {
				trace!(
					"Ratelimit remaining: Header says {val}, we have {current_rate_limit}. Resets in {}. Rollover: {}. Ratelimit used: {}",
					reset.as_deref().unwrap_or("unknown"),
					if is_rolling_over { "yes" } else { "no" },
					used.as_deref().unwrap_or("unknown"),
				);
				OAUTH_RATELIMIT_REMAINING.store(val.round() as u16, Ordering::SeqCst);
			}

			// asynchronously aggregate the chunks of the body
			match hyper::body::aggregate(response.into_hyper_response()).await {
				Ok(body) => {
					let has_remaining = body.has_remaining();

					if !has_remaining {
						let (message, refresh) = upstream_failure(status.as_u16(), true, ratelimit_remaining, reset.as_deref()).expect("empty bodies are always failures");
						if refresh {
							tokio::spawn(force_refresh_token());
						}
						return Err(message);
					}

					// Parse the response from Reddit as JSON
					match serde_json::from_reader(body.reader()) {
						Ok(value) => match classify_json_body(status.as_u16(), value, ratelimit_remaining, reset.as_deref(), &path) {
							Ok(json) => Ok(json),
							Err((message, refresh)) => {
								if refresh {
									error!("Forcing a token refresh");
									// Spawned so a visitor disconnecting cannot cancel the refresh part-way.
									tokio::spawn(force_refresh_token());
								}
								Err(message)
							}
						},
						Err(e) => {
							error!("Got an invalid response from reddit {e}. Status code: {status}");
							match upstream_failure(status.as_u16(), false, ratelimit_remaining, reset.as_deref()) {
								Some((message, refresh)) => {
									if refresh {
										tokio::spawn(force_refresh_token());
									}
									Err(message)
								}
								None => err("Failed to parse page JSON data", e.to_string(), path),
							}
						}
					}
				}
				Err(e) => err("Failed receiving body from Reddit", e.to_string(), path),
			}
		}
		Err(e) => err("Couldn't send request to Reddit", e, path),
	}
}

async fn self_check(sub: &str) -> Result<(), String> {
	let query = format!("/r/{sub}/hot.json?&raw_json=1");

	match Post::fetch(&query, true).await {
		Ok(_) => Ok(()),
		Err(e) => Err(e),
	}
}

pub async fn rate_limit_check() -> Result<(), String> {
	// First, test the Oauth client: we can perform a rate limit check if the OAuth backend is MobileSpoof; if GenericWeb, we skip the check.
	if matches!(OAUTH_CLIENT.load().backend, OauthBackendImpl::GenericWeb(_)) {
		warn!("[⚠️] Cannot perform rate limit check, running as GenericWeb. Skipping check.");
		return Ok(());
	}

	// First, check a subreddit.
	self_check("reddit").await?;
	// This will reduce the rate limit to 99. Assert this check.
	if OAUTH_RATELIMIT_REMAINING.load(Ordering::SeqCst) != 99 {
		return Err(format!("Rate limit check 1 failed: expected 99, got {}", OAUTH_RATELIMIT_REMAINING.load(Ordering::SeqCst)));
	}
	// Now, we switch out the OAuth client.
	// This checks for the IP rate limit association.
	force_refresh_token().await;
	// Now, check a new sub to break cache.
	self_check("rust").await?;
	// Again, assert the rate limit check.
	if OAUTH_RATELIMIT_REMAINING.load(Ordering::SeqCst) != 99 {
		return Err(format!("Rate limit check 2 failed: expected 99, got {}", OAUTH_RATELIMIT_REMAINING.load(Ordering::SeqCst)));
	}

	Ok(())
}

trait IntoHyperResponse {
	fn into_hyper_response(self) -> HyperResponse<Body>;
}

impl IntoHyperResponse for WreqResponse {
	fn into_hyper_response(self) -> HyperResponse<Body> {
		let status = self.status();
		let version = self.version();

		let mut builder = HyperResponse::builder().status(status.as_u16()).version(match version {
			wreq::Version::HTTP_09 => hyper::Version::HTTP_09,
			wreq::Version::HTTP_10 => hyper::Version::HTTP_10,
			wreq::Version::HTTP_11 => hyper::Version::HTTP_11,
			wreq::Version::HTTP_2 => hyper::Version::HTTP_2,
			wreq::Version::HTTP_3 => hyper::Version::HTTP_3,
			_ => hyper::Version::HTTP_11,
		});

		for (name, value) in self.headers() {
			builder = builder.header(
				header::HeaderName::from_bytes(name.as_str().as_bytes()).unwrap(),
				header::HeaderValue::from_bytes(value.as_bytes()).unwrap(),
			);
		}

		builder.body(Body::wrap_stream(self.bytes_stream())).unwrap()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	#[cfg(feature = "live-reddit-tests")]
	use {crate::config::get_setting, sealed_test::prelude::*};

	#[cfg(feature = "live-reddit-tests")]
	const POPULAR_URL: &str = "/r/popular/hot.json?&raw_json=1&geo_filter=GLOBAL";

	#[tokio::test]
	async fn json_deadline_gives_up_on_a_slow_upstream() {
		let never_answers = std::future::pending::<Result<Value, String>>();
		let outcome = within(Duration::from_millis(50), never_answers).await;
		assert!(outcome.unwrap_err().contains("did not answer"));

		let answers = async { Ok::<_, String>(serde_json::json!({ "ok": true })) };
		assert_eq!(within(Duration::from_secs(5), answers).await.unwrap()["ok"], true);
	}

	#[tokio::test(flavor = "multi_thread")]
	async fn media_request_times_out_waiting_for_headers() {
		let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
		let address = listener.local_addr().unwrap();
		// Accept the connection, then never send response headers.
		let silent_upstream = tokio::spawn(async move {
			let (_socket, _) = listener.accept().await.unwrap();
			std::future::pending::<()>().await;
		});

		let client = build_client_with_timeouts(Duration::from_secs(1), Duration::from_millis(100), false);
		let uri = wreq::Uri::try_from(format!("http://{address}/image.png")).unwrap();
		let outcome = tokio::time::timeout(Duration::from_secs(5), send_media(media_get(&client, uri), Duration::from_millis(200))).await;
		silent_upstream.abort();

		let error = outcome
			.expect("the media request must give up waiting for headers")
			.expect_err("a silent upstream must fail");
		assert!(error.contains("headers"), "{error}");
	}

	#[tokio::test(flavor = "multi_thread")]
	async fn media_stream_survives_a_paused_reader() {
		use futures_lite::StreamExt;
		use tokio::io::{AsyncReadExt, AsyncWriteExt};

		let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
		let address = listener.local_addr().unwrap();
		let upstream = tokio::spawn(async move {
			let (mut socket, _) = listener.accept().await.unwrap();
			// Read the request head before answering, as a real server would.
			let mut request = Vec::new();
			while !request.ends_with(b"\r\n\r\n") {
				let mut byte = [0; 1];
				socket.read_exact(&mut byte).await.unwrap();
				request.push(byte[0]);
			}
			let response = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nfirst\r\n6\r\nsecond\r\n0\r\n\r\n";
			socket.write_all(response.as_bytes()).await.unwrap();
			std::future::pending::<()>().await;
		});

		let client = build_client_with_timeouts(Duration::from_secs(1), Duration::from_millis(100), false);
		let uri = wreq::Uri::try_from(format!("http://{address}/video")).unwrap();
		let mut body = media_get(&client, uri).send().await.unwrap().bytes_stream();
		let first = body.next().await.unwrap().unwrap();
		// The visitor pauses the video for longer than the API read timeout.
		tokio::time::sleep(Duration::from_millis(300)).await;
		let mut rest = Vec::new();
		while let Some(chunk) = body.next().await {
			rest.extend_from_slice(&chunk.expect("a paused media stream must not time out"));
		}
		upstream.abort();

		assert_eq!([first.as_ref(), rest.as_slice()].concat(), b"firstsecond");
	}

	#[tokio::test(flavor = "multi_thread")]
	async fn client_times_out_when_upstream_stops_responding() {
		let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
		let address = listener.local_addr().unwrap();
		// Accept the connection, then never send a response.
		let silent_upstream = tokio::spawn(async move {
			let (_socket, _) = listener.accept().await.unwrap();
			std::future::pending::<()>().await;
		});

		let client = build_client_with_timeouts(Duration::from_secs(1), Duration::from_millis(200), false);
		let outcome = tokio::time::timeout(Duration::from_secs(5), client.get(format!("http://{address}/")).send()).await;
		silent_upstream.abort();

		let error = outcome.expect("the client must give up before the test deadline").expect_err("a silent upstream must fail");
		assert!(error.is_timeout(), "{error}");
	}

	#[test]
	fn classify_json_body_handles_json_429_and_generic_403_without_breaking_sub_errors() {
		// JSON 429 must trigger rate-limit handling and token refresh.
		let (msg, refresh) = classify_json_body(429, serde_json::json!({"message": "Too Many Requests", "error": 429}), None, Some("15"), "/r/rust").unwrap_err();
		assert!(refresh && msg.contains("rate limit") && msg.contains("15"), "{msg}");

		// Valid JSON 429 without an integer error field must not be treated as success.
		let (_, refresh) = classify_json_body(429, serde_json::json!({"detail": "slow down"}), None, None, "/r/rust").unwrap_err();
		assert!(refresh);

		// Generic JSON 403 gets the blocked message; specific private/quarantined/gated/banned reasons stay intact.
		let (msg, refresh) = classify_json_body(403, serde_json::json!({"message": "Forbidden", "error": 403}), None, None, "/r/rust").unwrap_err();
		assert!(!refresh && msg.contains("HTTP 403"), "{msg}");
		for reason in ["private", "quarantined", "gated", "banned"] {
			let (msg, refresh) = classify_json_body(403, serde_json::json!({"error": 403, "reason": reason}), None, None, "/r/rust").unwrap_err();
			assert_eq!((msg.as_str(), refresh), (reason, false));
		}

		// 401 Unauthorized still refreshes.
		let (_, refresh) = classify_json_body(401, serde_json::json!({"error": 401, "message": "Unauthorized"}), None, None, "/r/rust").unwrap_err();
		assert!(refresh);
	}

	#[test]
	fn parse_ratelimit_headers_reads_remaining_without_reset_or_used() {
		let mut headers = wreq_header::HeaderMap::new();
		headers.insert("x-ratelimit-remaining", wreq_header::HeaderValue::from_static("0"));
		let (remaining, reset, used) = parse_ratelimit_headers(&headers);
		assert_eq!(remaining, Some(0.0));
		assert_eq!(reset, None);
		assert_eq!(used, None);
		let (_, refresh) = upstream_failure(200, true, remaining, reset.as_deref()).unwrap();
		assert!(refresh, "remaining=0 alone must trigger a token refresh");
	}

	#[tokio::test]
	async fn cached_single_flight_populates_cache_before_releasing_flight() {
		use std::sync::atomic::AtomicUsize;
		let cache = std::sync::Mutex::new(TimedSizedCache::with_size_and_lifespan(16, Duration::from_secs(30)));
		let flights = SingleFlight::new();
		let calls = AtomicUsize::new(0);

		let first = cached_single_flight(&cache, &flights, "k", || async {
			calls.fetch_add(1, Ordering::SeqCst);
			Ok::<_, String>(42)
		})
		.await;
		assert_eq!(first, Ok(42));
		// Cache must already contain the value immediately after `run` returns.
		assert_eq!(cache.lock().unwrap().cache_get(&"k"), Some(&42));
		let second = cached_single_flight(&cache, &flights, "k", || async {
			calls.fetch_add(1, Ordering::SeqCst);
			Ok::<_, String>(99)
		})
		.await;
		assert_eq!(second, Ok(42));
		assert_eq!(calls.load(Ordering::SeqCst), 1);

		// Errors are not cached.
		let err = cached_single_flight(&cache, &flights, "bad", || async { Err::<i32, _>("nope".to_string()) }).await;
		assert_eq!(err, Err("nope".to_string()));
		assert_eq!(cache.lock().unwrap().cache_get(&"bad"), None);
	}

	#[test]
	fn upstream_failure_refreshes_the_token_only_when_rate_limited() {
		let (message, refresh) = upstream_failure(429, false, None, Some("42")).expect("429 is a failure");
		assert!(refresh);
		assert!(message.contains("rate limit") && message.contains("42"), "{message}");

		let (_, refresh) = upstream_failure(200, true, Some(0.0), None).expect("an exhausted quota is a failure");
		assert!(refresh);

		let (message, refresh) = upstream_failure(200, true, Some(57.0), None).expect("an empty body is a failure");
		assert!(!refresh, "quota remains, so the token is fine");
		assert!(message.contains("empty") && message.contains("200"), "{message}");
	}

	#[test]
	fn upstream_failure_explains_blocks_and_outages() {
		let (message, refresh) = upstream_failure(403, false, Some(57.0), None).expect("403 HTML is a failure");
		assert!(!refresh);
		assert!(message.contains("403"), "{message}");

		let (message, refresh) = upstream_failure(503, false, None, None).expect("5xx is a failure");
		assert!(!refresh);
		assert!(message.contains("outage"), "{message}");

		assert_eq!(upstream_failure(200, false, Some(57.0), None), None, "a non-empty 200 is a plain parse error");
	}

	#[test]
	fn test_reddit_dns_name_uses_fastly_dualstack_alias() {
		assert_eq!(reddit_dns_name("www.reddit.com"), ALTERNATIVE_REDDIT_DNS_HOST);
		assert_eq!(reddit_dns_name("WWW.REDDIT.COM"), ALTERNATIVE_REDDIT_DNS_HOST);
		assert_eq!(reddit_dns_name("oauth.reddit.com"), "oauth.reddit.com");
	}

	#[test]
	fn test_comments_transport_path_encodes_scoped_and_short_routes() {
		for (path, expected) in [
			(
				"/r/rust/comments/18t5968/title/.json?sort=new&raw_json=1",
				"/r/rust%2Fcomments/18t5968/title/.json?sort=new&raw_json=1",
			),
			("/r/rust/comments/18t5968/_/kfbqlbc.json?context=3", "/r/rust%2Fcomments/18t5968/_/kfbqlbc.json?context=3"),
			("/comments/18t5968.json?raw_json=1", "/comments%2F18t5968.json?raw_json=1"),
			("/comments/18t5968/_/kfbqlbc.json?context=3", "/comments%2F18t5968/_/kfbqlbc.json?context=3"),
			("/r/comments/comments/18t5968.json", "/r/comments%2Fcomments/18t5968.json"),
		] {
			assert_eq!(comments_transport_path(path), expected);
			assert_eq!(comments_transport_path(expected), expected, "encoding must be idempotent");
		}
	}

	#[test]
	fn test_comments_transport_path_preserves_other_routes_and_queries() {
		for path in [
			"/r/popular/hot.json?after=t3_abc",
			"/r/rust/comments.json",
			"/r/rust/commentsXYZ/abc.json",
			"/r/rust/wiki/comments/abc.json",
			"/r//comments/abc.json",
			"/comments/.json",
			"/comments.json",
			"/user/example/comments.json",
			"/user/example/comments/abc.json",
			"/search.json?q=/r/rust/comments/abc",
			"https://example.com/r/rust/comments/abc.json",
			"//example.com/r/rust/comments/abc.json",
		] {
			assert!(matches!(comments_transport_path(path), Cow::Borrowed(_)), "{path}");
		}

		let path = "/r/rust/comments/abc.json?sort=new&context=3&q=a%2Bb&empty=&sort=top";
		assert_eq!(comments_transport_path(path), "/r/rust%2Fcomments/abc.json?sort=new&context=3&q=a%2Bb&empty=&sort=top");
	}

	#[test]
	fn test_comments_logical_path_removes_transport_encoding() {
		for (path, expected) in [
			("/r/rust%2Fcomments/18t5968/title/kfbqlbc/", "/r/rust/comments/18t5968/title/kfbqlbc/"),
			("/r/rust%2fcomments/18t5968/title/kfbqlbc/", "/r/rust/comments/18t5968/title/kfbqlbc/"),
			("/comments%2F18t5968/title/", "/comments/18t5968/title/"),
			("/r/rust%2Fwiki/page", "/r/rust%2Fwiki/page"),
		] {
			assert_eq!(comments_logical_path(path), expected);
		}
	}

	#[cfg(feature = "live-reddit-tests")]
	#[tokio::test(flavor = "multi_thread")]
	async fn live_reddit_rate_limit_check() {
		rate_limit_check().await.unwrap();
	}

	#[cfg(feature = "live-reddit-tests")]
	#[sealed_test(env = [("REDLIB_DEFAULT_SUBSCRIPTIONS", "rust")])]
	fn live_reddit_default_subscriptions() {
		tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(async {
			let subscriptions = get_setting("REDLIB_DEFAULT_SUBSCRIPTIONS");
			assert!(subscriptions.is_some());

			// check rate limit
			rate_limit_check().await.unwrap();
		});
	}

	#[cfg(feature = "live-reddit-tests")]
	#[tokio::test(flavor = "multi_thread")]
	async fn live_reddit_localization_popular() {
		let val = json(POPULAR_URL.to_string(), false).await.unwrap();
		assert_eq!("GLOBAL", val["data"]["geo_filter"].as_str().unwrap());
	}

	#[cfg(feature = "live-reddit-tests")]
	#[tokio::test(flavor = "multi_thread")]
	async fn live_reddit_obfuscated_share_link() {
		let share_link = "/r/rust/s/kPgq8WNHRK".into();
		// Correct link without share parameters
		let canonical_link = "/r/rust/comments/18t5968/why_use_tuple_struct_over_standard_struct/kfbqlbc/".into();
		assert_eq!(canonical_path(share_link, 3).await, Ok(Some(canonical_link)));
	}

	#[cfg(feature = "live-reddit-tests")]
	#[tokio::test(flavor = "multi_thread")]
	async fn live_reddit_private_sub() {
		let link = json("/r/suicide/about.json?raw_json=1".into(), true).await;
		assert!(link.is_err());
		assert_eq!(link, Err("private".into()));
	}

	#[cfg(feature = "live-reddit-tests")]
	#[tokio::test(flavor = "multi_thread")]
	async fn live_reddit_banned_sub() {
		let link = json("/r/aaa/about.json?raw_json=1".into(), true).await;
		assert!(link.is_err());
		assert_eq!(link, Err("banned".into()));
	}

	#[cfg(feature = "live-reddit-tests")]
	#[tokio::test(flavor = "multi_thread")]
	async fn live_reddit_gated_sub() {
		// quarantine to false to specifically catch when we _don't_ catch it
		let link = json("/r/drugs/about.json?raw_json=1".into(), false).await;
		assert!(link.is_err());
		assert_eq!(link, Err("gated".into()));
	}
}
