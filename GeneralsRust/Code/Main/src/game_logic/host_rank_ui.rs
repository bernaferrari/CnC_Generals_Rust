//! Residual peels: rank skill-point application / experience tables /
//! hotkey CommandMap / host chat / local replay / options residual.
//!
//! Sources (retail ZH INI + C++):
//! - Player.cpp addSkillPoints / setRankLevel / resetRank / addSkillPointsForKill
//! - ExperienceTracker.cpp / ThingTemplate ExperienceRequired+Value / SkillPointValue
//! - GameData.ini HealthBonus_Veteran/Elite/Heroic
//! - English CommandMap.ini meta map + HotKeyManager
//! - InGameChat.cpp chat types / labels / replay block
//! - Recorder.h/.cpp local replay modes / paths (not network)
//! - OptionPreferences defaults (OptionsMenu.cpp + AudioSettings.ini)

// ---------------------------------------------------------------------------
// 1. Rank residual deepen — skill-points application residual
// ---------------------------------------------------------------------------

/// ControlBar rank progress residual: full bar is 100.
pub const RANK_PROGRESS_FULL_PERCENT: i32 = 100;

/// Host residual rank state after skill-point application (mirrors Player rank fields).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RankSkillState {
    pub rank_level: u32,
    pub skill_points: i32,
    pub science_purchase_points: i32,
    pub level_up: i32,
    pub level_down: i32,
}

/// ControlBar rank progress residual:
/// `((skill - levelDown) * 100) / (levelUp - levelDown)` when span > 0.
pub fn rank_progress_percent_residual(state: &RankSkillState) -> i32 {
    // Player uses INT_MAX as the next threshold at maximum rank.
    let span = i64::from(state.level_up) - i64::from(state.level_down);
    if span <= 0 {
        return 0;
    }
    let earned = i64::from(state.skill_points) - i64::from(state.level_down);
    let full = i64::from(RANK_PROGRESS_FULL_PERCENT);
    ((earned * full) / span).clamp(0, full) as i32
}

#[test]
fn rank_progress_resets_at_final_promotion() {
    let mut state = RankSkillState {
        rank_level: 4,
        skill_points: 4000,
        science_purchase_points: 1,
        level_down: 3000,
        level_up: 5000,
    };
    assert_eq!(rank_progress_percent_residual(&state), 50);
    state.rank_level = 5;
    state.level_down = 5000;
    state.skill_points = 5000;
    state.level_up = i32::MAX;
    assert_eq!(rank_progress_percent_residual(&state), 0);
}

// ---------------------------------------------------------------------------
// 2. Experience residual tables
// ---------------------------------------------------------------------------

pub const LEVEL_REGULAR_RESIDUAL: i32 = 0;
#[cfg(test)]
pub const LEVEL_VETERAN_RESIDUAL: i32 = 1;
#[cfg(test)]
pub const LEVEL_ELITE_RESIDUAL: i32 = 2;
pub const LEVEL_HEROIC_RESIDUAL: i32 = 3;
pub const LEVEL_COUNT_RESIDUAL: i32 = 4;
#[cfg(test)]
pub const LEVEL_LAST_RESIDUAL: i32 = LEVEL_HEROIC_RESIDUAL;

/// C++ `USE_EXP_VALUE_FOR_SKILL_VALUE` residual sentinel (−999).
pub const USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL: i32 = -999;

/// Default ExperienceTracker scalar residual.
#[cfg(test)]
pub const EXPERIENCE_SCALAR_DEFAULT: f32 = 1.0;

/// Retail GameData.ini HealthBonus residual (Regular defaults 100% in C++ ctor).
#[cfg(test)]
pub const HEALTH_BONUS_REGULAR: f32 = 1.0;
#[cfg(test)]
pub const HEALTH_BONUS_VETERAN: f32 = 1.20;
#[cfg(test)]
pub const HEALTH_BONUS_ELITE: f32 = 1.30;
#[cfg(test)]
pub const HEALTH_BONUS_HEROIC: f32 = 1.50;

/// Common ExperienceRequired residual ladders (Regular/Vet/Elite/Heroic thresholds).
#[cfg(test)]
pub const EXP_REQUIRED_LIGHT_INFANTRY: [i32; 4] = [0, 40, 60, 120];
#[cfg(test)]
pub const EXP_REQUIRED_STANDARD: [i32; 4] = [0, 100, 200, 400];
#[cfg(test)]
pub const EXP_REQUIRED_HEAVY: [i32; 4] = [0, 200, 400, 800];
#[cfg(test)]
pub const EXP_REQUIRED_VEHICLE_ALT: [i32; 4] = [0, 100, 150, 300];

/// Common ExperienceValue residual packs (what killer earns at victim's level).
pub const EXP_VALUE_RANGER: [i32; 4] = [20, 20, 40, 60];
pub const EXP_VALUE_STANDARD_AIR: [i32; 4] = [50, 100, 150, 200];
pub const EXP_VALUE_STRUCTURE_FLAT: [i32; 4] = [200, 200, 200, 200];

/// AmericaInfantryRanger ExperienceRequired residual (retail AmericaInfantry.ini).
#[cfg(test)]
pub const RANGER_EXPERIENCE_REQUIRED: [i32; 4] = [0, 40, 60, 120];
/// AmericaInfantryRanger ExperienceValue residual.
#[cfg(test)]
pub const RANGER_EXPERIENCE_VALUE: [i32; 4] = [20, 20, 40, 60];

/// Resolve skill-point value residual (ThingTemplate::getSkillPointValue).
pub fn skill_point_value(
    skill_point_values: [i32; 4],
    experience_values: [i32; 4],
    level: i32,
) -> i32 {
    if !(0..LEVEL_COUNT_RESIDUAL).contains(&level) {
        return 0;
    }
    let v = skill_point_values[level as usize];
    if v == USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL {
        experience_values[level as usize]
    } else {
        v
    }
}

/// Experience level from current XP vs ExperienceRequired residual table.
#[cfg(test)]
pub fn experience_level_for_points(required: [i32; 4], experience: i32) -> i32 {
    if experience < 0 {
        return LEVEL_REGULAR_RESIDUAL;
    }
    let mut level = LEVEL_REGULAR_RESIDUAL;
    while (level + 1) < LEVEL_COUNT_RESIDUAL && experience >= required[(level + 1) as usize] {
        level += 1;
    }
    level
}

/// Apply experience gain residual (ExperienceTracker::addExperiencePoints core).
#[cfg(test)]
pub fn add_experience_points(
    current_experience: i32,
    gain: i32,
    scalar: f32,
    can_scale: bool,
    required: [i32; 4],
) -> (i32, i32) {
    let amount = if can_scale {
        (gain as f32 * scalar) as i32
    } else {
        gain
    };
    let new_xp = current_experience + amount;
    let new_level = experience_level_for_points(required, new_xp);
    (new_xp, new_level)
}

/// Health bonus residual for a veterancy level.
#[cfg(test)]
pub fn health_bonus_for_level(level: i32) -> f32 {
    match level {
        LEVEL_VETERAN_RESIDUAL => HEALTH_BONUS_VETERAN,
        LEVEL_ELITE_RESIDUAL => HEALTH_BONUS_ELITE,
        LEVEL_HEROIC_RESIDUAL => HEALTH_BONUS_HEROIC,
        _ => HEALTH_BONUS_REGULAR,
    }
}

/// Ally kill experience residual is always 0 (ExperienceTracker::getExperienceValue).
#[cfg(test)]
pub fn experience_value_for_kill(
    experience_values: [i32; 4],
    victim_level: i32,
    killer_is_ally: bool,
) -> i32 {
    if killer_is_ally {
        return 0;
    }
    if !(0..LEVEL_COUNT_RESIDUAL).contains(&victim_level) {
        return 0;
    }
    experience_values[victim_level as usize]
}

/// C++ Player::addSkillPointsForKill residual skill value when template SkillPointValue
/// is unset (USE_EXP_VALUE_FOR_SKILL_VALUE → ExperienceValue).
///
/// Host residual defaults by victim kind:
/// - Infantry: Ranger ExperienceValue ladder Regular **20**
/// - Vehicle / aircraft: standard air residual Regular **50**
/// - Structure: flat **200**
/// Under-construction victims yield **0** (caller must gate).
pub fn skill_points_for_kill(
    is_structure: bool,
    is_aircraft: bool,
    is_vehicle: bool,
    victim_veterancy_level: i32,
) -> i32 {
    let level = victim_veterancy_level.clamp(LEVEL_REGULAR_RESIDUAL, LEVEL_HEROIC_RESIDUAL);
    if is_structure {
        return skill_point_value(
            [
                USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
            ],
            EXP_VALUE_STRUCTURE_FLAT,
            level,
        );
    }
    if is_aircraft || is_vehicle {
        return skill_point_value(
            [
                USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
            ],
            EXP_VALUE_STANDARD_AIR,
            level,
        );
    }
    // Infantry / default residual.
    skill_point_value(
        [
            USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
            USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
            USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
            USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
        ],
        EXP_VALUE_RANGER,
        level,
    )
}

// ---------------------------------------------------------------------------
// 3. Hotkey residual table (CommandMap.ini)
// ---------------------------------------------------------------------------

/// Retail English CommandMap.ini active CommandMap count residual.
#[cfg(test)]
pub const COMMAND_MAP_ACTIVE_COUNT: u32 = 96;
/// Control groups residual (CREATE_TEAM0..9 / SELECT_TEAM0..9).
#[cfg(test)]
pub const CONTROL_GROUP_COUNT: u32 = 10;
/// Save-view slots residual (SAVE_VIEW1..8 / VIEW_VIEW1..8).
#[cfg(test)]
pub const SAVE_VIEW_COUNT: u32 = 8;

/// CommandMap meta anchors residual (name, key token, modifiers token).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandMapAnchor {
    pub name: &'static str,
    pub key: &'static str,
    pub modifiers: &'static str,
}

/// Host residual CommandMap anchors (EnglishZH CommandMap.ini).
#[cfg(test)]
pub const COMMAND_MAP_ANCHORS: [CommandMapAnchor; 12] = [
    CommandMapAnchor {
        name: "CHAT_ALLIES",
        key: "KEY_BACKSPACE",
        modifiers: "NONE",
    },
    CommandMapAnchor {
        name: "CHAT_EVERYONE",
        key: "KEY_ENTER",
        modifiers: "NONE",
    },
    CommandMapAnchor {
        name: "SELECT_MATCHING_UNITS",
        key: "KEY_E",
        modifiers: "NONE",
    },
    CommandMapAnchor {
        name: "CREATE_TEAM0",
        key: "KEY_0",
        modifiers: "CTRL",
    },
    CommandMapAnchor {
        name: "SELECT_TEAM0",
        key: "KEY_0",
        modifiers: "NONE",
    },
    CommandMapAnchor {
        name: "PLACE_BEACON",
        key: "KEY_B",
        modifiers: "CTRL",
    },
    CommandMapAnchor {
        name: "TOGGLE_CONTROL_BAR",
        key: "KEY_F9",
        modifiers: "NONE",
    },
    CommandMapAnchor {
        name: "TOGGLE_FAST_FORWARD_REPLAY",
        key: "KEY_F",
        modifiers: "NONE",
    },
    CommandMapAnchor {
        name: "DIPLOMACY",
        key: "KEY_TAB",
        modifiers: "NONE",
    },
    CommandMapAnchor {
        name: "SAVE_VIEW1",
        key: "KEY_F1",
        modifiers: "CTRL",
    },
    CommandMapAnchor {
        name: "VIEW_VIEW1",
        key: "KEY_F1",
        modifiers: "NONE",
    },
    CommandMapAnchor {
        name: "DEMO_INSTANT_QUIT",
        key: "KEY_BACKSPACE",
        modifiers: "SHIFT_CTRL",
    },
];

/// HotKeyManager residual: keys stored lowercased; execute rejects modifier combos
/// on the raw key translator path (CTRL/SHIFT/ALT must be 0).
#[cfg(test)]
pub const HOTKEY_STORE_LOWERCASE: bool = true;
#[cfg(test)]
pub const HOTKEY_RAW_KEY_REQUIRES_NO_MODIFIERS: bool = true;

/// CHAT_PLAYERS CommandMap residual is **commented out** in retail English map.
#[cfg(test)]
pub const CHAT_PLAYERS_COMMANDMAP_COMMENTED: bool = true;

/// Lookup residual CommandMap anchor by name.
#[cfg(test)]
pub fn command_map_anchor(name: &str) -> Option<&'static CommandMapAnchor> {
    COMMAND_MAP_ANCHORS.iter().find(|a| a.name == name)
}

// ---------------------------------------------------------------------------
// 4. Chat residual host peels (local UI; not network)
// ---------------------------------------------------------------------------

/// C++ `InGameChatType` residual order.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum InGameChatChannel {
    Allies = 0,
    Everyone = 1,
    Players = 2,
}

#[cfg(test)]
pub const INGAME_CHAT_TYPE_COUNT: i32 = 3;
#[cfg(test)]
pub const INGAME_CHAT_WND: &str = "InGameChat.wnd";
#[cfg(test)]
pub const INGAME_CHAT_TEXT_ENTRY_ID: &str = "InGameChat.wnd:TextEntryChat";
#[cfg(test)]
pub const INGAME_CHAT_TYPE_STATIC_ID: &str = "InGameChat.wnd:StaticTextChatType";

#[cfg(test)]
pub const CHAT_LABEL_EVERYONE: &str = "Chat:Everyone";
#[cfg(test)]
pub const CHAT_LABEL_ALLIES: &str = "Chat:Allies";
#[cfg(test)]
pub const CHAT_LABEL_PLAYERS: &str = "Chat:Players";
#[cfg(test)]
pub const CHAT_LABEL_OBSERVERS: &str = "Chat:Observers";

/// Multiplayer slot residual (MAX_SLOTS = MAX_PLAYER+1 = 8).
#[cfg(test)]
pub const MAX_SLOTS_RESIDUAL: i32 = 8;
/// Chat is blocked during local replay residual.
#[cfg(test)]
pub const CHAT_BLOCKED_IN_REPLAY: bool = true;
/// Default ShowInGameChat sets EVERYONE residual.
#[cfg(test)]
pub const CHAT_DEFAULT_TYPE_ON_SHOW: InGameChatChannel =
    InGameChatChannel::Everyone;

/// MetaEvent chat command residual names.
#[cfg(test)]
pub const META_CHAT_PLAYERS: &str = "CHAT_PLAYERS";
#[cfg(test)]
pub const META_CHAT_ALLIES: &str = "CHAT_ALLIES";
#[cfg(test)]
pub const META_CHAT_EVERYONE: &str = "CHAT_EVERYONE";

/// Chat type label residual (active player → Everyone; inactive → Observers).
#[cfg(test)]
pub fn chat_type_label_residual(
    chat_type: InGameChatChannel,
    local_player_active: bool,
) -> &'static str {
    match chat_type {
        InGameChatChannel::Everyone => {
            if local_player_active {
                CHAT_LABEL_EVERYONE
            } else {
                CHAT_LABEL_OBSERVERS
            }
        }
        InGameChatChannel::Allies => CHAT_LABEL_ALLIES,
        InGameChatChannel::Players => CHAT_LABEL_PLAYERS,
    }
}

/// Host residual: may show in-game chat (blocked in replay).
#[cfg(test)]
pub fn can_show_ingame_chat(in_replay_game: bool) -> bool {
    // C++ ShowInGameChat / ToggleInGameChat: early-return when isInReplayGame().
    !in_replay_game
}

// ---------------------------------------------------------------------------
// 5. Replay residual host peels (local; not network)
// ---------------------------------------------------------------------------

/// C++ `RecorderModeType` residual order.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum RecorderModeTypeResidual {
    Record = 0,
    Playback = 1,
    None = 2,
}

#[cfg(test)]
pub const REPLAY_EXTENSION_RESIDUAL: &str = ".rep";
#[cfg(test)]
pub const REPLAY_DIR_NAME: &str = "Replays\\";
#[cfg(test)]
pub const LAST_REPLAY_FILE_NAME: &str = "00000000";
/// OptionPreferences SaveCameraInReplays default residual (missing key → TRUE).
#[cfg(test)]
pub const SAVE_CAMERA_IN_REPLAYS_DEFAULT: bool = true;
/// OptionPreferences UseCameraInReplays default residual (missing key → TRUE).
#[cfg(test)]
pub const USE_CAMERA_IN_REPLAYS_DEFAULT: bool = true;
/// TiVo fast-forward CommandMap residual name.
#[cfg(test)]
pub const TOGGLE_FAST_FORWARD_REPLAY_META: &str = "TOGGLE_FAST_FORWARD_REPLAY";

/// Host residual: compose replay path under user data.
#[cfg(test)]
pub fn replay_path_residual(user_data: &str, file_stem: &str) -> String {
    // C++ concat is literal `Replays\` after the user-data path.
    format!(
        "{}{}{}{}",
        user_data, REPLAY_DIR_NAME, file_stem, REPLAY_EXTENSION_RESIDUAL
    )
}

// ---------------------------------------------------------------------------
// 6. Options residual peels
// ---------------------------------------------------------------------------

/// AudioSettings.ini default volume residual (percent of full, as OptionPreferences 0..100).
#[cfg(test)]
pub const DEFAULT_MUSIC_VOLUME_PERCENT: f32 = 55.0;
#[cfg(test)]
pub const DEFAULT_SPEECH_VOLUME_PERCENT: f32 = 70.0;
#[cfg(test)]
pub const DEFAULT_SOUND_VOLUME_PERCENT: f32 = 80.0;
#[cfg(test)]
pub const DEFAULT_3D_SOUND_VOLUME_PERCENT: f32 = 80.0;
/// Relative2DVolume residual −10% (AudioSettings.ini).
#[cfg(test)]
pub const RELATIVE_2D_VOLUME: f32 = -0.10;

/// OptionPreferences Gamma default residual (missing key → 50).
#[cfg(test)]
pub const OPTIONS_GAMMA_DEFAULT: f32 = 50.0;
/// KeyboardDefaultScrollSpeedFactor / getScrollFactor default residual 0.5 → 50%.
#[cfg(test)]
pub const OPTIONS_SCROLL_FACTOR_DEFAULT: f32 = 0.5;
/// Language filter checkbox default residual Yes.
#[cfg(test)]
pub const OPTIONS_LANGUAGE_FILTER_DEFAULT: bool = true;
/// SendDelay checkbox default residual No.
#[cfg(test)]
pub const OPTIONS_SEND_DELAY_DEFAULT: bool = false;
/// UseSystemMapDir default residual Yes.
#[cfg(test)]
pub const OPTIONS_USE_SYSTEM_MAP_DIR_DEFAULT: bool = true;
/// FPSLimit default residual follows GameData UseFPSLimit Yes.
#[cfg(test)]
pub const OPTIONS_FPS_LIMIT_DEFAULT: bool = true;
/// Particle cap clamp residual minimum 100.
#[cfg(test)]
pub const OPTIONS_PARTICLE_CAP_MIN: i32 = 100;
/// TextureReduction clamp residual max 2.
#[cfg(test)]
pub const OPTIONS_TEXTURE_REDUCTION_MAX: i32 = 2;

/// Option preference key residual anchors.
#[cfg(test)]
pub const OPT_KEY_MUSIC_VOLUME: &str = "MusicVolume";
#[cfg(test)]
pub const OPT_KEY_SFX_VOLUME: &str = "SFXVolume";
#[cfg(test)]
pub const OPT_KEY_SFX3D_VOLUME: &str = "SFX3DVolume";
#[cfg(test)]
pub const OPT_KEY_VOICE_VOLUME: &str = "VoiceVolume";
#[cfg(test)]
pub const OPT_KEY_GAMMA: &str = "Gamma";
#[cfg(test)]
pub const OPT_KEY_SCROLL_FACTOR: &str = "ScrollFactor";
#[cfg(test)]
pub const OPT_KEY_SAVE_CAMERA_REPLAYS: &str = "SaveCameraInReplays";
#[cfg(test)]
pub const OPT_KEY_USE_CAMERA_REPLAYS: &str = "UseCameraInReplays";
#[cfg(test)]
pub const OPT_KEY_FPS_LIMIT: &str = "FPSLimit";
#[cfg(test)]
pub const OPT_KEY_SEND_DELAY: &str = "SendDelay";

/// Scroll factor residual clamp 0..100 → 0.0..1.0.
#[cfg(test)]
pub fn options_scroll_factor_from_percent(percent: i32) -> f32 {
    percent.clamp(0, 100) as f32 / 100.0
}

/// Default 2D sound volume residual with Relative2DVolume scale (OptionPreferences).
#[cfg(test)]
pub fn options_default_sound_volume() -> f32 {
    let relative = RELATIVE_2D_VOLUME;
    if relative < 0.0 {
        DEFAULT_SOUND_VOLUME_PERCENT * (1.0 + relative)
    } else {
        DEFAULT_SOUND_VOLUME_PERCENT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn experience_awards_and_rank_thresholds() {
        assert!({
            let ranger_level = experience_level_for_points(RANGER_EXPERIENCE_REQUIRED, 40)
                == LEVEL_VETERAN_RESIDUAL
                && experience_level_for_points(RANGER_EXPERIENCE_REQUIRED, 39)
                    == LEVEL_REGULAR_RESIDUAL
                && experience_level_for_points(RANGER_EXPERIENCE_REQUIRED, 60)
                    == LEVEL_ELITE_RESIDUAL
                && experience_level_for_points(RANGER_EXPERIENCE_REQUIRED, 120)
                    == LEVEL_HEROIC_RESIDUAL
                && experience_level_for_points(RANGER_EXPERIENCE_REQUIRED, 999)
                    == LEVEL_HEROIC_RESIDUAL;
            let skill_from_exp = skill_point_value(
                [
                    USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                    USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                    USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                    USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL,
                ],
                RANGER_EXPERIENCE_VALUE,
                LEVEL_ELITE_RESIDUAL,
            ) == 40
                && skill_point_value([5, 5, 5, 5], RANGER_EXPERIENCE_VALUE, 0) == 5;
            let add_xp = {
                let (xp, lvl) = add_experience_points(
                    0,
                    40,
                    EXPERIENCE_SCALAR_DEFAULT,
                    true,
                    RANGER_EXPERIENCE_REQUIRED,
                );
                xp == 40 && lvl == LEVEL_VETERAN_RESIDUAL
            };
            let scaled = {
                // AdvancedTraining AddXPScalar 1.0 → total scalar 2.0 residual path example.
                let (xp, lvl) =
                    add_experience_points(0, 40, 2.0, true, RANGER_EXPERIENCE_REQUIRED);
                xp == 80 && lvl == LEVEL_ELITE_RESIDUAL
            };
            let no_scale = {
                let (xp, _) =
                    add_experience_points(0, 40, 2.0, false, RANGER_EXPERIENCE_REQUIRED);
                xp == 40
            };
            let ally_zero = experience_value_for_kill(
                RANGER_EXPERIENCE_VALUE,
                LEVEL_HEROIC_RESIDUAL,
                true,
            ) == 0
                && experience_value_for_kill(
                    RANGER_EXPERIENCE_VALUE,
                    LEVEL_REGULAR_RESIDUAL,
                    false,
                ) == 20;
            let ladders_monotonic = EXP_REQUIRED_LIGHT_INFANTRY
                .windows(2)
                .all(|w| w[0] < w[1])
                && EXP_REQUIRED_STANDARD
                    .windows(2)
                    .all(|w| w[0] < w[1])
                && EXP_REQUIRED_HEAVY.windows(2).all(|w| w[0] < w[1])
                && EXP_REQUIRED_VEHICLE_ALT
                    .windows(2)
                    .all(|w| w[0] < w[1]);
            LEVEL_COUNT_RESIDUAL == 4
                && LEVEL_LAST_RESIDUAL == 3
                && USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL == -999
                && (EXPERIENCE_SCALAR_DEFAULT - 1.0).abs() < 1e-5
                && (HEALTH_BONUS_REGULAR - 1.0).abs() < 1e-5
                && (HEALTH_BONUS_VETERAN - 1.20).abs() < 1e-5
                && (HEALTH_BONUS_ELITE - 1.30).abs() < 1e-5
                && (HEALTH_BONUS_HEROIC - 1.50).abs() < 1e-5
                && health_bonus_for_level(LEVEL_VETERAN_RESIDUAL) == HEALTH_BONUS_VETERAN
                && health_bonus_for_level(LEVEL_HEROIC_RESIDUAL) == HEALTH_BONUS_HEROIC
                && RANGER_EXPERIENCE_REQUIRED == EXP_REQUIRED_LIGHT_INFANTRY
                && RANGER_EXPERIENCE_VALUE == EXP_VALUE_RANGER
                && EXP_VALUE_STANDARD_AIR == [50, 100, 150, 200]
                && EXP_VALUE_STRUCTURE_FLAT == [200, 200, 200, 200]
                && ranger_level
                && skill_from_exp
                && add_xp
                && scaled
                && no_scale
                && ally_zero
                && ladders_monotonic
        });
    }

    #[test]
    fn command_map_resolves_original_hotkey_anchors() {
        assert!({
            COMMAND_MAP_ACTIVE_COUNT == 96
                && CONTROL_GROUP_COUNT == 10
                && SAVE_VIEW_COUNT == 8
                && COMMAND_MAP_ANCHORS.len() == 12
                && HOTKEY_STORE_LOWERCASE
                && HOTKEY_RAW_KEY_REQUIRES_NO_MODIFIERS
                && CHAT_PLAYERS_COMMANDMAP_COMMENTED
                && command_map_anchor("CHAT_ALLIES")
                    .map(|a| a.key == "KEY_BACKSPACE" && a.modifiers == "NONE")
                    == Some(true)
                && command_map_anchor("CHAT_EVERYONE")
                    .map(|a| a.key == "KEY_ENTER")
                    == Some(true)
                && command_map_anchor("SELECT_MATCHING_UNITS")
                    .map(|a| a.key == "KEY_E")
                    == Some(true)
                && command_map_anchor("CREATE_TEAM0")
                    .map(|a| a.modifiers == "CTRL")
                    == Some(true)
                && command_map_anchor("SELECT_TEAM0")
                    .map(|a| a.modifiers == "NONE")
                    == Some(true)
                && command_map_anchor("PLACE_BEACON")
                    .map(|a| a.key == "KEY_B" && a.modifiers == "CTRL")
                    == Some(true)
                && command_map_anchor("TOGGLE_FAST_FORWARD_REPLAY")
                    .map(|a| a.key == "KEY_F")
                    == Some(true)
                && command_map_anchor("CHAT_PLAYERS").is_none()
                // SAVE_VIEW1 vs VIEW_VIEW1 share KEY_F1, distinguished by modifiers.
                && command_map_anchor("SAVE_VIEW1").map(|a| a.modifiers) == Some("CTRL")
                && command_map_anchor("VIEW_VIEW1").map(|a| a.modifiers) == Some("NONE")
        });
    }

    #[test]
    fn chat_label_and_visibility_follow_player_state() {
        assert!({
            InGameChatChannel::Allies as i32 == 0
                && InGameChatChannel::Everyone as i32 == 1
                && InGameChatChannel::Players as i32 == 2
                && INGAME_CHAT_TYPE_COUNT == 3
                && INGAME_CHAT_WND == "InGameChat.wnd"
                && INGAME_CHAT_TEXT_ENTRY_ID.ends_with("TextEntryChat")
                && INGAME_CHAT_TYPE_STATIC_ID.ends_with("StaticTextChatType")
                && CHAT_DEFAULT_TYPE_ON_SHOW == InGameChatChannel::Everyone
                && CHAT_BLOCKED_IN_REPLAY
                && MAX_SLOTS_RESIDUAL == 8
                && chat_type_label_residual(InGameChatChannel::Everyone, true)
                    == "Chat:Everyone"
                && chat_type_label_residual(InGameChatChannel::Everyone, false)
                    == "Chat:Observers"
                && chat_type_label_residual(InGameChatChannel::Allies, true) == "Chat:Allies"
                && chat_type_label_residual(InGameChatChannel::Players, true) == "Chat:Players"
                && can_show_ingame_chat(false)
                && !can_show_ingame_chat(true)
                && META_CHAT_ALLIES == "CHAT_ALLIES"
                && META_CHAT_EVERYONE == "CHAT_EVERYONE"
                && META_CHAT_PLAYERS == "CHAT_PLAYERS"
                // Chat meta keys exist in CommandMap residual anchors.
                && command_map_anchor("CHAT_ALLIES").is_some()
                && command_map_anchor("CHAT_EVERYONE").is_some()
        });
    }

    #[test]
    fn replay_path_defaults_and_chat_visibility() {
        assert!({
            RecorderModeTypeResidual::Record as i32 == 0
                && RecorderModeTypeResidual::Playback as i32 == 1
                && RecorderModeTypeResidual::None as i32 == 2
                && REPLAY_EXTENSION_RESIDUAL == ".rep"
                && REPLAY_DIR_NAME == "Replays\\"
                && LAST_REPLAY_FILE_NAME == "00000000"
                && SAVE_CAMERA_IN_REPLAYS_DEFAULT
                && USE_CAMERA_IN_REPLAYS_DEFAULT
                && TOGGLE_FAST_FORWARD_REPLAY_META == "TOGGLE_FAST_FORWARD_REPLAY"
                && command_map_anchor("TOGGLE_FAST_FORWARD_REPLAY")
                    .map(|a| a.key == "KEY_F" && a.modifiers == "NONE")
                    == Some(true)
                && replay_path_residual("UserData\\", LAST_REPLAY_FILE_NAME)
                    == "UserData\\Replays\\00000000.rep"
                // Chat residual reuses replay block.
                && CHAT_BLOCKED_IN_REPLAY
                && !can_show_ingame_chat(true)
        });
    }

    #[test]
    fn option_defaults_and_scaled_values() {
        assert!({
            (DEFAULT_MUSIC_VOLUME_PERCENT - 55.0).abs() < 1e-5
                && (DEFAULT_SPEECH_VOLUME_PERCENT - 70.0).abs() < 1e-5
                && (DEFAULT_SOUND_VOLUME_PERCENT - 80.0).abs() < 1e-5
                && (DEFAULT_3D_SOUND_VOLUME_PERCENT - 80.0).abs() < 1e-5
                && (RELATIVE_2D_VOLUME - (-0.10)).abs() < 1e-5
                && (OPTIONS_GAMMA_DEFAULT - 50.0).abs() < 1e-5
                && (OPTIONS_SCROLL_FACTOR_DEFAULT - 0.5).abs() < 1e-5
                && OPTIONS_LANGUAGE_FILTER_DEFAULT
                && !OPTIONS_SEND_DELAY_DEFAULT
                && OPTIONS_USE_SYSTEM_MAP_DIR_DEFAULT
                && OPTIONS_FPS_LIMIT_DEFAULT
                && OPTIONS_PARTICLE_CAP_MIN == 100
                && OPTIONS_TEXTURE_REDUCTION_MAX == 2
                && options_scroll_factor_from_percent(50) == 0.5
                && options_scroll_factor_from_percent(-10) == 0.0
                && options_scroll_factor_from_percent(150) == 1.0
                && (options_default_sound_volume() - 72.0).abs() < 1e-4
                && OPT_KEY_MUSIC_VOLUME == "MusicVolume"
                && OPT_KEY_SFX_VOLUME == "SFXVolume"
                && OPT_KEY_VOICE_VOLUME == "VoiceVolume"
                && OPT_KEY_GAMMA == "Gamma"
                && OPT_KEY_SCROLL_FACTOR == "ScrollFactor"
                && OPT_KEY_SAVE_CAMERA_REPLAYS == "SaveCameraInReplays"
                && OPT_KEY_USE_CAMERA_REPLAYS == "UseCameraInReplays"
                && OPT_KEY_FPS_LIMIT == "FPSLimit"
                && OPT_KEY_SEND_DELAY == "SendDelay"
                && OPT_KEY_SFX3D_VOLUME == "SFX3DVolume"
                && SAVE_CAMERA_IN_REPLAYS_DEFAULT
                && USE_CAMERA_IN_REPLAYS_DEFAULT
        });
    }

}
