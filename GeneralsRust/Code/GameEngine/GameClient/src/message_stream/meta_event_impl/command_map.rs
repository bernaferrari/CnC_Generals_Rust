// Split from `message_stream/meta_event.rs` dump. Included by `meta_event_impl/mod.rs`.

fn ensure_meta_map_loaded() {
    if with_meta_map_ref(|map| !map.records.is_empty()) {
        return;
    }
    // Idempotent per Common bag (each engine registers into its own INI).
    let _ = register_block_parser("CommandMap", parse_meta_map_definition);
    load_meta_map_files();
}

fn load_meta_map_files() {
    let mut ini = INI::new();
    let paths = discover_command_map_files();
    if paths.is_empty() {
        for (index, virtual_path) in [
            "Data/INI/CommandMap.ini",
            "Data/INI/CommandMapDebug.ini",
            "Data/INI/CommandMapDemo.ini",
            "Data/English/CommandMap.ini",
        ]
        .into_iter()
        .enumerate()
        {
            let load_type = if index == 0 {
                INILoadType::Overwrite
            } else {
                INILoadType::MultiFile
            };
            let _ = ini.load(virtual_path, load_type);
        }
        return;
    }
    for (index, path) in paths.into_iter().enumerate() {
        let load_type = if index == 0 {
            INILoadType::Overwrite
        } else {
            INILoadType::MultiFile
        };
        let _ = ini.load(path, load_type);
    }
}

fn discover_command_map_files() -> Vec<PathBuf> {
    let mut roots = Vec::<PathBuf>::new();
    let mut seen_roots = HashSet::<PathBuf>::new();

    let mut push_root = |path: PathBuf| {
        if seen_roots.insert(path.clone()) {
            roots.push(path);
        }
    };

    push_root(PathBuf::from("."));
    if let Ok(current) = std::env::current_dir() {
        push_root(current.clone());
        for ancestor in current.ancestors() {
            push_root(ancestor.to_path_buf());
        }
    }

    if let Some(global) = get_global_data() {
        let mod_dir = global.read().mod_dir.clone();
        if !mod_dir.trim().is_empty() {
            push_root(PathBuf::from(mod_dir.trim()));
        }
    }

    let mut files = Vec::new();
    let mut seen = HashSet::new();

    for root in roots {
        push_command_map_file(&mut files, &mut seen, root.join("Data/INI/CommandMap.ini"));
        push_command_map_file(
            &mut files,
            &mut seen,
            root.join("Data/INI/CommandMapDebug.ini"),
        );
        push_command_map_file(
            &mut files,
            &mut seen,
            root.join("Data/INI/CommandMapDemo.ini"),
        );

        for extracted in [
            root.join("windows_game/extracted_big_files/INIZH"),
            root.join("windows_game/extracted_big_files_v2/INIZH"),
        ] {
            push_command_map_file(
                &mut files,
                &mut seen,
                extracted.join("Data/INI/CommandMap.ini"),
            );
            push_command_map_file(
                &mut files,
                &mut seen,
                extracted.join("Data/INI/CommandMapDebug.ini"),
            );
            push_command_map_file(
                &mut files,
                &mut seen,
                extracted.join("Data/INI/CommandMapDemo.ini"),
            );
        }

        for localized in [
            root.join("windows_game/extracted_big_files/EnglishZH"),
            root.join("windows_game/extracted_big_files/W3DEnglishZH"),
            root.join("windows_game/extracted_big_files_v2/EnglishZH"),
            root.join("windows_game/extracted_big_files_v2/W3DEnglishZH"),
        ] {
            push_command_map_file(
                &mut files,
                &mut seen,
                localized.join("Data/English/CommandMap.ini"),
            );
        }
    }

    files
}

fn push_command_map_file(files: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, path: PathBuf) {
    if path.is_file()
        && game_engine::common::system::install_layout::ini_loose_override_is_authoritative(&path)
    {
        let key = std::fs::canonicalize(&path).unwrap_or(path.clone());
        if seen.insert(key) {
            files.push(path);
        }
    }
}

impl MetaMap {
    pub(crate) fn entries(&self) -> Vec<CommandMapEntry> {
        self.iter()
            .map(|record| CommandMapEntry {
                name: record.name.clone(),
                key: record.key,
                mod_state: record.mod_state,
                category: record.category.clone(),
                description: translate_command_map_label(&record.description),
                display_name: translate_command_map_label(&record.display_name),
            })
            .collect()
    }

    pub(crate) fn rebind(&mut self, name: &str, key: u32, mod_state: u32) -> bool {
        let Some(record) = self.records.iter_mut().find(|record| record.name == name) else {
            return false;
        };
        self.original_bindings
            .entry(record.name.clone())
            .or_insert((record.key, record.mod_state));
        record.key = key;
        record.mod_state = mod_state;
        true
    }

    pub(crate) fn reset_user_bindings(&mut self) {
        for record in &mut self.records {
            if let Some((key, modifiers)) = self.original_bindings.remove(&record.name) {
                record.key = key;
                record.mod_state = modifiers;
            }
        }
    }
}

pub fn get_command_map_entries() -> Vec<CommandMapEntry> {
    ensure_meta_map_loaded();
    with_meta_map_ref(MetaMap::entries)
}

/// C++ `MetaEventTranslator::translateGameMessage` key+modifier lookup.
/// Returns the CommandMap name bound to this key chord, if any.
pub fn lookup_command_map_name(key: u32, mod_state: u32) -> Option<String> {
    lookup_command_map_name_usable(key, mod_state, COMMANDUSABLE_GAME)
}

/// Same chord lookup with an explicit UseableIn mask (SHELL vs GAME).
/// C++ MetaEvent.cpp:421-430 skips GAME-only while the shell is active.
pub fn lookup_command_map_name_usable(
    key: u32,
    mod_state: u32,
    usable_mask: u32,
) -> Option<String> {
    lookup_command_map_name_usable_transition(key, mod_state, usable_mask, Transition::Down)
}

/// C++ MetaEvent walks TheMetaMap for KEY_UP as well as KEY_DOWN so END_* metas fire.
pub fn lookup_command_map_name_usable_transition(
    key: u32,
    mod_state: u32,
    usable_mask: u32,
    transition: Transition,
) -> Option<String> {
    ensure_meta_map_loaded();
    with_meta_map_ref(|map| {
        map.iter()
            .find(|record| {
                record.key == key
                    && record.mod_state == mod_state
                    && record.transition == transition
                    && (record.usable_in & usable_mask) != 0
            })
            .map(|record| record.name.clone())
    })
}

/// KEY_UP remaps (END_CAMERA_*, END_FORCEATTACK, END_FORCEMOVE).
pub fn lookup_command_map_name_usable_up(
    key: u32,
    mod_state: u32,
    usable_mask: u32,
) -> Option<String> {
    lookup_command_map_name_usable_transition(key, mod_state, usable_mask, Transition::Up)
}


pub const COMMAND_MAP_USABLE_SHELL: u32 = COMMANDUSABLE_SHELL;
pub const COMMAND_MAP_USABLE_GAME: u32 = COMMANDUSABLE_GAME;

/// True when CommandMap.ini / Keyboard Options still owns this command name.
pub fn command_map_binds(name: &str) -> bool {
    ensure_meta_map_loaded();
    with_meta_map_ref(|map| {
        map.iter()
            .any(|record| record.name.eq_ignore_ascii_case(name))
    })
}

/// C++ `INI::parseAndTranslateLabel` (`MetaEvent.cpp:337-339`).
pub fn translate_command_map_label(label: &str) -> String {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let (text, exists) = crate::game_text::GameText::fetch_with_exists(trimmed);
    if exists { text } else { trimmed.to_string() }
}

fn command_map_labels_match(stored: &str, query: &str) -> bool {
    stored.eq_ignore_ascii_case(query)
        || translate_command_map_label(stored).eq_ignore_ascii_case(query)
}

const LOWEST_GRAPHICS_DETAIL_NOTICE: &str = "GUI:DetailsSetToLowest";

/// C++ CommandXlat.cpp:3098–3140. The standalone command uses its Core flag.
fn apply_toggle_lower_details(ui: &mut crate::message_stream::ReceivingUi<'_>) {
    let common = game_engine::common::common_services::common_services();
    if lower_graphics_detail(&common).is_some() {
        TheGameLogic::set_show_behind_building_markers(false);
        ui.message(LOWEST_GRAPHICS_DETAIL_NOTICE);
    }
}

/// Apply the native graphics command to the receiving match and its GameData.
/// The caller delivers the original localization key to its own HUD.
pub fn apply_receiving_graphics_meta(
    action: game_engine::common::message_stream::GraphicsMetaAction,
    common: &game_engine::common::common_services::CommonServices,
    show_markers: &mut bool,
) -> Option<&'static str> {
    use game_engine::common::message_stream::GraphicsMetaAction as Action;
    match action {
        Action::ToggleBehindBuildings => {
            let data = match common.system.global_data.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            data.as_ref()?;
            Some(toggle_behind_buildings(show_markers))
        }
        Action::ToggleLowerDetails => {
            lower_graphics_detail(common)?;
            *show_markers = false;
            Some(LOWEST_GRAPHICS_DETAIL_NOTICE)
        }
    }
}

fn toggle_behind_buildings(show_markers: &mut bool) -> &'static str {
    // CommandXlat.cpp:3929–3937 emits the heat-signature notice.
    *show_markers = !*show_markers;
    if *show_markers {
        "GUI:HideBehindBuildings"
    } else {
        "GUI:ShowBehindBuildings"
    }
}

fn lower_graphics_detail(
    common: &game_engine::common::common_services::CommonServices,
) -> Option<()> {
    // CommandXlat.cpp:3102 initializes isLowDetails to FALSE and never
    // assigns to it. Every invocation reaches the lowering branch.
    let authored = match common.system.global_data.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
    .clone()?;
    {
        let mut data = authored.write();
        data.use_shadow_volumes = false;
        data.use_light_map = false;
        data.use_cloud_map = false;
        data.max_particle_count = DROPPED_MAX_PARTICLE_COUNT;
    }
    let mut runtime = common.system.runtime_global_data.write();
    runtime.writable.use_shadow_volumes = false;
    runtime.use_light_map = false;
    runtime.use_cloud_map = false;
    runtime.max_particle_count = DROPPED_MAX_PARTICLE_COUNT;
    Some(())
}

pub fn update_command_map_entry(
    category: &str,
    display_name: &str,
    key: u32,
    mod_state: u32,
) -> bool {
    ensure_meta_map_loaded();
    with_meta_map(|map| {
        let Some(record) = map.records.iter_mut().find(|record| {
            command_map_labels_match(&record.display_name, display_name)
                && record.category.eq_ignore_ascii_case(category)
        }) else {
            return false;
        };

        record.key = key;
        record.mod_state = mod_state;
        true
    })
}

pub fn reset_command_map_entries() {
    let _ = register_block_parser("CommandMap", parse_meta_map_definition);
    with_meta_map(|map| map.records.clear());
    load_meta_map_files();
}

/// Parse one authored source directly into its receiving client's map.
pub fn apply_command_map_source(map: &mut MetaMap, source: &str) -> INIResult<()> {
    let mut ini = INI::new();
    ini.with_inline_source(source, |ini| {
        while !ini.is_eof() {
            ini.read_line()?;
            if ini.is_eof() { break; }
            let tokens = ini.get_line_tokens();
            if tokens.first().is_some_and(|token| token.eq_ignore_ascii_case("CommandMap")) {
                map.add_record(parse_meta_map_record(ini)?);
            }
        }
        Ok(())
    })
}

/// Look up a chord on the receiving client's owned map.
pub fn lookup_receiving_command_map(
    map: &MetaMap, key: u32, mod_state: u32, usable_mask: u32, down: bool,
) -> Option<String> {
    let transition = if down { Transition::Down } else { Transition::Up };
    map.iter().find(|record| record.key == key && record.mod_state == mod_state
        && record.transition == transition && record.usable_in & usable_mask != 0)
        .map(|record| record.name.clone())
}

fn parse_meta_map_definition(ini: &mut INI) -> INIResult<()> {
    let record = parse_meta_map_record(ini)?;
    with_meta_map(|map| map.add_record(record));
    Ok(())
}

fn parse_meta_map_record(ini: &mut INI) -> INIResult<MetaMapRec> {
    let tokens = ini.get_line_tokens();
    let name = tokens
        .iter()
        .skip(1)
        .find(|token| **token != "=")
        .ok_or(INIError::InvalidData)?
        .to_string();

    if !is_supported_command_map_name(&name) {
        return Err(INIError::InvalidData);
    }

    let meta = lookup_meta_message_type(&name);
    let mut record = MetaMapRec {
        name: name.clone(),
        meta,
        key: 0,
        transition: Transition::Down,
        mod_state: 0,
        usable_in: COMMANDUSABLE_NONE,
        category: String::new(),
        description: String::new(),
        display_name: String::new(),
    };

    loop {
        let Some((key, values)) = parse_block_field(ini)? else {
            continue;
        };
        if key.eq_ignore_ascii_case("End") {
            break;
        }

        match key.to_ascii_uppercase().as_str() {
            "KEY" => {
                if let Some(value) = values.first() {
                    if let Some(code) = lookup_key_code(value) {
                        record.key = code;
                    }
                }
            }
            "TRANSITION" => {
                if let Some(value) = values.first() {
                    record.transition = parse_transition(value);
                }
            }
            "MODIFIERS" => {
                if let Some(value) = values.first() {
                    record.mod_state = parse_mod_state(value);
                }
            }
            "USEABLEIN" => {
                record.usable_in = parse_usable_in(&values);
            }
            "CATEGORY" => {
                if let Some(value) = values.first() {
                    record.category = value.to_string();
                }
            }
            "DESCRIPTION" => {
                if let Some(value) = values.first() {
                    record.description = translate_command_map_label(value);
                }
            }
            "DISPLAYNAME" => {
                if let Some(value) = values.first() {
                    record.display_name = translate_command_map_label(value);
                }
            }
            _ => {}
        }
    }

    Ok(record)
}

fn is_dispatch_handled_cpp_command_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    match upper.as_str() {
        "CHEAT_ADD_CASH"
        | "CHEAT_DESHROUD"
        | "CHEAT_GIVE_ALL_SCIENCES"
        | "CHEAT_GIVE_SCIENCEPURCHASEPOINTS"
        | "CHEAT_INSTANT_BUILD"
        | "CHEAT_KILL_SELECTION"
        | "CHEAT_SHOW_HEALTH"
        | "CHEAT_SWITCH_TEAMS"
        | "CHEAT_TOGGLE_HAND_OF_GOD_MODE"
        | "CHEAT_TOGGLE_MESSAGE_TEXT"
        | "CHEAT_TOGGLE_SPECIAL_POWER_DELAYS"
        | "DEMO_ADDCASH"
        | "DEMO_BEGIN_ADJUST_FOV"
        | "DEMO_BEGIN_ADJUST_PITCH"
        | "DEMO_BATTLE_CRY"
        | "DEBUG_DUMP_ALL_PLAYER_OBJECTS"
        | "DEBUG_DUMP_PLAYER_OBJECTS"
        | "DEBUG_DRAWABLE_ID_PERFORMANCE"
        | "DEBUG_OBJECT_ID_PERFORMANCE"
        | "DEBUG_SLEEPY_UPDATE_PERFORMANCE"
        | "DEMO_CYCLE_EXTENT_TYPE"
        | "DEMO_CYCLE_LOD_LEVEL"
        | "DEMO_DECR_ANIM_SKATE_SPEED"
        | "DEMO_DECR_EXTENT_HEIGHT"
        | "DEMO_DECR_EXTENT_HEIGHT_LARGE"
        | "DEMO_DECR_EXTENT_MAJOR"
        | "DEMO_DECR_EXTENT_MAJOR_LARGE"
        | "DEMO_DECR_EXTENT_MINOR"
        | "DEMO_DECR_EXTENT_MINOR_LARGE"
        | "DEMO_DESHROUD"
        | "DEMO_DUMP_ASSETS"
        | "DEMO_ENSHROUD"
        | "DEMO_END_ADJUST_FOV"
        | "DEMO_END_ADJUST_PITCH"
        | "DEMO_FREE_BUILD"
        | "DEMO_GIVE_ALL_SCIENCES"
        | "DEMO_GIVE_RANKLEVEL"
        | "DEMO_GIVE_SCIENCEPURCHASEPOINTS"
        | "DEMO_GIVE_VETERANCY"
        | "DEMO_INSTANT_BUILD"
        | "DEMO_INCR_EXTENT_HEIGHT"
        | "DEMO_INCR_EXTENT_HEIGHT_LARGE"
        | "DEMO_INCR_EXTENT_MAJOR"
        | "DEMO_INCR_EXTENT_MAJOR_LARGE"
        | "DEMO_INCR_EXTENT_MINOR"
        | "DEMO_INCR_EXTENT_MINOR_LARGE"
        | "DEMO_INCR_ANIM_SKATE_SPEED"
        | "DEMO_KILL_ALL_ENEMIES"
        | "DEMO_KILL_SELECTION"
        | "DEMO_LOCK_CAMERA_TO_PLANES"
        | "DEMO_LOCK_CAMERA_TO_SELECTION"
        | "DEMO_LOD_DECREASE"
        | "DEMO_LOD_INCREASE"
        | "DEMO_MUSIC_NEXT_TRACK"
        | "DEMO_MUSIC_PREV_TRACK"
        | "DEMO_NEXT_OBJECTIVE_MOVIE"
        | "DEMO_PERFORM_STATISTICAL_DUMP"
        | "DEMO_PLAY_CAMEO_MOVIE"
        | "DEMO_REMOVE_PREREQ"
        | "DEMO_SHOW_AUDIO_LOCATIONS"
        | "DEMO_SHOW_EXTENTS"
        | "DEMO_SHOW_HEALTH"
        | "DEMO_SWITCH_TEAMS"
        | "DEMO_SWITCH_TEAMS_CHINA_USA"
        | "DEMO_SWITCH_TEAMS_BETWEEN_CHINA_USA"
        | "DEMO_TAKE_RANKLEVEL"
        | "DEMO_TAKE_VETERANCY"
        | "DEMO_TIME_OF_DAY"
        | "DEMO_DEBUG_SELECTION"
        | "DEMO_TOGGLE_AI_DEBUG"
        | "DEMO_TOGGLE_AUDIODEBUG"
        | "DEMO_TOGGLE_AVI"
        | "DEMO_TOGGLE_BEHIND_BUILDINGS"
        | "DEMO_TOGGLE_CASHMAPDEBUG"
        | "DEMO_TOGGLE_CAMERA_DEBUG"
        | "DEMO_TOGGLE_DEBUG_STATS"
        | "DEMO_TOGGLE_FEATHER_WATER"
        | "DEMO_TOGGLE_FOGOFWAR"
        | "DEMO_TOGGLE_GRAPHICALFRAMERATEBAR"
        | "DEMO_TOGGLE_GREEN_VIEW"
        | "DEMO_TOGGLE_MESSAGE_TEXT"
        | "DEMO_TOGGLE_METRICS"
        | "DEMO_TOGGLE_MILITARY_SUBTITLES"
        | "DEMO_TOGGLE_MOTION_BLUR_ZOOM"
        | "DEMO_TOGGLE_MUSIC"
        | "DEMO_TOGGLE_NETWORK"
        | "DEMO_TOGGLE_NO_DRAW"
        | "DEMO_TOGGLE_PARTICLEDEBUG"
        | "DEMO_TOGGLE_PROJECTILEDEBUG"
        | "DEMO_TOGGLE_BW_VIEW"
        | "DEMO_TOGGLE_RED_VIEW"
        | "DEMO_TOGGLE_RENDER"
        | "DEMO_TOGGLE_LETTERBOX"
        | "DEMO_TOGGLE_SHADOW_VOLUMES"
        | "DEMO_TOGGLE_SOUND"
        | "DEMO_TOGGLE_SPECIAL_POWER_DELAYS"
        | "DEMO_TOGGLE_SUPPLY_CENTER_PLACEMENT"
        | "DEMO_TOGGLE_HAND_OF_GOD_MODE"
        | "DEMO_TOGGLE_HURT_ME_MODE"
        | "DEMO_TEST_SURRENDER"
        | "DEMO_TOGGLE_THREATDEBUG"
        | "DEMO_TOGGLE_TRACKMARKS"
        | "DEMO_TOGGLE_VISIONDEBUG"
        | "DEMO_TOGGLE_WATERPLANE"
        | "DEMO_TOGGLE_ZOOM_LOCK"
        | "DEMO_VTUNE_OFF"
        | "DEMO_VTUNE_ON"
        | "HELP"
        | "DEMO_WIN" => true,
        _ => {
            parse_runscript_alias(&upper).is_some() || parse_objective_movie_alias(&upper).is_some()
        }
    }
}

fn is_unimplemented_cpp_command_name(name: &str) -> bool {
    // C++ MetaEvent.cpp table entries that exist in CommandMap files but are not
    // represented as typed Rust messages yet. Keep these accepted/consumed so keybind
    // behavior stays aligned while the full message pipeline is still being ported.
    if is_dispatch_handled_cpp_command_name(name) {
        return false;
    }

    false
}

fn is_runtime_command_map_alias(name: &str) -> bool {
    name.eq_ignore_ascii_case("PLACE_BEACON")
        || name.eq_ignore_ascii_case("DELETE_BEACON")
        || name.eq_ignore_ascii_case("TOGGLE_LOWER_DETAILS")
}

fn is_supported_command_map_name(name: &str) -> bool {
    lookup_meta_message_type(name).is_some()
        || is_runtime_command_map_alias(name)
        || is_dispatch_handled_cpp_command_name(name)
        || is_unimplemented_cpp_command_name(name)
}

/// The receiving world's local Player; no process-wide roster fallback.
fn with_local_player_mut<F>(world: Option<&gamelogic::system::engine_stores::WorldServices>, f: F) -> bool
where
    F: FnOnce(&mut gamelogic::player::Player),
{
    let Some(world) = world else {
        return false;
    };
    let Some(local_player) = world.players().read().ok().and_then(|list| list.get_local_player().cloned()) else {
        return false;
    };
    let Ok(mut player) = local_player.write() else {
        return false;
    };
    f(&mut player);
    true
}

/// Lend the local Player with its roster's rank cap
/// (C++ `TheGameLogic->getRankLevelLimit()` of the same world).
/// C++ `ThePlayerList->getLocalPlayer()` of the receiving world only; with no
/// world bound there is no player to change (no process-wide roster fallback).
fn with_local_player_rank_capped_mut<F>(world: Option<&gamelogic::system::engine_stores::WorldServices>, f: F) -> bool
where
    F: FnOnce(&mut gamelogic::player::Player, i32),
{
    let Some(world) = world else {
        return false;
    };
    let roster = std::sync::Arc::clone(world.players());
    let Some((local_player, rank_level_limit)) = roster.read().ok().and_then(|list| {
        list.get_local_player()
            .cloned()
            .map(|player| (player, list.rank_level_limit()))
    }) else {
        return false;
    };

    let Ok(mut local_guard) = local_player.write() else {
        return false;
    };
    f(&mut local_guard, rank_level_limit);
    true
}

fn grant_all_sciences(player: &mut gamelogic::player::Player, world: Option<&gamelogic::system::engine_stores::WorldServices>, frame: u32) {
    if let Some(world) = world {
        let gameplay = world.common().ini.gameplay_defs.read();
        let store = &gameplay.rts_science;
        for (&science, _) in store.iter() {
            if science != SCIENCE_INVALID && store.is_science_grantable(science) {
                player.add_science_impl_for_world(science, Some(world), frame);
            }
        }
    } else if let Some(store) = get_science_store() {
        for (&science, _) in store.iter() {
            if science != SCIENCE_INVALID && store.is_science_grantable(science) {
                player.grant_science(science);
            }
        }
    }
}

#[cfg(test)]
mod command_map_parity_tests {
    use super::*;

    #[test]
    fn display_name_and_description_use_parse_and_translate_label() {
        crate::test_support::ensure_ambient_host();
        // C++ MetaEvent.cpp:337-339 INI::parseAndTranslateLabel.
        let raw = "GUI:CommandMapMissingLabelForTest";
        let translated = translate_command_map_label(raw);
        assert_eq!(
            translated, raw,
            "missing GameText keys must keep the INI token for later fetch"
        );
        assert!(translate_command_map_label("").is_empty());
    }

    #[test]
    fn lookup_command_map_name_sees_options_remaps() {
        crate::test_support::ensure_ambient_host();
        // An authored debug binding already uses the second chord. Install
        // an isolated map to exercise remapping without a chord conflict.
        with_meta_map(|map| {
            map.records.clear();
            map.add_record(MetaMapRec {
                name: "TOGGLE_LOWER_DETAILS".to_string(),
                meta: None,
                key: 0x4C,
                transition: Transition::Down,
                mod_state: 0,
                usable_in: COMMANDUSABLE_GAME,
                category: "CONTROL".to_string(),
                description: String::new(),
                display_name: "Lower Details".to_string(),
            });
        });
        assert_eq!(
            lookup_command_map_name(0x4C, 0).as_deref(),
            Some("TOGGLE_LOWER_DETAILS")
        );
        assert!(update_command_map_entry(
            "CONTROL",
            "Lower Details",
            0x4B,
            1
        ));
        assert_eq!(
            lookup_command_map_name(0x4B, 1).as_deref(),
            Some("TOGGLE_LOWER_DETAILS")
        );
        assert!(lookup_command_map_name(0x4C, 0).is_none());
        reset_command_map_entries();
    }
}
