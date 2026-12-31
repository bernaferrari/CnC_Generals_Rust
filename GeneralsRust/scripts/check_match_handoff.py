"""Drive native GPUI input, pause and save/restore in a private Lone Eagle match.

Run from GeneralsRust with installed retail content and a gpui-menu binary
that supports GPUI control-file input.
Use --terrain for three same-map restores on a normal play build. That mode
reports CPU terrain update times, including command submission, not GPU time.
Both modes compare five seconds of ordered gameplay checksums and RNG state
against the uninterrupted match after issuing a move order.
"""

import argparse
import os
from pathlib import Path
import re
from statistics import median
import time

import sample_world_presentation as world


def check_frames(log_text, restores):
    """Compare the written snapshot and installed worlds before worker resumption."""
    events = re.findall(r"handoff (saved|restored)=(\d+)\b", log_text)
    if not events or events[0][0] != "saved" or int(events[0][1]) == 0:
        raise RuntimeError(f"Missing initial nonzero snapshot frame in {events}")
    frame = events[0][1]
    if events[1:] != [("restored", frame)] * restores:
        raise RuntimeError(f"Expected {restores} restores at frame {frame}, got {events[1:]}")
    return int(frame)


def check_continuation(log_text, restores, ticks):
    """Match each fixed step against the first uninterrupted run, ignoring poll lag."""
    frame = check_frames(log_text, restores)
    branches = re.split(r"handoff (?:saved|restored)=\d+\b", log_text)[1:]
    sample = re.compile(r"handoff tick=(\d+) crc=([0-9a-f]{8}) rng=(\[(?:[0-9a-f]{8}, ){5}[0-9a-f]{8}\])")
    expected = []
    for branch, text in enumerate(branches):
        rows = sample.findall(text)
        if len(rows) < ticks:
            raise RuntimeError(f"Branch {branch} recorded {len(rows)} of {ticks} required steps")
        for index, (tick, crc, rng) in enumerate(rows[:ticks]):
            target = frame + index + 1
            if int(tick) != target:
                raise RuntimeError(f"Branch {branch} expected frame {target}, got {tick}")
            if branch == 0:
                expected.append((crc, rng))
            elif (crc, rng) != expected[index]:
                raise RuntimeError(f"Restore {branch} diverged at frame {tick}, "
                                   f"expected {expected[index]}, got {(crc, rng)}")
    checksums = len({crc for crc, _ in expected})
    seeds = len({rng for _, rng in expected})
    if checksums < 2 or seeds < 2:
        raise RuntimeError(f"Insufficient gameplay variation ({checksums} checksums, {seeds} RNG states)")
    return frame, checksums, seeds


def check_terrain(log, restores):
    """Check structural work on first draw. Wall-clock speed varies by machine."""
    rows = [dict(re.findall(r"(\w+)=([^ ]+)", line))
            for line in log.read_text(errors="replace").splitlines()
            if "terrain_metrics frame=1 " in line]
    if len(rows) != restores + 1:
        raise RuntimeError(f"Expected one cold draw and {restores} restored draws, got {len(rows)}")
    for i, row in enumerate(rows):
        for field in ("material_reused", "corners_reused"):
            if row.get(field) != ("true" if i else "false"):
                raise RuntimeError(f"Unexpected {field} on draw {i}: {row}")
        if not 0 < int(row["uploaded_vertices"]) <= int(row["visible_vertices"]):
            raise RuntimeError(f"Unexpected terrain vertex count on draw {i}: {row}")
        if int(row["uploaded_indices"]) != 3 * int(row["visible_triangles"]):
            raise RuntimeError(f"Incomplete terrain on draw {i}: {row}")
    times = [float(row["update_ms"]) for row in rows[1:]]
    print(f"Terrain update cold {rows[0]['update_ms']} ms, restores {times} ms, "
          f"median {median(times):.2f} ms, last upload {rows[-1]['uploaded_vertices']} vertices")


def check(binary, *, terrain=False):
    args = world.parse_args([
        "--binary", str(binary), "--lone-eagle", "--direct", "--require-worker",
        "--hud-backend", "gpui", "--quality", "light", "--world-scale", "70",
    ] + (["--no-vsync"] if terrain else []))
    with world.private_game_host(args, handoff=True, options="AutosaveMinutes = 0\n") as (game, directory, log_path, _):
        def status():
            return world.read_status(directory / "status.txt")

        def until(predicate, description):
            def poll():
                row = status()
                return row if row and predicate(row) else None

            return world.wait_for(game, poll, 60, description)

        def advance(ticks):
            first = until(lambda row: row["state"] == "InGame", "unpaused gameplay")
            target = int(first["worker_ticks"]) + ticks
            return until(lambda row: int(row["worker_ticks"]) >= target and
                         int(row["windowed_presented_frames"]) > int(first["windowed_presented_frames"]),
                         f"worker tick {target} with a new draw")

        def command(name, expected):
            world.send(directory, name)

            def completed(row):
                result = row.get("last_gameplay_cmd", "")
                if "_fail" in result:
                    raise RuntimeError(f"{name} returned {result}")
                return result == expected

            return until(completed, expected)

        world.wait_for_match(game, directory, 0, args.scene)
        before = advance(6)
        if not terrain:
            world.send(directory, "gpui_pointer|right_down|860|420")
            try:
                for x in range(850, 730, -10):
                    world.send(directory, f"gpui_pointer|right_drag|{x}|420")
                    time.sleep(0.025)
                until(lambda row: row["camera_target"] != before["camera_target"],
                      "movement from a GPUI drag")
            finally:
                world.send(directory, "gpui_pointer|right_up|740|420")

            advance(3)
        world.follow_unit(game, directory, target=(575, 1650))
        advance(3)
        if not terrain:
            command("pause", "pause_ok:paused")
            command("pause", "pause_ok:resumed")
            advance(3)
        saved = command("quicksave", "save_ok:quicksave")
        restores = 3 if terrain else 1
        ticks = 150
        later = advance(ticks)
        for _ in range(restores):
            restored = command("quickload", "load_ok:quicksave")
            if not 0 < int(restored["logic_frame"]) < int(later["logic_frame"]):
                raise RuntimeError("Load reported success without returning to the saved timeline")
            resumed = advance(ticks)
            if int(resumed["logic_frame"]) <= int(restored["logic_frame"]):
                raise RuntimeError("Worker did not advance the restored world")
            print(f"Save observed at {saved['logic_frame']}, advanced to {later['logic_frame']}, "
                  f"load observed at {restored['logic_frame']}, resumed through {resumed['logic_frame']}")
            later = resumed
            if terrain:
                command("zoom|z=1.0", "camera_zoom_ok:1.000")
        frame, checksums, seeds = check_continuation(log_path.read_text(errors="replace"), restores, ticks)
        print(f"Restores verified: {restores}. Matched frame {frame} and the next {ticks} steps "
              f"({checksums} distinct world checksums, {seeds} distinct gameplay RNG states)")
        world.follow_unit(game, directory, target=(615, 1710))
        if terrain:
            advance(6)
            check_terrain(log_path, restores)

    if game.returncode:
        raise RuntimeError(f"Game exited with status {game.returncode}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--terrain", action="store_true",
                        help="measure repeated loads and verify terrain reuse without debug input")
    opts = parser.parse_args()
    os.environ["GENERALS_SIM_THREAD"] = "1"
    if opts.terrain:
        os.environ["GENERALS_TERRAIN_METRICS"] = "1"
    check(opts.binary, terrain=opts.terrain)
