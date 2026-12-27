#![forbid(unsafe_code)]
//! Core Crewbit domain foundations shared by server and future components.
//!
//! This crate intentionally contains no storage, auth, agent or provider logic;
//! T01 only establishes typed configuration and the public problem-error shape.

pub mod agent;
pub mod config;
pub mod error;
pub mod fallback;

pub use config::{Config, ConfigError, GithubMode, KnowledgeMode, LogLevel};
pub use error::{ErrorCode, FieldError, Problem};
