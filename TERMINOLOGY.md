# Crewbit — Product Terminology

Status: approved product decision (issue #162). This file is the canonical **user-facing vocabulary**. It does not
rename anything technical: code identifiers, database tables, API paths and contracts keep their technical names
(`agent`, `runtime`, `provider`, `model`, `integration`, `/api/v1/agent-adapters`, …). The visual source of truth
`docs/design-reference/DESIGN.md` is immutable and git-ignored; it is not edited here, and this document is the
tracked place where the vocabulary lives.

## Vocabulary

| Term (EN / ID) | Answers | Technical meaning | Notes |
|---|---|---|---|
| **Crew** / Crew | Who does the work | AI employees / agents (collective) | Navigation entry "Crew"; page "Crew Management" |
| **Crew Member** / Crew Member | One employee | One configured AI agent | Has a name, role, responsibilities, instructions, Skills, Tools, Knowledge, permissions, an Engine and a Brain. **Crew Profile** is its configuration. |
| **Engine** / Engine | How the work gets done | Agent harness / runtime | Hermes Agent, OpenCode, Codex, Claude Code, HTTP Agent Adapter. Interchangeable and independent of a Crew Member's identity. Hermes is optional, never a required orchestrator. |
| **Brain** / Brain | What powers the intelligence | AI provider **and** model | Integration categories: OpenAI-compatible API, Anthropic-compatible API, Custom Provider. |
| **Provider** / Provider | the service | AI service or gateway | Part of a Brain. A router such as 9Router is just an OpenAI- or Anthropic-compatible Provider. |
| **Model** / Model | the intelligence | A specific model offered by a Provider | Part of a Brain. |
| **Engine-managed Brain** | | Provider and model configured inside a compatible Engine (for example the Codex or Claude Code login) | Crewbit does not duplicate these credentials and does not claim a provider/model override the Engine does not support. |
| **Skills** / Skills | What the Crew knows how to do | Agent skills, reusable procedural expertise | Assigned to Crew Members. |
| **Tools** / Tools | What the Crew can use | MCP servers and other tool capabilities | MCP belongs to Tools, not Engines or Crew. Calls are subject to permissions and Engine support. |
| **Knowledge** / Knowledge | What the Crew knows and remembers | Knowledge and memory | Local Markdown (SQLite/FTS5) is the default and always works; Obsidian is optional. |
| **Crewbit Orchestrator** | Who coordinates | Crewbit's own scheduling, dependencies, lifecycle, retries, approvals and GitHub coordination | Engines only execute assigned work; orchestration is never delegated to an Engine. |

How they fit: the **Crewbit Orchestrator** assigns work to a **Crew Member** (a member of the **Crew**). The Crew Member
runs it through an **Engine**, thinks with a **Brain** (Provider + Model, or the Brain the Engine manages itself), and
uses its **Skills**, **Tools** and **Knowledge**.

## Integration categories (Integrations page)

| Category | Technical subtitle | Members |
|---|---|---|
| Engines | Agent Harness | Hermes Agent, OpenCode, Codex, Claude Code, HTTP Agent Adapter |
| Brains | AI Provider & Model | OpenAI-compatible API, Anthropic-compatible API, Custom Provider |
| Tools | MCP & Tool Capabilities | MCP Server |
| Knowledge | Knowledge & Memory | Obsidian Vault, Local Markdown |
| Source Control | | GitHub |
| Notifications | | In-app, Telegram, Discord, Email, Webhooks |

Internally the groups keep their ids (`runtime`, `models`, `tools`, `memory`, `source`, `channels`). The only structural
change is that MCP moved from the Engines group to its own Tools group.

## Migration table (display text only)

| Previous | Now |
|---|---|
| Agent Management / Agents (page) | Crew Management / Crew |
| Agent, Create agent, Agent Profile, Agent Details | Crew Member, Create Crew Member, Crew Profile, Crew Member Details |
| Agent Health | Crew Health (engine rows are labelled Engines) |
| Agent Runtime / runtime / Default runtime | Engine / Default Engine |
| LLM Providers / LLM Integration | Brains |
| LLM Provider, LLM Model | Provider, Model (shown as the Brain a Crew Member uses) |
| MCP Integration | Tools |
| Agent Chat, Assign Agent, Agent Status, Agent Orchestration, Create with Agent/AI | Crew Chat, Assign Crew Member, Crew Member Status, Crew Orchestration, Create with Crew |
| Skill Management, Knowledge Integration | Skill Management (unchanged), Knowledge |

The strings in the last two rows that do not exist in the application yet are reserved wording for the features that
will introduce them; this change introduced no new feature. Official names (Hermes Agent, OpenCode, Codex, Claude Code,
HTTP Agent Adapter, MCP Server) are never rewritten.

## Rules for contributors

1. Use the branded term in UI text, EN and ID alike (Crew, Engine, Brain, Skills, Tools, Knowledge stay untranslated); translate only the supporting description.
2. Add a technical subtitle only where a screen introduces the concept (for example "Engines — Agent Harness"), not on every screen.
3. Context decides: an *Engine* runs work, a *Crew Member* owns it, a *Brain* thinks. Do not call a runtime an "agent" or a provider an "LLM" in the UI.
4. Do not rename code, API fields, routes, contracts or database objects to match this vocabulary.
5. Do not claim capabilities the product lacks (for example a per-Crew-Member Brain override on an Engine that manages its own).
6. `web/src/terminology.test.ts` guards the integration categories and bans the legacy phrases from navigation, catalog and forms.

## Decision and rationale

Non-technical owners think in people and work ("who does it, with what, knowing what"); technical users think in agents,
harnesses and providers. Six short nouns give both audiences a stable mental model and keep the technical meaning one
subtitle away. Engines stay interchangeable (agent-agnostic) and Brains stay protocol-based (provider-agnostic), so the
vocabulary reinforces, rather than weakens, Crewbit's local-first, optional-integration design. Presentation only: no
API, schema or dependency change, so existing data and integrations are untouched.
