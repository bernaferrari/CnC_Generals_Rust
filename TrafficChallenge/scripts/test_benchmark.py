import argparse
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import bench
from report import write_html, write_trials
from trials import aggregate


class Benchmark(unittest.TestCase):
    def test_concurrent_native_build_cannot_replace_active_judge(self):
        with tempfile.TemporaryDirectory() as tmp:
            cargo_output = Path(tmp) / "judge"
            cargo_output.write_bytes(b"fixed judge")
            args = argparse.Namespace(out=Path(tmp) / "scores.json", pack=None,
                                      binary=None, fixed_binary=False, scene="all", reference=None,
                                      modules=[Path("a.wasm")], repeat=1, timeout=10)

            def while_running(args, manifest, binary, work, pack_sha256):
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
            entry = {}
            bench.record_repeat(entry, bench.measure("bin", "a", "open", 0, 0, ["open"], 1), 1)
            with self.assertRaisesRegex(ValueError, "nonrepeatable"):
                bench.record_repeat(entry, bench.measure("bin", "a", "open", 0, 0, ["open"], 1), 2)

    def test_budget_uses_worst_case_after_median_and_preserves_quality(self):
        outcome = dict(score=55, settled=12, ordered=20, worst_formation=.3,
                       final_overlaps=2, wall_ticks=0)
        def case(times):
            row = sample()
            row["result"]["outcome"] = outcome
            row["timings"] = [sample(p95=t)["timings"][0] for t in times]
            return row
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
            return dict(name=name, summary=dict(score=score, within_budget=True), courses={})
        report = dict(scene="all", courses=bench.PRACTICE, pack=bench.pack([0], [0]),
                      contestants=[valid("start", 50), valid("one", 75),
                                   valid("late", 95), dict(name="crash", error="trap")])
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


def sample(score=70, *, name="open", seed=0, order=0, p95=1):
    outcome = dict(score=score, settled=8, ordered=10, worst_formation=.25, final_overlaps=0,
                   wall_ticks=0, jobs_completed=3, jobs_per_minute=12)
    resources = dict(first_tick_memory_bytes=1048576, peak_memory_bytes=1048576,
                     fuel=4567, peak_tick_fuel=234)
    result = dict(benchmark=bench.VERSION, scene=name, seed=seed, order=order,
                  outcome=outcome, resources=resources, ticks=100)

    def timing(t):
        # Six slow samples scattered across 100 ticks, the rest at half cost.
        late = 100 if t / 2 > 1000 / 30 else 6 if t > 1000 / 30 else 0
        return dict(p50_ms=t / 2, p95_ms=t, p99_ms=t, peak_ms=t,
                    mean_ms=.53 * t, first_decile_p95_ms=t, last_decile_p95_ms=t,
                    late_ticks=late, longest_late_streak=late if late == 100 else int(late > 0))
    timings = [dict(tick=timing(p95), planner=timing(p95 / 2))]
    return dict(result=result, timings=timings)


def solver(name, *cases):
    return dict(name=name, sha256="digest", cases=list(cases))


class Ranking(unittest.TestCase):
    def test_equal_scores_share_ranks_but_only_fastest_gets_frontier(self):
        entries = [solver(name, sample(score, p95=cost)) for name, score, cost in
                   [("a", 70, 2), ("b", 70, 1), ("c", 70, 1), ("d", 60, 1),
                    ("e", 55, .75), ("f", 100, 45)]]
        ranked = bench.rank(dict(contestants=entries))
        self.assertEqual([e["summary"]["rank"] for e in ranked], [1, 1, 1, 4, 5, None])
        self.assertEqual([e["name"] for e in ranked if e["summary"]["pareto"]], ["b", "c", "e"])
        self.assertEqual(entries[-1]["summary"]["budget_failures"], ["p95"])

    def test_paired_bootstrap_groups_orientations_and_orders(self):
        def case_set(delta):
            return [sample(50 + i + order + delta, seed=seed, order=order)
                    for i, seed in enumerate([0, 2, 8, 16, 24]) for order in range(3)]
        candidate = solver("<strong>", *reversed(case_set(5)))
        reference = solver("starter.wasm", *case_set(0))
        report = dict(contestants=[candidate, reference])
        bench.rank(report)
        paired, summary = candidate["paired"], candidate["summary"]
        self.assertEqual(paired["delta_ci95"], [5, 5])
        self.assertEqual(paired["wins"], 15)
        self.assertEqual(summary["max_order_spread"], 2)
        self.assertEqual(summary["layout_count"], 4)
        self.assertEqual(summary["peak_memory_bytes"], 1048576)
        self.assertEqual(summary["fuel"], 15 * 4567)
        self.assertEqual(summary["jobs_completed"], 45)
        del candidate["cases"][:3]
        del reference["cases"][-3:]
        bench.rank(report)
        self.assertIsNone(candidate["paired"]["delta_ci95"])
        self.assertIsNone(candidate["summary"]["score_ci95"])
        candidate["cases"][1] = candidate["cases"][0]
        with self.assertRaisesRegex(ValueError, "matched"):
            bench.rank(report)

    def test_scaling_exponent_and_offline_render(self):
        entry = solver("<a>&", sample(name="stress-1000", p95=10),
                       sample(name="stress-100", p95=1))
        report = dict(pack=bench.pack([0], [0]), scene="extreme", contestants=[entry],
                      repeat=1, machine="m", rustc="r")
        bench.rank(report)
        self.assertAlmostEqual(entry["scaling"][1]["exponent"], 1)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "site.html"
            write_html(report, path)
            html = path.read_text()
            self.assertIn("Scaling curve", html)
            self.assertIn("&lt;a&gt;&amp;", html)
            self.assertNotIn("<a>&", html)
            self.assertNotIn("https://", html)

    def test_spend_cap_and_regressions_include_failed_attempts(self):
        report = dict(scene="all", courses=bench.PRACTICE, repeat=1, pack=bench.pack([0], [0]),
                      contestants=[solver(name, *(sample(score if course == "open" else other,
                                                         name=course) for course in bench.PRACTICE))
                                   for name, score, other in [("start", 50, 50), ("one", 38, 61),
                                                              ("two", 90, 80)]])
        bench.rank(report)
        ledger = dict(starter="start", budget_seconds=120, budget_usd=3, trials=[
            dict(agent="agent", module=name, elapsed_seconds=90, cost_usd=cost)
            for name, cost in [("one", 3), ("two", 4)]])
        data = aggregate(report, ledger)["agents"]["agent"]
        a, b = data["trials"]
        self.assertEqual(a["regressed_courses"], ["open"])
        self.assertEqual(a["gain_per_hour"], 400)
        self.assertEqual(b["failure"], "spend limit")
        self.assertEqual(data["gain_per_usd"], -40 / 7)
        self.assertEqual(data["regression_rate"], .5)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "agent.html"
            write_trials(aggregate(report, ledger), path)
            self.assertIn("spend limit", path.read_text())
        ledger["trials"][1].pop("cost_usd")
        with self.assertRaisesRegex(ValueError, "cost_usd"):
            aggregate(report, ledger)

    def test_immutable_judge_no_build_rotates_and_freezes_pack(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary, pack, out = root / "judge", root / "pack.json", root / "result.json"
            modules = [root / f"{v}.wasm" for v in ["x", "y"]]
            for module in modules:
                module.write_bytes(b"\0asm")
            binary.write_bytes(b"judge")
            payload = json.dumps(bench.pack([11], [0, 1])).encode()
            pack.write_bytes(payload)
            args = argparse.Namespace(out=out, pack=pack, modules=modules, repeat=1,
                                      timeout=2, scene="quick", fixed_binary=True,
                                      binary=binary, reference="y.wasm")
            calls = []

            def measure(exe, module, scene, seed, order, names, timeout):
                self.assertEqual(exe, binary.resolve())
                self.assertEqual(module.read_bytes(), b"\0asm")
                calls.append((module.name, order))
                return [sample(seed=seed, order=order)]

            with redirect_stdout(StringIO()), redirect_stderr(StringIO()), \
                    patch.object(bench, "build", side_effect=AssertionError), \
                    patch("bench.platform.platform", return_value="host"), \
                    patch.object(bench, "measure", side_effect=measure), \
                    patch("bench.subprocess.check_output", side_effect=[bench.VERSION, "open\n"]) as run:
                self.assertEqual(bench.compare(args), 0)
            self.assertEqual(run.call_count, 2)
            run.assert_called_with([binary.resolve(), "--list", "quick"], text=True, timeout=20)
            self.assertEqual(calls, [("0", 0), ("1", 0), ("1", 1), ("0", 1)])
            report = json.loads(out.read_text())
            self.assertEqual(report["reference"], "y.wasm")
            self.assertEqual(report["pack_sha256"], bench.digest(payload))
            self.assertTrue(out.with_suffix(".html").is_file())
            report["contestants"][0]["summary"]["score"] = 99
            bench.save(out, report)
            self.assertEqual(bench.load_report(out)["contestants"][0]["summary"]["score"], 70)
            for entry in report["contestants"]:
                entry["cases"].pop()
            bench.save(out, report)
            with self.assertRaisesRegex(ValueError, "incomplete"):
                bench.load_report(out)

    def test_plain_native_binary_rejected_before_measuring(self):
        error = bench.subprocess.CalledProcessError(1, ["native", "--judge-version"])
        with patch("bench.subprocess.check_output", side_effect=error):
            with self.assertRaisesRegex(ValueError, "features judge"):
                bench.course_names("native", "all")

    def test_output_pair_cannot_overwrite_inputs(self):
        for extension in ("json", "html"):
            with self.assertRaisesRegex(ValueError, "separate"):
                bench.check_output(Path("scores.json"), [Path(f"scores.{extension}")])

    def test_unavailable_explicit_reference_stays_unavailable_on_rerender(self):
        candidate = solver("one", sample())
        report = dict(contestants=[candidate, dict(name="missing", error="trap")])
        bench.rank(report, "missing")
        bench.rank(report, report["reference"])
        self.assertIsNone(candidate["paired"])

class ActiveObjectives(unittest.TestCase):
    def test_inactive_tasks_never_supply_perfect_credit_or_zero_throughput(self):
        rows = [sample() for _ in range(24)]
        for row in rows:
            row["result"].update(objective=dict(priority=None, shuttle=False, deadline=None))
            row["result"]["outcome"].update(priority_fraction=1, on_time_fraction=1, jobs_per_minute=0)
        self.assertIsNone(bench.summarize(rows)["on_time_fraction"])
        rows[1]["result"]["objective"]["priority"] = 0
        rows[1]["result"]["outcome"]["priority_fraction"] = .4
        rows[2]["result"]["objective"]["deadline"] = 750
        rows[2]["result"]["outcome"]["on_time_fraction"] = .18
        rows[3]["result"]["objective"]["shuttle"] = True
        rows[3]["result"]["outcome"]["jobs_per_minute"] = 85
        for i, row in enumerate(rows):
            row["result"].update(redirected=i == 4, exposure_zone=i == 5)
            row["result"]["outcome"]["field"] = dict(
                independent=0, independent_settled=0,
                first_order_fraction=.6 if i == 4 else 1,
                exposure_s_per_unit=2 if i == 5 else 0,
                order_credits=[.25,.75] if i == 6 else [])

        total = bench.summarize(rows)
        self.assertEqual(total["priority_fraction"], .4)
        self.assertEqual(total["on_time_fraction"], .18)
        self.assertEqual(total["jobs_per_minute"], 85)
        self.assertEqual(total["first_order_fraction"], .6)
        self.assertEqual(total["exposure_s_per_unit"], 2)
        self.assertEqual(total["order_credit"], .5)
