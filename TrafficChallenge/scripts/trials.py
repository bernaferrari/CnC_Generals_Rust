"""Compare coding agents on matched attempts with a shared time and optional spend cap."""
import argparse
from collections import defaultdict
import json
from math import isfinite
from pathlib import Path
import re
from statistics import mean, median
import sys

from bench import PUBLIC_SEEDS, check_output, load_report, practice_suite, save
from report import write_trials


def amount(value, label):
    if type(value) not in (int, float) or not isfinite(value) or value < 0:
        raise ValueError(f"{label} must be a finite nonnegative number")
    return value


def evaluation(report, ledger):
    """Identify the workload independently of labels supplied by the runner."""
    if report["scene"] != "all":
        raise ValueError("agent comparisons require the complete practice or standard suite")
    practice = practice_suite(report["scene"], report["courses"])
    public_layouts = {seed >> 3 for seed in PUBLIC_SEEDS}
    public = any(seed >> 3 in public_layouts for seed in report["pack"]["seeds"])
    if "pack_sha256" in ledger:
        expected = ledger["pack_sha256"]
        if not isinstance(expected, str) or not re.fullmatch("[0-9a-f]{64}", expected):
            raise ValueError("pack_sha256 must be the published lowercase SHA-256 digest")
        if expected != report.get("pack_sha256"):
            raise ValueError("judge report does not match the ledger's pack commitment")
        if practice or public:
            raise ValueError("a committed round requires the full standard suite and fresh layouts")
        return "Standard · matched pack commitment"
    if practice:
        return "Practice · diagnostic"
    if public:
        return "Standard · includes public layouts"
    return "Standard · unverified pack"


def evaluate(trial, entry, baseline, budget, cap):
    elapsed = amount(trial["elapsed_seconds"], "elapsed_seconds")
    cost = trial.get("cost_usd")
    if cost is not None or cap is not None:
        cost = amount(cost, "cost_usd")
    summary = entry.get("summary", {})
    if elapsed > budget:
        reason = "time limit"
    elif cap is not None and cost > cap:
        reason = "spend limit"
    elif not trial["module"]:
        reason = "missing submission"
    elif not summary:
        reason = "judge error"
    elif not summary["within_budget"]:
        reason = "resource or terrain violation"
    else:
        reason = None
    score = summary["score"] if not reason else 0
    delta = score - baseline["summary"]["score"]
    regressions = {}
    if not reason:
        for name, course in baseline["courses"].items():
            loss = entry["courses"][name]["score"] - course["score"]
            if loss < 0:
                regressions[name] = loss
    worst = min(regressions, key=regressions.get, default=None)
    return {"module": trial["module"], "sha256": entry.get("sha256"), "failure": reason,
            "score": score, "gain": delta, "elapsed_seconds": elapsed, "cost_usd": cost,
            "regressed_courses": list(regressions),
            "worst_course": worst, "worst_course_delta": regressions.get(worst),
            "gain_per_hour": 3600 * delta / elapsed if elapsed else None,
            "gain_per_usd": delta / cost if cost else None}


def describe(attempts):
    scores = [a["score"] for a in attempts]
    gains = [a["gain"] for a in attempts]
    elapsed = sum(a["elapsed_seconds"] for a in attempts)
    costs = [a["cost_usd"] for a in attempts]
    total_cost = None if None in costs else sum(costs)
    return {
        "attempts": len(attempts), "failed": sum(a["failure"] is not None for a in attempts),
        "median_score": median(scores), "mean_score": mean(scores),
        "median_gain": median(gains), "mean_gain": mean(gains), "best": max(scores),
        "regression_rate": mean(value < 0 for value in gains),
        "improvement_rate": mean(value > 0 for value in gains),
        "gain_per_hour": 3600 * sum(gains) / elapsed if elapsed else None,
        "gain_per_usd": sum(gains) / total_cost if total_cost else None,
        "elapsed_seconds": elapsed, "cost_usd": total_cost, "scores": scores, "trials": attempts,
    }


def aggregate(report, ledger):
    label = evaluation(report, ledger)
    entries = {e["name"]: e for e in report["contestants"]}
    if len(entries) != len(report["contestants"]):
        raise ValueError("module filenames must be unique")
    base = entries.pop(ledger["starter"])
    if not base.get("summary", {}).get("within_budget"):
        raise ValueError("starter failed or exceeded its budget on this runner")
    by_agent = defaultdict(list)
    budget = ledger["budget_seconds"]
    cap = ledger.get("budget_usd")
    if type(budget) is not int or budget <= 0:
        raise ValueError("invalid common time budget")
    if cap is not None:
        amount(cap, "budget_usd")
    for trial in ledger["trials"]:
        agent = trial["agent"]
        if not isinstance(agent, str) or not agent.strip():
            raise ValueError("each trial needs an agent name")
        module = trial["module"]
        if module is not None and module not in entries:
            raise ValueError(f"unknown or reused module {module}")
        entry = entries.pop(module) if module is not None else {}
        by_agent[agent].append(evaluate(trial, entry, base, budget, cap))
    if entries:
        raise ValueError("unassigned modules in judge report")
    if not by_agent or len(set(map(len, by_agent.values()))) != 1:
        raise ValueError("use equal attempt counts per agent")
    results = {agent: describe(attempts) for agent, attempts in by_agent.items()}
    return {"evaluation": label, "budget_seconds": budget, "budget_usd": cap,
            "starter": ledger["starter"], "starter_score": base["summary"]["score"],
            "starter_sha256": base.get("sha256"),
            **{key: report.get(key) for key in ("judge_sha256", "pack", "pack_sha256", "courses",
                                                "repeat", "timeout_seconds", "machine", "rustc")},
            "agents": results}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("ledger", type=Path)
    parser.add_argument("--out", type=Path, help="write JSON and a shareable HTML report")
    args = parser.parse_args()
    data = aggregate(load_report(args.report), json.loads(args.ledger.read_bytes()))
    if not args.out:
        print(json.dumps(data, indent=2, allow_nan=False))
        return
    check_output(args.out, [args.report, args.ledger])
    save(args.out, data)
    write_trials(data, args.out.with_suffix(".html"))


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, TypeError, ValueError) as error:
        sys.exit(f"trials: {error}")
