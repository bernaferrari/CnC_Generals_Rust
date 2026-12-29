//! Who has an order and gets nowhere with it: neither moving nor shooting.

use crate::game_logic::{AIState, GameLogic, KindOf, Object};
use glam::Vec3;
use std::collections::BTreeMap;
use std::fmt::Write;

/// Seconds without moving or shooting that count as a stall.
const PATIENCE: u32 = 20;

struct Spell { at: Vec3, shot: f32, since: u32, told: bool }

/// Every spell of standing still, and how many outlasted [`PATIENCE`].
#[derive(Default)]
pub(crate) struct Stalls { spells: BTreeMap<u32, Spell>, pub count: u32, pub seconds: u32 }

fn has_somewhere_to_be(world: &GameLogic, o: &Object) -> bool {
    if !o.is_alive() || !o.is_mobile() || o.is_contained() || o.is_disabled() || o.is_kind_of(KindOf::Projectile) || o.is_kind_of(KindOf::Aircraft) {
        return false;
    }
    match o.ai_state() {
        AIState::Moving | AIState::AttackMoving => true,
        AIState::Attacking => o.targeting.target.is_some_and(|id| world.host_object(id).is_some_and(Object::is_alive)),
        _ => false,
    }
}

fn last_shot(o: &Object) -> f32 {
    (0..3).filter_map(|slot| o.armament.slot(slot)).map(|w| w.last_fire_time).fold(0., f32::max)
}

impl Stalls {
    /// Look once a second. Writes a line when a stall begins and when it ends.
    pub fn look(&mut self, world: &GameLogic, tag: &str, report: &mut String) {
        let now = world.timing.frame;
        let mut spells = std::mem::take(&mut self.spells);
        for o in world.host_objects().registered_values() {
            let (at, shot) = (o.get_position(), last_shot(o));
            let old = spells.remove(&o.id.0);
            if !has_somewhere_to_be(world, o) { self.end(o.id.0, old, now, tag, report); continue; }
            let Some(mut spell) = old.filter(|s| s.at.distance(at) < 6. && s.shot == shot) else {
                self.spells.insert(o.id.0, Spell { at, shot, since: now, told: false });
                continue;
            };
            if !spell.told && now - spell.since >= PATIENCE * 30 {
                spell.told = true;
                self.count += 1;
                let _ = writeln!(report, "{tag} stall {}", describe(world, o));
            }
            self.spells.insert(o.id.0, spell);
        }
        for (id, spell) in spells { self.end(id, Some(spell), now, tag, report); }
    }

    fn end(&mut self, id: u32, spell: Option<Spell>, now: u32, tag: &str, report: &mut String) {
        if let Some(spell) = spell.filter(|s| s.told) {
            let spent = (now - spell.since) / 30;
            self.seconds += spent;
            let _ = writeln!(report, "{tag} #{id} stood for {spent}s");
        }
    }

    /// Everybody still standing when the match ends.
    pub fn finish(&mut self, world: &GameLogic, tag: &str, report: &mut String) {
        for (id, spell) in std::mem::take(&mut self.spells) {
            if !spell.told { continue; }
            let spent = (world.timing.frame - spell.since) / 30;
            self.seconds += spent;
            let _ = writeln!(report, "{tag} #{id} never moved again, {spent}s");
        }
    }
}

pub(crate) fn describe(world: &GameLogic, o: &Object) -> String {
    let mut s = format!("at {}s: {} #{} {:?}/{:?} at {:.0},{:.0} path {} next {:?} to {:?} waits {} queued {} blocked {} {} {} still {} speed {:.1} moving {} retry {} loco {:?} yields {}",
        world.timing.frame / 30, o.identity.template_name, o.id.0, o.ai_state(), o.attack_substate(), o.get_position().x, o.get_position().z,
        o.movement.path.len(), o.movement.current_path_position().map(|p| (p.x as i32, p.z as i32)), o.motion.navigation.requested_destination.map(|p| (p.x as i32, p.z as i32)),
        o.motion.navigation.waiting_for_path, o.motion.navigation.queue_for_path_frame, o.motion.blocking.is_blocked, o.motion.blocking.is_blocked_and_stuck, o.motion.blocking.num_frames_blocked, o.motion.blocking.standstill.1,
        o.physical_velocity().length(), o.status.moving, o.motion.blocking.retry_path, o.motion.locomotor.locomotor_goal_type, o.motion.movement_yield.is_moving_away());
    if let Some(v) = o.targeting.target.and_then(|id| world.host_object(id)) {
        let p = v.get_position();
        let slot = o.armament.selected_slot().unwrap_or(0);
        let _ = write!(s, " | on {} #{} at {:.0},{:.0} centre {:.0} edge {:.0} range {:.0} in {} view blocked {} aims {} fires {} turret {:?} {:.0} on {:?} enabled {} yaw to it {:.0} unpacked {:?} loaded at {:?}", v.identity.template_name, v.id.0, p.x, p.z,
            o.distance_to_pos(p), o.distance_to_object(v), o.armament.slot(slot).map_or(0., |w| w.range), o.is_within_attack_range_for_slot(slot, v),
            world.attack_view_blocked(o.id, Some(v.id), p), o.status.is_aiming_weapon, o.status.is_firing_weapon,
            o.turrets.turret_ai.turret_substate, o.turrets.turret_ai.turret_angle_deg, o.turrets.turret_ai.turret_target_id.map(|id| id.0), o.turrets.turret_ai.turret_enabled, -o.relative_angle_2d_to(p).to_degrees(),
            o.squad.deploy_style.as_ref().map(|d| d.state), o.armament.slot(slot).map(|w| w.next_fire_frame));
    }
    let mut near: Vec<_> = world.host_objects().registered_values()
        .filter(|n| n.id != o.id && n.is_alive() && !n.is_contained())
        .map(|n| (n.get_position().distance(o.get_position()) as u32, n.identity.template_name.as_str(), n.id.0)).filter(|n| n.0 < 60).collect();
    near.sort_unstable();
    let _ = write!(s, " near {:?}", &near[..near.len().min(3)]);
    s
}
