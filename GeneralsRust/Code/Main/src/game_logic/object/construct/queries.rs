use super::*;

impl Object {
    #[inline]
    pub fn is_alive(&self) -> bool {
        if self.status.destroyed || self.status.effectively_dead || self.status.death.keep_as_rubble {
            return false;
        }
        // C++ body health and lifetime flags belong to this object.
        if self.active_body_ledger.health.current <= 0.0 {
            return false;
        }
        // C++ effectively-dead during SlowDeath / air crash sequences.
        if self
            .life.slow_death
            .as_ref()
            .map(|s| s.is_active())
            .unwrap_or(false)
        {
            return false;
        }
        if self
            .life.demise.jet_slow_death
            .as_ref()
            .map(|j| j.is_active())
            .unwrap_or(false)
        {
            return false;
        }
        if self
            .life.demise.helicopter_slow_death
            .as_ref()
            .map(|h| h.is_active())
            .unwrap_or(false)
        {
            return false;
        }
        true
    }

    /// C++ `AIUpdate.cpp:2134` — skip `doLocomotor` only when dead AND
    /// `!LocomotorWorksWhenDead` (falling jets / parachute locos keep motive).
    pub fn host_skip_dead_locomotor(&self) -> bool {
        !self.is_alive()
            && self
                .motion
                .locomotor
                .selected_locomotor_definition
                .as_deref()
                .is_none_or(|definition| !definition.locomotor_works_when_dead)
    }

    pub fn get_health_percentage(&self) -> f32 {
        if self.is_inactive_body() {
            return 0.0;
        }
        // C++ BodyModule::getHealth() / getMaxHealth() on this body.
        let current = self.active_body_ledger.health.current;
        let max_h = if self.active_body_ledger.health.maximum > 0.0 {
            self.active_body_ledger.health.maximum
        } else {
            self.active_body_ledger.max_health
        };
        if max_h > 0.0 { current / max_h } else { 0.0 }
    }

    /// C++ `BodyModule::getInitialHealth`: preserve bound authored zero/negative
    /// values. Unbound synthetic templates retain their local max-health fallback.
    pub fn body_initial_health(&self) -> f32 {
        if self.is_inactive_body() {
            return 0.0;
        }
        if self.thing.template.body.body_initial_health.is_some() || self.active_body_ledger.initial_health > 0.0 {
            self.active_body_ledger.initial_health
        } else if self.active_body_ledger.health.maximum > 0.0 {
            self.active_body_ledger.health.maximum
        } else {
            self.active_body_ledger.max_health.max(1.0)
        }
    }

    /// CPP ActiveBody::setMaxHealth(SAME_CURRENTHEALTH), including final clipping.
    pub fn set_body_max_health(&mut self, new_max: f32) {
        self.set_body_max_health_with_mode(new_max, super::super::MaxHealthChange::KeepCurrent);
    }

    /// C++ ActiveBody::setInitialHealth: ordinary Body change, not a healing event.
    pub fn set_initial_health_percent(&mut self, percent: i32) {
        let new_hp = (percent as f32 / 100.0) * self.body_initial_health();
        self.internal_change_health(new_hp - self.active_body_ledger.health.current);
    }

    /// C++ `ScriptConditions::evaluateUnitHealth` integer percent.
    pub fn unit_health_script_percent(&self) -> i32 {
        let initial = self.body_initial_health();
        ((self.active_body_ledger.health.current * 100.0 + initial / 2.0) / initial) as i32
    }

    pub fn is_constructed(&self) -> bool {
        !self.status.under_construction && self.work.construction.percent >= 1.0
    }

    /// Target eligibility allows the last thousandth of progress when the
    /// status has already cleared. Production still requires full completion.
    pub(crate) fn unfinished_for_targeting(&self) -> bool {
        self.status.under_construction || self.work.construction.percent + 0.001 < 1.0
    }

    #[inline]
    pub fn is_mobile(&self) -> bool {
        // C++-ish: infantry/vehicle/aircraft, plus Worker KindOf.
        // Do NOT call can_construct() here — that path can re-enter is_mobile.
        // Host dozer: treat non-structure templates named *Dozer* as mobile.
        if self.is_kind_of(KindOf::Infantry)
            || self.is_kind_of(KindOf::Vehicle)
            || self.is_kind_of(KindOf::Aircraft)
            || self.is_kind_of(KindOf::Worker)
            || self.is_railed_transport()
        {
            return true;
        }

        if !self.is_kind_of(KindOf::Structure) {
            let tmpl = self.get_template();
            if let Some(fallback) = tmpl.classification.is_mobile_name_fallback
                && tmpl.matches_name(&self.identity.template_name)
            {
                return fallback;
            }
            if let Some(traits) = tmpl.legacy_traits_for_name(&self.identity.template_name) {
                return traits.mobile_name_fallback;
            }
            let bytes = self.identity.template_name.as_bytes();
            let has_icase = |needle: &[u8]| {
                bytes.len() >= needle.len()
                    && bytes
                        .windows(needle.len())
                        .any(|w| w.iter().zip(needle).all(|(a, b)| a.to_ascii_lowercase() == *b))
            };
            if has_icase(b"dozer") || has_icase(b"worker") || has_icase(b"construction") {
                return true;
            }
        }
        false
    }

    pub fn is_selectable(&self) -> bool {
        // C++ Object.cpp:3011-3020 — ALWAYS_SELECTABLE first; then m_isSelectable
        // + !OBJECT_STATUS_UNSELECTABLE + !effectivelyDead.
        // No contained / MASKED / hijacker / Docked / Garrisoned gate.
        if self.is_kind_of(KindOf::AlwaysSelectable) {
            return true;
        }
        self.is_alive() && self.core.selectable && !self.status.unselectable
    }

    pub fn is_worker(&self) -> bool {
        // C++ ActionManager / AI worker gates use KindOf, never a name peel.
        self.is_kind_of(KindOf::Worker)
            || self.is_kind_of(KindOf::Dozer)
            || self.is_kind_of(KindOf::Harvester)
    }

    /// C++ `KINDOF_HARVESTER`: semantic permission to collect supplies.
    ///
    /// Builders (`DOZER`) and the host's legacy `Worker` capability remain
    /// separate because neither one authorizes a resource Gather order on its
    /// own.  This intentionally avoids template-name classification on the
    /// live Gather path.
    #[inline]
    pub fn is_resource_collector(&self) -> bool {
        self.is_kind_of(KindOf::Harvester)
    }

    /// This object's authored hero kind. The driving GameLogic's
    /// `host_object_is_hero` also resolves its actual contained occupants.
    pub fn is_hero(&self) -> bool {
        self.is_kind_of(KindOf::Hero)
    }

    pub fn is_command_center(&self) -> bool {
        // C++ uses KINDOF_COMMANDCENTER; name peel is invent.
        self.is_kind_of(KindOf::CommandCenter)
    }

    pub fn is_faction_structure(&self) -> bool {
        // C++ uses KINDOF_FS_* / CommandCenter kinds only — name peels invent.
        self.is_kind_of(KindOf::FSBarracks)
            || self.is_kind_of(KindOf::FSWarFactory)
            || self.is_kind_of(KindOf::FSAirfield)
            || self.is_kind_of(KindOf::FSInternetCenter)
            || self.is_kind_of(KindOf::FSPower)
            || self.is_kind_of(KindOf::FSBaseDefense)
            || self.is_kind_of(KindOf::FSSupplyDropzone)
            || self.is_kind_of(KindOf::FSSupplyCenter)
            || self.is_kind_of(KindOf::FSSuperweapon)
            || self.is_kind_of(KindOf::FSStrategyCenter)
            || self.is_kind_of(KindOf::FSFake)
            || self.is_kind_of(KindOf::FSTechnology)
            || self.is_kind_of(KindOf::FSBlackMarket)
            || self.is_kind_of(KindOf::FSAdvancedTech)
            || self.is_command_center()
            || self.is_kind_of(KindOf::SupplyCenter)
            || self.is_kind_of(KindOf::PowerPlant)
    }

    pub fn is_non_faction_structure(&self) -> bool {
        self.is_kind_of(KindOf::Structure) && !self.is_faction_structure()
    }

    /// C++ parity (Object::isDisabled): returns true if the object is in any
    /// disabled state that prevents it from acting (attacking, producing, etc.)
    ///
    /// Note: `weapons_jammed` is fire-only (canFireWeapon / MODELCONDITION_JAMMED).
    /// C++ `DISABLED_SUBDUED` (ECM vehicle / microwave subdual) skips update
    /// modules — AIUpdate only processes `DISABLED_HELD` — so movement halts.
    /// Check `is_weapons_jammed()` / `can_attack()` for fire; `is_disabled()`
    /// includes `disabled_subdued` for the full halt.
    pub fn is_disabled(&self) -> bool {
        self.has_disabled_type() || self.status.under_construction
    }

    /// C++ exact `KINDOF_SPAWNS_ARE_THE_WEAPONS` authored capability.
    pub fn is_spawns_are_the_weapons(&self) -> bool {
        self.is_kind_of(KindOf::SpawnsAreTheWeapons)
    }

    /// C++ DISABLED_FREEFALL.
    pub fn is_freefall_disabled(&self) -> bool {
        self.status.disabled.freefall
    }

    /// C++ DISABLED_UNMANNED (Jarmen Kell kill-pilot snipe).
    pub fn is_unmanned(&self) -> bool {
        self.status.disabled.unmanned
    }

    /// C++ DISABLED_HACKED (Black Lotus DisableVehicleHack).
    pub fn is_hacked_disabled(&self) -> bool {
        self.status.disabled.hacked
    }

    /// C++ DISABLED_EMP (EMPUpdate / SuperweaponEMPPulse).
    pub fn is_emp_disabled(&self) -> bool {
        self.status.disabled.emp
    }

    /// C++ PUC live-beam abort: UNDERPOWERED / EMP / SUBDUED / HACKED.
    pub fn puc_live_beam_abort_disabled(&self) -> bool {
        crate::game_logic::special_power_strikes::puc_disabled_aborts_live_beam(
            self.status.disabled.underpowered,
            self.status.disabled.emp,
            self.status.disabled.subdued,
            self.status.disabled.hacked,
        )
    }

    /// C++ DISABLED_PARALYZED (BattlePlanChangeParalyzeTime).
    pub fn is_paralyzed_disabled(&self) -> bool {
        self.status.disabled.paralyzed
    }

    /// Fire-only residual: weapons cannot fire. Does not halt movement.
    pub fn is_weapons_jammed(&self) -> bool {
        self.status.weapon.jammed
    }

    /// C++ DISABLED_SUBDUED (ECM vehicle / Microwave building).
    pub fn is_subdued_disabled(&self) -> bool {
        self.status.disabled.subdued
    }

    /// Apply / clear fire-only weapons-jam.
    pub fn set_weapons_jammed(&mut self, jammed: bool) {
        if jammed {
            self.set_status_weapons_jammed(true);
            // canFireWeapon false: drop in-progress attack fire only.
            self.status.attacking = false;
            self.set_status_force_attack(false);
        } else {
            self.set_status_weapons_jammed(false);
        }
    }

    // DISABLED_SUBDUED apply/clear lives on set_disabled_subdued (install.rs):
    // C++ ActiveBody::onSubdualChange → setDisabled(DISABLED_SUBDUED).
    // Full halt: stop_moving + Idle AI (AIUpdate skipped except DISABLED_HELD).
}
