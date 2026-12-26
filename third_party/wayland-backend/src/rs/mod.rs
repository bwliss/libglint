//! Rust implementations of the Wayland backends.

mod client_impl;
mod server_impl;

mod map;
pub(crate) mod socket;
mod wire;

pub(crate) const DEFAULT_MAX_BUFFER_SIZE: usize = 4096;

#[path = "../client_api.rs"]
pub mod client;

#[path = "../server_api.rs"]
pub mod server;
