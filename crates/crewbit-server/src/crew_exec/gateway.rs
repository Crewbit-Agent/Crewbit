//! Brain Gateway: loopback-only, execution-scoped inference endpoint (#186).
//!
//! An Engine is configured with `base = {gateway_base}`, `api key = <execution token>` and the alias model. Every request
//! is authenticated by that token, pinned to the *assigned* Brain integration and Model (anything else is refused),
//! forwarded with the vaulted credential, accounted cumulatively against the execution's limits, and, only when the
//! owner enabled it, re-sent to the explicit fallback pair under `crewbit_core::fallback::decide`. The Gateway never
//! selects another Engine, Brain, provider, Model, key or subscription, and never returns a credential.
use super::{ALIAS_MODEL, Grant, Hub, Target};
use crate::outbound::{Limits, OutError, Policy};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use crewbit_core::fallback::{
    Decision, FailureClass, Progress, Situation, Stop, Target as Which, decide,
};
use crewbit_store::repo::crew_exec::{CrewExecRepository, Usage};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn routes(hub: Arc<Hub>) -> Router {
    Router::new()
        .route("/gateway/v1/chat/completions", post(openai))
        .route("/gateway/v1/messages", post(anthropic))
        .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024))
        .with_state(hub)
}
#[allow(unused_imports)]
use Path as _P;

async fn openai(
    State(h): State<Arc<Hub>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    serve(&h, peer, &headers, &body, "openai").await
}
async fn anthropic(
    State(h): State<Arc<Hub>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    serve(&h, peer, &headers, &body, "anthropic").await
}

fn reply(status: u16, code: &str, message: &str) -> Response {
    let body =
        json!({"error": {"code": code, "type": "crewbit_gateway_error", "message": message}});
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

fn bearer(h: &HeaderMap) -> Option<String> {
    let v = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::to_owned);
    v.or_else(|| {
        h.get("x-api-key")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    })
}

async fn serve(
    hub: &Arc<Hub>,
    peer: SocketAddr,
    headers: &HeaderMap,
    body: &[u8],
    proto: &str,
) -> Response {
    if !peer.ip().is_loopback() {
        return reply(
            403,
            "GATEWAY_LOCAL_ONLY",
            "The Brain Gateway only accepts local connections.",
        );
    }
    let Some(grant) = bearer(headers).and_then(|t| hub.grant_for(&t)) else {
        return reply(
            401,
            "GATEWAY_UNAUTHORIZED",
            "Unknown or expired execution token.",
        );
    };
    let Ok(req) = serde_json::from_slice::<Value>(body) else {
        return reply(400, "GATEWAY_BAD_REQUEST", "The request body must be JSON.");
    };
    proxy(hub, &grant, proto, req).await
}

fn event(
    hub: &Hub,
    g: &Grant,
    kind: &'static str,
    detail: Value,
) -> impl std::future::Future<Output = ()> {
    let (pool, id) = (hub.pool.clone(), g.exec_id.clone());
    async move {
        let _ = CrewExecRepository::event(&pool, &id, kind, &detail).await;
    }
}

fn has_tool_results(req: &Value) -> bool {
    req["messages"].as_array().is_some_and(|m| {
        m.iter().any(|x| {
            x["role"] == "tool"
                || x["content"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(|b| b["type"] == "tool_result"))
        })
    })
}

const fn class_name(c: FailureClass) -> &'static str {
    match c {
        FailureClass::ConnectionFailure => "connection_failure",
        FailureClass::Timeout => "timeout",
        FailureClass::RateLimited { .. } => "rate_limited",
        FailureClass::UpstreamServerError => "upstream_server_error",
        FailureClass::ProviderUnavailable => "provider_unavailable",
        FailureClass::ModelUnavailable => "model_unavailable",
        FailureClass::QuotaExhausted => "quota_exhausted",
        FailureClass::AuthenticationFailed => "authentication_failed",
        FailureClass::AccessDenied => "access_denied",
        _ => "other",
    }
}

/// Clamp every output-budget field to what is left of the execution's token budget.
fn clamp_tokens(req: &mut Value, remaining: i64) {
    let cap = remaining.max(1);
    for k in ["max_tokens", "max_completion_tokens", "max_output_tokens"] {
        if req[k].as_i64().is_some_and(|v| v > cap) {
            req[k] = json!(cap);
        }
    }
}

fn url_for(t: &Target) -> String {
    let base = t.base_url.as_str();
    match (t.protocol, base.ends_with("/v1")) {
        ("anthropic", true) => format!("{base}/messages"),
        ("anthropic", false) => format!("{base}/v1/messages"),
        (_, true) => format!("{base}/chat/completions"),
        _ => format!("{base}/v1/chat/completions"),
    }
}

#[allow(clippy::too_many_lines)]
async fn proxy(hub: &Arc<Hub>, g: &Arc<Grant>, proto: &str, mut req: Value) -> Response {
    let stream = req["stream"].as_bool().unwrap_or(false);
    let tool_progress = if has_tool_results(&req) {
        Progress::AfterToolCalls
    } else {
        Progress::BeforeOutput
    };
    // Only the assigned models (or the alias) are acceptable; the Gateway rewrites to the active target's model.
    let asked = req["model"].as_str().unwrap_or(ALIAS_MODEL).to_owned();
    let assigned = asked == ALIAS_MODEL
        || asked == g.primary.model
        || g.fallback.as_ref().is_some_and(|f| f.model == asked);
    if !assigned {
        event(
            hub,
            g,
            "model_not_assigned",
            json!({"requested_model_assigned": false}),
        )
        .await;
        return reply(
            403,
            "MODEL_NOT_ASSIGNED",
            "This execution may only use its assigned Model.",
        );
    }
    loop {
        if g.is_cancelled() {
            return reply(499, "EXECUTION_CANCELLED", "The execution was cancelled.");
        }
        let left = g.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return reply(
                504,
                "EXECUTION_TIMEOUT",
                "The execution reached its time limit.",
            );
        }
        let Ok(exec) = CrewExecRepository::get(&hub.pool, &g.exec_id).await else {
            return reply(500, "GATEWAY_ERROR", "Execution state is unavailable.");
        };
        if exec.state != "running" {
            return reply(
                409,
                "EXECUTION_NOT_RUNNING",
                "The execution is not running.",
            );
        }
        let used = exec.input_tokens + exec.output_tokens;
        if exec.provider_requests >= exec.max_requests || used >= exec.max_tokens {
            if let Ok(mut f) = g.flow.lock() {
                f.stop = Some("BUDGET_EXCEEDED");
            }
            event(hub, g, "budget_exceeded", json!({"provider_requests":exec.provider_requests,"tokens":used,"max_requests":exec.max_requests,"max_tokens":exec.max_tokens})).await;
            return reply(
                429,
                "BUDGET_EXCEEDED",
                "The execution's request or token budget is used up.",
            );
        }
        let (target, which, attempts, retries) = {
            let Ok(f) = g.flow.lock() else {
                return reply(500, "GATEWAY_ERROR", "Execution state is unavailable.");
            };
            let t = if f.on_fallback {
                g.fallback.as_ref().unwrap_or(&g.primary)
            } else {
                &g.primary
            };
            (
                t,
                if f.on_fallback {
                    Which::Fallback
                } else {
                    Which::Primary
                },
                f.attempts,
                f.primary_retries,
            )
        };
        if target.protocol != proto {
            event(hub, g, "protocol_mismatch", json!({"brain_integration_id":target.integration_id,"brain_protocol":target.protocol,"request_protocol":proto})).await;
            return reply(
                409,
                "BRAIN_PROTOCOL_MISMATCH",
                "The assigned Brain speaks a different API than this Engine request.",
            );
        }
        req["model"] = json!(target.model);
        clamp_tokens(&mut req, exec.max_tokens - used);
        let mut hdr: Vec<(&str, String)> = vec![
            ("Content-Type", "application/json".into()),
            (
                "Accept",
                if stream {
                    "text/event-stream"
                } else {
                    "application/json"
                }
                .into(),
            ),
        ];
        if proto == "anthropic" {
            hdr.push(("anthropic-version", "2023-06-01".into()));
            if let Some(s) = &target.secret {
                hdr.push(("x-api-key", s.clone()));
            }
        } else if let Some(s) = &target.secret {
            hdr.push(("Authorization", format!("Bearer {s}")));
        }
        let refs: Vec<(&str, &str)> = hdr.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let policy = Policy {
            allow_local: target.allow_local,
            private_only: target.secret.is_none(),
        };
        let limits = Limits {
            timeout: left.min(Duration::from_secs(90)),
            max_body: 4 * 1024 * 1024,
        };
        let payload = req.to_string();
        if let Ok(mut f) = g.flow.lock() {
            f.attempts = f.attempts.saturating_add(1);
        }
        let url = url_for(target);
        let outcome = tokio::select! {
            () = g.cancelled() => return reply(499, "EXECUTION_CANCELLED", "The execution was cancelled."),
            r = hub.net.request_limited("POST", &url, &refs, Some(payload.as_bytes()), policy, limits) => r,
        };
        let failure = match outcome {
            Ok(r) if (200..300).contains(&r.status) => {
                let parsed = if stream {
                    crate::integrations::infer::parse_stream(proto, &r.body)
                } else {
                    crate::integrations::infer::parse_json(proto, &r.body)
                };
                let (i, o, model) = parsed.as_ref().map_or_else(
                    |_| (None, None, target.model.clone()),
                    |p| {
                        (
                            p.input_tokens,
                            p.output_tokens,
                            if p.model.is_empty() {
                                target.model.clone()
                            } else {
                                p.model.clone()
                            },
                        )
                    },
                );
                let _ = CrewExecRepository::add_usage(
                    &hub.pool,
                    &g.exec_id,
                    &Usage {
                        brain_integration_id: target.integration_id.clone(),
                        provider: target.kind.clone(),
                        model: target.model.clone(),
                        input_tokens: i,
                        output_tokens: o,
                        fallback: which == Which::Fallback,
                    },
                )
                .await;
                event(hub, g, "provider_request", json!({"brain_integration_id":target.integration_id,"model":target.model,"reported_model":model,"fallback":which==Which::Fallback,
                    "usage": if i.is_some()||o.is_some() {"measured"} else {"unavailable"}})).await;
                let ct = if stream {
                    "text/event-stream"
                } else {
                    "application/json"
                };
                return (StatusCode::OK, [(header::CONTENT_TYPE, ct)], r.body).into_response();
            }
            Ok(r) => (
                FailureClass::from_http(r.status, r.retry_after.map(Duration::from_secs))
                    .unwrap_or(FailureClass::InvalidRequest),
                Some(r.status),
            ),
            Err(e) => (
                if matches!(
                    e,
                    OutError::Timeout
                        | OutError::TlsTimeout
                        | OutError::HeaderTimeout
                        | OutError::BodyTimeout
                ) {
                    FailureClass::Timeout
                } else {
                    FailureClass::ConnectionFailure
                },
                None,
            ),
        };
        let (class, status) = failure;
        let _ = CrewExecRepository::note_failed_request(&hub.pool, &g.exec_id).await;
        event(hub, g, "provider_request_failed", json!({"brain_integration_id":target.integration_id,"model":target.model,"class":class_name(class),"http_status":status,"fallback":which==Which::Fallback})).await;
        // Policy decision: explicit fallback pair only; request-level continuation replays the Engine's own state.
        let fb_ok =
            g.fallback.as_ref().is_some_and(|f| f.protocol == proto) && exec.fallback_enabled && {
                g.flow
                    .lock()
                    .is_ok_and(|f| f.fallbacks < exec.max_fallbacks)
            };
        let budget_ok = exec.provider_requests + 1 < exec.max_requests && used < exec.max_tokens;
        let decision = decide(&Situation {
            failed: which,
            class,
            progress: tool_progress,
            attempts,
            primary_retries: retries,
            fallback_enabled: exec.fallback_enabled,
            fallback_target_valid: fb_ok,
            budget_allows: budget_ok,
            verified_continuation: true,
        });
        event(
            hub,
            g,
            "fallback_evaluated",
            json!({"class":class_name(class),"decision":format!("{decision:?}")}),
        )
        .await;
        match decision {
            Decision::RetryPrimary { after } => {
                if let Ok(mut f) = g.flow.lock() {
                    f.primary_retries += 1;
                }
                tokio::select! {
                    () = g.cancelled() => return reply(499, "EXECUTION_CANCELLED", "The execution was cancelled."),
                    () = tokio::time::sleep(after.min(left)) => {}
                }
            }
            Decision::SwitchToFallback => {
                if let Ok(mut f) = g.flow.lock() {
                    f.on_fallback = true;
                    f.fallbacks += 1;
                }
                if let Some(fb) = &g.fallback {
                    event(hub, g, "fallback_activated", json!({"from_brain_integration_id":g.primary.integration_id,"to_brain_integration_id":fb.integration_id,"to_model":fb.model})).await;
                }
            }
            Decision::Stop(stop) => {
                let code = match stop {
                    Stop::Cancelled => "CANCELLED",
                    Stop::BudgetExhausted => "BUDGET_EXCEEDED",
                    Stop::FallbackFailed => "FALLBACK_FAILED",
                    Stop::AttemptsExhausted => "ATTEMPTS_EXHAUSTED",
                    Stop::FallbackUnavailable | Stop::NotEligible => "BRAIN_REQUEST_FAILED",
                };
                if let Ok(mut f) = g.flow.lock() {
                    f.stop = Some(code);
                }
                if stop == Stop::FallbackFailed {
                    event(
                        hub,
                        g,
                        "fallback_failed",
                        json!({"class":class_name(class)}),
                    )
                    .await;
                }
                return reply(
                    502,
                    code,
                    "The assigned Brain could not complete the request.",
                );
            }
            Decision::PauseForRecovery => {
                if let Ok(mut f) = g.flow.lock() {
                    f.stop = Some("SAFE_CONTINUATION_UNAVAILABLE");
                }
                return reply(
                    502,
                    "SAFE_CONTINUATION_UNAVAILABLE",
                    "Safe continuation cannot be guaranteed; manual intervention is required.",
                );
            }
        }
    }
}
