//! `CreateModule` hooks (`GrantUpgradeCreate`, `onBuildComplete`,
//! `PreorderCreate`, `LockWeaponCreate`) and single-player difficulty bonuses.

use super::*;

impl GameLogic {
    #[cfg(test)]
    /// C++ `GrantUpgradeCreate::onCreate` — grant when ExemptStatus includes
    /// UNDER_CONSTRUCTION and the object is not currently constructing.
    pub(in super::super::super) fn apply_grant_upgrade_create_on_create(
        &mut self,
        object_id: ObjectId,
    ) {
        if let Err(error) = self
            .apply_grant_upgrade_create_on_create_with_interpreter_and_effects_checked(
                object_id,
                None,
                &mut Default::default(),
            )
        {
            log::error!("GrantUpgradeCreate onCreate failed: {error}");
        }
    }

    pub(super) fn apply_grant_upgrade_create_on_create_with_interpreter_and_effects_checked(
        &mut self,
        object_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(obj) = self.objects.get(&object_id) else {
            return Ok(());
        };
        if obj.status.under_construction {
            return Ok(());
        }
        let grants: Vec<_> = obj
            .thing()
            .template
            .upgrades.grant_upgrade_creates
            .iter()
            .filter(|grant| grant.exempt_under_construction)
            .cloned()
            .collect();
        self.apply_grant_upgrade_creates_with_interpreter_and_effects(
            object_id,
            &grants,
            interpreter,
            effects,
        )
    }

    #[cfg(test)]
    /// C++ GameLogic.cpp:1878-1885 / ProductionUpdate.cpp:819-825 — every
    /// CreateModule `onBuildComplete` for map-placed and production-finished
    /// objects.  Does not fire construction-complete EVA/radar.
    pub(crate) fn apply_create_modules_on_build_complete(&mut self, object_id: ObjectId) {
        self.apply_create_modules_on_build_complete_with_effects(
            object_id,
            None,
            &mut Default::default(),
        );
    }

    pub(crate) fn apply_create_modules_on_build_complete_with_effects(
        &mut self,
        object_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        if let Err(error) = self.apply_create_modules_on_build_complete_with_effects_checked(
            object_id,
            interpreter,
            ui,
        ) {
            log::error!("{error}");
        }
    }

    pub(crate) fn apply_create_modules_on_build_complete_with_effects_checked(
        &mut self,
        object_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.objects.get(&object_id) else {
            return Ok(());
        };
        let birth = std::sync::Arc::downgrade(&object.display.visual_draw_identity_token);
        let grants = object.thing().template.upgrades.grant_upgrade_creates.clone();
        self.apply_preorder_create(object_id);
        self.apply_grant_upgrade_creates_with_interpreter_and_effects(
            object_id,
            &grants,
            interpreter,
            ui,
        )?;
        if !self.object_birth_matches(object_id, &birth) {
            return Ok(());
        }
        self.apply_lock_weapon_create(object_id);
        // C++ SpecialPowerCreate::onBuildComplete walks every getSpecialPower().
        self.on_structure_superweapon_creation(object_id);
        self.on_supply_center_build_complete_with_effects_checked(object_id, interpreter, ui)?;
        // C++ TunnelContain::onObjectCreated / onBuildComplete → onTunnelCreated.
        if let Some(obj) = self.objects.get_mut(&object_id) {
            if obj.is_tunnel_network_style_container() {
                let player_id = obj.tunnel_system_key();
                self.economy.infrastructure.tunnel_network.on_tunnel_created(player_id, object_id);
            }
            if obj.is_cave_style_container() && obj.transit.passengers.cave_needs_build_complete {
                let idx = obj.transit.passengers.cave_index;
                obj.transit.passengers.cave_needs_build_complete = false;
                self.economy.infrastructure.cave_system.register_cave(object_id, idx);
            }
        }

        Ok(())
    }

    /// C++ PreorderCreate::onBuildComplete — controlling player only.
    fn apply_preorder_create(&mut self, object_id: ObjectId) {
        let Some(obj) = self.objects.get(&object_id) else {
            return;
        };
        if !crate::game_logic::host_preorder_create::is_preorder_create_module(
            obj.thing().template.modules.has_preorder_create,
        ) {
            return;
        }
        let did_preorder = self
            .player_owner_for_host_object(obj)
            .and_then(|id| self.roster.players.get(&id).map(|p| p.did_preorder))
            .unwrap_or(false);
        if let Some(o) = self.objects.get_mut(&object_id) {
            o.model_condition_bits =
                crate::game_logic::host_preorder_create::apply_preorder_model_bit(
                    o.model_condition_bits,
                    did_preorder,
                );
            o.refresh_model_condition_bits();
        }
        if did_preorder {
            self.behavior.behavior_modules.preorder_create_reg.record_set();
        } else {
            self.behavior.behavior_modules.preorder_create_reg.record_clear();
        }
    }

    /// C++ `LockWeaponCreate::onBuildComplete` — permanent authored slot lock.
    fn apply_lock_weapon_create(&mut self, object_id: ObjectId) {
        let Some(slot) = self
            .objects
            .get(&object_id)
            .and_then(|obj| obj.thing().template.weapons.lock_weapon_slot)
        else {
            return;
        };
        if let Some(o) = self.objects.get_mut(&object_id) {
            let _ = o.set_weapon_lock(slot, crate::game_logic::WeaponLockType::LockedPermanently);
        }
    }

    /// C++ `Player::friend_applyDifficultyBonusesForObject` (Player.cpp:3338-3368).
    /// Single-player only. Health uses GameData solo bonuses (human residual
    /// Easy 1.50 / Normal 1.00 / Hard 0.80). Weapon bonus conditions are the
    /// C++ SOLO_HUMAN_* / SOLO_AI_* flags; host fire applies INI multipliers
    /// when present and otherwise leaves 1.0 (WeaponBonusSet default).
    ///
    /// C++ `Object::init` / `friend_applyDifficultyBonusesForObject` consults
    /// `TheScriptEngine->getObjectsShouldReceiveDifficultyBonus`.
    pub(super) fn apply_difficulty_bonuses_for_object_with_effects(
        &mut self,
        object_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let enabled = effects
            .script_interpreter()
            .or_else(|| self.script_interpreter())
            .ok_or_else(|| {
                generals_sim::GameLogicError::Configuration(
                    "object creation requires the receiving script interpreter".into(),
                )
            })?
            .frame()
            .objects_should_receive_difficulty_bonus;
        if enabled {
            self.apply_or_strip_difficulty_bonuses_for_object(object_id, true, effects);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn set_owned_object_difficulty_bonus(&mut self, enable: bool) {
        self.apply_or_strip_difficulty_bonuses_for_all_objects(enable, &mut Default::default());
        self.script_interpreter()
            .expect("test world has an interpreter")
            .frame_mut()
            .objects_should_receive_difficulty_bonus = enable;
    }

    /// C++ `Object::setReceivingDifficultyBonus` + `friend_applyDifficultyBonusesForObject`.
    fn apply_or_strip_difficulty_bonuses_for_object(
        &mut self,
        object_id: ObjectId,
        apply: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(object) = self.objects.get_mut(&object_id) else {
            return;
        };
        if apply == object.armament.bonuses.is_receiving_difficulty_bonus {
            return;
        }
        let owner_player_id = object.owner_player_id;
        // CPP Object2038 stores the toggle even outside single-player games.
        object.armament.bonuses.is_receiving_difficulty_bonus = apply;
        if !self.is_single_player_scenario() {
            return;
        }
        let is_human = owner_player_id
            .and_then(|player_id| self.roster.players.get(&player_id))
            .map(|player| player.is_human)
            .unwrap_or(false);
        // C++ Player::getPlayerDifficulty selects the AI's own configured
        // difficulty when this controller has an AI object; humans use the
        // receiving session's global script difficulty.
        let difficulty = owner_player_id
            .and_then(|player_id| self.host_ai_difficulty(player_id))
            .unwrap_or_else(|| self.get_difficulty());
        let type_idx = if is_human { 0 } else { 1 };
        let diff_idx = match difficulty {
            crate::ai::AIDifficulty::Easy => 0,
            crate::ai::AIDifficulty::Medium => 1,
            crate::ai::AIDifficulty::Hard => 2,
        };
        let health_factor = self.rules.combat_rules.solo_player_health_bonus_for_difficulty[type_idx][diff_idx];
        let solo = crate::game_logic::host_faction_skirmish::solo_weapon_bonus_condition(
            is_human, difficulty,
        );
        if health_factor != 1.0 {
            let Some(object) = self.objects.get(&object_id) else {
                return;
            };
            let old_max = object.active_body_ledger.health.maximum;
            let new_max = if apply {
                old_max * health_factor
            } else {
                old_max / health_factor
            };
            self.set_owned_body_max_health_with_effects(
                object_id,
                new_max,
                crate::game_logic::object::MaxHealthChange::PreserveRatio,
                effects,
            );
        }
        // Player.cpp applies the body change before the SOLO condition, including
        // the Normal case whose health factor is one.
        let Some(object) = self.objects.get_mut(&object_id) else {
            return;
        };
        let condition = if apply { solo } else { 0 };
        if object.armament.bonuses.solo == condition {
            return;
        }
        object.armament.bonuses.solo = condition;
        self.notify_owned_weapon_bonus_change(object_id);
    }

    /// C++ `doEnableOrDisableObjectDifficultyBonuses` walks every live Object.
    pub(in super::super::super) fn apply_or_strip_difficulty_bonuses_for_all_objects(
        &mut self,
        apply: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        for id in ids {
            self.apply_or_strip_difficulty_bonuses_for_object(id, apply, effects);
        }
    }
}
