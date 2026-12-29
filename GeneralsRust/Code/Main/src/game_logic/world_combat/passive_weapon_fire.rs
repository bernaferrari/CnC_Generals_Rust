//! C++ contained passengers fire their current weapon without leaving AI_BUSY.
use crate::game_logic::object::{PassiveShot, ShotCommit, ShotContext, ShotVictim};
use super::super::*;

impl GameLogic {
    /// Acquisition and the final range check must include the same carrier bonus.
    pub(super) fn receiving_attack_range_for_slot(
        &self,
        shooter: &Object,
        slot: u8,
        base_range: f32,
    ) -> f32 {
        let bonus = self.receiving_weapon_bonus_fields_for_slot(shooter, slot).1;
        generals_sim::weapon::attack_range_with_multiplier(base_range, bonus)
    }

    /// Range depends on the rider and its bonuses, not on the candidate.
    /// Evaluate each equipped slot once per scan. A garrison or portable
    /// emplacement uses its own bonuses, ordinary riders can inherit the hull's.
    pub(super) fn passenger_attack_ranges(
        &self,
        shooter: &Object,
        inherit_transport_bonuses: bool,
    ) -> [Option<f32>; 3] {
        std::array::from_fn(|slot| {
            let slot = slot as u8;
            let weapon = shooter.armament.slot(slot)?;
            Some(if inherit_transport_bonuses {
                self.receiving_attack_range_for_slot(shooter, slot, weapon.range)
            } else {
                shooter.attack_range_for_slot_with_solo_set(slot, weapon.range, &self.rules.combat_rules.solo_weapon_bonus_set)
            })
        })
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn fire_owned_passive_weapon(
        &mut self,
        source: ObjectId,
        target: ObjectId,
        slot: u8,
        origin: Vec3,
    ) -> bool {
        self.fire_owned_passive_weapon_with_effects(
            source,
            target,
            slot,
            origin,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        ).expect("passive weapon fire")
    }

    pub(in crate::game_logic) fn fire_owned_passive_weapon_with_effects(
        &mut self,
        source: ObjectId,
        target: ObjectId,
        slot: u8,
        origin: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(victim) = self.objects.get(&target).filter(|o| o.is_alive()) else {
            return Ok(false);
        };
        let Some(shooter) = self.objects.get(&source) else {
            return Ok(false);
        };
        // A garrison can reposition a rider between acquisition and discharge.
        // Recheck the live teams, containment and victim before spending ammo.
        let allow_held = shooter.transit.contained_by.is_some();
        if allow_held && (!self.passenger_allowed_to_fire(source)
            || !self.passenger_can_target(shooter, victim))
        {
            return Ok(false);
        }
        let infantry = victim.is_kind_of(KindOf::Infantry);
        let projectile_team_id = shooter.owner_player_id
            .and_then(|player_id| self.host_default_team_id(player_id));
        let bonuses = self.receiving_weapon_bonus_fields_for_slot(shooter, slot);
        let rates = self.receiving_weapon_rates_of_fire(shooter);
        let shot = PassiveShot {
            slot,
            origin,
            damage_bonus: bonuses.0,
            pre_attack_bonus: bonuses.3,
            rates,
            allow_held,
        };
        let prepared = self.with_shot_context(
            source,
            self.timing.frame as f32 * LOGIC_FRAME_TIMESTEP,
            projectile_team_id,
            presentation_effects,
            |shooter, context| {
                shooter.prepare_passive_shot(shot, ShotVictim::Object(target), infantry, context)
            },
        );
        let Some((slot, shot)) = prepared else {
            return Ok(false);
        };
        self.deliver_and_commit_prepared_shot(source, slot, shot, presentation_effects, false)?;
        Ok(true)
    }

    /// Borrow the shooter and the world's event sinks together. The borrows end
    /// before delivery so effects can mutate the world and even replace the weapon.
    pub(in crate::game_logic) fn with_shot_context<T>(
        &mut self,
        source: ObjectId,
        current_time: f32,
        projectile_team_id: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        prepare: impl FnOnce(&mut Object, ShotContext<'_, '_, '_>) -> Option<T>,
    ) -> Option<T> {
        let shooter = self.objects.get_mut(&source)?;
        let combat = &self.rules.combat_rules;
        let context = ShotContext {
            current_time,
            logic_frame: self.timing.frame,
            sound_events: &mut self.weapons.combat_system.fire_sound_loop_events,
            attack_events: &mut self.events.attack_events,
            content: combat
                .weapon_definitions
                .as_ref()
                .map(|_| &combat.projectile_definitions),
            audio: &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            effects: &mut effects.reborrow_for_world(
                &mut self.partition_manager,
                &self.host_trigger_world,
                &self.team_factory,
            ),
            commit: ShotCommit::AfterDelivery {
                solo_set: &combat.solo_weapon_bonus_set,
                random: &self.timing.logic_random,
                projectile_team_id,
            },
        };
        prepare(shooter, context)
    }
}
