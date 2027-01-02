use super::*;

impl Player {
    /// Get relationship between this player and another player
    /// Matches C++ Player.cpp:542 Player::getRelationship
    pub(crate) fn get_relationship(&self, that_player: &Player) -> Relationship {
        self.player_relations
            .map
            .get(&that_player.get_player_index())
            .copied()
            .unwrap_or(Relationship::Neutral)
    }

    /// Get relationship between this player and a team
    /// Checks team override first, then player override, then neutral
    /// Matches C++ Player.cpp:542-572 Player::getRelationship(const Team*)
    pub(crate) fn get_relationship_with_team(&self, that_team: &Team) -> Relationship {
        // Check for team-specific relationship override
        if let Some(ref team_relations) = self.team_relations
            && let Some(&relationship) = team_relations.map.get(&that_team.get_id()) {
                return relationship;
            }

        // Check for player relationship override.
        // C++ Player.cpp:557-568 consults only m_playerRelations: self is normally
        // present as ALLIES (seeded at init per PlayerList.cpp:197) but an explicit
        // override making a player hostile/neutral toward its own team must win.
        if let Some(controlling_player_id) = that_team.get_controlling_player_id()
            && let Some(&relationship) = self
                .player_relations
                .map
                .get(&(controlling_player_id as PlayerIndex))
            {
                return relationship;
            }

        Relationship::Neutral
    }

    /// Set player-to-player relationship by player index.
    /// Thin helper for script actions that only carry resolved player IDs.
    pub fn set_player_relationship_by_index(
        &mut self,
        that_player_index: PlayerIndex,
        relationship: Relationship,
    ) {
        self.player_relations
            .map
            .insert(that_player_index, relationship);
    }

    /// Remove player-to-team relationship override
    /// Matches C++ Player.cpp:618 Player::removeTeamRelationship
    pub(crate) fn remove_team_relationship(&mut self, that_team: &Team) -> Bool {
        if let Some(ref mut team_relations) = self.team_relations {
            team_relations.map.remove(&that_team.get_id()).is_some()
        } else {
            false
        }
    }

    /// Check if this player is allied with another player
    pub(crate) fn is_allied_with_player(&self, that_player: &Player) -> Bool {
        matches!(self.get_relationship(that_player), Relationship::Allies)
    }

    /// Check if this player is enemy with a team
    pub(crate) fn is_enemy_with_team(&self, that_team: &Team) -> Bool {
        matches!(
            self.get_relationship_with_team(that_team),
            Relationship::Enemies
        )
    }

    /// Total number of active battle plans (matching C++ getNumBattlePlansActive).
    pub(crate) fn get_num_battle_plans_active(&self) -> Int {
        self.bombard_battle_plans
            + self.hold_the_line_battle_plans
            + self.search_and_destroy_battle_plans
    }

    /// Persist-facing read of the live battle-plan counters and the
    /// accumulated bonus block (C++ Player::xfer save side, Player.cpp:4481-4507).
    pub fn battle_plan_persist_state(&self) -> (Int, Int, Int, Option<BattlePlanBonuses>) {
        (
            self.bombard_battle_plans,
            self.hold_the_line_battle_plans,
            self.search_and_destroy_battle_plans,
            self.battle_plan_bonuses,
        )
    }

    /// Restore the xfer'd battle-plan state (Player.cpp:4481-4507). Xfer moves
    /// the numbers only; object-level scalars are re-applied from these
    /// counters by the object restore/transfer paths.
    pub fn restore_battle_plan_persist_state(
        &mut self,
        bombard: Int,
        hold_the_line: Int,
        search_and_destroy: Int,
        bonuses: Option<BattlePlanBonuses>,
    ) {
        self.bombard_battle_plans = bombard;
        self.hold_the_line_battle_plans = hold_the_line;
        self.search_and_destroy_battle_plans = search_and_destroy;
        self.battle_plan_bonuses = bonuses;
    }

    pub(super) fn local_apply_battle_plan_bonuses_to_object(
        &self,
        obj: &mut Object,
        bonus: &BattlePlanBonuses,
    ) {
        let mut object_to_validate_id = obj.get_object_id();
        let is_projectile = obj.is_kind_of(KindOf::Projectile);
        if is_projectile {
            let producer_id = obj.get_producer_id();
            if producer_id != INVALID_ID {
                object_to_validate_id = producer_id;
            }
        }

        let kind_mask = if object_to_validate_id == obj.get_object_id() {
            obj.get_kind_of()
        } else {
            let Some(obj_arc) = TheGameLogic::find_object_by_id(object_to_validate_id) else {
                return;
            };
            let Ok(guard) = obj_arc.read() else {
                return;
            };
            guard.get_kind_of()
        };
        if (kind_mask & bonus.valid_kind_of) == 0 {
            return;
        }
        if (kind_mask & bonus.invalid_kind_of) != 0 {
            return;
        }

        if !is_projectile {
            if bonus.armor_scalar != 1.0
                && let Some(body) = obj.get_body_module()
                    && let Ok(mut body_guard) = body.lock() {
                        let _ = body_guard.apply_damage_scalar(bonus.armor_scalar);
                    }
            if bonus.sight_range_scalar != 1.0 {
                let new_range = obj.get_vision_range() * bonus.sight_range_scalar;
                let new_shroud = obj.get_shroud_clearing_range() * bonus.sight_range_scalar;
                obj.set_vision_range(new_range);
                obj.set_shroud_clearing_range(new_shroud);
            }
        }

        if bonus.bombardment > 0 {
            obj.set_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::BattleplanBombardment,
            );
        } else {
            obj.clear_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::BattleplanBombardment,
            );
        }
        if bonus.hold_the_line > 0 {
            obj.set_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::BattleplanHoldtheLine,
            );
        } else {
            obj.clear_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::BattleplanHoldtheLine,
            );
        }
        if bonus.search_and_destroy > 0 {
            obj.set_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::BattleplanSearchAndDestroy,
            );
        } else {
            obj.clear_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::BattleplanSearchAndDestroy,
            );
        }
    }

    /// New object or converted object gaining our current battle plan bonuses.
    pub(crate) fn apply_battle_plan_bonuses_for_object(&self, obj: &mut Object) {
        if let Some(bonuses) = &self.battle_plan_bonuses {
            self.local_apply_battle_plan_bonuses_to_object(obj, bonuses);
        }
    }

    /// Object has just left our team, so remove its bonuses.
    pub(crate) fn remove_battle_plan_bonuses_for_object(&self, obj: &mut Object) {
        let Some(bonuses) = &self.battle_plan_bonuses else {
            return;
        };

        let inverted = bonuses.inverted_for_team_departure();
        self.local_apply_battle_plan_bonuses_to_object(obj, &inverted);
    }
}
