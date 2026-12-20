#!/usr/bin/env python3
"""T01 size gate only, NOT a production performance benchmark."""
import argparse
import gzip
import json
from pathlib import Path

JS_BUDGET = 150_000
BINARY_BUDGET = 50 * 1024 * 1024


def measure(dist, binary):
    dist = dist.resolve()
    manifest = json.loads((dist / ".vite/manifest.json").read_text())

    def asset(name):
        path = (dist / name).resolve()
        if not path.is_relative_to(dist) or not path.is_file():
            raise ValueError("Missing or escaped build asset.")
        return path

    entries = {name: item for name, item in manifest.items() if item.get("isEntry")}
    if not entries:
        raise ValueError("No Vite entry; cannot prove initial JS budget.")
    sizes = {}
    for name in entries:
        visited, javascript, css = set(), set(), set()

        def visit(key):
            if key in visited:
                return
            visited.add(key)
            item = manifest[key]
            file = item["file"]
            if not file.endswith(".js"):
                raise ValueError("Expected a JavaScript entry/import.")
            javascript.add(file)
            css.update(item.get("css", []))
            for imported in item.get("imports", []):
                visit(imported)

        # Dynamic imports are lazy, not part of the entry's initial transfer.
        visit(name)
        js_size = sum(len(gzip.compress(asset(file).read_bytes(), compresslevel=9, mtime=0)) for file in javascript)
        css_size = sum(len(gzip.compress(asset(file).read_bytes(), compresslevel=9, mtime=0)) for file in css)
        if js_size > JS_BUDGET:
            raise ValueError(f"Initial JS for {name} exceeds {JS_BUDGET} gzip bytes: {js_size}")
        sizes[name] = {"initial_js_gzip_bytes": js_size, "css_gzip_bytes": css_size}
    binary_bytes = binary.stat().st_size
    if binary_bytes > BINARY_BUDGET or binary_bytes == 0:
        raise ValueError(f"Backend binary outside 1..{BINARY_BUDGET} bytes: {binary_bytes}")
    return {"scope": "T01 size-only, not production performance", "entries": sizes, "binary_bytes": binary_bytes}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dist", type=Path, default=Path("web/dist"))
    parser.add_argument("--binary", type=Path, default=Path("target/release/crewbit-server"))
    args = parser.parse_args()
    print(json.dumps(measure(args.dist, args.binary), indent=2))
