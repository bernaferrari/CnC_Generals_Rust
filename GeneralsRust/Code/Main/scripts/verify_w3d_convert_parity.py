#!/usr/bin/env python3
"""Compare original C++ and production Rust W3DConvert coordinate conversions.

The C++ executable compiles W3DConvert.cpp and its original header with only
Lib/BaseType.h stubbed (portable Real/Int typedefs and fast_float_trunc /
REAL_TO_INT matching GeneralsMD/Code/Libraries/Include/Lib/BaseType.h). The Rust
executable includes the production w3d_convert.rs and base_type.rs modules. For
each scenario case, compare integer pixel outputs and IEEE-754 f32 bit patterns
(normalizing NaN payloads while distinguishing +0.0 and -0.0). This is bounded
host-compiler evidence, not proof for untested float/integer combinations.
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
CPP_SOURCE = "GeneralsMD/Code/GameEngineDevice/Source/W3DDevice/Common/W3DConvert.cpp"
CPP_INCLUDE = "GeneralsMD/Code/GameEngineDevice/Include"
CPP_HEADER = "GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/Common/W3DConvert.h"
RUST_SOURCE = "GeneralsRust/Code/GameEngine/GameClient/src/w3d_convert.rs"
RUST_BASE_TYPE_SOURCE = "GeneralsRust/Code/GameEngine/Common/src/base_type.rs"
DEFAULT_SCENARIO = "parity_scenarios/w3d_convert_grid.v1.json"
DEFAULT_GOLDEN = "parity_golden/w3d_convert_grid_cpp.v1.json"

BASE_TYPE_STUB = r'''#pragma once

#include <cstdint>
#include <cstring>
#include <limits>

typedef float Real;
typedef int Int;

// Portable mirror of GeneralsMD/Code/Libraries/Include/Lib/BaseType.h:164-213.
// Keeps original mantissa-masking truncation and x87 FISTP integer-indefinite
// result (INT32_MIN) for NaN and out-of-range values.
static inline float fast_float_trunc(float f) {
    std::uint32_t bits = 0;
    std::memcpy(&bits, &f, sizeof(bits));
    std::uint8_t exponent = static_cast<std::uint8_t>(bits >> 23);
    std::uint32_t mask = 0;
    if (exponent >= 127) {
        std::uint32_t shift =
            static_cast<std::uint32_t>(static_cast<std::uint8_t>(exponent - 127)) & 31u;
        mask = shift == 0u ? 0xff800000u : ((0xff800000u >> shift) | (~0u << (32u - shift)));
    }
    bits &= mask;
    std::memcpy(&f, &bits, sizeof(f));
    return f;
}

static inline long fast_float2long_round(float f) {
    if (f >= -2147483648.0f && f < 2147483648.0f) {
        return static_cast<long>(static_cast<std::int32_t>(f));
    }
    return static_cast<long>(std::numeric_limits<std::int32_t>::min());
}

#define REAL_TO_INT(x) (static_cast<Int>(fast_float2long_round(fast_float_trunc(x))))
'''

CPP_DRIVER = r'''
#include "W3DDevice/Common/W3DConvert.h"
#include <cmath>
#include <cstdint>
#include <cstring>
#include <iomanip>
#include <iostream>
#include <sstream>
#include <string>

static float f32_from_bits(std::uint32_t bits) {
    float value = 0.0f;
    std::memcpy(&value, &bits, sizeof(value));
    return value;
}

static std::string f32_tag(float value) {
    if (std::isnan(value)) {
        return "nan";
    }
    std::uint32_t bits = 0;
    std::memcpy(&bits, &value, sizeof(bits));
    std::ostringstream out;
    out << "0x" << std::hex << std::setfill('0') << std::setw(8) << bits;
    return out.str();
}

int main() {
    std::string kind;
    while (std::cin >> kind) {
        if (kind == "l2p") {
            std::uint32_t x_bits, y_bits;
            Int width, height;
            std::cin >> std::hex >> x_bits >> y_bits >> std::dec >> width >> height;
            Int screen_x = 0, screen_y = 0;
            W3DLogicalScreenToPixelScreen(
                f32_from_bits(x_bits), f32_from_bits(y_bits),
                &screen_x, &screen_y, width, height);
            std::cout << "l2p " << screen_x << ' ' << screen_y << "\nend\n";
        } else if (kind == "p2l") {
            Int screen_x, screen_y, width, height;
            std::cin >> screen_x >> screen_y >> width >> height;
            Real log_x = 0.0f, log_y = 0.0f;
            PixelScreenToW3DLogicalScreen(screen_x, screen_y, &log_x, &log_y, width, height);
            std::cout << "p2l " << f32_tag(log_x) << ' ' << f32_tag(log_y) << "\nend\n";
        } else if (kind == "rtp") {
            Int screen_x, screen_y, width, height;
            std::cin >> screen_x >> screen_y >> width >> height;
            Real log_x = 0.0f, log_y = 0.0f;
            PixelScreenToW3DLogicalScreen(screen_x, screen_y, &log_x, &log_y, width, height);
            Int rt_x = 0, rt_y = 0;
            W3DLogicalScreenToPixelScreen(log_x, log_y, &rt_x, &rt_y, width, height);
            std::cout << "p2l " << f32_tag(log_x) << ' ' << f32_tag(log_y) << '\n'
                      << "l2p " << rt_x << ' ' << rt_y << "\nend\n";
        } else if (kind == "rtl") {
            std::uint32_t x_bits, y_bits;
            Int width, height;
            std::cin >> std::hex >> x_bits >> y_bits >> std::dec >> width >> height;
            Int screen_x = 0, screen_y = 0;
            W3DLogicalScreenToPixelScreen(
                f32_from_bits(x_bits), f32_from_bits(y_bits),
                &screen_x, &screen_y, width, height);
            Real rt_x = 0.0f, rt_y = 0.0f;
            PixelScreenToW3DLogicalScreen(screen_x, screen_y, &rt_x, &rt_y, width, height);
            std::cout << "l2p " << screen_x << ' ' << screen_y << '\n'
                      << "p2l " << f32_tag(rt_x) << ' ' << f32_tag(rt_y) << "\nend\n";
        } else {
            return 2;
        }
    }
    return 0;
}
'''

GAME_ENGINE_LIB = r'''
#[path = r#"__BASE_TYPE_SOURCE__"#]
pub mod base_type;
'''

RUST_DRIVER = r'''
#[path = r#"__RUST_SOURCE__"#]
mod production;
use production::{pixel_screen_to_w3d_logical_screen, w3d_logical_screen_to_pixel_screen};
use std::io::{self, Read};

fn f32_tag(value: f32) -> String {
    if value.is_nan() {
        "nan".to_owned()
    } else {
        format!("0x{:08x}", value.to_bits())
    }
}

fn eval_l2p(log_x: f32, log_y: f32, width: i32, height: i32, mode: Option<&str>) -> (i32, i32) {
    match mode {
        Some("flip-y-sign") => w3d_logical_screen_to_pixel_screen(log_x, -log_y, width, height),
        Some("round-instead-of-trunc") => {
            let x = (((width as f32) * (log_x + 1.0)) / 2.0).round() as i32;
            let y = (((height as f32) * (-log_y + 1.0)) / 2.0).round() as i32;
            (x, y)
        }
        _ => w3d_logical_screen_to_pixel_screen(log_x, log_y, width, height),
    }
}

fn eval_p2l(screen_x: i32, screen_y: i32, width: i32, height: i32, mode: Option<&str>) -> (f32, f32) {
    let (log_x, log_y) = pixel_screen_to_w3d_logical_screen(screen_x, screen_y, width, height);
    if mode == Some("flip-y-sign") {
        (log_x, -log_y)
    } else {
        (log_x, log_y)
    }
}

fn main() {
    let mode = std::env::args().nth(1);
    let mode = mode.as_deref();
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut values = input.split_whitespace();
    while let Some(kind) = values.next() {
        match kind {
            "l2p" => {
                let x_bits = u32::from_str_radix(values.next().unwrap(), 16).unwrap();
                let y_bits = u32::from_str_radix(values.next().unwrap(), 16).unwrap();
                let width: i32 = values.next().unwrap().parse().unwrap();
                let height: i32 = values.next().unwrap().parse().unwrap();
                let (sx, sy) = eval_l2p(
                    f32::from_bits(x_bits), f32::from_bits(y_bits), width, height, mode);
                println!("l2p {sx} {sy}\nend");
            }
            "p2l" => {
                let sx: i32 = values.next().unwrap().parse().unwrap();
                let sy: i32 = values.next().unwrap().parse().unwrap();
                let width: i32 = values.next().unwrap().parse().unwrap();
                let height: i32 = values.next().unwrap().parse().unwrap();
                let (lx, ly) = eval_p2l(sx, sy, width, height, mode);
                println!("p2l {} {}\nend", f32_tag(lx), f32_tag(ly));
            }
            "rtp" => {
                let sx: i32 = values.next().unwrap().parse().unwrap();
                let sy: i32 = values.next().unwrap().parse().unwrap();
                let width: i32 = values.next().unwrap().parse().unwrap();
                let height: i32 = values.next().unwrap().parse().unwrap();
                let (lx, ly) = eval_p2l(sx, sy, width, height, mode);
                let (rx, ry) = eval_l2p(lx, ly, width, height, mode);
                println!("p2l {} {}\nl2p {rx} {ry}\nend", f32_tag(lx), f32_tag(ly));
            }
            "rtl" => {
                let x_bits = u32::from_str_radix(values.next().unwrap(), 16).unwrap();
                let y_bits = u32::from_str_radix(values.next().unwrap(), 16).unwrap();
                let width: i32 = values.next().unwrap().parse().unwrap();
                let height: i32 = values.next().unwrap().parse().unwrap();
                let (sx, sy) = eval_l2p(
                    f32::from_bits(x_bits), f32::from_bits(y_bits), width, height, mode);
                let (rx, ry) = eval_p2l(sx, sy, width, height, mode);
                println!("l2p {sx} {sy}\np2l {} {}\nend", f32_tag(rx), f32_tag(ry));
            }
            other => panic!("unknown case kind: {other}"),
        }
    }
}
'''


def run(command: list[str], *, input_text: str | None = None) -> str:
    return subprocess.run(
        command, input=input_text, text=True, capture_output=True, check=True, timeout=60
    ).stdout


def parse_f32(value: object, context: str) -> float:
    if isinstance(value, bool):
        raise ValueError(f"{context} must be a float or special float string, got bool")
    if isinstance(value, (int, float)):
        return struct.unpack("<f", struct.pack("<f", float(value)))[0]
    if value == "nan":
        return float("nan")
    if value == "inf":
        return float("inf")
    if value == "-inf":
        return float("-inf")
    if value == "-0.0":
        return -0.0
    raise ValueError(f"{context} has unsupported float literal: {value!r}")


def f32_bits_hex(value: float) -> str:
    bits = struct.unpack("<I", struct.pack("<f", value))[0]
    return f"{bits:08x}"


def require_int(value: object, context: str) -> int:
    if type(value) is not int:
        raise ValueError(f"{context} must be an integer, got {value!r}")
    return value


def cases(scenario: dict) -> list[tuple[str, str, str]]:
    if scenario.get("schema") != "generals.w3d_convert.scenario.v1":
        raise ValueError("unsupported w3d_convert scenario schema")
    if not isinstance(scenario.get("scenario"), str) or not scenario["scenario"]:
        raise ValueError("scenario must have a nonempty name")

    resolutions = scenario.get("resolutions")
    if not isinstance(resolutions, list) or not resolutions:
        raise ValueError("resolutions must be a nonempty array of [width, height] pairs")
    parsed_resolutions: list[tuple[int, int]] = []
    for index, pair in enumerate(resolutions):
        if not isinstance(pair, list) or len(pair) != 2:
            raise ValueError(f"resolutions[{index}] must be a [width, height] pair")
        w = require_int(pair[0], f"resolutions[{index}][0]")
        h = require_int(pair[1], f"resolutions[{index}][1]")
        if not (0 < w <= 16_384 and 0 < h <= 16_384):
            raise ValueError(f"resolutions[{index}] out of positive safe bounds: {(w, h)}")
        parsed_resolutions.append((w, h))
    if len(parsed_resolutions) != len(set(parsed_resolutions)):
        raise ValueError("resolutions contains duplicates")

    logical_points = scenario.get("logical_points")
    if not isinstance(logical_points, list) or not logical_points:
        raise ValueError("logical_points must be a nonempty array of [log_x, log_y] pairs")
    parsed_logical: list[tuple[float, float]] = []
    for index, pair in enumerate(logical_points):
        if not isinstance(pair, list) or len(pair) != 2:
            raise ValueError(f"logical_points[{index}] must be a [log_x, log_y] pair")
        lx = parse_f32(pair[0], f"logical_points[{index}][0]")
        ly = parse_f32(pair[1], f"logical_points[{index}][1]")
        parsed_logical.append((lx, ly))

    inputs: list[tuple[str, str, str]] = []
    for width, height in parsed_resolutions:
        for lx, ly in parsed_logical:
            label = f"l2p grid ({lx!r}, {ly!r}) @ {width}x{height}"
            inputs.append(("l2p", f"l2p {f32_bits_hex(lx)} {f32_bits_hex(ly)} {width} {height}\n", label))

    for index, entry in enumerate(scenario.get("logical_to_pixel_cases", [])):
        if not isinstance(entry, list) or len(entry) != 4:
            raise ValueError(f"logical_to_pixel_cases[{index}] must be [log_x, log_y, width, height]")
        lx = parse_f32(entry[0], f"logical_to_pixel_cases[{index}][0]")
        ly = parse_f32(entry[1], f"logical_to_pixel_cases[{index}][1]")
        w = require_int(entry[2], f"logical_to_pixel_cases[{index}][2]")
        h = require_int(entry[3], f"logical_to_pixel_cases[{index}][3]")
        label = f"l2p explicit ({entry[0]!r}, {entry[1]!r}) @ {w}x{h}"
        inputs.append(("l2p", f"l2p {f32_bits_hex(lx)} {f32_bits_hex(ly)} {w} {h}\n", label))

    for index, entry in enumerate(scenario.get("pixel_to_logical_cases", [])):
        if not isinstance(entry, list) or len(entry) != 4:
            raise ValueError(f"pixel_to_logical_cases[{index}] must be [screen_x, screen_y, width, height]")
        sx = require_int(entry[0], f"pixel_to_logical_cases[{index}][0]")
        sy = require_int(entry[1], f"pixel_to_logical_cases[{index}][1]")
        w = require_int(entry[2], f"pixel_to_logical_cases[{index}][2]")
        h = require_int(entry[3], f"pixel_to_logical_cases[{index}][3]")
        label = f"p2l ({sx}, {sy}) @ {w}x{h}"
        inputs.append(("p2l", f"p2l {sx} {sy} {w} {h}\n", label))

    for index, entry in enumerate(scenario.get("round_trip_pixel_cases", [])):
        if not isinstance(entry, list) or len(entry) != 4:
            raise ValueError(f"round_trip_pixel_cases[{index}] must be [screen_x, screen_y, width, height]")
        sx = require_int(entry[0], f"round_trip_pixel_cases[{index}][0]")
        sy = require_int(entry[1], f"round_trip_pixel_cases[{index}][1]")
        w = require_int(entry[2], f"round_trip_pixel_cases[{index}][2]")
        h = require_int(entry[3], f"round_trip_pixel_cases[{index}][3]")
        label = f"rtp ({sx}, {sy}) @ {w}x{h}"
        inputs.append(("rtp", f"rtp {sx} {sy} {w} {h}\n", label))

    for index, entry in enumerate(scenario.get("round_trip_logical_cases", [])):
        if not isinstance(entry, list) or len(entry) != 4:
            raise ValueError(f"round_trip_logical_cases[{index}] must be [log_x, log_y, width, height]")
        lx = parse_f32(entry[0], f"round_trip_logical_cases[{index}][0]")
        ly = parse_f32(entry[1], f"round_trip_logical_cases[{index}][1]")
        w = require_int(entry[2], f"round_trip_logical_cases[{index}][2]")
        h = require_int(entry[3], f"round_trip_logical_cases[{index}][3]")
        label = f"rtl ({entry[0]!r}, {entry[1]!r}) @ {w}x{h}"
        inputs.append(("rtl", f"rtl {f32_bits_hex(lx)} {f32_bits_hex(ly)} {w} {h}\n", label))

    if type(scenario.get("expected_cases")) is not int or scenario["expected_cases"] != len(inputs):
        raise ValueError(
            f"expected_cases ({scenario.get('expected_cases')}) does not match generated count ({len(inputs)})"
        )
    return inputs


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def golden_record(
    repo: Path, scenario_path: Path, scenario: dict, output: str, count: int
) -> dict:
    return {
        "schema": "generals.w3d_convert.cpp_golden.v1",
        "scenario": scenario["scenario"],
        "scenario_sha256": sha256(scenario_path.read_bytes()),
        "cpp_source_sha256": sha256((repo / CPP_SOURCE).read_bytes()),
        "cpp_header_sha256": sha256((repo / CPP_HEADER).read_bytes()),
        "cases": count,
        "cpp_output_sha256": sha256(output.encode("utf-8")),
    }


def records(output: str, inputs: list[tuple[str, str, str]]) -> list[list[str]]:
    groups = [group.splitlines() for group in output.split("end\n")]
    if groups[-1] != []:
        raise AssertionError("producer omitted final end marker or emitted trailing data")
    groups.pop()
    if len(groups) != len(inputs):
        raise AssertionError(f"producer returned {len(groups)} cases, expected {len(inputs)}")
    return groups


def first_difference(
    expected: list[list[str]], actual: list[list[str]], inputs: list[tuple[str, str, str]]
) -> str | None:
    for case, (left, right) in enumerate(zip(expected, actual)):
        for line in range(max(len(left), len(right))):
            cpp = left[line] if line < len(left) else "<end>"
            rust = right[line] if line < len(right) else "<end>"
            if cpp != rust:
                _, _, label = inputs[case]
                return f"case {case} ({label}), record {line}: C++={cpp!r}, Rust={rust!r}"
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
    inputs = cases(scenario)
    input_text = "".join(line for _, line, _ in inputs)

    with tempfile.TemporaryDirectory(prefix="generals-w3d-convert-") as temp:
        work = Path(temp)
        lib_dir = work / "Lib"
        lib_dir.mkdir()
        (lib_dir / "BaseType.h").write_text(BASE_TYPE_STUB)
        cpp_driver = work / "driver.cpp"
        cpp_driver.write_text(CPP_DRIVER)
        rust_source = repo / RUST_SOURCE
        base_type_source = repo / RUST_BASE_TYPE_SOURCE
        game_engine_src = work / "game_engine.rs"
        game_engine_src.write_text(
            GAME_ENGINE_LIB.replace("__BASE_TYPE_SOURCE__", str(base_type_source))
        )
        rust_driver = work / "driver.rs"
        rust_driver.write_text(RUST_DRIVER.replace("__RUST_SOURCE__", str(rust_source)))
        cpp_binary = work / "original"
        game_engine_rlib = work / "libgame_engine.rlib"
        rust_binary = work / "ported"
        run(
            [
                args.cxx,
                "-std=c++17",
                "-O0",
                "-ffp-contract=off",
                "-I",
                str(work),
                "-I",
                str(repo / CPP_INCLUDE),
                str(repo / CPP_SOURCE),
                str(cpp_driver),
                "-o",
                str(cpp_binary),
            ]
        )
        run(
            [
                args.rustc,
                "--edition=2024",
                "--crate-name",
                "game_engine",
                "--crate-type",
                "rlib",
                "-A",
                "dead_code",
                str(game_engine_src),
                "-o",
                str(game_engine_rlib),
            ]
        )
        run(
            [
                args.rustc,
                "--edition=2024",
                "-A",
                "dead_code",
                "--extern",
                f"game_engine={game_engine_rlib}",
                str(rust_driver),
                "-o",
                str(rust_binary),
            ]
        )

        cpp_output = run([str(cpp_binary)], input_text=input_text)
        expected = records(cpp_output, inputs)
        digest = golden_record(repo, scenario_path, scenario, cpp_output, len(inputs))
        if not args.update_golden:
            golden = json.loads(golden_path.read_text())
            if golden != digest:
                differing = [key for key in digest if golden.get(key) != digest[key]]
                raise AssertionError(
                    f"C++ golden digest mismatch: {', '.join(differing)}; "
                    "review drift before --update-golden"
                )

        actual = records(run([str(rust_binary), "normal"], input_text=input_text), inputs)
        if difference := first_difference(expected, actual, inputs):
            print(f"FAIL (normal): {difference}")
            return 1

        # Mutate Y sign and rounding mode at the observer so the comparator is
        # exercised independently of the production module's implementation.
        for control in ("flip-y-sign", "round-instead-of-trunc"):
            mutated = records(run([str(rust_binary), control], input_text=input_text), inputs)
            if first_difference(expected, mutated, inputs) is None:
                raise AssertionError(f"negative control {control!r} failed to detect mismatch")

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"PASS: {len(inputs)} C++/Rust cases; l2p/p2l/round-trips match bit-for-bit; "
        "negative controls detected (flip-y-sign, round-instead-of-trunc)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
