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
