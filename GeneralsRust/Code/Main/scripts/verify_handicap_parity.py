#!/usr/bin/env python3
"""Compare complete original C++ and production Rust Handicap behavior.

The C++ executable compiles Handicap.cpp and its original header with only
PreRTS, BaseType, Player, Dict, and ThingTemplate stubbed (using exact retail
Zero Hour KindOf bit positions with ALLOW_SURRENDER undefined). The Rust
executable includes the production module directly. For each case, compare the
IEEE-754 f32 result bits returned by getHandicap / get_handicap across default
initialization, partial sequential Dict updates, init resets, and KindOf masks.
This is bounded host-compiler evidence, not a proof for untested float values
or KindOf bits.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import struct
import subprocess
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[4]
CPP_SOURCE = "GeneralsMD/Code/GameEngine/Source/Common/RTS/Handicap.cpp"
CPP_INCLUDE = "GeneralsMD/Code/GameEngine/Include"
CPP_HEADER = "GeneralsMD/Code/GameEngine/Include/Common/Handicap.h"
RUST_SOURCE = "GeneralsRust/Code/GameEngine/Common/src/common/rts/handicap.rs"
DEFAULT_SCENARIO = "parity_scenarios/handicap.v1.json"
DEFAULT_GOLDEN = "parity_golden/handicap_cpp.v1.json"

EXPECTED_KINDOF_BITS = {
    "STRUCTURE": 7,
    "INFANTRY": 8,
    "VEHICLE": 9,
    "AIRCRAFT": 10,
    "DRAWABLE_ONLY": 32,
    "MP_COUNT_FOR_VICTORY": 33,
    "REBUILD_HOLE": 34,
}
VALID_HANDICAP_TYPES = ("BUILDCOST", "BUILDTIME")

PRERTS_STUB = r'''#pragma once

#include <cstdint>
#include <cstring>
#include <string>
#include <unordered_map>

using Int = int;
using UnsignedInt = unsigned int;
using Bool = bool;
using Real = float;

class AsciiString {
public:
    void clear() { m_data.clear(); }
    void set(const char* s) { m_data = s ? s : ""; }
    void concat(const char* s) { if (s) m_data += s; }
    const char* str() const { return m_data.c_str(); }

private:
    std::string m_data;
};

enum NameKeyType {
    NAMEKEY_INVALID = 0,
    NAMEKEY_MAX = 1 << 23,
    FORCE_NAMEKEYTYPE_LONG = 0x7fffffff
};

class NameKeyGenerator {
public:
    NameKeyType nameToKey(const AsciiString& name) { return nameToKey(name.str()); }
    NameKeyType nameToKey(const char* name) {
        std::string key = name ? name : "";
        auto it = m_keys.find(key);
        if (it != m_keys.end()) {
            return it->second;
        }
        NameKeyType next = static_cast<NameKeyType>(m_nextId++);
        m_keys.emplace(std::move(key), next);
        return next;
    }

private:
    std::unordered_map<std::string, NameKeyType> m_keys;
    UnsignedInt m_nextId = 1;
};

extern NameKeyGenerator* TheNameKeyGenerator;

enum KindOfType {
    KINDOF_STRUCTURE = 7,
    KINDOF_INFANTRY = 8,
    KINDOF_VEHICLE = 9,
    KINDOF_AIRCRAFT = 10,
    KINDOF_DRAWABLE_ONLY = 32,
    KINDOF_MP_COUNT_FOR_VICTORY = 33,
    KINDOF_REBUILD_HOLE = 34
};

struct KindOfMaskType {
    std::uint64_t lo = 0;
    std::uint64_t hi = 0;

    void setBit(Int bit) {
        if (bit >= 0 && bit < 64) {
            lo |= (std::uint64_t{1} << bit);
        } else if (bit >= 64 && bit < 128) {
            hi |= (std::uint64_t{1} << (bit - 64));
        }
    }

    Bool test(KindOfType t) const {
        Int bit = static_cast<Int>(t);
        if (bit >= 0 && bit < 64) {
            return (lo & (std::uint64_t{1} << bit)) != 0;
        }
        if (bit >= 64 && bit < 128) {
            return (hi & (std::uint64_t{1} << (bit - 64))) != 0;
        }
        return false;
    }
};
'''

BASETYPE_STUB = '#pragma once\n#include "PreRTS.h"\n'
PLAYER_STUB = '#pragma once\n'

DICT_STUB = r'''#pragma once

#include "PreRTS.h"
#include <unordered_map>

class Dict {
public:
    void setReal(NameKeyType key, Real value) {
        m_reals[static_cast<UnsignedInt>(key)] = value;
    }

    Real getReal(NameKeyType key, Bool* exists = nullptr) const {
        auto it = m_reals.find(static_cast<UnsignedInt>(key));
        if (it != m_reals.end()) {
            if (exists) {
                *exists = true;
            }
            return it->second;
        }
        if (exists) {
            *exists = false;
        }
        return 0.0f;
    }

private:
    std::unordered_map<UnsignedInt, Real> m_reals;
};
'''

THING_TEMPLATE_STUB = r'''#pragma once

#include "PreRTS.h"

class ThingTemplate {
public:
    explicit ThingTemplate(KindOfMaskType mask) : m_kindof(mask) {}
    Bool isKindOf(KindOfType t) const { return m_kindof.test(t); }

private:
    KindOfMaskType m_kindof;
};
'''

CPP_DRIVER = r'''#include "PreRTS.h"
#include "Common/Handicap.h"
#include "Common/Dict.h"
#include "Common/ThingTemplate.h"

#include <cstdint>
#include <cstring>
#include <iomanip>
#include <iostream>
#include <stdexcept>
#include <string>

static NameKeyGenerator g_name_key_generator;
NameKeyGenerator* TheNameKeyGenerator = &g_name_key_generator;

static Handicap::HandicapType parse_handicap_type(const std::string& token) {
    if (token == "BUILDCOST") {
        return Handicap::BUILDCOST;
    }
    if (token == "BUILDTIME") {
        return Handicap::BUILDTIME;
    }
    throw std::runtime_error("unknown handicap type: " + token);
}

static std::uint32_t f32_bits(Real value) {
    std::uint32_t bits = 0;
    std::memcpy(&bits, &value, sizeof(bits));
    return bits;
}

int main() {
    std::size_t case_count = 0;
    if (!(std::cin >> case_count)) {
        return 1;
    }
    for (std::size_t case_idx = 0; case_idx < case_count; ++case_idx) {
        Handicap handicap;
        std::size_t step_count = 0;
        std::cin >> step_count;
        for (std::size_t step_idx = 0; step_idx < step_count; ++step_idx) {
            std::string op;
            std::cin >> op;
            if (op == "INIT") {
                handicap.init();
            } else if (op == "DICT") {
                std::size_t entry_count = 0;
                std::cin >> entry_count;
                Dict dict;
                for (std::size_t entry_idx = 0; entry_idx < entry_count; ++entry_idx) {
                    std::string key;
                    Real value = 0.0f;
                    std::cin >> key >> value;
                    dict.setReal(TheNameKeyGenerator->nameToKey(key.c_str()), value);
                }
                handicap.readFromDict(&dict);
            } else {
                throw std::runtime_error("unknown step op: " + op);
            }
        }

        std::size_t query_count = 0;
        std::cin >> query_count;
        std::cout << "case " << case_idx << '\n';
        for (std::size_t query_idx = 0; query_idx < query_count; ++query_idx) {
            std::string ht_token;
            std::uint64_t mask_hi = 0;
            std::uint64_t mask_lo = 0;
            std::cin >> ht_token >> mask_hi >> mask_lo;
            KindOfMaskType mask;
            mask.hi = mask_hi;
            mask.lo = mask_lo;
            ThingTemplate tmpl(mask);
            Real value = handicap.getHandicap(parse_handicap_type(ht_token), &tmpl);
            std::cout << "query " << ht_token << ' ' << mask_hi << ' ' << mask_lo << " 0x"
                      << std::hex << std::setw(8) << std::setfill('0') << f32_bits(value)
                      << std::dec << '\n';
        }
        std::cout << "end\n";
    }
    return 0;
}
'''

RUST_DRIVER = r'''#[path = r#"__RUST_MODULE__"#]
mod production;

use production::{
    mask_from_bits, Dict, Handicap, HandicapType, KindOfType, ThingTemplate, ThingType,
    NAME_KEY_GENERATOR,
};
use std::io::{self, Read};

fn parse_handicap_type(token: &str) -> HandicapType {
    match token {
        "BUILDCOST" => HandicapType::BuildCost,
        "BUILDTIME" => HandicapType::BuildTime,
        other => panic!("unknown handicap type: {other}"),
    }
}

fn next_token<'a>(tokens: &mut impl Iterator<Item = &'a str>) -> &'a str {
    tokens.next().expect("unexpected end of input")
}

fn main() {
    assert_eq!(KindOfType::Structure as u32, 7);
    assert_eq!(KindOfType::Infantry as u32, 8);
    assert_eq!(KindOfType::Vehicle as u32, 9);
    assert_eq!(KindOfType::Aircraft as u32, 10);

    let mode = std::env::args().nth(1).unwrap_or_else(|| "production".to_string());
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut tokens = input.split_whitespace();

    let case_count: usize = next_token(&mut tokens).parse().unwrap();
    for case_idx in 0..case_count {
        let mut handicap = Handicap::new();
        let step_count: usize = next_token(&mut tokens).parse().unwrap();
        for _ in 0..step_count {
            match next_token(&mut tokens) {
                "INIT" => handicap.init(),
                "DICT" => {
                    let entry_count: usize = next_token(&mut tokens).parse().unwrap();
                    let mut dict = Dict::new();
                    for _ in 0..entry_count {
                        let key = next_token(&mut tokens);
                        let value: f32 = next_token(&mut tokens).parse().unwrap();
                        dict.set_real(NAME_KEY_GENERATOR.name_to_key(key), value);
                    }
                    handicap.read_from_dict(&dict);
                }
                other => panic!("unknown step op: {other}"),
            }
        }

        let query_count: usize = next_token(&mut tokens).parse().unwrap();
        println!("case {case_idx}");
        for _ in 0..query_count {
            let ht_token = next_token(&mut tokens);
            let ht = parse_handicap_type(ht_token);
            let mask_hi: u64 = next_token(&mut tokens).parse().unwrap();
            let mask_lo: u64 = next_token(&mut tokens).parse().unwrap();
            let raw_bits = ((mask_hi as u128) << 64) | (mask_lo as u128);
            let mask = mask_from_bits(raw_bits);
            let tmpl = ThingTemplate::with_kindof(mask);
            let value = match mode.as_str() {
                "production" => handicap.get_handicap(ht, &tmpl),
                "wrong-kindof-32-33-34" => {
                    // Simulate legacy shifted KindOf where bit 32 (DRAWABLE_ONLY)
                    // was mistaken for Structure.
                    if (raw_bits & (1u128 << 32)) != 0 {
                        handicap.get_handicap_for_type(ht, ThingType::Buildings)
                    } else {
                        handicap.get_handicap(ht, &tmpl)
                    }
                }
                "infantry-as-buildings" => {
                    if tmpl.is_kind_of(KindOfType::Infantry) {
                        handicap.get_handicap_for_type(ht, ThingType::Buildings)
                    } else {
                        handicap.get_handicap(ht, &tmpl)
                    }
                }
                other => panic!("unknown driver mode: {other}"),
            };
            println!("query {ht_token} {mask_hi} {mask_lo} 0x{:08x}", value.to_bits());
        }
        println!("end");
    }
}
'''


def run(command: list[str], *, input_text: str | None = None) -> str:
    return subprocess.run(
        command, input=input_text, text=True, capture_output=True, check=True, timeout=60
    ).stdout


def validate_cases(scenario: dict) -> list[dict]:
    if scenario.get("schema") != "generals.handicap.scenario.v1":
        raise ValueError("unsupported handicap scenario schema")
    if not isinstance(scenario.get("scenario"), str) or not scenario["scenario"]:
        raise ValueError("scenario must have a nonempty name")
    kindof_bits = scenario.get("kindof_bits")
    if kindof_bits != EXPECTED_KINDOF_BITS:
        raise ValueError(
            f"kindof_bits must match retail ZH layout {EXPECTED_KINDOF_BITS}"
        )
    raw_cases = scenario.get("cases")
    if not isinstance(raw_cases, list) or not raw_cases:
        raise ValueError("cases must be a nonempty array")

    parsed_cases: list[dict] = []
    seen_names: set[str] = set()
    total_queries = 0

    for case in raw_cases:
        if not isinstance(case, dict):
            raise ValueError("each case must be an object")
        name = case.get("name")
        if not isinstance(name, str) or not name or name in seen_names:
            raise ValueError(f"invalid or duplicate case name: {name!r}")
        seen_names.add(name)

        raw_steps = case.get("steps")
        if not isinstance(raw_steps, list):
            raise ValueError(f"case {name}: steps must be an array")
        steps: list[dict] = []
        for step in raw_steps:
            if not isinstance(step, dict):
                raise ValueError(f"case {name}: step must be an object")
            op = step.get("op")
            if op == "init":
                steps.append({"op": "init"})
            elif op == "read_dict":
                raw_entries = step.get("entries")
                if not isinstance(raw_entries, list):
                    raise ValueError(f"case {name}: read_dict entries must be an array")
                entries: list[tuple[str, float]] = []
                for entry in raw_entries:
                    if not isinstance(entry, dict):
                        raise ValueError(f"case {name}: dict entry must be an object")
                    key = entry.get("key")
                    value = entry.get("value")
                    if (
                        not isinstance(key, str)
                        or not key
                        or not key.isascii()
                        or any(ch.isspace() for ch in key)
                    ):
                        raise ValueError(f"case {name}: invalid dict key {key!r}")
                    if isinstance(value, bool) or not isinstance(value, (int, float)):
                        raise ValueError(f"case {name}: invalid dict value {value!r}")
                    fval = float(value)
                    if not math.isfinite(fval):
                        raise ValueError(f"case {name}: non-finite dict value {value!r}")
                    entries.append((key, fval))
                steps.append({"op": "read_dict", "entries": entries})
            else:
                raise ValueError(f"case {name}: unsupported step op {op!r}")

        raw_queries = case.get("queries")
        if not isinstance(raw_queries, list) or not raw_queries:
            raise ValueError(f"case {name}: queries must be a nonempty array")
        queries: list[tuple[str, int, int]] = []
        for query in raw_queries:
            if not isinstance(query, dict):
                raise ValueError(f"case {name}: query must be an object")
            ht = query.get("handicap_type")
            if ht not in VALID_HANDICAP_TYPES:
                raise ValueError(f"case {name}: invalid handicap_type {ht!r}")
            flags = query.get("kindof")
            if not isinstance(flags, list) or any(not isinstance(f, str) for f in flags):
                raise ValueError(f"case {name}: kindof must be an array of strings")
            if len(flags) != len(set(flags)):
                raise ValueError(f"case {name}: duplicate kindof flag in {flags!r}")
            mask = 0
            for flag in flags:
                if flag not in EXPECTED_KINDOF_BITS:
                    raise ValueError(f"case {name}: unknown kindof flag {flag!r}")
                mask |= 1 << EXPECTED_KINDOF_BITS[flag]
            mask_lo = mask & ((1 << 64) - 1)
            mask_hi = mask >> 64
            queries.append((ht, mask_hi, mask_lo))

        total_queries += len(queries)
        parsed_cases.append({"name": name, "steps": steps, "queries": queries})

    if type(scenario.get("expected_cases")) is not int or scenario["expected_cases"] != len(parsed_cases):
        raise ValueError("expected_cases does not match scenario case count")
    if type(scenario.get("expected_queries")) is not int or scenario["expected_queries"] != total_queries:
        raise ValueError("expected_queries does not match scenario query count")
    return parsed_cases


def encode_input(parsed_cases: list[dict]) -> str:
    lines = [str(len(parsed_cases))]
    for case in parsed_cases:
        lines.append(str(len(case["steps"])))
        for step in case["steps"]:
            if step["op"] == "init":
                lines.append("INIT")
            else:
                entries = step["entries"]
                lines.append(f"DICT {len(entries)}")
                for key, value in entries:
                    lines.append(f"{key} {repr(value)}")
        lines.append(str(len(case["queries"])))
        for ht, mask_hi, mask_lo in case["queries"]:
            lines.append(f"{ht} {mask_hi} {mask_lo}")
    return "\n".join(lines) + "\n"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def golden_record(repo: Path, scenario_path: Path, scenario: dict, output: str,
                  count: int) -> dict:
    return {
        "schema": "generals.handicap.cpp_golden.v1",
        "scenario": scenario["scenario"],
        "scenario_sha256": sha256(scenario_path.read_bytes()),
        "cpp_source_sha256": sha256((repo / CPP_SOURCE).read_bytes()),
        "cpp_header_sha256": sha256((repo / CPP_HEADER).read_bytes()),
        "cases": count,
        "cpp_output_sha256": sha256(output.encode("utf-8")),
    }


def records(output: str, parsed_cases: list[dict]) -> list[list[str]]:
    groups = [group.splitlines() for group in output.split("end\n")]
    if groups[-1] != []:
        raise AssertionError("producer omitted final end marker or emitted trailing data")
    groups.pop()
    if len(groups) != len(parsed_cases):
        raise AssertionError(
            f"producer returned {len(groups)} cases, expected {len(parsed_cases)}"
        )
    return groups


def format_record_float(line: str) -> str:
    parts = line.split()
    if len(parts) == 5 and parts[0] == "query" and parts[4].startswith("0x") and len(parts[4]) == 10:
        value = struct.unpack(">f", bytes.fromhex(parts[4][2:]))[0]
        return f"{line!r} ({value!r})"
    return repr(line)


def first_difference(
    expected: list[list[str]], actual: list[list[str]], parsed_cases: list[dict]
) -> str | None:
    for case_idx, (left, right) in enumerate(zip(expected, actual)):
        for line_idx in range(max(len(left), len(right))):
            cpp = left[line_idx] if line_idx < len(left) else "<end>"
            rust = right[line_idx] if line_idx < len(right) else "<end>"
            if cpp != rust:
                case_name = parsed_cases[case_idx]["name"]
                return (
                    f"case {case_idx} ({case_name}), record {line_idx}: "
                    f"C++={format_record_float(cpp)}, Rust={format_record_float(rust)}"
                )
    return None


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
    parsed_cases = validate_cases(scenario)
    input_text = encode_input(parsed_cases)
    total_queries = sum(len(case["queries"]) for case in parsed_cases)

    with tempfile.TemporaryDirectory(prefix="generals-handicap-") as temp:
        work = Path(temp)
        (work / "Lib").mkdir()
        (work / "Common").mkdir()
        (work / "PreRTS.h").write_text(PRERTS_STUB)
        (work / "Lib" / "BaseType.h").write_text(BASETYPE_STUB)
        (work / "Common" / "Player.h").write_text(PLAYER_STUB)
        (work / "Common" / "Dict.h").write_text(DICT_STUB)
        (work / "Common" / "ThingTemplate.h").write_text(THING_TEMPLATE_STUB)

        cpp_driver = work / "driver.cpp"
        cpp_driver.write_text(CPP_DRIVER)
        rust_source = repo / RUST_SOURCE
        # handicap.rs starts with inner doc comments (`//!`), so load it via #[path]
        # rather than include!. Append a tiny safe constructor in the temp copy only
        # because KindOfMask::bits is private and DRAWABLE_ONLY/MP_COUNT_FOR_VICTORY/
        # REBUILD_HOLE (bits 32/33/34) are not variants of handicap::KindOfType.
        rust_module = work / "handicap_module.rs"
        rust_module.write_text(
            rust_source.read_text()
            + "\npub fn mask_from_bits(bits: u128) -> KindOfMask {\n"
            + "    KindOfMask { bits }\n"
            + "}\n"
        )
        rust_driver = work / "driver.rs"
        rust_driver.write_text(RUST_DRIVER.replace("__RUST_MODULE__", str(rust_module)))

        cpp_binary, rust_binary = work / "original", work / "ported"
        run([
            args.cxx, "-std=c++17", "-O0", "-I", str(work), "-I", str(repo / CPP_INCLUDE),
            str(repo / CPP_SOURCE), str(cpp_driver), "-o", str(cpp_binary),
        ])
        run([
            args.rustc, "--edition=2024", "-A", "dead_code", str(rust_driver),
            "-o", str(rust_binary),
        ])

        cpp_output = run([str(cpp_binary)], input_text=input_text)
        expected = records(cpp_output, parsed_cases)
        digest = golden_record(repo, scenario_path, scenario, cpp_output, len(parsed_cases))
        if not args.update_golden:
            golden = json.loads(golden_path.read_text())
            if golden != digest:
                differing = [key for key in digest if golden.get(key) != digest[key]]
                raise AssertionError(
                    f"C++ golden digest mismatch: {', '.join(differing)}; "
                    "review drift before --update-golden"
                )

        actual = records(run([str(rust_binary), "production"], input_text=input_text), parsed_cases)
        if difference := first_difference(expected, actual, parsed_cases):
            print(f"FAIL (production): {difference}")
            return 1

        # Negative controls exercise the same comparator against deliberate
        # KindOf/ThingType regressions (old shifted 32/33/34 mapping and
        # INFANTRY classified as Buildings).
        for control in ("wrong-kindof-32-33-34", "infantry-as-buildings"):
            mutated = records(run([str(rust_binary), control], input_text=input_text), parsed_cases)
            if first_difference(expected, mutated, parsed_cases) is None:
                raise AssertionError(f"negative control {control!r} failed to detect mismatch")

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"PASS: {len(parsed_cases)} C++/Rust cases ({total_queries} queries); "
        "f32 bits match; negative controls detected"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
