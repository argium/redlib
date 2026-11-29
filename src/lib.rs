pub mod assets;
pub mod client;
pub mod config;
pub mod duplicates;
#[cfg(test)]
pub mod fake_reddit;
pub mod health;
pub mod instance_info;
pub mod oauth;
pub mod oauth_resources;
#[cfg(test)]
pub mod offline_integration_tests;
pub mod post;
pub mod search;
pub mod server;
pub mod settings;
pub mod single_flight;
pub mod subreddit;
pub mod user;
pub mod utils;

#[cfg(test)]
mod css_checks;
#[cfg(test)]
mod html_checks;
#[cfg(test)]
mod test_support;
