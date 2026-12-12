#!/usr/bin/env python3
"""Compare moving ground goal restoration on a zero-origin retail grid.

Compile the coordinate math from both trees with standard floor on both sides.
This covers valid saved cells, including the second rounding for even footprints.
It does not compare occupancy conflicts or subsequent simulation trajectories.
"""
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[4]
ENGINE = ROOT / "GeneralsMD/Code/GameEngine"
GRID = ROOT / "GeneralsRust/Code/Main/src/game_logic/pathfinding"


def between(text, start, end):
    i = text.index(start)
    return text[i:text.index(end, i)]


def cpp():
    ai = ENGINE / "Source/GameLogic"
    update = (ai / "Object/Update/AIUpdate.cpp").read_text(encoding="latin1")
    grid = (ai / "AI/AIPathfind.cpp").read_text(encoding="latin1")
    header = (ENGINE / "Include/GameLogic/AIPathfind.h").read_text(encoding="latin1")
    return "\n".join([
        """
#include <cmath>
#include <iostream>
using Int = int;
using Bool = bool;
using Real = float;
#define REAL_TO_INT_FLOOR(x) int(std::floor(x))
struct Coord3D { float x, y; };
struct ICoord2D { int x, y; };
struct Object {
    float r;
    const Object& getGeometryInfo() const { return *this; }
    float getBoundingCircleRadius() const { return r; }
};
struct Pathfinder { static void getRadiusAndCenter(const Object*, Int&, Bool&); };
""",
        between(header, "#define PATHFIND_CELL_SIZE_F", "\n"),
        between(grid, "void Pathfinder::getRadiusAndCenter(", "\n}") + "\n}",
        """
int main() {
    ICoord2D m_pathfindGoalCell;
    Object mover, *obj = &mover;
    while (std::cin >> mover.r >> m_pathfindGoalCell.x >> m_pathfindGoalCell.y) {
""",
        between(update[update.index("void AIUpdateInterface::loadPostProcess"):],
                "Coord3D goalPos;", "m_pathfindGoalCell.x = -1;"),
        "const Coord3D* newGoalPos = &goalPos; auto getRadiusAndCenter = Pathfinder::getRadiusAndCenter;",
        between(grid[grid.index("void Pathfinder::updateGoal("):],
                "Bool centerInCell;", "if (!layerChanged"),
        """
        std::cout << radius << " " << centerInCell << " " << newCell.x << " " << newCell.y << '\\n';
    }
}
"""])


def rust():
    route = (GRID / "grid_routing.rs").read_text()
    core = (GRID / "grid_core.rs").read_text()
    return "\n".join([
        """
use std::io::{self, BufRead};
struct GridPos { x: i32, y: i32 }
impl GridPos { fn new(x:i32,y:i32)->Self { Self{x,y} } }
mod glam {
    pub struct Vec2 { pub x:f32, pub y:f32 }
    impl Vec2 { pub fn new(x:f32,y:f32)->Self { Self{x,y} } }
}
struct Vec3 { x:f32, z:f32 }
impl Vec3 { fn new(x:f32,_y:f32,z:f32)->Self { Self{x,z} } }
fn real_to_int_floor(x:f32)->i32 { x.floor() as i32 }
struct Grid { grid_size:f32, origin:Vec3 }
""",
        between((GRID / "mod.rs").read_text(), "const MAX_PATHFIND_RADIUS:", "\n"),
        "impl Grid {",
        between(core, "fn cell_corner_xz(", "\n    }") + "\n}",
        between(route, "pub fn radius_and_center(", "\n    }") + "\n}",
        between(route, "pub fn cell_for_unit_position(", "\n    }") + "\n}",
        "fn restore(&self, x:i32, y:i32) -> Vec3 {",
        between(route[route.index("pub(crate) fn restore_path_goals("):],
                "let corner = self.cell_corner_xz(", "\n            } else"),
        """
    }
}
fn main() {
    let grid = Grid { grid_size:10., origin:Vec3::new(0.,0.,0.) };
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut v = line.split_whitespace();
        let r = v.next().unwrap().parse().unwrap();
        let x = v.next().unwrap().parse().unwrap();
        let y = v.next().unwrap().parse().unwrap();
        let (radius, center) = Grid::radius_and_center(r, grid.grid_size);
        let cell = grid.cell_for_unit_position(grid.restore(x,y), center);
        println!("{} {} {} {}", radius, u8::from(center), cell.x, cell.y);
    }
}
"""])


def main():
    cases = [f"{r / 16} {x} {y}" for r in range(641)
             for x, y in [(0, 0), (1, 2), (12, 101), (88, 87), (255, 511), (1023, 16)]]
    results = []
    with tempfile.TemporaryDirectory() as tmp:
        for name, source, command in [
            ("goal.cpp", cpp(), ["c++", "-std=c++17"]),
            ("goal.rs", rust(), ["rustc", "--edition=2024"])]:
            path = Path(tmp) / name
            path.write_text(source)
            exe = path.with_suffix("")
            subprocess.run([*command, path, "-o", exe], check=True)
            results.append(subprocess.check_output(
                [exe], input="\n".join(cases) + "\n", text=True).splitlines())
    shifts = 0
    for case, original, port in zip(cases, *results, strict=True):
        if original != port:
            raise SystemExit(f"{case} C++={original} Rust={port}")
        shifts += case.split()[1:] != original.split()[2:]
    if not 0 < shifts < len(cases):
        raise SystemExit("expected both shifted and unchanged saved goals")
    print(f"Matched {len(cases)} saved goals including {shifts} shifted cells")


if __name__ == "__main__":
    main()
