"""Exercise the actual GPUI save boundary, including the worker and camera.

Run from GeneralsRust with installed game data. A fresh private profile receives
the checkpoint. The check deliberately waits for the normal simulation clock.
"""
import argparse
import json
import sys
from pathlib import Path

import sample_world_presentation as world


def check(binary, minutes):
    args = world.parse_args([
        "--binary", str(binary), "--lone-eagle", "--direct", "--no-vsync",
        "--hud-backend", "gpui", "--quality", "light", "--world-scale", "70",
    ])
    options = f"AutosaveMinutes = {minutes}\nAutosaveSlots = 3\n"
    with world.private_game_host(args, options=options) as (process, directory, _, _):
        def status():
            return world.read_status(directory / "status.txt")

        def tick():
            return int(status().get("logic_frame", 0))

        world.wait_for_match(process, directory, 0, args.scene)
        # Stay near the Lone Eagle command center. A dozer left in the middle
        # of the map can be destroyed before the checkpoint is even taken.
        world.follow_unit(process, directory, target=(575, 1650))
        period = minutes * 60 * 30
        save = directory / "user" / "Save" / "autosave_01.sav"

        def checkpoint():
            frame = tick()
            if save.is_file():
                if frame and frame < period:
                    raise RuntimeError(f"Early checkpoint at {frame}, expected at least {period}")
                return frame
            if frame > period + 300:
                raise RuntimeError(f"No automatic checkpoint by frame {frame}")
            return False

        written = world.wait_for(process, checkpoint, minutes * 150 + 60, "automatic save")
        size = save.stat().st_size
        if not size:
            raise RuntimeError("Empty checkpoint")
        world.wait_for(process, lambda: tick() >= written + 90, 30, "play past the checkpoint")
        before = tick()
        mobile = status().get("local_mobile_units")
        if mobile == "0":
            raise RuntimeError("The test lost its only mobile unit before loading")
        print(f"Checkpoint published at {written}, loading at {before}, mobile units {mobile}", file=sys.stderr)
        world.send(directory, f"load_game|slot={save.stem}")

        def restored():
            row = status()
            command = row.get("last_gameplay_cmd", "")
            if command.startswith("load_fail"):
                raise RuntimeError(command)
            if command == f"load_ok:{save.stem}" and row.get("state") == "InGame":
                return int(row["logic_frame"])
            return False

        after = world.wait_for(process, restored, 90, "restore the automatic checkpoint")
        if not period <= after < before:
            raise RuntimeError(f"Expected a rewind to the saved match, got {before} to {after}")
        world.wait_for(process, lambda: tick() > after + 25, 30, "advance the restored world")
        print(f"Restored tick {after}, mobile units {status().get('local_mobile_units')}", file=sys.stderr)
        world.follow_unit(process, directory, target=(615, 1710))
        return {"bytes": size, "published": written, "before_load": before,
                "restored": after, "resumed": tick(), "command": status().get("last_gameplay_cmd")}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/play/generals"))
    parser.add_argument("--minutes", type=int, choices=[1, 5], default=1)
    flags = parser.parse_args()
    print(json.dumps(check(flags.binary, flags.minutes)))
