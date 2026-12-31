#!/usr/bin/env python3
"""Compare pursuit path checks for mobile units with a known previous target.

Both fixtures use the same waiting flag for the state and pathfinder. Stop at
the point where the original would inspect the weapon before requesting a path.
"""
from itertools import product
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[4]
ENGINE = ROOT / "GeneralsMD/Code/GameEngine"
LOGIC = ROOT / "GeneralsRust/Code/Main/src/game_logic"


def extract(text, start, end="\n}"):
    first = text.index(start)
    return text[first:text.index(end, first) + (2 if end == "\n}" else 0)]


def cpp():
    states = (ENGINE / "Source/GameLogic/AI/AIStates.cpp").read_text(encoding="latin1")
    header = (ENGINE / "Include/GameLogic/AIStateMachine.h").read_text(encoding="latin1")
    pursuit = states[states.index("Bool AIAttackPursueTargetState::computePath()"):]
    return "\n".join([
        """
#include <iostream>
using Bool = bool;
using Real = float;
struct Coord3D { float x, y; };
""",
        extract(states, "static Bool isSamePosition("),
        extract(header, "enum { MIN_RECOMPUTE_TIME", ";") + ";",
        """
struct AIUpdateInterface {
    unsigned stuck, m_waitingForPath, empty, frame, m_approachTimestamp;
    Coord3D pos, m_prevVictimPos;
    AIUpdateInterface *goal;
    bool isMobile() { return true; }
    bool isBlockedAndStuck() { return stuck; }
    bool isWaitingForPath() { return m_waitingForPath; }
    void *getPath() { return empty ? nullptr : this; }
    unsigned getFrame() { return frame; }
    auto getMachineOwner() { return this; }
    auto getMachineGoalObject() { return goal; }
    auto getPosition() { return &pos; }
    auto getAI() { return this; }
    bool check() {
        using Object = AIUpdateInterface;
        auto TheGameLogic = this;
        #define DEBUG_ASSERTLOG(...)
""",
        extract(pursuit, "Bool forceRepath", "Weapon* weapon"),
        """
            repath = true;
        }
        return true;
    }
    bool repath = false;
};
int main() {
    AIUpdateInterface a{}, b{};
    a.goal = &b;
    while (std::cin >> a.stuck >> a.m_waitingForPath >> a.empty >> a.frame
           >> a.m_approachTimestamp >> a.m_prevVictimPos.x >> a.m_prevVictimPos.y
           >> b.pos.x >> b.pos.y) {
        a.repath = false;
        auto before = a.m_approachTimestamp;
        std::cout << (!a.check() ? "Exit" : a.repath ? "Repath" :
            before == a.m_approachTimestamp ? "Wait" : "Unchanged") << '\\n';
    }
}
"""])


def rust():
    obj = (LOGIC / "object/motion_helpers.rs").read_text()
    attack = (LOGIC / "world_tick/attack.rs").read_text()
    return "\n".join([
        """
use std::io::{self, BufRead};
mod glam { #[derive(Clone, Copy)] pub struct Vec3 { pub x: f32, pub z: f32 } }
mod game_logic {
    use crate::glam;
""",
        extract(obj, "pub const MIN_RECOMPUTE_TIME_RESIDUAL", ";") + ";",
        extract(obj, "pub fn is_same_position_residual("),
        """
}
struct Blocking { is_blocked_and_stuck: bool }
struct Navigation { waiting_for_path: bool }
struct Motion { blocking: Blocking, navigation: Navigation }
struct Movement { path: Vec<()> }
struct Object {
    motion: Motion,
    movement: Movement,
    stamp: u32,
    previous: glam::Vec3,
}
impl Object {
    fn approach_timestamp(&self) -> u32 { self.stamp }
    fn prev_victim_pos(&self) -> Option<glam::Vec3> { Some(self.previous) }
    fn get_position(&self) -> glam::Vec3 { glam::Vec3 { x: 0., z: 0. } }
}
#[derive(Debug)]
""",
        extract(attack, "enum PursuitPathCheck"),
        extract(attack, "fn pursuit_path_check("),
        """
fn main() {
    for line in io::stdin().lock().lines() {
        let v: Vec<u32> = line.unwrap().split_whitespace().map(|n| n.parse().unwrap()).collect();
        let pos = |i: usize| glam::Vec3 { x: v[i] as f32, z: v[i+1] as f32 };
        let unit = Object {
            motion: Motion {
                blocking: Blocking { is_blocked_and_stuck: v[0] != 0 },
                navigation: Navigation { waiting_for_path: v[1] != 0 },
            },
            movement: Movement { path: if v[2] != 0 { vec![] } else { vec![()] } },
            stamp: v[4],
            previous: pos(5),
        };
        println!("{:?}", pursuit_path_check(&unit, v[3], pos(7)));
    }
}
"""])


def main():
    cases = [
        f"{stuck} {waiting} {empty} {frame} {stamp} {x} {z} {tx} {tz}"
        for stuck, waiting, empty, (frame, stamp), (tx, tz), x, z in product(
            range(2), range(2), range(2),
            [(5, 5), (14, 5), (15, 5), (16, 5), (4, 4294967291), (5, 4294967291)],
            [(0, 0), (100, 0), (60, 80)], [0, 50, 60, 90, 91, 100, 110, 111], [0, 1, 80, 90])]
    with tempfile.TemporaryDirectory() as tmp:
        results = []
        for name, source, command in [
            ("check.cpp", cpp(), ["c++", "-std=c++17"]),
            ("check.rs", rust(), ["rustc", "--edition=2024"])]:
            path = Path(tmp) / name
            path.write_text(source)
            exe = path.with_suffix("")
            subprocess.run([*command, path, "-o", exe], check=True)
            results.append(subprocess.check_output([exe], input="\n".join(cases)+"\n", text=True).splitlines())
    for case, original, port in zip(cases, *results, strict=True):
        if original != port:
            raise SystemExit(f"{case} C++={original} Rust={port}")
    print(f"Matched {len(cases)} pursuit path decisions")


if __name__ == "__main__":
    main()
