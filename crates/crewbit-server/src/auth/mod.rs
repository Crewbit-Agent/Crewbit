//! Server-side authentication: session service, transport context, routes and
//! middleware. See `SECURITY.md` for the normative session and CSRF policy.

pub mod routes;
pub mod service;
pub mod session;

pub use service::{AuthProblem, AuthState, LoginOutcome, SharedAuthState};
pub use session::SessionContext;
