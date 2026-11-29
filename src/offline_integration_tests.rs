//! Offline integration tests: SFW-only mode through the HTTP routes, and recovery from a failed OAuth
//! token refresh.
//!
//! The real community and RSS handlers are served by the real `Server` over loopback and call Reddit
//! through Redlib's real HTTP client, which is pointed at a [`FakeReddit`]. The fake replays recordings
//! of real Reddit API responses (`tests/fixtures/reddit/README.md`); a passing test shows how Redlib
//! handles those responses, not that today's Reddit sends them. Each test runs in its own process
//! because the instance's settings and the client's upstream are process-wide.

use crate::client::OAUTH_IS_ROLLING_OVER;
use crate::fake_reddit::{FakeReddit, Reply};
use crate::server::Server;
use crate::{client, settings, subreddit};
use futures_lite::FutureExt;
use hyper::Method;
use hyper::{Body, Client, Request};
use sealed_test::prelude::*;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::Duration;

const LISTING: &str = include_str!("../tests/fixtures/reddit/listing_best_two_posts.json");
const NSFW_COMMUNITY: &str = include_str!("../tests/fixtures/reddit/about_nsfw_community.json");
const SFW_COMMUNITY: &str = include_str!("../tests/fixtures/reddit/about_sfw_community.json");
const POPULAR_LISTING: &str = include_str!("../tests/fixtures/reddit/listing_popular_one_post.json");

/// Serves the handlers under test with the routes `main.rs` registers for them. `/settings` is a page
/// that needs no upstream, which shows the server is still answering.
pub async fn serve_redlib() -> SocketAddr {
	let address = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
	let mut app = Server::new();
	app.at("/settings").get(|request| settings::get(request).boxed());
	app.at("/r/:sub.rss").get(|request| subreddit::rss(request).boxed());
	app.at("/r/:sub").get(|request| subreddit::community(request).boxed());
	tokio::spawn(app.listen(address));

	// `listen` binds when first polled; wait (bounded) until it accepts connections.
	for _ in 0..100 {
		if tokio::net::TcpStream::connect(address).await.is_ok() {
			return address;
		}
		tokio::time::sleep(Duration::from_millis(20)).await;
	}
	panic!("Redlib did not start listening on {address}");
}

/// Sends a request to the loopback server and returns its status and decoded body.
pub async fn get(address: SocketAddr, path: &str, cookie: &str) -> (u16, String) {
	let request = Request::get(format!("http://{address}{path}")).header("cookie", cookie).body(Body::empty()).unwrap();
	let response = Client::new().request(request).await.unwrap();
	let status = response.status().as_u16();
	let body = hyper::body::to_bytes(response.into_body()).await.unwrap();
	(status, String::from_utf8_lossy(&body).into_owned())
}

#[sealed_test(env = [("REDLIB_SFW_ONLY", "on")])]
fn sfw_only_routes_replay_listing_leaves_out_nsfw_posts_even_when_the_visitor_enables_them() {
	tokio::runtime::Runtime::new().unwrap().block_on(async {
		let fake = FakeReddit::start(vec![Reply::json("/r/all/hot.json?&raw_json=1", LISTING)]);
		client::use_fake_upstream(&fake.base_url());
		let redlib = serve_redlib().await;

		let (status, body) = get(redlib, "/r/all", "show_nsfw=on").await;

		assert_eq!(status, 200, "{body}");
		assert!(body.contains("Allowed fixture post"), "the allowed post must still be listed: {body}");
		assert!(!body.contains("Restricted fixture post"), "an NSFW post reached an SFW-only instance: {body}");
		fake.finish();
	});
}

#[sealed_test]
fn sfw_only_routes_replay_control_an_ordinary_instance_lists_both_posts() {
	tokio::runtime::Runtime::new().unwrap().block_on(async {
		let fake = FakeReddit::start(vec![Reply::json("/r/all/hot.json?&raw_json=1", LISTING)]);
		client::use_fake_upstream(&fake.base_url());
		let redlib = serve_redlib().await;

		let (status, body) = get(redlib, "/r/all", "show_nsfw=on").await;

		assert_eq!(status, 200, "{body}");
		assert!(
			body.contains("Allowed fixture post") && body.contains("Restricted fixture post"),
			"an ordinary instance lists both posts: {body}"
		);
		fake.finish();
	});
}

#[sealed_test(env = [("REDLIB_SFW_ONLY", "on"), ("REDLIB_ENABLE_RSS", "on")])]
fn sfw_only_routes_replay_rss_refuses_an_nsfw_community_without_fetching_its_posts() {
	tokio::runtime::Runtime::new().unwrap().block_on(async {
		// Only the community's metadata is declared: a request for its posts would be unexpected.
		let fake = FakeReddit::start(vec![Reply::json("/r/fixture_sub/about.json?raw_json=1", NSFW_COMMUNITY)]);
		client::use_fake_upstream(&fake.base_url());
		let redlib = serve_redlib().await;

		let (_, body) = get(redlib, "/r/fixture_sub.rss", "").await;

		assert!(body.contains("RSS is unavailable for NSFW communities"), "{body}");
		assert!(!fake.was_requested("/r/fixture_sub/hot.json?&raw_json=1"));
		fake.finish();
	});
}

// NO_PROXY keeps requests to the loopback fake off any proxy inherited from the environment.
#[sealed_test(env = [("REDLIB_SFW_ONLY", "on"), ("REDLIB_ENABLE_RSS", "on"), ("NO_PROXY", "127.0.0.1")])]
fn sfw_only_routes_replay_rss_serves_an_allowed_community() {
	tokio::runtime::Runtime::new().unwrap().block_on(async {
		let fake = FakeReddit::start(vec![
			Reply::json("/r/popular/about.json?raw_json=1", SFW_COMMUNITY).with_headers(&[
				("content-type", "application/json; charset=UTF-8"),
				("server", "snooserv"),
				("cache-control", "private, s-maxage=0, max-age=0, must-revalidate, no-store"),
				("x-ratelimit-remaining", "989"),
				("x-ratelimit-reset", "305"),
				("x-ratelimit-used", "7"),
			]),
			Reply::json("/r/popular/hot.json?&raw_json=1", POPULAR_LISTING).with_headers(&[
				("content-type", "application/json; charset=UTF-8"),
				("server", "snooserv"),
				("cache-control", "private, s-maxage=0, max-age=0, must-revalidate, no-store"),
				("x-ratelimit-remaining", "997.0"),
				("x-ratelimit-reset", "15"),
				("x-ratelimit-used", "3"),
			]),
		]);
		client::use_fake_upstream(&fake.base_url());
		let redlib = serve_redlib().await;

		let (status, body) = tokio::time::timeout(Duration::from_secs(10), get(redlib, "/r/popular.rss", ""))
			.await
			.expect("the RSS response and body were not received within 10 seconds");

		assert_eq!(status, 200, "{body}");
		let channel = rss::Channel::read_from(body.as_bytes()).expect("the allowed community should return a valid RSS feed");
		assert_eq!(channel.title(), "Fixture community");
		assert_eq!(channel.items().len(), 1);
		assert_eq!(channel.items()[0].title(), Some("Fixture post & reply"));
		fake.finish();
	});
}

const API_401: &str = include_str!("../tests/fixtures/reddit/api_401_invalid_token.json");
const AUTH_MOBILE_200: &str = include_str!("../tests/fixtures/reddit/auth_mobile_loid_200.json");
const AUTH_GENERIC_401: &str = include_str!("../tests/fixtures/reddit/auth_generic_401.json");

/// Headers recorded with a real `401` from `oauth.reddit.com` (PRAW cassette
/// `TestAuthImplicit.test_implicit__with_invalid_token`, 2016-08-08).
const API_401_HEADERS: &[(&str, &str)] = &[
	("content-type", "application/json; charset=UTF-8"),
	("www-authenticate", "Bearer realm=\"reddit\", error=\"invalid_token\""),
	("cache-control", "max-age=0, must-revalidate"),
];
/// Headers observed on a real `200` from the mobile token endpoint, from Redlib's own client on
/// 2026-11-29. The two session values are replaced.
const AUTH_MOBILE_200_HEADERS: &[(&str, &str)] = &[
	("content-type", "application/json"),
	("cache-control", "private, max-age=3600"),
	("x-reddit-loid", "fixture-loid"),
	("x-reddit-session", "fixture-session"),
];
/// Headers observed on a real `401` from the installed-client token endpoint, from Redlib's own
/// client on 2026-11-29.
const AUTH_GENERIC_401_HEADERS: &[(&str, &str)] = &[
	("content-type", "application/json; charset=UTF-8"),
	("www-authenticate", "Basic realm=\"reddit\""),
	("cache-control", "private, s-maxage=0, max-age=0, must-revalidate, no-store"),
];
/// SYNTHETIC: an injected outage of the mobile token endpoint. Reddit's reply to an outage there has not
/// been observed, so only the status is meaningful.
const SYNTHETIC_OUTAGE: &str = r#"{"error":503,"message":"Service Unavailable"}"#;

const API_LISTING: &str = "/r/all/hot.json?&raw_json=1";
const MOBILE_TOKEN: &str = "/auth/v2/oauth/access-token/loid";
const GENERIC_TOKEN: &str = "/api/v1/access_token";

/// Waits (bounded) until no token refresh is running. Nothing else signals the end of a refresh, so
/// this polls the flag that guards it.
async fn wait_until_no_refresh_is_running() {
	let idle = async {
		while OAUTH_IS_ROLLING_OVER.load(Ordering::SeqCst) {
			tokio::time::sleep(Duration::from_millis(1)).await;
		}
	};
	tokio::time::timeout(Duration::from_secs(10), idle).await.expect("a token refresh did not finish");
}

#[sealed_test]
fn oauth_refresh_recovery_replay_survives_a_failed_refresh_and_then_uses_the_new_token() {
	tokio::runtime::Runtime::new().unwrap().block_on(async {
		let mut replies = vec![
			// Redlib's token is rejected. Both visitor requests that follow are rejected too, by the same token.
			Reply::json(API_LISTING, API_401)
				.with_status(401)
				.with_headers(API_401_HEADERS)
				.expecting_bearer("offline-test-token"),
			Reply::json(API_LISTING, API_401)
				.with_status(401)
				.with_headers(API_401_HEADERS)
				.expecting_bearer("offline-test-token"),
		];
		// First refresh: ten attempts fail, five against each backend. The mobile endpoint is down
		// (injected); the installed-client endpoint answers as the real one does today.
		for _ in 0..5 {
			replies.push(Reply::auth_post(MOBILE_TOKEN, 503, SYNTHETIC_OUTAGE).expecting_body_starting_with(r#"{"scopes""#));
		}
		for _ in 0..5 {
			replies.push(
				Reply::auth_post(GENERIC_TOKEN, 401, AUTH_GENERIC_401)
					.with_headers(AUTH_GENERIC_401_HEADERS)
					.expecting_body_starting_with("grant_type=https%3A%2F%2Foauth.reddit.com%2Fgrants%2Finstalled_client&device_id="),
			);
		}
		// Second refresh: the mobile endpoint answers as the real one does.
		replies.push(
			Reply::auth_post(MOBILE_TOKEN, 200, AUTH_MOBILE_200)
				.with_headers(AUTH_MOBILE_200_HEADERS)
				.expecting_body_starting_with(r#"{"scopes""#),
		);
		// With the new token the API answers.
		replies.push(Reply::json(API_LISTING, LISTING).expecting_bearer("fixture-refreshed-token"));

		let fake = FakeReddit::start(replies);
		client::use_fake_upstream(&fake.base_url());
		let redlib = serve_redlib().await;

		// A visitor's request is rejected, which starts a token refresh that fails on every attempt.
		let (_, body) = get(redlib, "/r/all", "").await;
		assert!(!body.contains("Allowed fixture post"), "{body}");
		fake.wait_until_used(&Method::POST, GENERIC_TOKEN, 5, Duration::from_secs(10)).await;
		wait_until_no_refresh_is_running().await;

		// Redlib is still running and serves a page that needs no upstream.
		let (status, _) = get(redlib, "/settings", "").await;
		assert_eq!(status, 200, "Redlib stopped serving after a failed refresh");

		// The next rejected request starts another refresh, and this one succeeds.
		get(redlib, "/r/all", "").await;
		fake.wait_until_used(&Method::POST, MOBILE_TOKEN, 6, Duration::from_secs(10)).await;
		wait_until_no_refresh_is_running().await;

		// The request after that carries the new token and gets the listing.
		let (status, body) = get(redlib, "/r/all", "").await;
		assert_eq!(status, 200, "{body}");
		assert!(body.contains("Allowed fixture post"), "{body}");
		fake.finish();
	});
}
