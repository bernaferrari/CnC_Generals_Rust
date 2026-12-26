//! Fixed-step, deterministic tower defense. A Battle owns the complete simulation.
//! The web client only sends orders and reads snapshots, in game-world coordinates.
pub mod campaign;
mod combat;
mod orders;
use campaign::{Mission, Spawn};
use serde::{Deserialize, Serialize};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

type Point = [f32; 2];
fn dist(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub const COST: [u32; 6] = [100, 150, 120, 185, 165, 210];
pub const RANGE: [f32; 6] = [4.3, 5.3, 3.8, 7.0, 4.1, 5.8];
pub const HP: [f32; 9] = [59., 35., 155., 114., 86., 62., 106., 820., 14.];
pub const SPEED: [f32; 9] = [1.85, 3.15, 1.28, 1.54, 1.72, 2.56, 1.68, 1.0, 1.92];

#[derive(Serialize, Deserialize, Clone)]
pub struct Tower {
    pub kind: usize,
    pub level: u32,
    pub branch: usize,
    pub priority: usize,
    pub spent: u32,
    pub cd: u32,
    pub boost: u32,
    pub jammed: bool,
    pub kills: u32,
    pub facing: f32,
}

#[derive(Serialize)]
pub struct Unit {
    pub id: usize,
    pub kind: usize,
    pub lane: usize,
    pub pos: Point,
    pub facing: f32,
    pub hp: f32,
    pub max: f32,
    pub left: f32,
    pub slow: u32,
    pub shield: bool,
    pub stun: u32,
    pub marked: u32,
    #[serde(skip)]
    segment: usize,
    #[serde(skip)]
    burn: u32,
}

/// Transient combat effects, drained once per display frame.
#[derive(Serialize)]
pub struct Event(pub usize, pub Point, pub Point, pub f32);

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Phase {
    Plan,
    Active,
    Draft,
    Won,
    Lost,
}

/// Only quiet checkpoints (before launch, or a draft) are saved to disk.
#[derive(Serialize, Deserialize)]
pub struct Plan {
    pub mission: usize,
    pub mode: usize,
    pub phase: Phase,
    pub wave: usize,
    pub cash: u32,
    pub life: u32,
    pub kills: usize,
    pub ticks: u32,
    pub towers: Vec<Option<Tower>>,
    pub mods: Vec<usize>,
    pub choices: Vec<usize>,
    pub swaps: u32,
    pub strikes: u32,
    pub leaks: u32,
}

#[derive(Serialize)]
pub struct State {
    #[serde(flatten)]
    pub plan: Plan,
    pub units: Vec<Unit>,
    pub elapsed: u32,
    pub cursor: usize,
    pub swap_cd: u32,
    pub strike_cd: u32,
    pub events: Vec<Event>,
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub struct Battle {
    mission: Mission,
    lengths: Vec<f32>,
    range_bonus: Vec<f32>,
    bounty_bonus: u32,
    state: State,
}

impl Battle {
    pub fn new(mission: Mission, mode: usize) -> Self {
        Self::with_reinforcements(mission, mode, |_| {})
    }
    /// Schedule extra forces after the ruleset has modified the original
    /// convoys. Additional tracks participate in the same distance table.
    pub fn with_reinforcements(
        mut mission: Mission,
        mode: usize,
        reinforce: impl FnOnce(&mut Mission),
    ) -> Self {
        let mode = mode.min(2);
        let lanes = mission.roads.len();
        for (i, wave) in mission.waves.iter_mut().enumerate() {
            match mode {
                1 => {
                    // Rush hour. Escorts take the other road, and arrive early.
                    let mut pack = Vec::new();
                    for (j, s) in wave.spawns.iter_mut().enumerate() {
                        s.tick = s.tick * 4 / 5;
                        if j % 5 == 0 {
                            pack.push(Spawn {
                                tick: s.tick + 12,
                                kind: if i > 3 && j % 10 == 0 { 5 } else { 1 },
                                lane: (s.lane + 1) % lanes,
                            });
                        }
                    }
                    wave.spawns.extend(pack);
                    wave.spawns.sort_by_key(|s| s.tick);
                }
                2 => {
                    // Siege. Replace light units, put a boss behind every third convoy.
                    for (j, s) in wave.spawns.iter_mut().enumerate() {
                        if s.kind < 2 && j % 4 == 0 {
                            s.kind = 2
                        }
                    }
                    if (i + 1) % 3 == 0 && !wave.spawns.iter().any(|s| s.kind == 7) {
                        wave.spawns.push(Spawn {
                            tick: wave.spawns.last().map_or(0, |s| s.tick + 45),
                            kind: 7,
                            lane: i % lanes,
                        });
                    }
                }
                _ => (),
            }
        }
        reinforce(&mut mission);
        let lengths = mission
            .roads
            .iter()
            .map(|r| r.windows(2).map(|p| dist(p[0], p[1])).sum())
            .collect();
        let plan = Plan {
            mission: mission.id,
            mode,
            phase: Phase::Plan,
            wave: 0,
            cash: mission.cash + [0, 60, 130][mode],
            life: [20, 10, 12][mode],
            kills: 0,
            ticks: 0,
            towers: vec![None; mission.pads.len()],
            mods: vec![],
            choices: vec![],
            swaps: 0,
            strikes: 0,
            leaks: 0,
        };
        let state = State {
            plan,
            units: vec![],
            elapsed: 0,
            cursor: 0,
            swap_cd: 0,
            strike_cd: 0,
            events: vec![],
        };
        Self {
            range_bonus: vec![0.; mission.pads.len()],
            bounty_bonus: 0,
            mission,
            lengths,
            state,
        }
    }
    /// An embedding game can position unoccupied foundations before issuing
    /// build or transfer orders. Range belongs to the ground, not the gun.
    pub fn set_site(&mut self, index: usize, point: [f32; 2], bonus: f32) -> bool {
        if !point.iter().all(|v| v.is_finite())
            || !bonus.is_finite()
            || bonus < 0.
            || index > self.mission.pads.len()
        {
            return false;
        }
        if index == self.mission.pads.len() {
            self.mission.pads.push(point);
            self.range_bonus.push(bonus);
            self.state.plan.towers.push(None);
        } else if self.state.plan.towers[index].is_none() {
            self.mission.pads[index] = point;
            self.range_bonus[index] = bonus;
        } else {
            return false;
        }
        true
    }
    pub fn set_bounty_bonus(&mut self, credits: u32) {
        self.bounty_bonus = credits;
    }
    /// Apply allied support to the current column. Keep kill credit, bounty
    /// and wave completion in the same combat loop as ordinary weapons.
    pub fn support(&mut self, apply: impl FnOnce(&mut [Unit], &mut Vec<Event>)) {
        if self.state.plan.phase == Phase::Active {
            apply(&mut self.state.units, &mut self.state.events);
            self.remove_dead();
        }
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    pub fn map(&self) -> &Mission {
        &self.mission
    }
    pub fn range(&self, t: &Tower) -> f32 {
        RANGE[t.kind] + 0.32 * (t.level - 1) as f32 + if self.has(1) { 0.75 } else { 0. }
    }
    fn has(&self, id: usize) -> bool {
        self.state.plan.mods.contains(&id)
    }
    pub fn health_scale(&self) -> f32 {
        let p = &self.state.plan;
        let wave = p.wave as f32;
        let sector = self.mission.id as f32 / 35.;
        (1.0 + sector * 1.2 + wave * (0.35 + 0.2 * sector) + wave * wave * 0.03)
            * [1.0, 1.10, 1.35][p.mode]
    }
    fn wave_over(&mut self) {
        let last = self.state.plan.wave + 1 >= self.mission.waves.len();
        let payout = 60 + if self.has(4) { 35 } else { 0 };
        let p = &mut self.state.plan;
        p.wave += 1;
        if last {
            p.phase = Phase::Won;
            return;
        }
        self.state.elapsed = 0;
        self.state.cursor = 0;
        self.state.swap_cd = 0;
        self.state.strike_cd = 0;
        p.cash += payout;
        for t in p.towers.iter_mut().flatten() {
            t.cd = 0;
            t.boost = 0;
            t.jammed = false;
        }
        p.phase = Phase::Plan;
        if p.wave.is_multiple_of(3) {
            p.choices = offers(p);
            if !p.choices.is_empty() {
                p.phase = Phase::Draft;
            }
        }
    }
    pub fn stars(&self) -> usize {
        if self.state.plan.phase != Phase::Won {
            return 0;
        }
        let lost = self.state.plan.leaks;
        1 + usize::from(lost <= 4) + usize::from(lost == 0)
    }
}

fn offers(p: &Plan) -> Vec<usize> {
    let start = (p.mission * 7 + p.wave * 5 + p.mode * 3) % 15;
    (0..15)
        .map(|i| (start + i * 7 + p.wave / 3) % 15)
        .filter(|id| !p.mods.contains(id))
        .take(3)
        .collect()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Battle {
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(constructor))]
    pub fn open(id: usize, mode: usize) -> Self {
        let mut missions = campaign::campaign();
        let i = id.min(missions.len() - 1);
        Self::new(missions.swap_remove(i), mode)
    }
    pub fn map_json(&self) -> String {
        json(&self.mission)
    }
    pub fn frame(&mut self) -> String {
        let s = json(&self.state);
        self.state.events.clear();
        s
    }
    pub fn checkpoint(&self) -> String {
        if matches!(self.state.plan.phase, Phase::Plan | Phase::Draft) {
            json(&self.state.plan)
        } else {
            String::new()
        }
    }
    pub fn restore(&mut self, data: &str) -> bool {
        let Ok(p) = serde_json::from_str::<Plan>(data) else {
            return false;
        };
        if self.state.plan.ticks != 0
            || p.mission != self.mission.id
            || p.mode != self.state.plan.mode
            || p.wave >= self.mission.waves.len()
            || p.towers.len() != self.mission.pads.len()
            || p.life == 0
            || p.life > 20
            || p.cash > 1_000_000
            || p.ticks > 10_000_000
            || p.kills > 1_000_000
            || p.swaps > 1_000_000
            || p.strikes > 1_000_000
            || p.leaks > 1_000_000
            || p.mods.len() > 15
            || p.mods.iter().any(|&id| id >= 15)
            || !(p.phase == Phase::Plan && p.choices.is_empty()
                || p.phase == Phase::Draft && p.choices == offers(&p) && !p.choices.is_empty())
            || p.towers.iter().flatten().any(|t| {
                t.kind >= 6
                    || !(1..=3).contains(&t.level)
                    || t.branch > 2
                    || t.priority >= 3
                    || t.spent > 10_000
                    || t.kills > 1_000_000
                    || !t.facing.is_finite()
            })
        {
            return false;
        }
        self.state.plan = p;
        true
    }
    pub fn rating(&self) -> usize {
        self.stars()
    }
    pub fn radius(&self, index: usize) -> f32 {
        self.state
            .plan
            .towers
            .get(index)
            .and_then(Option::as_ref)
            .map_or(0., |t| self.range(t) + self.range_bonus[index])
    }
    pub fn price(&self, index: usize) -> u32 {
        self.state
            .plan
            .towers
            .get(index)
            .and_then(Option::as_ref)
            .map_or(0, |t| match t.level {
                1 => COST[t.kind],
                2 => COST[t.kind] * 3 / 2,
                _ => 0,
            })
    }
    pub fn refund(&self, index: usize) -> u32 {
        self.state
            .plan
            .towers
            .get(index)
            .and_then(Option::as_ref)
            .map_or(0, |t| {
                if self.state.plan.ticks == 0 || self.has(9) {
                    t.spent
                } else {
                    t.spent * 3 / 4
                }
            })
    }
    pub fn order(&mut self, op: &str, a: usize, b: usize, x: f32, z: f32) -> bool {
        self.act(op, a, b, [x, z])
    }
    pub fn advance(&mut self, ticks: u32) {
        for _ in 0..ticks {
            if self.state.plan.phase != Phase::Active {
                break;
            }
            self.step();
        }
    }
}

fn json(data: &impl Serialize) -> String {
    serde_json::to_string(data).expect("serializable game state")
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn atlas() -> String {
    let entries: Vec<_> = campaign::campaign()
        .into_iter()
        .map(|m| {
            (
                m.id,
                m.biome,
                m.name,
                m.brief,
                m.waves.len(),
                m.roads,
                m.pads,
            )
        })
        .collect();
    json(&(entries, COST, RANGE, &HP[..8], &SPEED[..8]))
}
