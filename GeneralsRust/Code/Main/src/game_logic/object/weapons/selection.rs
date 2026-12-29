//! Weapon choice, pitch limits and damage estimates for a proposed target.
use super::*;

impl Object {
    /// Combat weapon choice.
    ///
    /// Slot: `0` = primary, `1` = secondary, `2` = tertiary.
    /// Leftover `choose_best_weapon_for_target` gates: lock early-return,
    /// OUT_OF_AMMO+!AutoReloadsClip skip, pitch elimination, turret-aim
    /// ready suppression, zero-damage (DAMAGE_UNRESISTABLE exception),
    /// and unready-but-valid backup.
    pub fn select_combat_weapon_slot(&self, target: &Object, current_time: f32) -> Option<u8> {
        // The standalone adapter has no GameData owner or container to borrow.
        // The authored slot still carries its own bonus rows.
        self.select_combat_weapon_slot_for_source(
            target,
            current_time,
            None,
            self.orders.last_command_source,
            |rule| {
                self.weapon_bonus_fields_with_owned_extra(
                    None,
                    &generals_sim::weapon::WeaponBonusSet::new(),
                    rule.extra_bonus.as_ref(),
                )
            },
        )
    }

    pub(in crate::game_logic) fn select_combat_weapon_slot_for_source(
        &self,
        target: &Object,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        command_source: u32,
        bonus_fields: impl Fn(&generals_sim::weapon::WeaponDefinition) -> (f32, f32, f32, f32, f32),
    ) -> Option<u8> {
        // C++ WeaponSet.cpp:782-783 / leftover weapon_set.rs:683-685 —
        // locked current slot stays until someone unlocks. A reloading
        // FireWeapon/flashbang/snipe waits; it does not auto-choose PRIMARY.
        if self.armament.firing.weapon_lock_type != WeaponLockType::NotLocked {
            return Some(self.armament.firing.weapon_lock_slot);
        }
        if let Some(row) = self.selected_authored_weapon_row() {
            return self.select_authored_combat_weapon_slot(
                row,
                target,
                current_time,
                command_source,
                bonus_fields,
            );
        }
        self.select_legacy_combat_weapon_slot(target, current_time, solo_set)
    }

    /// Hand-built and mapless actors keep their original compatibility rules.
    pub(in crate::game_logic) fn select_legacy_combat_weapon_slot(
        &self,
        target: &Object,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> Option<u8> {
        let primary_valid = self.choose_best_slot_valid(0, target);
        let secondary_valid = self.choose_best_slot_valid(1, target);
        let primary_ok = self.choose_best_slot_ready_with_optional_solo_set(
            0,
            target,
            current_time,
            solo_set,
        );
        let secondary_ok = self.choose_best_slot_ready_with_optional_solo_set(
            1,
            target,
            current_time,
            solo_set,
        );

        // Manual weapon-slot toggle (command residual).
        if self.armament.firing.active_weapon_slot == 2 {
            // TERTIARY is intentionally not an auto-choice candidate.  This
            // handles an explicit selected/locked manual weapon only.
            let tertiary_ok = self.armament.tertiary_weapon.as_deref().is_some_and(|w| {
                solo_set.map_or_else(
                    || self.weapon_ready_vs_target_bonused(w, current_time),
                    |set| {
                        self.weapon_ready_vs_target_bonused_for_slot_with_solo_set(
                            2,
                            w,
                            current_time,
                            set,
                        )
                    },
                ) && self.can_target_with_slot_and_solo_set(target, w, Some(2), solo_set)
                    && self.is_slot_within_target_pitch(2, target)
                    && !self.choose_best_eliminates_zero_damage(2, target)
            });
            if tertiary_ok {
                return Some(2);
            }
            return None;
        }

        if !primary_ok && !secondary_ok {
            if primary_valid || secondary_valid {
                return self.choose_best_backup_slot(
                    target,
                    primary_valid,
                    secondary_valid,
                );
            }
            return None;
        }

        // C++ WeaponSet.cpp:869-877 PreferredAgainst override: a matching weapon
        // is always chosen (merely reloading still counts as ready) regardless of
        // which slot fired last; the current slot never biases chooseBest.
        // Primary wins ties because C++ walks slots backwards and `damage >= best`.
        if self.ini_preferred_slot_usable(0, target) {
            return Some(0);
        }
        if self.ini_preferred_slot_usable(1, target) {
            return Some(1);
        }

        if self.armament.firing.active_weapon_slot == 1 {
            // Explicit secondary (flashbang / TOW) even if AutoChoose is NONE.
            let secondary_explicit = self.armament.secondary_weapon.as_deref().is_some_and(|w| {
                solo_set.map_or_else(
                    || self.weapon_ready_vs_target_bonused(w, current_time),
                    |set| {
                        self.weapon_ready_vs_target_bonused_for_slot_with_solo_set(
                            1,
                            w,
                            current_time,
                            set,
                        )
                    },
                ) && self.can_target_with_slot_and_solo_set(target, w, Some(1), solo_set)
                    && self.is_slot_within_target_pitch(1, target)
                    && !self.choose_best_eliminates_zero_damage(1, target)
            });
            if secondary_explicit {
                return Some(1);
            }
            if primary_ok {
                return Some(0);
            }
            return None;
        }

        let target_is_structure =
            target.identity.object_type == ObjectType::Building || target.is_kind_of(KindOf::Structure);
        let target_is_infantry = target.is_kind_of(KindOf::Infantry);
        let target_is_vehicle =
            target.is_kind_of(KindOf::Vehicle) && !target.is_kind_of(KindOf::Aircraft);
        let target_is_air = target.is_kind_of(KindOf::Aircraft) || target.status.airborne_target;

        // C++ chooseBestWeaponForTarget compares estimateWeaponDamage
        // (armor-adjusted), not raw PrimaryDamage.
        let primary_damage = self.estimated_slot_damage_vs(0, target);
        let secondary_damage = self.estimated_slot_damage_vs(1, target);

        // SCUD residual: PreferredAgainst SECONDARY INFANTRY (toxin warhead)
        // even though secondary primary-damage is lower than explosive.
        let scud_prefer_toxin =
            crate::game_logic::host_scud_launcher::scud_prefer_secondary_vs_infantry(
                self.plays(crate::game_logic::Role::ScudLauncher),
                target_is_infantry,
            );

        // Quad Cannon: airborne targets prefer AA secondary slot.
        let quad_prefer_aa = self.authors_quad_cannon_gun() && target_is_air;

        // Avenger residual: airborne targets prefer the authored air-laser
        // SECONDARY (WeaponSet SECONDARY AvengerAirLaserDummy), keyed on the
        // WeaponTemplate like C++ chooseBestWeaponForTarget, not template name.
        let avenger_prefer_aa = crate::game_logic::host_avenger::avenger_prefer_air_laser(
            self.authored_weapon_name_for_slot(1)
                == Some(crate::game_logic::host_avenger::AVENGER_AIR_LASER_DUMMY),
            target_is_air,
        );

        // Humvee residual: airborne targets prefer TOW when authored HumveeMissileWeapon(/Air).
        let humvee_prefer_aa = {
            use crate::game_logic::host_humvee::{
                HUMVEE_MISSILE_WEAPON, HUMVEE_MISSILE_WEAPON_AIR,
            };
            target_is_air
                && (self.weapon_name_for_slot(1).is_some_and(|w| {
                    w.eq_ignore_ascii_case(HUMVEE_MISSILE_WEAPON)
                        || w.eq_ignore_ascii_case(HUMVEE_MISSILE_WEAPON_AIR)
                }) || self
                    .weapon_name_for_slot(2)
                    .is_some_and(|w| w.eq_ignore_ascii_case(HUMVEE_MISSILE_WEAPON_AIR)))
        };

        if secondary_ok {
            if scud_prefer_toxin || quad_prefer_aa || avenger_prefer_aa || humvee_prefer_aa {
                return Some(1);
            }
            // PreferredAgainst residual by target kind + relative damage.
            if target_is_structure && (secondary_damage >= primary_damage || !primary_ok) {
                return Some(1);
            }
            if target_is_infantry && (secondary_damage > primary_damage || !primary_ok) {
                // FlashBang residual (35 > 5). Neutron secondary damage is 1.0 so
                // only wins here when primary cannot fire unless slot-locked.
                return Some(1);
            }
            if target_is_vehicle && (secondary_damage > primary_damage || !primary_ok) {
                // TOW residual (30 > 10 Humvee gun).
                return Some(1);
            }
        }

        // Default / alternate: primary first, then secondary if only it is ready.
        // TERTIARY intentionally is never chosen here: retail Comanche rocket
        // pods declare `AutoChooseSources = TERTIARY NONE`.
        if primary_ok {
            Some(0)
        } else if secondary_ok {
            Some(1)
        } else {
            None
        }
    }

    /// WeaponSet.cpp:793-943. PreferMostDamage considers every legal slot,
    /// keeps a backup for approach/reload, and gives PRIMARY the damage tie.
    pub(in crate::game_logic) fn select_authored_combat_weapon_slot(
        &self,
        row: &super::super::selected_weapon_set::WeaponRow,
        target: &Object,
        current_time: f32,
        command_source: u32,
        bonus_fields: impl Fn(&generals_sim::weapon::WeaponDefinition) -> (f32, f32, f32, f32, f32),
    ) -> Option<u8> {
        let policy = row.choice()?;
        let frame = (current_time * 30.0).round() as u32;
        let slots = std::array::from_fn(|index| {
            let slot = index as u8;
            let rule = row.native_rule(slot)?;
            self.armament.slot(slot)?;
            Some(WeaponSlotSelectionFacts {
                command_source_mask: policy.command_source_mask(slot).unwrap_or(u32::MAX),
                anti_mask: rule.get_anti_mask(),
                damage_type: rule.damage_type,
                auto_reloads_clip: rule.get_auto_reloads_clip(),
                preferred_against_mask: policy.preferred_against_mask(slot).unwrap_or(0),
            })
        });
        let query = WeaponSelectionQuery {
            criteria: WeaponChoiceCriteria::PreferMostDamage,
            command_source: main_command_source_type(command_source),
            current_weapon_locked: self.armament.firing.weapon_lock_type != WeaponLockType::NotLocked,
            victim: Some(WeaponSelectionVictimFacts {
                anti_mask: target.weapon_target_anti_mask(),
                kind_of_mask: target.kind_of_cpp_mask(),
            }),
            slots,
        };
        let mut host = MainWeaponSelectionHost {
            source: self,
            target,
            current_time,
            frame,
            bonus_fields: &bonus_fields,
        };
        match evaluate_weapon_selection(query, &mut host) {
            WeaponSelectionDecision::Victim {
                slot_to_commit,
                found: true,
            } => Some(slot_to_commit as u8),
            WeaponSelectionDecision::Victim { found: false, .. } => None,
            WeaponSelectionDecision::LockedCurrentWeapon => Some(self.armament.firing.weapon_lock_slot),
            WeaponSelectionDecision::ResetPrimaryForGround => Some(0),
        }
    }

    /// Leftover chooseBest fitness: AutoChoose + OUT_OF_AMMO+!autoReload
    /// + anti-mask + pitch + zero-damage.
    fn choose_best_slot_valid(&self, slot: u8, target: &Object) -> bool {
        if !self.thing.template.slot_allows_auto_choose(slot) {
            return false;
        }
        let Some(weapon) = self.armament.slot(slot) else {
            return false;
        };
        // C++ WeaponSet.cpp:834-836 / leftover weapon_set.rs:732-737 —
        // empty clip that does not AutoReloadsClip is skipped entirely
        // (not even backup). Live maps that to weapon_has_ammo_for_shot
        // (HostReloadType::Manual | ReturnToBase + ammo == 0).
        if !self.selected_slot_has_ammo_for_shot(slot, weapon) {
            return false;
        }
        // C++ WeaponSet.cpp:826-833: chooseBest elimination is anti-mask only.
        // The isWithinAttackRange check is deliberately commented out in C++
        // ("Being out of range does not mean this weapon can not affect the
        // target!") — the attack machine approaches out-of-range victims.
        if !self.weapon_allows_target_anti_mask(
            weapon,
            Some(slot),
            target.weapon_target_anti_mask(),
        ) {
            return false;
        }
        if !self.is_slot_within_target_pitch(slot, target) {
            return false;
        }
        !self.choose_best_eliminates_zero_damage(slot, target)
    }

    fn choose_best_slot_ready_with_optional_solo_set(
        &self,
        slot: u8,
        target: &Object,
        current_time: f32,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> bool {
        if !self.choose_best_slot_valid(slot, target) {
            return false;
        }
        let Some(weapon) = self.armament.slot(slot) else {
            return false;
        };
        let status_ready = solo_set.map_or_else(
            || self.weapon_ready_vs_target_bonused(weapon, current_time),
            |set| {
                self.weapon_ready_vs_target_bonused_for_slot_with_solo_set(
                    slot,
                    weapon,
                    current_time,
                    set,
                )
            },
        );
        let turret_aiming = self.is_weapon_slot_on_turret_and_aiming_at_target(slot, target);
        status_ready && !turret_aiming
    }

    fn choose_best_eliminates_zero_damage(&self, slot: u8, target: &Object) -> bool {
        let damage = self.estimated_slot_damage_vs(slot, target);
        let damage_type = self
            .slot_damage_type(slot)
            .unwrap_or(generals_sim::damage::DamageType::Explosion);
        !weapon_damage_is_eligible(damage, damage_type)
    }

    fn slot_damage_type(&self, slot: u8) -> Option<generals_sim::damage::DamageType> {
        self.borrow_selected_native_weapon_rule(slot).map(|rule| rule.damage_type)
    }

    /// Leftover PreferMostDamage backup: preferred first, then highest estimate.
    /// Primary wins ties (`damage >= best` while walking slots backwards).
    fn choose_best_backup_slot(
        &self,
        target: &Object,
        primary_valid: bool,
        secondary_valid: bool,
    ) -> Option<u8> {
        if self.ini_preferred_slot_usable(0, target) {
            return Some(0);
        }
        if self.ini_preferred_slot_usable(1, target) {
            return Some(1);
        }
        match (primary_valid, secondary_valid) {
            (true, true) => {
                let primary = self.estimated_slot_damage_vs(0, target);
                let secondary = self.estimated_slot_damage_vs(1, target);
                if secondary > primary {
                    Some(1)
                } else {
                    Some(0)
                }
            }
            (true, false) => Some(0),
            (false, true) => Some(1),
            (false, false) => None,
        }
    }

    /// Leftover chooseBest no-victim: lock keeps slot, else PRIMARY.
    pub fn choose_best_ground_slot(&self) -> u8 {
        if self.armament.firing.weapon_lock_type != WeaponLockType::NotLocked {
            self.armament.firing.weapon_lock_slot
        } else {
            WeaponSlotType::Primary as u8
        }
    }

    /// Leftover chooseBest no-victim: unlocked units reset PRIMARY.
    pub fn leftover_choose_best_reset_primary_for_ground(&mut self) {
        if self.armament.firing.weapon_lock_type == WeaponLockType::NotLocked {
            self.set_active_weapon_slot(WeaponSlotType::Primary as u8);
        }
    }

    /// C++ Weapon::isWithinTargetPitch uses the current slot's authored rule.
    pub(in super::super) fn is_slot_within_target_pitch(&self, slot: u8, victim: &Object) -> bool {
        self.borrow_selected_native_weapon_rule(slot)
            .is_none_or(|rule| self.is_native_weapon_within_target_pitch(rule, victim))
    }

    pub(in crate::game_logic) fn is_native_weapon_within_target_pitch(
        &self,
        rule: &generals_sim::weapon::WeaponDefinition,
        victim: &Object,
    ) -> bool {
        use crate::game_logic::weapon_bootstrap::HostTargetPitchLimits;

        // Weapon.cpp:2757: contact weapons do not apply pitch limits.
        rule.is_contact_weapon()
            || self.is_within_target_pitch_limits(
                victim,
                HostTargetPitchLimits {
                    min_pitch: rule.min_target_pitch,
                    max_pitch: rule.max_target_pitch,
                },
            )
    }

    fn is_within_target_pitch_limits(
        &self,
        victim: &Object,
        limits: crate::game_logic::weapon_bootstrap::HostTargetPitchLimits,
    ) -> bool {
        let src = self.get_position();
        let tgt = victim.get_position();
        let src_center = (*self.geometry_info()).center_height();
        let tgt_above = (*victim.geometry_info()).max_height_above_position();
        let tgt_below = (*victim.geometry_info()).max_height_below_position();
        crate::game_logic::weapon_bootstrap::is_pitch_within_limits_geom(
            src, tgt, &limits, src_center, tgt_above, tgt_below,
        )
    }

    /// C++ AIUpdateInterface checks the first turret controlling this weapon.
    pub fn is_weapon_slot_on_turret_and_aiming_at_target(&self, slot: u8, victim: &Object) -> bool {
        let turret = match self.which_turret_for_weapon_slot(slot) {
            TurretType::Primary => Some(&self.turrets.turret_ai),
            TurretType::Secondary => self.turrets.alt_turret_ai.as_deref(),
            TurretType::Invalid => None,
        };
        turret.is_some_and(|turret| {
            turret.turret_substate == TurretSubState::Aim
                && turret.turret_target_id == Some(victim.id)
        })
    }

    /// C++ `AIUpdateInterface::isWeaponSlotOnTurret*` loops every TurretAI
    /// (AIUpdate.cpp:711-720); true when any turret controls `slot`.
    pub fn is_weapon_slot_on_turret(&self, slot: u8) -> bool {
        self.which_turret_for_weapon_slot(slot) != TurretType::Invalid
    }

    /// A hull on its way whose turret does the shooting. Whatever it fires at
    /// in passing is no reason to give up the order.
    pub(crate) fn fires_in_passing(&self) -> bool {
        self.ai_state() == AIState::Moving && self.weapon_slot_has_turning_turret(self.armament.firing.active_weapon_slot)
    }

    /// In the air on its own wings, not merely thrown there.
    pub(crate) fn airborne_flier(&self) -> bool {
        self.is_above_terrain() && self.motion.locomotor.locomotor_surfaces & super::super::LOCO_SURFACE_AIR != 0
    }

    /// Held, fixed and locomotor-less hulls cannot swing round to aim.
    pub(crate) fn hull_can_turn(&self) -> bool {
        let no_authored_locomotor = self.motion.locomotor.selected_locomotor_definition.is_none()
            && self.thing().template.locomotion.authored_locomotor_sets.is_some();
        !(self.status.disabled.held || self.is_kind_of(KindOf::Immobile) || no_authored_locomotor)
    }

    /// Some guns only work unpacked (DeployStyleAIUpdate.cpp:334-380): live
    /// once deployed, dead as soon as the unit packs up.
    pub(in crate::game_logic) fn power_gun_for_deployment(
        &mut self,
        state: crate::game_logic::host_deploy_style::HostDeployStyleState,
    ) {
        use crate::game_logic::host_deploy_style::HostDeployStyleState as State;
        let live = match state {
            State::ReadyToAttack => true,
            State::Undeploying => false,
            State::ReadyToMove | State::Deploying | State::AligningTurrets => return,
        };
        let only_unpacked = self.get_template().ai.deploy_style_metadata.as_ref()
            .is_some_and(|metadata| metadata.turrets_function_only_when_deployed);
        if !only_unpacked {
            return;
        }
        match self.which_turret_for_weapon_slot(self.armament.firing.active_weapon_slot) {
            TurretType::Primary => self.turrets.turret_ai.turret_enabled = live,
            TurretType::Secondary => {
                if let Some(turret) = self.turrets.alt_turret_ai.as_deref_mut() {
                    turret.turret_enabled = live;
                }
            }
            TurretType::Invalid => {}
        }
    }

    /// True when `slot` is controlled by a turret that can rotate to aim
    /// (C++ `AIStates.cpp:4998-5023`: `tur != TURRET_INVALID && getTurretTurnRate(tur) != 0`).
    /// The turret owns aiming; the hull must not snap-rotate toward the target.
    pub fn weapon_slot_has_turning_turret(&self, slot: u8) -> bool {
        match self.which_turret_for_weapon_slot(slot) {
            TurretType::Primary => self.turrets.turret_ai.turret_turn_rate_rad != 0.0,
            TurretType::Secondary => self
                .turrets.alt_turret_ai
                .as_ref()
                .map_or(self.turrets.turret_ai.turret_turn_rate_rad != 0.0, |alt| {
                    alt.turret_turn_rate_rad != 0.0
                }),
            TurretType::Invalid => false,
        }
    }

    /// C++ `AIUpdateInterface::getWhichTurretForWeaponSlot` (AIUpdate.cpp:756-770):
    /// First authored turret whose controlled weapon slots include this slot.
    pub fn which_turret_for_weapon_slot(&self, slot: u8) -> TurretType {
        fn controls(mask: u32, slot: u8) -> bool {
            slot < 3 && (mask & (1u32 << slot)) != 0
        }
        if (self.turrets.turret_runtime.has_authored_turret || self.turrets.turret_ai.turret_enabled)
            && controls(self.turrets.turret_runtime.controlled_weapon_slots, slot)
        {
            return TurretType::Primary;
        }
        self.turrets.alt_turret_runtime
            .as_ref()
            .filter(|alt| alt.has_authored_turret && controls(alt.controlled_weapon_slots, slot))
            .map_or(TurretType::Invalid, |_| TurretType::Secondary)
    }

    /// C++ WeaponSet.cpp:869-877 — PreferredAgainst KindOf match, ready unless
    /// the clip is empty (`OUT_OF_AMMO`). AutoChoose NONE slots stay button-only.
    fn ini_preferred_slot_usable(&self, slot: u8, target: &Object) -> bool {
        if !self.thing.template.slot_allows_auto_choose(slot) {
            return false;
        }
        if !self
            .thing
            .template
            .slot_preferred_against(slot, |kind| target.is_kind_of(kind))
        {
            return false;
        }
        let Some(weapon) = self.armament.slot(slot) else {
            return false;
        };
        // C++ PreferredAgainst leg (WeaponSet.cpp:869-877) magnifies damage and
        // range; it never applies an in-range veto either.
        if !self.weapon_allows_target_anti_mask(
            weapon,
            Some(slot),
            target.weapon_target_anti_mask(),
        ) {
            return false;
        }
        if !self.is_slot_within_target_pitch(slot, target) {
            return false;
        }
        if self.choose_best_eliminates_zero_damage(slot, target) {
            return false;
        }
        !(weapon.clip_size > 0 && weapon.ammo == Some(0) && !weapon.reloading_clip)
    }

    /// C++ `Weapon::estimateWeaponDamage` for one live slot vs a victim.
    pub(super) fn estimated_slot_damage_vs(&self, slot: u8, target: &Object) -> f32 {
        let Some(weapon) = self.armament.slot(slot) else {
            return 0.0;
        };
        if let Some(rule) = self.borrow_selected_native_weapon_rule(slot) {
            return Self::estimate_native_weapon_damage(rule, target, rule.primary_damage);
        }
        let estimate = generals_sim::weapon::WeaponDamageEstimate {
            primary_damage: weapon.damage,
            ..Default::default()
        };
        let victim = crate::game_logic::weapon_bootstrap::host_estimate_victim_from_object(
            target,
            target.garrison_count() as u32,
            crate::game_logic::armor::adjust_damage(
                target,
                crate::game_logic::armor::map_store_damage_type(
                    generals_sim::damage::DamageType::Explosion,
                ),
                1.0,
            ),
        );
        generals_sim::weapon::estimate_weapon_template_damage(&estimate, Some(&victim))
    }

    pub(super) fn estimate_native_weapon_damage(
        rule: &generals_sim::weapon::WeaponDefinition,
        target: &Object,
        primary_damage: f32,
    ) -> f32 {
        let est =
            crate::game_logic::weapon_bootstrap::damage_estimate_from_rule(rule, primary_damage);
        let victim = crate::game_logic::weapon_bootstrap::host_estimate_victim_from_object(
            target,
            target.garrison_count() as u32,
            crate::game_logic::armor::adjust_damage(
                target,
                crate::game_logic::armor::map_store_damage_type(rule.damage_type),
                1.0,
            ),
        );
        generals_sim::weapon::estimate_weapon_template_damage(&est, Some(&victim))
    }
}
