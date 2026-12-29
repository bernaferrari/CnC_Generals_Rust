"""Shareable offline reports. Only escaped text is taken from submissions."""
from html import escape
from pathlib import Path

import plots
from leaderboard import MIN_LAYOUTS, RESAMPLES

ICON = """<svg viewBox="0 0 48 36" fill="#ff733c" aria-hidden="true">
<path d="M1 33 14 3h9L10 33zm13 0L27 3h9L23 33zm13 0L40 3h7L34 33z"/>
</svg>"""


def page(title, tag, subtitle, sections, footer, suite=None):
    css = Path(__file__).with_name("report.css").read_text(encoding="utf-8")
    nav = "".join(f'<a href="#{k}">{label}</a>' for k, label, _ in sections)
    if suite:
        nav = (f'<a class="return" href="./index.html?suite={escape(suite, quote=True)}#leaderboard">'
               '← Leaderboard</a>' + nav)
    blocks = "".join(f'<section id="{key}">{body}</section>' for key, _, body in sections)
    return f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>{title} · Traffic Challenge</title><style>{css}</style></head>
<body><header><div class="wrap"><div class="brand">{ICON}Traffic Challenge
<span class="badge">{tag}</span></div><h1>{title}</h1><p>{subtitle}</p></div></header>
<nav><div class="wrap">{nav}</div></nav>
<main>{blocks}<footer>{footer}</footer></main></body></html>"""


def table(head, rows, cls=""):
    labels = "".join(f'<th scope="col">{h}</th>' for h in head)
    body = "".join("<tr>" + "".join(f"<td>{v}</td>" for v in r) + "</tr>" for r in rows)
    return (f'<div class="scroll {cls}" tabindex="0"><table><thead><tr>{labels}</tr></thead>'
            f'<tbody>{body}</tbody></table></div>')


def count(n, noun):
    return f"{n:,} {noun}" if n == 1 else f"{n:,} {noun}s"


def change(n):
    if n is None:
        return "—"
    cls = "win" if n > 0 else "loss" if n < 0 else "muted"
    return f'<span class="{cls}">{n:+.2f}</span>'


def bounds(interval):
    return "—" if interval is None else f"{interval[0]:.2f} to {interval[1]:.2f}"


def display(n, fmt=".2f"):
    return "—" if n is None else format(n, fmt)


def memory(n):
    return "—" if n is None else f"{n / 1048576:.2f}"


def place(s):
    return '<span class="place">' + str(s["rank"] or "–") + '</span>'


def status(s):
    if s["budget_failures"]:
        return '<span class="chip bad">' + escape(" · ".join(s["budget_failures"])) + '</span>'
    return '<span class="chip">' + ("Frontier" if s["pareto"] else "Pass") + '</span>'


def standings(entries, failed):
    rows = []
    for e in entries:
        s = e["summary"]
        rows.append([place(s) + escape(e["name"]), f'<span class="score">{s["score"]:.2f}</span>',
                     bounds(s["score_ci95"]), f'{s["settled"]:,} / {s["ordered"]:,}',
                     display(s["mean_worst_formation"], ".1%"), f'{s["worst_p95_ms"]:.3f}',
                     memory(s["peak_memory_bytes"]), status(s)])
    html = table(["Solver", "Score", "95% interval", "Settled", "Weakest group",
                  "Tick p95 · ms", "MiB", "Budget"], rows) if entries else ""
    html += ('<p class="note">Each course counts equally. Weakest group averages the lowest '
             'formation arrival rate per case. Tick time shows the slowest case after taking '
             'the median across repeats. Memory is peak guest linear memory.</p>')
    for e in failed:
        html += f'<p class="warning"><b>{escape(e["name"])} failed</b> {escape(e["error"])}</p>'
    return html


def tradeoffs(entries):
    common = ('<div class="panel"><h3>Score and tick cost</h3>'
              '<p class="note">Higher and further left is better. The dashed line joins '
              'qualifying solvers that no other entry beats on both axes. Hollow marks exceed '
              'a budget. Horizontal axis in milliseconds.</p>' + plots.scatter(entries) + '</div>')
    if len(entries[0]["scaling"]) > 1:
        right = ('<h3>Scaling curve</h3><p class="note">Population on a log scale against '
                 'p95 tick time in ms. The dashed line is the 30 Hz limit.</p>' + plots.scaling(entries))
    else:
        right = ('<h3>What counts as a slow tick?</h3><p>At 30 Hz a tick gets 33⅓ ms. '
                 'Four consecutive misses disqualify a run even when its p95 passes. '
                 'Each measure uses the median of repeats on the same case.</p>'
                 '<p>Open Inspect runs to compare early and late tick times, memory growth '
                 'and the first stalls for each solver.</p>')
    budget = ('<p>Qualifying entries need zero wall violations, p95 ≤ 33⅓ ms, '
              'p99 ≤ 66⅔ ms, peak ≤ 250 ms and at most three consecutive late ticks.</p>')
    costs = cost_table("Solver", [(e["name"], e["summary"]) for e in entries])
    return f'<div class="split">{common}<div class="panel">{right}</div></div>{budget}{costs}'


def cost_table(label, items):
    rows = []
    for name, s in items:
        rows.append([escape(name), *[display(s[k], ".3f") for k in (
            "worst_p50_ms", "worst_p95_ms", "worst_p99_ms", "worst_peak_ms",
            "worst_planner_p95_ms", "worst_planner_p99_ms")],
            f'{s["late_ticks"]:,} / {s["ticks"]:,}', display(s["worst_late_streak"], ","),
            *[display(s[k], ".3f") for k in ("first_decile_p95_ms", "last_decile_p95_ms")],
            memory(s["peak_memory_bytes"]), memory(s["memory_growth_bytes"]),
            display(s["peak_tick_fuel"], ","), display(s["fuel"], ",")])
    return table([label, "p50 ms", "p95 ms", "p99 ms", "Peak ms", "Plan p95 ms", "Plan p99 ms",
                  "Late / ticks", "Longest streak", "First 10% p95", "Last 10% p95",
                  "MiB peak", "MiB growth", "Peak tick fuel", "Total fuel"], rows)


def controls(courses):
    rows = []
    for name, s in courses.items():
        c = s["control"]
        if c is None:
            continue
        rows.append([escape(name), display(c["score"]), f'{c["clean_finishes"]}/{c["cases"]}',
                     c["stuck_units"], *[display(c[k]) for k in ("worst_stall_s",
                     "worst_no_progress_s", "p95_delay_s", "p99_delay_s", "response_s",
                     "formation_recovery_s")], c["stop_starts"], c["heading_reversals"],
                     c["route_reversals"], c["overshoots"], display(c["idle_drift"])])
    if not rows:
        return ""
    return ('<p>Movement quality · Cases without surviving orders are omitted. Counts are totals. '
            'Stall, no progress, delay and formation times show the worst case. '
            'Score, response and drift show case means.</p>' +
            table(["Course", "Control", "Clean runs", "Stuck", "Stall s", "No progress s",
                   "Delay p95 s", "Delay p99 s", "Response s", "Regroup s", "Restarts",
                   "Steering flips", "Reversals", "Overshoots", "Idle drift"], rows))


def comparisons(entries, reference):
    if not reference or not entries[0]["paired"]:
        return "<p>Reference unavailable. Paired comparison omitted.</p>"
    rows = []
    for e in entries:
        delta, s = e["paired"], e["summary"]
        rows.append([escape(e["name"]), change(delta["delta"]), bounds(delta["delta_ci95"]),
                     f'{delta["wins"]} / {delta["ties"]} / {delta["losses"]}',
                     change(delta["worst_regression"]), display(s["max_order_spread"]),
                     f'{s["layout_sd"]:.2f}', s["starved_cases"]])
    return (f'<h2>Matched cases against {escape(reference)}</h2>' +
            table(["Solver", "Gain", "95% gain interval", "W / T / L", "Worst loss",
                   "Order swing", "Layout SD", "Starved cases"], rows) +
            f'<p class="note">Gain is the mean score difference on identical cases. Intervals use '
            f'{RESAMPLES:,} paired bootstrap samples, resampling whole layouts with their courses '
            f'and permutations. Fewer than {MIN_LAYOUTS} distinct layouts yield no interval. '
            'Treat small samples as exploratory. Order swing is the largest score range from '
            'relabeling actors. A starved case has a formation with no arrivals.</p>')


def matrix(entries):
    rows = []
    for name in entries[0]["courses"]:
        scores = [e["courses"][name]["score"] for e in entries]
        best = max(scores)
        cells = [f'<span class="heat{" best" if v == best else ""}" style="--fill:{v:.2f}%">{v:.2f}</span>'
                 for v in scores]
        rows.append([escape(name), *cells])
    return ('<h2>Course scores</h2><p>Each bar spans 100 points. Darker bars mark the '
            'highest score on each course, including entries outside the time budget.</p>' +
            table(["Course"] + [escape(e["name"]) for e in entries], rows, "matrix"))


def first_incident(result):
    incidents = result["outcome"].get("incidents", [])
    if not incidents:
        return "—"
    event = min(incidents, key=lambda i: i["started_at_seconds"])
    return (f'{escape(event["event"])} at {event["started_at_seconds"]:.1f} s '
            f'· {event["affected_units"]:,} affected')


def mission_details(courses):
    goals = (("priority_fraction", "Priority"), ("escort_fraction", "Escort"),
             ("on_time_fraction", "On time"), ("capture_fraction", "Best hold"),
             ("first_order_fraction", "Initial order progress"), ("order_credit", "Formation orders"))
    rows = [[escape(name), label, f'{course[key]:.1%}']
            for name, course in courses.items() for key, label in goals if course[key] is not None]
    for name, course in courses.items():
        if course["independent"]:
            rows.append([escape(name), "Neutral arrivals", f'{course["independent_settled"]}/{course["independent"]}'])
        if course["exposure_s_per_unit"] is not None:
            rows.append([escape(name), "Exposure per unit", f'{course["exposure_s_per_unit"]:.2f} s'])
    return ('<p>Mission details</p>' + table(["Course", "Objective", "Credit"], rows)
            if rows else "")


def details(e):
    s = e["summary"]
    rows = []
    for name, c in e["courses"].items():
        rows.append([escape(name), f'{c["score"]:.2f}', f'{c["settled"]:,}/{c["ordered"]:,}',
                     display(c["mean_worst_formation"], ".1%"), f'{c["safe_arrivals"]:.1%}',
                     f'{c["unproductive_s_per_unit"]:.1f}', f'{c["jam_s_per_unit"]:.1f}',
                     f'{c["turn_deg_per_unit"]:.0f}°', f'{c["jerk_per_unit"]:.1f}',
                     f'{c["recovery_s"]:.2f}', f'{c["correction_per_unit"]:.1f}', c["final_overlaps"], display(c["jobs_per_minute"], ".1f"),
                     f'{c["worst_p95_ms"]:.3f}'])
    out = [f'<details><summary>{escape(e["name"])}<span class="muted">'
           f'{s["final_overlaps"]:,} final overlaps · {s["wall_ticks"]:,} wall ticks · '
           f'{s["jobs_completed"]:,} completed jobs</span></summary><div class="inset">',
           table(["Course", "Score", "Settled", "Weakest", "Push-adjusted", "No progress s", "Jam s", "Turn", "Jerk", "Longest jam s", "Push / unit",
                  "Overlaps", "Jobs/min", "p95 ms"], rows), mission_details(e["courses"]),
           controls(e["courses"]),
           '<p>Timing and resources · Each column shows the worst case except late ticks, '
           'tick counts and total fuel, which are summed. Growth starts after the first plan.</p>',
           cost_table("Course", e["courses"].items())]
    if "cpu_seconds" in s:
        out.append(f'<p>Total judge CPU time across all repeats including compilation '
                   f'and scoring · {s["cpu_seconds"]:.2f} s</p>')
    if len(e["scaling"]) > 1:
        out += ['<p>Effective scaling exponent between neighboring population sizes. '
                'A value of 1 indicates linear tick cost over that interval.</p>',
                table(["Units", "Tick p95 ms", "Exponent", "MiB", "Budget"],
                      [[f'{p["units"]:,}', display(p["p95_ms"], ".3f"), display(p.get("exponent")),
                        memory(p["memory_bytes"]), "Pass" if p["qualified"] else "Over"]
                       for p in e["scaling"]])]
    worst = sorted((r["result"] for r in e["cases"]), key=lambda r: r["outcome"]["score"])[:5]
    out += ["<p>Lowest-scoring cases to replay</p>",
            table(["Course", "Seed", "Order", "Score", "Weakest group", "First incident"],
                  [[escape(r["scene"]), int(r["seed"]), int(r["order"]), f'{r["outcome"]["score"]:.2f}',
                    display(r["outcome"]["worst_formation"], ".1%") if r["outcome"]["ordered"] else "—",
                    first_incident(r)]
                   for r in worst]),
            f'<p>Module SHA-256 <code>{escape(e["sha256"])}</code></p></div></details>']
    return "".join(out)


def write_html(report, path, *, suite=None):
    entries = sorted((e for e in report["contestants"] if "summary" in e),
                     key=lambda e: (not e["summary"]["within_budget"], -e["summary"]["score"], e["name"]))
    failed = [e for e in report["contestants"] if "error" in e]
    pack = report["pack"]
    label = "Standard" if report["scene"] == "all" else report["scene"]
    if report.get("practice"):
        label = "Practice"
    subtitle = " · ".join([count(len(entries) + len(failed), "solver"),
                           count(len(pack["seeds"]), "seed"), count(len(pack["orders"]), "order"),
                           count(report["repeat"], "repeat")])
    sections = [("standings", "Standings", standings(entries, failed))]
    if entries:
        sections += [("tradeoffs", "Performance", tradeoffs(entries)),
                     ("paired", "Robustness", comparisons(entries, report.get("reference"))),
                     ("courses", "Course matrix", matrix(entries)),
                     ("inspect", "Inspect runs", "<h2>Inspect runs</h2>" + "".join(details(e) for e in entries))]
    footer = f'{escape(report["machine"])} · {escape(report["rustc"])}'
    for key, title in [("judge_sha256", "Judge"), ("pack_sha256", "Pack")]:
        if key in report:
            footer += f'<br>{title} SHA-256 <code>{escape(report[key])}</code>'
    tag = escape(pack["benchmark"] + " / " + label)
    title = "Solver leaderboard"
    if suite:
        label = {"reference": "Standard", "orders": "Tactics", "scale": "Load"}.get(suite, suite.title())
        title = escape(label) + " results"
    path.write_text(page(title, tag, subtitle, sections, footer, suite), encoding="utf-8")


def write_trials(data, path):
    rows, attempts = [], []
    for name, agent in sorted(data["agents"].items(), key=lambda pair: -pair[1]["median_gain"]):
        rows.append([escape(name), f'{agent["median_score"]:.2f}', change(agent["median_gain"]),
                     f'{agent["best"]:.2f}', f'{agent["regression_rate"]:.0%}', agent["failed"],
                     change(agent["gain_per_hour"]), change(agent["gain_per_usd"])])
        for i, trial in enumerate(agent["trials"], start=1):
            attempts.append([escape(name), i, escape(trial["module"] or "—"), f'{trial["score"]:.2f}',
                             change(trial["gain"]), display(trial["elapsed_seconds"]),
                             display(trial["cost_usd"]),
                             "—" if trial["failure"] else len(trial["regressed_courses"]),
                             (escape(trial["worst_course"]) + " " + change(trial["worst_course_delta"])
                              if trial["worst_course"] else "—"),
                             escape(trial["failure"] or "Pass")])
    sections = [("standings", "Standings",
                 table(["Agent", "Median", "Median gain", "Best", "Regressed", "Failed",
                        "Gain / hour", "Gain / USD"], rows) +
                 '<p>Failed and late attempts earn zero. Efficiency divides summed gains by total time '
                 'or spend. A dash indicates missing or zero exposure.</p>'),
                ("attempts", "All attempts", "<h2>All attempts</h2>" +
                 table(["Agent", "Run", "Module", "Score", "Gain", "Seconds", "USD",
                        "Courses lost", "Worst course loss", "Result"], attempts))]
    tag = f'{int(data["budget_seconds"]):,} seconds'
    if data["budget_usd"] is not None:
        tag += f' / USD {data["budget_usd"]:.2f}'
    layouts = len({seed >> 3 for seed in data["pack"]["seeds"]})
    subtitle = (f'{escape(data["evaluation"])} · {count(len(data["courses"]), "course")} · '
                f'{count(layouts, "layout")} · {count(len(data["pack"]["orders"]), "order")} · '
                f'{count(data["repeat"], "repeat")} · {count(len(rows), "agent")} · '
                f'{count(len(attempts), "attempt")} · {escape(data["starter"])} scored '
                f'{data["starter_score"]:.2f}')
    footer = "<br>".join(f'{label} SHA-256 <code>{escape(data[key])}</code>'
                         for label, key in (("Judge", "judge_sha256"), ("Pack", "pack_sha256"),
                                            ("Starter", "starter_sha256")) if data[key])
    path.write_text(page("Agent leaderboard", tag, subtitle, sections, footer), encoding="utf-8")
