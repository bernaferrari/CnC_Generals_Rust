#!/usr/bin/env python3
"""Build a local, trace-limited test installation from existing BIGF archives."""
import argparse
import json
from pathlib import Path
import shutil
import struct
import tempfile


def key(name):
    return name.replace("\\", "/").lower()


def observed(logs):
    result = set()
    for log in logs:
        with log.open(errors="replace") as stream:
            for line in stream:
                if "failed to load exact W3D companion '" in line:
                    name = line.partition("failed to load exact W3D companion '")[2].split("'")[0]
                    result.add("art/w3d/" + key(name))
                if "sprite_lite_assets" in line and "BIG member " in line:
                    result.add(key(line.partition("BIG member ")[2].strip()))
    if not any(path.endswith(".w3d") for path in result):
        raise ValueError("No model reads in trace. Set RUST_LOG=info,sprite_lite_assets=trace")
    return result


def keep(path, seen):
    # Rules and strings are also enumerated by directory. Preserve their
    # membership even if a particular skirmish did not open every definition.
    if path.endswith((".wav", ".mp3", ".bik", ".avi", ".sec")):
        return False
    if path.startswith("maps/"):
        # Mission overrides and localized strings can be loaded well after
        # startup. Keep siblings of a traced Maps/Name/Name.map together.
        folder = path.rpartition("/")[0]
        mission = folder + "/" + folder.rpartition("/")[2] + ".map"
        return path == "maps/mapcache.ini" or path in seen or (folder != "maps" and mission in seen)
    # W3D animation prewarming also looks up sibling geometry by stem,
    # including variants that may only be opened after the first frame.
    # Keep idle and construction poses even when random idle selection
    # or a worker's first build order changed between playthroughs.
    if path.endswith(("_sta.w3d", "_bda.w3d")):
        family = path.rsplit("_", 1)[0]
        if family + "_skl.w3d" in seen or family + "_skn.w3d" in seen:
            return True
    if path.endswith(".w3d") and "_a" in path:
        stem, suffix = path[:-4].rsplit("_a", 1)
        if suffix[:1].isdigit() and stem + ".w3d" in seen:
            return True
    if path.endswith((".ini", ".csf", ".wnd", ".str", ".pso", ".vso")):
        return True
    return path in seen


def subset(source, dest, seen):
    # Copy raw member payloads, including compressed members. Never expand
    # archive member names into filesystem paths.
    with source.open("rb") as src:
        magic, size, count, end = struct.unpack(">4s4sII", src.read(16))
        length = source.stat().st_size
        if magic != b"BIGF" or not 16 <= end <= min(length, 64 << 20):
            raise ValueError(f"Unexpected BIGF header in {source}")
        data = src.read(end - 16)
        pos = 0
        selected = []
        for _ in range(count):
            offset, n = struct.unpack_from(">II", data, pos)
            stop = data.index(0, pos + 8)
            raw = data[pos + 8:stop]
            pos = stop + 1
            if offset + n > length:
                raise ValueError(f"Truncated member in {source}")
            if keep(key(raw.decode("latin1")), seen):
                selected.append((offset, n, raw))
        if not selected:
            return
        # The retail index includes an eight-byte BIGF trailer.
        trailer = data[pos:]
        header = 16 + sum(9 + len(raw) for _, _, raw in selected) + len(trailer)
        cursor = (header + 3) & ~3
        index = bytearray()
        for _, n, raw in selected:
            index.extend(struct.pack(">II", cursor, n) + raw + b"\0")
            cursor = (cursor + n + 3) & ~3
        with dest.open("xb") as out:
            out.write(magic + struct.pack("<I", cursor) + struct.pack(">II", len(selected), header))
            out.write(index + trailer)
            out.write(bytes((-out.tell()) % 4))
            for offset, n, _ in selected:
                src.seek(offset)
                out.write(src.read(n))
                out.write(bytes((-out.tell()) % 4))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("zh", "base", "pack", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("logs", nargs="+", type=Path)
    args = parser.parse_args()
    seen = observed(args.logs)
    output = args.output.absolute()
    if output.exists():
        parser.error("Use a new output directory")
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        stage = Path(tmp) / "lite"
        for kind, root in (("zh", args.zh), ("base", args.base)):
            dest = stage / kind / "Data"
            dest.mkdir(parents=True)
            archives = sorted(p for p in root.iterdir() if p.suffix.lower() == ".big")
            if not archives:
                parser.error(f"No BIG files under {root}")
            for path in archives:
                subset(path, dest / path.name, seen)
            for folder in ("Scripts", "WaterPlane", "Cursors"):
                source = root / "Data" / folder
                if source.is_dir():
                    shutil.copytree(source, dest / "Data" / folder)
        shutil.copyfile(args.pack, stage / "sprites.zhs")
        sizes = {str(p.relative_to(stage)): p.stat().st_size for p in sorted(stage.rglob("*")) if p.is_file()}
        stage.rename(output)
    print(json.dumps({"data_bytes": sum(sizes.values()), "files": sizes}, indent=2))


if __name__ == "__main__":
    main()
