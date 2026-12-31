"""Exercise the Mac skirmish workloads with a fixed camera and tick interval per scene.

Run from GeneralsRust after building the play profile. Each JSON line is a
complete result, so a later failure leaves earlier measurements intact.

    python3 scripts/benchmark_world.py --fresh-30 --gpu-timings > visible.jsonl
    python3 scripts/benchmark_world.py --headroom --fresh-30 --verify-against visible.jsonl > stress.jsonl
    python3 scripts/benchmark_world.py --scene pan --gpu-timings
    python3 scripts/benchmark_world.py --virtual-host --scene march --check-scene-clock
    python3 scripts/benchmark_world.py --scene chain --pan-latency --baseline /tmp/old-generals --gpu-timings
    python3 scripts/benchmark_world.py --realtime > world.jsonl
    python3 scripts/benchmark_world.py --scene battle --scene march --baseline /tmp/old-generals --max-loss 5

Each build launches once and resets the match between trials. Use --cold-start
for separate launches or when comparing against a build without probe_next.
Both builds must support the selected fixtures. The two Lone Eagle scenes
check presentation order on the new build and have no paired speed gate.
Use --check-scene-clock for unattended runs without visible GPUI draws.
This omits the follow HUD check and marks it unchecked in the report.
"""
import argparse
import json
import statistics
import sys
from pathlib import Path

from sample_world_presentation import (
    BUDGET_120FPS_MS, WORKLOADS, measure_suite, missing_checkpoints, parse_args, verify_checkpoint_window,
)


CROWDS = {name: ["--workload", name] for name in WORKLOADS}
CROWDS.update({name: [f"--{name}"] for name in ("extreme-crowd", "town-strike", "shore-strike")})
SCENES = [*CROWDS, "stationary", "camera", "pan"]


def scene_args(name, options):
    # Leave room above the target so limiter jitter cannot mask available throughput.
    limit = "144" if vars(options).get("fps_120") else "120"
    args = ["--binary", str(options.binary), "--hud-backend", "gpui", "--limit", limit,
            "--seconds", "240", "--require-worker", "--no-vsync"]
    if vars(options).get("virtual_host"):
        args.append("--virtual-host")
    if name in CROWDS:
        args += CROWDS[name] + ["--settle-ticks", "6", "--end-tick", "180",
                                "--repeats", str(options.repeats), "--verify-digest"]
        if vars(options).get("pan_latency"):
            args += ["--pan-latency"]
            args[args.index("--end-tick") + 1] = "210"
        # Scene order is observable on retained and occluded draws too.
        # Only the surface budgets require continuous visible presentation.
        if options.check_scene_clock or (
            vars(options).get("check_budgets") and not options.offscreen_comparison
        ):
            args.append("--check-scene-clock")
        if options.baseline:
            args += ["--baseline", str(options.baseline)]
            if options.offscreen_comparison:
                args.append("--offscreen-comparison")
    else:
        check = "--check-scene-clock" if options.check_scene_clock else "--check-presentation"
        args += ["--lone-eagle", "--direct", check, "--warmup", "40",
                 "--end-tick", "242"]
        if name == "camera":
            args.append("--drive")
        elif name == "pan":
            args += ["--pan-latency", "--repeats", str(options.repeats)]
    if options.headroom:
        args.append("--headroom")
    if vars(options).get("gpu_phases"):
        args.append("--gpu-phases")
    if options.gpu_timings:
        args.append("--gpu-timings")
    if options.cold_start:
        args.append("--cold-start")
    if name in CROWDS and (minutes := vars(options).get("soak_minutes")):
        args[args.index("--end-tick") + 1] = str(30 + minutes * 60 * 30)
        args[args.index("--seconds") + 1] = str(minutes * 90 + 60)
        args.append("--memory")
    return parse_args(args)


def losses(summary, offscreen, tolerance):
    for metric in ("logic_hz", "gpu_output_fps" if offscreen else "fps"):
        before = summary["baseline"][metric]["median"]
        after = summary["candidate"][metric]["median"]
        if before <= 0 or after <= 0:
            raise ValueError(f"Invalid {metric} measurement")
        if after < before * (1 - tolerance / 100):
            yield f"{metric} fell by {100 * (1 - after / before):.1f}%"


def candidate_runs(report):
    runs = report.get("runs", [report])
    if isinstance(runs, dict):
        runs = runs["candidate"]
    return runs


def check_reference(name, report, reference):
    """Compare all crowd checkpoints without starting a second copy of the game."""
    before, after = candidate_runs(reference), candidate_runs(report)
    if not before or not after:
        raise RuntimeError(f"{name} requires both reference and candidate runs")
    runs = before + after
    targets = before[0].get("camera_targets")
    if not targets or len(targets) != 2 or not all(targets):
        raise RuntimeError(f"{name} missing reference camera targets")
    if any(run.get("camera_targets") != targets for run in runs):
        raise RuntimeError(f"{name} camera targets changed")
    verification = verify_checkpoint_window(runs, label=f"{name} missing reference checkpoints")
    return verification["matched_ticks"]


def memory_summary(run):
    """Compare equal windows after the initial 15s of asset/cache warmup."""
    rss = [p["resident_mib"] for p in run["samples"] if p["seconds"] >= 15]
    if len(rss) < 6:
        raise RuntimeError("Too few resident memory readings for two independent windows")
    width = min(6, len(rss) // 2)
    start = statistics.median(rss[:width])
    end = statistics.median(rss[-width:])
    return dict(start_mib=start, end_mib=end, peak_mib=max(rss), growth_mib=round(end - start, 2))


def fresh_failures(report, minimum, *, check_timestamps=False):
    """Gate each visible run, including a candidate paired with an older build."""
    runs = candidate_runs(report)
    for index, run in enumerate(runs, 1):
        hz = run.get("fresh_surface_hz")
        if run.get("occlusion_fps") != 0 or hz is None:
            yield f"run {index} lacks continuous surface measurements"
        elif not hz >= minimum:
            yield f"run {index} delivered {hz:.3f} fresh Hz on the surface, below {minimum:g}"
        if check_timestamps:
            native = run.get("surface_timestamp_hz")
            if native is None:
                yield f"run {index} lacks first-draw timestamps"
            elif not native >= minimum:
                yield f"run {index} first-draw timestamps measured {native:.3f} Hz, below {minimum:g}"


def surface_failures(report, *, expected_ticks=None):
    """Check delivery independently of refresh rate and simulation throughput."""
    runs = candidate_runs(report)
    if not runs:
        yield "missing candidate surface runs"
    for index, run in enumerate(runs, 1):
        start, end = run["ticks"]
        steps = end - start
        if expected_ticks and (start, end) != expected_ticks:
            yield f"run {index} measured {start}..{end}, expected {expected_ticks[0]}..{expected_ticks[1]}"
        if run.get("render_size") != "3840x2160":
            yield f"run {index} did not render at 3840x2160"
        if run.get("crowd"):
            missing = missing_checkpoints(start, end, run.get("crowd_digests", {}))
            if missing:
                yield f"run {index} missing gameplay checksums at ticks {missing}"
        if run.get("surface_ticks") != [start, end]:
            yield f"run {index} surface ticks {run.get('surface_ticks')} differ from worker {start}..{end}"
        if run.get("surface_occlusions", 0):
            yield f"run {index} lost visibility during the surface interval"
        if run.get("surface_rollbacks") is None:
            yield f"run {index} missing surface rollback counter"
        elif run["surface_rollbacks"]:
            yield f"run {index} recorded {run['surface_rollbacks']} surface tick rollback(s)"
        if run.get("surface_blend_rollbacks"):
            yield f"run {index} recorded {run['surface_blend_rollbacks']} backward interpolation step(s)"
        drawn = run.get("fresh_surface_steps")
        skipped = run.get("skipped_surface_steps")
        if run.get("occlusion_fps") != 0:
            yield f"run {index} lacks continuous surface measurements"
        elif steps <= 0 or drawn != steps or skipped != 0:
            # The drawable and worker counters can straddle a poll boundary.
            # Report the discrepancy independently from proven tick gaps.
            yield (f"run {index} counted {drawn} distinct surface draws across {steps} worker steps, "
                   f"skipped ticks recorded by the renderer = {skipped}")


def gpu_failures(run, index, limit):
    span = (run.get("gpu_pass_intervals") or {}).get("span") or {}
    median = span.get("median_ms")
    if span.get("samples", 0) < 2 or median is None or not 0 < median <= limit:
        yield f"run {index} missing or over-budget GPU span of {limit:g} ms (measured {median} ms)"


def budget_failures(report):
    """Worker and GPU overlap. Each must fit a tick on its own."""
    for index, run in enumerate(candidate_runs(report), 1):
        start, end = run["ticks"]
        yield from gpu_failures(run, index, 1000 / 30)
        yield from stall_failures(run, index, end - start, 1000 / 30)


def stall_failures(run, index, steps, limit):
    if (run.get("surface_gaps") or {}).get("surface_gap_over_50ms") != 0:
        yield f"run {index} missing or failed 50 ms surface gap check"
    p99 = run.get("worker_step_p99_ms_upper")
    if run.get("worker_timed_steps", 0) < steps - 1 or p99 is None or not 0 <= p99 <= limit:
        yield f"run {index} missing or failed worker p99 budget of {limit:g} ms"


def realtime_failures(report, *, expected_ticks=None, fps_120=False):
    """Check the stricter presentation and worker budgets as well."""
    yield from surface_failures(report, expected_ticks=expected_ticks)
    for index, run in enumerate(candidate_runs(report), 1):
        start, end = run["ticks"]
        steps = end - start
        minimum = 120 if fps_120 else 60
        if not (run.get("fps") or 0) >= minimum:
            yield f"run {index} below {minimum} visible FPS"
        if fps_120:
            if run.get("surface_fps_source") != "first_draw":
                yield f"run {index} missing first-draw surface counters"
            if run.get("surface_blend_rollbacks") is None:
                yield f"run {index} missing surface interpolation rollback counter"
            yield from gpu_failures(run, index, BUDGET_120FPS_MS)
        yield from stall_failures(run, index, steps, 25)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-all-ticks", action="store_true",
                        help="Reject missing draws, wrong intervals and incomplete checkpoints at any rate")
    parser.add_argument("--max-rss-growth-mib", type=float,
                        help="Maximum resident memory increase within each soak after asset warmup")
    parser.add_argument("--soak-minutes", type=int, help="Extend each chosen crowd match and sample process memory every 5s")
    parser.add_argument("--cold-start", action="store_true", help="Restart per scene and repeat for isolation checks")
    parser.add_argument("--verify-against", type=Path, metavar="JSONL",
                        help="Check crowd matches against a saved suite, e.g. one run with --cold-start")
    parser.add_argument("--binary", type=Path, default=Path("target/play/generals"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--scene", action="append", choices=SCENES, help="Repeat to select scenes")
    parser.add_argument("--pan-latency", action="store_true",
                        help="Drive 40 measured camera drags in each explicitly selected crowd workload")
    parser.add_argument("--repeats", type=int, default=2, help="Runs per crowd and build, or per pan scene")
    parser.add_argument("--offscreen-comparison", action="store_true",
                        help="Require an occluded comparison. This alone still opens a desktop window.")
    parser.add_argument("--virtual-host", action="store_true",
                        help="Use an offscreen WGPU target without a desktop window for explicit crowd scenes")
    parser.add_argument("--check-scene-clock", action="store_true",
                        help="Verify scene order only, omitting the visible camera HUD check")
    parser.add_argument("--max-loss", type=float, help="Maximum percent drop in either median rate")
    parser.add_argument("--min-fresh-hz", type=float,
                        help="Require this many distinct world steps per second on the visible surface in every run")
    parser.add_argument("--headroom", action="store_true",
                        help="Separate stress run offering 32 fixed steps/s. Normal play is capped at 30")
    parser.add_argument("--check-budgets", action="store_true",
                        help="Require GPU median and worker p99 within 33.33 ms and no surface gaps over 50 ms")
    parser.add_argument("--gpu-phases", action="store_true",
                        help="Diagnose terrain, vegetation, meshes and stencil separately. Adds GPU overhead")
    parser.add_argument("--gpu-timings", action="store_true",
                        help="Sample native GPU pass intervals on both builds")
    parser.add_argument("--fresh-30", action="store_true",
                        help="Require 30 distinct visible snapshots/s, every step, 4K and all crowd checksums")
    parser.add_argument("--realtime", action="store_true",
                        help="Require 3840x2160, 30 fresh Hz, all steps, 60 FPS, p99 worker <=25 ms and no gap over 50 ms")
    parser.add_argument("--fps-120", action="store_true",
                        help="Apply --realtime at 120 visible FPS with GPU median <= 8.33 ms and a 144 FPS cap")
    options = parser.parse_args()
    if options.fps_120:
        options.realtime = True
        options.check_budgets = True
    if options.gpu_phases and (options.check_budgets or options.realtime or options.fresh_30
                               or options.min_fresh_hz or options.max_loss is not None):
        parser.error("split GPU timings add tile stores and cannot measure production budgets")
    if options.check_budgets:
        options.gpu_timings = True
        options.require_all_ticks = True
    if options.realtime or options.fresh_30:
        options.min_fresh_hz = max(30, options.min_fresh_hz or 0)
    if options.virtual_host:
        if not options.scene or any(name not in CROWDS for name in options.scene):
            parser.error("--virtual-host requires explicit crowd scenes such as --scene march")
        if options.min_fresh_hz is not None or options.require_all_ticks:
            parser.error("--virtual-host cannot measure visible delivery or surface budgets")
    if options.min_fresh_hz is not None and (options.offscreen_comparison or not options.min_fresh_hz > 0):
        parser.error("--min-fresh-hz requires visible measurements and a positive rate")
    scenes = options.scene or SCENES
    if options.pan_latency and (options.soak_minutes or any(name not in WORKLOADS for name in scenes)):
        parser.error("--pan-latency requires explicit named workloads without --soak-minutes")
    if options.require_all_ticks and options.offscreen_comparison:
        parser.error("--require-all-ticks needs a visible surface")
    if options.max_rss_growth_mib is not None and (not options.soak_minutes or not options.max_rss_growth_mib >= 0):
        parser.error("--max-rss-growth-mib needs --soak-minutes and a non-negative limit")
    if options.soak_minutes is not None:
        if options.soak_minutes < 1 or not options.scene or any(name not in CROWDS for name in scenes):
            parser.error("--soak-minutes needs a positive duration and explicit crowd scenes")
    if options.baseline and not any(name in CROWDS for name in scenes):
        parser.error("select a crowd scene for a paired comparison")
    if options.offscreen_comparison and not options.baseline:
        parser.error("--offscreen-comparison needs --baseline")
    if options.max_loss is not None and (not options.baseline or not 0 <= options.max_loss < 100):
        parser.error("--max-loss needs --baseline and a percentage from 0 up to 100 exclusive")
    references = {}
    if options.verify_against:
        with options.verify_against.open() as stream:
            for line in stream:
                entry = json.loads(line)
                references[entry["scene"]] = entry["report"]
        missing = (set(scenes) & CROWDS.keys()) - references.keys()
        if missing:
            parser.error(f"missing crowd references for {sorted(missing)}")
    failures = []
    cases = [(name, scene_args(name, options)) for name in scenes]
    for name, args, report in measure_suite(cases):
        if options.soak_minutes:
            for index, run in enumerate(candidate_runs(report), 1):
                run["resident_memory"] = memory_summary(run)
                growth = run["resident_memory"]["growth_mib"]
                if options.max_rss_growth_mib is not None and growth > options.max_rss_growth_mib:
                    failures.append(f"{name} run {index} resident memory grew by {growth:g} MiB")
        if options.verify_against and name in CROWDS:
            report["reference_matched_ticks"] = check_reference(name, report, references[name])
        print(json.dumps({"scene": name, "report": report}), flush=True)
        if options.check_budgets and not options.fps_120:
            failures.extend(f"{name} {failure}" for failure in budget_failures(report))
        if options.min_fresh_hz is not None:
            failures.extend(f"{name} {failure}" for failure in fresh_failures(
                report, options.min_fresh_hz, check_timestamps=options.realtime or options.fresh_30))
        if options.realtime or options.fresh_30 or options.require_all_ticks:
            window = (args.warmup + (args.settle_ticks if name in CROWDS else 0), args.end_tick)
            checks = (realtime_failures(report, expected_ticks=window, fps_120=options.fps_120)
                      if options.realtime else surface_failures(report, expected_ticks=window))
            failures.extend(f"{name} {failure}" for failure in checks)
        if args.baseline and options.max_loss is not None:
            failures.extend(f"{name} {loss}" for loss in losses(
                report["summary"], args.offscreen_comparison, options.max_loss))
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    main()
