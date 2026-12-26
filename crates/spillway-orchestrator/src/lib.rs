//! The orchestrator's task model, its state on disk and its `rpc` commands
//! (`specs/spec-orchestrator.md`). The binary adds the processes and the socket.

pub mod activation;
pub mod api;
pub mod approval;
pub mod configuration;
pub mod environments;
pub mod error;
pub mod events;
pub mod journal;
mod moving;
mod publication;
pub mod rules;
pub mod scheduler;
pub mod store;
pub mod task;
