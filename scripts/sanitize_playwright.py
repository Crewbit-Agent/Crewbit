#!/usr/bin/env python3
"""Sanitize Playwright failure diagnostics before CI uploads them (#207).

The artifacts come from a disposable test server (random owner secret, throw-away data directory, no provider credentials),
but traces record request/response headers and bodies, so they are scrubbed anyway: the run's owner secret, session
cookies, CSRF tokens, authorization headers and any token-looking value are replaced, in every text member of every zip
(traces, the HTML report's data) and in every text file. Screenshots (PNG) carry only what the browser rendered.

Fail closed: after scrubbing, the tree is scanned again; if a known secret is still present, or a file cannot be
processed, the directory is deleted and the exit status is non-zero, so nothing is uploaded.
Usage: sanitize_playwright.py DIR [DIR...]   (secrets are read from CREWBIT_E2E_OWNER and CREWBIT_E2E_EXTRA_SECRETS)
"""
import base64
import io
import os
import re
import shutil
import sys
import zipfile
from pathlib import Path

TEXT_SUFFIX = {".trace", ".network", ".json", ".md", ".txt", ".html", ".js", ".css", ".stacks", ".yml", ".yaml", ".svg", ".xml", ""}
PATTERNS = [
    (re.compile(rb'("name"\s*:\s*"(?:x-csrf-token|authorization|cookie|set-cookie|proxy-authorization)"\s*,\s*"value"\s*:\s*")[^"]*(")', re.I), rb"\1[redacted]\2"),
    (re.compile(rb'((?:csrf_token|csrfToken|access_token|session|password|secret|api_key|token)"\s*:\s*")[^"]{4,}(")', re.I), rb"\1[redacted]\2"),
    (re.compile(rb"((?:x-csrf-token|authorization|cookie|set-cookie)\s*[:=]\s*)[^\r\n\"]+", re.I), rb"\1[redacted]"),
    (re.compile(rb"\b(?:sk|cbx|ghp|gho|ghs|xox[bp])[-_][A-Za-z0-9_-]{16,}"), b"[redacted-token]"),
]


def secrets() -> list[bytes]:
    values = [os.environ.get("CREWBIT_E2E_OWNER", "")] + os.environ.get("CREWBIT_E2E_EXTRA_SECRETS", "").split(",")
    return [v.encode() for v in values if len(v) >= 8]


def scrub(data: bytes, known: list[bytes]) -> bytes:
    for s in known:
        data = data.replace(s, b"[redacted-secret]")
    for pattern, repl in PATTERNS:
        data = pattern.sub(repl, data)
    return data


def is_text(name: str) -> bool:
    return Path(name).suffix.lower() in TEXT_SUFFIX


def scrub_zip_bytes(raw: bytes, known: list[bytes]) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(raw)) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for info in src.infolist():
            data = src.read(info.filename)
            if is_text(info.filename):
                data = scrub(data, known)
            dst.writestr(info.filename, data)
    return out.getvalue()


def scrub_zip(path: Path, known: list[bytes]) -> None:
    path.write_bytes(scrub_zip_bytes(path.read_bytes(), known))


# The HTML report embeds its data as a base64 zip; look inside it too.
EMBEDDED = re.compile(rb"data:application/zip;base64,([A-Za-z0-9+/=]+)")


def scrub_html(path: Path, known: list[bytes]) -> None:
    data = path.read_bytes()
    data = EMBEDDED.sub(lambda m: b"data:application/zip;base64," + base64.b64encode(scrub_zip_bytes(base64.b64decode(m.group(1)), known)), data)
    path.write_bytes(scrub(data, known))


def contains_secret(root: Path, known: list[bytes]) -> bool:
    for f in root.rglob("*"):
        if not f.is_file():
            continue
        blobs = []
        if f.suffix == ".zip":
            with zipfile.ZipFile(f) as z:
                blobs = [z.read(n) for n in z.namelist()]
        else:
            raw = f.read_bytes()
            blobs = [raw]
            for m in EMBEDDED.finditer(raw):
                with zipfile.ZipFile(io.BytesIO(base64.b64decode(m.group(1)))) as z:
                    blobs += [z.read(n) for n in z.namelist()]
        if any(s in b for b in blobs for s in known):
            return True
    return False


def sanitize(dirs: list[Path]) -> int:
    known = secrets()
    if not known:
        print("sanitize: no secret to look for (CREWBIT_E2E_OWNER missing); refusing to upload", file=sys.stderr)
        return 2
    try:
        for root in dirs:
            for f in sorted(root.rglob("*")) if root.exists() else []:
                if not f.is_file():
                    continue
                if f.suffix == ".zip":
                    scrub_zip(f, known)
                elif f.suffix == ".html":
                    scrub_html(f, known)
                elif is_text(f.name):
                    f.write_bytes(scrub(f.read_bytes(), known))
        leaked = any(contains_secret(r, known) for r in dirs if r.exists())
    except Exception as e:  # fail closed
        print(f"sanitize: {type(e).__name__}", file=sys.stderr)
        leaked = True
    if leaked:
        for r in dirs:
            shutil.rmtree(r, ignore_errors=True)
        print("sanitize: a secret could not be removed; diagnostics deleted, nothing will be uploaded", file=sys.stderr)
        return 1
    print("sanitize: diagnostics scrubbed and re-checked")
    return 0


if __name__ == "__main__":
    sys.exit(sanitize([Path(a) for a in sys.argv[1:]]))
