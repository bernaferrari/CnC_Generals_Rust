import argparse
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import bench
from report import write_html
from trials import aggregate


class Benchmark(unittest.TestCase):
    def test_concurrent_native_build_cannot_replace_active_judge(self):
        with tempfile.TemporaryDirectory() as tmp:
            cargo_output = Path(tmp) / "judge"
            cargo_output.write_bytes(b"fixed judge")
            args = argparse.Namespace(out=Path(tmp) / "scores.json", pack=None,
                                      modules=[Path("a.wasm")], repeat=1, timeout=10)

            def while_running(args, manifest, binary, work):
                cargo_output.write_bytes(b"native solver")
                self.assertEqual(binary.read_bytes(), b"fixed judge")
                return 0

            with patch.object(bench, "build", return_value=cargo_output), \
                    patch.object(bench, "run_round", side_effect=while_running):
                self.assertEqual(bench.compare(args), 0)

    def test_bad_packs(self):
        for bad in ([], [-1], [2**64], [0, 0], [True], ["1"]):
            with self.assertRaises(ValueError):
                bench.validate(bench.pack(bad, [0]))
        bench.validate(bench.pack([0, 2**64-1], [0, 1]))

    def test_disagreement_in_repeat_fails_judging(self):
        row = {"scene": "open", "seed": 0, "order": 0, "benchmark": bench.VERSION,
               "tick": {}, "planner": {}, "outcome": {"score": 1}}
        with patch("bench.subprocess.run") as run:
            run.side_effect = [bench.subprocess.CompletedProcess([], 0, json.dumps([r]))
                               for r in (row, dict(row, outcome={"score": 2}))]
            with self.assertRaisesRegex(ValueError, "nonrepeatable"):
                bench.measure("bin", "a", "open", 0, 0, ["open"], 2, 1)

    def test_budget_uses_worst_case_after_median_and_preserves_quality(self):
        outcome = dict(score=55, settled=12, ordered=20, worst_formation=.3,
                       final_overlaps=2, wall_ticks=0)
        def case(times):
            return dict(result=dict(outcome=outcome),
                        timings=[{"tick": {"p95_ms": t, "peak_ms": t}} for t in times])
        good = case([5, 5, 55])
        bad = case([2, 45, 45])
        self.assertTrue(bench.summarize([good])["within_budget"])
        result = bench.summarize([good, bad])
        self.assertEqual(result["score"], 55)
        self.assertFalse(result["within_budget"])
        outcome["wall_ticks"] = 1
        self.assertFalse(bench.summarize([good])["within_budget"])

    def test_reports_escape_untrusted_names_and_messages(self):
        report = dict(pack=bench.pack([0], [0]), repeat=1, scene="all", machine="", rustc="",
                      contestants=[dict(name="<tag>", error="<script>x</script>")])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "test.html"
            write_html(report, path)
            text = path.read_text()
            self.assertIn("&lt;tag&gt;", text)
            self.assertNotIn("<script>", text)

    def test_deadlines_and_missing_or_invalid_runs_count_as_zero(self):
        def valid(name, score):
            return dict(name=name, summary=dict(score=score, within_budget=True))
        report = dict(scene="all", contestants=[valid("start", 50), valid("one", 75),
                                                 valid("late", 95), dict(name="crash",error="trap")])
        ledger = dict(starter="start", budget_seconds=60,
                      trials=[dict(agent="a",module=name,elapsed_seconds=duration)
                              for name, duration in [("one",42), ("late",61), ("crash",12), (None,60)]])
        results = aggregate(report, ledger)["agents"]["a"]
        self.assertEqual(results["failed"], 3)
        self.assertEqual(results["scores"], [75, 0, 0, 0])
        self.assertEqual(results["median_gain"], -50)
        ledger["trials"][0]["agent"] = "b"
        with self.assertRaises(ValueError):
            aggregate(report, ledger)
