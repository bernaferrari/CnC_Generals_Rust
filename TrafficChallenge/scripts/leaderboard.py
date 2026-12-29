"""Rank complete, matched case matrices. Python standard library only."""
from collections import defaultdict
from itertools import groupby
from math import fsum, isfinite, log
from random import Random
from statistics import mean, median, pstdev

TICK_LIMIT = 1000 / 30
P99_LIMIT = 2 * TICK_LIMIT
PEAK_LIMIT = 250
STREAK_LIMIT = 3
RESAMPLES = 2000
MIN_LAYOUTS = 4


def interval(clusters):
    """Resample whole layouts, never extra orders, repeats or individual agents."""
    if len(clusters) < MIN_LAYOUTS:
        return None
    rng = Random(0x7AFF1C)
    # A custom pack may include more orientations of one layout. Keep each
    # seed equally weighted in every draw, just as in the published score.
    groups = [(fsum(group), len(group)) for group in clusters]
    estimates = []
    for _ in range(RESAMPLES):
        scores, sizes = zip(*rng.choices(groups, k=len(groups)))
        estimates.append(fsum(scores) / sum(sizes))
    estimates.sort()
    cut = RESAMPLES // 40
    return [estimates[cut], estimates[-cut - 1]]


def med(row, stage, metric):
    return median(t[stage][metric] for t in row["timings"])


def validate_cost(cost, ticks):
    """A histogram alone cannot recover streaks. Require the referee's ordered counters."""
    times = ("p50_ms", "p95_ms", "p99_ms", "peak_ms")
    samples = (*times, "mean_ms", "first_decile_p95_ms", "last_decile_p95_ms")
    if any(type(cost.get(k)) not in (int, float) or not isfinite(cost[k])
           or cost[k] < 0 for k in samples):
        raise ValueError("missing or invalid timing sample")
    values = [cost[k] for k in times]
    if values != sorted(values) or any(cost[k] > cost["peak_ms"] for k in samples):
        raise ValueError("inconsistent timing percentiles")
    late, streak = cost.get("late_ticks"), cost.get("longest_late_streak")
    if (type(late) is not int or type(streak) is not int or not 0 <= streak <= late <= ticks
            or late > streak * (ticks - late + 1)):
        raise ValueError("inconsistent late tick count or streak")
    for rank, value in zip((50, 95, 99, 100), values):
        on_time = (rank * ticks + 99) // 100 <= ticks - late
        if on_time != (value <= TICK_LIMIT):
            raise ValueError("timing percentile contradicts late tick count")


def validate_resources(row):
    result = row["result"]
    ticks = result.get("ticks")
    if type(ticks) is not int or ticks <= 0 or not row["timings"]:
        raise ValueError("missing measured ticks")
    for sample in row["timings"]:
        for stage in ("planner", "tick"):
            validate_cost(sample.get(stage, {}), ticks)
        if any(sample["planner"][k] > sample["tick"][k] for k in sample["planner"]):
            raise ValueError("planner timing exceeds tick timing")
    usage = result.get("resources", {})
    keys = ("first_tick_memory_bytes", "peak_memory_bytes", "peak_tick_fuel", "fuel")
    if (any(type(usage.get(k)) is not int or usage[k] < 0 for k in keys)
            or usage["first_tick_memory_bytes"] > usage["peak_memory_bytes"]
            or not usage["peak_tick_fuel"] <= usage["fuel"] <= ticks * usage["peak_tick_fuel"]):
        raise ValueError("inconsistent Wasm resources")


def control_metrics(outcomes):
    eligible = [o for o in outcomes if o["ordered"]]
    controls = [o["control"] for o in eligible if "control" in o]
    if not controls:
        return None
    if len(controls) != len(eligible):
        raise ValueError("incomplete control measurements")
    return {
        "clean_finishes": sum(c["clean_finish"] for c in controls),
        "cases": len(controls),
        **{k: mean(c[k] for c in controls) for k in ("score", "response_s", "idle_drift")},
        **{k: sum(c[k] for c in controls) for k in ("stuck_units", "stop_starts",
            "heading_reversals", "route_reversals", "overshoots")},
        **{k: max(c[k] for c in controls) for k in ("worst_stall_s", "worst_no_progress_s",
            "p95_delay_s", "p99_delay_s", "formation_recovery_s")},
    }


def timing_metrics(rows):
    # Take the median within each case first. Pooling ticks or taking the
    # median across cases would let cheap courses mask one unplayable map.
    def worst(key, stage="tick"):
        return max(med(r, stage, key) for r in rows)

    return {
        "worst_p50_ms": worst("p50_ms"),
        "worst_p95_ms": worst("p95_ms"),
        "worst_p99_ms": worst("p99_ms"),
        "worst_peak_ms": worst("peak_ms"),
        "worst_planner_p95_ms": worst("p95_ms", "planner"),
        "worst_planner_p99_ms": worst("p99_ms", "planner"),
        "worst_late_streak": worst("longest_late_streak"),
        "late_ticks": sum(med(r, "tick", "late_ticks") for r in rows),
        "ticks": sum(r["result"]["ticks"] for r in rows),
        "first_decile_p95_ms": worst("first_decile_p95_ms"),
        "last_decile_p95_ms": worst("last_decile_p95_ms"),
    }


def summarize(rows):
    """Equally weighted courses × seeds × permutations. Repeats only affect cost."""
    outcomes = [r["result"]["outcome"] for r in rows]

    def objective_mean(flag, key):
        active = []
        for row in rows:
            result = row["result"]
            value = result.get("objective", {}).get(flag)
            # Group zero is an active priority. Only the shuttle flag is boolean.
            if value is not None and value is not False:
                active.append(result["outcome"][key])
        return mean(active) if active else None
    field = [o["field"] for o in outcomes if "field" in o]

    def field_mean(key, applies):
        active = [r["result"]["outcome"]["field"][key] for r in rows
                  if applies(r["result"])]
        return mean(active) if active else None

    orders = [mean(f["order_credits"]) for f in field if f.get("order_credits")]
    timing = timing_metrics(rows)
    walls = sum(o["wall_ticks"] for o in outcomes)
    reasons = []
    if walls:
        reasons.append("terrain")
    if timing["worst_p95_ms"] > TICK_LIMIT:
        reasons.append("p95")
    if timing["worst_p99_ms"] > P99_LIMIT:
        reasons.append("p99")
    if timing["worst_late_streak"] > STREAK_LIMIT:
        reasons.append("streak")
    if timing["worst_peak_ms"] > PEAK_LIMIT:
        reasons.append("peak")
    by_order = defaultdict(list)
    for r in rows:
        case = r["result"]
        by_order[case.get("scene"), case.get("seed")].append(case["outcome"]["score"])
    spreads = [max(scores) - min(scores) for scores in by_order.values() if len(scores) > 1]
    resources = [r["result"]["resources"] for r in rows]
    weakest = [o["worst_formation"] for o in outcomes if o["ordered"]]
    return {
        "score": mean(o["score"] for o in outcomes),
        "worst_score": min(o["score"] for o in outcomes),
        "settled": sum(o["settled"] for o in outcomes),
        "ordered": sum(o["ordered"] for o in outcomes),
        "mean_worst_formation": mean(weakest) if weakest else None,
        "min_formation": min(weakest, default=None),
        "starved_cases": weakest.count(0),
        "final_overlaps": sum(o["final_overlaps"] for o in outcomes),
        "wall_ticks": walls,
        **timing,
        "control": control_metrics(outcomes),
        "memory_growth_bytes": max(r["peak_memory_bytes"] - r["first_tick_memory_bytes"]
                                   for r in resources),
        "within_budget": not reasons,
        "budget_failures": reasons,
        "mean_order_spread": mean(spreads) if spreads else None,
        "max_order_spread": max(spreads, default=None),
        "peak_memory_bytes": max(r["peak_memory_bytes"] for r in resources),
        "peak_tick_fuel": max(r["peak_tick_fuel"] for r in resources),
        "fuel": sum(r["fuel"] for r in resources),
        "jobs_completed": sum(o.get("jobs_completed", 0) for o in outcomes),
        **{k: mean(o.get(k, 0) for o in outcomes)
           for k in ("jam_s_per_unit", "turn_deg_per_unit", "jerk_per_unit",
                     "recovery_s", "unproductive_s_per_unit", "safe_arrivals", "correction_per_unit")},
        "independent": sum(f["independent"] for f in field),
        "independent_settled": sum(f["independent_settled"] for f in field),
        "order_credit": mean(orders) if orders else None,
        "capture_fraction": field_mean("capture_fraction", lambda r: r.get("objective", {}).get("capture") is not None),
        "first_order_fraction": field_mean("first_order_fraction", lambda r: r.get("redirected")),
        "exposure_s_per_unit": field_mean("exposure_s_per_unit", lambda r: r.get("exposure_zone")),
        "jobs_per_minute": objective_mean("shuttle", "jobs_per_minute"),
        "priority_fraction": objective_mean("priority", "priority_fraction"),
        "escort_fraction": objective_mean("escort", "escort_fraction"),
        "on_time_fraction": objective_mean("deadline", "on_time_fraction"),
    }


def by_layout(scores):
    # Different orientations of the same layout are one bootstrap cluster.
    groups = defaultdict(list)
    for seed, score in scores:
        groups[seed >> 3].append(score)
    return [groups[k] for k in sorted(groups)]


def paired(entry, ref):
    """Key by course, layout and actor permutation. Never compare by row position."""
    def scores(e):
        return {(r["scene"], r["seed"], r["order"]): r["outcome"]["score"]
                for r in (row["result"] for row in e["cases"])}
    ours = scores(entry)
    theirs = scores(ref)
    if ours.keys() != theirs.keys() or len(ours) != len(entry["cases"]) or len(theirs) != len(ref["cases"]):
        raise ValueError("comparisons require matched, unique cases")
    deltas = [ours[k] - theirs[k] for k in ours]
    groups = by_layout((key[1], d) for key, d in zip(ours, deltas))
    return {
        "reference": ref["name"],
        "delta": mean(deltas),
        "delta_ci95": interval(groups),
        "wins": sum(d > 0 for d in deltas),
        "ties": deltas.count(0),
        "losses": sum(d < 0 for d in deltas),
        "worst_regression": min(0, min(deltas)),
    }


def scaling(courses):
    """Adjacent effective scaling exponents for the controlled stress workload."""
    points = []
    for name, s in courses.items():
        if not name.startswith("stress-"):
            continue
        units = int(name.removeprefix("stress-"))
        points.append({"units": units, "p95_ms": s["worst_p95_ms"],
                       "memory_bytes": s["peak_memory_bytes"], "qualified": s["within_budget"]})
    points.sort(key=lambda p: p["units"])
    for a, b in zip(points, points[1:]):
        if a["p95_ms"] > 0 and b["p95_ms"] > 0:
            b["exponent"] = log(b["p95_ms"] / a["p95_ms"]) / log(b["units"] / a["units"])
    return points


def rank(report, reference=None):
    entries = [e for e in report["contestants"] if "cases" in e]
    by_name = {e["name"]: e for e in entries}
    ref = by_name.get(reference or "starter.wasm")
    if not reference and entries and not ref:
        ref = entries[0]
    report["reference"] = ref["name"] if ref else reference
    for entry in entries:
        by_course = defaultdict(list)
        for row in entry["cases"]:
            validate_resources(row)
            by_course[row["result"]["scene"]].append(row)
        entry["courses"] = {n: summarize(rows) for n, rows in by_course.items()}
        entry["summary"] = s = summarize(entry["cases"])
        clusters = by_layout((r["result"]["seed"], r["result"]["outcome"]["score"])
                             for r in entry["cases"])
        batches = entry.get("processes", [])
        if batches and all(b.get("cpu_seconds") is not None for b in batches):
            s["cpu_seconds"] = fsum(b["cpu_seconds"] for b in batches)
        s["score_ci95"] = interval(clusters)
        s["layout_count"] = len(clusters)
        s["layout_sd"] = pstdev(map(mean, clusters))
        entry["paired"] = paired(entry, ref) if ref else None
        entry["scaling"] = scaling(entry["courses"])
    entries.sort(key=lambda e: (not e["summary"]["within_budget"], -e["summary"]["score"], e["name"]))
    # The cost frontier contains every tie at a nondominated score and p95.
    best_time = float("inf")
    place = 1
    for (eligible, _), group in groupby((e["summary"] for e in entries),
                                        lambda s: (s["within_budget"], s["score"])):
        tied = list(group)
        fastest = min(s["worst_p95_ms"] for s in tied)
        for s in tied:
            s["rank"] = place if eligible else None
            s["pareto"] = eligible and s["worst_p95_ms"] == fastest < best_time
        best_time = min(best_time, fastest)
        place += len(tied)
    return entries
