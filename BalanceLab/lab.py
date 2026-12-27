"""Loopback-only Balance Lab tournament coordinator. Requires Python 3.10+."""

import argparse
import json
import os
import subprocess
import threading
import webbrowser
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent
ENGINE = ROOT.parent / "GeneralsRust"
WORKER = (
    ENGINE / "target/debug" / ("balance_lab.exe" if os.name == "nt" else "balance_lab")
)
GENERALS = [
    ("Air Force", "USA", "FactionAmericaAirForceGeneral"),
    ("Laser", "USA", "FactionAmericaLaserGeneral"),
    ("Superweapon", "USA", "FactionAmericaSuperWeaponGeneral"),
    ("Tank", "China", "FactionChinaTankGeneral"),
    ("Infantry", "China", "FactionChinaInfantryGeneral"),
    ("Nuke", "China", "FactionChinaNukeGeneral"),
    ("Stealth", "GLA", "FactionGLAStealthGeneral"),
    ("Demolition", "GLA", "FactionGLADemolitionGeneral"),
    ("Toxin", "GLA", "FactionGLAToxinGeneral"),
]
MAPS = ["Tournament Desert", "Lone Eagle"]
LEVELS = ["Easy", "Medium", "Hard"]
LIMITS = [6, 60, 300, 900, 1800, 3600]


def schedule(config):
    if not isinstance(config, dict) or config.keys() != {
        "map",
        "difficulty",
        "seed",
        "repeats",
        "seconds",
        "pair",
    }:
        raise ValueError("Expected a tournament configuration")
    if config["map"] not in MAPS or config["difficulty"] not in LEVELS:
        raise ValueError("Unknown map or AI difficulty")
    if type(config["seconds"]) is not int or config["seconds"] not in LIMITS:
        raise ValueError("Invalid simulation limit")
    for key, maximum in [("seed", 4294967295), ("repeats", 20)]:
        if type(config[key]) is not int or not 1 <= config[key] <= maximum:
            raise ValueError(f"{key} must be between 1 and {maximum}")
    n = len(GENERALS)
    pair = config["pair"]
    if pair is None:
        # Cyclic differences cover every unordered pair once for an odd roster.
        # Each pass gives all nine generals time on both sides of the map.
        pairs = [(i, (i + d) % n) for d in range(1, n // 2 + 1) for i in range(n)]
    elif (
        isinstance(pair, list)
        and len(pair) == 2
        and pair[0] != pair[1]
        and all(type(i) is int and 0 <= i < n for i in pair)
    ):
        pairs = [pair]
    else:
        raise ValueError("Choose two different generals")
    return [
        {"left": a, "right": b, "seed": (config["seed"] - 1 + r) % 4294967295 + 1}
        for r in range(config["repeats"])
        for i, j in pairs
        for a, b in [(i, j), (j, i)]
    ]


def simulate(worker, config, match):
    request = dict(
        templates=[GENERALS[match[k]][2] for k in ("left", "right")],
        map=config["map"],
        difficulty=config["difficulty"],
        seed=match["seed"],
        frames=config["seconds"] * 30,
    )
    worker.stdin.write(json.dumps(request) + "\n")
    worker.stdin.flush()
    for line in worker.stdout:
        if line.startswith("LAB "):
            event = json.loads(line[4:])
            yield {**match, **event}
            if event["result"] != "running":
                return
    raise RuntimeError(
        f"Engine exited ({worker.wait()}). Check the terminal and retail install."
    )


class Lab:
    def __init__(self, folder, workers=1):
        self.folder = folder
        folder.mkdir(exist_ok=True)
        self.lock = threading.Lock()
        self.parallelism = workers
        self.workers = set()
        self.current = None
        self.history = {}
        for path in sorted(folder.glob("*.json")):
            run = json.loads(path.read_text())
            if run["status"] == "running":
                run.update(status="interrupted", live=None)
            self.history[run["id"]] = run
            self.current = run

    def save(self):
        path = self.folder / (self.current["id"].replace(":", "-") + ".json")
        temp = path.with_suffix(".tmp")
        temp.write_text(json.dumps(self.current))
        temp.replace(path)

    def snapshot(self, selected):
        with self.lock:
            active = (
                self.current
                if self.current and self.current["status"] == "running"
                else None
            )
            return json.dumps(
                dict(
                    generals=GENERALS,
                    maps=MAPS,
                    levels=LEVELS,
                    limits=LIMITS,
                    active=active and active["id"],
                    history=list(reversed(self.history)),
                    run=self.history.get(selected, self.current),
                )
            ).encode()

    def start(self, config):
        matches = schedule(config)
        with self.lock:
            if self.current and self.current["status"] == "running":
                raise ValueError("A tournament is already running")
            if not WORKER.is_file():
                raise ValueError("Run BalanceLab/play.command to build the worker")
            key = (
                datetime.now(timezone.utc)
                .isoformat(timespec="milliseconds")
                .replace("+00:00", "Z")
            )
            run = dict(
                id=key,
                config=config,
                status="running",
                total=len(matches),
                matches=[],
                live=None,
                parallel=min(self.parallelism, len(matches)),
            )
            self.history[key] = self.current = run
            self.save()
            queue = iter(enumerate(matches, start=1))
            playing = {}
            for _ in range(run["parallel"]):
                threading.Thread(
                    target=self.drive, args=(run, queue, playing), daemon=True
                ).start()

    def finish(self, status, error=None):
        # Caller owns the lock. A stopped run cannot publish into a later one.
        self.current.update(status=status, live=None)
        if error:
            self.current["error"] = error
        for worker in self.workers:
            if worker.poll() is None:
                worker.terminate()
        self.workers.clear()
        self.save()

    def stop(self):
        with self.lock:
            if self.current and self.current["status"] == "running":
                self.finish("stopped")

    def drive(self, run, queue, playing):
        try:
            with subprocess.Popen(
                [WORKER],
                cwd=ENGINE,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                text=True,
            ) as worker:
                try:
                    with self.lock:
                        if run["status"] != "running":
                            return
                        self.workers.add(worker)
                    while True:
                        with self.lock:
                            if run["status"] != "running":
                                return
                            job = next(queue, None)
                            if job is None:
                                return
                            number, match = job
                            match["number"] = number
                            playing[number] = match
                            run["live"] = playing[min(playing)]
                        for event in simulate(worker, run["config"], match):
                            with self.lock:
                                if run["status"] != "running":
                                    return
                                if event["result"] == "running":
                                    playing[number] = event
                                    run["live"] = playing[min(playing)]
                                    continue
                                del playing[number]
                                run["matches"].append(event)
                                run["live"] = playing[min(playing)] if playing else None
                                if event["result"] == "error":
                                    self.finish("failed", event["error"])
                                    return
                                if len(run["matches"]) == run["total"]:
                                    self.finish("complete")
                                    return
                                self.save()
                finally:
                    with self.lock:
                        self.workers.discard(worker)
                    if worker.poll() is None:
                        worker.terminate()
        except Exception as error:
            with self.lock:
                if run["status"] == "running":
                    self.finish("failed", str(error))


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, body, mime="application/json", code=200):
        self.send_response(code)
        self.send_header("Content-Type", mime + "; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Frame-Options", "DENY")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path, _, selected = self.path.partition("?")
        if path == "/state":
            self.reply(self.server.lab.snapshot(selected))
        elif path in ("/", "/app.js", "/style.css"):
            file = ROOT / "web" / ("index.html" if path == "/" else path[1:])
            self.reply(
                file.read_bytes(),
                {".html": "text/html", ".js": "text/javascript", ".css": "text/css"}[
                    file.suffix
                ],
            )
        else:
            self.send_error(404)

    def do_POST(self):
        host = self.headers.get("Host")
        if (
            host
            not in {
                f"{name}:{self.server.server_port}"
                for name in ("127.0.0.1", "localhost")
            }
            or self.headers.get("Origin", f"http://{host}") != f"http://{host}"
            or self.headers.get_content_type() != "application/json"
        ):
            return self.send_error(403)
        try:
            size = int(self.headers.get("Content-Length", 0))
            if not 0 < size <= 2048:
                raise ValueError("Invalid request size")
            data = json.loads(self.rfile.read(size))
            if self.path == "/start":
                self.server.lab.start(data)
            elif self.path == "/stop":
                self.server.lab.stop()
            else:
                return self.send_error(404)
        except (ValueError, OSError) as error:
            return self.reply(json.dumps({"error": str(error)}).encode(), code=400)
        self.reply(b"{}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=4188)
    parser.add_argument("--no-open", action="store_true")
    parser.add_argument(
        "--workers",
        type=int,
        choices=range(1, 9),
        default=min(4, max(1, (os.cpu_count() or 2) // 2)),
    )
    args = parser.parse_args()
    with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
        server.lab = Lab(ROOT / ".runs", args.workers)
        url = f"http://127.0.0.1:{server.server_port}"
        print(f"Balance Lab   {url}", flush=True)
        if not args.no_open:
            webbrowser.open(url)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            server.lab.stop()
