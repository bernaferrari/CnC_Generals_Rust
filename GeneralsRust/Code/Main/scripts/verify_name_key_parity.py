#!/usr/bin/env python3
"""Compile original C++ and production Rust name-key state; compare operation traces.

The C++ scaffolding supplies only engine types/allocation macros. All hash,
lookup, insertion, reset and reverse-lookup bodies come from the source files.
Rust extraction excludes only the ambient singleton API, so each trace owns its
registry. This verifies ASCII behavior, not locale or instance-ownership parity.
"""
from pathlib import Path
import argparse
import hashlib
import json
import random
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[4]
CPP_SOURCE = "GeneralsMD/Code/GameEngine/Source/Common/NameKeyGenerator.cpp"
CPP_HEADER = "GeneralsMD/Code/GameEngine/Include/Common/NameKeyGenerator.h"
RUST_SOURCE = "GeneralsRust/Code/GameEngine/Common/src/common/name_key_generator.rs"
DEFAULT_SCENARIO = "parity_scenarios/name_key_generator.v1.json"
DEFAULT_GOLDEN = "parity_golden/name_key_generator_cpp.v1.json"


def function(source: str, marker: str) -> str:
    start = source.index(marker)
    body = source.index("{", start)
    depth = 1
    end = body + 1
    while depth:
        depth += (source[end] == "{") - (source[end] == "}")
        end += 1
    return source[start:end]


def run(command, **kwargs):
    return subprocess.run(
        command, check=True, text=True, capture_output=True, timeout=60, **kwargs
    )


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def cases(scenario: dict) -> list[str]:
    if scenario.get("schema") != "generals.name_key_generator.scenario.v1":
        raise ValueError("unsupported name key generator scenario schema")
    if not isinstance(scenario.get("scenario"), str) or not scenario["scenario"]:
        raise ValueError("scenario must have a nonempty name")
    prefix_operations = scenario.get("prefix_operations")
    if not isinstance(prefix_operations, list):
        raise ValueError("prefix_operations must be an array")
    for op in prefix_operations:
        if not isinstance(op, str) or not op.isascii() or "\n" in op or "\r" in op:
            raise ValueError(f"invalid operation string: {op!r}")
        if op != "R" and not (op.startswith("E ") or op.startswith("L ")):
            raise ValueError(f"unsupported operation string: {op!r}")
    seed = scenario.get("seed")
    if type(seed) is not int:
        raise ValueError("seed must be an integer")
    base_names = scenario.get("names")
    if not isinstance(base_names, list):
        raise ValueError("names must be an array")
    for name in base_names:
        if not isinstance(name, str) or not name.isascii() or "\n" in name or "\r" in name:
            raise ValueError(f"invalid name string: {name!r}")
    indexed_prefix = scenario.get("indexed_name_prefix")
    indexed_suffix = scenario.get("indexed_name_suffix")
    for label, value in (
        ("indexed_name_prefix", indexed_prefix),
        ("indexed_name_suffix", indexed_suffix),
    ):
        if not isinstance(value, str) or not value.isascii() or "\n" in value or "\r" in value:
            raise ValueError(f"{label} must be an ASCII single-line string")
    indexed_count = scenario.get("indexed_name_count")
    random_operations = scenario.get("random_operations")
    reset_modulus = scenario.get("reset_modulus")
    for label, value in (
        ("indexed_name_count", indexed_count),
        ("random_operations", random_operations),
    ):
        if type(value) is not int or value < 0:
            raise ValueError(f"{label} must be a nonnegative integer")
    if type(reset_modulus) is not int or reset_modulus < 1:
        raise ValueError("reset_modulus must be a positive integer")

    operations = list(prefix_operations)
    rng = random.Random(seed)
    names = list(base_names) + [
        f"{indexed_prefix}{index:04d}{indexed_suffix}" for index in range(indexed_count)
    ]
    if random_operations > 0 and not names:
        raise ValueError("names pool must be nonempty when random_operations > 0")
    for _ in range(random_operations):
        if rng.randrange(reset_modulus) == 0:
            operations.append("R")
            continue
        name = rng.choice(names)
        if rng.randrange(2):
            name = "".join(ch.upper() if rng.randrange(2) else ch.lower() for ch in name)
        operations.append(rng.choice(["E ", "L "]) + name)

    if type(scenario.get("expected_cases")) is not int or scenario["expected_cases"] != len(operations):
        raise ValueError("expected_cases does not match generated operation count")
    return operations


def golden_record(
    repo: Path, scenario_path: Path, scenario: dict, output: str, count: int
) -> dict:
    return {
        "schema": "generals.name_key_generator.cpp_golden.v1",
        "scenario": scenario["scenario"],
        "scenario_sha256": sha256(scenario_path.read_bytes()),
        "cpp_source_sha256": sha256((repo / CPP_SOURCE).read_bytes()),
        "cpp_header_sha256": sha256((repo / CPP_HEADER).read_bytes()),
        "cases": count,
        "cpp_output_sha256": sha256(output.encode("utf-8")),
    }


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
    operations = cases(scenario)

    cpp_path = repo / CPP_SOURCE
    rust_path = repo / RUST_SOURCE
    cpp = cpp_path.read_text()
    rust = rust_path.read_text()
    cpp_bodies = cpp[cpp.index("NameKeyGenerator *TheNameKeyGenerator"):cpp.index("// Get a string out of the INI.")]
    rust_state = rust[rust.index("pub type NameKeyType"):rust.index("pub struct NameKeyGenerator;")]
    rust_hash = function(rust, "fn calc_hash(")
    cpp_scaffold = r'''
#include <cstdint>
#include <cctype>
#include <cstring>
#include <strings.h>
#include <string>
#include <iostream>
using UnsignedInt = uint32_t;
using NameKeyType = uint32_t;
using Int = int;
using Byte = unsigned char;
constexpr NameKeyType NAMEKEY_INVALID = 0;
struct AsciiString : std::string {
    using std::string::string;
    using std::string::operator=;
    const char* str() const { return c_str(); }
    static const AsciiString TheEmptyString;
};
const AsciiString AsciiString::TheEmptyString;
#define DEBUG_ASSERTCRASH(...) ((void)0)
#define newInstance(T) new T
#define _stricmp strcasecmp
class NameKeyGenerator {
    struct Bucket {
        NameKeyType m_key;
        AsciiString m_nameString;
        Bucket* m_nextInSocket;
        void deleteInstance() { delete this; }
    };
    static constexpr int SOCKET_COUNT = 45007;
    UnsignedInt m_nextID;
    Bucket* m_sockets[SOCKET_COUNT];
public:
    NameKeyGenerator();
    ~NameKeyGenerator();
    void init();
    void reset();
    void freeSockets();
    AsciiString keyToName(NameKeyType);
    NameKeyType nameToKey(const char*);
    NameKeyType nameToLowercaseKey(const char*);
};
'''
    cpp_main = r'''
int main() {
    NameKeyGenerator state; state.init();
    for (std::string line; std::getline(std::cin, line);) {
        if (line == "R") { state.reset(); std::cout << "reset\n"; continue; }
        const char* name = line.c_str() + 2;
        auto key = line[0] == 'E' ? state.nameToKey(name) : state.nameToLowercaseKey(name);
        std::cout << key << ':' << state.keyToName(key) << '\n';
    }
}
'''
    rust_main = r'''
fn main() {
    use std::io::{self, BufRead};
    let mut state = NameKeyNamespace::new();
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        if line == "R" { state.reset(); println!("reset"); continue; }
        let name = &line[2..];
        let key = if line.starts_with('E') { state.name_to_key(name) } else { state.name_to_lowercase_key(name) };
        println!("{}:{}", key, state.key_to_name(key).unwrap_or_default());
    }
}
'''
    trace = '\n'.join(operations) + '\n'
    with tempfile.TemporaryDirectory(prefix="generals-name-key-parity-") as directory:
        tmp = Path(directory)
        cpp_file, rust_file = tmp / "original.cpp", tmp / "production.rs"
        cpp_file.write_text(cpp_scaffold + cpp_bodies + cpp_main)
        rust_file.write_text("use std::collections::HashMap;\n" + rust_state + rust_hash + rust_main)
        run([args.cxx, "-std=c++17", "-O0", str(cpp_file), "-o", str(tmp / "cpp")])
        run([args.rustc, "--edition=2024", str(rust_file), "-o", str(tmp / "rust")])
        expected = run([str(tmp / "cpp")], input=trace).stdout
        digest = golden_record(repo, scenario_path, scenario, expected, len(operations))
        if not args.update_golden:
            golden = json.loads(golden_path.read_text())
            if golden != digest:
                differing = [
                    key
                    for key in sorted(set(digest) | set(golden))
                    if golden.get(key) != digest.get(key)
                ]
                raise AssertionError(
                    f"C++ golden digest mismatch: {', '.join(differing)}; "
                    "review drift before --update-golden"
                )
        actual = run([str(tmp / "rust")], input=trace).stdout
        if actual != expected:
            for index, (left, right) in enumerate(zip(expected.splitlines(), actual.splitlines())):
                if left != right:
                    raise AssertionError(f"operation {index} {operations[index]!r}: C++={left!r}, Rust={right!r}")
            raise AssertionError("trace output lengths differ")
        negative_state = rust_state
        for method in ("name_to_key", "name_to_lowercase_key"):
            current = function(rust_state, f"pub fn {method}(")
            previous, replacements = re.subn(r"\.iter\(\)\s*\.rev\(\)", ".iter()", current)
            assert replacements == 1, f"negative control must reverse {method}"
            negative_state = negative_state.replace(current, previous)
        rust_file.write_text("use std::collections::HashMap;\n" + negative_state + rust_hash + rust_main)
        run([args.rustc, "--edition=2024", str(rust_file), "-o", str(tmp / "old-rust")])
        negative = run([str(tmp / "old-rust")], input=trace).stdout
        assert negative != expected, "old lookup order must fail the original trace"

    if args.update_golden:
        golden_path.parent.mkdir(parents=True, exist_ok=True)
        golden_path.write_text(json.dumps(digest, indent=2) + "\n")
        print(f"Updated C++ golden digest: {golden_path}")

    print(json.dumps({"operations": len(operations), "matched": True, "old_lookup_negative_control_failed": True,
        "cpp_sha256": digest["cpp_source_sha256"],
        "rust_sha256": sha256(rust_path.read_bytes())}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
