//! SQLite-backed storage and domain operations.
//!
//! Public callers keep using `crate::storage::...` through re-exports.

mod access;
mod bootstrap;
mod chat_history;
mod db;
mod graph;
mod lifecycle;
mod maintenance;
mod master;
mod memory;
mod notes;
mod ops;
mod owner;
mod retrieval;
mod semantic;
mod sessions;
mod types;
mod vault_sync;
mod workflow;

#[cfg(test)]
mod tests;

pub use access::*;
pub use bootstrap::*;
pub use chat_history::*;
pub use graph::*;
pub use lifecycle::*;
pub use maintenance::*;
pub use master::*;
pub use memory::*;
pub use notes::*;
pub use ops::*;
pub use owner::*;
pub use retrieval::*;
pub use semantic::*;
pub use sessions::*;
pub use types::*;
pub use vault_sync::*;
pub use workflow::*;
