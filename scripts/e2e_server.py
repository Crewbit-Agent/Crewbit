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
os.execve(binary, [str(binary)], {
    "CREWBIT_BOOTSTRAP_ENABLED": "true",
    "CREWBIT_PUBLIC_ORIGIN": "http://127.0.0.1:18080",
    "CREWBIT_BIND": "127.0.0.1:18080",
    "CREWBIT_WEB_DIR": str(root / "web/dist"),
    "CREWBIT_DATA_DIR": data_dir,
    "CREWBIT_DATABASE_PATH": str(Path(data_dir) / "crewbit.sqlite"),
})
