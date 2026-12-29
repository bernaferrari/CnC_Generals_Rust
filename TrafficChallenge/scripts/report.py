"""Static results for local inspection. No JavaScript, network calls or external assets."""
from html import escape

STYLE = """
*{box-sizing:border-box}
body{font:15px/1.5 system-ui,sans-serif;background:#f5f5ee;color:#192f29;margin:0}
main{width:min(1120px,94%);margin:44px auto 80px}
h1{font-size:clamp(30px,5vw,54px);letter-spacing:-.045em;margin:0}
header{border-bottom:2px solid;margin-bottom:32px;padding-bottom:20px}
h2{letter-spacing:-.02em;margin-top:32px}
small,p{color:#4c625b}small{letter-spacing:.09em;text-transform:uppercase}
div{overflow:auto}table{border-collapse:collapse;width:100%;white-space:nowrap;text-align:right;
font-variant-numeric:tabular-nums}td,th{padding:11px 13px;border-bottom:1px solid #d0d8ce}
th{font-size:13px;font-weight:600;color:#455852}td:first-child,th:first-child{text-align:left}
tr:hover{background:#ebede4}strong{color:#125a3b}b{color:#9a371c}
summary{padding:12px 0;cursor:pointer;font-weight:600}
code{font-size:12px;overflow-wrap:anywhere}meter{width:84px;margin-right:12px}
"""


def table(head, rows):
    labels = "".join(f"<th>{h}</th>" for h in head)
    body = "".join("<tr>" + "".join(f"<td>{value}</td>" for value in r) + "</tr>" for r in rows)
    return f"<div><table><thead><tr>{labels}</tr></thead><tbody>{body}</tbody></table></div>"


def metrics(s):
    return [f"{s['score']:.2f}", f"{s['settled']:,} / {s['ordered']:,}",
            f"{s['mean_worst_formation']:.1%}", f"{s['final_overlaps']:,}",
            f"{s['worst_p95_ms']:.2f}", f"{s['worst_peak_ms']:.2f}",
            "<strong>Pass</strong>" if s["within_budget"] else "<b>Over budget</b>"]


def write_html(report, path):
    entries = sorted((e for e in report["contestants"] if "summary" in e),
                     key=lambda e: (e["summary"]["within_budget"], e["summary"]["score"]), reverse=True)
    pack = report["pack"]
    def count(n, noun):
        return f"{n} {noun}" if n == 1 else f"{n} {noun}s"

    subtitle = (f"{escape(pack['benchmark'])} &nbsp; / &nbsp; {escape(report['scene'])} &nbsp; / &nbsp; "
                f"{count(len(pack['seeds']), 'seed')} × {count(len(pack['orders']), 'order')} × {count(report['repeat'], 'run')}")
    page = ['<!doctype html><html lang="en"><meta charset="utf-8">',
            '<meta name="viewport" content="width=device-width,initial-scale=1">',
            f'<title>Traffic Challenge results</title><style>{STYLE}</style><main>',
            f'<header><small>{subtitle}</small><h1>Traffic Challenge</h1></header>']
    columns = ["Score", "Settled", "Weakest group", "Overlaps", "p95 ms", "Peak ms", "Budget"]
    page.append(table(["Planner", *columns],
                      [[escape(e["name"]), *metrics(e["summary"])] for e in entries]))
    page.append("<p>Weakest group averages the lowest formation arrival rate in each case. "
                "Overlaps sum final contact pairs. Timing shows the slowest case after taking the median "
                "across repeats. Only entries within budget qualify.</p>")
    for e in report["contestants"]:
        if "error" in e:
            page.append(f"<p><b>{escape(e['name'])} failed</b> {escape(e['error'])}</p>")
    if entries:
        page.append("<h2>Course scores</h2>")
        def score_cell(value):
            return f'<meter min="0" max="100" value="{value}"></meter>{value:.2f}'
        page.append(table(["Course"] + [escape(e["name"]) for e in entries],
                          [[escape(n)] + [score_cell(e["courses"][n]["score"]) for e in entries]
                           for n in entries[0]["courses"]]))
        page.append("<h2>Per-planner results</h2>")
    for entry in entries:
        page.append(f"<details><summary>{escape(entry['name'])}</summary>")
        page.append(table(["Course", *columns], [[escape(n), *metrics(s)] for n, s in entry["courses"].items()]))
        page.append(f"<p>Module SHA-256 <code>{escape(entry['sha256'])}</code></p></details>")
    page.append(f"<p>{escape(report['machine'])} · {escape(report['rustc'])}</p></main></html>")
    path.write_text("\n".join(page), encoding="utf-8")
