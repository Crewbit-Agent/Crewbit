# Skills — Skill Registry, catalog and user guide

A **Skill** is reusable expertise for your Crew: instructions, procedures and supporting resources ("what your Crew knows how to do"). A Skill is not an Engine, a Brain, a Tool or Knowledge, and it **never grants permissions**. Skills are untrusted text: they cannot override owner permissions, security policy, tool authorization, repository governance, human approval or credential restrictions.

Workspace → **Skills** is the single registry for three origins that share one API, one storage model, one lifecycle and one future assignment mechanism:

| Origin | What it is | Edit | Duplicate | Enable/disable | Export | Remove |
|---|---|---|---|---|---|---|
| **Built-in** | 26 skills shipped inside the Crewbit binary, installed automatically and idempotently at start (no download, no network) | no (protected) | yes → Custom | yes | yes | no (protected) |
| **Imported** | Brought in from GitHub, an https URL, an upload or an authorised server folder, after an owner review | no (duplicate to edit) | yes → Custom | yes | yes | yes (confirmation) |
| **Custom** | Written by the owner in the editor (or a duplicate) | yes (new revision each time) | yes | yes | yes | yes (confirmation) |

### Deleting skills (UI polish #184)

Every card menu shows **Delete**. For Built-in skills it stays visible but locked ("Built-in skills cannot be deleted.", `aria-disabled`), and the backend independently rejects `DELETE /api/v1/skills/builtin-*` with `SKILL_PROTECTED` (409), so the owner cannot delete them either; they can still be enabled/disabled. Custom and Imported skills are deleted from the Crewbit-managed registry only (revisions and files cascade); the original GitHub repository, URL, or local import folder is never touched. Authorization is the signed-in owner session plus CSRF. **Pending:** protection against Crew-originated deletion, the Crew-assignment `RESTRICT` conflict, and the active-execution reference check can only exist once Crew identity, assignments and executions exist (Functional Crew Management / Workflow Orchestration); no such tables exist today, so none of those conflicts can currently occur and none is claimed as verified. Skill cards and the Inspect dialog no longer display revision numbers or history; revisions, digests and `GET /skills/{id}` revision data remain in the backend and API.

## Package format (Agent Skills compatible)

Crewbit uses the open Agent Skills layout: a folder with a `SKILL.md` (YAML frontmatter + Markdown) and optional `references/`, `scripts/`, `assets/` (any other files are kept too).

```
my-skill/
  SKILL.md          # --- name: my-skill / description: ... --- then instructions
  references/...    # optional
  scripts/...       # optional (never executed by Crewbit; see Security)
  assets/...        # optional
```

* Required frontmatter: `name` (1–64 chars, `a-z`, `0-9`, `-`, no leading/trailing/double hyphen) and `description` (1–1024 chars). Other standard keys (`license`, `compatibility`, `metadata`, `allowed-tools`) are preserved byte-for-byte; no Crewbit-only metadata is required.
* Crewbit-specific registry metadata (origin, category, enabled, source, revision) lives in the database, **not** in `SKILL.md`. An optional `metadata.category` (one of the registry categories) pre-selects the category on import.
* Imported `SKILL.md` text is stored verbatim; Crewbit never rewrites imported instructions. Custom skills are composed by the server from the editor fields; extra frontmatter keys of an edited/duplicated skill are carried over unchanged.
* Limits: `SKILL.md` ≤ 100 KiB, each file ≤ 256 KiB, ≤ 64 supporting files, ≤ 2 MiB per package, paths ≤ 200 characters.
* Categories: planning, design, engineering, data, quality, security, operations, knowledge, workforce (shown as "Workforce Management"), writing, general.

## Built-in catalog (26)

Written once, technology-agnostic. Each skill defines purpose, use cases, required inputs, procedure, deliverables, quality criteria, constraints and escalation conditions. Project-specific rules and the owner's instructions always take precedence; "Git & GitHub Workflow" tells the Crew Member to follow the *repository's own* governance rather than embedding any branch convention.

| Category | Skills |
|---|---|
| Planning | Project Discovery · Requirements Analysis · PRD Generation (+ `references/prd-template.md`) · Roadmap Planning · Task Decomposition |
| Design & Architecture | System Architecture (+ `references/adr-template.md`) · Database Design · API Design · UI/UX Design · Prototyping · Design & Architecture QA |
| Development | Software Development · Code Review · Debugging · Refactoring |
| Quality & Security | Software Testing · Security Review (+ `references/checklist.md`) · Performance Optimization |
| Operations | Git & GitHub Workflow · CI/CD & Deployment |
| Knowledge | Technical Documentation · Knowledge Management · Knowledge Quality Control |
| Workforce Management | Crew Recruitment · Skill Management · Skill Quality Control |

The six skills added by the owner's consolidated amendment (Design & Architecture QA, Knowledge Management, Knowledge Quality Control, Crew Recruitment, Skill Management, Skill Quality Control) use the same registry, package format, storage and revision model; they additionally define *Failure conditions* and *Required capabilities and permission boundaries*. The audit found no earlier bundled skills (only inert drafts, below), so nothing was merged or renamed. Built-in content is English; the interface around it is localized. Crew Recruitment is at version 3 (#216): version 2 made recruitment owner-approved; version 3 adds the reporting line and report rules (no separate reporting Skill; the catalog stays at 26). A newer Crewbit release appends a **new revision** to a Built-in skill; your enabled/disabled choice is kept. A skill you created with a Built-in name is never overwritten, and new Custom/Imported skills cannot use a Built-in name (duplicate the Built-in and rename the copy).

Earlier local skill drafts (`automation_drafts`, kind `skills`) are carried over once as Custom skills (`legacy-draft` source). The old draft tables stay untouched.

## User guide

* **Add Skill** → choose a method:
  * **Create custom skill** — name, description, category, Markdown instructions; Preview tab; field-specific validation; unsaved changes are protected.
  * **Import from GitHub** — a public repository folder, e.g. `https://github.com/owner/repo/tree/main/skills/name`. Pointing at a repository (or a folder of skills) lists the skills found so you can pick one. The exact commit SHA is recorded as the source revision. Private repositories are not supported.
  * **Import from URL** — a direct `https://` link to a `SKILL.md` document (only that document is fetched). Redirects are not followed.
  * **Upload skill** — `SKILL.md`, several files, or a whole skill folder chosen in your browser (a common top-level folder is removed automatically). ZIP archives are not accepted; unzip first.
  * **Server folder** — shown only when the server operator configured `CREWBIT_SKILL_IMPORT_DIRS`. This is a path on the machine running Crewbit, not on your computer.
* Every import shows a **review** first: name, description, source, source revision, category, files, whether scripts are included, warnings and an instructions preview. Nothing is saved until you press *Import skill*; Cancel discards it. Skills that contain scripts start **disabled** unless you tick *Enable after import*.
* Re-importing a skill that already exists never replaces it silently: you must tick *Replace the installed content*, which appends a new revision (older revisions stay recorded).
* Card actions: Inspect, Edit (Custom), Duplicate, Export (a standard skill-folder ZIP), Remove (Custom/Imported, with confirmation). The switch enables/disables a skill; the choice persists.

## Security boundaries

See SECURITY.md §3 ("Skills"). In short: owner-only API with CSRF; SSRF-safe, TLS-verified, size-bounded, redirect-free fetching through the shared outbound client; GitHub downloads limited to `api.github.com` / `raw.githubusercontent.com` and pinned to a commit; path/size/count/depth limits; symbolic links and special files rejected; no archive extraction at all (no zip-slip or decompression bomb surface); scripts are flagged and **never executed**; no dependency installation; no Engine configuration or global skill directory is touched; instructions are displayed as plain text/limited Markdown (never HTML).

## Storage and lifecycle

SQLite only (`skills`, `skill_revisions`, `skill_files`; migration `0021`). Content (SKILL.md and supporting files) is stored in the database next to its metadata, so it is backed up, restored and removed atomically with it, and no managed file path exists to traverse. Revisions are **immutable** (`UPDATE` is rejected by a trigger): each content edit appends a revision with a SHA-256 package digest, so a future execution can record exactly which `(skill id, revision, digest)` it used and an edit can never change what a running execution already loaded. Listing loads metadata only; instructions and files are loaded on demand. No background work, no polling, no filesystem scanning.

## Future Crew assignment contract (for Functional Crew Management)

**Status (#186, slice 1):** items 1 and 2 are implemented (`crew_member_skills`, owner assignment UI/API, `SKILL_IN_USE` 409 when a referenced Skill is deleted, pinned `(revision, digest)` with a `stale` flag). Items 3 and 4 (resolution during execution and Engine delivery) are **not implemented yet**. No skill is assigned automatically. The contract:

1. Add `crew_member_skills(crew_member_id, skill_id REFERENCES skills(id) ON DELETE RESTRICT, PRIMARY KEY(crew_member_id, skill_id))` — `RESTRICT` makes removal of an assigned skill fail safely; the UI must then explain which Crew Members use it.
2. Let the owner pick several **enabled** skills per Crew Member from `GET /api/v1/skills` (search, categories, enabled filter are available); never default to all Built-ins.
3. Resolve only the assigned, enabled skills of the task's Crew Member with `SkillRepository::resolve(pool, ids)` (≤ 32 ids). It returns `{id, slug, name, revision, digest, skill_md, files[]}` for enabled skills and reports `disabled`/`not_found` ids separately. Record `(skill_id, revision, digest)` on the execution.
4. Keep delivery Engine-specific and capability-gated. Nothing in the registry claims native skill injection for Hermes Agent, OpenCode, Codex, Claude Code or an HTTP adapter; Crewbit does not write into any Engine's global skill directory. Skill text must be delivered inside bounded context assembly, framed as untrusted instructions subordinate to the task, permissions and approvals.

## API summary

`GET /api/v1/skills?q=&origin=&category=&enabled=` (metadata + counts) · `POST /api/v1/skills` · `GET|PATCH|DELETE /api/v1/skills/{id}` · `POST /{id}/enabled` · `POST /{id}/duplicate` · `GET /{id}/export` · `GET /{id}/files?path=` · `GET /capabilities` · `POST /imports/preview` · `POST /imports/{token}/confirm` · `DELETE /imports/{token}`. Contract: `contracts/openapi.json`.

## Autonomous workforce skills — implementation status

The six amendment skills describe **how** a Crew Member should work. They do not make anything autonomous by themselves, and a skill never grants a permission. Audit result for this milestone: Crew execution identity, grants, recruitment and Crew-callable Knowledge/Skill tools exist; there is no workflow engine yet. Rows marked **pending (not operational)** must not be presented as working:

| Capability | Status |
|---|---|
| Crew recruitment as owner-approved proposals (`crewbit_recruitment_propose`/`status`), limits, audit and notification | Implemented in #216 Slice A (backend); approval UI = Slice B |
| Crew-originated Knowledge acquisition/update (`crewbit_knowledge_create`/`import`/`update`) and redundancy reports | Implemented, grant-gated; a Knowledge Quality Control workflow is pending |
| Crew-originated Skill acquisition/update (`crewbit_skill_create`/`update`) and redundancy reports | Implemented, grant-gated; a Skill Quality Control workflow is pending |
| Design & Architecture QA execution, correction loops, Design QA Gate, Design Freeze, Development QA and Release QA gates | Pending: Functional Workflow Orchestration / release |
| Live Office reflection of these operations | Pending: Interactive Live Office |
| The 26 skill definitions, search, inspection, protection, revisions, `resolve` | **Implemented and verified** |
| Human-only deletion of Skills (owner session + CSRF only; Built-in protected; the planned RESTRICT FK will also block deleting an assigned skill) and of Knowledge (existing Human-only policy) | **Implemented for every path that exists today** (the only actor is the signed-in owner); Crew-side enforcement pending with Crew identity |

### Contracts the future services must honour
* **Identity:** the backend derives the actor from the authenticated execution context; request fields claiming to be a Crew Member or the owner are never trusted; Crew Members never reuse owner sessions. Deny by default, least privilege, every Crew-originated operation attributable to a Crew Member and execution.
* **Conceptual capabilities** (reuse existing authorization naming; no second permission system): recruit Crew; create/import/update/inspect Knowledge; analyse Knowledge quality; create/import/update/inspect Skills; analyse Skill quality; submit quality reports; perform Design & Architecture QA; submit QA findings; request authorised corrections.
* **Human-only operations:** deleting Crew Members, Knowledge or Skills; removing protected revision history; granting elevated permissions; changing security policy, global recruitment limits or resource/cost limits; Design Freeze, protected Development and release approval; Factory Reset; approving destructive operations. A SKILL.md instruction is not a security boundary: enforcement needs backend authorization **and** Engine/Tool isolation. If an Engine has unrestricted host access, Human-only deletion is **not guaranteed** for it and autonomous access to it must stay blocked until isolation exists.
* **Recruitment policy** (future): autonomous recruitment on/off; workspace, per-Crew and per-project limits; allowed roles; maximum depth (no recursion around limits; a recruit does not inherit recruitment permission); concurrency, resource, token and cost budgets; allowed Engines, Brains/models, Skills, Tools; project and workspace boundaries. Recruiting must not start unrestricted execution, provision paid services, create accounts, install software, change host permissions or global Engine config, and a recruit whose Engine/Brain is unavailable is not execution-ready.
* **Knowledge/Skill updates** append recoverable revisions (never disguised deletion); active executions keep their pinned `(skill id, revision, digest)`.
* **Quality detection** (lightweight, deterministic first): exact hash → normalised hash → existing SQLite FTS5 candidates → bounded text similarity → optional authorised, budgeted Brain analysis. Skill packages are compared by package digest including supporting files. No embeddings, vector database, external service, continuous scanning or unbounded pairwise comparison; findings are deduplicated by resource id + revision; similarity is only reported when actually computed; reports go through the in-app notification system and never trigger deletion, archiving, disabling or destructive merging.
* **Design QA severity:** P0 and P1 block development; P2 must be explicitly accepted; P3 is recorded. Intended future flow: Project Discovery → PRD → Design & Architecture → Prototype → Design & Architecture QA → Human Approval / Design Freeze → Development, with correction loops, preserved QA history, and invalidation of approval when an approved artifact changes materially. Three distinct gates are planned: Design QA, Development QA, Release QA.
* **Notification events to prepare (not emitted yet):** Workforce (recruitment completed / blocked / limit reached / approval required); Knowledge (acquired, updated, duplicate, redundant, conflicting, outdated); Skills (acquired, updated, duplicate, redundant, conflicting, potentially unsafe); Design QA (started, findings created, critical defect, correction requested, failed, passed, Design Freeze approval required, approved design changed). They must link to real resources, deduplicate unchanged findings and reuse the existing durable in-app notifications/SSE; external channels remain optional.
* **Audit record** for autonomous operations: actor identity and type, Crew Member, project, execution id, operation, affected resource, previous/new revision, authorization result, operation result, timestamp, correlation id; no secrets; autonomous actions distinguishable from human ones; history never overwritten.
* **Engine independence:** Crewbit owns Crew identity, Skill Registry, Knowledge, authorization, recruitment policy, orchestration, audit, notifications, quality gates and approvals; Engines execute authorised work through adapters, and no Engine skill directory or global configuration is modified. Equal capability across Engines is not claimed.

## Autonomous use (#186 slice 3)
Assigned, enabled Skills are injected as bounded prompt text with revision and digest recorded; nothing is executed and a Skill grants no permission or Tool. Crews with the `skill_write` grant may create/update custom Skills through `crewbit_skill_*` (built-ins are protected; editing one creates a custom derivative). Deletion remains human-only. Having a `SKILL.md` does not make a built-in Skill operational: Design QA Testing only gets knowledge search and report tools, with no fabricated validation.

## Project Discovery (#226)
Discovery uses only Skills already assigned to the selected Crew Member, narrowed to the owner's selection, preferring `project-discovery`, `requirements-analysis` and `prd-generation`. At most three are included, with revision and digest recorded. Assigning none is allowed. No Skill is added or changed.
