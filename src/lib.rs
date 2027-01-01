//! `docsbase_memory` — local-first documentation memory for coding agents.

pub mod ask;
pub mod cli;
pub mod config;
pub mod conflict;
pub mod daemon;
pub mod error;
pub mod hybrid;
pub mod index;
pub mod ipc;
pub mod limits;
pub mod mcp;
pub mod platform;
pub mod search;
pub mod store;
pub mod vcs;
pub mod vector_cache;
pub mod watch;

#[cfg(feature = "web")]
pub mod web;

#[cfg(test)]
extern crate self as docsbase_memory;
#[cfg(test)]
#[path = "../tests/support/transport.rs"]
pub(crate) mod test_transport;
#[cfg(test)]
#[path = "../tests/support/wait.rs"]
pub(crate) mod test_wait;
