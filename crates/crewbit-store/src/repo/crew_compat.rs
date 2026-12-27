//! Engine ↔ Brain compatibility registry (#186).
//!
//! The table records what each Engine documents (or what its own binary exposes) for pointing it at a Brain chosen by
//! Crewbit. `Compatible` is reserved for combinations proven by an actual Crewbit-managed execution; nothing has
//! produced that evidence yet, so documented-possible pairs are `Unverified` and documented-impossible pairs are
//! `Incompatible`. Never extend this table from assumptions: add an entry only from an official document or an
//! observed capability, and mark it verified only with execution evidence.

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Compat {
    /// `compatible`, `incompatible`, `unverified` or `unavailable`.
    pub state: &'static str,
    pub code: &'static str,
}

/// Wire protocol a Brain instance speaks: `openai` or `anthropic`.
#[must_use]
pub fn protocol_of(kind: &str, config_json: &str) -> Option<&'static str> {
    match kind {
        "openai" => Some("openai"),
        "anthropic" => Some("anthropic"),
        "custom-model" => match serde_json::from_str::<serde_json::Value>(config_json)
            .ok()?
            .get("protocol")?
            .as_str()?
        {
            "openai" => Some("openai"),
            "anthropic" => Some("anthropic"),
            _ => None,
        },
        _ => None,
    }
}

/// `verified` is true only when an execution through this exact Engine/protocol pair has been observed.
#[must_use]
pub fn evaluate(engine_kind: &str, brain_protocol: Option<&str>, verified: bool) -> Compat {
    let Some(p) = brain_protocol else {
        return Compat {
            state: "unavailable",
            code: "BRAIN_PROTOCOL_UNKNOWN",
        };
    };
    let (state, code) = match (engine_kind, p) {
        // Claude Code (documented): Anthropic Messages endpoint and token configured through the environment.
        ("claude_code", "anthropic") => ("unverified", "OVERRIDE_DOCUMENTED"),
        // Codex (observed in the CLI): `-c model_providers.<id>.{base_url,env_key,wire_api}`, OpenAI wire formats only.
        // OpenCode (observed in the binary): inline config (`OPENCODE_CONFIG_CONTENT`) with custom provider definitions.
        ("codex", "openai") | ("open_code", _) => ("unverified", "OVERRIDE_OBSERVED"),
        ("claude_code" | "codex", _) => ("incompatible", "PROTOCOL_UNSUPPORTED"),
        // Any other Engine (no installed build or published contract was available to audit).
        _ => ("unverified", "OVERRIDE_UNDOCUMENTED"),
    };
    if verified && state == "unverified" {
        return Compat {
            state: "compatible",
            code: "EXECUTION_VERIFIED",
        };
    }
    Compat { state, code }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocols_and_matrix() {
        assert_eq!(protocol_of("openai", "{}"), Some("openai"));
        assert_eq!(
            protocol_of("custom-model", r#"{"protocol":"anthropic"}"#),
            Some("anthropic")
        );
        assert_eq!(protocol_of("custom-model", "{}"), None);
        assert_eq!(
            evaluate("codex", Some("anthropic"), false).state,
            "incompatible"
        );
        assert_eq!(
            evaluate("claude_code", Some("openai"), false).state,
            "incompatible"
        );
        assert_eq!(
            evaluate("open_code", Some("openai"), false).state,
            "unverified"
        );
        assert_eq!(
            evaluate("open_code", Some("openai"), true).state,
            "compatible"
        );
        assert_eq!(
            evaluate("codex", Some("anthropic"), true).state,
            "incompatible"
        );
        assert_eq!(evaluate("open_code", None, false).state, "unavailable");
        assert_eq!(
            evaluate("adapter", Some("openai"), false).code,
            "OVERRIDE_UNDOCUMENTED"
        );
    }
}
