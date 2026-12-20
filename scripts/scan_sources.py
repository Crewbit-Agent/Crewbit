#!/usr/bin/env python3
"""Scan only the source inventory, including local new files but never caches/dependencies."""
from pathlib import Path
import shutil
import subprocess
import tempfile

from policy import PolicyError, source_files, validate_files


def main():
    paths = source_files(include_untracked=True)
    validate_files(paths)
    root = Path.cwd().resolve()
    with tempfile.TemporaryDirectory(prefix="crewbit-source-scan-") as directory:
        for name in paths:
            source = Path(name)
            if source.is_symlink() or not source.resolve().is_relative_to(root):
                raise PolicyError("Source inventory contains a symlink or escaped path.")
            target = Path(directory, name)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
        # The history exception is not needed for a source snapshot.
        subprocess.run(["gitleaks", "dir", ".", "--redact=100", "--no-banner",
                        "--ignore-gitleaks-allow"], cwd=directory, check=True)


if __name__ == "__main__":
    main()
