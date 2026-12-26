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
# The server only searches this private, EMPTY directory for runtime CLIs: the e2e host reports honestly that none is
# installed (no fake executables, no simulated runtimes). Real runtimes are verified live (LIVE_VERIFICATION.md).
bin_dir = Path(data_dir) / "bin"
bin_dir.mkdir()
# Authorised server-side folder for the Skill local-folder import test (empty; the test creates its fixtures here).
skill_dir = Path(data_dir) / "skill-imports"
skill_dir.mkdir()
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
    "CREWBIT_SKILL_IMPORT_DIRS": str(skill_dir),
})
