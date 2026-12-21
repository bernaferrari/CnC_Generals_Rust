import unittest

from sample_world_presentation import (
    build_budget_table, format_summary, gpu_pass_summary, summarize_runs,
)


class GpuTimingTest(unittest.TestCase):
    def test_overlaps_do_not_count_as_separate_frame_budgets(self):
        runs = []
        for duration in [9, 11]:
            timings = gpu_pass_summary([
                f"GPU_TIMINGS frame=17 scene_ms=10@0 smoke_ms={duration}@2 "
                f"overlay_ms=2@5 span_ms={duration + 2}"
            ])
            runs.append({"gpu_pass_intervals": timings})
        summary = summarize_runs(runs)
        gpu = summary["gpu_pass_intervals"]
        self.assertEqual(gpu["smoke"]["median"]["median"], 10)
        self.assertEqual(gpu["smoke"]["end_advance_ms"]["median"], 2)
        self.assertEqual(gpu["overlay"]["end_advance_ms"]["median"], 0)
        budget = build_budget_table(summary)
        self.assertEqual([row["metric"] for row in budget], ["gpu.span (median)"])
        self.assertEqual(budget[0]["value"], 12)
        self.assertIn("smoke", format_summary(2, summary, budget, {}))

    def test_missing_gpu_timestamps_do_not_create_fake_zeroes(self):
        summary = summarize_runs([{"fps": 60}])
        self.assertNotIn("gpu_pass_intervals", summary)
        self.assertEqual(len(build_budget_table(summary)), 1)
