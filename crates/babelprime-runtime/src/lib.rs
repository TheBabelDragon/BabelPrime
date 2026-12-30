//! BabelPrime Autonomous Runtime v0.1 — local durable job queue for factorization.

pub mod config;
pub mod error;
pub mod queue;
pub mod strategy;
pub mod telemetry;
pub mod types;
pub mod worker;

pub use config::RuntimeConfig;
pub use error::RuntimeError;
pub use queue::JobQueue;
pub use strategy::{recommend, scale_runtime_limits};
pub use telemetry::EventLog;
pub use types::*;
pub use worker::{resume_job, Worker};

pub const RUNTIME_VERSION: &str = "0.1.0";
