#!/usr/bin/env python3
"""Compare original C++ and production Rust MissionStats behavior.

The C++ executable compiles MissionStats.cpp and its original header with only
minimal PreRTS/BaseType/GameCommon/Snapshot/Player/Xfer stubs (matching Xfer.cpp
semantics for xferVersion, xferInt, and xferUser). The Rust executable includes
the production mission_stats.rs module (stubbing only MAX_PLAYER_COUNT = 16).
For each scenario case, compare CRC, default-initialized 137-byte Xfer output,
populated/loaded Xfer output, load round-trip over dirty state, invalid-version
rejection, and optional init() reset. This is bounded host-compiler evidence,
not a proof for untested inputs or XferLoad short-read partial mutations.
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


ROOT = Path(__file__).resolve().parents[4]
CPP_SOURCE = "GeneralsMD/Code/GameEngine/Source/Common/RTS/MissionStats.cpp"
CPP_INCLUDE = "GeneralsMD/Code/GameEngine/Include"
CPP_HEADER = "GeneralsMD/Code/GameEngine/Include/Common/MissionStats.h"
RUST_SOURCE = "GeneralsRust/Code/GameEngine/Common/src/common/rts/mission_stats.rs"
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

RUST_DRIVER = r'''
mod common {
    pub mod game_common {
        pub const MAX_PLAYER_COUNT: usize = 16;
    }
    pub mod rts {
        #[path = r#"__RUST_SOURCE__"#]
        pub mod mission_stats;
    }
}

use common::rts::mission_stats::{
    MAX_PLAYER_COUNT, MISSION_STATS_XFER_SIZE, MISSION_STATS_XFER_VERSION, MissionStats,
};
use std::io::{self, Read};

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => panic!("invalid hex byte: {b}"),
    }
}

fn from_hex(hex: &str) -> Vec<u8> {
    let raw = hex.as_bytes();
    assert!(raw.len() % 2 == 0, "odd-length hex string");
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.chunks_exact(2) {
        out.push((hex_nibble(pair[0]) << 4) | hex_nibble(pair[1]));
    }
    out
}

fn dirty_payload() -> Vec<u8> {
    let mut out = Vec::with_capacity(MISSION_STATS_XFER_SIZE);
    out.push(1u8);
    for i in 0..MAX_PLAYER_COUNT {
        out.extend_from_slice(&(1000 + i as i32).to_le_bytes());
    }
    out.extend_from_slice(&777i32.to_le_bytes());
    for i in 0..MAX_PLAYER_COUNT {
        out.extend_from_slice(&(-2000 - i as i32).to_le_bytes());
    }
    out.extend_from_slice(&(-888i32).to_le_bytes());
    out
}

fn make_fresh(mode: Option<&str>) -> MissionStats {
    if mode == Some("default") {
        MissionStats::default()
    } else {
        MissionStats::new()
    }
}

fn main() {
    assert_eq!(MAX_PLAYER_COUNT, 16);
    assert_eq!(MISSION_STATS_XFER_VERSION, 1);
    assert_eq!(MISSION_STATS_XFER_SIZE, 137);

    let mode = std::env::args().nth(1);
    let mode_ref = mode.as_deref();
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut values = input.split_whitespace();

    let reject_count: usize = values.next().unwrap().parse().unwrap();
    let mut reject_versions = Vec::with_capacity(reject_count);
    for _ in 0..reject_count {
        reject_versions.push(values.next().unwrap().parse::<u8>().unwrap());
    }
    let dirty = dirty_payload();

    while let Some(name) = values.next() {
        let reset_flag: i32 = values.next().unwrap().parse().unwrap();
        let input_hex = values.next().unwrap();
        let input_bytes = from_hex(input_hex);

        let mut units_killed = [0i32; MAX_PLAYER_COUNT];
        for slot in &mut units_killed {
            *slot = values.next().unwrap().parse().unwrap();
        }
        let units_lost: i32 = values.next().unwrap().parse().unwrap();
        let mut buildings_killed = [0i32; MAX_PLAYER_COUNT];
        for slot in &mut buildings_killed {
            *slot = values.next().unwrap().parse().unwrap();
        }
        let buildings_lost: i32 = values.next().unwrap().parse().unwrap();

        let fresh = make_fresh(mode_ref);
        assert_eq!(fresh.units_killed_all(), &[0; MAX_PLAYER_COUNT]);
        assert_eq!(fresh.buildings_killed_all(), &[0; MAX_PLAYER_COUNT]);
        assert_eq!(fresh.units_lost(), 0);
        assert_eq!(fresh.buildings_lost(), 0);
        let default_bytes = fresh.xfer_save();

        let mut stats = make_fresh(mode_ref);
        for (idx, &val) in units_killed.iter().enumerate() {
            assert!(stats.set_units_killed(idx, val));
            assert_eq!(stats.units_killed(idx), Some(val));
        }
        assert!(!stats.set_units_killed(MAX_PLAYER_COUNT, 1));
        assert_eq!(stats.units_killed(MAX_PLAYER_COUNT), None);
        stats.set_units_lost(units_lost);
        assert_eq!(stats.units_lost(), units_lost);

        for (idx, &val) in buildings_killed.iter().enumerate() {
            assert!(stats.set_buildings_killed(idx, val));
            assert_eq!(stats.buildings_killed(idx), Some(val));
        }
        assert!(!stats.set_buildings_killed(MAX_PLAYER_COUNT, 1));
        assert_eq!(stats.buildings_killed(MAX_PLAYER_COUNT), None);
        stats.set_buildings_lost(buildings_lost);
        assert_eq!(stats.buildings_lost(), buildings_lost);

        let mut saved = stats.xfer_save();
        if mode_ref == Some("swap-lost") {
            // Swap m_unitsLost (offset 65..69) and m_buildingsLost (offset 133..137).
            for i in 0..4 {
                saved.swap(65 + i, 133 + i);
            }
        }

        let mut roundtrip = make_fresh(mode_ref);
        assert_eq!(roundtrip.xfer_load(&dirty), Ok(()));
        assert_eq!(roundtrip.xfer_load(&input_bytes), Ok(()));
        let before_post = roundtrip.clone();
        roundtrip.load_post_process();
        assert_eq!(roundtrip, before_post);
        assert_eq!(roundtrip, stats);
        let roundtrip_bytes = roundtrip.xfer_save();

        println!("name {name}");
        println!("crc {}", fresh.crc());
        println!("default_xfer {}", to_hex(&default_bytes));
        println!("xfer_len {}", saved.len());
        println!("xfer_save {}", to_hex(&saved));
        println!("roundtrip_xfer {}", to_hex(&roundtrip_bytes));

        for &bad_ver in &reject_versions {
            let mut target = make_fresh(mode_ref);
            assert_eq!(target.xfer_load(&dirty), Ok(()));
            let baseline = target.clone();
            let mut bad_bytes = saved.clone();
            bad_bytes[0] = bad_ver;
            assert!(target.xfer_load(&bad_bytes).is_err());
            assert_eq!(target, baseline);
            println!("reject_v{bad_ver} err {}", to_hex(&target.xfer_save()));
        }

        if reset_flag != 0 {
            stats.init();
            assert_eq!(stats, fresh);
            assert_eq!(stats.units_killed_all(), &[0; MAX_PLAYER_COUNT]);
            assert_eq!(stats.buildings_killed_all(), &[0; MAX_PLAYER_COUNT]);
            assert_eq!(stats.units_lost(), 0);
            assert_eq!(stats.buildings_lost(), 0);
            println!("after_init_xfer {}", to_hex(&stats.xfer_save()));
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


def first_difference(
    expected: list[list[str]], actual: list[list[str]], parsed: list[Case]
) -> str | None:
    for idx, (left, right) in enumerate(zip(expected, actual)):
        for line in range(max(len(left), len(right))):
            cpp = left[line] if line < len(left) else "<end>"
            rust = right[line] if line < len(right) else "<end>"
            if cpp != rust:
                return (
                    f"case {idx} ({parsed[idx].name}), record {line}: "
                    f"C++={cpp!r}, Rust={rust!r}"
                )
    return None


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
        rust_driver = work / "driver.rs"
        rust_source = repo / RUST_SOURCE
        rust_driver.write_text(RUST_DRIVER.replace("__RUST_SOURCE__", str(rust_source)))
        cpp_binary, rust_binary = work / "original", work / "ported"
        run([
            args.cxx, "-std=c++17", "-O0",
            "-I", str(work), "-I", str(repo / CPP_INCLUDE),
            str(repo / CPP_SOURCE), str(cpp_driver), "-o", str(cpp_binary),
        ])
        run([
            args.rustc, "--edition=2024", "-A", "dead_code",
            str(rust_driver), "-o", str(rust_binary),
        ])

        cpp_output = run([str(cpp_binary)], input_text=input_text)
        expected = records(cpp_output, parsed)
        digest = golden_record(repo, scenario_path, scenario, cpp_output, len(parsed))
        if not args.update_golden:
            golden = json.loads(golden_path.read_text())
            if golden != digest:
                differing = [key for key in digest if golden.get(key) != digest[key]]
                raise AssertionError(
                    f"C++ golden digest mismatch: {', '.join(differing)}; "
                    "review drift before --update-golden"
                )
        for mode in ("new", "default"):
            actual = records(run([str(rust_binary), mode], input_text=input_text), parsed)
            if difference := first_difference(expected, actual, parsed):
                print(f"FAIL ({mode}): {difference}")
                return 1

        # Swap units_lost and buildings_lost bytes at the observer to verify the
        # comparator catches field-order drift independent of production code.
        mutated = records(run([str(rust_binary), "swap-lost"], input_text=input_text), parsed)
        if first_difference(expected, mutated, parsed) is None:
            raise AssertionError(
                "negative control failed to detect swapped units_lost/buildings_lost bytes"
            )

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"PASS: {len(parsed)} C++/Rust cases; new and default constructors, 137-byte Xfer "
        "save/round-trip, invalid version rejection, and init() reset match; "
        "negative control detected"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
