//! Typed source contracts for C++ `FireWeaponWhenDamagedBehavior` and
//! `FireWeaponWhenDeadBehavior`.
//!
//! The receiving Object owns the runtime bundle. Damaged behaviors retain
//! independent weapon state; dead behaviors retain UpgradeMux state and
//! create an ephemeral weapon for each applicable death callback.
//!
//! C++ references:
//! - `FireWeaponWhenDamagedBehavior.{h,cpp}`
//! - `FireWeaponWhenDeadBehavior.{h,cpp}`
//! - `Weapon::xfer` (`Weapon.cpp`, version 3)
//! - `UpgradeMux` / `DieMuxData`

use crate::assets::BehaviorModuleDefinition;
use crate::game_logic::host_enum_table_residual::{
    DAMAGE_NUM_TYPES, DEATH_NUM_TYPES, OBJECT_STATUS_COUNT, VETERANCY_LEVEL_COUNT,
    damage_type_bit_name_index, death_type_name_index, object_status_bit_name_index,
    veterancy_level_name_index,
};

pub use generals_sim::weapon::temporary::{
    FireWeaponBodyDamageState, FireWeaponDamageTypeMask, FireWeaponDeathTypeMask,
    FireWeaponObjectStatusMask, FireWeaponUpgradeMuxMetadata, FireWeaponVeterancyLevelMask,
    FireWeaponWhenDamagedMetadata, FireWeaponWhenDamagedRuntimeState,
    FireWeaponWhenDamagedWeaponRole, FireWeaponWhenDeadEphemeralWeaponSpec,
    FireWeaponWhenDeadMetadata, FireWeaponWhenDeadRuntimeState, TEMPORARY_WEAPON_NO_MAX_SHOTS_LIMIT,
    TemporaryWeaponConstructionDefaults, TemporaryWeaponRuntimeBundle, TemporaryWeaponRuntimeKey,
    TemporaryWeaponRuntimeSpec, TemporaryWeaponRuntimeState, TemporaryWeaponSlot, TemporaryWeaponStatus,
};
#[cfg(test)]
use crate::game_logic::ObjectId;

/// Construct private weapons for a standalone Object using its compatibility store.
pub(crate) fn standalone_temporary_weapon_runtime(
    template: &crate::game_logic::ThingTemplate,
    frame: u32,
) -> TemporaryWeaponRuntimeBundle {
    TemporaryWeaponRuntimeBundle::from_metadata(
        &template.weapons.fire_weapon_when_damaged_behaviors,
        &template.weapons.fire_weapon_when_dead_behaviors,
        frame,
        temporary_weapon_defaults_for_name,
    )
}

/// Resolve authored construction fields from the authoritative GameLogic
/// WeaponStore.  The returned name is only a diagnostic identity; all fields
/// used by construction/reload come from the store record itself.
fn temporary_weapon_defaults_for_name(name: &str) -> Option<TemporaryWeaponConstructionDefaults> {
    gamelogic::weapon::with_weapon_store(|store| {
        store
            .find_weapon_template(name)
            .map(|template| TemporaryWeaponConstructionDefaults::from_weapon_template(template))
    })
    .ok()
    .flatten()
}

fn source_tokens(value: &str) -> impl Iterator<Item = &str> {
    // `IniParser` has already removed ordinary inline comments.  Keeping this
    // small trim makes direct parser tests and callers with a retained `;`
    // comment behave like C++ tokenization without treating punctuation as an
    // invented upgrade/weapon name.
    value
        .split(';')
        .next()
        .unwrap_or_default()
        .split(|character: char| character.is_ascii_whitespace() || character == '=')
        .filter(|token| !token.is_empty())
}

fn first_source_token(value: &str) -> Option<&str> {
    source_tokens(value).next()
}

fn parse_cxx_bool(value: &str) -> Option<bool> {
    match first_source_token(value)?.to_ascii_lowercase().as_str() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

/// Return the decimal prefix consumed by C++ `sscanf(token, "%f", ...)`.
/// `scanReal` deliberately does not require the token to end at the numeric
/// value, so a Rust `str::parse` of the whole token would be too strict for
/// source compatibility (for example, C++ accepts `7.5f`). Hexadecimal
/// floating literals are outside this bounded source parser because they do
/// not occur in the GeneralsMD Object INI data.
fn cxx_decimal_real_prefix(token: &str) -> Option<&str> {
    let bytes = token.as_bytes();
    let mut index = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        index += 1;
    }

    let integer_start = index;
    while matches!(bytes.get(index), Some(byte) if byte.is_ascii_digit()) {
        index += 1;
    }
    let mut has_digits = index != integer_start;

    if matches!(bytes.get(index), Some(b'.')) {
        index += 1;
        let fraction_start = index;
        while matches!(bytes.get(index), Some(byte) if byte.is_ascii_digit()) {
            index += 1;
        }
        has_digits |= index != fraction_start;
    }
    if !has_digits {
        return None;
    }

    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        let exponent_start = index;
        index += 1;
        if matches!(bytes.get(index), Some(b'+' | b'-')) {
            index += 1;
        }
        let exponent_digits_start = index;
        while matches!(bytes.get(index), Some(byte) if byte.is_ascii_digit()) {
            index += 1;
        }
        // An incomplete exponent does not form part of the matched decimal
        // prefix.  Preserve the valid mantissa instead of rejecting it.
        if index == exponent_digits_start {
            index = exponent_start;
        }
    }

    token.get(..index)
}

fn parse_cxx_real(value: &str) -> Option<f32> {
    let token = first_source_token(value)?;
    let prefix = cxx_decimal_real_prefix(token)?;
    prefix.parse::<f32>().ok()
}

fn parse_source_reference(value: &str) -> Option<Option<String>> {
    let token = first_source_token(value)?;
    Some((!token.eq_ignore_ascii_case("none")).then(|| token.to_string()))
}

fn parse_source_vector(value: &str) -> Vec<String> {
    source_tokens(value).map(str::to_string).collect()
}

fn parse_upgrade_mux(module: &BehaviorModuleDefinition) -> Option<FireWeaponUpgradeMuxMetadata> {
    let fx_list_upgrade = match module.attribute("FXListUpgrade") {
        Some(value) => parse_source_reference(value)?,
        None => None,
    };
    let requires_all_triggers = match module.attribute("RequiresAllTriggers") {
        Some(value) => parse_cxx_bool(value)?,
        None => false,
    };
    Some(FireWeaponUpgradeMuxMetadata {
        triggered_by: module
            .attribute("TriggeredBy")
            .map(parse_source_vector)
            .unwrap_or_default(),
        conflicts_with: module
            .attribute("ConflictsWith")
            .map(parse_source_vector)
            .unwrap_or_default(),
        removes_upgrades: module
            .attribute("RemovesUpgrades")
            .map(parse_source_vector)
            .unwrap_or_default(),
        fx_list_upgrade,
        requires_all_triggers,
    })
}

fn module_has_only_known_fields(module: &BehaviorModuleDefinition, known_fields: &[&str]) -> bool {
    // C++ `initFromINIMulti` rejects an unknown field in the behavior block.
    // This matters even while the record is inert: retaining a malformed
    // custom module as if it were a valid retail contract would let a future
    // runtime path gain authority from data C++ would not load.
    module.attributes.keys().all(|field| {
        known_fields
            .iter()
            .any(|known| field.eq_ignore_ascii_case(known))
    })
}

const FIRE_WEAPON_WHEN_DAMAGED_FIELDS: &[&str] = &[
    "StartsActive",
    "ReactionWeaponPristine",
    "ReactionWeaponDamaged",
    "ReactionWeaponReallyDamaged",
    "ReactionWeaponRubble",
    "ContinuousWeaponPristine",
    "ContinuousWeaponDamaged",
    "ContinuousWeaponReallyDamaged",
    "ContinuousWeaponRubble",
    "DamageTypes",
    "DamageAmount",
    "TriggeredBy",
    "ConflictsWith",
    "RemovesUpgrades",
    "FXListUpgrade",
    "RequiresAllTriggers",
];

const FIRE_WEAPON_WHEN_DEAD_FIELDS: &[&str] = &[
    "StartsActive",
    "DeathWeapon",
    "TriggeredBy",
    "ConflictsWith",
    "RemovesUpgrades",
    "FXListUpgrade",
    "RequiresAllTriggers",
    "DeathTypes",
    "VeterancyLevels",
    "ExemptStatus",
    "RequiredStatus",
];

fn parse_cxx_all_plus_minus_mask(
    value: &str,
    all_mask: u64,
    bit_count: u32,
    lookup: impl Fn(&str) -> Option<usize>,
) -> Option<u64> {
    // `INI::parseDamageTypeFlags`, `parseDeathTypeFlags`, and
    // `parseVeterancyLevelFlags` all start at ALL and accept only ALL/NONE or
    // +/- entries.  Bare names are intentionally invalid.
    let mut mask = all_mask;
    let mut found_token = false;
    for token in source_tokens(value) {
        found_token = true;
        if token.eq_ignore_ascii_case("all") {
            mask = all_mask;
            continue;
        }
        if token.eq_ignore_ascii_case("none") {
            mask = 0;
            continue;
        }
        let (add, name) = match token.as_bytes().first() {
            Some(b'+') => (true, &token[1..]),
            Some(b'-') => (false, &token[1..]),
            _ => return None,
        };
        let bit = lookup(name)?;
        if bit >= bit_count as usize {
            return None;
        }
        let flag = 1u64 << bit;
        if add {
            mask |= flag;
        } else {
            mask &= !flag;
        }
    }
    found_token.then_some(mask & all_mask)
}

pub(crate) fn parse_cxx_object_status_mask(value: &str) -> Option<FireWeaponObjectStatusMask> {
    // This mirrors `BitFlags<OBJECT_STATUS_COUNT>::parse`, including its
    // normal-vs-+/- mode rule.  `NONE` ends parsing after clearing, just as
    // the C++ loop breaks rather than examining later tokens.
    let mut mask = 0u64;
    let mut found_normal = false;
    let mut found_add_or_sub = false;
    for token in source_tokens(value) {
        if token.eq_ignore_ascii_case("none") {
            if found_normal || found_add_or_sub {
                return None;
            }
            mask = 0;
            break;
        }

        let (operation, name) = match token.as_bytes().first() {
            Some(b'+') => {
                if found_normal {
                    return None;
                }
                found_add_or_sub = true;
                (Some(true), &token[1..])
            }
            Some(b'-') => {
                if found_normal {
                    return None;
                }
                found_add_or_sub = true;
                (Some(false), &token[1..])
            }
            _ => {
                if found_add_or_sub {
                    return None;
                }
                if !found_normal {
                    mask = 0;
                }
                found_normal = true;
                (None, token)
            }
        };
        let bit = object_status_bit_name_index(name)?;
        if bit >= OBJECT_STATUS_COUNT as usize {
            return None;
        }
        let flag = 1u64 << bit;
        match operation {
            Some(true) | None => mask |= flag,
            Some(false) => mask &= !flag,
        }
    }
    Some(FireWeaponObjectStatusMask(
        mask & FireWeaponObjectStatusMask::ALL.0,
    ))
}

/// Parse exactly one retained `FireWeaponWhenDamagedBehavior` source module.
/// `None` means either a nonmatching class or malformed fields.  The caller
/// intentionally fails closed for malformed metadata rather than letting a
/// template-name residual manufacture live authority.
pub fn parse_fire_weapon_when_damaged_metadata(
    module: &BehaviorModuleDefinition,
    source_index: usize,
) -> Option<FireWeaponWhenDamagedMetadata> {
    if !module
        .class_name
        .eq_ignore_ascii_case("FireWeaponWhenDamagedBehavior")
    {
        return None;
    }
    if !module_has_only_known_fields(module, FIRE_WEAPON_WHEN_DAMAGED_FIELDS) {
        return None;
    }

    let module_source_index = u32::try_from(source_index).ok()?;
    let starts_active = match module.attribute("StartsActive") {
        Some(value) => parse_cxx_bool(value)?,
        None => false,
    };
    let damage_types = match module.attribute("DamageTypes") {
        Some(value) => FireWeaponDamageTypeMask(parse_cxx_all_plus_minus_mask(
            value,
            FireWeaponDamageTypeMask::ALL.0,
            DAMAGE_NUM_TYPES,
            damage_type_bit_name_index,
        )?),
        None => FireWeaponDamageTypeMask::ALL,
    };
    let damage_amount = match module.attribute("DamageAmount") {
        Some(value) => parse_cxx_real(value)?,
        None => 0.0,
    };

    let mut weapon_template_names: [Option<String>; 8] = std::array::from_fn(|_| None);
    let fields = [
        (
            FireWeaponWhenDamagedWeaponRole::ReactionPristine,
            "ReactionWeaponPristine",
        ),
        (
            FireWeaponWhenDamagedWeaponRole::ReactionDamaged,
            "ReactionWeaponDamaged",
        ),
        (
            FireWeaponWhenDamagedWeaponRole::ReactionReallyDamaged,
            "ReactionWeaponReallyDamaged",
        ),
        (
            FireWeaponWhenDamagedWeaponRole::ReactionRubble,
            "ReactionWeaponRubble",
        ),
        (
            FireWeaponWhenDamagedWeaponRole::ContinuousPristine,
            "ContinuousWeaponPristine",
        ),
        (
            FireWeaponWhenDamagedWeaponRole::ContinuousDamaged,
            "ContinuousWeaponDamaged",
        ),
        (
            FireWeaponWhenDamagedWeaponRole::ContinuousReallyDamaged,
            "ContinuousWeaponReallyDamaged",
        ),
        (
            FireWeaponWhenDamagedWeaponRole::ContinuousRubble,
            "ContinuousWeaponRubble",
        ),
    ];
    for (role, field) in fields {
        weapon_template_names[role.index()] = match module.attribute(field) {
            Some(value) => parse_source_reference(value)?,
            None => None,
        };
    }

    Some(FireWeaponWhenDamagedMetadata {
        module_source_index,
        module_tag: module.module_tag.clone(),
        starts_active,
        damage_types,
        damage_amount,
        upgrade_mux: parse_upgrade_mux(module)?,
        weapon_template_names,
    })
}

/// Parse exactly one retained `FireWeaponWhenDeadBehavior` source module.
/// See [`parse_fire_weapon_when_damaged_metadata`] for malformed-field policy.
pub fn parse_fire_weapon_when_dead_metadata(
    module: &BehaviorModuleDefinition,
    source_index: usize,
) -> Option<FireWeaponWhenDeadMetadata> {
    if !module
        .class_name
        .eq_ignore_ascii_case("FireWeaponWhenDeadBehavior")
    {
        return None;
    }
    if !module_has_only_known_fields(module, FIRE_WEAPON_WHEN_DEAD_FIELDS) {
        return None;
    }

    let module_source_index = u32::try_from(source_index).ok()?;
    let starts_active = match module.attribute("StartsActive") {
        Some(value) => parse_cxx_bool(value)?,
        None => false,
    };
    let death_weapon = match module.attribute("DeathWeapon") {
        Some(value) => parse_source_reference(value)?,
        None => None,
    };
    let death_types = match module.attribute("DeathTypes") {
        Some(value) => FireWeaponDeathTypeMask(
            u32::try_from(parse_cxx_all_plus_minus_mask(
                value,
                u64::from(FireWeaponDeathTypeMask::ALL.0),
                DEATH_NUM_TYPES,
                death_type_name_index,
            )?)
            .ok()?,
        ),
        None => FireWeaponDeathTypeMask::ALL,
    };
    let veterancy_levels = match module.attribute("VeterancyLevels") {
        Some(value) => FireWeaponVeterancyLevelMask(
            u8::try_from(parse_cxx_all_plus_minus_mask(
                value,
                u64::from(FireWeaponVeterancyLevelMask::ALL.0),
                VETERANCY_LEVEL_COUNT,
                veterancy_level_name_index,
            )?)
            .ok()?,
        ),
        None => FireWeaponVeterancyLevelMask::ALL,
    };
    let exempt_status = match module.attribute("ExemptStatus") {
        Some(value) => parse_cxx_object_status_mask(value)?,
        None => FireWeaponObjectStatusMask::NONE,
    };
    let required_status = match module.attribute("RequiredStatus") {
        Some(value) => parse_cxx_object_status_mask(value)?,
        None => FireWeaponObjectStatusMask::NONE,
    };

    Some(FireWeaponWhenDeadMetadata {
        module_source_index,
        module_tag: module.module_tag.clone(),
        starts_active,
        death_weapon,
        upgrade_mux: parse_upgrade_mux(module)?,
        death_types,
        veterancy_levels,
        exempt_status,
        required_status,
    })
}

impl crate::game_logic::GameLogic {
    /// Resolve constructor facts from this session before Object owns a Weapon.
    /// Only uncaptured value/tool compatibility may consult the old store.
    pub(crate) fn temporary_weapon_runtime_for_template(
        &self,
        template: &crate::game_logic::ThingTemplate,
        frame: u32,
    ) -> TemporaryWeaponRuntimeBundle {
        if self.definitions.object_content.receiving_module_content.is_some() || self.rules.combat_rules.weapon_definitions.is_some() {
            TemporaryWeaponRuntimeBundle::from_metadata(
                &template.weapons.fire_weapon_when_damaged_behaviors,
                &template.weapons.fire_weapon_when_dead_behaviors,
                frame,
                |name| {
                    self.rules.combat_rules.weapon_definitions
                        .as_ref()
                        .and_then(|catalog| catalog.get(&name.trim().to_ascii_lowercase()))
                        .map(|definition| {
                            TemporaryWeaponConstructionDefaults::from_weapon_template(definition)
                        })
                },
            )
        } else {
            standalone_temporary_weapon_runtime(template, frame)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn module(
        class_name: &str,
        module_tag: Option<&str>,
        fields: &[(&str, &str)],
    ) -> BehaviorModuleDefinition {
        BehaviorModuleDefinition {
            class_name: class_name.to_string(),
            module_tag: module_tag.map(str::to_string),
            attributes: fields
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect::<HashMap<_, _>>(),
        }
    }

    #[test]
    fn parses_cxx_defaults_and_all_none_plus_minus_masks() {
        assert_eq!(std::mem::size_of::<TemporaryWeaponSlot>(), 4);
        assert_eq!(std::mem::size_of::<TemporaryWeaponStatus>(), 4);

        let damaged = module(
            "FireWeaponWhenDamagedBehavior",
            Some("ModuleTag_Fire"),
            &[
                ("StartsActive", "Yes"),
                ("DamageTypes", "NONE +FLAME +POISON -FLAME"),
                // `INI::scanReal` delegates to `sscanf("%f")`, which
                // accepts this numeric prefix instead of requiring whole
                // token consumption.
                ("DamageAmount", "7.5f"),
                ("ReactionWeaponDamaged", "SharedTempWeapon"),
                ("ContinuousWeaponDamaged", "SharedTempWeapon"),
                ("TriggeredBy", "Upgrade_A Upgrade_B"),
                ("ConflictsWith", "Upgrade_C"),
                ("RemovesUpgrades", "Upgrade_D"),
                ("FXListUpgrade", "UpgradeFX"),
                ("RequiresAllTriggers", "Yes"),
            ],
        );
        let parsed = parse_fire_weapon_when_damaged_metadata(&damaged, 12).expect("metadata");
        assert_eq!(parsed.module_source_index, 12);
        assert!(parsed.starts_active);
        assert_eq!(parsed.damage_types.0, 1u64 << 9, "POISON only");
        assert_eq!(parsed.damage_amount, 7.5);
        assert_eq!(
            parsed.weapon_template_name(FireWeaponWhenDamagedWeaponRole::ReactionDamaged),
            Some("SharedTempWeapon")
        );
        assert_eq!(
            parsed.weapon_template_name(FireWeaponWhenDamagedWeaponRole::ContinuousDamaged),
            Some("SharedTempWeapon")
        );
        assert_eq!(parsed.upgrade_mux.triggered_by, ["Upgrade_A", "Upgrade_B"]);
        assert_eq!(parsed.upgrade_mux.conflicts_with, ["Upgrade_C"]);
        assert_eq!(parsed.upgrade_mux.removes_upgrades, ["Upgrade_D"]);
        assert_eq!(
            parsed.upgrade_mux.fx_list_upgrade.as_deref(),
            Some("UpgradeFX")
        );
        assert!(parsed.upgrade_mux.requires_all_triggers);

        let dead = module(
            "FireWeaponWhenDeadBehavior",
            None,
            &[
                ("DeathWeapon", "DeathTempWeapon"),
                ("DeathTypes", "NONE +EXPLODED"),
                ("VeterancyLevels", "NONE +VETERAN +HEROIC"),
                ("ExemptStatus", "+UNDER_CONSTRUCTION"),
                ("RequiredStatus", "DEPLOYED"),
            ],
        );
        let dead = parse_fire_weapon_when_dead_metadata(&dead, 4).expect("metadata");
        assert_eq!(dead.death_types.0, 1u32 << 4);
        assert_eq!(dead.veterancy_levels.0, (1u8 << 1) | (1u8 << 3));
        assert!(dead.exempt_status.contains_ordinal(3));
        assert!(dead.required_status.contains_ordinal(44));
        assert!(dead.die_mux_allows(4, 1, 1u64 << 44));
        assert!(!dead.die_mux_allows(4, 1, (1u64 << 44) | (1u64 << 3)));
        assert!(
            FireWeaponWhenDeadRuntimeState {
                module_source_index: 4,
                upgrade_executed: true,
            }
            .belongs_to_metadata(&dead)
        );

        let defaults = module("FireWeaponWhenDamagedBehavior", None, &[]);
        let defaults = parse_fire_weapon_when_damaged_metadata(&defaults, 0).expect("defaults");
        assert_eq!(defaults.damage_types, FireWeaponDamageTypeMask::ALL);
        assert_eq!(defaults.damage_amount, 0.0);
        assert!(!defaults.starts_active);
    }

    /// C++ FireWeaponWhenDeadBehavior.cpp:81-88 / UpgradeMux wouldUpgrade.
    #[test]
    fn upgrade_mux_triggered_by_and_conflicts_use_owned_names() {
        let mux = FireWeaponUpgradeMuxMetadata {
            triggered_by: vec!["Upgrade_HE".into()],
            conflicts_with: vec!["Upgrade_Bio".into()],
            ..Default::default()
        };
        assert!(!mux.conflicts_with_owned(&[]));
        assert!(mux.conflicts_with_owned(&["Upgrade_Bio"]));
        assert!(!mux.triggered_by_owned(&[]));
        assert!(mux.triggered_by_owned(&["Upgrade_HE"]));
    }

    #[test]
    fn rejects_non_cxx_flag_or_bool_syntax_instead_of_guessing() {
        let bare_damage = module(
            "FireWeaponWhenDamagedBehavior",
            None,
            &[("DamageTypes", "FLAME")],
        );
        assert!(parse_fire_weapon_when_damaged_metadata(&bare_damage, 0).is_none());

        let empty_damage = module(
            "FireWeaponWhenDamagedBehavior",
            None,
            &[("DamageTypes", "")],
        );
        assert!(parse_fire_weapon_when_damaged_metadata(&empty_damage, 0).is_none());

        let comma_delimited_damage = module(
            "FireWeaponWhenDamagedBehavior",
            None,
            &[("DamageTypes", "NONE,+FLAME")],
        );
        assert!(parse_fire_weapon_when_damaged_metadata(&comma_delimited_damage, 0).is_none());

        let lenient_bool = module(
            "FireWeaponWhenDeadBehavior",
            None,
            &[("StartsActive", "true")],
        );
        assert!(parse_fire_weapon_when_dead_metadata(&lenient_bool, 0).is_none());

        let mixed_status = module(
            "FireWeaponWhenDeadBehavior",
            None,
            &[("RequiredStatus", "+DEPLOYED UNDER_CONSTRUCTION")],
        );
        assert!(parse_fire_weapon_when_dead_metadata(&mixed_status, 0).is_none());

        let unknown_cxx_field = module(
            "FireWeaponWhenDamagedBehavior",
            None,
            &[("ReactionDamaged", "not a C++ module-data field")],
        );
        assert!(parse_fire_weapon_when_damaged_metadata(&unknown_cxx_field, 0).is_none());
    }

    #[test]
    fn same_template_specs_and_states_remain_independently_addressable() {
        let metadata = parse_fire_weapon_when_damaged_metadata(
            &module(
                "FireWeaponWhenDamagedBehavior",
                None,
                &[
                    ("ReactionWeaponDamaged", "SharedTempWeapon"),
                    ("ContinuousWeaponDamaged", "SharedTempWeapon"),
                ],
            ),
            9,
        )
        .expect("metadata");
        let specs = metadata.runtime_specs();
        assert_eq!(specs.len(), 2);
        assert_ne!(specs[0].key, specs[1].key);
        assert_eq!(specs[0].weapon_template_name, specs[1].weapon_template_name);
        assert!(
            specs
                .iter()
                .all(|spec| spec.weapon_slot == TemporaryWeaponSlot::Primary)
        );

        let mut runtime = FireWeaponWhenDamagedRuntimeState {
            module_source_index: 9,
            next_call_frame_and_phase: 0x1234_567a,
            ..Default::default()
        };
        for (index, spec) in specs.iter().enumerate() {
            assert!(runtime.replace_weapon_state(TemporaryWeaponRuntimeState {
                key: spec.key,
                weapon_template_name: spec.weapon_template_name.clone(),
                weapon_slot: TemporaryWeaponSlot::Primary,
                status: if index == 0 {
                    TemporaryWeaponStatus::ReloadingClip
                } else {
                    TemporaryWeaponStatus::ReadyToFire
                },
                ammo_in_clip: index as u32,
                when_we_can_fire_again: 0,
                when_pre_attack_finished: 0,
                when_last_reload_started: 0,
                last_fire_frame: 0,
                suspend_fx_frame: 0,
                projectile_stream_id: crate::game_logic::INVALID_OBJECT_ID,
                laser_object_id_unused: crate::game_logic::INVALID_OBJECT_ID,
                max_shot_count: TEMPORARY_WEAPON_NO_MAX_SHOTS_LIMIT,
                current_barrel: 0,
                num_shots_for_current_barrel: 1,
                scatter_targets_unused: Vec::new(),
                pitch_limited: false,
                leech_weapon_range_active: false,
            }));
        }
        assert_eq!(
            runtime.weapon(specs[0].key).map(|state| state.status),
            Some(TemporaryWeaponStatus::ReloadingClip)
        );
        assert_eq!(
            runtime.weapon(specs[1].key).map(|state| state.status),
            Some(TemporaryWeaponStatus::ReadyToFire)
        );
        assert!(
            runtime
                .weapon(specs[0].key)
                .unwrap()
                .matches_spec(&specs[0])
        );
        assert!(
            runtime
                .weapon(specs[1].key)
                .unwrap()
                .matches_spec(&specs[1])
        );
        assert_eq!(runtime.next_call_frame_and_phase, 0x1234_567a);
    }

    #[test]
    fn cxx_constructor_copy_and_assignment_reset_state_exactly() {
        let source_spec = TemporaryWeaponRuntimeSpec {
            key: TemporaryWeaponRuntimeKey {
                module_source_index: 3,
                role: FireWeaponWhenDamagedWeaponRole::ReactionDamaged,
            },
            weapon_template_name: "SourceTempWeapon".to_string(),
            weapon_slot: TemporaryWeaponSlot::Primary,
        };
        let destination_spec = TemporaryWeaponRuntimeSpec {
            key: TemporaryWeaponRuntimeKey {
                module_source_index: 3,
                role: FireWeaponWhenDamagedWeaponRole::ContinuousDamaged,
            },
            weapon_template_name: "DestinationTempWeapon".to_string(),
            weapon_slot: TemporaryWeaponSlot::Primary,
        };
        let source_defaults = TemporaryWeaponConstructionDefaults {
            min_target_pitch: -1.0,
            max_target_pitch: 1.0,
            shots_per_barrel: 3,
            suspend_fx_delay: 4,
            leech_range_weapon: true,
            clip_size: 6,
            clip_reload_frames: 7,
            scatter_target_count: 2,
        };
        let destination_defaults = TemporaryWeaponConstructionDefaults {
            min_target_pitch: -std::f32::consts::PI,
            max_target_pitch: std::f32::consts::PI,
            shots_per_barrel: 7,
            suspend_fx_delay: 100,
            leech_range_weapon: true,
            clip_size: 0,
            clip_reload_frames: 11,
            scatter_target_count: 0,
        };

        let mut source = TemporaryWeaponRuntimeState::from_cxx_constructor(
            &source_spec,
            source_defaults,
            u32::MAX - 1,
        );
        assert_eq!(source.suspend_fx_frame, 2, "C++ UnsignedInt addition wraps");
        assert!(source.pitch_limited);
        assert_eq!(source.num_shots_for_current_barrel, 3);
        assert!(!source.leech_weapon_range_active);
        assert_eq!(
            source.projectile_stream_id,
            crate::game_logic::INVALID_OBJECT_ID
        );
        assert_eq!(
            source.laser_object_id_unused,
            crate::game_logic::INVALID_OBJECT_ID
        );

        // Simulate a live source Weapon. C++ copy/assignment intentionally
        // discard all of these mutable fields except SuspendFXFrame.
        source.status = TemporaryWeaponStatus::BetweenFiringShots;
        source.ammo_in_clip = 11;
        source.when_we_can_fire_again = 12;
        source.when_pre_attack_finished = 13;
        source.when_last_reload_started = 14;
        source.last_fire_frame = 15;
        source.projectile_stream_id = crate::game_logic::ObjectId(99);
        source.laser_object_id_unused = crate::game_logic::ObjectId(98);
        source.max_shot_count = 17;
        source.current_barrel = 2;
        source.num_shots_for_current_barrel = 1;
        source.scatter_targets_unused = vec![4, 5];
        source.leech_weapon_range_active = true;
        let source_suspend_fx_frame = source.suspend_fx_frame;

        let copied = TemporaryWeaponRuntimeState::from_cxx_copy(&source, destination_defaults);
        assert_eq!(copied.key, source_spec.key);
        assert_eq!(
            copied.weapon_template_name,
            source_spec.weapon_template_name
        );
        assert_eq!(copied.weapon_slot, source_spec.weapon_slot);
        assert_eq!(copied.status, TemporaryWeaponStatus::OutOfAmmo);
        assert_eq!(copied.ammo_in_clip, 0);
        assert_eq!(copied.when_we_can_fire_again, 0);
        assert_eq!(copied.when_pre_attack_finished, 0);
        assert_eq!(copied.when_last_reload_started, 0);
        assert_eq!(copied.last_fire_frame, 0);
        assert_eq!(copied.suspend_fx_frame, source_suspend_fx_frame);
        assert_eq!(
            copied.projectile_stream_id,
            crate::game_logic::INVALID_OBJECT_ID
        );
        assert_eq!(
            copied.laser_object_id_unused,
            crate::game_logic::INVALID_OBJECT_ID
        );
        assert_eq!(copied.max_shot_count, TEMPORARY_WEAPON_NO_MAX_SHOTS_LIMIT);
        assert_eq!(copied.current_barrel, 0);
        assert_eq!(copied.num_shots_for_current_barrel, 7);
        assert!(copied.scatter_targets_unused.is_empty());
        assert!(!copied.pitch_limited);
        assert!(!copied.leech_weapon_range_active);

        let mut assigned = TemporaryWeaponRuntimeState::from_cxx_constructor(
            &destination_spec,
            destination_defaults,
            1_000,
        );
        assigned.assign_from_cxx(&source, destination_defaults);
        let mut expected_assigned = copied.clone();
        expected_assigned.key = destination_spec.key;
        assert_eq!(assigned, expected_assigned);
    }
}

#[cfg(test)]
#[path = "temporary_weapon_birth_tests.rs"]
mod birth_owner_tests;
