//! Residual peels: GameData.ini constants / multiplayer options host-only /
//! map selection residual / crate residual deepen.
//!
//! Sources (retail ZH INI + C++):
//! - GameData.ini — FPS/camera/scroll/gravity/shroud/economy residual constants
//! - multiplayer.ini MultiplayerSettings + MultiplayerColor table (host-only; not network play)
//! - GameData ShellMapName / MapCache.ini official multiplayer anchors (Defcon6, etc.)
//! - Crate.ini SalvageCrate / dollar matrix / veterancy EffectRange / UnitCrate residual

// ---------------------------------------------------------------------------
// 1. GameData.ini FPS + camera residual
// ---------------------------------------------------------------------------

/// Retail GameData.ini UseFPSLimit residual.
#[cfg(test)]
pub const USE_FPS_LIMIT: bool = true;
/// Retail GameData.ini FramesPerSecondLimit residual (logic 30 FPS).
pub const FRAMES_PER_SECOND_LIMIT: i32 = 30;

/// Retail GameData.ini CameraPitch residual (degrees).
#[cfg(test)]
pub const CAMERA_PITCH_RESIDUAL: f32 = 37.5;
/// Retail GameData.ini CameraYaw residual.
#[cfg(test)]
pub const CAMERA_YAW: f32 = 0.0;
/// Retail GameData.ini CameraHeight residual.
#[cfg(test)]
pub const CAMERA_HEIGHT: f32 = 232.0;
/// Retail GameData.ini MaxCameraHeight residual.
#[cfg(test)]
pub const MAX_CAMERA_HEIGHT: f32 = 310.0;
/// Retail GameData.ini MinCameraHeight residual.
#[cfg(test)]
pub const MIN_CAMERA_HEIGHT: f32 = 120.0;
/// Retail GameData.ini CameraAdjustSpeed residual (0..1 snap rate).
#[cfg(test)]
pub const CAMERA_ADJUST_SPEED: f32 = 0.3;
/// Retail GameData.ini ScrollAmountCutoff residual.
#[cfg(test)]
pub const SCROLL_AMOUNT_CUTOFF: f32 = 50.0;
/// Retail GameData.ini EnforceMaxCameraHeight residual.
#[cfg(test)]
pub const ENFORCE_MAX_CAMERA_HEIGHT: bool = false;
/// Retail GameData.ini KeyboardCameraRotateSpeed residual.
#[cfg(test)]
pub const KEYBOARD_CAMERA_ROTATE_SPEED: f32 = 0.1;
/// Retail GameData.ini CameraAudibleRadius residual.
#[cfg(test)]
pub const CAMERA_AUDIBLE_RADIUS: f32 = 250.0;

// ---------------------------------------------------------------------------
// 2. GameData.ini scroll / gravity / physics / economy / shroud residual
// ---------------------------------------------------------------------------

/// Retail GameData.ini HorizontalScrollSpeedFactor residual.
#[cfg(test)]
pub const HORIZONTAL_SCROLL_SPEED_FACTOR: f32 = 1.6;
/// Retail GameData.ini VerticalScrollSpeedFactor residual.
#[cfg(test)]
pub const VERTICAL_SCROLL_SPEED_FACTOR: f32 = 2.0;
/// Retail GameData.ini KeyboardScrollSpeedFactor residual.
#[cfg(test)]
pub const KEYBOARD_SCROLL_SPEED_FACTOR: f32 = 2.0;

/// Retail GameData.ini Gravity residual (dist/sec²; feels better than -32).
#[cfg(test)]
pub const GRAVITY_RESIDUAL: f32 = -64.0;
/// Retail GameData.ini PartitionCellSize residual.
#[cfg(test)]
pub const PARTITION_CELL_SIZE_RESIDUAL: f32 = 40.0;
/// Retail GameData.ini TerrainHeightAtEdgeOfMap residual.
#[cfg(test)]
pub const TERRAIN_HEIGHT_AT_EDGE_OF_MAP: f32 = 100.0;
/// Retail GameData.ini DefaultStructureRubbleHeight residual.
#[cfg(test)]
pub const DEFAULT_STRUCTURE_RUBBLE_HEIGHT: f32 = 10.0;
/// Retail GameData.ini DefaultOcclusionDelay residual (ms).
pub const DEFAULT_OCCLUSION_DELAY_MS: i32 = 3000;
/// Default occlusion delay in logic frames (30 FPS: 3000ms → 90f).
pub const DEFAULT_OCCLUSION_DELAY_FRAMES: i32 =
    DEFAULT_OCCLUSION_DELAY_MS * FRAMES_PER_SECOND_LIMIT / 1000;

/// Retail GameData.ini UnitDamagedThreshold residual.
#[cfg(test)]
pub const UNIT_DAMAGED_THRESHOLD: f32 = 0.7;
/// Retail GameData.ini UnitReallyDamagedThreshold residual.
#[cfg(test)]
pub const UNIT_REALLY_DAMAGED_THRESHOLD: f32 = 0.35;
/// Retail GameData.ini MovementPenaltyDamageState residual label.
#[cfg(test)]
pub const MOVEMENT_PENALTY_DAMAGE_STATE: &str = "REALLYDAMAGED";

/// Retail GameData.ini MinDistFromEdgeOfMapForBuild residual.
#[cfg(test)]
pub const MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD_RESIDUAL: f32 = 30.0;
/// Retail GameData.ini SupplyBuildBorder residual.
#[cfg(test)]
pub const SUPPLY_BUILD_BORDER_RESIDUAL: f32 = 20.0;
/// Retail GameData.ini AllowedHeightVariationForBuilding residual.
#[cfg(test)]
pub const ALLOWED_HEIGHT_VARIATION_FOR_BUILDING_RESIDUAL: f32 = 10.0;
/// Retail GameData.ini SellPercentage residual (fraction).
#[cfg(test)]
pub const SELL_PERCENTAGE: f32 = 0.50;
/// Retail GameData.ini StealthFriendlyOpacity residual (fraction).
#[cfg(test)]
pub const STEALTH_FRIENDLY_OPACITY: f32 = 0.50;
/// Retail GameData.ini BaseRegenHealthPercentPerSecond residual (0.3% → 0.003).
#[cfg(test)]
pub const BASE_REGEN_HEALTH_PERCENT_PER_SECOND_RESIDUAL: f32 = 0.003;
/// Retail GameData.ini BaseRegenDelay residual (ms).
#[cfg(test)]
pub const BASE_REGEN_DELAY_MS: i32 = 3000;
/// Base regen delay in logic frames.
#[cfg(test)]
pub const BASE_REGEN_DELAY_FRAMES_RESIDUAL: i32 =
    BASE_REGEN_DELAY_MS * FRAMES_PER_SECOND_LIMIT / 1000;
/// Retail GameData.ini UnlookPersistDuration residual (ms).
pub const UNLOOK_PERSIST_DURATION_MS: i32 = 5000;
/// Unlook persist in logic frames.
pub const UNLOOK_PERSIST_DURATION_FRAMES: i32 =
    UNLOOK_PERSIST_DURATION_MS * FRAMES_PER_SECOND_LIMIT / 1000;

/// Retail GameData.ini ShroudColor residual RGB.
#[cfg(test)]
pub const SHROUD_COLOR_RGB: (u8, u8, u8) = (255, 255, 255);
/// Retail GameData.ini ClearAlpha residual (255 = clear).
#[cfg(test)]
pub const CLEAR_ALPHA: u8 = 255;
/// Retail GameData.ini FogAlpha residual (127 mid).
#[cfg(test)]
pub const FOG_ALPHA: u8 = 127;
/// Retail GameData.ini ShroudAlpha residual (0 opaque).
#[cfg(test)]
pub const SHROUD_ALPHA: u8 = 0;

/// Retail GameData.ini MaxParticleCount residual.
#[cfg(test)]
pub const MAX_PARTICLE_COUNT: i32 = 2500;
/// Retail GameData.ini MaxFieldParticleCount residual.
#[cfg(test)]
pub const MAX_FIELD_PARTICLE_COUNT: i32 = 30;
/// Retail GameData.ini MaxLineBuildObjects residual.
#[cfg(test)]
pub const MAX_LINE_BUILD_OBJECTS_RESIDUAL: i32 = 50;
/// Retail GameData.ini CommandCenterHealRange residual.
#[cfg(test)]
pub const COMMAND_CENTER_HEAL_RANGE_RESIDUAL: f32 = 500.0;
/// Retail GameData.ini CommandCenterHealAmount residual (per logic frame).
#[cfg(test)]
pub const COMMAND_CENTER_HEAL_AMOUNT: f32 = 0.01;

/// Host residual: unit damage state from health fraction (mirrors thresholds).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitDamageState {
    Pristine,
    Damaged,
    ReallyDamaged,
}

/// Map health fraction residual → damage state using GameData thresholds.
#[cfg(test)]
pub fn unit_damage_state_from_health_fraction(health_frac: f32) -> UnitDamageState {
    if health_frac <= UNIT_REALLY_DAMAGED_THRESHOLD {
        UnitDamageState::ReallyDamaged
    } else if health_frac <= UNIT_DAMAGED_THRESHOLD {
        UnitDamageState::Damaged
    } else {
        UnitDamageState::Pristine
    }
}

/// Host residual sell refund cash (SellPercentage × build cost).
#[cfg(test)]
pub fn sell_refund(build_cost: u32) -> u32 {
    ((build_cost as f32) * SELL_PERCENTAGE).round() as u32
}

// ---------------------------------------------------------------------------
// 3. Multiplayer options residual (host-only; not network play)
// ---------------------------------------------------------------------------

/// Retail multiplayer.ini MultiplayerSettings StartCountdownTimer residual (seconds).
#[cfg(test)]
pub const MP_START_COUNTDOWN_TIMER_SECONDS: i32 = 5;
/// Retail multiplayer.ini MaxBeaconsPerPlayer residual.
pub const MP_MAX_BEACONS_PER_PLAYER: i32 = 3;
/// Retail multiplayer.ini UseShroud residual (No for multiplayer default).
#[cfg(test)]
pub const MP_USE_SHROUD: bool = false;
/// Retail multiplayer.ini ShowRandomPlayerTemplate residual.
#[cfg(test)]
pub const MP_SHOW_RANDOM_PLAYER_TEMPLATE: bool = true;
/// Retail multiplayer.ini ShowRandomStartPos residual.
#[cfg(test)]
pub const MP_SHOW_RANDOM_START_POS: bool = true;
/// Retail multiplayer.ini ShowRandomColor residual.
#[cfg(test)]
pub const MP_SHOW_RANDOM_COLOR: bool = true;

/// Multiplayer color residual entry: (name, day RGB, night RGB, tooltip).
pub type MultiplayerColorResidual = (&'static str, (u8, u8, u8), (u8, u8, u8), &'static str);

/// Retail multiplayer.ini MultiplayerColor declaration order residual table.
pub const MULTIPLAYER_COLOR_TABLE: &[MultiplayerColorResidual] = &[
    ("ColorGold", (221, 226, 13), (221, 226, 13), "Color:Gold"),
    ("ColorRed", (255, 0, 0), (255, 0, 0), "Color:Red"),
    ("ColorBlue", (67, 104, 254), (67, 104, 254), "Color:Blue"),
    ("ColorGreen", (62, 209, 46), (62, 209, 46), "Color:Green"),
    (
        "ColorOrange",
        (255, 160, 25),
        (255, 160, 25),
        "Color:Orange",
    ),
    (
        "ColorSkyBlue",
        (50, 215, 230),
        (50, 215, 230),
        "Color:SkyBlue",
    ),
    ("ColorPurple", (150, 0, 200), (223, 0, 156), "Color:Purple"),
    ("ColorPink", (255, 150, 255), (255, 130, 248), "Color:Pink"),
];

/// Number of MultiplayerColor residual entries.
#[cfg(test)]
pub const MULTIPLAYER_COLOR_COUNT: usize = 8;

/// Pack residual RGB as 0x00RRGGBB.
#[cfg(test)]
pub fn pack_mp_color_rgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Lookup multiplayer color residual by name.
#[cfg(test)]
pub fn multiplayer_color_by_name(name: &str) -> Option<MultiplayerColorResidual> {
    MULTIPLAYER_COLOR_TABLE
        .iter()
        .copied()
        .find(|(n, _, _, _)| *n == name)
}

/// Leftover MultiplayerSettings::getNightColor for a day house RGB.
pub fn multiplayer_night_rgb_for_day(day: (u8, u8, u8)) -> (u8, u8, u8) {
    MULTIPLAYER_COLOR_TABLE
        .iter()
        .find(|&&(_, d, _, _)| d == day)
        .map(|&(_, _, night, _)| night)
        .unwrap_or(day)
}

/// Host residual: beacon placement allowed when current count < MaxBeaconsPerPlayer.
#[cfg(test)]
pub fn can_place_beacon(current_beacons: i32) -> bool {
    current_beacons < MP_MAX_BEACONS_PER_PLAYER
}

// ---------------------------------------------------------------------------
// 4. Map selection residual
// ---------------------------------------------------------------------------

/// Retail GameData.ini ShellMapName residual (ZH MD shell map).
#[cfg(test)]
pub const SHELL_MAP_NAME: &str = r"Maps\ShellMapMD\ShellMapMD.map";
/// Retail GameData.ini MapName residual default (legacy Assault).
#[cfg(test)]
pub const DEFAULT_MAP_NAME: &str = "Assault.map";
/// Host default skirmish map residual (cnc_game_engine DEFAULT_SKIRMISH_MAP).
#[cfg(test)]
pub const DEFAULT_SKIRMISH_MAP_RESIDUAL: &str = "Defcon6";
/// MapCache nameLookupTag residual for default skirmish map.
#[cfg(test)]
pub const DEFAULT_SKIRMISH_MAP_LOOKUP_TAG: &str = "MAP:Defcon6";

/// Map selection residual entry: (display key, lookup tag, num_players, multiplayer).
pub type MapSelectResidual = (&'static str, &'static str, u8, bool);

/// Official multiplayer MapCache residual anchors (sample table; not full parse).
pub const MAP_SELECT_TABLE: &[MapSelectResidual] = &[
    ("AlpineAssault", "MAP:AlpineAssault", 2, true),
    ("ArmoredFury", "MAP:ArmoredFury", 6, true),
    ("Defcon6", "MAP:Defcon6", 6, true),
    ("TournamentCity", "MAP:TournamentCity", 6, true),
    ("TournamentContinent", "MAP:TournamentContinent", 4, true),
    ("TournamentPlains", "MAP:TournamentPlains", 2, true),
    ("BarrenBadlands", "MAP:BarrenBadlands", 2, true),
    ("BitterWinter", "MAP:BitterWinter", 2, true),
];

/// Number of map selection residual anchors in host sample table.
#[cfg(test)]
pub const MAP_SELECT_COUNT: usize = 8;

/// Lookup residual map by display key.
pub fn map_select_by_key(key: &str) -> Option<MapSelectResidual> {
    MAP_SELECT_TABLE
        .iter()
        .copied()
        .find(|(k, _, _, _)| *k == key)
}

/// Whether residual map supports the requested player count.
#[cfg(test)]
pub fn map_supports_player_count(key: &str, players: u8) -> bool {
    map_select_by_key(key)
        .map(|(_, _, n, mp)| mp && players >= 2 && players <= n)
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// 5. Crate residual deepen (Salvage / dollar matrix / veterancy / unit crate)
// ---------------------------------------------------------------------------

/// Retail SalvageCrateCollide WeaponChance residual (fraction).
pub const SALVAGE_WEAPON_CHANCE: f32 = 1.00;
/// Retail SalvageCrateCollide LevelChance residual.
pub const SALVAGE_LEVEL_CHANCE: f32 = 0.25;
/// Retail SalvageCrateCollide MoneyChance residual.
#[cfg(test)]
pub const SALVAGE_MONEY_CHANCE: f32 = 0.75;
/// Retail SalvageCrateCollide MinMoney residual.
pub const SALVAGE_MIN_MONEY: u32 = 25;
/// Retail SalvageCrateCollide MaxMoney residual.
pub const SALVAGE_MAX_MONEY: u32 = 75;
/// Retail SalvageCrateData CreationChance residual.
pub const SALVAGE_CREATION_CHANCE: f32 = 1.0;
/// Retail SalvageCrate PickupScience residual.
#[cfg(test)]
pub const SALVAGE_PICKUP_SCIENCE: &str = "SCIENCE_GLA";
/// Retail SalvageCrate KilledByType residual.
#[cfg(test)]
pub const SALVAGE_KILLED_BY_TYPE: &str = "SALVAGER";
/// Retail SalvageCrate DeletionUpdate Min/MaxLifetime residual (ms).
#[cfg(test)]
pub const SALVAGE_MIN_LIFETIME_MS: i32 = 30000;
#[cfg(test)]
pub const SALVAGE_MAX_LIFETIME_MS: i32 = 35000;

/// Dollar crate residual money matrix (name, money provided).
pub const DOLLAR_CRATE_MONEY_MATRIX: &[(&str, u32)] = &[
    ("100DollarCrate", 100),
    ("200DollarCrate", 200),
    ("1000DollarCrate", 1000),
    ("1500DollarCrate", 1500),
    ("2500DollarCrate", 2500),
    ("SupplyDropZoneCrate", 250),
];

/// Retail EliteTankCrateData CreationChance residual.
pub const ELITE_TANK_CRATE_CREATION_CHANCE: f32 = 0.75;
/// Retail HeroicTankCrateData CreationChance residual.
pub const HEROIC_TANK_CRATE_CREATION_CHANCE: f32 = 1.0;

/// Retail SmallLevelUpCrate VeterancyCrateCollide EffectRange residual.
#[cfg(test)]
pub const SMALL_LEVEL_UP_EFFECT_RANGE: f32 = 100.0;
/// Retail MediumLevelUpCrate VeterancyCrateCollide EffectRange residual.
#[cfg(test)]
pub const MEDIUM_LEVEL_UP_EFFECT_RANGE: f32 = 250.0;

/// Retail 2FreeCrusadersCrate UnitCrateCollide residual.
#[cfg(test)]
pub const FREE_CRUSADERS_UNIT_COUNT: u32 = 2;
#[cfg(test)]
pub const FREE_CRUSADERS_UNIT_NAME: &str = "AmericaTankCrusader";

/// Host residual: salvage money roll is in [MinMoney, MaxMoney] inclusive.
#[cfg(test)]
pub fn salvage_money_in_range(money: u32) -> bool {
    money >= SALVAGE_MIN_MONEY && money <= SALVAGE_MAX_MONEY
}

/// Host residual: LevelChance + MoneyChance must sum to 100% (weapon independent).
#[cfg(test)]
pub fn salvage_level_money_chances_sum() -> f32 {
    SALVAGE_LEVEL_CHANCE + SALVAGE_MONEY_CHANCE
}

/// Lookup dollar crate money residual by object name.
pub fn dollar_crate_money(name: &str) -> Option<u32> {
    DOLLAR_CRATE_MONEY_MATRIX
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, m)| *m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_and_frame_rate_defaults_match_original() {
        assert!({
            USE_FPS_LIMIT
                && FRAMES_PER_SECOND_LIMIT == 30
                && (CAMERA_PITCH_RESIDUAL - 37.5).abs() < 1e-5
                && CAMERA_YAW == 0.0
                && (CAMERA_HEIGHT - 232.0).abs() < 1e-5
                && (MAX_CAMERA_HEIGHT - 310.0).abs() < 1e-5
                && (MIN_CAMERA_HEIGHT - 120.0).abs() < 1e-5
                && MAX_CAMERA_HEIGHT > CAMERA_HEIGHT
                && CAMERA_HEIGHT > MIN_CAMERA_HEIGHT
                && (CAMERA_ADJUST_SPEED - 0.3).abs() < 1e-5
                && CAMERA_ADJUST_SPEED > 0.0
                && CAMERA_ADJUST_SPEED < 1.0
                && (SCROLL_AMOUNT_CUTOFF - 50.0).abs() < 1e-5
                && !ENFORCE_MAX_CAMERA_HEIGHT
                && (KEYBOARD_CAMERA_ROTATE_SPEED - 0.1).abs() < 1e-5
                && (CAMERA_AUDIBLE_RADIUS - 250.0).abs() < 1e-5
        });
    }

    #[test]
    fn world_defaults_drive_damage_states_and_sell_refunds() {
        assert!({
            (HORIZONTAL_SCROLL_SPEED_FACTOR - 1.6).abs() < 1e-5
                && (VERTICAL_SCROLL_SPEED_FACTOR - 2.0).abs() < 1e-5
                && (KEYBOARD_SCROLL_SPEED_FACTOR - 2.0).abs() < 1e-5
                && (GRAVITY_RESIDUAL - (-64.0)).abs() < 1e-5
                && GRAVITY_RESIDUAL < 0.0
                && (PARTITION_CELL_SIZE_RESIDUAL - 40.0).abs() < 1e-5
                && (TERRAIN_HEIGHT_AT_EDGE_OF_MAP - 100.0).abs() < 1e-5
                && (DEFAULT_STRUCTURE_RUBBLE_HEIGHT - 10.0).abs() < 1e-5
                && DEFAULT_OCCLUSION_DELAY_MS == 3000
                && DEFAULT_OCCLUSION_DELAY_FRAMES == 90
                && (UNIT_DAMAGED_THRESHOLD - 0.7).abs() < 1e-5
                && (UNIT_REALLY_DAMAGED_THRESHOLD - 0.35).abs() < 1e-5
                && UNIT_REALLY_DAMAGED_THRESHOLD < UNIT_DAMAGED_THRESHOLD
                && MOVEMENT_PENALTY_DAMAGE_STATE == "REALLYDAMAGED"
                && unit_damage_state_from_health_fraction(1.0) == UnitDamageState::Pristine
                && unit_damage_state_from_health_fraction(0.71) == UnitDamageState::Pristine
                && unit_damage_state_from_health_fraction(0.70) == UnitDamageState::Damaged
                && unit_damage_state_from_health_fraction(0.50) == UnitDamageState::Damaged
                && unit_damage_state_from_health_fraction(0.35) == UnitDamageState::ReallyDamaged
                && unit_damage_state_from_health_fraction(0.10) == UnitDamageState::ReallyDamaged
                && (MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD_RESIDUAL - 30.0).abs() < 1e-5
                && (SUPPLY_BUILD_BORDER_RESIDUAL - 20.0).abs() < 1e-5
                && (ALLOWED_HEIGHT_VARIATION_FOR_BUILDING_RESIDUAL - 10.0).abs() < 1e-5
                && (SELL_PERCENTAGE - 0.50).abs() < 1e-5
                && sell_refund(1000) == 500
                && sell_refund(2000) == 1000
                && (STEALTH_FRIENDLY_OPACITY - 0.50).abs() < 1e-5
                && (BASE_REGEN_HEALTH_PERCENT_PER_SECOND_RESIDUAL - 0.003).abs() < 1e-6
                && BASE_REGEN_DELAY_MS == 3000
                && BASE_REGEN_DELAY_FRAMES_RESIDUAL == 90
                && UNLOOK_PERSIST_DURATION_MS == 5000
                && UNLOOK_PERSIST_DURATION_FRAMES == 150
                && SHROUD_COLOR_RGB == (255, 255, 255)
                && CLEAR_ALPHA == 255
                && FOG_ALPHA == 127
                && SHROUD_ALPHA == 0
                && SHROUD_ALPHA < FOG_ALPHA
                && FOG_ALPHA < CLEAR_ALPHA
                && MAX_PARTICLE_COUNT == 2500
                && MAX_FIELD_PARTICLE_COUNT == 30
                && MAX_LINE_BUILD_OBJECTS_RESIDUAL == 50
                && (COMMAND_CENTER_HEAL_RANGE_RESIDUAL - 500.0).abs() < 1e-5
                && (COMMAND_CENTER_HEAL_AMOUNT - 0.01).abs() < 1e-5
        });
    }

    #[test]
    fn lobby_colors_and_beacon_permissions() {
        assert!({
            MP_START_COUNTDOWN_TIMER_SECONDS == 5
                && MP_MAX_BEACONS_PER_PLAYER == 3
                && !MP_USE_SHROUD
                && MP_SHOW_RANDOM_PLAYER_TEMPLATE
                && MP_SHOW_RANDOM_START_POS
                && MP_SHOW_RANDOM_COLOR
                && MULTIPLAYER_COLOR_TABLE.len() == MULTIPLAYER_COLOR_COUNT
                && multiplayer_color_by_name("ColorGold")
                    == Some(("ColorGold", (221, 226, 13), (221, 226, 13), "Color:Gold"))
                && multiplayer_color_by_name("ColorRed")
                    == Some(("ColorRed", (255, 0, 0), (255, 0, 0), "Color:Red"))
                && multiplayer_color_by_name("ColorBlue")
                    == Some(("ColorBlue", (67, 104, 254), (67, 104, 254), "Color:Blue"))
                && multiplayer_color_by_name("ColorPurple")
                    == Some(("ColorPurple", (150, 0, 200), (223, 0, 156), "Color:Purple"))
                // Purple is the residual entry with distinct night color.
                && MULTIPLAYER_COLOR_TABLE
                    .iter()
                    .filter(|&&(_, day, night, _)| day != night)
                    .count()
                    == 2 // Purple + Pink have distinct night colors
                && pack_mp_color_rgb(255, 0, 0) == 0x00FF_0000
                && pack_mp_color_rgb(0, 255, 0) == 0x0000_FF00
                && can_place_beacon(0)
                && can_place_beacon(2)
                && !can_place_beacon(3)
                && !can_place_beacon(4)
        });
    }

    #[test]
    fn map_selection_keys_and_supported_player_counts() {
        assert!({
            SHELL_MAP_NAME == r"Maps\ShellMapMD\ShellMapMD.map"
                && SHELL_MAP_NAME.contains("ShellMapMD")
                && DEFAULT_MAP_NAME == "Assault.map"
                && DEFAULT_SKIRMISH_MAP_RESIDUAL == "Defcon6"
                && DEFAULT_SKIRMISH_MAP_LOOKUP_TAG == "MAP:Defcon6"
                && MAP_SELECT_TABLE.len() == MAP_SELECT_COUNT
                && map_select_by_key("Defcon6") == Some(("Defcon6", "MAP:Defcon6", 6, true))
                && map_select_by_key("AlpineAssault")
                    == Some(("AlpineAssault", "MAP:AlpineAssault", 2, true))
                && map_select_by_key("ArmoredFury") == Some(("ArmoredFury", "MAP:ArmoredFury", 6, true))
                && map_select_by_key("TournamentPlains")
                    == Some(("TournamentPlains", "MAP:TournamentPlains", 2, true))
                && map_supports_player_count("Defcon6", 2)
                && map_supports_player_count("Defcon6", 6)
                && !map_supports_player_count("Defcon6", 8)
                && map_supports_player_count("AlpineAssault", 2)
                && !map_supports_player_count("AlpineAssault", 4)
                && MAP_SELECT_TABLE.iter().all(|&(_, tag, n, mp)| {
                    tag.starts_with("MAP:") && mp && (2..=8).contains(&n)
                })
                // Default skirmish residual is present in the sample table.
                && MAP_SELECT_TABLE
                    .iter()
                    .any(|&(k, tag, _, _)| {
                        k == DEFAULT_SKIRMISH_MAP_RESIDUAL
                            && tag == DEFAULT_SKIRMISH_MAP_LOOKUP_TAG
                    })
        });
    }

    #[test]
    fn crate_rewards_follow_money_and_salvage_rules() {
        assert!({
            (SALVAGE_WEAPON_CHANCE - 1.00).abs() < 1e-5
                && (SALVAGE_LEVEL_CHANCE - 0.25).abs() < 1e-5
                && (SALVAGE_MONEY_CHANCE - 0.75).abs() < 1e-5
                && (salvage_level_money_chances_sum() - 1.0).abs() < 1e-5
                && SALVAGE_MIN_MONEY == 25
                && SALVAGE_MAX_MONEY == 75
                && SALVAGE_MIN_MONEY < SALVAGE_MAX_MONEY
                && salvage_money_in_range(25)
                && salvage_money_in_range(50)
                && salvage_money_in_range(75)
                && !salvage_money_in_range(24)
                && !salvage_money_in_range(76)
                && (SALVAGE_CREATION_CHANCE - 1.0).abs() < 1e-5
                && SALVAGE_PICKUP_SCIENCE == "SCIENCE_GLA"
                && SALVAGE_KILLED_BY_TYPE == "SALVAGER"
                && SALVAGE_MIN_LIFETIME_MS == 30000
                && SALVAGE_MAX_LIFETIME_MS == 35000
                && SALVAGE_MIN_LIFETIME_MS < SALVAGE_MAX_LIFETIME_MS
                && dollar_crate_money("100DollarCrate") == Some(100)
                && dollar_crate_money("200DollarCrate") == Some(200)
                && dollar_crate_money("1000DollarCrate") == Some(1000)
                && dollar_crate_money("1500DollarCrate") == Some(1500)
                && dollar_crate_money("2500DollarCrate") == Some(2500)
                && dollar_crate_money("SupplyDropZoneCrate") == Some(250)
                && dollar_crate_money("MissingCrate").is_none()
                && DOLLAR_CRATE_MONEY_MATRIX.len() == 6
                && (ELITE_TANK_CRATE_CREATION_CHANCE - 0.75).abs() < 1e-5
                && (HEROIC_TANK_CRATE_CREATION_CHANCE - 1.0).abs() < 1e-5
                && (SMALL_LEVEL_UP_EFFECT_RANGE - 100.0).abs() < 1e-5
                && (MEDIUM_LEVEL_UP_EFFECT_RANGE - 250.0).abs() < 1e-5
                && MEDIUM_LEVEL_UP_EFFECT_RANGE > SMALL_LEVEL_UP_EFFECT_RANGE
                && FREE_CRUSADERS_UNIT_COUNT == 2
                && FREE_CRUSADERS_UNIT_NAME == "AmericaTankCrusader"
        });
    }

}
