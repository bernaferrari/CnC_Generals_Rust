//! Stable actor slots keep delayed spawns, casualties and passengers from
//! invalidating planner IDs. A blocked spawn waits without displacing anyone.
use super::*;
use crate::physics::overlap;

pub(super) fn vacate(actor: &mut Agent) {
    *actor = Agent {
        kind: crate::Kind::Infantry,
        group: u16::MAX,
        pos: Vec2::ZERO,
        velocity: Vec2::ZERO,
        heading: 0.,
        goal: None,
    };
}

pub(super) fn available(grid: &Grid, actors: &[Agent], candidate: &Agent) -> bool {
    !hits_wall(grid, candidate)
        && !actors
            .iter()
            .any(|other| other.active() && overlap(grid, candidate, other) > 0.)
}

pub(super) struct Roster {
    births: Vec<(u32, usize)>,
    deaths: Vec<(u32, usize)>,
}

impl Roster {
    pub(super) fn new(scene: &Scene, actors: &mut [Agent]) -> Self {
        let mut roster = Self {
            births: Vec::new(),
            deaths: Vec::new(),
        };
        if scene.rules.lifetimes.is_empty() {
            return roster;
        }
        let windows: BTreeMap<_, _> = scene.rules.lifetimes.iter().map(|l| (l.group, l)).collect();
        for (id, a) in actors.iter_mut().enumerate() {
            let Some(l) = windows.get(&a.group) else {
                continue;
            };
            if l.spawn > 0 {
                roster.births.push((l.spawn, id));
                vacate(a);
            }
            if l.remove < scene.ticks {
                roster.deaths.push((l.remove, id));
            }
        }
        roster.births.sort_unstable();
        roster.deaths.sort_unstable_by(|a, b| b.cmp(a));
        roster
    }
    pub(super) fn advance(
        &mut self,
        scene: &Scene,
        tick: u32,
        grid: &Grid,
        actors: &mut [Agent],
        zones: &mut Vec<Vec<usize>>,
    ) {
        while self.deaths.last().is_some_and(|(t, _)| *t <= tick) {
            let (_, id) = self.deaths.pop().unwrap();
            if actors[id].active() {
                if scene.rules.leave_wrecks {
                    zones.push(crate::physics::wreck_cells(grid, &actors[id]));
                }
                vacate(&mut actors[id]);
            } else {
                self.births.retain(|&(_, candidate)| candidate != id);
            }
        }
        if self.births.first().is_none_or(|(t, _)| *t > tick) {
            return;
        }
        self.births.retain(|&(t, id)| {
            if t > tick {
                return true;
            }
            let mut candidate = scene.agents[id];
            // A blocked birth may have waited through several orders. Reveal
            // only the last order already issued, never the final recorded post.
            if !scene.rules.trace_orders.is_empty() {
                candidate.goal = scene
                    .rules
                    .trace_orders
                    .iter()
                    .rev()
                    .find(|&&(at, actor, _)| actor == id && at <= tick)
                    .map(|event| event.2);
            }
            if !available(grid, actors, &candidate) {
                return true;
            }
            actors[id] = candidate;
            false
        });
    }
}
