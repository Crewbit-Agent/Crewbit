#![forbid(unsafe_code)]
//! Crewbit HTTP server foundation.
//!
//! T01 exposes only the public minimal `/healthz` endpoint, typed problem
//! responses and the built SPA host. Product routes arrive in later tasks.

pub mod agent_routes;
pub mod app;
pub mod auth;
#[cfg(unix)]
pub mod backup;
pub mod continuity;
pub mod crew_exec;
pub mod documents;
pub mod integrations;
pub mod outbound;
pub mod projects;
pub mod prototype;
pub mod provisioning;
mod provisioning_plan;
pub mod roadmap;
pub mod scheduler;
pub mod scm;
#[cfg(test)]
pub(crate) mod test_util;

pub use app::{
    build_app, build_app_runtime, build_app_with_integration_options, build_app_with_pool,
    build_app_with_runtime_path, build_router,
};
