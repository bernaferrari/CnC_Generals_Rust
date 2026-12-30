#!/usr/bin/env python3
"""Run ThingTemplate's original SparseMatchFinder on weapon condition rows.

Input gives one catalog per line. Each row begins with the number of condition
alternatives followed by their masks. Emit one byte per query, zero for no
match or the one-based declaration index. No weapon stats are simulated here.
"""
from pathlib import Path
import subprocess
import tempfile


COMMON = Path(__file__).resolve().parents[4] / "GeneralsMD/Code/GameEngine/Include/Common"


def source():
    flags = (COMMON / "BitFlags.h").read_text(encoding="latin1")
    finder = (COMMON / "SparseMatchFinder.h").read_text(encoding="latin1")
    start = flags.index("inline Int countIntersection(")
    end = flags.index("inline Bool anyIntersectionWith(", start)
    methods = finder.index("inline static Int countConditionIntersection(")
    public = finder.index("\npublic:", methods)
    return r"""
#include <bitset>
#include <iostream>
#include <vector>
using Int = int;
struct BitFlags {
    std::bitset<17> m_bits;
""" + flags[start:end] + r"""
};
using BITSET = BitFlags;
struct MATCHABLE {
    std::vector<BITSET> alternatives;
    Int getConditionsYesCount() const { return alternatives.size(); }
    const BITSET& getNthConditionsYes(Int i) const { return alternatives.at(i); }
};
struct Finder {
""" + finder[methods:public] + r"""
};
int main() {
    unsigned count;
    while (std::cin >> count) {
        if (count > 255) return 1;
        std::vector<MATCHABLE> rows(count);
        for (auto& row : rows) {
            unsigned n, mask;
            if (!(std::cin >> n)) return 2;
            while (n--) {
                if (!(std::cin >> mask)) return 3;
                row.alternatives.push_back({mask});
            }
        }
        for (unsigned query = 0; query < (1u << 17); ++query) {
            const auto* winner = Finder{}.findBestInfoSlow(rows, BITSET{query});
            std::cout.put(winner ? 1 + (winner - rows.data()) : 0);
        }
    }
}
"""


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        cpp = Path(tmp) / "finder.cpp"
        cpp.write_text(source())
        binary = cpp.with_suffix("")
        subprocess.run(["c++", "-std=c++17", "-O2", cpp, "-o", binary], check=True)
        subprocess.run([binary], check=True)
