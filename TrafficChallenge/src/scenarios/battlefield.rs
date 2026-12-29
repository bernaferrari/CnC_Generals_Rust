//! Synthetic control and terrain events. No solver is told which future
//! interruptions, production waves or hazards the referee has scheduled.
use super::{
    generated::Layout,
    tactics::{leg, post},
    *,
};
use crate::{Ground, Redirect};
use std::collections::BTreeSet;

mod control;
mod dynamics;
#[cfg(test)]
mod tests;

pub const NAMES: &[&str] = &[
    "attack-move",
    "command-spam",
    "artillery",
    "make-room",
    "kite",
    "squeeze",
    "reinforcements",
    "wreck",
    "factory-rush",
    "slick",
    "unreachable",
];

pub const DYNAMICS: &[&str] = &[
    "artillery",
    "reinforcements",
    "wreck",
    "factory-rush",
    "slick",
];

pub(super) fn build(name: &str, layout: &mut Layout) -> Option<Scene> {
    Some(match name {
        "attack-move" => control::attack_move(layout),
        "command-spam" => control::command_spam(layout),
        "make-room" => control::make_room(layout),
        "kite" => control::kite(layout),
        "squeeze" => control::squeeze(layout),
        "unreachable" => control::unreachable(layout),
        "artillery" => dynamics::artillery(layout),
        "reinforcements" => dynamics::reinforcements(layout),
        "wreck" => dynamics::wreck(layout),
        "factory-rush" => dynamics::factory_rush(layout),
        "slick" => dynamics::slick(layout),
        _ => return None,
    })
}

// A moving danger circle can change hundreds of times during a run. Store
// only cells that change state, including the trailing edge and final clear.
// Use on initially firm terrain, with no overlapping hazard schedules.
#[derive(Default)]
struct Danger(BTreeSet<usize>);

impl Danger {
    fn move_to(&mut self, s: &mut Scene, tick: u32, center: Vec2, radius: f32) {
        let grid = &s.grid;
        let (x0, y0) = grid.tile(center - Vec2::splat(radius));
        let (x1, y1) = grid.tile(center + Vec2::splat(radius));
        let mut next = BTreeSet::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                if !grid.solid(x, y)
                    && grid.center(x, y).distance_squared(center) <= radius * radius
                {
                    next.insert(y as usize * grid.width + x as usize);
                }
            }
        }
        self.replace(s, tick, next);
    }

    fn replace(&mut self, s: &mut Scene, tick: u32, next: BTreeSet<usize>) {
        for (ground, changed) in [
            (Ground::Firm, self.0.difference(&next)),
            (Ground::Exposed, next.difference(&self.0)),
        ] {
            let cells: Vec<_> = changed.copied().collect();
            if !cells.is_empty() {
                s.rules.ground_changes.push(GroundChange {
                    tick,
                    cells,
                    ground,
                });
            }
        }
        self.0 = next;
    }

    fn clear(self, s: &mut Scene, tick: u32) {
        s.rules.ground_changes.push(GroundChange {
            tick,
            cells: self.0.into_iter().collect(),
            ground: Ground::Firm,
        });
    }
}
