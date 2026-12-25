# Crewbit HTTP Agent Adapter — reference implementation

`adapter.py` is a small, real implementation of the `crewbit-agent-adapter/1` contract. It is **not** part of the
Crewbit deployment and Crewbit never requires it: it exists so any runtime Crewbit cannot drive directly can be
bridged over HTTP, and as a worked example for adapter authors. It delegates to a CLI that is really installed on
the machine where it runs (Codex, Claude Code or OpenCode) and uses that CLI's own login. Python 3 standard library only.

```sh
CREWBIT_ADAPTER_TOKEN="$(python3 -c 'import secrets;print(secrets.token_urlsafe(32))')" \
CREWBIT_ADAPTER_RUNTIME=codex python3 examples/http-agent-adapter/adapter.py
```

In Crewbit: Integrations → HTTP Agent Adapter → Set up → URL of the adapter, the token as the access token. Plain HTTP is
only accepted for loopback/private addresses with *Allow local*; for a remote machine put a TLS-terminating reverse proxy
in front. *Connect* reads `GET /crewbit/v1/capabilities`; *Verify execution* (owner confirmation, may use your
subscription quota) dispatches one short run through the contract.

## Contract

| Request | Response |
|---|---|
| `GET /crewbit/v1/capabilities` | `{"protocol":"crewbit-agent-adapter/1","capabilities":["dispatch","status","cancel"],"runtime":"codex"}` |
| `POST /crewbit/v1/runs` `{"input":"<prompt>"}` | `202 {"run_id","status":"running"}`; `429` when busy |
| `GET /crewbit/v1/runs/{id}` | `{"run_id","status":"running\|completed\|failed\|cancelled","output":"…≤64 KiB"}` |
| `POST /crewbit/v1/runs/{id}/stop` | the run view with status `cancelled` |

Every request needs `Authorization: Bearer <token>`. Capabilities not listed (`events`, `checkpoint`, `usage`) are not
claimed. Safety: the adapter refuses to start without a ≥24-character token, binds to `127.0.0.1` by default, never logs
request lines, runs each task in an empty temporary directory (read-only sandbox where the CLI supports it), and caps
concurrency (4), stored runs (64), request size (64 KiB), output (64 KiB) and run time (`CREWBIT_ADAPTER_TIMEOUT`, 300 s).
