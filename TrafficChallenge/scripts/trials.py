"""Aggregate independent coding attempts from one judge report and a trial ledger."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
from statistics import mean, median
import sys


def aggregate(report, ledger):
    if report["scene"] != "all":
        raise ValueError("agent comparisons require the complete course suite")
    entries = {e["name"]: e for e in report["contestants"]}
    base = entries.pop(ledger["starter"])["summary"]
    if not base["within_budget"]:
        raise ValueError("starter exceeded its budget on this runner")
    by_agent = defaultdict(list)
    budget = ledger["budget_seconds"]
    if type(budget) is not int or budget <= 0:
        raise ValueError("invalid common time budget")
    for trial in ledger["trials"]:
        module = trial["module"]
        elapsed = trial["elapsed_seconds"]
        if not (0 <= elapsed < float("inf")):
            raise ValueError("invalid elapsed time")
        entry = entries.pop(module) if module is not None else {}
        summary = entry.get("summary", {})
        valid = elapsed <= budget and summary.get("within_budget", False)
        by_agent[trial["agent"]].append(summary["score"] if valid else None)
    if entries:
        raise ValueError("unassigned modules in judge report")
    if not by_agent or len(set(map(len, by_agent.values()))) != 1:
        raise ValueError("use equal attempt counts per agent")
    results = {}
    for agent, trials in by_agent.items():
        scores = [value if value is not None else 0 for value in trials]
        results[agent] = {
            "attempts": len(scores), "failed": trials.count(None),
            "median_score": median(scores), "mean_score": mean(scores),
            "median_gain": median(scores) - base["score"], "best": max(scores),
            "scores": scores,
        }
    return {"budget_seconds": budget, "starter_score": base["score"], "agents": results}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("ledger", type=Path)
    args = parser.parse_args()
    try:
        print(json.dumps(aggregate(json.loads(args.report.read_text()), json.loads(args.ledger.read_text())),
                         indent=2, allow_nan=False))
    except (KeyError, OSError, TypeError, ValueError) as error:
        sys.exit(f"trials: {error}")
