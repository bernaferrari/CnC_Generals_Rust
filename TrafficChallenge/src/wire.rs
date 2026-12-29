//! ABI 2 uses little-endian 32-bit words, never a Rust struct layout.
use crate::{Agent, Kind};
#[cfg(any(target_arch = "wasm32", test))]
use glam::Vec2;
pub const RECORD: usize = 40;
pub const COMMAND: usize = 8;

#[cfg(any(feature = "judge", test))]
pub fn encode(a: &Agent, bytes: &mut [u8]) {
    let kind = match a.kind {
        Kind::Tank => 0,
        Kind::Car => 1,
        Kind::Infantry => 2,
    };
    let goal = a.goal.unwrap_or_default();
    let words = [
        kind,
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
    for a in crate::scenarios::build("through", 7).unwrap().agents {
        let mut bytes = [0; RECORD];
        encode(&a, &mut bytes);
        let b = decode(&bytes);
        assert_eq!(
            serde_json::to_value(a).unwrap(),
            serde_json::to_value(b).unwrap()
        );
    }
}

pub const METADATA: usize = 12 * 4;
#[cfg(any(feature = "judge", test))]
pub fn terrain(grid: &crate::Grid) -> Vec<u8> {
    let d = grid.dynamics;
    let o = grid.objective;
    let group = |v: Option<u16>| v.map_or(u32::MAX, u32::from);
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
    ];
    let mut bytes = Vec::with_capacity(grid.blocked.len() + METADATA);
    bytes.extend(grid.blocked.iter().map(|&b| u8::from(b)));
    bytes.extend(words.into_iter().flat_map(u32::to_le_bytes));
    bytes
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn read_terrain(grid: &mut crate::Grid, bytes: &[u8]) {
    let (tiles, meta) = bytes.split_at(grid.blocked.len());
    for (tile, &value) in grid.blocked.iter_mut().zip(tiles) {
        *tile = value != 0;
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
    for name in ["deadline", "escort", "emergency", "dispatch", "collapse"] {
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
    }
}
