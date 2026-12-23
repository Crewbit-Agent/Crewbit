# OpenDesign source-to-component mapping (T04 corrective)

The authoritative source is `docs/design-reference/Crewbit-Design-Source/`. Production conversion is native Svelte; prototype HTML/JS is not embedded.

| Area | Prototype source | Svelte production | API/status | Visual/functional QA |
|---|---|---|---|---|
| Shell/navigation | `index.html`, `shell.css`, `system.css`, `components.css`, `shell.js` | `web/src/App.svelte`, `web/src/style.css` | auth/project APIs; controls local | pending screenshot diff; 756-case unauthenticated route/theme/locale/viewport smoke passed (matrix-2026-12-21.json) |
| Overview | `overview.js`, `overview.css` | `App.svelte` Overview route | projects API; metrics unavailable shown honestly | verified data panels; 756-case route/theme/locale/viewport smoke passed |
| Projects | `projects.js`, `work.css` | `App.svelte` Projects route | `listProjects/createProject` real | API verified; browser pending |
| PRD/Wiki | `documents.js`, `studio.css`, `knowledge.css` | native data panel | existing APIs integrated | pending |
| Prototype | `prototype-editor.js`, `prototype-editor.css` | PrototypeStudio.svelte: layoutCanvas, zScale, panel breakpoints, splitters and startPan (pointer, Space, Escape) | persisted pages and inert native layers; advanced editing pending | responsive E2E and matrix; parity pending |
| Kanban/Roadmap | `kanban.js`, `roadmap.js`, `board.css`, `roadmap.css` | route shells | existing read APIs | pending |
| Source control | `source.js`, `repository.js`, `tracking.js`, `reviews.js`, `pipelines.js`, `releases.js` | route shells | capability-dependent | unavailable states only |
| Recovery | `recovery.js` kpis, incTable, lifecycle, providerTable; `monitoring.css` | Monitoring.svelte | up to 200 job signals; recovery outcomes and provider telemetry unavailable | monitoring E2E and matrix; parity pending |
| Agents | `agents.js` teamPanel, card, list, agView | Automation.svelte | active project roster and draft revisions; activation and assignments unavailable | authenticated card/list E2E and team matrix; parity pending |
| Logs | logs.js toolbar and results | Telemetry.svelte | Local date filtering and project-preserving reset; unsupported attribution and retention disabled | Telemetry E2E and matrix; parity pending |
| Knowledge reader | knowledge.js list, article, nomatch | Knowledge.svelte | Local version excerpts, scoped search reset, localized metadata, draft notice and unavailable vault/validation/usage | Native Knowledge E2E and matrix; parity pending |
| Notifications | notifications.js heading, filters, results | SystemPage.svelte | Loaded inbox read actions, execution filters, empty and archive states; preferences unavailable | System E2E and matrix; parity pending |
| History and Templates | project-history.js, templates.js, nomatch | Catalog.svelte | Empty states, clear filters, card/list view | Catalog E2E and matrix; parity pending |
| Usage | usage.js filters, body, budgetSection | Usage.svelte | All-date input/output totals and project refresh; date and attribution filters, monthly limits and enforcement unavailable | Usage E2E and matrix; parity pending |
| SCM project navigation | shell.js breadcrumb | ScmBreadcrumb.svelte, App.svelte, Tracking.svelte, SourceControl.svelte, Delivery.svelte | Active project, localized route and Projects navigation | SCM E2E and matrix; parity pending |
| Releases and CI/CD navigation | shell.js breadcrumb; releases.js overview, listing, release drawer; source.js inline links | App.svelte, Delivery.svelte | Local delivery observations only; promotion, approval, artifacts and live checks unavailable | SCM E2E and matrix; parity pending |
| Settings: Security, Storage, About | settings.js panels, auth.js change form | AccessPanels.svelte, SystemPage.svelte, App.svelte | Owner password change, sign out and navigation; unavailable storage and audit actions | System E2E; parity pending |
| Settings: Execution, Development, Knowledge | settings.js config, formSection and panels | SystemPage.svelte, settingsPolicy.ts, App.svelte | Read-only fields; registry counts and workspace navigation; vault connection unavailable | System E2E; parity pending |
| Settings: General and Appearance | settings.js config, formSection, showPreview and savebar | SystemPage.svelte | Shared language/theme revision; unsupported defaults disabled; source heading and local-workspace marker | System E2E and matrix; parity pending |
| Integrations | `integrations.js` summary, results and filters; `workspace-system.js` display metadata | SystemPage.svelte, integrationCatalog.ts | read-only agent registry, including OpenCode and Codex; other connection states unavailable | system E2E and matrix; parity pending |
| Knowledge/automation/monitoring/system | corresponding prototype JS/CSS files | route shells | capability-dependent | unavailable states only |

All 27 module IDs/routes are defined by `DESIGN.md` §2 and `DESIGN_FREEZE.md` §2. A route shell is not considered module completion; each row remains incomplete until real integration and browser visual/functional evidence exists.

## Verification checkpoint (2026-12-21)

A Playwright smoke matrix executed all 756 combinations (27 routes × 2 themes × 2 locales × 7 viewports) against the Rust-hosted SPA with zero page errors. This verifies route rendering stability only; authenticated integration, pixel diff, accessibility, and module acceptance remain pending. Evidence: `.internal-state/matrix-2026-12-21.json`.


Issue #71 checkpoint: Playwright executed all 756 route/theme/locale/viewport combinations on the Rust-hosted SPA with zero page errors. Foundation E2E passed 3/3; module data panels now consume real project APIs with honest empty states. Pixel-diff and full authenticated module acceptance remain unverified.

Latest checkpoint: preferences persist across reload (theme and EN/ID locale), route labels localize, and the 756-case matrix was rerun on head 1a2f6df with zero page errors. Authenticated module-level visual diff remains unverified.

Issue #75 — Resource Monitor: resources.js body(), lineChart() and queueChart() map to Telemetry.svelte (.rs-main-grid, SVG axes, queue bars and .us-table-details); assets/icons.js rows-3 maps to Icon.svelte. Authenticated resources/current observations are scoped to the mounted page (48 latest observations, 10 table rows). No historical backfill, simulated host metrics or invented thresholds. The guardPanel(), guardSteps() and breakdown() sections map to .rs-guard, .mon-flow and .rs-break in Telemetry.svelte. Shield, server and zap paths come from assets/icons.js. Stored job counts are not live workers. Guard transitions, cleanup, per-worker telemetry and host readings remain unavailable; no demo workers or thresholds are inferred.

Issue #75 — resources.js page(), body() and kpiCards(): Telemetry.svelte maps the pressure badge, host notice and CPU/memory/disk/queue cards. Host readings and meter values are unavailable. Manual refresh reads resources/current once, independently of polling. Logical SQLite bytes remain in the breakdown, not a disk utilization measurement. Icon.svelte uses assets/icons.js wifi-off.

Issue #75 — Resources header and unavailable-state parity: Telemetry.svelte uses the OpenDesign Resource Monitor heading (Indonesian `Monitor Resource`), disconnected `Offline` stream badge, `Performance mode: Disabled` and `Thresholds` toolbar labels, source-shaped stale queue-chart wrapper, and the normal-source guard layout without guard stats. Breakdown renders one explicit unavailable worker-telemetry card instead of demo workers; simulated host readings, thresholds, guard events, transitions and cleanup remain honestly unavailable. Fixture navigation uses the selected project route for shell parity.

Issue #75 — health.js page(), chips(), agentCard(), providerCards() and empty(): Monitoring.svelte maps the Agent Health heading (Indonesian `Kesehatan Agent`, matching shell/navigation labels), the 8 status chips, the `#mh-agents` empty state with reset action, configured-adapter cards when the registry is non-empty, and the `Provider & model availability` section with an empty `.mon-provider-grid`. Because no agent runtime telemetry or provider health API exists, status chips are disabled with `0` counts (or `—` when adapters exist), adapter metrics show honest unavailable values, and provider cards are not fabricated. The OpenDesign source's simulated `Live · simulated 2.2s`, operator pause copy, alert rows, detail drawer and simulated provider/agent telemetry are replaced with honest unavailable states; this intentional copy/content substitution changes pixel and line-wrap counts, not layout structure. The heading count remains the configured adapter count from `/api/v1/agent-adapters`. Fixture navigation uses `/agent-adapters` manual mode with zero configured adapters.
