"""Measure the native shell or a skirmish with an isolated profile and no capture during timing.

Run from GeneralsRust. For comparable optimized runs with symbols on macOS,
use the play profile and the same simulation window for each build.

    cargo build --profile play --locked -p generals_main --bin generals --features gpui-menu,network
    python3 scripts/sample_world_presentation.py --binary target/play/generals --direct --heartland-shield --extreme-crowd --crowd-4k --no-vsync --gpu-timings --end-tick 300 --repeats 2 --verify-digest --require-visible

Direct skirmishes reuse the game process. Each build gets a private profile.
With --baseline the baseline finishes before the candidate takes the same
executable location. Use --cold-start to restart per trial and alternate
builds (ABBA with two repeats), including when comparing old binaries.
Paired runs require a visible window by default. --offscreen-comparison
accepts only runs where every frame used the occluded GPU path. It does
not change window visibility or establish a visible frame rate.
Use --virtual-host --workload march for an offscreen WGPU run without a
desktop window. Both executables in a pair must support --ui gpui-offscreen.
Read gpu_output_fps for submission rate. No display latency is measured.

For a discrete camera latency run under load use --workload march --pan-latency
--settle-ticks 6 --end-tick 210 --require-worker --hud-backend gpui --no-vsync.
The test schedules one right drag every four logic ticks and waits for the
previous drag to be drawn before sending the next. The timer starts on GPUI
input acceptance, excluding control file polling, and ends when the host returns
from rendering the delivered camera change. Queue time is included. The separate
first_response result uses an earlier preview draw when recorded, grouped by
that draw's output. preview_error measures the distance from the delivered
camera in world units, including any shake between frames. Checked pan runs
disable shake in the temporary profile so impact motion cannot be mistaken
for a reversed drag. preview_target_error
compares horizontal map targets. GPU completion and physical display latency
are unmeasured.
Use stationary runs for throughput comparisons because panning changes culling.

The window is 1920x1080 logical pixels. Check render_size in the report for
the actual resolution. --crowd-4k requires a 3840x2160 backing surface.
FPS uses the host's surface frame counter. A native asynchronous submit may
still have one frame pending. This measures throughput, not display scanout.
The runtime counts gaps even if the status poll misses a frame. Occlusion resets
the interval and is reported separately. --crowd uses an instrumented skirmish
fixture and includes the first frames after issuing attack orders. WW3D
measures drawable acquisition, prior-submit waits, command recording and
submission on the CPU. Worker completion is attributed to its own frame.
Older builds use a record estimate from the pre-submit and begin timers.
--gpu-timings samples native GPU timestamps every 17th frame. The same pass
can contain terrain and opaque meshes. Intervals overlap on tile GPUs. The
span covers the first through last measured pass, excluding presentation.
--gpu-phases additionally splits sampled frames at terrain, vegetation,
opaque meshes and shadow stencil. This incurs extra GPU attachment traffic.
Use these intervals for diagnosis only. Measure budgets with --gpu-timings.
The end advance measures how much later the pass finished than all earlier
measured passes in the frame. It is not the saving from removing a pass.
"""
from contextlib import contextmanager, nullcontext
import sys
import argparse
import hashlib
import json
import math
import os
import re
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile
import time


def read_status(path):
    if not path.exists():
        return {}
    fields = dict(line.split("=", 1) for line in path.read_text().splitlines() if "=" in line)
    # A failed loading frame may be the only status the host can publish.
    if fields.get("probe_error"):
        raise RuntimeError(fields["probe_error"])
    required = ("logic_frame", "windowed_presented_frames", "windowed_surface_presents",
                "windowed_occlusion_frames",
                "present_ms", "render_size")
    return fields if all(fields.get(k) for k in required) else {}


MENU = ("Menu", "Shell", "MainMenu")


def send(directory, command):
    with (directory / "control.txt").open("a") as stream:
        stream.write(command + "\n")


def wait_for(process, condition, timeout, description, *, poll_interval=0.05):
    deadline = time.monotonic() + timeout
    while process.poll() is None:
        if result := condition():
            return result
        if time.monotonic() >= deadline:
            raise TimeoutError(f"Timed out waiting for {description}")
        time.sleep(poll_interval)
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


# Admission counts are independent of the game. A failed spawn or order must
# never turn an incomplete scene into an apparent performance improvement.
# Each entry gives infantry, vehicles, attack-move orders and armed missiles.
WORKLOADS = {
    "idle": (10_000, 0, 0, 0),
    "march": (2_000, 0, 2_000, 0),
    "battle": (1_000, 0, 1_000, 0),
    "chain": (1_008, 16, 1_024, 10),
    "forest": (256, 12, 268, 1),
}


def wait_for_crowd(process, directory, warmup, count, workload=None):
    def status():
        return read_status(directory / "status.txt")

    issued = time.monotonic()
    # The host auto-triggers on the exact warmup logic frame via
    # GENERALS_CROWD_AUTO_TRIGGER so repeated runs stay tick-aligned.
    def admission():
        cmd = status().get("last_gameplay_cmd", "")
        return cmd if cmd.startswith("crowd_") else None

    result = wait_for(process, admission, 90 + warmup / 30, "crowd admission (requires GENERALS_CROWD_PROBE)")
    ordered = WORKLOADS[workload][2] if workload else count
    suffix = f":{workload}" if workload else ""
    if result != f"crowd_ready:{count}:{ordered}{suffix}":
        raise RuntimeError(f"Incomplete crowd fixture: {result}")
    return result, (time.monotonic() - issued) * 1000


def request_crowd_digest(process, directory):
    send(directory, "probe_crowd_digest")

    def response():
        cmd = read_status(directory / "status.txt").get("last_gameplay_cmd", "")
        if cmd.startswith("crowd_digest:") or cmd == "crowd_requires_local_skirmish":
            return cmd
        return None

    result = wait_for(process, response, 5, "crowd_digest response")
    if not result.startswith("crowd_digest:"):
        raise RuntimeError(f"Failed to query crowd digest: {result}")
    _, frame, _units, digest = result.split(":", 3)
    return int(frame), digest


def follow_unit(process, directory, *, target=(1000, 1000), measure_ack=False):
    # Host acknowledgements include control-file I/O and status polling. They
    # do not establish when the worker applied the order or a pixel changed.
    observations = {}

    def order(command, expected):
        last_reply = ""

        def acknowledged():
            nonlocal last_reply
            status = read_status(directory / "status.txt")
            last_reply = status.get("last_gameplay_cmd") or last_reply
            return last_reply.startswith(expected)

        issued = time.monotonic_ns()
        send(directory, command)
        try:
            wait_for(process, acknowledged, 10, expected,
                     poll_interval=0.003 if measure_ack else 0.05)
        except TimeoutError as error:
            raise TimeoutError(f"{error}, last host reply was {last_reply!r}") from error
        if measure_ack:
            observations[command.partition("|")[0]] = (time.monotonic_ns() - issued) / 1e6

    order("select_local_unit", "select_ok:")
    order("camera_track", "camera_track_ok")
    x, z = target
    order(f"move_selected|x={x}|y=0|z={z}", "move_ok:")
    if measure_ack:
        return observations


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


def render_frame_number(status):
    match = re.search(r"\bframe=(\d+)", status.get("render_frame_stats", ""))
    return int(match[1]) if match else None


def verify_frozen_capture(process, directory, destination, tick):
    """Check three independent readbacks after timing, across multiple jitter cycles."""
    def current_frame():
        status = read_status(directory / "status.txt")
        if not status:
            return None
        if status["logic_frame"] != str(tick):
            raise RuntimeError(f"Expected frozen tick {tick}, got {status['logic_frame']}")
        return render_frame_number(status)

    def after(frame):
        def ready():
            value = current_frame()
            return value if value is not None and value >= frame else None

        return wait_for(process, ready, 20, f"render frame {frame} at frozen tick {tick}", poll_interval=0.01)

    frames = []
    first = None
    previous = after(1)
    for index, delay in enumerate((10, 22, 22)):
        frames.append(after(previous + delay))
        path = directory / f"redraw-{index}.png" if index else destination
        capture(process, directory, path)
        previous = after(frames[-1] + 1)
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        if first is None:
            first = digest
        elif digest != first:
            # The disposable host profile is deleted on exit. Preserve both
            # sides for pixel inspection without replacing an earlier failure.
            with tempfile.NamedTemporaryFile(dir=destination.parent, prefix=f"{destination.stem}-draw-{frames[-1]}-",
                                             suffix=".png", delete=False) as mismatch:
                with path.open("rb") as source:
                    shutil.copyfileobj(source, mismatch)
            raise RuntimeError(f"Frozen tick {tick} changed between draws {frames[0]} and {frames[-1]} "
                               f"({first} vs {digest}). Compare {destination} with {mismatch.name}")
    return {"logic_frame": tick, "request_frames": frames, "png_sha256": first}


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


def check_drag_motion(motion, require_worker):
    """A changing target alone can hide a stale displayed view between ticks."""
    if not motion or motion["max_step"] == 0:
        raise RuntimeError("No measured pan. Check debug pointer support and camera settings.")
    if motion["longest_repeat_run"] >= 5:
        # Isolated repeats around a direction reversal can be normal. A
        # stationary median during this continuous gesture is a regression.
        if require_worker and motion["median_step"] == 0:
            raise RuntimeError("Camera stalled for most of the worker drag")
        return "Camera stopped for five or more consecutive frames. Check drag capture."
    return None


def worker_times(first, last):
    """Subtract endpoint histograms so repeated host polls never double count."""
    if not first.get("worker_tick_ms") or not last.get("worker_tick_ms"):
        return {}
    start, end = (json.loads(row["worker_tick_ms"]) for row in (first, last))
    counts = [b - a for a, b in zip(start, end, strict=True)]
    total = sum(counts)
    if total <= 0 or min(counts) < 0:
        return {}
    seen = 0
    for ms, count in enumerate(counts):
        seen += count
        if seen * 100 >= 99 * total:
            return {"worker_timed_steps": total, "worker_step_p99_ms_upper": ms if ms < 101 else None,
                    "worker_steps_over_25ms": sum(counts[26:])}


def rendered_window(first, last):
    """Draws include occluded frames and may lead the published simulation."""
    if not all("rendered_tick" in row for row in (first, last)):
        # Older hosts and windows that start before the first world draw.
        return {}
    epoch = int(first["rendered_epoch"])
    if epoch != int(last["rendered_epoch"]):
        raise RuntimeError("Rendered world changed during sampling")
    ticks = [int(row["rendered_tick"]) for row in (first, last)]
    fresh = int(last["rendered_world_steps"]) - int(first["rendered_world_steps"])
    skipped = int(last["skipped_rendered_steps"]) - int(first["skipped_rendered_steps"])
    if fresh < 0 or skipped < 0 or ticks[1] - ticks[0] != fresh + skipped:
        raise RuntimeError("Inconsistent rendered tick counters")
    return {
        "rendered_epoch": epoch,
        "rendered_ticks": ticks,
        "rendered_ticks_aligned": ticks == [int(row["logic_frame"]) for row in (first, last)],
        "skipped_rendered_steps": skipped,
    }


class SurfaceWindow:
    """Match first-draw endpoints to the measured simulation tick IDs."""

    def __init__(self, start, end):
        self.start = start
        self.end = end
        self.first = self.last = None

    def observe(self, row, now):
        if "surface_tick" not in row or self.end is None:
            return
        tick = int(row["surface_tick"])
        if tick < self.start or self.complete():
            return
        if self.last:
            previous = self.last[0]
            if row["surface_epoch"] != previous["surface_epoch"] or tick < int(previous["surface_tick"]):
                raise RuntimeError("Surface world changed or moved backwards")
            if tick == int(previous["surface_tick"]):
                return
        self.last = (row, now)
        if self.first is None:
            self.first = self.last

    def complete(self):
        return self.last is not None and int(self.last[0]["surface_tick"]) >= self.end

    def metrics(self):
        if not self.first:
            return {}
        first, start = self.first
        last, finish = self.last

        def delta(field):
            return int(last[field]) - int(first[field])

        def reversals(counter):
            # Match the first-draw clock. Only old builds need live counters.
            for prefix in ("surface_first_", "surface_"):
                field = prefix + counter
                if field in first and field in last:
                    return delta(field)
            return None

        count = delta("surface_world_steps")
        nanos = delta("surface_step_ns")
        # Pair counts with their own clock. Older builds only expose live
        # counters, so use the polling interval for those comparisons.
        exact = all("surface_first_presents" in row for row in (first, last))
        prefix = "surface_first_" if exact else "surface_"
        seconds = nanos / 1e9 if exact else finish - start
        delivery = {}
        if seconds > 0 and (exact or "windowed_surface_presents" in first):
            presents = delta("surface_first_presents" if exact else "windowed_surface_presents")
            delivery = {
                "fps": presents / seconds,
                "surface_fps_source": "first_draw" if exact else "poll",
                "surface_gaps": {
                    key.replace(prefix, "surface_", 1): delta(key)
                    for key in first if key.startswith(prefix + "gap_over_") and key in last
                },
            }
        return {
            **delivery,
            "surface_ticks": [int(r["surface_tick"]) for r in (first, last)],
            "surface_seconds": finish - start,
            "fresh_surface_steps": count,
            "skipped_surface_steps": delta("skipped_surface_steps"),
            "fresh_surface_hz": count / (finish - start) if finish > start else None,
            "surface_timestamp_hz": count * 1e9 / nanos if nanos > 0 else None,
            "surface_occlusions": delta("surface_first_occlusions" if exact else "windowed_occlusion_frames"),
            "surface_rollbacks": reversals("rollbacks"),
            "surface_blend_rollbacks": reversals("blend_rollbacks"),
        }


FRAME_STAGES = ("prior_submit_wait_ms", "acquire_ms", "command_record_ms")
SUBMIT_STAGES = ("submit_queued_ms", "encoder_finish_ms", "queue_submit_ms", "surface_present_ms")


def frame_timings(status, submissions):
    """Extract CPU timings without attaching a worker's results to the next frame."""
    counters = dict(field.split("=", 1) for field in
                    status.get("render_frame_stats", "").split() if "=" in field)

    def durations(keys):
        return {key: int(counters[name]) / 1000 for key in keys
                if (name := key.removesuffix("_ms") + "_us") in counters}

    status.update(durations(FRAME_STAGES))
    if "command_record_ms" not in status and "record_us" in counters and "begin_frame_ms" in status:
        status["record_estimate_ms"] = max(
            0., int(counters["record_us"]) / 1000 - float(status["begin_frame_ms"]))
    if "submit_frame" in counters:
        # Status can be published on either side of the resource fence.
        # A single submission may therefore appear in two status snapshots.
        submissions[int(counters["submit_frame"])] = durations(SUBMIT_STAGES)
    return counters


# Unique logical pointer coordinates identify a missing, merged or stale
# event without adding diagnostic IDs to gameplay commands.
PAN_STEPS = tuple((920 if i % 2 else 780) + i for i in range(40))


def pan_ready(reader, index):
    # A late worker publication may cross two scheduled inputs. Never send
    # the second while the first is still queued or waiting for a draw.
    if index == 0:
        return True
    expected = f"pan_draw x={PAN_STEPS[index - 1]} ".encode()
    while True:
        start = reader.tell()
        line = reader.readline()
        if not line.endswith(b"\n"):
            reader.seek(start)
            return False
        if expected in line:
            return True


def check_pan_segment(segment, epoch):
    if len(segment) < 2:
        raise RuntimeError("Pan acknowledgement reused the previous draw")
    start = segment[0][2]
    end = segment[-1][2]
    distance = math.dist(start, end)
    if distance <= 0.001:
        raise RuntimeError("No horizontal travel between confirmed pan positions")
    dx, dz = ((b - a) / distance for a, b in zip(start, end))
    peak = 0.
    for previous, (draw, world, (x, z)) in zip(segment, segment[1:]):
        if draw != previous[0] + 1 or world != epoch or previous[1] != epoch:
            raise RuntimeError(f"Missing consecutive pan scene at draw {draw}")
        progress = (x - start[0]) * dx + (z - start[1]) * dz
        if progress < peak - 0.001:
            raise RuntimeError(f"Pan camera reversed by {peak - progress:.4f} at draw {draw}")
        peak = max(peak, progress)


def check_pan_draws(lines):
    """Check every submitted view between two confirmed drag positions.

    pan_ready permits just one new input per interval. The script alternates
    direction at each acknowledgement, but a preview must never roll back
    while the worker catches up. Ignore camera height over uneven terrain.
    """
    segment = []
    acknowledgements = pairs = 0
    for line in lines:
        _, scene, record = line.partition("presentation_clock] scene ")
        if scene:
            row = dict(field.split("=", 1) for field in record.split())
            x, _, z = map(float, row["eye"].split(","))
            draw = int(row["draw"])
            if not math.isfinite(x) or not math.isfinite(z):
                raise RuntimeError(f"Invalid pan eye at draw {draw}")
            segment.append((draw, row["epoch"], (x, z)))
        elif "pan_draw x=" in line:
            epoch = dict(field.split("=", 1) for field in line.split("pan_draw ", 1)[1].split())["epoch"]
            if not segment or segment[-1][1] != epoch:
                raise RuntimeError("Pan acknowledgement has no matching scene")
            if acknowledgements:
                check_pan_segment(segment, epoch)
                pairs += len(segment) - 1
            acknowledgements += 1
            segment = segment[-1:]
    if acknowledgements < 2:
        raise RuntimeError("Missing confirmed pan interval")
    return {"intervals": acknowledgements - 1, "adjacent_frames": pairs}


def pan_latency_report(lines):
    """Group delivery and first response separately if the output changes mid-drag."""
    rows = []
    outputs = ("Surface", "OcclusionFallback", "Offscreen")
    first = {output: [] for output in outputs}
    errors = {output: [] for output in outputs}
    target_errors = {output: [] for output in outputs}
    preview_fields = {"preview_us", "preview_output", "preview_error", "preview_target_error"}
    dragging = False
    for line in lines:
        if "gpui_pointer|right_down|" in line:
            dragging = True
        if dragging and "WM_KILLFOCUS:" in line and len(rows) < len(PAN_STEPS):
            raise RuntimeError(f"Window lost focus during drag after {len(rows)} confirmed draws")
        if "pan_draw " not in line:
            continue
        tokens = line.split("pan_draw ", 1)[1].split()
        try:
            fields = dict(item.split("=", 1) for item in tokens)
            x, epoch = int(fields["x"]), int(fields["epoch"])
            queue, total = int(fields["queue_us"]), int(fields["total_us"])
            output = fields["output"]
            if len(tokens) != len(fields) or not 0 <= queue <= total or output not in outputs:
                raise ValueError("invalid delivery")
            if preview_fields.intersection(fields):
                preview = int(fields["preview_us"])
                kind = fields["preview_output"]
                error = float(fields["preview_error"])
                if not 0 <= preview <= queue or kind not in outputs or not math.isfinite(error) or error < 0:
                    raise ValueError("invalid preview")
                target_error = float(fields["preview_target_error"])
                if not math.isfinite(target_error) or target_error < 0:
                    raise ValueError("invalid preview target")
                target_errors[kind].append(target_error)
                errors[kind].append(error)
                first[kind].append(preview / 1000)
            else:
                first[output].append(total / 1000)
        except (KeyError, ValueError, OverflowError) as exc:
            raise RuntimeError(f"Invalid pan timing: {line}") from exc
        rows.append((x, epoch, output, queue, total))
    observed = tuple(row[0] for row in rows)
    if observed != PAN_STEPS or len({row[1] for row in rows}) != 1:
        raise RuntimeError(f"Expected {len(PAN_STEPS)} ordered pan draws in one match, got {observed}")
    report = {"first_response": {}}
    for output in outputs:
        if first[output]:
            report["first_response"][output] = {
                "accept_to_draw_ms": metric_stats(first[output]),
                "preview_count": len(errors[output]),
                "preview_error": metric_stats(errors[output], digits=9),
                "preview_target_error": metric_stats(target_errors[output], digits=9),
            }
        samples = [(q, t) for _, _, kind, q, t in rows if kind == output]
        if samples:
            report[output] = {
                "queue_ms": metric_stats([q / 1000 for q, _ in samples]),
                "delivery_to_draw_ms": metric_stats([(t - q) / 1000 for q, t in samples]),
                "accept_to_draw_ms": metric_stats([t / 1000 for _, t in samples]),
            }
    return report


def sample(process, directory, seconds, warmup, states=MENU, memory=False, pan=False, limit=60,
           end_tick=None, require_visible=False, pan_reader=None, virtual_host=False):
    pan_index = 0
    surface = SurfaceWindow(warmup, end_tick)
    worker_peaks = {}
    deadline = time.monotonic() + 90 + warmup / 30
    first = None
    camera_change_tick = None
    last = None
    elapsed = 0.
    timings = []
    by_tick = {"advanced": [], "unchanged": []}
    worst = {}
    host_peaks = {}
    allocation_peaks = {}
    submissions = {}
    # Snapshot construction is nested in publication. Like GPU intervals,
    # these measure where time goes and must not all be added together.
    update_stages = ("worker_logic_ms", "worker_pose_ms", "host_fixed_logic_ms", "host_submit_wait_ms", "host_publish_frame_ms", "host_snapshot_build_ms",
                     "host_client_shell_ms", "host_hud_and_post_update_ms")
    stages = {key: [] for key in ("host_update_ms", *update_stages, "host_render_ms", "status_build_ms", "present_collect_ms",
                                  "present_terrain_ms", "present_forward_ms",
                                  "begin_frame_ms", "finish_frame_ms", "record_estimate_ms", *FRAME_STAGES)}
    # Match the same phase of a battle even if two runs advance at different
    # rates. Each row contains only simultaneous samples from a single frame.
    windows = {}
    window_bounds = {}
    draw_gaps = []
    draws = []
    positions = []
    samples = []
    crowd_digests = {}
    next_sample = 0.
    while process.poll() is None:
        status = read_status(directory / "status.txt")
        now = time.monotonic()
        if now > deadline:
            raise TimeoutError("No advancing presentation. Check the host and content paths.")
        if first and status.get("state") and status["state"] not in states:
            raise RuntimeError("The game left the measured scene")
        if status.get("state") in states:
            if virtual_host:
                # Check cumulative counters, including any presents before warmup.
                if status.get("virtual_host") != "1":
                    raise RuntimeError("Missing virtual_host=1 from the offscreen host")
                if (int(status["windowed_surface_presents"]) != 0
                        or int(status["windowed_occlusion_frames"]) != int(status["windowed_presented_frames"])):
                    raise RuntimeError("Virtual host requires exclusively offscreen GPU output")
            tick = int(status["logic_frame"])
            surface.observe(status, now)
            if first is None and tick >= warmup:
                period = float(status.get("present_period_ms", 0))
                if not math.isclose(period, 1000 / limit, abs_tol=0.001):
                    raise RuntimeError(f"Expected {limit} Hz cap, host reported {period} ms")
                first = status
                if pan or pan_reader is not None:
                    send(directory, "gpui_pointer|right_down|860|420")
                start = now
                deadline = start + seconds + 5
            if first and (not last or status["windowed_presented_frames"] != last["windowed_presented_frames"]):
                if status["render_size"] != first["render_size"] or (last and tick < int(last["logic_frame"])):
                    raise RuntimeError("Resolution or simulation clock changed during sampling")
                # An occluded host still produces GPU frames but does not present
                # them. Mixing both paths biases frame rate and gap statistics.
                if require_visible and int(status["windowed_occlusion_frames"]) > int(first["windowed_occlusion_frames"]):
                    raise RuntimeError(f"Occlusion fallback at tick {tick}. Keep the game visible during measurement.")
                timings.append(float(status["present_ms"]))
                if raw := status.get("worker_sample"):
                    step = json.loads(raw)
                    if warmup < step["tick"] and (end_tick is None or step["tick"] <= end_tick):
                        second = (step["tick"] - warmup - 1) // 30
                        cost = step["logic_ms"] + step["pose_ms"]
                        if cost > worker_peaks.get(second, {}).get("total_ms", -1):
                            worker_peaks[second] = {**step, "total_ms": cost}
                if "forward_draw_calls" in status:
                    draws.append(int(status["forward_draw_calls"]))
                counters = frame_timings(status, submissions)
                # The host retains the last fixed-step timers on interpolated frames.
                # Only count them on observed advances without skipped presents.
                adjacent = last and int(status["windowed_presented_frames"]) == int(last["windowed_presented_frames"]) + 1
                # Attribute only observed counter jumps. A slow poll may
                # cover multiple draws, so report the bracket and its count
                # instead of inventing which intermediate poses were lost.
                if last and status.get("skipped_rendered_steps") != last.get("skipped_rendered_steps"):
                    interval = rendered_window(last, status)
                    if interval.get("skipped_rendered_steps"):
                        draw_gaps.append({
                            "rendered_ticks": interval["rendered_ticks"],
                            "skipped": interval["skipped_rendered_steps"],
                            "output_frames": [int(row["windowed_presented_frames"]) for row in (last, status)],
                        })
                advanced = adjacent and tick > int(last["logic_frame"])
                if not advanced:
                    for key in update_stages:
                        status.pop(key, None)
                if adjacent and "host_update_ms" in status:
                    by_tick["advanced" if advanced else "unchanged"].append(float(status["host_update_ms"]))
                for key, values in stages.items():
                    if key in status:
                        values.append(float(status[key]))
                window = (tick - int(first["logic_frame"])) // 30
                point = (now, int(status["windowed_surface_presents"]),
                         int(status["windowed_presented_frames"]))
                window_bounds.setdefault(window, [point, point])[1] = point
                row = {key: float(status[key]) for key in (*stages, "present_ms", "forward_draw_calls")
                       if key in status}
                windows.setdefault(window, []).append(row)
                # Preserve one real frame per battle second. Only the sequential
                # host phases add together. Publication contains snapshot work
                # and GPU execution can overlap the CPU.
                sample_row = {"tick": tick, "frame": int(status["windowed_presented_frames"]),
                              **row, **{k: int(v) for k, v in counters.items() if k.startswith("created_")}}
                # A burst of allocations can precede the slowest present.
                # Keep the actual frame and timings for each independent peak.
                for key in ("created_buffers", "created_buffer_bytes", "created_textures",
                            "created_samplers", "created_bind_groups", "created_pipelines"):
                    if sample_row.get(key, 0) > allocation_peaks.get((window, key), {}).get(key, 0):
                        allocation_peaks[window, key] = sample_row
                if "host_update_ms" in row and "host_render_ms" in row:
                    cost = row["host_update_ms"] + row["host_render_ms"]
                    if cost > host_peaks.get(window, {}).get("host_ms", -1):
                        host_peaks[window] = {"start_tick": int(first["logic_frame"]) + window * 30,
                                              "host_ms": round(cost, 3), **sample_row}
                for key in ("host_update_ms", *update_stages, "host_render_ms", *FRAME_STAGES,
                            "record_estimate_ms", "begin_frame_ms", "finish_frame_ms"):
                    if key in row and row[key] > worst.get(key, {}).get(key, -1):
                        worst[key] = sample_row
                if camera := status.get("displayed_camera_pos"):
                    positions.append((int(status["windowed_presented_frames"]),
                                      tuple(map(float, camera.split(",")))))
                if (digest := status.get("crowd_digest")) and (digest_frame := status.get("crowd_digest_frame")):
                    tick_key = int(digest_frame)
                    previous = crowd_digests.get(tick_key)
                    if previous is not None and previous != digest:
                        raise RuntimeError(
                            f"Intra-run crowd_digest mismatch at tick {tick_key}: {previous} vs {digest}"
                        )
                    crowd_digests[tick_key] = digest
                if camera_change_tick is None and status.get("camera_target") != first.get("camera_target"):
                    camera_change_tick = tick
                last = status
                elapsed = now - start
                done = elapsed >= seconds if end_tick is None else tick >= end_tick
                if not done and elapsed >= seconds:
                    raise TimeoutError(f"Reached tick {tick}, expected {end_tick} within {seconds}s")
                if elapsed >= next_sample or done:
                    point = {"seconds": round(elapsed, 2), "tick": tick,
                             "camera": status.get("camera_target"),
                             "selected_count": status.get("selected_count"),
                             "local_mobile_units": status.get("local_mobile_units"),
                             "objects": status.get("presentation_object_count")}
                    if memory:
                        point["resident_mib"] = resident_mib(process.pid)
                    samples.append(point)
                    next_sample = elapsed + 5.
                if done:
                    if pan or pan_reader is not None:
                        x = PAN_STEPS[pan_index - 1] if pan_index else 860
                        send(directory, f"gpui_pointer|right_up|{x}|420")
                    break
            if (first and pan_reader is not None and pan_index < len(PAN_STEPS)
                    and tick >= warmup + (pan_index + 1) * 4 and pan_ready(pan_reader, pan_index)):
                send(directory, f"gpui_pointer|right_drag|{PAN_STEPS[pan_index]}|420")
                pan_index += 1
            if first and pan:
                # Drive input independently of status publication. Sampling
                # once per output frame can starve the next drag on a late poll.
                phase = math.tau * (now - start) / seconds * max(1, round(seconds / 3))
                x, y = 860 + 144 * math.sin(phase), 420 + 60 * math.sin(2 * phase)
                send(directory, f"gpui_pointer|right_drag|{x:.3f}|{y:.3f}")
        time.sleep(0.003 if first and (pan or limit > 60) else 0.008)
    else:
        raise RuntimeError(f"Game exited during measurement ({process.returncode})")

    # Wait at the normal sampling cadence before computing statistics.
    # An obscured window has no final visible draw to wait for. Keep the
    # worker interval in that case and let the delivery gate reject it.
    if surface.first and not surface.complete() and last["windowed_occlusion_frames"] == first["windowed_occlusion_frames"]:
        until = time.monotonic() + 2
        while not surface.complete() and process.poll() is None:
            row = read_status(directory / "status.txt")
            now = time.monotonic()
            if now >= until:
                raise TimeoutError(f"Timed out waiting for surface tick {end_tick}")
            if row and row["windowed_occlusion_frames"] != first["windowed_occlusion_frames"]:
                break
            surface.observe(row, now)
            if not surface.complete():
                time.sleep(0.003)

    def delta(key):
        if key in first and key in last:
            return int(last[key]) - int(first[key])
        return None

    def rate(key):
        return (int(last[key]) - int(first[key])) / elapsed

    if len(timings) < 2 or rate("logic_frame") <= 0:
        raise RuntimeError("Insufficient samples or stalled simulation")
    if virtual_host:
        if rate("windowed_occlusion_frames") <= 0:
            raise RuntimeError("No offscreen GPU submissions during measurement")
    elif rate("windowed_occlusion_frames") > 0:
        print("Warning: occlusion fallback during measurement. Surface FPS and gap counts "
              "do not represent continuous visible play.", file=sys.stderr)

    # Keep end-of-frame samples separate from host peaks. Queueing and
    # presentation can finish after the next logic update has begun.
    for frame, durations in submissions.items():
        for key, duration in durations.items():
            stages.setdefault(key, []).append(duration)
            if duration > worst.get(key, {}).get(key, -1):
                worst[key] = {"submit_frame": frame, **durations}

    def window_rates(window):
        (start, surface, gpu), (end, last_surface, last_gpu) = window_bounds[window]
        dt = end - start
        return {
            "surface_fps": round((last_surface - surface) / dt, 2) if dt > 0 else None,
            "gpu_output_fps": round((last_gpu - gpu) / dt, 2) if dt > 0 else None,
        }

    # Independent check based on the first surface draw of each new tick.
    # Keep the wall-clock rate too, including any time the host stalled.
    surface_ns = delta("surface_step_ns")
    surface_steps = delta("surface_world_steps")
    result = {
        "virtual_host": virtual_host,
        "render_size": first["render_size"],
        "seconds": elapsed,
        "ticks": [int(s["logic_frame"]) for s in (first, last)],
        "worker_window_fps": rate("windowed_surface_presents"),
        "fps": rate("windowed_surface_presents"),
        # The host counts submissions. A timestamp arrives later, on GPU completion.
        "gpu_output_fps": rate("windowed_presented_frames"),
        "render_frames": [render_frame_number(row) for row in (first, last)],
        **worker_times(first, last),
        "worker_ticks": (int(last["worker_ticks"]) - int(first["worker_ticks"])
                         if "worker_ticks" in first and "worker_ticks" in last else None),
        "occlusion_fps": rate("windowed_occlusion_frames"),
        "surface_gaps": {
            key: int(last[key]) - int(first[key])
            for key in first if key.startswith("surface_gap_over_") and key in last
        } if rate("windowed_surface_presents") > 0 else None,
        "displayed_camera_motion": camera_motion(positions),
        "camera_targets": [s.get("camera_target") for s in (first, last)],
        "camera_change_tick": camera_change_tick,
        "logic_hz": rate("logic_frame"),
        "fresh_world_hz": rate("rendered_world_steps") if "rendered_world_steps" in first and "rendered_world_steps" in last else None,
        "fresh_world_steps": delta("rendered_world_steps"),
        **rendered_window(first, last),
        **({"rendered_gaps": draw_gaps} if "rendered_tick" in first and "rendered_tick" in last else {}),
        "fresh_surface_hz": rate("surface_world_steps") if delta("surface_world_steps") is not None else None,
        "worker_period_ns": int(last.get("worker_period_ns", 0)),
        "fresh_surface_steps": surface_steps,
        "surface_rollbacks": delta("surface_rollbacks"),
        "surface_blend_rollbacks": delta("surface_blend_rollbacks"),
        "skipped_surface_steps": delta("skipped_surface_steps"),
        "surface_timestamp_hz": (surface_steps * 1e9 / surface_ns
                                 if surface_steps is not None and surface_ns and surface_ns > 0 else None),
        "retained_motion_steps": delta("retained_motion_steps"),
        "retained_mesh_updates": delta("retained_mesh_updates"),
        "status_samples": len(timings),
        "submission_samples": len(submissions),
        "frame_budget_ms": period,
        "sampled_present_over_budget": sum(t > 1000 / limit for t in timings),
        "forward_draw_calls": {
            "min": min(draws), "median": statistics.median(draws), "max": max(draws)
        } if draws else None,
        "slowest_stage_samples": worst,
        "peak_host_by_logic_second": list(host_peaks.values()),
        "peak_allocation_samples": sorted(
            {row["frame"]: row for row in allocation_peaks.values()}.values(),
            key=lambda row: row["frame"]),
        "median_by_logic_second": [
            {"start_tick": int(first["logic_frame"]) + 30 * window, "samples": len(rows),
             **window_rates(window),
             **{key: round(statistics.median(row[key] for row in rows if key in row), 3)
                for key in sorted(set().union(*rows))}}
            for window, rows in windows.items()
        ],
        "host_update_by_logic_tick": {
            key: {"count": len(values), "median_ms": statistics.median(values),
                  "p95_ms": statistics.quantiles(values, n=20, method="inclusive")[-1]}
            for key, values in by_tick.items() if len(values) >= 2
        },
        "sampled_stages_median_ms": {
            key: statistics.median(values) for key, values in stages.items() if values
        },
        "sampled_stages_p95_ms": {
            key: statistics.quantiles(values, n=20, method="inclusive")[-1]
            for key, values in stages.items() if len(values) >= 2
        },
        "samples": samples,
        "sampled_present_ms_median": statistics.median(timings),
        "sampled_present_ms_p99": statistics.quantiles(timings, n=100, method="inclusive")[-1],
        "sampled_present_ms_p95": statistics.quantiles(timings, n=20, method="inclusive")[-1],
    }
    host_updates = stages["host_update_ms"]
    if host_updates:
        result["sampled_host_update_ms_median"] = statistics.median(host_updates)
        if len(host_updates) >= 2:
            result["sampled_host_update_ms_p95"] = statistics.quantiles(host_updates, n=20, method="inclusive")[-1]
            result["sampled_host_update_ms_p99"] = statistics.quantiles(host_updates, n=100, method="inclusive")[-1]
    if not result["occlusion_fps"]:
        result.update(surface.metrics())
    if worker_peaks:
        result["sampled_worker_peaks"] = list(worker_peaks.values())
    if crowd_digests:
        result["crowd_digests"] = {str(k): v for k, v in sorted(crowd_digests.items())}
    return result


def follow_projection(rows, render_size):
    """Measure the tracked root in output pixels, relative to the screen centre."""
    if not re.fullmatch(r"[1-9][0-9]*x[1-9][0-9]*", render_size or ""):
        raise RuntimeError(f"Invalid follow projection extent: {render_size}")
    width, height = map(int, render_size.split("x"))
    steps = ([], [])
    reversals = [0, 0]
    previous = None
    observed = 0
    for row in rows:
        draw = int(row["draw"])
        try:
            source, ndc = row["tracked_id"], row["tracked_ndc"]
            if source != "none" and not (source.isdecimal() and int(source) <= 0xffffffff):
                raise ValueError
            if ndc == "none":
                previous = None
                continue
            x, y = map(float, ndc.split(","))
            point = x * width / 2, y * height / 2
            if source == "none" or not all(map(math.isfinite, point)):
                raise ValueError
        except (ValueError, KeyError) as error:
            raise RuntimeError(f"Invalid follow projection on draw {draw}: {row}") from error
        observed += 1
        key = row["epoch"], source
        if previous is None or previous[:2] != (key, draw - 1):
            direction = [None, None]
            turn = [None, None]
        else:
            for axis, (a, b) in enumerate(zip(previous[2], point)):
                delta = b - a
                steps[axis].append(abs(delta))
                if abs(delta) < 1.:
                    continue
                # A crest may change direction once. A second switch within
                # three draws is a visible out-and-back, even across a hold.
                last = direction[axis]
                if last and draw - last[0] <= 3 and last[1] * delta < 0:
                    reversals[axis] += 1
                    if turn[axis] is not None and draw - turn[axis] <= 3:
                        raise RuntimeError(
                            f"Follow projection reversed on {'xy'[axis]} for unit {source} "
                            f"at draws {turn[axis]} and {draw} (tick {row['tick']}, "
                            f"worker={row['worker']}, steps {last[1]:.3f}, {delta:.3f} px)")
                    turn[axis] = draw
                direction[axis] = draw, delta
        previous = key, draw, point
    adjacent = len(steps[0])
    # The same missing-data fraction as the follow stall gate must not
    # silently turn a long drive into a handful of usable samples.
    pairs = len(rows) - 1
    if not adjacent or (len(rows) >= 12 and (adjacent < 10 or (pairs - adjacent) * 4 >= pairs)):
        raise RuntimeError(f"Missing consecutive follow projections: {adjacent} pairs in {len(rows)} draws")
    return dict(draws=len(rows), projected_draws=observed, adjacent_frames=adjacent,
                x_step_px=metric_stats(steps[0]), y_step_px=metric_stats(steps[1]),
                x_reversals=reversals[0], y_reversals=reversals[1])


def check_surface_flips(scenes, flips):
    """Join a private host's single WW3D stream at the return from present.

    A synchronous flip precedes its scene log. Metal can log it afterwards.
    The host fences one outstanding frame before beginning the next. Input
    can stop at either edge of a frame, so compare the common scene interval.
    This measures API order, not scanout or GPU completion.
    """
    if not scenes:
        return dict(surface_flips=None, pending_surface_frame=None)
    if any(a[0] >= b[0] for a, b in zip(scenes, scenes[1:])):
        raise RuntimeError("Surface trace has repeated or reversed engine frame IDs")
    expected = [frame for frame, visible in scenes if visible]
    observed = [frame for frame in flips if scenes[0][0] <= frame <= scenes[-1][0]]
    pending = None
    if scenes[-1][1] and len(expected) == len(observed) + 1:
        pending = expected.pop()
    if expected != observed:
        i = next((i for i, (a, b) in enumerate(zip(expected, observed)) if a != b),
                 min(len(expected), len(observed)))
        raise RuntimeError(f"Surface present mismatch at {i}: expected {expected[i:i+3]}, got {observed[i:i+3]}")
    return dict(surface_flips=len(observed), pending_surface_frame=pending)


def check_presentation(lines, start_tick, follow=False, *, check_motion=False, render_size=None):
    """Check consecutive draws, including repeats while the worker owns the next tick."""
    previous = None
    draws = repeats = wraps = busy = 0
    frozen = reversals = 0
    last_eye = last_move = None
    travel = []
    tracked = []
    travel_draws = 0
    dock_keys, actions, shortcuts = set(), set(), set()
    history = []
    scenes, flips = [], []
    checked = 0
    for line in lines:
        _, marker, record = line.partition("presentation_clock] ")
        if not marker:
            continue
        component, *fields = record.split()
        row = dict(field.split("=", 1) for field in fields)
        if component == "flip":
            flips.append(int(row["frame"]))
            continue
        tick = int(row["tick"])
        if tick < start_tick:
            if component == "scene" and previous and previous[0] == row["epoch"]:
                raise RuntimeError(f"Displayed pose moved backward below warmup on draw {row['draw']}")
            continue
        if component == "dock":
            dock_keys.add(int(row["keys"]))
        elif component == "groups":
            actions.add(int(row["actions"]))
        elif component == "hud":
            shortcuts.add(int(row["shortcuts"]))
        elif component == "scene":
            if "surface" in row:
                scenes.append((int(row["frame"]), row["surface"] == "true"))
            draws += 1
            busy += row["worker"] == "true"
            pose = tick + float(row["blend"])
            deadline = tick + float(row["scheduled"])
            if previous and previous[0] == row["epoch"]:
                _, old_tick, old_pose, old_deadline = previous
                if tick < old_tick or pose < old_pose:
                    raise RuntimeError(f"Displayed pose moved backward on draw {row['draw']}: {old_pose} -> {pose}")
                repeats += tick == old_tick
                frozen += pose == old_pose
                wraps += deadline < old_deadline
            else:
                last_eye = last_move = None
                if travel:
                    # Don't compare the end of one world to the start of another.
                    travel_draws += 1
            # A monotone clock can still drive the wrong camera segment.
            # Use the actual submitted eye, including retained draws that
            # arrive too quickly for the status-file sampler to observe.
            eye = tuple(map(float, row["eye"].split(","))) if "eye" in row else None
            # The Lone Eagle dozer is moving steadily during this part of
            # the follow fixture. Exclude order admission and arrival. Use
            # scene records, as status polling can miss every other draw.
            driving = check_motion and 40 <= tick <= 240
            if driving:
                tracked.append(row)
                travel_draws += 1
                if eye:
                    travel.append((travel_draws, eye))
            # A held pose is not a new direction. Keep the last real step
            # through repeated draws, but never bridge a missing eye or epoch.
            move = last_move if eye and last_eye else None
            if eye and last_eye and math.dist(eye, last_eye) > 0.001:
                move = tuple(b - a for a, b in zip(last_eye, eye))
                if last_move and sum(a * b for a, b in zip(move, last_move)) < 0:
                    reversals += 1
                    if driving and len(travel) >= 3:
                        raise RuntimeError(f"Follow camera reversed on draw {row['draw']}")
            last_eye, last_move = eye, move
            previous = row["epoch"], tick, pose, deadline
            # Look for an isolated gap at a fixed camera. Requiring eligibility
            # on all three draws excludes deaths, garrisons and fog transitions.
            if "owners" in row and "eligible" in row:
                ids = lambda name: {int(i) for i in row[name].split(",") if i}
                view = row["epoch"], row.get("eye")
                if history and history[-1][0] != view:
                    history.clear()
                history.append((view, ids("eligible"), ids("owners"), int(row["terrain"]), row["draw"]))
                if len(history) == 3:
                    a, b, c = history
                    stable = a[1] & b[1] & c[1] & a[2] & c[2]
                    checked += len(stable)
                    if missing := stable - b[2]:
                        raise RuntimeError(f"Unit meshes disappeared on draw {b[4]}: {sorted(missing)}")
                    if a[3] and not b[3] and c[3]:
                        raise RuntimeError(f"Terrain disappeared on draw {b[4]}")
                    history.pop(0)
            else:
                history.clear()
    if draws < 2:
        raise RuntimeError("Missing consecutive presentation_clock scene records")
    # The Lone Eagle follow fixture keeps a single friendly unit selected,
    # without changing the dock, assigning a group or using its satellite.
    if follow and not (dock_keys or actions or shortcuts):
        raise RuntimeError("No follow HUD draws recorded. Keep the window visible for the HUD check "
                           "or use --check-scene-clock for an unattended scene-only run.")
    if follow and (len(dock_keys) != 1 or 0 in dock_keys or not actions or 0 in actions
                   or not shortcuts or 0 in shortcuts):
        raise RuntimeError(f"Unstable follow HUD: keys={dock_keys}, actions={actions}, shortcuts={shortcuts}")
    motion = camera_motion(travel)
    if travel_draws >= 12:
        if not motion or motion["adjacent_frames"] < 10:
            raise RuntimeError("Missing consecutive follow camera positions")
        # Allow isolated stalls and rounding at a deadline. A 30 Hz
        # camera on a 60 Hz surface would repeat half its positions.
        if motion["longest_repeat_run"] >= 5 or motion["repeated_positions"] * 4 >= motion["adjacent_frames"]:
            raise RuntimeError(f"Follow camera stalled during continuous movement: {motion}")
    return dict(**check_surface_flips(scenes, flips), draws=draws, stable_unit_checks=checked, worker_draws=busy, repeated_ticks=repeats, deadline_rewinds=wraps,
                follow_motion=motion,
                follow_projection=follow_projection(tracked, render_size) if tracked else None,
                frozen_poses=frozen, camera_reversals=reversals,
                dock_keys=sorted(dock_keys), group_actions=sorted(actions), shortcuts=sorted(shortcuts))


def gpu_pass_window(lines, frames, *, require_samples=False):
    """Match asynchronous GPU callbacks to the worker window (start, end]."""
    start, end = frames
    if start is None or end is None:
        if require_samples:
            raise RuntimeError("Missing renderer frame IDs for GPU timestamps")
        return {"gpu_pass_intervals": {}, "gpu_warning": "Missing renderer frame IDs for GPU timestamps"}
    if end < start:
        raise RuntimeError("Renderer frame counter moved backwards during sampling")
    selected = []
    seen = set()
    before = after = 0
    latest = None
    for line in lines:
        match = re.match(r"GPU_TIMINGS frame=(\d+) ", line)
        if not match or " span_ms=" not in line:
            continue
        frame = int(match[1])
        if frame > end:
            after += 1
            continue
        latest = max(latest, frame) if latest is not None else frame
        if frame <= start:
            before += 1
        else:
            if frame in seen:
                raise RuntimeError(f"Duplicate GPU timestamp for frame {frame}")
            seen.add(frame)
            selected.append(line)
    if require_samples:
        if not selected:
            raise RuntimeError("No GPU timestamp reports in the measured interval")
        # Timing::sample records every seventeenth renderer frame. A newer
        # callback proves that earlier samples should already be available.
        # Leave the outstanding tail visible in frames_since_report.
        expected = range((start // 17 + 1) * 17, max(seen) + 1, 17)
        if any(frame % 17 for frame in seen) or len(seen) != len(expected):
            raise RuntimeError(f"Discontinuous GPU timestamp reports in frames {start}..{max(seen)}")
    result = {
        "gpu_pass_intervals": gpu_pass_summary(selected),
        # Timestamps are sparse. This distance includes the sampling interval
        # and callback delivery delay, so it is not an in-flight frame count.
        "gpu_timestamp_window": {
            "excluded_before": before, "excluded_after": after,
            "last_report_frame": latest,
            "frames_since_report": end - latest if latest is not None else None,
        },
    }
    if not selected:
        result["gpu_warning"] = "No GPU timestamps received for frames in the measured interval"
    return result


def gpu_pass_summary(lines):
    """Times overlap on tile GPUs. Each row is duration@start relative to the earliest query."""
    samples = {}
    for line in lines:
        if not line.startswith("GPU_TIMINGS frame=") or " span_ms=" not in line:
            continue
        if re.search(r"\bdropped_passes=[1-9]", line):
            raise RuntimeError("Missing GPU pass timestamps. The measured span is incomplete.")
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
            result[label]["p99_ms"] = statistics.quantiles(durations, n=100, method="inclusive")[-1]
    return result


BUDGET_120FPS_MS = 1000.0 / 120.0


def metric_stats(values, *, digits=3):
    if not values:
        return None
    if len(values) == 1:
        v = round(float(values[0]), digits)
        return {"count": 1, "min": v, "median": v, "p95": v, "p99": v, "max": v}
    return {
        "count": len(values),
        "min": round(float(min(values)), digits),
        "median": round(float(statistics.median(values)), digits),
        "p95": round(float(statistics.quantiles(values, n=20, method="inclusive")[-1]), digits),
        "p99": round(float(statistics.quantiles(values, n=100, method="inclusive")[-1]), digits),
        "max": round(float(max(values)), digits),
    }


# Mirrors CROWD_DIGEST_CHECKPOINT_INTERVAL in crowd_probe.rs.
CHECKPOINT_INTERVAL = 30


def collect_final_checkpoint(process, directory, report):
    # The host publishes status first, then appends the crowd digest. The
    # last timed poll can land between those writes. Finish reading the
    # checkpoint outside the FPS interval, without issuing a gameplay command.
    end = report["ticks"][1]
    key = str(end)
    if end % CHECKPOINT_INTERVAL or key in report.get("crowd_digests", {}):
        return

    def at_end():
        status = read_status(directory / "status.txt")
        if status.get("crowd_digest_frame") == key:
            return status.get("crowd_digest")

    digest = wait_for(process, at_end, 1, f"simulation checkpoint at tick {end}")
    report.setdefault("crowd_digests", {})[key] = digest


def verify_worker_ticks(report):
    start, end = report["ticks"]
    completed = report["worker_ticks"]
    if end <= start or completed != end - start:
        raise RuntimeError(f"Expected {end - start} simulation worker ticks, observed {completed}")


def missing_checkpoints(start, end, ticks):
    first = start + (-start % CHECKPOINT_INTERVAL)
    return sorted(set(range(first, end + 1, CHECKPOINT_INTERVAL)).difference(map(int, ticks)))


def verify_checkpoint_window(runs, *, expected_ticks=None, label="Missing simulation checkpoints"):
    """Fixed windows require complete evidence even for a single launch."""
    intervals = {tuple(run["ticks"]) for run in runs}
    if len(intervals) != 1:
        raise RuntimeError(f"Cannot compare different simulation intervals: {sorted(intervals)}")
    start, end = intervals.pop()
    if end <= start:
        raise RuntimeError(f"Invalid simulation interval {start}..{end}")
    if expected_ticks and (start, end) != expected_ticks:
        raise RuntimeError(f"Measured ticks {start}..{end}, expected {expected_ticks[0]}..{expected_ticks[1]}")
    if not runs[0].get("render_size"):
        raise RuntimeError("Missing render size for checkpoint comparison")
    for key in ("render_size", "workload", "extreme_crowd", "town_strike", "shore_strike", "meadow"):
        if any(run.get(key) != runs[0].get(key) for run in runs):
            raise RuntimeError(f"Cannot compare different {key} values")
    verification = verify_digests(runs, require_match=True, window=(start, end))
    missing = missing_checkpoints(start, end, verification["matched_ticks"])
    if missing:
        raise RuntimeError(f"{label}: {missing}")
    return verification


def verify_digests(runs, require_match=False, *, window=None):
    per_run = [
        {int(tick): digest for tick, digest in run.get("crowd_digests", {}).items()
         if window is None or window[0] <= int(tick) <= window[1]}
        for run in runs
    ]
    if not any(per_run):
        if require_match:
            raise RuntimeError("Digest verification failed: no crowd_digest entries recorded")
        return {"checked": False, "ok": True, "matched_ticks": [], "mismatches": []}
    common_ticks = sorted(set.intersection(*(set(d) for d in per_run))) if all(per_run) else []
    # A missed poll in one launch must not hide a disagreement between two others.
    observed = {}
    for digests in per_run:
        for tick, digest in digests.items():
            if require_match and not digest:
                raise RuntimeError(f"Empty crowd_digest at tick {tick}")
            observed.setdefault(tick, []).append(digest)
    mismatches = [{"tick": tick, "digests": values}
                  for tick, values in sorted(observed.items()) if len(set(values)) > 1]
    result = {
        "checked": require_match or len(runs) > 1,
        "ok": not mismatches and (bool(common_ticks) if require_match else True),
        "matched_ticks": common_ticks,
        "mismatches": mismatches,
    }
    if require_match:
        if not common_ticks:
            raise RuntimeError(
                "Digest verification failed: no matched logic ticks across runs "
                f"(saw ticks {[sorted(d) for d in per_run]})"
            )
        if mismatches:
            raise RuntimeError(
                f"Digest verification failed: crowd_digest diverged at tick {mismatches[0]['tick']}: {mismatches}"
            )
    return result


def summarize_runs(runs):
    def collect(key):
        return [float(run[key]) for run in runs if key in run and run[key] is not None]

    summary = {
        "present_ms": {
            stat: metric_stats(collect(f"sampled_present_ms_{stat}"))
            for stat in ("median", "p95", "p99")
        },
        "fps": metric_stats(collect("fps")),
        "gpu_output_fps": metric_stats(collect("gpu_output_fps")),
        "occlusion_fps": metric_stats(collect("occlusion_fps")),
        # Matching checkpoints establish outcome parity, even when it took
        # much longer to simulate the same battle. Report both clocks.
        "logic_hz": metric_stats(collect("logic_hz")),
        "fresh_world_hz": metric_stats(collect("fresh_world_hz")),
        "fresh_surface_hz": metric_stats(collect("fresh_surface_hz")),
    }
    for key in ("surface_rollbacks", "surface_blend_rollbacks"):
        if rollbacks := collect(key):
            summary[key] = {"runs": len(rollbacks), "total": int(sum(rollbacks))}
    identified = [r for r in runs if "rendered_ticks_aligned" in r]
    if identified:
        summary["rendered_windows"] = {
            "count": len(identified),
            "misaligned": sum(not r["rendered_ticks_aligned"] for r in identified),
            "skipped_steps": sum(r["skipped_rendered_steps"] for r in identified),
        }
    host_update = {
        stat: metric_stats(collect(f"sampled_host_update_ms_{stat}"))
        for stat in ("median", "p95", "p99")
    }
    if any(host_update.values()):
        summary["host_update_ms"] = host_update

    stages = {}
    for stat in ("median", "p95"):
        key = f"sampled_stages_{stat}_ms"
        for label in sorted({name for run in runs for name in run.get(key, {})}):
            stages.setdefault(label, {})[stat] = metric_stats(
                [run[key][label] for run in runs if label in run.get(key, {})]
            )
    if stages:
        summary["cpu_stages_ms"] = stages

    labels = sorted(
        {label for run in runs for label in (run.get("gpu_pass_intervals") or {})},
        key=lambda name: (0 if name == "span" else 1, name),
    )
    if labels:
        gpu_summary = {}
        for label in labels:
            entry = {}
            for src, dst in (
                ("median_ms", "median"), ("p95_ms", "p95"), ("p99_ms", "p99"),
                ("median_end_advance_ms", "end_advance_ms"),
            ):
                values = [
                    float(run["gpu_pass_intervals"][label][src])
                    for run in runs
                    if label in (run.get("gpu_pass_intervals") or {})
                    and src in run["gpu_pass_intervals"][label]
                ]
                if values:
                    entry[dst] = metric_stats(values)
            if entry:
                gpu_summary[label] = entry
        if gpu_summary:
            summary["gpu_pass_intervals"] = gpu_summary
    return summary


def build_budget_table(summary):
    budget = round(BUDGET_120FPS_MS, 3)
    rows = []

    def add_ms_row(metric, value):
        if value is None:
            return
        rows.append({
            "metric": metric,
            "value": round(float(value), 3),
            "unit": "ms",
            "budget": budget,
            "delta": round(float(value) - BUDGET_120FPS_MS, 3),
            "status": "PASS" if float(value) <= BUDGET_120FPS_MS else "OVER",
        })

    for stat in ("median", "p95", "p99"):
        stats = summary.get("present_ms", {}).get(stat)
        if stats:
            add_ms_row(f"present_ms ({stat})", stats["median"])
    if summary.get("fps") and not has_occlusion(summary):
        fps_val = float(summary["fps"]["median"])
        rows.append({
            "metric": "fps (median)",
            "value": round(fps_val, 3),
            "unit": "fps",
            "budget": 120.0,
            "delta": round(fps_val - 120.0, 3),
            "status": "PASS" if fps_val >= 120.0 else "OVER",
        })
    for stat in ("median", "p95", "p99"):
        stats = (summary.get("host_update_ms") or {}).get(stat)
        if stats:
            add_ms_row(f"host_update_ms ({stat})", stats["median"])
    # Tile GPU pass intervals overlap. Only the enclosing span is a frame budget.
    span = (summary.get("gpu_pass_intervals") or {}).get("span", {})
    for stat in ("median", "p95", "p99"):
        if stats := span.get(stat):
            add_ms_row(f"gpu.span ({stat})", stats["median"])
    return rows


def has_occlusion(summary):
    return (summary.get("occlusion_fps") or {}).get("max", 0) > 0


def rendered_summary(windows):
    return (f"Measured draw windows {windows['count']}, skipped ticks {windows['skipped_steps']}. "
            f"Draw and simulation endpoints differed in {windows['misaligned']}.")


def format_summary(repeats, summary, budget_table, digest_verification):
    lines = [
        f"=== Repeat Summary (n={repeats}, 120 FPS budget = {BUDGET_120FPS_MS:.2f} ms) ===",
    ]
    if digest_verification.get("checked"):
        status = "PASS" if digest_verification.get("ok") else "FAIL"
        lines.append(
            f"Digest verification: {status} "
            f"(matched_ticks={digest_verification['matched_ticks']}, "
            f"mismatches={len(digest_verification['mismatches'])})"
        )
    lines.append(f"{'Metric':<28} {'Median':>9} {'P95':>9} {'P99':>9} {'Budget':>9} {'Delta':>9} {'Status':>7}")
    lines.append("-" * 86)

    def fmt_group(name, group):
        if not group:
            return
        med = group.get("median")
        p95 = group.get("p95")
        p99 = group.get("p99")
        if not med:
            return
        val = med["median"]
        p95_txt = f"{p95['median']:.3f}" if p95 else "-"
        p99_txt = f"{p99['median']:.3f}" if p99 else "-"
        delta = val - BUDGET_120FPS_MS
        status = "PASS" if val <= BUDGET_120FPS_MS else "OVER"
        lines.append(
            f"{name:<28} {val:>9.3f} {p95_txt:>9} {p99_txt:>9} "
            f"{BUDGET_120FPS_MS:>9.3f} {delta:>+9.3f} {status:>7}"
        )

    fmt_group("present_ms", summary.get("present_ms"))
    if has_occlusion(summary):
        lines.append("Visible FPS budget unavailable during occlusion.")
        if output := summary.get("gpu_output_fps"):
            lines.append(f"GPU submissions including offscreen frames   median {output['median']:.2f} FPS")
    elif summary.get("fps"):
        fps_stats = summary["fps"]
        delta = fps_stats["median"] - 120.0
        status = "PASS" if fps_stats["median"] >= 120.0 else "OVER"
        lines.append(
            f"{'fps':<28} {fps_stats['median']:>9.3f} {fps_stats['p95']:>9.3f} "
            f"{fps_stats['p99']:>9.3f} {120.0:>9.3f} {delta:>+9.3f} {status:>7}"
        )
    fmt_group("host_update_ms", summary.get("host_update_ms"))
    gpu = summary.get("gpu_pass_intervals") or {}
    fmt_group("gpu.span_ms", gpu.get("span"))
    if hz := summary.get("logic_hz"):
        lines.append(
            f"Simulation speed (30 Hz target)   median {hz['median']:.2f} Hz, "
            f"range {hz['min']:.2f} to {hz['max']:.2f} Hz"
        )
    if hz := summary.get("fresh_world_hz"):
        lines.append(
            f"Distinct world snapshots drawn   median {hz['median']:.2f} Hz, "
            f"range {hz['min']:.2f} to {hz['max']:.2f} Hz"
        )
    if windows := summary.get("rendered_windows"):
        lines.append(rendered_summary(windows))
    if rollbacks := summary.get("surface_rollbacks"):
        lines.append(f"Backward surface ticks            {rollbacks['total']} across {rollbacks['runs']} measured runs")
    if rollbacks := summary.get("surface_blend_rollbacks"):
        lines.append(f"Backward blends within a tick     {rollbacks['total']} across {rollbacks['runs']} measured runs")
    if hz := summary.get("fresh_surface_hz"):
        lines.append(
            f"Distinct snapshots on surface    median {hz['median']:.2f} Hz, "
            f"range {hz['min']:.2f} to {hz['max']:.2f} Hz"
        )
    if stages := summary.get("cpu_stages_ms"):
        lines.extend([
            "",
            "CPU stages overlap. Fixed-step detail covers advancing frames only. Publication includes snapshot construction.",
            "Prior submit wait includes joins during update. Worker submission can overlap the next host frame.",
            f"{'Stage':<31} {'Median (ms)':>14} {'P95 (ms)':>14}",
        ])
        for label, row in stages.items():
            values = [f"{row[key]['median']:.3f}" if key in row else "-" for key in ("median", "p95")]
            lines.append(f"{label:<31} {values[0]:>14} {values[1]:>14}")
    passes = [(name, row) for name, row in gpu.items() if name != "span" and "median" in row]
    if passes:
        lines.extend([
            "",
            "GPU passes overlap. End advance measures the additional time past earlier passes.",
            f"{'Pass':<31} {'Median interval (ms)':>21} {'Median end advance (ms)':>25}",
        ])
        for label, entry in passes:
            advance = entry.get("end_advance_ms")
            text = f"{advance['median']:.3f}" if advance else "-"
            lines.append(f"{label:<31} {entry['median']['median']:>21.3f} {text:>25}")

    if budget_table:
        lines.append("")
        lines.append("8.33 ms (120 FPS) Budget Table:")
        for row in budget_table:
            lines.append(
                f"  {row['metric']:<26} {row['value']:>8.3f} {row['unit']:<3} "
                f"(budget {row['budget']:.3f}, {row['delta']:+.3f}) -> {row['status']}"
            )
    return "\n".join(lines)


def fixture_name(args):
    if args.workload:
        return args.workload
    for flag, name in (("shore_strike", "shore"), ("town_strike", "town"),
                       ("meadow", "meadow"), ("extreme_crowd", "extreme"),
                       ("nuclear_crowd", "nuclear"), ("crowd", "crowd")):
        if getattr(args, flag):
            return name
    return "scene"


def wait_for_match(process, directory, sequence, scene):
    def admitted():
        status = read_status(directory / "status.txt")
        if status.get("probe_error"):
            raise RuntimeError(status["probe_error"])
        if status.get("state") != "InGame":
            return False
        return status.get("probe_sequence", "0") == str(sequence)
    wait_for(process, admitted, 90, f"{scene} match {sequence + 1}")


def scene_profile(args):
    """Render settings for the isolated measurement profile."""
    quality = {"light": 0, "balanced": 1, "high": 2}[args.quality]
    grass = 0 if args.no_blades else -1
    # check_pan_draws compares world-space eyes. An impact can move
    # the eye against the drag while the map target remains stationary.
    checked_pan = vars(args).get("pan_latency") and args.check_presentation
    shake = "ModernShake = 0\n" if getattr(args, "isolate_pan_shake", checked_pan) else ""
    return (f"{shake}ParticleEffects = {args.particles}\nSceneGrass = {grass}\n"
            f"SceneQuality = {quality}\nSceneScale = {args.world_scale}\n")


@contextmanager
def private_game_host(args, *, reuse=False, trace=False, options="", handoff=False):
    """Isolate saves, settings, status and commands in a disposable profile."""
    with tempfile.TemporaryDirectory(prefix="world-sample-") as temp:
        directory = Path(temp)
        user = directory / "user"
        user.mkdir()
        (user / "Options.ini").write_text(scene_profile(args) + options)
        (user / "RenderLimit.txt").write_text(str(args.limit))
        control = directory / "control.txt"
        control.touch()
        # Old binaries reject unknown UI presets before opening any window.
        ui = "gpui-offscreen" if args.virtual_host else "gpui"
        command = [
            str(args.binary.resolve()), "--ui", ui, "-runtime_host=windowed",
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
        if args.verify_frozen_capture:
            env.update(GENERALS_GOLDEN_CAPTURE=str(directory / "golden.png"),
                       GENERALS_GOLDEN_LOGIC_FRAME=str(args.end_tick), GENERALS_GOLDEN_STATE="ingame")
        if trace or args.check_presentation:
            env["RUST_LOG"] = "error,presentation_clock=trace"
        if args.pan_latency:
            env["RUST_LOG"] += ",pan_latency=trace"
        if handoff:
            env["RUST_LOG"] += ",match_handoff=trace"
            # Lone Eagle exercises logic RNG during the continuation window.
            env["GENERALS_CROWD_SEED"] = "1234"
        for key, enabled in [("GENERALS_MEADOW_PROBE", args.meadow),
                             ("GENERALS_SHORE_PROBE", args.shore_strike),
                             ("GENERALS_TOWN_PROBE", args.town_strike)]:
            env.pop(key, None)
            if enabled:
                env[key] = "1"
        env.pop("GENERALS_CROWD_WORKLOAD", None)
        if args.workload:
            env["GENERALS_CROWD_WORKLOAD"] = args.workload
        env.pop("GENERALS_PROBE_DIRECT_MAP", None)
        if args.direct:
            env["GENERALS_PROBE_DIRECT_MAP"] = f"Maps/{args.scene}/{args.scene}.map"
        env.pop("GENERALS_CROWD_4K", None)
        if args.crowd_4k:
            env["GENERALS_CROWD_4K"] = "1"
        env.pop("GENERALS_CROWD_AUTO_TRIGGER", None)
        env.pop("GENERALS_PROBE_HEADROOM", None)
        if args.headroom:
            env["GENERALS_PROBE_HEADROOM"] = "1"
        if args.crowd or reuse or args.headroom:
            env["GENERALS_CROWD_PROBE"] = "1"
            env["GENERALS_CROWD_SEED"] = "1234"
        if args.crowd:
            if args.extreme_crowd:
                crowd_cmd = "probe_extreme_crowd"
            elif args.nuclear_crowd or args.meadow:
                crowd_cmd = "probe_nuclear_crowd"
            else:
                crowd_cmd = "probe_skirmish_crowd"
            env["GENERALS_CROWD_AUTO_TRIGGER"] = f"{crowd_cmd}@{args.warmup}"
        timing_log = directory / "gpu.log"
        env.pop("GENERALS_GPU_PHASES", None)
        if args.gpu_phases:
            env["GENERALS_GPU_PHASES"] = "1"
        if args.gpu_timings:
            env["GENERALS_GPU_TIMINGS"] = "1"
        capture_log = handoff or trace or args.pan_latency or args.gpu_timings or args.require_worker or args.check_presentation
        with (timing_log.open("wb") if capture_log else nullcontext()) as log, subprocess.Popen(
            command, stdout=subprocess.DEVNULL, stderr=log, env=env
        ) as process:
            try:
                yield process, directory, timing_log, log
            except Exception:
                if log:
                    with timing_log.open("rb") as reader:
                        reader.seek(max(0, timing_log.stat().st_size - 2500))
                        print(reader.read().decode(errors="replace"), file=sys.stderr)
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


@contextmanager
def game_session(args, *, reuse=False, trace=False):
    """One host and GPU device. Only match-owned state changes between samples."""
    with private_game_host(args, reuse=reuse, trace=trace) as (process, directory, timing_log, log):
        sequence = 0

        def trial(current):
            nonlocal sequence
            if sequence:
                if not reuse:
                    raise RuntimeError("Cold session cannot be reused")
                send(directory, f"probe_next|{sequence}|{current.scene}|{fixture_name(current)}|{current.warmup}")
            result = measure_match(current, process, directory, timing_log, log, sequence)
            result.update(process_id=process.pid, match_index=sequence)
            sequence += 1
            return result

        yield trial


def run_once(args):
    with game_session(args) as trial:
        return trial(args)


def measure_match(args, process, directory, timing_log, log, sequence):
    if args.direct:
        wait_for_match(process, directory, sequence, args.scene)
    elif args.scene:
        start_skirmish(process, directory, args.scene)
    if args.drive:
        command_acks = follow_unit(process, directory, measure_ack=True)
    if args.crowd:
        if args.workload:
            infantry, tanks, _, missiles = WORKLOADS[args.workload]
            count = infantry + tanks
        elif args.meadow:
            count = 1
        else:
            count = 1024 if args.extreme_crowd else 268 if args.nuclear_crowd else 128
        crowd, admission_ms = wait_for_crowd(process, directory, args.warmup, count, args.workload)
    if args.crowd_4k:
        wait_for(process, lambda: read_status(directory / "status.txt").get("render_size") == "3840x2160",
                 10, "3840x2160 crowd surface")
    states = ("InGame",) if args.scene else MENU
    if log:
        # Use a separate reader so sampling never seeks the child's output descriptor.
        offset = timing_log.stat().st_size
    # An interpolated frame can still show the pre-spawn camera
    # immediately after admission. Use the same tick range on both
    # builds without changing when the fixture issues its orders.
    with (timing_log.open("rb") if args.pan_latency else nullcontext()) as pan_reader:
        if pan_reader is not None:
            pan_reader.seek(offset)
        report = sample(process, directory, args.seconds, args.warmup + args.settle_ticks,
                        states, args.memory, args.pan, args.limit, args.end_tick,
                        require_visible=args.require_visible, pan_reader=pan_reader,
                        virtual_host=args.virtual_host)
    if log:
        with timing_log.open("rb") as reader:
            reader.seek(offset)
            lines = reader.read().decode(errors="replace").splitlines()
        failure = next((line for line in lines if "Engine render failed:" in line), None)
        if failure:
            raise RuntimeError(f"Invalid frame timing after a render failure: {failure}")
        if args.pan_latency:
            report["pan_latency"] = pan_latency_report(lines)
            if args.check_presentation:
                report["pan_motion"] = check_pan_draws(lines)
        if args.check_presentation:
            require_hud = args.drive and args.check_presentation == "full"
            report["presentation"] = check_presentation(
                lines, args.warmup + args.settle_ticks, require_hud,
                check_motion=args.drive, render_size=report["render_size"])
            if args.drive and not report["presentation"]["follow_projection"]:
                raise RuntimeError("Missing follow projection window. Include steady drive ticks 40–240.")
            report["presentation"]["follow_hud_checked"] = require_hud
        if args.gpu_timings:
            report["split_gpu_phases"] = args.gpu_phases
            report.update(gpu_pass_window(lines, report["render_frames"], require_samples=args.virtual_host))
    if args.baseline or (args.verify_digest and args.end_tick):
        collect_final_checkpoint(process, directory, report)
    if args.crowd and not report.get("crowd_digests"):
        tick, digest = request_crowd_digest(process, directory)
        report["crowd_digests"] = {str(tick): digest}
    if args.crowd:
        report["crowd"] = crowd
        report["crowd_admission_ms"] = round(admission_ms, 2)
        if args.workload:
            report["workload"] = dict(name=args.workload, infantry=infantry, tanks=tanks,
                                      armed_missiles=missiles)
            report["nuclear_crowd"] = missiles > 0
        elif args.extreme_crowd:
            report["extreme_crowd"] = dict(infantry=1008, tanks=16, armed_missiles=3)
        report["meadow"] = args.meadow
        if args.town_strike:
            report["town_strike"] = True
        if args.shore_strike:
            report["shore_strike"] = True
        if not args.workload:
            report["nuclear_crowd"] = args.nuclear_crowd or args.extreme_crowd
    report["blades_disabled_requested"] = args.no_blades
    if args.pan:
        warning = check_drag_motion(report["displayed_camera_motion"], args.require_worker)
        if warning:
            report["pan_warning"] = warning
        report["order"] = "gpui_pointer right drag"
    report["headroom"] = args.headroom
    if args.headroom and report.get("worker_period_ns") != 31_250_000:
        raise RuntimeError("Worker did not confirm the 32 Hz stress cadence")
    report["direct"] = args.direct
    report["scene"] = args.scene or "Menu"
    report["hud_backend_requested"] = args.hud_backend or "default"
    if args.drive:
        report["host_command_ack_ms"] = command_acks
        report["order"] = "move_selected|x=1000|y=0|z=1000"
    if args.require_worker:
        verify_worker_ticks(report)
    if args.capture:
        if args.verify_frozen_capture:
            report["frozen_capture"] = verify_frozen_capture(process, directory, args.capture, args.end_tick)
        else:
            capture(process, directory, args.capture)
        report["capture"] = str(args.capture)
    return dict(report, requested_limit=args.limit, vsync_requested=not args.no_vsync,
                particles=args.particles, quality=args.quality, world_scale=args.world_scale)


def compare_builds(args):
    """Run matched crowd trials. Alternate which build gets the first launch."""
    offscreen = args.offscreen_comparison
    builds = {"baseline": args.baseline, "candidate": args.binary}
    runs = {key: [] for key in builds}
    order = []
    with tempfile.TemporaryDirectory(prefix="world-ab-") as temp:
        # Keep path-dependent asset lookup and process identity the same.
        executable = Path(temp) / ("generals.exe" if os.name == "nt" else "generals")
        launch = argparse.Namespace(**vars(args))
        launch.binary = executable
        launch.require_visible = not offscreen
        for pair in range(args.repeats):
            for key in (reversed(builds) if pair % 2 else builds):
                staged = executable.with_name("next")
                shutil.copy2(builds[key], staged)
                staged.replace(executable)
                print(f"Pair {pair + 1}/{args.repeats} {key}", file=sys.stderr)
                launch.require_worker = args.require_worker and key == "candidate"
                result = run_once(launch)
                runs[key].append(result)
                order.append(key)
    return paired_report(args, runs, order)


def paired_report(args, runs, order):
    offscreen = args.offscreen_comparison
    origin = destination = None
    for key, group in runs.items():
        for result in group:
            if offscreen and (result["fps"] != 0 or result["occlusion_fps"] <= 0
                              or result["occlusion_fps"] != result["gpu_output_fps"]):
                raise RuntimeError(f"{key} requires exclusively offscreen GPU output")
            if result["ticks"][1] < args.end_tick:
                raise RuntimeError(f"{key} stopped before tick {args.end_tick}")
            # crowd_probe spawns relative to the camera. Equal seeds alone
            # cannot guarantee equal spawn positions or visible geometry.
            start, end = result["camera_targets"]
            if not start or not end:
                raise RuntimeError(f"{key} missing camera target")
            if origin is None:
                origin = start
            if start != origin:
                raise RuntimeError(f"{key} camera origin changed from {origin} to {start}")
            if vars(args).get("pan_latency"):
                if destination is None:
                    destination = end
                if start == end or destination != end or not result.get("pan_latency"):
                    raise RuntimeError(f"{key} missing matched camera drag or changed destination {end}")
            elif not args.pan and (start != end or result.get("camera_change_tick") is not None):
                raise RuntimeError(f"{key} camera moved during a stationary comparison "
                                   f"at tick {result.get('camera_change_tick')}")
    all_runs = runs["baseline"] + runs["candidate"]
    expected = (args.warmup + args.settle_ticks, args.end_tick) if vars(args).get("verify_digest") else None
    verification = verify_checkpoint_window(all_runs, expected_ticks=expected)
    summary = {key: summarize_runs(group) for key, group in runs.items()}
    budgets = {key: build_budget_table(data) for key, data in summary.items()}
    metric = "gpu_output_fps" if offscreen else "fps"
    deltas = [b[metric] - a[metric] for a, b in zip(runs["baseline"], runs["candidate"])]
    label = "offscreen GPU submission" if offscreen else "visible"
    print(f"Paired {label} FPS change {statistics.median(deltas):+.2f} "
          f"(range {min(deltas):+.2f} to {max(deltas):+.2f})", file=sys.stderr)
    for build, metrics in summary.items():
        if windows := metrics.get("rendered_windows"):
            print(build, rendered_summary(windows), file=sys.stderr)
        if hz := metrics["logic_hz"]:
            print(f"{build} simulation {hz['median']:.2f} Hz "
                  f"(range {hz['min']:.2f} to {hz['max']:.2f}, target 30)", file=sys.stderr)
    return {
        "order": order,
        "digest_verification": verification,
        "summary": summary,
        "budget_120fps": budgets,
        f"paired_{metric}_delta": deltas,
        "runs": runs,
    }


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--require-visible", action="store_true",
                      help="Reject measurements with any occlusion fallback after warmup.")
    mode.add_argument("--offscreen-comparison", action="store_true",
                      help="With --baseline, require a fully occluded window and compare GPU submission rates only.")
    parser.add_argument("--virtual-host", action="store_true",
                        help="Run a named crowd fixture without a desktop window. Measure GPU submissions only.")
    parser.add_argument("--headroom", action="store_true",
                        help="Offer 32 fixed simulation ticks/s in the private worker probe")
    parser.add_argument("--gpu-phases", action="store_true",
                        help="Profile scene components separately on sampled frames (diagnostic overhead)")
    parser.add_argument("--gpu-timings", action="store_true",
                        help="Sample overlapping GPU pass intervals. Span excludes unmeasured work. Requires timestamp queries.")
    parser.add_argument("--baseline", type=Path,
                        help="Compare against a saved executable. Requires visibility by default.")
    parser.add_argument("--cold-start", action="store_true", help="Launch a new process per trial")
    parser.add_argument("--binary", type=Path, default=Path("target/debug/generals"))
    parser.add_argument("--limit", type=int, choices=[60, 120, 144], help="default 120 for extreme, 60 otherwise")
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--end-tick", type=int,
                        help="Compare the same battle phase across builds, using --seconds as a timeout")
    parser.add_argument("--warmup", type=int, help="first eligible game tick (24 for extreme, 300 otherwise)")
    parser.add_argument("--settle-ticks", type=int, default=0,
                        help="wait this many ticks after fixture admission before timing")
    parser.add_argument("--quality", choices=["light", "balanced", "high"], default="balanced",
                        help="World detail preset for this process")
    parser.add_argument("--world-scale", type=int, choices=[0, 70, 75, 85, 100], default=100,
                        help="World resolution percentage. Use 0 for the in-game automatic setting")
    parser.add_argument("--particles", type=int, choices=[0, 1, 2], help="Override preset particle detail")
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
                        help="Turn off 3D grass through the private display profile")
    parser.add_argument("--crowd-4k", action="store_true",
                        help="Require a fixed 3840x2160 render target with --meadow, --crowd or --nuclear-crowd")
    parser.add_argument("--crowd", action="store_true",
                        help="Order two opposing 64-unit formations after the skirmish warmup")
    parser.add_argument("--direct", action="store_true", help="Queue the skirmish at startup and skip the animated shell and lobby")
    parser.add_argument("--workload", choices=WORKLOADS,
                        help="4K stress scene with 10k idle troops, 2k movers, 1k combatants, ten strikes or a forest strike")
    parser.add_argument("--extreme-crowd", action="store_true",
                        help="1,008 infantry, 16 tanks and three simultaneous neutron missiles. Defaults to direct Heartland Shield at 4K.")
    parser.add_argument("--town-strike", action="store_true",
                        help="Aim at a tall civilian building and follow its collapse at 4K")
    parser.add_argument("--shore-strike", action="store_true",
                        help="Aim the single missile at a river and reveal the scene for inspection. Defaults to direct Heartland Shield at 4K.")
    parser.add_argument("--nuclear-crowd", action="store_true",
                        help="256 infantry including 64 launchers, 12 tanks and one live neutron missile")
    parser.add_argument("--pan-latency", action="store_true",
                        help="Time 40 discrete GPUI camera drags from acceptance to matching draw")
    parser.add_argument("--pan", action="store_true",
                        help="Exercise right-drag through GPUI in a debug build on Lone Eagle")
    parser.add_argument("--drive", action="store_true",
                        help="in Lone Eagle, follow the starting mobile unit toward the map center")
    parser.add_argument("--memory", action="store_true",
                        help="sample game process RSS via ps every five seconds (macOS/Linux)")
    check = parser.add_mutually_exclusive_group()
    check.add_argument("--check-presentation", action="store_const", const="full",
                       help="Check draw order. With --drive, verify the HUD and camera travel on ticks 40–240.")
    check.add_argument("--check-scene-clock", dest="check_presentation", action="store_const", const="scene",
                       help="Check scene draw order only. An occluded window may never paint the GPUI HUD.")
    parser.add_argument("--require-worker", action="store_true",
                        help="require the simulation worker to complete every measured tick")
    parser.add_argument("--verify-frozen-capture", action="store_true",
                        help="freeze at --end-tick and check three identical PNGs with --capture, keeping any mismatch beside it")
    parser.add_argument("--capture", type=Path, help="save a new PNG after the timed interval")
    parser.add_argument("--repeats", type=int, default=1,
                        help="number of benchmark matches to execute (default 1)")
    parser.add_argument("--verify-digest", action="store_true",
                        help="check shared digests and require every scheduled checkpoint for fixed tick windows")
    args = parser.parse_args(argv)
    if args.particles is None:
        args.particles = 1 if args.quality == "light" else 2
    if args.crowd_4k and args.world_scale != 100:
        parser.error("--crowd-4k requires --world-scale 100")
    if args.gpu_phases:
        args.gpu_timings = True
    if args.workload:
        if args.extreme_crowd or args.shore_strike or args.town_strike:
            parser.error("choose one crowd fixture")
        args.extreme_crowd = args.workload != "forest"
    direct_fixture = args.extreme_crowd or args.shore_strike or args.town_strike or bool(args.workload)
    if args.virtual_host:
        if not direct_fixture:
            parser.error("--virtual-host requires a named direct crowd fixture such as --workload march")
        if args.require_visible or args.check_presentation == "full":
            parser.error("--virtual-host cannot verify visible delivery. Use --check-scene-clock for draw order.")
        if args.hud_backend == "wnd":
            parser.error("--virtual-host requires the GPUI HUD")
        args.hud_backend = "gpui"
        if args.baseline:
            args.offscreen_comparison = True
    if args.limit is None:
        args.limit = 120 if direct_fixture else 60
    if args.warmup is None:
        args.warmup = 24 if direct_fixture else 300
        if args.drive and args.check_presentation:
            args.warmup = 40
    if direct_fixture:
        if args.meadow or args.crowd or args.nuclear_crowd or sum((args.shore_strike, args.town_strike, args.extreme_crowd)) > 1:
            parser.error("choose one crowd fixture")
        args.nuclear_crowd = args.shore_strike or args.town_strike or args.workload == "forest"
        args.scene = args.scene or "Heartland Shield"
        args.direct = args.crowd = True
        args.crowd_4k = args.world_scale == 100
    if args.direct and not args.scene:
        parser.error("--direct needs a skirmish map")
    if args.meadow and (args.crowd or args.nuclear_crowd):
        parser.error("--meadow requires an isolated tank")
    args.crowd |= args.nuclear_crowd or args.meadow
    if args.crowd_4k and not args.crowd:
        parser.error("--crowd-4k requires --meadow, --crowd or --nuclear-crowd")
    if args.crowd and (args.drive or not args.scene):
        parser.error("--crowd requires a skirmish map and cannot be combined with --drive")
    if args.pan_latency and (args.drive or args.pan or not (args.workload or args.scene == "Lone Eagle")
                             or not args.end_tick or args.end_tick <= args.warmup + args.settle_ticks + 4 * len(PAN_STEPS)):
        parser.error("--pan-latency requires Lone Eagle or a workload, no other drive, and over 160 measured ticks")
    if args.pan and (args.drive or args.scene != "Lone Eagle"):
        parser.error("--pan requires --lone-eagle and cannot be combined with --drive")
    if args.drive and args.scene != "Lone Eagle":
        parser.error("--drive requires --lone-eagle")
    if args.repeats < 1:
        parser.error("--repeats must be at least 1")
    if args.verify_digest and not args.crowd:
        parser.error("--verify-digest requires a crowd fixture")
    if args.verify_frozen_capture and not (args.capture and args.end_tick):
        parser.error("--verify-frozen-capture requires --capture and --end-tick")
    if args.capture and args.repeats > 1:
        parser.error("--capture cannot be combined with --repeats > 1")
    if args.capture and (args.capture.exists() or not args.capture.parent.is_dir()):
        parser.error("capture must name a new file in an existing directory")
    if args.seconds < 1 or args.warmup < 0:
        parser.error("duration must be positive and warmup nonnegative")
    if args.settle_ticks < 0 or (args.settle_ticks and not args.crowd):
        parser.error("--settle-ticks needs a crowd fixture and a nonnegative tick count")
    if args.end_tick is not None and (args.end_tick <= args.warmup + args.settle_ticks or not args.scene):
        parser.error("--end-tick requires a skirmish map and a tick after warmup and settling")
    if args.offscreen_comparison and not args.baseline:
        parser.error("--offscreen-comparison requires --baseline")
    if args.baseline:
        if not args.crowd or not args.end_tick or args.capture:
            parser.error("--baseline needs a crowd scenario and --end-tick, without --capture")
    return args


def measure(args):
    if args.direct and not args.cold_start and (args.repeats > 1 or args.baseline):
        (_, _, report), = measure_suite([("sample", args)])
        return report
    if args.baseline:
        return compare_builds(args)
    return run_trials(args, run_once)


def run_trials(args, trial):
    runs = [trial(args) for _ in range(args.repeats)]
    if args.verify_digest and args.end_tick:
        digest_verification = verify_checkpoint_window(
            runs, expected_ticks=(args.warmup + args.settle_ticks, args.end_tick))
    else:
        digest_verification = verify_digests(runs, require_match=args.verify_digest)
    if args.repeats == 1:
        return runs[0]
    summary = summarize_runs(runs)
    budget_table = build_budget_table(summary)
    print(format_summary(args.repeats, summary, budget_table, digest_verification), file=sys.stderr)
    return {
        "repeats": args.repeats,
        "budget_120fps_ms": round(BUDGET_120FPS_MS, 3),
        "digest_verification": digest_verification,
        "summary": summary,
        "budget_table": budget_table,
        "runs": runs,
    }


def measure_suite(cases):
    """Run direct skirmishes in order. Never leave a second renderer competing for the GPU."""
    if cases[0][1].cold_start:
        for name, args in cases:
            yield name, args, measure(args)
        return
    first = cases[0][1]
    paired = [(i, args) for i, (_, args) in enumerate(cases) if args.baseline]
    trace = any(args.check_presentation for _, args in cases)
    baseline = {}
    with tempfile.TemporaryDirectory(prefix="world-suite-") as temp:
        def stage(binary):
            if not paired:
                return binary
            path = Path(temp) / ("generals.exe" if os.name == "nt" else "generals")
            staged = path.with_name("next")
            shutil.copy2(binary, staged)
            staged.replace(path)
            return path

        def host_options(template, binary):
            # A reused process reads Options.ini once, before any match starts.
            options = argparse.Namespace(**vars(template))
            options.binary = stage(binary)
            options.crowd_4k = any(args.crowd_4k for _, args in cases)
            options.pan_latency = any(args.pan_latency for _, args in cases)
            options.isolate_pan_shake = any(args.pan_latency and args.check_presentation for _, args in cases)
            return options

        if paired:
            options = host_options(paired[0][1], paired[0][1].baseline)
            options.require_worker = False
            with game_session(options, reuse=True, trace=trace) as trial:
                for index, args in paired:
                    print(f"Baseline {cases[index][0]}", file=sys.stderr)
                    launch = argparse.Namespace(**vars(args))
                    launch.require_worker = False
                    launch.require_visible = not args.offscreen_comparison
                    baseline[index] = [trial(launch) for _ in range(args.repeats)]

        options = host_options(first, first.binary)
        with game_session(options, reuse=True, trace=trace) as trial:
            for index, (name, args) in enumerate(cases):
                print(f"Measuring {name}", file=sys.stderr)
                if index in baseline:
                    launch = argparse.Namespace(**vars(args))
                    launch.require_visible = not args.offscreen_comparison
                    runs = {"baseline": baseline[index], "candidate": [trial(launch) for _ in range(args.repeats)]}
                    report = paired_report(args, runs, ["baseline"] * args.repeats + ["candidate"] * args.repeats)
                else:
                    report = run_trials(args, trial)
                yield name, args, report


def main():
    print(json.dumps(measure(parse_args()), indent=2))


if __name__ == "__main__":
    main()
