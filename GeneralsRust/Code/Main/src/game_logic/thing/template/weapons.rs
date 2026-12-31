use super::*;

impl ThingTemplate {
    pub fn set_primary_weapon(&mut self, weapon: Weapon) -> &mut Self {
        self.weapons.primary_weapon = Some(weapon);
        self.weapons.primary_weapon_explicitly_none = false;
        self
    }

    /// Record the Weapon.ini template name for store lookup at create time.
    pub fn set_primary_weapon_name(&mut self, name: &str) -> &mut Self {
        let n = name.trim();
        if !n.is_empty() && !n.eq_ignore_ascii_case("none") {
            self.weapons.primary_weapon_name = Some(n.to_string());
            self.weapons.primary_weapon_explicitly_none = false;
        }
        self
    }

    /// Preserve `WeaponSet Conditions = None` / `Weapon = PRIMARY None`.
    /// This must suppress generic kind/name fallback so a dozer or worker
    /// cannot gain an invented ordinary primary before its authored mine-clear
    /// detail set is selected.
    pub fn set_primary_weapon_none(&mut self) -> &mut Self {
        self.weapons.primary_weapon = None;
        self.weapons.primary_weapon_name = None;
        self.weapons.primary_weapon_explicitly_none = true;
        self
    }

    /// Record the exact Weapon.ini name used by `MINE_CLEARING_DETAIL`.
    /// Empty/`None` rows remain absent and therefore fail closed at arm time.
    pub fn set_mine_clearing_primary_weapon_name(&mut self, name: &str) -> &mut Self {
        let name = name.trim();
        if !name.is_empty() && !name.eq_ignore_ascii_case("none") {
            self.weapons.mine_clearing_primary_weapon_name = Some(name.to_string());
        }
        self
    }

    /// Attach host secondary weapon stats (damage/range/reload) to this template.
    pub fn set_secondary_weapon(&mut self, weapon: Weapon) -> &mut Self {
        self.weapons.secondary_weapon = Some(weapon);
        self
    }

    /// Record the Weapon.ini secondary template name for store lookup at create time.
    /// Fail-closed: "None"/empty does not register a secondary slot.
    pub fn set_secondary_weapon_name(&mut self, name: &str) -> &mut Self {
        let n = name.trim();
        if !n.is_empty() && !n.eq_ignore_ascii_case("none") {
            self.weapons.secondary_weapon_name = Some(n.to_string());
        }
        self
    }

    /// Record the Weapon.ini tertiary template name for store lookup at create time.
    /// Fail-closed: "None"/empty does not register a tertiary slot.
    pub fn set_tertiary_weapon_name(&mut self, name: &str) -> &mut Self {
        let n = name.trim();
        if !n.is_empty() && !n.eq_ignore_ascii_case("none") {
            self.weapons.tertiary_weapon_name = Some(n.to_string());
        }
        self
    }

    /// Record the Locomotor.ini SET_NORMAL template name for store lookup at create time.
    /// Fail-closed: empty/"None" does not register a locomotor bind.
    pub fn set_locomotor_name(&mut self, name: &str) -> &mut Self {
        let n = name.trim();
        if !n.is_empty() && !n.eq_ignore_ascii_case("none") {
            self.locomotion.locomotor_name = Some(n.to_string());
        }
        self
    }

    /// Store every authored SET_* member so live march can surface-switch.
    pub fn set_locomotor_set_names(&mut self, names: &[String]) -> &mut Self {
        self.locomotion.locomotor_set_names = names
            .iter()
            .map(|n| n.trim())
            .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("none"))
            .map(|n| n.to_string())
            .collect();
        if self.locomotion.locomotor_name.is_none()
            && let Some(first) = self.locomotion.locomotor_set_names.first()
        {
            self.locomotion.locomotor_name = Some(first.clone());
        }
        self
    }

    /// Resolve host Movement stats from the Locomotor catalog:
    /// 1) explicit locomotor_name → LocomotorStore (seed/INI)
    /// Fail-closed: no kind-based default — units without a name keep Movement::default().
    pub fn resolve_movement(
        &self,
        locomotors: &game_engine::common::ini::ini_locomotor::LocomotorStore,
    ) -> Option<super::super::locomotor_bootstrap::LocomotorMovementRates> {
        let name = self.locomotion.locomotor_name.as_deref()?;
        super::super::locomotor_bootstrap::movement_from_store(locomotors, name)
    }

    /// Resolve the authored primary weapon for a newly created unit.
    pub fn resolve_primary_weapon(&self, frame: u32) -> Option<Weapon> {
        if let Some(w) = &self.weapons.primary_weapon {
            return Some(w.clone());
        }
        if let Some(name) = self.weapons.primary_weapon_name.as_deref() {
            // Host residual: unit tests / early create often have an empty store
            // (no AssetManager archive load). Bootstrap seeds known weapons or
            // loads extracted Weapon.ini when present — see weapon_bootstrap.rs.
            if let Some(w) = Self::weapon_from_host_store_at(name, frame) {
                return Some(w);
            }
        }
        // C++ WeaponSet::updateWeaponSet arms only an authored WeaponSet.
        None
    }

    /// Resolve secondary weapon for a newly created combat unit.
    /// Fail-closed (not full WeaponSet):
    /// 1) explicit host stats, 2) WeaponStore by secondary_weapon_name,
    /// No kind-based `Weapon::default()` fallback — units without SECONDARY stay unarmed there.
    pub fn resolve_secondary_weapon(&self, frame: u32) -> Option<Weapon> {
        if let Some(w) = &self.weapons.secondary_weapon {
            return Some(w.clone());
        }
        if let Some(name) = self.weapons.secondary_weapon_name.as_deref()
            && let Some(w) = Self::weapon_from_host_store_at(name, frame)
        {
            return Some(w);
        }
        None
    }

    /// Resolve tertiary weapon for a newly created combat unit.
    ///
    /// TERTIARY has no template-name or KindOf fallback: it is generally a
    /// manual/conditional WeaponSet slot, so inventing one would turn an
    /// unavailable ability into a primary shot.
    pub fn resolve_tertiary_weapon(&self, frame: u32) -> Option<Weapon> {
        if let Some(w) = &self.weapons.tertiary_weapon {
            return Some(w.clone());
        }
        if let Some(name) = self.weapons.tertiary_weapon_name.as_deref() {
            return Self::weapon_from_host_store_at(name, frame);
        }
        None
    }

    /// Resolve the exact supported `MINE_CLEARING_DETAIL` primary. Unlike the
    /// ordinary primary there is intentionally no template-name or KindOf
    /// fallback: an untyped unit may not acquire mine-clearing authority.
    pub fn resolve_mine_clearing_primary_weapon(&self, frame: u32) -> Option<Weapon> {
        if let Some(weapon) = &self.weapons.mine_clearing_primary_weapon {
            return Some(weapon.clone());
        }
        let name = self.weapons.mine_clearing_primary_weapon_name.as_deref()?;
        Self::weapon_from_host_store_at(name, frame)
    }

    /// Convert a gamelogic WeaponStore template into Main host Weapon stats.
    /// Returns None if store is missing or stats are unusable (0 dmg/range).
    pub fn weapon_from_store(name: &str) -> Option<Weapon> {
        let template =
            gamelogic::weapon::with_weapon_store(|store| store.find_weapon_template(name).cloned())
                .ok()??;
        Self::weapon_from_template(&template)
    }

    fn weapon_from_host_store_at(name: &str, frame: u32) -> Option<Weapon> {
        let template = super::super::weapon_bootstrap::legacy_weapon_definition(name)?;
        Self::weapon_from_template_at(&template, frame)
    }

    pub(crate) fn weapon_from_template_at(
        template: &generals_sim::weapon::WeaponDefinition,
        frame: u32,
    ) -> Option<Weapon> {
        Some(Weapon::from_definition_at(template, frame))
    }

    fn weapon_from_template(wt: &generals_sim::weapon::WeaponDefinition) -> Option<Weapon> {
        Some(Weapon::from_definition(wt))
    }

    pub fn weapon_tracker_from_store(name: &str) -> WeaponTrackerBind {
        super::super::weapon_bootstrap::legacy_weapon_definition(name)
            .as_deref()
            .map(WeaponTrackerBind::from_definition)
            .unwrap_or_default()
    }

    /// Resolve the create-time tracker thresholds for the primary slot.
    pub fn weapon_tracker_bind(&self) -> WeaponTrackerBind {
        if let Some(rows) = self.weapons.selected_weapon_sets.as_ref().filter(|rows| rows.is_receiving()) {
            return rows.initial().native_rule(0)
                .map(WeaponTrackerBind::from_definition)
                .unwrap_or_default();
        }
        self.weapons.primary_weapon_name.as_deref()
            .map(Self::weapon_tracker_from_store)
            .unwrap_or_default()
    }

    /// Apply one unconditional Object INI `WeaponSet` row (PreferredAgainst +
    /// ShareWeaponReloadTime + AutoChooseSources + WeaponLockSharedAcrossSets).
    /// C++ WeaponSet.cpp parsePreferredAgainst / parseAutoChoose / parseBool.
    pub fn apply_weapon_set_definition(&mut self, set: &crate::assets::WeaponSetDefinition) {
        self.weapons.share_weapon_reload_time = set.shares_reload_time();
        self.weapons.weapon_lock_shared_across_sets = set.shares_weapon_lock();
        for (key, value) in &set.attributes {
            let lower = key.to_ascii_lowercase();
            if lower.starts_with("preferredagainst") {
                if let Some((slot, kinds)) = parse_preferred_against_value(value)
                    && let Some(slot_kinds) = self.weapons.preferred_against.get_mut(slot as usize)
                {
                    *slot_kinds = kinds;
                }
                continue;
            }
            if lower.starts_with("autochoosesources")
                && let Some((slot, mask)) = parse_auto_choose_value(value)
            {
                if let Some(slot_mask) = self.weapons.auto_choose_masks.get_mut(slot as usize) {
                    *slot_mask = mask;
                }
                if slot == 0 && mask == 0 {
                    self.weapons.primary_auto_choose_none = true;
                }
            }
        }
    }

    fn needs_button_only_secondary(&self) -> bool {
        self.weapons.auto_choose_masks.get(1).copied() == Some(u32::MAX)
            && self.plays(crate::game_logic::Role::MissileDefender)
    }

    /// C++ `AutoChooseSources = SECONDARY NONE` (Jarmen snipe / Missile Defender
    /// laser). Stamp only while the slot is still the WeaponTemplateSet::clear
    /// default so authored INI bits win.
    pub fn apply_retail_button_only_auto_choose(&mut self) {
        if self.needs_button_only_secondary() {
            self.weapons.auto_choose_masks[1] = 0;
        }
    }

    /// C++ WeaponSet.cpp:816-822 — AutoChooseSources includes FROM_PLAYER /
    /// FROM_AI / DEFAULT_SWITCH_WEAPON. NONE (mask 0) is button-only.
    pub fn slot_allows_auto_choose(&self, slot: u8) -> bool {
        if slot == 0 && self.weapons.primary_auto_choose_none {
            return false;
        }
        let mask = self
            .weapons.auto_choose_masks
            .get(slot as usize)
            .copied()
            .unwrap_or(u32::MAX);
        // Missing INI still must not auto-pick retail button-only secondaries.
        if slot == 1
            && mask == u32::MAX
            && self.plays(crate::game_logic::Role::MissileDefender)
        {
            return false;
        }
        const COMBAT: u32 = (1 << 0) | (1 << 2) | (1 << 4);
        (mask & COMBAT) != 0
    }
    pub fn slot_preferred_against(&self, slot: u8, target_kinds: impl Fn(KindOf) -> bool) -> bool {
        let Some(kinds) = self.weapons.preferred_against.get(slot as usize) else {
            return false;
        };
        !kinds.is_empty() && kinds.iter().copied().any(target_kinds)
    }
}

#[cfg(test)]
mod weapon_install_clock_tests {
    use super::*;
    #[test]
    fn authored_suspend_delay_wraps_at_actual_install_but_lookup_is_inert() {
        let mut definition = generals_sim::weapon::WeaponDefinition::new("OwnedSuspendDelay".into());
        definition.primary_damage = 10.0;
        definition.attack_range = 100.0;
        definition.suspend_fx_delay = 10;
        assert_eq!(
            ThingTemplate::weapon_from_template(&definition)
                .unwrap()
                .suspend_fx_frame,
            0
        );
        assert_eq!(
            ThingTemplate::weapon_from_template_at(&definition, 100)
                .unwrap()
                .suspend_fx_frame,
            110
        );
        assert_eq!(
            ThingTemplate::weapon_from_template_at(&definition, u32::MAX - 2)
                .unwrap()
                .suspend_fx_frame,
            7
        );
    }
}

impl crate::assets::WeaponSetDefinition {
    fn flag(&self, name: &str, alias: &str) -> bool {
        self.attributes.iter().any(|(key, value)| {
            (key.eq_ignore_ascii_case(name) || key.eq_ignore_ascii_case(alias))
                && parse_ini_bool(value)
        })
    }

    pub(in crate::game_logic) fn shares_weapon_lock(&self) -> bool {
        self.flag("WeaponLockSharedAcrossSets", "ShareWeaponLock")
    }

    pub(in crate::game_logic) fn shares_reload_time(&self) -> bool {
        self.flag("ShareWeaponReloadTime", "ShareReloadTime")
    }
}

impl crate::game_logic::thing::SharedTemplate {
    /// Fill create-time policy from the receiving Object INI. Standalone
    /// templates may still use the legacy asset manager.
    pub(in crate::game_logic) fn bind_weapon_set_create_policy(&mut self) {
        if self.weapons.preferred_against.iter().all(Vec::is_empty) && !self.weapons.share_weapon_reload_time {
            fn base_set(definition: &crate::assets::ObjectDefinition) -> Option<&crate::assets::WeaponSetDefinition> {
                definition.weapon_sets.iter().find(|set| set.is_unconditional())
            }

            if let Some(definition) = self.modules.receiving_object_definition.clone() {
                // Borrow the set from the shared definition. Copying the set
                // here would allocate its names and attributes for every unit.
                if let Some(set) = base_set(&definition)
                    && !set.attributes.is_empty()
                {
                    self.apply_weapon_set_definition(set);
                }
            } else if !self.has_receiving_weapon_sets() {
                let set = crate::assets::get_asset_manager().and_then(|manager| {
                    let manager = manager.lock().ok()?;
                    base_set(manager.get_object_definition(&self.name)?)
                        .filter(|set| !set.attributes.is_empty())
                        .cloned()
                });
                if let Some(set) = set {
                    self.apply_weapon_set_definition(&set);
                }
            }
        }
        // A mutable dereference copies a shared template. Avoid it for
        // units whose authored slot mask already has the desired policy.
        if self.needs_button_only_secondary() {
            self.weapons.auto_choose_masks[1] = 0;
        }
    }
}
