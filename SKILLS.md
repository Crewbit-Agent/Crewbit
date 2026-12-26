# Skills — Skill Registry, catalog and user guide

A **Skill** is reusable expertise for your Crew: instructions, procedures and supporting resources ("what your Crew knows how to do"). A Skill is not an Engine, a Brain, a Tool or Knowledge, and it **never grants permissions**. Skills are untrusted text: they cannot override owner permissions, security policy, tool authorization, repository governance, human approval or credential restrictions.

Workspace → **Skills** is the single registry for three origins that share one API, one storage model, one lifecycle and one future assignment mechanism:

| Origin | What it is | Edit | Duplicate | Enable/disable | Export | Remove |
|---|---|---|---|---|---|---|
| **Built-in** | 20 skills shipped inside the Crewbit binary, installed automatically and idempotently at start (no download, no network) | no (protected) | yes → Custom | yes | yes | no (protected) |
| **Imported** | Brought in from GitHub, an https URL, an upload or an authorised server folder, after an owner review | no (duplicate to edit) | yes → Custom | yes | yes | yes (confirmation) |
| **Custom** | Written by the owner in the editor (or a duplicate) | yes (new revision each time) | yes | yes | yes | yes (confirmation) |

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
* Categories: planning, design, engineering, data, quality, security, operations, knowledge, writing, general.

## Built-in catalog (20)

Written once, technology-agnostic. Each skill defines purpose, use cases, required inputs, procedure, deliverables, quality criteria, constraints and escalation conditions. Project-specific rules and the owner's instructions always take precedence; "Git & GitHub Workflow" tells the Crew Member to follow the *repository's own* governance rather than embedding any branch convention.

| Category | Skills |
|---|---|
| Planning | Project Discovery · Requirements Analysis · PRD Generation (+ `references/prd-template.md`) · Roadmap Planning · Task Decomposition |
| Design & Architecture | System Architecture (+ `references/adr-template.md`) · Database Design · API Design · UI/UX Design · Prototyping |
| Development | Software Development · Code Review · Debugging · Refactoring |
| Quality & Security | Software Testing · Security Review (+ `references/checklist.md`) · Performance Optimization |
| Operations | Git & GitHub Workflow · CI/CD & Deployment |
| Knowledge | Technical Documentation |

The audit found no earlier bundled skills (only inert drafts, below), so nothing was merged or renamed. Built-in content is English; the interface around it is localized. A newer Crewbit release appends a **new revision** to a Built-in skill; your enabled/disabled choice is kept. A skill you created with a Built-in name is never overwritten, and new Custom/Imported skills cannot use a Built-in name (duplicate the Built-in and rename the copy).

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

No Crew-to-Skill relationship exists yet (the old `agent_skills` plan in DATABASE.md is superseded by this contract); no skill is assigned to anyone automatically. The next milestone must:

1. Add `crew_member_skills(crew_member_id, skill_id REFERENCES skills(id) ON DELETE RESTRICT, PRIMARY KEY(crew_member_id, skill_id))` — `RESTRICT` makes removal of an assigned skill fail safely; the UI must then explain which Crew Members use it.
2. Let the owner pick several **enabled** skills per Crew Member from `GET /api/v1/skills` (search, categories, enabled filter are available); never default to all Built-ins.
3. Resolve only the assigned, enabled skills of the task's Crew Member with `SkillRepository::resolve(pool, ids)` (≤ 32 ids). It returns `{id, slug, name, revision, digest, skill_md, files[]}` for enabled skills and reports `disabled`/`not_found` ids separately. Record `(skill_id, revision, digest)` on the execution.
4. Keep delivery Engine-specific and capability-gated. Nothing in the registry claims native skill injection for Hermes Agent, OpenCode, Codex, Claude Code or an HTTP adapter; Crewbit does not write into any Engine's global skill directory. Skill text must be delivered inside bounded context assembly, framed as untrusted instructions subordinate to the task, permissions and approvals.

## API summary

`GET /api/v1/skills?q=&origin=&category=&enabled=` (metadata + counts) · `POST /api/v1/skills` · `GET|PATCH|DELETE /api/v1/skills/{id}` · `POST /{id}/enabled` · `POST /{id}/duplicate` · `GET /{id}/export` · `GET /{id}/files?path=` · `GET /capabilities` · `POST /imports/preview` · `POST /imports/{token}/confirm` · `DELETE /imports/{token}`. Contract: `contracts/openapi.json`.
