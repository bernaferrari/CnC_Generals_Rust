"""Replay native presentation logs without starting a game or opening a surface.

All motion measurements use submitted views. GPU occlusion, physical scanout
and monitor latency are outside the scope of this trace.
"""
import math
import re
import statistics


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


# Unique logical pointer coordinates identify a missing, merged or stale
# event without adding diagnostic IDs to gameplay commands.
PAN_STEPS = tuple((920 if i % 2 else 780) + i for i in range(40))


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


class MeshMotion:
    """Measure short backsteps of submitted actors in an unchanged view.

    Treat these as leads, not proof of a rendering fault. Pathfinding and
    impacts can also reverse a unit. Keep only four observations per actor
    even during a soak, and never join positions across a visibility gap.
    """

    def __init__(self):
        self.view = self.last_draw = None
        self.paths = {}
        self.draws = self.samples = self.pairs = self.windows = self.backsteps = 0
        self.worst = None
        self.same_tick = self.max_recoveries = 0

    @staticmethod
    def backstep_distance(path):
        """Find forward, backward, forward along nearly the same axis."""
        a, b, c, d = (sample[2] for sample in path)
        length = math.dist(b, c)
        axis = ((b[0] - c[0]) / length, (b[1] - c[1]) / length)
        for start, end in [(a, b), (c, d)]:
            travel = sum((y - x) * direction for x, y, direction in zip(start, end, axis))
            if travel < 0.8 * math.dist(start, end):
                return 0.
        return length

    def observe(self, row, render_size):
        if "mesh_ndc" not in row:
            self.paths.clear()
            return
        draw, tick = int(row["draw"]), int(row["tick"])
        if not row.get("mesh_view") or not re.fullmatch(r"[1-9][0-9]*x[1-9][0-9]*", render_size or ""):
            raise RuntimeError(f"Missing mesh view or extent on draw {draw}")
        width, height = map(int, render_size.split("x"))
        view = row["epoch"], row["mesh_view"], render_size
        if self.view != view or self.last_draw != draw - 1:
            self.paths.clear()
        self.view, self.last_draw = view, draw
        self.draws += 1
        current = {}
        recovered = 0
        for record in row["mesh_ndc"].split(";"):
            if not record:
                continue
            try:
                actor, x, y = record.split(",")
                actor, x, y = int(actor), float(x), float(y)
                if not (0 <= actor <= 0xffffffff and -1 <= x <= 1 and -1 <= y <= 1) or actor in current:
                    raise ValueError
            except ValueError as error:
                raise RuntimeError(f"Invalid mesh projection on draw {draw}: {record}") from error
            point = ((1 + x) * width / 2, (1 - y) * height / 2)
            path = current[actor] = self.paths.get(actor, [])
            self.samples += 1
            if path:
                self.pairs += 1
                # Retain the direction through held poses and ignore subpixel
                # noise, but do not connect two different orders after a stop.
                if draw - path[-1][0] > 4:
                    path.clear()
                elif math.dist(point, path[-1][2]) < 0.5:
                    continue
            path.append((draw, tick, point))
            if len(path) == 4:
                self.windows += 1
                if distance := self.backstep_distance(path):
                    self.backsteps += 1
                    recovered += 1
                    self.same_tick += path[1][1] == path[2][1]
                    if not self.worst or distance > self.worst["distance_px"]:
                        self.worst = dict(
                            actor=actor, distance_px=distance,
                            draws=[s[0] for s in path], ticks=[s[1] for s in path],
                            positions_px=[[round(v, 3) for v in s[2]] for s in path],
                        )
                path.pop(0)
        self.max_recoveries = max(self.max_recoveries, recovered)
        self.paths = current

    def report(self):
        if not self.draws:
            return None  # Older executables have no per-actor projections.
        return dict(draws=self.draws, samples=self.samples, fixed_view_pairs=self.pairs,
                    moving_windows=self.windows, backsteps=self.backsteps, same_tick_backsteps=self.same_tick,
                    max_recoveries_per_draw=self.max_recoveries, worst=self.worst)


def check_presentation(lines, start_tick, follow=False, *, check_motion=False, render_size=None):
    """Check consecutive draws, including repeats while the worker owns the next tick."""
    previous = None
    draws = repeats = wraps = busy = 0
    frozen = reversals = 0
    last_eye = last_move = None
    travel = []
    tracked = []
    travel_draws = 0
    meshes = MeshMotion()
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
            meshes.observe(row, render_size)
            # Look for an isolated gap at a fixed camera. Requiring eligibility
            # on all three draws excludes deaths, garrisons and fog transitions.
            if "owners" in row and "eligible" in row:
                ids = lambda name: {int(i) for i in row[name].split(",") if i}
                view = row["epoch"], row.get("mesh_view", row.get("eye"))
                if history and (history[-1][0] != view or int(history[-1][4]) + 1 != int(row["draw"])):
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
                mesh_motion=meshes.report(), follow_motion=motion,
                follow_projection=follow_projection(tracked, render_size) if tracked else None,
                frozen_poses=frozen, camera_reversals=reversals,
                dock_keys=sorted(dock_keys), group_actions=sorted(actions), shortcuts=sorted(shortcuts))
