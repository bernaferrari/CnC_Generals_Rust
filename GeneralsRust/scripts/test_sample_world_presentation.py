import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from sample_world_presentation import (
    build_budget_table, format_summary, frame_timings, gpu_pass_summary, sample, summarize_runs,
)


class RenderedWindowTest(unittest.TestCase):
    def test_draw_ahead_and_an_actual_skip_have_different_evidence(self):
        from sample_world_presentation import rendered_window
        first = dict(logic_frame="30", rendered_epoch="2", rendered_tick="30",
                     rendered_world_steps="100", skipped_rendered_steps="4")
        last = dict(logic_frame="180", rendered_epoch="2", rendered_tick="180",
                    rendered_world_steps="249", skipped_rendered_steps="4")
        ahead = rendered_window(dict(first, rendered_tick="31"), last)
        self.assertEqual(ahead["rendered_ticks"], [31, 180])
        self.assertFalse(ahead["rendered_ticks_aligned"])
        self.assertEqual(ahead["skipped_rendered_steps"], 0)
        gap = rendered_window(first, dict(last, skipped_rendered_steps="5"))
        self.assertTrue(gap["rendered_ticks_aligned"])
        self.assertEqual(gap["skipped_rendered_steps"], 1)
        summary = summarize_runs([ahead, gap, {}])
        self.assertEqual(summary["rendered_windows"], {"count": 2, "misaligned": 1, "skipped_steps": 1})
        with self.assertRaisesRegex(RuntimeError, "Inconsistent"):
            rendered_window(first, last)
        with self.assertRaisesRegex(RuntimeError, "world changed"):
            rendered_window(first, dict(last, rendered_epoch="3"))
        self.assertEqual(rendered_window({}, last), {})


class FrozenCaptureTest(unittest.TestCase):
    def verify(self, pictures, last_tick="180"):
        from sample_world_presentation import verify_frozen_capture
        statuses = [{}, *({"logic_frame": "180", "render_frame_stats": f"submit_frame=1 frame={frame}"}
                         for frame in (180, 189, 190, 191, 213, 214, 236)),
                    {"logic_frame": last_tick, "render_frame_stats": "frame=237"}]
        images = iter(pictures)

        def capture(process, directory, path):
            path.write_bytes(next(images))

        with tempfile.TemporaryDirectory() as tmp, patch("sample_world_presentation.time.sleep"), \
                patch("sample_world_presentation.read_status", side_effect=statuses), \
                patch("sample_world_presentation.capture", side_effect=capture):
            directory = Path(tmp)
            target = directory / "capture.png"
            try:
                result = verify_frozen_capture(Mock(**{"poll.return_value": None}), directory, target, 180)
            finally:
                self.assertEqual(target.read_bytes(), pictures[0])
                saved = list(directory.glob("capture-draw-*.png"))
                self.assertEqual([p.read_bytes() for p in saved], [pictures[1]] if pictures[1] != pictures[0] else [])
            return result

    def test_waits_for_distinct_draws_despite_partial_status(self):
        result = self.verify([b"same"] * 3)
        self.assertEqual(result["request_frames"], [190, 213, 236])

    def test_detects_a_changed_readback(self):
        with self.assertRaisesRegex(RuntimeError, "changed between draws 190 and 213"):
            self.verify([b"first", b"second"])

    def test_rechecks_tick_after_last_readback(self):
        with self.assertRaisesRegex(RuntimeError, "got 181"):
            self.verify([b"same"] * 3, last_tick="181")


class ShoreStrikeTest(unittest.TestCase):
    def test_shore_probe_uses_one_real_strike_and_keeps_the_default_fixture_separate(self):
        from sample_world_presentation import main
        with patch("sample_world_presentation.run_once", return_value={}) as run, patch("builtins.print"):
            with patch("sys.argv", ["sample", "--shore-strike"]):
                main()
            args = run.call_args.args[0]
            self.assertTrue(args.shore_strike and args.nuclear_crowd and args.direct and args.crowd_4k)
            self.assertEqual((args.scene, args.warmup), ("Heartland Shield", 24))
            with patch("sys.argv", ["sample", "--extreme-crowd"]):
                main()
            args = run.call_args.args[0]
            self.assertFalse(args.shore_strike or args.nuclear_crowd)


class VirtualHostTest(unittest.TestCase):
    def test_single_and_paired_suites_launch_only_the_private_virtual_host(self):
        import io
        import json
        from benchmark_world import main

        def match(args, *_):
            self.assertTrue(args.virtual_host and args.direct and args.crowd_4k)
            self.assertFalse(args.require_visible)
            self.assertEqual(args.check_presentation, "scene")
            return dict(virtual_host=True, ticks=[30, 180], render_size="3840x2160",
                        gpu_output_fps=72, occlusion_fps=72, fps=0, logic_hz=30,
                        camera_targets=["1,2,3"] * 2,
                        crowd_digests={str(t): "ok" for t in range(30, 181, 30)})

        for paired in (False, True):
            argv = ["bench", "--virtual-host", "--scene", "march", "--check-scene-clock", "--repeats", "1"]
            if paired:
                argv.extend(["--baseline", "old", "--max-loss", "5"])
            with self.subTest(paired=paired), patch("sys.argv", argv), patch("sys.stderr"), \
                    patch("sys.stdout", new_callable=io.StringIO) as out, \
                    patch("sample_world_presentation.subprocess.Popen") as popen, \
                    patch("sample_world_presentation.shutil.copy2", side_effect=lambda src, dst: dst.touch()), \
                    patch("sample_world_presentation.measure_match", side_effect=match):
                popen.return_value.__enter__.return_value.pid = 10
                main()
                self.assertEqual(popen.call_count, 2 if paired else 1)
                for call in popen.call_args_list:
                    command = call.args[0]
                    self.assertEqual(command[1:3], ["--ui", "gpui-offscreen"])
                    self.assertIn("-runtime_host=windowed", command)
                    self.assertIn("-runtime_host_private_profile=1", command)
                    self.assertIn("-hud_backend=gpui", command)
                report = json.loads(out.getvalue())["report"]
                if paired:
                    self.assertEqual(report["paired_gpu_output_fps_delta"], [0])
                else:
                    self.assertTrue(report["virtual_host"])

    def test_only_explicit_crowd_scenes_without_surface_gates(self):
        from benchmark_world import main
        from sample_world_presentation import parse_args

        with patch("sys.stderr"), patch("benchmark_world.measure_suite") as suite:
            for options in ([], ["--scene", "pan"], ["--scene", "march", "--scene", "camera"],
                            *[["--scene", "march", flag] for flag in
                              ("--require-all-ticks", "--realtime", "--fresh-30", "--fps-120", "--check-budgets")],
                            ["--scene", "march", "--min-fresh-hz", "1"]):
                with self.subTest(options=options), patch("sys.argv", ["bench", "--virtual-host", *options]), \
                        self.assertRaises(SystemExit):
                    main()
            suite.assert_not_called()
            for options in ([], ["--direct", "--lone-eagle"], ["--workload", "battle", "--require-visible"],
                            ["--extreme-crowd", "--hud-backend", "wnd"], ["--town-strike", "--check-presentation"]):
                with self.subTest(options=options), self.assertRaises(SystemExit):
                    parse_args(["--virtual-host", *options])

    def test_windowless_sampling_requires_host_confirmation_and_only_offscreen_draws(self):
        def measure(**change):
            frames = [dict(state="InGame", logic_frame=24 + i, virtual_host="1", windowed_surface_presents=0,
                           windowed_presented_frames=10 + i, windowed_occlusion_frames=10 + i,
                           render_size="3840x2160", present_ms=3, present_period_ms=1000 / 60)
                      for i in range(3)]
            frames[1].update(change)
            with patch("sample_world_presentation.read_status", side_effect=frames), \
                    patch("sample_world_presentation.time.monotonic", side_effect=range(4)), \
                    patch("sample_world_presentation.time.sleep"):
                return sample(Mock(poll=Mock(return_value=None)), Path("."), 15, 24,
                              states={"InGame"}, end_tick=26, virtual_host=True)

        result = measure()
        self.assertTrue(result["virtual_host"])
        self.assertEqual((result["fps"], result["gpu_output_fps"]), (0, 1))
        for change in (dict(virtual_host=None), dict(virtual_host="0"),
                       dict(windowed_surface_presents=1), dict(windowed_occlusion_frames=10)):
            with self.subTest(change=change), self.assertRaisesRegex(RuntimeError, "virtual_host|offscreen"):
                measure(**change)


class BenchmarkSuiteTest(unittest.TestCase):
    def test_suite_keeps_presentation_checks_separate_from_paired_workloads(self):
        from benchmark_world import CROWDS, SCENES, scene_args
        options = Mock(binary=Path("/build"), baseline=Path("/old"), offscreen_comparison=True,
                       repeats=2, check_scene_clock=False, cold_start=False, gpu_timings=False, headroom=False)
        self.assertEqual(len(set(SCENES)), 11)
        for name in SCENES:
            with self.subTest(name=name):
                args = scene_args(name, options)
                self.assertFalse(args.gpu_timings)
                self.assertTrue(args.no_vsync)
                self.assertTrue(args.require_worker and args.direct)
                self.assertEqual(args.hud_backend, "gpui")
                if name in CROWDS:
                    self.assertTrue(args.crowd_4k and args.verify_digest and args.offscreen_comparison)
                    self.assertEqual((args.warmup + args.settle_ticks, args.end_tick), (30, 180))
                    self.assertEqual(args.baseline, options.baseline)
                else:
                    self.assertEqual(args.check_presentation, "full")
                    self.assertEqual(args.drive, name == "camera")
                    self.assertEqual(args.pan_latency, name == "pan")
                    self.assertIsNone(args.baseline)
        options.pan_latency = True
        pan = scene_args("chain", options)
        self.assertTrue(pan.pan_latency and pan.offscreen_comparison)
        self.assertEqual((pan.warmup + pan.settle_ticks, pan.end_tick), (30, 210))
        options.pan_latency = False
        options.headroom = True
        self.assertTrue(scene_args("battle", options).headroom)
        options.gpu_timings = True
        self.assertTrue(scene_args("march", options).gpu_timings)
        options.check_scene_clock = True
        camera = scene_args("camera", options)
        self.assertTrue(camera.drive and camera.gpu_timings)
        self.assertEqual(camera.check_presentation, "scene")
        # An explicit clock check must also reach the occluded crowd host.
        self.assertEqual(scene_args("chain", options).check_presentation, "scene")
        options.offscreen_comparison = False
        self.assertEqual(scene_args("chain", options).check_presentation, "scene")
        options.check_scene_clock = False
        self.assertFalse(scene_args("chain", options).check_presentation)
        options.check_budgets = True
        options.offscreen_comparison = True
        self.assertFalse(scene_args("chain", options).check_presentation)
        options.offscreen_comparison = False
        self.assertEqual(scene_args("chain", options).check_presentation, "scene")
        options.baseline = None
        self.assertEqual(scene_args("chain", options).check_presentation, "scene")

    def test_reused_hosts_share_camera_settings_regardless_of_scene_order(self):
        from benchmark_world import scene_args
        from sample_world_presentation import measure_suite

        options = Mock(binary=Path("new"), baseline=Path("old"), offscreen_comparison=True,
                       repeats=2, check_scene_clock=False, cold_start=False, gpu_timings=False, headroom=False)
        for names in (("march", "pan"), ("pan", "chain"), ("march", "camera"), ("chain",)):
            profiles = {}
            def match(args, process, directory, timing_log, log, sequence):
                profiles[process.pid] = (directory / "user" / "Options.ini").read_text()
                return {}
            cases = [(name, scene_args(name, options)) for name in names]
            with self.subTest(names=names), patch("sample_world_presentation.subprocess.Popen") as popen, \
                    patch("sample_world_presentation.shutil.copy2", side_effect=lambda src, dst: dst.touch()), \
                    patch("sample_world_presentation.measure_match", side_effect=match), \
                    patch("sample_world_presentation.paired_report"), patch("builtins.print"):
                popen.return_value.__enter__.side_effect = [Mock(pid=10), Mock(pid=20)]
                list(measure_suite(cases))
                self.assertEqual(profiles[10], profiles[20])
                self.assertEqual("ModernShake = 0" in profiles[10], "pan" in names)

    def test_one_launch_per_build_even_with_camera_first_and_repeats(self):
        from benchmark_world import scene_args
        from sample_world_presentation import measure_suite

        options = Mock(binary=Path("new"), baseline=Path("old"), offscreen_comparison=False,
                       repeats=2, check_scene_clock=False, cold_start=False, gpu_timings=False, headroom=False)
        cases = [(name, scene_args(name, options)) for name in ("camera", "march", "chain")]
        commands = []
        def match(args, process, directory, timing_log, log, sequence):
            commands.append((directory / "control.txt").read_text().splitlines())
            return {"render_size": "3840x2160", "ticks": [30, 180], "fps": 60,
                    "camera_targets": ["1,2,3"] * 2,
                    "crowd_digests": {str(t): args.workload for t in range(30, 181, 30)}}

        with patch("sample_world_presentation.subprocess.Popen") as popen, \
                patch("sample_world_presentation.shutil.copy2", side_effect=lambda src, dst: dst.touch()), \
                patch("sample_world_presentation.measure_match", side_effect=match), patch("builtins.print"):
            popen.return_value.__enter__.side_effect = [Mock(pid=10), Mock(pid=20)]
            results = list(measure_suite(cases))
        self.assertEqual(popen.call_count, 2)
        self.assertTrue(all(c.kwargs["env"]["GENERALS_CROWD_4K"] == "1" for c in popen.call_args_list))
        self.assertEqual(commands[0], [])
        self.assertEqual(commands[4], [])
        self.assertEqual(commands[5], ["probe_next|1|Heartland Shield|march|24"])
        self.assertEqual(commands[-1][-1], "probe_next|4|Heartland Shield|chain|24")
        runs = results[-1][2]["runs"]
        self.assertEqual([(r["process_id"], r["match_index"]) for group in runs.values() for r in group],
                         [(10, 2), (10, 3), (20, 3), (20, 4)])

    def test_wait_for_new_match_rejects_stale_and_incomplete_status(self):
        from sample_world_presentation import wait_for_match

        process = Mock()
        process.poll.return_value = None
        statuses = [{"state": "InGame", "probe_sequence": "0"}, {"state": "InGame"},
                    {"state": "Loading", "probe_sequence": "1"}, {"state": "InGame", "probe_sequence": "1"}]
        with patch("sample_world_presentation.read_status", side_effect=statuses) as read, \
                patch("sample_world_presentation.time.sleep"):
            wait_for_match(process, Path("."), 1, "Lone Eagle")
        self.assertEqual(read.call_count, len(statuses))
        with patch("sample_world_presentation.read_status", return_value={"probe_error": "bad fixture"}):
            with self.assertRaisesRegex(RuntimeError, "bad fixture"):
                wait_for_match(process, Path("."), 1, "Lone Eagle")

    def test_terminal_loading_error_before_first_frame_reaches_the_benchmark(self):
        from sample_world_presentation import wait_for_match

        process = Mock()
        process.poll.return_value = None
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            (path / "status.txt").write_text("probe_error=different map owner\n")
            with self.assertRaisesRegex(RuntimeError, "different map owner"):
                wait_for_match(process, path, 0, "Heartland Shield")

    def test_direct_repeats_share_process_unless_cold_requested(self):
        from sample_world_presentation import measure, parse_args

        for cold in (False, True):
            args = parse_args(["--workload", "march", "--repeats", "2"] + (["--cold-start"] if cold else []))
            with patch("sample_world_presentation.subprocess.Popen") as popen, \
                    patch("sample_world_presentation.measure_match", side_effect=lambda *_: {"fps": 60}), \
                    patch("builtins.print"):
                result = measure(args)
            self.assertEqual(popen.call_count, 2 if cold else 1)
            self.assertEqual([r["match_index"] for r in result["runs"]], [0, 0 if cold else 1])

    def test_reference_requires_all_checkpoints_in_every_repeat(self):
        from benchmark_world import check_reference
        old = {"ticks": [30, 60], "crowd_digests": {"30": "spawn", "60": "impact"},
               "camera_targets": ["center"] * 2, "render_size": "3840x2160"}
        self.assertEqual(check_reference("chain", {"runs": [old, old]}, old), [30, 60])
        partial = dict(old, crowd_digests={"30": "spawn"})
        with self.assertRaisesRegex(RuntimeError, "missing reference checkpoints"):
            check_reference("chain", {"runs": [old, partial]}, old)
        partial["crowd_digests"]["60"] = "drift"
        with self.assertRaisesRegex(RuntimeError, "diverged"):
            check_reference("chain", {"runs": [old, partial]}, old)

    def test_rates_gate_independently_and_use_the_measured_output(self):
        from benchmark_world import losses
        def rates(logic, visible, gpu):
            return {metric: {"median": rate} for metric, rate in
                    zip(("logic_hz", "fps", "gpu_output_fps"), (logic, visible, gpu))}
        summary = {"baseline": rates(20, 100, 100), "candidate": rates(19, 90, 105)}
        self.assertEqual(list(losses(summary, True, 5)), [])
        self.assertEqual(list(losses(summary, False, 5)), ["fps fell by 10.0%"])
        summary["candidate"] = rates(18, 0, 90)
        self.assertEqual(len(list(losses(summary, True, 5))), 2)
        with self.assertRaises(ValueError):
            list(losses(summary, False, 5))


class WorkloadsTest(unittest.TestCase):
    def test_checkpoint_orders_do_not_change_the_standard_camera_route(self):
        from sample_world_presentation import follow_unit
        with patch("sample_world_presentation.send") as send, patch("sample_world_presentation.wait_for"):
            follow_unit(None, None, target=(575, 1650))
            send.assert_called_with(None, "move_selected|x=575|y=0|z=1650")
            follow_unit(None, None)
            send.assert_called_with(None, "move_selected|x=1000|y=0|z=1000")

    def test_next_drag_waits_for_a_complete_draw_record_for_the_previous_pointer(self):
        from io import BytesIO
        from sample_world_presentation import PAN_STEPS, pan_ready
        reader = BytesIO(f"pan_draw x=99 epoch=3\npan_draw x={PAN_STEPS[0]} ".encode())
        self.assertTrue(pan_ready(reader, 0))
        self.assertFalse(pan_ready(reader, 1))
        position = reader.tell()
        reader.seek(0, 2)
        reader.write(b"epoch=3 output=Surface queue_us=1 total_us=2\n")
        reader.seek(position)
        self.assertTrue(pan_ready(reader, 1))
        self.assertFalse(pan_ready(reader, 2))

    def test_pan_latency_counts_each_matching_draw_by_output_and_subtracts_queue(self):
        from presentation_trace import PAN_STEPS, pan_latency_report
        lines = [f"trace pan_draw x={x} epoch=7 output=Surface queue_us=250 total_us=2250"
                 for x in PAN_STEPS]
        lines[-1] = f"pan_draw x={PAN_STEPS[-1]} epoch=7 output=OcclusionFallback queue_us=1250 total_us=4000"
        lines[-2] = lines[-2].replace("output=Surface", "output=Offscreen")
        report = pan_latency_report(["unrelated", *lines])
        self.assertEqual(report["Surface"]["accept_to_draw_ms"]["count"], 38)
        self.assertEqual(report["Surface"]["delivery_to_draw_ms"]["median"], 2)
        self.assertEqual(report["Surface"]["queue_ms"]["max"], 0.25)
        self.assertEqual(report["OcclusionFallback"]["accept_to_draw_ms"]["median"], 4)
        for output in ("Surface", "OcclusionFallback", "Offscreen"):
            first = report["first_response"][output]
            self.assertEqual(first["accept_to_draw_ms"], report[output]["accept_to_draw_ms"])
            self.assertEqual(first["preview_count"], 0)
            self.assertIsNone(first["preview_error"])
        for invalid in ([], lines[:-1], lines[::-1], lines + [lines[0]],
                        [lines[0].replace("epoch=7", "epoch=8"), *lines[1:]],
                        [lines[0].replace("total_us=2250", "total_us=249"), *lines[1:]]):
            with self.assertRaises(RuntimeError):
                pan_latency_report(invalid)

    def test_pan_draws_allow_commanded_turns_but_reject_an_intermediate_rollback(self):
        from presentation_trace import check_pan_draws

        def scene(draw, x):
            return f"[TRACE presentation_clock] scene draw={draw} epoch=7 eye={x},{draw},2"

        first = [scene(1, 0), "pan_draw x=780 epoch=7"]
        second = [scene(5, 4), "pan_draw x=921 epoch=7"]
        third = [scene(6, 1), "pan_draw x=782 epoch=7"]
        held = [scene(2, 2), scene(3, 2)]
        self.assertEqual(check_pan_draws(first + held + [scene(4, 3)] + second + third),
                         {"intervals": 2, "adjacent_frames": 5})
        with self.assertRaisesRegex(RuntimeError, "reversed.*draw 4"):
            check_pan_draws(first + held + [scene(4, 1)] + second)
        with self.assertRaisesRegex(RuntimeError, "Missing consecutive"):
            check_pan_draws(first + held + second)
        with self.assertRaisesRegex(RuntimeError, "matching scene"):
            check_pan_draws(first + [scene(4, 3), "pan_draw x=921 epoch=8"])

    def test_pan_focus_loss_only_interrupts_an_active_drag(self):
        from presentation_trace import PAN_STEPS, pan_latency_report
        lines = [f"pan_draw x={x} epoch=7 output=Surface queue_us=250 total_us=2250"
                 for x in PAN_STEPS]
        lost = "WM_KILLFOCUS: resetting keyboard state, releasing mouse focus"
        down = "gpui_pointer|right_down|860|420"
        self.assertEqual(pan_latency_report([lost, down, *lines, lost]), pan_latency_report(lines))
        with self.assertRaisesRegex(RuntimeError, "lost focus during drag after 2 confirmed draws"):
            pan_latency_report([down, *lines[:2], lost])

    def test_pan_preview_uses_first_output_without_changing_delivery_statistics(self):
        from presentation_trace import PAN_STEPS, pan_latency_report
        lines = [f"pan_draw x={x} epoch=7 output=Surface queue_us=250 total_us=2250"
                 for x in PAN_STEPS]
        delivery = pan_latency_report(lines)["Surface"]
        lines[0] += " preview_us=125 preview_output=OcclusionFallback preview_error=0.00012 preview_target_error=0"
        lines[1] += " preview_us=250 preview_output=Surface preview_error=0 preview_target_error=0"
        lines[2] += " preview_us=0 preview_output=Surface preview_error=2e-5 preview_target_error=0.00004"
        report = pan_latency_report(lines)
        self.assertEqual(report["Surface"], delivery)
        self.assertNotIn("OcclusionFallback", report)
        first = report["first_response"]
        surface = first["Surface"]
        self.assertEqual(surface["accept_to_draw_ms"]["count"], len(PAN_STEPS) - 1)
        self.assertEqual(surface["accept_to_draw_ms"]["min"], 0)
        self.assertEqual(surface["accept_to_draw_ms"]["median"], 2.25)
        self.assertEqual(surface["preview_count"], 2)
        self.assertEqual(surface["preview_error"]["median"], 0.00001)
        self.assertEqual(surface["preview_target_error"]["max"], 0.00004)
        fallback = first["OcclusionFallback"]
        self.assertEqual(fallback["accept_to_draw_ms"]["count"], 1)
        self.assertEqual(fallback["accept_to_draw_ms"]["median"], 0.125)
        self.assertEqual(fallback["preview_count"], 1)
        self.assertEqual(fallback["preview_error"]["max"], 0.00012)

    def test_pan_latency_rejects_incomplete_or_invalid_preview_measurements(self):
        from presentation_trace import PAN_STEPS, pan_latency_report
        lines = [f"pan_draw x={x} epoch=7 output=Surface queue_us=250 total_us=2250"
                 for x in PAN_STEPS]
        fields = " preview_us=125 preview_output=Surface preview_error=0.00012 preview_target_error=0"
        invalid = [fields.replace(field, "") for field in fields.split()]
        invalid += [fields.replace("125", value) for value in ("-1", "251", "1.5")]
        invalid += [fields.replace("0.00012", value) for value in ("-0.1", "inf", "nan", "bad")]
        invalid += [fields.replace("target_error=0", f"target_error={v}") for v in ("-1", "nan", "inf")]
        invalid += [fields.replace("Surface", "Unknown"), fields + " preview_us=1"]
        for suffix in invalid:
            with self.subTest(suffix=suffix), self.assertRaisesRegex(RuntimeError, "Invalid pan timing"):
                pan_latency_report([lines[0] + suffix, *lines[1:]])

    def test_camera_command_observations_measure_each_ack_separately(self):
        from sample_world_presentation import follow_unit
        with patch("sample_world_presentation.send"), \
             patch("sample_world_presentation.wait_for") as wait, \
             patch("sample_world_presentation.time.monotonic_ns",
                   side_effect=[0, 4_000_000, 9_000_000, 11_500_000, 15_000_000, 23_000_000]):
            self.assertEqual(follow_unit(None, None, measure_ack=True),
                             {"select_local_unit": 4, "camera_track": 2.5, "move_selected": 8})
            self.assertEqual([call.kwargs["poll_interval"] for call in wait.call_args_list], [0.003] * 3)

    def test_only_follow_camera_reports_host_order_acknowledgements(self):
        from sample_world_presentation import measure_match, parse_args
        timings = {"move_selected": 12.4}
        with patch("sample_world_presentation.wait_for_match"), \
             patch("sample_world_presentation.sample", side_effect=lambda *a, **k: {"displayed_camera_motion": {}}), \
             patch("sample_world_presentation.check_drag_motion", return_value=None), \
             patch("sample_world_presentation.follow_unit", return_value=timings) as follow:
            for mode in ["--pan", "--drive"]:
                args = parse_args(["--direct", "--lone-eagle", mode])
                result = measure_match(args, None, Path("."), None, None, 0)
                if mode == "--pan":
                    self.assertNotIn("host_command_ack_ms", result)
                else:
                    self.assertEqual(result["host_command_ack_ms"], timings)
            follow.assert_called_once_with(None, Path("."), measure_ack=True)

    def test_only_checked_pan_isolates_explosion_shake(self):
        from sample_world_presentation import parse_args, scene_profile
        base = ["--workload", "chain", "--end-tick", "210"]
        for flags in ([], ["--pan-latency"], ["--check-scene-clock"]):
            self.assertNotIn("ModernShake", scene_profile(parse_args(base + flags)))
        checked = parse_args(base + ["--pan-latency", "--check-scene-clock"])
        self.assertIn("ModernShake = 0\n", scene_profile(checked))

    def test_profile_controls_scale_without_forcing_a_4k_fixture(self):
        from sample_world_presentation import parse_args, scene_profile
        light = parse_args(["--workload", "march", "--quality", "light", "--world-scale", "75"])
        self.assertFalse(light.crowd_4k)
        self.assertEqual(light.particles, 1)
        self.assertIn("SceneQuality = 0", scene_profile(light))
        self.assertIn("SceneScale = 75", scene_profile(light))
        self.assertIn("SceneGrass = -1", scene_profile(light))
        high = parse_args(["--workload", "march", "--quality", "high", "--no-blades"])
        self.assertTrue(high.crowd_4k)
        self.assertIn("SceneGrass = 0", scene_profile(high))
        self.assertIn("SceneQuality = 2", scene_profile(high))
        self.assertEqual(high.particles, 2)


    def test_admission_checks_every_order_and_accepts_only_stationary_idle_units(self):
        from sample_world_presentation import WORKLOADS, wait_for_crowd
        for name, (foot, vehicles, orders, _) in WORKLOADS.items():
            size = foot + vehicles
            with self.subTest(name=name), patch("sample_world_presentation.wait_for") as wait:
                wait.return_value = f"crowd_ready:{size}:{orders}"
                with self.assertRaises(RuntimeError):
                    wait_for_crowd(None, None, 24, size, name)
                wait.return_value = f"crowd_ready:{size}:{orders}:{name}"
                self.assertEqual(wait_for_crowd(None, None, 24, size, name)[0], wait.return_value)
                wait.return_value = f"crowd_ready:{size}:{orders + 1}:{name}"
                with self.assertRaises(RuntimeError):
                    wait_for_crowd(None, None, 24, size, name)

    def test_all_stress_workloads_use_direct_fixed_4k(self):
        from sample_world_presentation import WORKLOADS, main
        with patch("sample_world_presentation.run_once", return_value={}) as run, patch("builtins.print"):
            for name in WORKLOADS:
                with self.subTest(name=name), patch("sys.argv", ["sample", "--workload", name]):
                    main()
                    args = run.call_args.args[0]
                    self.assertTrue(args.direct and args.crowd and args.crowd_4k)
                    self.assertEqual(args.extreme_crowd, name != "forest")
                    self.assertEqual(args.nuclear_crowd, name == "forest")


class PresentationClockTest(unittest.TestCase):
    def test_projected_follow_catches_backsteps_with_monotone_eye_and_clock(self):
        from presentation_trace import check_presentation
        from sample_world_presentation import parse_args

        def trace(points, start=40):
            return [
                f"[TRACE presentation_clock] scene draw={i} epoch=1 tick={start + i // 2} "
                f"worker={str(bool(i % 2)).lower()} scheduled=0 blend={(i % 2) / 2} "
                f"eye={i},0,0 tracked_id=7 tracked_ndc={x / 1920},{y / 1080}"
                for i, (x, y) in enumerate(points)
            ]

        def check(rows, size="3840x2160"):
            return check_presentation(rows, 40, check_motion=True, render_size=size)["follow_projection"]

        # Slow terrain changes and subpixel jitter are allowed on both axes.
        terrain = trace([(0.4 * (-1)**i, abs(i - 8) * 2) for i in range(18)])
        report = check(terrain)
        self.assertEqual(report["adjacent_frames"], 17)
        self.assertEqual(report["x_step_px"]["max"], 0.8)
        self.assertEqual(report["y_step_px"]["median"], 2)
        self.assertEqual(report["y_reversals"], 1)
        for axis in (0, 1):
            with self.subTest(axis=axis):
                rows = trace([(x, 0) if axis == 0 else (0, x) for x in [0, 1.5, 3, 3, 1.5, 3]])
                with self.assertRaisesRegex(RuntimeError, "Follow projection reversed"):
                    check(rows)
                # The same NDC displacement at half resolution is subpixel.
                check(rows, "1920x1080")
                check_presentation(rows, 40)
                outside = [r.replace("tick=4", "tick=34") for r in rows]
                self.assertEqual(check(terrain + outside), report)

        # Start a new motion segment at an epoch, identity or draw gap.
        step = trace([(0, 0), (3, 0), (0, 0), (3, 0)])
        for old, new in [("epoch=1", "epoch=2"), ("tracked_id=7", "tracked_id=8"),
                         ("draw=", "draw=1")]:
            split = step[:2] + [r.replace(old, new) for r in step[2:]]
            self.assertEqual(check(split)["adjacent_frames"], 2)
        gap = step.copy()
        gap[2] = gap[2].split("tracked_id=")[0] + "tracked_id=none tracked_ndc=none"
        self.assertEqual(check(gap)["adjacent_frames"], 1)
        # Ten good pairs cannot vouch for a long run with no later mesh.
        sparse = trace([(0, 0)] * 60)
        for i in range(11, len(sparse)):
            sparse[i] = sparse[i].split("tracked_id=")[0] + "tracked_id=none tracked_ndc=none"
        with self.assertRaisesRegex(RuntimeError, "Missing consecutive follow projections"):
            check(sparse)
        args = parse_args(["--lone-eagle", "--drive", "--check-scene-clock"])
        self.assertEqual(args.warmup, 40)

    def test_checked_follow_requires_valid_projection_evidence(self):
        from presentation_trace import check_presentation
        for fields in ("", "tracked_id=none tracked_ndc=none", "tracked_id=7",
                       "tracked_id=none tracked_ndc=0,0", "tracked_id=7 tracked_ndc=nan,0",
                       "tracked_id=a tracked_ndc=0,0", "tracked_id=7 tracked_ndc=0,0,0"):
            rows = [f"[TRACE presentation_clock] scene draw={i} epoch=3 tick={40+i} "
                    f"worker=true scheduled=0 blend=1 eye={i},0,0 {fields}" for i in range(16)]
            with self.subTest(fields=fields), self.assertRaisesRegex(RuntimeError, "follow projection"):
                check_presentation(rows, 40, check_motion=True, render_size="1920x1080")

    def test_follow_checks_subtick_travel_even_when_every_pose_advances(self):
        from presentation_trace import check_presentation

        def trace(positions, start=40):
            return [
                f"[TRACE presentation_clock] scene draw={i} epoch=3 tick={start + i // 2} "
                f"worker=true scheduled=0 blend={(i % 2) / 2} eye={x},0,0 tracked_id=7 tracked_ndc=0,0"
                for i, x in enumerate(positions)
            ]

        rows = trace(range(60))
        result = check_presentation(rows, 40, check_motion=True, render_size="1920x1080")
        self.assertEqual(result["follow_motion"]["adjacent_frames"], 59)
        self.assertEqual(result["follow_motion"]["repeated_positions"], 0)
        for path in ([x // 2 for x in range(60)], [0] * 60,
                     [*range(40), *([39] * 6), *range(40, 60)]):
            with self.assertRaisesRegex(RuntimeError, "stalled"):
                check_presentation(trace(path), 40, check_motion=True)
        with self.assertRaisesRegex(RuntimeError, "reversed"):
            check_presentation(trace([*range(20), 16, *range(21, 40)]), 40, check_motion=True)
        # A worker can repeat an endpoint before an older camera resurfaces.
        # The repeated draw must not erase the previous direction of travel.
        with self.assertRaisesRegex(RuntimeError, "reversed"):
            check_presentation(trace([0, 1, 2, 2, 1]), 40, check_motion=True)
        # The first pair of positions in a different world is independent.
        reset = trace([0, 1, 2]) + [
            row.replace("epoch=3", "epoch=4") for row in trace([2, 1, 0])
        ]
        self.assertEqual(check_presentation(reset, 40, check_motion=True, render_size="1920x1080")["camera_reversals"], 0)
        # A fixed view or a dozer that has already reached its destination is valid.
        check_presentation(trace([0] * 60), 40)
        check_presentation(trace([0] * 60, 600), 600, check_motion=True)

    def test_flip_order_is_independent_of_worker_dispatch_and_occlusion(self):
        from presentation_trace import check_presentation
        def scene(i, surface="true"):
            return (f"[TRACE presentation_clock] scene draw={i} epoch=1 tick={i} worker=false "
                    f"frame={i} surface={surface} scheduled=1 blend=1")
        def flip(i):
            return f"[TRACE presentation_clock] flip frame={i}"
        # Synchronous present logs before scene, asynchronous present after it.
        rows = [flip(40), scene(40), scene(41), flip(41), scene(42, "false"), scene(43)]
        result = check_presentation(rows, 40)
        self.assertEqual(result["surface_flips"], 2)
        self.assertEqual(result["pending_surface_frame"], 43)
        self.assertEqual(check_presentation(rows + [flip(43)], 40)["surface_flips"], 3)
        for bad in ([flip(41), flip(40)], [flip(40), flip(40)], [flip(40), flip(43)],
                    [flip(40), flip(41), flip(42)], []):
            with self.assertRaisesRegex(RuntimeError, "Surface"):
                check_presentation([scene(40), scene(41), scene(42, "false"), scene(43), *bad], 40)

    def test_rollback_below_warmup_cannot_disappear_from_the_trace(self):
        from presentation_trace import check_presentation
        rows = [f"[TRACE presentation_clock] scene draw={i} epoch=1 tick={tick} "
                "worker=false scheduled=1 blend=1" for i, tick in enumerate([39, 40, 39, 41])]
        with self.assertRaisesRegex(RuntimeError, "backward"):
            check_presentation(rows, 40)

    def test_deadline_wrap_is_allowed_but_reversing_the_same_pose_fails(self):
        from presentation_trace import check_presentation
        rows = [
            f"[TRACE presentation_clock] scene draw={i} epoch=3 tick=8 worker=true scheduled={s} blend={b}"
            for i, (s, b) in enumerate([(0.75, 0.5), (0.0, 0.75), (0.25, 1.0)])
        ]
        report = check_presentation(rows, 8)
        self.assertEqual((report["repeated_ticks"], report["deadline_rewinds"]), (2, 1))
        with self.assertRaisesRegex(RuntimeError, "backward"):
            check_presentation(rows + [rows[0]], 8)
        check_presentation(rows + [rows[0].replace("epoch=3", "epoch=4")], 8)

    def test_monotone_clock_can_hide_a_reversing_camera(self):
        from presentation_trace import check_presentation
        rows = [
            f"[TRACE presentation_clock] scene draw={i} epoch=3 tick=8 worker=true "
            f"scheduled=0 blend={phase} eye={x},0,0"
            for i, (phase, x) in enumerate([(0., 0.), (0.25, 1.), (0.5, 0.8), (0.5, 0.8)])
        ]
        report = check_presentation(rows, 8)
        self.assertEqual(report["camera_reversals"], 1)
        self.assertEqual(report["frozen_poses"], 1)
        rows[2] = rows[2].replace("epoch=3", "epoch=4")
        self.assertEqual(check_presentation(rows, 8)["camera_reversals"], 0)

    def test_mesh_backstep_with_monotone_draw_clock_and_a_held_pose(self):
        from presentation_trace import check_presentation

        def sample(positions):
            rows = [f"[TRACE presentation_clock] scene draw={i} epoch=3 tick={i // 2} "
                    f"worker=true scheduled=0 blend={i % 2 / 2} mesh_view=fixed "
                    f"mesh_ndc=7,{x / 100},{y / 50};8,{i / 100},0;"
                    for i, (x, y) in enumerate(positions)]
            return check_presentation(rows, 0, render_size="200x100")["mesh_motion"]

        result = sample([(0, 0), (2, 2), (2, 2), (1, 1), (3, 3)])
        self.assertEqual(result["fixed_view_pairs"], 8)
        self.assertEqual(result["backsteps"], 1)
        self.assertEqual(result["same_tick_backsteps"], 0)
        self.assertEqual(result["worst"]["actor"], 7)
        self.assertEqual(result["worst"]["positions_px"][1], [102, 48])
        self.assertEqual(result["worst"]["draws"], [0, 1, 3, 4])
        self.assertAlmostEqual(result["worst"]["distance_px"], 2 ** 0.5)
        for path in [[(0, 0), (1, 0), (0, 0), (-1, 0)],
                     [(0, 0), (1, 0), (1, 1), (0, 1)],
                     [(0, 0), (1, 0), (0.9, 0), (2, 0)],
                     [(0, 0)] + [(2, 0)] * 5 + [(1, 0), (3, 0)]]:
            self.assertEqual(sample(path)["backsteps"], 0)

    def test_mesh_view_gaps_and_invalid_samples(self):
        from presentation_trace import check_presentation
        rows = [f"[TRACE presentation_clock] scene draw={i} epoch=3 tick={i} "
                f"worker=true scheduled=0 blend=1 mesh_view=fixed mesh_ndc=7,{x},0;"
                for i, x in enumerate([0, 0.2, 0.1, 0.3])]

        def observe(lines):
            return check_presentation(lines, 0, render_size="200x100")["mesh_motion"]

        self.assertEqual(observe(rows)["backsteps"], 1)
        grouped = observe([r.replace(f"tick={i}", "tick=2") + r.split("mesh_ndc=")[1].replace("7,", "8,")
                           for i, r in enumerate(rows)])
        self.assertEqual(grouped["same_tick_backsteps"], 2)
        self.assertEqual(grouped["max_recoveries_per_draw"], 2)
        for before, after in [("fixed", "zoom"), ("epoch=3", "epoch=4"), ("draw=1", "draw=8"),
                              ("7,0.2,0;", ""), ("7,", "8,"), ("mesh_ndc=", "old=")]:
            changed = [rows[0], rows[1].replace(before, after), *rows[2:]]
            self.assertEqual(observe(changed)["moving_windows"], 0)
        self.assertIsNone(observe([r.split("mesh_view=")[0] for r in rows]))
        for bad in ("7,nan,0;", "7,inf,1;", "7,0,0;7,0,0;", "7,0;", "7,0,-2;"):
            with self.assertRaisesRegex(RuntimeError, "Invalid mesh projection"):
                observe([rows[0].replace("7,0,0;", bad), *rows[1:]])

    def test_visible_owner_and_terrain_holes_in_stationary_views(self):
        from presentation_trace import check_presentation

        def scene(i, owners="7,12", terrain=42, eligible="7,12", epoch=1):
            return (f"[TRACE presentation_clock] scene draw={i} epoch={epoch} tick={i} "
                    f"worker=false scheduled=0 blend=0 eye=1,2,3 owners={owners} "
                    f"eligible={eligible} terrain={terrain}")

        for missing in [scene(2, owners="12"), scene(2, terrain=0)]:
            with self.assertRaisesRegex(RuntimeError, "disappeared"):
                check_presentation([scene(1), missing, scene(3)], 1)
        # A legitimate visibility change, camera move or reset breaks continuity.
        for changed in [scene(2, owners="12", eligible="12"),
                        scene(2, owners="12").replace("eye=1", "eye=9"),
                        scene(2, terrain=0, epoch=2), scene(2, terrain=0).replace("draw=2", "draw=7")]:
            check_presentation([scene(1), changed, scene(3)], 1)

    def test_follow_detects_group_button_or_radar_column_flashing(self):
        from presentation_trace import check_presentation
        rows = ["scene draw=0 epoch=3 tick=9 worker=false scheduled=0 blend=0",
                "scene draw=1 epoch=3 tick=9 worker=true scheduled=0.5 blend=0.5",
                "dock tick=9 keys=4", "groups tick=9 actions=1", "hud tick=9 shortcuts=1"]
        def verify(extra):
            check_presentation(["[TRACE presentation_clock] " + row for row in rows + extra], 9, True)
        verify([])
        with self.assertRaisesRegex(RuntimeError, "No follow HUD draws"):
            check_presentation(["[TRACE presentation_clock] " + row for row in rows[:2]], 9, True)
        with self.assertRaisesRegex(RuntimeError, "Unstable"):
            check_presentation(["[TRACE presentation_clock] " + row.replace("keys=4", "keys=0")
                                for row in rows], 9, True)
        for row in ["dock tick=9 keys=3", "groups tick=9 actions=0", "hud tick=9 shortcuts=0"]:
            with self.assertRaisesRegex(RuntimeError, "Unstable"):
                verify([row])


class GpuTimingTest(unittest.TestCase):
    def test_gpu_callbacks_follow_renderer_frame_ids_across_match_reuse(self):
        from sample_world_presentation import gpu_pass_window, render_frame_number
        frames = [render_frame_number({"render_frame_stats": f"submit_frame=7 frame={n}"})
                  for n in (340, 390)]
        result = gpu_pass_window([
            "GPU_TIMINGS frame=255 scene_ms=42 dropped_passes=2 span_ms=42",
            "GPU_TIMINGS frame=340 scene_ms=35 span_ms=35",
            "GPU_TIMINGS frame=374 scene_ms=6 span_ms=8",
            "GPU_TIMINGS frame=357 scene_ms=4 span_ms=6",
            "GPU_TIMINGS frame=391 scene_ms=29 span_ms=29",
        ], frames)
        self.assertEqual(result["gpu_pass_intervals"]["scene"]["median_ms"], 5)
        self.assertEqual(result["gpu_timestamp_window"], {
            "excluded_before": 2, "excluded_after": 1, "last_report_frame": 374,
            "frames_since_report": 16,
        })

    def test_virtual_gpu_window_requires_reports_but_allows_pending_tail(self):
        from sample_world_presentation import gpu_pass_window

        def measure(*ids, start=30):
            lines = [f"GPU_TIMINGS frame={frame} scene_ms=2 span_ms=2" for frame in ids]
            return gpu_pass_window(lines, [start, 70], require_samples=True)

        window = measure(51, 17, 34, 85)
        self.assertEqual(window["gpu_pass_intervals"]["span"]["samples"], 2)
        self.assertEqual(window["gpu_timestamp_window"]["last_report_frame"], 51)
        self.assertEqual(window["gpu_timestamp_window"]["frames_since_report"], 19)
        with self.assertRaisesRegex(RuntimeError, "Missing renderer"):
            measure(34, start=None)
        with self.assertRaisesRegex(RuntimeError, "No GPU timestamp"):
            measure(17, 85)
        for ids in [(51,), (34, 68), (34, 50)]:
            with self.assertRaisesRegex(RuntimeError, "Discontinuous"):
                measure(*ids)

    def test_late_previous_match_cannot_supply_gpu_budget(self):
        from sample_world_presentation import gpu_pass_window
        lines = ["GPU_TIMINGS frame=255 scene_ms=7 span_ms=8"]
        for frames in ([300, 387], [None, 387]):
            result = gpu_pass_window(lines, frames)
            self.assertEqual(result["gpu_pass_intervals"], {})
            self.assertIn("gpu_warning", result)
        self.assertEqual(gpu_pass_window(lines, [300, 387])["gpu_timestamp_window"]["frames_since_report"], 132)
        self.assertEqual(gpu_pass_window(lines, [238, 255])["gpu_pass_intervals"]["span"]["samples"], 1)
        with self.assertRaisesRegex(RuntimeError, "backwards"):
            gpu_pass_window(lines, [300, 1])
        with self.assertRaisesRegex(RuntimeError, "Duplicate GPU timestamp"):
            gpu_pass_window(lines * 2, [238, 255])

    def test_partial_timestamp_budget_fails_instead_of_omitting_the_resolve(self):
        with self.assertRaisesRegex(RuntimeError, "incomplete"):
            gpu_pass_summary(["GPU_TIMINGS frame=17 p0_scene_ms=2@0 dropped_passes=2 span_ms=2"])
        from sample_world_presentation import gpu_pass_window
        with self.assertRaisesRegex(RuntimeError, "incomplete"):
            gpu_pass_window(["GPU_TIMINGS frame=17 dropped_passes=1 span_ms=invalid"], [0, 17])

    def test_legacy_record_estimate_only_for_builds_without_explicit_recording(self):
        legacy = {"begin_frame_ms": "2", "render_frame_stats": "record_us=3200"}
        frame_timings(legacy, {})
        self.assertAlmostEqual(legacy["record_estimate_ms"], 1.2)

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

    def test_split_timing_is_opt_in_and_excluded_from_production_budgets(self):
        from benchmark_world import main
        from sample_world_presentation import parse_args
        self.assertFalse(parse_args(["--gpu-timings"]).gpu_phases)
        self.assertTrue(parse_args(["--gpu-phases"]).gpu_timings)
        with patch("sys.argv", ["benchmark", "--gpu-phases", "--fresh-30"]), patch("sys.stderr"):
            with self.assertRaises(SystemExit) as error:
                main()
            self.assertEqual(error.exception.code, 2)

    def test_missing_gpu_timestamps_do_not_create_fake_zeroes(self):
        summary = summarize_runs([{"fps": 60}])
        self.assertNotIn("gpu_pass_intervals", summary)
        self.assertEqual(len(build_budget_table(summary)), 1)


class CameraDragTest(unittest.TestCase):
    def test_worker_must_display_the_drag_between_simulation_ticks(self):
        from presentation_trace import camera_motion, check_drag_motion

        def measure(xs):
            return camera_motion([(frame, (x, 0., 1.)) for frame, x in enumerate(xs)])

        self.assertIsNone(check_drag_motion(measure(range(15)), True))
        self.assertIsNone(check_drag_motion(measure([0, 0, 1, 1, 2, 2, 3]), True))
        stalled = measure([0, 1] + [1] * 12 + [2, 3])
        with self.assertRaisesRegex(RuntimeError, "stalled"):
            check_drag_motion(stalled, True)
        self.assertIsNotNone(check_drag_motion(stalled, False))


class BattleWindowTest(unittest.TestCase):
    def test_final_surface_draw_sets_visible_fps_and_gap_window(self):
        from benchmark_world import realtime_failures

        for snapshots in (False, True):
            with self.subTest(first_draw_counters=snapshots):
                # The worker reaches 180 before its draw. That last 60 ms
                # gap lowers the visible rate from over 120 to 119 FPS.
                rows = []
                for worker, tick, count, ns, gaps in [
                    (30, 30, 100, 0, 0),
                    (180, 179, 694, 4_940_000_000, 0),
                    (180, 180, 695, 5_000_000_000, 1),
                ]:
                    row = dict(state="battle", logic_frame=worker, surface_epoch=7,
                               surface_tick=tick, surface_world_steps=tick, surface_step_ns=ns,
                               skipped_surface_steps=0, surface_rollbacks=0,
                               windowed_occlusion_frames=0, surface_gap_over_50ms=gaps,
                               render_size="3840x2160", present_ms=1, present_period_ms=1000/144)
                    if snapshots:
                        # Poll after one repeat at the start and two at the
                        # end. The last repeat adds a gap outside the window.
                        row.update(surface_first_presents=count, surface_first_gap_over_50ms=gaps,
                                   surface_first_occlusions=0)
                        count += 2 if tick == 180 else 1
                        if tick == 180:
                            row["surface_gap_over_50ms"] += 1
                    row.update(windowed_presented_frames=count, windowed_surface_presents=count)
                    rows.append(row)
                start, finish = (0.007, 5.067) if snapshots else (0., 5.)
                times = [0., start, start + 4.94, start + 4.94, finish]
                with patch("sample_world_presentation.read_status", side_effect=rows), \
                     patch("sample_world_presentation.time.monotonic", side_effect=times), \
                     patch("sample_world_presentation.time.sleep"):
                    run = sample(Mock(poll=Mock(return_value=None)), Path("."), 30, 30,
                                 states={"battle"}, end_tick=180, limit=144)
                self.assertAlmostEqual(run["fps"], 119.)
                self.assertEqual(run["surface_gaps"]["surface_gap_over_50ms"], 1)
                self.assertAlmostEqual(run["worker_window_fps"], 594 / 4.94)
                failures = list(realtime_failures(run, fps_120=True))
                self.assertTrue(any("120 visible FPS" in message for message in failures))
                self.assertTrue(any("50 ms surface gap" in message for message in failures))

    def test_surface_recovery_before_poll_cannot_hide_a_rollback(self):
        from sample_world_presentation import SurfaceWindow
        from benchmark_world import surface_failures
        window = SurfaceWindow(10, 12)
        for tick, rollbacks in [(10, 3), (12, 4)]:
            window.observe(dict(surface_epoch=7, surface_tick=tick, surface_world_steps=tick,
                                skipped_surface_steps=0, surface_step_ns=tick*33_000_000,
                                surface_rollbacks=rollbacks, windowed_occlusion_frames=0), tick)
        report = dict(ticks=[10, 12], render_size="3840x2160", occlusion_fps=0, **window.metrics())
        self.assertEqual(report["surface_rollbacks"], 1)
        self.assertRegex(next(surface_failures(report)), "rollback")
        summary = summarize_runs([report, dict(report, surface_rollbacks=0), {}])
        self.assertEqual(summary["surface_rollbacks"], {"runs": 2, "total": 1})
        self.assertIn("Backward surface ticks", format_summary(3, summary, [], {}))

    def test_late_polls_preserve_first_draw_tick_and_blend_reversals(self):
        from sample_world_presentation import SurfaceWindow
        from benchmark_world import surface_failures
        window = SurfaceWindow(10, 12)
        # Both polls follow the recovery. Only first-draw snapshots distinguish
        # a rewind after the start from a rewind after the end of the window.
        for tick, live_ticks, live_blends, first_blends in [(10, 2, 4, 3), (12, 3, 4, 4)]:
            window.observe(dict(surface_epoch=7, surface_tick=tick, surface_world_steps=tick,
                                skipped_surface_steps=0, surface_step_ns=tick*33_000_000,
                                surface_first_presents=tick*4, surface_first_occlusions=0,
                                surface_rollbacks=live_ticks, surface_blend_rollbacks=live_blends,
                                surface_first_rollbacks=2, surface_first_blend_rollbacks=first_blends), tick)
        report = dict(ticks=[10, 12], render_size="3840x2160", occlusion_fps=0, **window.metrics())
        self.assertEqual(report["surface_rollbacks"], 0)
        self.assertEqual(report["surface_blend_rollbacks"], 1)
        self.assertRegex(next(surface_failures(report)), "backward interpolation")
        summary = summarize_runs([report, {}])
        self.assertEqual(summary["surface_blend_rollbacks"], {"runs": 1, "total": 1})

    def test_surface_clock_uses_first_draw_per_tick_with_late_worker_poll(self):
        from sample_world_presentation import SurfaceWindow
        from benchmark_world import surface_failures
        window = SurfaceWindow(30, 32)
        for tick, seconds in [(29, 0), (30, 1), (30, 1.01), (31, 1.04), (32, 1.08), (33, 1.12)]:
            window.observe(dict(surface_tick=tick, surface_epoch=7, surface_world_steps=tick+20,
                                skipped_surface_steps=3, surface_step_ns=tick*40_000_000, surface_rollbacks=0,
                                windowed_occlusion_frames=0), seconds)
        report = dict(ticks=[30, 32], occlusion_fps=0, render_size="3840x2160", **window.metrics())
        self.assertAlmostEqual(report["fresh_surface_hz"], 25)
        self.assertEqual(report["surface_timestamp_hz"], 25)
        self.assertEqual(list(surface_failures(report)), [])
        self.assertTrue(list(surface_failures(dict(report, surface_ticks=[29, 31]))))
        self.assertTrue(list(surface_failures(dict(report, surface_occlusions=1))))
        self.assertTrue(list(surface_failures(dict(report, render_size="1920x1080"))))

    def test_memory_growth_ignores_warmup_and_isolated_spikes(self):
        from benchmark_world import memory_summary
        run = dict(samples=[dict(seconds=i*5, resident_mib=rss)
                            for i, rss in enumerate([1, 2, 3, 100, 101, 99, 108, 110, 900])])
        self.assertEqual(memory_summary(run), dict(start_mib=100, end_mib=110, peak_mib=900, growth_mib=10))
        with self.assertRaisesRegex(RuntimeError, "Too few"):
            memory_summary(dict(samples=run["samples"][:-1]))

    def test_soak_reuses_the_scene_with_full_checkpoint_coverage(self):
        from benchmark_world import scene_args
        options = Mock(binary=Path("/build"), baseline=None, repeats=1, cold_start=False,
                       gpu_timings=False, headroom=False, soak_minutes=20)
        args = scene_args("chain", options)
        self.assertEqual(args.end_tick, 36030)
        self.assertTrue(args.verify_digest and args.memory and args.crowd_4k)
        self.assertGreater(args.seconds, 1200)

    def test_surface_gate_rejects_missing_steps_even_at_high_rates(self):
        from benchmark_world import surface_failures
        sample = dict(ticks=[30, 180], render_size="3840x2160", fps=45, fresh_surface_hz=31,
                      surface_ticks=[30, 180], surface_rollbacks=0,
                      fresh_surface_steps=150, occlusion_fps=0, skipped_surface_steps=0)
        self.assertEqual(list(surface_failures(sample, expected_ticks=(30, 180))), [])
        self.assertTrue(list(surface_failures(sample, expected_ticks=(31, 181))))
        extra = list(surface_failures(dict(sample, fresh_surface_steps=151)))
        self.assertIn("151 distinct surface draws across 150 worker steps", extra[0])
        self.assertIn("renderer = 0", extra[0])
        for change in (dict(skipped_surface_steps=1), dict(fresh_surface_steps=149), dict(occlusion_fps=1), dict(crowd="march")):
            self.assertTrue(list(surface_failures({"runs": [sample, {**sample, **change}]})))

    def test_120_fps_requires_visible_delivery_and_independent_gpu_budget(self):
        from benchmark_world import main

        def measure(cases):
            [(name, args)] = cases
            self.assertTrue(args.gpu_timings)
            self.assertEqual(args.limit, 144)
            run = dict(ticks=[40, 242], render_size="3840x2160", fps=120,
                       surface_ticks=[40, 242], surface_rollbacks=0, surface_blend_rollbacks=0, surface_fps_source="first_draw",
                       fresh_surface_steps=202, fresh_surface_hz=30, surface_timestamp_hz=30,
                       occlusion_fps=0, skipped_surface_steps=0, worker_timed_steps=202,
                       worker_step_p99_ms_upper=24, surface_gaps={"surface_gap_over_50ms": 0},
                       gpu_pass_intervals={"span": {"samples": 40, "median_ms": 1000 / 120}})
            yield name, args, {"runs": [run, {**run, **change}]}

        with patch("sys.argv", ["benchmark", "--fps-120", "--scene", "stationary"]), \
                patch("benchmark_world.measure_suite", measure), patch("sys.stdout"):
            change = {}
            main()
            for change, reason in [
                (dict(surface_fps_source="poll"), "first-draw surface counters"),
                (dict(surface_ticks=None), "surface ticks"),
                (dict(surface_rollbacks=None), "missing surface rollback"),
                (dict(surface_blend_rollbacks=None), "missing surface interpolation"),
                (dict(surface_blend_rollbacks=1), "backward interpolation"),
                (dict(fps=119.999), "120 visible FPS"),
                (dict(gpu_pass_intervals={}), "GPU span"),
                (dict(gpu_pass_intervals={"span": {"samples": 40, "median_ms": 8.34}}), "GPU span"),
                (dict(surface_timestamp_hz=29.999), "first-draw timestamps"),
                (dict(skipped_surface_steps=1), "skipped ticks"),
                (dict(worker_step_p99_ms_upper=26), "worker p99"),
            ]:
                with self.subTest(change=change), self.assertRaisesRegex(SystemExit, "run 2 .*" + reason):
                    main()

    def test_realtime_gate_uses_worker_window_and_visible_stalls(self):
        import json
        from benchmark_world import realtime_failures
        from sample_world_presentation import worker_times
        def values(slow):
            return {"worker_tick_ms": json.dumps([0] * 12 + [100 - slow] + [0] * 13 + [slow])}
        start = {"worker_tick_ms": json.dumps([0] * 27)}
        sample = dict(ticks=[50, 150], render_size="3840x2160", fps=60, fresh_surface_steps=100, occlusion_fps=0, skipped_surface_steps=0,
                      surface_ticks=[50, 150], surface_rollbacks=0,
                      surface_gaps={"surface_gap_over_50ms": 0}, **worker_times(start, values(1)))
        self.assertEqual(list(realtime_failures(sample)), [])
        self.assertEqual(worker_times(values(1), values(1)), {})
        self.assertTrue(list(realtime_failures(dict(sample, **worker_times(start, values(2))))))
        for count in (99, 101, None):
            self.assertTrue(list(realtime_failures(dict(sample, fresh_surface_steps=count))))
        crowd = dict(sample, crowd="march", crowd_digests={str(i): "ok" for i in (60, 90, 120, 150)})
        self.assertEqual(list(realtime_failures(crowd)), [])
        del crowd["crowd_digests"]["90"]
        self.assertTrue(list(realtime_failures(crowd)))
        self.assertTrue(list(realtime_failures(dict(sample, surface_gaps={"surface_gap_over_50ms": 1}))))
        self.assertTrue(list(realtime_failures(dict(sample, fps=59))))
        self.assertTrue(list(realtime_failures(dict(sample, render_size="1920x1080"))))

    def test_timing_budget_catches_stalls_hidden_by_a_fast_median(self):
        from benchmark_world import budget_failures
        row = dict(worker_step_p99_ms_upper=24, ticks=[30, 180], worker_timed_steps=150,
                   surface_gaps={"surface_gap_over_50ms": 0},
                   gpu_pass_intervals={"span": {"median_ms": 20.0, "samples": 8}})
        self.assertFalse(list(budget_failures(row)))
        for change in (dict(worker_step_p99_ms_upper=34), dict(worker_timed_steps=50),
                       dict(surface_gaps={}), dict(surface_gaps={"surface_gap_over_50ms": 1}),
                       dict(gpu_pass_intervals={}),
                       dict(gpu_pass_intervals={"span": {"median_ms": 35., "samples": 10}})):
            self.assertTrue(list(budget_failures({"runs": [row, {**row, **change}]})))

    def test_fresh_gate_requires_every_visible_run_and_ignores_paired_baseline(self):
        from benchmark_world import fresh_failures
        good = dict(fps=120, logic_hz=30, fresh_world_hz=30, fresh_surface_hz=30, occlusion_fps=0)
        self.assertEqual(list(fresh_failures(good, 30)), [])
        slow = dict(good, fresh_surface_hz=23)
        self.assertEqual(len(list(fresh_failures({"runs": [good, slow]}, 30))), 1)
        self.assertEqual(list(fresh_failures({"runs": {"baseline": [slow], "candidate": [good]}}, 30)), [])
        self.assertTrue(list(fresh_failures(dict(good, occlusion_fps=1), 30)))
        self.assertTrue(list(fresh_failures(dict(good, fresh_surface_hz=None), 30)))

    def test_late_status_poll_cannot_hide_first_draw_stall(self):
        from benchmark_world import fresh_failures
        sample = dict(fresh_surface_hz=30.1, occlusion_fps=0)
        for native in (None, 27.82, float("nan")):
            run = dict(sample, surface_timestamp_hz=native)
            self.assertTrue(list(fresh_failures(run, 30, check_timestamps=True)))
        self.assertEqual(list(fresh_failures(dict(sample, surface_timestamp_hz=30), 30,
                                             check_timestamps=True)), [])

    def test_fresh_snapshot_rate_is_independent_of_tick_and_display_rates(self):
        summary = summarize_runs([{"fps": 90, "logic_hz": 30, "fresh_world_hz": 4}])
        self.assertEqual(summary["fresh_world_hz"]["median"], 4)
        self.assertIn("Distinct world snapshots drawn   median 4.00 Hz",
                      format_summary(1, summary, build_budget_table(summary), {}))

    def test_high_frame_rate_does_not_hide_a_slow_simulation(self):
        summary = summarize_runs([
            {"fps": 120, "logic_hz": rate} for rate in (18.15, 30.0, 30.0)
        ])
        self.assertEqual(summary["logic_hz"]["min"], 18.15)
        self.assertEqual(summary["logic_hz"]["median"], 30)
        text = format_summary(3, summary, build_budget_table(summary), {})
        self.assertIn("range 18.15 to 30.00 Hz", text)

    def measure(self, seconds, ticks=(24, 25, 26), hidden_at=None, require_visible=False, identity=False,
                frame_stats=None, rendered=False, skipped=False):
        frames = [dict(state="battle", logic_frame=t, windowed_presented_frames=i,
                       rendered_world_steps=100 + (i + 1) // 2,
                       surface_step_ns=100 + (i + 1) // 2 * 40_000_000, skipped_surface_steps=11,
                       surface_world_steps=90 + (i + 1) // 2 - int(t == hidden_at),
                       retained_motion_steps=10 + i // 2, retained_mesh_updates=111 + 20 * (i // 2),
                       camera_target="1,2,3" if t == 25 else "0,2,3",
                       host_update_ms=t - 15, host_render_ms=12 if t == 25 else 2,
                       begin_frame_ms=1, host_submit_wait_ms=t - 24,
                       render_frame_stats=f"created_buffers={t} created_samplers={26 - t}",
                       host_fixed_logic_ms=t - 20, host_publish_frame_ms=4, host_snapshot_build_ms=3,
                       windowed_surface_presents=i - int(t == hidden_at),
                       windowed_occlusion_frames=3 + int(t == hidden_at),
                       render_size="3840x2160", present_ms=11, present_period_ms=1000/60)
                  for i, t in enumerate(ticks)]
        if rendered:
            for frame in frames:
                frame.update(rendered_epoch=2, rendered_tick=frame["rendered_world_steps"] - 75,
                             skipped_rendered_steps=3)
        if skipped:
            frames[-1].update(windowed_presented_frames=5, rendered_tick=29, rendered_world_steps=103,
                              skipped_rendered_steps=4)
        if frame_stats:
            for frame, stats in zip(frames, frame_stats):
                frame["render_frame_stats"] += " " + stats
        if identity:
            for frame in frames:
                frame.update(surface_epoch=2, surface_tick=min(frame["logic_frame"], 25))
        with patch("sample_world_presentation.read_status", side_effect=frames), \
             patch("sample_world_presentation.time.monotonic", side_effect=range(len(ticks) + 1)), \
             patch("sample_world_presentation.time.sleep"):
            return sample(Mock(poll=Mock(return_value=None)), Path("."), seconds, 24,
                          states={"battle"}, end_tick=26, require_visible=require_visible)

    def test_distinct_steps_use_the_window_delta_even_across_coalesced_status(self):
        result = self.measure(15)
        self.assertEqual(result["fresh_world_steps"], 1)
        self.assertEqual(result["fresh_world_hz"], 0.5)
        self.assertEqual(result["surface_timestamp_hz"], 25)
        self.assertEqual(result["skipped_surface_steps"], 0)
        self.assertEqual(result["retained_motion_steps"], 1)
        self.assertEqual(result["retained_mesh_updates"], 20)
        self.assertEqual(result["logic_hz"], 1.)

    def test_coalesced_draws_bound_a_gap_without_guessing_its_position(self):
        result = self.measure(15, rendered=True, skipped=True)
        self.assertEqual(result["fresh_world_steps"], 3)
        self.assertEqual(result["skipped_rendered_steps"], 1)
        self.assertEqual(result["rendered_gaps"], [
            {"rendered_ticks": [26, 29], "skipped": 1, "output_frames": [1, 5]}
        ])

    def test_offscreen_draws_do_not_count_as_visible_snapshots(self):
        result = self.measure(15, hidden_at=26, rendered=True)
        self.assertEqual(result["rendered_ticks"], [25, 26])
        self.assertEqual(result["rendered_gaps"], [])
        self.assertFalse(result["rendered_ticks_aligned"])
        self.assertEqual(result["skipped_rendered_steps"], 0)
        self.assertEqual(result["fresh_world_steps"], 1)
        self.assertEqual(result["fresh_surface_steps"], 0)
        self.assertEqual(result["fresh_surface_hz"], 0.)

    def test_occluded_last_frame_returns_a_failed_measurement_without_blocking(self):
        from benchmark_world import surface_failures
        result = self.measure(15, hidden_at=26, identity=True)
        self.assertEqual(result["fresh_surface_steps"], 0)
        self.assertTrue(list(surface_failures(result)))

    def test_stop_at_same_battle_phase(self):
        result = self.measure(15)
        self.assertEqual(result["ticks"], [24, 26])
        self.assertEqual(result["camera_targets"], ["0,2,3", "0,2,3"])
        self.assertEqual(result["camera_change_tick"], 25)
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

    def test_host_peak_keeps_simultaneous_stage_costs(self):
        result = self.measure(15)
        peak, = result["peak_host_by_logic_second"]
        self.assertEqual((peak["start_tick"], peak["tick"], peak["host_ms"]), (24, 25, 22))
        self.assertEqual(peak["host_fixed_logic_ms"], 5)
        self.assertEqual(result["slowest_stage_samples"]["host_fixed_logic_ms"]["tick"], 26)

    def test_submission_timing_follows_its_frame_without_duplicate_or_stale_samples(self):
        joined = "submit_frame=101 submit_queued_us=80 encoder_finish_us=1200 queue_submit_us=400 surface_present_us=60"
        result = self.measure(15, frame_stats=[
            f"frame=101 record_us=1800 command_record_us=1500 acquire_us=300 prior_submit_wait_us=0 {joined}",
            f"frame=102 record_us=2000 command_record_us=1900 acquire_us=700 prior_submit_wait_us=560 {joined}",
            "frame=103 command_record_us=1400 acquire_us=200 prior_submit_wait_us=430 "
            "submit_frame=102 submit_queued_us=40 encoder_finish_us=600 queue_submit_us=920",
        ])
        self.assertEqual(result["submission_samples"], 2)
        stages = result["sampled_stages_median_ms"]
        self.assertNotIn("record_estimate_ms", stages)
        self.assertEqual(stages["acquire_ms"], 0.3)
        self.assertEqual(stages["prior_submit_wait_ms"], 0.43)
        self.assertEqual(stages["command_record_ms"], 1.5)
        self.assertAlmostEqual(stages["encoder_finish_ms"], 0.9)
        self.assertEqual(stages["surface_present_ms"], 0.06)
        peak = result["slowest_stage_samples"]["queue_submit_ms"]
        self.assertEqual(peak["submit_frame"], 102)
        self.assertNotIn("surface_present_ms", peak)
        self.assertNotIn("queue_submit_ms", result["peak_host_by_logic_second"][0])

    def test_allocation_peaks_are_independent_of_slowest_present(self):
        result = self.measure(15)
        early, late = result["peak_allocation_samples"]
        self.assertEqual((early["tick"], early["created_samplers"]), (24, 2))
        self.assertEqual((late["tick"], late["created_buffers"]), (26, 26))
        self.assertEqual(late["host_submit_wait_ms"], 2)

    def test_interpolated_frames_do_not_repeat_last_logic_cost(self):
        result = self.measure(15, ticks=(24, 25, 25, 25, 26))
        self.assertEqual(result["sampled_stages_median_ms"]["host_fixed_logic_ms"], 5.5)
        self.assertEqual(result["status_samples"], 5)
        self.assertEqual(result["sampled_stages_median_ms"]["host_submit_wait_ms"], 1.5)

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
        window, = result["median_by_logic_second"]
        self.assertEqual(window["surface_fps"], 0.5)
        self.assertEqual(window["gpu_output_fps"], 1)
        summary = summarize_runs([result])
        budgets = build_budget_table(summary)
        self.assertFalse(any(row["unit"] == "fps" for row in budgets))
        self.assertIn("GPU submissions including offscreen frames", format_summary(1, summary, budgets, {}))


class MatchedBuildTest(unittest.TestCase):
    def test_offscreen_comparison_keeps_gpu_output_out_of_surface_budget(self):
        import argparse
        import tempfile
        from sample_world_presentation import compare_builds

        def trial(launch):
            self.assertFalse(launch.require_visible)
            rate = 82 if launch.binary.read_text() == "B" else 77
            return {"ticks": [30, 60], "render_size": "3840x2160", "fps": 0,
                    "gpu_output_fps": rate, "occlusion_fps": rate,
                    "camera_targets": ["1,2,3"] * 2,
                    "crowd_digests": {"30": "first", "60": "second"}}

        with tempfile.TemporaryDirectory() as tmp:
            a, b = Path(tmp) / "a", Path(tmp) / "b"
            a.write_text("A")
            b.write_text("B")
            args = argparse.Namespace(baseline=a, binary=b, repeats=2, end_tick=60, pan=False,
                                      require_worker=True, offscreen_comparison=True)
            with patch("sample_world_presentation.run_once", side_effect=trial):
                result = compare_builds(args)
            self.assertEqual(result["paired_gpu_output_fps_delta"], [5, 5])
            self.assertNotIn("paired_fps_delta", result)
            self.assertEqual(result["budget_120fps"]["candidate"], [])
            for bad in ({"fps": 1}, {"occlusion_fps": 12}, {"occlusion_fps": 0, "gpu_output_fps": 0}):
                with patch("sample_world_presentation.run_once", side_effect=lambda x: dict(trial(x), **bad)):
                    with self.assertRaisesRegex(RuntimeError, "exclusively offscreen"):
                        compare_builds(args)

    def test_late_status_suffix_can_only_supply_the_exact_final_tick(self):
        from sample_world_presentation import collect_final_checkpoint

        report = {"ticks": [30, 60], "crowd_digests": {"30": "first"}}
        process = Mock()
        process.poll.return_value = None
        statuses = [{}, {"crowd_digest_frame": "30", "crowd_digest": "old"},
                    {"crowd_digest_frame": "60", "crowd_digest": "last"}]
        with patch("sample_world_presentation.read_status", side_effect=statuses), \
                patch("sample_world_presentation.time.sleep"):
            collect_final_checkpoint(process, Path("."), report)
            collect_final_checkpoint(process, Path("."), report)
        self.assertEqual(report["crowd_digests"], {"30": "first", "60": "last"})

    def test_worker_must_own_the_entire_measured_interval(self):
        from sample_world_presentation import verify_worker_ticks

        verify_worker_ticks({"ticks": [30, 180], "worker_ticks": 150})
        for count in (None, 0, 1, 149, 151):
            with self.subTest(count=count), self.assertRaisesRegex(RuntimeError, "Expected 150"):
                verify_worker_ticks({"ticks": [30, 180], "worker_ticks": count})

    def test_settling_preserves_spawn_tick_and_requires_a_timed_interval(self):
        from sample_world_presentation import main
        argv = ["sample", "--extreme-crowd", "--settle-ticks", "4"]
        with patch("sample_world_presentation.run_once", return_value={}) as run, patch("builtins.print"):
            with patch("sys.argv", argv + ["--end-tick", "29"]):
                main()
            args = run.call_args.args[0]
            self.assertEqual((args.warmup, args.settle_ticks), (24, 4))
            with patch("sys.argv", argv + ["--end-tick", "28"]), patch("sys.stderr"):
                with self.assertRaises(SystemExit):
                    main()


    def test_alternates_same_path_and_checks_simulation(self):
        import argparse
        import tempfile
        from sample_world_presentation import compare_builds

        paths = []
        seen = []

        def trial(args):
            paths.append(args.binary)
            seen.append(args.binary.read_text())
            self.assertTrue(args.require_visible)
            self.assertEqual(args.require_worker, seen[-1] == "B")
            return {"ticks": [25, 60], "render_size": "3840x2160", "fps": 30,
                    "camera_targets": ["1,2,3", "1,2,3"],
                    "crowd_digests": {"30": "same", "60": "same"}}

        with tempfile.TemporaryDirectory() as tmp:
            a, b = Path(tmp) / "a", Path(tmp) / "b"
            a.write_text("A")
            b.write_text("B")
            args = argparse.Namespace(baseline=a, binary=b, repeats=2, end_tick=60, pan=False,
                                      require_worker=True, offscreen_comparison=False)
            with patch("sample_world_presentation.run_once", side_effect=trial):
                result = compare_builds(args)
            self.assertEqual(result["digest_verification"]["matched_ticks"], [30, 60])
            self.assertEqual(seen, list("ABBA"))
            self.assertEqual(result["paired_fps_delta"], [0, 0])
            self.assertEqual(result["budget_120fps"]["candidate"][0]["budget"], 120)
            self.assertEqual(len(set(paths)), 1)
            self.assertEqual(args.binary, b)

            def drift(launch):
                return dict(trial(launch), camera_change_tick=45)

            with patch("sample_world_presentation.run_once", side_effect=drift):
                with self.assertRaisesRegex(RuntimeError, "camera moved.*45"):
                    compare_builds(args)
                args.pan = True
                compare_builds(args)
                args.pan = False

            def drag(launch):
                result = trial(launch)
                end = "3,2,1" if seen[-1] == "A" else "4,2,1"
                return dict(result, camera_targets=["1,2,3", end], pan_latency={"Surface": {}})

            args.pan_latency = True
            with patch("sample_world_presentation.run_once", side_effect=drag):
                with self.assertRaisesRegex(RuntimeError, "changed destination"):
                    compare_builds(args)
            args.pan_latency = False

            def offset(launch):
                result = trial(launch)
                if seen[-1] == "B":
                    result["camera_targets"] = ["1.1,2,3"] * 2
                return result

            with patch("sample_world_presentation.run_once", side_effect=offset):
                with self.assertRaisesRegex(RuntimeError, "camera origin changed"):
                    compare_builds(args)

            seen.clear()
            def divergent(launch):
                result = trial(launch)
                result["crowd_digests"]["60"] = seen[-1]
                return result

            with patch("sample_world_presentation.run_once", side_effect=divergent):
                with self.assertRaisesRegex(RuntimeError, "diverged"):
                    compare_builds(args)

            def incomplete(launch):
                result = trial(launch)
                if seen[-1] == "B":
                    del result["crowd_digests"]["60"]
                return result

            with patch("sample_world_presentation.run_once", side_effect=incomplete):
                with self.assertRaisesRegex(RuntimeError, "Missing simulation checkpoints.*60"):
                    compare_builds(args)

            def different_interval(launch):
                result = trial(launch)
                if seen[-1] == "B":
                    result["ticks"][0] += 1
                return result

            with patch("sample_world_presentation.run_once", side_effect=different_interval):
                with self.assertRaisesRegex(RuntimeError, "different simulation intervals"):
                    compare_builds(args)

            def missed_poll(launch):
                result = trial(launch)
                if len(seen) % 4:
                    result["crowd_digests"]["45"] = seen[-1]
                return result

            with patch("sample_world_presentation.run_once", side_effect=missed_poll):
                with self.assertRaisesRegex(RuntimeError, "diverged at tick 45"):
                    compare_builds(args)


class CheckpointWindowTest(unittest.TestCase):
    def setUp(self):
        self.run_data = dict(ticks=[30, 90], crowd_digests={"30": "spawn", "60": "hit", "90": "end"},
                             render_size="3840x2160", camera_targets=["center"] * 2,
                             workload={"name": "march", "infantry": 2000})

    def test_fixed_trial_requires_every_checkpoint_even_without_a_baseline(self):
        from sample_world_presentation import parse_args, run_trials
        for count in (1, 2):
            args = parse_args(["--workload", "march", "--end-tick", "90", "--settle-ticks", "6",
                               "--repeats", str(count), "--verify-digest"])
            for change, reason in ((dict(crowd_digests={"30": "spawn"}), "60, 90"),
                                   (dict(ticks=[30, 60]), "90")):
                with self.subTest(count=count, change=change), self.assertRaisesRegex(RuntimeError, reason):
                    run_trials(args, lambda _: dict(self.run_data, **change))

    def test_reference_checks_optional_samples_even_if_one_poll_was_missed(self):
        from benchmark_world import check_reference
        def extra(digest):
            return dict(self.run_data, crowd_digests={**self.run_data["crowd_digests"], "45": digest})
        with self.assertRaisesRegex(RuntimeError, "diverged at tick 45"):
            check_reference("march", {"runs": [self.run_data, extra("B")]}, extra("A"))

    def test_reference_requires_both_sides_and_matching_workloads(self):
        from benchmark_world import check_reference
        for changed in ({"runs": []}, dict(self.run_data, workload={"name": "battle"}),
                        dict(self.run_data, camera_targets=["elsewhere"] * 2),
                        dict(self.run_data, render_size="800x600")):
            with self.subTest(changed=changed), self.assertRaises(RuntimeError):
                check_reference("march", self.run_data, changed)

    def test_missing_evidence_cannot_match_itself(self):
        from benchmark_world import check_reference
        for change in (dict(camera_targets=None), dict(render_size=None), dict(ticks=[90, 30]),
                       dict(ticks=[31, 45], crowd_digests={"30": "stale"}),
                       dict(crowd_digests={"30": "start", "60": "", "90": "end"})):
            report = dict(self.run_data, **change)
            with self.subTest(change=change), self.assertRaises(RuntimeError):
                check_reference("march", report, report)
