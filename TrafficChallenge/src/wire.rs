//! ABI 4 uses little-endian 32-bit words, never a Rust struct layout.
use crate::Agent;
#[cfg(any(target_arch = "wasm32", test))]
use crate::Kind;
#[cfg(any(target_arch = "wasm32", test))]
use glam::Vec2;
pub const RECORD: usize = 40;
pub const COMMAND: usize = 12;

#[cfg(any(feature = "judge", test))]
pub fn encode(a: &Agent, bytes: &mut [u8]) {
    let goal = a.goal.unwrap_or_default();
    let words = [
        a.kind as u32,
        u32::from(a.group),
        a.pos.x.to_bits(),
        a.pos.y.to_bits(),
        a.heading.to_bits(),
        a.velocity.x.to_bits(),
        a.velocity.y.to_bits(),
        u32::from(a.goal.is_some()),
        goal.x.to_bits(),
        goal.y.to_bits(),
    ];
    for (chunk, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        chunk.copy_from_slice(&word.to_le_bytes());
    }
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn decode(bytes: &[u8; RECORD]) -> Agent {
    let word = |i: usize| u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap());
    let f = |i| f32::from_bits(word(i));
    Agent {
        kind: match word(0) {
            0 => Kind::Tank,
            1 => Kind::Car,
            3 => Kind::LightTank,
            4 => Kind::HeavyTank,
            _ => Kind::Infantry,
        },
        group: word(1) as u16,
        pos: Vec2::new(f(2), f(3)),
        heading: f(4),
        velocity: Vec2::new(f(5), f(6)),
        goal: (word(7) != 0).then(|| Vec2::new(f(8), f(9))),
    }
}

#[test]
fn all_fields_round_trip() {
    let mut agents = crate::scenarios::build("through", 7).unwrap().agents;
    agents[0].kind = Kind::LightTank;
    agents[1].kind = Kind::HeavyTank;
    for a in agents {
        let mut bytes = [0; RECORD];
        encode(&a, &mut bytes);
        let b = decode(&bytes);
        assert_eq!(
            serde_json::to_value(a).unwrap(),
            serde_json::to_value(b).unwrap()
        );
    }
}

pub const METADATA: usize = 44 * 4;
#[cfg(any(feature = "judge", test))]
pub fn terrain(grid: &crate::Grid) -> Vec<u8> {
    let d = grid.dynamics;
    let o = grid.objective;
    let group = |v: Option<u16>| v.map_or(u32::MAX, u32::from);
    let cap = o.capture;
    let link = o.facility;
    let words = [
        grid.revision,
        d.size.to_bits(),
        d.speed.to_bits(),
        d.acceleration.to_bits(),
        d.steering.to_bits(),
        d.grip.to_bits(),
        group(o.priority),
        group(o.escort.map(|v| v.0)),
        group(o.escort.map(|v| v.1)),
        o.escort.map_or(0., |v| v.2).to_bits(),
        o.deadline.unwrap_or(u32::MAX),
        u32::from(o.shuttle),
        group(o.independent),
        group(cap.map(|c| c.group)),
        cap.map_or(0., |c| c.center.x).to_bits(),
        cap.map_or(0., |c| c.center.y).to_bits(),
        cap.map_or(0., |c| c.radius).to_bits(),
        cap.map_or(0, |c| u32::from(c.quorum)),
        cap.map_or(0, |c| c.hold_ticks),
        cap.map_or(0, |c| c.closes),
        o.rally_radius.unwrap_or_default().to_bits(),
        link.map_or(0, |l| l.kind as u32),
        link.map_or(0, |l| l.entry.x.to_bits()),
        link.map_or(0, |l| l.entry.y.to_bits()),
        link.map_or(0, |l| l.exit.x.to_bits()),
        link.map_or(0, |l| l.exit.y.to_bits()),
        link.map_or(0, |l| l.radius.to_bits()),
        link.map_or(0, |l| l.dwell),
        link.map_or(0, |l| l.capacity),
    ];
    let mut bytes = Vec::with_capacity(grid.blocked.len() + METADATA);
    bytes.extend(
        grid.blocked
            .iter()
            .zip(&grid.ground)
            .map(|(&b, &g)| if b { 1 } else { g as u8 }),
    );
    bytes.extend(words.into_iter().flat_map(u32::to_le_bytes));
    for profile in o.profiles {
        let values = profile.map_or([0.; 5], |p| {
            [p.half.x, p.half.y, p.speed, p.acceleration, p.turn_rate]
        });
        bytes.extend(values.into_iter().flat_map(f32::to_le_bytes));
    }
    bytes
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn read_terrain(grid: &mut crate::Grid, bytes: &[u8]) {
    let (tiles, meta) = bytes.split_at(grid.blocked.len());
    for (i, &value) in tiles.iter().enumerate() {
        grid.blocked[i] = value == 1;
        grid.ground[i] = match value {
            2 => crate::Ground::Mud,
            3 => crate::Ground::Exposed,
            4 => crate::Ground::Draining,
            _ => crate::Ground::Firm,
        };
    }
    let word = |i: usize| u32::from_le_bytes(meta[4 * i..4 * i + 4].try_into().unwrap());
    let f = |i| f32::from_bits(word(i));
    grid.revision = word(0);
    grid.dynamics = crate::Dynamics {
        size: f(1),
        speed: f(2),
        acceleration: f(3),
        steering: f(4),
        grip: f(5),
    };
    grid.objective = crate::Objective {
        profiles: std::array::from_fn(|k| {
            let i = 29 + 5 * k;
            (f(i) > 0.).then(|| crate::Profile {
                half: Vec2::new(f(i), f(i + 1)),
                speed: f(i + 2),
                acceleration: f(i + 3),
                turn_rate: f(i + 4),
            })
        }),
        rally_radius: (f(20) > 0.).then(|| f(20)),
        facility: (word(21) != 0).then(|| crate::Facility {
            kind: match word(21) {
                1 => crate::Service::Supply,
                2 => crate::Service::Repair,
                3 => crate::Service::Transport,
                4 => crate::Service::Tunnel,
                _ => crate::Service::Overpass,
            },
            entry: Vec2::new(f(22), f(23)),
            exit: Vec2::new(f(24), f(25)),
            radius: f(26),
            dwell: word(27),
            capacity: word(28),
        }),
        independent: u16::try_from(word(12)).ok(),
        capture: u16::try_from(word(13)).ok().map(|group| crate::Capture {
            group,
            center: Vec2::new(f(14), f(15)),
            radius: f(16),
            quorum: word(17) as u16,
            hold_ticks: word(18),
            closes: word(19),
        }),
        priority: u16::try_from(word(6)).ok(),
        escort: u16::try_from(word(7))
            .ok()
            .zip(u16::try_from(word(8)).ok())
            .map(|(a, b)| (a, b, f(9))),
        deadline: (word(10) != u32::MAX).then(|| word(10)),
        shuttle: word(11) != 0,
    };
}

#[test]
fn terrain_metadata_round_trip() {
    for name in crate::scenarios::all().chain(
        crate::scenarios::GROUPS
            .iter()
            .chain(crate::scenarios::LOGISTICS)
            .copied(),
    ) {
        let mut grid = crate::scenarios::build(name, 123).unwrap().grid;
        grid.revision = 7;
        let mut copy = crate::Grid::new(grid.width, grid.height, grid.cell);
        let bytes = terrain(&grid);
        assert_eq!(bytes.len(), grid.blocked.len() + METADATA);
        read_terrain(&mut copy, &bytes);
        assert_eq!(copy.dynamics, grid.dynamics);
        assert_eq!(copy.objective, grid.objective);
        assert_eq!(copy.revision, grid.revision);
        assert_eq!(copy.blocked, grid.blocked);
        assert_eq!(copy.ground, grid.ground);
    }
}
