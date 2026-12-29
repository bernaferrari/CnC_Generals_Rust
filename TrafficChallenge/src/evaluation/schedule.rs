//! Apply only information visible at this tick. Terrain closures are committed
//! as a whole once clear. Closing around a hull can permanently trap it.
use super::*;

pub(super) struct Schedule {
    pub grid: Grid,
    pub agents: Vec<Agent>,
    pending: Vec<Vec<usize>>,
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
            grid: scene.grid.clone(),
            agents,
            pending: Vec::new(),
        }
    }

    pub fn advance(&mut self, scene: &Scene, tick: u32) {
        if scene.redirect.is_some_and(|event| event.tick == tick) {
            for (a, target) in self.agents.iter_mut().zip(&scene.agents) {
                a.goal = target.goal;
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
        let mut changed = false;
        for e in &scene.rules.changes {
            if e.tick != tick {
                continue;
            }
            if e.blocked {
                self.pending.push(e.cells.clone());
            } else {
                // Reopening a ramp also cancels closures still waiting to commit.
                for zone in &mut self.pending {
                    zone.retain(|i| !e.cells.contains(i));
                }
                for &i in &e.cells {
                    changed |= self.grid.blocked[i];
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
            if self.agents.iter().any(|a| hits_wall(g, a)) {
                for &i in zone.iter() {
                    g.blocked[i] = false;
                }
                true
            } else {
                changed = true;
                false
            }
        });
        if changed {
            self.grid.revision += 1;
        }
    }

    pub fn enforce_releases(&self, scene: &Scene, commands: &mut [Command]) {
        if scene.rules.releases.is_empty() {
            return;
        }
        for ((a, original), c) in self.agents.iter().zip(&scene.agents).zip(commands) {
            if a.goal.is_none() && original.goal.is_some() {
                *c = Command::default();
            }
        }
    }
}
