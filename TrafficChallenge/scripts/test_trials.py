"""Checks for practice, public and organizer-only agent reports."""
import argparse
from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import arena
import bench
from report import write_html, write_trials
from test_benchmark import sample, solver
from trials import aggregate


class TrialWorkloads(unittest.TestCase):
    def setUp(self):
        self.digest = "a" * 64
        self.ledger = dict(starter="starter.wasm", budget_seconds=90,
                           trials=[dict(agent="A", module="run.wasm", elapsed_seconds=50)])
        self.report = dict(scene="all", courses=bench.STANDARD, repeat=1,
                           pack=bench.pack([8001], [1]), pack_sha256=self.digest,
                           machine="test host", rustc="test compiler", timeout_seconds=60,
                           judge_sha256="b" * 64, contestants=[
                               solver(name, *(sample(score if course == "gate" else 50,
                                                     name=course, seed=8001, order=1)
                                              for course in bench.STANDARD))
                               for name, score in [("starter.wasm", 70), ("run.wasm", 57)]])
        bench.rank(self.report)

    def test_commitment_and_loss_are_visible_in_both_reports(self):
        self.assertIn("unverified", aggregate(self.report, self.ledger)["evaluation"])
        self.ledger["pack_sha256"] = self.digest
        data = aggregate(self.report, self.ledger)
        for key in ("courses", "repeat", "pack_sha256", "machine", "timeout_seconds", "rustc"):
            self.assertEqual(data[key], self.report[key])
        trial = data["agents"]["A"]["trials"][0]
        self.assertEqual((trial["worst_course"], trial["worst_course_delta"]), ("gate", -13))
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "trials.html"
            write_trials(data, out)
            html = out.read_text()
            for expected in ("matched pack commitment", self.digest, "gate", "13.00"):
                self.assertIn(expected, html)

    def test_bad_ledger_commitment_and_wrong_courses_fail(self):
        for digest in (None, "x", "0" * 64):
            with self.subTest(digest=digest), self.assertRaisesRegex(ValueError, "pack"):
                aggregate(self.report, dict(self.ledger, pack_sha256=digest))
        for courses in (["open"], bench.STANDARD[:-1], bench.STANDARD[:-1] + ["replacement"]):
            with self.subTest(courses=courses), self.assertRaisesRegex(ValueError, "suite"):
                aggregate(dict(self.report, courses=courses), self.ledger)

    def test_practice_remains_diagnostic_when_reloaded(self):
        practice = dict(self.report, courses=bench.PRACTICE)
        for entry in practice["contestants"]:
            entry["cases"] = entry["cases"][:len(bench.PRACTICE)]
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "round.json"
            bench.save(path, dict(practice, practice=False))
            practice = bench.load_report(path)
            self.assertTrue(practice["practice"])
            write_html(practice, path.with_suffix(".html"))
            self.assertIn(" / Practice", path.with_suffix(".html").read_text())
            bench.save(path, dict(practice, courses=bench.PRACTICE[:-1]))
            with self.assertRaisesRegex(ValueError, "suite"):
                bench.load_report(path)
        self.assertIn("Practice", aggregate(practice, self.ledger)["evaluation"])
        with self.assertRaisesRegex(ValueError, "standard"):
            aggregate(practice, dict(self.ledger, pack_sha256=self.digest))

    def test_reflecting_a_public_layout_does_not_make_it_private(self):
        for seed in (0, 1, 136, 137, 143):
            report = dict(self.report, pack=bench.pack([seed], [1]))
            self.assertIn("public", aggregate(report, self.ledger)["evaluation"])
            with self.assertRaisesRegex(ValueError, "fresh"):
                aggregate(report, dict(self.ledger, pack_sha256=self.digest))


class RepeatSchedule(unittest.TestCase):
    def test_rotate_each_repeat_and_drop_nonrepeatable_submission(self):
        args = argparse.Namespace(repeat=3, scene="quick", timeout=10)
        entries = [dict(name=str(i)) for i in range(3)]
        calls = []

        def measure(binary, module, scene, seed, order, names, timeout):
            calls.append(module.name)
            row = sample(p95=calls.count(module.name))
            if module.name == "2" and calls.count("2") == 2:
                row["result"]["resources"]["fuel"] += 1
            return [row]

        with patch.object(bench, "measure", side_effect=measure), redirect_stderr(StringIO()):
            bench.schedule(entries, bench.pack([0], [0]), args, "judge", Path("."), ["open"])
        self.assertEqual(calls, ["0", "1", "2", "1", "2", "0", "0", "1"])
        for entry in entries[:2]:
            self.assertEqual(len(entry["cases"]), 1)
            self.assertEqual([p["repeat"] for p in entry["processes"]], [1, 2, 3])
            self.assertEqual([t["tick"]["p95_ms"] for t in entry["cases"][0]["timings"]], [1, 2, 3])
        self.assertNotIn("cases", entries[2])
        self.assertIn("nonrepeatable", entries[2]["error"])

    def test_staging_does_not_copy_private_outputs_from_source_directories(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "scripts"
            src.mkdir()
            for name in ["bench.py", "pack.json", "result.html", "secret.wasm", "judge.log"]:
                (src / name).write_text("fixture")
            with patch.object(arena, "ROOT", root):
                arena.copy_source(src, root / "copy")
            self.assertEqual([p.name for p in (root / "copy").iterdir()], ["bench.py"])
