//! Fixed retail scenarios. Keep squad and order indices stable for comparisons.
use super::*;

const WEST: Squad = Squad(TANK, 210, [900., 900.]);
const EAST: Squad = Squad(TANK, 125, [1500., 1300.]);
const CARS: Squad = Squad(CAR, 250, [900., 1400.]);
const INFANTRY: Squad = Squad(MAN, 415, [1300., 800.]);
const OUTBOUND: [f32; 2] = [1450., 1250.];
const RETURN: [f32; 2] = [950., 950.];
const MIXED: &[Squad] = &[WEST, EAST, CARS, INFANTRY];

// The same units, destinations, terrain and 900 ticks as the full crossing.
// Keep these diagnostic controls out of --budget, --stress and --check.
const CONTROLS: &[Scene] = &[
    Scene {
        name: "thousand-outbound",
        squads: &[WEST, CARS, INFANTRY],
        orders: &[Order(30, &[0, 1, 2], OUTBOUND)],
        ticks: 900,
        gate: None,
    },
    Scene {
        name: "thousand-return",
        squads: &[EAST],
        orders: &[Order(30, &[0], RETURN)],
        ticks: 900,
        gate: None,
    },
    // Translate the return column and its command together. The original
    // spiral straddles a cliff. This control starts on open ground.
    Scene {
        name: "thousand-return-clear",
        squads: &[Squad(EAST.0, EAST.1, [3320., 1070.])],
        orders: &[Order(30, &[0], [2770., 720.])],
        ticks: 900,
        gate: None,
    },
    Scene {
        name: "thousand-staggered",
        squads: MIXED,
        orders: &[Order(30, &[0, 2, 3], OUTBOUND), Order(30 + 3 * HZ as u32, &[1], RETURN)],
        ticks: 900,
        gate: None,
    },
];

pub(super) fn all() -> impl Iterator<Item = &'static Scene> {
    SCENES.iter().chain(CROSSINGS).chain(CONTROLS)
}

// Same map, simultaneous opposing orders and mix at three scales.
pub(super) const CROSSINGS: &[Scene] = &[
    Scene {
        name: "thousand",
        squads: MIXED,
        orders: &[Order(30, &[0, 2, 3], OUTBOUND), Order(30, &[1], RETURN)],
        ticks: 900,
        gate: None,
    },
    Scene {
        name: "horde",
        squads: &[
            Squad(TANK, 250, [900., 900.]),
            Squad(TANK, 150, [1500., 1300.]),
            Squad(CAR, 300, [900., 1400.]),
            Squad(MAN, 500, [1300., 800.]),
        ],
        orders: &[
            Order(30, &[0, 2, 3], [1450., 1250.]),
            Order(30, &[1], [950., 950.]),
        ],
        ticks: 900,
        gate: None,
    },
    Scene {
        name: "legion",
        squads: &[
            Squad(TANK, 420, [900., 900.]),
            Squad(TANK, 250, [1500., 1300.]),
            Squad(CAR, 500, [900., 1400.]),
            Squad(MAN, 830, [1300., 800.]),
        ],
        orders: &[
            Order(30, &[0, 2, 3], [1450., 1250.]),
            Order(30, &[1], [950., 950.]),
        ],
        ticks: 900,
        gate: None,
    },
];

pub(super) const SCENES: &[Scene] = &[
    Scene {
        name: "one",
        squads: &[Squad(TANK, 1, [1000., 1000.])],
        orders: &[Order(30, &[0], [1300., 1140.])],
        ticks: 700,
        gate: None,
    },
    Scene {
        name: "tanks",
        squads: &[Squad(TANK, 20, [1000., 1000.])],
        orders: &[Order(30, &[0], [1300., 1140.])],
        ticks: 1100,
        gate: None,
    },
    Scene {
        name: "men",
        squads: &[Squad(MAN, 60, [1000., 1000.])],
        orders: &[Order(30, &[0], [1300., 1140.])],
        ticks: 1300,
        gate: None,
    },
    Scene {
        name: "army",
        squads: &[
            Squad(TANK, 50, [1000., 1000.]),
            Squad(CAR, 30, [900., 1250.]),
            Squad(MAN, 60, [1150., 850.]),
        ],
        orders: &[Order(30, &[0, 1, 2], [1400., 1200.])],
        ticks: 1700,
        gate: None,
    },
    // A tank joins soldiers who already stand there, then five more do.
    Scene {
        name: "join",
        squads: &[
            Squad(MAN, 40, [1300., 1140.]),
            Squad(TANK, 1, [1100., 1000.]),
            Squad(TANK, 5, [1000., 1150.]),
        ],
        orders: &[
            Order(30, &[1], [1300., 1140.]),
            Order(330, &[2], [1300., 1140.]),
        ],
        ticks: 1300,
        gate: None,
    },
    Scene {
        name: "swap",
        squads: &[
            Squad(TANK, 12, [1000., 1040.]),
            Squad(TANK, 12, [1300., 1140.]),
        ],
        orders: &[
            Order(30, &[0], [1300., 1140.]),
            Order(30, &[1], [1000., 1040.]),
        ],
        ticks: 1200,
        gate: None,
    },
    // Through a parked group to the other side.
    Scene {
        name: "through",
        squads: &[
            Squad(TANK, 25, [1180., 1100.]),
            Squad(TANK, 8, [980., 1020.]),
            Squad(MAN, 24, [940., 1080.]),
        ],
        orders: &[Order(30, &[1, 2], [1420., 1200.])],
        ticks: 1500,
        gate: None,
    },
    // A short step with a mixed crowd, and a change of mind halfway.
    Scene {
        name: "nudge",
        squads: &[
            Squad(TANK, 12, [1200., 1100.]),
            Squad(MAN, 40, [1230., 1130.]),
        ],
        orders: &[Order(30, &[0, 1], [1300., 1140.])],
        ticks: 1000,
        gate: None,
    },
    Scene {
        name: "mind",
        squads: &[
            Squad(TANK, 20, [1000., 1000.]),
            Squad(MAN, 30, [950., 1080.]),
        ],
        orders: &[
            Order(30, &[0, 1], [1350., 1160.]),
            Order(150, &[0, 1], [950., 1040.]),
        ],
        ticks: 1300,
        gate: None,
    },
    // One group after the other to the very same spot.
    Scene {
        name: "pile",
        squads: &[
            Squad(TANK, 10, [1000., 1000.]),
            Squad(CAR, 10, [1000., 1250.]),
            Squad(MAN, 30, [1250., 950.]),
        ],
        orders: &[
            Order(30, &[0], [1300., 1140.]),
            Order(200, &[1], [1300., 1140.]),
            Order(300, &[2], [1300., 1140.]),
        ],
        ticks: 1400,
        gate: None,
    },
    // Two groups through one gap, one tank wide, from either side.
    Scene {
        name: "gate",
        squads: &[
            Squad(TANK, 6, [980., 1080.]),
            Squad(TANK, 6, [1300., 1080.]),
            Squad(MAN, 12, [930., 1080.]),
        ],
        orders: &[
            Order(30, &[0, 2], [1330., 1090.]),
            Order(30, &[1], [950., 1080.]),
        ],
        ticks: 1800,
        gate: Some(Gate(1150., 1080., 30.)),
    },
    // Tanks sent straight through a crowd of enemy soldiers.
    Scene {
        name: "mow",
        squads: &[
            Squad(TANK, 4, [1000., 1080.]),
            Squad("-GLAInfantryRebel", 20, [1160., 1080.]),
        ],
        orders: &[Order(30, &[0], [1350., 1080.])],
        ticks: 900,
        gate: None,
    },
    // The same, but they are already shooting at each other.
    Scene {
        name: "break",
        squads: &[
            Squad(TANK, 4, [1000., 1080.]),
            Squad("-GLAInfantryRebel", 20, [1110., 1080.]),
        ],
        orders: &[Order(110, &[0], [1350., 1080.])],
        ticks: 900,
        gate: None,
    },
    Scene {
        name: "duel",
        squads: &[
            Squad(TANK, 1, [1040., 1080.]),
            Squad(TANK, 1, [1260., 1080.]),
        ],
        orders: &[
            Order(30, &[0], [1260., 1080.]),
            Order(30, &[1], [1040., 1080.]),
        ],
        ticks: 900,
        gate: Some(Gate(1150., 1080., 30.)),
    },
];

#[test]
fn scenarios_have_well_formed_orders_and_a_complete_observation_window() {
    let mut names = std::collections::HashSet::new();
    for scene in all() {
        assert!(names.insert(scene.name), "duplicate scene {}", scene.name);
        let friendly = scene
            .squads
            .iter()
            .take_while(|s| !s.0.starts_with('-'))
            .count();
        assert!(friendly > 0);
        assert!(
            scene.squads[friendly..]
                .iter()
                .all(|s| s.0.starts_with('-'))
        );
        assert!(scene.squads.iter().all(|s| s.1 > 0));
        let first = scene.orders.first().expect("at least one order").0;
        assert!(first as usize + DEADLINE_TICKS < scene.ticks as usize);
        assert!(scene.orders.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        for Order(tick, squads, _) in scene.orders {
            assert!(*tick < scene.ticks);
            assert!(!squads.is_empty() && squads.iter().all(|&i| i < friendly));
        }
    }
}
