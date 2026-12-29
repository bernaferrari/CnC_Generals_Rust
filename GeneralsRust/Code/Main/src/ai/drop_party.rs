//! Who goes for a crate that comes down from the sky, and when to let it go.
use super::*;
use super::general::{FIGHT, Fighter, Skill, fighter, flat};
use crate::game_logic::air_drops::{CIRCLE, DropRoutes, Stage};
use std::collections::BTreeSet;

const FEWEST: usize = 2;
const MOST: usize = 10;

/// The men he sent for the crate, and which crate that was.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct DropParty {
    men: BTreeSet<ObjectId>,
    /// Decided for this one, for better or worse: it is not tried twice.
    settled: Option<u32>,
}

impl DropParty {
    pub(super) fn valid(&self, force: &BTreeSet<ObjectId>) -> bool {
        self.men.len() <= MOST && (self.settled.is_some() || self.men.is_empty())
            && self.men.is_disjoint(force)
    }

    pub(super) fn has(&self, id: ObjectId) -> bool { self.men.contains(&id) }
}

impl AIPlayer {
    /// Abandon an expired route before issuing new orders. Otherwise an escort
    /// already on the march keeps chasing the empty landing site for minutes.
    pub(super) fn recall_finished_party(&mut self, world: &mut GameLogic, army: &mut [Fighter]) {
        let Some(lands) = self.general.party.settled else { return };
        if world.logistics.field_operations.air_drops.live.as_ref().is_some_and(|d| d.lands == lands) { return; }
        let mut returning = Vec::new();
        for f in army.iter_mut().filter(|f| self.general.party.has(f.id)) {
            if f.can_depart() && !f.fighting {
                returning.push(f.id);
                f.free = false;
            }
        }
        self.dismiss_party();
        self.general.party.settled = None;
        if !returning.is_empty() {
            let area = self.assembly_area(world);
            self.rally_reserves(world, &returning, area);
        }
    }

    /// Takes the men for the crate out of the army, so nobody else commands them.
    pub(super) fn contest_drop(&mut self, world: &mut GameLogic, army: &mut Vec<Fighter>, skill: &Skill) {
        let live = world.logistics.field_operations.air_drops.live.as_ref().map(|d| (d.site, d.lands, matches!(d.stage, Stage::Landed { .. })));
        let now = world.timing.frame;
        let Some((site, lands, landed)) = live else { return };
        if self.general.party.settled != Some(lands) {
            self.gather_party(world, army, skill, site, lands);
            if !self.general.party.men.is_empty() {
                army.retain(|f| !self.general.party.has(f.id));
            }
            // Gather has already sent the party. The muster still shows their
            // old idle state, so checking for stragglers now would send them twice.
            return;
        }
        let mut party = Vec::with_capacity(self.general.party.men.len());
        self.general.party.men.retain(|&id| {
            let Some(f) = fighter(army, id).filter(|f| f.can_depart()) else { return false };
            party.push(*f);
            true
        });
        if party.is_empty() { return; }
        army.retain(|f| !self.general.party.has(f.id));
        let ours: f32 = party.iter().map(|f| f.power).sum();
        let theirs = self.general.in_sight(site, FIGHT, now).0;
        // Crates are not worth an army.
        if theirs > skill.nerve * ours || party.len() < 2 && theirs > 0. {
            let ids: Vec<_> = party.iter().map(|f| f.id).collect();
            let area = self.assembly_area(world);
            self.order_move(world, &ids, area);
            self.dismiss_party();
            return;
        }
        // Inside the circle, and back into it after a chase.
        let radius = if landed { 0.6 * CIRCLE } else { 1.5 * CIRCLE };
        let astray: Vec<_> = party.iter().filter(|f| f.idle && flat(f.at, site) > radius)
            .map(|f| f.id).collect();
        self.order_attack_move(world, &astray, site);
    }

    fn dismiss_party(&mut self) {
        for id in std::mem::take(&mut self.general.party.men) { self.general.release(id); }
    }

    fn gather_party(&mut self, world: &mut GameLogic, army: &[Fighter], skill: &Skill, site: Vec3, lands: u32) {
        // An easy opponent leaves the crates to the player.
        if !skill.scouts { return; }
        // Straight-line time is only a lower bound. Process the most
        // promising units first so a large army seldom needs more than ten
        // real route probes. Break ties consistently across save and restore.
        let mut candidates = Vec::new();
        for f in army {
            if f.fighting || f.power <= 0. || f.speed <= 1. || self.general.scouts(f.id) || !f.can_depart() {
                continue;
            }
            let distance = flat(f.at, site);
            if self.general.marches_on(f.id) {
                if distance >= 600. { continue; }
            } else if !f.idle && flat(f.at, self.base_center) >= 700. {
                continue;
            }
            candidates.push((distance / f.speed, f));
        }
        if candidates.len() < FEWEST { return; }
        candidates.sort_unstable_by(|(a, x), (b, y)| a.total_cmp(b).then(x.id.cmp(&y.id)));
        let limit = (candidates.len() * 2 / 3).clamp(FEWEST, MOST);
        let mut waiting: Vec<(f32, &Fighter)> = Vec::with_capacity(limit);
        let mut routes = DropRoutes::new();
        for (earliest, f) in candidates {
            if waiting.len() == limit {
                let (slowest, last) = waiting[limit - 1];
                if (earliest, f.id) >= (slowest, last.id) { break; }
            }
            let Some(distance) = routes.distance(world, f.at, site) else { continue };
            if self.general.marches_on(f.id) && distance >= 600. { continue; }
            let walk = distance / f.speed;
            let at = waiting.partition_point(|&(time, other)| (time, other.id) < (walk, f.id));
            if at == limit { continue; }
            if waiting.len() == limit { waiting.pop(); }
            waiting.insert(at, (walk, f));
        }
        if waiting.len() < FEWEST { return; }
        // On time, not early: those who wait there are missed at home.
        let Some(&(slowest, _)) = waiting.last() else { return };
        if (lands.saturating_sub(world.timing.frame)) as f32 > (slowest + 4.) * 30. { return; }
        let strength: f32 = waiting.iter().map(|(_, f)| f.power).sum();
        if strength < skill.odds * self.general.threat(site, FIGHT, world.timing.frame) { return; }
        let ids: Vec<_> = waiting.iter().map(|(_, f)| f.id).collect();
        for id in &ids { self.general.release(*id); }
        self.general.party = DropParty { men: ids.iter().copied().collect(), settled: Some(lands) };
        self.order_attack_move(world, &ids, site);
    }
}
