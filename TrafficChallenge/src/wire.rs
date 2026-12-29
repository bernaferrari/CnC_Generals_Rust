//! ABI 1 uses little-endian 32-bit words, never a Rust struct layout.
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
