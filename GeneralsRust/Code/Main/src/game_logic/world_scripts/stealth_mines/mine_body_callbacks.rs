//! C++ MinefieldBehavior Body callbacks, completed on the driving world.
use super::*;

impl GameLogic {
    pub(super) fn synchronize_mine_body_owned_with_effects(
        &mut self,
        mine_id: ObjectId,
        healing: bool,
        self_drain: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Tick/splash callers finish their deferred death only AFTER
        // the real callback kernel. Canonical Body owns its own final onDie.
        if !self
            .synchronize_mine_body_callback_with_effects(mine_id, healing, self_drain, effects)?
        {
            return Ok(());
        }
        if self.objects.get(&mine_id).is_some_and(|obj| {
            obj.active_body_ledger.health.current <= 0.0
                && obj
                    .effects
                    .mine_data
                    .as_ref()
                    .is_some_and(|data| !data.regenerates && data.virtual_mines_remaining == 0)
        }) {
            self.mark_object_for_destruction_with_effects(mine_id, None, effects)?;
        }
        Ok(())
    }
    pub(in crate::game_logic) fn synchronize_mine_body_callback_with_effects(
        &mut self,
        mine_id: ObjectId,
        healing: bool,
        self_drain: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(pad) = self.objects.handle(mine_id) else {
            return Ok(false);
        };
        // Re-read body health after every nested detonateOnce. A spawned
        // replacement with the same numeric ID must start its own callback.
        loop {
            let Some(obj) = self.objects.resolve_mut(&pad) else {
                return Ok(false);
            };
            let pos = obj.get_position();
            let Some(data) = obj.effects.mine_data.as_mut() else {
                return Ok(false);
            };
            if data.detonated
                || data.ignore_damage
                || data.kind != crate::game_logic::host_mines::HostMineKind::LandMine
            {
                return Ok(false);
            }
            let body = &obj.active_body_ledger;
            let max_health = body.health.maximum.max(body.max_health).max(1.0);
            let step =
                data.apply_on_damage_step(body.health.current, max_health, healing, self_drain);
            match step {
                crate::game_logic::host_mines::MineOnDamageStep::Done => break,
                crate::game_logic::host_mines::MineOnDamageStep::Continue => continue,
                crate::game_logic::host_mines::MineOnDamageStep::Detonate => {}
            }
            if !self.trip_virtual_land_mine_with_effects(mine_id, pos, effects)? {
                break;
            }
        }
        // CPP onDamage after the loop restores an empty regenerating pad
        // using internalChangeHealth, then updates rubble/MASKED immediately.
        let Some(obj) = self.objects.resolve_mut(&pad) else {
            return Ok(false);
        };
        let Some(md) = obj.effects.mine_data.as_ref() else {
            return Ok(false);
        };
        let health = md.clamp_empty_regen_health(obj.active_body_ledger.health.current);
        obj.internal_change_health(health - obj.active_body_ledger.health.current);
        self.publish_mine_pad(&pad);
        Ok(true)
    }

    pub(super) fn publish_mine_pad(&mut self, pad: &crate::game_logic::ActorHandle) {
        let Some(obj) = self.objects.resolve_mut(pad) else {
            return;
        };
        let Some(data) = obj.effects.mine_data.as_mut() else {
            return;
        };
        data.last_synced_health = Some(obj.active_body_ledger.health.current);
        let empty = data.virtual_mines_remaining == 0;
        let bit = 1u128 << crate::game_logic::host_enum_table_residual::rubble_model_bit();
        if empty {
            obj.model_condition_bits |= bit;
        } else {
            obj.model_condition_bits &= !bit;
        }
        obj.set_status_masked(empty);
        self.admit_object_drawable_deselection(pad.id());
    }

    pub(super) fn apply_guarded_mine_body_drain_with_effects(
        &mut self,
        pad: &crate::game_logic::ActorHandle,
        amount: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if amount <= 0.0 {
            return Ok(());
        }
        let previous_ignore = {
            let Some(data) = self
                .objects
                .resolve_mut(pad)
                .and_then(|obj| obj.effects.mine_data.as_mut())
            else {
                return Ok(());
            };
            let previous = data.ignore_damage;
            data.ignore_damage = true;
            previous
        };
        let result = self.apply_settled_damage_owned_with_effects(
            pad.id(),
            amount,
            Some(pad.id()),
            crate::game_logic::combat::DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::None,
            None,
            effects,
        );
        if let Some(obj) = self.objects.resolve_mut(pad) {
            let hp = obj.active_body_ledger.health.current;
            if let Some(data) = obj.effects.mine_data.as_mut() {
                data.ignore_damage = previous_ignore;
                data.last_synced_health = Some(hp);
            }
        }
        result?;
        Ok(())
    }
}
