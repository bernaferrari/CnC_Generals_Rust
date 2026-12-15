use super::*;

#[derive(Clone, Copy)]
enum ExtraWeaponBonus<'a> {
    Ambient(Option<&'a str>),
    /// The Object's own selected Weapon rule (C++ Weapon holds its WeaponTemplate):
    /// the extra set comes from that rule, never the process-wide store. Flag
    /// handling matches `Ambient`.
    Native(Option<&'a generals_sim::weapon::WeaponBonusSet>),
    Owned(Option<&'a generals_sim::weapon::WeaponBonusSet>),
}

impl Object {
    /// The object's own WeaponBonusCondition mask, captured by projectile
    /// launch (DumbProjectileBehavior.cpp:319). Container flags are not part
    /// of this snapshot; Weapon::computeBonus handles them separately.
    pub(crate) fn projectile_launch_bonus_mask(&self) -> u64 {
        self.weapon_bonus_condition_flags().bits()
    }

    /// Mechanical host-fact adapter for C++ `Object::getWeaponBonusCondition`.
    /// Main stores the same state as residual fields rather than one bitmask;
    /// this only re-presents those fields. Composition and inheritance decisions
    /// live in `generals_sim::weapon`.
    pub(crate) fn weapon_bonus_condition_flags(
        &self,
    ) -> generals_sim::weapon::WeaponBonusConditionFlags {
        use generals_sim::weapon::WeaponBonusConditionType as C;
        let mut flags = generals_sim::weapon::WeaponBonusConditionFlags::new();
        let mut set = |condition: C, enabled: bool| {
            if enabled {
                flags.set(condition);
            }
        };
        set(C::Garrisoned, self.weapon_bonus_garrisoned);
        set(C::Horde, self.weapon_bonus_horde);
        set(C::ContinuousFireMean, self.continuous_fire_level & 1 != 0);
        set(C::ContinuousFireFast, self.continuous_fire_level & 2 != 0);
        set(C::Nationalism, self.weapon_bonus_nationalism);
        set(C::PlayerUpgrade, self.weapon_bonus_player_upgrade);
        set(C::DroneSpotting, self.weapon_bonus_drone_spotting);
        set(C::Enthusiastic, self.weapon_bonus_enthusiastic);
        set(C::Veteran, self.weapon_bonus_veteran);
        set(C::Elite, self.weapon_bonus_elite);
        set(C::Hero, self.weapon_bonus_hero);
        set(
            C::BattleplanBombardment,
            self.weapon_bonus_battle_plan_bombardment,
        );
        set(
            C::BattleplanHoldtheLine,
            self.weapon_bonus_battle_plan_hold_the_line,
        );
        set(
            C::BattleplanSearchAndDestroy,
            self.weapon_bonus_battle_plan_search_and_destroy,
        );
        set(C::Subliminal, self.weapon_bonus_subliminal);
        match self.weapon_bonus_solo {
            16 => set(C::SoloHumanEasy, true),
            17 => set(C::SoloHumanNormal, true),
            18 => set(C::SoloHumanHard, true),
            19 => set(C::SoloAiEasy, true),
            20 => set(C::SoloAiNormal, true),
            21 => set(C::SoloAiHard, true),
            _ => {}
        }
        set(C::TargetFaerieFire, self.weapon_bonus_target_faerie_fire);
        set(C::Fanaticism, self.weapon_bonus_fanaticism);
        set(
            C::FrenzyOne,
            self.weapon_bonus_frenzy && self.weapon_bonus_frenzy_level <= 1,
        );
        set(
            C::FrenzyTwo,
            self.weapon_bonus_frenzy && self.weapon_bonus_frenzy_level == 2,
        );
        set(
            C::FrenzyThree,
            self.weapon_bonus_frenzy && self.weapon_bonus_frenzy_level == 3,
        );
        flags
    }

    /// Whether Frenzy / Rage temporary attack buff residual is active.
    pub fn is_frenzy_buffed(&self) -> bool {
        self.weapon_bonus_frenzy
    }

    /// Apply temporary Frenzy residual (C++ `TempWeaponBonusHelper::doTempWeaponBonus`).
    ///
    /// FRENZY_ONE / TWO / THREE are distinct conditions. A later pulse **replaces**
    /// the level (downgrade included) and **always** writes `until_frame` (shorten
    /// included). Same-level re-apply only resets the timer — leftover
    /// `do_temp_weapon_bonus` (`temp_weapon_bonus_helper.rs`).
    pub fn apply_weapon_bonus_frenzy(&mut self, level: u8, until_frame: u32) {
        let lvl = level.clamp(1, 3);
        // Leftover: if current_bonus != bonus { clear_temp_weapon_bonus(); }
        // then always set current_bonus + frame_to_remove = now + duration.
        if self.weapon_bonus_frenzy && self.weapon_bonus_frenzy_level != lvl {
            self.weapon_bonus_frenzy = false;
            self.weapon_bonus_frenzy_level = 0;
            self.weapon_bonus_frenzy_until_frame = 0;
        }
        self.weapon_bonus_frenzy = true;
        self.weapon_bonus_frenzy_level = lvl;
        self.weapon_bonus_frenzy_until_frame = until_frame;
    }

    /// Clear Frenzy residual weapon-bonus flags.
    pub fn clear_weapon_bonus_frenzy(&mut self) {
        self.weapon_bonus_frenzy = false;
        self.weapon_bonus_frenzy_until_frame = 0;
        self.weapon_bonus_frenzy_level = 0;
    }

    /// Expire Frenzy residual when the host frame passes the residual timer.
    pub fn tick_weapon_bonus_frenzy(&mut self, current_frame: u32) {
        if self.weapon_bonus_frenzy
            && self.weapon_bonus_frenzy_until_frame > 0
            && current_frame >= self.weapon_bonus_frenzy_until_frame
        {
            self.clear_weapon_bonus_frenzy();
        }
    }

    /// Retail DAMAGE multiplier while Frenzy residual is active (1.0 when clear).
    pub fn frenzy_damage_multiplier(&self) -> f32 {
        if !self.weapon_bonus_frenzy {
            return 1.0;
        }
        crate::game_logic::host_frenzy::HostFrenzyLevel::from_u8(self.weapon_bonus_frenzy_level)
            .damage_multiplier()
    }

    /// Whether any Strategy Center battle-plan residual weapon bonus is active.
    pub fn has_battle_plan_bonus(&self) -> bool {
        self.weapon_bonus_battle_plan_bombardment
            || self.weapon_bonus_battle_plan_hold_the_line
            || self.weapon_bonus_battle_plan_search_and_destroy
    }


    /// Retail BATTLEPLAN_BOMBARDMENT DAMAGE multiplier (1.0 when clear).
    pub fn battle_plan_damage_multiplier(&self) -> f32 {
        if self.weapon_bonus_battle_plan_bombardment {
            crate::game_logic::host_strategy_center::BOMBARDMENT_DAMAGE_MULT
        } else {
            1.0
        }
    }

    /// C++ BodyModule::getDamageScalar. Battle-plan armor is persistent body
    /// state, not a dynamic projection of the current weapon-bonus bit.
    pub fn battle_plan_armor_damage_scalar(&self) -> f32 {
        self.body_damage_scalar
    }

    /// Retail BATTLEPLAN_SEARCHANDDESTROY RANGE multiplier (1.0 when clear).
    pub fn battle_plan_range_multiplier(&self) -> f32 {
        self.weapon_bonus_fields().1
    }

    /// C++ OpenContain::isWeaponBonusPassedToPassengers.
    pub fn passes_weapon_bonus_to_passengers(&self) -> bool {
        self.thing
            .template
            .contain_module
            .weapon_bonus_passed_to_passengers
    }

    /// C++ WeaponBonus append residual for active condition flags.
    /// Returns (DAMAGE, RANGE, RATE_OF_FIRE, PRE_ATTACK, RADIUS) (default 1.0).
    pub fn weapon_bonus_fields(&self) -> (f32, f32, f32, f32, f32) {
        self.weapon_bonus_fields_with(None)
    }

    /// C++ Weapon::computeBonus (Weapon.cpp:1797-1816): source flags OR
    /// container `getWeaponBonusPassedToPassengers` when the contain module
    /// authors `WeaponBonusPassedToPassengers`.
    pub fn weapon_bonus_fields_with(
        &self,
        container: Option<&Object>,
    ) -> (f32, f32, f32, f32, f32) {
        let name = self
            .weapon_name_for_slot(self.active_weapon_slot)
            .or_else(|| self.primary_weapon_name());
        self.weapon_bonus_fields_for_slot_named(container, self.active_weapon_slot, name, None)
    }

    /// Compute template extras for this concrete firing slot without changing selection.
    pub(crate) fn weapon_bonus_fields_for_slot(&self, slot: u8) -> (f32, f32, f32, f32, f32) {
        self.weapon_bonus_fields_for_slot_named(
            None,
            slot,
            self.authored_weapon_name_for_slot(slot),
            None,
        )
    }

    /// Active-slot Object bonuses using the receiving session's admitted SOLO set.
    pub(crate) fn weapon_bonus_fields_with_optional_solo_set(
        &self,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> (f32, f32, f32, f32, f32) {
        if let Some(set) = solo_set {
            self.weapon_bonus_fields_with_solo_set(set)
        } else {
            self.weapon_bonus_fields()
        }
    }

    pub(crate) fn weapon_bonus_fields_with_solo_set(
        &self,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> (f32, f32, f32, f32, f32) {
        let name = self
            .weapon_name_for_slot(self.active_weapon_slot)
            .or_else(|| self.primary_weapon_name());
        self.weapon_bonus_fields_for_slot_named(None, self.active_weapon_slot, name, Some(solo_set))
    }

    /// Concrete-slot Object bonuses using the receiving session's admitted SOLO set.
    pub(crate) fn weapon_bonus_fields_for_slot_with_solo_set(
        &self,
        slot: u8,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> (f32, f32, f32, f32, f32) {
        self.weapon_bonus_fields_for_slot_named(
            None,
            slot,
            self.authored_weapon_name_for_slot(slot),
            Some(solo_set),
        )
    }

    /// Compute the named weapon's Object bonuses using the receiving session's
    /// immutable SOLO set. The SOLO lookup never falls back to process globals;
    /// the authored per-weapon extra set retains its existing separate route.
    pub(crate) fn weapon_bonus_fields_for_named_weapon_with_solo_set(
        &self,
        name: &str,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> (f32, f32, f32, f32, f32) {
        self.weapon_bonus_fields_with_name(None, Some(name), Some(solo_set))
    }

    /// Bonus fields for a concrete slot: the slot's own native Weapon rule supplies
    /// the extra set when the Object carries one; otherwise the named lookup.
    fn weapon_bonus_fields_for_slot_named(
        &self,
        container: Option<&Object>,
        slot: u8,
        weapon_name: Option<&str>,
        session_solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> (f32, f32, f32, f32, f32) {
        let native = self.selected_native_weapon_rule(slot);
        let extra = match native.as_deref() {
            Some(rule) => ExtraWeaponBonus::Native(rule.extra_bonus.as_ref()),
            None => ExtraWeaponBonus::Ambient(weapon_name),
        };
        self.weapon_bonus_fields_with_extra(container, session_solo_set, extra)
    }

    fn weapon_bonus_fields_with_name(
        &self,
        container: Option<&Object>,
        weapon_name: Option<&str>,
        session_solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> (f32, f32, f32, f32, f32) {
        self.weapon_bonus_fields_with_extra(
            container,
            session_solo_set,
            ExtraWeaponBonus::Ambient(weapon_name),
        )
    }

    /// Use the firing weapon's owned template, including an explicitly absent
    /// extra set, without consulting the process-wide weapon store.
    pub(crate) fn weapon_bonus_fields_with_owned_extra(
        &self,
        container: Option<&Object>,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
        extra: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> (f32, f32, f32, f32, f32) {
        self.weapon_bonus_fields_with_extra(
            container,
            Some(solo_set),
            ExtraWeaponBonus::Owned(extra),
        )
    }

    fn weapon_bonus_fields_with_extra(
        &self,
        container: Option<&Object>,
        session_solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
        extra: ExtraWeaponBonus<'_>,
    ) -> (f32, f32, f32, f32, f32) {
        use generals_sim::weapon::{
            WeaponBonusCompositionFacts, WeaponBonusContainerFacts, WeaponBonusField,
        };

        // C++ Weapon::computeBonus (Weapon.cpp:1804-1810) reads the contained
        // object's condition mask only through its contain module. Main supplies
        // both facts here; sim owns whether they are inherited.
        let container_facts = container.map(|owner| WeaponBonusContainerFacts {
            passes_to_passengers: owner.passes_weapon_bonus_to_passengers(),
            condition_flags: owner.weapon_bonus_condition_flags(),
        });
        let facts = WeaponBonusCompositionFacts {
            source_condition_flags: self.weapon_bonus_condition_flags(),
            extra_bonus_flags: generals_sim::weapon::WeaponBonusConditionFlags::new(),
            container: container_facts,
        };

        // Legacy-name lookups remain a host content service. They freeze only
        // the immutable extra set; they do not compose the bonus here.
        let ambient_extra = match extra {
            ExtraWeaponBonus::Ambient(Some(name)) => {
                crate::game_logic::weapon_bootstrap::read_legacy_weapon_definition(name, |rule| {
                    rule.and_then(|weapon| weapon.extra_bonus.clone())
                })
                .unwrap_or(None)
            }
            ExtraWeaponBonus::Ambient(None)
            | ExtraWeaponBonus::Native(_)
            | ExtraWeaponBonus::Owned(_) => None,
        };
        let extra_set = match extra {
            ExtraWeaponBonus::Ambient(_) => ambient_extra.as_ref(),
            ExtraWeaponBonus::Native(set) | ExtraWeaponBonus::Owned(set) => set,
        };

        let bonus = generals_sim::weapon::compute_weapon_bonus(facts, session_solo_set, extra_set);
        (
            bonus.get_field(WeaponBonusField::Damage),
            bonus.get_field(WeaponBonusField::Range),
            bonus.get_field(WeaponBonusField::RateOfFire),
            bonus.get_field(WeaponBonusField::PreAttack),
            bonus.get_field(WeaponBonusField::Radius),
        )
    }

    /// Effective weapon range with WeaponBonus RANGE field.
    pub fn effective_weapon_range(&self, base_range: f32) -> f32 {
        base_range * self.weapon_bonus_fields().1
    }

    /// C++ `WeaponTemplate::getAttackRange`: RANGE multiplication followed by
    /// the sim-owned quarter-cell rationalization.
    pub fn attack_range_with_bonus(&self, base_range: f32) -> f32 {
        generals_sim::weapon::attack_range_with_multiplier(
            base_range,
            self.weapon_bonus_fields().1,
        )
    }

    /// Active-slot rationalized attack range using the receiving session's SOLO set.
    pub(crate) fn attack_range_with_solo_set(
        &self,
        base_range: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> f32 {
        generals_sim::weapon::attack_range_with_multiplier(
            base_range,
            self.weapon_bonus_fields_with_solo_set(solo_set).1,
        )
    }

    /// Concrete-slot rationalized attack range using the receiving session's SOLO set.
    pub(crate) fn attack_range_for_slot_with_solo_set(
        &self,
        slot: u8,
        base_range: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> f32 {
        generals_sim::weapon::attack_range_with_multiplier(
            base_range,
            self.weapon_bonus_fields_for_slot_with_solo_set(slot, solo_set).1,
        )
    }

    /// Active-slot range using the receiving session's SOLO bonus set.
    pub(crate) fn effective_weapon_range_with_solo_set(
        &self,
        base_range: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> f32 {
        base_range * self.weapon_bonus_fields_with_solo_set(solo_set).1
    }

    /// RANGE multiplier for the concrete firing slot, before the caller's quarter-cell deduction.
    pub(crate) fn effective_weapon_range_for_slot(&self, slot: u8, base_range: f32) -> f32 {
        base_range * self.weapon_bonus_fields_for_slot(slot).1
    }

    /// Concrete-slot effective range using the receiving session's SOLO set.
    pub(crate) fn effective_weapon_range_for_slot_with_solo_set(
        &self,
        slot: u8,
        base_range: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> f32 {
        base_range
            * self
                .weapon_bonus_fields_for_slot_with_solo_set(slot, solo_set)
                .1
    }

    /// Effective weapon damage with WeaponBonus DAMAGE field.
    pub fn effective_weapon_damage(&self, base_damage: f32) -> f32 {
        base_damage * self.weapon_bonus_fields().0
    }

    pub(crate) fn effective_weapon_damage_for_slot_with_solo_set(
        &self,
        slot: u8,
        base_damage: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> f32 {
        base_damage
            * self
                .weapon_bonus_fields_for_slot_with_solo_set(slot, solo_set)
                .0
    }

    pub(crate) fn effective_weapon_damage_with_solo_set(
        &self,
        base_damage: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> f32 {
        base_damage * self.weapon_bonus_fields_with_solo_set(solo_set).0
    }

    /// C++ WeaponBonus::RADIUS (Weapon.cpp:515-527).
    pub fn weapon_bonus_radius(&self) -> f32 {
        self.weapon_bonus_fields().4
    }

    /// Effective splash radius with WeaponBonus RADIUS field.
    pub fn effective_weapon_radius(&self, base_radius: f32) -> f32 {
        base_radius * self.weapon_bonus_radius()
    }

    /// Effective reload interval (seconds) with RATE_OF_FIRE bonus.
    pub fn effective_weapon_reload(&self, base_reload: f32) -> f32 {
        let rof = self.weapon_bonus_fields().2;
        (base_reload / rof).max(0.0)
    }

    pub(crate) fn effective_weapon_reload_with_solo_set(
        &self,
        base_reload: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> f32 {
        let rof = self.weapon_bonus_fields_with_solo_set(solo_set).2;
        (base_reload / rof).max(0.0)
    }

    /// C++ OBJECT_STATUS_FAERIE_FIRE residual (Avenger paint).
    pub fn is_faerie_fire(&self) -> bool {
        self.status.faerie_fire
    }

    /// Apply FAERIE_FIRE status residual until an absolute frame.
    ///
    /// C++ StatusDamageHelper::doStatusDamage resets the timer on every
    /// repaint, even when the new deadline is earlier than the old one
    /// (StatusDamageHelper.cpp:60-68); painters do not stack or max-merge.

    /// C++ Object::doStatusDamage residual.
    ///
    /// `status_name` is an OBJECT_STATUS_* residual name (e.g. "FAERIE_FIRE").
    /// `duration_frames` is the timer length; every repaint resets the deadline.
    pub fn do_status_damage(
        &mut self,
        status_name: &str,
        duration_frames: u32,
        current_frame: u32,
    ) {
        // C++ StatusDamageHelper::doStatusDamage (StatusDamageHelper.cpp:56-68):
        // sets ANY ObjectStatusTypes bit, clears a previously different tracked
        // one, and stores m_frameToHeal = now + floor(duration). The duration
        // arrives already ceil'd to whole frames (ActiveBody.cpp:462-464), so
        // the C++ floor is identity; a zero duration is legal and clears on the
        // next tick. Re-applying the same status only resets the deadline.
        let key = status_name.to_ascii_uppercase();
        if key.is_empty() || key == "NONE" {
            return;
        }
        if !self.status_damage_tracked.is_empty() && self.status_damage_tracked != key {
            let old = std::mem::take(&mut self.status_damage_tracked);
            self.set_named_object_status(&old, false);
            self.status_damage_heal_frame = 0;
        }
        self.set_named_object_status(&key, true);
        let until = current_frame.saturating_add(duration_frames);
        if key == "FAERIE_FIRE" {
            // Legacy residual readers (weapon-bonus paint queries, snapshots)
            // track the same deadline through faerie_fire_until_frame.
            self.faerie_fire_until_frame = until;
        }
        self.status_damage_tracked = key;
        self.status_damage_heal_frame = until;
    }

    /// C++ Object::setStatus/clearStatus for the StatusDamageHelper path:
    /// writes the OBJECT_STATUS_* bit by name. Statuses with a dedicated
    /// ObjectStatus residual field update it; the raw mask bit is kept in
    /// step for mask consumers (the STEALTHED/DETECTED/BOOBY_TRAPPED trio is
    /// projected from its bool fields instead of the stored mask).
    pub(crate) fn set_named_object_status(&mut self, name: &str, v: bool) {
        match name {
            "DESTROYED" => self.status.destroyed = v,
            "UNDER_CONSTRUCTION" => self.status.under_construction = v,
            "UNSELECTABLE" => self.status.unselectable = v,
            "NO_COLLISIONS" => self.status.no_collisions = v,
            "AIRBORNE_TARGET" => self.status.airborne_target = v,
            "PARACHUTING" => self.status.parachuting = v,
            "REPULSOR" => self.status.repulsor = v,
            "HIJACKED" => self.status.hijacked = v,
            "WET" => self.status.wet = v,
            "IS_FIRING_WEAPON" => self.status.is_firing_weapon = v,
            "STEALTHED" => self.status.stealthed = v,
            "DETECTED" => self.status.detected = v,
            "SOLD" => self.status.sold = v,
            "RECONSTRUCTING" => self.status.reconstructing = v,
            "MASKED" => self.status.masked = v,
            "IS_ATTACKING" => self.status.attacking = v,
            "USING_ABILITY" => self.status.using_ability = v,
            "IS_AIMING_WEAPON" => self.status.is_aiming_weapon = v,
            "IGNORING_STEALTH" => self.status.ignoring_stealth = v,
            "IS_CARBOMB" => self.status.is_carbomb = v,
            "DECK_HEIGHT_OFFSET" => self.status.deck_height_offset = v,
            "FAERIE_FIRE" => self.status.faerie_fire = v,
            "KILLING_SELF" => self.status.missile_killing_self = v,
            "BOOBY_TRAPPED" => self.status.booby_trapped = v,
            "DISGUISED" => self.status.disguised = v,
            "DEPLOYED" => self.status.deployed = v,
            _ => {}
        }
        // CAN_ATTACK / NO_ATTACK / IMMOBILE / NO_ATTACK_FROM_AI / CAN_STEALTH /
        // riders and every unnamed bit live only in the raw mask.
        if matches!(name, "STEALTHED" | "DETECTED" | "BOOBY_TRAPPED") {
            return;
        }
        if let Some(idx) =
            crate::game_logic::host_enum_table_residual::object_status_bit_name_index(name)
        {
            if idx < 64 {
                let bit = 1u64 << idx;
                if v {
                    self.core.object_status_bits |= bit;
                } else {
                    self.core.object_status_bits &= !bit;
                }
            }
        }
    }

    /// C++ StatusDamageHelper::update residual: the sleep-driven helper clears
    /// the tracked status once the logic frame reaches m_frameToHeal
    /// (StatusDamageHelper.cpp:41-48, clearStatusCondition).
    #[inline]
    pub fn tick_status_damage(&mut self, current_frame: u32) {
        if self.status_damage_tracked.is_empty() {
            return;
        }
        if current_frame >= self.status_damage_heal_frame {
            let old = std::mem::take(&mut self.status_damage_tracked);
            self.set_named_object_status(&old, false);
            self.status_damage_heal_frame = 0;
            if old == "FAERIE_FIRE" {
                self.faerie_fire_until_frame = 0;
            }
        }
    }

    pub fn apply_faerie_fire(&mut self, until_frame: u32) {
        self.set_status_faerie_fire(true);
        self.faerie_fire_until_frame = until_frame;
    }

    /// Clear FAERIE_FIRE residual status.
    pub fn clear_faerie_fire(&mut self) {
        self.set_status_faerie_fire(false);
        self.faerie_fire_until_frame = 0;
    }

    /// Expire FAERIE_FIRE residual when host frame passes the residual timer.
    #[inline]
    pub fn tick_faerie_fire(&mut self, current_frame: u32) {
        if self.status.faerie_fire
            && self.faerie_fire_until_frame > 0
            && current_frame >= self.faerie_fire_until_frame
        {
            self.clear_faerie_fire();
        }
    }

    /// C++ ObjectRepulsorHelper::update residual — clear temporary REPULSOR.
    ///
    /// `repulsor_until_frame` stores remaining frames (countdown), not an absolute
    /// logic frame. C++ helper sleeps 2 seconds then clears the status bit.
    #[inline]
    pub fn tick_repulsor_status(&mut self, _current_frame: u32) {
        if !self.status.repulsor {
            self.repulsor_until_frame = 0;
            return;
        }
        if self.repulsor_until_frame == 0 {
            // Permanent script-set REPULSOR (no helper timer).
            return;
        }
        self.repulsor_until_frame = self.repulsor_until_frame.saturating_sub(1);
        if self.repulsor_until_frame == 0 {
            self.set_status_repulsor(false);
        }
    }

    /// Time-based readiness probe. RATE_OF_FIRE bonuses — including the
    /// attacker's TARGET_FAERIE_FIRE condition — enter through the reload
    /// interval inputs, never through victim status (FiringTracker.cpp:66-81).
    pub fn weapon_ready_vs_target(
        weapon: &Weapon,
        current_time: f32,
    ) -> bool {
        current_time - weapon.last_fire_time >= weapon.reload_time
    }

    /// Read this slot's admitted template with the receiving session's rate.
    pub(crate) fn weapon_ready_vs_target_with_owned_rof(
        &self,
        slot: u8,
        frame: u32,
        rof: f32,
    ) -> bool {
        let Some(weapon) = self.weapon_slot(slot) else {
            return false;
        };
        let rule = self.selected_native_weapon_rule(slot);
        if rule.is_some() || weapon.frame_clock_active {
            return Self::weapon_ready_at_frame(
                weapon, frame,
            );
        }
        let current_time = frame as f32 / 30.0;
        let effective = self.live_reload_interval(weapon, self.weapon_name_for_slot(slot), rof);
        current_time - weapon.last_fire_time >= effective
    }

    /// Ready check with this slot's admitted SOLO set. The SOLO rate already
    /// carries the attacker's TARGET_FAERIE_FIRE condition when present.
    pub(crate) fn weapon_ready_vs_target_bonused_for_slot_with_solo_set(
        &self,
        slot: u8,
        weapon: &Weapon,
        current_time: f32,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> bool {
        if weapon.frame_clock_active {
            return (current_time * 30.0).round() as u32 >= weapon.next_fire_frame;
        }
        let rof = self
            .weapon_bonus_fields_for_slot_with_solo_set(slot, solo_set)
            .2;
        let effective = (weapon.reload_time / rof).max(0.0);
        current_time - weapon.last_fire_time >= effective
    }

    /// Ready check with attacker WeaponBonus RATE_OF_FIRE. The bonus fields
    /// already carry the attacker's TARGET_FAERIE_FIRE condition when present.
    pub fn weapon_ready_vs_target_bonused(
        &self,
        weapon: &Weapon,
        current_time: f32,
    ) -> bool {
        if weapon.frame_clock_active {
            return (current_time * 30.0).round() as u32 >= weapon.next_fire_frame;
        }
        let effective = self.effective_weapon_reload(weapon.reload_time);
        current_time - weapon.last_fire_time >= effective
    }

    /// C++ OBJECT_STATUS_IS_CARBOMB residual.
    pub fn is_car_bomb(&self) -> bool {
        self.status.is_carbomb
    }

    /// C++ OBJECT_STATUS_HIJACKED residual.
    pub fn is_hijacked(&self) -> bool {
        self.status.hijacked
    }
    /// C++ Object::m_privateStatus CAPTURED residual (setCaptured).
    pub fn set_private_captured(&mut self, captured: bool) {
        self.set_status_private_captured(captured);
    }

    /// C++ Object::isCaptured residual.
    pub fn is_private_captured(&self) -> bool {
        self.status.private_captured
    }

    /// Apply ConvertToCarBomb residual onto this vehicle (caller sets team).
    ///
    /// C++ ConvertToCarBombCrateCollide residual:
    /// - WEAPONSET_CARBOMB / SuicideCarBomb weapon
    /// - OBJECT_STATUS_IS_CARBOMB
    /// - endow vision + shroudClearing from converter
    /// - copy converter veterancy level
    /// Binds SuicideCarBomb residual weapon and marks IS_CARBOMB.
    pub fn apply_convert_to_car_bomb(
        &mut self,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        frame: u32,
    ) {
        self.apply_convert_to_car_bomb_from(None, audio, feedback, frame);
    }

    /// Convert with optional donor (terrorist) residual endowments.
    pub fn apply_convert_to_car_bomb_from(
        &mut self,
        donor: Option<&Object>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        frame: u32,
    ) {
        self.apply_convert_to_car_bomb_from_with_partition_context(
            donor, audio, feedback, None, None, None, false, frame,
        );
    }
    #[cfg(test)]
    pub(crate) fn apply_convert_to_car_bomb_from_with_partition_owner(
        &mut self,
        donor: Option<&Object>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
        frame: u32,
    ) {
        self.apply_convert_to_car_bomb_from_with_partition_context(
            donor,
            audio,
            feedback,
            Some(partition),
            None,
            None,
            false,
            frame,
        );
    }
    pub(crate) fn apply_convert_to_car_bomb_from_before_veterancy(
        &mut self,
        donor: Option<&Object>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
        frame: u32,
    ) {
        self.apply_convert_to_car_bomb_from_with_partition_context(
            donor,
            audio,
            feedback,
            Some(partition),
            None,
            None,
            true,
            frame,
        )
    }
    fn apply_convert_to_car_bomb_from_with_partition_context(
        &mut self,
        donor: Option<&Object>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        mut partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
        defer_veterancy: bool,
        frame: u32,
    ) {
        self.require_partition_owner(partition.as_deref());
        let receiving = self.thing().template.has_receiving_weapon_sets();
        self.set_weapon_condition_at_frame(7, true, frame);
        self.set_status_is_carbomb(true);
        self.set_status_disabled_unmanned(false);
        self.set_status_disabled_hacked(false);
        self.status.disabled_hacked_until_frame = 0;
        self.set_status_disabled_emp(false);
        self.status.disabled_emp_until_frame = 0;
        self.set_status_hijacked(false);
        if !receiving {
            let _ = self.replace_weapon_set_slot(
                0,
                Some(crate::game_logic::host_car_bomb::suicide_car_bomb_weapon()),
            );
            let _ = self.replace_weapon_set_slot(1, None);
            self.set_active_weapon_slot(0);
        }
        self.status.attacking = false;
        self.set_status_moving(false);
        self.stop_moving(audio);
        self.target = None;
        self.target_location = None;
        self.set_status_force_attack(false);
        if self.ai_state() != AIState::Idle {
            self.set_ai_state(AIState::Idle, frame, audio);
        }
        if let Some(d) = donor {
            // C++ setVisionRange / setShroudClearingRange from converter.
            self.vision_range = d.vision_range;
            self.set_shroud_clearing_range_with_partition_context(
                d.shroud_clearing_range.max(d.vision_range),
                partition.as_deref_mut(),
            );
            // C++ ExperienceTracker::setVeterancyLevel(converter level).
            let donor_level = d.experience.level;
            if !defer_veterancy && !matches!(donor_level, crate::game_logic::VeterancyLevel::Rookie)
            {
                let prev = self.experience.level;
                self.experience.level = donor_level;

                // Seed XP to at least the threshold for the donor level residual.
                let thr = self.thing.template.veterancy_xp_thresholds;
                let need = generals_sim::object::veterancy::experience_required_for_level(
                    donor_level, thr,
                );
                if self.experience.current < need {
                    self.experience.current = need;
                }
                if prev != donor_level {
                    self.apply_veterancy_bonuses_in(
                        prev,
                        donor_level,
                        audio,
                        feedback,
                        health_bonus,
                        locomotors,
                    );
                }
            }
        }
    }

    /// Apply Hijack residual ownership mark (caller sets team).
    /// C++ ConvertToHijackedVehicleCrateCollide: OBJECT_STATUS_HIJACKED + idle AI.

    /// C++ HijackerUpdate enter-vehicle residual (hide hijacker with vehicle).
    pub fn begin_hijacker_in_vehicle(
        &mut self,
        vehicle_id: ObjectId,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.require_partition_owner(None);
        self.begin_hijacker_in_vehicle_unattached(vehicle_id, frame, audio);
    }

    fn begin_hijacker_in_vehicle_unattached(
        &mut self,
        vehicle_id: ObjectId,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.prepare_hijacker_in_vehicle(vehicle_id);
        self.finish_hijacker_in_vehicle(frame, audio);
    }

    /// C++ HijackerUpdate setup and status bits run before Object::leaveGroup.
    pub(crate) fn prepare_hijacker_in_vehicle(&mut self, vehicle_id: ObjectId) {
        self.hijacker.enter_vehicle(vehicle_id);
        self.set_status_no_collisions(true);
        self.set_status_masked(true);
        self.set_status_unselectable(true);
    }

    /// C++ aiIdle and ride hiding happen after Object::leaveGroup.
    fn finish_hijacker_in_vehicle(
        &mut self,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.finish_hijacker_in_vehicle_ai_idle(frame, audio);
        // C++ ConvertToHijackedVehicleCrateCollide: setDrawableHidden(true).
        self.set_drawable_hidden(true);
    }

    fn finish_hijacker_in_vehicle_ai_idle(
        &mut self,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.status.attacking = false;
        self.set_status_moving(false);
        self.stop_moving(audio);
        self.target = None;
        if self.ai_state() != AIState::Idle {
            self.set_ai_state(AIState::Idle, frame, audio);
        }
    }

    /// C++ ride path runs aiIdle, unregisters from the world, then hides.
    pub(crate) fn finish_hijacker_in_vehicle_after_group_leave_with_partition_owner(
        &mut self,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.require_partition_owner(Some(partition));
        self.finish_hijacker_in_vehicle_ai_idle(frame, audio);
        partition.unregister_object(self.id.0);
        self.set_drawable_hidden(true);
    }

    pub(crate) fn begin_hijacker_in_vehicle_with_partition_owner(
        &mut self,
        vehicle_id: ObjectId,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.require_partition_owner(Some(partition));
        partition.unregister_object(self.id.0);
        self.begin_hijacker_in_vehicle_unattached(vehicle_id, frame, audio);
    }

    pub fn apply_hijacked(&mut self, frame: u32, audio: &mut crate::game_logic::ObjectAudio<'_>) {
        self.apply_hijacked_from(None, frame, audio);
    }

    /// Hijack with optional donor (hijacker) residual endowments.
    ///
    /// C++ residual:
    /// - OBJECT_STATUS_HIJACKED
    /// - aiIdle after brief move-to-self
    /// - cancel dozer tasks
    /// - setVisionRange / setShroudClearingRange from hijacker
    /// - MAX(target, jacker) veterancy on both (jacker may be destroyed after)

    pub fn apply_hijacked_from(
        &mut self,
        donor: Option<&Object>,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.apply_hijacked_from_with_partition_context(donor, audio, None, None, None, frame, false);
    }
    #[cfg(test)]
    pub(crate) fn apply_hijacked_from_with_partition_owner(
        &mut self,
        donor: Option<&Object>,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.apply_hijacked_from_with_partition_context(
            donor,
            audio,
            Some(partition),
            None,
            None,
            frame,
            false,
        );
    }
    pub(crate) fn apply_hijacked_from_before_veterancy(
        &mut self,
        donor: Option<&Object>,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.apply_hijacked_from_with_partition_context(
            donor,
            audio,
            Some(partition),
            None,
            None,
            frame,
            true,
        )
    }
    fn apply_hijacked_from_with_partition_context(
        &mut self,
        donor: Option<&Object>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        mut partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
        frame: u32,
        defer_veterancy: bool,
    ) {
        self.require_partition_owner(partition.as_deref());
        self.set_status_hijacked(true);
        self.set_status_disabled_unmanned(false);
        self.set_status_disabled_hacked(false);
        self.status.disabled_hacked_until_frame = 0;
        self.set_status_disabled_emp(false);
        self.status.disabled_emp_until_frame = 0;
        self.set_status_is_carbomb(false);
        self.status.attacking = false;
        self.set_status_moving(false);
        self.stop_moving(audio);
        self.target = None;
        self.target_location = None;
        self.set_status_force_attack(false);
        // C++ aiMoveToPosition(self) then aiIdle — host: clear move + Idle.
        if self.ai_state() != AIState::Idle {
            self.set_ai_state(AIState::Idle, frame, audio);
        }
        if self.is_kind_of(KindOf::Worker) || self.is_worker() {
            self.target = None;
        }
        if let Some(d) = donor {
            // C++ other->setVisionRange / setShroudClearingRange from hijacker
            // ("since we are driving"). Exact copy, not MAX.
            self.vision_range = d.vision_range;
            self.set_shroud_clearing_range_with_partition_context(
                d.shroud_clearing_range,
                partition.as_deref_mut(),
            );

            use crate::game_logic::VeterancyLevel;
            // MAX of target and jacker veterancy residual.
            let rank = |l: VeterancyLevel| -> u8 {
                match l {
                    VeterancyLevel::Rookie => 0,
                    VeterancyLevel::Veteran => 1,
                    VeterancyLevel::Elite => 2,
                    VeterancyLevel::Heroic => 3,
                }
            };
            let highest = if rank(d.experience.level) >= rank(self.experience.level) {
                d.experience.level
            } else {
                self.experience.level
            };
            if !defer_veterancy && rank(highest) > rank(self.experience.level) {
                let prev = self.experience.level;
                self.experience.level = highest;

                let thr = self.thing.template.veterancy_xp_thresholds;
                let need = generals_sim::object::veterancy::experience_required_for_level(
                    highest, thr,
                );
                if self.experience.current < need {
                    self.experience.current = need;
                }
                self.apply_veterancy_bonuses_quiet_in(
                    prev,
                    highest,
                    health_bonus,
                    locomotors,
                    frame,
                );
            }
        }
    }

    /// True when this aircraft is parked at an airfield (ParkingPlace residual).
    pub fn is_parked_at_airfield(&self) -> bool {
        (self.is_kind_of(KindOf::Aircraft) || self.object_type == ObjectType::Aircraft)
            && self.ai_state() == AIState::Docked
            && self.contained_by.is_some()
    }

    /// C++ JetAIUpdate takeoff residual from ParkingPlace.
    ///
    /// Clears hangar bookkeeping and marks airborne. Runway jets lift to
    /// ApproachHeight here; helipad aircraft keep pad Y so
    /// `HeliTakeoffOrLandingState` can climb the two-point path.
    /// Returns the airfield id that was left (if any).
    pub fn takeoff_from_airfield_parking(
        &mut self,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> Option<ObjectId> {
        self.takeoff_from_airfield_parking_with_operation(audio, frame, &mut Default::default())
    }

    pub fn takeoff_from_airfield_parking_with_operation(
        &mut self,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let (af, position) = self.prepare_airfield_takeoff(audio, operation_frame);
        if let Some(position) = position {
            self.set_position_with_effects(position, operation_frame, operation_effects);
        }
        af
    }

    pub(in crate::game_logic) fn prepare_airfield_takeoff(
        &mut self,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        operation_frame: u32,
    ) -> (Option<ObjectId>, Option<glam::Vec3>) {
        if !(self.is_kind_of(KindOf::Aircraft) || self.object_type == ObjectType::Aircraft) {
            return (None, None);
        }
        if self.ai_state() != AIState::Docked && self.contained_by.is_none() {
            return (None, None);
        }
        let af = self.contained_by.take();
        // C++ JetAIUpdate.cpp:259-260 / :725-726 takeoff PRECISE_Z_POS + ULTRA_ACCURATE.
        self.set_precise_z_and_ultra_accurate(true);
        self.set_ai_state(AIState::Idle, operation_frame, audio);
        self.status.airborne_target = true;
        (af, self.airfield_lift_target())
    }

    pub(in crate::game_logic) fn airfield_lift_target(&self) -> Option<glam::Vec3> {
        let helipad =
            crate::game_logic::host_helicopter_slow_death::is_helicopter_slow_death_template(
                &self.template_name,
            );
        if !helipad {
            // Retail AmericaAirfield ApproachHeight residual (jets only).
            use crate::game_logic::host_dock_contain_exit_heal_residual::PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT;
            let mut pos = self.get_position();
            if pos.y < PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT {
                pos.y = PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT;
                return Some(pos);
            }
        }
        None
    }

    #[inline]
    pub fn can_attack(&self) -> bool {
        // The driving world checks the enclosing Contain interface's
        // passenger-fire permission; HELD itself only fixes position.
        // weapons_jammed: C++ canFireWeapon DISABLED_SUBDUED residual (ECM field).
        // shock stun: C++ Physics IS_STUNNED residual — cannot acquire/fire while stunned.
        // C++ Object::isAbleToAttack: OBJECT_STATUS_CAN_ATTACK (garrisoned building).
        // C++ Object::isAbleToAttack (Object.cpp:3171-3176): UNDER_CONSTRUCTION
        // and SOLD cannot fire — Patriots/Stingers/Gattling stay silent.
        if self.status.under_construction
            || self.status.sold
            || !self.is_alive()
            || self.status.weapons_jammed
            || self.is_shock_stunned()
            || self.ai_state() == AIState::Entering
            || self.has_disabled_type_except_held()
        {
            return false;
        }
        self.weapon.is_some()
            || self.secondary_weapon.is_some()
            || self.tertiary_weapon.is_some()
            || self.core.object_status_bits & generals_sim::object::ObjectStatusMaskType::CAN_ATTACK.bits() != 0
    }

    /// Authoritative container for docked/garrisoned units.
    /// Prefer `contained_by`; fall back to `target` for legacy enter paths.
    pub fn container_id(&self) -> Option<ObjectId> {
        if let Some(id) = self.contained_by {
            return Some(id);
        }
        if matches!(self.ai_state(), AIState::Docked | AIState::Garrisoned) {
            self.target
        } else {
            None
        }
    }

    /// True when this unit is currently inside a transport or garrison.
    pub fn is_contained(&self) -> bool {
        matches!(self.ai_state(), AIState::Docked | AIState::Garrisoned)
            || self.contained_by.is_some()
    }

    /// Whether this object is a valid weapon victim regardless of its own weapons.
    pub fn is_attackable(&self) -> bool {
        self.is_alive() && !self.is_kind_of(KindOf::Unattackable) && !self.status.masked
    }
}
