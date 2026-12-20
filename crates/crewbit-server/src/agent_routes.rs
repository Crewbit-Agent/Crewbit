//! Read-only agent adapter discovery. Optional runtimes never affect startup.
use crate::{
    app::RequestId,
    auth::{
        routes::{problem_response, session_cookie},
        service::{AuthProblem, AuthState},
    },
};
use axum::{
    Json, Router,
    extract::{Extension, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use crewbit_core::{ErrorCode, agent::manual_registry};
use std::sync::Arc;
#[derive(Clone)]
pub struct AgentRouteState {
    pub auth: Arc<AuthState>,
}
pub fn routes(state: AgentRouteState) -> Router {
    Router::new()
        .route("/api/v1/agent-adapters", axum::routing::get(list))
        .with_state(state)
}
async fn list(
    State(state): State<AgentRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_cookie(&headers) else {
        return problem_response(AuthProblem::new(ErrorCode::Unauthenticated, &request_id.0));
    };
    if state
        .auth
        .authenticate(&token, &request_id.0)
        .await
        .is_err()
    {
        return problem_response(AuthProblem::new(ErrorCode::Unauthenticated, &request_id.0));
    }
    Json(manual_registry()).into_response()
}
