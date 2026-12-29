//! C++ contained passengers fire their current weapon without leaving AI_BUSY.
use super::super::*;

impl GameLogic {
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
                let bonus = self.receiving_weapon_bonus_fields_for_slot(shooter, slot).1;
                generals_sim::weapon::attack_range_with_multiplier(weapon.range, bonus)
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
        let Some(shooter) = self.objects.get_mut(&source) else {
            return Ok(false);
        };
        let Some((slot, shot)) = shooter.prepare_passive_weapon_shot_with_operation_and_solo_set(
            slot,
            target,
            self.timing.frame as f32 * LOGIC_FRAME_TIMESTEP,
            infantry,
            self.timing.frame,
            origin,
            &mut self.weapons.combat_system.fire_sound_loop_events,
            &mut self.events.attack_events,
            self.rules.combat_rules.weapon_definitions
                .as_ref()
                .map(|_| &self.rules.combat_rules.projectile_definitions),
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.timing.frame,
            &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            &self.rules.combat_rules.solo_weapon_bonus_set,
            bonuses.0,
            bonuses.3,
            rates,
            &self.timing.logic_random,
            projectile_team_id,
            allow_held,
        ) else {
            return Ok(false);
        };
        self.deliver_and_commit_prepared_shot(source, slot, shot, presentation_effects, false)?;
        Ok(true)
    }
}
