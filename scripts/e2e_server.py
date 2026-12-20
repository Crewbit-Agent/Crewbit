#!/usr/bin/env python3
"""Run only the prebuilt test server, with no inherited provider/owner credentials."""
import os
from pathlib import Path

root = Path(__file__).resolve().parents[1]
binary = root / "target/debug/crewbit-server"
os.execve(binary, [str(binary)], {
    "CREWBIT_BIND": "127.0.0.1:18080",
    "CREWBIT_WEB_DIR": str(root / "web/dist"),
})
