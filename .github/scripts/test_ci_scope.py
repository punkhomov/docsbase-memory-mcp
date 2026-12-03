import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


CLASSIFIER = Path(__file__).with_name("ci-scope.py").resolve()


class NativeChecks(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.git("init", "-q")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "ci@example.invalid")
        self.commit("README.md")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.root, text=True).strip()

    def commit(self, name):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("content\n")
        self.git("add", "-A")
        self.git("commit", "-qm", "test change")

    def classify(self, base):
        return subprocess.check_output(
            [sys.executable, CLASSIFIER, base], cwd=self.root, text=True, stderr=subprocess.PIPE
        ).strip()

    def test_documentation_across_commits(self):
        base = self.git("rev-parse", "HEAD")
        for name in ("AGENTS.md", "docs/ci.md", "docs/specs/ci-testing/requirements.md"):
            self.commit(name)
        self.assertEqual(self.classify(base), "docs_only=true")

    def test_native_inputs_even_if_last_commit_is_documentation(self):
        for name in ("src/lib.rs", "tests/fixtures/corpus.md", "docs/specs/schema.sql",
                     ".github/workflows/ci.yml", "unknown/README.md", "AGENTS.md/input.rs"):
            with self.subTest(name=name):
                base = self.git("rev-parse", "HEAD")
                self.commit(name)
                self.commit(f"docs/{Path(name).stem}.md")
                self.assertEqual(self.classify(base), "docs_only=false")

    def test_move_from_code_to_docs_includes_deleted_source(self):
        self.commit("input.rs")
        base = self.git("rev-parse", "HEAD")
        self.git("mv", "input.rs", "AGENTS.md")
        self.git("commit", "-qm", "move")
        self.assertEqual(self.classify(base), "docs_only=false")

    def test_missing_base_runs_native_checks(self):
        self.assertEqual(self.classify("0" * 40), "docs_only=false")
