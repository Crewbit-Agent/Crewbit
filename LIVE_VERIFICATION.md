# Crewbit — Live Verification Procedures (T20, #22)

Status of this document: **procedures**. Gate A (production implementation, 17/17) is done in code; Gate B (real owner-configured acceptance, 17/17) needs the owner. Only non-billable observations on the development host were made by an agent (see "Host observations" below). Live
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
| **execution verified** | an owner-confirmed smoke task or test message succeeded (`execution_ready`, `last_delivery.ok`) | Crewbit status card after *Verify execution* / *Send test notification* |
| **live verified** | authentication verified **and** execution verified on the real service by the owner | owner sign-off on the issue |
| **live verification pending** | implemented, no owner service contacted yet | default state of every integration that needs an owner-supplied endpoint or credential |
| **unsupported** | no documented interface exists, so nothing is claimed | stated in `ARCHITECTURE.md` capability matrix |

Cost key: **none** = no tokens or money; **quota** = consumes subscription/API quota of the owner's account (one
short prompt, a few hundred tokens); **msg** = one visible message in the owner's channel.

## Common rules

1. Work only through the Crewbit UI (Settings → Integrations). *Connect* / *Test* never send messages or run agent
   tasks; only *Verify execution* and *Send test notification* do, and both ask for confirmation.
2. Timeouts: HTTP(S) checks 5 s, SMTP 15 s, CLI probes 3 s, smoke tasks 120 s. A timeout is a failed check, not a pass.
3. Failed checks back off (5 s doubling to 300 s); wait for the shown retry time instead of repeating.
4. HTTPS always verifies the certificate chain and host name. A private CA needs `CREWBIT_EXTRA_CA_FILE` (see
   `DEPLOYMENT.md`); never work around a certificate error.
5. Use the minimum permissions listed. Revoke or delete the test credential afterwards and use *Remove credential*
   in Crewbit.
6. Record only the status card outcome (state label, error code, timestamps) in the issue. Never record a
   credential, URL token, chat history or private-key material.

## Per-integration procedures

| Integration | Required configuration | Credential and minimum permission | Endpoint contacted | Procedure | Expected result | Timeout | Cost | Cleanup |
|---|---|---|---|---|---|---|---|---|
| **Hermes Agent** | URL of the Hermes API server (default `http://127.0.0.1:8642`, root without `/v1`); *Allow local* for loopback | `API_SERVER_KEY` of that server; read access to health/models/capabilities, run permission for the smoke task | `GET /health`, `/v1/models`, `/v1/capabilities` (probe); `POST /v1/runs`, `GET /v1/runs/{id}` (smoke) | 1 Set up → Save → *Connect*. 2 *Verify execution* and confirm | Connected + authentication verified; after smoke, *Execution ready* | 5 s / 120 s | none / quota (one short run) | stop the run if still active (`/v1/runs/{id}/stop`), remove the credential |
| **OpenCode** | none (fixed `opencode` binary on the server `PATH`) | the CLI's own login; OpenCode has no documented auth-status command, so authentication stays *unverified* | local process `opencode --version`; smoke `opencode run` | *Connect*; then *Verify execution* | *Detected*; after smoke *Execution ready* | 3 s / 120 s | none / quota | none |
| **Codex** | none (fixed `codex`) | the CLI's own ChatGPT/API login (`codex login status`) | local `codex --version`, `login status`; smoke `codex exec --sandbox read-only` | *Connect*; *Verify execution* | Healthy; after smoke *Execution ready* | 3 s / 120 s | none / quota | none |
| **Claude Code** | none (fixed `claude`) | the CLI's own login (`claude auth status`) | local `claude --version`, `auth status`; smoke `claude -p … --permission-mode plan` | *Connect*; *Verify execution* | Healthy; after smoke *Execution ready* | 3 s / 120 s | none / quota | none |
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

* Every row above is *live verification pending*; none is claimed live verified.
* GitHub official identity (maintainer manifest) and co-author trailer acceptance (T09/T23) need two authorized
  disposable repositories and are outside T20.
* Task dispatch, cancellation, checkpoints and reassignment are not implemented by T20 and are not claimed.

## Gate A / Gate B

* **Gate A — production implementation**: real protocol code, dedicated forms, owner-confirmed actions and honest failure states for all 17 integrations; zero mock servers, fake CLIs, simulated providers or placeholder results in the repository.
* **Gate B — real acceptance**: the owner configures each integration through the Crewbit UI and authorizes the billable or externally visible action; evidence is the status card, never a pasted credential.

## Actions added after the initial procedures (all owner-confirmed, none run by an agent)

| Integration | Action (UI button → endpoint) | Cost | Expected result |
|---|---|---|---|
| LLM providers | *Verify inference* → `POST /integrations/{id}/verify-inference` (optional `model`, `stream`) | quota/billing: one request of ≤16 output tokens | status card shows `Inference ready · model · tokens · latency`; failures show `AUTH_FAILED`, `RATE_LIMITED`, `NO_MODEL_SELECTED`, `PROVIDER_ERROR`… |
| HTTP Agent Adapter | *Verify execution* → `POST {url}/crewbit/v1/runs` then `GET …/runs/{id}` | quota (one short run) | `Execution ready` when the run completes with the expected marker |
| MCP | tool buttons (allow-listed tools only) → `POST /integrations/{id}/tools/call` | depends on the tool | bounded text result; `TOOL_NOT_ALLOWED` / `TOOL_NOT_ADVERTISED` otherwise |
| Obsidian | *Sync vault*, search box → `POST …/vault/sync`, `GET …/vault/notes?q=` | none (read-only) | counts of new/changed/unchanged/removed notes; FTS results. Writes (`POST …/vault/write`) need a `read_write` vault and an `expected_hash` |
| GitHub | resource buttons → `GET …/github/{repositories,issues,pulls,branches,workflows,runs,projects}`; writes `POST …/github/{issues,branches,pulls}` | none (reads) / modifies the repository (writes, `confirm` required) | compact listings; writes only in the configured repository |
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
