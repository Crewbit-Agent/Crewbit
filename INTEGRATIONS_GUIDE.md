# Crewbit — Integration configuration checklist and UI guide (T20, #22)

Audience: the workspace owner. Every secret is typed only into the Crewbit **Integrations** dialogs (stored encrypted on
the server, write-only afterwards). Never put a credential in chat, a GitHub issue or PR, a file in the repository or
a command line. Product terms: Engines, Brains, Tools, Knowledge, Source Control, Notifications (see
[TERMINOLOGY.md](TERMINOLOGY.md)). Evidence and status vocabulary: [LIVE_VERIFICATION.md](LIVE_VERIFICATION.md).

## 1. Where everything is

1. Sign in, open **More → Integrations** (route `#/integrations`). Tabs: **Catalog**, **Configured**, **Available**.
2. Cards are grouped **Engines**, **Brains**, **Tools**, **Knowledge**, **Source Control**, **Notifications**.
3. Cards are compact: icon, name, one status badge (*Not configured · Connected · Needs attention · Disabled · Not verified*),
   a short description and one row per configured instance (`Name · Status`, an **on/off switch**, **Test**, **Remove**).
   **Set up** adds an instance (multi-instance kinds only); **Inspect** opens the details: endpoint, authentication,
   credential configured, connection/authentication/execution readiness, models, last verification, errors, retry
   timing, **Edit configuration** (also replaces the credential, write-only), **Test Engine login** (Engines; one short
   prompt; confirms first), **Verify inference** (Brains; model picker; one tiny request; confirms first),
   **Send test notification**, **Sync vault**/**Search**, MCP tool buttons, GitHub resource buttons and **Create** panel.
   Saving never runs anything; the switch turns an instance on (read-only probe) or off (credentials and config kept);
   **Test** re-probes and never makes a billable request; **Remove** asks for confirmation and deletes only that
   instance's configuration and credential, never an external resource.
4. Every card shows *Implementation: available* separately from *Connection: …*. Only *Connected*, *Engine login OK*
   or *Inference ready* are results of a real service answering.
5. Failed checks back off (5 s doubling to 300 s). Inspect shows a live "Retry available in N s." countdown (then "Ready to retry.") and **Test (N)** stays disabled meanwhile; the deadline comes from the server, so closing Inspect or reloading never restarts it and nothing retries automatically.
6. Alerts (an integration became unavailable or recovered) appear in the **Alerts** panel above the status band on the
   Integrations page with **Mark all as read**. They persist across restarts.

## 2. Consolidated checklist (17 integrations)

Implementation = Gate A (real production code, form, owner-confirmed actions). Live status = Gate B, see section 5.

| # | Category | Integration (card name) | Authentication | Required fields | Optional fields | Minimum permission | External dependency | Connect verifies | Functional verification | Cost | Success evidence | Common failures | Implementation | Live status |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Engines | Hermes Agent | API server key | Hermes API server URL, API server key | Allow local endpoint, unauthenticated flag | key valid for health, models, capabilities, runs | a running Hermes API server (optional product) | `GET /health`, `/v1/models`, `/v1/capabilities` | **Test Engine login** → `POST /v1/runs`, poll | quota | *Engine login OK* | `AUTH_FAILED`, `UNAUTHENTICATED_PUBLIC_ENDPOINT`, `TLS_*` | complete | blocked — endpoint + key |
| 2 | Engines | OpenCode | the CLI's own login | none | — | CLI signed in on the server | `opencode` on the server PATH | `opencode --version` (auth stays *unverified*: no status command) | **Test Engine login** → `opencode run` | quota | *Engine login OK* (`execution_verified`) | `BINARY_NOT_FOUND`, `EXECUTION_TIMEOUT` | complete | verified |
| 3 | Engines | Codex | the CLI's own login | none | — | CLI signed in with a *valid* token | `codex` on the PATH | `codex login status` (presence only) | **Test Engine login** → `codex exec --sandbox read-only` | quota | *Engine login OK* | `EXECUTION_AUTH_FAILED` (token expired → `codex login`), `EXECUTION_TIMEOUT` | complete | blocked — host Codex token expired |
| 4 | Engines | Claude Code | the CLI's own login | none | — | CLI signed in | `claude` on the PATH | `claude --version`, `auth status` | **Test Engine login** → `claude -p … --permission-mode plan` | quota | *Engine login OK* | `AUTH_REQUIRED`, `EXECUTION_TIMEOUT` | complete | verified |
| 5 | Engines | HTTP Agent Adapter | bearer token | name, adapter URL, access token | Allow local endpoint | token valid | a process implementing `/crewbit/v1/*` (reference: `examples/http-agent-adapter`) | `GET /crewbit/v1/capabilities` | **Test Engine login** → `POST /crewbit/v1/runs`, poll | quota (the runtime behind it) | *Engine login OK* | `PROTOCOL_MISMATCH`, `EXECUTION_AUTH_FAILED` (runtime login), `EXECUTION_FAILED` | complete | partially verified (connect + capabilities live; run blocked by #3) |
| 6 | Brains | OpenAI-compatible API | API key (Bearer) | name, base URL (with `/v1`), API key | manual models, default model, allow local, unauthenticated flag | models list; chat completions | an OpenAI-format endpoint (gateway/router OK) | `GET {base}/models` | **Verify inference** (prompt `Reply with exactly OK.`, ≤512 output tokens, optional streaming) | billing | *Inference ready · model · tokens · latency* | `AUTH_FAILED`, `RATE_LIMITED`, `NO_MODEL_SELECTED`, `PROVIDER_ERROR`, `INFERENCE_EMPTY_CONTENT`, `INFERENCE_OUTPUT_LIMIT_REACHED`, `INFERENCE_REASONING_ONLY`, `INFERENCE_INVALID_RESPONSE`, `INFERENCE_UNSUPPORTED_PARAMETER`, `INFERENCE_UNEXPECTED_STREAM`, `INFERENCE_PROVIDER_ERROR` | complete | blocked — endpoint + key + authorization |
| 7 | Brains | Anthropic-compatible API | API key (`x-api-key`) | name, base URL, API key | manual models, default model, allow local | models list; messages | an Anthropic-format endpoint | `GET {base}/v1/models` | **Verify inference** | billing | as above | as above | complete | blocked — endpoint + key + authorization |
| 8 | Brains | Custom Provider | API key | name, API protocol, base URL, models (one per line), API key | default model, allow local | per protocol | an endpoint that cannot list models | models endpoint where it exists, else *discovery unsupported* | **Verify inference** | billing | as above | as above | complete | blocked — endpoint + key + authorization |
| 9 | Tools | MCP Server | bearer token | name, MCP endpoint URL, bearer token | allowed tools (one per line), allow local | tools/list; the allowed tools | an HTTP MCP server | JSON-RPC `initialize`, `tools/list` | tool button → `tools/call` (allow-listed, confirm, non-destructive tool only) | depends on the tool | tool list, then bounded text result | `TOOL_NOT_ALLOWED`, `TOOL_NOT_ADVERTISED`, `PROTOCOL_MISMATCH` | complete | blocked — endpoint + token |
| 10 | Knowledge | Local Markdown | none (built in) | none | — | none | none | always available | Knowledge page: create, search, edit (versioned), history | none | notes persist across restart | `409` stale revision | complete | verified (delete/archive not available by design) |
| 11 | Knowledge | Obsidian Vault (optional) | none (filesystem) | vault folder on the server, access (*Read only* default) | — | read (write only if *Read and write*) | a vault folder visible to the server | folder readable, `.md` discovery | **Sync vault**, **Search**; outage → alert, recovery → alert | none | `Synced N notes…`; search hits | `VAULT_NOT_FOUND`, `VAULT_UNAVAILABLE`, `INVALID_PATH` | complete | partially verified (isolated read-only vault; owner vault pending) |
| 12 | Source Control | GitHub (card "GitHub App") | supervised `gh` session · scoped token · own App | mode; token (token mode); App ID, Installation ID, private key (App mode) | repository `owner/name` (**needed for repository actions in every mode**), API address, allow local, co-author opt-in | token: Contents + Pull requests RW, Metadata R on one repo; App: same, installed on that repo | `gh` signed in / GitHub | actor + push permission on the repository | resource buttons; **Create** panel: issue, branch, new file commit (create-only), draft PR | none | listings; created issue/branch/commit/draft PR | `AUTH_FAILED`, `INSUFFICIENT_PERMISSIONS`, `REPO_NOT_ACCESSIBLE`, `VALIDATION_FAILED` | complete | supervised: verified; scoped token and own App: blocked — credentials |
| 13 | Notifications | In-app | none (built in) | none | — | none | none | always available | Alerts panel, unread, mark read, SSE | none | alert stored and shown | — | complete | verified |
| 14 | Notifications | Telegram | bot token | name, bot token, chat ID | Bot API address, alerts opt-in | bot allowed to post in the chat | Telegram Bot API | `getMe`, `getChat` (no message) | **Send test notification** | 1 message | `last_delivery.ok` + the message in the chat | `CHAT_UNREACHABLE`, `AUTH_FAILED` | complete | blocked — token + chat + authorization |
| 15 | Notifications | Discord | webhook URL | name, webhook URL | allow local, alerts opt-in | post to that one channel | Discord webhook | `GET` webhook (no message) | **Send test notification** | 1 message | `last_delivery.ok` + message, no mentions | `WEBHOOK_NOT_FOUND` | complete | blocked — webhook + authorization |
| 16 | Notifications | Email | SMTP password | name, SMTP host, port, encryption, username, password, sender, recipient | alerts opt-in | send as the sender | an SMTP server | TLS + login (no mail) | **Send test notification** | 1 mail | `last_delivery.ok` + the mail | `STARTTLS_UNSUPPORTED`, `AUTH_FAILED`, `TLS_CERTIFICATE_INVALID` | complete | blocked — SMTP + authorization |
| 17 | Notifications | Webhooks | bearer token | name, receiver URL, bearer token | allow local, alerts opt-in | receiver accepts the event | an HTTP receiver | one labelled `crewbit.test` event | the connect probe is the single test event; alerts use `crewbit.notification` | receiver-side | receiver logged exactly one event | `HTTP_ERROR`, `TLS_*` | complete | blocked — receiver + authorization |

## 3. Step-by-step UI guide

Common flow for every row except the built-in ones: **More → Integrations → Catalog → card → Set up →
fill the fields → Save → switch on → Test → Inspect → (action button) → read the result → Remove when finished.**
A saved configuration is not a connection; a connection is not execution or delivery.

**Brains (OpenAI-compatible, Anthropic-compatible, Custom Provider).** Set up → enter name, **Base URL** (OpenAI:
include `/v1`; Anthropic: server root or ending in `/v1` — both forms are normalised, `/v1/models` and `/v1/messages` are never doubled), **API key**; tick *Allow a local or private-network endpoint* only for a
self-hosted gateway (such as Router Thokcer on your network); add models (required for Custom Provider) and an optional
**Default model**. Models and Default model are optional: models are auto-discovered, and when discovery is unsupported Crewbit says so and keeps your manual list (labelled *manual*, never verified until inference succeeds). Verify inference only ever uses the model you select or the configured default; with neither it stays disabled. Save → switch on / **Test** (lists models; no inference) → **Inspect → Verify inference** and confirm (one request of
at most 512 output tokens so reasoning models can reach a final answer; may be billed). A Crewbit confirmation modal names the provider, model and protocol first; nothing is sent until you confirm. HTTP 200 is not success: usable final text is required, reasoning alone is not. A failed attempt keeps Connection/Authentication/model discovery as verified, is shown as one red message with its code, and its safe diagnostics (finish reason, token counts, whether reasoning or content were present, never their text) are under *Diagnostics*; the verified model is recorded per model. Success: *Inference ready · model · tokens · latency*; tokens come from the
provider response, never estimated. If a failure shows `AUTH_FAILED`/`RATE_LIMITED`/`NO_MODEL_SELECTED`, fix the key,
wait, or pick a model in Inspect. Every card action is scoped to its own instance id: **Test** locks and updates only that card (other cards, switches and Set up stay usable), contacts only that instance's endpoint, never runs inference, and a second request for the same instance is refused (`OPERATION_IN_PROGRESS`) while one is running. Status events name the affected instance and only that instance is re-read (a local database read, no provider request). **Verification history vs readiness:** a successful inference record (model, response, tokens, latency, time) is kept through Test (failed ones too), model discovery, rename, disable/enable and restart. It counts as *current* only while the endpoint, protocol and credential version are the ones it was recorded for; after changing any of them it is shown as *Verified earlier … verify again* and the instance is not inference-ready. A disabled instance is never ready. Removing the instance deletes its records. Reconnect = **Test** again; remove = **Remove** (deletes this instance and its credential).

**Engines.** Codex, Claude Code, OpenCode: **Set up → Save → switch on → Test Engine login** (confirm). The Engine keeps
its own login and Brain; Crewbit stores no key. Success: *Engine login OK*. Execution runs in an empty temporary
directory with read-only/plan modes. If you see *The Engine's sign-in was rejected or has expired*, sign in again with
the Engine's own CLI on the server (`codex login`, `claude auth login`) and press **Test Engine login** once more.
Hermes: URL (root, no `/v1`), API server key → switch on → Test Engine login. HTTP Agent Adapter: URL and token → Connect
→ Test Engine login; the reference adapter is `examples/http-agent-adapter` (`README.md` there).

**Tools — MCP Server.** Set up → name, endpoint URL, bearer token, *Allowed tools* (one name per line; only these can
be called). Connect shows the advertised tools. Press a tool button, confirm; the result is the server's real answer.
Use a non-destructive tool for acceptance.

**Knowledge.** *Local Markdown*: **Knowledge** page → **New note** → title + Markdown → Save; search with the search
box; **Edit** saves a new immutable version; history can restore an older version. Notes live in Crewbit's SQLite and
survive restarts. There is no delete/archive in this release (the buttons are visibly disabled). *Obsidian Vault*:
Set up → absolute **Vault folder on the server** → **Access** *Read only* (default) → Save → switch on → **Sync vault**
→ search box + **Search**. If the folder disappears the card turns *Unavailable* with `VAULT_NOT_FOUND`, an alert is
created, native Knowledge keeps working, and when the folder returns **Test** shows *Connected* and a recovery alert
is created. Crewbit never writes to a read-only vault.

**Source Control — GitHub.** Set up → **Connection mode**: *Supervised GitHub CLI session* (uses the `gh` login already
on the server, nothing stored), *Scoped access token* (fine-grained, one repository), or *My own GitHub App* (App ID,
Installation ID, PEM key). Enter **Repository** `owner/name`. Save → switch on (actor and push permission are shown).
Read with the resource buttons. Write with the **Create** panel: choose *Create issue*, *Create branch*, *Commit new
file* (create-only, never overwrites) or *Create draft pull request*, fill the fields, press **Create**, confirm.
Nothing is merged by Crewbit. Each mode must be verified on its own; one mode never proves another.

**Notifications.** *In-app*: nothing to configure. Telegram: name, bot token, chat ID. Discord: name, webhook URL.
Email: host, port (587 STARTTLS / 465 TLS), encryption, username, password, sender, recipient. Webhooks: receiver URL +
bearer token. For each: Save → switch on → **Send test notification** and confirm (Webhooks: the connect probe is the
one test event). Tick *Send Crewbit alerts through this channel* only if you want integration alerts delivered there
(default off). Success: the message arrives and the card shows a successful last delivery; a refusal shows
`DELIVERY_FAILED` and the card stays connected.

## 4. Owner action checklist (one list)

Only what is still missing; enter everything through the UI.

1. **Codex**: run `codex login` on the server host (the stored token no longer refreshes), then press **Test Engine login**
   once on Codex and once on the HTTP Agent Adapter.
2. **Brains**: enter the endpoint and key of at least one OpenAI-format and one Anthropic-format provider (Router Thokcer
   is fine) plus a Custom Provider; authorize one **Verify inference** each.
3. **MCP**: provide an HTTP MCP endpoint, a bearer token, and name one non-destructive tool to allow-list.
4. **Hermes**: provide the API server URL and key (optional product).
5. **GitHub**: create a fine-grained token limited to `crewbit-integration-verification` (Contents RW, Pull requests RW,
   Metadata R) for the scoped-token run, and a GitHub App installed on that repository (App ID, Installation ID, PEM)
   for the App run. Both are entered in the Crewbit dialog.
6. **Notifications**: a Telegram bot token + chat ID, a Discord webhook URL, SMTP settings + recipient, and a webhook
   receiver URL + token, each with permission to send exactly one labelled test message.
7. **Obsidian**: a server-visible vault path to run the read-only check on your real vault.

## Engine status semantics (#178)

| Word | Meaning | Evidence |
|---|---|---|
| **Detected** | the Engine exists (binary/version found) | local detection only |
| **Connected** | the applicable connection **and** authentication checks succeeded | Codex: `codex login status`; Claude Code: `claude auth status`; Hermes and HTTP Agent Adapter: authenticated network call |
| **Engine login OK** | a real, owner-confirmed execution succeeded for this configuration | **Test Engine login** (may use quota) |

Authentication verification and execution verification are separate. **OpenCode** (v2.5.1) has no non-billable status command: `opencode auth list` only lists *stored* credentials and `opencode models` only lists a catalog, and neither proves a working login, so Crewbit does not claim Connected from them and does not read your OpenCode configuration. OpenCode therefore stays **Detected** (authentication *unverified*) until you run **Test Engine login**, which then shows *Engine login OK*. Card status rows show only the operation state (`Connecting...`, `Verifying inference...`, `Verifying execution...`, `Connected`, `Connection failed`); credential information appears only in Inspect → Configuration (write-only).

## Engine capability audit for Brain/Model override (#186)
Evidence levels: **documented** (vendor documentation), **observed** (present in the locally installed binary or `--help`; installed versions: OpenCode 2.5.1, Codex CLI 0.162.1), **verified** (an actual Crewbit-managed execution used the selected Brain and Model — none yet). Nothing was executed against a provider for this audit and no owner configuration was read.

| Engine | Mechanism evidence | Protocols a Crewbit Brain can use | Registry state today |
| --- | --- | --- | --- |
| OpenCode | **automated verified** (real binary vs loopback): `run --standalone --model crewbit/crewbit-assigned` with inline `OPENCODE_CONFIG_CONTENT`; also `run --model provider/model`; inline config via `OPENCODE_CONFIG_CONTENT` and `OPENCODE_CONFIG_DIR` strings observed in the binary (custom providers are configured through that config) | OpenAI-compatible (automated verified); Anthropic (not tested) | automated verified (OpenAI-compatible), not live verified |
| Codex | `-c key=value` config overrides and `-m`; `model_providers.*` with `base_url`, `env_key`, `wire_api` strings observed in the binary | OpenAI **Responses** API only (`wire_api="chat"` is rejected by 0.162) | automated verified (needs a Brain implementing `/responses`), not live verified / incompatible (Anthropic) |
| Claude Code | documented Anthropic endpoint/token/model environment configuration (not locally audited; the CLI is a shell function on this machine) | Anthropic Messages only | unverified (Anthropic) / incompatible (OpenAI) |
| Hermes Agent | not installed here; no contract available to audit | unknown | unverified (undocumented) |
| HTTP Agent Adapter | contract defined by each adapter | unknown | unverified (undocumented) |

Slice 2 observations (OpenCode 2.5.1, Codex CLI 0.162.1, throwaway loopback logger, isolated HOME, no real provider or credential): OpenCode `run` uses a shared background service unless `--standalone`; with inline `OPENCODE_CONFIG_CONTENT` it POSTs only to `<gateway>/chat/completions` (`stream:true`, bearer = `{env:…}` token, model = the alias), also sends a small "title" request and retries 5xx. Codex rejects `wire_api="chat"` and POSTs `<gateway>/responses` (OpenAI Responses API, `stream:true`, tool definitions in the body) with the `env_key` bearer. Both write state only under the isolated directories. Automated tests (`tests/crew_runner.rs`) run the real binaries against a loopback provider and assert: Gateway-only contact, exact assigned Model upstream, project-level config ignored, usage measured, cleanup and revocation. **Not live verified**: no real Brain/Model was used; the owner must authorize one small execution.

Not audited and therefore unverified: ACP, structured output, session continuation across executions, tool-permission enforcement, OpenCode with an Anthropic Brain (`@ai-sdk/anthropic`), Claude Code, Hermes, HTTP adapter. Do not infer them from this table.

### Engine capability: autonomous operations (#186 slice 3)
`autonomous_ops` is `AutomatedVerified` for OpenCode 2.5.1 and Codex 0.162.1 (real binaries, isolated HOME, loopback provider, no credentials) and `Unknown` for every other Engine, for which no autonomous write tool is offered. Not implemented: external report-channel routing, a Skill import tool, UI for policy/grants (API only), live-provider acceptance.
