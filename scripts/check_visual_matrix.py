"""Validate diagnostic coverage, independently of visual acceptance."""
import json
import struct
from itertools import product
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / ".internal-state/matrix-evidence"
ROUTES = """overview projects prd prototype kanban roadmap wiki repository issues
branches pull-requests ci releases templates knowledge history agents skills
workflows health recovery logs usage resources integrations notifications settings""".split()
SIZES = [(1920, 1080), (1440, 900), (1280, 720), (1024, 768),
         (768, 1024), (390, 844), (360, 800)]


def check_png(path, width, height):
    with path.open("rb") as stream:
        header = stream.read(24)
    if (header[:8] != b"\x89PNG\r\n\x1a\n" or header[12:16] != b"IHDR"
            or struct.unpack(">II", header[16:]) != (width, height)):
        raise ValueError(f"Invalid screenshot dimensions: {path.name}")


def collect():
    cases = {}
    for route in ROUTES:
        report = ROOT / f"{'atlas' if route == 'overview' else route}-report.json"
        prefix = {"overview": "atlas", "kanban": "kanban-1"}.get(route, route)
        pending = set(product(SIZES, ("light", "dark"), ("en", "id")))
        for row in json.loads(report.read_text()):
            width, height = row["width"], row["height"]
            theme, lang = row["theme"], row["lang"]
            case = ((width, height), theme, lang)
            key = f"{prefix}-{width}-{theme}-{lang}"
            if (case not in pending or row["key"] != key or row["route"] != route
                    or row["previewStripRemoved"] is not True
                    or not row["actual"] or not row["original"]
                    or not 0 <= row["headerPixels"] <= row["fullPixels"] <= width * height):
                raise ValueError(f"Invalid or duplicate case: {key}")
            pending.remove(case)
            for suffix in ("0", "1", "pair"):
                check_png(ROOT / f"{key}-{suffix}.png",
                          width * (2 if suffix == "pair" else 1), height)
            cases[f"{route}/{theme}/{lang}/{width}x{height}"] = row
        if pending:
            raise ValueError(f"Missing cases for {route}: {pending}")
    return cases


if __name__ == "__main__":
    rows = collect()
    different = sum(row["fullPixels"] > 0 for row in rows.values())
    print(f"{len(rows)} diagnostic pairs; {different} pixel differences (case count)")
