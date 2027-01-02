//! `CommandMap.ini` key bindings (C++ `MetaEvent.cpp`).
//!
//! Each client owns one [`MetaMap`]. The host loads the authored sources into it
//! and looks chords up by key, modifiers and where the binding may be used.

use game_engine::common::ini::{INI, INIError, INIResult};

use super::game_message::GameMessageType;

const MOD_CTRL: u32 = 1;
const MOD_ALT: u32 = 2;
const MOD_SHIFT: u32 = 4;

const COMMANDUSABLE_NONE: u32 = 0;
const COMMANDUSABLE_SHELL: u32 = 1 << 0;
const COMMANDUSABLE_GAME: u32 = 1 << 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transition {
    Down,
    Up,
    DoubleDown,
}

#[derive(Debug, Clone)]
pub(crate) struct MetaMapRec {
    name: String,
    meta: Option<GameMessageType>,
    key: u32,
    transition: Transition,
    mod_state: u32,
    usable_in: u32,
    category: String,
    description: String,
    display_name: String,
}

#[derive(Debug, Clone)]
pub struct CommandMapEntry {
    pub name: String,
    pub key: u32,
    pub mod_state: u32,
    pub category: String,
    pub description: String,
    pub display_name: String,
}

#[derive(Default)]
pub struct MetaMap {
    pub(crate) records: Vec<MetaMapRec>,
}

impl MetaMap {
    fn add_record(&mut self, record: MetaMapRec) {
        let existing_index = self.records.iter().position(|existing| {
            if let (Some(existing_meta), Some(new_meta)) = (&existing.meta, &record.meta) {
                return existing_meta == new_meta;
            }
            existing.meta.is_none()
                && record.meta.is_none()
                && existing.name.eq_ignore_ascii_case(&record.name)
        });

        if let Some(index) = existing_index {
            self.records[index] = record;
        } else {
            self.records.push(record);
        }
    }

    /// Test the receiving client's bindings before applying a default shortcut.
    pub fn binds_command(&self, name: &str) -> bool {
        self.records.iter().any(|record| record.name.eq_ignore_ascii_case(name))
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &MetaMapRec> {
        self.records.iter()
    }
}

const DROPPED_MAX_PARTICLE_COUNT: i32 = 1000;

pub const COMMAND_MAP_USABLE_SHELL: u32 = COMMANDUSABLE_SHELL;
pub const COMMAND_MAP_USABLE_GAME: u32 = COMMANDUSABLE_GAME;

/// C++ `INI::parseAndTranslateLabel` (`MetaEvent.cpp:337-339`).
pub fn translate_command_map_label(label: &str) -> String {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let (text, exists) = crate::game_text::GameText::fetch_with_exists(trimmed);
    if exists { text } else { trimmed.to_string() }
}

const LOWEST_GRAPHICS_DETAIL_NOTICE: &str = "GUI:DetailsSetToLowest";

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
    runtime.terrain.use_light_map = false;
    runtime.terrain.use_cloud_map = false;
    runtime.particles.max_particle_count = DROPPED_MAX_PARTICLE_COUNT;
    Some(())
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
        let Some((key, values)) = ini.read_block_field()? else {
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

fn is_runtime_command_map_alias(name: &str) -> bool {
    name.eq_ignore_ascii_case("PLACE_BEACON")
        || name.eq_ignore_ascii_case("DELETE_BEACON")
        || name.eq_ignore_ascii_case("TOGGLE_LOWER_DETAILS")
}

fn is_supported_command_map_name(name: &str) -> bool {
    lookup_meta_message_type(name).is_some()
        || is_runtime_command_map_alias(name)
        || is_dispatch_handled_cpp_command_name(name)
}

fn parse_objective_movie_alias(name: &str) -> Option<i32> {
    let upper = name.to_ascii_uppercase();
    let suffix = upper.strip_prefix("DEMO_PLAY_OBJECTIVE_MOVIE")?;
    let value = suffix.parse::<i32>().ok()?;
    if (1..=6).contains(&value) {
        Some(value)
    } else {
        None
    }
}

fn parse_runscript_alias(name: &str) -> Option<(bool, i32)> {
    let upper = name.to_ascii_uppercase();
    if let Some(suffix) = upper.strip_prefix("CHEAT_RUNSCRIPT") {
        let value = suffix.parse::<i32>().ok()?;
        return (1..=9).contains(&value).then_some((true, value));
    }

    if let Some(suffix) = upper.strip_prefix("DEMO_RUNSCRIPT") {
        let value = suffix.parse::<i32>().ok()?;
        return (1..=9).contains(&value).then_some((false, value));
    }

    None
}

fn parse_transition(value: &str) -> Transition {
    match value.to_ascii_uppercase().as_str() {
        "UP" => Transition::Up,
        "DOUBLEDOWN" => Transition::DoubleDown,
        _ => Transition::Down,
    }
}

fn parse_mod_state(value: &str) -> u32 {
    match value.to_ascii_uppercase().as_str() {
        "CTRL" => MOD_CTRL,
        "ALT" => MOD_ALT,
        "SHIFT" => MOD_SHIFT,
        "CTRL_ALT" => MOD_CTRL | MOD_ALT,
        "SHIFT_CTRL" => MOD_SHIFT | MOD_CTRL,
        "SHIFT_ALT" => MOD_SHIFT | MOD_ALT,
        "SHIFT_ALT_CTRL" => MOD_SHIFT | MOD_ALT | MOD_CTRL,
        _ => 0,
    }
}

fn parse_usable_in(values: &[String]) -> u32 {
    let mut flags = 0;
    for value in values {
        match value.to_ascii_uppercase().as_str() {
            "SHELL" => flags |= COMMANDUSABLE_SHELL,
            "GAME" => flags |= COMMANDUSABLE_GAME,
            _ => {}
        }
    }
    flags
}

fn lookup_key_code(name: &str) -> Option<u32> {
    match name.to_ascii_uppercase().as_str() {
        "KEY_ESC" => Some(0x1B),
        "KEY_BACKSPACE" => Some(0x08),
        "KEY_ENTER" => Some(0x0D),
        "KEY_SPACE" => Some(0x20),
        "KEY_TAB" => Some(0x09),
        "KEY_F1" => Some(0x70),
        "KEY_F2" => Some(0x71),
        "KEY_F3" => Some(0x72),
        "KEY_F4" => Some(0x73),
        "KEY_F5" => Some(0x74),
        "KEY_F6" => Some(0x75),
        "KEY_F7" => Some(0x76),
        "KEY_F8" => Some(0x77),
        "KEY_F9" => Some(0x78),
        "KEY_F10" => Some(0x79),
        "KEY_F11" => Some(0x7A),
        "KEY_F12" => Some(0x7B),
        "KEY_A" => Some(0x41),
        "KEY_B" => Some(0x42),
        "KEY_C" => Some(0x43),
        "KEY_D" => Some(0x44),
        "KEY_E" => Some(0x45),
        "KEY_F" => Some(0x46),
        "KEY_G" => Some(0x47),
        "KEY_H" => Some(0x48),
        "KEY_I" => Some(0x49),
        "KEY_J" => Some(0x4A),
        "KEY_K" => Some(0x4B),
        "KEY_L" => Some(0x4C),
        "KEY_M" => Some(0x4D),
        "KEY_N" => Some(0x4E),
        "KEY_O" => Some(0x4F),
        "KEY_P" => Some(0x50),
        "KEY_Q" => Some(0x51),
        "KEY_R" => Some(0x52),
        "KEY_S" => Some(0x53),
        "KEY_T" => Some(0x54),
        "KEY_U" => Some(0x55),
        "KEY_V" => Some(0x56),
        "KEY_W" => Some(0x57),
        "KEY_X" => Some(0x58),
        "KEY_Y" => Some(0x59),
        "KEY_Z" => Some(0x5A),
        "KEY_1" => Some(0x31),
        "KEY_2" => Some(0x32),
        "KEY_3" => Some(0x33),
        "KEY_4" => Some(0x34),
        "KEY_5" => Some(0x35),
        "KEY_6" => Some(0x36),
        "KEY_7" => Some(0x37),
        "KEY_8" => Some(0x38),
        "KEY_9" => Some(0x39),
        "KEY_0" => Some(0x30),
        "KEY_KP1" => Some(0x61),
        "KEY_KP2" => Some(0x62),
        "KEY_KP3" => Some(0x63),
        "KEY_KP4" => Some(0x64),
        "KEY_KP5" => Some(0x65),
        "KEY_KP6" => Some(0x66),
        "KEY_KP7" => Some(0x67),
        "KEY_KP8" => Some(0x68),
        "KEY_KP9" => Some(0x69),
        "KEY_KP0" => Some(0x60),
        "KEY_KPDEL" => Some(0x6E),
        "KEY_KPSTAR" => Some(0x6A),
        "KEY_KPMINUS" => Some(0x6D),
        "KEY_KPPLUS" => Some(0x6B),
        "KEY_UP" => Some(0x26),
        "KEY_DOWN" => Some(0x28),
        "KEY_LEFT" => Some(0x25),
        "KEY_RIGHT" => Some(0x27),
        "KEY_HOME" => Some(0x24),
        "KEY_END" => Some(0x23),
        "KEY_PGUP" => Some(0x21),
        "KEY_PGDN" => Some(0x22),
        "KEY_INS" => Some(0x2D),
        "KEY_DEL" => Some(0x2E),
        "KEY_MINUS" => Some(0xBD),
        "KEY_EQUAL" => Some(0xBB),
        "KEY_LBRACKET" => Some(0xDB),
        "KEY_RBRACKET" => Some(0xDD),
        "KEY_SEMICOLON" => Some(0xBA),
        "KEY_APOSTROPHE" => Some(0xDE),
        "KEY_TICK" => Some(0xC0),
        "KEY_BACKSLASH" => Some(0xDC),
        "KEY_COMMA" => Some(0xBC),
        "KEY_PERIOD" => Some(0xBE),
        "KEY_SLASH" => Some(0xBF),
        "KEY_KPENTER" => Some(0x0D),
        "KEY_KPSLASH" => Some(0x6F),
        "KEY_NONE" => Some(0),
        _ => None,
    }
}

fn lookup_meta_message_type(name: &str) -> Option<GameMessageType> {
    let upper = name.to_ascii_uppercase();
    match upper.as_str() {
        "SAVE_VIEW1" => Some(GameMessageType::MetaSaveView(1)),
        "SAVE_VIEW2" => Some(GameMessageType::MetaSaveView(2)),
        "SAVE_VIEW3" => Some(GameMessageType::MetaSaveView(3)),
        "SAVE_VIEW4" => Some(GameMessageType::MetaSaveView(4)),
        "SAVE_VIEW5" => Some(GameMessageType::MetaSaveView(5)),
        "SAVE_VIEW6" => Some(GameMessageType::MetaSaveView(6)),
        "SAVE_VIEW7" => Some(GameMessageType::MetaSaveView(7)),
        "SAVE_VIEW8" => Some(GameMessageType::MetaSaveView(8)),
        "VIEW_VIEW1" => Some(GameMessageType::MetaViewView(1)),
        "VIEW_VIEW2" => Some(GameMessageType::MetaViewView(2)),
        "VIEW_VIEW3" => Some(GameMessageType::MetaViewView(3)),
        "VIEW_VIEW4" => Some(GameMessageType::MetaViewView(4)),
        "VIEW_VIEW5" => Some(GameMessageType::MetaViewView(5)),
        "VIEW_VIEW6" => Some(GameMessageType::MetaViewView(6)),
        "VIEW_VIEW7" => Some(GameMessageType::MetaViewView(7)),
        "VIEW_VIEW8" => Some(GameMessageType::MetaViewView(8)),
        "CREATE_TEAM0" => Some(GameMessageType::MetaCreateTeam(0)),
        "CREATE_TEAM1" => Some(GameMessageType::MetaCreateTeam(1)),
        "CREATE_TEAM2" => Some(GameMessageType::MetaCreateTeam(2)),
        "CREATE_TEAM3" => Some(GameMessageType::MetaCreateTeam(3)),
        "CREATE_TEAM4" => Some(GameMessageType::MetaCreateTeam(4)),
        "CREATE_TEAM5" => Some(GameMessageType::MetaCreateTeam(5)),
        "CREATE_TEAM6" => Some(GameMessageType::MetaCreateTeam(6)),
        "CREATE_TEAM7" => Some(GameMessageType::MetaCreateTeam(7)),
        "CREATE_TEAM8" => Some(GameMessageType::MetaCreateTeam(8)),
        "CREATE_TEAM9" => Some(GameMessageType::MetaCreateTeam(9)),
        "SELECT_TEAM0" => Some(GameMessageType::MetaSelectTeam(0)),
        "SELECT_TEAM1" => Some(GameMessageType::MetaSelectTeam(1)),
        "SELECT_TEAM2" => Some(GameMessageType::MetaSelectTeam(2)),
        "SELECT_TEAM3" => Some(GameMessageType::MetaSelectTeam(3)),
        "SELECT_TEAM4" => Some(GameMessageType::MetaSelectTeam(4)),
        "SELECT_TEAM5" => Some(GameMessageType::MetaSelectTeam(5)),
        "SELECT_TEAM6" => Some(GameMessageType::MetaSelectTeam(6)),
        "SELECT_TEAM7" => Some(GameMessageType::MetaSelectTeam(7)),
        "SELECT_TEAM8" => Some(GameMessageType::MetaSelectTeam(8)),
        "SELECT_TEAM9" => Some(GameMessageType::MetaSelectTeam(9)),
        "ADD_TEAM0" => Some(GameMessageType::MetaAddTeam(0)),
        "ADD_TEAM1" => Some(GameMessageType::MetaAddTeam(1)),
        "ADD_TEAM2" => Some(GameMessageType::MetaAddTeam(2)),
        "ADD_TEAM3" => Some(GameMessageType::MetaAddTeam(3)),
        "ADD_TEAM4" => Some(GameMessageType::MetaAddTeam(4)),
        "ADD_TEAM5" => Some(GameMessageType::MetaAddTeam(5)),
        "ADD_TEAM6" => Some(GameMessageType::MetaAddTeam(6)),
        "ADD_TEAM7" => Some(GameMessageType::MetaAddTeam(7)),
        "ADD_TEAM8" => Some(GameMessageType::MetaAddTeam(8)),
        "ADD_TEAM9" => Some(GameMessageType::MetaAddTeam(9)),
        "VIEW_TEAM0" => Some(GameMessageType::MetaViewTeam(0)),
        "VIEW_TEAM1" => Some(GameMessageType::MetaViewTeam(1)),
        "VIEW_TEAM2" => Some(GameMessageType::MetaViewTeam(2)),
        "VIEW_TEAM3" => Some(GameMessageType::MetaViewTeam(3)),
        "VIEW_TEAM4" => Some(GameMessageType::MetaViewTeam(4)),
        "VIEW_TEAM5" => Some(GameMessageType::MetaViewTeam(5)),
        "VIEW_TEAM6" => Some(GameMessageType::MetaViewTeam(6)),
        "VIEW_TEAM7" => Some(GameMessageType::MetaViewTeam(7)),
        "VIEW_TEAM8" => Some(GameMessageType::MetaViewTeam(8)),
        "VIEW_TEAM9" => Some(GameMessageType::MetaViewTeam(9)),
        "SELECT_MATCHING_UNITS" => Some(GameMessageType::MetaSelectMatchingUnits),
        "SELECT_NEXT_UNIT" => Some(GameMessageType::MetaSelectNextUnit),
        "SELECT_PREV_UNIT" => Some(GameMessageType::MetaSelectPrevUnit),
        "SELECT_NEXT_WORKER" => Some(GameMessageType::MetaSelectNextWorker),
        "SELECT_PREV_WORKER" => Some(GameMessageType::MetaSelectPrevWorker),
        "SELECT_HERO" => Some(GameMessageType::MetaSelectHero),
        "SELECT_ALL" => Some(GameMessageType::MetaSelectAll),
        "SELECT_ALL_AIRCRAFT" => Some(GameMessageType::MetaSelectAllAircraft),
        "VIEW_COMMAND_CENTER" => Some(GameMessageType::MetaViewCommandCenter),
        "VIEW_LAST_RADAR_EVENT" => Some(GameMessageType::MetaViewLastRadarEvent),
        "SCATTER" => Some(GameMessageType::MetaScatter),
        "STOP" => Some(GameMessageType::MetaStop),
        "DEPLOY" => Some(GameMessageType::MetaDeploy),
        "CREATE_FORMATION" => Some(GameMessageType::MetaCreateFormation),
        "FOLLOW" => Some(GameMessageType::MetaFollow),
        "CHAT_PLAYERS" => Some(GameMessageType::MetaChatPlayers),
        "CHAT_ALLIES" => Some(GameMessageType::MetaChatAllies),
        "CHAT_EVERYONE" => Some(GameMessageType::MetaChatEveryone),
        "DIPLOMACY" => Some(GameMessageType::MetaDiplomacy),
        "OPTIONS" => Some(GameMessageType::MetaOptions),
        "TOGGLE_CONTROL_BAR" => Some(GameMessageType::MetaToggleControlBar),
        "BEGIN_PATH_BUILD" => Some(GameMessageType::MetaBeginPathBuild),
        "END_PATH_BUILD" => Some(GameMessageType::MetaEndPathBuild),
        "BEGIN_FORCEATTACK" => Some(GameMessageType::MetaBeginForceAttack),
        "END_FORCEATTACK" => Some(GameMessageType::MetaEndForceAttack),
        "BEGIN_FORCEMOVE" => Some(GameMessageType::MetaBeginForceMove),
        "END_FORCEMOVE" => Some(GameMessageType::MetaEndForceMove),
        "BEGIN_WAYPOINTS" => Some(GameMessageType::MetaBeginWaypoints),
        "END_WAYPOINTS" => Some(GameMessageType::MetaEndWaypoints),
        "BEGIN_PREFER_SELECTION" => Some(GameMessageType::MetaBeginPreferSelection),
        "END_PREFER_SELECTION" => Some(GameMessageType::MetaEndPreferSelection),
        "TAKE_SCREENSHOT" => Some(GameMessageType::MetaTakeScreenshot),
        "ALL_CHEER" => Some(GameMessageType::MetaAllCheer),
        "BEGIN_CAMERA_ROTATE_LEFT" => Some(GameMessageType::MetaBeginCameraRotateLeft),
        "END_CAMERA_ROTATE_LEFT" => Some(GameMessageType::MetaEndCameraRotateLeft),
        "BEGIN_CAMERA_ROTATE_RIGHT" => Some(GameMessageType::MetaBeginCameraRotateRight),
        "END_CAMERA_ROTATE_RIGHT" => Some(GameMessageType::MetaEndCameraRotateRight),
        "BEGIN_CAMERA_ZOOM_IN" => Some(GameMessageType::MetaBeginCameraZoomIn),
        "END_CAMERA_ZOOM_IN" => Some(GameMessageType::MetaEndCameraZoomIn),
        "BEGIN_CAMERA_ZOOM_OUT" => Some(GameMessageType::MetaBeginCameraZoomOut),
        "END_CAMERA_ZOOM_OUT" => Some(GameMessageType::MetaEndCameraZoomOut),
        "CAMERA_RESET" => Some(GameMessageType::MetaCameraReset),
        "TOGGLE_CAMERA_TRACKING_DRAWABLE" => Some(GameMessageType::MetaToggleCameraTracking),
        "TOGGLE_FAST_FORWARD_REPLAY" => Some(GameMessageType::MetaToggleFastForwardReplay),
        "DEMO_INSTANT_QUIT" => Some(GameMessageType::MetaDemoInstantQuit),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn repo_root() -> Option<PathBuf> {
        let mut dir = std::env::current_dir().expect("current_dir");
        loop {
            if dir.join("GeneralsMD").is_dir() && dir.join("windows_game").is_dir() {
                return Some(dir);
            }
            if !dir.pop() {
                let seed = std::env::current_dir().expect("current_dir");
                if let Some(root) =
                    game_engine::common::system::install_layout::worktree_main_checkout_root(&seed)
                {
                    if root.join("GeneralsMD").is_dir() && root.join("windows_game").is_dir() {
                        return Some(root);
                    }
                }
                return None;
            }
        }
    }

    fn active_command_map_names() -> Vec<String> {
        let Some(root) = repo_root() else {
            return Vec::new();
        };
        let paths = [
            root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/CommandMap.ini"),
            root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/CommandMapDebug.ini"),
            root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/CommandMapDemo.ini"),
            root.join("windows_game/extracted_big_files_v2/INI/CommandMap.ini"),
            root.join("windows_game/extracted_big_files_v2/INI/CommandMapDebug.ini"),
            root.join("windows_game/extracted_big_files_v2/INI/CommandMapDemo.ini"),
            root.join("windows_game/extracted_big_files_v2/EnglishZH/Data/English/CommandMap.ini"),
            root.join(
                "windows_game/extracted_big_files_v2/W3DEnglishZH/Data/English/CommandMap.ini",
            ),
            root.join("Data/INI/CommandMap.ini"),
        ];

        let mut names = Vec::new();
        for path in paths {
            let Ok(contents) = fs::read_to_string(&path) else {
                continue;
            };
            for line in contents.lines() {
                let line = line.trim_start();
                if line.starts_with(';') {
                    continue;
                }
                let Some(rest) = line.strip_prefix("CommandMap ") else {
                    continue;
                };
                let Some(name) = rest.split_whitespace().find(|token| *token != "=") else {
                    continue;
                };
                names.push(name.to_string());
            }
        }
        names
    }

    #[test]
    fn test_command_map_display_name_is_translated() {
        crate::test_support::ensure_ambient_host();
        game_engine::common::language::Language::register_localized_string(
            "GUI:Wave5MetaDisplay",
            "Wave5 Localized Command",
        );
        assert_eq!(
            translate_command_map_label("GUI:Wave5MetaDisplay"),
            "Wave5 Localized Command"
        );
        assert_eq!(
            translate_command_map_label("GUI:Wave5MetaMissing"),
            "GUI:Wave5MetaMissing"
        );
    }

    type MetaGraphicsDetails = (bool, bool, bool, i32);

    fn set_graphics_details(
        world: &gamelogic::system::engine_stores::WorldServices,
        details: MetaGraphicsDetails,
    ) {
        let common = world.common();
        let authored = common.system.global_data.lock().unwrap().clone().unwrap();
        let (shadows, light, cloud, particles) = details;
        {
            let mut data = authored.write();
            data.use_shadow_volumes = shadows;
            data.use_light_map = light;
            data.use_cloud_map = cloud;
            data.max_particle_count = particles;
        }
        let mut data = common.system.runtime_global_data.write();
        data.writable.use_shadow_volumes = shadows;
        data.terrain.use_light_map = light;
        data.terrain.use_cloud_map = cloud;
        data.particles.max_particle_count = particles;
    }

    fn graphics_details(
        world: &gamelogic::system::engine_stores::WorldServices,
    ) -> (MetaGraphicsDetails, MetaGraphicsDetails) {
        let common = world.common();
        let authored = common.system.global_data.lock().unwrap().clone().unwrap();
        let data = authored.read();
        let authored = (
            data.use_shadow_volumes,
            data.use_light_map,
            data.use_cloud_map,
            data.max_particle_count,
        );
        drop(data);
        let data = common.system.runtime_global_data.read();
        (
            authored,
            (
                data.writable.use_shadow_volumes,
                data.terrain.use_light_map,
                data.terrain.use_cloud_map,
                data.particles.max_particle_count,
            ),
        )
    }

    #[test]
    fn graphics_actions_change_only_the_receiving_match() {
        use game_engine::common::message_stream::GraphicsMetaAction as Action;
        use gamelogic::system::engine_stores::{new_world_services, with_world_services};

        let owner = new_world_services();
        let peer = new_world_services();
        let stock = (true, true, true, 1800);
        let low = (false, false, false, 1000);
        for world in [&owner, &peer] {
            with_world_services(world, game_engine::common::ini::ini_game_data::init_global_data);
            set_graphics_details(world, stock);
        }
        let mut show_markers = true;
        let apply = |action, markers: &mut bool| {
            apply_receiving_graphics_meta(action, owner.common(), markers)
        };
        assert_eq!(apply(Action::ToggleLowerDetails, &mut show_markers), Some("GUI:DetailsSetToLowest"));
        assert!(!show_markers);
        assert_eq!(graphics_details(&owner), (low, low));

        assert_eq!(apply(Action::ToggleBehindBuildings, &mut show_markers), Some("GUI:HideBehindBuildings"));
        assert!(show_markers);

        // The command always lowers, even after the details were raised again.
        set_graphics_details(&owner, stock);
        assert_eq!(apply(Action::ToggleLowerDetails, &mut show_markers), Some("GUI:DetailsSetToLowest"));
        assert!(!show_markers);
        assert_eq!(graphics_details(&owner), (low, low));
        assert_eq!(graphics_details(&peer), (stock, stock));
    }

    #[test]
    fn test_lookup_meta_message_type_uses_cpp_attack_move_spelling() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(lookup_meta_message_type("TOGGLE_ATTACKMOVE"), None);
        assert_eq!(lookup_meta_message_type("TOGGLE_ATTACK_MOVE"), None);
        assert!(!is_supported_command_map_name("TOGGLE_ATTACKMOVE"));
        assert!(is_supported_command_map_name("PLACE_BEACON"));
        assert!(is_supported_command_map_name("DELETE_BEACON"));
        assert!(is_supported_command_map_name("TOGGLE_LOWER_DETAILS"));
        assert!(is_supported_command_map_name("DEMO_TOGGLE_SOUND"));
        assert!(is_supported_command_map_name("CHEAT_ADD_CASH"));
        assert!(is_supported_command_map_name("DEBUG_OBJECT_ID_PERFORMANCE"));
        assert!(is_supported_command_map_name("HELP"));
        assert!(!is_supported_command_map_name("DEMO_NOT_A_REAL_COMMAND"));
        assert!(!is_supported_command_map_name("CHEAT_NOT_A_REAL_COMMAND"));
        assert!(!is_supported_command_map_name("DEBUG_NOT_A_REAL_COMMAND"));
        assert!(!is_supported_command_map_name("UNKNOWN_WIDGET"));
    }

    #[test]
    fn test_lookup_key_code_covers_cpp_keypad_entries() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(lookup_key_code("KEY_KP0"), Some(0x60));
        assert_eq!(lookup_key_code("KEY_KP9"), Some(0x69));
        assert_eq!(lookup_key_code("KEY_KPDEL"), Some(0x6E));
        assert_eq!(lookup_key_code("KEY_KPSTAR"), Some(0x6A));
        assert_eq!(lookup_key_code("KEY_KPMINUS"), Some(0x6D));
        assert_eq!(lookup_key_code("KEY_KPPLUS"), Some(0x6B));
        assert_eq!(lookup_key_code("KEY_KPSLASH"), Some(0x6F));
        assert_eq!(lookup_key_code("KEY_KPENTER"), Some(0x0D));
        assert_eq!(lookup_key_code("KEY_NONE"), Some(0));
    }

    #[test]
    fn test_discovered_command_map_names_are_either_mapped_or_intentionally_unresolved() {
        crate::test_support::ensure_ambient_host();
        let names = active_command_map_names();
        if names.is_empty() {
            eprintln!(
                "SKIP test_discovered_command_map_names_are_either_mapped_or_intentionally_unresolved: \
                 no retail CommandMap.ini found under windows_game/ or Data/INI"
            );
            return;
        }

        for name in names {
            assert!(
                is_supported_command_map_name(&name),
                "unhandled CommandMap entry: {name}"
            );
        }
    }

    #[test]
    fn test_dispatch_handled_cpp_command_entries_are_supported() {
        crate::test_support::ensure_ambient_host();

        for alias in [
            "CHEAT_ADD_CASH",
            "CHEAT_DESHROUD",
            "CHEAT_RUNSCRIPT3",
            "CHEAT_TOGGLE_HAND_OF_GOD_MODE",
            "DEBUG_DUMP_ALL_PLAYER_OBJECTS",
            "DEBUG_DUMP_PLAYER_OBJECTS",
            "DEBUG_DRAWABLE_ID_PERFORMANCE",
            "DEBUG_OBJECT_ID_PERFORMANCE",
            "DEBUG_SLEEPY_UPDATE_PERFORMANCE",
            "DEMO_CYCLE_EXTENT_TYPE",
            "DEMO_BEGIN_ADJUST_FOV",
            "DEMO_BEGIN_ADJUST_PITCH",
            "DEMO_CYCLE_LOD_LEVEL",
            "DEMO_DEBUG_SELECTION",
            "DEMO_DECR_ANIM_SKATE_SPEED",
            "DEMO_DECR_EXTENT_HEIGHT",
            "DEMO_DECR_EXTENT_HEIGHT_LARGE",
            "DEMO_DECR_EXTENT_MAJOR",
            "DEMO_DECR_EXTENT_MAJOR_LARGE",
            "DEMO_DECR_EXTENT_MINOR",
            "DEMO_DECR_EXTENT_MINOR_LARGE",
            "DEMO_DESHROUD",
            "DEMO_DUMP_ASSETS",
            "DEMO_END_ADJUST_FOV",
            "DEMO_END_ADJUST_PITCH",
            "DEMO_INCR_EXTENT_HEIGHT",
            "DEMO_INCR_EXTENT_HEIGHT_LARGE",
            "DEMO_INCR_EXTENT_MAJOR",
            "DEMO_INCR_EXTENT_MAJOR_LARGE",
            "DEMO_INCR_EXTENT_MINOR",
            "DEMO_INCR_EXTENT_MINOR_LARGE",
            "DEMO_INCR_ANIM_SKATE_SPEED",
            "DEMO_KILL_ALL_ENEMIES",
            "DEMO_LOCK_CAMERA_TO_PLANES",
            "DEMO_LOD_DECREASE",
            "DEMO_LOD_INCREASE",
            "DEMO_MUSIC_NEXT_TRACK",
            "DEMO_PLAY_CAMEO_MOVIE",
            "DEMO_PLAY_OBJECTIVE_MOVIE2",
            "DEMO_TEST_SURRENDER",
            "DEMO_TOGGLE_AUDIODEBUG",
            "DEMO_TOGGLE_AVI",
            "DEMO_TOGGLE_BW_VIEW",
            "DEMO_TOGGLE_DEBUG_STATS",
            "DEMO_TOGGLE_GREEN_VIEW",
            "DEMO_TOGGLE_HAND_OF_GOD_MODE",
            "DEMO_TOGGLE_HURT_ME_MODE",
            "DEMO_TOGGLE_LETTERBOX",
            "DEMO_TOGGLE_MOTION_BLUR_ZOOM",
            "DEMO_TOGGLE_NETWORK",
            "DEMO_TOGGLE_PARTICLEDEBUG",
            "DEMO_TOGGLE_RED_VIEW",
            "DEMO_ENSHROUD",
            "DEMO_VTUNE_OFF",
            "DEMO_VTUNE_ON",
            "HELP",
            "DEMO_WIN",
        ] {
            assert!(is_dispatch_handled_cpp_command_name(alias));
            assert!(is_supported_command_map_name(alias));
        }
    }

    #[test]
    fn test_runscript_alias_parsing_accepts_cpp_ranges() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(parse_runscript_alias("CHEAT_RUNSCRIPT1"), Some((true, 1)));
        assert_eq!(parse_runscript_alias("CHEAT_RUNSCRIPT9"), Some((true, 9)));
        assert_eq!(parse_runscript_alias("DEMO_RUNSCRIPT2"), Some((false, 2)));
        assert_eq!(parse_runscript_alias("DEMO_RUNSCRIPT9"), Some((false, 9)));
        assert_eq!(parse_runscript_alias("CHEAT_RUNSCRIPT0"), None);
        assert_eq!(parse_runscript_alias("DEMO_RUNSCRIPT10"), None);
    }
}
