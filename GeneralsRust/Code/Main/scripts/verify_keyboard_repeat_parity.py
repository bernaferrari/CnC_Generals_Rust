#!/usr/bin/env python3
"""Execute original C++ and production Rust repeat bodies on identical states.

Checks arbitration, unsigned frame arithmetic and sequence updates; bypasses
OS event ingestion, layouts and message delivery, so proves none of those.
DirectInput numeric fixture values are from Microsoft windows-sys 0.61.2
Win32/Devices/HumanInterfaceDevice. The entire key/layout pipeline is excluded.
Requires a C++17 compiler and rustc. Build products live in a temporary directory.
"""

from __future__ import annotations
import argparse
import hashlib
import itertools
import json
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
CPP = "GeneralsMD/Code/GameEngine/Source/GameClient/Input/Keyboard.cpp"
CPP_HEADER = "GeneralsMD/Code/GameEngine/Include/GameClient/Keyboard.h"
RUST = "GeneralsRust/Code/GameEngine/GameClient/src/input/keyboard.rs"
DEFAULT_SCENARIO = "parity_scenarios/keyboard_repeat.v1.json"
DEFAULT_GOLDEN = "parity_golden/keyboard_repeat_cpp.v1.json"


def sources(root: Path) -> tuple[str, str]:
    cpp = (root / CPP).read_text(encoding="latin-1")
    cpp = cpp[cpp.index("Bool Keyboard::checkKeyRepeat(") :]
    cpp = cpp[: cpp.index("}  // end checkKeyRepeat") + 1]
    rust = (root / RUST).read_text()
    enum = rust[
        rust.index("#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]") : rust.index(
            "impl From<WinitKeyCode>"
        )
    ]
    repeat = rust[rust.index("    pub fn update_repeat(") :]
    repeat = repeat[: repeat.index("    /// Update state for next frame")]
    return cpp, enum + RUST_STATE + repeat + "}\n" + RUST_MAIN


CPP_PREFIX = r"""
#include <cstdint>
#include <iostream>
using Bool=bool; using Int=int; using UnsignedByte=uint8_t;
constexpr bool FALSE=false, TRUE=true;
constexpr int KEY_NONE=0, KEY_STATE_DOWN=2, KEY_STATE_AUTOREPEAT=256;
#define BitTest(x, flag) ((x)&(flag))
struct KeyboardIO { enum { STATUS_UNUSED=0 }; uint8_t key=0,status=0; uint16_t state=0; uint32_t sequence=0; };
struct Keyboard {
    static constexpr int NUM_KEYS=256, KEY_REPEAT_DELAY=10;
    KeyboardIO m_keys[256]{}, m_keyStatus[256]{};
    uint32_t m_inputFrame=0;
    bool checkKeyRepeat();
};
"""
CPP_MAIN = r"""
int main() {
    uint32_t frame, sequence; int count, code;
    while (std::cin >> frame >> count) {
        Keyboard k; k.m_inputFrame=frame;
        int first=256;
        for(int i=0;i<count;++i) {
            std::cin >> code >> sequence;
            k.m_keyStatus[code].state=KEY_STATE_DOWN;
            k.m_keyStatus[code].sequence=sequence;
            if(code<first) first=code;
        }
        for(int tick=0;tick<16;++tick) {
            if(tick==8) k.m_keyStatus[first].state=0;
            if(tick==10) { k.m_keyStatus[first].state=KEY_STATE_DOWN; k.m_keyStatus[first].sequence=k.m_inputFrame; }
            ++k.m_inputFrame;
            k.m_keys[0].key=KEY_NONE;
            const bool repeated=k.checkKeyRepeat();
            std::cout << (repeated ? int(k.m_keys[0].key) : -1);
            for(int key=0;key<256;++key) if(k.m_keyStatus[key].state&KEY_STATE_DOWN)
                std::cout << ' ' << key << ':' << k.m_keyStatus[key].sequence;
            std::cout << '\n';
        }
    }
}
"""
RUST_STATE = r"""
use std::collections::HashMap;
use std::time::Instant;
struct KeyboardState { key_sequences:HashMap<KeyCode,u32>, input_frame:u32, repeat_delay_frames:u32, repeat_interval_frames:u32 }
impl KeyboardState {
    fn is_key_down(&self, key:KeyCode)->bool { self.key_sequences.contains_key(&key) }
"""
RUST_MAIN = r"""
fn main() {
    use std::io::{Read, Write};
    let drop_repeat = std::env::args().nth(1).as_deref() == Some("drop-repeat");
    let mut input=String::new(); std::io::stdin().read_to_string(&mut input).unwrap();
    let mut input=input.split_whitespace();
    let output=std::io::stdout(); let mut out=std::io::BufWriter::new(output.lock());
    while let Some(frame)=input.next() {
        let mut k=KeyboardState{key_sequences:HashMap::new(), input_frame:frame.parse().unwrap(), repeat_delay_frames:10,repeat_interval_frames:2};
        let count:usize=input.next().unwrap().parse().unwrap();
        let mut first=255;
        for _ in 0..count {
            let code:u8=input.next().unwrap().parse().unwrap();
            let sequence=input.next().unwrap().parse().unwrap();
            k.key_sequences.insert(from_scan(code), sequence);
            first=first.min(code);
        }
        for tick in 0..16 {
            if tick==8 { k.key_sequences.remove(&from_scan(first)); }
            if tick==10 { k.key_sequences.insert(from_scan(first),k.input_frame); }
            let repeat=k.update_repeat(Instant::now());
            let reported = if drop_repeat { None } else { repeat.first() };
            write!(out,"{}",reported.map(|key|to_scan(*key) as i32).unwrap_or(-1)).unwrap();
            let mut states:Vec<_>=k.key_sequences.iter().map(|(key,seq)|(to_scan(*key),*seq)).collect();
            states.sort();
            for (key,seq) in states { write!(out," {}:{}",key,seq).unwrap(); }
            writeln!(out).unwrap();
        }
    }
}
"""


def run(command: list[str], *, input_text: str | None = None) -> str:
    return subprocess.run(
        command,
        input=input_text,
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
    ).stdout


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def load_scenario(
    scenario: dict,
) -> tuple[list[tuple[str, str, int]], list[tuple[int, list[tuple[int, int]]]], int]:
    if scenario.get("schema") != "generals.keyboard_repeat.scenario.v1":
        raise ValueError("unsupported keyboard repeat scenario schema")
    if not isinstance(scenario.get("scenario"), str) or not scenario["scenario"]:
        raise ValueError("scenario must have a nonempty name")
    ticks = scenario.get("ticks_per_case")
    release_tick = scenario.get("release_first_at_tick")
    repress_tick = scenario.get("repress_first_at_tick")
    if (
        type(ticks) is not int
        or type(release_tick) is not int
        or type(repress_tick) is not int
        or (ticks, release_tick, repress_tick) != (16, 8, 10)
    ):
        raise ValueError("driver requires ticks_per_case=16, release=8, repress=10")
    raw_codes = scenario.get("codes")
    if not isinstance(raw_codes, list) or len(raw_codes) < 2:
        raise ValueError("codes must be an array with at least two entries")
    codes: list[tuple[str, str, int]] = []
    seen_keys: set[str] = set()
    seen_symbols: set[str] = set()
    seen_scans: set[int] = set()
    for entry in raw_codes:
        if not isinstance(entry, list) or len(entry) != 3:
            raise ValueError(f"invalid code entry: {entry!r}")
        key, symbol, scan = entry
        for label, value in (("key", key), ("symbol", symbol)):
            if (
                not isinstance(value, str)
                or not value
                or not value.isascii()
                or any(ch.isspace() for ch in value)
            ):
                raise ValueError(f"invalid {label} in code entry: {entry!r}")
        if type(scan) is not int or not 1 <= scan <= 255:
            raise ValueError(f"scan code must be an integer in 1..255: {entry!r}")
        if key in seen_keys or symbol in seen_symbols or scan in seen_scans:
            raise ValueError(f"duplicate entry in codes: {entry!r}")
        seen_keys.add(key)
        seen_symbols.add(symbol)
        seen_scans.add(scan)
        codes.append((key, symbol, scan))

    def require_u32(value: object, name: str) -> int:
        if type(value) is not int or not 0 <= value <= 0xFFFFFFFF:
            raise ValueError(f"{name} must be a u32 integer")
        return value

    raw_pairs = scenario.get("pair_templates")
    if not isinstance(raw_pairs, list) or not raw_pairs:
        raise ValueError("pair_templates must be a nonempty array")
    pair_templates = [
        (
            require_u32(item.get("frame"), "pair_templates.frame"),
            require_u32(item.get("first_sequence"), "pair_templates.first_sequence"),
            require_u32(item.get("second_sequence"), "pair_templates.second_sequence"),
        )
        for item in raw_pairs
        if isinstance(item, dict)
    ]
    if len(pair_templates) != len(raw_pairs):
        raise ValueError("each pair_templates entry must be an object")

    raw_singles = scenario.get("single_cases")
    if not isinstance(raw_singles, list) or not raw_singles:
        raise ValueError("single_cases must be a nonempty array")
    single_cases = [
        (
            require_u32(item.get("frame"), "single_cases.frame"),
            require_u32(item.get("sequence"), "single_cases.sequence"),
        )
        for item in raw_singles
        if isinstance(item, dict)
    ]
    if len(single_cases) != len(raw_singles):
        raise ValueError("each single_cases entry must be an object")

    scan_codes = [scan for _, _, scan in codes]
    cases: list[tuple[int, list[tuple[int, int]]]] = []
    for a, b in itertools.combinations(scan_codes, 2):
        for frame, first_seq, second_seq in pair_templates:
            cases.append((frame, [(a, first_seq), (b, second_seq)]))
    for scan in scan_codes:
        for frame, seq in single_cases:
            cases.append((frame, [(scan, seq)]))

    if (
        type(scenario.get("expected_cases")) is not int
        or scenario["expected_cases"] != len(cases)
    ):
        raise ValueError("expected_cases does not match scenario case count")
    if (
        type(scenario.get("expected_frames")) is not int
        or scenario["expected_frames"] != len(cases) * ticks
    ):
        raise ValueError("expected_frames does not match scenario frame count")
    return codes, cases, ticks


def golden_record(
    repo: Path, scenario_path: Path, scenario: dict, output: str, count: int
) -> dict:
    return {
        "schema": "generals.keyboard_repeat.cpp_golden.v1",
        "scenario": scenario["scenario"],
        "scenario_sha256": sha256(scenario_path.read_bytes()),
        "cpp_source_sha256": sha256((repo / CPP).read_bytes()),
        "cpp_header_sha256": sha256((repo / CPP_HEADER).read_bytes()),
        "cases": count,
        "cpp_output_sha256": sha256(output.encode("utf-8")),
    }


def first_difference(
    expected: list[str],
    actual: list[str],
    cases: list[tuple[int, list[tuple[int, int]]]],
    ticks: int,
) -> str | None:
    for index, (a, b) in enumerate(itertools.zip_longest(expected, actual)):
        if a != b:
            case_idx = index // ticks
            fixture = cases[case_idx] if case_idx < len(cases) else "<extra>"
            return f"case={case_idx} tick={index % ticks} fixture={fixture} C++={a} Rust={b}"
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
    codes, cases, ticks = load_scenario(scenario)

    cpp, rust = sources(repo)
    to_scan = (
        "fn to_scan(key:KeyCode)->u8 { match key {"
        + "".join(f"KeyCode::{key}=>{code}," for key, _, code in codes)
        + "KeyCode::Unknown=>0} }"
    )
    from_scan = (
        "fn from_scan(code:u8)->KeyCode { match code {"
        + "".join(f"{code}=>KeyCode::{key}," for key, _, code in codes)
        + '_=>panic!("unknown fixture code")} }'
    )
    header = (repo / CPP_HEADER).read_text()
    delay = int(re.search(r"KEY_REPEAT_DELAY\s*=\s*(\d+)", header).group(1))
    rust_source = (repo / RUST).read_text()
    rust_delay = int(
        re.search(r"pub const KEY_REPEAT_DELAY: u32 = (\d+)", rust_source).group(1)
    )
    rust_offset = int(
        re.search(r"pub const KEY_REPEAT_INTERVAL: u32 = (\d+)", rust_source).group(1)
    )
    cpp_prefix = CPP_PREFIX.replace("KEY_REPEAT_DELAY=10", f"KEY_REPEAT_DELAY={delay}")
    rust = rust.replace(
        "repeat_delay_frames:10,repeat_interval_frames:2",
        f"repeat_delay_frames:{rust_delay},repeat_interval_frames:{rust_offset}",
    )
    mapping_assertions = "".join(
        f"assert_eq!(KeyCode::{key}.repeat_scan_code(),Some({code}));"
        for key, _, code in codes
    )
    rust = rust.replace("fn main() {", "fn main() {" + mapping_assertions, 1)
    data = "".join(
        f"{frame} {len(keys)} " + " ".join(f"{key} {seq}" for key, seq in keys) + "\n"
        for frame, keys in cases
    )
    with tempfile.TemporaryDirectory(prefix="generals-repeat-parity-") as tmp:
        tmp = Path(tmp)
        (tmp / "original.cpp").write_text(cpp_prefix + cpp + CPP_MAIN)
        (tmp / "port.rs").write_text(rust + to_scan + from_scan)
        run(
            [
                args.cxx,
                "-std=c++17",
                "-O0",
                str(tmp / "original.cpp"),
                "-o",
                str(tmp / "original"),
            ]
        )
        run(
            [
                args.rustc,
                "--edition=2024",
                "-Awarnings",
                str(tmp / "port.rs"),
                "-o",
                str(tmp / "port"),
            ]
        )
        cpp_output = run([str(tmp / "original")], input_text=data)
        original = cpp_output.splitlines()
        if len(original) != len(cases) * ticks:
            raise AssertionError(
                f"C++ producer returned {len(original)} frames, expected {len(cases) * ticks}"
            )
        digest = golden_record(repo, scenario_path, scenario, cpp_output, len(cases))
        if not args.update_golden:
            golden = json.loads(golden_path.read_text())
            if golden != digest:
                differing = [key for key in digest if golden.get(key) != digest[key]] + [
                    key for key in golden if key not in digest
                ]
                raise AssertionError(
                    f"C++ golden digest mismatch: {', '.join(differing)}; "
                    "review drift before --update-golden"
                )
        port = run([str(tmp / "port")], input_text=data).splitlines()
        if difference := first_difference(original, port, cases, ticks):
            print(f"FAIL {difference}")
            return 1

        # Drop the emitted repeat key at the observer to exercise the comparator.
        mutated = run([str(tmp / "port"), "drop-repeat"], input_text=data).splitlines()
        if first_difference(original, mutated, cases, ticks) is None:
            raise AssertionError("negative control failed to detect dropped repeat key")

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"PASS {len(cases)} prepared-state cases, {len(original)} repeat frames; "
        "negative control detected; OS ingestion and message delivery not verified"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
