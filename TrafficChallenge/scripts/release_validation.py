"""Validate the public offline viewer's inputs before writing replay pages."""
from math import isclose, isfinite

from leaderboard import validate_cost


# Keep the frame layout and sampling interval in sync with src/replay.rs.
HZ = 30
POSE_BUDGET = 1_200_000
VACANT = -(2**31)
GROUND = {"Firm", "Mud", "Exposed", "Draining"}
KINDS = {"Infantry", "Car", "Tank", "LightTank", "HeavyTank"}


def uint(value, limit=2**32):
    return type(value) is int and 0 <= value < limit


def finite(value):
    return type(value) in (int, float) and isfinite(value)


def vector(value, size):
    return isinstance(value, list) and len(value) == size and all(map(finite, value))


def position(point, width, height):
    return vector(point, 2) and 0 <= point[0] <= width and 0 <= point[1] <= height


def cells(indices, size):
    return isinstance(indices, list) and all(uint(i, size) for i in indices)


def validate_scene(scene, actors, report):
    grid, rules = scene["grid"], scene["rules"]
    w, h, cell = grid["width"], grid["height"], grid["cell"]
    if not all(isinstance(rows, list) for rows in (
        grid["blocked"], grid["ground"], scene["agents"], actors, rules["orders"],
        rules["ground_changes"], rules["changes"], rules["lifetimes"], rules["releases"],
    )):
        raise ValueError("invalid scene arrays")
    if (not uint(w) or not uint(h) or not w * h or not finite(cell) or cell <= 0
            or len(grid["blocked"]) != w * h or not all(type(b) is bool for b in grid["blocked"])
            or len(grid["ground"]) != w * h or not all(g in GROUND for g in grid["ground"])
            or grid["objective"] != report["objective"]):
        raise ValueError("invalid grid or objective")
    agents = scene["agents"]
    if not agents or len(agents) != len(actors):
        raise ValueError("missing actor profiles")
    groups = set()
    for agent, profile in zip(agents, actors):
        if (agent["kind"] not in KINDS or not uint(agent["group"], 65535)
                or not position(agent["pos"], w * cell, h * cell) or not finite(agent["heading"])
                or (agent["goal"] is not None and not position(agent["goal"], w * cell, h * cell))
                or not vector(profile, 4) or min(profile) <= 0):
            raise ValueError("invalid actor or profile")
        groups.add(agent["group"])
    for key in ("capture", "facility", "independent", "priority", "rally_radius", "deadline",
                "escort", "shuttle"):
        if rules[key] != report["objective"][key]:
            raise ValueError(f"inconsistent objective: {key}")
    for change in rules["ground_changes"]:
        if (not uint(change["tick"], scene["ticks"]) or not cells(change["cells"], w * h)
                or change["ground"] not in GROUND):
            raise ValueError("invalid ground change")
    for change in rules["changes"]:
        if (not uint(change["tick"], scene["ticks"]) or not cells(change["cells"], w * h)
                or type(change["blocked"]) is not bool):
            raise ValueError("invalid road change")
    for life in rules["lifetimes"]:
        if (life["group"] not in groups or not uint(life["spawn"]) or not uint(life["remove"])
                or life["spawn"] > life["remove"]):
            raise ValueError("invalid lifetime")
    for leg in rules["orders"]:
        if (leg["group"] not in groups or not uint(leg["start"], scene["ticks"])
                or not uint(leg["end"]) or leg["start"] >= leg["end"]
                or not vector(leg["from"], 2) or not vector(leg["to"], 2)):
            raise ValueError("invalid scheduled order")
    for group, tick in rules["releases"]:
        if group not in groups or not uint(tick, scene["ticks"]):
            raise ValueError("invalid release")
    return w * cell, h * cell


def validate_frames(frames, ticks, count, width, height):
    samples = max(1, POSE_BUDGET // count)
    stride = max(3, (ticks + samples - 1) // samples)
    if not isinstance(frames, list) or len(frames) != (ticks + stride - 1) // stride:
        raise ValueError("wrong number of pose samples")
    for i, frame in enumerate(frames, 1):
        poses = frame["poses"]
        if (not uint(frame["tick"]) or frame["tick"] != min(ticks, i * stride)
                or not isinstance(poses, list) or len(poses) != 3 * count
                or not all(type(v) is int and VACANT <= v < 2**31 for v in poses)):
            raise ValueError(f"invalid pose sample {i}")
        for j in range(0, len(poses), 3):
            x, y, heading = poses[j:j + 3]
            if x == VACANT:
                if y or heading:
                    raise ValueError("invalid vacant slot")
            elif not (0 <= x <= width * 10 and 0 <= y <= height * 10):
                raise ValueError(f"out-of-bounds pose in sample {i}")


def validate_measurements(rows, report):
    ticks = report["ticks"]
    if (not isinstance(rows, list) or len(rows) != ticks
            or any(not isinstance(row, list) or len(row) != 3 or not all(map(uint, row))
                   or row[1] > row[0] for row in rows)):
        raise ValueError("invalid per-tick measurements")
    outcome = report["outcome"]
    if (rows[-1][2] != outcome["final_overlaps"]
            or not isclose(sum(r[2] for r in rows) / HZ, outcome["overlap_pair_s"], rel_tol=1e-6)):
        raise ValueError("overlaps disagree with the referee")
    # This replay is a separate execution. Check its own timing statistics
    # against its microsecond samples, allowing for rounding at recording time.
    for column, stage in enumerate(("tick", "planner")):
        cost = report[stage]
        validate_cost(cost, ticks)
        samples = sorted(row[column] for row in rows)
        for rank, key in ((50, "p50_ms"), (95, "p95_ms"), (99, "p99_ms"), (100, "peak_ms")):
            observed = samples[(ticks * rank + 99) // 100 - 1]
            if abs(cost[key] * 1000 - observed) > 0.500001:
                raise ValueError(f"{stage} {key} disagrees with measurements")


def validate_recording(data, expected):
    scene, report = data["scene"], data["report"]
    ticks = scene["ticks"]
    # The benchmark stores every deterministic report field in result.
    if (data["version"] != 3 or data["hz"] != HZ or not uint(ticks) or not ticks
            or ticks != report["ticks"] or scene["name"] != report["scene"]
            or data["seed"] != str(report["seed"]) or data["order"] != str(report["order"])
            or {k: v for k, v in report.items() if k not in ("tick", "planner")} != expected):
        raise ValueError("wrong recording version, timebase or public reference case")
    count = len(scene["agents"])
    width, height = validate_scene(scene, data["actors"], report)
    validate_frames(data["frames"], ticks, count, width, height)
    validate_measurements(data["measurements"], report)
    size = len(scene["grid"]["blocked"])
    for key in ("orders", "tiles"):
        previous = 0
        if not isinstance(data[key], list):
            raise ValueError(f"invalid {key}")
        for tick, a, b in data[key]:
            if not uint(tick, ticks + 1) or tick < previous:
                raise ValueError(f"invalid {key} timestamp")
            previous = tick
            if key == "orders":
                if not uint(a, count) or (b is not None and not position(b, width, height)):
                    raise ValueError("invalid order target")
            elif not cells(a, size) or not cells(b, size):
                raise ValueError("invalid terrain delta")
