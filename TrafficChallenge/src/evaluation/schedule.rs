//! Apply only information visible at this tick. Terrain closures are committed
//! as a whole once clear. Closing around a hull can permanently trap it.
use super::*;

pub(super) struct Schedule {
    pub grid: Grid,
    pub agents: Vec<Agent>,
    pending: Vec<Vec<usize>>,
    roster: super::roster::Roster,
    pub barriers: Option<Grid>,
}

impl Schedule {
    pub fn new(scene: &Scene) -> Self {
        let mut agents = scene.agents.clone();
        for a in &mut agents {
            if let Some(event) = scene.redirect {
                a.goal = a.goal.map(|g| g + event.initial_offset);
            }
            if scene
                .rules
                .releases
                .iter()
                .any(|&(group, t)| group == a.group && t > 0)
            {
                a.goal = None;
            }
        }
        Self {
            roster: super::roster::Roster::new(scene, &mut agents),
            grid: scene.grid.clone(),
            agents,
            pending: Vec::new(),
            barriers: None,
        }
    }

    pub fn advance(&mut self, scene: &Scene, tick: u32) {
        let mut changed = false;
        let pending = self.pending.len();
        self.roster
            .advance(scene, tick, &self.grid, &mut self.agents, &mut self.pending);
        changed |= self.pending.len() != pending;
        for e in &scene.rules.ground_changes {
            if e.tick == tick {
                for &i in &e.cells {
                    self.grid.ground[i] = e.ground;
                }
                changed = true;
            }
        }
        if scene.redirect.is_some_and(|event| event.tick == tick) {
            for (a, target) in self.agents.iter_mut().zip(&scene.agents) {
                if a.active() {
                    a.goal = target.goal;
                }
            }
        }
        for &(group, release) in &scene.rules.releases {
            if tick == release {
                for (a, target) in self.agents.iter_mut().zip(&scene.agents) {
                    if a.group == group {
                        a.goal = target.goal;
                    }
                }
            }
        }
        let events = &scene.rules.trace_orders;
        let first = events.partition_point(|e| e.0 < tick);
        for &(_, id, goal) in events[first..].iter().take_while(|e| e.0 == tick) {
            if self.agents[id].active() {
                self.agents[id].goal = Some(goal);
            }
        }
        // A completed leg releases its group to the final posts. A new
        // order starting at this same tick then takes precedence.
        for leg in &scene.rules.orders {
            if tick < leg.start || tick > leg.end {
                continue;
            }
            let offset = leg.offset(tick);
            for (a, original) in self.agents.iter_mut().zip(&scene.agents) {
                if a.group == leg.group {
                    a.goal = if tick == leg.end {
                        original.goal
                    } else {
                        original.goal.map(|p| p + offset)
                    };
                }
            }
        }
        for e in &scene.rules.changes {
            if e.tick != tick {
                continue;
            }
            changed = true;
            if e.blocked {
                self.pending.push(e.cells.clone());
            } else {
                // Reopening a ramp also cancels closures still waiting to commit.
                for zone in &mut self.pending {
                    zone.retain(|i| !e.cells.contains(i));
                }
                for &i in &e.cells {
                    self.grid.ground[i] = scene.grid.ground[i];
                    self.grid.blocked[i] = false;
                }
            }
        }
        let g = &mut self.grid;
        self.pending.retain_mut(|zone| {
            zone.retain(|&i| !g.blocked[i]);
            if zone.is_empty() {
                return false;
            }
            for &i in zone.iter() {
                g.blocked[i] = true;
            }
            if self.agents.iter().any(|a| a.active() && hits_wall(g, a)) {
                for &i in zone.iter() {
                    g.blocked[i] = false;
                    g.ground[i] = crate::Ground::Draining;
                }
                true
            } else {
                for &i in zone.iter() {
                    g.ground[i] = scene.grid.ground[i];
                }
                changed = true;
                false
            }
        });
        if changed {
            self.grid.revision += 1;
            // The blocked view prevents new entrants. A vehicle already
            // touching the work zone retains its exit until fully clear.
            self.barriers = (!self.pending.is_empty()).then(|| {
                let mut grid = self.grid.clone();
                for &i in self.pending.iter().flatten() {
                    grid.blocked[i] = true;
                }
                grid
            });
        }
    }

    pub fn apply_authority(&self, scene: &Scene, commands: &mut [Command]) {
        if scene.rules.releases.is_empty()
            && scene.rules.independent.is_none()
            && scene.rules.facility.is_none()
        {
            return;
        }
        for ((a, original), c) in self.agents.iter().zip(&scene.agents).zip(commands) {
            if scene.rules.independent == Some(a.group) {
                // Neutral columns have the same braking and contact model as
                // player units. Their prescribed route is independent of us.
                let delta = a.goal.unwrap_or(a.pos) - a.pos;
                c.reverse = false;
                c.velocity = delta.normalize_or_zero() * (delta.length() * 1.8).min(34.);
            } else if a.goal.is_none() && original.goal.is_some() {
                *c = Command::default();
            }
        }
    }
}
