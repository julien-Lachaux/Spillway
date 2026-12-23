//! The orchestrator's task model, its state on disk and its `rpc` commands
//! (`specs/spec-orchestrator.md`). The binary adds the processes and the socket.

pub mod api;
pub mod error;
pub mod store;
pub mod task;
