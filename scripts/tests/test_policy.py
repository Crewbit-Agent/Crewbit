import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from policy import PolicyError, validate_event, validate_files


class PolicyTests(unittest.TestCase):
    def setUp(self):
        self.event = {"repository": {"full_name": "test/repo", "id": 100}, "pull_request": {
            "base": {"ref": "development", "sha": "a" * 40, "repo": {"full_name": "test/repo", "id": 100}},
            "head": {"ref": "issue/3-foundation", "sha": "b" * 40, "repo": {"id": 100}}, "body": "T01\n\nRefs #3\n"}}
        self.load = lambda repo, number: {"number": number, "state": "open"}

    def validate(self, event=None, load=None, ancestor=True):
        validate_event("pull_request", event or self.event, load or self.load, lambda base, head: ancestor)

    def test_valid_actual_issue_and_branch(self):
        self.validate()

    def test_wrong_bases_and_branch_rejected(self):
        for base in ["main", "master", "develop", "feature"]:
            event = copy.deepcopy(self.event)
            event["pull_request"]["base"]["ref"] = base
            with self.assertRaises(PolicyError):
                self.validate(event)
        for branch in ["development", "issue/0-bad", "issue/3-bad;cmd", "feature/3-foundation"]:
            event = copy.deepcopy(self.event)
            event["pull_request"]["head"]["ref"] = branch
            with self.assertRaises(PolicyError):
                self.validate(event)

    def test_release_from_same_repository_development_passes_origin_check(self):
        pr = self.event["pull_request"]
        pr["base"]["ref"] = "main"
        pr["head"]["ref"] = "development"
        pr["body"] = None

        def unexpected_lookup(*args):
            self.fail("Release origin validation must not require a task issue or main ancestry.")

        validate_event("pull_request", self.event, unexpected_lookup, unexpected_lookup)

    def test_release_rejects_fork_or_missing_head_repository(self):
        pr = self.event["pull_request"]
        pr["base"]["ref"] = "main"
        pr["head"]["ref"] = "development"
        for head_repo in [{"full_name": "fork/repo", "id": 101}, None, {}]:
            with self.subTest(head_repo=head_repo), self.assertRaises(PolicyError):
                pr["head"]["repo"] = head_repo
                self.validate()

    def test_release_rejects_wrong_base_repository_identity(self):
        pr = self.event["pull_request"]
        pr["base"]["ref"] = "main"
        pr["base"]["repo"]["id"] = 101
        pr["head"]["ref"] = "development"
        with self.assertRaises(PolicyError):
            self.validate()

    def test_missing_duplicate_or_wrong_issue_links_rejected(self):
        for body in [None, "", "Refs #4", "Refs #3\nRefs #4", "Refs #3\nRefs #3", "Fixes #3"]:
            event = copy.deepcopy(self.event)
            event["pull_request"]["body"] = body
            with self.assertRaises(PolicyError):
                self.validate(event)

    def test_closed_issue_pr_instead_of_issue_and_stale_base_rejected(self):
        for issue in [{"number": 3, "state": "closed"}, {"number": 3, "state": "open", "pull_request": {}},
                      {"number": 4, "state": "open"}]:
            with self.assertRaises(PolicyError):
                self.validate(load=lambda repo, number: issue)
        with self.assertRaises(PolicyError):
            self.validate(ancestor=False)

    def test_push_has_no_implicit_main_or_deletion_exemption(self):
        validate_event("push", {"ref": "refs/heads/development"}, self.load, lambda a, b: True)
        for event in [{"ref": "refs/heads/main"}, {"ref": "refs/heads/development", "deleted": True}]:
            with self.assertRaises(PolicyError):
                validate_event("push", event, self.load, lambda a, b: True)
        with self.assertRaises(PolicyError):
            validate_event("workflow_dispatch", {}, self.load, lambda a, b: True)

    def test_private_generated_and_secret_paths_rejected(self):
        for path in [".env", "web/.env.local", "private.key", "db.sqlite", "web/node_modules/pkg/index.js",
                     "target/debug/app", "dist/index.html", "docs/design-reference/source.html", "PRD.md",
                     ".crewbit-local/checkpoint.md", ".opencode/config.json", "web/test-results/auth.json", "../outside"]:
            with self.subTest(path=path), self.assertRaises(PolicyError):
                validate_files([path])
        validate_files([".env.example", "Cargo.lock", "web/package-lock.json", "web/src/App.svelte", "AGENTS.md"])


if __name__ == "__main__":
    unittest.main()
