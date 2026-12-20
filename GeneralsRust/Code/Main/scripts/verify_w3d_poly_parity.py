#!/usr/bin/env python3
"""Compare complete original C++ and production Rust W3DPoly behavior.

The C++ executable compiles W3DPoly.cpp and its original header with minimal
faithful stubs for BaseType.h, vector3.h, plane.h, and simplevec.h matching
WWMath/plane.h (N.dot(P) == D, strict '>' In_Front, den == 0.0 leaving *set_t
unwritten), WWMath/vector3.h (Dot_Product, Lerp, operator-), and
WWLib/simplevec.h (Delete_All(false) retaining capacity). The Rust executable
includes the production w3d_poly.rs module with a minimal glam::Vec3 stand-in.
For each scenario case, compare bit-exact f32 outputs, vertex winding order,
Reset capacity retention, ClipPlane constructors/in_front/compute_intersection,
and negative controls (flipping '>' to '>=' and dropping the wrap-around edge).
This is bounded host-compiler evidence, not a proof for arbitrary float inputs.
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
CPP_SOURCE = "GeneralsMD/Code/GameEngineDevice/Source/W3DDevice/GameClient/W3DPoly.cpp"
CPP_INCLUDE = "GeneralsMD/Code/GameEngineDevice/Include"
CPP_HEADER = "GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/W3DPoly.h"
RUST_SOURCE = "GeneralsRust/Code/GameEngine/GameClient/src/w3d_poly.rs"
DEFAULT_SCENARIO = "parity_scenarios/w3d_poly_grid.v1.json"
DEFAULT_GOLDEN = "parity_golden/w3d_poly_grid_cpp.v1.json"

BASE_TYPE_STUB = r"""#pragma once
using Real = float;
using Int = int;
using Bool = bool;
"""

VECTOR3_STUB = r"""#pragma once
struct Vector3 {
    float X;
    float Y;
    float Z;

    Vector3() = default;
    Vector3(float x, float y, float z) : X(x), Y(y), Z(z) {}

    static float Dot_Product(const Vector3 &a, const Vector3 &b) {
        return a.X * b.X + a.Y * b.Y + a.Z * b.Z;
    }

    static void Lerp(const Vector3 &a, const Vector3 &b, float alpha, Vector3 *set_result) {
        set_result->X = a.X + (b.X - a.X) * alpha;
        set_result->Y = a.Y + (b.Y - a.Y) * alpha;
        set_result->Z = a.Z + (b.Z - a.Z) * alpha;
    }
};

inline Vector3 operator-(const Vector3 &a, const Vector3 &b) {
    return Vector3(a.X - b.X, a.Y - b.Y, a.Z - b.Z);
}
"""

PLANE_STUB = r"""#pragma once
#include "vector3.h"

class PlaneClass {
public:
    Vector3 N;
    float D;

    PlaneClass(void) : N(0.0f, 0.0f, 1.0f), D(0.0f) {}
    PlaneClass(const Vector3 &normal, float dist) : N(normal), D(dist) {}
    PlaneClass(const Vector3 &normal, const Vector3 &point)
        : N(normal), D(Vector3::Dot_Product(normal, point)) {}

    inline bool Compute_Intersection(const Vector3 &p0, const Vector3 &p1, float *set_t) const {
        float den = Vector3::Dot_Product(N, p1 - p0);
        if (den == 0.0f) {
            return false;
        }
        float num = -(Vector3::Dot_Product(N, p0) - D);
        *set_t = num / den;
        if ((*set_t < 0.0f) || (*set_t > 1.0f)) {
            return false;
        }
        return true;
    }

    inline bool In_Front(const Vector3 &point) const {
        float dist = Vector3::Dot_Product(point, N);
        return (dist > D);
    }
};
"""

SIMPLEVEC_STUB = r"""#pragma once
#include <cstddef>
#include <vector>

template <class T>
class SimpleDynVecClass {
public:
    int Count(void) const { return static_cast<int>(items_.size()); }
    int Length(void) const { return static_cast<int>(items_.capacity()); }

    bool Add(const T &object) {
        items_.push_back(object);
        return true;
    }

    void Delete_All(bool allow_shrink = true) {
        items_.clear();
        if (allow_shrink && items_.size() < items_.capacity() / 4) {
            items_.shrink_to_fit();
        }
    }

    T &operator[](int index) { return items_[static_cast<std::size_t>(index)]; }
    const T &operator[](int index) const { return items_[static_cast<std::size_t>(index)]; }

private:
    std::vector<T> items_;
};
"""

CPP_DRIVER = r"""
#include "W3DDevice/GameClient/W3DPoly.h"
#include <cstdint>
#include <cstring>
#include <iomanip>
#include <iostream>
#include <string>
#include <utility>
#include <vector>

static void print_f32_bits(float v) {
    std::uint32_t bits = 0;
    std::memcpy(&bits, &v, sizeof(bits));
    std::cout << std::hex << std::setw(8) << std::setfill('0') << bits << std::dec;
}

static Vector3 read_vec3() {
    float x = 0.0f, y = 0.0f, z = 0.0f;
    if (!(std::cin >> x >> y >> z)) {
        std::exit(3);
    }
    return Vector3(x, y, z);
}

static PlaneClass read_plane() {
    std::string kind;
    if (!(std::cin >> kind)) {
        std::exit(3);
    }
    if (kind == "default") {
        return PlaneClass();
    }
    if (kind == "normal_distance") {
        Vector3 n = read_vec3();
        float d = 0.0f;
        if (!(std::cin >> d)) {
            std::exit(3);
        }
        return PlaneClass(n, d);
    }
    if (kind == "normal_point") {
        Vector3 n = read_vec3();
        Vector3 p = read_vec3();
        return PlaneClass(n, p);
    }
    std::cerr << "unknown plane kind: " << kind << '\n';
    std::exit(4);
}

int main() {
    int clip_count = 0;
    if (!(std::cin >> clip_count)) {
        return 3;
    }
    for (int c = 0; c < clip_count; ++c) {
        std::string name;
        int init_count = 0;
        if (!(std::cin >> name >> init_count)) {
            return 3;
        }
        std::vector<Vector3> init_dest;
        init_dest.reserve(static_cast<std::size_t>(init_count));
        for (int i = 0; i < init_count; ++i) {
            init_dest.push_back(read_vec3());
        }
        int vert_count = 0;
        if (!(std::cin >> vert_count)) {
            return 3;
        }
        std::vector<Vector3> verts;
        verts.reserve(static_cast<std::size_t>(vert_count));
        for (int i = 0; i < vert_count; ++i) {
            verts.push_back(read_vec3());
        }
        int plane_count = 0;
        if (!(std::cin >> plane_count)) {
            return 3;
        }
        std::vector<PlaneClass> planes;
        planes.reserve(static_cast<std::size_t>(plane_count));
        for (int i = 0; i < plane_count; ++i) {
            planes.push_back(read_plane());
        }

        ClipPolyClass poly0;
        ClipPolyClass poly1;
        for (const Vector3 &v : verts) {
            poly0.Add_Vertex(v);
        }
        for (const Vector3 &v : init_dest) {
            poly1.Add_Vertex(v);
        }

        std::cout << "clip " << name << '\n';
        if (!init_dest.empty()) {
            int cap_before = poly1.Verts.Length();
            poly1.Reset();
            int cap_after = poly1.Verts.Length();
            bool retained = (cap_after == cap_before) && (cap_after > 0) && (poly1.Verts.Count() == 0);
            std::cout << "reset_kept_cap " << (retained ? 1 : 0) << '\n';
            for (const Vector3 &v : init_dest) {
                poly1.Add_Vertex(v);
            }
        }

        ClipPolyClass *src = &poly0;
        ClipPolyClass *dst = &poly1;
        for (const PlaneClass &plane : planes) {
            src->Clip(plane, *dst);
            std::swap(src, dst);
        }

        std::cout << "count " << src->Verts.Count() << '\n';
        for (int i = 0; i < src->Verts.Count(); ++i) {
            const Vector3 &v = src->Verts[i];
            std::cout << "vert ";
            print_f32_bits(v.X);
            std::cout << ' ';
            print_f32_bits(v.Y);
            std::cout << ' ';
            print_f32_bits(v.Z);
            std::cout << '\n';
        }
        std::cout << "end\n";
    }

    int probe_count = 0;
    if (!(std::cin >> probe_count)) {
        return 3;
    }
    for (int p = 0; p < probe_count; ++p) {
        std::string name;
        if (!(std::cin >> name)) {
            return 3;
        }
        PlaneClass plane = read_plane();
        Vector3 p0 = read_vec3();
        Vector3 p1 = read_vec3();
        bool f0 = plane.In_Front(p0);
        bool f1 = plane.In_Front(p1);
        float t = -987654.0f;
        bool hit = plane.Compute_Intersection(p0, p1, &t);
        float den = Vector3::Dot_Product(plane.N, p1 - p0);
        if (den == 0.0f) {
            if (t != -987654.0f) {
                std::cerr << "parallel Compute_Intersection modified output parameter\n";
                return 2;
            }
            t = 0.0f;
        }

        std::cout << "probe " << name << '\n';
        std::cout << "plane ";
        print_f32_bits(plane.N.X);
        std::cout << ' ';
        print_f32_bits(plane.N.Y);
        std::cout << ' ';
        print_f32_bits(plane.N.Z);
        std::cout << ' ';
        print_f32_bits(plane.D);
        std::cout << '\n';
        std::cout << "in_front " << (f0 ? 1 : 0) << ' ' << (f1 ? 1 : 0) << '\n';
        std::cout << "intersect " << (hit ? 1 : 0) << ' ';
        print_f32_bits(t);
        std::cout << '\n';
        std::cout << "end\n";
    }
    return 0;
}
"""

GLAM_STUB = r"""
use std::ops::Sub;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const Z: Self = Self::new(0.0, 0.0, 1.0);

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn dot(self, rhs: Self) -> f32 {
        (self.x * rhs.x) + (self.y * rhs.y) + (self.z * rhs.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;

    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}
"""

RUST_DRIVER = r"""
#[path = r#"__RUST_SOURCE__"#]
mod production;
#[path = r#"__MUTATED_GE__"#]
mod mutated_ge;
#[path = r#"__MUTATED_DROP_WRAP__"#]
mod mutated_drop_wrap;

use glam::Vec3;
use std::io::{self, Read};

#[derive(Clone, Copy)]
enum PlaneSpec {
    Default,
    NormalDistance(Vec3, f32),
    NormalPoint(Vec3, Vec3),
}

struct ClipCase {
    name: String,
    init_dest: Vec<Vec3>,
    verts: Vec<Vec3>,
    planes: Vec<PlaneSpec>,
}

struct ProbeCase {
    name: String,
    plane: PlaneSpec,
    p0: Vec3,
    p1: Vec3,
}

fn read_vec3<'a>(values: &mut impl Iterator<Item = &'a str>) -> Vec3 {
    let x: f32 = values.next().unwrap().parse().unwrap();
    let y: f32 = values.next().unwrap().parse().unwrap();
    let z: f32 = values.next().unwrap().parse().unwrap();
    Vec3::new(x, y, z)
}

fn read_plane<'a>(values: &mut impl Iterator<Item = &'a str>) -> PlaneSpec {
    match values.next().unwrap() {
        "default" => PlaneSpec::Default,
        "normal_distance" => {
            let n = read_vec3(values);
            let d: f32 = values.next().unwrap().parse().unwrap();
            PlaneSpec::NormalDistance(n, d)
        }
        "normal_point" => {
            let n = read_vec3(values);
            let p = read_vec3(values);
            PlaneSpec::NormalPoint(n, p)
        }
        other => panic!("unknown plane kind: {other}"),
    }
}

fn fmt_bits(v: f32) -> String {
    format!("{:08x}", v.to_bits())
}

macro_rules! run_module {
    ($mod_name:ident, $clip_cases:expr, $probe_cases:expr) => {{
        use $mod_name::{ClipPlane, ClipPolyClass};
        let build_plane = |spec: PlaneSpec| -> ClipPlane {
            match spec {
                PlaneSpec::Default => ClipPlane::default(),
                PlaneSpec::NormalDistance(n, d) => ClipPlane::new(n, d),
                PlaneSpec::NormalPoint(n, p) => ClipPlane::from_normal_and_point(n, p),
            }
        };

        for case in $clip_cases {
            let mut poly0 = ClipPolyClass::new();
            let mut poly1 = ClipPolyClass::new();
            for &v in &case.verts {
                poly0.add_vertex(v);
            }
            for &v in &case.init_dest {
                poly1.add_vertex(v);
            }

            println!("clip {}", case.name);
            if !case.init_dest.is_empty() {
                let cap_before = poly1.verts.capacity();
                poly1.reset();
                let cap_after = poly1.verts.capacity();
                let retained = cap_after == cap_before && cap_after > 0 && poly1.verts.is_empty();
                println!("reset_kept_cap {}", if retained { 1 } else { 0 });
                for &v in &case.init_dest {
                    poly1.add_vertex(v);
                }
            }

            let mut src_is_zero = true;
            for &spec in &case.planes {
                let plane = build_plane(spec);
                if src_is_zero {
                    poly0.clip(&plane, &mut poly1);
                } else {
                    poly1.clip(&plane, &mut poly0);
                }
                src_is_zero = !src_is_zero;
            }
            let result = if src_is_zero { &poly0 } else { &poly1 };

            println!("count {}", result.verts.len());
            for v in &result.verts {
                println!("vert {} {} {}", fmt_bits(v.x), fmt_bits(v.y), fmt_bits(v.z));
            }
            println!("end");
        }

        for probe in $probe_cases {
            let plane = build_plane(probe.plane);
            let f0 = plane.in_front(probe.p0);
            let f1 = plane.in_front(probe.p1);
            let (hit, t) = plane.compute_intersection(probe.p0, probe.p1);

            println!("probe {}", probe.name);
            println!(
                "plane {} {} {} {}",
                fmt_bits(plane.normal.x),
                fmt_bits(plane.normal.y),
                fmt_bits(plane.normal.z),
                fmt_bits(plane.distance),
            );
            println!("in_front {} {}", if f0 { 1 } else { 0 }, if f1 { 1 } else { 0 });
            println!("intersect {} {}", if hit { 1 } else { 0 }, fmt_bits(t));
            println!("end");
        }
    }};
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "production".to_string());
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut values = input.split_whitespace();

    let clip_count: usize = values.next().unwrap().parse().unwrap();
    let mut clip_cases = Vec::with_capacity(clip_count);
    for _ in 0..clip_count {
        let name = values.next().unwrap().to_string();
        let init_count: usize = values.next().unwrap().parse().unwrap();
        let init_dest = (0..init_count).map(|_| read_vec3(&mut values)).collect();
        let vert_count: usize = values.next().unwrap().parse().unwrap();
        let verts = (0..vert_count).map(|_| read_vec3(&mut values)).collect();
        let plane_count: usize = values.next().unwrap().parse().unwrap();
        let planes = (0..plane_count).map(|_| read_plane(&mut values)).collect();
        clip_cases.push(ClipCase {
            name,
            init_dest,
            verts,
            planes,
        });
    }

    let probe_count: usize = values.next().unwrap().parse().unwrap();
    let mut probe_cases = Vec::with_capacity(probe_count);
    for _ in 0..probe_count {
        let name = values.next().unwrap().to_string();
        let plane = read_plane(&mut values);
        let p0 = read_vec3(&mut values);
        let p1 = read_vec3(&mut values);
        probe_cases.push(ProbeCase {
            name,
            plane,
            p0,
            p1,
        });
    }

    match mode.as_str() {
        "production" => run_module!(production, &clip_cases, &probe_cases),
        "ge-in-front" => run_module!(mutated_ge, &clip_cases, &probe_cases),
        "drop-wrap" => run_module!(mutated_drop_wrap, &clip_cases, &probe_cases),
        other => panic!("unknown mode: {other}"),
    }
}
"""


def run(command: list[str], *, input_text: str | None = None) -> str:
    return subprocess.run(
        command, input=input_text, text=True, capture_output=True, check=True, timeout=60
    ).stdout


def fmt_f32(value: object, label: str) -> str:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{label} must be a finite number")
    if not math.isfinite(value):
        raise ValueError(f"{label} must be finite")
    f32 = struct.unpack("<f", struct.pack("<f", float(value)))[0]
    if not math.isfinite(f32):
        raise ValueError(f"{label} overflowed f32")
    return f"{f32:.9g}"


def validate_name(value: object, label: str) -> str:
    if not isinstance(value, str) or not value or any(ch.isspace() for ch in value):
        raise ValueError(f"{label} must be a nonempty string without whitespace")
    return value


def validate_vec3(value: object, label: str) -> tuple[str, str, str]:
    if not isinstance(value, list) or len(value) != 3:
        raise ValueError(f"{label} must be a 3-element array")
    return (
        fmt_f32(value[0], f"{label}[0]"),
        fmt_f32(value[1], f"{label}[1]"),
        fmt_f32(value[2], f"{label}[2]"),
    )


def validate_plane(value: object, label: str) -> str:
    if not isinstance(value, dict):
        raise ValueError(f"{label} must be an object")
    kind = value.get("kind")
    if kind == "default":
        return "default"
    if kind == "normal_distance":
        nx, ny, nz = validate_vec3(value.get("normal"), f"{label}.normal")
        d = fmt_f32(value.get("distance"), f"{label}.distance")
        return f"normal_distance {nx} {ny} {nz} {d}"
    if kind == "normal_point":
        nx, ny, nz = validate_vec3(value.get("normal"), f"{label}.normal")
        px, py, pz = validate_vec3(value.get("point"), f"{label}.point")
        return f"normal_point {nx} {ny} {nz} {px} {py} {pz}"
    raise ValueError(f"{label}.kind unsupported: {kind!r}")


def load_cases(scenario: dict) -> tuple[str, list[str]]:
    if scenario.get("schema") != "generals.w3d_poly.scenario.v1":
        raise ValueError("unsupported w3d_poly scenario schema")
    if not isinstance(scenario.get("scenario"), str) or not scenario["scenario"]:
        raise ValueError("scenario must have a nonempty name")

    clip_cases = scenario.get("clip_cases")
    plane_probes = scenario.get("plane_probes")
    if not isinstance(clip_cases, list) or not clip_cases:
        raise ValueError("clip_cases must be a nonempty array")
    if not isinstance(plane_probes, list) or not plane_probes:
        raise ValueError("plane_probes must be a nonempty array")
    if (
        type(scenario.get("expected_clip_cases")) is not int
        or scenario["expected_clip_cases"] != len(clip_cases)
    ):
        raise ValueError("expected_clip_cases does not match clip_cases length")
    if (
        type(scenario.get("expected_plane_probes")) is not int
        or scenario["expected_plane_probes"] != len(plane_probes)
    ):
        raise ValueError("expected_plane_probes does not match plane_probes length")

    lines = [str(len(clip_cases))]
    labels: list[str] = []
    seen_clip: set[str] = set()
    for idx, case in enumerate(clip_cases):
        if not isinstance(case, dict):
            raise ValueError(f"clip_cases[{idx}] must be an object")
        name = validate_name(case.get("name"), f"clip_cases[{idx}].name")
        if name in seen_clip:
            raise ValueError(f"duplicate clip case name: {name}")
        seen_clip.add(name)

        init_dest = case.get("initial_dest")
        verts = case.get("verts")
        planes = case.get("planes")
        if not isinstance(init_dest, list):
            raise ValueError(f"clip_cases[{idx}].initial_dest must be an array")
        if not isinstance(verts, list):
            raise ValueError(f"clip_cases[{idx}].verts must be an array")
        if not isinstance(planes, list) or not planes:
            raise ValueError(f"clip_cases[{idx}].planes must be a nonempty array")

        lines.append(name)
        lines.append(str(len(init_dest)))
        for v_idx, v in enumerate(init_dest):
            x, y, z = validate_vec3(v, f"clip_cases[{idx}].initial_dest[{v_idx}]")
            lines.append(f"{x} {y} {z}")
        lines.append(str(len(verts)))
        for v_idx, v in enumerate(verts):
            x, y, z = validate_vec3(v, f"clip_cases[{idx}].verts[{v_idx}]")
            lines.append(f"{x} {y} {z}")
        lines.append(str(len(planes)))
        for p_idx, p in enumerate(planes):
            lines.append(validate_plane(p, f"clip_cases[{idx}].planes[{p_idx}]"))
        labels.append(f"clip:{name}")

    lines.append(str(len(plane_probes)))
    seen_probe: set[str] = set()
    for idx, probe in enumerate(plane_probes):
        if not isinstance(probe, dict):
            raise ValueError(f"plane_probes[{idx}] must be an object")
        name = validate_name(probe.get("name"), f"plane_probes[{idx}].name")
        if name in seen_probe:
            raise ValueError(f"duplicate plane probe name: {name}")
        seen_probe.add(name)

        plane_line = validate_plane(probe.get("plane"), f"plane_probes[{idx}].plane")
        p0x, p0y, p0z = validate_vec3(probe.get("p0"), f"plane_probes[{idx}].p0")
        p1x, p1y, p1z = validate_vec3(probe.get("p1"), f"plane_probes[{idx}].p1")
        lines.append(name)
        lines.append(plane_line)
        lines.append(f"{p0x} {p0y} {p0z}")
        lines.append(f"{p1x} {p1y} {p1z}")
        labels.append(f"probe:{name}")

    return "\n".join(lines) + "\n", labels


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def golden_record(
    repo: Path,
    scenario_path: Path,
    scenario: dict,
    output: str,
    clip_count: int,
    probe_count: int,
) -> dict:
    return {
        "schema": "generals.w3d_poly.cpp_golden.v1",
        "scenario": scenario["scenario"],
        "scenario_sha256": sha256(scenario_path.read_bytes()),
        "cpp_source_sha256": sha256((repo / CPP_SOURCE).read_bytes()),
        "cpp_header_sha256": sha256((repo / CPP_HEADER).read_bytes()),
        "clip_cases": clip_count,
        "plane_probes": probe_count,
        "cases": clip_count + probe_count,
        "cpp_output_sha256": sha256(output.encode("utf-8")),
    }


def records(output: str, labels: list[str]) -> list[list[str]]:
    groups: list[list[str]] = []
    current: list[str] = []
    for line in output.splitlines():
        if line == "end":
            groups.append(current)
            current = []
        else:
            current.append(line)
    if current:
        raise AssertionError("producer omitted final end marker or emitted trailing data")
    if len(groups) != len(labels):
        raise AssertionError(f"producer returned {len(groups)} cases, expected {len(labels)}")
    return groups


def first_difference(
    expected: list[list[str]], actual: list[list[str]], labels: list[str]
) -> str | None:
    for case, (left, right) in enumerate(zip(expected, actual)):
        for line in range(max(len(left), len(right))):
            cpp = left[line] if line < len(left) else "<end>"
            rust = right[line] if line < len(right) else "<end>"
            if cpp != rust:
                return (
                    f"case {case} ({labels[case]}), record {line}: "
                    f"C++={cpp!r}, Rust={rust!r}"
                )
    return None


def replace_once(source: str, old: str, new: str, label: str) -> str:
    count = source.count(old)
    if count != 1:
        raise AssertionError(f"expected exactly 1 occurrence of {label}, found {count}")
    return source.replace(old, new, 1)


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
    input_text, labels = load_cases(scenario)
    clip_count = scenario["expected_clip_cases"]
    probe_count = scenario["expected_plane_probes"]

    with tempfile.TemporaryDirectory(prefix="generals-w3d-poly-") as temp:
        work = Path(temp)
        (work / "Lib").mkdir()
        (work / "Lib" / "BaseType.h").write_text(BASE_TYPE_STUB)
        (work / "vector3.h").write_text(VECTOR3_STUB)
        (work / "plane.h").write_text(PLANE_STUB)
        (work / "simplevec.h").write_text(SIMPLEVEC_STUB)

        cpp_driver = work / "driver.cpp"
        cpp_driver.write_text(CPP_DRIVER)

        rust_source = repo / RUST_SOURCE
        rust_text = rust_source.read_text()
        mutated_ge = work / "mutated_ge.rs"
        mutated_ge.write_text(
            replace_once(
                rust_text,
                "dist > self.distance",
                "dist >= self.distance",
                "strict in_front comparison",
            )
        )
        mutated_drop_wrap = work / "mutated_drop_wrap.rs"
        mutated_drop_wrap.write_text(
            replace_once(
                rust_text,
                "        for _j in 0..vcount {\n",
                "        for _j in 0..vcount {\n"
                "            if _j == 0 {\n"
                "                prev_point_in_front = !plane.in_front(self.verts[i]);\n"
                "                iprev = i;\n"
                "                i += 1;\n"
                "                continue;\n"
                "            }\n",
                "clip edge loop",
            )
        )

        rust_driver = work / "driver.rs"
        rust_driver.write_text(
            RUST_DRIVER.replace("__RUST_SOURCE__", str(rust_source))
            .replace("__MUTATED_GE__", str(mutated_ge))
            .replace("__MUTATED_DROP_WRAP__", str(mutated_drop_wrap))
        )

        glam_stub = work / "glam.rs"
        glam_stub.write_text(GLAM_STUB)
        glam_rlib = work / "libglam.rlib"
        cpp_binary, rust_binary = work / "original", work / "ported"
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
                "--crate-type=lib",
                "--crate-name=glam",
                str(glam_stub),
                "-o",
                str(glam_rlib),
            ]
        )
        run(
            [
                args.rustc,
                "--edition=2024",
                "-A",
                "dead_code",
                "--extern",
                f"glam={glam_rlib}",
                str(rust_driver),
                "-o",
                str(rust_binary),
            ]
        )

        cpp_output = run([str(cpp_binary)], input_text=input_text)
        expected = records(cpp_output, labels)
        digest = golden_record(
            repo, scenario_path, scenario, cpp_output, clip_count, probe_count
        )
        if not args.update_golden:
            golden = json.loads(golden_path.read_text())
            if golden != digest:
                differing = [key for key in digest if golden.get(key) != digest[key]]
                raise AssertionError(
                    f"C++ golden digest mismatch: {', '.join(differing)}; "
                    "review drift before --update-golden"
                )

        actual = records(run([str(rust_binary), "production"], input_text=input_text), labels)
        if difference := first_difference(expected, actual, labels):
            print(f"FAIL (production): {difference}")
            return 1

        # Mutated copies compiled beside production exercise the exact same
        # comparator against concrete semantic regressions:
        # 1) flipping strict '>' to '>=' in ClipPlane::in_front
        # 2) dropping the wrap-around edge (vcount - 1 -> 0) in ClipPolyClass::clip
        for control_mode, reason in (
            ("ge-in-front", "'>=' instead of '>' in in_front"),
            ("drop-wrap", "dropped wrap-around edge in clip"),
        ):
            mutated = records(run([str(rust_binary), control_mode], input_text=input_text), labels)
            if first_difference(expected, mutated, labels) is None:
                raise AssertionError(f"negative control failed to detect {reason}")

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"PASS: {clip_count} clip cases + {probe_count} plane probes "
        f"({clip_count + probe_count} total) C++/Rust bit-exact match; "
        "negative controls (ge-in-front, drop-wrap) detected"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
