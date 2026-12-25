//! Residual peels: Tooltip / HelpBox / Message / EVA / Video names /
//! mission briefing residual.
//!
//! ZH INI + C++ residual constants used by mouse tooltips, ControlBar help box
//! (ControlBarPopupDescription), in-game messages, EVA speech enum, Video.ini
//! name tables (not codec), and Campaign.ini mission briefing residual.
//!
//! Sources (retail ZH INI + C++):
//! - Mouse.ini tooltip residual + Mouse.cpp word-wrap residual
//! - ControlBarPopupDescription.cpp / ControlBarPopupDescription.wnd HelpBox residual
//! - InGameUI.ini message / floating text / popup residual + InGameUI.h MAX_UI_MESSAGES
//! - Eva.h / Eva.cpp TheEvaMessageNames + EvaCheckInfo defaults
//! - Video.ini internal name + filename residual (names only; not Bink codec)
//! - CampaignManager.h MAX_OBJECTIVE_LINES / MAX_DISPLAYED_UNITS + Campaign.ini
//!   TRAINING / USA / GLA / China mission briefing residual

// ---------------------------------------------------------------------------
// Shared logic-frame residual
// ---------------------------------------------------------------------------

/// C++ `LOGICFRAMES_PER_SECOND` residual (30 FPS logic).
#[cfg(test)]
pub const LOGIC_FRAMES_PER_SECOND_RESIDUAL: i32 = 30;

/// Convert duration ms → logic frames residual (`ceil(ms * 30 / 1000)`).
#[cfg(test)]
pub fn duration_ms_to_frames_ceil(ms: u32) -> u32 {
    let frames = (ms as f32) * (LOGIC_FRAMES_PER_SECOND_RESIDUAL as f32) / 1000.0;
    frames.ceil() as u32
}

/// Convert velocity dist/sec → dist/frame residual (`dist * (1/30)`).
#[cfg(test)]
pub fn velocity_secs_to_frames(dist_per_sec: f32) -> f32 {
    dist_per_sec / (LOGIC_FRAMES_PER_SECOND_RESIDUAL as f32)
}

// ---------------------------------------------------------------------------
// 1. Tooltip residual peels (Mouse.ini + Mouse.cpp)
// ---------------------------------------------------------------------------

/// Retail Mouse.ini `TooltipFontName` residual.
#[cfg(test)]
pub const TOOLTIP_FONT_NAME: &str = "Arial";
/// Retail Mouse.ini `TooltipFontSize` residual.
#[cfg(test)]
pub const TOOLTIP_FONT_SIZE: i32 = 8;
/// Retail Mouse.ini `TooltipFontIsBold` residual.
#[cfg(test)]
pub const TOOLTIP_FONT_IS_BOLD: bool = false;
/// Retail Mouse.ini `TooltipAnimateBackground` residual.
#[cfg(test)]
pub const TOOLTIP_ANIMATE_BACKGROUND: bool = false;
/// Retail Mouse.ini `TooltipFillTime` residual (ms).
#[cfg(test)]
pub const TOOLTIP_FILL_TIME_MS: i32 = 250;
/// Retail Mouse.ini `TooltipDelayTime` residual (ms).
#[cfg(test)]
pub const TOOLTIP_DELAY_TIME_MS: i32 = 800;
/// Retail Mouse.ini `TooltipWidth` residual (percent screen width, raw INI).
#[cfg(test)]
pub const TOOLTIP_WIDTH_PERCENT: f32 = 20.0;
/// parsePercentToReal residual for TooltipWidth 20 → 0.20.
#[cfg(test)]
pub const TOOLTIP_WIDTH_FRACTION: f32 = 0.20;
/// Mouse.cpp DisplayString word-wrap residual pixels.
#[cfg(test)]
pub const TOOLTIP_WORD_WRAP_PIXELS: i32 = 120;
/// Retail Mouse.ini TooltipTextColor residual RGBA.
#[cfg(test)]
pub const TOOLTIP_TEXT_COLOR: (u8, u8, u8, u8) = (220, 220, 220, 255);
/// Retail Mouse.ini TooltipHighlightColor residual RGBA.
#[cfg(test)]
pub const TOOLTIP_HIGHLIGHT_COLOR: (u8, u8, u8, u8) = (255, 255, 0, 255);
/// Retail Mouse.ini TooltipShadowColor residual RGBA.
#[cfg(test)]
pub const TOOLTIP_SHADOW_COLOR: (u8, u8, u8, u8) = (0, 0, 0, 255);
/// Retail Mouse.ini TooltipBorderColor residual RGBA.
#[cfg(test)]
pub const TOOLTIP_BORDER_COLOR: (u8, u8, u8, u8) = (60, 60, 155, 255);
/// Retail Mouse.ini TooltipBackgroundColor residual RGBA.
#[cfg(test)]
pub const TOOLTIP_BACKGROUND_COLOR: (u8, u8, u8, u8) = (20, 20, 20, 255);
/// Retail Mouse.ini UseTooltipAltTextColor residual.
#[cfg(test)]
pub const TOOLTIP_USE_ALT_TEXT_COLOR: bool = false;
/// Retail Mouse.ini UseTooltipAltBackColor residual.
#[cfg(test)]
pub const TOOLTIP_USE_ALT_BACK_COLOR: bool = true;
/// Retail Mouse.ini AdjustTooltipAltColor residual.
#[cfg(test)]
pub const TOOLTIP_ADJUST_ALT_COLOR: bool = true;

/// Tooltip delay override residual: C++ `m_tooltipDelay >= 0` replaces Mouse.ini delay.
#[cfg(test)]
pub fn tooltip_effective_delay_ms(ini_delay: i32, override_delay: i32) -> i32 {
    if override_delay >= 0 {
        override_delay
    } else {
        ini_delay
    }
}

// ---------------------------------------------------------------------------
// 2. HelpBox residual peels (ControlBarPopupDescription / build tooltip layout)
// ---------------------------------------------------------------------------

/// ControlBar build help-box layout residual.
#[cfg(test)]
pub const HELP_BOX_LAYOUT_WND: &str = "ControlBarPopupDescription.wnd";
/// Help-box StaticTextName window id residual.
#[cfg(test)]
pub const HELP_BOX_STATIC_TEXT_NAME_ID: &str =
    "ControlBarPopupDescription.wnd:StaticTextName";
/// Help-box StaticTextCost window id residual.
#[cfg(test)]
pub const HELP_BOX_STATIC_TEXT_COST_ID: &str =
    "ControlBarPopupDescription.wnd:StaticTextCost";
/// Help-box StaticTextDescription window id residual.
#[cfg(test)]
pub const HELP_BOX_STATIC_TEXT_DESCRIPTION_ID: &str =
    "ControlBarPopupDescription.wnd:StaticTextDescription";
/// Money display tooltip subject residual (ControlBar.wnd:MoneyDisplay).
#[cfg(test)]
pub const HELP_BOX_MONEY_DISPLAY_ID: &str = "ControlBar.wnd:MoneyDisplay";
/// Power window tooltip subject residual.
#[cfg(test)]
pub const HELP_BOX_POWER_WINDOW_ID: &str = "ControlBar.wnd:PowerWindow";
/// Generals experience tooltip subject residual.
#[cfg(test)]
pub const HELP_BOX_GENERALS_EXP_ID: &str = "ControlBar.wnd:GeneralsExp";

/// Help-box subject residual discriminants (matches ControlBar populate paths).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum HelpBoxSubject {
    CommandButton = 0,
    MoneyDisplay = 1,
    PowerWindow = 2,
    GeneralsExp = 3,
}

/// CanMakeStatus residual status message strings (ControlBarPopupDescription).
pub const HELP_BOX_STATUS_NO_MONEY: &str = "Not enough money to build";
pub const HELP_BOX_STATUS_QUEUE_FULL: &str = "Cannot purchase because build queue is full";
pub const HELP_BOX_STATUS_PARKING_FULL: &str = "Cannot build unit because parking is full";
pub const HELP_BOX_STATUS_MAXED_UNIT: &str =
    "Cannot build unit because maximum number reached";
pub const HELP_BOX_STATUS_MAXED_STRUCTURE: &str =
    "Cannot build building because maximum number reached";

/// CanMakeStatus residual enum order (matches ControlBarPopupDescription port).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum HelpBoxCanMakeStatus {
    Ok = 0,
    NoPrereq = 1,
    NoMoney = 2,
    FactoryDisabled = 3,
    QueueFull = 4,
    ParkingPlacesFull = 5,
    MaxedOutForPlayer = 6,
}

/// Resolve CanMakeStatus residual status message.
pub fn help_box_can_make_status_message(
    status: HelpBoxCanMakeStatus,
    is_structure: bool,
) -> Option<&'static str> {
    match status {
        HelpBoxCanMakeStatus::Ok
        | HelpBoxCanMakeStatus::NoPrereq
        | HelpBoxCanMakeStatus::FactoryDisabled => None,
        HelpBoxCanMakeStatus::NoMoney => Some(HELP_BOX_STATUS_NO_MONEY),
        HelpBoxCanMakeStatus::QueueFull => Some(HELP_BOX_STATUS_QUEUE_FULL),
        HelpBoxCanMakeStatus::ParkingPlacesFull => {
            Some(HELP_BOX_STATUS_PARKING_FULL)
        }
        HelpBoxCanMakeStatus::MaxedOutForPlayer => {
            if is_structure {
                Some(HELP_BOX_STATUS_MAXED_STRUCTURE)
            } else {
                Some(HELP_BOX_STATUS_MAXED_UNIT)
            }
        }
    }
}

/// Map C++ CanMakeType ordinal residual → HelpBox status residual.
pub fn can_make_type_to_help_box_status(can_make: u32) -> HelpBoxCanMakeStatus {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_FACTORY_IS_DISABLED, CANMAKE_MAXED_OUT_FOR_PLAYER, CANMAKE_NO_MONEY,
        CANMAKE_NO_PREREQ, CANMAKE_OK, CANMAKE_PARKING_PLACES_FULL, CANMAKE_QUEUE_FULL,
    };
    match can_make {
        x if x == CANMAKE_OK => HelpBoxCanMakeStatus::Ok,
        x if x == CANMAKE_NO_PREREQ => HelpBoxCanMakeStatus::NoPrereq,
        x if x == CANMAKE_NO_MONEY => HelpBoxCanMakeStatus::NoMoney,
        x if x == CANMAKE_FACTORY_IS_DISABLED => HelpBoxCanMakeStatus::FactoryDisabled,
        x if x == CANMAKE_QUEUE_FULL => HelpBoxCanMakeStatus::QueueFull,
        x if x == CANMAKE_PARKING_PLACES_FULL => HelpBoxCanMakeStatus::ParkingPlacesFull,
        x if x == CANMAKE_MAXED_OUT_FOR_PLAYER => HelpBoxCanMakeStatus::MaxedOutForPlayer,
        _ => HelpBoxCanMakeStatus::NoPrereq,
    }
}

/// Convenience: CanMake ordinal → optional HelpBox status string residual.
pub fn can_make_type_help_box_message(
    can_make: u32,
    is_structure: bool,
) -> Option<&'static str> {
    help_box_can_make_status_message(
        can_make_type_to_help_box_status(can_make),
        is_structure,
    )
}

// ---------------------------------------------------------------------------
// 3. Message residual peels (InGameUI.ini + InGameUI.h/cpp)
// ---------------------------------------------------------------------------

/// C++ `MAX_UI_MESSAGES` residual.
#[cfg(test)]
pub const MAX_UI_MESSAGES_RESIDUAL: usize = 6;
/// Retail InGameUI.ini MessageColor1 residual RGB (alpha full).
#[cfg(test)]
pub const MESSAGE_COLOR1_RESIDUAL: (u8, u8, u8, u8) = (255, 255, 255, 255);
/// Retail InGameUI.ini MessageColor2 residual RGB.
#[cfg(test)]
pub const MESSAGE_COLOR2_RESIDUAL: (u8, u8, u8, u8) = (180, 180, 255, 255);
/// Retail InGameUI.ini MessagePosition residual.
#[cfg(test)]
pub const MESSAGE_POSITION: (i32, i32) = (10, 10);
/// Retail InGameUI.ini MessageFont residual.
#[cfg(test)]
pub const MESSAGE_FONT: &str = "Arial";
/// Retail InGameUI.ini MessagePointSize residual.
#[cfg(test)]
pub const MESSAGE_POINT_SIZE: i32 = 10;
/// Retail InGameUI.ini MessageBold residual.
#[cfg(test)]
pub const MESSAGE_BOLD: bool = true;
/// Retail InGameUI.ini MessageDelayMS residual.
#[cfg(test)]
pub const MESSAGE_DELAY_MS_RESIDUAL: i32 = 75_000;
/// C++ constructor MessageDelayMS default residual (pre-INI).
#[cfg(test)]
pub const MESSAGE_DELAY_MS_CTOR_DEFAULT: i32 = 5_000;
/// C++ integer timeout residual: `delayMS / LOGICFRAMES_PER_SECOND / 1000`.
#[cfg(test)]
pub fn message_timeout_frames_cpp(delay_ms: i32) -> i32 {
    delay_ms / LOGIC_FRAMES_PER_SECOND_RESIDUAL / 1000
}
/// Popup message layout residual.
#[cfg(test)]
pub const POPUP_MESSAGE_LAYOUT_WND: &str = "InGamePopupMessage.wnd";
/// Retail InGameUI.ini PopupMessageColor residual.
#[cfg(test)]
pub const POPUP_MESSAGE_COLOR: (u8, u8, u8, u8) = (255, 255, 255, 255);
/// Retail FloatingTextTimeOut ms residual (parseDurationUnsignedInt → frames).
#[cfg(test)]
pub const FLOATING_TEXT_TIMEOUT_MS: u32 = 333;
/// Floating text timeout frames residual: ceil(333 * 30 / 1000) = 10.
#[cfg(test)]
pub const FLOATING_TEXT_TIMEOUT_FRAMES: u32 = 10;
/// C++ DEFAULT_FLOATING_TEXT_TIMEOUT residual (= LOGICFRAMES_PER_SECOND/3).
#[cfg(test)]
pub const DEFAULT_FLOATING_TEXT_TIMEOUT_CTOR: u32 = 10;
/// Retail FloatingTextMoveUpSpeed residual (dist/sec → dist/frame = 1.0).
#[cfg(test)]
pub const FLOATING_TEXT_MOVE_UP_SPEED_SEC: f32 = 30.0;
#[cfg(test)]
pub const FLOATING_TEXT_MOVE_UP_SPEED_FRAME: f32 = 1.0;
/// Retail FloatingTextVanishRate residual (dist/sec → 0.1 / frame).
#[cfg(test)]
pub const FLOATING_TEXT_VANISH_RATE_SEC: f32 = 3.0;
#[cfg(test)]
pub const FLOATING_TEXT_VANISH_RATE_FRAME: f32 = 0.1;
/// Message fade amount residual scale (`age * 0.01`).
#[cfg(test)]
pub const MESSAGE_FADE_AMOUNT_SCALE: f32 = 0.01;

// ---------------------------------------------------------------------------
// 4. EVA residual peels (Eva.h / Eva.cpp TheEvaMessageNames)
// ---------------------------------------------------------------------------

/// C++ `EVA_COUNT` residual (message slots 0..52; EVA_Invalid = -1).
#[cfg(test)]
pub const EVA_COUNT_RESIDUAL: usize = 53;
/// EvaCheckInfo default priority residual.
#[cfg(test)]
pub const EVA_PRIORITY_DEFAULT: u32 = 1;
/// EvaCheckInfo default framesBetweenChecks residual (900 = 30s @ 30fps).
#[cfg(test)]
pub const EVA_FRAMES_BETWEEN_CHECKS_DEFAULT: u32 = 900;
/// Eva.ini:63-66 LowPower `TimeBetweenChecksMS = 120000` → 3600 frames @ 30fps
/// (C++ Eva::update honours the per-message EvaCheckInfo window, Eva.cpp:377-387).
pub const EVA_LOWPOWER_FRAMES_BETWEEN_CHECKS_INI: u32 = 3600;
/// EvaCheckInfo default framesToExpire residual (150 = 5s @ 30fps).
#[cfg(test)]
pub const EVA_FRAMES_TO_EXPIRE_DEFAULT: u32 = 150;
/// Eva enabled default residual.
#[cfg(test)]
pub const EVA_ENABLED_DEFAULT: bool = true;
/// EvaCheck TRIGGEREDON_NOT residual.
#[cfg(test)]
pub const EVA_TRIGGERED_ON_NOT: u32 = u32::MAX;
/// EvaCheck NEXT_CHECK_NOW residual.
#[cfg(test)]
pub const EVA_NEXT_CHECK_NOW: u32 = 0;

/// Ordered C++ `TheEvaMessageNames` residual (EVA_FIRST..EVA_COUNT-1).
#[cfg(test)]
pub const EVA_MESSAGE_NAME_LIST: &[&str] = &[
    "LOWPOWER",                                 // 0
    "INSUFFICIENTFUNDS",                        // 1
    "SUPERWEAPONDETECTED_OWN_PARTICLECANNON",   // 2
    "SUPERWEAPONDETECTED_OWN_NUKE",             // 3
    "SUPERWEAPONDETECTED_OWN_SCUDSTORM",        // 4
    "SUPERWEAPONDETECTED_ALLY_PARTICLECANNON",  // 5
    "SUPERWEAPONDETECTED_ALLY_NUKE",            // 6
    "SUPERWEAPONDETECTED_ALLY_SCUDSTORM",       // 7
    "SUPERWEAPONDETECTED_ENEMY_PARTICLECANNON", // 8
    "SUPERWEAPONDETECTED_ENEMY_NUKE",           // 9
    "SUPERWEAPONDETECTED_ENEMY_SCUDSTORM",      // 10
    "SUPERWEAPONLAUNCHED_OWN_PARTICLECANNON",   // 11
    "SUPERWEAPONLAUNCHED_OWN_NUKE",             // 12
    "SUPERWEAPONLAUNCHED_OWN_SCUDSTORM",        // 13
    "SUPERWEAPONLAUNCHED_ALLY_PARTICLECANNON",  // 14
    "SUPERWEAPONLAUNCHED_ALLY_NUKE",            // 15
    "SUPERWEAPONLAUNCHED_ALLY_SCUDSTORM",       // 16
    "SUPERWEAPONLAUNCHED_ENEMY_PARTICLECANNON", // 17
    "SUPERWEAPONLAUNCHED_ENEMY_NUKE",           // 18
    "SUPERWEAPONLAUNCHED_ENEMY_SCUDSTORM",      // 19
    "SUPERWEAPONREADY_OWN_PARTICLECANNON",      // 20
    "SUPERWEAPONREADY_OWN_NUKE",                // 21
    "SUPERWEAPONREADY_OWN_SCUDSTORM",           // 22
    "SUPERWEAPONREADY_ALLY_PARTICLECANNON",     // 23
    "SUPERWEAPONREADY_ALLY_NUKE",               // 24
    "SUPERWEAPONREADY_ALLY_SCUDSTORM",          // 25
    "SUPERWEAPONREADY_ENEMY_PARTICLECANNON",    // 26
    "SUPERWEAPONREADY_ENEMY_NUKE",              // 27
    "SUPERWEAPONREADY_ENEMY_SCUDSTORM",         // 28
    "BUILDINGLOST",                             // 29
    "BASEUNDERATTACK",                          // 30
    "ALLYUNDERATTACK",                          // 31
    "BEACONDETECTED",                           // 32
    "ENEMYBLACKLOTUSDETECTED",                  // 33
    "ENEMYJARMENKELLDETECTED",                  // 34
    "ENEMYCOLONELBURTONDETECTED",               // 35
    "OWNBLACKLOTUSDETECTED",                    // 36
    "OWNJARMENKELLDETECTED",                    // 37
    "OWNCOLONELBURTONDETECTED",                 // 38
    "UNITLOST",                                 // 39
    "GENERALLEVELUP",                           // 40
    "VEHICLESTOLEN",                            // 41
    "BUILDINGSTOLEN",                           // 42
    "CASHSTOLEN",                               // 43
    "UPGRADECOMPLETE",                          // 44
    "BUILDINGBEINGSTOLEN",                      // 45
    "BUILDINGSABOTAGED",                        // 46
    "SUPERWEAPONLAUNCHED_OWN_GPS_SCRAMBLER",    // 47
    "SUPERWEAPONLAUNCHED_ALLY_GPS_SCRAMBLER",   // 48
    "SUPERWEAPONLAUNCHED_ENEMY_GPS_SCRAMBLER",  // 49
    "SUPERWEAPONLAUNCHED_OWN_SNEAK_ATTACK",     // 50
    "SUPERWEAPONLAUNCHED_ALLY_SNEAK_ATTACK",    // 51
    "SUPERWEAPONLAUNCHED_ENEMY_SNEAK_ATTACK",   // 52
];

/// Sentinel after EVA_COUNT residual.
#[cfg(test)]
pub const EVA_INVALID_SENTINEL_NAME: &str = "EVA_INVALID";

/// Lookup EvaMessage residual name index (case-insensitive).
#[cfg(test)]
pub fn eva_message_name_index(name: &str) -> Option<usize> {
    EVA_MESSAGE_NAME_LIST
        .iter()
        .position(|&n| n.eq_ignore_ascii_case(name))
}

// ---------------------------------------------------------------------------
// 5. Video residual peels (Video.ini names only — not full codec)
// ---------------------------------------------------------------------------

/// C++ `VideoBuffer::Type` residual count (`NUM_TYPES`).
#[cfg(test)]
pub const VIDEO_BUFFER_NUM_TYPES: u32 = 5;
/// VideoBuffer type residual ordered names (TYPE_UNKNOWN..TYPE_X1R5G5B5).
#[cfg(test)]
pub const VIDEO_BUFFER_TYPE_NAME_LIST: &[&str] = &[
    "TYPE_UNKNOWN",  // 0
    "TYPE_R8G8B8",   // 1
    "TYPE_X8R8G8B8", // 2
    "TYPE_R5G6B5",   // 3
    "TYPE_X1R5G5B5", // 4
];

/// Retail Video.ini residual entry (internal name + filename on disk).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoNameEntry {
    pub internal_name: &'static str,
    pub filename: &'static str,
}

/// Retail Video.ini residual name table (41 entries; names only).
#[cfg(test)]
pub const VIDEO_NAME_TABLE: &[VideoNameEntry] = &[
    VideoNameEntry {
        internal_name: "Sizzle",
        filename: "sizzle_review",
    },
    VideoNameEntry {
        internal_name: "Sizzle640",
        filename: "sizzle_review640",
    },
    VideoNameEntry {
        internal_name: "EALogoMovie",
        filename: "EA_LOGO",
    },
    VideoNameEntry {
        internal_name: "EALogoMovie640",
        filename: "EA_LOGO640",
    },
    VideoNameEntry {
        internal_name: "GeneralsChallengeBackground",
        filename: "GC_Background",
    },
    VideoNameEntry {
        internal_name: "VSSmall",
        filename: "VS_small",
    },
    VideoNameEntry {
        internal_name: "PortraitDrThraxLeft",
        filename: "Comp_ThraxGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitDrThraxRight",
        filename: "Comp_ThraxGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "PortraitAirGenLeft",
        filename: "Comp_AirGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitAirGenRight",
        filename: "Comp_AirGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "PortraitBossGenLeft",
        filename: "Comp_BossGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitBossGenRight",
        filename: "Comp_BossGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "PortraitDemolitionGenLeft",
        filename: "Comp_DemolGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitDemolitionGenRight",
        filename: "Comp_DemolGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "PortraitInfantryGenLeft",
        filename: "Comp_InfantryGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitInfantryGenRight",
        filename: "Comp_InfantryGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "PortraitLaserGenLeft",
        filename: "Comp_LaserGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitLaserGenRight",
        filename: "Comp_LaserGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "PortraitNukeGenLeft",
        filename: "Comp_NukeGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitNukeGenRight",
        filename: "Comp_NukeGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "PortraitTankGenLeft",
        filename: "Comp_TankGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitTankGenRight",
        filename: "Comp_TankGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "PortraitSuperGenLeft",
        filename: "Comp_SuperGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitSuperGenRight",
        filename: "Comp_SuperGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "PortraitStealthGenLeft",
        filename: "Comp_StealthGen_000",
    },
    VideoNameEntry {
        internal_name: "PortraitStealthGenRight",
        filename: "Comp_StealthGen_inv_000",
    },
    VideoNameEntry {
        internal_name: "MD_China01",
        filename: "MD_China01_0",
    },
    VideoNameEntry {
        internal_name: "MD_China02",
        filename: "MD_China02_0",
    },
    VideoNameEntry {
        internal_name: "MD_China03",
        filename: "MD_China03_0",
    },
    VideoNameEntry {
        internal_name: "MD_China04",
        filename: "MD_China04_0",
    },
    VideoNameEntry {
        internal_name: "MD_China05",
        filename: "MD_China05_0",
    },
    VideoNameEntry {
        internal_name: "MD_GLA01",
        filename: "MD_GLA01_0",
    },
    VideoNameEntry {
        internal_name: "MD_GLA02",
        filename: "MD_GLA02_0",
    },
    VideoNameEntry {
        internal_name: "MD_GLA03",
        filename: "MD_GLA03_0",
    },
    VideoNameEntry {
        internal_name: "MD_GLA04",
        filename: "MD_GLA04_0",
    },
    VideoNameEntry {
        internal_name: "MD_GLA05",
        filename: "MD_GLA05_0",
    },
    VideoNameEntry {
        internal_name: "MD_USA01",
        filename: "MD_USA01_0",
    },
    VideoNameEntry {
        internal_name: "MD_USA02",
        filename: "MD_USA02_0",
    },
    VideoNameEntry {
        internal_name: "MD_USA03",
        filename: "MD_USA03_0",
    },
    VideoNameEntry {
        internal_name: "MD_USA04",
        filename: "MD_USA04_0",
    },
    VideoNameEntry {
        internal_name: "MD_USA05",
        filename: "MD_USA05_0",
    },
];

/// Retail Video.ini residual entry count.
#[cfg(test)]
pub const VIDEO_NAME_TABLE_COUNT: usize = 41;

/// Lookup Video.ini residual by internal name (case-insensitive).
#[cfg(test)]
pub fn video_name_by_internal(name: &str) -> Option<&'static VideoNameEntry> {
    VIDEO_NAME_TABLE
        .iter()
        .find(|v| v.internal_name.eq_ignore_ascii_case(name))
}

// ---------------------------------------------------------------------------
// 6. Mission briefing residual peels (CampaignManager + Campaign.ini)
// ---------------------------------------------------------------------------

/// C++ `MAX_OBJECTIVE_LINES` residual.
#[cfg(test)]
pub const MAX_OBJECTIVE_LINES_RESIDUAL: usize = 5;
/// C++ `MAX_DISPLAYED_UNITS` residual.
#[cfg(test)]
pub const MAX_DISPLAYED_UNITS_RESIDUAL: usize = 3;
/// C++ `MAX_SUBTITLE_LINES` residual (military caption / briefing subtitle).
#[cfg(test)]
pub const MAX_SUBTITLE_LINES_RESIDUAL: usize = 4;
/// C++ CampaignManager::INVALID_MISSION_NUMBER residual.
#[cfg(test)]
pub const INVALID_MISSION_NUMBER_RESIDUAL: i32 = -1;
/// Retail SinglePlayerLoadScreen layout residual.
#[cfg(test)]
pub const SINGLE_PLAYER_LOAD_SCREEN_WND: &str = "Menus/SinglePlayerLoadScreen.wnd";
/// Retail military caption audio residual.
#[cfg(test)]
pub const MILITARY_SUBTITLES_TYPING_AUDIO: &str = "MilitarySubtitlesTyping";
/// Retail InGameUI.ini MilitaryCaptionPosition residual.
#[cfg(test)]
pub const MILITARY_CAPTION_POSITION: (i32, i32) = (10, 340);
/// Retail InGameUI.ini MilitaryCaptionTitleFont residual.
#[cfg(test)]
pub const MILITARY_CAPTION_TITLE_FONT: &str = "Courier New";
/// Retail InGameUI.ini MilitaryCaptionTitlePointSize residual.
#[cfg(test)]
pub const MILITARY_CAPTION_TITLE_POINT_SIZE: i32 = 12;
/// Retail InGameUI.ini MilitaryCaptionTitleBold residual.
#[cfg(test)]
pub const MILITARY_CAPTION_TITLE_BOLD: bool = true;
/// Retail InGameUI.ini MilitaryCaptionFont residual.
#[cfg(test)]
pub const MILITARY_CAPTION_FONT: &str = "Courier New";
/// Retail InGameUI.ini MilitaryCaptionPointSize residual.
#[cfg(test)]
pub const MILITARY_CAPTION_POINT_SIZE: i32 = 12;
/// Retail InGameUI.ini MilitaryCaptionBold residual.
#[cfg(test)]
pub const MILITARY_CAPTION_BOLD: bool = false;
/// Retail InGameUI.ini MilitaryCaptionRandomizeTyping residual.
#[cfg(test)]
pub const MILITARY_CAPTION_RANDOMIZE_TYPING: bool = true;
/// Retail InGameUI.ini MilitaryCaptionColor residual.
#[cfg(test)]
pub const MILITARY_CAPTION_COLOR: (u8, u8, u8, u8) = (255, 255, 255, 255);
/// Display coordinate residual baseline for military subtitle scale (800x600).
#[cfg(test)]
pub const MILITARY_CAPTION_BASE_DISPLAY_W: f32 = 800.0;
#[cfg(test)]
pub const MILITARY_CAPTION_BASE_DISPLAY_H: f32 = 600.0;

/// Mission briefing residual row (Campaign.ini mission part anchors).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissionBriefingInfo {
    pub campaign: &'static str,
    pub mission: &'static str,
    pub map: &'static str,
    pub intro_movie: &'static str,
    pub briefing_voice: Option<&'static str>,
    pub objective_line0: Option<&'static str>,
    pub unit_names0: Option<&'static str>,
    pub voice_length: Option<i32>,
}

/// Retail Campaign.ini mission briefing residual anchors.
#[cfg(test)]
pub const MISSION_BRIEFING_TABLE: &[MissionBriefingInfo] = &[
    MissionBriefingInfo {
        campaign: "TRAINING",
        mission: "Mission01",
        map: r"Maps\Training01\Training01.map",
        intro_movie: "TrainingCampaign",
        briefing_voice: Some("BriefingUSATraining"),
        objective_line0: Some("GUI:Objectives:"),
        unit_names0: Some("OBJECT:Ranger"),
        voice_length: Some(17),
    },
    MissionBriefingInfo {
        campaign: "USA",
        mission: "Mission01",
        map: r"Maps\MD_USA01\MD_USA01.map",
        intro_movie: "MD_USA01",
        briefing_voice: None,
        objective_line0: None,
        unit_names0: None,
        voice_length: None,
    },
    MissionBriefingInfo {
        campaign: "USA",
        mission: "Mission05",
        map: r"Maps\MD_USA05\MD_USA05.map",
        intro_movie: "MD_USA05",
        briefing_voice: None,
        objective_line0: None,
        unit_names0: None,
        voice_length: None,
    },
    MissionBriefingInfo {
        campaign: "GLA",
        mission: "Mission01",
        map: r"Maps\MD_GLA01\MD_GLA01.map",
        intro_movie: "MD_GLA01",
        briefing_voice: None,
        objective_line0: None,
        unit_names0: None,
        voice_length: None,
    },
    MissionBriefingInfo {
        campaign: "GLA",
        mission: "Mission05",
        map: r"Maps\MD_GLA05\MD_GLA05.map",
        intro_movie: "MD_GLA05",
        briefing_voice: None,
        objective_line0: None,
        unit_names0: None,
        voice_length: None,
    },
    MissionBriefingInfo {
        campaign: "China",
        mission: "Mission01",
        map: r"Maps\MD_CHI01\MD_CHI01.map",
        intro_movie: "MD_China01",
        briefing_voice: None,
        objective_line0: None,
        unit_names0: None,
        voice_length: None,
    },
    MissionBriefingInfo {
        campaign: "China",
        mission: "Mission05",
        map: r"Maps\MD_CHI05\MD_CHI05.map",
        intro_movie: "MD_China05",
        briefing_voice: None,
        objective_line0: None,
        unit_names0: None,
        voice_length: None,
    },
    MissionBriefingInfo {
        campaign: "CHALLENGE_0",
        mission: "Mission01",
        map: r"Maps\GC_ChemGeneral\GC_ChemGeneral.map",
        intro_movie: "GeneralsChallengeBackground",
        briefing_voice: None,
        objective_line0: None,
        unit_names0: None,
        voice_length: None,
    },
];

/// Campaign residual name list (main ZH campaigns + training).
#[cfg(test)]
pub const CAMPAIGN_NAME_LIST: &[&str] = &["TRAINING", "USA", "GLA", "China"];

/// Missions per main faction campaign residual (ZH MD 5 missions each).
#[cfg(test)]
pub const FACTION_CAMPAIGN_MISSION_COUNT: usize = 5;

/// Scale military caption position residual from 800×600 design space.
#[cfg(test)]
pub fn military_caption_scaled_position(display_w: f32, display_h: f32) -> (f32, f32) {
    let mx = display_w / MILITARY_CAPTION_BASE_DISPLAY_W;
    let my = display_h / MILITARY_CAPTION_BASE_DISPLAY_H;
    (
        MILITARY_CAPTION_POSITION.0 as f32 * mx,
        MILITARY_CAPTION_POSITION.1 as f32 * my,
    )
}

/// Lookup mission briefing residual by campaign + mission name.
#[cfg(test)]
pub fn mission_briefing(
    campaign: &str,
    mission: &str,
) -> Option<&'static MissionBriefingInfo> {
    MISSION_BRIEFING_TABLE.iter().find(|m| {
        m.campaign.eq_ignore_ascii_case(campaign) && m.mission.eq_ignore_ascii_case(mission)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_delay_applies_game_data_settings() {
        assert!({
            TOOLTIP_FONT_NAME == "Arial"
                && TOOLTIP_FONT_SIZE == 8
                && !TOOLTIP_FONT_IS_BOLD
                && !TOOLTIP_ANIMATE_BACKGROUND
                && TOOLTIP_FILL_TIME_MS == 250
                && TOOLTIP_DELAY_TIME_MS == 800
                && (TOOLTIP_WIDTH_PERCENT - 20.0).abs() < 1e-5
                && (TOOLTIP_WIDTH_FRACTION - 0.20).abs() < 1e-5
                && TOOLTIP_WORD_WRAP_PIXELS == 120
                && TOOLTIP_TEXT_COLOR == (220, 220, 220, 255)
                && TOOLTIP_HIGHLIGHT_COLOR == (255, 255, 0, 255)
                && TOOLTIP_SHADOW_COLOR == (0, 0, 0, 255)
                && TOOLTIP_BORDER_COLOR == (60, 60, 155, 255)
                && TOOLTIP_BACKGROUND_COLOR == (20, 20, 20, 255)
                && !TOOLTIP_USE_ALT_TEXT_COLOR
                && TOOLTIP_USE_ALT_BACK_COLOR
                && TOOLTIP_ADJUST_ALT_COLOR
                && tooltip_effective_delay_ms(TOOLTIP_DELAY_TIME_MS, -1) == 800
                && tooltip_effective_delay_ms(TOOLTIP_DELAY_TIME_MS, 0) == 0
                && tooltip_effective_delay_ms(TOOLTIP_DELAY_TIME_MS, 500) == 500
        });
    }

    #[test]
    fn help_box_checks_build_status_and_message_type() {
        assert!({
            HELP_BOX_LAYOUT_WND == "ControlBarPopupDescription.wnd"
                && HELP_BOX_STATIC_TEXT_NAME_ID == "ControlBarPopupDescription.wnd:StaticTextName"
                && HELP_BOX_STATIC_TEXT_COST_ID == "ControlBarPopupDescription.wnd:StaticTextCost"
                && HELP_BOX_STATIC_TEXT_DESCRIPTION_ID
                    == "ControlBarPopupDescription.wnd:StaticTextDescription"
                && HELP_BOX_MONEY_DISPLAY_ID == "ControlBar.wnd:MoneyDisplay"
                && HELP_BOX_POWER_WINDOW_ID == "ControlBar.wnd:PowerWindow"
                && HELP_BOX_GENERALS_EXP_ID == "ControlBar.wnd:GeneralsExp"
                && HelpBoxSubject::CommandButton as u8 == 0
                && HelpBoxSubject::GeneralsExp as u8 == 3
                && help_box_can_make_status_message(HelpBoxCanMakeStatus::Ok, false)
                    .is_none()
                && help_box_can_make_status_message(HelpBoxCanMakeStatus::NoMoney, false)
                    == Some(HELP_BOX_STATUS_NO_MONEY)
                && help_box_can_make_status_message(HelpBoxCanMakeStatus::QueueFull, false)
                    == Some(HELP_BOX_STATUS_QUEUE_FULL)
                && help_box_can_make_status_message(
                    HelpBoxCanMakeStatus::ParkingPlacesFull,
                    false,
                ) == Some(HELP_BOX_STATUS_PARKING_FULL)
                && help_box_can_make_status_message(
                    HelpBoxCanMakeStatus::MaxedOutForPlayer,
                    false,
                ) == Some(HELP_BOX_STATUS_MAXED_UNIT)
                && help_box_can_make_status_message(
                    HelpBoxCanMakeStatus::MaxedOutForPlayer,
                    true,
                ) == Some(HELP_BOX_STATUS_MAXED_STRUCTURE)
                && help_box_can_make_status_message(HelpBoxCanMakeStatus::NoPrereq, false)
                    .is_none()
                && can_make_type_to_help_box_status(0) == HelpBoxCanMakeStatus::Ok
                && can_make_type_to_help_box_status(2) == HelpBoxCanMakeStatus::NoMoney
                && can_make_type_to_help_box_status(4) == HelpBoxCanMakeStatus::QueueFull
                && can_make_type_to_help_box_status(5)
                    == HelpBoxCanMakeStatus::ParkingPlacesFull
                && can_make_type_to_help_box_status(6)
                    == HelpBoxCanMakeStatus::MaxedOutForPlayer
                && can_make_type_help_box_message(2, false)
                    == Some(HELP_BOX_STATUS_NO_MONEY)
                && can_make_type_help_box_message(6, false)
                    == Some(HELP_BOX_STATUS_MAXED_UNIT)
        });
    }

    #[test]
    fn message_timeout_and_motion_use_logic_frames() {
        assert!({
            MAX_UI_MESSAGES_RESIDUAL == 6
                && MESSAGE_COLOR1_RESIDUAL == (255, 255, 255, 255)
                && MESSAGE_COLOR2_RESIDUAL == (180, 180, 255, 255)
                && MESSAGE_POSITION == (10, 10)
                && MESSAGE_FONT == "Arial"
                && MESSAGE_POINT_SIZE == 10
                && MESSAGE_BOLD
                && MESSAGE_DELAY_MS_RESIDUAL == 75_000
                && MESSAGE_DELAY_MS_CTOR_DEFAULT == 5_000
                && message_timeout_frames_cpp(MESSAGE_DELAY_MS_RESIDUAL) == 2
                && message_timeout_frames_cpp(MESSAGE_DELAY_MS_CTOR_DEFAULT) == 0
                && POPUP_MESSAGE_LAYOUT_WND == "InGamePopupMessage.wnd"
                && POPUP_MESSAGE_COLOR == (255, 255, 255, 255)
                && FLOATING_TEXT_TIMEOUT_MS == 333
                && duration_ms_to_frames_ceil(FLOATING_TEXT_TIMEOUT_MS)
                    == FLOATING_TEXT_TIMEOUT_FRAMES
                && FLOATING_TEXT_TIMEOUT_FRAMES == 10
                && DEFAULT_FLOATING_TEXT_TIMEOUT_CTOR
                    == (LOGIC_FRAMES_PER_SECOND_RESIDUAL as u32) / 3
                && (velocity_secs_to_frames(FLOATING_TEXT_MOVE_UP_SPEED_SEC)
                    - FLOATING_TEXT_MOVE_UP_SPEED_FRAME)
                    .abs()
                    < 1e-5
                && (velocity_secs_to_frames(FLOATING_TEXT_VANISH_RATE_SEC)
                    - FLOATING_TEXT_VANISH_RATE_FRAME)
                    .abs()
                    < 1e-5
                && (MESSAGE_FADE_AMOUNT_SCALE - 0.01).abs() < 1e-6
        });
    }

    #[test]
    fn eva_messages_keep_original_indices() {
        assert!({
            EVA_COUNT_RESIDUAL == 53
                && EVA_MESSAGE_NAME_LIST.len() == EVA_COUNT_RESIDUAL
                && EVA_PRIORITY_DEFAULT == 1
                && EVA_FRAMES_BETWEEN_CHECKS_DEFAULT == 900
                && EVA_FRAMES_TO_EXPIRE_DEFAULT == 150
                && EVA_ENABLED_DEFAULT
                && EVA_TRIGGERED_ON_NOT == u32::MAX
                && EVA_NEXT_CHECK_NOW == 0
                && EVA_MESSAGE_NAME_LIST[0] == "LOWPOWER"
                && EVA_MESSAGE_NAME_LIST[1] == "INSUFFICIENTFUNDS"
                && EVA_MESSAGE_NAME_LIST[2] == "SUPERWEAPONDETECTED_OWN_PARTICLECANNON"
                && EVA_MESSAGE_NAME_LIST[11] == "SUPERWEAPONLAUNCHED_OWN_PARTICLECANNON"
                && EVA_MESSAGE_NAME_LIST[20] == "SUPERWEAPONREADY_OWN_PARTICLECANNON"
                && EVA_MESSAGE_NAME_LIST[29] == "BUILDINGLOST"
                && EVA_MESSAGE_NAME_LIST[39] == "UNITLOST"
                && EVA_MESSAGE_NAME_LIST[40] == "GENERALLEVELUP"
                && EVA_MESSAGE_NAME_LIST[46] == "BUILDINGSABOTAGED"
                && EVA_MESSAGE_NAME_LIST[47] == "SUPERWEAPONLAUNCHED_OWN_GPS_SCRAMBLER"
                && EVA_MESSAGE_NAME_LIST[50] == "SUPERWEAPONLAUNCHED_OWN_SNEAK_ATTACK"
                && EVA_MESSAGE_NAME_LIST[52] == "SUPERWEAPONLAUNCHED_ENEMY_SNEAK_ATTACK"
                && eva_message_name_index("LOWPOWER") == Some(0)
                && eva_message_name_index("unitlost") == Some(39)
                && eva_message_name_index("SUPERWEAPONLAUNCHED_OWN_SNEAK_ATTACK") == Some(50)
                && eva_message_name_index("not_an_eva").is_none()
                && EVA_INVALID_SENTINEL_NAME == "EVA_INVALID"
                && {
                    let mut names: Vec<&str> = EVA_MESSAGE_NAME_LIST.to_vec();
                    names.sort_unstable();
                    names.windows(2).all(|w| w[0] != w[1])
                }
                // 900 frames = 30s; 150 frames = 5s at 30 FPS residual.
                && EVA_FRAMES_BETWEEN_CHECKS_DEFAULT
                    == (30 * LOGIC_FRAMES_PER_SECOND_RESIDUAL) as u32
                && EVA_FRAMES_TO_EXPIRE_DEFAULT
                    == (5 * LOGIC_FRAMES_PER_SECOND_RESIDUAL) as u32
        });
    }

    #[test]
    fn video_lookup_preserves_authored_names() {
        assert!({
            VIDEO_BUFFER_NUM_TYPES == 5
                && VIDEO_BUFFER_TYPE_NAME_LIST.len() == 5
                && VIDEO_BUFFER_TYPE_NAME_LIST[0] == "TYPE_UNKNOWN"
                && VIDEO_BUFFER_TYPE_NAME_LIST[2] == "TYPE_X8R8G8B8"
                && VIDEO_BUFFER_TYPE_NAME_LIST[4] == "TYPE_X1R5G5B5"
                && VIDEO_NAME_TABLE.len() == VIDEO_NAME_TABLE_COUNT
                && VIDEO_NAME_TABLE_COUNT == 41
                && VIDEO_NAME_TABLE[0].internal_name == "Sizzle"
                && VIDEO_NAME_TABLE[0].filename == "sizzle_review"
                && VIDEO_NAME_TABLE[2].internal_name == "EALogoMovie"
                && VIDEO_NAME_TABLE[4].internal_name == "GeneralsChallengeBackground"
                && VIDEO_NAME_TABLE[4].filename == "GC_Background"
                && VIDEO_NAME_TABLE[26].internal_name == "MD_China01"
                && VIDEO_NAME_TABLE[31].internal_name == "MD_GLA01"
                && VIDEO_NAME_TABLE[36].internal_name == "MD_USA01"
                && VIDEO_NAME_TABLE[40].internal_name == "MD_USA05"
                && VIDEO_NAME_TABLE[40].filename == "MD_USA05_0"
                && video_name_by_internal("MD_USA01")
                    .map(|v| v.filename == "MD_USA01_0")
                    .unwrap_or(false)
                && video_name_by_internal("md_china05")
                    .map(|v| v.filename == "MD_China05_0")
                    .unwrap_or(false)
                && video_name_by_internal("GeneralsChallengeBackground")
                    .map(|v| v.filename == "GC_Background")
                    .unwrap_or(false)
                && video_name_by_internal("not_a_video").is_none()
                && {
                    let mut names: Vec<&str> = VIDEO_NAME_TABLE
                        .iter()
                        .map(|v| v.internal_name)
                        .collect();
                    names.sort_unstable();
                    names.windows(2).all(|w| w[0] != w[1])
                }
                // Campaign transition movie residual cluster contiguous residual.
                && VIDEO_NAME_TABLE
                    .iter()
                    .filter(|v| v.internal_name.starts_with("MD_"))
                    .count()
                    == 15
        });
    }

    #[test]
    fn mission_briefing_lookup_and_caption_layout() {
        assert!({
            MAX_OBJECTIVE_LINES_RESIDUAL == 5
                && MAX_DISPLAYED_UNITS_RESIDUAL == 3
                && MAX_SUBTITLE_LINES_RESIDUAL == 4
                && INVALID_MISSION_NUMBER_RESIDUAL == -1
                && SINGLE_PLAYER_LOAD_SCREEN_WND == "Menus/SinglePlayerLoadScreen.wnd"
                && MILITARY_SUBTITLES_TYPING_AUDIO == "MilitarySubtitlesTyping"
                && MILITARY_CAPTION_POSITION == (10, 340)
                && MILITARY_CAPTION_TITLE_FONT == "Courier New"
                && MILITARY_CAPTION_TITLE_POINT_SIZE == 12
                && MILITARY_CAPTION_TITLE_BOLD
                && MILITARY_CAPTION_FONT == "Courier New"
                && MILITARY_CAPTION_POINT_SIZE == 12
                && !MILITARY_CAPTION_BOLD
                && MILITARY_CAPTION_RANDOMIZE_TYPING
                && MILITARY_CAPTION_COLOR == (255, 255, 255, 255)
                && FACTION_CAMPAIGN_MISSION_COUNT == 5
                && CAMPAIGN_NAME_LIST.len() == 4
                && CAMPAIGN_NAME_LIST[0] == "TRAINING"
                && CAMPAIGN_NAME_LIST[1] == "USA"
                && CAMPAIGN_NAME_LIST[3] == "China"
                && {
                    let training = mission_briefing("TRAINING", "Mission01").unwrap();
                    training.map == r"Maps\Training01\Training01.map"
                        && training.intro_movie == "TrainingCampaign"
                        && training.briefing_voice == Some("BriefingUSATraining")
                        && training.objective_line0 == Some("GUI:Objectives:")
                        && training.unit_names0 == Some("OBJECT:Ranger")
                        && training.voice_length == Some(17)
                }
                && {
                    let usa1 = mission_briefing("USA", "Mission01").unwrap();
                    usa1.intro_movie == "MD_USA01"
                        && usa1.map == r"Maps\MD_USA01\MD_USA01.map"
                        && video_name_by_internal(usa1.intro_movie).is_some()
                }
                && {
                    let gla5 = mission_briefing("GLA", "Mission05").unwrap();
                    gla5.intro_movie == "MD_GLA05"
                }
                && {
                    let chi1 = mission_briefing("China", "Mission01").unwrap();
                    chi1.intro_movie == "MD_China01" && chi1.map == r"Maps\MD_CHI01\MD_CHI01.map"
                }
                && {
                    let ch0 = mission_briefing("CHALLENGE_0", "Mission01").unwrap();
                    ch0.intro_movie == "GeneralsChallengeBackground"
                        && video_name_by_internal(ch0.intro_movie)
                            .map(|v| v.filename == "GC_Background")
                            .unwrap_or(false)
                }
                && mission_briefing("USA", "Mission99").is_none()
                && {
                    let (x, y) = military_caption_scaled_position(800.0, 600.0);
                    (x - 10.0).abs() < 1e-5 && (y - 340.0).abs() < 1e-5
                }
                && {
                    let (x, y) = military_caption_scaled_position(1600.0, 1200.0);
                    (x - 20.0).abs() < 1e-5 && (y - 680.0).abs() < 1e-5
                }
        });
    }

}
