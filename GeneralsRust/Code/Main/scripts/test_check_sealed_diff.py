"""Exercise the local seal preflight and the committed range against real Git diffs."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class SealPreflight(unittest.TestCase):
    def test_staged_and_unstaged_edits_require_the_matching_exception(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            rust = root / "GeneralsRust"
            script = rust / "scripts/check_sealed_diff.sh"
            script.parent.mkdir(parents=True)
            shutil.copyfile(Path(__file__).resolve().parents[3] / "scripts" / script.name, script)
            (rust / "sealed_modules.toml").write_text('[[module]]\npath = "model.rs"\n')
            model = rust / "model.rs"
            model.write_text("struct Model;\n")

            def git(*args):
                return subprocess.check_output(
                    ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                     "-c", "commit.gpgsign=false", *args], cwd=root, text=True,
                ).strip()

            def check(arg, expected):
                result = subprocess.run(
                    ["bash", script, arg], cwd=root, capture_output=True, text=True,
                )
                self.assertEqual(result.returncode, expected, result.stderr)
                if expected:
                    self.assertIn("model.rs", result.stderr)

            git("init", "-q")
            git("add", ".")
            git("commit", "-qm", "base")
            base = git("rev-parse", "HEAD")
            check("--working-tree", 0)
            model.write_text("struct Updated;\n")
            check("--working-tree", 1)
            check(base, 0)
            git("add", ".")
            model.write_text("struct Model;\n")
            check("--working-tree", 1)
            git("commit", "-qm", "Unseal: different.rs — unrelated")
            check(base, 1)
            git("commit", "--allow-empty", "-qm", "Unseal: model.rs — API change")
            check(base, 0)
            check("--working-tree", 1)
