#!/usr/bin/env python3
"""Add Zero Hour's loose skirmish scripts to an existing browser asset manifest."""

from __future__ import annotations

import argparse
import json
import stat
import struct
import tempfile
from pathlib import Path

ARCHIVE_NAME = "RetailSkirmishScripts.big"
SCRIPT_PATHS = (
    "Data/Scripts/SkirmishScripts.scb",
    "Data/Scripts/MultiplayerScripts.scb",
)


def pack_scripts(install: Path) -> bytes:
    entries = [
        (path.replace("/", "\\").encode("ascii") + b"\0", (install / path).read_bytes())
        for path in SCRIPT_PATHS
    ]
    first_file = 16 + sum(8 + len(name) for name, _ in entries)
    archive_size = first_file + sum(len(data) for _, data in entries)
    archive = bytearray(b"BIGF")
    archive.extend(struct.pack("<I", archive_size))
    archive.extend(struct.pack(">II", len(entries), first_file))
    offset = first_file
    for name, data in entries:
        archive.extend(struct.pack(">II", offset, len(data)))
        archive.extend(name)
        offset += len(data)
    for _, data in entries:
        archive.extend(data)
    return bytes(archive)


def write_atomically(path: Path, data: bytes) -> None:
    try:
        mode = stat.S_IMODE(path.stat().st_mode)
    except FileNotFoundError:
        mode = 0o644
    output = tempfile.NamedTemporaryFile(dir=path.parent, delete=False)
    pending = Path(output.name)
    try:
        with output:
            output.write(data)
        pending.chmod(mode)
        pending.replace(path)
    finally:
        pending.unlink(missing_ok=True)


def prepare(install: Path, manifest: Path) -> None:
    entries = json.loads(manifest.read_text(encoding="utf-8"))
    if not isinstance(entries, list) or not all(
        isinstance(entry, dict)
        and isinstance(entry.get("name"), str)
        and isinstance(entry.get("url"), str)
        for entry in entries
    ):
        raise ValueError("the browser manifest must list archive names and URLs")
    existing = [entry for entry in entries if entry["name"].lower() == ARCHIVE_NAME.lower()]
    supplemental = {"name": ARCHIVE_NAME, "url": ARCHIVE_NAME}
    if existing and existing != [supplemental]:
        raise ValueError(f"the manifest already has a conflicting {ARCHIVE_NAME} entry")

    archive = pack_scripts(install)
    write_atomically(manifest.with_name(ARCHIVE_NAME), archive)
    if not existing:
        entries.append(supplemental)
        write_atomically(manifest, (json.dumps(entries, indent=2) + "\n").encode("utf-8"))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("install", type=Path, help="Zero Hour installation containing Data/Scripts")
    parser.add_argument("manifest", type=Path, help="staged browser generals-assets.json")
    args = parser.parse_args()
    try:
        prepare(args.install, args.manifest)
    except (OSError, ValueError, struct.error) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
