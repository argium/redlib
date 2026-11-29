//! Offline integration tests for SFW-only mode (#7).
//!
//! The real community and RSS handlers are served by the real `Server` over loopback and call Reddit
//! through Redlib's real HTTP client, which is pointed at a [`FakeReddit`]. The fake replays recordings
//! of real Reddit API responses (`tests/fixtures/reddit/README.md`); a passing test shows how Redlib
//! handles those responses, not that today's Reddit sends them. Each test runs in its own process
//! because the instance's settings and the client's upstream are process-wide.

use crate::fake_reddit::{FakeReddit, Reply};
use crate::server::Server;
use crate::{client, subreddit};
use futures_lite::FutureExt;
use hyper::{Body, Client, Request};
use sealed_test::prelude::*;
use std::net::SocketAddr;
use std::time::Duration;

const LISTING: &str = include_str!("../tests/fixtures/reddit/listing_best_two_posts.json");
const NSFW_COMMUNITY: &str = include_str!("../tests/fixtures/reddit/about_nsfw_community.json");

/// Serves the handlers under test with the routes `main.rs` registers for them.
async fn serve_redlib() -> SocketAddr {
	let address = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
	let mut app = Server::new();
	app.at("/r/:sub.rss").get(|request| subreddit::rss(request).boxed());
	app.at("/r/:sub").get(|request| subreddit::community(request).boxed());
	tokio::spawn(app.listen(&address.to_string()));

	// `listen` binds when first polled; wait (bounded) until it accepts connections.
	for _ in 0..100 {
		if tokio::net::TcpStream::connect(address).await.is_ok() {
			return address;
		}
		tokio::time::sleep(Duration::from_millis(20)).await;
	}
	panic!("Redlib did not start listening on {address}");
}

async fn get(address: SocketAddr, path: &str, cookie: &str) -> (u16, String) {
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
