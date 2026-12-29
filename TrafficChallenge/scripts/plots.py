"""Accessible, network-free SVG charts for solver results."""
from html import escape
from math import log10

COLORS = ("#64e2b3", "#c29dff", "#ff9562", "#67b7ff", "#f19ad8", "#d1e584", "#ff858c")


def series(entries):
    for i, entry in enumerate(entries):
        yield entry, COLORS[i % len(COLORS)], escape(entry["name"])


def legend(entries):
    return '<div class="legend">' + "".join(
        f'<span><span class="dot" style="--ink:{color}"></span>{name}</span>'
        for _, color, name in series(entries)) + '</div>'


def plot(label, x_ticks, y_ticks):
    yield (f'<svg class="chart" viewBox="0 0 500 246" role="img" aria-label="{label}">'
           f'<title>{label}</title><g fill="#afb8c6">')
    for x, text in x_ticks:
        yield f'<text x="{x:.1f}" y="236" text-anchor="middle">{text}</text>'
    for y, text in y_ticks:
        yield (f'<path d="M45 {y:.1f}H472" stroke="#303945"/>'
               f'<text x="37" y="{y+4:.1f}" text-anchor="end">{text}</text>')
    yield '</g>'


def scatter(entries):
    limit = max(e["summary"]["worst_p95_ms"] for e in entries) * 1.12 or 1
    x = lambda v: 45 + 427 * v / limit
    y = lambda v: 209 - v * 1.85
    parts = list(plot("Score by worst p95 tick cost",
                      [(x(limit * i / 4), f"{limit * i / 4:.3g}") for i in range(5)],
                      [(y(v), v) for v in range(0, 101, 20)]))
    points = [(x(e["summary"]["worst_p95_ms"]), y(e["summary"]["score"]))
              for e in entries if e["summary"]["pareto"]]
    if points:
        path = " ".join(f"{a:.1f},{b:.1f}" for a, b in sorted(points))
        parts.append(f'<polyline fill="none" points="{path}" stroke="#54cba4" stroke-dasharray="5 4"/>')
    for e, color, name in series(entries):
        s = e["summary"]
        cost, score = s["worst_p95_ms"], s["score"]
        fill = color if s["within_budget"] else "#13171d"
        parts.append(f'<circle cx="{x(cost):.1f}" cy="{y(score):.1f}" r="5.5" fill="{fill}" '
                     f'stroke="{color}" stroke-width="2"><title>{name} · {cost:.3f} ms · '
                     f'{score:.2f} points</title></circle>')
    return "".join(parts) + '</svg>' + legend(entries)


def scaling(entries):
    counts = [p["units"] for p in entries[0]["scaling"]]
    lower, upper = log10(min(counts)), log10(max(counts))
    limit = max([1000 / 30] + [p["p95_ms"] for e in entries for p in e["scaling"]]) * 1.08
    x = lambda n: 45 + 427 * (log10(n) - lower) / (upper - lower)
    y = lambda t: 209 - 185 * t / limit
    parts = list(plot("Tick cost by population, log scale",
                      [(x(n), n if n < 1000 else f"{n//1000}k") for n in counts],
                      [(y(limit * i / 4), f"{limit * i / 4:.3g}") for i in range(5)]))
    parts.append(f'<path d="M45 {y(1000 / 30):.1f}H472" stroke="#ff9562" stroke-dasharray="5 4"/>')
    for e, color, name in series(entries):
        path = " ".join(f'{x(p["units"]):.1f},{y(p["p95_ms"]):.1f}' for p in e["scaling"])
        parts.append(f'<polyline points="{path}" fill="none" stroke="{color}" stroke-width="2"/>')
        for p in e["scaling"]:
            parts.append(f'<circle cx="{x(p["units"]):.1f}" cy="{y(p["p95_ms"]):.1f}" '
                         f'r="4" fill="{color}"><title>{name} · {p["units"]:,} actors · '
                         f'{p["p95_ms"]:.3f} ms</title></circle>')
    return "".join(parts) + '</svg>' + legend(entries)
