#!/usr/bin/env python3
"""Compare mission counters in C++ MissionStats and production Rust ScoreKeeper.

C++ Player initializes MissionStats but saves ScoreKeeper. Rust also stores the
per-player kill counters and two loss totals in ScoreKeeper. Compare these
34 signed values after construction, snapshot restore, round trip and reset.
Only the original C++ probe covers the legacy 137-byte Xfer layout and versions.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import struct
import subprocess
import tempfile
from dataclasses import dataclass
from pathlib import Path

import verify_score_keeper_parity as score


ROOT = Path(__file__).resolve().parents[4]
CPP_SOURCE = "GeneralsMD/Code/GameEngine/Source/Common/RTS/MissionStats.cpp"
CPP_INCLUDE = "GeneralsMD/Code/GameEngine/Include"
CPP_HEADER = "GeneralsMD/Code/GameEngine/Include/Common/MissionStats.h"
DEFAULT_SCENARIO = "parity_scenarios/mission_stats.v1.json"
DEFAULT_GOLDEN = "parity_golden/mission_stats_cpp.v1.json"

MAX_PLAYER_COUNT = 16
XFER_VERSION = 1
XFER_SIZE = 1 + (4 * MAX_PLAYER_COUNT) + 4 + (4 * MAX_PLAYER_COUNT) + 4
I32_MIN = -(1 << 31)
I32_MAX = (1 << 31) - 1
LOWER_HEX = frozenset("0123456789abcdef")

PRE_RTS_STUB = """\
#pragma once
#include <cstdint>
#include <cstring>
"""

BASE_TYPE_STUB = """\
#pragma once
#include <cstdint>
using Byte = std::int8_t;
using UnsignedByte = std::uint8_t;
using Int = std::int32_t;
using UnsignedInt = std::uint32_t;
"""

GAME_COMMON_STUB = """\
#pragma once
enum {
    MAX_PLAYER_COUNT = 16
};
"""

SNAPSHOT_STUB = """\
#pragma once
class Xfer;
class Snapshot {
public:
    Snapshot() = default;
    ~Snapshot() = default;
protected:
    virtual void crc(Xfer *xfer) = 0;
    virtual void xfer(Xfer *xfer) = 0;
    virtual void loadPostProcess() = 0;
};
"""

PLAYER_STUB = """\
#pragma once
"""

XFER_STUB = """\
#pragma once
#include "Lib/BaseType.h"

using XferVersion = UnsignedByte;

enum XferMode {
    XFER_INVALID = 0,
    XFER_SAVE,
    XFER_LOAD,
    XFER_CRC,
    NUM_XFER_TYPES
};

enum XferStatus {
    XFER_STATUS_INVALID = 0,
    XFER_OK,
    XFER_READ_ERROR,
    XFER_WRITE_ERROR,
    XFER_INVALID_VERSION
};

class Xfer {
public:
    explicit Xfer(XferMode mode) : m_xferMode(mode) {}
    virtual ~Xfer() = default;
    virtual XferMode getXferMode() { return m_xferMode; }

    // Matches GeneralsMD/Code/GameEngine/Source/Common/System/Xfer.cpp lines 60-75.
    virtual void xferVersion(XferVersion *versionData, XferVersion currentVersion) {
        xferImplementation(versionData, static_cast<Int>(sizeof(XferVersion)));
        if (*versionData > currentVersion) {
            throw XFER_INVALID_VERSION;
        }
    }

    // Matches GeneralsMD/Code/GameEngine/Source/Common/System/Xfer.cpp lines 97-102.
    virtual void xferInt(Int *intData) {
        xferImplementation(intData, static_cast<Int>(sizeof(Int)));
    }

    // Matches GeneralsMD/Code/GameEngine/Source/Common/System/Xfer.cpp lines 809-814.
    virtual void xferUser(void *data, Int dataSize) {
        xferImplementation(data, dataSize);
    }

protected:
    virtual void xferImplementation(void *data, Int dataSize) = 0;
    XferMode m_xferMode;
};
"""

CPP_DRIVER = r'''
#include "PreRTS.h"
#include "Common/MissionStats.h"
#include "Common/Xfer.h"
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <string>
#include <vector>

static_assert(sizeof(XferVersion) == 1, "expected 1-byte XferVersion");
static_assert(sizeof(Int) == 4, "expected 32-bit Int");
static_assert(MAX_PLAYER_COUNT == 16, "expected MAX_PLAYER_COUNT == 16");
#if defined(__BYTE_ORDER__) && defined(__ORDER_LITTLE_ENDIAN__)
static_assert(__BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__,
              "host must be little-endian for raw Xfer parity");
#endif

static constexpr std::size_t kXferSize = 1 + (4 * MAX_PLAYER_COUNT) + 4 + (4 * MAX_PLAYER_COUNT) + 4;

struct MissionStatsHarness : public MissionStats {
    using MissionStats::crc;
    using MissionStats::xfer;
    using MissionStats::loadPostProcess;
};

class RecordingXfer final : public Xfer {
public:
    RecordingXfer(XferMode mode, std::vector<std::uint8_t> initial = {})
        : Xfer(mode), bytes(std::move(initial)) {}

    void xferVersion(XferVersion *versionData, XferVersion currentVersion) override {
        ops.push_back("version:" + std::to_string(sizeof(XferVersion)));
        Xfer::xferVersion(versionData, currentVersion);
    }

    void xferInt(Int *intData) override {
        ops.push_back("int:" + std::to_string(sizeof(Int)));
        Xfer::xferInt(intData);
    }

    void xferUser(void *data, Int dataSize) override {
        ops.push_back("user:" + std::to_string(dataSize));
        Xfer::xferUser(data, dataSize);
    }

    std::vector<std::uint8_t> bytes;
    std::size_t cursor = 0;
    std::vector<std::string> ops;

protected:
    void xferImplementation(void *data, Int dataSize) override {
        if (dataSize < 0) {
            throw (m_xferMode == XFER_LOAD) ? XFER_READ_ERROR : XFER_WRITE_ERROR;
        }
        const std::size_t count = static_cast<std::size_t>(dataSize);
        if (m_xferMode == XFER_SAVE) {
            const auto *src = static_cast<const std::uint8_t *>(data);
            bytes.insert(bytes.end(), src, src + count);
        } else if (m_xferMode == XFER_LOAD) {
            if (cursor + count > bytes.size()) {
                throw XFER_READ_ERROR;
            }
            std::memcpy(data, bytes.data() + cursor, count);
            cursor += count;
        } else {
            throw XFER_READ_ERROR;
        }
    }
};

static std::string to_hex(const std::vector<std::uint8_t> &bytes) {
    static constexpr char kHex[] = "0123456789abcdef";
    std::string out;
    out.reserve(bytes.size() * 2);
    for (std::uint8_t b : bytes) {
        out.push_back(kHex[b >> 4]);
        out.push_back(kHex[b & 0x0f]);
    }
    return out;
}

static int hex_nibble(char ch) {
    if (ch >= '0' && ch <= '9') return ch - '0';
    if (ch >= 'a' && ch <= 'f') return ch - 'a' + 10;
    std::cerr << "invalid hex character: " << ch << '\n';
    std::exit(2);
}

static std::vector<std::uint8_t> from_hex(const std::string &hex) {
    if (hex.size() % 2 != 0) {
        std::cerr << "odd-length hex string\n";
        std::exit(2);
    }
    std::vector<std::uint8_t> out;
    out.reserve(hex.size() / 2);
    for (std::size_t i = 0; i < hex.size(); i += 2) {
        out.push_back(static_cast<std::uint8_t>((hex_nibble(hex[i]) << 4) | hex_nibble(hex[i + 1])));
    }
    return out;
}

static bool has_expected_ops(const std::vector<std::string> &ops) {
    const std::vector<std::string> expected = {"version:1", "user:64", "int:4", "user:64", "int:4"};
    return ops == expected;
}

static std::vector<std::uint8_t> save_bytes(MissionStatsHarness &stats) {
    RecordingXfer saver(XFER_SAVE);
    stats.xfer(&saver);
    if (!has_expected_ops(saver.ops) || saver.bytes.size() != kXferSize) {
        std::cerr << "unexpected C++ xfer save op sequence or size\n";
        std::exit(2);
    }
    return saver.bytes;
}

static void load_bytes(MissionStatsHarness &stats, const std::vector<std::uint8_t> &payload) {
    RecordingXfer loader(XFER_LOAD, payload);
    stats.xfer(&loader);
    if (!has_expected_ops(loader.ops) || loader.cursor != kXferSize) {
        std::cerr << "unexpected C++ xfer load op sequence or cursor\n";
        std::exit(2);
    }
}

static void append_i32_le(std::vector<std::uint8_t> &out, Int value) {
    const std::uint32_t bits = static_cast<std::uint32_t>(value);
    out.push_back(static_cast<std::uint8_t>(bits & 0xff));
    out.push_back(static_cast<std::uint8_t>((bits >> 8) & 0xff));
    out.push_back(static_cast<std::uint8_t>((bits >> 16) & 0xff));
    out.push_back(static_cast<std::uint8_t>((bits >> 24) & 0xff));
}

static std::vector<std::uint8_t> dirty_payload() {
    std::vector<std::uint8_t> out;
    out.reserve(kXferSize);
    out.push_back(1);
    for (Int i = 0; i < MAX_PLAYER_COUNT; ++i) append_i32_le(out, 1000 + i);
    append_i32_le(out, 777);
    for (Int i = 0; i < MAX_PLAYER_COUNT; ++i) append_i32_le(out, -2000 - i);
    append_i32_le(out, -888);
    return out;
}

int main() {
    std::size_t reject_count = 0;
    if (!(std::cin >> reject_count)) {
        std::cerr << "missing reject version count\n";
        return 2;
    }
    std::vector<int> reject_versions(reject_count);
    for (std::size_t i = 0; i < reject_count; ++i) {
        std::cin >> reject_versions[i];
    }

    const std::vector<std::uint8_t> dirty = dirty_payload();

    std::string name;
    while (std::cin >> name) {
        int reset_flag = 0;
        std::string input_hex;
        std::cin >> reset_flag >> input_hex;

        // Read scenario field values to keep stdin synchronized with Rust driver.
        Int ignored = 0;
        for (int i = 0; i < MAX_PLAYER_COUNT * 2 + 2; ++i) {
            std::cin >> ignored;
        }

        const std::vector<std::uint8_t> input_bytes = from_hex(input_hex);

        MissionStatsHarness fresh;
        RecordingXfer crc_xfer(XFER_CRC);
        fresh.crc(&crc_xfer);
        if (!crc_xfer.ops.empty() || !crc_xfer.bytes.empty()) {
            std::cerr << "unexpected C++ crc output\n";
            return 2;
        }
        const std::vector<std::uint8_t> default_bytes = save_bytes(fresh);

        MissionStatsHarness stats;
        load_bytes(stats, input_bytes);
        const std::vector<std::uint8_t> saved = save_bytes(stats);

        MissionStatsHarness roundtrip;
        load_bytes(roundtrip, dirty);
        load_bytes(roundtrip, input_bytes);
        const std::vector<std::uint8_t> before_post = save_bytes(roundtrip);
        roundtrip.loadPostProcess();
        const std::vector<std::uint8_t> after_post = save_bytes(roundtrip);
        if (before_post != after_post) {
            std::cerr << "loadPostProcess mutated MissionStats state\n";
            return 2;
        }

        std::cout << "name " << name << '\n';
        std::cout << "crc 0\n";
        std::cout << "default_xfer " << to_hex(default_bytes) << '\n';
        std::cout << "xfer_len " << saved.size() << '\n';
        std::cout << "xfer_save " << to_hex(saved) << '\n';
        std::cout << "roundtrip_xfer " << to_hex(after_post) << '\n';

        for (int bad_ver : reject_versions) {
            MissionStatsHarness target;
            load_bytes(target, dirty);
            std::vector<std::uint8_t> bad_bytes = saved;
            bad_bytes[0] = static_cast<std::uint8_t>(bad_ver);
            bool rejected = false;
            RecordingXfer bad_loader(XFER_LOAD, bad_bytes);
            try {
                target.xfer(&bad_loader);
            } catch (XferStatus status) {
                rejected = (status == XFER_INVALID_VERSION);
            }
            if (!rejected || bad_loader.ops != std::vector<std::string>{"version:1"}) {
                std::cerr << "expected XFER_INVALID_VERSION for version " << bad_ver << '\n';
                return 2;
            }
            const std::vector<std::uint8_t> preserved = save_bytes(target);
            std::cout << "reject_v" << bad_ver << " err " << to_hex(preserved) << '\n';
        }

        if (reset_flag != 0) {
            stats.init();
            std::cout << "after_init_xfer " << to_hex(save_bytes(stats)) << '\n';
        }
        std::cout << "end\n";
    }
    return 0;
}
'''

RUST_DRIVER = r'''use common::rts::score_keeper::{ScoreKeeper, ScoreKeeperSnapshot};
use std::io::{self, Read};

fn emit(label: &str, keeper: &ScoreKeeper) {
    let state = keeper.snapshot();
    print!("{label}");
    for count in state.total_units_destroyed { print!(" {count}"); }
    print!(" {}", state.total_units_lost);
    for count in state.total_buildings_destroyed { print!(" {count}"); }
    println!(" {}", state.total_buildings_lost);
}

fn main() {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    // C++ reads the version probes and Xfer bytes. Rust receives the
    // independently specified counter values from the same fixtures.
    for line in input.lines().skip(1) {
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap();
        let reset = fields.next().unwrap() == "1";
        let _cpp_bytes = fields.next().unwrap();
        let mut count = || fields.next().unwrap().parse::<i32>().unwrap();
        let history = ScoreKeeperSnapshot {
            total_units_destroyed: std::array::from_fn(|_| count()),
            total_units_lost: count(),
            total_buildings_destroyed: std::array::from_fn(|_| count()),
            total_buildings_lost: count(),
            ..Default::default()
        };
        assert!(fields.next().is_none());
        println!("name {name}");
        emit("default", &ScoreKeeper::new());
        let mut keeper = ScoreKeeper::from_snapshot(&history);
        emit("loaded", &keeper);
        emit("roundtrip", &ScoreKeeper::from_snapshot(&keeper.snapshot()));
        if reset {
            keeper.reset(0);
            emit("reset", &keeper);
        }
        println!("end");
    }
}
'''


@dataclass(frozen=True)
class Case:
    name: str
    units_killed: tuple[int, ...]
    units_lost: int
    buildings_killed: tuple[int, ...]
    buildings_lost: int
    reset_after_roundtrip: bool
    trailing_hex: str
    expected_xfer_hex: str


def run(command: list[str], *, input_text: str | None = None) -> str:
    return subprocess.run(
        command, input=input_text, text=True, capture_output=True, check=True, timeout=60
    ).stdout


def pack_xfer_hex(
    units_killed: tuple[int, ...],
    units_lost: int,
    buildings_killed: tuple[int, ...],
    buildings_lost: int,
) -> str:
    payload = struct.pack(
        f"<B{MAX_PLAYER_COUNT}ii{MAX_PLAYER_COUNT}ii",
        XFER_VERSION,
        *units_killed,
        units_lost,
        *buildings_killed,
        buildings_lost,
    )
    assert len(payload) == XFER_SIZE
    return payload.hex()


def _check_i32(value: object, label: str) -> int:
    if type(value) is not int or not (I32_MIN <= value <= I32_MAX):
        raise ValueError(f"{label} must be an i32 integer")
    return value


def _check_i32_array(values: object, label: str) -> tuple[int, ...]:
    if not isinstance(values, list) or len(values) != MAX_PLAYER_COUNT:
        raise ValueError(f"{label} must be an array of {MAX_PLAYER_COUNT} integers")
    return tuple(_check_i32(item, f"{label}[{i}]") for i, item in enumerate(values))


def _check_lower_hex(value: object, label: str) -> str:
    if not isinstance(value, str) or len(value) % 2 != 0:
        raise ValueError(f"{label} must be an even-length lowercase hex string")
    if any(ch not in LOWER_HEX for ch in value):
        raise ValueError(f"{label} contains non-lowercase-hex characters")
    return value


def cases(scenario: dict) -> tuple[list[int], list[Case]]:
    if scenario.get("schema") != "generals.mission_stats.scenario.v1":
        raise ValueError("unsupported mission stats scenario schema")
    if not isinstance(scenario.get("scenario"), str) or not scenario["scenario"]:
        raise ValueError("scenario must have a nonempty name")
    if scenario.get("max_player_count") != MAX_PLAYER_COUNT:
        raise ValueError(f"max_player_count must equal {MAX_PLAYER_COUNT}")
    if scenario.get("xfer_version") != XFER_VERSION:
        raise ValueError(f"xfer_version must equal {XFER_VERSION}")
    if scenario.get("xfer_size") != XFER_SIZE:
        raise ValueError(f"xfer_size must equal {XFER_SIZE}")

    reject_versions = scenario.get("reject_versions")
    if not isinstance(reject_versions, list) or any(
        type(v) is not int or not (2 <= v <= 255) for v in reject_versions
    ):
        raise ValueError("reject_versions must be integers in 2..255")
    if len(reject_versions) != len(set(reject_versions)):
        raise ValueError("reject_versions contains duplicates")

    raw_cases = scenario.get("cases")
    if not isinstance(raw_cases, list) or not raw_cases:
        raise ValueError("cases must be a nonempty array")

    parsed: list[Case] = []
    seen_names: set[str] = set()
    for idx, entry in enumerate(raw_cases):
        if not isinstance(entry, dict):
            raise ValueError(f"case {idx} must be an object")
        name = entry.get("name")
        if not isinstance(name, str) or not name or any(ch.isspace() for ch in name):
            raise ValueError(f"case {idx} name must be nonempty with no whitespace")
        if name in seen_names:
            raise ValueError(f"duplicate case name: {name}")
        seen_names.add(name)

        units_killed = _check_i32_array(entry.get("units_killed"), f"{name}.units_killed")
        units_lost = _check_i32(entry.get("units_lost"), f"{name}.units_lost")
        buildings_killed = _check_i32_array(
            entry.get("buildings_killed"), f"{name}.buildings_killed"
        )
        buildings_lost = _check_i32(entry.get("buildings_lost"), f"{name}.buildings_lost")
        reset_after = entry.get("reset_after_roundtrip")
        if type(reset_after) is not bool:
            raise ValueError(f"{name}.reset_after_roundtrip must be a boolean")
        trailing_hex = _check_lower_hex(entry.get("trailing_hex", ""), f"{name}.trailing_hex")
        expected_hex = _check_lower_hex(
            entry.get("expected_xfer_hex"), f"{name}.expected_xfer_hex"
        )
        computed_hex = pack_xfer_hex(units_killed, units_lost, buildings_killed, buildings_lost)
        if expected_hex != computed_hex:
            raise ValueError(f"{name}.expected_xfer_hex does not match packed LE fields")
        parsed.append(
            Case(
                name=name,
                units_killed=units_killed,
                units_lost=units_lost,
                buildings_killed=buildings_killed,
                buildings_lost=buildings_lost,
                reset_after_roundtrip=reset_after,
                trailing_hex=trailing_hex,
                expected_xfer_hex=expected_hex,
            )
        )

    if type(scenario.get("expected_cases")) is not int or scenario["expected_cases"] != len(parsed):
        raise ValueError("expected_cases does not match cases length")
    return reject_versions, parsed


def encode_input(reject_versions: list[int], parsed: list[Case]) -> str:
    lines = [" ".join([str(len(reject_versions)), *(str(v) for v in reject_versions)])]
    for case in parsed:
        fields = [
            case.name,
            "1" if case.reset_after_roundtrip else "0",
            case.expected_xfer_hex + case.trailing_hex,
            *(str(v) for v in case.units_killed),
            str(case.units_lost),
            *(str(v) for v in case.buildings_killed),
            str(case.buildings_lost),
        ]
        lines.append(" ".join(fields))
    return "\n".join(lines) + "\n"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def golden_record(
    repo: Path, scenario_path: Path, scenario: dict, output: str, count: int
) -> dict:
    return {
        "schema": "generals.mission_stats.cpp_golden.v1",
        "scenario": scenario["scenario"],
        "scenario_sha256": sha256(scenario_path.read_bytes()),
        "cpp_source_sha256": sha256((repo / CPP_SOURCE).read_bytes()),
        "cpp_header_sha256": sha256((repo / CPP_HEADER).read_bytes()),
        "cases": count,
        "cpp_output_sha256": sha256(output.encode("utf-8")),
    }


def records(output: str, parsed: list[Case]) -> list[list[str]]:
    groups = [group.splitlines() for group in output.split("end\n")]
    if groups[-1] != []:
        raise AssertionError("producer omitted final end marker or emitted trailing data")
    groups.pop()
    if len(groups) != len(parsed):
        raise AssertionError(f"producer returned {len(groups)} cases, expected {len(parsed)}")
    return groups


def cpp_counters(output: list[str], case: Case) -> list[str]:
    fields = dict(line.split(" ", 1) for line in output)
    stages = [("default", "default_xfer"), ("loaded", "xfer_save"), ("roundtrip", "roundtrip_xfer")]
    if case.reset_after_roundtrip:
        stages.append(("reset", "after_init_xfer"))
    result = [f"name {fields['name']}"]
    for label, field in stages:
        raw = bytes.fromhex(fields[field])
        counts = struct.unpack(f"<{2 * MAX_PLAYER_COUNT + 2}i", raw[1:])
        result.append(" ".join([label, *(str(value) for value in counts)]))
    return result


def write_cpp_stubs(work: Path) -> None:
    (work / "Lib").mkdir()
    (work / "Common").mkdir()
    (work / "PreRTS.h").write_text(PRE_RTS_STUB)
    (work / "Lib" / "BaseType.h").write_text(BASE_TYPE_STUB)
    (work / "Common" / "GameCommon.h").write_text(GAME_COMMON_STUB)
    (work / "Common" / "Snapshot.h").write_text(SNAPSHOT_STUB)
    (work / "Common" / "Player.h").write_text(PLAYER_STUB)
    (work / "Common" / "Xfer.h").write_text(XFER_STUB)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, default=ROOT)
    parser.add_argument("--cxx", default="c++")
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("--scenario", type=Path, default=Path(DEFAULT_SCENARIO))
    parser.add_argument("--golden", type=Path, default=Path(DEFAULT_GOLDEN))
    parser.add_argument(
        "--update-golden",
        action="store_true",
        help="replace the pinned C++ digest after reviewing source/fixture drift",
    )
    args = parser.parse_args()
    repo = args.repo_root.resolve()
    scenario_path = args.scenario if args.scenario.is_absolute() else repo / args.scenario
    golden_path = args.golden if args.golden.is_absolute() else repo / args.golden
    scenario = json.loads(scenario_path.read_text())
    reject_versions, parsed = cases(scenario)
    input_text = encode_input(reject_versions, parsed)

    with tempfile.TemporaryDirectory(prefix="generals-mission-stats-") as temp:
        work = Path(temp)
        write_cpp_stubs(work)
        cpp_driver = work / "driver.cpp"
        cpp_driver.write_text(CPP_DRIVER)
        cpp_binary = work / "original"
        run([
            args.cxx, "-std=c++17", "-O0",
            "-I", str(work), "-I", str(repo / CPP_INCLUDE),
            str(repo / CPP_SOURCE), str(cpp_driver), "-o", str(cpp_binary),
        ])
        cpp_output = run([str(cpp_binary)], input_text=input_text)
        source = repo / score.RUST_SOURCE
        rust_binary = score.build_score_driver(args.rustc, work, source, RUST_DRIVER)
        actual = records(run([str(rust_binary)], input_text=input_text), parsed)
        for case, output, observed in zip(parsed, records(cpp_output, parsed), actual, strict=True):
            expected = cpp_counters(output, case)
            if expected != observed:
                raise AssertionError(f"{case.name} counters differ, C++ {expected!r}, Rust {observed!r}")
            if (f"xfer_save {case.expected_xfer_hex}" not in output
                    or f"roundtrip_xfer {case.expected_xfer_hex}" not in output):
                raise AssertionError(f"{case.name} deviates from the 137-byte Xfer fixture")

        # Verify that the fixtures distinguish the two loss counters during restore.
        swapped = source.read_text()
        for kind, other in [("units", "buildings"), ("buildings", "units")]:
            old = f"total_{kind}_lost: snapshot.total_{kind}_lost,"
            if swapped.count(old) != 1:
                raise AssertionError(f"Expected one restore assignment for {kind}")
            swapped = swapped.replace(old, f"total_{kind}_lost: snapshot.total_{other}_lost,")
        control = work / "swapped_losses.rs"
        control.write_text(swapped)
        control_binary = score.build_score_driver(args.rustc, work, control, RUST_DRIVER)
        changed = records(run([str(control_binary)], input_text=input_text), parsed)
        if changed == actual:
            raise AssertionError("Negative control failed to detect swapped loss totals")

        digest = golden_record(repo, scenario_path, scenario, cpp_output, len(parsed))
        if not args.update_golden:
            golden = json.loads(golden_path.read_text())
            if golden != digest:
                differing = [key for key in digest if golden.get(key) != digest[key]]
                raise AssertionError(
                    f"C++ golden digest mismatch: {', '.join(differing)}; "
                    "review drift before --update-golden"
                )

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"Matched 34 production ScoreKeeper counters across {len(parsed)} MissionStats cases. "
        "Detected the swapped-loss negative control. "
        "Legacy 137-byte Xfer layout and version rejection are C++ only."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
