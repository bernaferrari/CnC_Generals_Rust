//! INI block parser dispatch table and per-block adapters.

use std::collections::HashMap;

use crate::common::ascii_string::AsciiString;

use super::{BlockParse, INI, INIError, INIResult, armor_definitions};

fn parse_block_result(result: Result<(), String>) -> INIResult<()> {
    result.map_err(|_| INIError::InvalidData)
}

pub(in super::super) fn parse_field_line(line: &str) -> Option<(&str, Vec<&str>)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let key_end = trimmed
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(trimmed.len());
    let key = &trimmed[..key_end];
    if key.is_empty() {
        return None;
    }

    Some((key, split_field_values(&trimmed[key_end..])))
}

/// Split the value side of an INI field. `=` and whitespace separate tokens,
/// but a quoted string stays one token (`"2 Speakers"`, `"Creative Labs EAX (TM)"`).
fn split_field_values(rest: &str) -> Vec<&str> {
    let bytes = rest.as_bytes();
    let mut values = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b'=') {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        if bytes[index] == b'"' {
            let start = index + 1;
            index += 1;
            while index < bytes.len() && bytes[index] != b'"' {
                index += 1;
            }
            values.push(&rest[start..index]);
            if index < bytes.len() {
                index += 1;
            }
        } else {
            let start = index;
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() && bytes[index] != b'='
            {
                index += 1;
            }
            values.push(&rest[start..index]);
        }
    }
    values
}

fn parse_game_data_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_game_data::parse_game_data_definition(ini))
}

fn parse_damage_fx_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_damage_fx::parse_damage_fx_definition(ini))
}

fn parse_map_cache_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_map_cache::parse_map_cache_definition(ini))
}

fn parse_map_data_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_map_data::parse_map_data_definition(ini))
}

fn parse_mapped_image_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_mapped_image::parse_mapped_image_definition(ini))
}

fn parse_object_block(ini: &mut INI) -> INIResult<()> {
    super::super::ini_object::IniObject::parse_object_definition_from_ini(ini)
}

fn parse_object_reskin_block(ini: &mut INI) -> INIResult<()> {
    super::super::ini_object::IniObject::parse_object_reskin_definition_from_ini(ini)
}

fn parse_webpage_url_block(ini: &mut INI) -> INIResult<()> {
    super::super::ini_webpage_url::IniWebpageUrl::parse_webpage_url_definition_from_ini(ini)
}

fn parse_road_block(ini: &mut INI) -> INIResult<()> {
    if let Some(mut target) = ini.terrain_roads_target.take() {
        let result = super::super::ini_road::parse_terrain_road_definition_into(ini, &mut target);
        ini.terrain_roads_target = Some(target);
        return result;
    }
    super::super::ini_road::parse_terrain_road_definition_from_ini(ini)
}

fn parse_bridge_block(ini: &mut INI) -> INIResult<()> {
    if let Some(mut target) = ini.terrain_roads_target.take() {
        let result = super::super::ini_road::parse_terrain_bridge_definition_into(ini, &mut target);
        ini.terrain_roads_target = Some(target);
        return result;
    }
    super::super::ini_road::parse_terrain_bridge_definition_from_ini(ini)
}

fn parse_science_block(ini: &mut INI) -> INIResult<()> {
    crate::common::rts::science::parse_science_definition_block(ini)
}

pub(crate) fn consume_block_with_nesting(ini: &mut INI) -> INIResult<Vec<String>> {
    let mut nested_depth = 0usize;
    let mut lines = Vec::new();

    loop {
        let ended = read_block_line(ini)?;
        if ended {
            if nested_depth == 0 {
                break;
            }
            nested_depth -= 1;
            lines.push(ini.buffer.clone());
            continue;
        }

        if ini.buffer.trim().is_empty() {
            continue;
        }

        let line = ini.buffer.clone();
        if !line.contains('=') {
            nested_depth += 1;
        }

        lines.push(line);
    }

    Ok(lines)
}

/// Read one block line. A final `End` with no trailing newline is still the
/// terminator; EOF is an error only when that read produced an empty buffer.
fn read_block_line(ini: &mut INI) -> INIResult<bool> {
    ini.read_line()?;
    if ini
        .buffer
        .split_whitespace()
        .next()
        .is_some_and(|token| token.eq_ignore_ascii_case("End"))
    {
        return Ok(true);
    }
    if ini.end_of_file && ini.buffer.trim().is_empty() {
        return Err(INIError::MissingEndToken);
    }
    Ok(false)
}

fn parse_passthrough_block(ini: &mut INI) -> INIResult<()> {
    let _ = consume_block_with_nesting(ini)?;
    Ok(())
}

fn parse_armor_block(ini: &mut INI) -> INIResult<()> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    let mut ordered_rows = Vec::new();
    loop {
        let ended = read_block_line(ini)?;
        if ended {
            break;
        }

        if ini.buffer.trim().is_empty() {
            continue;
        }

        if ini.armor_definitions_target.is_some() {
            let row = armor_definitions::parse_coefficient_row(&ini.buffer)
                .map_err(|_| INIError::InvalidData)?;
            ordered_rows.push(row);
        }
    }

    if let Some(target) = ini.armor_definitions_target.as_mut() {
        target.register_definition(&name, ordered_rows);
    }
    Ok(())
}

fn parse_object_creation_list_block(ini: &mut INI) -> INIResult<()> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    // Typed lists are admitted by the receiving GameLogic owner. This generic
    // pass only needs to consume the nested block; its former raw registry had
    // no readers and made parsing one map mutate process-wide state.
    consume_block_with_nesting(ini)?;
    Ok(())
}

fn parse_key_value_line(line: &str) -> Option<(String, String)> {
    if let Some((key, value)) = line.split_once('=') {
        let key = key.trim();
        if key.is_empty() {
            return None;
        }
        return Some((key.to_string(), value.trim().to_string()));
    }

    let mut tokens = line.split_whitespace();
    let key = tokens.next()?;
    let value = tokens.collect::<Vec<_>>().join(" ");
    if value.is_empty() {
        return None;
    }
    Some((key.to_string(), value))
}

fn named_property_is_repeatable(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "weaponbonus" | "scattertarget"
    )
}

/// C++ WeaponTemplate field tables append repeated `WeaponBonus` / `ScatterTarget`.
/// HashMap last-wins would drop Ranger ACR's RATE_OF_FIRE/RANGE lines.
fn insert_repeatable_named_property(
    properties: &mut HashMap<String, String>,
    key: String,
    value: String,
) {
    if !named_property_is_repeatable(&key) {
        properties.insert(key, value);
        return;
    }
    if !properties.contains_key(&key) {
        properties.insert(key, value);
        return;
    }
    for index in 1.. {
        let repeated_key = format!("{}#{}", key, index);
        if !properties.contains_key(&repeated_key) {
            properties.insert(repeated_key, value);
            return;
        }
    }
}

fn weapon_slot_key(key: &str) -> bool {
    matches!(
        key,
        "FireFX"
            | "ProjectileDetonationFX"
            | "FireOCL"
            | "ProjectileDetonationOCL"
            | "ProjectileExhaust"
            | "VeterancyFireFX"
            | "VeterancyProjectileDetonationFX"
            | "VeterancyFireOCL"
            | "VeterancyProjectileDetonationOCL"
            | "VeterancyProjectileExhaust"
    )
}

pub(super) fn parse_named_property_block(
    ini: &mut INI,
) -> INIResult<(String, HashMap<String, String>)> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    let mut properties = HashMap::new();
    loop {
        let ended = read_block_line(ini)?;
        if ended {
            break;
        }

        if ini.buffer.trim().is_empty() {
            continue;
        }

        if ini.buffer.trim().eq_ignore_ascii_case("End") {
            break;
        }

        if let Some((key, value)) = parse_key_value_line(&ini.buffer) {
            insert_repeatable_named_property(&mut properties, key, value);
        }
    }

    Ok((name, properties))
}

pub(super) fn parse_weapon_property_block(
    ini: &mut INI,
) -> INIResult<(String, HashMap<String, String>)> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    let mut properties = HashMap::new();
    let mut line: u32 = 0;
    loop {
        let ended = read_block_line(ini)?;
        if ended {
            break;
        }
        if ini.buffer.trim().is_empty() {
            continue;
        }
        if ini.buffer.trim().eq_ignore_ascii_case("End") {
            break;
        }
        if let Some((key, value)) = parse_key_value_line(&ini.buffer) {
            line = line.saturating_add(1);
            if weapon_slot_key(&key) {
                properties.insert(format!("{key}#{line}"), value);
            } else {
                insert_repeatable_named_property(&mut properties, key, value);
            }
        }
    }
    Ok((name, properties))
}

pub(super) fn parse_unnamed_property_block(ini: &mut INI) -> INIResult<HashMap<String, String>> {
    let mut properties = HashMap::new();
    loop {
        let ended = read_block_line(ini)?;
        if ended {
            break;
        }

        if ini.buffer.trim().is_empty() {
            continue;
        }

        if ini.buffer.trim().eq_ignore_ascii_case("End") {
            break;
        }

        if let Some((key, value)) = parse_key_value_line(&ini.buffer) {
            properties.insert(key, value);
        }
    }

    Ok(properties)
}

/// C++ parses FXList blocks through exactly one parser (`Source/Common/INI/
/// INI.cpp:82` -> `Source/GameClient/FXList.cpp:850-858`,
/// `INI::parseFXListDefinition` -> `FXListStore::parseFXListDefinition`: name
/// token, NAMEKEY-keyed slot, `fxl.clear()` + `TheFXListFieldParse` re-parse
/// of the eight nugget kinds). Both Rust block adapters use the shared generals_fx nugget parser; resolves
/// precedence at runtime in [`INI::find_block_parser`]:
/// `EXTRA_BLOCK_PARSERS` win over `BLOCK_PARSE_TABLE`.
///
/// - Client runs: `GameClient::fx_list::init_fx_list_store` registers
///   `parse_fx_list_definition` under `"FXList"` (GameClient
///   `fx_list.rs:829-832`) before loading `Data/INI/{Default/,}FXList.ini`,
///   so the GameClient parser handles every FXList block from then on and
///   fills the canonical Common definitions and a derived client execution cache.
/// - Headless runs (no GameClient init; e.g. Main `ini_crc_boot` loading
///   `Data/INI/FXList.ini`): this table entry is the only parser and feeds
///   the Common `ini_fx_list` store consumed by `thing_template` per-unit FX,
///   `ini_damage_fx`, and Main `host_fx_list_dispatch`. Removing it would
///   turn those loads into hard "Unknown block" errors (non-tolerant
///   dispatch in `INI::parse_file`), so it must stay.
///
/// Keep this loop's grammar equal to the GameClient parser: name token
/// skipping `=` (via `get_next_value_token`), `End`-terminated property
/// blocks, unknown nugget kind -> `INIError::InvalidData`.
fn parse_fx_list_block(ini: &mut INI) -> INIResult<()> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    let mut fx_list = super::super::ini_fx_list::FXList::new(AsciiString::from(name.as_str()));

    loop {
        if read_block_line(ini)? {
            break;
        }

        // Client parity: the nugget kind is the FIRST token of the line
        // (C++ `initFromINI` field lookup), not the whole trimmed line.
        let nugget_kind = ini.buffer.trim().split_whitespace().next().unwrap_or("");
        if nugget_kind.is_empty() {
            continue;
        }
        if nugget_kind.eq_ignore_ascii_case("End") {
            break;
        }

        let nugget_kind = nugget_kind.to_string();
        let mut properties = HashMap::new();
        loop {
            if read_block_line(ini)? {
                break;
            }
            if ini.buffer.trim().is_empty() {
                continue;
            }
            if ini.buffer.trim().eq_ignore_ascii_case("End") {
                break;
            }
            let (key, value) = parse_key_value_line(&ini.buffer).ok_or(INIError::InvalidData)?;
            properties.insert(key.to_ascii_uppercase(), value);
        }

        let nugget = super::super::ini_fx_list::parse_fx_nugget_definition(&nugget_kind, &properties)
            .map_err(|error| {
                eprintln!(
                    "FXList '{}' nugget '{}' failed near line {}: {}",
                    name,
                    nugget_kind,
                    ini.get_line_num(),
                    error
                );
                log::warn!(
                    "FXList '{}' nugget '{}' failed near line {}: {}",
                    name,
                    nugget_kind,
                    ini.get_line_num(),
                    error
                );
                INIError::InvalidData
            })?;
        fx_list.add_nugget(nugget);
    }

    let mut store = super::super::ini_fx_list::get_fx_list_store_mut();
    store.add_fx_list(fx_list);
    Ok(())
}

/// C++ `LocomotorStore::parseLocomotorTemplateDefinition` into the receiving
/// engine's `TheLocomotorStore`; a parse that fills no engine fails closed.
fn parse_locomotor_block(ini: &mut INI) -> INIResult<()> {
    let Some(common) = ini.receiving_common().cloned() else {
        log::warn!("Locomotor block outside an INI that fills a CommonServices");
        return Err(INIError::InvalidData);
    };
    let locomotor = common.ini.locomotor_handle();
    let mut store = locomotor.write();
    parse_locomotor_block_into(ini, &mut store)
}

pub(crate) fn parse_locomotor_block_into(
    ini: &mut INI,
    store: &mut super::super::ini_locomotor::LocomotorStore,
) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    store
        .apply_definition(&name, &properties)
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_rank_block(ini: &mut INI) -> INIResult<()> {
    super::super::ini_rank::parse_rank_definition(ini).map_err(|_| INIError::InvalidData)
}

fn parse_credits_block(ini: &mut INI) -> INIResult<()> {
    super::super::ini_credits::parse_credits_definition(ini).map_err(|_| INIError::InvalidData)
}

fn parse_eva_event_block(ini: &mut INI) -> INIResult<()> {
    super::super::ini_eva_event::parse_eva_event_definition(ini).map_err(|_| INIError::InvalidData)
}

fn parse_particle_system_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    if ini.particle_definitions_admitted {
        return Ok(());
    }
    // C++ INIParticleSys.cpp:24-32 — find-or-create on TheParticleSystemManager.
    let template = super::super::ini_particle_sys::IniParticleSys::parse_particle_system_block(
        AsciiString::from(name.as_str()),
        properties,
    )
    .map_err(|_| INIError::InvalidData)?;
    super::super::ini_particle_sys::IniParticleSys::register_template(template)
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_special_power_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    crate::common::rts::special_power::get_special_power_store_mut()
        .parse_special_power_definition_with_load_type(
            name.as_str(),
            &properties,
            ini.get_load_type(),
        )
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_terrain_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    if let Some(target) = ini.terrain_types_target.as_mut() {
        return target
            .register_terrain_properties(AsciiString::from(name.as_str()), &properties)
            .map_err(|_| INIError::InvalidData);
    }
    let terrain = super::super::ini_terrain::IniTerrain::parse_terrain_block(
        AsciiString::from(name.as_str()),
        properties,
    )
    .map_err(|_| INIError::InvalidData)?;
    super::super::ini_terrain::IniTerrain::register_terrain_type(terrain)
        .map_err(|_| INIError::InvalidData)?;
    Ok(())
}

/// C++ `INI::parseUpgradeDefinition` -> `UpgradeCenter::parseUpgradeDefinition`
/// (Upgrade.cpp:451-473): the one load path for every `Upgrade` block.
fn parse_upgrade_block(ini: &mut INI) -> INIResult<()> {
    if let Some(mut center) = ini.owned_upgrade_center_target.take() {
        let result = center.parse_upgrade_definition(ini);
        ini.owned_upgrade_center_target = Some(center);
        return result;
    }
    let center = ini.upgrade_center_target();
    let mut center = center
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    center.parse_upgrade_definition(ini)
}

fn parse_video_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    let video = super::super::ini_video::IniVideo::parse_video_block(
        AsciiString::from(name.as_str()),
        properties,
    )
    .map_err(|_| INIError::InvalidData)?;
    super::super::ini_video::IniVideo::register_video(video).map_err(|_| INIError::InvalidData)?;
    Ok(())
}

fn parse_water_set_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_named_property_block(ini)?;
    ini.water_definitions
        .get_or_insert_with(Default::default)
        .apply_setting(&name, properties)
        .map_err(|_| INIError::InvalidData)
}

fn parse_water_transparency_block(ini: &mut INI) -> INIResult<()> {
    let properties = parse_unnamed_property_block(ini)?;
    let load_type = ini.get_load_type();
    ini.water_definitions
        .get_or_insert_with(Default::default)
        .apply_transparency(load_type, properties)
        .map_err(|_| INIError::InvalidData)
}

fn parse_weapon_block(ini: &mut INI) -> INIResult<()> {
    let (name, properties) = parse_weapon_property_block(ini)?;
    super::super::ini_weapon::IniWeapon::register_definition(
        AsciiString::from(name.as_str()),
        properties,
        ini.get_load_type(),
    )
    .map_err(|error| {
        eprintln!(
            "Weapon '{}' failed near line {}: {}",
            name,
            ini.get_line_num(),
            error
        );
        log::warn!(
            "Weapon '{}' failed near line {}: {}",
            name,
            ini.get_line_num(),
            error
        );
        INIError::InvalidData
    })?;
    Ok(())
}

// GameLOD wrapper functions - convert Result<(), String> to INIResult<()>
fn parse_static_game_lod_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_game_lod::parse_static_game_lod_definition(ini))
}

fn parse_dynamic_game_lod_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_game_lod::parse_dynamic_game_lod_definition(ini))
}

fn parse_lod_preset_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_game_lod::parse_lod_preset(ini))
}

fn parse_bench_profile_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_game_lod::parse_bench_profile(ini))
}

fn parse_really_low_mhz_block(ini: &mut INI) -> INIResult<()> {
    parse_block_result(super::super::ini_game_lod::parse_really_low_mhz(ini))
}

pub(super) const BLOCK_PARSE_TABLE: &[BlockParse] = &[
    BlockParse {
        token: "AIData",
        parse: super::super::ini_ai_data::parse_ai_data_definition,
    },
    BlockParse {
        token: "Animation",
        parse: super::super::ini_animation::parse_anim2d_definition,
    },
    BlockParse {
        token: "Armor",
        parse: parse_armor_block,
    },
    BlockParse {
        token: "AudioEvent",
        parse: super::super::ini_audio_event_info::parse_audio_event_definition,
    },
    BlockParse {
        token: "AudioSettings",
        parse: super::super::ini_audio_settings::parse_audio_settings_definition,
    },
    BlockParse {
        token: "BeaconButtonDisabled",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "BuddyButtonDisabled",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "ButtonSet",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "Campaign",
        parse: super::super::ini_campaign::parse_campaign_definition,
    },
    BlockParse {
        token: "ChallengeGenerals",
        parse: super::super::ini_challenge_generals::parse_challenge_generals_definition,
    },
    BlockParse {
        token: "CommandButton",
        parse: super::super::ini_command_button::parse_command_button_definition,
    },
    BlockParse {
        token: "CommandMap",
        parse: super::super::ini_command_map::parse_meta_map_definition,
    },
    BlockParse {
        token: "CommandSet",
        parse: super::super::ini_command_set::parse_command_set_definition,
    },
    BlockParse {
        token: "ControlBarResizer",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "ControlBarScheme",
        parse: super::super::ini_control_bar_scheme::parse_control_bar_scheme_definition,
    },
    BlockParse {
        token: "Crate",
        parse: super::super::ini_crate::parse_crate_template_definition,
    },
    BlockParse {
        token: "CrateData",
        parse: super::super::ini_crate::parse_crate_template_definition,
    },
    BlockParse {
        token: "DamageFX",
        parse: parse_damage_fx_block,
    },
    BlockParse {
        token: "DialogEvent",
        parse: super::super::ini_audio_event_info::parse_dialog_definition,
    },
    BlockParse {
        token: "Credits",
        parse: parse_credits_block,
    },
    BlockParse {
        token: "EvaEvent",
        parse: parse_eva_event_block,
    },
    BlockParse {
        token: "DrawGroupInfo",
        parse: super::super::ini_draw_group_info::parse_draw_group_number_definition,
    },
    BlockParse {
        token: "GameData",
        parse: parse_game_data_block,
    },
    // Client runs: GameClient `fx_list::init_fx_list_store` registers the
    // winning "FXList" parser via `register_block_parser`, which
    // `find_block_parser` prefers over this entry. This entry stays as the
    // headless fallback feeding the Common `ini_fx_list` store — see
    // `parse_fx_list_block` for the full precedence analysis.
    BlockParse {
        token: "FXList",
        parse: parse_fx_list_block,
    },
    BlockParse {
        token: "HeaderTemplate",
        parse: super::super::ini_header_template::parse_header_template_definition,
    },
    BlockParse {
        token: "InGameUI",
        parse: super::super::ini_in_game_ui::parse_in_game_ui_definition,
    },
    BlockParse {
        token: "Locomotor",
        parse: parse_locomotor_block,
    },
    BlockParse {
        token: "Language",
        parse: super::super::ini_language::parse_language_definition,
    },
    BlockParse {
        token: "MapCache",
        parse: parse_map_cache_block,
    },
    BlockParse {
        token: "MapData",
        parse: parse_map_data_block,
    },
    BlockParse {
        token: "MappedImage",
        parse: parse_mapped_image_block,
    },
    BlockParse {
        token: "MiscAudio",
        parse: super::super::ini_misc_audio::parse_misc_audio,
    },
    BlockParse {
        token: "Mouse",
        parse: super::super::ini_mouse::parse_mouse_definition,
    },
    BlockParse {
        token: "MouseCursor",
        parse: super::super::ini_mouse::parse_mouse_cursor_definition,
    },
    BlockParse {
        token: "MultiplayerColor",
        parse: super::super::ini_multiplayer::parse_multiplayer_color_definition,
    },
    BlockParse {
        token: "MultiplayerSettings",
        parse: super::super::ini_multiplayer::parse_multiplayer_settings_definition,
    },
    BlockParse {
        token: "MultiplayerStartingMoneyChoice",
        parse: super::super::ini_multiplayer::parse_multiplayer_starting_money_choice_definition,
    },
    BlockParse {
        token: "OnlineChatColors",
        parse: super::super::ini_online_chat_colors::parse_online_chat_color_definition,
    },
    BlockParse {
        token: "PlayerTemplate",
        parse: super::super::ini_player_template::parse_player_template_definition,
    },
    BlockParse {
        token: "ParticleSystem",
        parse: parse_particle_system_block,
    },
    BlockParse {
        token: "MusicTrack",
        parse: super::super::ini_audio_event_info::parse_music_track_definition,
    },
    BlockParse {
        token: "Object",
        parse: parse_object_block,
    },
    BlockParse {
        token: "ObjectReskin",
        parse: parse_object_reskin_block,
    },
    BlockParse {
        token: "ObjectCreationList",
        parse: parse_object_creation_list_block,
    },
    BlockParse {
        token: "OptionsButtonDisabled",
        parse: parse_passthrough_block,
    },
    BlockParse {
        token: "WebpageURL",
        parse: parse_webpage_url_block,
    },
    BlockParse {
        token: "Road",
        parse: parse_road_block,
    },
    BlockParse {
        token: "Rank",
        parse: parse_rank_block,
    },
    BlockParse {
        token: "SpecialPower",
        parse: parse_special_power_block,
    },
    BlockParse {
        token: "Terrain",
        parse: parse_terrain_block,
    },
    BlockParse {
        token: "Bridge",
        parse: parse_bridge_block,
    },
    BlockParse {
        token: "Upgrade",
        parse: parse_upgrade_block,
    },
    BlockParse {
        token: "Video",
        parse: parse_video_block,
    },
    BlockParse {
        token: "WaterSet",
        parse: parse_water_set_block,
    },
    BlockParse {
        token: "WaterTransparency",
        parse: parse_water_transparency_block,
    },
    BlockParse {
        token: "Weapon",
        parse: parse_weapon_block,
    },
    BlockParse {
        token: "WindowTransition",
        parse: super::super::ini_window_transition::parse_window_transition_block,
    },
    BlockParse {
        token: "Science",
        parse: parse_science_block,
    },
    BlockParse {
        token: "Weather",
        parse: super::super::ini_weather::parse_weather_definition,
    },
    // GameLOD block parsers
    BlockParse {
        token: "StaticGameLOD",
        parse: parse_static_game_lod_block,
    },
    BlockParse {
        token: "DynamicGameLOD",
        parse: parse_dynamic_game_lod_block,
    },
    BlockParse {
        token: "LODPreset",
        parse: parse_lod_preset_block,
    },
    BlockParse {
        token: "BenchProfile",
        parse: parse_bench_profile_block,
    },
    BlockParse {
        token: "ReallyLowMHz",
        parse: parse_really_low_mhz_block,
    },
    // Script parsers
    BlockParse {
        token: "ScriptAction",
        parse: super::super::ini_script::parse_script_action_definition,
    },
    BlockParse {
        token: "ScriptCondition",
        parse: super::super::ini_script::parse_script_condition_definition,
    },
];
