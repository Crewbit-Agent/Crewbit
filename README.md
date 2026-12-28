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

Crewbit is designed around 27 integrated modules across the navigation sections below (Notifications is a header modal, not a module page).

| Section (primary bar) | Modules |
|---|---|
| Workspace | Overview, Projects, Integration, Skill, Crew, Workflows |
| Knowledge | Template Library, Knowledge Base, Project History |
| Development | PRD Studio, Prototype Studio, Kanban, Roadmap, Wiki Codebase |
| Monitoring | Execution Logs, Token & Cost Usage, Resource Monitor |
| More ▸ Source Control | Repository, Issues, Branches, Pull Requests, CI/CD, Releases |
| More ▸ Settings | Settings (General, Appearance, Crew & Execution, Development, Knowledge & Memory, Security & Access, Data & Storage, About & System) |

**Navigation hierarchy.** The primary bar is always `Workspace | Knowledge | Development | Monitoring | More` (#203). Workspace's secondary tabs are, in order, `Overview | Projects | Integration | Skill | Crew | Workflows` (the intended set-up journey, never enforced as a wizard). *More* holds only **Source Control** and **Settings** and stays visible (highlighted) while either is active; there is no Automation or System section (Integration, Skill, Crew and Workflows are Workspace modules; routes such as `#/agents`, `#/skills`, `#/workflows`, `#/integrations`, `#/repository` are unchanged; the former Monitoring pages `#/health` and `#/recovery` now open the Crew tabs `#/agents/health` and `#/agents/recovery` (#205). The Crew page has exactly five internal tabs, not navigation levels: `Members` (default, `#/agents`) `| Organization | Health | Recovery | Schedule` (`#/agents/schedule`, #207). There is no Notifications page: the header bell opens a global Notification modal with Unread/Read tabs over `/api/v1/alerts`; the legacy `#/notifications` link lands on Overview and opens that modal). The group of every route is defined once in `web/src/navigation.ts`. At >840 px the primary bar and the section's secondary tabs are shown and breadcrumbs are hidden; Theme/Language live in the header above 1260 px and move into the avatar menu at ≤1260 px (measured: six items plus the full action group overlap below that, in Indonesian). At ≤840 px the primary bar becomes a floating translucent bottom bar with the same five entries (safe-area aware, labels collapse while scrolling and return after 300 ms idle, no motion with `prefers-reduced-motion`; at ≤400 px only the active item keeps its label), the header shows Search, Notifications and the avatar (last), and breadcrumbs are visible. The workspace selector next to the logo is shown **full** (icon, name, chevron) or **compact** (icon, chevron) depending on measured header room, and moves into the avatar menu (*Workspace* row) when no room remains or at ≤840 px (#182). Source: `web/src/navigation.ts`, `Shell.svelte`, `BottomNav.svelte`. Product terms: Crew (who), Engine (how), Brain (intelligence), Skills, Tools, Knowledge; integration names such as Hermes Agent, OpenCode, Codex and Claude Code keep their official names.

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
| Styling | Native CSS and frozen design tokens |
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

### Foundation development build (T01/T02)

The scaffold currently serves **only** a minimal foundation page, `GET /healthz`,
and typed unknown-API/method errors. It is not the 27-module product UI. Auth,
HTTP storage routes, readiness, agents, integrations and deployment packaging are
not implemented yet; do not expose this scaffold as a production service. T02
adds the `crewbit-store` crate (SQLite migrations, repositories, transactional
outbox, durable events) with a full test suite, but the server does not yet
expose storage over HTTP.

Prerequisites: Rust **1.100.0** with rustfmt/clippy, Node **24.24.0** (see
`.node-version`), npm 11, Python 3.13+ for repository scripts, Git and GitHub CLI
for the issue-based contributor workflow. Node is build/test tooling only.

```sh
npm --prefix web ci --ignore-scripts
npm --prefix web run build
cargo run --locked -p crewbit-server
```

Open `http://127.0.0.1:8080`. The Rust process serves `web/dist`; there is no Node
production server. No optional integration, agent, vault, master key or WAN
connection is needed to **run the already-built scaffold**. Initial dependency
installation needs package registries (or a pre-populated local cache).
`crewbit-store` opens its SQLite database under `StoreOptions::default()`
(`/var/lib/crewbit/crewbit.sqlite`) only when a server component calls into it;
nothing at this step opens or migrates the database at startup.

Configuration is read from the process environment, not automatically from a
`.env` file. `.env.example` lists placeholder defaults; never commit real secrets.
`CREWBIT_BIND` defaults to loopback, `CREWBIT_WEB_DIR` to `web/dist` relative to
the process working directory. Missing `index.html` or invalid configuration
fails startup. Storage/auth/session/integration fields are reserved and validated,
not evidence those capabilities exist. See [TESTING.md](TESTING.md) for commands
and the exact scope of the first seven CI checks.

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

Created and maintained by [Muhammad Abid](https://github.com/abidmuhammad24).

---

**Build with agents. Stay in control.**

Made for developers who believe AI-powered software development should be open, lightweight, and independent.


## Local development runner

Prerequisites: Rust/Cargo, Node.js 24+ and npm 11+, curl, and (for status/port diagnostics) lsof. From the repository root, run `make setup` once, then `make dev`. The runner uses loopback services at `http://127.0.0.1:5173` (Svelte/Vite HMR) and `http://127.0.0.1:8080` (Rust), with health at `/healthz`. API calls are proxied by Vite to the backend.

Local runtime data, logs, and PID files are isolated under ignored `.crewbit-local/`; existing databases elsewhere are never modified. `make stop` only terminates PIDs created by Crewbit. Use `make status` for readiness and URLs, `make build` for production artifacts, `make test` and `make lint` for checks.

On first startup, the local runner enables the existing secure owner setup flow; no password or credential is supplied by the runner. Complete setup through the application UI. Override development configuration by exporting the existing `CREWBIT_*` variables, especially `CREWBIT_BIND`, `CREWBIT_DATA_DIR`, `CREWBIT_DATABASE_PATH`, and `CREWBIT_BOOTSTRAP_ENABLED`. If a port is occupied, stop that service or choose another bind/port and update the Vite proxy.

### Development modes

`make dev` is the default owner workflow: it builds fresh `web/dist` assets when frontend sources or build configuration change, then runs only Rust Axum at `http://127.0.0.1:8080`, which serves the complete SPA and API. Port 5173 is not inspected or required. `make stop` stops only services managed by this checkout.

Use `make dev-hot` only when Svelte HMR is explicitly needed; it starts the backend and Vite on the configured frontend port. `make dev-backend` and `make dev-frontend` remain standalone commands. Agent worktrees should set `CREWBIT_RUNTIME_DIR`, `CREWBIT_BACKEND_PORT`, and `CREWBIT_FRONTEND_PORT` to isolate runtime state and ports.

## Skills
Workspace → **Skills** is a local Skill Registry: 26 Built-in skills (Planning, Design & Architecture, Development, Quality & Security, Operations, Knowledge, Workforce Management), plus Imported (GitHub, https URL, upload, authorised server folder) and Custom skills, all as open Agent Skills (`SKILL.md`) packages stored in SQLite with immutable revisions. Imports are reviewed before saving and scripts are never executed. The skills for recruiting, knowledge/skill management and quality control, and Design & Architecture QA are *instructions only*: autonomous execution is not implemented yet (see SKILLS.md, "Implementation status"). See [SKILLS.md](SKILLS.md) for the catalog, user guide, security boundaries and the Crew assignment contract.

## Terminology
User-facing vocabulary (Crew, Crew Member, Engine, Brain, Skills, Tools, Knowledge) is defined in [TERMINOLOGY.md](TERMINOLOGY.md); technical identifiers in code, API and database are unchanged.
