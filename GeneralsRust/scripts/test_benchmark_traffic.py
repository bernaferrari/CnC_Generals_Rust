import io
import json
import unittest
from contextlib import redirect_stderr, redirect_stdout
from unittest.mock import patch

import benchmark_traffic as traffic


def trial(**changes):
    result = dict(digest="023456789abcdef0", counts=dict(moved=100, near_goal=80, stalled=3),
                  mean_ms=2, p95_ms=3, p99_ms=5, frame_ms=0.5, over_budget=0)
    result.update(changes)
    return result


class TrafficTest(unittest.TestCase):
    def test_steering_patience_cannot_satisfy_a_consecutive_stall_limit(self):
        output = """world_scenarios perf (Enhanced): 100 units (99 moved), 1 collapse, 300 ticks, 125 objects at end
  routes            100 closer, 100 advanced by 5 or near goal, 20 within 5 units of goal, 3 {}
  logic tick        2.000 ms mean, 3ms p95, 5ms p99, 0 over budget
  frame build       0.500 ms mean
  state digest      023456789abcdef0
test result: ok. 1 passed; 0 failed;
"""
        old = traffic.parse(output.format("stalled for 3 s or more"), 100, 300)
        new = traffic.parse(output.format("active within 6 ground units for at least 90 consecutive ticks"), 100, 300)
        self.assertEqual(old["counts"]["patience_ge_90"], 3)
        self.assertEqual(list(traffic.violations(old["counts"], max_stalled=3)), ["missing stalled in current executable"])
        self.assertEqual(new["counts"]["stalled"], 3)
        self.assertFalse(list(traffic.violations(new["counts"], max_stalled=3)))
        self.assertFalse(traffic.same_result(old, new))

    def test_process_cpu_uses_all_workers_and_is_separate_from_logic_time(self):
        with (patch.object(traffic.os, "name", "posix"),
              patch.object(traffic, "child_cpu_seconds", side_effect=[2.0, 4.5]),
              patch.object(traffic.subprocess, "run") as run,
              patch.object(traffic, "parse", return_value=trial())):
            run.return_value.returncode = 0
            sample = traffic.measure(traffic.Path("binary"), 100, 500)
        report = traffic.summarize([sample])
        self.assertEqual(report["process_cpu_ms_per_tick"], 5)
        self.assertEqual(report["mean_ms"], 2)

    def test_optimization_can_require_identical_routes_and_state(self):
        options = ["benchmark", "--binary", "new", "--baseline", "old", "--units", "100",
                   "--repeats", "1", "--require-same-result"]
        for changed in [trial(digest="0000000000000000"), trial(counts={"moved": 99})]:
            with (patch("sys.argv", options), patch.object(traffic, "measure", side_effect=[trial(), changed]),
                  redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()),
                  self.assertRaisesRegex(SystemExit, "state digest or route counts changed")):
                traffic.main()

    def test_timing_noise_is_allowed_but_changed_routes_are_reported(self):
        summary = traffic.summarize([trial(), trial(p95_ms=7, over_budget=2), trial(p95_ms=4)])
        self.assertEqual((summary["p95_ms"], summary["over_budget"]), (4, 2))
        for other in (trial(digest="123456789abcdef0"), trial(counts={"moved": 100})):
            with self.assertRaisesRegex(ValueError, "diverged"):
                traffic.summarize([trial(), other])

    def test_older_results_without_routes_can_be_compared_but_cannot_pass_a_route_limit(self):
        old = traffic.summarize([trial(counts={"moved": 100})])
        self.assertEqual(list(traffic.violations(old)), [])
        missing = list(traffic.violations(old, min_near_goal=0, max_stalled=0))
        self.assertEqual(len(missing), 2)
        self.assertIn("missing stalled", missing[1])

    def test_only_current_results_are_checked_and_failures_keep_all_json_rows(self):
        options = ["benchmark", "--binary", "new", "--baseline", "old", "--units", "100", "200",
                   "--repeats", "1", "--min-near-goal", "80", "--max-stalled", "3", "--max-p95-ms", "3"]
        old = trial(counts={"moved": 100}, p95_ms=9)
        poor = trial(counts=dict(moved=200, near_goal=79, stalled=4), p95_ms=4)
        stream = io.StringIO()
        with (patch("sys.argv", options), patch.object(traffic, "measure", side_effect=[old, trial(), old, poor]),
              redirect_stdout(stream), redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as error):
            traffic.main()
        self.assertEqual([json.loads(line)["units"] for line in stream.getvalue().splitlines()], [100, 200])
        messages = str(error.exception).splitlines()
        self.assertEqual(len(messages), 3)
        self.assertTrue(all(message.startswith("200 movers:") for message in messages))

    def test_motion_alone_cannot_pass_a_progress_requirement(self):
        self.assertEqual(list(traffic.violations({"moved": 100}, min_progressed=90)),
                         ["missing progressed in current executable"])
        self.assertEqual(list(traffic.violations({"moved": 100, "progressed": 89}, min_progressed=90)),
                         ["progressed was 89, expected at least 90"])
        self.assertFalse(list(traffic.violations({"progressed": 90}, min_progressed=90)))

    def test_nonsensical_limits_fail_before_building(self):
        for option, value in [("--min-progressed", "401"), ("--min-near-goal", "401"), ("--max-stalled", "-1"), ("--max-p95-ms", "nan")]:
            with (patch("sys.argv", ["benchmark", option, value]), patch.object(traffic, "build") as build,
                  redirect_stderr(io.StringIO()), self.assertRaises(SystemExit)):
                traffic.main()
            build.assert_not_called()
