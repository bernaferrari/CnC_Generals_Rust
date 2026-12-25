"""Drive native GPUI input, pause and save/restore in a private Lone Eagle match.

Run from GeneralsRust with installed retail content and a gpui-menu binary
built with debug assertions enabled for generals_main (for gpui_pointer).
"""

import argparse
from pathlib import Path
import time

import sample_world_presentation as world


def check(binary):
    args = world.parse_args([
        "--binary", str(binary), "--lone-eagle", "--direct", "--require-worker",
        "--hud-backend", "gpui", "--quality", "light", "--world-scale", "70",
    ])
    with world.private_game_host(args, options="AutosaveMinutes = 0\n") as (game, directory, _, _):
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
        world.send(directory, "gpui_pointer|right_down|860|420")
        try:
            for x in range(850, 730, -10):
                world.send(directory, f"gpui_pointer|right_drag|{x}|420")
                time.sleep(0.025)
            until(lambda row: row["camera_target"] != before["camera_target"],
                  "movement from a GPUI drag (requires debug assertions)")
        finally:
            world.send(directory, "gpui_pointer|right_up|740|420")

        advance(3)
        world.follow_unit(game, directory, target=(575, 1650))
        advance(3)
        command("pause", "pause_ok:paused")
        command("pause", "pause_ok:resumed")
        advance(3)
        saved = command("quicksave", "save_ok:quicksave")
        later = advance(30)
        restored = command("quickload", "load_ok:quicksave")
        if not 0 < int(restored["logic_frame"]) < int(later["logic_frame"]):
            raise RuntimeError("Load reported success without returning to the saved timeline")
        resumed = advance(6)
        if int(resumed["logic_frame"]) <= int(restored["logic_frame"]):
            raise RuntimeError("Worker did not advance the restored world")
        world.follow_unit(game, directory, target=(615, 1710))
        print(f"Saved at {saved['logic_frame']}, advanced to {later['logic_frame']}, "
              f"loaded at {restored['logic_frame']}, resumed through {resumed['logic_frame']}")

    if game.returncode:
        raise RuntimeError(f"Game exited with status {game.returncode}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    check(parser.parse_args().binary)
