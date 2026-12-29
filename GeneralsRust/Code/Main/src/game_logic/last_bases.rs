//! Nobody hides the last few buildings. Once a player has next to no base and
//! no army left the match is decided, and hunting one shed across the map is
//! not a game: what still stands shows through the fog and pulses on the radar.
use super::{GameLogic, KindOf, Object, ObjectId};
use game_engine::common::game_common::Relationship;
use game_engine::common::system::radar::RadarEventType;
use glam::Vec3;
use std::collections::BTreeMap;

const REVIEW: u32 = 30;
/// Everybody is small at the start.
const GRACE: u32 = 5 * 60 * 30;
/// Fewer buildings than this, and fewer fighters, and the base is laid open.
const BUILDINGS: usize = 5;
const FIGHTERS: usize = 6;
/// With this much he is back in the match and has his fog again.
const REBUILT: usize = 7;
const RALLIED: usize = 14;
const PULSE: u32 = 4 * 30;
const PULSES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Cornered {
    pub(crate) since: u32,
    pub(crate) buildings: usize,
    /// One of the places that gave him away, for the camera.
    pub(crate) at: Vec3,
    /// Not a building left: the stragglers show instead.
    stragglers: bool,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct LastBases {
    cornered: BTreeMap<u32, Cornered>,
}

impl LastBases {
    pub(crate) fn cornered(&self) -> impl Iterator<Item = (u32, Cornered)> + '_ {
        self.cornered.iter().map(|(&player, &c)| (player, c))
    }

    /// How far around this object everybody sees, beyond what its kind reveals.
    pub(in crate::game_logic) fn reveals(&self, o: &Object) -> f32 {
        if self.cornered.is_empty() || !shows(o, &self.cornered) { return 0.; }
        o.thing().geometry.radius + 60.
    }
}

fn shows(o: &Object, cornered: &BTreeMap<u32, Cornered>) -> bool {
    o.owner_player_id.and_then(|owner| cornered.get(&owner))
        .is_some_and(|c| o.is_kind_of(KindOf::Structure) || (c.stragglers && counts_as_unit(o)))
}

fn counts_as_unit(o: &Object) -> bool {
    o.is_mobile() && !o.is_kind_of(KindOf::Projectile) && !o.is_kind_of(KindOf::Mine)
}

#[derive(Clone, Copy, Default)]
struct Count { buildings: usize, fighters: usize, units: usize, at: Vec3 }

impl GameLogic {
    /// Whoever takes part in this match and is not beaten yet, by number.
    pub(in crate::game_logic) fn contenders(&self) -> Vec<u32> {
        let mut ids: Vec<_> = self.get_players().iter()
            .filter(|(_, p)| p.is_alive && !p.is_observer && !p.is_reserved_neutral() && !p.is_replay_observer()
                && p.team != super::Team::Neutral)
            .map(|(&id, _)| id).collect();
        ids.sort_unstable();
        ids
    }

    pub(in crate::game_logic) fn update_last_bases(&mut self) {
        if !self.timing.frame.is_multiple_of(REVIEW) {
            return;
        }
        if !self.skirmish_rules().extras.reveal_last_bases || self.timing.frame < GRACE {
            if !self.logistics.field_operations.last_bases.cornered.is_empty() {
                self.logistics.field_operations.last_bases.cornered.clear();
                self.look_afresh();
            }
            return;
        }
        let mut counts: BTreeMap<u32, Count> = self.contenders().into_iter().map(|id| (id, Count::default())).collect();
        for o in self.objects.registered_values() {
            let Some(count) = o.owner_player_id.and_then(|id| counts.get_mut(&id)) else { continue };
            if !o.is_alive() { continue; }
            if o.is_kind_of(KindOf::Structure) {
                if !o.is_kind_of(KindOf::MpCountForVictory) { continue; }
                if count.buildings == 0 { count.at = o.get_position(); }
                count.buildings += 1;
            } else if counts_as_unit(o) {
                if count.buildings + count.units == 0 { count.at = o.get_position(); }
                count.units += 1;
                count.fighters += usize::from(o.can_attack() && !o.is_kind_of(KindOf::Dozer) && !o.is_kind_of(KindOf::Harvester));
            }
        }
        let before = self.logistics.field_operations.last_bases.cornered.clone();
        let mut now = BTreeMap::new();
        for (id, count) in counts {
            let was = before.get(&id);
            let few = if was.is_some() { count.buildings < REBUILT && count.fighters < RALLIED }
                else { count.buildings < BUILDINGS && count.fighters < FIGHTERS };
            if !few || count.buildings + count.units == 0 { continue; }
            now.insert(id, Cornered {
                since: was.map_or(self.timing.frame, |c| c.since),
                buildings: count.buildings, at: count.at, stragglers: count.buildings == 0,
            });
        }
        let changed = now.len() != before.len()
            || now.iter().any(|(id, c)| before.get(id).is_none_or(|b| b.stragglers != c.stragglers));
        self.logistics.field_operations.last_bases.cornered = now;
        // Buildings asleep are only looked at again after a full pass.
        if changed { self.look_afresh(); }
        if self.logistics.field_operations.last_bases.cornered.is_empty() { return; }

        let mut exposed: Vec<(ObjectId, u32, Vec3, bool)> = self.objects.registered()
            .filter(|(_, o)| o.is_alive() && !o.is_contained() && shows(o, &self.logistics.field_operations.last_bases.cornered))
            .filter_map(|(&id, o)| Some((id, o.owner_player_id?, o.get_position(), o.status.stealthed))).collect();
        exposed.sort_unstable_by_key(|e| e.0);
        for &(id, _, _, hidden) in &exposed {
            if hidden { self.mark_stealth_detected(id, 2 * REVIEW); }
        }
        if let Some(viewer) = self.local_player_id() {
            let watches = self.get_player(viewer).is_none_or(|p| p.is_observer);
            if self.timing.frame.is_multiple_of(PULSE) {
                let seen: Vec<_> = exposed.iter()
                    .filter(|e| watches || self.player_relationship(viewer, e.1) == Relationship::Enemies)
                    .map(|e| e.2).take(PULSES).collect();
                for at in seen { self.host_create_radar_event_for(at, RadarEventType::BeaconPulse, 3.); }
            }
        }
    }
}

#[cfg(test)]
#[path = "last_bases_tests.rs"]
mod tests;
