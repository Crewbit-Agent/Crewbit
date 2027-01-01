# Crewbit — Testing, CI & Quality Gates
Prototype QA is evidence for UX only. Source reports: docs/design-reference/QA_REPORT.md and QA_PROGRESS.md. Production tests must be rerun on actual build and real backend. Track reproducible source tests/CI workflows/synthetic fixtures; ignore local harnesses, traces, screenshots, caches, coverage/test outputs, auth states and live credentials. Do not commit or attach raw provider logs/user data.

## Test pyramid
- Rust domain unit: state transitions, dependency DAG, immutable approval, scoped policy, retry/fence/backoff/circuit breaker, cost math, redaction, canonical digest, path policy, password setup, validation. Use fake clock, temp DB and mock adapters.
- Rust integration: real local SQLite migrations from empty and prior version, FK and constraints, CAS concurrency, outbox transaction/replay after crash, backup/restore, auth/cookies/CSRF/scope, SSE replay/resync/revocation, webhook signature/dedup/order, wrong branch policy, stale SHA/revision, idempotent repo/issue/branch/PR effects.
- TS unit: component-tree reducer, CSS/HTML deterministic serialization, responsive overrides, instance rebase, scoped AI patch, undo/redo, localization completeness, state mapping, API contracts.
- API contracts: OpenAPI schema snapshots/DTO compatibility with frontend; auth/error/cursor/ETag/idempotency; MCP tool schema/capabilities/denied effects.
- Playwright E2E with real local backend and deterministic fake external providers; no prod token. Seed synthetic test data only via test harness, unavailable in release binary. Test auth and mobile/keyboard, no mock success in prod. Compare viewport screenshots with final reference after assets supplied/owner review. Accessibility axe + separate manual.
- Optional scoped real integration smoke on owner-approved private test repo/vault and model budget: repo/issue/branch/PR→CI→human approval→development merge→close; actual selected adapter handshake + scoped MCP + configured gateway streaming/usage/timeout (Hermes and 9Router optional; real non-Hermes end-to-end gate required); optional Obsidian validation/conflict and rollback, native knowledge without vault, notification channel opt-in. Never use live customer repo or bypass remote rules. If unavailable, record blocked/not tested, disable integration or delay release.
- Fault injection: process kill each side-effect boundary (after GitHub creates, before app persists), duplicated/reordered webhook, 429, 413, stream stall, provider 5xx, dead worker, expired lease, API timeout, network disconnect, disk full, DB busy, resource threshold, budget exhaustion, SSE reconnect. Ensure no duplicate issues/branches/PRs, no stale writer or silent completion; recovery from actual checkpoints.

## Regression matrix
27 frozen routes × Dark EN/Dark ID/Light EN/Light ID × 1920×1080, 1440×900, 1280×720, 1024×768, 768×1024, 390×844, 360×800 = 756 view checks; editor 28 separate interaction/layout variants. Verify title/tab/breadcrumb, routes/controls, focus, no missing translation, assets, overflow/clipping, console errors, genuine data state. Test modal/drawer all groups and width cases, 200% text zoom per 108 theme-locale-route combinations, keyboard splitters/24px handles/44px mobile controls, controls not decoration, states/loading/errors/degraded. Add default empty dataset and large fixtures. Production tests do NOT assert old demo count of 12 tasks. Preserve the UX behavior in DESIGN §3–§10.
Editor functional coverage: select deepest/parent/multi, canvas↔layers; drag multi, resize, group/rename/duplicate/hide/lock/reorder and keyboard undo/redo; property changes and device constraints; variants/override/rebase/reset/detach; assets+image caps; draft persistence/conflict/compare/approve/restore; code edit/diff/reconciliation/export; scoped AI proposal/apply/discard; pin to revision task; sandbox network and malicious payload denial; stress 12 route cycles and no growing listeners. Validate desktop and drawer mobile layouts. Auth production matrix: correct/wrong, local setup proof cannot use default to log in, rate limits, revoke/expiry, route restore, cross-tab logout, direct API/SSE/download after logout, no `?preview=1` bypass or preview modules in build. Test actual secure cookie over TLS; separate test-only local config.
Accessibility: axe 108 basic + 60 editor/auth states at least, review incomplete manually, screen readers VoiceOver/NVDA, keyboard-only, reduced motion, color contrast, 200% zoom; Safari/WebKit/Firefox and physical mobile smoke before release. Record unmet tests as untested, never claim WCAG certification on axe alone.

## GitHub Actions required checks
Use pinned toolchain/actions, deterministic lockfiles (Cargo.lock, package manager lock). Default GITHUB_TOKEN contents:read; actions only minimal explicit permissions. CI triggers pull_request base development (also separate policy workflow rejects wrong base if opened), push development post-merge, nightly matrix/manual; verify issue linked, actual issue branch from development, scope, no secret files, no bypass. Required check names fixed and unique in branch protection after the T01 bootstrap and owner authorization:
1. policy (branch/issue/no secrets/tracked file checks, docs decision if relevant)
2. rust (cargo fmt --all -- --check; cargo clippy --workspace --all-targets --locked -- -D warnings; cargo test --workspace --locked)
3. web (npm ci or chosen locked pnpm equivalent; lint, typecheck, unit, build via package scripts defined T01)
4. contracts (migration upgrades, OpenAPI/TS, MCP, auth negatives)
5. e2e (critical smoke every PR, affected module tests; full 756 and editor matrix required final release and relevant UI changes)
6. security (secret scanning, dependency audit, advisory review, sandbox/policy tests, SBOM)
7. benchmark (size budget every PR, selected targeted performance tests; full BENCHMARK at release)

**T00 bootstrap procedure (deferred checks):** At the T00 baseline there are no GitHub Actions workflows and neither ruleset has required status checks. T01 creates the first real workflows with the check names above and runs them on the current PR head. Required checks are added only after actual runs on the current head are verified and the owner separately authorizes the ruleset change; no placeholder or fabricated checks are configured. Until then, PR-only, no-bypass, and explicit current-head human-authorization gates remain in force. After bootstrap, required check names must be unique and match the actual check contexts.

If relevant test matrix large, shard per theme/viewport with unique jobs/aggregation; no arbitrary sleep, fake "success" or unconditional continue-on-error on required tests. Cancel obsolete workflow runs per PR but report pending until current SHA checks pass. Release-specific tests may be separate manual owner gate; no release unless verified. Test check context bound to exact commit + verified integrated base; after stale approval or branch update require fresh checks/approval. Retain sanitized CI artifacts with limited TTL (e.g. 14d), summarize actual commands, passed/failed/skipped, scope, SHA, environment. Explicitly disclose external smoke blocked; no silently green mock substitutes.

### T01 implemented check scope

The first workflow is `.github/workflows/ci.yml`. It checks the exact PR head
SHA (not an implicit merge ref); `policy` requires the event's current
`development` base to be an ancestor of that head. All PR bases trigger policy,
so a task PR to `main`/`develop` cannot silently evade it. The read-only issue
lookup fails closed on missing access, a closed/nonexistent issue, a PR number,
or a mismatched `Refs #N`/`issue/N-slug`. It does **not** grant merge permission,
verify human approval, configure required checks, or authorize production release.

### T02 implemented scope: `crewbit-store` persistence foundation

T02 introduces the `crewbit-store` crate and the embedded `SQLx` SQLite
migration set (`migrations/0001`, `migrations/0002`). The store is additive and
covered by real tests; it does not yet wire HTTP handlers to storage. Scope
implemented and tested in this task:

- **Migration foundation** — fresh migration of every schema object, WAL
  journal mode, idempotent reopen that does not re-apply or mutate the migration
  set, and upgrade reopen that preserves written data.
- **Connection pool** — WAL, `foreign_keys=ON`, 5 s busy timeout, bounded pool
  (default 4), migrations run under the SQLx migration lock before any
  repository use.
- **Repositories** — `settings` (CAS revisions), `events`/audit (append-only,
  cursored SSE replay), `outbox` (idempotent keys, fenced claims,
  resolve-to-done/failed), `projects` (local-storage state + verified manifest
  digest + SCM state with CAS), `knowledge` (versioned notes, immutable
  versions, scoped FTS5 search). Repository methods take `&mut
  SqliteConnection` so the same path works on pool connections and inside
  transactions.
- **Invariants** — unique slug/storage relpath, FK constraints across
  projects/notes/outbox/history, cross-project scope denial (listing and FTS),
  and transaction rollback leaving no partial state.
- **Durable SSE replay** — events survive a reopen; a subscriber cursor
  (`Last-Event-ID`) resumes with only the missing tail.
- **Local storage state machine** — projects start `preparing`; `ready`
  requires a verified manifest digest; a mismatch flags `blocked` while the last
  verified digest is preserved so a matching observation restores readiness.
- **Outbox idempotency/fencing** — duplicate operation keys are no-ops, claims
  increment a fence, and a stale guard is rejected when resolving.

The `web`, `e2e`, and frontend-contract jobs are unaffected by T02 and keep their
T01 assertions. T02 does not implement or test password auth, HTTP routes, SSE
delivery to browsers, optional adapters/vault behavior, or MCP; those remain
**not implemented/not tested**, not T02 placeholders. See `DATABASE.md` for the
logical schema and `ARCHITECTURE.md` §2 for the crate layout.

| Check | T01 assertions; no future-feature success placeholders |
|---|---|
| policy | Versioned policy/budget unit tests; source-path hygiene; actual open GitHub issue, branch, link and base ancestry |
| rust | fmt, clippy `-D warnings`, workspace unit/integration/contract tests, locked dependencies |
| web | Locked install with dependency lifecycle scripts disabled; ESLint, Svelte/TS check, Vitest, production build |
| contracts | Regenerate OpenAPI TypeScript in a temporary directory and compare; validate real Rust health/problem responses against JSON schemas |
| e2e | Chromium + real Rust process + built SPA; health/negative HTTP, client-route fallback, desktop/mobile, no browser external requests, axe for the foundation page |
| security | Cargo audit including warnings, npm audit including dev dependencies, source snapshot and full-history Gitleaks (redacted), CycloneDX dependency inventories retained 14 days |
| benchmark | Release binary ≤50 MiB; each entry's initial static JS/import graph ≤150,000 gzip bytes (shared imports deduplicated; lazy chunks excluded); CSS size reported |

Local commands from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --locked -p crewbit-store --test integration
python3 -m unittest discover -s scripts/tests -v
python3 scripts/policy.py --include-untracked
npm --prefix web ci --ignore-scripts
npm --prefix web run lint
npm --prefix web run check
npm --prefix web test
npm --prefix web run contracts:check
npm --prefix web run build
cargo build --locked -p crewbit-server
npm --prefix web exec -- playwright install chromium
npm --prefix web run test:e2e
cargo build --release --locked -p crewbit-server
python3 scripts/benchmark.py
```

Security tools pinned in CI: Gitleaks 8.30.1, cargo-audit 0.23.0 and
cargo-cyclonedx 0.5.10. With them installed, run:

```sh
cargo audit --deny warnings
npm --prefix web audit
python3 scripts/scan_sources.py
gitleaks git --redact=100 --no-banner --gitleaks-ignore-path=.gitleaksignore --log-opts=--all
cargo cyclonedx --format json --all --target all --spec-version 1.5 --override-filename crewbit-sbom.cdx
```

Local hygiene without `--github-event` explicitly does **not** claim remote PR
policy verification. A GitHub CI run cannot be claimed before a pushed current
PR head has actually completed it. Secret-scan exceptions require separate owner
authorization; known historical findings remain blocking until resolved. Do not
replace a failed full-history scan with an incremental or ignored scan.

T01 does not implement migrations/storage, password auth, native project/note
CRUD, optional adapters/vault behavior, product routes, SSE or MCP. Their suites
below remain **not implemented/not tested**, not passing T01 placeholders. The
foundation's two viewport/axe checks are not the 756-view product regression
matrix, a production WCAG claim, or a kernel-level network-isolation test. The
size gate is not idle RSS/CPU, latency, Lighthouse, soak or target-VPS evidence.
SBOMs describe dependencies, not signed release provenance.

## Defect management / DoD
P0 security/data loss/blocking; P1 major core functional; P2 minor; P3 cosmetic. No P0/P1 unresolved for release, narrower PR must meet all its acceptance and introduce no known regression. Fix issue through same branch premerge or new linked issue postmerge. Rollback by owner-authorized revert issue PR to development, or release rollback documented. Agent requests merge, never self-approves. Stop if CI unavailable. Record evidence in PR and QA reports. Author verifies git status and relevant .gitignore patterns; use git check-ignore -v and git ls-files, scanner on staged and full history when appropriate. Test only fake tokens/dummy secrets; avoid printing actual candidates in logs.

## Required local-first / optional-dependency regression suite (1.1)
| Case | Expected evidence |
|---|---|
| Clean install, no Hermes/OpenCode/Codex/9Router or vault, WAN disabled | auth, core readiness, local create project/draft, PRD/wiki/prototype/manual planning, native notes/search/reuse/history, restart persistence pass; AI actions disabled with reason, no outbound probes |
| GitHub missing/429/offline during project create | one durable local project + isolated directory, SCM pending/blocked; no ghost repo, issue or branch; retry reconciles after connect; no coding dispatch/merge until verified |
| Project archive/restore/backup | local metadata/version/assets retained, consistent manifest, safe restoration; unpushed work not deleted; remote state revalidated |
| Adapter absent or disabled | no startup failure, no background probe/install/login, clear status; capability mismatch blocks dispatch |
| Real non-Hermes adapter selected, Hermes absent | authorized private test repo actual issue → branch → scoped run → PR into development → CI/owner approval → verified merge; no hidden Hermes dependency (release gate; blocked if not run) |
| Agent reassign after stall | old lease fenced and canceled, portable checkpoint/Git reconciled, no cross-runtime session leak or duplicate external effect |
| Obsidian default No/unconfigured | native search/edit/template/history pass; no vault scan, no mount, no sync, no detection of user's workstation |
| Yes with valid read-only vault | bounded validation/import preview, zero external writes, status connected. App installation not required |
| Yes with valid read-write vault | consented probe cleanup, preview + explicit sync, verify hash/version/provenance and no credential export |
| Missing/unmounted/path traversal/symlink/read/write denied | safe invalid/degraded reason, local native CRUD succeeds, sync paused, rejected paths not read/written |
| Vault drops mid-sync, reconnect | local notes and pending state preserved, last sync/stale shown, revalidation/hash reconciliation, conflicts never silently overwritten |
| Disable or config change during sync | old sync lease/config fenced, no new vault access, native data preserved, external files untouched |
Track branch, head SHA, actual commands, separate mock and real evidence. Run core zero-integration suite in required CI; real alternate adapter and enabled vault smoke only owner-authorized environment. No external vault required for native-only release; do not claim optional adapter/vault tested if not.

## Required GitHub SCM / co-author regression suite (1.3 final)
| Case | Required evidence |
|---|---|
| Disconnected/zero integrations | Core boot native CRUD, no agent/vault/SCM or official identity credentials, no vendor requests; no coding dispatch |
| Local connection modes | Real supervised App-free Git/gh owner operations + scoped read reconcile; separate supported expiring automation actor selected repo/least scopes, optional own App when configured. Verify actual actor and policy; unsupported capability blocked, no broad/owner PAT fallback |
| Identity and opt-in | Maintainer-verified real account ID/email manifest, default OFF, explicit consent/project isolation, invalid identity pending, opt-out races fenced, no official key or App installed for credit |
| Commit attribution | Meaningful real Crewbit-assisted change opted in, exactly one canonical trailer; multiple genuine coauthors preserved, dedup retries, no trailer when disabled/noncontributing, injected/forged identity rejected. Actual primary author and remote coauthor link proven via GraphQL Commit.authors/paginated or owner evidence, separate actor/run; REST primary author not sufficient |
| Scoped automation | Worker secrets/hook/config isolation; wrong repo/actor/task/head/base and stale approval denied, duplicate issue/branch reconciliation, revocation fences, no token in logs/UI/export; actual current-head checks and owner-approved PR development merge |
| Main protection | Real disposable test repo provider denial for automated actor main update + development direct push; no main PR/agent promotion or fallback; insufficient plan fails closed. No production destructive probe |
| Release | Owner's own credential outside runtime promotes development→main; reachable linked primary/coauthors on actual default, preserve/mapped SHAs and trailer. Real user contribution linked only when genuinely contributed; mere review not author |
| Contributors | Separate raw trailer/account linkage/default reachability/API observation/sidebar result; cache/202/rate-limit, unlisted bot/coauthor, GraphQL unknown, rebase/squash lost trailer; never claim visible from raw trailer or force history changes |
| App-free official identity proof | Two independent owner-authorized repo contexts with same genuine official Crewbit public identity, no official account token/App/private key/central service distributed; verify actual linked coauthor/default history, observe Contributors UI/API. If account pending, sandbox test identity mechanism proof, production official toggle unavailable; no publish claim before official proof |
| Existing regression | 27 routes, responsive/EN-ID/theme/editor/auth/zero agents/optional vault/backend gates unchanged, no mandatory network or new module |

Run deterministic unit/integration fixtures offline with synthetic data; real App-free mechanism proof and supported protected automation smoke required for core SCM release, official contribution claim additionally requires actual verified official identity (no placeholder). Real user-owned App only when supported/configured; no App requirement for attribution or core. Evidence links and actual tests, no mock success. Contributor listing remains GitHub-controlled; truthful unavailable/not_listed status not fabricated. See GITHUB_ATTRIBUTION.md.

### T01 security exception and branch-origin validation
The owner-authorized Gitleaks exception is limited to the single historical fingerprint recorded in `SECURITY.md` and `.gitleaksignore`; source scans do not use it. Local release-readiness validation runs source, full-history, `origin/main`-equivalent history, and `origin/development`-equivalent history checks with Gitleaks 8.30.1. CI runs the source and full-history checks and fails on unrelated findings. A temporary-directory synthetic secret test must continue to fail Gitleaks, proving the exception is not a broad allowlist.

The `policy` check validates task PRs against `development`. A release PR to `main` is accepted only when its source ref is exactly `development` and both head and base repository IDs equal the current repository ID. Fork PRs cannot satisfy this by naming a branch `development`. `.github/workflows/release-origin.yml` repeats this metadata-only check under `pull_request_target` without checking out untrusted code. Neither workflow grants merge or release authority; protected-branch merges remain human-authorized.

## UI design-conformance gate
For UI-related work, run the Rust-hosted production SPA and record browser evidence against the approved OpenDesign v1.3 screens. Verify affected routes, real API integration, responsive viewports, Dark/Light themes, EN/ID localization, keyboard/accessibility behavior, console/network errors, and loading/empty/error/unavailable states. Compilation, unit tests, or CI alone do not establish visual conformance; unsupported or unverified acceptance criteria must be reported as such.

## Development integration and UAT gate
The branch roles are fixed: `issue/*` is implementation plus automated testing, `development` is integration/manual testing/UAT and owner review, and `main` is stable production. The owner’s routine UAT command is:

```sh
git pull --ff-only origin development
make dev
```

No issue worktree, Vite server, or branch switch is required for routine testing. A safe implementation slice may be merged to `development` before complete feature acceptance only when all required checks pass on the exact head SHA, security/authentication/persistence and existing functionality are preserved, outstanding acceptance criteria are written in the PR/issue, and the owner authorizes integration testing. Such a merge is an integration checkpoint, not completion: the issue remains In Progress and later slices use a new dedicated branch with only one active PR. `Done` requires full acceptance, applicable tests, CI and owner verification. Production promotion from `development` to `main` remains owner-controlled and requires all visual, functional, security, accessibility, performance and release gates.

### Owner-only merge and post-integration UAT
Prepare each slice for owner merge into `development` as soon as exact-head required CI and integration safety checks (security, authentication, persistence and regression) pass. Record scoped test evidence, remaining criteria and known visual differences. Full feature completion, visual parity, final acceptance and owner UAT are not integration prerequisites. Only the owner merges PRs. Owner UAT follows integration on `development`.
Use `Refs #N` without closing keywords for intermediate PRs. Keep unfinished issues open and In Progress. Address feedback under the same issue on a fresh dedicated branch from origin/development and a new PR. Only the owner may promote development to main after full visual and functional acceptance, security validation, accessibility, regression tests and performance benchmarks pass.

### Local visual diagnostics

With the approved local reference, built SPA, server and Chromium available,
run from the repository root in a fresh evidence directory:

```sh
CREWBIT_COMPARE_MATRIX=1 npm --prefix web run test:e2e
python3 scripts/check_visual_matrix.py
```

Use the validator only after the full run succeeds. It checks coverage and PNG
dimensions, not freshness, fixture equivalence or visual acceptance. The 27
routes use seven viewports, two themes and two languages. Overview uses Atlas;
Kanban uses the board. The comparison removes only the demo preview strip in
the reference page DOM. Original source files are never edited. Raw preview
comparisons and extra dialog states remain available via the individual flags
without matrix mode. Keep screenshots and JSON in ignored local storage.

Resource Monitor matrix cases fix only the disconnected reference sample to
22 December 2026 at 12:00 browser-local time. The test verifies the localized
toolbar text and records it as `referenceCollectionTime`. The authenticated
SPA still displays the server timestamp and counts, so wrapping can vary.
Before comparing resources, the test reads the authenticated
/api/v1/resources/current counts once and supplies them to the reference.
Each case verifies both localized queue lines against that snapshot and
records the three counts in `queue`. An isolated telemetry run can have an
empty queue while the full suite retains jobs from earlier fixtures.

The Agents comparison reads the authenticated test project list, excludes
archived entries and sends only display names, synthetic IDs and display
stages to the local reference. It checks both ordered team rosters and
records `teamCount`. Compare runs with matching counts: earlier tests
create additional projects that change the grid height.

## T20 integration tests (no mocks)
Owner directive: no mock servers, fake CLI executables, dummy providers or simulated results anywhere in the integration tests. What remains is real: Crewbit's own HTTP surface over the real router and SQLite (`crates/crewbit-server/tests/integrations.rs`), real temporary directories for the vault, real FTS5, pure parsers for documented wire formats (no service is emulated), the outbound TLS/SSRF unit tests against a throw-away CA and loopback sockets (security fixtures, allowed by the owner), and Playwright against the real Rust binary with an empty `PATH` (so absent runtimes are reported as absent). Success against external services is never asserted in CI: it is Gate B evidence collected through the UI (`LIVE_VERIFICATION.md`) and, for the development host, `scripts/live_probe.py`.

## Scheduler tests (#207 slice 2)
`crates/crewbit-server/tests/crew_scheduler.rs` (21 deterministic tests): fixture-style, **not live acceptance**. Time is injected (`tick(now)`/`evaluate(.., now)`), the Engine is a counting stub runner that never contacts a provider, and no real Engine, provider, credential or notification channel is involved; one test runs the real loop on the wall clock for at most a few seconds. Covered: Manual never dispatches; Scheduled/Autonomous eligibility (assignment, dependencies, project, priority, unassigned only with policy); authorization required/revocation; no-work Heartbeat = zero runner calls/executions/usage events/live grants and bounded history; Jakarta/Singapore-overnight/New York-DST/24-7 windows; event coalescing and cooldown, idle workspace without a deadline; one winner under 6 concurrent claims; manual-vs-automatic exclusion; workspace automatic limit; budget reservation, period boundary, unmeasured usage kept, release on refusal; crash between claim and dispatch (both directions) and duplicate-key refusal; global/individual pause; blocked vs temporary backoff and no repeated notification; no automatic retry of failed work; missed Heartbeats after a restart; no credential material in any scheduler table; assignment/approval semantics. Browser: `web/tests/crew-schedule.ts` drives the real server (real loop, no Engine configured, so a ready task fails closed with `CREW_NOT_CONFIGURED`).

## E2E reliability and isolation (#207 Slice 3a)
- **Shared state.** The Playwright suite runs one worker against one disposable server and SQLite database (`scripts/e2e_server.py`: temporary data dir, empty `PATH` so no Engine is discovered, random owner secret, no provider credentials). Tests therefore share rows. `web/tests/isolation.ts` is an `afterEach` guard: the first moment an owner exists it records the Integrations and Crew Members present; after every later test it lists both through the real owner API, deletes anything new, asserts the deletes succeeded, and **fails the test that leaked**, naming it. This turns a cross-test leak (previously seen as an "Active" card in `integrations.ts`, which also failed on the `development` runs of the #204 and #208 merges) into a failure at its source. The guard never touches an id that existed at the baseline.
- **Notification badge.** The bell's unread counter (`[data-bell-badge]`) is an aria-hidden *indicator* positioned over the bell's corner, not a label. The #149 button-alignment audit (`buttons-logos.ts`) exempts exactly that element and nothing else, and now runs with three unread notifications seeded so the result never depends on earlier tests. With the exemption removed the audit fails deterministically (`icon/label vertical mismatch: notifications "3"`), which confirms the original CI failure was a test-classification defect, not a production defect. `notifications.ts` owns the badge: counts 0/1/3/9/10/99/100/137 (`99+` above 99), top-right placement, not covering the icon, not clipped or covered, 16px height, ≥10px font, ≥4.5:1 contrast, accessible name (`Notifications, 99+ unread` / `Notifikasi, 99+ belum dibaca`), live update (Read all removes it), modal open/close with focus restoration, widths 1440/1024/768/390/320 in English and Indonesian.
- **Reporting-cycle fixture.** `crew-health.ts` writes a reporting cycle directly to the database to prove the `crew_manager_acyclic` trigger refuses it. The Python helper now catches `sqlite3.IntegrityError` explicitly, asserts the message, rolls back and asserts the hierarchy is unchanged; no traceback is printed. The trigger is unchanged.
- **Python 3.14+.** SQLite helpers use qmark or named parameters only (no `?1` numbered placeholders with a positional sequence). `scripts/tests/test_project_usage.py` runs with `-W error`.
- **Scheduler isolation.** The e2e server runs the production scheduler (it is what `crew-schedule.ts` exercises) but has no Engine, no Brain and no provider credential, so nothing can start a run or reach a provider. Members that tests create are removed by the isolation guard, so a Heartbeat can never evaluate a member that belongs to an earlier test.
- **Diagnostics.** On failure Playwright keeps a trace and screenshot per failing test and, when `CI` is set, writes an HTML report (all under git-ignored `test-results/` and `playwright-report/`; nothing is stored for passing tests). Test credentials are per-run random values for a throwaway database. Uploading the report as a CI artifact requires adding an upload step to `.github/workflows/ci.yml`; that workflow change is **proposed, not applied**, pending owner authorization.
- **Open items.** Superseded by the Slice 3c timing audit below.

## Task continuity tests (#207 Slice 3b)
`crates/crewbit-server/tests/task_continuity.rs` (deterministic fixtures: real SQLite, real scheduler with an injected clock, real Execution Manager and real progress tools; the Engine is a scripted stub, no provider contact): the 11-step required scenario with a real restart (unfinished Task → persisted checkpoint → restart → next eligible session → new execution gets the latest context → verified work preserved → complete only when every step is verified); validated claims; tool binding/security; untrusted context and credential non-leakage; changed requirements; modified/missing artifact and repository change; failed execution → recovery review; manual Continue Task (one winner, stale revision, wrong Crew, Manual mode never auto-dispatches); pause/revocation/budget/missing Engine; failed checkpoint write; zero-token idle and recruitment default-deny. `web/tests/task-continuity.ts` covers the HTTP boundary (401/403/422/409/404). Fixture projects cannot be deleted through the product and existing suites rely on theirs, so the guard does not archive projects; the new and the scheduler test archive their own project and assert it (this fixed an unchecked archive in `crew-schedule.ts`). Scheduler determinism for E2E is described in "Task continuity: corrective pass" below. `CREWBIT_SCHEDULER=off` remains the kill switch. Not covered (3c): UI, 1/10/50/100 Crew benchmarks, CI diagnostics upload, remaining `waitForTimeout` audit, final 20-repeat gate.

## Task continuity: corrective pass (#207 Slice 3b)
- **Scheduler determinism for E2E.** No production control surface was added. `scripts/e2e_server.py` now sets `CREWBIT_SCHEDULER` explicitly (existing Slice 2 kill switch): the ordinary suite runs against a server with the scheduler **off**, so no unrelated test depends on the absence of Engines or Brains to prevent automatic dispatch. The tests that exercise the real scheduling loop (Schedule tab, scheduler slice 2, Health scheduling) moved to `web/tests/scheduler-loop.ts`, run by the Playwright project `scheduler` against a **second** disposable server (port 18081, own data directory, `CREWBIT_E2E_SCHEDULER=on`) and use the production code paths. Scheduler *time* is controlled in the Rust suites (`tick(now)`/`evaluate(.., now)` with an injected clock, no sleeps): working-window boundaries, Heartbeat eligibility, budget exhaustion, restart reconciliation and duplicate-dispatch prevention are in `crew_scheduler.rs` and `task_continuity.rs`. The loop E2E still polls observed state with Playwright's `expect.poll` (event-driven, bounded), which is the one remaining wall-clock dependency.
- **Budget tests** (`task_continuity.rs`): repeated individually valid executions cannot exceed the Task budget (including across a restart and via Continue Task), unknown/partial usage is charged at its limits and measured usage at what was used, failures/cancellations/restarts/config changes never reset it, concurrent Heartbeat vs Continue Task spend the last execution once, the implicit default is finite and not agent-writable.
- **Working-tree tests** use a real `git` repository fixture: unchanged tree with legitimate uncommitted work continues; unstaged edit, staging, new/edited/removed untracked file, new commit, other branch, detached HEAD, replaced repository, merge conflict, missing worktree are each refused with their real reason, with files byte-identical afterwards, claim/reservation released and one notification. Not covered: `git` being absent (it cannot be removed from the test process without unsafe `set_var`; covered by the `WORKTREE_UNVERIFIABLE` code path review and the empty-`PATH` E2E server).
- **Owner-setup mobile E2E investigation.** The original CI failure's artifacts do not exist (diagnostics were not uploaded then), so only logs remain. Evidence: the test is a single ~550-line flow with the 30 s default budget; it takes 17.2 s locally (20 consecutive runs with retries off, spread ±0.1 s), 22 s in two passing CI runs, and one CI run was cut off at 32 s; Playwright's "element is not stable" was the state of the animating dialog at the instant the test timeout hit, not a layout fault (`Test timeout of 30000ms exceeded` precedes it). Why that one runner was ~45 % slower is **not established** (runner contention is the likeliest, unproven). Targeted change: that single test's own budget is 60 s; per-action timeouts are untouched; no sleeps, no forced clicks, no global timeout or retry change. If it recurs the new diagnostics upload will show it.
- **CI diagnostics.** The e2e job uploads `web/playwright-report` and `web/test-results` (HTML report, failure traces and screenshots) only when the job fails, after `scripts/sanitize_playwright.py` scrubbed them (7-day retention; unit-tested in `scripts/tests/test_sanitize_playwright.py`).
- **Shared-state dependencies left for 3c.** The isolation guard removes leaked Crew Members and Integrations. Projects cannot be deleted through the product and ~30 existing tests deliberately share the fixture projects they create, so the guard does not archive projects; the new and the moved scheduler tests archive their own project and assert it. Not yet demonstrated isolated: project-owned data (Tasks, progress, executions) of older suites, notifications, and the shared first-run owner setup. Complete isolation is therefore **not** claimed.

**First real use of the diagnostics upload (exact-head CI, `8f508bd`/`f7fe0d4`).** The e2e job failed once on a scheduler-server test that assumed no Heartbeat had run; the sanitized artifact (HTML report, trace, screenshot) was uploaded and downloaded back: cookies, `X-CSRF-Token` and `Set-Cookie` values in the trace were `[redacted]`. The failure was a genuine race introduced by moving that test to a server whose scheduler is ON (saving a Scheduled member requests one evaluation); the assertions now hold either way and the test passed 40/40 repeated runs (scheduler project, retries off).

## Task continuity UI, timing audit and final verification (#207 Slice 3c)
- **New tests.** `web/tests/task-continuity-ui.ts` (real backend, UI sign-in so writes carry a CSRF token): Kanban Task panel, every verification state, checkpoint and lazy revisions, Continue Task dialog (rows, cancel, refusal creates no Execution, focus restored to the button), owner budget change, Crew card never "working" without execution evidence, Health `data-h-work`; a visual/accessibility test (axe, keyboard, 20 real renders at 1440/1024/768/390/320 × light/dark × EN/ID, plus empty/exhausted/error/loading via route-fulfilled fixtures — those four are mocked **display** fixtures, not backend evidence — and Crew, Crew detail, Health, Schedule, Notification Modal). Rust: `idle_crews_launch_nothing_at_1_10_50_and_100_members` (0 launches, provider requests, tokens, notifications and held reservations), `progress_get` is read-only without a row, revision lookup, execution-filtered revisions. Vitest: `taskContinuity.test.ts` (verification vocabulary, percentage rules, refusal codes EN/ID).
- **Timing audit (`waitForTimeout`, 65 occurrences).** Classified one by one: 60 were settles for CSS transitions/animations, theme or width changes, dialog reveal or post-navigation reflow → replaced by `settled(page)` (`web/tests/settle.ts`: two animation frames, then every finite Web Animation/transition finished, then two frames; no wall-clock). 5 were kept and commented because they are *negative observations* or input pacing, which cannot be expressed as a wait for a result: `bottom-nav.ts:10` (wheel-event pacing), `bottom-nav.ts` ×3 (150 ms dwell proving the bar does **not** collapse), `integration-runtime.ts` (600 ms dwell before asserting exactly one request). The bottom-nav search dialog click is now preceded by a visible-dialog assertion.
- **Isolation audit (not complete isolation).** Cleaned by the guard: Integrations and Crew Members. Not cleaned and shared by design: Projects (not deletable through the product), their Tasks, progress/checkpoints/revisions, executions, claims/reservations, notifications, policies/heartbeats, incidents, assignments, and the first-run owner. The new tests use their own project/crew/task ids and archive their project; they do not depend on other tests' rows, but older suites still share the fixture projects. Complete isolation is **not** claimed.
- **Scheduler determinism.** Time is injected in the Rust suites (no sleeps, no privileged HTTP endpoint); E2E projects `main` (scheduler off) and `scheduler` (on) are unchanged.
- **Performance.** See `BENCHMARK.md`: in-process 1/10/50/100 idle evaluation, process-level idle RSS/CPU/latency vs the 3b baseline `8d2c709`, initial JS gzip 135,489 B (≤150,000). Local `crew-health` p95 at 100 Crew with 10 concurrent clients is 115 ms (baseline 124 ms) — above the 50 ms target; reported as a miss, budget not relaxed. The 2 vCPU/4 GB reference profile was **not** tested.

### Crew recruitment approval (#216, Slice A)
`crates/crewbit-server/tests/crew_recruitment.rs` (real router, owner session + CSRF, real SQLite; no Engine or provider contact) covers: owner boundary (401/403/strict bodies/`CONFIRMATION_REQUIRED`/no decision tool for agents); pending request is not a Crew Member, survives restart, reading a notification decides nothing; owner edit → configure → approve creates exactly one Manual member with no inherited authority (stale revision, `ENGINE_REQUIRED`, unknown/unavailable Engine and model refused, replay safe, audit/history); 10 concurrent approvals → 1 created/9 replayed plus the database rule; approval revalidation (policy off, grant revoked, limits, depth, duplicates, archived recruiter); forged identity, cross-project and duplicate proposals; Task blocking (`RECRUITMENT_PENDING` in eligibility and scheduler, rejection keeps progress byte-identical, approval starts/completes nothing); bounded keyset listing. `crew_autonomy.rs` covers tool listing, owner-only field rejection, limits, idempotency. `recruitment_measurements` (ignored, release) prints latency/DB growth at 1/10/50/100 Crew. Not covered: live Model-driven proposals (see LIVE_VERIFICATION.md), approval UI (Slice B), reporting (Slice C).

Corrective tests (same file, #216): `the_owner_notification_commits_with_the_proposal…` (notification-store failure rolls the proposal back, retry succeeds once, duplicate/concurrent proposals notify once); `restart_restores_a_lost_pending_notification_once…` (restart recovery idempotent, read state independent, decided requests not restored, no Engine started); `decisions_record_resolve_and_wake_durably…` (crash after commit before wake: durable intent, `Scheduler::startup` redelivers and clears, replays add no notices); `a_decision_whose_notification_cannot_be_stored_changes_nothing…` (decision rolls back; 10 concurrent approvals → one member, one notice); `the_owner_configuration_contract…` (applied/recorded-only/not-configured, unknown fields refused, storage matches the contract); `security_regression…` (no legacy creation in source, execution credentials cannot approve/reject/cancel/edit, migration revokes recruit grants, a rejection is not resubmitted by heartbeats). Not covered: a real OS-level kill between statements (crash boundaries are modelled by transaction rollback and by calling the repository without the HTTP layer), live Engine behaviour.

### Crew recruitment approval UI (#216, Slice B)
`web/tests/recruitment-ui.ts` (registered from `foundation.spec.ts`; real Rust-hosted SPA, real owner session/CSRF, real SQLite, scheduler off, no Engine/provider/billable request) covers: the notification shows the persisted request (recruiting Crew, proposed member, justification, Project, Task count, status, time) with **Review Request**, and reading/leaving it decides nothing; discovery without any notification (Crew → Recruitment requests with a pending count); evidence, advisory Tools/Knowledge and the configuration contract panel; nothing pre-selected (Engine/Brain/Model "Not configured", Model disabled until a Brain is chosen, searchable Model list from the Brain's catalog, no free-text model input); client validation focuses the Engine control; explicit confirmation (Cancel creates nothing); a double-click on **Approve & Create** creates exactly one member; the outcome shows the real Engine/Brain/Model/Manual/readiness and the remaining configuration; the backend agrees (one member, Manual, no inherited grants, `report` only as chosen, no executions); decision history and the resolved notification; rejection keeps Task progress byte-identical and shows reason/outcome in Task Continuity (Continue Task disabled with its reason while pending; the waiting banner is gone after the decision); stale revision, concurrent decision and revoked recruitment permission are shown from the backend and create nothing; missing integrations offer setup links and the unsaved review survives the round trip (including returning before the route swap), Escape/focus restoration, closing drops the draft. `registerRecruitmentVisualTests` walks 1440/1024/768/390/320 × dark/light × EN/ID (notification, list, review top and review advisory/permissions) with overflow checks, axe at the widest and narrowest widths and screenshots (`CREWBIT_SHOTS_DIR`). `web/src/lib/api/recruitment.test.ts` (vitest) covers entity-id parsing, EN/ID text for every backend code, unknown codes shown verbatim, stale codes, field→control map and draft rules.

Pending requests are **seeded with SQL** (proposal submission needs a running Engine execution and is covered by the Rust tests); everything the owner does with them goes through the real owner API and approval transaction. Restart persistence is page-reload level in E2E; server restart is covered by `crew_recruitment.rs`. Reliability for this slice: the recruitment scenarios were run 20 consecutive times with retries disabled (result in the PR); the final three-consecutive-full-suite gate is reserved for Slice C.

### Integration save/test reliability (#219)
Two product defects behind one intermittent E2E test. (1) Integration owner writes used deferred SQLite transactions (read, then write). Every authenticated request also writes `sessions.last_seen_at`, so a concurrent request could commit in between and the write failed at once with `SQLITE_BUSY_SNAPSHOT` (500; `busy_timeout` does not apply). They now `BEGIN IMMEDIATE`; `integrations.rs::owner_credential_and_config_writes_never_fail_when_another_writer_commits_concurrently` covers it. (2) The Integrations page measured a retry cooldown against a clock sample up to 1 s old, so a freshly received instance with no cooldown showed "Test (1)" and a click in that window was lost. The T20 E2E test asserts, once and without retrying, that no cooldown is shown right after saving.

### Crew hierarchical reporting (#216, Slice C)

`cargo test -p crewbit-server --test crew_reports`: hierarchy and no double counting, unavailable manager, claim attribution and context isolation, owner API auth/CSRF/restart, external delivery against a loopback receiver, completion / end-of-shift / budget escalation / interrupted delivery, indefinite retention, and reporting with the scheduler off. `tests/crew_autonomy.rs` covers forged recipient and completion-claim refusal. `web/tests/reports-ui.ts` drives the dialog through the Rust-hosted app. These use SQL-seeded rows (fixtures), not a live Engine or external channel. Measurements: `cargo test --release -p crewbit-server --test crew_reports -- --ignored --nocapture report_measurements`.

## Project Discovery tests (#226, Slice B)
`cargo test -p crewbit-server --test discovery`: conversation persistence and attribution, zero requests while idle, OS planning-boundary enforcement, planning-only tool refusal, session isolation, brief revision conflicts and owner-edit protection, concurrency and duplicate submission, cancel, failure, retry limit, restart, budget, ineligible Crew, and authenticated API contract conformance. macOS runner tests execute real Seatbelt processes against outside files, global Engine config/credential paths, unrelated Project repositories, shell execution, outside writes and external network. Linux and other hosts fail closed because no verified OS boundary exists. The deterministic Engine uses no provider; one test drives installed OpenCode against loopback and remains skipped when OpenCode is absent. Eligibility assertions follow the host: eligible and recommended on macOS, refused with the exact reason on Linux CI. Browser tests (`web/tests/discovery-ui.ts`) cover the chooser, setup, draft restore, brief save, budget edit, review readiness, refusal without an Engine, cancel, failed-turn recovery and proposal acceptance, plus axe and layout geometry for four surfaces at 1440, 1024, 768, 390 and 320 px in EN/ID and dark/light (`CREWBIT_SHOTS_DIR` saves the screenshots). Turns and proposals there are seeded ledger rows; budget exhaustion is covered by the Rust tests. Browser fixtures are deterministic, not live acceptance. None of this is live acceptance.

## Project provisioning tests (#226, Slice C)
`cargo test -p crewbit-server --test provisioning` and the `provisioning_plan` unit tests cover one-Project creation and read-only history, stale/invalid/conflicting confirmations, starting points with secrets withheld, linking an existing repository read-only, and refused or ambiguous repository creation without replay, against a loopback GitHub fixture. `web/tests/provisioning-ui.ts` runs the real SPA, server and SQLite: review and confirmation, double-click, stale confirmation, repository recovery, a Template with two Skills, and accessibility plus overflow checks for nine surfaces at 1440, 1024, 768, 390 and 320 px in EN/ID and dark/light. Drafts are seeded and GitHub is a fixture; none of this is live acceptance.
