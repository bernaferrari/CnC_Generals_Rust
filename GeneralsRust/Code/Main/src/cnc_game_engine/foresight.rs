//! Shows on the ground, before the click, what it would set off. The answers
//! come from the match itself; this only picks the question from the pointer.
use super::CnCGameEngine;
use crate::game_logic::foresight::{Brings, Fall};
use crate::game_logic::ObjectId;
use crate::game_logic::plight::Plight;
use crate::presentation_frame::waypoint_overlay::{WaypointOverlayPath, WaypointPathStyle};
use glam::{Vec3, Vec3Swizzles};

const FALLS: [u8; 3] = [255, 122, 36];
const BURNS: [u8; 3] = [255, 92, 20];
const DRIFTS: [u8; 3] = [140, 230, 60];
const BLOWS: [u8; 3] = [120, 200, 255];

/// Words beside the pointer, and whether they are a warning.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Told {
    pub(super) words: String,
    pub(super) warns: bool,
}

/// The last answer per unit. It outlives the moment by a second, so a badge
/// never blinks when a man wavers on the edge of a cloud.
#[derive(Default)]
pub(super) struct Plights {
    asked: u32,
    pub(super) of: std::collections::BTreeMap<ObjectId, (Plight, u32)>,
}

impl Plights {
    const LASTS: u32 = 36;

    fn note(&mut self, now: u32, seen: Vec<(ObjectId, Plight)>) {
        self.asked = now;
        // An older match, or a load from one.
        self.of.retain(|_, (_, until)| *until > now && *until <= now + Self::LASTS);
        for (id, plight) in seen {
            let held = self.of.entry(id).or_insert((plight, now + Self::LASTS));
            // Worse news at once. Better news once the bad has passed.
            if plight >= held.0 { *held = (plight, now + Self::LASTS); }
        }
    }
}

fn told(what: &str, foes: usize, friends: usize) -> Told {
    let mut words = what.to_owned();
    match foes { 0 => {}, 1 => words += " · onto 1 enemy", n => words += &format!(" · onto {n} enemies") }
    match friends { 0 => {}, 1 => words += " · 1 of yours in the way", n => words += &format!(" · {n} of yours in the way") }
    Told { words, warns: friends > 0 }
}

impl CnCGameEngine {
    /// Ask how everybody fares, five times a second. Only while the match is here.
    pub(super) fn note_plights(&self) {
        let now = self.game_logic.timing.frame;
        let mut plights = self.orders.plights.borrow_mut();
        if now.abs_diff(plights.asked) >= 6 { plights.note(now, self.game_logic.plights()); }
    }

    /// Lanes on the ground for what the pointer is about to do. Leaves the
    /// words for the pointer behind.
    pub(super) fn foresight_paths(&self) -> Vec<WaypointOverlayPath> {
        let Some((lanes, colour, told)) = self.foresee() else {
            self.orders.told.take();
            return Vec::new();
        };
        self.orders.told.replace(Some(told));
        lanes.iter().map(|lane| self.lane(lane, colour)).collect()
    }

    fn foresee(&self) -> Option<(Vec<Fall>, [u8; 3], Told)> {
        if !self.pointer.mouse_cursor_seen || self.host_is_selecting() { return None; }
        let units = self.ui_selected_ids(self.current_player_id);
        if units.is_empty() { return None; }
        let world = &self.game_logic;
        let at = self.pointer.mouse_world_position;
        let cursor = self.pointer.last_context_cursor?;
        let strikes = matches!(cursor, "AttackObj" | "ForceAttackObj" | "ForceAttackGround" | "OutRange");
        if strikes {
            let target = self.find_object_at_cursor(true).filter(|_| cursor != "ForceAttackGround");
            // Poison brings nothing down.
            let pushes = units.iter().any(|id| world.brings(&[*id]) != Some(Brings::Gas));
            if let Some(fall) = target.filter(|_| pushes).and_then(|id| world.foresee_fall(id, &units)) {
                let (foes, friends) = self.caught(&fall, target);
                return Some((vec![fall], FALLS, told("Falls this way", foes, friends)));
            }
            let place = target.and_then(|id| self.presentation_ro(id)).map_or(at, |o| o.position);
            let brings = world.brings(&units)?;
            let lane = world.foresee_drift(place.xz(), brings)?;
            let (foes, friends) = self.caught(&lane, target);
            let (colour, what) = match brings {
                Brings::Fire => (BURNS, "Fire runs with the wind"),
                Brings::Gas => (DRIFTS, "Gas drifts with the wind"),
            };
            return Some((vec![lane], colour, told(what, foes, friends)));
        }
        if !matches!(cursor, "Move" | "AttackMove" | "Waypoint") { return None; }
        let lanes = world.foresee_wash(&units, at.xz());
        if lanes.is_empty() { return None; }
        let friends = self.last_presentation_frame.as_ref().map_or(0, |frame| frame.objects.iter()
            .filter(|o| o.is_mobile && !o.destroyed && !units.contains(&o.id) && frame.is_owned_by_local(o)
                && lanes.iter().any(|l| l.holds(o.position.xz(), 0.))).count());
        Some((lanes, BLOWS, told("Rotors blow the gas away", 0, friends)))
    }

    /// Seen enemies and own units in a lane. Nothing the player cannot see.
    fn caught(&self, lane: &Fall, target: Option<ObjectId>) -> (usize, usize) {
        let Some(frame) = self.last_presentation_frame.as_ref() else { return (0, 0) };
        let mut found = (0, 0);
        for o in &frame.objects {
            if o.destroyed || o.health_current <= 0. || Some(o.id) == target || o.orders.airborne_target
                || o.occupants.contained_by.is_some() || !(o.is_mobile || o.is_structure)
                || !lane.holds(o.position.xz(), o.bounds.selection_radius) { continue; }
            if frame.is_enemy_of_local(o) && frame.target_hint(o.id).is_some() { found.0 += 1; }
            else if frame.is_owned_by_local(o) { found.1 += 1; }
        }
        found
    }

    fn lane(&self, lane: &Fall, colour: [u8; 3]) -> WaypointOverlayPath {
        let mut goals: Vec<Vec3> = lane.outline().into_iter().map(|p| {
            let p = Vec3::new(p.x, 0., p.y);
            p.with_y(self.sample_presentation_height_under(p) + 1.)
        }).collect();
        let origin = goals[0];
        goals.remove(0);
        goals.push(origin);
        WaypointOverlayPath { origin, goals, style: WaypointPathStyle::Foresight(colour) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_badge_outlives_a_moment_and_bad_news_goes_first() {
        let (mut plights, id) = (Plights::default(), ObjectId(7));
        plights.note(10, vec![(id, Plight::InCover)]);
        plights.note(16, vec![(id, Plight::Choking)]);
        plights.note(22, vec![(id, Plight::InCover)]);
        assert_eq!(plights.of[&id].0, Plight::Choking);
        plights.note(60, vec![]);
        assert!(plights.of.is_empty());
    }
}
