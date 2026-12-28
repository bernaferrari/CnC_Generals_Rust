"use strict";
const $ = (id) => document.getElementById(id);
let data,
  run,
  roster,
  selected = "",
  pair = null,
  view = "overview",
  previous = "",
  busy = false;
const num = (n) => n.toLocaleString("en-US");
const nameOf = (i) => roster[i][0];
const duration = (frames) => {
  const seconds = Math.floor((frames || 0) / 30);
  return Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
};
const date = (value) =>
  new Date(value).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
    second: "2-digit",
  });
const label = (s) => s[0].toUpperCase() + s.slice(1);
const limit = (n) => n / 60 + " min";
const paths = [
  "M12 2 14 5 15 10 22 15 22 17 14 15 14 19 17 21 7 21 10 19 10 15 2 17 2 15 9 10 10 5Z",
  "M3 21 14 10M3 16 11 8M8 21 16 13M16 2v4m6 2h-4m2-5-2 2M11 3l2 2m7 8-2-2",
  "M5 12a7 7 0 1 0 14 0 7 7 0 1 0-14 0M12 2v6m0 8v6M2 12h6m8 0h6M11 12h2",
  "M5 14h14a3 3 0 0 1 0 6H5a3 3 0 0 1 0-6ZM5 11l2-5h7l3 5ZM14 7l8-3M6 17h.1M12 17h.1M18 17h.1",
  "M3 14v-2a9 9 0 0 1 18 0v2M2 14h20v2H2ZM6 16l2 4h8l2-4M9 4v5m6-5v5",
  "M10 12a2 2 0 1 0 4 0 2 2 0 1 0-4 0M2 12a10 10 0 0 1 5-8.66l3 5.2L8 12ZM22 12a10 10 0 0 0-5-8.66l-3 5.2 2 3.46ZM7 20.66a10 10 0 0 0 10 0l-3-5.2h-4Z",
  "M2 12Q12 0 22 12Q12 24 2 12ZM9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0M3 21 21 3",
  "M13 7 15 5 19 9 17 11A7 7 0 1 1 13 7ZM6 13l2-2M18 5l2-2M14 2v1M21 7h1",
  "M5 11a7 7 0 1 1 14 0v3l-3 2v4H8v-4l-3-2ZM8 11h2m4 0h2M11 18v2m2-2v2",
];
const icon = (i) =>
  `<svg class="emblem team${Math.floor(i / 3)}" viewBox="0 0 24 24" aria-hidden="true"><path d="${paths[i]}"/></svg>`;
const general = (i) => `<span class="general">${icon(i)}${nameOf(i)}</span>`;
const options = (id, values, format = (x) => x) =>
  $(id).replaceChildren(...values.map((v) => new Option(format(v), v)));
const indices = paths.map((_, i) => i);

// A decorative wireframe horizon, independent of the map and match data.
function terrain() {
  const p = (x, y) => {
    const hill = (cx, cy, width, height) =>
      Math.exp(-(((x - cx) / width) ** 2 + ((y - cy) / height) ** 2));
    return [
      x + y * 3,
      90 +
        y * 3.7 -
        67 * hill(320, 8, 82, 10) -
        34 * hill(210, 15, 70, 8) -
        80 * hill(560, 15, 114, 13) +
        7 * Math.sin(x / 38 + y / 6),
    ]
      .map(Math.round)
      .join(",");
  };
  let lines = "";
  for (let y = 0; y <= 34; y++)
    for (let x = -110; x <= 700; x += 12) {
      lines += "M" + p(x, y) + "L" + p(x + 12, y) + "M" + p(x, y) + "L" + p(x, y + 1);
    }
  $("terrain").innerHTML = `<path d="${lines}"/>`;
}
function setup() {
  options("map", data.maps);
  options("difficulty", data.levels);
  $("difficulty").value = "Medium";
  options("seconds", data.limits, (x) =>
    x === 6 ? "6 seconds · AI activity check" : x === 60 ? "1 minute" : x / 60 + " minutes",
  );
  $("seconds").value = 900;
  for (const id of ["first", "second"]) options(id, indices, nameOf);
  $("second").value = 3;
  configChanged();
}
function config() {
  const number = (id) => Number($(id).value);
  return {
    map: $("map").value,
    difficulty: $("difficulty").value,
    seed: number("seed"),
    repeats: number("repeats"),
    seconds: number("seconds"),
    pair: $("mode").value === "all" ? null : [number("first"), number("second")],
  };
}
function configChanged() {
  const c = config(),
    duplicate = c.pair && c.pair[0] === c.pair[1];
  for (const id of ["first", "second"]) $(id).parentElement.hidden = !c.pair;
  $("submit").disabled = !!duplicate;
  $("summary").textContent = duplicate
    ? "Choose two different generals."
    : num((c.pair ? 2 : 72) * c.repeats) +
      " games · Each matchup runs twice per seed with positions swapped. " +
      (c.seconds === 6
        ? "This short check measures startup activity only."
        : "Timeouts and draws are excluded from win rates.");
}

const decided = (m) => m.result === "left" || m.result === "right";
const noBuildingCredit = (m) => decided(m) && m.stats.every((s) => s.razed === 0);
const between = (m, i, j) => (m.left === i && m.right === j) || (m.right === i && m.left === j);
const statsOf = (m, i) => m.stats?.[m.left === i ? 0 : 1];
function summarize(matches, i) {
  const games = matches.filter((m) => m.left === i || m.right === i);
  const complete = games.filter(decided),
    wins = complete.filter((m) => m[m.result] === i).length;
  const actions = games.map((m) => statsOf(m, i)?.actions).filter(Number.isFinite);
  return {
    i,
    games: games.length,
    wins,
    losses: complete.length - wins,
    rate: complete.length ? wins / complete.length : null,
    actions: actions.length ? actions.reduce((a, b) => a + b, 0) / actions.length : null,
  };
}
function color(value, metric) {
  if (value == null) return "";
  const t = metric === "wins" ? Math.abs(value - 0.5) * 2 : value;
  const hue = metric === "wins" && value < 0.5 ? "#cf5844" : "#20a986";
  return `background:color-mix(in srgb, ${hue} ${Math.round(78 * t)}%, #242c34)`;
}
function renderGrid(matches) {
  const mode = $("metric").value;
  const cells = indices.map((i) =>
    indices.map((j) =>
      summarize(
        matches.filter((m) => between(m, i, j)),
        i,
      ),
    ),
  );
  const max = Math.max(1, ...cells.flat().map((c) => c[mode] || 0));
  const short = ["AIR", "LAS", "SW", "TNK", "INF", "NUK", "STL", "DEM", "TOX"];
  const head = indices.map((i) => `<th title="${nameOf(i)}">${icon(i)}${short[i]}</th>`).join("");
  const rows = cells
    .map(
      (row, i) =>
        `<tr><th>${general(i)}</th>` +
        row
          .map((c, j) => {
            if (i === j) return '<td class="self"></td>';
            const value = mode === "wins" ? c.rate : c[mode],
              live = run?.live && between(run.live, i, j);
            const display =
              value == null || !c.games
                ? "–"
                : mode === "wins"
                  ? Math.round(value * 100) + "%"
                  : mode === "actions"
                    ? value.toFixed(1)
                    : value;
            const shade = mode === "wins" || value == null ? value : value / max;
            const title = `${nameOf(i)} vs ${nameOf(j)} · ${c.wins} wins, ${c.losses} losses, ${c.games} games`;
            return `<td><button data-pair="${i},${j}" aria-label="${title} · ${display}" title="${title}" class="${live ? "playing" : ""}" style="${c.games ? color(shade, mode) : ""}" ${c.games ? "" : "disabled"}>${display}</button></td>`;
          })
          .join("") +
        "</tr>",
    )
    .join("");
  $("grid").innerHTML =
    `<table><thead><tr><th>VS</th>${head}</tr></thead><tbody>${rows}</tbody></table>`;
  const description =
    mode === "wins"
      ? "Row general’s wins ÷ decided games"
      : mode === "actions"
        ? "Average AI actions by row general"
        : "Games per pairing, both positions";
  $("legend").innerHTML =
    `<span>${description}</span><span class="scale">${mode === "wins" ? "0%" : 0}<i class="${mode}"></i>${mode === "wins" ? "100%" : Number(max.toFixed(1))}</span>`;
  const rank = indices.map((i) => summarize(matches, i));
  const activity = mode === "actions" || !rank.some((c) => c.rate != null);
  const key = activity ? "actions" : "rate";
  rank.sort((a, b) => (b[key] ?? -1) - (a[key] ?? -1));
  const top = Math.max(1, ...rank.map((c) => c.actions || 0));
  $("rankTitle").textContent = activity ? "AI activity" : "Standings";
  $("rankCount").textContent = activity ? "AVG / GAME" : "W – L";
  $("ranks").innerHTML = rank
    .map((c) => {
      const value = c[key];
      const text = value == null ? "–" : activity ? value.toFixed(1) : Math.round(value * 100) + "%";
      const width = (100 * (value || 0)) / (activity ? top : 1);
      return `<div class="rank">${general(c.i)}<div class="track"><i style="width:${width}%"></i></div><b>${text}</b><small>${activity ? c.games + " played" : c.wins + " – " + c.losses}</small></div>`;
    })
    .join("");
  $("rankNote").textContent = !matches.length
    ? "Start a run to compare all nine generals."
    : activity
      ? "Mean actions recorded by each AI controller."
      : "Win rates exclude draws and timeouts.";
}
function result(m) {
  return decided(m) ? nameOf(m[m.result]) + " won" : label(m.result);
}
function renderLog() {
  const filter = $("filter").value;
  $("clear").hidden = !pair;
  if (pair) $("clear").textContent = pair.map(nameOf).join(" vs ") + " ×";
  const accepts = (m) => {
    if (filter === "win") return decided(m);
    if (filter === "review") return noBuildingCredit(m);
    return !filter || filter === m.result;
  };
  const rows = (run?.matches || [])
    .map((m, i) => {
      if ((pair && !between(m, ...pair)) || !accepts(m)) return "";
      return `<tr><td>${m.number ?? i + 1}</td><td>${general(m.left)}</td><td>${general(m.right)}</td><td>${m.seed}</td><td>${duration(m.frame)}</td><td class="${decided(m) ? "positive" : ""}">${result(m)}</td><td><button class="secondary" data-index="${i}">Details</button></td></tr>`;
    })
    .reverse()
    .join("");
  $("records").innerHTML = rows
    ? `<table><thead><tr>${["#", "Position 1", "Position 2", "Seed", "Time", "Result", ""].map((x) => "<th>" + x + "</th>").join("")}</tr></thead><tbody>${rows}</tbody></table>`
    : '<p class="empty">No matching games yet.</p>';
}
function detail(m) {
  const labels = {
    actions: "AI actions",
    cash: "Cash",
    units: "Units built",
    structures: "Structures built",
    kills: "Units destroyed",
    razed: "Buildings destroyed",
    collected: "Resources collected",
    spent: "Resources spent",
  };
  const row = (title, cell) =>
    `<tr><th>${title}</th>${(m.stats || []).map((s) => `<td>${cell(s)}</td>`).join("")}</tr>`;
  let rows = Object.entries(labels)
    .map(([key, title]) => row(title, (s) => (s[key] == null ? "–" : num(s[key]))))
    .join("");
  // Old histories only contain score counters. Never infer an elimination from them.
  if (m.stats?.some((s) => s.elimination)) {
    rows += row("Elimination", ({ elimination: event }) => {
      if (event?.cause.source === "player_kill") return "Script order";
      if (event?.cause.source !== "victory") return "–";
      if (event.cause.rules === "NO_BUILDINGS") return "No qualifying buildings";
      if (event.cause.rules === "NO_UNITS") return "No units";
      return "No qualifying objects";
    });
    for (const [key, title] of [
      ["frame", "Elimination frame"],
      ["live_structures", "Buildings before cleanup"],
      ["victory_buildings", "Counted for victory"],
    ])
      rows += row(title, (s) => (s.elimination ? num(s.elimination[key]) : "–"));
  }
  $("stats").innerHTML =
    `<p>${result(m)} · ${duration(m.frame)} · Seed ${m.seed}</p><table><thead><tr><th></th><th>${general(m.left)}</th><th>${general(m.right)}</th></tr></thead><tbody>${rows}</tbody></table>`;
  if (m.error) $("stats").textContent = m.error;
  $("detail").showModal();
}
function render() {
  const focused = document.activeElement?.dataset;
  const cfg = run?.config,
    matches = run?.matches.filter((m) => m.result !== "error") || [],
    count = matches.length;
  const wins = matches.filter(decided).length,
    draws = matches.filter((m) => m.result === "draw").length;
  const total = run?.total || 72,
    live = run?.live;
  $("scope").textContent = cfg?.pair ? "HEAD TO HEAD" : "ROUND ROBIN";
  $("state").textContent = label(run?.status || "Ready");
  $("title").textContent = cfg?.map || "All nine generals";
  $("meta").textContent = cfg
    ? [
        cfg.pair ? cfg.pair.map(nameOf).join(" vs ") : "9 generals",
        cfg.difficulty + " AI",
        cfg.seconds === 6 ? "6s activity check" : limit(cfg.seconds) + " limit",
        cfg.repeats === 1 ? "Seed " + cfg.seed : cfg.repeats + " seeds from " + cfg.seed,
      ].join("   ·   ")
    : "36 matchups   ·   Both starting positions   ·   Original balance";
  $("export").disabled = !run;
  $("history").hidden = !run;
  if (data.history[0] !== $("history").options[0]?.value) options("history", data.history, date);
  $("history").value = run?.id || "";
  $("start").disabled = busy;
  $("start").textContent = data.active
    ? data.active === run?.id
      ? "Stop run"
      : "View live run"
    : "+  New run";
  $("metrics").innerHTML = [
    ["Games played", num(count) + `<small> / ${num(total)}</small>`],
    ["Decided", num(wins)],
    ["Draws", num(draws)],
    ["Timeouts", num(count - wins - draws)],
    ["Avg. game time", count ? duration(matches.reduce((t, m) => t + m.frame, 0) / count) : "–"],
  ]
    .map(([k, v]) => `<div><span>${k}</span><strong>${v}</strong></div>`)
    .join("");
  $("metrics").style.setProperty("--progress", (100 * count) / total + "%");
  $("live").hidden = !live;
  if (live)
    $("live").innerHTML =
      `<span class="status">Game ${live.number ?? count + 1}</span>${general(live.left)} vs ${general(live.right)}<span>${live.frame ? duration(live.frame) + " · " + live.stats.map((s) => s.actions ?? "–").join(" / ") + " AI actions" : "Loading map…"}</span>`;
  const flagged = matches.filter(noBuildingCredit).length;
  $("review").hidden = !flagged || view !== "overview";
  $("review").textContent =
    `In ${flagged} of ${wins} decided games, neither AI received credit for destroying a building. Review games →`;
  $("panels").hidden = view !== "overview";
  $("matches").hidden = view !== "log";
  for (const id of ["overview", "log"]) $(id).setAttribute("aria-pressed", String(id === view));
  if (view === "overview") renderGrid(matches);
  else renderLog();
  if (focused?.pair)
    document.querySelector(`[data-pair="${focused.pair}"]`)?.focus({ preventScroll: true });
  if (focused?.index)
    document.querySelector(`[data-index="${focused.index}"]`)?.focus({ preventScroll: true });
}
function showError(message) {
  $("alert").hidden = !message;
  $("alert").textContent = message || "";
}
let sequence = 0;
async function refresh(force = false) {
  const ticket = ++sequence;
  try {
    const response = await fetch("/state?" + selected);
    if (!response.ok) throw Error();
    const incoming = await response.json();
    if (ticket !== sequence) return;
    $("connection").textContent = "Local engine";
    $("connection").classList.add("online");
    const changed = run?.id !== incoming.run?.id;
    data = incoming;
    if (!roster) {
      roster = data.generals;
      setup();
    }
    run = data.run;
    const key = [
      run?.id,
      run?.status,
      run?.matches.length,
      run?.live?.frame,
      data.history.length,
      data.active,
    ].join("/");
    if (!force && previous === key) return;
    if (changed || !previous) {
      $("filter").value = "";
      pair = null;
      $("metric").value =
        run?.config.seconds === 6 || (run?.status === "complete" && !run.matches.some(decided))
          ? "actions"
          : "wins";
    }
    previous = key;
    showError(run?.error);
    render();
  } catch (e) {
    previous = "";
    $("connection").textContent = "Disconnected";
    $("connection").classList.remove("online");
    $("start").disabled = true;
    showError("Cannot load the local dashboard. Check that Balance Lab is running.");
    console.error(e);
  }
}
async function post(action, body = {}) {
  if (busy) return;
  busy = true;
  $("start").disabled = true;
  try {
    const response = await fetch("/" + action, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    const value = await response.json();
    if (!response.ok) throw Error(value.error || "Could not update the run");
    selected = "";
    view = "overview";
    pair = null;
  } catch (e) {
    showError(e.message);
    return;
  } finally {
    busy = false;
    $("start").disabled = false;
  }
  await refresh(true);
}
$("start").onclick = () => {
  if (!data.active) {
    $("setup").showModal();
    return;
  }
  if (data.active !== run.id) {
    selected = "";
    refresh(true);
    return;
  }
  if (confirm("Stop this run? Completed games will be saved.")) post("stop");
};
$("settings").oninput = configChanged;
$("settings").onsubmit = (e) => {
  e.preventDefault();
  $("setup").close();
  post("start", config());
};
document.querySelectorAll(".close").forEach((b) => (b.onclick = () => b.closest("dialog").close()));
$("history").onchange = (e) => {
  selected = e.target.value;
  refresh(true);
};
$("metric").onchange = render;
$("filter").onchange = renderLog;
$("review").onclick = () => {
  pair = null;
  $("filter").value = "review";
  view = "log";
  render();
};
$("clear").onclick = () => {
  pair = null;
  renderLog();
};
for (const id of ["overview", "log"])
  $(id).onclick = () => {
    if (data) {
      view = id;
      render();
    }
  };
$("grid").onclick = (e) => {
  const key = e.target.closest("[data-pair]")?.dataset.pair;
  if (key) {
    pair = key.split(",").map(Number);
    $("filter").value = "";
    view = "log";
    render();
  }
};
$("records").onclick = (e) => {
  const index = e.target.closest("[data-index]")?.dataset.index;
  if (index != null) detail(run.matches[index]);
};
$("export").onclick = () => {
  const a = document.createElement("a");
  a.download = "balance-" + run.id.replaceAll(":", "-") + ".json";
  a.href = URL.createObjectURL(
    new Blob([JSON.stringify({ generals: roster, ...run }, null, 2)], { type: "application/json" }),
  );
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
};
terrain();
async function poll() {
  await refresh();
  setTimeout(poll, data?.active ? 1000 : 3000);
}
poll();
