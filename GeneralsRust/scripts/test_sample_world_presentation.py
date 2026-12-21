import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from sample_world_presentation import (
    build_budget_table, format_summary, gpu_pass_summary, sample, summarize_runs,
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


class BattleWindowTest(unittest.TestCase):
    def measure(self, seconds, ticks=(24, 25, 26), hidden_at=None, require_visible=False):
        frames = [dict(state="battle", logic_frame=t, windowed_presented_frames=i,
                       host_fixed_logic_ms=t - 20, host_publish_frame_ms=4, host_snapshot_build_ms=3,
                       windowed_surface_presents=i - int(t == hidden_at),
                       windowed_occlusion_frames=3 + int(t == hidden_at),
                       render_size="3840x2160", present_ms=11, present_period_ms=1000/60)
                  for i, t in enumerate(ticks)]
        with patch("sample_world_presentation.read_status", side_effect=frames), \
             patch("sample_world_presentation.time.monotonic", side_effect=range(len(ticks) + 1)), \
             patch("sample_world_presentation.time.sleep"):
            return sample(Mock(poll=Mock(return_value=None)), Path("."), seconds, 24,
                          states={"battle"}, end_tick=26, require_visible=require_visible)

    def test_stop_at_same_battle_phase(self):
        result = self.measure(15)
        self.assertEqual(result["ticks"], [24, 26])
        self.assertEqual(result["samples"][-1]["tick"], 26)
        self.assertEqual(result["seconds"], 2)
        stages = result["sampled_stages_median_ms"]
        self.assertEqual(stages["host_fixed_logic_ms"], 5.5)
        self.assertEqual(stages["host_publish_frame_ms"], 4)
        self.assertEqual(stages["host_snapshot_build_ms"], 3)
        self.assertNotIn("host_client_shell_ms", stages)
        summary = summarize_runs([result, {}])
        self.assertEqual(summary["cpu_stages_ms"]["host_publish_frame_ms"]["median"]["count"], 1)
        self.assertIn("host_fixed_logic_ms", format_summary(2, summary, [], {}))

    def test_interpolated_frames_do_not_repeat_last_logic_cost(self):
        result = self.measure(15, ticks=(24, 25, 25, 25, 26))
        self.assertEqual(result["sampled_stages_median_ms"]["host_fixed_logic_ms"], 5.5)
        self.assertEqual(result["status_samples"], 5)

    def test_partial_battle_is_not_reported_as_complete(self):
        with self.assertRaisesRegex(TimeoutError, "expected 26"):
            self.measure(1)

    def test_visible_budget_ignores_occlusion_before_warmup(self):
        self.assertEqual(self.measure(15, require_visible=True)["occlusion_fps"], 0)
        with self.assertRaisesRegex(RuntimeError, "Occlusion fallback at tick 26"):
            self.measure(15, hidden_at=26, require_visible=True)

    def test_background_probe_retains_separate_rates_and_warns(self):
        with patch("sys.stderr") as log:
            result = self.measure(15, hidden_at=26)
        self.assertTrue(log.write.called)
        self.assertEqual(result["fps"], 0.5)
        self.assertEqual(result["gpu_output_fps"], 1)
        self.assertEqual(result["occlusion_fps"], 0.5)
