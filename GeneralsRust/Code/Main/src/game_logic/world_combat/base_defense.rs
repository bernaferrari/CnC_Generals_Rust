//! Stationary defense engagement. Aim advances during reload, but only a ready
//! shot may recruit helpers or advance the continuous-fire tracker.

use super::super::*;
use crate::game_logic::{
    ActorHandle, ScriptPresentationEffects, host_base_defense as defense, weapon_bootstrap,
};
use generals_sim::GameLogicResult;

#[derive(Clone, Copy, PartialEq)]
enum Battery {
    Patriot,
    Gattling,
    SpawnHive,
    Single,
}

impl Battery {
    fn identify(actor: &Object) -> Self {
        if actor.is_kind_of(KindOf::SpawnsAreTheWeapons) {
            Self::SpawnHive
        } else if defense::authors_patriot_weapon_set(actor) {
            Self::Patriot
        } else if defense::is_authored_gattling_building(actor.weapon_name_for_slot(0)) {
            Self::Gattling
        } else {
            Self::Single
        }
    }

    fn air_slot(self) -> Option<u8> {
        match self {
            // Patriot secondary is reserved for assistance.
            Self::Patriot => Some(defense::PATRIOT_AIR_WEAPON_SLOT),
            Self::Gattling | Self::SpawnHive => Some(1),
            Self::Single => None,
        }
    }
}

struct DefenseShot {
    source: ActorHandle,
    target: ActorHandle,
    battery: Battery,
    slot: u8,
    airborne: bool,
    turret: bool,
    origin: glam::Vec3,
}

impl DefenseShot {
    fn acquire(world: &GameLogic, id: ObjectId) -> Option<Self> {
        let actor = world.objects.get(&id)?;
        if !actor.is_alive()
            || !actor.is_constructed()
            || actor.armament.weapon.is_none()
            || !actor.can_attack()
        {
            return None;
        }
        let battery = Battery::identify(actor);
        if battery == Battery::SpawnHive
            && !actor
                .life
                .spawn_behavior
                .child_births()
                .into_iter()
                .any(|(child_id, birth)| {
                    world.objects.get(&child_id).is_some_and(|child| {
                        actor.spawn_behavior_child_birth_matches(child_id, &birth, child)
                            && child.is_alive()
                            && !child.status.destroyed
                            && !child.status.effectively_dead
                    })
                })
        {
            return None;
        }
        let (target, airborne) = super::auto_fire::closest_enemy(world, actor, battery.air_slot())?;
        let firing = &actor.armament.firing;
        let slot = if firing.weapon_lock_type != WeaponLockType::NotLocked {
            firing.weapon_lock_slot
        } else if airborne {
            battery.air_slot().unwrap_or(0)
        } else {
            0
        };
        Some(Self {
            source: world.objects.handle(id)?,
            target: world.objects.handle(target)?,
            battery,
            slot,
            airborne,
            turret: actor.turrets.turret_ai.turret_enabled,
            origin: actor.get_position(),
        })
    }

    fn aim(
        &self,
        world: &mut GameLogic,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let Some(actor) = world.objects.resolve_mut(&self.source) else {
            return Ok(false);
        };
        // Turret pitch, sweep and range depend on the selected slot.
        if self.battery.air_slot().is_some() {
            actor.set_active_weapon_slot(self.slot);
        }
        let frame = world.timing.frame;
        let ready = actor.armament.slot(self.slot).is_some_and(|weapon| {
            if weapon.frame_clock_active {
                Object::weapon_ready_at_frame(weapon, frame)
            } else {
                Object::weapon_ready(weapon, frame as f32 * LOGIC_FRAME_TIMESTEP)
            }
        });
        if self.turret {
            world.set_turret_target_object(self.source.id(), Some(self.target.id()), false);
            let aim = world.tick_turret_aim_with_effects(self.source.id(), 1.0, effects)?;
            if !matches!(aim, AttackAimResult::Success) {
                return Ok(false);
            }
        }
        Ok(ready)
    }

    fn misses(&self, world: &GameLogic, victim: &Object) -> bool {
        if self.battery != Battery::Patriot || self.airborne || !victim.is_kind_of(KindOf::Infantry)
        {
            return false;
        }
        let radius = if victim.display.selection_radius > 0.0 {
            victim.display.selection_radius
        } else {
            weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS
        };
        let draw = weapon_bootstrap::scatter_shot_draw_logic(&world.timing.logic_random);
        defense::patriot_scatter_misses_infantry(true, draw, radius)
    }

    /// Only legacy hitscan weapons use this path. A projectile or spawn-owned
    /// weapon without a native rule must never turn into instant host damage.
    fn fire_hitscan(
        &self,
        world: &mut GameLogic,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let (Some(actor), Some(victim)) = (
            world.objects.resolve(&self.source),
            world.objects.resolve(&self.target),
        ) else {
            return Ok(false);
        };
        if self.battery == Battery::SpawnHive
            || defense::authors_projectile_patriot_weapon_set(actor)
            || defense::is_supw_patriot_template(&actor.identity.template_name)
        {
            return Ok(false);
        }
        let Some(weapon) = actor
            .armament
            .slot(self.slot)
            .filter(|weapon| weapon.damage > 0.0)
        else {
            return Ok(false);
        };
        let team = actor.team;
        let source = self.source.id();
        let target = self.target.id();
        let destroyed = if self.misses(world, victim) {
            false
        } else {
            let weapon = weapon.clone();
            world
                .auto_fire_apply_damage_with_effects(
                    source,
                    target,
                    weapon.damage,
                    self.origin,
                    Some(&weapon),
                    self.slot,
                    effects,
                )?
                .0
        };
        let Some(actor) = world.objects.resolve_mut(&self.source) else {
            return Ok(false);
        };
        let _ = actor.capture_pending_weapon_visual_dispatch(
            self.slot,
            world.timing.frame,
            Some(target),
            None,
        );
        if let Some(weapon) = actor.armament.slot_mut(self.slot) {
            Object::consume_ammo_on_fire(weapon, world.timing.frame as f32 * LOGIC_FRAME_TIMESTEP);
        }
        if world.objects.resolve(&self.target).is_some() {
            super::auto_fire::track(world, source, target, effects);
        }
        if destroyed {
            world.stop_attack_decision_aware(source);
        }
        if self.turret {
            world.notify_turret_fired(source);
        }
        // A miss is still one discharge, including barrel and reload updates.
        let _ = world.record_accepted_weapon_discharge_with_effects(source, self.slot, effects);
        if destroyed
            && world.objects.resolve(&self.source).is_some()
            && world.objects.resolve(&self.target).is_some()
        {
            world.award_score_the_kill_experience_with_effects_and_interpreter(
                source, target, None, effects,
            )?;
            if world.objects.resolve(&self.target).is_some() {
                world.mark_object_for_destruction_with_effects(target, Some(team), effects)?;
            }
        }
        Ok(true)
    }

    fn hitscan_feedback(&self, world: &mut GameLogic) {
        let Some(actor) = world.objects.resolve(&self.source) else {
            return;
        };
        use crate::game_logic::host_tunnel_network::{
            TUNNEL_NETWORK_GUN_AUDIO, is_tunnel_network_template,
        };
        let source = self.source.id();
        let muzzle = actor.get_position();
        let impact = world
            .objects
            .resolve(&self.target)
            .map(|target| target.get_position());
        let _ = world.weapons.combat_particles.spawn_weapon_fire_fx(
            muzzle,
            impact,
            world.timing.frame,
            source,
            Some(self.target.id()),
        );
        let tunnel = is_tunnel_network_template(&actor.identity.template_name);
        let sound = match self.battery {
            Battery::Gattling => Some(defense::GATTLING_BUILDING_FIRE_AUDIO.to_owned()),
            Battery::Patriot if defense::authors_laser_patriot_weapon_set(actor) => {
                Some(defense::LAZR_PATRIOT_FIRE_AUDIO.to_owned())
            }
            Battery::Patriot => Some(defense::PATRIOT_FIRE_AUDIO.to_owned()),
            _ if tunnel => Some(TUNNEL_NETWORK_GUN_AUDIO.to_owned()),
            _ => actor
                .weapon_name_for_slot(self.slot)
                .map(weapon_bootstrap::host_fire_sound_for_weapon_name)
                .filter(|sound| !sound.is_empty()),
        };
        if let Some(sound) = sound {
            world.queue_audio_event(
                AudioEventRequest::new(sound.as_str())
                    .with_object(source)
                    .with_position(muzzle)
                    .with_priority(160),
            );
        }
        if tunnel {
            world
                .economy
                .infrastructure
                .tunnel_network
                .record_gun_fire(true);
        }
    }
}

impl GameLogic {
    #[cfg(test)]
    pub(in super::super) fn try_base_defense_fire(&mut self, id: ObjectId) {
        self.try_base_defense_fire_with_effects(id, &mut ScriptPresentationEffects::default())
            .expect("valid explicit standalone defense fixture");
    }

    pub(in super::super) fn try_base_defense_fire_with_effects(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Some(shot) = DefenseShot::acquire(self, id) else {
            return Ok(());
        };
        if !shot.aim(self, effects)? || self.objects.resolve(&shot.target).is_none() {
            return Ok(());
        }
        let Some(actor) = self.objects.resolve(&shot.source) else {
            return Ok(());
        };
        let target = shot.target.id();
        let native = actor
            .borrow_selected_native_weapon_rule(shot.slot)
            .is_some();
        if native {
            // Weapon.cpp:2476-2478 requests help before delivering a killing
            // shot. Only an authored rule carries RequestAssistRange.
            if shot.battery == Battery::Patriot
                && actor.armament.firing.weapon_lock_type != WeaponLockType::LockedTemporarily
            {
                self.process_patriot_assist_request_with_effects(id, target, shot.slot, effects)?;
            }
            if self.objects.resolve(&shot.source).is_none()
                || self.objects.resolve(&shot.target).is_none()
                || !self.fire_owned_passive_weapon_with_effects(
                    id,
                    target,
                    shot.slot,
                    shot.origin,
                    effects,
                )?
            {
                return Ok(());
            }
            if shot.turret && self.objects.resolve(&shot.source).is_some() {
                self.notify_turret_fired(id);
            }
        } else if !shot.fire_hitscan(self, effects)? {
            return Ok(());
        }
        let Some(source) = self.objects.resolve(&shot.source) else {
            return Ok(());
        };
        if shot.battery == Battery::Gattling && (!native || source.uses_legacy_gattling_tracker()) {
            self.advance_gattling_building_continuous_fire(id, Some(target), shot.slot);
        }
        if !native {
            shot.hitscan_feedback(self);
        }
        #[cfg(test)]
        {
            let counters = &mut self.observations.combat;
            counters.base_defense_fires = counters.base_defense_fires.saturating_add(1);
            if shot.battery == Battery::Patriot {
                let aa = if native {
                    shot.airborne
                } else {
                    shot.slot == defense::PATRIOT_AIR_WEAPON_SLOT
                };
                let count = if aa {
                    &mut counters.patriot_aa_fires
                } else {
                    &mut counters.patriot_ground_fires
                };
                *count = count.saturating_add(1);
            }
        }
        Ok(())
    }
}
