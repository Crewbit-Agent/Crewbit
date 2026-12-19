# Crewbit

<p align="center">
  <img src="assets/logo-full-white.png" alt="Crewbit" width="320">
</p>

<h3 align="center">
  Your workspace. Your agents. Your code.
</h3>

A lightweight, self-hosted, local-first, and agent-agnostic AI software development workspace.

![License](https://img.shields.io/badge/license-MIT-green)
![Status](https://img.shields.io/badge/status-in%20development-orange)
![Backend](https://img.shields.io/badge/backend-Rust-orange)
![Frontend](https://img.shields.io/badge/frontend-Svelte-FF3E00)
![Database](https://img.shields.io/badge/database-SQLite-003B57)
![Self Hosted](https://img.shields.io/badge/self--hosted-yes-success)
![MCP](https://img.shields.io/badge/MCP-compatible-blue)

## Overview

Crewbit is an open-source AI software development workspace designed to bring project planning, visual prototyping, autonomous coding, source control, and knowledge management into a unified environment.

Build software with your preferred AI agents while maintaining full control over your infrastructure, source code, data, and development workflow.

No mandatory cloud services. No vendor lock-in. Human-controlled development.

## Core Principles

- **Lightweight** — Designed to minimize CPU, memory, and storage consumption.
- **Self-hosted** — Run Crewbit on your own machine or server.
- **Local-first** — Keep project data, knowledge, and development history under your control.
- **Agent-agnostic** — Work with your preferred AI agents, models, and providers.
- **Human-in-the-loop** — Maintain control over approvals, revisions, merges, and releases.
- **Open-source** — Transparent, extensible, and community-driven.

## Planned Features

| Feature | Description |
|---|---|
| PRD Studio | Generate, edit, review, and manage product requirements. |
| Prototype Studio | Create and refine interactive prototypes with a visual design editor. |
| Kanban | Manage AI-powered development tasks and track execution progress. |
| Roadmap | Organize milestones, dependencies, and development phases. |
| Wiki Codebase | Maintain structured and searchable project documentation. |
| GitHub Integration | Automate issues, branches, pull requests, CI/CD, and releases. |
| Agent Management | Configure and orchestrate modular AI development teams. |
| Skill Management | Create, manage, and reuse agent capabilities. |
| Workflow Automation | Build reusable development workflows with quality gates. |
| Reliability Engine | Detect stalled agents, recover checkpoints, and manage retries. |
| Knowledge Base | Preserve project knowledge and reusable development patterns. |
| Template Library | Reuse project structures, designs, components, and workflows. |
| Resource Monitoring | Monitor CPU, memory, storage, token usage, and costs. |
| Contributor Attribution | Credit AI-assisted contributions through Git co-author attribution. |

## Development Workflow

```mermaid
flowchart TD
    A[Project Idea] --> B[PRD Studio]
    B --> C[Prototype Studio]
    C --> D[Roadmap and Tasks]
    D --> E[GitHub Issue]
    E --> F[Task Branch]
    F --> G[AI Agent Execution]
    G --> H[Testing and Quality Gates]
    H --> I[Pull Request]
    I --> J{Human Review}
    J -->|Revision| G
    J -->|Approved| K[Development Branch]
    K --> L{Release Approval}
    L -->|Approved| M[Main Branch]
    M --> N[Release]
    K --> O[Knowledge Base]
```

Every development task follows an issue-based workflow. AI agents work on isolated task branches, while humans retain control over production releases.

## Workspace

Crewbit is designed around 27 integrated modules across seven workspace categories.

| Category | Modules |
|---|---|
| Workspace | Overview, Projects |
| Development | PRD Studio, Prototype Studio, Kanban, Roadmap, Wiki Codebase |
| Source Control | Repository, Issues, Branches, Pull Requests, CI/CD, Releases |
| Knowledge | Template Library, Knowledge Base, Project History |
| Automation | Agent Management, Skill Management, Workflow Management |
| Monitoring | Agent Health, Recovery Center, Execution Logs, Token & Cost Usage, Resource Monitor |
| System | Integrations, Notifications, Settings |

## Agent Ecosystem

Crewbit is designed to support multiple AI agent runtimes through modular adapters.

| Integration | Planned Support |
|---|---|
| Hermes Agent | Optional |
| OpenCode | Optional |
| OpenAI Codex | Optional |
| Claude Code | Optional |
| Gemini CLI | Optional |
| Custom Agents | Extensible |
| MCP | Native integration layer |

No specific AI agent or model provider is mandatory.

## Architecture

```mermaid
flowchart TD
    UI[Svelte Workspace] --> CORE[Rust Core Engine]
    CORE --> DB[(SQLite)]
    CORE --> MCP[MCP and Agent Adapters]
    CORE --> SCM[GitHub Integration]
    CORE --> KB[Local Knowledge Base]
    CORE --> REL[Reliability Engine]
    MCP --> AGENTS[AI Agents]
    AGENTS --> LLM[LLM Providers]
    SCM --> GIT[Git Repositories]
    SCM --> CI[GitHub Actions]
    KB -. Optional .-> OBS[Obsidian Vault]
```

Crewbit follows a modular monolith architecture to reduce operational complexity and resource overhead.

Project data and knowledge remain local to the self-hosted instance. External integrations are configurable according to user requirements.

## Technology Stack

| Layer | Technology |
|---|---|
| Backend | Rust, Axum, Tokio |
| Frontend | Svelte 5, TypeScript, Vite |
| Styling | Tailwind CSS |
| Database | SQLite, SQLx, FTS5 |
| Communication | REST API, SSE, MCP |
| Source Control | Git, GitHub |
| CI/CD | GitHub Actions |
| Knowledge Storage | Markdown, SQLite |
| Deployment | Docker Compose |

## Performance Goals

Crewbit is designed for resource-constrained environments, including small VPS instances.

| Metric | Target |
|---|---|
| Backend idle memory | ≤ 50 MiB |
| Backend normal memory | ≤ 150 MiB |
| Idle CPU usage | ≤ 1% |
| Backend binary size | ≤ 50 MB |
| Initial compressed JavaScript | ≤ 150 KB |
| Local API response time (p95) | ≤ 50 ms |
| Lighthouse Performance | ≥ 95 |
| Reference server | 2 vCPU / 4 GB RAM |

These figures are engineering targets, not verified production benchmarks. External AI runtimes are measured separately.

## User Experience

- Dark and Light themes.
- English and Indonesian localization.
- Responsive workspace.
- Visual prototype editor.
- Accessible interface.
- Performance mode.
- Minimal external dependencies.

## Security

Crewbit is designed around secure-by-default development practices:

- Local credential management.
- Isolated agent execution.
- Least-privilege access.
- Protected development and production branches.
- Human-controlled releases.
- Secret masking and audit logging.
- Sandboxed prototype previews.
- Explicit approval for sensitive operations.

## Getting Started

Crewbit is currently under active development.

Installation instructions, Docker images, configuration examples, and deployment documentation will be published alongside the first public release.

## Roadmap

- [ ] Project foundation and core architecture
- [ ] Workspace and authentication
- [ ] Project and task management
- [ ] PRD Studio
- [ ] GitHub integration
- [ ] Agent orchestration
- [ ] Prototype Studio
- [ ] Knowledge and template management
- [ ] Reliability and recovery engine
- [ ] Monitoring and security
- [ ] Performance benchmarking
- [ ] First public release

## Contributing

Contributions, ideas, bug reports, and feature requests are welcome.

Please open an issue before starting substantial changes. All contributions should follow the project's development workflow and quality requirements.

## License

Crewbit is released under the [MIT License](LICENSE).

## Maintainer

Created and maintained by [Muhammad Abid](https://github.com/Muhammad-Abid24).

---

**Build with agents. Stay in control.**

Made for developers who believe AI-powered software development should be open, lightweight, and independent.
