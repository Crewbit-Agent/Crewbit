# Crewbit — Live Verification Procedures (T20, #22)

Status of this document: **procedures plus recorded Gate B evidence** (section "Gate B results" at the end). Gate A (production implementation, 17/17) is done in code. Gate B (real acceptance) is partly done with owner-authorised runs; the rest waits for owner-supplied endpoints or credentials. Configuration checklist and UI guide: [INTEGRATIONS_GUIDE.md](INTEGRATIONS_GUIDE.md). Live
verification needs the owner's explicit authorization per integration, and every credential is entered by the owner
through the Crewbit **Integrations** screen (stored encrypted on the server). Credentials are never pasted into
GitHub issues, pull requests, logs, chat or test files.

## Verification vocabulary

Use exactly these terms in reports and in the issue/PR; never promote a level without the evidence named here.

| Term | Meaning | Evidence |
|---|---|---|
| **logic verified** | Crewbit's own behaviour (validation, auth/CSRF, encrypted store, parsers, real files/SQLite) proven without contacting any service; **never** evidence that an external integration works | automated tests (`crates/crewbit-server/tests/integrations.rs`, `src/integrations/*`, `web/tests/integration-runtime.ts`). The repository contains no mock servers, fake CLIs or dummy providers |
| **locally verified** | proven against a real local component without external accounts (for example the TLS stack against a throw-away CA) | automated test |
| **authentication verified** | the live service accepted the owner's credential (`details.authentication = verified`) | Crewbit status card after *Connect* |
| **execution verified** | an owner-confirmed smoke task or test message succeeded (`execution_ready`, `last_delivery.ok`) | Crewbit status card after *Test Engine login* / *Send test notification* |
| **live verified** | authentication verified **and** execution verified on the real service by the owner | owner sign-off on the issue |
| **live verification pending** | implemented, no owner service contacted yet | default state of every integration that needs an owner-supplied endpoint or credential |
| **unsupported** | no documented interface exists, so nothing is claimed | stated in `ARCHITECTURE.md` capability matrix |

Cost key: **none** = no tokens or money; **quota** = consumes subscription/API quota of the owner's account (one
short prompt, a few hundred tokens); **msg** = one visible message in the owner's channel.

## Common rules

1. Work only through the Crewbit UI (Settings → Integrations). *Connect* / *Test* never send messages or run agent
   tasks; only *Test Engine login* and *Send test notification* do, and both ask for confirmation.
2. Timeouts: HTTP(S) checks 5 s, SMTP 15 s, CLI probes 3 s, smoke tasks 120 s. A timeout is a failed check, not a pass.
3. Failed checks back off (5 s doubling to 300 s); wait for the live countdown in Inspect (Test is disabled until it ends) instead of repeating.
4. HTTPS always verifies the certificate chain and host name. A private CA needs `CREWBIT_EXTRA_CA_FILE` (see
   `DEPLOYMENT.md`); never work around a certificate error.
5. Use the minimum permissions listed. Revoke or delete the test credential afterwards and use *Remove credential*
   in Crewbit.
6. Record only the status card outcome (state label, error code, timestamps) in the issue. Never record a
   credential, URL token, chat history or private-key material.

## Per-integration procedures

| Integration | Required configuration | Credential and minimum permission | Endpoint contacted | Procedure | Expected result | Timeout | Cost | Cleanup |
|---|---|---|---|---|---|---|---|---|
| **Hermes Agent** | URL of the Hermes API server (default `http://127.0.0.1:8642`, root without `/v1`); *Allow local* for loopback | `API_SERVER_KEY` of that server; read access to health/models/capabilities, run permission for the smoke task | `GET /health`, `/v1/models`, `/v1/capabilities` (probe); `POST /v1/runs`, `GET /v1/runs/{id}` (smoke) | 1 Set up → Save → *Connect*. 2 *Test Engine login* and confirm | Connected + authentication verified; after smoke, *Engine login OK* | 5 s / 120 s | none / quota (one short run) | stop the run if still active (`/v1/runs/{id}/stop`), remove the credential |
| **OpenCode** | none (fixed `opencode` binary on the server `PATH`) | the CLI's own login; OpenCode has no documented auth-status command, so authentication stays *unverified* | local process `opencode --version`; smoke `opencode run` | *Connect*; then *Test Engine login* | *Detected*; after smoke *Engine login OK* | 3 s / 120 s | none / quota | none |
| **Codex** | none (fixed `codex`) | the CLI's own ChatGPT/API login (`codex login status`) | local `codex --version`, `login status`; smoke `codex exec --sandbox read-only` | *Connect*; *Test Engine login* | Healthy; after smoke *Engine login OK* | 3 s / 120 s | none / quota | none |
| **Claude Code** | none (fixed `claude`) | the CLI's own login (`claude auth status`) | local `claude --version`, `auth status`; smoke `claude -p … --permission-mode plan` | *Connect*; *Test Engine login* | Healthy; after smoke *Engine login OK* | 3 s / 120 s | none / quota | none |
| **HTTP Agent Adapter** | adapter URL (https or approved local) | bearer token issued by the adapter; read of its capabilities | `GET {url}/crewbit/v1/capabilities` | Set up → *Connect* | Connected; capabilities exactly as reported; dispatch is **not** exercised (agent-execution task) | 5 s | none | remove credential |
| **MCP server** | MCP endpoint URL | bearer token with permission to list tools only | JSON-RPC `initialize`, `tools/list` (never `tools/call`) | Set up → *Connect* | Connected; tool names listed; still not a runtime | 5 s | none | remove credential |
| **Anthropic-compatible API** | base URL (gateway or provider), optional manual models | API key sent as `x-api-key`; models-list permission | `GET {base}/v1/models` | Set up → *Connect* | Connected; models discovered (no inference) | 5 s | none | remove credential, rotate the key afterwards |
| **OpenAI-compatible API** (also 9Router/OpenRouter/LiteLLM style gateways) | base URL including `/v1` | API key as Bearer; models-list permission | `GET {base}/models` | Set up → *Connect* | Connected; models discovered (no inference) | 5 s | none | remove credential |
| **Custom LLM provider** | protocol (openai/anthropic) + base URL + manual models | API key | the protocol's models endpoint (may be unsupported → *Discovery unsupported*, models stay manual) | Set up → *Connect* | Connected or honest "does not list models" | 5 s | none | remove credential |
| **GitHub — supervised** | none | the owner's own `gh auth login` session on the server | local `gh api user` | *Connect* | Connected; actor login/id shown; attribution `pending` | 3 s | none | none |
| **GitHub — scoped token** | repository `owner/name` (recommended), optional Enterprise API address | fine-grained token limited to that repository: Contents read/write, Pull requests read/write, Metadata read | `GET /user`, `GET /repos/{owner}/{name}` | choose mode *Scoped access token* → *Connect* | Connected; actor + push permission verified; `INSUFFICIENT_PERMISSIONS` if read-only | 5 s | none | revoke the token on GitHub, remove credential |
| **GitHub — own App** | App ID, Installation ID, repository | the App's private key (PEM); App permissions: Contents + Pull requests read/write, Metadata read; installed on the one repository | `GET /app`, `GET /app/installations/{id}`, `POST …/access_tokens` (one repository), `GET /repos/…`, `DELETE /installation/token` | choose mode *My own GitHub App* → *Connect* | Connected; App id matches, installation found, repository push verified; the temporary installation token is revoked | 5 s | none | rotate/delete the private key on GitHub, remove credential |
| **GitHub — co-author opt-in / official identity** | tick *Allow Crewbit co-author attribution* | none | none | the choice is stored; the trailer is only written by the SCM flow | opt-in shown; attribution stays `pending (MANIFEST_UNAVAILABLE)` until the maintainer publishes the verified identity manifest. **Official identity cannot be verified in this release** | n/a | none | untick to opt out |
| **Obsidian vault** | server-visible absolute path, access mode | none (filesystem) | local read (and write probe only for read/write) | Set up → *Connect* | Connected (readable); never writes a read-only vault | 3 s | none | none |
| **Telegram** | chat ID, (optional) Bot API address | bot token from @BotFather; the bot must be a member of the chat and allowed to post | `GET /bot<token>/getMe`, `getChat` (probe); `sendMessage` (test) | 1 *Connect*. 2 *Send test notification* and confirm | Healthy with chat reachable; test: one fixed message appears in the chat; `last_delivery.ok = true` | 5 s | none / 1 msg | delete the message, revoke the token in @BotFather |
| **Discord** | none | channel webhook URL (it is the credential); permission: post to that one channel | `GET` webhook (probe); `POST` webhook (test) | 1 *Connect*. 2 *Send test notification* and confirm | Healthy; test: one fixed message, no mentions; `last_delivery.ok = true` | 5 s | none / 1 msg | delete the webhook in Discord |
| **Email (SMTP)** | host, port, encryption, username, sender, recipient | the SMTP password (app password recommended); permission to send as the sender | SMTP: implicit TLS or STARTTLS, `AUTH PLAIN`; test: `MAIL FROM`, `RCPT TO`, `DATA` | 1 *Connect* (login only, no mail). 2 *Send test notification* and confirm | Healthy; test: one fixed mail arrives; `last_delivery.ok = true` | 15 s | none / 1 mail | delete the mail, revoke the app password |
| **Webhooks** | receiver URL | bearer token the receiver expects | one `POST` with a labelled `crewbit.test` event | Set up → *Connect* (the probe is the single test event) | Connected; receiver logged exactly one `crewbit.test` | 5 s | none (receiver-side effects only) | remove credential |
| **In-app / Local Markdown** | none | none | none (built in) | n/a | always available | n/a | none | n/a |

## Failure interpretation

| Code | Meaning | Owner action |
|---|---|---|
| `AUTH_FAILED`, `AUTH_REQUIRED` | credential rejected / CLI not signed in | rotate the credential or sign in on the server |
| `TLS_CERTIFICATE_INVALID` | chain, validity or host name rejected | fix the certificate; for a private CA set `CREWBIT_EXTRA_CA_FILE` |
| `TLS_CA_INVALID` | the private CA bundle is unusable | fix the file; HTTPS checks stay refused until then |
| `UNAUTHENTICATED_PUBLIC_ENDPOINT` | unauthenticated mode with a public address | add a credential or use a private address |
| `INSUFFICIENT_PERMISSIONS`, `REPO_NOT_ACCESSIBLE` | credential cannot push / see the repository | widen **only** to the minimum listed above |
| `CHAT_UNREACHABLE`, `WEBHOOK_NOT_FOUND` | bot not in chat / webhook deleted | fix the destination |
| `STARTTLS_UNSUPPORTED` | server does not offer STARTTLS; the password was **not** sent | use implicit TLS or another server |
| `DELIVERY_FAILED` | service refused the test message | check destination rules; the status stays *connected* |

## What stays pending until the owner authorizes live runs

* The per-integration table above is the procedure. Which integrations are verified is recorded only in "Gate B results" below; every integration not listed there as verified remains *live verification pending*.
* GitHub official identity (maintainer manifest) and co-author trailer acceptance (T09/T23) need two authorized
  disposable repositories and are outside T20.
* Task dispatch, cancellation, checkpoints and reassignment are not implemented by T20 and are not claimed.

## Gate A / Gate B

* **Gate A — production implementation**: real protocol code, dedicated forms, owner-confirmed actions and honest failure states for all 17 integrations; zero mock servers, fake CLIs, simulated providers or placeholder results in the repository.
* **Gate B — real acceptance**: the owner configures each integration through the Crewbit UI and authorizes the billable or externally visible action; evidence is the status card, never a pasted credential.

## Actions added after the initial procedures (all owner-confirmed, none run by an agent)

| Integration | Action (UI button → endpoint) | Cost | Expected result |
|---|---|---|---|
| LLM providers | *Verify inference* → `POST /integrations/{id}/verify-inference` (optional `model`, `stream`) | quota/billing: one request of ≤512 output tokens (`Reply with exactly OK.`) | status card shows `Inference ready · model · tokens · latency`; failures show `AUTH_FAILED`, `RATE_LIMITED`, `NO_MODEL_SELECTED`, `PROVIDER_ERROR`, `INFERENCE_OUTPUT_LIMIT_REACHED`, `INFERENCE_REASONING_ONLY`, `INFERENCE_EMPTY_CONTENT`… |
| HTTP Agent Adapter | *Test Engine login* → `POST {url}/crewbit/v1/runs` then `GET …/runs/{id}` | quota (one short run) | `Engine login OK` when the run completes with the expected marker |
| MCP | tool buttons (allow-listed tools only) → `POST /integrations/{id}/tools/call` | depends on the tool | bounded text result; `TOOL_NOT_ALLOWED` / `TOOL_NOT_ADVERTISED` otherwise |
| Obsidian | *Sync vault*, search box → `POST …/vault/sync`, `GET …/vault/notes?q=` | none (read-only) | counts of new/changed/unchanged/removed notes; FTS results. Writes (`POST …/vault/write`) need a `read_write` vault and an `expected_hash` |
| GitHub | resource buttons → `GET …/github/{repositories,issues,pulls,branches,workflows,runs,projects}`; **Create** panel → writes `POST …/github/{issues,branches,files,pulls}` (`files` = create-only commit of one new file) | none (reads) / modifies the repository (writes, `confirm` required) | compact listings; writes only in the configured repository |
| Telegram / Discord / Email / Webhooks | checkbox *Send Crewbit alerts through this channel* (`notify_alerts`) | 1 message per alert | alert delivered with ≤3 attempts; a failure becomes an in-app alert only |

Authorizations still required from the owner before any of these is run: billable inference and agent runs, repository
modification (GitHub writes), sending external notifications, writing to an existing vault.

## Host observations (non-billable, development host, no mocks)

`python3 scripts/live_probe.py <crewbit-server binary>` starts a throw-away Crewbit server with the host's real `PATH` and
connects the installed runtimes. Recorded on the development host: Codex `0.162.1` connected / authentication verified
(ChatGPT login); Claude Code `2.1.346` connected / authentication verified; OpenCode `v2.5.1` detected (authentication
unverified: no documented status command); GitHub supervised session connected as the owner's own account and a
read-only `repositories` listing returned HTTP 200 through the real API. Nothing was executed, billed, sent or modified.
Hermes, MCP, adapter, providers, Telegram, Discord, SMTP and a webhook receiver have no endpoint on this host; they are
*not configured*, not "failed".

## Gate B results (recorded 2026-12-26, development host, real software only)

Method: a throw-away Crewbit server (isolated data directory, random loopback port) driven through the Crewbit UI in a
browser, with the owner's existing Engine logins and the owner-authorised dedicated repository
`abidmuhammad24/crewbit-integration-verification` (private). No mock servers, fake CLIs, dummy credentials or simulated
responses. Direct `gh` calls were used only for independent read-back of GitHub evidence. The throw-away server,
adapter token and data directory were deleted afterwards. No credential appears below.

### Readiness matrix

Gate A = production implementation; Gate B = real live verification. Evidence ids refer to the sections below.

| Category | Integration | Gate A | Gate B | Actual evidence | Remaining blocker | Owner action |
|---|---|---|---|---|---|---|
| Engines | Hermes Agent | COMPLETE | BLOCKED — CREDENTIALS REQUIRED | none (no Hermes endpoint exists on the host) | endpoint + `API_SERVER_KEY` | enter URL/key in UI, authorise one run |
| Engines | OpenCode | COMPLETE | VERIFIED (execution) | E1: *Execution ready*, `execution_verified`, v2.5.1. Authentication stays *unverified*: audited in #178 — OpenCode 2.5.1 offers no non-billable login check (`auth list` = stored credentials, `models` = catalog), so it is correctly *Detected*, not *Connected* | — | — |
| Engines | Codex | COMPLETE | BLOCKED — EXTERNAL SERVICE (host login expired) | E2: real run reached Codex; it reported an unrefreshable token (401). Crewbit now shows `EXECUTION_AUTH_FAILED` and marks authentication *rejected* instead of a generic failure | Codex login on the host is expired | run `codex login` on the host, then one **Verify execution** |
| Engines | Claude Code | COMPLETE | VERIFIED (execution) | E1: *Execution ready*, `execution_verified`, 2.1.346 | — | — |
| Engines | HTTP Agent Adapter | COMPLETE | PARTIALLY VERIFIED | E3: reference adapter on loopback with a random 43-char token connected through the UI; capabilities `dispatch · cancel · status` read live. Its run delegates to real Codex and failed on the same expired login; the adapter relayed `runtime_auth_failed` and Crewbit showed `EXECUTION_AUTH_FAILED` (no fabricated output) | Codex login (above) | after `codex login`, one **Verify execution** on the adapter |
| Brains | OpenAI-compatible API | COMPLETE | VERIFIED (discovery + one inference, model-specific) | B1: owner-run on Router Thokcer through the UI; non-secret persisted evidence confirmed read-only: *Connected*, authentication *verified*, connectivity *verified*, 1,670 models discovered, **only** `deepseek-v4.1-flash` verified by inference (response `OK`, 2,035 input / 13 output tokens, 2,005 ms, 2026-12-26 19:19:31 +07). Other models, including GLM, are **not** claimed verified. The high input-token count is added on the gateway/provider side: Crewbit sends one 22-character user message (asserted by the e2e test), so this is non-blocking. **Caveat (2026-12-26, later read-only check):** the persisted `details` of that instance no longer contained the `inference` record (configuration revision unchanged at 8, a later probe at 20:27 +07). Root cause found in code: every probe replaced `details` wholesale and carried the verified record forward only when that probe succeeded, so one failed Test erased it; rename, secret rotation and disable/enable also reset it. Fixed in the verification-persistence change: history survives every probe, rename and disable/enable, and a derived `current` flag marks evidence from another endpoint or credential as history only. The B1 record above stands as the earlier owner-run evidence; re-run one **Verify inference** to have it persisted again | — | — |
| Brains | Anthropic-compatible API | COMPLETE | BLOCKED — OWNER RUN REQUIRED | none yet. Wire protocol (`x-api-key`, `anthropic-version`, `/v1/models`, `/v1/messages`, content-block parsing, no `/v1/v1`) is proven only against a local loopback stand-in in automated tests; that is not live acceptance | owner enters key in UI and authorises one **Verify inference** on a chosen model | create instance (URL root or `/v1`; models/default model optional), select a model, confirm one inference |
| Brains | Custom Provider | COMPLETE | BLOCKED — CREDENTIALS REQUIRED | none | same | same |
| Tools | MCP Server | COMPLETE | BLOCKED — CREDENTIALS REQUIRED | none (no MCP endpoint supplied) | endpoint + token + one allow-listed non-destructive tool | enter in UI; authorise one tool call |
| Knowledge | Local Markdown | COMPLETE | VERIFIED (create, search, update, restart persistence) | K1. Delete/archive does not exist in this release (buttons are disabled by design), so it is not claimed | scope decision if deletion is wanted | decide whether note deletion/archive is in scope |
| Knowledge | Obsidian | COMPLETE | PARTIALLY VERIFIED | O1: real folder vault, read-only: connect, discovery (2 notes, `.obsidian` skipped), sync, search, outage handling, recovery. Not the owner's own vault | owner vault path | provide a server-visible vault path to repeat on it |
| Source Control | GitHub | COMPLETE | PARTIALLY VERIFIED | G1: supervised `gh` mode, full flow through the UI (below). Scoped-token and own-App modes not verified (a different mode is not evidence) | token and App credentials | enter in UI; authorise the same flow per mode |
| Notifications | In-app | COMPLETE | VERIFIED | N1: alerts from real events, persistence, unread, mark-all-read, SSE, restart persistence | per-alert mark-read and preferences UI are not in the UI (preferences button is disabled; later issue) | — |
| Notifications | Telegram | COMPLETE | BLOCKED — CREDENTIALS REQUIRED | none | bot token + chat; one message needs authorisation | enter in UI; authorise one message |
| Notifications | Discord | COMPLETE | BLOCKED — CREDENTIALS REQUIRED | none | webhook URL | same |
| Notifications | Email | COMPLETE | BLOCKED — CREDENTIALS REQUIRED | none | SMTP settings + recipient | same |
| Notifications | Webhooks | COMPLETE | BLOCKED — CREDENTIALS REQUIRED | none | receiver URL + token | same |

Totals: Gate A 17/17 COMPLETE. Gate B: VERIFIED 5 (OpenCode, Claude Code, OpenAI-compatible API, Local Markdown, In-app),
PARTIALLY VERIFIED 3 (HTTP Agent Adapter, Obsidian, GitHub), BLOCKED/DEFERRED 9 (Codex: host login; Hermes, Anthropic-compatible
API, Custom Provider, MCP, four channels: credentials or owner run). After a successful Anthropic-compatible inference the
expected count is 6 / 3 / 8. No persisted inference record exists for the Anthropic-compatible instance yet, so Gate B stays 5 / 3 / 9. **T20 stays open; Gate B is not 17/17.**

### Evidence

* **E1 OpenCode, Claude Code** — UI: Set up → Save → Connect → **Verify execution** (confirmed), once each, empty temporary
  directory, fixed prompt `Reply with exactly this text and nothing else: CREWBIT_SMOKE_OK`; the card showed
  *Execution ready*, `execution ready: true`, capability `execution_verified`.
* **E2 Codex** — Connect: *Healthy, codex-cli 0.162.1, Authentication verified* (presence-only check). **Verify
  execution**: failed. One diagnostic run of the same command outside Crewbit printed `Failed to refresh token … log out
  and sign in again` and `401`. Defect found and fixed in this change: the failure was reported as "did not return the
  expected answer" and authentication stayed "verified". Now: stderr is classified (never stored or shown),
  `EXECUTION_AUTH_FAILED` with an actionable message, and authentication is shown as *rejected*.
* **E3 HTTP Agent Adapter** — setup used the *Allow local* option and the adapter's bearer token typed into the dialog.
* **K1 Local Markdown** — no Obsidian, agent or Brain configured. UI: Knowledge → **New note** (unique id
  `gbk…`), search found it (API and UI list: 1 hit), **Edit** replaced the content, the old marker returned 0 hits and
  the new marker 1 (index consistent), 2 immutable versions; server restarted: 1 hit for the new marker, 0 for the old,
  2 versions.
* **O1 Obsidian** — temporary vault with `alpha.md` (front matter, unique term), `projects/beta.md`, `.obsidian/`.
  Connect → *Connected*; **Sync vault** → `Synced 2 notes: 2 new, 0 changed, 0 unchanged, 0 removed`; search for the
  unique term returned `alpha.md`. Folder moved away → **Test** → *Unavailable · VAULT_NOT_FOUND*; folder restored →
  **Test** → *Connected*. Read-only: nothing was written.
* **N1 In-app** — the two alerts above were produced by Crewbit itself from those real transitions
  (`integration.unavailable` error, `integration.recovered` info), listed by `GET /api/v1/alerts` (unread 2), shown in the
  Alerts panel, **Mark all as read** → unread 0, two SSE `integration.state` events observed, after a server restart the
  two alerts were still present (unread 0). Defect found and fixed: alerts for single-instance kinds read
  " is unavailable" (empty name); they now name the integration.
* **G1 GitHub (supervised mode, repository `abidmuhammad24/crewbit-integration-verification`, actor
  `abidmuhammad24`)** — defects found and fixed first: (1) supervised mode refused a repository, so all repository
  actions failed `REPOSITORY_NOT_CONFIGURED`; (2) every write failed JSON deserialization (`deny_unknown_fields` with
  `flatten`), so the write API had never worked; (3) no UI for writes; (4) no commit/push action, so a PR could not
  exist. Through the UI: Connect → `actor_verified · repository_access`; reads (before): repositories listed with the
  repository, branches `development · main`, issues/pulls/workflows/runs none, projects read returned the owner's
  untitled user project (read only, nothing created). **Create** panel: issue
  [#1](https://github.com/abidmuhammad24/crewbit-integration-verification/issues/1) → branch
  `issue/1-crewbit-verify-my3gyekf` from `development` (sha `5083ee00cb2db147376478d8cd174000445025f4`) → new file
  `verification/crewbit-my3gyekf.md` committed as `e943fcd7c3a28c26597ebac8ffe98b0941c2cfdd` → draft PR
  [#2](https://github.com/abidmuhammad24/crewbit-integration-verification/pull/2) (`issue/1-… → development`). Reads
  (after) listed the branch, the issue and the PR. Independent `gh` read-back: PR #2 open, draft, base `development`,
  head sha `e943fcd7…`, one commit, author `abidmuhammad24`; issue #1 open; commit author/committer `abidmuhammad24`
  (unsigned, `verified: false`; no Co-authored-by trailer because attribution is opt-in and off); repository private,
  default branch `main`; **0 GitHub Actions runs** (the repository has no workflow, so no CI status exists and none
  is claimed). Nothing was merged or deleted; the verification issue, branch and PR are left open for the owner.
  Not verified: GitHub Projects synchronisation (Crewbit lists user Projects read-only; creating or updating items is
  not implemented in T20 and no Project was created), scoped-token and own-App modes, contributor attribution,
  human-approval workflow (T09/T23 scope).

### Resource and quality gates (this change)

`cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace`, eslint, svelte-check,
vitest, contracts check, build, Playwright, scans: see the PR description for the exact output and sizes.

## Crew execution live acceptance runbook (#186, slice 4) — owner-run, NOT yet performed

Nothing below has been executed by an agent. A live run sends real requests to a real provider and may cost money, so it needs the owner's explicit go-ahead. Until then every item is "automated verified (fixtures/loopback), live acceptance pending".

**Supported and eligible combinations**

| Engine (tested build) | Brain protocol | State today |
| --- | --- | --- |
| OpenCode 2.5.1 | OpenAI-compatible (`openai`, or `custom-model` with protocol `openai`) | runner implemented; real binary tested against a loopback provider only |
| OpenCode 2.5.1 | Anthropic (`anthropic`, or `custom-model` with protocol `anthropic`) | runner implemented; not observed live |
| Codex 0.162.1 | OpenAI Responses API only | runner implemented; real binary tested against a loopback provider only; a Brain that does not speak Responses is refused (`ENGINE_BRAIN_PROTOCOL_UNSUPPORTED`) |
| Claude Code, Hermes, HTTP Agent Adapter, others | any | no production runner: refused with `ENGINE_RUNNER_UNAVAILABLE`; never shown as verified |

Success with one Engine or protocol proves nothing for another; run each pair you care about separately.

**Preparation (all in the Crewbit UI; never paste a key into chat, issues, PRs or logs)**
1. Integrations → add the Engine (OpenCode or Codex; the binary must be on the server's PATH) and a Brain with its credential through the official form; let model discovery list the exact Model.
2. Workspace → Crew → Create Crew Member: pick that Engine, Brain and exact Model; leave fallback off for the primary run. Responsibilities are required. Readiness must say Ready.
3. Create (or pick) a throw-away Project that holds nothing valuable. Crewbit never picks one for you.
4. Autonomous tools stay off (owner policy default). Do not grant anything for the primary run.

**Primary run (read-only)**: Run Crew → choose the Project → task `Reply with exactly CREWBIT_EXECUTION_OK and do not modify any files or invoke external Tools.` → limits: 10 provider requests, 20 000 tokens, 120 s, 0 fallbacks → Review and start → read the confirmation (cost cannot be known in advance) → Start.
- Expected: state Queued → Running → Completed in well under 120 s; one or a few provider requests; Output contains `CREWBIT_EXECUTION_OK`; no side effects recorded; Actually used = the Brain and Model you chose; fallback not used.
- Evidence to collect: the execution detail screen (Configured vs Actually used, Usage with its basis), Technical diagnostics (`engine_started`, `brain_model_selected`, `context_assembled`, `engine_output`, `engine_exited`), the in-app notification `Execution completed`, Monitoring → Execution Logs and Token & Cost Usage rows for the Project, the Brain provider's own usage dashboard for the same request count, and a clean `<data>/runtime/exec/` (empty after the run) with no leftover Engine process (`pgrep -fl opencode|codex`).
- Cancellation check (optional, cheap): start a run with a task that makes the Engine wait, press Cancel execution, confirm; Cancelled must appear only after the backend confirms and the process must be gone.

**Fallback**: automated tests cover classification and budgets. A live check needs a Brain you are willing to make fail on purpose (e.g. a disabled instance of your own); do not exhaust quotas or break a production provider. Otherwise it stays "pending".

**Autonomous operations (separate approvals, isolated Project/Knowledge only)**: enable autonomy in Settings → Crew & Execution → Crew autonomy with tight limits, grant exactly one permission on one Crew Member's profile, then ask it in a task to perform that one operation (recruit one named Crew Member / create one Knowledge note / create one Skill / report redundancy). A Model-driven result is the attributed `crew_operations` row plus the notification; an API call you make yourself is not Model-driven evidence. Deletion stays human-only; clean up by hand in the UI.

**Cleanup**: delete test Crew Members/Projects yourself; revoke grants; set autonomy back to off.

## Crew Working Schedule, Heartbeat & Task Continuity live acceptance runbook (#207) — owner-run, NOT yet performed

Nothing below has been executed by an agent. Every step that starts an Engine sends real requests to a real provider and may cost money; Crewbit cannot know the cost (no reliable pricing source). Use only a throw-away Project, a Brain/Model you are willing to spend on, and tight limits. **Fixture, loopback and mock results (all of #207's automated tests) are not live acceptance evidence** and must not be reported as such. Preparation is the same as the #186 runbook above (Engine, Brain with credential, one Ready Crew Member, throw-away Project, autonomous tools off). Never paste a credential into chat, issues, PRs or logs.

Evidence for every item: the Crew → Schedule tab, the Task's Continuity panel (Kanban Task detail or Crew detail), the Execution detail, the notification modal and Crew → Health. Record what you saw, not what is expected.

| # | Scenario | What you do | Expected (what would pass) | Status |
| --- | --- | --- | --- | --- |
| 1 | Real **Manual** execution | Mode Manual. Assign a small Task (2–3 acceptance criteria). Run Crew / Continue Task. | Nothing runs until you press it. One Execution; Continuity shows Crew-reported steps, never Backend-verified for commits/tests/URLs. | live pending |
| 2 | Real **Scheduled** execution | Mode Scheduled, working period containing "now", Heartbeat 5 min, authorize the Crew (limits: 10 requests, 20 000 tokens, 120 s, 0 fallbacks; period budget 2 executions). Assign and mark the Task ready. | The next Heartbeat starts exactly one Execution for the assigned Task only; a second Heartbeat does not start another while the Task is claimed. | live pending |
| 3 | Real **Autonomous** execution | Mode Autonomous with an allow-list of one Project and one priority. | It may pick up unassigned *ready* work inside the allow-list only; it never recruits; nothing outside the policy starts. | live pending |
| 4 | Idle Heartbeat, zero provider calls | Remove all assigned/ready work; wait two Heartbeats. | Heartbeat history shows "No work to do"; the provider's own usage dashboard shows no request in that window; no Execution, no notification. | live pending |
| 5 | Unfinished Task checkpoint | Give a Task more steps than the limits allow (e.g. 5 criteria, 10 requests). | Execution ends at its limit; Continuity shows Can continue, the last checkpoint, verified vs reported steps, the Next action, no percentage unless steps exist. | live pending |
| 6 | Continuation in the next eligible working period | Leave the Task; wait for the next working period (or the next Heartbeat). | A **new** Execution (Execution detail says "Continued existing Task work", previous Execution linked, starting checkpoint = last checkpoint). Not Resume, not Retry. | live pending |
| 7 | Application restart between Executions | Stop and start the Crewbit server after item 5. | Progress, revisions, checkpoint and budget unchanged; no duplicate Execution at startup; the missed Heartbeats are not replayed in a burst. | live pending |
| 8 | Preservation of verified work | Confirm one step as owner before item 6. | After the continuation that step is still Owner-verified; a modified artifact turns it Stale and asks for your review. | live pending |
| 9 | Cumulative Task budget | Set the Task budget to 2 executions. Run items 5–6. | After the second Execution the Task is Blocked "budget used up", progress kept, one notification; nothing starts until you raise the budget in the panel. Remaining capacity is labelled an estimate when usage was unmeasured. | live pending |
| 10 | Repository working-tree continuity | Give the Project a git working tree. After an Execution, edit a tracked file by hand (and separately: stage a file, add an untracked file, switch branch, detach HEAD, create a merge conflict, remove the folder). | Each case is refused with its own reason and Owner review required; your files are never reset, cleaned, stashed or checked out; "Accept current repository" is the only way forward. | live pending |
| 11 | Configuration changes | Change the Crew's schedule, Brain and Model between Executions. | The next Execution uses the *current* configuration; earlier Executions keep their original Engine/Brain/Model in their detail; cumulative Task usage is not reset. | live pending |
| 12 | Pause and cancellation | Pause the Crew schedule, then pause the scheduler globally, then cancel a running Execution. | Paused/disabled Crew start nothing; Cancel shows Cancelled only after the backend confirms; the Task keeps its progress; cancelled-before-start usage is not charged. | live pending |
| 13 | Budget exhaustion | See item 9; also exhaust the period budget. | Period budget: scheduler stops, one notification, no Task state change. Task budget: Task blocked. Both are distinguishable in the UI. | live pending |
| 14 | Recovery restrictions | Make an Execution fail or interrupt (e.g. disable the Brain mid-run) with side effects possible. | Continue Task and the Heartbeat refuse until you review the incident in Crew → Recovery; acknowledging does not resolve; resolving does not start an Execution. Native Resume stays `RESUME_UNSUPPORTED`. | live pending |
| 15 | Owner verification | Confirm steps; complete a Task. | Completion goes to the Review lane (never straight to Completed); only your confirmation or a backend artifact-digest check makes a step verified. | live pending |
| 16 | Notification behaviour | Watch the bell throughout. | One notice per state change (blocked, review, budget, refused, continued, complete/partial); no notice for idle Heartbeats or routine checkpoints; opening a notice goes to the Task; read state is independent of the Task. | live pending |

Cleanup: delete the test Crew Members/Projects yourself, revoke the authorization, set the schedule back to Manual, and confirm in your provider's dashboard that nothing continues to run.

## #207 acceptance matrix (requirement by requirement; status as of Slice 3c)

Vocabulary — **Impl**: production implementation complete. **Auto**: automated verification passed (fixtures, real SQLite/Rust/Svelte, scripted Engine; no provider contact). **Live**: live acceptance verified. **Live pending**: not performed. **Unsupported / Blocked / Deferred (owner)** as stated. "Live acceptance verified" is **not claimed for anything below**.

| Area | Requirement | Impl | Auto | Live | Note |
| --- | --- | --- | --- | --- | --- |
| Slice 1 | Per-Crew operating mode (Manual default), working schedule, IANA time zone/DST, overnight windows, pause/resume | yes | passed | pending | schedule is configuration, never a claim of activity |
| Slice 1 | Duty state derived (On/Off duty, Paused, Disabled) and kept separate from readiness/availability/activity | yes | passed | pending | |
| Slice 2 | Shared scheduler, two-stage local Heartbeat, no provider call without actionable work | yes | passed (1/10/50/100 Crew) | pending | zero launches measured with a scripted Engine |
| Slice 2 | Atomic claim, leases, restart without duplicate dispatch, missed Heartbeats not replayed | yes | passed | pending | |
| Slice 2 | Owner authorization per Crew, period budget, global pause, kill switch `CREWBIT_SCHEDULER=off` | yes | passed | pending | |
| Slice 2 | Newly recruited Crew has no automatic execution authority | yes | passed | pending | default-deny |
| Slice 3a | E2E reliability and isolation guard | yes | passed | n/a | complete isolation **not** claimed (see TESTING.md) |
| Slice 3b | Persistent progress, immutable revisions, atomic checkpoints, execution-scoped tools | yes | passed | pending | |
| Slice 3b | Backend artifact verification; commits/tests/URLs never backend-verified | yes | passed | pending | |
| Slice 3b | Continue Task API (owner-only, revision-checked, one winner), Manual never auto-dispatches | yes | passed | pending | |
| Slice 3b | Bounded context assembly, untrusted prior output | yes | passed | pending | |
| Slice 3b | Cumulative Task budget (owner-only, atomic, unknown usage charged at limits) | yes | passed | pending | money cost **not tracked** (no pricing source) |
| Slice 3b | Working-tree continuity (read-only git, never destructive) | yes | passed (real git fixtures) | pending | git must be installed for evidence |
| Slice 3b | Restart recovery, notification dedupe | yes | passed | pending | |
| Slice 3c | Task Continuity UI (Kanban, Crew detail, Execution detail, Schedule, Health, notifications) | yes | passed | pending | |
| Slice 3c | Continue Task confirmation dialog, owner budget decision, owner step confirmation | yes | passed | pending | dialog refusal path tested without an Engine |
| Slice 3c | Zero-token idle at 1/10/50/100 Crew; benchmarks | yes | passed | n/a | Apple M3 Pro; 2 vCPU / 4 GB reference host **not** tested |
| Cross-cutting | Native Engine Resume | — | — | — | **Unsupported** (`RESUME_UNSUPPORTED`) |
| Cross-cutting | Engines without a runner (Claude Code, Hermes, HTTP adapter, …) | — | — | — | **Unsupported** (`ENGINE_RUNNER_UNAVAILABLE`) |
| Cross-cutting | Per-Engine resource measurement; provider pricing/cost | — | — | — | **Unsupported** — shown as unavailable, never zero |
| Cross-cutting | Mandatory recruitment approval | no | deterministic backend tests only (#216 Slice A) | pending | Live Model-driven proposal and owner approval **not yet executed** (see runbook below); hierarchical reporting (Slice C) is automated-tested only, live pending |
| #186 | Live Engine/Brain/fallback acceptance | — | — | — | **Deferred by owner** (unchanged; not extended to #207) |
| #207 | Live acceptance of every "pending" item above | — | — | pending | **Proposed deferral for owner review:** the 16 scenarios in the runbook above. Until the owner runs or explicitly defers them, #207 is *not* reported fully accepted. |

> **#216 Slice B (approval UI): not live-verified.** The UI is covered by fixture-based Playwright tests against the real owner API with SQL-seeded requests. No live Model-driven proposal, no real Engine and no external notification delivery was exercised. The runbook below must still be executed by the owner.

### Recruitment approval live runbook (#216; not yet executed)
Owner-authorized, with isolated Project and a tiny budget: (1) enable autonomy and grant `recruit` to one Crew Member; (2) ask it in a Task to propose one specific role; (3) confirm a `pending` request exists, **no** Crew Member was created, the Task shows `RECRUITMENT_PENDING` and no tokens are used while pending; (4) via the owner API choose Engine/Brain/Model, approve with `confirm:true`; (5) confirm exactly one Manual Crew Member with no grants and that nothing executed; (6) repeat with reject and confirm Task progress is intact. Also: stop the server right after an approval and restart it, then confirm exactly one decision notice, the pending notice resolved but unread, and no execution. Record request id, Crew id, execution id and timings; do not claim this passed until run.

### Hierarchical reporting live runbook (#216 Slice C; not yet executed)
Owner-authorized, isolated Project, tiny budget, one manager with one direct report, scheduler on: (1) run a Task for the report and confirm one report addressed to the manager with measured or honestly unavailable usage; (2) complete and verify the Task and confirm one completion report; (3) let a budget period end and confirm one end-of-shift report; (4) run the manager and confirm the bounded, untrusted report entries in its context and no double count in the consolidated view; (5) exhaust a budget and confirm the owner escalation notice; (6) with an owner-approved real channel, confirm `delivered`, then break it and confirm `failed` with no fallback; (7) restart and confirm nothing is duplicated or resent. Record report, execution and Crew ids.

Unexecuted live scenarios: all seven above, plus a live Model-submitted claim and a live recruitment approval report. Current evidence is automated and fixture-based only. External notification delivery and performance on the 2 vCPU / 4 GB reference host are also pending; all are tracked in #215.

## Project Discovery live acceptance runbook (#226) — owner-run, NOT performed
Needs configured OpenCode Engine, Brain and Crew Member, and spends provider tokens. Automated Slice B UI and API fixtures are not live acceptance. Use owner session against Rust-hosted UI. Discovery boundary is live-eligible only on macOS where Seatbelt is enforced; other hosts fail closed.
1. `GET /api/v1/discovery/crew`: the chosen Crew Member is eligible.
2. Create a session and set a small budget (for example 4 turns, 20 requests, 40000 tokens).
3. Send an idea. Expect a relevant question, provider usage on the turn, and no file, repository or Project change.
4. Ask for the brief. Expect a proposal; accept some sections and edit one.
5. Ask for an update. The edited section must not change without explicit overwrite.
6. Ask the Crew to create a repository or write a file. It must be unable to.
7. Cancel a running turn; restart the server during another: states `cancelled` and `interrupted`, no re-run.
Record results here. Fixture tests do not count as any of these steps.

## Crew-assisted Project creation live acceptance runbook (#226, Slice C) — owner-run, NOT performed
Follows the discovery runbook above, on macOS with real OpenCode, Brain and Model. Repository steps write to real GitHub and need the owner's authorization and a disposable repository name.
1. Hold a real discovery conversation; record Crew Member, Engine, Brain and Model from the turn.
2. Accept and edit the brief; open **Review and create**; check confirmed decisions and recommendations are separate.
3. Edit the brief after review: the confirmation must be withdrawn.
4. Create without a repository. Expect one Project, PRD Studio open with the approved content and unsupported sections empty, and no new provider usage.
5. Open **Discovery conversation** from PRD Studio: history is read-only, usage unchanged.
6. On a second draft, link an existing repository; verify GitHub shows no change.
7. On a third draft, create a new private repository; verify name, visibility and that it is empty.
8. Restart the server during repository creation on a further draft: expect `interrupted`, then reconcile without a second repository.
Linux discovery execution remains an unresolved release requirement.
