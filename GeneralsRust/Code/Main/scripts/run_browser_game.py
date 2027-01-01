#!/usr/bin/env python3
"""Build the browser game and serve it with the archives of a local install.

Archives are streamed from the install. Nothing is copied. The script needs a
wasm-bindgen command of the version in Cargo.lock and a clang that targets
WebAssembly.
"""

from __future__ import annotations

import argparse
import http.server
import json
import os
import re
import shutil
import subprocess
from pathlib import Path
from urllib.parse import quote, unquote, urlsplit

from prepare_browser_skirmish_assets import ARCHIVE_NAME, pack_scripts

MAIN = Path(__file__).resolve().parents[1]
WORKSPACE = MAIN.parents[1]
TARGET = "wasm32-unknown-unknown"


def find_archives(installs: list[Path], skip: str | None) -> dict[str, Path]:
    """Archives in mount order.

    A folder gives priority to its first archive, and to the first folder. The
    page mounts archives from memory, where the last one wins.
    """
    archives: dict[str, Path] = {}
    for index, install in enumerate(installs):
        for path in sorted(install.glob("*.[bB][iI][gG]"), key=lambda path: path.name.lower()):
            if not (skip and re.search(skip, path.name, re.IGNORECASE)):
                # Both games have a Music.big.
                archives[f"base{index}/{path.name}" if index else path.name] = path
    return dict(reversed(archives.items()))


def cargo_metadata() -> dict:
    return json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1"], cwd=WORKSPACE))


def icon_directory(metadata: dict) -> Path:
    client = next(p for p in metadata["packages"] if p["name"] == "generals_main")
    node = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    kit = next(d["pkg"] for d in node[client["id"]]["deps"] if d["name"] == "gpui_kit")
    assets = {d["pkg"] for d in node[kit]["deps"]}
    package = next(p for p in metadata["packages"]
                   if p["id"] in assets and p["name"] == "gpui-kit-assets")
    return Path(package["manifest_path"]).parent / "assets"


def build(target: Path, release: bool) -> None:
    command = ["cargo", "build", "--locked", "--target", TARGET, "-p", "generals_main", "--bin", "generals"]
    subprocess.run(command + (["--release"] if release else []), cwd=WORKSPACE, check=True)
    module = target / TARGET / ("release" if release else "debug") / "generals.wasm"
    subprocess.run([os.environ.get("WASM_BINDGEN", "wasm-bindgen"), module, "--target", "web",
                    "--no-typescript", "--out-dir", target / "browser"], check=True)


def handler(pages: list[Path], archives: dict[str, Path], generated: dict[str, bytes]):
    class Handler(http.server.SimpleHTTPRequestHandler):
        def do_GET(self) -> None:
            name = unquote(urlsplit(self.path).path).lstrip("/") or "index.html"
            if name in generated:
                self.respond(len(generated[name]), name)
                self.wfile.write(generated[name])
                return
            path = archives.get(name.removeprefix("archives/")) if name.startswith("archives/") else next(
                (page / name for page in pages
                 if (page / name).resolve().is_relative_to(page.resolve()) and (page / name).is_file()), None)
            if path is None:
                self.send_error(404)
                return
            with path.open("rb") as source:
                self.respond(path.stat().st_size, name)
                shutil.copyfileobj(source, self.wfile, 1 << 20)

        def respond(self, size: int, name: str) -> None:
            self.send_response(200)
            self.send_header("Content-Type", self.guess_type(name))
            self.send_header("Content-Length", str(size))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()

        def log_message(self, *_) -> None:
            pass

    return Handler


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("install", type=Path, nargs="+",
                        help="Zero Hour folder, then the original Generals folder")
    parser.add_argument("--release", action="store_true", help="build with optimizations")
    parser.add_argument("--no-build", action="store_true", help="serve the last build")
    parser.add_argument("--skip", metavar="REGEX", help="leave out matching archives, for example '^(Speech|Music)'")
    parser.add_argument("--port", type=int, default=8080)
    args = parser.parse_args()

    archives = find_archives(args.install, args.skip)
    if not archives:
        parser.exit(1, "No BIG archives found in the given folders\n")
    manifest = [{"name": key, "url": f"archives/{quote(key)}"} for key in archives]
    manifest.append({"name": ARCHIVE_NAME, "url": ARCHIVE_NAME})
    generated = {
        "generals-assets.json": json.dumps(manifest).encode(),
        ARCHIVE_NAME: pack_scripts(args.install[0]),
    }
    metadata = cargo_metadata()
    target = Path(metadata["target_directory"])
    if not args.no_build:
        build(target, args.release)
    icons = icon_directory(metadata)
    pages = [MAIN / "web", target / "browser"]
    server = http.server.ThreadingHTTPServer(
        ("127.0.0.1", args.port), handler(pages + [icons.parent], archives, generated))
    print(f"Open http://127.0.0.1:{args.port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
