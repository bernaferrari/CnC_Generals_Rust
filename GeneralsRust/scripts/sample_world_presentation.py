"""Measure the native shell or a skirmish with an isolated profile and no capture during timing.

Run from GeneralsRust after building the gpui-menu generals binary. The
window is 1920x1080 logical pixels. Check render_size in the report for
the actual resolution. --crowd-4k requires a 3840x2160 backing surface.
Presentation samples come from the status file,
so FPS counts only window surface presents. The runtime counts gaps between
successful presents even if the status poll misses a frame. Occlusion resets
the interval and is reported separately. --crowd uses a debug-only skirmish
fixture and includes the first frames after issuing attack orders. The record
estimate subtracts begin_frame (including surface acquisition) from WW3D's
pre-submit timer. It measures CPU wall time, not GPU execution.
--gpu-timings samples native GPU timestamps every 17th frame. The same pass
can contain terrain and opaque meshes. Intervals overlap on tile GPUs. The
span covers the first through last measured pass, excluding presentation.
The end advance measures how much later the pass finished than all earlier
measured passes in the frame. It is not the saving from removing a pass.
"""
from contextlib import nullcontext
import sys
import argparse
import json
import math
import os
import re
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def read_status(path):
    if not path.exists():
        return {}
    fields = dict(line.split("=", 1) for line in path.read_text().splitlines() if "=" in line)
    required = ("logic_frame", "windowed_presented_frames", "windowed_surface_presents",
                "windowed_occlusion_frames",
                "present_ms", "render_size")
    return fields if all(fields.get(k) for k in required) else {}


MENU = ("Menu", "Shell", "MainMenu")


def send(directory, command):
    with (directory / "control.txt").open("a") as stream:
        stream.write(command + "\n")


def wait_for(process, condition, timeout, description):
    deadline = time.monotonic() + timeout
    while process.poll() is None:
        if result := condition():
            return result
        if time.monotonic() >= deadline:
            raise TimeoutError(f"Timed out waiting for {description}")
        time.sleep(0.05)
    raise RuntimeError(f"Game exited while waiting for {description} ({process.returncode})")


def start_skirmish(process, directory, scene="Lone Eagle"):
    def status():
        return read_status(directory / "status.txt")

    wait_for(process, lambda: status().get("state") in MENU, 90, "the main menu")
    send(directory, "open_skirmish_menu")
    wait_for(process, lambda: status().get("last_gameplay_cmd", "").startswith("open_skirmish_menu_ok"),
             30, "skirmish menu admission")
    # Allow the native object catalogs to settle, as in lone_eagle_bench.
    time.sleep(3)
    send(directory, f"queue_new_game|mode=skirmish|faction=USA|map=Maps/{scene}/{scene}.map")
    wait_for(process, lambda: status().get("state") == "InGame", 120, scene)


def start_crowd(process, directory, warmup, nuclear=False, meadow=False, extreme=False, auto=False):
    def status():
        return read_status(directory / "status.txt")

    wait_for(process, lambda: int(status().get("logic_frame", -1)) >= warmup,
             90 + warmup / 30, "crowd warmup")
    if extreme:
        command, count = "probe_extreme_crowd", 1024
    elif nuclear or meadow:
        command, count = "probe_nuclear_crowd", 1 if meadow else 268
    else:
        command, count = "probe_skirmish_crowd", 128
    issued = time.monotonic()
    if not auto:
        send(directory, command)
    # Validate the same snapshot that satisfied the wait. The next poll
    # can catch a partially published status file.
    def admission():
        command = status().get("last_gameplay_cmd", "")
        return command if command.startswith("crowd_") else None

    result = wait_for(process, admission, 20, "crowd admission (requires a debug build)")
    if result != f"crowd_ready:{count}:{count}":
        raise RuntimeError(f"Incomplete crowd fixture: {result}")
    return result, (time.monotonic() - issued) * 1000


def follow_unit(process, directory):
    def order(command, expected):
        send(directory, command)
        wait_for(process, lambda: read_status(directory / "status.txt")
                 .get("last_gameplay_cmd", "").startswith(expected), 10, expected)

    order("select_local_unit", "select_ok:")
    order("camera_track", "camera_track_ok")
    order("move_selected|x=1000|y=0|z=1000", "move_ok:")


def capture(process, directory, destination):
    frame = directory / "frame.png"
    frame.unlink(missing_ok=True)
    send(directory, "request_capture")

    def complete():
        if not frame.exists() or frame.stat().st_size < 12:
            return False
        with frame.open("rb") as stream:
            stream.seek(-8, 2)
            return stream.read() == b"IEND\xaeB`\x82"

    wait_for(process, complete, 20, "the final PNG")
    with destination.open("xb") as stream:
        stream.write(frame.read_bytes())


def resident_mib(pid):
    # macOS/Linux ps reports resident memory in KiB. This is not total GPU memory.
    value = subprocess.check_output(["ps", "-o", "rss=", "-p", str(pid)], text=True)
    return round(int(value) / 1024, 2)


def camera_motion(positions):
    """Measure displayed travel only between adjacent frames. A stationary
    camera should repeat, so interpret this alongside the drive and targets.
    """
    steps = []
    streak = longest = 0
    for (i, a), (j, b) in zip(positions, positions[1:]):
        if j != i + 1:
            streak = 0
            continue
        step = math.dist(a, b)
        steps.append(step)
        streak = streak + 1 if step == 0 else 0
        longest = max(longest, streak)
    if len(steps) < 2:
        return None
    return {
        "adjacent_frames": len(steps),
        "repeated_positions": steps.count(0.0),
        "longest_repeat_run": longest,
        "median_step": statistics.median(steps),
        "p95_step": statistics.quantiles(steps, n=20, method="inclusive")[-1],
        "max_step": max(steps),
    }


def sample(process, directory, seconds, warmup, states=MENU, memory=False, pan=False, limit=60, logic_ticks=None):
    deadline = time.monotonic() + 90 + warmup / 30
    first = None
    last = None
    elapsed = 0.
    timings = []
    by_tick = {"advanced": [], "unchanged": []}
    worst = {}
    stages = {key: [] for key in ("host_update_ms", "present_collect_ms",
                                  "present_terrain_ms", "present_forward_ms",
                                  "begin_frame_ms", "finish_frame_ms", "record_estimate_ms")}
    # Match the same phase of a battle even if two runs advance at different
    # rates. Each row contains only simultaneous samples from a single frame.
    windows = {}
    window_bounds = {}
    draws = []
    positions = []
    samples = []
    next_sample = 0.
    while process.poll() is None:
        status = read_status(directory / "status.txt")
        now = time.monotonic()
        if now > deadline:
            raise TimeoutError("No advancing presentation. Check the host and content paths.")
        if first and status.get("state") and status["state"] not in states:
            raise RuntimeError("The game left the measured scene")
        if status.get("state") in states:
            tick = int(status["logic_frame"])
            if first is None and tick >= warmup:
                period = float(status.get("present_period_ms", 0))
                if not math.isclose(period, 1000 / limit, abs_tol=0.001):
                    raise RuntimeError(f"Expected {limit} Hz cap, host reported {period} ms")
                first = status
                if pan:
                    send(directory, "gpui_pointer|right_down|860|420")
                start = now
                deadline = start + (max(seconds, logic_ticks) + 60 if logic_ticks else seconds + 5)
            if first and (not last or status["windowed_presented_frames"] != last["windowed_presented_frames"]):
                if status["render_size"] != first["render_size"] or (last and tick < int(last["logic_frame"])):
                    raise RuntimeError("Resolution or simulation clock changed during sampling")
                timings.append(float(status["present_ms"]))
                if "forward_draw_calls" in status:
                    draws.append(int(status["forward_draw_calls"]))
                counters = {}
                if "begin_frame_ms" in status:
                    counters = dict(field.split("=", 1) for field in
                                    status.get("render_frame_stats", "").split() if "=" in field)
                    if "record_us" in counters:
                        status["record_estimate_ms"] = max(
                            0., int(counters["record_us"]) / 1000 - float(status["begin_frame_ms"]))
                for key, values in stages.items():
                    if key in status:
                        values.append(float(status[key]))
                window = (tick - int(first["logic_frame"])) // 30
                point = (now, int(status["windowed_surface_presents"]))
                window_bounds.setdefault(window, [point, point])[1] = point
                windows.setdefault(window, []).append({
                    key: float(status[key]) for key in (*stages, "present_ms", "forward_draw_calls")
                    if key in status
                })
                # A missed status poll can hide the actual simulation step.
                if (last and "host_update_ms" in status and
                        int(status["windowed_presented_frames"]) == int(last["windowed_presented_frames"]) + 1):
                    group = "advanced" if tick > int(last["logic_frame"]) else "unchanged"
                    by_tick[group].append(float(status["host_update_ms"]))
                for key in ("host_update_ms", "record_estimate_ms", "begin_frame_ms", "finish_frame_ms"):
                    if key in status and float(status[key]) > worst.get(key, {}).get(key, -1):
                        worst[key] = {
                            "tick": tick,
                            "frame": int(status["windowed_presented_frames"]),
                            **{k: float(status[k]) for k in stages if k in status},
                            **{k: int(v) for k, v in counters.items() if k.startswith("created_")},
                        }
                if camera := status.get("displayed_camera_pos"):
                    positions.append((int(status["windowed_presented_frames"]),
                                      tuple(map(float, camera.split(",")))))
                last = status
                elapsed = now - start
                end_reached = (tick - int(first["logic_frame"]) >= logic_ticks) if logic_ticks else (elapsed >= seconds)
                if elapsed >= next_sample or end_reached:
                    point = {"seconds": round(elapsed, 2), "tick": tick,
                             "camera": status.get("camera_target"),
                             "selected_count": status.get("selected_count"),
                             "local_mobile_units": status.get("local_mobile_units"),
                             "objects": status.get("presentation_object_count")}
                    if memory:
                        point["resident_mib"] = resident_mib(process.pid)
                    samples.append(point)
                    next_sample = elapsed + 5.
                if end_reached:
                    if pan:
                        send(directory, "gpui_pointer|right_up|860|420")
                    break
            if first and pan:
                # Drive input independently of status publication. Sampling
                # once per output frame can starve the next drag on a late poll.
                phase = math.tau * (now - start) / seconds * max(1, round(seconds / 3))
                x, y = 860 + 144 * math.sin(phase), 420 + 60 * math.sin(2 * phase)
                send(directory, f"gpui_pointer|right_drag|{x:.3f}|{y:.3f}")
        time.sleep(0.003 if first and (pan or limit > 60) else 0.008)
    else:
        raise RuntimeError(f"Game exited during measurement ({process.returncode})")

    def rate(key):
        return (int(last[key]) - int(first[key])) / elapsed

    if len(timings) < 2 or rate("logic_frame") <= 0:
        raise RuntimeError("Insufficient samples or stalled simulation")
    def window_fps(window):
        (start, before), (end, after) = window_bounds[window]
        return round((after - before) / (end - start), 2) if end > start else None

    return {
        "render_size": first["render_size"],
        "seconds": elapsed,
        "ticks": [int(s["logic_frame"]) for s in (first, last)],
        "fps": rate("windowed_surface_presents"),
        "gpu_output_fps": rate("windowed_presented_frames"),
        "occlusion_fps": rate("windowed_occlusion_frames"),
        "surface_gaps": {
            key: int(last[key]) - int(first[key])
            for key in first if key.startswith("surface_gap_over_") and key in last
        } if rate("windowed_surface_presents") > 0 else None,
        "displayed_camera_motion": camera_motion(positions),
        "camera_targets": [s.get("camera_target") for s in (first, last)],
        "logic_hz": rate("logic_frame"),
        "status_samples": len(timings),
        "frame_budget_ms": period,
        "sampled_present_over_budget": sum(t > 1000 / limit for t in timings),
        "forward_draw_calls": {
            "min": min(draws), "median": statistics.median(draws), "max": max(draws)
        } if draws else None,
        "slowest_stage_samples": worst,
        "median_by_logic_second": [
            {"start_tick": int(first["logic_frame"]) + 30 * window, "samples": len(rows),
             "surface_fps": window_fps(window),
             **{key: round(statistics.median(row[key] for row in rows if key in row), 3)
                for key in sorted(set().union(*rows))}}
            for window, rows in windows.items()
        ],
        "host_update_by_logic_tick": {
            key: {"count": len(values), "median_ms": statistics.median(values),
                  "p95_ms": statistics.quantiles(values, n=20, method="inclusive")[-1]}
            for key, values in by_tick.items() if len(values) >= 2
        },
        "sampled_stages_p95_ms": {
            key: statistics.quantiles(values, n=20, method="inclusive")[-1]
            for key, values in stages.items() if len(values) >= 2
        },
        "determinism": {
            "start_tick": int(first["logic_frame"]),
            "end_tick": int(last["logic_frame"]),
            "camera_targets": [s.get("camera_target") for s in (first, last)],
            "start_objects": int(first["presentation_object_count"]) if first.get("presentation_object_count") else None,
            "end_objects": int(last["presentation_object_count"]) if last.get("presentation_object_count") else None,
            "end_kills": int(last["match_kills"]) if last.get("match_kills") else None,
        },
        "samples": samples,
        "sampled_present_ms_median": statistics.median(timings),
        "sampled_present_ms_p99": statistics.quantiles(timings, n=100, method="inclusive")[-1],
        "sampled_present_ms_p95": statistics.quantiles(timings, n=20, method="inclusive")[-1],
    }


def gpu_pass_summary(lines):
    """Times overlap on tile GPUs. Each row is duration@start relative to the earliest query."""
    samples = {}
    for line in lines:
        if not line.startswith("GPU_TIMINGS frame=") or " span_ms=" not in line:
            continue
        latest_end = 0.0
        for label, duration, start in re.findall(r"(\w+)_ms=([0-9.]+)(?:@([0-9.]+))?", line):
            elapsed, offset = float(duration), float(start or 0)
            end = elapsed + offset
            samples.setdefault(label, []).append((elapsed, offset, max(0, end - latest_end)))
            latest_end = max(latest_end, end)
    result = {}
    for label, rows in samples.items():
        durations, offsets, advances = zip(*rows)
        result[label] = dict(samples=len(rows), median_ms=statistics.median(durations),
                             median_start_ms=statistics.median(offsets))
        if label != "span":
            result[label]["median_end_advance_ms"] = statistics.median(advances)
        if len(rows) > 1:
            result[label]["p95_ms"] = statistics.quantiles(durations, n=20, method="inclusive")[-1]
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gpu-timings", action="store_true",
                        help="Sample overlapping GPU pass intervals. Span excludes unmeasured work. Requires timestamp queries.")
    parser.add_argument("--binary", type=Path, default=Path("target/debug/generals"))
    parser.add_argument("--limit", type=int, choices=[60, 120, 144], help="default 120 for extreme, 60 otherwise")
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--warmup", type=int, help="first eligible game tick (24 for extreme, 300 otherwise)")
    parser.add_argument("--surface", type=int, choices=[0, 1, 2], default=2)
    parser.add_argument("--particles", type=int, choices=[0, 1, 2], default=2)
    maps = parser.add_mutually_exclusive_group()
    maps.add_argument("--lone-eagle", dest="scene", action="store_const", const="Lone Eagle")
    maps.add_argument("--heartland-shield", dest="scene", action="store_const", const="Heartland Shield")
    maps.add_argument("--heartland", dest="scene", action="store_const", const="Heartland")
    parser.add_argument("--hud-backend", choices=["gpui", "wnd"],
                        help="Use wnd to include the control bar in GPU captures; GPUI overlays draw separately")
    parser.add_argument("--no-vsync", action="store_true",
                        help="Request unsynchronized presentation to probe throughput above display refresh")
    parser.add_argument("--meadow", action="store_true",
                        help="Drive a single Crusader across clear ground (try --heartland-shield --seconds 7)")
    parser.add_argument("--no-blades", action="store_true",
                        help="Skip only the raised grass draw for debug A/B measurements")
    parser.add_argument("--crowd-4k", action="store_true",
                        help="Require a fixed 3840x2160 render target with --meadow, --crowd or --nuclear-crowd")
    parser.add_argument("--crowd", action="store_true",
                        help="Order two opposing 64-unit formations after the skirmish warmup")
    parser.add_argument("--direct", action="store_true", help="Queue the skirmish at startup and skip the animated shell and lobby")
    parser.add_argument("--extreme-crowd", action="store_true",
                        help="1,008 infantry, 16 tanks and three simultaneous neutron missiles. Defaults to direct Heartland Shield at 4K.")
    parser.add_argument("--nuclear-crowd", action="store_true",
                        help="256 infantry including 64 launchers, 12 tanks and one live neutron missile")
    parser.add_argument("--pan", action="store_true",
                        help="Exercise right-drag through GPUI in a debug build on Lone Eagle")
    parser.add_argument("--drive", action="store_true",
                        help="in Lone Eagle, follow the starting mobile unit toward the map center")
    parser.add_argument("--memory", action="store_true",
                        help="sample game process RSS via ps every five seconds (macOS/Linux)")
    parser.add_argument("--capture", type=Path, help="save a new PNG after the timed interval")
    parser.add_argument("--seed", type=int,
                        help="pin the skirmish RNG seed and enemy faction (default 1337 for --extreme-crowd, 0 disables)")
    parser.add_argument("--logic-ticks", type=int,
                        help="stop sampling after this many advanced logic ticks instead of wall-clock seconds")
    args = parser.parse_args()
    if args.limit is None:
        args.limit = 120 if args.extreme_crowd else 60
    if args.warmup is None:
        args.warmup = 24 if args.extreme_crowd else 300
    if args.seed is None and args.extreme_crowd:
        args.seed = 1337
    if args.logic_ticks is not None and args.logic_ticks < 1:
        parser.error("--logic-ticks must be positive")
    if args.extreme_crowd:
        if args.meadow or args.crowd or args.nuclear_crowd:
            parser.error("choose one crowd fixture")
        args.scene = args.scene or "Heartland Shield"
        args.direct = args.crowd = args.crowd_4k = True
    if args.direct and not args.scene:
        parser.error("--direct needs a skirmish map")
    if args.meadow and (args.crowd or args.nuclear_crowd):
        parser.error("--meadow requires an isolated tank")
    args.crowd |= args.nuclear_crowd or args.meadow
    if args.crowd_4k and not args.crowd:
        parser.error("--crowd-4k requires --meadow, --crowd or --nuclear-crowd")
    if args.crowd and (args.drive or not args.scene):
        parser.error("--crowd requires a skirmish map and cannot be combined with --drive")
    if args.pan and (args.drive or args.scene != "Lone Eagle"):
        parser.error("--pan requires --lone-eagle and cannot be combined with --drive")
    if args.drive and args.scene != "Lone Eagle":
        parser.error("--drive requires --lone-eagle")
    if args.capture and (args.capture.exists() or not args.capture.parent.is_dir()):
        parser.error("capture must name a new file in an existing directory")
    if args.seconds < 1 or args.warmup < 0:
        parser.error("duration must be positive and warmup nonnegative")
    with tempfile.TemporaryDirectory(prefix="world-sample-") as temp:
        directory = Path(temp)
        user = directory / "user"
        user.mkdir()
        (user / "Options.ini").write_text(f"SurfaceDetail = {args.surface}\nParticleEffects = {args.particles}\n")
        (user / "RenderLimit.txt").write_text(str(args.limit))
        control = directory / "control.txt"
        control.touch()
        command = [
            str(args.binary.resolve()), "--ui", "gpui", "-runtime_host=windowed",
            "-runtime_host_private_profile=1", f"-userdata={user}", "-windowed",
            "-width=1920", "-height=1080", f"-gpui_control={control}",
            f"-gpui_status={directory / 'status.txt'}", f"-gpui_frame={directory / 'frame.png'}",
            "-gpui_capture_interval_ms=0",
            "-nologo", "-nointro",
        ]
        if args.direct:
            command.extend(["-noshellmap", "-noshellanim"])

        if args.no_vsync:
            command.append("-novsync")
        if args.hud_backend:
            command.append(f"-hud_backend={args.hud_backend}")
        env = dict(os.environ, GENERALS_RUNTIME_HOST_WND="0", RUST_LOG="error")
        for key, enabled in [("GENERALS_MEADOW_PROBE", args.meadow),
                             ("GENERALS_DISABLE_MEADOW_BLADES", args.no_blades)]:
            env.pop(key, None)
            if enabled:
                env[key] = "1"
        env.pop("GENERALS_PROBE_DIRECT_MAP", None)
        if args.direct:
            env["GENERALS_PROBE_DIRECT_MAP"] = f"Maps/{args.scene}/{args.scene}.map"
        env.pop("GENERALS_PROBE_SEED", None)
        env.pop("GENERALS_PROBE_AUTO_CROWD", None)
        seeding = bool(args.seed)
        if seeding:
            env["GENERALS_PROBE_SEED"] = str(args.seed)
        auto_crowd = bool(args.extreme_crowd and seeding)
        if auto_crowd:
            env["GENERALS_PROBE_AUTO_CROWD"] = f"probe_extreme_crowd@{args.warmup}"
        env.pop("GENERALS_CROWD_4K", None)
        if args.crowd_4k:
            env["GENERALS_CROWD_4K"] = "1"
        if args.crowd:
            env["GENERALS_CROWD_PROBE"] = "1"
        timing_log = directory / "gpu.log"
        if args.gpu_timings:
            env["GENERALS_GPU_TIMINGS"] = "1"
        with (timing_log.open("wb") if args.gpu_timings else nullcontext()) as log, subprocess.Popen(
            command, stdout=subprocess.DEVNULL, stderr=log, env=env
        ) as process:
            try:
                if args.direct:
                    wait_for(process, lambda: read_status(directory / "status.txt").get("state") == "InGame",
                             90, args.scene)
                elif args.scene:
                    start_skirmish(process, directory, args.scene)
                if args.drive:
                    follow_unit(process, directory)
                if args.crowd:
                    crowd, admission_ms = start_crowd(process, directory, args.warmup, args.nuclear_crowd, args.meadow, args.extreme_crowd, auto=auto_crowd)
                if args.crowd_4k:
                    wait_for(process, lambda: read_status(directory / "status.txt").get("render_size") == "3840x2160",
                             10, "3840x2160 crowd surface")
                states = ("InGame",) if args.scene else MENU
                if log:
                    # Use a separate reader so sampling never seeks the child's output descriptor.
                    offset = timing_log.stat().st_size
                report = sample(process, directory, args.seconds, args.warmup, states, args.memory, args.pan, args.limit, logic_ticks=args.logic_ticks)
                if log:
                    with timing_log.open("rb") as reader:
                        reader.seek(offset)
                        report["gpu_pass_intervals"] = gpu_pass_summary(reader.read().decode(errors="replace").splitlines())
                    if not report["gpu_pass_intervals"]:
                        report["gpu_warning"] = "No GPU timestamps received during sample"
                if args.crowd:
                    report["crowd"] = crowd
                    report["crowd_admission_ms"] = round(admission_ms, 2)
                    if args.extreme_crowd:
                        report["extreme_crowd"] = dict(infantry=1008, tanks=16, armed_missiles=3)
                    report["meadow"] = args.meadow
                    report["nuclear_crowd"] = args.nuclear_crowd or args.extreme_crowd
                report["blades_disabled_requested"] = args.no_blades
                if args.pan:
                    motion = report["displayed_camera_motion"]
                    if not motion or motion["max_step"] == 0:
                        raise RuntimeError("No measured pan. Check debug pointer support and camera settings.")
                    if motion["longest_repeat_run"] >= 5:
                        report["pan_warning"] = "Camera stopped for five or more consecutive frames. Check drag capture."
                    report["order"] = "gpui_pointer right drag"
                report["seed"] = args.seed if seeding else None
                report["direct"] = args.direct
                report["scene"] = args.scene or "Menu"
                report["hud_backend_requested"] = args.hud_backend or "default"
                if args.drive:
                    report["order"] = "move_selected|x=1000|y=0|z=1000"
                if args.capture:
                    capture(process, directory, args.capture)
                    report["capture"] = str(args.capture)
                print(json.dumps(dict(report, requested_limit=args.limit, vsync_requested=not args.no_vsync, surface=args.surface, particles=args.particles), indent=2))
            except Exception:
                if log:
                    print(timing_log.read_text(errors="replace")[-2500:], file=sys.stderr)
                raise
            finally:
                send(directory, "exit")
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.terminate()
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()


if __name__ == "__main__":
    main()
