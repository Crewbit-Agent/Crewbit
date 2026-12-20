import json
from pathlib import Path
import random
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from benchmark import JS_BUDGET, measure


class BudgetTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.dist = Path(self.directory.name)
        (self.dist / ".vite").mkdir()
        self.binary = self.dist / "server"
        self.binary.write_bytes(b"synthetic-binary")

    def manifest(self, data):
        (self.dist / ".vite/manifest.json").write_text(json.dumps(data))

    def test_initial_shared_imports_count_once_but_lazy_imports_excluded(self):
        self.manifest({"entry": {"isEntry": True, "file": "entry.js", "imports": ["shared", "shared"], "dynamicImports": ["lazy"]},
                       "shared": {"file": "shared.js"}, "lazy": {"file": "lazy.js"}})
        for file in ["entry.js", "shared.js", "lazy.js"]:
            (self.dist / file).write_bytes(file.encode() * 100)
        before = measure(self.dist, self.binary)
        (self.dist / "lazy.js").write_bytes(random.Random(0).randbytes(JS_BUDGET * 2))
        self.assertEqual(before, measure(self.dist, self.binary))
        (self.dist / "shared.js").write_bytes(random.Random(0).randbytes(JS_BUDGET * 2))
        with self.assertRaises(ValueError):
            measure(self.dist, self.binary)

    def test_missing_entry_asset_and_path_escape_fail_closed(self):
        self.manifest({})
        with self.assertRaises(ValueError):
            measure(self.dist, self.binary)
        for file in ["missing.js", "../outside.js"]:
            self.manifest({"entry": {"isEntry": True, "file": file}})
            with self.assertRaises(ValueError):
                measure(self.dist, self.binary)

    def test_backend_size_is_enforced(self):
        self.manifest({"entry": {"isEntry": True, "file": "entry.js"}})
        (self.dist / "entry.js").write_text("// fixture")
        with self.binary.open("wb") as binary:
            binary.truncate(50 * 1024 * 1024 + 1)
        with self.assertRaises(ValueError):
            measure(self.dist, self.binary)


if __name__ == "__main__":
    unittest.main()
