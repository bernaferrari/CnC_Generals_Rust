#!/usr/bin/env python3
"""Compare the live tactical viewport's pixel-to-logical conversion to W3DConvert.

The pinned C++ digest covers both directions and round trips. Feed the original
or C++-projected pixel into both executables on each valid display. The current
Rust camera only exposes the pixel-to-logical direction. Check its f32 bits,
including signed zero, and independently verify rejection of empty displays.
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
RUST_SOURCE = "GeneralsRust/Code/Main/src/presentation_frame/session_view/camera/viewport.rs"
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

RUST_DRIVER = r'''
use std::io::{self, BufRead};
struct Vec2 { x: f32, y: f32 }
impl Vec2 { fn new(x: f32, y: f32) -> Self { Self { x, y } } }

__VIEWPORT__

fn main() {
    let invert = std::env::args().nth(1).as_deref() == Some("flip-y-sign");
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut words = line.split_whitespace();
        assert_eq!(words.next(), Some("p2l"));
        let sx: i32 = words.next().unwrap().parse().unwrap();
        let sy: i32 = words.next().unwrap().parse().unwrap();
        let width = words.next().unwrap().parse().unwrap();
        let height = words.next().unwrap().parse().unwrap();
        match TacticalViewport::for_display(width, height) {
            Ok(view) => {
                let point = view.ndc(sx as f32, sy as f32);
                let y = if invert { -point.y } else { point.y };
                println!("p2l 0x{:08x} 0x{:08x}\nend", point.x.to_bits(), y.to_bits());
            }
            Err(_) => println!("rejected\nend"),
        }
    }
}
'''


def viewport_source(repo: Path) -> str:
    # Compile the real viewport constructor, dimension checks and ndc method.
    # The other methods require unrelated GPU and camera types.
    source = (repo / RUST_SOURCE).read_text()
    start = source.index("pub(crate) struct TacticalViewport")
    checked = source.index("    fn check_display(", start)
    ndc = source.index("    pub(crate) fn ndc(", checked)
    return (source[start:source.index("\n    }", checked) + 6]
            + "\n" + source[ndc:source.index("\n    }", ndc) + 6] + "\n}")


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
        rust_driver = work / "driver.rs"
        rust_driver.write_text(RUST_DRIVER.replace("__VIEWPORT__", viewport_source(repo)))
        cpp_binary = work / "original"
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
                "-A",
                "dead_code",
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

        # Use the pinned C++ output as input pixels for logical-origin cases.
        # Always execute the reference conversion on the exact shared input.
        pixels = []
        invalid = []
        for (kind, line, label), output in zip(inputs, expected, strict=True):
            _, x, y, width, height = line.split()
            if kind in ("l2p", "rtl"):
                _, x, y = output[0].split()
            case = ("p2l", f"p2l {x} {y} {width} {height}\n", label)
            (pixels if int(width) > 0 and int(height) > 0 else invalid).append(case)
        pixel_input = "".join(line for _, line, _ in pixels)
        expected = records(run([str(cpp_binary)], input_text=pixel_input), pixels)
        actual = records(run([str(rust_binary)], input_text=pixel_input), pixels)
        if difference := first_difference(expected, actual, pixels):
            print(f"FAIL (viewport): {difference}")
            return 1

        mutated = records(run([str(rust_binary), "flip-y-sign"], input_text=pixel_input), pixels)
        if first_difference(expected, mutated, pixels) is None:
            raise AssertionError("negative control did not detect inverted Y")
        invalid_input = "".join(line for _, line, _ in invalid)
        rejected = records(run([str(rust_binary)], input_text=invalid_input), invalid)
        if any(case != ["rejected"] for case in rejected):
            raise AssertionError("viewport accepted a nonpositive extent")

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"Matched {len(pixels)} tactical viewport pixel-to-logical conversions bit for bit. "
        f"Rust rejected {len(invalid)} empty displays. Inverted Y was detected. "
        "Logical-to-pixel conversion is covered only by the C++ digest."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
