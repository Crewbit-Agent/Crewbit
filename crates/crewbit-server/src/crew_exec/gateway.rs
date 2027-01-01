//! Brain Gateway: loopback-only, execution-scoped inference endpoint (#186).
//!
//! An Engine is configured with `base = {gateway_base}`, `api key = <execution token>` and the alias model. Every request
//! is authenticated by that token, pinned to the *assigned* Brain integration and Model (anything else is refused),
//! forwarded with the vaulted credential, accounted cumulatively against the execution's limits, and, only when the
//! owner enabled it, re-sent to the explicit fallback pair under `crewbit_core::fallback::decide`. The Gateway never
//! selects another Engine, Brain, provider, Model, key or subscription, and never returns a credential.
//!
//! Replies are streamed through without buffering (bounded reads, the consumer's pace is the backpressure). The body is
//! forwarded byte for byte, so SSE framing, tool-call identifiers/arguments and error events reach the Engine unchanged;
//! the Gateway only *reads* it to extract the provider-reported usage. A failure before the first byte may be retried or
//! sent to the explicit fallback; a failure after bytes were delivered ends the stream and is never replayed.
use super::{ALIAS_MODEL, Grant, Hub, Target};
use crate::outbound::{Body, OutError, Policy, StreamLimits};
use axum::Router;
use axum::body::{Body as HttpBody, Bytes};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use crewbit_core::fallback::{
    Decision, FailureClass, Progress, Situation, Stop, Target as Which, decide,
};
use crewbit_store::repo::crew_exec::Usage;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

/// Longest single SSE line / whole JSON reply the usage scanner will look at (usage is "unavailable" beyond it).
const SCAN_LINE: usize = 64 * 1024;
const SCAN_JSON: usize = 2 * 1024 * 1024;
/// Total bytes of one streamed reply (bounded; a longer reply is cut and reported, never buffered).
const MAX_STREAM: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Api {
    Chat,
    Responses,
    Messages,
}
impl Api {
    const fn proto(self) -> &'static str {
        match self {
            Self::Chat | Self::Responses => "openai",
            Self::Messages => "anthropic",
        }
    }
    fn url(self, t: &Target) -> String {
        let b = t.base_url.as_str();
        let v1 = b.ends_with("/v1");
        let tail = match self {
            Self::Chat => "chat/completions",
            Self::Responses => "responses",
            Self::Messages => "messages",
        };
        if v1 {
            format!("{b}/{tail}")
        } else {
            format!("{b}/v1/{tail}")
        }
    }
}

pub fn routes(hub: Arc<Hub>) -> Router {
    Router::new()
        .route("/gateway/v1/chat/completions", post(chat))
        .route("/gateway/v1/responses", post(responses))
        .route("/gateway/v1/messages", post(messages))
        .route("/gateway/v1/mcp", post(mcp).get(mcp_get))
        .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024))
        .with_state(hub)
}

async fn chat(
    State(h): State<Arc<Hub>>,
    ConnectInfo(p): ConnectInfo<SocketAddr>,
    hd: HeaderMap,
    b: Bytes,
) -> Response {
    serve(&h, p, &hd, &b, Api::Chat).await
}
async fn responses(
    State(h): State<Arc<Hub>>,
    ConnectInfo(p): ConnectInfo<SocketAddr>,
    hd: HeaderMap,
    b: Bytes,
) -> Response {
    serve(&h, p, &hd, &b, Api::Responses).await
}
async fn messages(
    State(h): State<Arc<Hub>>,
    ConnectInfo(p): ConnectInfo<SocketAddr>,
    hd: HeaderMap,
    b: Bytes,
) -> Response {
    serve(&h, p, &hd, &b, Api::Messages).await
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
    api: Api,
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
    proxy(hub, &grant, api, req).await
}

async fn event(hub: &Hub, g: &Grant, kind: &'static str, detail: Value) {
    let _ = g.ledger.event(&hub.pool, &g.exec_id, kind, &detail).await;
}

fn has_tool_results(req: &Value) -> bool {
    let chat = req["messages"].as_array().is_some_and(|m| {
        m.iter().any(|x| {
            x["role"] == "tool"
                || x["content"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(|b| b["type"] == "tool_result"))
        })
    });
    let responses = req["input"].as_array().is_some_and(|m| {
        m.iter()
            .any(|x| x["type"] == "function_call_output" || x["type"] == "function_call")
    });
    chat || responses
}

/// Invalid requests in a row after which the Gateway stops forwarding.
const MAX_REJECTED: u8 = 3;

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

/// Reads provider-reported usage out of a reply without keeping the reply: SSE is scanned line by line, a JSON reply
/// is kept (bounded) and parsed once at the end. Anything oversized simply leaves usage "unavailable".
struct UsageScan {
    sse: bool,
    line: Vec<u8>,
    skipping: bool,
    whole: Vec<u8>,
    input: Option<u64>,
    output: Option<u64>,
}
impl UsageScan {
    const fn new(sse: bool) -> Self {
        Self {
            sse,
            line: Vec::new(),
            skipping: false,
            whole: Vec::new(),
            input: None,
            output: None,
        }
    }
    fn absorb(&mut self, v: &Value) {
        for u in [&v["usage"], &v["response"]["usage"], &v["message"]["usage"]] {
            if let Some(n) = u["prompt_tokens"]
                .as_u64()
                .or_else(|| u["input_tokens"].as_u64())
            {
                self.input = Some(n);
            }
            if let Some(n) = u["completion_tokens"]
                .as_u64()
                .or_else(|| u["output_tokens"].as_u64())
            {
                self.output = Some(n);
            }
        }
    }
    fn feed(&mut self, bytes: &[u8]) {
        if !self.sse {
            if self.whole.len() + bytes.len() <= SCAN_JSON {
                self.whole.extend_from_slice(bytes);
            }
            return;
        }
        for &b in bytes {
            if b == b'\n' {
                if !self.skipping {
                    let line = std::mem::take(&mut self.line);
                    if let Some(data) = line.strip_prefix(b"data:")
                        && let Ok(v) = serde_json::from_slice::<Value>(data.trim_ascii())
                    {
                        self.absorb(&v);
                    }
                }
                self.line.clear();
                self.skipping = false;
            } else if !self.skipping {
                if self.line.len() >= SCAN_LINE {
                    self.skipping = true;
                    self.line.clear();
                } else {
                    self.line.push(b);
                }
            }
        }
    }
    fn finish(mut self) -> (Option<u64>, Option<u64>) {
        if !self.sse
            && let Ok(v) = serde_json::from_slice::<Value>(&self.whole)
        {
            self.absorb(&v);
        }
        (self.input, self.output)
    }
}

/// Accounting that must happen exactly once per forwarded reply, however the stream ends (finished, upstream
/// failure, cancelled, or the Engine hanging up).
struct Settle {
    hub: Arc<Hub>,
    g: Arc<Grant>,
    brain: String,
    kind: String,
    model: String,
    fallback: bool,
    scan: Option<UsageScan>,
}
impl Settle {
    async fn run(mut self, how: &'static str) {
        let (i, o) = self.scan.take().map_or((None, None), UsageScan::finish);
        let _ = self
            .g
            .ledger
            .add_usage(
                &self.hub.pool,
                &self.g.exec_id,
                &Usage {
                    brain_integration_id: self.brain.clone(),
                    provider: self.kind.clone(),
                    model: self.model.clone(),
                    input_tokens: i,
                    output_tokens: o,
                    fallback: self.fallback,
                },
            )
            .await;
        event(
            &self.hub,
            &self.g,
            "provider_request",
            json!({"brain_integration_id":self.brain,"model":self.model,"fallback":self.fallback,
            "usage": if i.is_some() || o.is_some() {"measured"} else {"unavailable"}, "end": how}),
        )
        .await;
        if how == "interrupted"
            && let Ok(mut f) = self.g.flow.lock()
        {
            f.stop.get_or_insert("SAFE_CONTINUATION_UNAVAILABLE");
        }
        self.g.finishing.fetch_sub(1, SeqCst);
        self.g.settling.fetch_sub(1, SeqCst);
    }
    /// Account in the background: the Engine may hang up at any moment, which must not cancel the accounting.
    fn spawn(self, how: &'static str) {
        self.g.finishing.fetch_add(1, SeqCst);
        tokio::spawn(self.run(how));
    }
}

struct Pump {
    body: Body,
    settle: Option<Settle>,
    g: Arc<Grant>,
}
impl Drop for Pump {
    fn drop(&mut self) {
        // The Engine hung up (or the server is shutting down) before the stream ended: still account what was used.
        if let Some(s) = self.settle.take() {
            s.spawn("client_closed");
        }
    }
}

fn pump_stream(p: Pump) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> {
    futures_util::stream::unfold(Some(p), |st| async move {
        let mut p = st?;
        let next = tokio::select! {
            () = p.g.cancelled() => Err(OutError::Unreachable),
            r = p.body.next() => r,
        };
        match next {
            Ok(Some(chunk)) => {
                if let Some(s) = p.settle.as_mut().and_then(|s| s.scan.as_mut()) {
                    s.feed(&chunk);
                }
                Some((Ok(Bytes::from(chunk)), Some(p)))
            }
            Ok(None) => {
                // Detached: the Engine may hang up at any moment and drop this future; accounting must still finish.
                if let Some(s) = p.settle.take() {
                    s.spawn("complete");
                }
                None
            }
            Err(_) => {
                if let Some(s) = p.settle.take() {
                    s.spawn("interrupted");
                }
                Some((Err(std::io::Error::other("brain stream interrupted")), None))
            }
        }
    })
}

#[allow(clippy::too_many_lines)]
async fn proxy(hub: &Arc<Hub>, g: &Arc<Grant>, api: Api, mut req: Value) -> Response {
    let proto = api.proto();
    let stream = req["stream"].as_bool().unwrap_or(false);
    let progress = if has_tool_results(&req) {
        Progress::AfterToolCalls
    } else {
        Progress::BeforeOutput
    };
    // Only the assigned models (or the alias) are acceptable; the Gateway rewrites to the active target's model.
    let asked = req["model"].as_str().unwrap_or(ALIAS_MODEL).to_owned();
    if !(asked == ALIAS_MODEL
        || asked == g.primary.model
        || g.fallback.as_ref().is_some_and(|f| f.model == asked))
    {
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
        let left = g
            .deadline
            .saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return reply(
                504,
                "EXECUTION_TIMEOUT",
                "The execution reached its time limit.",
            );
        }
        // A reply whose body just ended is still being accounted; the Engine's next request must see its usage.
        for _ in 0..100 {
            if g.finishing.load(SeqCst) == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let Ok(exec) = g.ledger.get(&hub.pool, &g.exec_id).await else {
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
        if exec.provider_requests + i64::try_from(g.settling.load(SeqCst)).unwrap_or(0)
            >= exec.max_requests
            || used >= exec.max_tokens
        {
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
        if let Some(code) = g.flow.lock().ok().and_then(|f| f.stop.filter(|_| f.halted)) {
            return reply(
                502,
                code,
                "The assigned Brain could not complete the request.",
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
        if api == Api::Chat && stream {
            req["stream_options"] = json!({"include_usage": true});
        }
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
        let limits = StreamLimits {
            head_timeout: left.min(Duration::from_secs(90)),
            deadline: tokio::time::Instant::now() + left,
            idle: Duration::from_secs(60),
            max_total: MAX_STREAM,
        };
        let payload = req.to_string();
        let url = api.url(target);
        if let Ok(mut f) = g.flow.lock() {
            f.attempts = f.attempts.saturating_add(1);
        }
        let outcome = tokio::select! {
            () = g.cancelled() => return reply(499, "EXECUTION_CANCELLED", "The execution was cancelled."),
            r = hub.net.request_stream("POST", &url, &refs, Some(payload.as_bytes()), policy, limits) => r,
        };
        let (class, status) = match outcome {
            Ok((head, body)) if (200..300).contains(&head.status) => {
                // an earlier refusal the Engine got past no longer explains how this execution ends
                if let Ok(mut f) = g.flow.lock()
                    && !f.halted
                {
                    f.stop = None;
                    f.rejected = 0;
                }
                let sse = head
                    .content_type
                    .to_ascii_lowercase()
                    .contains("text/event-stream");
                g.settling.fetch_add(1, SeqCst);
                let settle = Settle {
                    hub: hub.clone(),
                    g: g.clone(),
                    brain: target.integration_id.clone(),
                    kind: target.kind.clone(),
                    model: target.model.clone(),
                    fallback: which == Which::Fallback,
                    scan: Some(UsageScan::new(sse)),
                };
                let ct = if head.content_type.is_empty() {
                    "application/json".to_owned()
                } else {
                    head.content_type
                };
                let out = HttpBody::from_stream(pump_stream(Pump {
                    body,
                    settle: Some(settle),
                    g: g.clone(),
                }));
                return (
                    StatusCode::OK,
                    [
                        (header::CONTENT_TYPE, ct),
                        (header::CACHE_CONTROL, "no-cache".to_owned()),
                    ],
                    out,
                )
                    .into_response();
            }
            Ok((head, _)) => (
                FailureClass::from_http(head.status, head.retry_after.map(Duration::from_secs))
                    .unwrap_or(FailureClass::InvalidRequest),
                Some(head.status),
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
        let _ = g.ledger.note_failed_request(&hub.pool, &g.exec_id).await;
        event(hub, g, "provider_request_failed", json!({"brain_integration_id":target.integration_id,"model":target.model,"class":class_name(class),"http_status":status,"fallback":which==Which::Fallback})).await;
        // Policy decision: explicit fallback pair only. Nothing was delivered to the Engine yet, and the request carries
        // the Engine's complete conversation, so re-sending it is a verified continuation (nothing spliced or re-run).
        let fb_ok = g.fallback.as_ref().is_some_and(|f| f.protocol == proto)
            && exec.fallback_enabled
            && g.flow
                .lock()
                .is_ok_and(|f| f.fallbacks < exec.max_fallbacks);
        let budget_ok = exec.provider_requests + 1 < exec.max_requests && used < exec.max_tokens;
        let decision = decide(&Situation {
            failed: which,
            class,
            progress,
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
                    Stop::FallbackUnavailable | Stop::NotEligible => "BRAIN_REQUEST_FAILED",
                    Stop::AttemptsExhausted => "ATTEMPTS_EXHAUSTED",
                };
                if let Ok(mut f) = g.flow.lock() {
                    f.stop = Some(code);
                    // One malformed request says nothing about the provider (the Engine's next one may be fine);
                    // several in a row do.
                    let malformed = class_name(class) == "other";
                    f.rejected = f.rejected.saturating_add(u8::from(malformed));
                    f.halted = (!malformed || f.rejected >= MAX_REJECTED)
                        && !matches!(stop, Stop::Cancelled | Stop::BudgetExhausted);
                    if f.halted {
                        g.halt.notify_one();
                    }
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

async fn mcp_get() -> Response {
    reply(
        405,
        "METHOD_NOT_ALLOWED",
        "This MCP endpoint answers POST JSON-RPC only.",
    )
}

/// Minimal MCP (streamable HTTP, JSON replies) server exposing the Crew Member's authorised Crewbit tools.
async fn mcp(
    State(h): State<Arc<Hub>>,
    ConnectInfo(p): ConnectInfo<SocketAddr>,
    hd: HeaderMap,
    b: Bytes,
) -> Response {
    use super::tools;
    if !p.ip().is_loopback() {
        return reply(
            403,
            "GATEWAY_LOCAL_ONLY",
            "The Brain Gateway only accepts local connections.",
        );
    }
    let Some(grant) = bearer(&hd).and_then(|t| h.grant_for(&t)) else {
        return reply(
            401,
            "GATEWAY_UNAUTHORIZED",
            "Unknown or expired execution token.",
        );
    };
    let Ok(req) = serde_json::from_slice::<Value>(&b) else {
        return reply(400, "GATEWAY_BAD_REQUEST", "The request body must be JSON.");
    };
    if req.is_array() {
        return reply(
            400,
            "GATEWAY_BAD_REQUEST",
            "Batch requests are not supported.",
        );
    }
    let id = req.get("id").cloned();
    let method = req["method"].as_str().unwrap_or_default();
    let Some(id) = id else {
        // A notification (no id): acknowledged, nothing to answer.
        return StatusCode::ACCEPTED.into_response();
    };
    if matches!(method, "initialize" | "tools/list") {
        let _ = grant
            .ledger
            .event(
                &h.pool,
                &grant.exec_id,
                "mcp_request",
                &json!({"method": method}),
            )
            .await;
    }
    let result = match method {
        "initialize" => {
            json!({"protocolVersion": req["params"]["protocolVersion"].as_str().unwrap_or("2025-03-26"), "capabilities": {"tools": {}}, "serverInfo": {"name": "crewbit", "version": env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => tools::list(&h, &grant).await,
        "tools/call" => {
            let name = req["params"]["name"].as_str().unwrap_or_default();
            let visible = tools::visible(&h, &grant).await;
            let (is_err, v) = if visible.contains(&name) {
                tools::call(&h, &grant, name, &req["params"]["arguments"]).await
            } else {
                tools::call_refused(&h, &grant, name).await
            };
            json!({"content": [{"type": "text", "text": v.to_string()}], "isError": is_err})
        }
        _ => {
            let body = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}});
            return (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/json")],
                body.to_string(),
            )
                .into_response();
        }
    };
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
    )
        .into_response()
}
