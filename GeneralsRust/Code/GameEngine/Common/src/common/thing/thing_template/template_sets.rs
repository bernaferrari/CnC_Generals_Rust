//! Weapon and armor template sets, sparse-match impls, and subblock helpers.
use super::*;

impl SparseBitSet for BitFlags {
    fn bit_len(&self) -> usize {
        self.size()
    }

    fn bit_test(&self, index: usize) -> bool {
        self.test(index)
    }

    fn yes_match_count(&self, other: &Self) -> usize {
        self.count_intersection(other)
    }

    fn extraneous_yes_count(&self, other: &Self) -> usize {
        self.count_inverse_intersection(other)
    }
}

/// Weapon template set definition mirroring the legacy C++ structure.
#[derive(Debug, Clone)]
pub struct WeaponTemplateSet {
    /// Bit-flag mask describing when this weapon set applies.
    types: WeaponSetBitFlags,
    /// Optional weapon template names for each slot (PRIMARY, SECONDARY, TERTIARY).
    weapon_template_names: [Option<AsciiString>; WEAPON_SLOT_COUNT],
    /// Command source mask per slot mirroring auto-choose rules.
    auto_choose_masks: [u32; WEAPON_SLOT_COUNT],
    /// Preferred target kind mask per slot.
    preferred_against_masks: [crate::common::system::kind_of::KindOfMask; WEAPON_SLOT_COUNT],
    /// Whether reload times are shared across all slots in this set.
    is_reload_time_shared: bool,
    /// Whether weapon locks persist when switching to similar sets.
    is_weapon_lock_shared_across_sets: bool,
}

impl WeaponTemplateSet {
    /// Create an empty weapon template set with all flags cleared.
    pub fn new() -> Self {
        Self {
            types: create_weapon_set_flags(),
            weapon_template_names: [None, None, None],
            auto_choose_masks: [u32::MAX; WEAPON_SLOT_COUNT],
            preferred_against_masks: [crate::common::system::kind_of::KindOfMask::empty();
                WEAPON_SLOT_COUNT],
            is_reload_time_shared: false,
            is_weapon_lock_shared_across_sets: false,
        }
    }

    /// Reset the set to its default state.
    pub fn clear(&mut self) {
        self.types.clear();
        self.weapon_template_names = [None, None, None];
        self.auto_choose_masks = [u32::MAX; WEAPON_SLOT_COUNT];
        self.preferred_against_masks =
            [crate::common::system::kind_of::KindOfMask::empty(); WEAPON_SLOT_COUNT];
        self.is_reload_time_shared = false;
        self.is_weapon_lock_shared_across_sets = false;
    }

    /// Access the flag mask.
    pub fn types(&self) -> &WeaponSetBitFlags {
        &self.types
    }

    /// Mutable access to the flag mask for INI parsing and overrides.
    pub fn types_mut(&mut self) -> &mut WeaponSetBitFlags {
        &mut self.types
    }

    /// Inspect the configured weapon template name for a slot, if any.
    pub fn weapon_template_name(&self, slot: usize) -> Option<&AsciiString> {
        self.weapon_template_names
            .get(slot)
            .and_then(|name| name.as_ref())
    }

    /// Assign a weapon template name for the given slot.
    pub fn set_weapon_template_name(&mut self, slot: usize, name: Option<AsciiString>) {
        if let Some(entry) = self.weapon_template_names.get_mut(slot) {
            *entry = name;
        } else {
            debug_assert!(false, "weapon slot index out of range");
        }
    }

    /// Retrieve the auto-choose mask for a slot.
    pub fn auto_choose_mask(&self, slot: usize) -> u32 {
        self.auto_choose_masks
            .get(slot)
            .copied()
            .unwrap_or(u32::MAX)
    }

    /// Define the auto-choose mask for a slot.
    pub fn set_auto_choose_mask(&mut self, slot: usize, mask: u32) {
        if let Some(entry) = self.auto_choose_masks.get_mut(slot) {
            *entry = mask;
        } else {
            debug_assert!(false, "weapon slot index out of range");
        }
    }

    /// Retrieve the preferred target mask for a slot.
    pub fn preferred_against_mask(
        &self,
        slot: usize,
    ) -> crate::common::system::kind_of::KindOfMask {
        *self
            .preferred_against_masks
            .get(slot)
            .unwrap_or(&crate::common::system::kind_of::KindOfMask::empty())
    }

    /// Define the preferred target mask for a slot.
    pub fn set_preferred_against_mask(
        &mut self,
        slot: usize,
        mask: crate::common::system::kind_of::KindOfMask,
    ) {
        if let Some(entry) = self.preferred_against_masks.get_mut(slot) {
            *entry = mask;
        } else {
            debug_assert!(false, "weapon slot index out of range");
        }
    }

    /// Flag whether reload time should be shared across all weapons in this set.
    pub fn set_reload_time_shared(&mut self, shared: bool) {
        self.is_reload_time_shared = shared;
    }

    /// Check if reload time is shared across weapons.
    pub fn is_reload_time_shared(&self) -> bool {
        self.is_reload_time_shared
    }

    /// Flag whether weapon locks persist when switching sets.
    pub fn set_weapon_lock_shared_across_sets(&mut self, shared: bool) {
        self.is_weapon_lock_shared_across_sets = shared;
    }

    /// Check if weapon locks are shared across weapon sets.
    pub fn is_weapon_lock_shared_across_sets(&self) -> bool {
        self.is_weapon_lock_shared_across_sets
    }

    /// Check if any weapon templates are assigned in this set.
    pub fn has_any_weapons(&self) -> bool {
        self.weapon_template_names.iter().any(|name| name.is_some())
    }

    /// `SparseMatchFinder` compatibility: number of "yes" condition blocks.
    pub fn conditions_yes_count(&self) -> usize {
        1
    }

    /// Access the `index`th "yes" condition block.
    pub fn nth_conditions_yes(&self, index: usize) -> &WeaponSetBitFlags {
        debug_assert!(index == 0, "WeaponTemplateSet exposes a single YES set");
        &self.types
    }
}

impl Default for WeaponTemplateSet {
    fn default() -> Self {
        Self::new()
    }
}

impl SparseMatchCandidate<WeaponSetBitFlags> for WeaponTemplateSet {
    fn conditions_yes_count(&self) -> usize {
        WeaponTemplateSet::conditions_yes_count(self)
    }

    fn nth_conditions_yes(&self, index: usize) -> &WeaponSetBitFlags {
        WeaponTemplateSet::nth_conditions_yes(self, index)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WeaponSetDefinition {
    conditions: Vec<String>,
    weapon_names: [Option<AsciiString>; WEAPON_SLOT_COUNT],
    auto_choose_masks: [Option<u32>; WEAPON_SLOT_COUNT],
    preferred_against_masks:
        [Option<crate::common::system::kind_of::KindOfMask>; WEAPON_SLOT_COUNT],
    share_reload_time: Option<bool>,
    share_weapon_lock: Option<bool>,
}

impl WeaponSetDefinition {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_condition<S: AsRef<str>>(&mut self, condition: S) {
        let token = condition.as_ref().trim();
        if token.is_empty() {
            return;
        }
        self.conditions.push(token.to_ascii_uppercase());
    }

    pub fn set_weapon_name(&mut self, slot: usize, name: Option<AsciiString>) {
        if slot < WEAPON_SLOT_COUNT {
            self.weapon_names[slot] =
                name.and_then(|value| if value.is_empty() { None } else { Some(value) });
        } else {
            debug_assert!(
                false,
                "weapon slot out of range in WeaponSetDefinition::set_weapon_name"
            );
        }
    }

    pub fn set_weapon_name_str(&mut self, slot: usize, name: Option<&str>) {
        self.set_weapon_name(slot, name.map(AsciiString::from));
    }

    pub fn set_auto_choose_mask(&mut self, slot: usize, mask: Option<u32>) {
        if slot < WEAPON_SLOT_COUNT {
            self.auto_choose_masks[slot] = mask;
        } else {
            debug_assert!(
                false,
                "weapon slot out of range in WeaponSetDefinition::set_auto_choose_mask"
            );
        }
    }

    pub fn set_preferred_against_mask(
        &mut self,
        slot: usize,
        mask: Option<crate::common::system::kind_of::KindOfMask>,
    ) {
        if slot < WEAPON_SLOT_COUNT {
            self.preferred_against_masks[slot] = mask;
        } else {
            debug_assert!(
                false,
                "weapon slot out of range in WeaponSetDefinition::set_preferred_against_mask"
            );
        }
    }

    pub fn set_share_reload_time(&mut self, shared: Option<bool>) {
        self.share_reload_time = shared;
    }

    pub fn set_share_weapon_lock(&mut self, shared: Option<bool>) {
        self.share_weapon_lock = shared;
    }

    pub fn apply_to(&self, set: &mut WeaponTemplateSet) -> Result<(), String> {
        set.clear();
        {
            let flags = set.types_mut();
            for condition in &self.conditions {
                if condition.is_empty() {
                    continue;
                }
                if !flags.set_bit_by_name(condition) {
                    return Err(format!("Unknown weapon set condition '{}'", condition));
                }
            }
        }

        for slot in 0..WEAPON_SLOT_COUNT {
            if let Some(name) = &self.weapon_names[slot] {
                set.set_weapon_template_name(slot, Some(name.clone()));
            }
            if let Some(mask) = self.auto_choose_masks[slot] {
                set.set_auto_choose_mask(slot, mask);
            }
            if let Some(mask) = self.preferred_against_masks[slot] {
                set.set_preferred_against_mask(slot, mask);
            }
        }

        if let Some(shared) = self.share_reload_time {
            set.set_reload_time_shared(shared);
        }
        if let Some(shared) = self.share_weapon_lock {
            set.set_weapon_lock_shared_across_sets(shared);
        }

        Ok(())
    }
}

pub(crate) fn parse_bool_field(value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" => Ok(true),
        "false" | "no" | "0" => Ok(false),
        _ => Err(format!("Invalid boolean value '{}'", value)),
    }
}

pub(crate) fn parse_u32_field(value: &str) -> Result<u32, String> {
    let v = value.trim();
    if v.is_empty() {
        return Err("Empty integer value".to_string());
    }
    if let Some(stripped) = v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        u32::from_str_radix(stripped, 16).map_err(|_| format!("Invalid hex value '{}'", value))
    } else {
        v.parse::<u32>()
            .map_err(|_| format!("Invalid integer value '{}'", value))
    }
}

pub(crate) fn split_weapon_condition_tokens(value: &str) -> Vec<String> {
    value
        .split(|c: char| c == '|' || c == ',' || c.is_whitespace())
        .filter_map(|token| {
            let trimmed = token.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_ascii_uppercase())
            }
        })
        .collect()
}

#[derive(Debug, Clone)]
pub(super) struct IndexedSubblockField {
    pub(super) repeat_index: usize,
    pub(super) field: String,
    pub(super) value: String,
}

pub(super) fn indexed_subblock_field_order(field: &str) -> usize {
    match field {
        "Conditions" => 0,
        "Weapon" | "Armor" => 1,
        "AutoChooseSources" | "DamageFX" => 2,
        "PreferredAgainst" => 3,
        "ShareWeaponReloadTime" => 4,
        "WeaponLockSharedAcrossSets" => 5,
        _ => usize::MAX,
    }
}

pub(super) fn collect_indexed_subblocks(
    properties: &HashMap<String, String>,
    prefix: &str,
) -> BTreeMap<usize, Vec<IndexedSubblockField>> {
    let mut blocks: BTreeMap<usize, Vec<IndexedSubblockField>> = BTreeMap::new();

    for (key, value) in properties {
        if key.ends_with(".__declaration_order")
            || properties.contains_key(&format!("{key}.__declaration_order"))
        {
            continue;
        }
        let Some(rest) = key.strip_prefix(prefix) else {
            continue;
        };
        let digit_len = rest
            .chars()
            .take_while(|character| character.is_ascii_digit())
            .count();
        if digit_len == 0 {
            continue;
        }
        let (index_text, field_text) = rest.split_at(digit_len);
        let Some(field_text) = field_text.strip_prefix('.') else {
            continue;
        };
        let Ok(block_index) = index_text.parse::<usize>() else {
            continue;
        };
        let (field, repeat_index) = if let Some((field, repeat)) = field_text.rsplit_once('#') {
            (field, repeat.parse::<usize>().unwrap_or(0))
        } else {
            (field_text, 0)
        };
        blocks
            .entry(block_index)
            .or_default()
            .push(IndexedSubblockField {
                repeat_index,
                field: field.to_string(),
                value: value.clone(),
            });
    }

    for fields in blocks.values_mut() {
        fields.sort_by(|left, right| {
            (
                left.repeat_index,
                indexed_subblock_field_order(&left.field),
                left.field.as_str(),
            )
                .cmp(&(
                    right.repeat_index,
                    indexed_subblock_field_order(&right.field),
                    right.field.as_str(),
                ))
        });
    }

    blocks
}

pub(super) fn collect_named_subblock_fields(
    properties: &HashMap<String, String>,
    prefix: &str,
) -> Vec<IndexedSubblockField> {
    object_ini_fields::named_subblock_fields(properties, prefix)
        .into_iter()
        .map(|(field, value)| IndexedSubblockField {
            repeat_index: property_repeat_index(field),
            field: property_base_key(field).to_owned(),
            value: value.to_owned(),
        })
        .collect()
}

fn parse_weapon_slot(token: &str) -> Result<usize, String> {
    match token.to_ascii_uppercase().as_str() {
        "PRIMARY" => Ok(0),
        "SECONDARY" => Ok(1),
        "TERTIARY" => Ok(2),
        _ => Err(format!("Unknown weapon slot '{}'", token)),
    }
}

pub(super) fn parse_slot_prefixed_value(value: &str) -> Result<(usize, String), String> {
    let mut parts = value.split_whitespace();
    let slot = parts
        .next()
        .ok_or_else(|| "Missing weapon slot".to_string())
        .and_then(parse_weapon_slot)?;
    let remainder = parts.collect::<Vec<_>>().join(" ");
    Ok((slot, remainder))
}

pub(super) fn parse_command_source_mask(value: &str) -> Result<u32, String> {
    let mut mask = 0u32;
    for token in split_weapon_condition_tokens(value) {
        match token.as_str() {
            "NONE" => {}
            "FROM_PLAYER" => mask |= 1 << 0,
            "FROM_SCRIPT" => mask |= 1 << 1,
            "FROM_AI" => mask |= 1 << 2,
            "FROM_DOZER" => mask |= 1 << 3,
            "DEFAULT_SWITCH_WEAPON" => mask |= 1 << 4,
            other => return Err(format!("Unknown command source '{}'", other)),
        }
    }
    Ok(mask)
}

pub(super) fn parse_kindof_mask(
    value: &str,
) -> Result<crate::common::system::kind_of::KindOfMask, String> {
    crate::common::system::kind_of::KindOfMask::parse_ini(
        crate::common::system::kind_of::KindOfMask::empty(),
        value,
    )
}

pub(super) fn apply_flag_tokens(
    flags: &mut BitFlags,
    value: &str,
    field_name: &str,
) -> Result<(), String> {
    flags.clear();
    for token in split_weapon_condition_tokens(value) {
        if token == "NONE" {
            continue;
        }
        if !flags.set_bit_by_name(&token) {
            return Err(format!("Unknown {} condition '{}'", field_name, token));
        }
    }
    Ok(())
}

/// Armor template set definition mirroring the legacy C++ structure.
#[derive(Debug, Clone)]
pub struct ArmorTemplateSet {
    /// Bit-flag mask describing when this armor template applies.
    types: ArmorSetBitFlags,
    /// Optional armor template name referenced in `GameLogic::TheArmorStore`.
    armor_template_name: Option<AsciiString>,
    /// Optional damage FX block name resolved through the shared DamageFX store.
    damage_fx_name: Option<AsciiString>,
}

impl ArmorTemplateSet {
    /// Create an empty armor template set with all flags cleared.
    pub fn new() -> Self {
        Self {
            types: create_armor_set_flags(),
            armor_template_name: None,
            damage_fx_name: None,
        }
    }

    /// Reset the set back to its default state.
    pub fn clear(&mut self) {
        self.types.clear();
        self.armor_template_name = None;
        self.damage_fx_name = None;
    }

    /// Access the flag mask.
    pub fn types(&self) -> &ArmorSetBitFlags {
        &self.types
    }

    /// Mutable access to the flag mask for INI parsing and overrides.
    pub fn types_mut(&mut self) -> &mut ArmorSetBitFlags {
        &mut self.types
    }

    /// Assign the armor template name (case-preserving).
    pub fn set_armor_template_name(&mut self, name: Option<AsciiString>) {
        self.armor_template_name = name;
    }

    /// Retrieve the configured armor template name, if any.
    pub fn armor_template_name(&self) -> Option<&AsciiString> {
        self.armor_template_name.as_ref()
    }

    /// Assign the damage FX name associated with this set.
    pub fn set_damage_fx_name(&mut self, name: Option<AsciiString>) {
        self.damage_fx_name = name;
    }

    /// Inspect the configured damage FX name, if present.
    pub fn damage_fx_name(&self) -> Option<&AsciiString> {
        self.damage_fx_name.as_ref()
    }

    /// `SparseMatchFinder` compatibility: number of "yes" condition blocks.
    pub fn conditions_yes_count(&self) -> usize {
        1
    }

    /// Access the `index`th "yes" condition block.
    pub fn nth_conditions_yes(&self, index: usize) -> &ArmorSetBitFlags {
        debug_assert!(index == 0, "ArmorTemplateSet exposes a single YES set");
        &self.types
    }
}

impl Default for ArmorTemplateSet {
    fn default() -> Self {
        Self::new()
    }
}

impl SparseMatchCandidate<ArmorSetBitFlags> for ArmorTemplateSet {
    fn conditions_yes_count(&self) -> usize {
        ArmorTemplateSet::conditions_yes_count(self)
    }

    fn nth_conditions_yes(&self, index: usize) -> &ArmorSetBitFlags {
        ArmorTemplateSet::nth_conditions_yes(self, index)
    }
}
