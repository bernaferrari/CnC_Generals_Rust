#!/usr/bin/env python3
"""Inventory actual Zero Hour mission UI actions, without launching the game.

Run python3 Code/Main/scripts/inventory_mission_ui.py /path/to/ZeroHour [--json].
Counts include both script branches and initially dormant scripts. For missing
strings, check whether the script or its group is permanently disabled under
the shipped map's name lookups. External changes and restored state are outside
this static analysis. A possible path does not prove a condition will fire.
"""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import re
import struct

TEMPLATES = (
    Path(__file__).resolve().parents[2]
    / "GameEngine/GameLogic/src"
    / "scripting/engine/tests/authored_template_metadata.json"
)
UI_ACTIONS = {
    "INGAME_POPUP_MESSAGE",
    "DEBUG_MESSAGE_BOX",
    "DISPLAY_TEXT",
    "SHOW_MILITARY_CAPTION",
    "DISPLAY_CINEMATIC_TEXT",
    "MOVIE_PLAY_FULLSCREEN",
    "MOVIE_PLAY_RADAR",
    "DISPLAY_COUNTER",
    "DISPLAY_COUNTDOWN_TIMER",
    "CAMEO_FLASH",
    "VICTORY",
    "QUICKVICTORY",
    "LOCALDEFEAT",
    "DEFEAT",
    "DEBUG_CRASH_BOX",
    "SPEECH_PLAY",
    "OPTIONS_SET_DRAWICON_UI_MODE",
}


def archive(path):
    data = path.read_bytes()
    if data[:4] not in (b"BIGF", b"BIG4"):
        raise ValueError(f"{path}: invalid BIG header")
    offset = 16
    for _ in range(struct.unpack_from(">I", data, 8)[0]):
        start, length = struct.unpack_from(">II", data, offset)
        end = data.index(b"\0", offset + 8)
        name = data[offset + 8 : end].decode("latin1").replace("\\", "/")
        offset = end + 1
        if start + length > len(data):
            raise ValueError(f"{name}: truncated BIG entry")
        yield name, memoryview(data)[start : start + length]


def unpack_map(data):
    """Retail EAR wrapper, EAC::ref_decode. Back-references may overlap."""
    if data[:4] == b"CkMp":
        return data
    if data[:4] != b"EAR\0" or data[8:10] != b"\x10\xfb":
        raise ValueError("unsupported retail map encoding")
    size = struct.unpack_from("<I", data, 4)[0]
    if int.from_bytes(data[10:13], "big") != size:
        raise ValueError("inconsistent EAR length")
    i = 13
    out = bytearray()
    while i < len(data):
        op = data[i]
        i += 1
        if op < 128:
            run, length = op & 3, ((op >> 2) & 7) + 3
            distance = ((op & 96) << 3) + data[i] + 1
            i += 1
        elif op < 192:
            run, length = data[i] >> 6, (op & 63) + 4
            distance = ((data[i] & 63) << 8) + data[i + 1] + 1
            i += 2
        elif op < 224:
            run, length = op & 3, ((op & 12) << 6) + data[i + 2] + 5
            distance = ((op & 16) << 12) + (data[i] << 8) + data[i + 1] + 1
            i += 3
        else:
            run = (op & 3) if op >= 252 else ((op & 31) + 1) * 4
            length = 0
        if i + run > len(data) or len(out) + run + length > size:
            raise ValueError("invalid EAR run length")
        out.extend(data[i : i + run])
        i += run
        if length:
            if distance > len(out):
                raise ValueError("invalid EAR back-reference")
            start = len(out) - distance
            block = out[start : start + length]
            out.extend((block * ((length + distance - 1) // distance))[:length])
        if op >= 252:
            if len(out) != size:
                raise ValueError("incorrect EAR output size")
            return memoryview(out)
    raise ValueError("missing EAR terminator")


class Reader:
    def __init__(self, data, offset=0):
        self.offset = offset
        self.data = data
        self.pos = 0

    def take(self, length):
        start = self.pos
        self.pos += length
        if self.pos > len(self.data):
            raise ValueError("truncated map chunk")
        return self.data[start : self.pos]

    def number(self, length=4):
        return int.from_bytes(self.take(length), "little")

    def text(self, length_size=2):
        return bytes(self.take(self.number(length_size))).decode("latin1")

    def chunks(self, toc):
        while self.pos < len(self.data):
            name = toc[self.number()]
            version = self.number(2)
            size = self.number()
            offset = self.offset + self.pos
            yield name, version, Reader(self.take(size), offset)


def scripts(data):
    reader = Reader(unpack_map(data))
    if reader.take(4) != b"CkMp":
        raise ValueError("missing CkMp header")
    toc = {}
    for _ in range(reader.number()):
        name = reader.text(1)
        toc[reader.number()] = name
    return toc, reader


def skip_dict(reader):
    for _ in range(reader.number(2)):
        kind = reader.number() & 255
        if kind in (3, 4):
            reader.take(reader.number(2) * (kind - 2))
        elif kind <= 2:
            reader.take(1 if kind == 0 else 4)
        else:
            raise ValueError(f"invalid dictionary type {kind}")


def skip_sides(reader, version):
    # SidesList.cpp::ParseSidesDataChunk. Scripts follow players and teams.
    for _ in range(reader.number()):
        skip_dict(reader)
        for _ in range(reader.number()):
            reader.text()
            reader.text()
            reader.take(21)  # location, angle, initially built, rebuild count
            if version >= 3:
                reader.text()
                reader.take(7)
    if version >= 2:
        for _ in range(reader.number()):
            skip_dict(reader)


def actions(reader, toc, templates, groups, side=None, group=None, script=None):
    # Scripts.cpp appends groups AT_END. Keep duplicate names in file order.
    side_index = 0
    for label, version, r in reader.chunks(toc):
        if label == "SidesList":
            skip_sides(r, version)
        elif label == "ScriptList":
            yield from actions(r, toc, templates, groups, side_index)
            side_index += 1
            continue
        elif label == "ScriptGroup":
            name = r.text()
            entry = dict(
                name=name,
                side=side,
                offset=r.offset,
                active=bool(r.number(1)),
                subroutine=version >= 2 and bool(r.number(1)),
            )
            groups[name].append(entry)
            yield from actions(r, toc, templates, groups, side, entry)
            continue
        elif label == "Script":
            name = r.text()
            for _ in range(3):
                r.text()
            active, _, easy, normal, hard, subroutine = r.take(6)
            if version >= 2:
                r.take(4)
            owner = dict(
                name=name,
                side=side,
                offset=r.offset,
                active=bool(active),
                group=group,
                subroutine=bool(subroutine),
                difficulties=[bool(easy), bool(normal), bool(hard)],
            )
            yield from actions(r, toc, templates, groups, side, group, owner)
            continue
        elif label in ("ScriptAction", "ScriptActionFalse"):
            ordinal = r.number()
            kind = toc[r.number() >> 8] if version >= 2 else templates[ordinal]
            yield kind, script, label == "ScriptActionFalse", r
            continue
        elif label != "PlayerScriptsList":
            continue
        yield from actions(r, toc, templates, groups, side, group, script)


def activation_evidence(raw, owner, groups, references):
    """Conservative exclusion. Inspect both action branches, including dormant callers."""
    name, group = owner["name"], owner["group"]
    # Check length-prefixed references outside parsed actions too (team and
    # unit hooks). One occurrence is the script's declaration itself.
    encoded = name.encode("latin1")
    occurrences = raw.count(struct.pack("<H", len(encoded)) + encoded)
    matches = groups[group["name"]] if group else []
    reason = "possible"
    if occurrences == 1 and not references[name]:
        if not owner["active"]:
            reason = "disabled script without references"
        elif group and not group["active"] and group["offset"] != matches[0]["offset"]:
            # ScriptEngine::findGroup returns the first declaration, even
            # if already active. An enabled sibling script cannot enable
            # this second group by enabling its own script name.
            reason = "disabled group shadowed by earlier declaration"
    return dict(
        status=reason,
        owner=owner,
        script_name_occurrences=occurrences,
        direct_references=references[name],
        matching_groups=matches,
        group_references=references[group["name"]] if group else [],
    )


def parameters(reader):
    values = []
    for _ in range(reader.number()):
        kind = reader.number()
        if kind == 16:  # Coord3D
            values.append(struct.unpack("<fff", reader.take(12)))
        else:
            integer, real = struct.unpack("<if", reader.take(8))
            text = reader.text()
            values.append(text if kind not in (0, 1, 8) else real if kind == 1 else integer)
    return values


def campaign_maps(config):
    # Match the selectable campaigns, excluding Training and developer demos.
    selected = False
    missions = {}
    current = None
    for line in config.splitlines():
        words = line.partition(";")[0].split()
        if len(words) < 2:
            continue
        key, value = words[0].lower(), words[1]
        if key == "campaign":
            selected = bool(re.fullmatch(r"USA|GLA|China|CHALLENGE_\d+", value, re.I))
            current = None
        elif selected and key == "map":
            current = value.replace("\\", "/").lower()
            missions.setdefault(current, set())
        elif current and key == "intromovie":
            missions[current].add(value.lower())
    return missions


def csf_labels(data):
    reader = Reader(data)
    if reader.take(4) != b" FSC":
        raise ValueError("invalid CSF")
    reader.take(4)
    count = reader.number()
    reader.take(12)
    labels = set()
    for _ in range(count):
        if reader.take(4) != b" LBL":
            raise ValueError("invalid CSF label")
        strings = reader.number()
        label = reader.text(4).lower()
        for index in range(strings):
            tag = reader.take(4)
            if tag not in (b" RTS", b"WRTS"):
                raise ValueError("invalid CSF string")
            length = reader.number()
            reader.take(length * 2)
            if index == 0 and length:
                labels.add(label)
            if tag == b"WRTS":
                reader.take(reader.number())
    return labels


def inventory(root):
    definitions = [t for t in json.loads(TEMPLATES.read_text()) if t["kind"] == "action"]
    templates = {t["ordinal"]: t["internal_name"] for t in definitions}
    # Parameter::SCRIPT and SCRIPT_SUBROUTINE also cover team/unit sequential actions.
    targets = {
        t["internal_name"]: i
        for t in definitions
        for i, kind in enumerate(t["parameters"])
        if kind in (2, 13)
    }
    ini = {
        name.lower(): bytes(data).decode("latin1")
        for name, data in archive(root / "INIZH.big")
        if name.lower() in ("data/ini/campaign.ini", "data/ini/video.ini")
    }
    missions = campaign_maps(ini["data/ini/campaign.ini"])
    video = dict(
        re.findall(
            r"(?im)^\s*video\s+(\w+)\s+filename\s*=\s*([\w.-]+)", ini["data/ini/video.ini"].lower()
        )
    )
    movies = {
        path.stem.lower()
        for path in (root / "Data").glob("**/*")
        if path.suffix.lower() == ".bik" and path.is_file() and path.stat().st_size
    }
    intros = set().union(*missions.values())
    intros.update(key for key in video if key.startswith("portrait") or key == "vssmall")
    labels = csf_labels(
        next(
            data
            for name, data in archive(root / "EnglishZH.big")
            if name.lower().endswith("/generals.csf")
        )
    )
    entries = dict(archive(root / "MapsZH.big"))
    local = {
        name.lower().rsplit("/", 1)[0]: {
            line.strip().lower()
            for line in bytes(data).decode("latin1").splitlines()
            if re.match(r"^\s*\w+:", line)
        }
        for name, data in entries.items()
        if name.lower().endswith("/map.str")
    }
    all_totals, campaign_totals = Counter(), Counter()
    maps, unresolved = {}, []
    action_count = 0
    for path, data in entries.items():
        if not path.lower().endswith(".map"):
            continue
        playable = path.lower() in missions
        map_labels = local.get(path.lower().rsplit("/", 1)[0], set())
        events, missing = [], []
        groups, references = defaultdict(list), defaultdict(list)
        try:
            toc, reader = scripts(data)
            for kind, owner, otherwise, payload in actions(reader, toc, templates, groups):
                action_count += 1
                script = owner["name"]
                if playable and kind in targets and kind != "DISABLE_SCRIPT":
                    target = parameters(payload)[targets[kind]]
                    references[target].append(
                        dict(script=script, action=kind, otherwise=otherwise, offset=payload.offset)
                    )
                if kind not in UI_ACTIONS:
                    continue
                args = parameters(payload)
                events.append(
                    dict(
                        action=kind,
                        script=script,
                        otherwise=otherwise,
                        initially_enabled=owner["active"]
                        and (owner["group"] is None or owner["group"]["active"]),
                        args=args,
                    )
                )
                all_totals[kind] += 1
                if playable:
                    campaign_totals[kind] += 1
                    if kind in (
                        "SHOW_MILITARY_CAPTION",
                        "DISPLAY_COUNTER",
                        "DISPLAY_COUNTDOWN_TIMER",
                        "INGAME_POPUP_MESSAGE",
                    ):
                        label = args[
                            1 if kind in ("DISPLAY_COUNTER", "DISPLAY_COUNTDOWN_TIMER") else 0
                        ]
                        if label.lower() not in labels and label.lower() not in map_labels:
                            missing.append((owner, label, payload.offset))
            if missing:
                raw = bytes(reader.data)
                for owner, label, offset in missing:
                    unresolved.append(
                        dict(
                            map=path,
                            label=label,
                            action_offset=offset,
                            **activation_evidence(raw, owner, groups, references),
                        )
                    )
        except (KeyError, IndexError, ValueError, struct.error) as error:
            raise ValueError(f"{path}: {error}") from error
        maps[path.lower()] = dict(campaign=playable, events=events)
    return dict(
        maps=maps,
        actions=action_count,
        archive_totals={k: all_totals[k] for k in sorted(UI_ACTIONS)},
        campaign_totals={k: campaign_totals[k] for k in sorted(UI_ACTIONS)},
        video_count=len(intros),
        missing_maps=sorted(missions.keys() - maps.keys()),
        missing_movies=sorted(k for k in intros if video.get(k) not in movies),
        unresolved_labels=unresolved,
        provenance=dict(
            scripts="MapsZH.big, CkMp payload offsets in decompressed maps",
            campaigns="INIZH.big/Data/INI/Campaign.ini",
            localization=[
                "EnglishZH.big/Data/English/generals.csf",
                "MapsZH.big/Maps/<map>/map.str",
            ],
            cpp="GameLogic/ScriptEngine/Scripts.cpp:857, ScriptEngine.cpp:5562,6269,6797,6931",
            rust="Sim/src/scripting/chunk_codec.rs:108, side_scripts/mod.rs:91,489-535",
        ),
    )


def check_retail(report):
    # English retail MapsZH.big, with demo, test and unused cinematic maps
    # excluded from campaign counts. Differing game data should use inventory
    # mode. Unresolved references are reported separately, even on stock data.
    checks = {
        "maps": (len(report["maps"]), 116),
        "campaign maps": (sum(m["campaign"] for m in report["maps"].values()), 23),
        "script actions": (report["actions"], 56782),
        "mission movies": (report["video_count"], 37),
        "missing maps": (report["missing_maps"], []),
        "missing movies": (report["missing_movies"], []),
        "potentially reachable missing labels": (
            [item["label"] for item in report["unresolved_labels"] if item["status"] == "possible"],
            [],
        ),
    }
    for key, expected in (
        ("SHOW_MILITARY_CAPTION", 262),
        ("CAMEO_FLASH", 4),
        ("DISPLAY_COUNTER", 3),
        ("DISPLAY_COUNTDOWN_TIMER", 3),
        ("INGAME_POPUP_MESSAGE", 0),
        ("DEBUG_MESSAGE_BOX", 3),
    ):
        checks[key] = report["campaign_totals"][key], expected
    failures = [
        f"{key}: expected {expected}, got {value}"
        for key, (value, expected) in checks.items()
        if value != expected
    ]
    if failures:
        raise SystemExit("\n".join(failures))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="English retail Zero Hour data directory")
    parser.add_argument(
        "--json", action="store_true", help="include per-map script and parameter details"
    )
    parser.add_argument(
        "--check-retail",
        action="store_true",
        help="fail on missing assets or unexpected English retail script counts",
    )
    args = parser.parse_args()
    report = inventory(args.root)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        playable = sum(m["campaign"] for m in report["maps"].values())
        print(
            f"{len(report['maps'])} maps, {playable} campaign/Challenge, {report['actions']} actions"
        )
        print(f"{'Action':30} {'campaign':>9} {'archive':>9}")
        for key, count in report["campaign_totals"].items():
            print(f"{key:30} {count:9} {report['archive_totals'][key]:9}")
        print(f"{report['video_count']} mission and Challenge movie references")
        for key in ("missing_maps", "missing_movies"):
            print(f"{len(report[key])} {key.replace('_', ' ')}")
            for item in report[key]:
                print(f"  {item}")
        print(
            f"{len(report['unresolved_labels'])} unresolved labels in {report['provenance']['scripts']}"
        )
        for item in report["unresolved_labels"]:
            owner = item["owner"]
            print(
                f"  {item['map']} @ {item['action_offset']} {item['label']} "
                f"({owner['name']}, {item['status']})"
            )
            if item["matching_groups"]:
                group = owner["group"]
                first = item["matching_groups"][0]
                callers = [ref["script"] for ref in item["group_references"]]
                print(
                    f"    {group['name']} @ {group['offset']}, first @ {first['offset']}, "
                    f"referenced by {callers}"
                )
    if args.check_retail:
        check_retail(report)


if __name__ == "__main__":
    main()
