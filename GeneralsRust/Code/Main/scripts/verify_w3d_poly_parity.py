#!/usr/bin/env python3
"""Compare production WWMath plane queries and mesh projector clipping with C++.

The pin covers the original W3DPoly.cpp and the original WWMath plane.h with
a small Vector3 stub. Rust compiles the real Plane and projector helpers with
the locked glam source. This tests geometry, independent of the GPU water pass.
The old ClipPolyClass destination allocation and reset are C++ only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import struct
import subprocess
import tempfile
import tomllib
from pathlib import Path


ROOT = Path(__file__).resolve().parents[4]
CPP_SOURCE = "GeneralsMD/Code/GameEngineDevice/Source/W3DDevice/GameClient/W3DPoly.cpp"
CPP_INCLUDE = "GeneralsMD/Code/GameEngineDevice/Include"
CPP_HEADER = "GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/W3DPoly.h"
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

    // Unused three-point and two-plane helpers need declarations only.
    static void Cross_Product(const Vector3 &, const Vector3 &, Vector3 *);
    void Normalize();
    void Update_Max(const Vector3 &);
    Vector3 operator-() const;
    bool operator!=(const Vector3 &) const;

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

RUST_DRIVER = r"""use glam::Vec3;
use std::io::{self, Read};
use std::str::SplitWhitespace;

#[path = r#"__VECTOR__"#]
mod vector3;
use vector3::Vector3;

mod sphere {
    pub struct Sphere {
        pub center: super::Vector3,
        pub radius: f32,
    }
}
#[path = r#"__PLANE__"#]
mod plane;
use plane::Plane;

// Types used only by unrelated mesh helpers, never the clipping code.
struct W3dVectorStruct { x: f32, y: f32, z: f32 }
struct W3dTriangleStruct { vindex: [u16; 3], normal: W3dVectorStruct }
struct Pass;
impl Pass { fn get_pass_index(&self) -> usize { unreachable!() } }
struct Renderer { material_pass: Option<Pass>, index_count: u32 }
struct MeshModelClass {
    polygon_renderer_list: Vec<Renderer>,
    material_passes: Vec<Pass>,
    index_count: u32,
    vertex_count: u32,
}
#[path = r#"__HELPERS__"#]
mod helpers;
use helpers::{ClipVertex, clip_polygon_against_plane, clip_polygon_to_projector};

fn read_vec(tokens: &mut SplitWhitespace<'_>) -> Vec3 {
    Vec3::from_array(std::array::from_fn(|_| tokens.next().unwrap().parse().unwrap()))
}

fn read_plane(tokens: &mut SplitWhitespace<'_>) -> Plane {
    match tokens.next().unwrap() {
        "default" => Plane::default(),
        "normal_distance" => Plane::new(read_vec(tokens), tokens.next().unwrap().parse().unwrap()),
        "normal_point" => Plane::from_normal_and_point(read_vec(tokens), read_vec(tokens)),
        other => panic!("unknown plane {other}"),
    }
}

fn bits(v: Vec3) -> String {
    format!("{:08x} {:08x} {:08x}", v.x.to_bits(), v.y.to_bits(), v.z.to_bits())
}

fn length(tokens: &mut SplitWhitespace<'_>) -> usize {
    tokens.next().unwrap().parse().unwrap()
}

fn main() {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut tokens = input.split_whitespace();
    for _ in 0..length(&mut tokens) {
        let name = tokens.next().unwrap();
        for _ in 0..length(&mut tokens) {
            read_vec(&mut tokens); // C++ retains a destination allocation. Rust returns a fresh Vec.
        }
        let mut vertices: Vec<_> = (0..length(&mut tokens)).map(|_| {
            let p = read_vec(&mut tokens);
            ClipVertex { world_pos: p, obj_pos: p, normal: Vec3::Z, local: p }
        }).collect();
        let planes: Vec<_> = (0..length(&mut tokens)).map(|_| read_plane(&mut tokens)).collect();
        if vertices.len() < 3 {
            // Only the projector entry point enforces the minimum polygon size.
            vertices = clip_polygon_to_projector(vertices, Vec3::ONE);
        } else {
            for plane in planes {
                // mesh.rs projects world offsets onto each local clip axis.
                // Here the origin is zero and the plane supplies that axis.
                for vertex in &mut vertices {
                    vertex.local.x = plane.normal.dot(vertex.world_pos);
                }
                vertices = clip_polygon_against_plane(&vertices, 0, plane.distance, true);
            }
        }
        println!("clip {name}");
        println!("count {}", vertices.len());
        for vertex in vertices { println!("vert {}", bits(vertex.world_pos)); }
        println!("end");
    }
    for _ in 0..length(&mut tokens) {
        let name = tokens.next().unwrap();
        let plane = read_plane(&mut tokens);
        let p0 = read_vec(&mut tokens);
        let p1 = read_vec(&mut tokens);
        let (hit, t) = plane.compute_intersection(p0, p1);
        println!("probe {name}");
        println!("plane {} {:08x}", bits(plane.normal), plane.distance.to_bits());
        println!("in_front {} {}", u8::from(plane.is_point_in_front(p0)), u8::from(plane.is_point_in_front(p1)));
        println!("intersect {} {:08x}", u8::from(hit), t.to_bits());
        println!("end");
    }
    assert!(tokens.next().is_none());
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


def build_rust_drivers(repo: Path, work: Path, rustc: str) -> tuple[Path, Path, Path]:
    # Build the locked glam source locally. No synthetic vector implementation
    # can substitute for the actual lerp rounding in the projector.
    lock = tomllib.loads((repo / "GeneralsRust/Cargo.lock").read_text())
    (version,) = [p["version"] for p in lock["package"] if p["name"] == "glam"]
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    roots = sorted((home / "registry/src").glob(f"*/glam-{version}/src/lib.rs"))
    if not roots:
        raise FileNotFoundError(f"Need the locked glam {version} source under {home}/registry/src")
    glam = work / "libglam.rlib"
    run([rustc, "--edition=2021", "--crate-name", "glam", "--crate-type=lib",
         "--cfg", 'feature="std"', str(roots[0]), "-o", str(glam)])
    ww = repo / "GeneralsRust/Code/Libraries/Source/WWVegas"
    mesh = ww / "WW3D2/crates/ww3d-renderer-3d/src/rendering/mesh_system_impl/helpers.rs"
    plane = ww / "WWMath/src/plane.rs"

    def build(name: str, plane_source: Path, mesh_source: Path) -> Path:
        driver = work / f"{name}.rs"
        driver.write_text(RUST_DRIVER
                          .replace("__VECTOR__", str(ww / "WWMath/src/vector3.rs"))
                          .replace("__PLANE__", str(plane_source))
                          .replace("__HELPERS__", str(mesh_source)))
        binary = work / name
        run([rustc, "--edition=2024", "-A", "dead_code", "--extern", f"glam={glam}",
             str(driver), "-o", str(binary)])
        return binary

    def mutate(source: Path, old: str, new: str) -> Path:
        content = source.read_text()
        if content.count(old) != 1:
            raise AssertionError(f"Expected one occurrence of {old!r} in {source}")
        target = work / source.name
        target.write_text(content.replace(old, new))
        return target

    ge = mutate(plane, "dist > self.distance", "dist >= self.distance")
    drop_wrap = mutate(mesh, "vertices.last()", "vertices.first()")
    return (
        build("ported", plane, mesh),
        build("ge_in_front", ge, mesh),
        build("drop_wrap", plane, drop_wrap),
    )


def compare_geometry(
    labels: list[str], expected: list[list[str]], actual: list[list[str]]
) -> tuple[int, float]:
    rounded = 0
    max_delta = 0.0
    for label, cpp, rust in zip(labels, expected, actual, strict=True):
        cpp = [line for line in cpp if not line.startswith("reset_kept_cap ")]
        if cpp == rust:
            continue
        if not label.startswith("clip:") or cpp[:2] != rust[:2] or len(cpp) != len(rust):
            raise AssertionError(f"{label} differs, C++ {cpp!r}, Rust {rust!r}")
        # C++ evaluates a+(b-a)*t and glam evaluates (1-t)*a+t*b. Bound the
        # difference to a few float32 rounding steps for each ordered coordinate.
        for left, right in zip(cpp[2:], rust[2:], strict=True):
            if not left.startswith("vert ") or not right.startswith("vert "):
                raise AssertionError(f"{label} invalid vertex record")
            a = struct.unpack(">fff", bytes.fromhex(left[5:]))
            b = struct.unpack(">fff", bytes.fromhex(right[5:]))
            for x, y in zip(a, b, strict=True):
                if not math.isclose(x, y, abs_tol=2**-20, rel_tol=2**-20):
                    raise AssertionError(f"{label} vertex differs, C++ {a}, Rust {b}")
                max_delta = max(max_delta, abs(x - y))
        rounded += 1
    return rounded, max_delta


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
        (work / "always.h").write_text("#pragma once\n")
        (work / "sphere.h").write_text("struct SphereClass { Vector3 Center; float Radius; };\n")
        plane = repo / "GeneralsMD/Code/Libraries/Source/WWVegas/WWMath/plane.h"
        (work / "plane.h").write_bytes(plane.read_bytes())
        (work / "simplevec.h").write_text(SIMPLEVEC_STUB)

        cpp_driver = work / "driver.cpp"
        cpp_driver.write_text(CPP_DRIVER)

        cpp_binary = work / "original"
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
        cpp_output = run([str(cpp_binary)], input_text=input_text)
        cpp_records = records(cpp_output, labels)
        binary, ge, drop_wrap = build_rust_drivers(repo, work, args.rustc)
        rust_records = records(run([str(binary)], input_text=input_text), labels)
        rounded, max_delta = compare_geometry(labels, cpp_records, rust_records)
        for control, cases in [(ge, slice(clip_count, None)), (drop_wrap, slice(clip_count))]:
            changed = records(run([str(control)], input_text=input_text), labels)
            try:
                compare_geometry(labels[cases], cpp_records[cases], changed[cases])
            except AssertionError:
                continue
            raise AssertionError(f"Negative control {control.name} did not change its observations")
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

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(
        f"Matched {probe_count} WWMath plane probes bit-for-bit and {clip_count} projector "
        f"geometry cases ({clip_count - rounded} exact, {rounded} with float rounding, "
        f"max coordinate delta {max_delta:.3g}). Detected both negative controls. "
        "Destination reset is C++ only. "
        "GPU water clipping is outside this comparison."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
