//! Capability-based agent adapter registry.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterKind {
    Hermes,
    OpenCode,
    Codex,
    ClaudeCode,
    Custom,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterTransport {
    Cli,
    Api,
    Mcp,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentCapability {
    Coding,
    Review,
    Progress,
    Heartbeat,
    Cancel,
    Checkpoint,
    Resume,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterHealth {
    Unconfigured,
    Unknown,
    Healthy,
    Degraded,
    Unavailable,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterDescriptor {
    pub kind: AdapterKind,
    pub transport: AdapterTransport,
    pub enabled: bool,
    pub health: AdapterHealth,
    pub version: Option<String>,
    pub capabilities: Vec<AgentCapability>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRegistrySnapshot {
    pub manual_mode: bool,
    pub configured: Vec<AdapterDescriptor>,
    pub supported: Vec<AdapterDescriptor>,
}

/// Safe startup registry: no agent, credential, or gateway is required.
#[must_use]
pub fn manual_registry() -> AgentRegistrySnapshot {
    let capabilities = vec![
        AgentCapability::Coding,
        AgentCapability::Review,
        AgentCapability::Progress,
        AgentCapability::Heartbeat,
        AgentCapability::Cancel,
        AgentCapability::Checkpoint,
        AgentCapability::Resume,
    ];
    AgentRegistrySnapshot {
        manual_mode: true,
        configured: Vec::new(),
        supported: vec![
            AdapterDescriptor {
                kind: AdapterKind::Hermes,
                transport: AdapterTransport::Mcp,
                enabled: false,
                health: AdapterHealth::Unconfigured,
                version: None,
                capabilities: capabilities.clone(),
            },
            AdapterDescriptor {
                kind: AdapterKind::OpenCode,
                transport: AdapterTransport::Cli,
                enabled: false,
                health: AdapterHealth::Unconfigured,
                version: None,
                capabilities: capabilities.clone(),
            },
            AdapterDescriptor {
                kind: AdapterKind::Codex,
                transport: AdapterTransport::Cli,
                enabled: false,
                health: AdapterHealth::Unconfigured,
                version: None,
                capabilities: capabilities.clone(),
            },
            AdapterDescriptor {
                kind: AdapterKind::ClaudeCode,
                transport: AdapterTransport::Cli,
                enabled: false,
                health: AdapterHealth::Unconfigured,
                version: None,
                capabilities,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clean_startup_is_manual() {
        let s = manual_registry();
        assert!(s.manual_mode);
        assert_eq!(s.configured.len(), 0);
        assert_eq!(s.supported.len(), 4);
        assert_eq!(
            serde_json::to_value(s.supported[3].kind).unwrap(),
            "claude_code"
        );
        assert!(s.supported.iter().all(|a| !a.enabled));
    }
}

/// How well a capability is known, from weakest to strongest evidence.
///
/// `Observed` means the installed binary exposes the mechanism; `Implemented` means Crewbit code uses it;
/// `AutomatedVerified` means a Crewbit automated test exercised it (with the real binary against a loopback
/// provider where noted: that is never live acceptance); `LiveVerified` requires an owner-authorised execution.
/// `Incompatible` and `Unsupported` are known negatives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    Unknown,
    Documented,
    Observed,
    Implemented,
    AutomatedVerified,
    LiveVerified,
    Incompatible,
    Unsupported,
}
impl Support {
    /// Strong enough to rely on for security-relevant enforcement decisions (never negatives or `Unknown`).
    #[must_use]
    pub const fn usable(self) -> bool {
        !matches!(self, Self::Unknown | Self::Incompatible | Self::Unsupported)
    }
}

/// Execution contract of one Engine kind (#186). Reported honestly: nothing here is assumed to be shared by Engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineCaps {
    /// The Engine can be pointed at an execution-scoped provider endpoint without touching global configuration.
    pub scoped_provider_config: Support,
    pub model_selection: Support,
    pub start: Support,
    pub cancel: Support,
    pub streaming: Support,
    pub tool_execution: Support,
    pub session_continuation: Support,
    pub checkpoint: Support,
    pub resume: Support,
    /// The Engine process cannot reach Crewbit's registries, database or knowledge storage except through the
    /// authorised internal tools (filesystem/shell restrictions enforced by the Engine). Without it autonomous
    /// *write* operations stay unavailable for this Engine.
    pub autonomous_ops: Support,
    /// Project Discovery (#226) planning-only boundary: the runner can start this Engine without access to local
    /// files, credentials, unrelated projects, network or shell. Static evidence only; the runner's runtime check
    /// must also pass before a discovery turn starts.
    pub planning_boundary: Support,
    /// A Crewbit runner for this Engine exists in this build. Without it execution fails closed.
    pub runner: bool,
}

/// Capability matrix by integration kind.
///
/// Evidence: installed `OpenCode` v2.5.1 and `Codex` CLI 0.162.1 were inspected for flags and environment names only
/// (nothing was executed against a provider); `Claude Code` is vendor documentation; the Hermes agent is not
/// installed; the HTTP adapter's contract is per adapter. Unknown stays unknown.
#[must_use]
pub const fn engine_caps(kind: &str, runner: bool) -> EngineCaps {
    use Support::{AutomatedVerified, Documented, Implemented, Observed, Unknown, Unsupported};
    let base = EngineCaps {
        scoped_provider_config: Unknown,
        model_selection: Unknown,
        start: Unknown,
        cancel: Unknown,
        streaming: Unknown,
        tool_execution: Unknown,
        session_continuation: Unknown,
        checkpoint: Unsupported,
        resume: Unknown,
        autonomous_ops: Unknown,
        planning_boundary: Unknown,
        runner: false,
    };
    match kind.as_bytes() {
        // Real binaries driven through the Brain Gateway against a loopback provider (automated, never live).
        // OpenCode's native tools are denied and the runner can confine it with the OS sandbox.
        b"open_code" => EngineCaps {
            scoped_provider_config: AutomatedVerified,
            model_selection: AutomatedVerified,
            start: AutomatedVerified,
            cancel: Implemented,
            streaming: AutomatedVerified,
            tool_execution: Implemented, // transport only: the Gateway forwards tool payloads unchanged; Crewbit Tools are Slice 3
            session_continuation: Observed,
            autonomous_ops: AutomatedVerified,
            planning_boundary: Implemented,
            runner,
            ..base
        },
        // Codex still exposes local helpers (including a file viewer), so its planning boundary is not verified.
        b"codex" => EngineCaps {
            scoped_provider_config: AutomatedVerified,
            model_selection: AutomatedVerified,
            start: AutomatedVerified,
            cancel: Implemented,
            streaming: AutomatedVerified,
            tool_execution: Implemented,
            session_continuation: Observed,
            autonomous_ops: AutomatedVerified,
            planning_boundary: Unsupported,
            runner,
            ..base
        },
        b"claude_code" => EngineCaps {
            scoped_provider_config: Documented,
            model_selection: Documented,
            start: Documented,
            cancel: Observed,
            planning_boundary: Unsupported,
            runner,
            ..base
        },
        _ => base,
    }
}

/// Why an Engine cannot run a planning-only Project Discovery turn from its static capability evidence.
/// The runner's runtime boundary check is separate and equally required.
#[must_use]
pub const fn cannot_plan(caps: &EngineCaps) -> Option<&'static str> {
    if caps.planning_boundary.usable() {
        None
    } else {
        Some("ENGINE_PLANNING_BOUNDARY_UNVERIFIED")
    }
}

/// Why an Engine cannot be used to run a Crew Member with an assigned Brain; `None` when it can.
#[must_use]
pub const fn cannot_execute(caps: &EngineCaps) -> Option<&'static str> {
    if !caps.scoped_provider_config.usable() || !caps.model_selection.usable() {
        Some("ENGINE_CANNOT_ENFORCE_BRAIN")
    } else if !caps.start.usable() {
        Some("ENGINE_CANNOT_START")
    } else if !caps.runner {
        Some("ENGINE_RUNNER_UNAVAILABLE")
    } else {
        None
    }
}

#[cfg(test)]
mod caps_tests {
    use super::*;
    #[test]
    fn unaudited_engines_fail_closed_and_runner_is_required() {
        assert_eq!(
            cannot_execute(&engine_caps("custom", true)),
            Some("ENGINE_CANNOT_ENFORCE_BRAIN")
        );
        assert_eq!(
            cannot_execute(&engine_caps("hermes", true)),
            Some("ENGINE_CANNOT_ENFORCE_BRAIN")
        );
        assert_eq!(
            cannot_execute(&engine_caps("adapter", true)),
            Some("ENGINE_CANNOT_ENFORCE_BRAIN")
        );
        assert_eq!(
            cannot_execute(&engine_caps("open_code", false)),
            Some("ENGINE_RUNNER_UNAVAILABLE")
        );
        assert_eq!(cannot_execute(&engine_caps("open_code", true)), None);
        assert!(!engine_caps("codex", true).checkpoint.usable());
    }

    #[test]
    fn planning_boundary_is_a_capability_not_a_runtime_name_check() {
        let open = engine_caps("open_code", true);
        assert!(open.planning_boundary.usable());
        assert_eq!(cannot_plan(&open), None);
        for kind in ["codex", "claude_code", "hermes", "custom", "adapter", ""] {
            assert_eq!(
                cannot_plan(&engine_caps(kind, true)),
                Some("ENGINE_PLANNING_BOUNDARY_UNVERIFIED"),
                "{kind}"
            );
        }
    }
}
