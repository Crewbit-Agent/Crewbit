#!/usr/bin/env python3
"""Run only the prebuilt test server, with no inherited provider/owner credentials."""
import os
import tempfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
binary = root / "target/debug/crewbit-server"
# Throwaway data directory so the test server never touches a real store and
# needs no host-provisioned paths.
data_dir = tempfile.mkdtemp(prefix="crewbit-e2e-")
if hint := os.environ.get("CREWBIT_E2E_HINT"):
    path = Path(hint)
    if path.name == "path" and path.parent.name.startswith("crewbit-e2e-hint-"):
        with path.open("x", encoding="utf-8") as marker:
            marker.write(data_dir)
# Deterministic runtime-CLI probes (T20): the server only searches this private PATH, which holds fake runtime CLIs.
bin_dir = Path(data_dir) / "bin"
bin_dir.mkdir()
def fake_cli(name: str, body: str) -> None:
    path = bin_dir / name
    path.write_text("#!/bin/sh\n" + body + "\n", encoding="utf-8")
    path.chmod(0o755)


# codex: signed in, answers the smoke task; opencode: installed only (no documented auth status command);
# claude: installed but signed out. No real runtime, network or credential is involved.
fake_cli("codex", 'case "$1" in --version) echo "codex-cli 9.9.9";; login) echo "Logged in using ChatGPT";; exec) echo CREWBIT_SMOKE_OK;; esac')
fake_cli("opencode", 'case "$1" in --version) echo "opencode 1.2.3";; esac')
fake_cli("claude", 'case "$1" in --version) echo "2.0.0 (Claude Code)";; auth) echo "{\\"loggedIn\\":false}"; exit 1;; esac')
os.execve(binary, [str(binary)], {
    "CREWBIT_BOOTSTRAP_ENABLED": "true",
    "CREWBIT_PUBLIC_ORIGIN": "http://127.0.0.1:18080",
    "CREWBIT_BIND": "127.0.0.1:18080",
    "CREWBIT_WEB_DIR": str(root / "web/dist"),
    "CREWBIT_DATA_DIR": data_dir,
    "PATH": str(bin_dir),
    "CREWBIT_DATABASE_PATH": str(Path(data_dir) / "crewbit.sqlite"),
    # Throwaway credential-store key (T20); created 0600 on first stored credential.
    "CREWBIT_MASTER_KEY_FILE": str(Path(data_dir) / "master.key"),
})
