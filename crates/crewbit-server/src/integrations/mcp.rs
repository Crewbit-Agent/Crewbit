//! MCP tool invocation over the streamable-HTTP transport (T20).
//!
//! Every call performs the protocol handshake itself (initialize, `notifications/initialized`), so no session
//! state is kept in Crewbit. Calls are owner-confirmed and limited to tools the owner allow-listed on the
//! instance; the tool must also be advertised by the server. stdio transports are intentionally unsupported:
//! the owner UI never launches arbitrary executables.
use super::probe::{Input, bearer, refs, rpc, rpc_result};
use crate::outbound::Limits;
use serde_json::{Value, json};
use std::time::Duration;

const LIMITS: Limits = Limits {
    timeout: Duration::from_secs(30),
    max_body: 1024 * 1024,
};
const MAX_ARGS: usize = 16 * 1024;
const MAX_TEXT: usize = 64 * 1024;

/// Is `tool` permitted by the instance's allow-list? An empty or absent list permits nothing.
pub fn permitted(config: &Value, tool: &str) -> bool {
    config["allowed_tools"]
        .as_array()
        .is_some_and(|a| a.iter().any(|t| t == tool))
}

fn headers(i: &Input, session: Option<&str>) -> Vec<(&'static str, String)> {
    let mut h = vec![
        ("Content-Type", "application/json".to_owned()),
        ("Accept", "application/json, text/event-stream".to_owned()),
    ];
    h.extend(bearer(i.secret.as_deref()));
    if let Some(s) = session {
        h.push(("Mcp-Session-Id", s.to_owned()));
    }
    h
}

const fn status_error(status: u16) -> &'static str {
    match status {
        401 | 403 => "AUTH_FAILED",
        404 => "TOOL_OR_ENDPOINT_NOT_FOUND",
        429 => "RATE_LIMITED",
        500..=599 => "SERVER_ERROR",
        _ => "HTTP_ERROR",
    }
}

/// Invokes one allow-listed tool and returns a bounded, text-only rendering of its result.
///
/// # Errors
/// A stable error code: not permitted, unknown tool, transport or protocol failure, or a JSON-RPC error.
pub async fn call(i: &Input, tool: &str, arguments: &Value) -> Result<Value, &'static str> {
    if !permitted(&i.config, tool) {
        return Err("TOOL_NOT_ALLOWED");
    }
    if arguments.to_string().len() > MAX_ARGS || !(arguments.is_object() || arguments.is_null()) {
        return Err("INVALID_ARGUMENTS");
    }
    let url = i.config["url"].as_str().unwrap_or("");
    let policy = i.policy();
    let init = rpc(
        1,
        "initialize",
        &json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "crewbit", "version": "0.1"}}),
    );
    let h = headers(i, None);
    let first = i
        .net
        .request_limited("POST", url, &refs(&h), Some(&init), policy, LIMITS)
        .await
        .map_err(crate::outbound::OutError::code)?;
    if first.status != 200 {
        return Err(status_error(first.status));
    }
    rpc_result(&first.body).ok_or("BAD_RESPONSE")?;
    let session = first.session_id;
    let h = headers(i, session.as_deref());
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
    let _ = i
        .net
        .request_limited(
            "POST",
            url,
            &refs(&h),
            Some(note.as_bytes()),
            policy,
            LIMITS,
        )
        .await;
    // The tool must still be advertised by the server (an allow-list entry alone is not enough).
    let listed = i
        .net
        .request_limited(
            "POST",
            url,
            &refs(&h),
            Some(&rpc(2, "tools/list", &json!({}))),
            policy,
            LIMITS,
        )
        .await
        .map_err(crate::outbound::OutError::code)?;
    if listed.status != 200 {
        return Err(status_error(listed.status));
    }
    let advertised = rpc_result(&listed.body)
        .and_then(|v| v["tools"].as_array().cloned())
        .is_some_and(|a| a.iter().any(|t| t["name"] == tool));
    if !advertised {
        return Err("TOOL_NOT_ADVERTISED");
    }
    let params = json!({"name": tool, "arguments": if arguments.is_null() { json!({}) } else { arguments.clone() }});
    let res = i
        .net
        .request_limited(
            "POST",
            url,
            &refs(&h),
            Some(&rpc(3, "tools/call", &params)),
            policy,
            LIMITS,
        )
        .await
        .map_err(crate::outbound::OutError::code)?;
    if res.status != 200 {
        return Err(status_error(res.status));
    }
    shape(&res.body)
}

/// Reduces a `tools/call` reply to bounded text parts; JSON-RPC errors become a stable code.
fn shape(body: &[u8]) -> Result<Value, &'static str> {
    let text = std::str::from_utf8(body).map_err(|_| "BAD_RESPONSE")?;
    let raw = if text.trim_start().starts_with('{') {
        text.to_owned()
    } else {
        text.lines()
            .find_map(|l| l.strip_prefix("data:").map(|d| d.trim().to_owned()))
            .ok_or("BAD_RESPONSE")?
    };
    let v: Value = serde_json::from_str(&raw).map_err(|_| "BAD_RESPONSE")?;
    if v.get("error").is_some() {
        return Err("TOOL_PROTOCOL_ERROR");
    }
    let result = v.get("result").ok_or("BAD_RESPONSE")?;
    let mut budget = MAX_TEXT;
    let parts: Vec<Value> = result["content"].as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .take(20)
            .map(|c| match (c["type"].as_str(), c["text"].as_str()) {
                (Some("text"), Some(t)) => {
                    let t: String = t.chars().take(budget).collect();
                    budget = budget.saturating_sub(t.len());
                    json!({"type": "text", "text": t})
                }
                (kind, _) => {
                    json!({"type": kind.unwrap_or("unknown").chars().take(32).collect::<String>()})
                }
            })
            .collect()
    });
    Ok(json!({"is_error": result["isError"] == true, "content": parts}))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Pure logic only: allow-list enforcement and result shaping; no server is simulated.
    #[test]
    fn allow_list_is_default_deny_and_results_are_bounded() {
        assert!(!permitted(&json!({}), "x"));
        assert!(!permitted(&json!({"allowed_tools": []}), "x"));
        assert!(permitted(&json!({"allowed_tools": ["x"]}), "x"));
        assert!(!permitted(&json!({"allowed_tools": ["x"]}), "y"));
        let ok = shape(br#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"hi"},{"type":"image","data":"AAAA"}],"isError":false}}"#).unwrap();
        assert_eq!(ok["content"][0]["text"], "hi");
        assert_eq!(ok["content"][1], json!({"type": "image"}));
        assert_eq!(
            shape(br#"{"error":{"code":-1,"message":"leak"}}"#),
            Err("TOOL_PROTOCOL_ERROR")
        );
        let sse =
            shape(b"event: message\ndata: {\"result\":{\"content\":[],\"isError\":true}}\n\n")
                .unwrap();
        assert_eq!(sse["is_error"], true);
        assert_eq!(shape(b"nope"), Err("BAD_RESPONSE"));
    }
}
