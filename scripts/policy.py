#!/usr/bin/env python3
"""Read-only repository hygiene and issue/branch policy; never authorizes a merge."""
import argparse
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess


class PolicyError(ValueError):
    """An unmet repository policy."""


def source_files(include_untracked=False):
    args = ["git", "ls-files", "-z", "--cached"]
    if include_untracked:
        args += ["--others", "--exclude-standard"]
    return sorted(set(os.fsdecode(p) for p in subprocess.check_output(args).split(b"\0") if p))


def validate_files(paths):
    private_roots = {"internal", ".internal-state", ".crewbit-local", "design-reference-local",
                     "design-reference", "technical-handoff", "secrets", "credentials", "vault"}
    local_parts = {"node_modules", "target", "dist", "build", ".svelte-kit", ".vite", ".cache",
                   ".orca", ".claude", ".codex", ".opencode", ".hermes", ".gemini", ".obsidian",
                   "test-results", "playwright-report", "coverage", "__pycache__"}
    private_docs = {"start_here.md", "prd.md", "tasks.md", "orca_start.md", "technical_changelog.md"}
    for name in paths:
        path = PurePosixPath(name)
        lower = name.lower()
        parts = tuple(part.lower() for part in path.parts)
        forbidden = (path.is_absolute() or ".." in parts or not parts
                     or parts[0] in private_roots or bool(local_parts.intersection(parts))
                     or parts[:2] == ("docs", "design-reference")
                     or (len(parts) == 1 and parts[0] in private_docs)
                     or (path.name.startswith(".env") and path.name != ".env.example")
                     or lower.endswith((".pem", ".key", ".p12", ".pfx", ".sqlite", ".sqlite3", ".db",
                                        ".db-wal", ".db-shm", ".sqlite-wal", ".sqlite-shm", ".log", ".pyc", ".cdx.json")))
        if forbidden:
            raise PolicyError(f"Forbidden source path: {name}")


def validate_event(event_name, event, load_issue, is_ancestor):
    if event_name == "push":
        if event.get("ref") != "refs/heads/development" or event.get("deleted"):
            raise PolicyError("Only post-merge development pushes are valid.")
        return
    if event_name != "pull_request":
        raise PolicyError("Unsupported CI event; no implicit policy exemption.")
    pr = event["pull_request"]
    repository = event["repository"]
    repo = repository["full_name"]
    if pr["base"]["repo"]["full_name"].lower() != repo.lower():
        raise PolicyError("PR base repository mismatch.")
    base_ref = pr["base"]["ref"]
    branch = pr["head"]["ref"]
    if base_ref == "main":
        repo_id = repository.get("id")
        head_repo = pr["head"].get("repo") or {}
        if (type(repo_id) is not int or repo_id <= 0 or branch != "development"
                or head_repo.get("id") != repo_id or pr["base"]["repo"].get("id") != repo_id):
            raise PolicyError("PRs to main must originate from this repository's development branch.")
        return
    if base_ref != "development":
        raise PolicyError("Task PR base must be development.")
    match = re.fullmatch(r"issue/([1-9][0-9]*)-([a-z0-9]+(?:-[a-z0-9]+)*)", branch)
    if not match:
        raise PolicyError("Branch must be issue/<number>-<short-slug>.")
    number = int(match[1])
    refs = re.findall(r"^Refs #([1-9][0-9]*)\s*$", pr.get("body") or "", re.MULTILINE)
    if refs != [str(number)]:
        raise PolicyError("PR must contain exactly one standalone Refs #N matching its branch.")
    issue = load_issue(repo, number)
    if issue.get("number") != number or issue.get("state") != "open" or "pull_request" in issue:
        raise PolicyError("Branch must reference an actual open issue, not a PR.")
    base, head = pr["base"]["sha"], pr["head"]["sha"]
    if not all(re.fullmatch(r"[a-f0-9]{40}", sha) for sha in (base, head)):
        raise PolicyError("Invalid commit identity.")
    if not is_ancestor(base, head):
        raise PolicyError("PR head must include the recorded current development base; update and re-run checks.")


def github_issue(repo, number):
    # No shell expansion, no credential values or issue body in logs.
    result = subprocess.run(["gh", "api", f"repos/{repo}/issues/{number}"],
                            capture_output=True, text=True, check=False)
    if result.returncode:
        raise PolicyError("Cannot verify GitHub issue (permissions/network); fail closed.")
    return json.loads(result.stdout)


def git_ancestor(base, head):
    return subprocess.run(["git", "merge-base", "--is-ancestor", base, head], check=False).returncode == 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--include-untracked", action="store_true")
    parser.add_argument("--github-event", action="store_true")
    args = parser.parse_args()
    paths = source_files(args.include_untracked)
    validate_files(paths)
    for path in paths:
        if Path(path).is_symlink():
            raise PolicyError(f"Source symlinks are not allowed: {path}")
    if args.github_event:
        event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
        validate_event(os.environ["GITHUB_EVENT_NAME"], event, github_issue, git_ancestor)
    print(f"Source hygiene passed ({len(paths)} files)." +
          (" GitHub branch/base policy verified." if args.github_event else " Remote PR policy NOT checked locally."))


if __name__ == "__main__":
    try:
        main()
    except (PolicyError, KeyError, OSError, ValueError) as error:
        raise SystemExit(f"policy: {error}") from error
