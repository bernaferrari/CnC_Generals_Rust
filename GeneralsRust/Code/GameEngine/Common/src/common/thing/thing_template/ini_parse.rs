//! `ThingTemplate` INI field parsing (`s_objectFieldParseTable` mirror) and scalar helpers.
use super::*;

impl ThingTemplate {
    // -----------------------------------------------------------------------
    // INI field parsing -- mirrors C++ s_objectFieldParseTable
    //
    // Each field here corresponds to an entry in the C++ field parse table
    // defined in ThingTemplate.cpp lines 90-229.
    // -----------------------------------------------------------------------

    /// Apply parsed INI key=value properties to this template.
    ///
    /// This is the Rust equivalent of `initFromINI(self, getFieldParse())` in C++.
    /// It reads each known INI field name and writes the value into the
    /// corresponding struct member.  Unknown fields return an error, matching
    /// C++ `INI::initFromINI`, which throws `INI_UNKNOWN_TOKEN` for unmatched
    /// fields.
    ///
    /// Captured block headers dispatch their dedicated parsers in the same
    /// authored sequence as scalar fields and module operations.
    pub fn parse_object_fields_from_ini(
        &mut self,
        properties: &std::collections::HashMap<String, String>,
    ) -> Result<(), String> {
        self.parse_object_fields_for_load(properties, crate::common::ini::INILoadType::Overwrite)
    }

    pub(in super::super) fn parse_object_fields_with_module_factory(
        &mut self,
        properties: &HashMap<String, String>,
        module_factory: &mut ModuleFactory,
    ) -> Result<(), String> {
        self.parse_object_fields_for_load_with_factory(
            properties,
            crate::common::ini::INILoadType::Overwrite,
            Some(module_factory),
        )
    }

    pub(in super::super) fn parse_object_fields_for_load(
        &mut self,
        properties: &HashMap<String, String>,
        load_type: crate::common::ini::INILoadType,
    ) -> Result<(), String> {
        self.parse_object_fields_for_load_with_factory(properties, load_type, None)
    }

    pub(in super::super) fn parse_object_fields_for_load_with_factory(
        &mut self,
        properties: &HashMap<String, String>,
        load_type: crate::common::ini::INILoadType,
        module_factory: Option<&mut ModuleFactory>,
    ) -> Result<(), String> {
        self.parse_object_fields_with_policy(properties, load_type, module_factory, false)
            .map_err(|error| error.to_string())
    }

    pub(super) fn parse_object_fields_with_policy(
        &mut self,
        properties: &HashMap<String, String>,
        load_type: crate::common::ini::INILoadType,
        module_factory: Option<&mut ModuleFactory>,
        strict: bool,
    ) -> Result<(), ReceivingModuleError> {
        self.parse_object_fields_with_scalar_policy(
            properties,
            load_type,
            module_factory,
            strict,
            !strict,
        )
    }

    pub(super) fn parse_object_fields_with_scalar_policy(
        &mut self,
        properties: &HashMap<String, String>,
        load_type: crate::common::ini::INILoadType,
        mut module_factory: Option<&mut ModuleFactory>,
        strict: bool,
        receiving_scalars: bool,
    ) -> Result<(), ReceivingModuleError> {
        if !strict {
            // Compatibility for explicit flattened HashMaps without captured
            // block headers. Actual loaders always record the header and ordinal.
            if !has_object_field(properties, "WeaponSet") {
                self.load_weapon_sets_from_properties(properties, None)?;
            }
            if !has_object_field(properties, "ArmorSet") {
                self.load_armor_sets_from_properties(properties, None)?;
            }
            if !has_object_field(properties, "UnitSpecificSounds") {
                self.load_per_unit_sounds_from_properties(properties, "UnitSpecificSounds");
            }
            if !has_object_field(properties, "UnitSpecificFX") {
                self.load_per_unit_fx_from_properties(properties, "UnitSpecificFX");
            }
            if !has_object_field(properties, "Prerequisites") {
                self.load_prerequisites_from_properties(
                    properties,
                    "Prerequisites",
                    load_type,
                    None,
                )?;
            }
        }

        for field in ObjectIniFields::new(properties).declarations() {
            let key = field.key();
            let value = field.value();
            let authored_key = field.name();
            let base_key = if strict {
                CPP_OBJECT_FIELDS
                    .iter()
                    .copied()
                    .find(|name| name.eq_ignore_ascii_case(authored_key))
                    .unwrap_or(authored_key)
            } else {
                authored_key
            };
            let trimmed = value.trim();
            if is_module_object_field(base_key) || is_module_operation_field(base_key) {
                self.load_module_field(
                    base_key,
                    key,
                    trimmed,
                    properties,
                    load_type,
                    &mut module_factory,
                    strict,
                )?;
                continue;
            }
            // Strict receiving validation covers module grammar and its
            // declaration-time context only. Scalar/content domains retain
            // their existing explicit admission paths; do not reach their
            // ambient definition/translation adapters here.
            if strict {
                if !is_cpp_object_field(base_key, true) {
                    return Err(format!("Unknown Object field '{base_key}'").into());
                }
                if !receiving_scalars && !matches!(base_key, "KindOf" | "IsTrainable") {
                    continue;
                }
            }
            match base_key {
                "WeaponSet" => {
                    self.load_weapon_sets_from_properties(
                        properties,
                        Some(property_repeat_index(key)),
                    )?;
                    continue;
                }
                "ArmorSet" => {
                    self.load_armor_sets_from_properties(
                        properties,
                        Some(property_repeat_index(key)),
                    )?;
                    continue;
                }
                "UnitSpecificSounds" => {
                    self.load_per_unit_sounds_from_properties(properties, key);
                    continue;
                }
                "UnitSpecificFX" => {
                    self.load_per_unit_fx_from_properties(properties, key);
                    continue;
                }
                "Prerequisites" => {
                    let sciences = if strict && receiving_scalars {
                        Some(
                            module_factory
                                .as_deref()
                                .ok_or("Receiving prerequisites require content owner")?
                                .receiving_science_names(),
                        )
                    } else {
                        None
                    };
                    self.load_prerequisites_from_properties(properties, key, load_type, sciences)?;
                    continue;
                }
                _ => {}
            }
            if let Some(audio_type) = object_audio_field_type(base_key) {
                // ThingTemplate audio slots use INI::parseDynamicAudioEventRTS:
                // consume one token; NoSound clears even an inherited event.
                let token = trimmed
                    .split([' ', '\n', '\r', '\t', '='])
                    .find(|token| !token.is_empty())
                    .ok_or_else(|| format!("Missing {base_key} audio event token"))?;
                if token.eq_ignore_ascii_case("NoSound") {
                    self.audioarray.clear(audio_type);
                } else {
                    self.audioarray
                        .set(audio_type, AudioEventRts::with_event_name(token));
                }
                continue;
            }
            match base_key {
                // --- Display ---
                "DisplayName" => {
                    // C++ INI::parseAndTranslateLabel
                    let translated =
                        INI::translate_label(trimmed).unwrap_or_else(|_| trimmed.to_string());
                    self.display_name = UnicodeString::from(translated.as_str());
                }
                "DisplayColor" => {
                    if let Ok(c) = parse_color_int(trimmed) {
                        self.display_color = c;
                    }
                }
                "EditorSorting" => {
                    self.editor_sorting = parse_editor_sorting(trimmed)?;
                }

                // --- Physical ---
                "Scale" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.asset_scale = v;
                    }
                }
                "InstanceScaleFuzziness" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.instance_scale_fuzziness = v;
                    }
                }

                // --- Radar & transport ---
                "RadarPriority" => {
                    self.radar_priority = parse_radar_priority(trimmed);
                }
                "TransportSlotCount" => {
                    if let Ok(v) = trimmed.parse::<UnsignedByte>() {
                        self.transport_slot_count = v;
                    }
                }

                // --- Fence / bridge ---
                "FenceWidth" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.fence_width = v;
                    }
                }
                "FenceXOffset" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.fence_x_offset = v;
                    }
                }
                "IsBridge" => {
                    if let Ok(v) = parse_bool_simple(trimmed) {
                        self.is_bridge = v;
                    }
                }

                // --- Vision / shroud ---
                "VisionRange" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.vision_range = v;
                    }
                }
                "ShroudClearingRange" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.shroud_clearing_range = v;
                    }
                }
                "ShroudRevealToAllRange" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.shroud_reveal_to_all_range = v;
                    }
                }

                // --- Placement / factory ---
                "PlacementViewAngle" => {
                    if let Ok(v) = INI::parse_angle_real(trimmed) {
                        self.placement_view_angle = v;
                    }
                }

                "FactoryExitWidth" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.factory_exit_width = v;
                    }
                }
                "FactoryExtraBibWidth" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.factory_extra_bib_width = v;
                    }
                }
                "SkillPointValue" => {
                    parse_int_list_into(trimmed, &mut self.skill_point_values);
                }
                "ExperienceValue" => {
                    parse_int_list_into(trimmed, &mut self.experience_values);
                }
                "ExperienceRequired" => {
                    parse_int_list_into(trimmed, &mut self.experience_required);
                }
                "IsTrainable" => {
                    if strict {
                        self.is_trainable = parse_bool_simple(trimmed)
                            .map_err(|_| format!("Invalid IsTrainable boolean: {trimmed}"))?;
                        continue;
                    }
                    if let Ok(v) = parse_bool_simple(trimmed) {
                        self.is_trainable = v;
                    }
                }
                "EnterGuard" => {
                    if let Ok(v) = parse_bool_simple(trimmed) {
                        self.enter_guard = v;
                    }
                }
                "HijackGuard" => {
                    if let Ok(v) = parse_bool_simple(trimmed) {
                        self.hijack_guard = v;
                    }
                }
                // --- Side ---
                "Side" => {
                    self.default_owning_side = AsciiString::from(trimmed);
                }

                // --- Build ---
                "Buildable" => {
                    self.buildable = parse_buildable_status(trimmed)?;
                }

                "BuildCost" => {
                    if let Ok(v) = trimmed.parse::<UnsignedShort>() {
                        self.build_cost = v;
                    }
                }
                "BuildTime" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.build_time = v;
                    }
                }
                "RefundValue" => {
                    if let Ok(v) = trimmed.parse::<UnsignedShort>() {
                        self.refund_value = v;
                    }
                }
                "BuildCompletion" => {
                    self.build_completion = parse_build_completion(trimmed)?;
                }

                "EnergyProduction" => {
                    if let Some(v) = crate::common::ini::parse_decimal_integer_prefix(trimmed) {
                        self.energy_production = v;
                    }
                }
                "EnergyBonus" => {
                    if let Ok(v) = trimmed.parse::<i32>() {
                        self.energy_bonus = v;
                    }
                }
                "IsForbidden" => {
                    if let Ok(v) = parse_bool_simple(trimmed) {
                        self.is_forbidden = v;
                    }
                }
                "IsPrerequisite" => {
                    if let Ok(v) = parse_bool_simple(trimmed) {
                        self.is_prerequisite = v;
                    }
                }

                // --- Command set / build variations ---
                "CommandSet" => {
                    self.command_set_string = AsciiString::from(trimmed);
                }
                "BuildVariations" => {
                    self.build_variations = trimmed
                        .split_whitespace()
                        .map(|s| AsciiString::from(s))
                        .collect();
                }

                // --- KindOf ---
                "KindOf" => {
                    use crate::common::system::kind_of::KindOfMask;
                    // C++ BitFlagsIO.h:38-107 — NONE, +NAME, -NAME, unknown errors.
                    let existing = KindOfMask::from_bits_retain(self.kindof);
                    self.kindof = KindOfMask::parse_ini(existing, trimmed)?.bits();
                }

                // --- UI ---
                "SelectPortrait" => {
                    self.selected_portrait_image_name = AsciiString::from(trimmed);
                }
                "ButtonImage" => {
                    self.button_image_name = AsciiString::from(trimmed);
                }
                "UpgradeCameo1" => {
                    self.upgrade_cameo_upgrade_names[0] = AsciiString::from(trimmed);
                }
                "UpgradeCameo2" => {
                    self.upgrade_cameo_upgrade_names[1] = AsciiString::from(trimmed);
                }
                "UpgradeCameo3" => {
                    self.upgrade_cameo_upgrade_names[2] = AsciiString::from(trimmed);
                }
                "UpgradeCameo4" => {
                    self.upgrade_cameo_upgrade_names[3] = AsciiString::from(trimmed);
                }
                "UpgradeCameo5" => {
                    self.upgrade_cameo_upgrade_names[4] = AsciiString::from(trimmed);
                }

                // --- Shadow ---
                "Shadow" => {
                    self.shadow_type = parse_shadow_type(trimmed)?;
                }

                "ShadowSizeX" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.shadow_size_x = v;
                    }
                }
                "ShadowSizeY" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.shadow_size_y = v;
                    }
                }
                "ShadowOffsetX" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.shadow_offset_x = v;
                    }
                }
                "ShadowOffsetY" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.shadow_offset_y = v;
                    }
                }
                "ShadowTexture" => {
                    self.shadow_texture_name = AsciiString::from(trimmed);
                }

                // --- Occlusion ---
                "OcclusionDelay" => {
                    // C++ uses INI::parseDurationUnsignedInt: object INI values are
                    // millisecond durations (optionally suffixed with `ms` / `s`),
                    // while the stored value is in 30 Hz logic frames.  Treating the
                    // raw token as a frame count makes retail values 30 times too
                    // large and keeps occluders alive far beyond their C++ lifetime.
                    if let Ok(v) =
                        crate::common::ini::ini::INI::parse_duration_unsigned_int(trimmed)
                    {
                        self.occlusion_delay = v;
                    }
                }

                // --- Combat ---
                "ThreatValue" => {
                    if let Ok(v) = trimmed.parse::<UnsignedShort>() {
                        self.threat_value = v;
                    }
                }
                "MaxSimultaneousOfType" => {
                    if trimmed.eq_ignore_ascii_case("DeterminedBySuperweaponRestriction") {
                        self.max_simultaneous_determined_by_superweapon_restriction = true;
                        self.max_simultaneous_of_type = 0;
                    } else if let Ok(v) = trimmed.parse::<UnsignedShort>() {
                        self.max_simultaneous_of_type = v;
                        self.max_simultaneous_determined_by_superweapon_restriction = false;
                    }
                }
                "MaxSimultaneousLinkKey" => {
                    self.max_simultaneous_link_key = if trimmed.is_empty() {
                        0
                    } else if strict && receiving_scalars {
                        // Same namespace lent to typed INI module constructors.
                        // Scalar and nested keys keep their actual source order.
                        module_factory
                            .as_deref_mut()
                            .and_then(ModuleFactory::receiving_name_keys_mut)
                            .ok_or("Receiving scalar key requires its originating name namespace")?
                            .name_to_key(trimmed)
                    } else {
                        NameKeyGenerator::name_to_key(trimmed)
                    };
                }
                "CrusherLevel" => {
                    if let Ok(v) = trimmed.parse::<UnsignedByte>() {
                        self.crusher_level = v;
                    }
                }
                "CrushableLevel" => {
                    if let Ok(v) = trimmed.parse::<UnsignedByte>() {
                        self.crushable_level = v;
                    }
                }

                // --- Structure ---
                "StructureRubbleHeight" => {
                    if let Ok(v) = trimmed.parse::<UnsignedByte>() {
                        self.structure_rubble_height = v;
                    }
                }

                // --- Geometry (delegated to GeometryInfo) ---
                "Geometry" => {
                    self.geometry_info.geometry_type = parse_geometry_type(trimmed)?;
                    self.geometry_info.calc_bounding_stuff();
                }

                "GeometryMajorRadius" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.geometry_info.set_major_radius(v);
                    }
                }
                "GeometryMinorRadius" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.geometry_info.set_minor_radius(v);
                    }
                }
                "GeometryHeight" => {
                    if let Ok(v) = trimmed.parse::<Real>() {
                        self.geometry_info.height = v;
                        self.geometry_info.calc_bounding_stuff();
                    }
                }
                "GeometryIsSmall" => {
                    if let Ok(v) = parse_bool_simple(trimmed) {
                        self.geometry_info.is_small = v;
                    }
                }
                "Locomotor" => {
                    self.parse_locomotor_field_with_overrides(
                        trimmed,
                        load_type == crate::common::ini::INILoadType::CreateOverrides,
                    )?;
                }

                // --- WeaponSet / ArmorSet are handled separately ---
                "WeaponSet" | "ArmorSet" | "Prerequisites" => {
                    // Sub-block fields parsed by dedicated methods
                }

                // Valid C++ fields not yet wired to Rust state are accepted
                // here so they are not mistaken for unknown tokens.
                _ if is_cpp_object_field(
                    key,
                    properties.contains_key(&format!("{key}.__declaration_order")),
                ) => {}
                _ => {
                    return Err(format!("Unknown object field '{}'", key).into());
                }
            }
        }

        Ok(())
    }

    /// Set the KindOf mask from a resolved bitmask (`u64` or full `u128`).
    ///
    /// Called by the GameLogic layer after resolving KindOf flag names to bits.
    pub fn set_kindof_mask(&mut self, mask: impl Into<u128>) {
        self.kindof = mask.into();
    }
}

// ---------------------------------------------------------------------------
// INI field parsing helpers
// ---------------------------------------------------------------------------

fn parse_bool_simple(s: &str) -> Result<bool, ()> {
    match s {
        "yes" | "Yes" | "YES" | "true" | "True" | "TRUE" | "1" => Ok(true),
        "no" | "No" | "NO" | "false" | "False" | "FALSE" | "0" => Ok(false),
        _ => Err(()),
    }
}

fn parse_color_int(s: &str) -> Result<Color, ()> {
    crate::common::thing::thing_template_color::parse_color_int(s)
}

pub(super) fn parse_editor_sorting(s: &str) -> Result<EditorSortingType, String> {
    // ThingTemplate.cpp:130 uses parseByteSizedIndexList. INI.cpp:1388-1397
    // consumes one standard-separated token and scanIndexList compares without
    // case; later tokens belong to no additional EditorSorting value.
    let token = s
        .split([' ', '\n', '\r', '\t', '='])
        .find(|token| !token.is_empty())
        .unwrap_or("");
    match token.to_ascii_uppercase().as_str() {
        "NONE" | "INVALID" => Ok(EditorSortingType::None),
        "STRUCTURE" | "BUILDING" => Ok(EditorSortingType::Structure),
        "INFANTRY" | "UNIT" => Ok(EditorSortingType::Infantry),
        "VEHICLE" => Ok(EditorSortingType::Vehicle),
        "SHRUBBERY" => Ok(EditorSortingType::Shrubbery),
        "MISC_MAN_MADE" | "MISCMANMADE" | "INFRASTRUCTURE" => Ok(EditorSortingType::MiscManMade),
        "MISC_NATURAL" | "MISCNATURAL" | "CIVILIAN" => Ok(EditorSortingType::MiscNatural),
        "DEBRIS" => Ok(EditorSortingType::Debris),
        "SYSTEM" => Ok(EditorSortingType::System),
        "AUDIO" => Ok(EditorSortingType::Audio),
        "TEST" => Ok(EditorSortingType::Test),
        "FOR_REVIEW" | "FORREVIEW" => Ok(EditorSortingType::ForReview),
        "ROAD" => Ok(EditorSortingType::Road),
        "WAYPOINT" => Ok(EditorSortingType::Waypoint),
        _ => Err(format!("Unknown EditorSorting token '{}'", token)),
    }
}

fn parse_radar_priority(s: &str) -> RadarPriorityType {
    // `RadarPriorityNames` in C++ uses symbolic gameplay categories, not a
    // low-to-critical scale.  This is present on most retail object templates
    // and determines whether/how an object appears on the minimap.
    match s.trim().to_ascii_uppercase().as_str() {
        "NOT_ON_RADAR" => RadarPriorityType::NotOnRadar,
        "STRUCTURE" => RadarPriorityType::Structure,
        "UNIT" => RadarPriorityType::Unit,
        "LOCAL_UNIT_ONLY" => RadarPriorityType::LocalUnitOnly,
        _ => RadarPriorityType::Invalid,
    }
}

pub(super) fn parse_buildable_status(s: &str) -> Result<BuildableStatus, String> {
    match s.trim().to_ascii_uppercase().as_str() {
        "YES" => Ok(BuildableStatus::Yes),
        "IGNORE_PREREQUISITES" | "IGNOREPREREQUISITES" => Ok(BuildableStatus::IgnorePrerequisites),
        "NO" => Ok(BuildableStatus::No),
        "ONLY_BY_AI" | "ONLYBYAI" => Ok(BuildableStatus::OnlyByAi),
        _ => Err(format!("Unknown Buildable token '{}'", s)),
    }
}

pub(super) fn parse_build_completion(s: &str) -> Result<BuildCompletionType, String> {
    match s.trim().to_ascii_uppercase().as_str() {
        "PLACED_BY_PLAYER" | "PLACEDBYPLAYER" => Ok(BuildCompletionType::PlacedByPlayer),
        "APPEARS_AT_RALLY_POINT" | "APPEARSATRALLYPOINT" => {
            Ok(BuildCompletionType::AppearsAtRallyPoint)
        }
        _ => Err(format!("Unknown BuildCompletion token '{}'", s)),
    }
}

const SHADOW_NAMES: &[&str] = &[
    "SHADOW_DECAL",
    "SHADOW_VOLUME",
    "SHADOW_PROJECTION",
    "SHADOW_DYNAMIC_PROJECTION",
    "SHADOW_DIRECTIONAL_PROJECTION",
    "SHADOW_ALPHA_DECAL",
    "SHADOW_ADDITIVE_DECAL",
];

pub(super) fn parse_shadow_type(s: &str) -> Result<ShadowType, String> {
    let mapped: Vec<String> = s
        .split_whitespace()
        .map(|token| match token.to_ascii_uppercase().as_str() {
            "VOLUME" => "SHADOW_VOLUME".to_string(),
            "DECAL" => "SHADOW_DECAL".to_string(),
            other => other.to_string(),
        })
        .collect();
    let tokens: Vec<&str> = mapped.iter().map(String::as_str).collect();
    let bits = INI::parse_bit_string_32(&tokens, SHADOW_NAMES)
        .map_err(|_| format!("Unknown Shadow token '{}'", s))?;
    Ok(ShadowType(bits as u8))
}

fn parse_geometry_type(s: &str) -> Result<GeometryType, String> {
    match s.trim() {
        "SPHERE" | "Sphere" => Ok(GeometryType::Sphere),
        "CYLINDER" | "Cylinder" => Ok(GeometryType::Cylinder),
        "BOX" | "Box" => Ok(GeometryType::Box),
        _ => Err(format!("Unknown Geometry token '{}'", s)),
    }
}

/// Parse a space-separated list of integers into a fixed-size array.
/// Mirrors C++ ThingTemplate::parseIntList.
fn parse_int_list_into(s: &str, out: &mut [i32; LEVEL_COUNT]) {
    let tokens: Vec<&str> = s.split_whitespace().collect();
    for (i, token) in tokens.iter().enumerate() {
        if i >= LEVEL_COUNT {
            break;
        }
        if *token == "USE_EXP_VALUE" || *token == "-999" {
            out[i] = USE_EXP_VALUE_FOR_SKILL_VALUE;
        } else if let Ok(v) = token.parse::<i32>() {
            out[i] = v;
        }
    }
}
