"""Rank complete, matched case matrices. Python standard library only."""
from collections import defaultdict
from itertools import groupby
from math import fsum, log
from random import Random
from statistics import mean, median, pstdev

TICK_LIMIT = 1000 / 30
PEAK_LIMIT = 250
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
    p95 = max(med(r, "tick", "p95_ms") for r in rows)
    peak = max(med(r, "tick", "peak_ms") for r in rows)
    walls = sum(o["wall_ticks"] for o in outcomes)
    reasons = []
    if walls:
        reasons.append("terrain")
    if p95 > TICK_LIMIT:
        reasons.append("p95")
    if peak > PEAK_LIMIT:
        reasons.append("peak")
    by_order = defaultdict(list)
    for r in rows:
        case = r["result"]
        by_order[case.get("scene"), case.get("seed")].append(case["outcome"]["score"])
    spreads = [max(scores) - min(scores) for scores in by_order.values() if len(scores) > 1]
    resources = [r["result"].get("resources") or {} for r in rows]
    return {
        "score": mean(o["score"] for o in outcomes),
        "worst_score": min(o["score"] for o in outcomes),
        "settled": sum(o["settled"] for o in outcomes),
        "ordered": sum(o["ordered"] for o in outcomes),
        "mean_worst_formation": mean(o["worst_formation"] for o in outcomes),
        "min_formation": min(o["worst_formation"] for o in outcomes),
        "starved_cases": sum(o["worst_formation"] == 0 for o in outcomes),
        "final_overlaps": sum(o["final_overlaps"] for o in outcomes),
        "wall_ticks": walls,
        "worst_p95_ms": p95,
        "worst_planner_p95_ms": max((med(r, "planner", "p95_ms") for r in rows
                                     if "planner" in r["timings"][0]), default=None),
        "worst_peak_ms": peak,
        "within_budget": not reasons,
        "budget_failures": reasons,
        "mean_order_spread": mean(spreads) if spreads else None,
        "max_order_spread": max(spreads, default=None),
        "peak_memory_bytes": max((r["peak_memory_bytes"] for r in resources
                                  if "peak_memory_bytes" in r), default=None),
        "peak_tick_fuel": max((r["peak_tick_fuel"] for r in resources
                               if "peak_tick_fuel" in r), default=None),
        "fuel": sum(r.get("fuel", 0) for r in resources),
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
