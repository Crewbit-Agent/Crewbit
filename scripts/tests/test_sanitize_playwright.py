import json
import os
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import sanitize_playwright as sp

SECRET = "0b1d6f1e-owner-secret-value"


class SanitizeTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name) / "test-results"
        self.root.mkdir()
        os.environ["CREWBIT_E2E_OWNER"] = SECRET

    def trace(self, body: str) -> Path:
        p = self.root / "trace.zip"
        with zipfile.ZipFile(p, "w") as z:
            z.writestr("0-trace.network", body)
            z.writestr("resources/shot.png", b"\x89PNG" + SECRET.encode())  # binary: left alone by design
        return p

    def test_secrets_cookies_and_tokens_are_removed_from_zip_members(self):
        body = json.dumps({"request": {"headers": [{"name": "Cookie", "value": "sid=abc123"}, {"name": "X-CSRF-Token", "value": "tok-1234567"}],
                                       "postData": {"password": SECRET}, "csrf_token": "tok-1234567"}, "note": "sk-live-abcdefghijklmnop12345"})
        p = self.trace(body)
        # the PNG member contains the secret on purpose: the fail-closed re-check must then delete everything
        self.assertEqual(sp.sanitize([self.root]), 1)
        self.assertFalse(self.root.exists(), "diagnostics are deleted when a secret cannot be removed")
        self.assertFalse(p.exists())

    def test_clean_artifacts_are_kept_and_scrubbed(self):
        p = self.root / "trace.zip"
        body = json.dumps({"headers": [{"name": "Cookie", "value": "sid=abc123"}], "x": SECRET, "csrf_token": "tok-1234567", "t": "ghp_abcdefghijklmnopqrstuv"})
        with zipfile.ZipFile(p, "w") as z:
            z.writestr("0-trace.network", body)
        (self.root / "error-context.md").write_text(f"login with {SECRET}\n")
        self.assertEqual(sp.sanitize([self.root]), 0)
        text = zipfile.ZipFile(p).read("0-trace.network").decode()
        for needle in (SECRET, "sid=abc123", "tok-1234567", "ghp_abc"):
            self.assertNotIn(needle, text)
        self.assertNotIn(SECRET, (self.root / "error-context.md").read_text())

    def test_the_html_reports_embedded_data_is_scrubbed_too(self):
        import base64
        import io
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as z:
            z.writestr("report.json", json.dumps({"error": f"password {SECRET}"}))
        page = self.root / "index.html"
        page.write_text('<script>window.x="data:application/zip;base64,' + base64.b64encode(buf.getvalue()).decode() + '"</script>')
        self.assertEqual(sp.sanitize([self.root]), 0)
        inner = sp.EMBEDDED.search(page.read_bytes()).group(1)
        self.assertNotIn(SECRET.encode(), zipfile.ZipFile(io.BytesIO(base64.b64decode(inner))).read("report.json"))

    def test_without_a_secret_to_look_for_nothing_is_uploaded(self):
        os.environ.pop("CREWBIT_E2E_OWNER", None)
        os.environ.pop("CREWBIT_E2E_EXTRA_SECRETS", None)
        self.assertEqual(sp.sanitize([self.root]), 2)


if __name__ == "__main__":
    unittest.main()
