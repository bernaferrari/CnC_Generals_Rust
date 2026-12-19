//! `ThingTemplate` weapon/armor sets, per-unit maps, prereq loader, and locomotors.
use super::*;

impl ThingTemplate {
    /// Access the configured weapon template sets.
    pub fn weapon_template_sets(&self) -> &[WeaponTemplateSet] {
        &self.weapon_template_sets
    }

    /// Append a new weapon template set and invalidate cached lookups.
    pub fn add_weapon_template_set(&mut self, set: WeaponTemplateSet) {
        self.weapon_template_sets.push(set);
        self.weapon_template_set_finder.clear();
    }

    /// Clear all weapon template sets and reset the lookup cache.
    pub fn clear_weapon_template_sets(&mut self) {
        self.weapon_template_sets.clear();
        self.weapon_template_set_finder.clear();
    }

    /// Find the best matching weapon template set for the supplied flags.
    pub fn find_weapon_template_set(
        &self,
        flags: &WeaponSetBitFlags,
    ) -> Option<&WeaponTemplateSet> {
        self.weapon_template_set_finder
            .find_best(&self.weapon_template_sets, flags)
    }

    /// Replace all weapon template sets with the provided definitions.
    pub fn load_weapon_sets_from_definitions(
        &mut self,
        definitions: &[WeaponSetDefinition],
    ) -> Result<(), String> {
        self.clear_weapon_template_sets();
        for definition in definitions {
            let mut set = WeaponTemplateSet::new();
            definition.apply_to(&mut set)?;
            self.add_weapon_template_set(set);
        }
        Ok(())
    }

    pub(super) fn load_weapon_sets_from_properties(
        &mut self,
        properties: &HashMap<String, String>,
        block_index: Option<usize>,
    ) -> Result<(), String> {
        let mut blocks = collect_indexed_subblocks(properties, "WeaponSet");
        if let Some(index) = block_index {
            blocks.retain(|block, _| *block == index);
            // An authored empty header still clears copied defaults and adds
            // one default set (ThingTemplate.cpp:876-927).
            blocks.entry(index).or_default();
        }
        if blocks.is_empty() {
            return Ok(());
        }

        if block_index.is_none() || self.weapons_copied_from_default {
            self.clear_weapon_template_sets();
            self.weapons_copied_from_default = false;
        }
        for fields in blocks.values() {
            let mut set = WeaponTemplateSet::new();
            for field in fields {
                match field.field.as_str() {
                    "Conditions" => {
                        apply_flag_tokens(set.types_mut(), &field.value, "weapon set")?;
                    }
                    "Weapon" => {
                        let (slot, weapon_name) = parse_slot_prefixed_value(&field.value)?;
                        let weapon_name = weapon_name.trim();
                        let weapon_name =
                            if weapon_name.is_empty() || weapon_name.eq_ignore_ascii_case("None") {
                                None
                            } else {
                                Some(AsciiString::from(weapon_name))
                            };
                        set.set_weapon_template_name(slot, weapon_name);
                    }
                    "AutoChooseSources" => {
                        let (slot, source_names) = parse_slot_prefixed_value(&field.value)?;
                        set.set_auto_choose_mask(slot, parse_command_source_mask(&source_names)?);
                    }
                    "PreferredAgainst" => {
                        let (slot, kindof_names) = parse_slot_prefixed_value(&field.value)?;
                        set.set_preferred_against_mask(slot, parse_kindof_mask(&kindof_names)?);
                    }
                    "ShareWeaponReloadTime" => {
                        set.set_reload_time_shared(parse_bool_field(&field.value)?);
                    }
                    "WeaponLockSharedAcrossSets" => {
                        set.set_weapon_lock_shared_across_sets(parse_bool_field(&field.value)?);
                    }
                    other => return Err(format!("Unknown WeaponSet field '{}'", other)),
                }
            }
            self.add_weapon_template_set(set);
        }

        Ok(())
    }

    /// Returns true if any weapon template set contains at least one weapon template.
    pub fn can_possibly_have_any_weapon(&self) -> bool {
        self.weapon_template_sets
            .iter()
            .any(|set| set.has_any_weapons())
    }

    /// Access the configured armor template sets.
    pub fn armor_template_sets(&self) -> &[ArmorTemplateSet] {
        &self.armor_template_sets
    }

    /// Append a new armor template set and invalidate cached lookups.
    pub fn add_armor_template_set(&mut self, set: ArmorTemplateSet) {
        self.armor_template_sets.push(set);
        self.armor_template_set_finder.clear();
    }

    /// Clear all armor template sets and reset the lookup cache.
    pub fn clear_armor_template_sets(&mut self) {
        self.armor_template_sets.clear();
        self.armor_template_set_finder.clear();
    }

    pub(super) fn load_armor_sets_from_properties(
        &mut self,
        properties: &HashMap<String, String>,
        block_index: Option<usize>,
    ) -> Result<(), String> {
        let mut blocks = collect_indexed_subblocks(properties, "ArmorSet");
        if let Some(index) = block_index {
            blocks.retain(|block, _| *block == index);
            // An authored empty header still clears copied defaults and adds
            // one default set (ThingTemplate.cpp:876-927).
            blocks.entry(index).or_default();
        }
        if blocks.is_empty() {
            return Ok(());
        }

        if block_index.is_none() || self.armor_copied_from_default {
            self.clear_armor_template_sets();
            self.armor_copied_from_default = false;
        }
        for fields in blocks.values() {
            let mut set = ArmorTemplateSet::new();
            for field in fields {
                match field.field.as_str() {
                    "Conditions" => {
                        apply_flag_tokens(set.types_mut(), &field.value, "armor set")?;
                    }
                    "Armor" => {
                        let value = field.value.trim();
                        let name = if value.is_empty() || value.eq_ignore_ascii_case("None") {
                            None
                        } else {
                            Some(AsciiString::from(value))
                        };
                        set.set_armor_template_name(name);
                    }
                    "DamageFX" => {
                        let value = field.value.trim();
                        let name = if value.is_empty() || value.eq_ignore_ascii_case("None") {
                            None
                        } else {
                            Some(AsciiString::from(value))
                        };
                        set.set_damage_fx_name(name);
                    }
                    other => return Err(format!("Unknown ArmorSet field '{}'", other)),
                }
            }
            self.add_armor_template_set(set);
        }

        Ok(())
    }

    pub(super) fn load_per_unit_sounds_from_properties(
        &mut self,
        properties: &HashMap<String, String>,
        prefix: &str,
    ) {
        let fields = collect_named_subblock_fields(properties, prefix);
        if fields.is_empty() && !properties.contains_key(prefix) {
            return;
        }

        self.per_unit_sounds.clear();
        for field in fields {
            let name = AsciiString::from(field.field.as_str());
            if self.per_unit_sounds.contains_key(&name) {
                continue;
            }
            self.per_unit_sounds
                .insert(name, AudioEventRts::with_event_name(field.value.trim()));
        }
    }

    pub(super) fn load_per_unit_fx_from_properties(
        &mut self,
        properties: &HashMap<String, String>,
        prefix: &str,
    ) {
        let fields = collect_named_subblock_fields(properties, prefix);
        if fields.is_empty() && !properties.contains_key(prefix) {
            return;
        }

        self.per_unit_fx.clear();
        for field in fields {
            let name = AsciiString::from(field.field.as_str());
            if self.per_unit_fx.contains_key(&name) {
                continue;
            }
            let fx_name = field.value.trim();
            let fx_list = if fx_name.eq_ignore_ascii_case("None") || fx_name.is_empty() {
                None
            } else {
                crate::common::ini::ini_fx_list::get_fx_list_store()
                    .find_fx_list(fx_name)
                    .cloned()
                    .map(Arc::new)
            };
            self.per_unit_fx.insert(name, fx_list);
        }
    }

    pub(super) fn load_prerequisites_from_properties(
        &mut self,
        properties: &HashMap<String, String>,
        prefix: &str,
        load_type: crate::common::ini::INILoadType,
        sciences: Option<&crate::common::rts::science::ScienceNameFacts>,
    ) -> Result<(), String> {
        let fields = collect_named_subblock_fields(properties, prefix);
        if fields.is_empty() && !properties.contains_key(prefix) {
            return Ok(());
        }

        let lines = fields
            .into_iter()
            .map(|field| format!("{} = {}", field.field, field.value.trim()))
            .collect::<Vec<_>>();
        if properties.contains_key(prefix)
            && load_type != crate::common::ini::INILoadType::CreateOverrides
        {
            self.append_prerequisites_block_with_sciences(&lines, sciences)?;
        } else {
            self.prereq_info.clear();
            self.append_prerequisites_block_with_sciences(&lines, sciences)?;
        }
        Ok(())
    }

    /// C++ `AIUpdateModuleData::parseLocomotorSet` via ThingTemplate Locomotor field.
    pub fn parse_locomotor_field(&mut self, value: &str) -> Result<(), String> {
        self.parse_locomotor_field_with_overrides(value, false)
    }
    pub(super) fn parse_locomotor_field_with_overrides(
        &mut self,
        value: &str,
        overrides_allowed: bool,
    ) -> Result<(), String> {
        let mut tokens = value.split_whitespace();
        let set_name = tokens
            .next()
            .ok_or_else(|| "Locomotor field missing set name".to_string())?;
        let names: Vec<AsciiString> = tokens
            .filter(|token| !token.is_empty() && !token.eq_ignore_ascii_case("None"))
            .map(AsciiString::from)
            .collect();
        if let Some(existing) = self.locomotor_sets.get(set_name) {
            if !existing.is_empty() && !overrides_allowed {
                return Err("re-specifying a LocomotorSet is no longer allowed".to_string());
            }
        }
        self.locomotor_sets
            .insert(set_name.to_string(), names.clone());
        self.write_locomotor_set_into_ai_module(set_name, &names, overrides_allowed)
    }

    /// C++ `ThingTemplate::friend_getAIModuleInfo`.
    pub fn friend_get_ai_module_info(&self) -> Option<&ModuleDataHandle> {
        for i in 0..self.behavior_module_info.get_count() {
            if let Some(data) = self.behavior_module_info.get_nth_data(i) {
                if data.read().is_ai_module_data() {
                    return Some(data);
                }
            }
        }
        None
    }

    fn write_locomotor_set_into_ai_module(
        &mut self,
        set_name: &str,
        names: &[AsciiString],
        overrides_allowed: bool,
    ) -> Result<(), String> {
        let Some(data) = self.friend_get_ai_module_info().cloned() else {
            // Transitional divergence tracked by hq-fgp6j: C++
            // ThingTemplate.cpp:1029-1040 returns NULL without typed AI module
            // data, and AIUpdate.cpp:145-149 then throws. Rust currently keeps
            // captured names for apply_stored_locomotors_to_ai_module after
            // registration; this fallback does not establish C++ admission
            // parity for a missing or not-yet-typed AIUpdate block.
            return Ok(());
        };
        let set = super::super::ai_update_data::LocomotorSetType::from_ini_name(set_name)
            .ok_or_else(|| format!("unknown Locomotor set {set_name}"))?;
        {
            let mut definition = data.write();
            if let Some(ai) = definition.ai_update_data_mut() {
                if ai.has_locomotor_set(set) && !overrides_allowed {
                    return Err("re-specifying a LocomotorSet is no longer allowed".to_string());
                }
                ai.set_locomotor_set_entries(
                    set,
                    names.iter().map(|name| name.as_str().into()).collect(),
                );
            }
        }
        self.behavior_module_info.replace_first_ai_module_data(data);
        Ok(())
    }

    /// Replay stored top-level Locomotor lines after behavior definitions are admitted.
    ///
    /// hq-fgp6j: C++ `AIUpdateModuleData::parseLocomotorSet` throws
    /// `INI_INVALID_DATA` when `friend_getAIModuleInfo` is NULL. Early parse may
    /// still capture set names before the AIUpdate Behavior is registered; at
    /// this finalize step a missing typed AI module is an admission failure.
    pub fn apply_stored_locomotors_to_ai_module(&mut self) -> Result<(), String> {
        if self.locomotor_sets.is_empty() {
            return Ok(());
        }
        if self.friend_get_ai_module_info().is_none() {
            return Err(format!(
                "Attempted to specify a locomotor for object {} without an AIUpdate block.",
                self.get_name()
            ));
        }
        let sets: Vec<(String, Vec<AsciiString>)> = self
            .locomotor_sets
            .iter()
            .map(|(set, names)| (set.clone(), names.clone()))
            .collect();
        for (set_name, names) in sets {
            self.write_locomotor_set_into_ai_module(&set_name, &names, true)?;
        }
        Ok(())
    }

    pub fn locomotor_sets(&self) -> &HashMap<String, Vec<AsciiString>> {
        &self.locomotor_sets
    }

    pub fn locomotor_set_names(&self, set: &str) -> Option<&[AsciiString]> {
        self.locomotor_sets.get(set).map(Vec::as_slice)
    }

    /// Find the best matching armor template set for the supplied flags.
    pub fn find_armor_template_set(&self, flags: &ArmorSetBitFlags) -> Option<&ArmorTemplateSet> {
        self.armor_template_set_finder
            .find_best(&self.armor_template_sets, flags)
    }
}
