//! Real model inference for the Anthropic-compatible, OpenAI-compatible and custom providers (T20).
//!
//! One bounded request per call, over the shared vetted client: non-streaming (single JSON reply) or streaming
//! (server-sent events, parsed for text deltas and usage). Nothing here runs unless the owner confirms the
//! (billable) action; probes never call it. Credentials only ever travel in the request headers.
use super::probe::{Input, bearer, refs};
use crate::outbound::{Limits, OutError};
use serde_json::{Value, json};
use std::time::Instant;

/// What the provider really answered.
#[derive(Debug)]
pub struct Reply {
    pub text: String,
    pub model: String,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub stop_reason: Option<String>,
    pub streamed: bool,
    pub latency_ms: u64,
    /// Safe, content-free facts about the reply (never the reasoning text itself).
    pub diag: Diag,
}
/// What the reply looked like, for the owner's diagnostics. No keys, no prompts, no reasoning content.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diag {
    pub status: u16,
    pub response_bytes: usize,
    pub finish_reason: Option<String>,
    pub content_present: bool,
    pub reasoning_present: bool,
    pub tool_calls: bool,
    pub reasoning_tokens: Option<u64>,
    pub max_tokens: u32,
    pub param: &'static str,
}
impl Diag {
    #[must_use]
    pub fn to_json(&self, model: &str) -> Value {
        json!({"http_status": self.status, "response_bytes": self.response_bytes, "finish_reason": self.finish_reason,
            "content_present": self.content_present, "reasoning_present": self.reasoning_present,
            "tool_calls": self.tool_calls, "reasoning_tokens": self.reasoning_tokens,
            "max_tokens": self.max_tokens, "token_parameter": self.param, "model": model})
    }
}
/// Verification prompt and the bounded output budget. A reasoning model may spend part of its budget before the
/// visible answer, so 16 tokens (the previous value) is too small; 512 is small, still bounded, and enough.
pub const VERIFY_PROMPT: &str = "Reply with exactly OK.";
pub const VERIFY_MAX_TOKENS: u32 = 512;
/// Error code, the provider's `Retry-After` seconds when it rate-limited us, and reply diagnostics when known.
pub type Failure = (&'static str, Option<u64>, Option<Diag>);

pub fn protocol(i: &Input) -> &str {
    match i.kind.as_str() {
        "anthropic" => "anthropic",
        "openai" => "openai",
        _ => i.config["protocol"].as_str().unwrap_or("openai"),
    }
}

/// Model to use: the explicit request, else the owner's configured default. Never an arbitrary discovered or
/// manual model: a billable request must name an unambiguous model.
pub fn pick_model(i: &Input, requested: Option<&str>) -> Option<String> {
    requested
        .map(str::to_owned)
        .or_else(|| i.config["default_model"].as_str().map(str::to_owned))
        .map(|m| m.trim().to_owned())
        .filter(|m| !m.is_empty())
}

pub(super) fn endpoint(base: &str, proto: &str) -> String {
    let base = base.trim_end_matches('/');
    match proto {
        "anthropic" if base.ends_with("/v1") => format!("{base}/messages"),
        "anthropic" => format!("{base}/v1/messages"),
        _ if base.ends_with("/v1") => format!("{base}/chat/completions"),
        _ => format!("{base}/v1/chat/completions"),
    }
}

/// `param` is the output-budget field: standard `max_tokens`, or `max_completion_tokens` for providers (newer
/// `OpenAI` models) that reject the former. Nothing else is sent: no reasoning or vendor parameters.
fn request_body_with(
    proto: &str,
    model: &str,
    prompt: &str,
    max_tokens: u32,
    stream: bool,
    param: &str,
) -> Value {
    if proto == "anthropic" {
        json!({"model": model, "max_tokens": max_tokens, "stream": stream,
            "messages": [{"role": "user", "content": prompt}]})
    } else {
        let mut b = json!({"model": model, param: max_tokens, "stream": stream,
            "messages": [{"role": "user", "content": prompt}]});
        if stream {
            b["stream_options"] = json!({"include_usage": true});
        }
        b
    }
}

/// Runs one real inference request.
///
/// # Errors
/// Returns a stable error code (and `Retry-After` for rate limits) when the provider cannot answer.
pub async fn complete(
    i: &Input,
    model: &str,
    prompt: &str,
    max_tokens: u32,
    stream: bool,
) -> Result<Reply, Failure> {
    let proto = protocol(i);
    let url = endpoint(i.config["base_url"].as_str().unwrap_or(""), proto);
    let mut headers = vec![
        ("Content-Type", "application/json".to_owned()),
        (
            "Accept",
            if stream {
                "text/event-stream"
            } else {
                "application/json"
            }
            .to_owned(),
        ),
    ];
    if proto == "anthropic" {
        headers.push(("anthropic-version", "2023-06-01".to_owned()));
        if let Some(s) = &i.secret {
            headers.push(("x-api-key", s.clone()));
        }
    } else {
        headers.extend(bearer(i.secret.as_deref()));
    }
    let started = Instant::now();
    let mut param = "max_tokens";
    let mut res = send(
        i, &url, &headers, proto, model, prompt, max_tokens, stream, param,
    )
    .await?;
    // Some OpenAI-compatible providers (newer OpenAI models) refuse `max_tokens`. A 400 is not billed, so one
    // corrected resend is safe; every other failure is final and never retried (billable).
    if proto != "anthropic"
        && res.status == 400
        && body_mentions(&res.body, "max_completion_tokens")
    {
        param = "max_completion_tokens";
        res = send(
            i, &url, &headers, proto, model, prompt, max_tokens, stream, param,
        )
        .await?;
    }
    let diag0 = Diag {
        status: res.status,
        response_bytes: res.body.len(),
        max_tokens,
        param,
        ..Diag::default()
    };
    classify(res.status, res.retry_after).map_err(|(code, retry, _)| {
        let code = if code == "PROVIDER_REJECTED_REQUEST" && body_mentions(&res.body, "unsupported")
        {
            "INFERENCE_UNSUPPORTED_PARAMETER"
        } else {
            code
        };
        (code, retry, Some(diag0.clone()))
    })?;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    if !stream && looks_like_stream(&res.body) {
        return Err(("INFERENCE_UNEXPECTED_STREAM", None, Some(diag0)));
    }
    let parsed = if stream {
        parse_stream(proto, &res.body)
    } else {
        parse_json(proto, &res.body)
    };
    let mut reply = match parsed {
        Ok(r) => r,
        Err(code) => return Err((code, None, Some(diag0))),
    };
    reply.streamed = stream;
    reply.latency_ms = latency_ms;
    reply.diag.status = diag0.status;
    reply.diag.response_bytes = diag0.response_bytes;
    reply.diag.max_tokens = max_tokens;
    reply.diag.param = param;
    if reply.model.is_empty() {
        model.clone_into(&mut reply.model);
    }
    if reply.text.trim().is_empty() {
        return Err((empty_reason(&reply), None, Some(reply.diag)));
    }
    Ok(reply)
}

#[allow(clippy::too_many_arguments)]
async fn send(
    i: &Input,
    url: &str,
    headers: &[(&'static str, String)],
    proto: &str,
    model: &str,
    prompt: &str,
    max_tokens: u32,
    stream: bool,
    param: &str,
) -> Result<crate::outbound::Response, Failure> {
    let body = request_body_with(proto, model, prompt, max_tokens, stream, param).to_string();
    i.net
        .request_limited(
            "POST",
            url,
            &refs(headers),
            Some(body.as_bytes()),
            i.policy(),
            Limits::INFERENCE,
        )
        .await
        .map_err(|e: OutError| (e.code(), None, None))
}

fn body_mentions(body: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(body)
        .to_ascii_lowercase()
        .contains(needle)
}
fn looks_like_stream(body: &[u8]) -> bool {
    let t = body.iter().skip_while(|b| b.is_ascii_whitespace());
    let head: Vec<u8> = t.take(6).copied().collect();
    head.starts_with(b"data:") || head.starts_with(b"event:")
}
/// Why a successful HTTP reply carried no usable text. Never "connected failed": the endpoint answered.
fn empty_reason(r: &Reply) -> &'static str {
    let limited = matches!(
        r.stop_reason.as_deref(),
        Some("length" | "max_tokens" | "max_output_tokens")
    );
    if limited {
        "INFERENCE_OUTPUT_LIMIT_REACHED"
    } else if r.diag.tool_calls {
        "INFERENCE_INVALID_RESPONSE"
    } else if r.diag.reasoning_present {
        "INFERENCE_REASONING_ONLY"
    } else {
        "INFERENCE_EMPTY_CONTENT"
    }
}

const fn classify(status: u16, retry_after: Option<u64>) -> Result<(), Failure> {
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(("AUTH_FAILED", None, None)),
        404 => Err(("MODEL_OR_ENDPOINT_NOT_FOUND", None, None)),
        408 | 504 => Err(("ENDPOINT_TIMEOUT", None, None)),
        429 => Err(("RATE_LIMITED", retry_after, None)),
        400 | 422 => Err(("PROVIDER_REJECTED_REQUEST", None, None)),
        500..=599 => Err(("PROVIDER_ERROR", None, None)),
        _ => Err(("HTTP_ERROR", None, None)),
    }
}

fn cap(s: &str) -> String {
    s.chars().take(4000).collect()
}

/// Visible text of an `OpenAI` `message.content`: a string, or an array of text parts. Null/absent is empty.
fn openai_text(content: &Value) -> String {
    match content {
        Value::String(t) => t.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| matches!(p["type"].as_str(), Some("text" | "output_text")))
            .filter_map(|p| p["text"].as_str())
            .collect(),
        _ => String::new(),
    }
}
fn non_empty(v: &Value) -> bool {
    match v {
        Value::String(t) => !t.trim().is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        _ => false,
    }
}

/// Parses one non-streaming reply. Errors are stable codes: a provider error object inside a 200 is
/// `INFERENCE_PROVIDER_ERROR`; anything that is not the documented shape is `INFERENCE_INVALID_RESPONSE`.
pub fn parse_json(proto: &str, body: &[u8]) -> Result<Reply, &'static str> {
    let v: Value = serde_json::from_slice(body).map_err(|_| "INFERENCE_INVALID_RESPONSE")?;
    if v["error"].is_object() || v["type"] == "error" {
        return Err("INFERENCE_PROVIDER_ERROR");
    }
    let mut diag = Diag::default();
    let (text, input, output, stop) = if proto == "anthropic" {
        let blocks = v["content"]
            .as_array()
            .ok_or("INFERENCE_INVALID_RESPONSE")?;
        let text: String = blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect();
        diag.reasoning_present = blocks
            .iter()
            .any(|b| matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking")));
        diag.tool_calls = blocks.iter().any(|b| b["type"] == "tool_use");
        (
            text,
            v["usage"]["input_tokens"].as_u64(),
            v["usage"]["output_tokens"].as_u64(),
            v["stop_reason"].as_str(),
        )
    } else {
        let c = v["choices"]
            .get(0)
            .filter(|c| c.is_object())
            .ok_or("INFERENCE_INVALID_RESPONSE")?;
        let m = &c["message"];
        diag.reasoning_present = non_empty(&m["reasoning_content"]) || non_empty(&m["reasoning"]);
        diag.tool_calls = non_empty(&m["tool_calls"]) || non_empty(&m["function_call"]);
        diag.reasoning_tokens =
            v["usage"]["completion_tokens_details"]["reasoning_tokens"].as_u64();
        (
            openai_text(&m["content"]),
            v["usage"]["prompt_tokens"].as_u64(),
            v["usage"]["completion_tokens"].as_u64(),
            c["finish_reason"].as_str(),
        )
    };
    diag.content_present = !text.trim().is_empty();
    diag.finish_reason = stop.map(str::to_owned);
    Ok(Reply {
        text: cap(&text),
        model: v["model"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(120)
            .collect(),
        input_tokens: input,
        output_tokens: output,
        stop_reason: stop.map(str::to_owned),
        streamed: false,
        latency_ms: 0,
        diag,
    })
}

/// Parses a buffered server-sent-event body: text deltas are concatenated, usage and stop reason collected.
pub fn parse_stream(proto: &str, body: &[u8]) -> Result<Reply, &'static str> {
    let text = std::str::from_utf8(body).map_err(|_| "INFERENCE_INVALID_RESPONSE")?;
    let mut r = Reply {
        text: String::new(),
        model: String::new(),
        input_tokens: None,
        output_tokens: None,
        stop_reason: None,
        streamed: true,
        latency_ms: 0,
        diag: Diag::default(),
    };
    let mut events = 0;
    for line in text.lines() {
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        if data == "[DONE]" || data.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        events += 1;
        if v["error"].is_object() {
            return Err("INFERENCE_PROVIDER_ERROR");
        }
        if let Some(m) = v["model"]
            .as_str()
            .or_else(|| v["message"]["model"].as_str())
        {
            r.model = m.chars().take(120).collect();
        }
        if proto == "anthropic" {
            match v["type"].as_str() {
                Some("message_start") => {
                    r.input_tokens = v["message"]["usage"]["input_tokens"]
                        .as_u64()
                        .or(r.input_tokens);
                }
                Some("content_block_start") => {
                    if matches!(
                        v["content_block"]["type"].as_str(),
                        Some("thinking" | "redacted_thinking")
                    ) {
                        r.diag.reasoning_present = true;
                    }
                    if v["content_block"]["type"] == "tool_use" {
                        r.diag.tool_calls = true;
                    }
                }
                Some("content_block_delta") => {
                    r.text.push_str(v["delta"]["text"].as_str().unwrap_or(""));
                    if v["delta"]["type"] == "thinking_delta" {
                        r.diag.reasoning_present = true;
                    }
                }
                Some("message_delta") => {
                    r.output_tokens = v["usage"]["output_tokens"].as_u64().or(r.output_tokens);
                    if let Some(s) = v["delta"]["stop_reason"].as_str() {
                        r.stop_reason = Some(s.to_owned());
                    }
                }
                Some("error") => return Err("INFERENCE_PROVIDER_ERROR"),
                _ => {}
            }
        } else {
            if let Some(c) = v["choices"].get(0) {
                r.text
                    .push_str(c["delta"]["content"].as_str().unwrap_or(""));
                if non_empty(&c["delta"]["reasoning_content"])
                    || non_empty(&c["delta"]["reasoning"])
                {
                    r.diag.reasoning_present = true;
                }
                if non_empty(&c["delta"]["tool_calls"]) {
                    r.diag.tool_calls = true;
                }
                if let Some(f) = c["finish_reason"].as_str() {
                    r.stop_reason = Some(f.to_owned());
                }
            }
            if v["usage"].is_object() {
                r.input_tokens = v["usage"]["prompt_tokens"].as_u64().or(r.input_tokens);
                r.output_tokens = v["usage"]["completion_tokens"].as_u64().or(r.output_tokens);
                r.diag.reasoning_tokens =
                    v["usage"]["completion_tokens_details"]["reasoning_tokens"]
                        .as_u64()
                        .or(r.diag.reasoning_tokens);
            }
        }
    }
    r.text = cap(&r.text);
    r.diag.content_present = !r.text.trim().is_empty();
    r.diag.finish_reason.clone_from(&r.stop_reason);
    if events > 0 {
        Ok(r)
    } else {
        Err("INFERENCE_INVALID_RESPONSE")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Pure parsing of documented wire formats: no service is simulated and nothing is claimed connected.
    #[test]
    fn documented_response_formats_are_parsed() {
        let r = parse_json("openai", br#"{"model":"m","choices":[{"message":{"content":"hi"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":1}}"#).unwrap();
        assert_eq!(
            (r.text.as_str(), r.input_tokens, r.output_tokens),
            ("hi", Some(3), Some(1))
        );
        let r = parse_json("anthropic", br#"{"model":"c","content":[{"type":"text","text":"a"},{"type":"text","text":"b"}],"usage":{"input_tokens":5,"output_tokens":2},"stop_reason":"end_turn"}"#).unwrap();
        assert_eq!(
            (r.text.as_str(), r.input_tokens, r.stop_reason.as_deref()),
            ("ab", Some(5), Some("end_turn"))
        );
        let s = parse_stream("openai", b"data: {\"choices\":[{\"delta\":{\"content\":\"he\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"llo\"},\"finish_reason\":\"stop\"}]}\n\ndata: {\"choices\":[],\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n").unwrap();
        assert_eq!(
            (s.text.as_str(), s.output_tokens, s.stop_reason.as_deref()),
            ("hello", Some(2), Some("stop"))
        );
        let s = parse_stream("anthropic", b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"c\",\"usage\":{\"input_tokens\":7}}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n\n").unwrap();
        assert_eq!(
            (s.text.as_str(), s.input_tokens, s.output_tokens),
            ("ok", Some(7), Some(4))
        );
        assert_eq!(
            parse_stream("anthropic", b"data: {\"type\":\"error\"}\n").unwrap_err(),
            "INFERENCE_PROVIDER_ERROR"
        );
        assert_eq!(
            parse_json("openai", b"not json").unwrap_err(),
            "INFERENCE_INVALID_RESPONSE"
        );
    }

    #[test]
    fn endpoints_errors_and_rate_limits() {
        assert_eq!(
            endpoint("https://h/v1", "openai"),
            "https://h/v1/chat/completions"
        );
        assert_eq!(
            endpoint("https://h", "openai"),
            "https://h/v1/chat/completions"
        );
        assert_eq!(
            endpoint("https://h/v1/", "anthropic"),
            "https://h/v1/messages"
        );
        assert_eq!(endpoint("https://h", "anthropic"), "https://h/v1/messages");
        assert_eq!(classify(401, None), Err(("AUTH_FAILED", None, None)));
        assert_eq!(classify(429, Some(7)), Err(("RATE_LIMITED", Some(7), None)));
        assert_eq!(classify(503, None), Err(("PROVIDER_ERROR", None, None)));
        assert!(classify(200, None).is_ok());
        let b = request_body_with("openai", "m", "p", 8, true, "max_tokens");
        assert_eq!(b["stream_options"]["include_usage"], true);
        assert!(
            request_body_with("anthropic", "m", "p", 8, false, "max_tokens")
                .get("stream_options")
                .is_none()
        );
    }

    // Wire shapes a reasoning model really produces; only parsing and classification are exercised here.
    #[test]
    fn empty_replies_are_classified_by_what_the_provider_actually_sent() {
        let reply = |b: &str| parse_json("openai", b.as_bytes()).unwrap();
        // budget exhausted while reasoning: no visible text, finish_reason length, reasoning present
        let r = reply(
            r#"{"model":"m","choices":[{"message":{"content":null,"reasoning_content":"thinking..."},"finish_reason":"length"}],"usage":{"prompt_tokens":9,"completion_tokens":16,"completion_tokens_details":{"reasoning_tokens":16}}}"#,
        );
        assert!(r.text.is_empty() && r.diag.reasoning_present && !r.diag.content_present);
        assert_eq!(r.diag.reasoning_tokens, Some(16));
        assert_eq!(empty_reason(&r), "INFERENCE_OUTPUT_LIMIT_REACHED");
        // finished normally but only reasoning came back
        let r = reply(
            r#"{"choices":[{"message":{"content":"","reasoning":"x"},"finish_reason":"stop"}]}"#,
        );
        assert_eq!(empty_reason(&r), "INFERENCE_REASONING_ONLY");
        // plain empty answer
        let r = reply(r#"{"choices":[{"message":{"content":""},"finish_reason":"stop"}]}"#);
        assert_eq!(empty_reason(&r), "INFERENCE_EMPTY_CONTENT");
        // tool call only
        let r = reply(
            r#"{"choices":[{"message":{"content":null,"tool_calls":[{"id":"1"}]},"finish_reason":"tool_calls"}]}"#,
        );
        assert_eq!(empty_reason(&r), "INFERENCE_INVALID_RESPONSE");
        // structured text parts are real text
        let r = reply(
            r#"{"choices":[{"message":{"content":[{"type":"text","text":"OK"}]},"finish_reason":"stop"}]}"#,
        );
        assert_eq!(r.text, "OK");
        // shapes that are not a completion
        assert_eq!(
            parse_json("openai", br#"{"error":{"message":"x"}}"#).unwrap_err(),
            "INFERENCE_PROVIDER_ERROR"
        );
        assert_eq!(
            parse_json("openai", br#"{"choices":[]}"#).unwrap_err(),
            "INFERENCE_INVALID_RESPONSE"
        );
        assert_eq!(
            parse_json("openai", br#"{"id":"x"}"#).unwrap_err(),
            "INFERENCE_INVALID_RESPONSE"
        );
        assert!(looks_like_stream(b"\n data: {}"));
        assert!(!looks_like_stream(b"{\"choices\":[]}"));
        // Anthropic content blocks are handled by their own rules
        let r = parse_json("anthropic", br#"{"content":[{"type":"thinking","thinking":"..."}],"stop_reason":"max_tokens","usage":{"input_tokens":3,"output_tokens":512}}"#).unwrap();
        assert!(r.diag.reasoning_present && r.text.is_empty());
        assert_eq!(empty_reason(&r), "INFERENCE_OUTPUT_LIMIT_REACHED");
        let r = parse_json("anthropic", br#"{"content":[{"type":"thinking","thinking":"."},{"type":"text","text":"OK"}],"stop_reason":"end_turn"}"#).unwrap();
        assert_eq!(r.text, "OK");
    }

    #[test]
    fn budget_and_parameter_name() {
        assert_eq!(VERIFY_PROMPT, "Reply with exactly OK.");
        assert!((256..=1024).contains(&VERIFY_MAX_TOKENS));
        let b = request_body_with("openai", "m", "p", 512, false, "max_completion_tokens");
        assert_eq!(b["max_completion_tokens"], 512);
        assert!(b.get("max_tokens").is_none());
        // no reasoning or vendor parameters are ever added
        assert_eq!(b.as_object().unwrap().len(), 4);
    }

    #[test]
    fn equivalent_base_urls_resolve_to_the_same_endpoints_without_doubling_v1() {
        for base in [
            "https://r.example",
            "https://r.example/",
            "https://r.example/v1",
            "https://r.example/v1/",
        ] {
            assert_eq!(
                endpoint(base, "anthropic"),
                "https://r.example/v1/messages",
                "{base}"
            );
            assert_eq!(
                endpoint(base, "openai"),
                "https://r.example/v1/chat/completions",
                "{base}"
            );
        }
        // gateway path prefixes are kept, never stripped
        assert_eq!(
            endpoint("https://r.example/anthropic", "anthropic"),
            "https://r.example/anthropic/v1/messages"
        );
        assert_eq!(
            endpoint("https://r.example/gw/v1/", "openai"),
            "https://r.example/gw/v1/chat/completions"
        );
        assert!(!endpoint("https://r.example/v1/", "anthropic").contains("/v1/v1"));
    }
}
