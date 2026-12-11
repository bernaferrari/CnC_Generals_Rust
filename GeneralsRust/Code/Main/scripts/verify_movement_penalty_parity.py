#!/usr/bin/env python3
"""Compare the original locomotor rates with Main's effective movement rates.

Compile the production methods with plain field fixtures. The C++ instance caps
are left unbounded. This checks damage-state selection and ultra-accurate turns,
not the INI parser, speed modifiers, path following or the integration step.
"""
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[4]
ENGINE = ROOT / "GeneralsMD/Code/GameEngine"
RUST = ROOT / "GeneralsRust/Code"


def between(text, start, end):
    first = text.index(start)
    return text[first:text.index(end, first)]


def cpp():
    body = (ENGINE / "Include/GameLogic/Module/BodyModule.h").read_text(encoding="latin1")
    locomotor = (ENGINE / "Source/GameLogic/Object/Locomotor.cpp").read_text(encoding="latin1")
    return "\n".join([
        "#include <cstdio>\nusing Real = float;",
        between(body, "enum BodyDamageType", "#ifdef DEFINE_BODYDAMAGETYPE_NAMES"),
        next(line for line in body.splitlines() if line.startswith("#define IS_CONDITION_BETTER")),
        """
struct Data { BodyDamageType m_movementPenaltyDamageState; } data, *TheGlobalData = &data;
struct Rates {
    Real m_maxSpeed, m_maxSpeedDamaged, m_maxTurnRate, m_maxTurnRateDamaged;
    Real m_acceleration, m_accelerationDamaged;
};
struct Locomotor {
    const Rates *m_template;
    bool accurate;
    enum { ULTRA_ACCURATE };
    bool getFlag(int) const { return accurate; }
    Real m_maxSpeed = 1000, m_maxTurnRate = 1000, m_maxAccel = 1000;
    Real getMaxSpeedForCondition(BodyDamageType) const;
    Real getMaxTurnRate(BodyDamageType) const;
    Real getMaxAcceleration(BodyDamageType) const;
};
""",
        between(locomotor, "Real Locomotor::getMaxSpeedForCondition(", "Real Locomotor::getBraking("),
        r"""
int main() {
    int condition, threshold, accurate;
    Rates r;
    while (scanf("%d%d%d%f%f%f%f%f%f", &condition, &threshold, &accurate,
                 &r.m_maxSpeed, &r.m_maxSpeedDamaged, &r.m_maxTurnRate,
                 &r.m_maxTurnRateDamaged, &r.m_acceleration, &r.m_accelerationDamaged) == 9) {
        data.m_movementPenaltyDamageState = BodyDamageType(threshold);
        Locomotor loco{&r, bool(accurate)};
        auto state = BodyDamageType(condition);
        printf("%.3f %.3f %.3f\n", loco.getMaxSpeedForCondition(state),
               loco.getMaxTurnRate(state), loco.getMaxAcceleration(state));
    }
}
""",
    ])


def rust():
    body = (RUST / "GameEngine/GameDomain/src/body.rs").read_text()
    physics = (RUST / "Main/src/game_logic/object/physics.rs").read_text()
    return "\n".join([
        "mod generals_sim { pub mod object { #[derive(Clone,Copy,Default,PartialEq,PartialOrd)]",
        between(body, "pub enum BodyDamageType", "impl BodyDamageType"),
        "}}",
        """
use generals_sim::object::BodyDamageType;
use game_logic::body_damage_rules::BodyDamagePolicy;
mod game_logic { pub mod body_damage_rules {
    use super::super::BodyDamageType;
    #[derive(Clone, Copy)]
    pub struct Rules { pub movement_penalty_damage_state: BodyDamageType }
    #[derive(Clone, Copy)]
    pub enum BodyDamagePolicy { StandaloneRetail, Receiving(Rules) }
}}
struct Movement {
    max_speed: f32, max_speed_damaged: f32, turn_rate: f32, turn_rate_damaged: f32,
    acceleration: f32, acceleration_damaged: f32,
}
struct Object {
    body_damage_state: BodyDamageType, body_damage_policy: BodyDamagePolicy,
    movement: Movement, ultra_accurate: bool,
}
impl Object {
""",
        between(physics, "    fn movement_rate(", "    pub fn set_max_shots_to_fire("),
        """
}
fn main() {
    use BodyDamageType::*;
    use game_logic::body_damage_rules::Rules;
    let states = [Pristine, Damaged, ReallyDamaged, Rubble];
    for line in std::io::stdin().lines() {
        let line = line.unwrap();
        let mut fields = line.split_whitespace();
        let mut index = || fields.next().unwrap().parse::<usize>().unwrap();
        let body_damage_state = states[index()];
        let threshold = states[index()];
        let ultra_accurate = index() == 1;
        let mut rate = || fields.next().unwrap().parse::<f32>().unwrap();
        let mut obj = Object {
            body_damage_state, ultra_accurate,
            body_damage_policy: BodyDamagePolicy::Receiving(Rules {
                movement_penalty_damage_state: threshold
            }),
            movement: Movement {
                max_speed: rate(), max_speed_damaged: rate(), turn_rate: rate(),
                turn_rate_damaged: rate(), acceleration: rate(), acceleration_damaged: rate(),
            },
        };
        let rates = |o: &Object| (o.effective_max_speed(), o.effective_turn_rate(),
                                   o.effective_acceleration());
        let (s, t, a) = rates(&obj);
        if threshold == ReallyDamaged {
            obj.body_damage_policy = BodyDamagePolicy::StandaloneRetail;
            assert_eq!(rates(&obj), (s, t, a));
        }
        println!("{s:.3} {t:.3} {a:.3}");
    }
}
""",
    ])


def main():
    cases = [
        f"{state} {threshold} {accurate} 20 {damaged} 8 {turn} 3 {accel}"
        for state in range(4) for threshold in range(4) for accurate in range(2)
        for damaged in (0, 12.5, 25) for turn in (0, 5, 9) for accel in (0, 1.25, 4)
    ]
    inputs = "\n".join(cases) + "\n"
    with tempfile.TemporaryDirectory() as tmp:
        results = []
        for ext, source, compiler in [
            ("cpp", cpp(), ["c++", "-std=c++17"]),
            ("rs", rust(), ["rustc", "--edition=2024"]),
        ]:
            path = Path(tmp) / f"movement.{ext}"
            path.write_text(source)
            binary = path.with_suffix("")
            subprocess.run([*compiler, path, "-o", binary], check=True)
            rows = subprocess.check_output([binary], input=inputs, text=True).splitlines()
            if len(rows) != len(cases):
                raise SystemExit(f"{ext} produced {len(rows)} of {len(cases)} results")
            results.append(rows)
    for case, original, port in zip(cases, *results):
        if original != port:
            raise SystemExit(f"{case}: C++ {original}, Rust {port}")
    print(f"PASS: {len(cases)} locomotor damage cases, three rates per case")


if __name__ == "__main__":
    main()
