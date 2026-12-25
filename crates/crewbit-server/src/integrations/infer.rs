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
}
/// Error code plus the provider's `Retry-After` seconds when it rate-limited us.
pub type Failure = (&'static str, Option<u64>);

pub fn protocol(i: &Input) -> &str {
    match i.kind.as_str() {
        "anthropic" => "anthropic",
        "openai" => "openai",
        _ => i.config["protocol"].as_str().unwrap_or("openai"),
    }
}

/// Model to use: explicit request, the owner's default, then the first discovered or manual model.
pub fn pick_model(i: &Input, requested: Option<&str>, discovered: &[String]) -> Option<String> {
    requested
        .map(str::to_owned)
        .or_else(|| i.config["default_model"].as_str().map(str::to_owned))
        .or_else(|| discovered.first().cloned())
        .or_else(|| {
            i.config["models"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|m| m.as_str().map(str::to_owned))
        })
        .filter(|m| !m.trim().is_empty())
}

fn endpoint(base: &str, proto: &str) -> String {
    let base = base.trim_end_matches('/');
    match proto {
        "anthropic" if base.ends_with("/v1") => format!("{base}/messages"),
        "anthropic" => format!("{base}/v1/messages"),
        _ if base.ends_with("/v1") => format!("{base}/chat/completions"),
        _ => format!("{base}/v1/chat/completions"),
    }
}

fn request_body(proto: &str, model: &str, prompt: &str, max_tokens: u32, stream: bool) -> Value {
    if proto == "anthropic" {
        json!({"model": model, "max_tokens": max_tokens, "stream": stream,
            "messages": [{"role": "user", "content": prompt}]})
    } else {
        let mut b = json!({"model": model, "max_tokens": max_tokens, "stream": stream,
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
    let body = request_body(proto, model, prompt, max_tokens, stream).to_string();
    let started = Instant::now();
    let res = i
        .net
        .request_limited(
            "POST",
            &url,
            &refs(&headers),
            Some(body.as_bytes()),
            i.policy(),
            Limits::INFERENCE,
        )
        .await
        .map_err(|e: OutError| (e.code(), None))?;
    classify(res.status, res.retry_after)?;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut reply = if stream {
        parse_stream(proto, &res.body)
    } else {
        parse_json(proto, &res.body)
    }
    .ok_or(("BAD_RESPONSE", None))?;
    reply.streamed = stream;
    reply.latency_ms = latency_ms;
    if reply.model.is_empty() {
        model.clone_into(&mut reply.model);
    }
    if reply.text.trim().is_empty() {
        return Err(("EMPTY_COMPLETION", None));
    }
    Ok(reply)
}

const fn classify(status: u16, retry_after: Option<u64>) -> Result<(), Failure> {
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(("AUTH_FAILED", None)),
        404 => Err(("MODEL_OR_ENDPOINT_NOT_FOUND", None)),
        408 | 504 => Err(("ENDPOINT_TIMEOUT", None)),
        429 => Err(("RATE_LIMITED", retry_after)),
        400 | 422 => Err(("PROVIDER_REJECTED_REQUEST", None)),
        500..=599 => Err(("PROVIDER_ERROR", None)),
        _ => Err(("HTTP_ERROR", None)),
    }
}

fn cap(s: &str) -> String {
    s.chars().take(4000).collect()
}

fn parse_json(proto: &str, body: &[u8]) -> Option<Reply> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let (text, input, output, stop) = if proto == "anthropic" {
        let text: String = v["content"]
            .as_array()?
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect();
        (
            text,
            v["usage"]["input_tokens"].as_u64(),
            v["usage"]["output_tokens"].as_u64(),
            v["stop_reason"].as_str(),
        )
    } else {
        let c = v["choices"].get(0)?;
        (
            c["message"]["content"].as_str().unwrap_or("").to_owned(),
            v["usage"]["prompt_tokens"].as_u64(),
            v["usage"]["completion_tokens"].as_u64(),
            c["finish_reason"].as_str(),
        )
    };
    Some(Reply {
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
    })
}

/// Parses a buffered server-sent-event body: text deltas are concatenated, usage and stop reason collected.
fn parse_stream(proto: &str, body: &[u8]) -> Option<Reply> {
    let text = std::str::from_utf8(body).ok()?;
    let mut r = Reply {
        text: String::new(),
        model: String::new(),
        input_tokens: None,
        output_tokens: None,
        stop_reason: None,
        streamed: true,
        latency_ms: 0,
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
                Some("content_block_delta") => {
                    r.text.push_str(v["delta"]["text"].as_str().unwrap_or(""));
                }
                Some("message_delta") => {
                    r.output_tokens = v["usage"]["output_tokens"].as_u64().or(r.output_tokens);
                    if let Some(s) = v["delta"]["stop_reason"].as_str() {
                        r.stop_reason = Some(s.to_owned());
                    }
                }
                Some("error") => return None,
                _ => {}
            }
        } else {
            if let Some(c) = v["choices"].get(0) {
                r.text
                    .push_str(c["delta"]["content"].as_str().unwrap_or(""));
                if let Some(f) = c["finish_reason"].as_str() {
                    r.stop_reason = Some(f.to_owned());
                }
            }
            if v["usage"].is_object() {
                r.input_tokens = v["usage"]["prompt_tokens"].as_u64().or(r.input_tokens);
                r.output_tokens = v["usage"]["completion_tokens"].as_u64().or(r.output_tokens);
            }
        }
    }
    r.text = cap(&r.text);
    (events > 0).then_some(r)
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
        assert!(parse_stream("anthropic", b"data: {\"type\":\"error\"}\n").is_none());
        assert!(parse_json("openai", b"not json").is_none());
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
        assert_eq!(classify(401, None), Err(("AUTH_FAILED", None)));
        assert_eq!(classify(429, Some(7)), Err(("RATE_LIMITED", Some(7))));
        assert_eq!(classify(503, None), Err(("PROVIDER_ERROR", None)));
        assert!(classify(200, None).is_ok());
        let b = request_body("openai", "m", "p", 8, true);
        assert_eq!(b["stream_options"]["include_usage"], true);
        assert!(
            request_body("anthropic", "m", "p", 8, false)
                .get("stream_options")
                .is_none()
        );
    }
}
