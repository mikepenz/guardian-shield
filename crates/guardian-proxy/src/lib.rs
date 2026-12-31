//! Intercepts registry traffic: ends TLS, lets the policy decide, and streams the answer.

pub mod allocator;
mod backup;
pub mod body;
pub mod ca;
mod digest;
pub mod engine;
mod hold;
pub mod java;
pub mod local;
pub mod mirror;
pub mod news;
pub mod server;
mod signers;
pub mod site;
pub mod sync;
pub mod upstream;

pub use ca::Authority;
pub use engine::{Engine, Origin};
pub use mirror::Mirror;
pub use upstream::Upstream;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
