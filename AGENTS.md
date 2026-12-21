# AGENTS.md — mandatory Crewbit contributor contract

Applies to Orca, Codex, OpenCode, Hermes and all humans/automation writing code. This is versioned PROJECT governance, not private agent runtime state.

## Read first
Read START_HERE.md, current issue, relevant design-reference sections, architecture, API, security and task acceptance. Preserve owner-approved frozen UI and technical v1.3 local-first/optional-integration and co-author attribution invariants; no feature scope expansion. Never treat demo data, HTML, QA numbers or example commands as production truth. When blocked, stop safely and state the blocker; never fake a successful action.

### Standing design authorization (T00–T25)
The approved v1.3 technical/design baseline is standing authorization for implementation of all documented T00–T25 requirements. The owner's instruction to continue the next eligible task authorizes its complete scoped lifecycle (dependency verification, issue/branch preparation, backend/storage and migration work within approved contracts, frontend/integration work, tests/scans, commit/push, PR to `development`, bounded CI recovery, and Project synchronization with read-back). Do not request redundant design or issue approval comments for work already covered by the baseline. Request additional approval only for material deviations, security exceptions, scope expansion, destructive operations, permission changes, additional cost, or genuine unresolved blockers. Coding agents must not execute protected-branch merges; human merge authorization and execution remain separate from task continuation authorization.

Repository baseline (T00, 2026-12-19): public MIT `Crewbit-Agent/crewbit`; `development` is the canonical integration branch and `main` is the production branch. Both carry active no-bypass rulesets; required approving review count is `0` for solo-maintainer compatibility and required CI checks are deferred until T01 real checks are verified (see `TESTING.md`). Only one write-capable maintainer exists, so independent review is not available and must never be claimed. Never commit internal planning, design sources/assets, credentials, or local checkpoints.

## GitHub issue/branch policy (hard gate)
- Integration branch is exactly `development`; `develop`, `main`, `master`, default branch aliases and any other PR base are forbidden for task merges. Only owner may establish initial branches/repository and perform a separate production promotion. Do not create a release PR to main on behalf of an agent.
- For EVERY task (features, bugfixes, docs, refactors, migration, tests, security, chore) create or claim exactly one actual GitHub issue BEFORE code changes. Include task ID, user goal, scope/non-goals, relevant docs, dependency links, acceptance, tests, risk and rollback. Check duplicates; never create duplicate issues for retry.
- Fetch and confirm clean state; create exactly one dedicated `issue/<number>-<short-slug>` from current remote development using a separate worktree if parallel. Record issue number and branch. Confirm branch before edit/commit/push. If development missing, repo inaccessible, uncommitted unrelated work, or issue unavailable: block; no silent local substitute or resetting others' changes.
- Work only in scoped files. One issue per branch and one active PR per repository-changing issue. A non-code task still needs a real issue and branch; if no change is needed, record owner-verified evidence and close explicitly rather than fabricate an empty PR. Never combine issues; dependency changes need separate issue or explicit CR. Revisions before merge use same issue/branch/PR and invalidate approval; after integration continue unfinished scope on the same issue with a fresh branch and PR from current origin/development.
- Commit meaningful chunks with `type: summary (#issue)`, no unrelated files. Inspect `git status --short`, `git diff --check`, staged diff/file list, run secret scan before push. Do not use blanket git add -f, force push, destructive reset/clean, commit credentials, change branch protection or edit tests merely to make checks green. Scope fixtures to fake data.
- Open draft PR from issue branch with explicit base `development`, link issue (`Refs #N`), include scope, changes, tests with actual output, risks/rollback, screenshots when relevant, acceptance checklist, head SHA. GitHub's default-branch closing semantics may not close an issue on merge into development; use explicit verified close only after final acceptance and confirmed merge; do not rely on closing keywords.
- Mark ready only when required checks on current head SHA pass. Human review/approval must bind current head SHA; any new commit/change request invalidates it. Check fresh base, conflicts, CI, security, slice safety, and owner approval before merge. Agent may request merge only; only the owner merges any PR. Never bypass required checks; no self-approval, no direct pushes to protected branches, no agent merging to main. Delete only merged clean issue worktrees/branches after verifying no unpushed changes and retention policy. Close issue exactly once after confirmed merge and final acceptance and update Kanban.
- If protection unavailable on the repo plan or insufficient permissions, fail closed for unattended merges. Owner may establish enforced protection via supported plan; no fallback that grants broad write/bypass.
- Owner-controlled release process is separate, not a task merge; no AI write token for main. Agent can prepare changelog/checks/approval request in development only.

## Commands (examples; verify repository and actual issue first)
The owner establishes development and remote before these commands. Replace N/slug with real values. Orca may invoke an equivalent GitHub integration if available.
```sh
git fetch origin
git status --short
gh issue view N
git worktree add -b issue/N-short-slug ../crewbit-issue-N origin/development
cd ../crewbit-issue-N
git branch --show-current
# after implementation and verification, stage explicitly
git add -- path/to/changed-file
git diff --cached --check
git diff --cached
git commit -m "feat: scoped change (#N)"
git push -u origin issue/N-short-slug
gh pr create --draft --base development --head issue/N-short-slug --title "..." --body-file /path/to/local/pr-body.md
gh pr checks
```
Do not run example placeholders literally. Avoid credentials in arguments/output. Agents must never merge PRs.

## Execution loop
PLAN → issue/branch → bounded implementation → test → inspect diff → push/PR → CI/review → request merge → verify merged → owner UAT → continue same issue or close after full acceptance. Update issue with truthful checkpoint and exact next action. Save local session checkpoints outside repo or in ignored `.crewbit-local/`. Persist evidence without secrets to issue/CI artifacts. At context/time limit stop gracefully; include issue, branch, commit SHA, changed files, verified tests, pending tests, blockers and next action. Resume checkpoint, not full conversation; read files incrementally. No raw transcripts.
- Use no real provider credentials in tests; default offline fixtures. Never turn sandbox off to fix a test.
- Code review: separate author/reviewer; AI review is supplemental, not human approval. At the T00 baseline only one write-capable maintainer exists, so independent review is unavailable; record that limitation and still require explicit human authorization on the current head SHA before any merge.
- Every PR includes tests commensurate with risk. Versioned reproducible tests are REQUIRED, local scratch tests and results are ignored. If owner demands no tests in main repo, stop for decision on a separate private CI test repository and equivalent gates, never skip tests silently.
- Keep code small and modular; avoid premature microservices, heavyweight UI canvas libs or full conversation context.
- Respect database migration immutability, safe rollback, scoped API access, logging redaction, explicit error handling. No changes to frozen tokens/layout without CR.
- Required checks (see TESTING): Rust fmt/clippy/test, frontend lint/check/unit/build, contracts/migrations, applicable E2E/axe, secret/dependency scans, branch policy, relevant benchmark. Failures block; unsupported tests explicitly untested, not passed.
- Never commit .env, keys, vaults, DBs, session traces, local AI configs/caches, generated builds, QA scratch, or user data; keep .env.example placeholder-only, lockfiles, migrations, source tests, CI workflows, licensed assets and this AGENTS.md tracked.

## Mandatory v1.1 implementation invariants
- Crewbit is local-first self-hosted: server-side persistent SQLite and isolated file storage, not browser-only or hosted cloud. Create local project before repo network provisioning; manual drafts work offline from external services. GitHub remains mandatory for actual coding tasks: no dispatch before verified issue/branch and protection; never fabricate remote status or bypass development-only PR. Preserve backups, unpushed changes and audit.
- ZERO configured agents and ZERO optional external integrations must be valid startup/manual mode. Do not hardcode Hermes/9Router/Orca as startup dependency. Implement AgentAdapter port, validated Hermes, OpenCode and Codex as initial P0 targets, alternate adapter E2E proof without Hermes before release; future adapters capability-based. Gate AI actions by actual capability and credentials, not by runtime name. Reassignment must fence prior work and verify portable checkpoint; never transfer private session tokens.
- Native SQLite/FTS5/Markdown knowledge always works. Ask owner/use UI preference whether to use Obsidian (default No). If Yes, validate owner-approved server-visible vault path + read/write mode; check status periodically only while enabled; invalid/unavailable → pause external sync, show reason/staleness, keep native knowledge working. Never infer opt-in from installed app, install Obsidian, scan home, write read-only vault, auto-delete or silently overwrite conflicts. Preserve existing Settings/Integrations/Knowledge pages (27 modules unchanged).
- Add regression tests proving clean startup and local project/knowledge CRUD with no Hermes/Obsidian/agent/model gateway; verify optional adapter and vault failure paths; no mock success in production. Read START_HERE.md / PRD §6 / ARCHITECTURE §9–11 before modifying those areas.

## Mandatory v1.3 final GitHub integration and co-author rules
- Read GITHUB_ATTRIBUTION.md before SCM work. Preserve v1.1 local-first/no mandatory Hermes or Obsidian. Git co-author attribution is independent of auth; no official App, token broker or central service. Implement supervised Git/gh, support scoped separately authorized automation token where provider allows, optionally owner-owned App for unattended. Never grant owner release credential or raw GitHub write token to worker. The earlier shell examples apply only to authorized build-time coding workflow, not a managed worker or bypass.
- Official Crewbit identity from maintainer-verified public manifest (real GitHub login/id and linked public email). Identity pending until verified; no placeholder commit, guessed IDs or credentials. Owner explicitly opts in per repo, default off; substantive Crewbit-assisted commits get one canonical Co-authored-by trailer through trusted SCM or supervised commit. Preserve real primary author/committer/actor and genuine other coauthors; no empty commit, spoof, unconditional branding, fake human credit, global git config mutation or historical rewrite. User approval alone not human authorship; no official identity is needed to use local core.
- Verify actual issue/branch/repo/actor, head, consent revision, required CI and human approval; parse final message and verify linked account coauthors (not REST primary author only), protect main at GitHub for human-only release and development PR-only. Fail closed on missing policy/scope; do not use owner/broad PAT fallback or permit worker raw remote operations. Agent only requests merge into development; independent human release development→main with own credential outside runtime. Preserve actual contributors and verify resulting default-branch SHA ancestry after release.
- Record trailer/linked association, default reachability, Contributors API and owner-observed sidebar separately. No guaranteed avatar listing, false evidence or dummy commits to alter counts. Real App-free attribution acceptance required for official claim; separate scoped automation and optional App tests, official account unavailable if unverified. Live test repos/credentials only with explicit owner authorization.

## Mandatory GitHub Project lifecycle synchronization (reconciliation v1)
For every repository issue lifecycle transition (including T00–T25 roadmap tasks, bug fixes, corrective work, documentation, developer-experience, security, and governance issues), synchronize the Crewbit Development GitHub Project explicitly; issue closure or PR merge alone is never sufficient evidence.

- **Started:** set Status `In Progress`, Execution State `Running`, Started At to the actual observed start date, and evidence-based Progress.
- **Implementation/testing:** keep Status `In Progress`; record evidence-based Progress, actual Execution State, and the verified CI result for the exact head SHA.
- **Awaiting human merge:** keep Status `In Progress`, use the existing review-waiting state (`Awaiting CI`, `Awaiting Review`, or `Awaiting Merge`), keep Progress below 100%, and record actual CI status. Never merge automatically.
- **Verified completion:** only after acceptance criteria, applicable tests, CI, human authorization, and merge into `development` are all verified may Status become `Done`, Progress `100`, Execution State `Completed`, CI `Passed`, and Completed At be set to the actual verification date. Close the issue explicitly only then.
- **Failed/blocked:** preserve the actual state, record Blocked Reason and Retry Count, and never mark incomplete work `Done`.

After every Project mutation, read back the item through the GitHub API, compare every intended field, report partial synchronization failures, retry transient failures with bounded retries, and persist the verified snapshot in ignored `.internal-state/`. Before starting another task, reconcile the previous issue, PR, CI, dependency, and Project fields from current remote evidence. This rule does not authorize changing workflows, rulesets, or reopening an issue; request owner authorization for those actions.

## Development runner mode
The owner-default `make dev` workflow runs only Rust Axum and serves the compiled SPA on loopback port 8080; it never requires or manages Vite port 5173. Use `make dev-hot` explicitly for HMR. Agent worktrees must isolate runtime state and ports with `CREWBIT_RUNTIME_DIR`, `CREWBIT_BACKEND_PORT`, and `CREWBIT_FRONTEND_PORT`, and must stop managed services after testing.

## UI acceptance and design conformance
UI-related tasks require actual browser verification against the approved OpenDesign baseline, including documented routes, responsive behavior, themes, locales, accessibility, and real backend integration. CI success or compilation alone is insufficient. Temporary scaffolds do not satisfy production UI acceptance. Backend-only tasks may be marked complete only when their issue explicitly limits scope to backend work. Unverified acceptance criteria must remain explicitly unverified, and every lifecycle transition requires truthful GitHub Project synchronization.

## Strict OpenDesign implementation contract
`docs/design-reference/Crewbit-Design-Source/` is the authoritative visual and interaction source. UI work must convert its approved structure, tokens, components, assets, navigation, themes, locales and responsive behavior faithfully into native Svelte components. Unauthorized redesign, simplification, replacement, removal, or prototype-demo impersonation fails acceptance. Final UI acceptance requires source mapping, actual Rust-hosted browser screenshots, visual comparison, functional/API evidence, and explicit unverified limitations; green CI never overrides visual failure.

## Full OpenDesign UI/UX Implementation Contract
The complete `docs/design-reference/Crewbit-Design-Source/` directory is the binding UI/UX specification for the entire application. Contributors must directly port its approved HTML structure, class names, CSS selectors/tokens, assets, JavaScript interactions, responsive breakpoints, dialogs, overlays, themes, locales, loading/empty/error states and keyboard behavior into native Svelte/TypeScript. No redesign, simplification, generic placeholder, iframe, arbitrary token, or component-library substitution is permitted. Every approved screen and interaction outside the 27 modules is in scope. Production data must come from Rust APIs/SQLite; unavailable capabilities retain the approved interface with honest state. Completion requires source mapping, authenticated Rust-hosted browser evidence, side-by-side screenshots, DOM/CSS geometry comparison, accessibility and functional tests, and the 756-case matrix; compilation or CI alone never establishes conformance. Any intentional deviation requires explicit owner approval.


### Absolute OpenDesign source resolution
When working in a worktree, resolve the authoritative source exclusively from `/Users/muhammadabid/Project/Crewbit/sc/docs/design-reference/Crewbit-Design-Source`; ignored design directories may be absent from worktrees. Do not infer source availability from the worktree.

## Development branch UAT policy
- `issue/*` branches are for scoped implementation and automated testing; `development` is the canonical integration, owner review, manual testing and UAT branch; `main` is production.
- Routine owner testing must work from a clean checkout with `git pull --ff-only origin development` followed by `make dev`; no issue worktree or branch switch is required.
- An implementation slice may merge into `development` before full feature acceptance when current-head required CI, security, authentication, persistence and regression checks pass, remaining acceptance is explicitly documented, and the owner authorizes integration testing. Integration merge is not task completion.
- Keep incomplete issues In Progress; sequential post-merge slices for the same issue use a fresh dedicated issue branch and one active PR. Mark Done only after full acceptance, applicable checks and owner verification. Never promote `development` to `main` before release gates pass.

## Immutable OpenDesign Style Contract
The absolute source `/Users/muhammadabid/Project/Crewbit/sc/docs/design-reference/Crewbit-Design-Source` is immutable and authoritative. Production CSS must be byte-for-byte copies with preserved import order, selectors, tokens, media queries, assets and typography. Do not patch, reinterpret, override, simplify or invent visual styling. Port original HTML hierarchy/classes directly into native Svelte; only application data, events and state may differ. Any incompatible stylesheet must be reported rather than modified. Maintain a SHA-256 source/copy manifest and audit custom visual CSS before integration.

### Owner-only merge and post-integration UAT
Prepare each slice for owner merge into `development` as soon as exact-head required CI and integration safety checks (security, authentication, persistence and regression) pass. Record scoped test evidence, remaining criteria and known visual differences. Full feature completion, visual parity, final acceptance and owner UAT are not integration prerequisites. Only the owner merges PRs. Owner UAT follows integration on `development`.
Use `Refs #N` without closing keywords for intermediate PRs. Keep unfinished issues open and In Progress. Address feedback under the same issue on a fresh dedicated branch from origin/development and a new PR. Only the owner may promote development to main after full visual and functional acceptance, security validation, accessibility, regression tests and performance benchmarks pass.
