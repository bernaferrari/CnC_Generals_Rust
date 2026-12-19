//! C++ `Object` INI field table, module field ordering, and property-key helpers.
use super::*;

pub(super) const CPP_OBJECT_FIELDS: &[&str] = &[
    "DisplayName",
    "RadarPriority",
    "TransportSlotCount",
    "FenceWidth",
    "FenceXOffset",
    "IsBridge",
    "ArmorSet",
    "WeaponSet",
    "VisionRange",
    "ShroudClearingRange",
    "ShroudRevealToAllRange",
    "PlacementViewAngle",
    "FactoryExitWidth",
    "FactoryExtraBibWidth",
    "SkillPointValue",
    "ExperienceValue",
    "ExperienceRequired",
    "IsTrainable",
    "EnterGuard",
    "HijackGuard",
    "Side",
    "Prerequisites",
    "Buildable",
    "BuildCost",
    "BuildTime",
    "RefundValue",
    "BuildCompletion",
    "EnergyProduction",
    "EnergyBonus",
    "IsForbidden",
    "IsPrerequisite",
    "DisplayColor",
    "EditorSorting",
    "KindOf",
    "CommandSet",
    "BuildVariations",
    "Behavior",
    "Body",
    "Draw",
    "ClientUpdate",
    "SelectPortrait",
    "ButtonImage",
    "UpgradeCameo1",
    "UpgradeCameo2",
    "UpgradeCameo3",
    "UpgradeCameo4",
    "UpgradeCameo5",
    "VoiceSelect",
    "VoiceGroupSelect",
    "VoiceMove",
    "VoiceAttack",
    "VoiceEnter",
    "VoiceFear",
    "VoiceSelectElite",
    "VoiceCreated",
    "VoiceTaskUnable",
    "VoiceTaskComplete",
    "VoiceMeetEnemy",
    "VoiceGarrison",
    "VoiceDefect",
    "VoiceAttackSpecial",
    "VoiceAttackAir",
    "VoiceGuard",
    "SoundMoveStart",
    "SoundMoveStartDamaged",
    "SoundMoveLoop",
    "SoundMoveLoopDamaged",
    "SoundAmbient",
    "SoundAmbientDamaged",
    "SoundAmbientReallyDamaged",
    "SoundAmbientRubble",
    "SoundStealthOn",
    "SoundStealthOff",
    "SoundCreated",
    "SoundOnDamaged",
    "SoundOnReallyDamaged",
    "SoundEnter",
    "SoundExit",
    "SoundPromotedVeteran",
    "SoundPromotedElite",
    "SoundPromotedHero",
    "SoundFallingFromPlane",
    "UnitSpecificSounds",
    "UnitSpecificFX",
    "Scale",
    "Geometry",
    "GeometryMajorRadius",
    "GeometryMinorRadius",
    "GeometryHeight",
    "GeometryIsSmall",
    "Shadow",
    "ShadowSizeX",
    "ShadowSizeY",
    "ShadowOffsetX",
    "ShadowOffsetY",
    "ShadowTexture",
    "OcclusionDelay",
    "AddModule",
    "RemoveModule",
    "ReplaceModule",
    "InheritableModule",
    "OverrideableByLikeKind",
    "Locomotor",
    "InstanceScaleFuzziness",
    "StructureRubbleHeight",
    "ThreatValue",
    "MaxSimultaneousOfType",
    "MaxSimultaneousLinkKey",
    "CrusherLevel",
    "CrushableLevel",
];

pub(super) fn is_cpp_object_field(key: &str, captured: bool) -> bool {
    let key = property_base_key(key);
    CPP_OBJECT_FIELDS
        .iter()
        .any(|field| field.eq_ignore_ascii_case(key))
        || (!captured
            && (key.starts_with("WeaponSet")
                || key.starts_with("ArmorSet")
                || is_module_body_property(key)))
}

fn is_module_body_property(key: &str) -> bool {
    key.split_once('.')
        .map(|(header, _)| {
            let base = property_base_key(header);
            is_module_object_field(base)
                || matches!(
                    base,
                    "AddModule"
                        | "RemoveModule"
                        | "ReplaceModule"
                        | "InheritableModule"
                        | "OverrideableByLikeKind"
                )
        })
        .unwrap_or(false)
}

pub(super) fn property_base_key(key: &str) -> &str {
    if let Some((base, repeat)) = key.rsplit_once('#') {
        if repeat.parse::<usize>().is_ok() {
            return base;
        }
    }
    key
}

pub(super) fn property_repeat_index(key: &str) -> usize {
    key.rsplit_once('#')
        .and_then(|(_, repeat)| repeat.parse::<usize>().ok())
        .unwrap_or(0)
}

fn module_field_order(field: &str) -> usize {
    match field {
        "Behavior" => 0,
        "Body" => 1,
        "Draw" => 2,
        "ClientUpdate" => 3,
        "RemoveModule" => 4,
        "ReplaceModule" => 5,
        "AddModule" => 6,
        "InheritableModule" => 7,
        "OverrideableByLikeKind" => 8,
        _ => usize::MAX,
    }
}

pub(super) fn is_module_object_field(field: &str) -> bool {
    matches!(field, "Behavior" | "Body" | "Draw" | "ClientUpdate")
}

pub(super) fn is_module_operation_field(field: &str) -> bool {
    matches!(
        field,
        "RemoveModule"
            | "ReplaceModule"
            | "AddModule"
            | "InheritableModule"
            | "OverrideableByLikeKind"
    )
}

pub(super) fn object_properties_in_declaration_order(
    properties: &HashMap<String, String>,
) -> Vec<(&str, &str)> {
    let mut fields = properties
        .iter()
        .filter(|(key, _)| {
            // A captured top-level field has its own ordinal, even when its
            // authored spelling resembles module data or internal metadata.
            if properties.contains_key(&format!("{key}.__declaration_order")) {
                return true;
            }
            if key.ends_with(".__declaration_order") || is_module_body_property(key) {
                return false;
            }
            if let Some((header, _)) = key.split_once('.') {
                let base = property_base_key(header);
                if matches!(
                    base,
                    "UnitSpecificSounds" | "UnitSpecificFX" | "Prerequisites"
                ) || base.strip_prefix("WeaponSet").is_some_and(|rest| {
                    !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit())
                }) || base.strip_prefix("ArmorSet").is_some_and(|rest| {
                    !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit())
                }) {
                    return false;
                }
            }
            true
        })
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect::<Vec<_>>();
    fields.sort_by_key(|(key, _)| {
        let field = property_base_key(key);
        let ordinal = properties
            .get(&format!("{key}.__declaration_order"))
            .and_then(|value| value.parse::<usize>().ok());
        match ordinal {
            Some(order) => (0, order, 0, "", *key),
            // Explicit HashMaps have no authored sequence. Preserve the old
            // deterministic module order, then consistently order scalar keys.
            None => (
                1,
                module_field_order(field),
                property_repeat_index(key),
                field,
                *key,
            ),
        }
    });
    fields
}

pub(super) fn has_object_field(properties: &HashMap<String, String>, field: &str) -> bool {
    properties.keys().any(|key| property_base_key(key) == field)
}
