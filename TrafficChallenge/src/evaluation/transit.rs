//! The referee owns admission, loading, travel through links and exit safety.
//! A planner sees live destinations but cannot award itself service.
use super::roster::{available, vacate};
use super::*;
use crate::{Facility, Service};

impl Service {
    fn dock_visits(self) -> u32 {
        match self {
            Self::Supply => 4,
            Self::Repair => 1,
            _ => 0,
        }
    }
}

#[derive(Default)]
pub(super) struct Transit {
    // Service stage counts completed visits, not elapsed time near a queue.
    visits: Vec<u32>,
    dwell: Vec<u32>,
    aboard: Vec<(usize, Agent, u32)>,
    required: u32,
    completed: u32,
    outbound: bool,
}
impl Transit {
    pub fn new(scene: &Scene) -> Self {
        let Some(link) = scene.rules.facility else {
            return Self::default();
        };
        let n = scene.agents.len();
        let required = match link.kind {
            Service::Transport => n - 1,
            other => other.dock_visits() as usize * n,
        };
        Self {
            visits: vec![0; n],
            dwell: vec![0; n],
            required: required as u32,
            ..Self::default()
        }
    }

    pub fn finish(&self, mut field: FieldResult) -> FieldResult {
        field.services_completed = self.completed;
        if self.required > 0 {
            field.service_fraction = Some(self.completed as f32 / self.required as f32);
        }
        field
    }

    pub fn prepare(&self, scene: &Scene, world: &mut Schedule) {
        let Some(link) = scene.rules.facility else {
            return;
        };
        let stages = link.kind.dock_visits();
        if stages == 0 && link.kind != Service::Transport {
            return;
        }
        for (id, a) in world.agents.iter_mut().enumerate() {
            if !a.active() {
                continue;
            }
            let final_goal = scene.agents[id].goal;
            a.goal = match link.kind {
                Service::Transport if a.group == 0 => {
                    Some(if self.outbound || self.completed == self.required {
                        link.exit
                    } else {
                        link.entry
                    })
                }
                Service::Transport if self.visits[id] == 0 => Some(link.entry),
                Service::Transport => final_goal,
                _ if self.visits[id] >= stages => final_goal,
                _ if self.dwell[id] > 0 => None,
                _ if self.visits[id].is_multiple_of(2) => Some(link.entry),
                _ => Some(link.exit),
            };
        }
    }

    pub fn observe(&mut self, scene: &Scene, world: &mut Schedule, tracks: &mut [Track]) {
        let Some(link) = scene.rules.facility else {
            return;
        };
        match link.kind {
            Service::Supply | Service::Repair => self.docks(link, &world.agents, tracks),
            Service::Transport => self.ferry(link, world, tracks),
            Service::Tunnel => self.tunnel(link, world, tracks),
            Service::Overpass => {}
        }
    }

    fn docks(&mut self, link: Facility, actors: &[Agent], tracks: &mut [Track]) {
        for (dock, center) in [link.entry, link.exit].into_iter().enumerate() {
            if dock == 1 && link.kind == Service::Repair {
                break;
            }
            // Finish the admitted truck before taking another waiting truck.
            let waiting = |id: usize| {
                self.visits[id] < link.kind.dock_visits() && self.visits[id] % 2 == dock as u32
            };
            let id = (0..actors.len())
                .filter(|&i| {
                    waiting(i) && (self.dwell[i] > 0 || stopped(&actors[i], center, link.radius))
                })
                .max_by_key(|&i| self.dwell[i]);
            let Some(i) = id else { continue };
            if !stopped(&actors[i], center, link.radius) {
                self.dwell[i] = 0;
                continue;
            }
            self.dwell[i] += 1;
            if self.dwell[i] >= link.dwell {
                self.completed += 1;
                self.visits[i] += 1;
                self.dwell[i] = 0;
            }
            // A stopped vehicle in a bay has not yet reached its parking post.
            tracks[i].still = 0;
        }
        let final_stage = link.kind.dock_visits();
        for (i, t) in tracks.iter_mut().enumerate() {
            if self.visits[i] < final_stage {
                t.still = 0;
            }
        }
    }

    fn ferry(&mut self, link: Facility, world: &mut Schedule, tracks: &mut [Track]) {
        let bus = world.agents.iter().position(|a| a.group == 0).unwrap();
        let vehicle = world.agents[bus];
        let dock = if self.outbound { link.exit } else { link.entry };
        if self.completed < self.required {
            tracks[bus].still = 0;
        }
        for (i, t) in tracks.iter_mut().enumerate() {
            if i != bus && self.visits[i] == 0 {
                t.still = 0;
            }
        }
        if self.completed == self.required || !stopped(&vehicle, dock, link.radius * 0.45) {
            self.dwell[bus] = 0;
            return;
        }
        self.dwell[bus] += 1;
        if self.dwell[bus] < link.dwell {
            return;
        }
        if self.outbound {
            self.unload(link, world, tracks);
            if self.aboard.is_empty() {
                self.outbound = false;
                self.dwell[bus] = 0;
            }
        } else {
            for (i, a) in world.agents.iter_mut().enumerate() {
                if self.aboard.len() >= link.capacity as usize {
                    break;
                }
                if a.group == 1 && self.visits[i] == 0 && a.pos.distance(vehicle.pos) <= link.radius
                {
                    self.aboard.push((i, *a, 0));
                    vacate(a);
                }
            }
            if self.aboard.len() as u32 == link.capacity.min(self.required - self.completed) {
                self.outbound = true;
                self.dwell[bus] = 0;
            }
        }
    }

    fn tunnel(&mut self, link: Facility, world: &mut Schedule, tracks: &mut [Track]) {
        self.unload(link, world, tracks);
        for (i, a) in world.agents.iter_mut().enumerate() {
            if self.aboard.len() >= link.capacity as usize {
                break;
            }
            if a.active() && self.visits[i] == 0 && stopped(a, link.entry, link.radius) {
                self.aboard.push((i, *a, link.dwell));
                vacate(a);
            }
        }
    }

    fn unload(&mut self, link: Facility, world: &mut Schedule, tracks: &mut [Track]) {
        self.aboard.retain_mut(|(id, actor, remaining)| {
            *remaining = remaining.saturating_sub(1);
            if *remaining > 0 {
                return true;
            }
            let offsets = if link.kind == Service::Tunnel { 1 } else { 12 };
            for i in 0..offsets {
                let mut candidate = *actor;
                candidate.pos = link.exit
                    + if offsets == 1 {
                        Vec2::ZERO
                    } else {
                        Vec2::from_angle(i as f32 * std::f32::consts::TAU / 12.) * 32.
                    };
                candidate.velocity = Vec2::ZERO;
                if available(&world.grid, &world.agents, &candidate) {
                    world.agents[*id] = candidate;
                    tracks[*id].teleport(candidate.pos);
                    self.visits[*id] += 1;
                    self.completed += 1;
                    return false;
                }
            }
            true
        });
    }
}
fn stopped(a: &Agent, center: Vec2, radius: f32) -> bool {
    a.pos.distance_squared(center) <= radius * radius && a.velocity.length_squared() <= 4.
}
