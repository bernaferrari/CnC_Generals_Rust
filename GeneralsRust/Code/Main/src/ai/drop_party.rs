//! Who goes for a crate that comes down from the sky, and when to let it go.
use super::*;
use super::general::{FIGHT, Fighter, Skill, flat};
use crate::game_logic::air_drops::{CIRCLE, Stage};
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
    pub(super) fn has(&self, id: ObjectId) -> bool { self.men.contains(&id) }
}

impl AIPlayer {
    /// Takes the men for the crate out of the army, so nobody else commands them.
    pub(super) fn contest_drop(&mut self, world: &mut GameLogic, army: &mut Vec<Fighter>, skill: &Skill) {
        let live = world.air_drops.live.as_ref().map(|d| (d.site, d.lands, matches!(d.stage, Stage::Landed { .. })));
        let now = world.frame;
        self.general.party.men.retain(|id| army.iter().any(|f| f.id == *id));
        let Some((site, lands, landed)) = live else {
            self.dismiss_party();
            self.general.party.settled = None;
            return;
        };
        if self.general.party.settled != Some(lands) { self.gather_party(world, army, skill, site, lands); }
        let party: Vec<_> = army.iter().filter(|f| self.general.party.has(f.id)).copied().collect();
        army.retain(|f| !self.general.party.has(f.id));
        if party.is_empty() { return; }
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
        let astray: Vec<_> = party.iter().filter(|f| f.idle && flat(f.at, site) > if landed { 0.6 * CIRCLE } else { 1.5 * CIRCLE })
            .map(|f| f.id).collect();
        self.order_attack_move(world, &astray, site);
    }

    fn dismiss_party(&mut self) {
        for id in std::mem::take(&mut self.general.party.men) { self.general.release(id); }
    }

    fn gather_party(&mut self, world: &mut GameLogic, army: &[Fighter], skill: &Skill, site: Vec3, lands: u32) {
        // An easy opponent leaves the crates to the player.
        if !skill.scouts { return; }
        // Whoever mills about at home, and a column that happens to pass by.
        let to_hand = |f: &Fighter| if self.general.marches_on(f.id) { flat(f.at, site) < 600. }
            else { f.idle || flat(f.at, self.base_center) < 700. };
        let mut waiting: Vec<_> = army.iter().filter(|f| f.free && !f.fighting && !f.flies && f.power > 0. && f.speed > 1.
            && !self.general.scouts(f.id) && to_hand(f)).collect();
        if waiting.len() < FEWEST { return; }
        // Whoever is there first, and nobody who would come after the feast.
        let walk = |f: &Fighter| flat(f.at, site) * 1.3 / f.speed;
        waiting.sort_by(|a, b| walk(a).total_cmp(&walk(b)).then(a.id.cmp(&b.id)));
        waiting.truncate((waiting.len() * 2 / 3).clamp(FEWEST, MOST));
        // On time, not early: those who wait there are missed at home.
        let slowest = waiting.iter().map(|f| walk(f)).fold(0f32, f32::max);
        if (lands.saturating_sub(world.frame)) as f32 > (slowest + 4.) * 30. { return; }
        let strength: f32 = waiting.iter().map(|f| f.power).sum();
        if strength < skill.odds * self.general.threat(site, FIGHT, world.frame) { return; }
        let ids: Vec<_> = waiting.iter().map(|f| f.id).collect();
        for id in &ids { self.general.release(*id); }
        self.general.party = DropParty { men: ids.iter().copied().collect(), settled: Some(lands) };
        self.order_attack_move(world, &ids, site);
    }
}
