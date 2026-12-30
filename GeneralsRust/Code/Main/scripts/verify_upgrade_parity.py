#!/usr/bin/env python3
"""Run C++ UpgradeMux and the Sim conditions over the same mask combinations.

Exercise empty masks, overlapping triggers and conflicts, and bits on both
sides of each word boundary. The host owns the execution latch and callback
order, covered separately by object_creation_upgrade_birth_tests.
"""
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
ORIGINAL = ROOT / "GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Upgrade/UpgradeModule.cpp"
SIM = ROOT / "GeneralsRust/Code/GameEngine/Sim/src/upgrade.rs"
BITS = (0, 31, 32, 63, 64, 127)
COUNT = 1 << len(BITS)


def cpp():
    source = ORIGINAL.read_text(encoding="latin1")

    def method(name):
        start = source.index(f"Bool UpgradeMux::{name}(")
        return source[start:source.index("\n}", start) + 2]

    return r"""
#include <bitset>
#include <iostream>
using Bool = bool;
constexpr Bool TRUE = true, FALSE = false;
struct UpgradeMaskType : std::bitset<128> {
    bool testForAny(const UpgradeMaskType& mask) const { return (*this & mask).any(); }
    bool testForAll(const UpgradeMaskType& mask) const { return (*this & mask) == mask; }
};
struct UpgradeMux {
    UpgradeMaskType triggers, conflicts;
    bool all;
    bool m_upgradeExecuted = false;
    void getUpgradeActivationMasks(UpgradeMaskType& a, UpgradeMaskType& c) const {
        a = triggers;
        c = conflicts;
    }
    bool requiresAllActivationUpgrades() const { return all; }
    Bool wouldUpgrade(UpgradeMaskType) const;
    Bool testUpgradeConditions(UpgradeMaskType) const;
};
""" + method("wouldUpgrade") + "\n" + method("testUpgradeConditions") + r"""
int main() {
    unsigned bits[] = {BITS};
    UpgradeMaskType masks[COUNT];
    for (unsigned i = 0; i < COUNT; ++i)
        for (unsigned j = 0; j < sizeof(bits)/sizeof(bits[0]); ++j)
            masks[i].set(bits[j], (i >> j) & 1);
    for (auto activation : masks)
        for (auto conflicts : masks)
            for (bool all : {false, true})
                for (auto key : masks) {
                    UpgradeMux mux{activation, conflicts, all};
                    std::cout.put('0' + mux.wouldUpgrade(key) + 2 * mux.testUpgradeConditions(key));
                }
}
"""


def rust():
    return r"""
#[path = "SIM_SOURCE"]
mod upgrade;
use upgrade::UpgradeConditions;
use std::io::Write;

fn main() {
    let masks: [u128; COUNT] = std::array::from_fn(|i| {
        let mut mask = 0;
        for (j, bit) in [BITS].into_iter().enumerate() {
            if i & (1 << j) != 0 { mask |= 1u128 << bit; }
        }
        mask
    });
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for activation in masks {
        for conflicts in masks {
            for requires_all_triggers in [false, true] {
                let rules = UpgradeConditions { activation, conflicts, requires_all_triggers };
                for key in masks {
                    let flags = u8::from(rules.can_trigger(key)) + 2 * u8::from(rules.is_satisfied(key));
                    out.write_all(&[b'0' + flags]).unwrap();
                }
            }
        }
    }
}
""".replace("SIM_SOURCE", SIM.as_posix())


def main():
    with tempfile.TemporaryDirectory() as tmp:
        def run(name, source, compiler):
            path = Path(tmp) / name
            path.write_text(source.replace("BITS", ", ".join(map(str, BITS))).replace("COUNT", str(COUNT)))
            exe = path.with_suffix("")
            subprocess.run([*compiler, path, "-o", exe], check=True)
            return subprocess.check_output([exe])

        expected = run("original.cpp", cpp(), ["c++", "-std=c++17"])
        actual = run("sim.rs", rust(), ["rustc", "--edition=2024"])
    if len(expected) != 2 * COUNT ** 3 or len(actual) != len(expected):
        raise SystemExit(f"Incomplete comparison, C++ {len(expected)} rows, Rust {len(actual)}")
    for index, (left, right) in enumerate(zip(expected, actual)):
        if left != right:
            group, key = divmod(index, COUNT)
            pair, all_required = divmod(group, 2)
            triggers, conflicts = divmod(pair, COUNT)
            raise SystemExit(
                f"Mask indices for {BITS} triggers={triggers} conflicts={conflicts} "
                f"all={all_required} key={key} C++={chr(left)} Rust={chr(right)}"
            )
    print(f"UpgradeMux matched both Rust decisions for {len(actual)} mask combinations")


if __name__ == "__main__":
    main()
