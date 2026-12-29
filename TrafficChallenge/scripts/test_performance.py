"""Regression cases for timing that a p95-only budget cannot distinguish."""
from copy import deepcopy
from pathlib import Path
import tempfile
import unittest

from leaderboard import rank, validate_resources
from report import write_html
from test_benchmark import sample, solver


def measurement(*, slow=0, streak=0, p99=1, peak=1):
    case = sample()
    case["timings"][0]["tick"].update(
        late_ticks=slow, longest_late_streak=streak, p99_ms=p99, peak_ms=peak,
        mean_ms=.53 + slow * (p99 - 1) / 100,
    )
    return case


def summary(case):
    return rank(dict(contestants=[solver("module", case)]))[0]["summary"]


class FramePacing(unittest.TestCase):
    def test_two_different_kinds_of_hitch_fail_even_at_good_p95(self):
        # 100 ticks. One slow tick would remain invisible at p99.
        hitch = measurement(slow=2, streak=1, p99=70, peak=70)
        freeze = measurement(slow=4, streak=4, p99=40, peak=40)
        passable = measurement(slow=4, streak=3, p99=40, peak=40)
        self.assertEqual(summary(hitch)["budget_failures"], ["p99"])
        self.assertEqual(summary(freeze)["budget_failures"], ["streak"])
        self.assertTrue(summary(passable)["within_budget"])
        self.assertEqual(summary(hitch)["score"], summary(passable)["score"])

    def test_per_case_median_preserves_evidence_in_raw_repeats(self):
        spike = measurement(slow=1, streak=1, peak=300)
        fast = measurement()
        fast["timings"] *= 2
        fast["timings"] += spike["timings"]
        before = deepcopy(fast)
        self.assertTrue(summary(fast)["within_budget"])
        self.assertEqual(fast, before)
        fast["timings"] += spike["timings"] * 2
        self.assertEqual(summary(fast)["budget_failures"], ["peak"])

    def test_invalid_or_missing_tails_cannot_qualify(self):
        for delta in ({"p50_ms": -1}, {"p99_ms": float("nan")}, {"peak_ms": 0},
                      {"p99_ms": 99, "peak_ms": 99}, {"longest_late_streak": 2},
                      {"late_ticks": 1}, {"late_ticks": True}, {"p50_ms": 5}):
            with self.subTest(delta=delta), self.assertRaises(ValueError):
                case = sample()
                case["timings"][0]["tick"].update(delta)
                validate_resources(case)
        row = sample()
        del row["timings"][0]["tick"]["p99_ms"]
        with self.assertRaisesRegex(ValueError, "timing"):
            summary(row)
        row = sample()
        row["result"]["resources"]["first_tick_memory_bytes"] *= 2
        with self.assertRaisesRegex(ValueError, "resources"):
            summary(row)

    def test_retired_units_do_not_create_a_false_starvation(self):
        retired = sample(name="retired")
        retired["result"]["outcome"].update(ordered=0, settled=0, worst_formation=0)
        active = sample(name="active")
        active["result"]["outcome"]["control"] = dict(
            score=92, clean_finish=False, stuck_units=2, worst_stall_s=8.9,
            worst_no_progress_s=9, p95_delay_s=10, p99_delay_s=20, response_s=.4,
            formation_recovery_s=2, stop_starts=1, heading_reversals=2, route_reversals=1,
            overshoots=5, idle_drift=.1,
        )
        active["result"]["resources"]["peak_memory_bytes"] *= 2
        entry = solver("one", active, retired)
        report = dict(contestants=[entry], pack=dict(benchmark="test", seeds=[0], orders=[0]),
                      scene="scale", repeat=1, machine="host", rustc="rustc")
        rank(report)
        s = entry["summary"]
        self.assertEqual(s["starved_cases"], 0)
        self.assertEqual(s["mean_worst_formation"], .25)
        self.assertEqual(s["control"]["cases"], 1)
        self.assertEqual(s["control"]["stuck_units"], 2)
        self.assertEqual(s["memory_growth_bytes"], 1048576)
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "result.html"
            write_html(report, out)
            rendered = out.read_text()
            for label in ("Movement quality", "Delay p99", "Longest streak", "MiB growth"):
                self.assertIn(label, rendered)
