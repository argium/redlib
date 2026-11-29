//! Shared HTTP helpers for the offline integration tests.

use crate::server::Server;
use crate::{settings, subreddit};
use futures_lite::FutureExt;
use hyper::{Body, Client, Request};
use std::net::SocketAddr;
use std::time::Duration;

/// Serves the handlers under test with the routes `main.rs` registers for them. `/settings` is a page
/// that needs no upstream, which shows the server is still answering.
pub async fn serve_redlib() -> SocketAddr {
	let address = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
	let mut app = Server::new();
	app.at("/settings").get(|request| settings::get(request).boxed());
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

/// Sends a request to the loopback server and returns its status and decoded body.
pub async fn get(address: SocketAddr, path: &str, cookie: &str) -> (u16, String) {
	let request = Request::get(format!("http://{address}{path}")).header("cookie", cookie).body(Body::empty()).unwrap();
	let response = Client::new().request(request).await.unwrap();
	let status = response.status().as_u16();
	let body = hyper::body::to_bytes(response.into_body()).await.unwrap();
	(status, String::from_utf8_lossy(&body).into_owned())
}
