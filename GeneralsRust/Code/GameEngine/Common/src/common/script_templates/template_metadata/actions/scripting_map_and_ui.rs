//! C++ ScriptEngine::init scripting, map, user UI, radar, and internal/unused action definitions.

use super::*;

pub(super) const DEFINITIONS: &[(usize, Definition)] = &[
    // 0: DEBUG_MESSAGE_BOX
    (
        0,
        Definition::new(
            "Scripting_/Debug/Display message and pause",
            &[ParameterType::TextString],
            &["Show debug string and pause: "],
        ),
    ),
    // 1: SET_FLAG
    (
        1,
        Definition::new(
            "Scripting_/Flags/Set flag to value",
            &[ParameterType::Flag, ParameterType::Boolean],
            &["Set ", " to "],
        ),
    ),
    // 2: SET_COUNTER
    (
        2,
        Definition::new(
            "Scripting_/Counters/Set counter to a value",
            &[ParameterType::Counter, ParameterType::Int],
            &["Set ", " to "],
        ),
    ),
    // 5: NO_OP
    (
        5,
        Definition::new(
            "Scripting_/Debug/Null operation.",
            &[],
            &["Null operation. (Does nothing.)"],
        ),
    ),
    // 6: SET_TIMER
    (
        6,
        Definition::new(
            "Scripting_/Timer/Frame countdown timer -- set.",
            &[ParameterType::Counter, ParameterType::Int],
            &["Set timer ", " to expire in ", " frames."],
        ),
    ),
    // 8: ENABLE_SCRIPT
    (
        8,
        Definition::new(
            "Scripting_/Script/Enable Script.",
            &[ParameterType::Script],
            &["Enable ", "."],
        ),
    ),
    // 9: DISABLE_SCRIPT
    (
        9,
        Definition::new(
            "Scripting_/Script/Disable script.",
            &[ParameterType::Script],
            &["Disable ", "."],
        ),
    ),
    // 10: CALL_SUBROUTINE
    (
        10,
        Definition::new(
            "Scripting_/Script/Run subroutine script.",
            &[ParameterType::ScriptSubroutine],
            &["Run ", "."],
        ),
    ),
    // 15: INCREMENT_COUNTER
    (
        15,
        Definition::new(
            "Scripting_/Counters/Increment counter.",
            &[ParameterType::Int, ParameterType::Counter],
            &["Add ", " to counter "],
        ),
    ),
    // 16: DECREMENT_COUNTER
    (
        16,
        Definition::new(
            "Scripting_/Counters/Decrement counter.",
            &[ParameterType::Int, ParameterType::Counter],
            &["Subtract ", " from counter "],
        ),
    ),
    // 20: SET_MILLISECOND_TIMER
    (
        20,
        Definition::new(
            "Scripting_/Timer/Seconds countdown timer -- set.",
            &[ParameterType::Counter, ParameterType::Real],
            &["Set timer ", " to expire in ", " seconds."],
        ),
    ),
    // 76: DISPLAY_TEXT
    (
        76,
        Definition::new(
            "User_/String/Display a string.",
            &[ParameterType::LocalizedText],
            &["Displays ", " in the text log and message area."],
        ),
    ),
    // 77: CAMEO_FLASH
    (
        77,
        Definition::new(
            "User_/Flash/Flash a cameo for a specified amount of time.",
            &[ParameterType::CommandButton, ParameterType::Int],
            &[" ", " flashes for ", " seconds."],
        ),
    ),
    // 78: NAMED_FLASH
    (
        78,
        Definition::new(
            "User_/Flash/Flash a specific unit for a specified amount of time.",
            &[ParameterType::Unit, ParameterType::Int],
            &[" ", " flashes for ", " seconds."],
        ),
    ),
    // 79: TEAM_FLASH
    (
        79,
        Definition::new(
            "User_/Flash/Flash a team for a specified amount of time.",
            &[ParameterType::Team, ParameterType::Int],
            &[" ", " flashes for ", " seconds."],
        ),
    ),
    // 87: RADAR_CREATE_EVENT
    (
        87,
        Definition::new(
            "Radar_/Create Event/Create a radar event at a specified location.",
            &[ParameterType::Coord3D, ParameterType::RadarEventType],
            &["A radar event occurs at ", " of type "],
        ),
    ),
    // 88: RADAR_DISABLE
    (
        88,
        Definition::new(
            "Radar_/Control/Disable the radar.",
            &[],
            &["The radar is disabled."],
        ),
    ),
    // 89: RADAR_ENABLE
    (
        89,
        Definition::new(
            "Radar_/Control/Enable the radar.",
            &[],
            &["The radar is enabled."],
        ),
    ),
    // 90: MAP_REVEAL_AT_WAYPOINT
    (
        90,
        Definition::new(
            "Map_/Shroud or Reveal/Reveal map at waypoint -- fog.",
            &[
                ParameterType::Waypoint,
                ParameterType::Real,
                ParameterType::Side,
            ],
            &[
                "The map is revealed at ",
                " with a radius of ",
                " feet for ",
                ".",
            ],
        ),
    ),
    // 94: DISABLE_INPUT
    (
        94,
        Definition::new(
            "User_/Input/User input -- disable.",
            &[],
            &["Disable mouse and keyboard input."],
        ),
    ),
    // 95: ENABLE_INPUT
    (
        95,
        Definition::new(
            "User_/Input/User input -- enable.",
            &[],
            &["Enable mouse and keyboard input."],
        ),
    ),
    // 100: SET_TREE_SWAY
    (
        100,
        Definition::new(
            "Map_/Environment/Set wind sway amount and direction.",
            &[
                ParameterType::Angle,
                ParameterType::Angle,
                ParameterType::Angle,
                ParameterType::Int,
                ParameterType::Real,
            ],
            &[
                "Set wind direction to ",
                ", amount to sway ",
                ", amount to lean with the wind ",
                ", frames to take to sway once ",
                ", randomness ",
                "(0=lock step, 1=large random variation).",
            ],
        ),
    ),
    // 101: DEBUG_STRING
    (
        101,
        Definition::new(
            "Scripting_/Debug/Display string",
            &[ParameterType::TextString],
            &["Show debug string without pausing: "],
        ),
    ),
    // 102: MAP_REVEAL_ALL
    (
        102,
        Definition::new(
            "Map_/Shroud or Reveal/Reveal the entire map for a player.",
            &[ParameterType::Side],
            &["The world is revealed for ", "."],
        ),
    ),
    // 137: FREEZE_TIME
    (
        137,
        Definition::new("Scripting_/Time/Freeze time.", &[], &["Freeze time."]),
    ),
    // 138: UNFREEZE_TIME
    (
        138,
        Definition::new("Scripting_/Time/Unfreeze time.", &[], &["Unfreeze time."]),
    ),
    // 139: SHOW_MILITARY_CAPTION
    (
        139,
        Definition::new(
            "Scripting_/Briefing/Show military briefing caption.",
            &[ParameterType::TextString, ParameterType::Int],
            &["Show military briefing ", " for ", " milliseconds."],
        ),
    ),
    // 143: SET_FPS_LIMIT
    (
        143,
        Definition::new(
            "Scripting_/ Set max frames per second.",
            &[ParameterType::Int],
            &["Set max FPS to ", ".  (0 sets to default.)"],
        ),
    ),
    // 145: MAP_SHROUD_AT_WAYPOINT
    (
        145,
        Definition::new(
            "Map_/Shroud or Reveal/Shroud map at waypoint -- add fog.",
            &[
                ParameterType::Waypoint,
                ParameterType::Real,
                ParameterType::Side,
            ],
            &[
                "The map is shrouded at ",
                " with a radius of ",
                " feet for ",
                ".",
            ],
        ),
    ),
    // 146: MAP_SHROUD_ALL
    (
        146,
        Definition::new(
            "Map_/Shroud or Reveal/Shroud the entire map for a player.",
            &[ParameterType::Side],
            &["The world is shrouded for ", "."],
        ),
    ),
    // 147: SET_RANDOM_TIMER
    (
        147,
        Definition::new(
            "Scripting_/Timer/Frame countdown timer -- set random.",
            &[
                ParameterType::Counter,
                ParameterType::Int,
                ParameterType::Int,
            ],
            &["Set timer ", " to expire between ", " and ", " frames."],
        ),
    ),
    // 148: SET_RANDOM_MSEC_TIMER
    (
        148,
        Definition::new(
            "Scripting_/Timer/Seconds countdown timer -- set random.",
            &[
                ParameterType::Counter,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &["Set timer ", " to expire between ", " and ", " seconds."],
        ),
    ),
    // 149: STOP_TIMER
    (
        149,
        Definition::new(
            "Scripting_/Timer/Timer -- stop.",
            &[ParameterType::Counter],
            &["Stop timer "],
        ),
    ),
    // 150: RESTART_TIMER
    (
        150,
        Definition::new(
            "Scripting_/Timer/Timer -- restart stopped.",
            &[ParameterType::Counter],
            &["Restart timer "],
        ),
    ),
    // 151: ADD_TO_MSEC_TIMER
    (
        151,
        Definition::new(
            "Scripting_/Timer/Seconds countdown timer -- add seconds.",
            &[ParameterType::Real, ParameterType::Counter],
            &["Add ", " seconds to timer ", " ."],
        ),
    ),
    // 152: SUB_FROM_MSEC_TIMER
    (
        152,
        Definition::new(
            "Scripting_/Timer/Seconds countdown timer -- subtract seconds.",
            &[ParameterType::Real, ParameterType::Counter],
            &["Subtract ", " seconds from timer ", " ."],
        ),
    ),
    // 156: DISABLE_SPECIAL_POWER_DISPLAY
    (
        156,
        Definition::new(
            "Scripting_/ Special power countdown display -- disable.",
            &[],
            &["Disables special power countdown display."],
        ),
    ),
    // 157: ENABLE_SPECIAL_POWER_DISPLAY
    (
        157,
        Definition::new(
            "Scripting_/ Special power countdown display -- enable.",
            &[],
            &["Enables special power countdown display."],
        ),
    ),
    // 160: DISPLAY_COUNTDOWN_TIMER
    (
        160,
        Definition::new(
            "Scripting_/ Timer -- display an individual timer to the user.",
            &[ParameterType::Counter, ParameterType::LocalizedText],
            &["Show ", " with text "],
        ),
    ),
    // 161: HIDE_COUNTDOWN_TIMER
    (
        161,
        Definition::new(
            "Scripting_/ Timer -- hides an individual timer from the user.",
            &[ParameterType::Counter],
            &["Hide "],
        ),
    ),
    // 162: ENABLE_COUNTDOWN_TIMER_DISPLAY
    (
        162,
        Definition::new(
            "Scripting_/ Timer -- display all timers to the user.",
            &[],
            &["Enables timer display."],
        ),
    ),
    // 163: DISABLE_COUNTDOWN_TIMER_DISPLAY
    (
        163,
        Definition::new(
            "Scripting_/ Timer -- hide all timers from the user.",
            &[],
            &["Disables timer display."],
        ),
    ),
    // 170: REFRESH_RADAR
    (
        170,
        Definition::new(
            "Scripting_/ Refresh radar terrain.",
            &[],
            &["Refresh radar terrain."],
        ),
    ),
    // 197: WATER_CHANGE_HEIGHT
    (
        197,
        Definition::new(
            "Map_/ Adjust water height to a new level",
            &[ParameterType::TriggerArea, ParameterType::Real],
            &[" ", " changes altitude to "],
        ),
    ),
    // 200: WATER_CHANGE_HEIGHT_OVER_TIME
    (
        200,
        Definition::new(
            "Map_/ Adjust water height to a new level with damage over time",
            &[
                ParameterType::TriggerArea,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                " ",
                " changes altitude to ",
                " in ",
                " seconds doing ",
                " dam_/sec.",
            ],
        ),
    ),
    // 201: MAP_SWITCH_BORDER
    (
        201,
        Definition::new(
            "Map_/ Change the active boundary.",
            &[ParameterType::Boundary],
            &[" ", " becomes the active border."],
        ),
    ),
    // 205: OBJECT_FORCE_SELECT
    (
        205,
        Definition::new(
            "Scripting_/ Select the first object type on a team.",
            &[
                ParameterType::Team,
                ParameterType::ObjectType,
                ParameterType::Boolean,
                ParameterType::Dialog,
            ],
            &[" ", " 's first ", ", centers in view (", ") while playing "],
        ),
    ),
    // 208: RADAR_FORCE_ENABLE
    (
        208,
        Definition::new(
            "Radar_/ Force enable the radar.",
            &[],
            &["The radar is now forced to be enabled."],
        ),
    ),
    // 209: RADAR_REVERT_TO_NORMAL
    (
        209,
        Definition::new(
            "Radar_/ Revert radar to normal behavior.",
            &[],
            &["The radar is now reverting to its normal behavior."],
        ),
    ),
    // 211: TECHTREE_MODIFY_BUILDABILITY_OBJECT
    (
        211,
        Definition::new(
            "Map_/ Adjust the tech tree for a specific object type.",
            &[ParameterType::ObjectType, ParameterType::Buildable],
            &[" ", " becomes "],
        ),
    ),
    // 213: OBJECT_CREATE_RADAR_EVENT
    (
        213,
        Definition::new(
            "Radar_/Create Event/Create  a radar event at a specific object.",
            &[ParameterType::Unit, ParameterType::RadarEventType],
            &["A radar event occurs at ", " of type "],
        ),
    ),
    // 214: TEAM_CREATE_RADAR_EVENT
    (
        214,
        Definition::new(
            "Radar_/Create Event/Create  a radar event at a specific team.",
            &[ParameterType::Team, ParameterType::RadarEventType],
            &["A radar event occurs at ", " of type "],
        ),
    ),
    // 215: DISPLAY_CINEMATIC_TEXT
    (
        215,
        Definition::new(
            "User_/String/Display a cinematic string.",
            &[
                ParameterType::LocalizedText,
                ParameterType::FontName,
                ParameterType::Int,
            ],
            &[
                "Displays ",
                " with font type ",
                " in the bottom letterbox for ",
                " seconds.",
            ],
        ),
    ),
    // 216: DEBUG_CRASH_BOX
    (
        216,
        Definition::new(
            "{INTERNAL}_/Debug/Display a crash box (debug/internal builds only).",
            &[ParameterType::TextString],
            &["Display a crash box with the text: "],
        ),
    ),
    // 223: INGAME_POPUP_MESSAGE
    (
        223,
        Definition::new(
            "User_/String/Display Popup Message Box.",
            &[
                ParameterType::LocalizedText,
                ParameterType::Int,
                ParameterType::Int,
                ParameterType::Int,
                ParameterType::Boolean,
            ],
            &[
                "Displays ",
                " at ",
                " percent of the screen Width ",
                " percent of the screen Height and a width of ",
                " pixels and pauses the game (",
                " )",
            ],
        ),
    ),
    // 229: MAP_REVEAL_ALL_PERM
    (
        229,
        Definition::new(
            "Map_/Shroud or Reveal/Reveal the entire map permanently for a player.",
            &[ParameterType::Side],
            &["The world is revealed permanently for ", "."],
        ),
    ),
    // 230: MAP_REVEAL_ALL_UNDO_PERM
    (
        230,
        Definition::new(
            "Map_/Shroud or Reveal/Un-Reveal the entire map permanently for a player.",
            &[ParameterType::Side],
            &[
                "Undo the permanent reveal for ",
                ".  This will mess things up badly if called when there has been no permanent reveal.",
            ],
        ),
    ),
    // 236: DISPLAY_COUNTER
    (
        236,
        Definition::new(
            "Scripting_/ Counter -- display an individual counter to the user.",
            &[ParameterType::Counter, ParameterType::LocalizedText],
            &["Show ", " with text "],
        ),
    ),
    // 237: HIDE_COUNTER
    (
        237,
        Definition::new(
            "Scripting_/ Counter -- hides an individual counter from the user.",
            &[ParameterType::Counter],
            &["Hide "],
        ),
    ),
    // 242: NAMED_FLASH_WHITE
    (
        242,
        Definition::new(
            "User_/Flash/Flash a specific unit white for a specified amount of time.",
            &[ParameterType::Unit, ParameterType::Int],
            &[" ", " flashes white for ", " seconds."],
        ),
    ),
    // 243: TEAM_FLASH_WHITE
    (
        243,
        Definition::new(
            "User_/Flash/Flash a team white for a specified amount of time.",
            &[ParameterType::Team, ParameterType::Int],
            &[" ", " flashes white for ", " seconds."],
        ),
    ),
    // 246: IDLE_ALL_UNITS
    (
        246,
        Definition::new(
            "Scripting_/Idle or Restart/Idle all units for all players.",
            &[],
            &["Idle all units for all players."],
        ),
    ),
    // 247: RESUME_SUPPLY_TRUCKING
    (
        247,
        Definition::new(
            "Scripting_/Idle or Restart/All idle Supply Trucks attempt to resume supply routes.",
            &[],
            &["All idle Supply Trucks attempt to resume supply routes."],
        ),
    ),
    // 248: NAMED_CUSTOM_COLOR
    (
        248,
        Definition::new(
            "User_/Flash/Set a specific unit to use a special indicator color.",
            &[ParameterType::Unit, ParameterType::Color],
            &[" ", " uses the color ", " ."],
        ),
    ),
    // 252: unused
    (
        252,
        Definition::new("UNUSED/(placeholder)/placeholder", &[], &[]),
    ),
    // 275: PLAYER_SET_RANKLEVELLIMIT
    (
        275,
        Definition::new(
            "Map_/Experience/Set Rank Level Limit for current Map.",
            &[ParameterType::Int],
            &["The current map is given a Rank Level Limit of ", "."],
        ),
    ),
    // 287: OBJECTLIST_ADDOBJECTTYPE
    (
        287,
        Definition::new(
            "Scripting_/ Object Type List -- Add Object Type.",
            &[ParameterType::ObjectTypeList, ParameterType::ObjectType],
            &[" ", " : add "],
        ),
    ),
    // 288: OBJECTLIST_REMOVEOBJECTTYPE
    (
        288,
        Definition::new(
            "Scripting_/ Object Type List -- Remove Object Type.",
            &[ParameterType::ObjectTypeList, ParameterType::ObjectType],
            &[" ", " : remove "],
        ),
    ),
    // 289: MAP_REVEAL_PERMANENTLY_AT_WAYPOINT
    (
        289,
        Definition::new(
            "Map_/ Reveal map at waypoint -- permanently.",
            &[
                ParameterType::Waypoint,
                ParameterType::Real,
                ParameterType::Side,
                ParameterType::Revealname,
            ],
            &[
                "The map is permanently revealed at ",
                " with a radius of ",
                " for ",
                ". (Afterwards referred to as ",
                ").",
            ],
        ),
    ),
    // 290: MAP_UNDO_REVEAL_PERMANENTLY_AT_WAYPOINT
    (
        290,
        Definition::new(
            "Map_/ Reveal map at waypoint -- undo permanently.",
            &[ParameterType::Revealname],
            &[" ", " is undone."],
        ),
    ),
    // 293: EVA_SET_ENABLED_DISABLED
    (
        293,
        Definition::new(
            "Scripting_/ Enable or Disable EVA.",
            &[ParameterType::Boolean],
            &["Set EVA to be enabled ", " (False to disable.)"],
        ),
    ),
    // 294: OPTIONS_SET_OCCLUSION_MODE
    (
        294,
        Definition::new(
            "Scripting_/ Enable or Disable Occlusion (Drawing Behind Buildings).",
            &[ParameterType::Boolean],
            &["Set Occlusion to be enabled ", " (False to disable.)"],
        ),
    ),
    // 296: OPTIONS_SET_DRAWICON_UI_MODE
    (
        296,
        Definition::new(
            "Scripting_/ Enable or Disable Draw-icon UI.",
            &[ParameterType::Boolean],
            &["Set Draw-icon UI to be enabled ", " (False to disable.)"],
        ),
    ),
    // 297: OPTIONS_SET_PARTICLE_CAP_MODE
    (
        297,
        Definition::new(
            "Scripting_/ Enable or Disable Particle Cap.",
            &[ParameterType::Boolean],
            &["Set Particle Cap to be enabled ", " (False to disable.)"],
        ),
    ),
    // 302: SCRIPTING_OVERRIDE_HULK_LIFETIME
    (
        302,
        Definition::new(
            "Scripting_/ Hulk set override lifetime.",
            &[ParameterType::Real],
            &[
                "Override hulk lifetime to ",
                " seconds. Negative value reverts to normal behavior.",
            ],
        ),
    ),
    // 307: COMMANDBAR_REMOVE_BUTTON_OBJECTTYPE
    (
        307,
        Definition::new(
            "Scripting_/ Remove a command button from an object type.",
            &[ParameterType::CommandButton, ParameterType::ObjectType],
            &[" ", " is removed from all objects of type ", "."],
        ),
    ),
    // 308: COMMANDBAR_ADD_BUTTON_OBJECTTYPE_SLOT
    (
        308,
        Definition::new(
            "Scripting_/ Add a command button to an object type.",
            &[
                ParameterType::CommandButton,
                ParameterType::ObjectType,
                ParameterType::Int,
            ],
            &[
                " ",
                " is added to all objects of type ",
                " in slot number ",
                " (1-12).",
            ],
        ),
    ),
    // 317: DISABLE_BORDER_SHROUD
    (
        317,
        Definition::new(
            "Map_/Shroud or Reveal/Border Shroud is turned off.",
            &[],
            &["Shroud off the map edges is turned off."],
        ),
    ),
    // 318: ENABLE_BORDER_SHROUD
    (
        318,
        Definition::new(
            "Map_/Shroud or Reveal/Border Shroud is turned on.",
            &[],
            &["Shroud off the map edges is turned on."],
        ),
    ),
    // 319: OBJECT_ALLOW_BONUSES
    (
        319,
        Definition::new(
            "Map_/ Adjust Object Bonuses based on difficulty.",
            &[ParameterType::Boolean],
            &[
                "Enable Object Bonuses based on difficulty ",
                " (true to enable, false to disable).",
            ],
        ),
    ),
    // 323: QUICKVICTORY
    (
        323,
        Definition::new(
            "User_/ Announce quick win",
            &[],
            &["End game in victory immediately."],
        ),
    ),
    // 324: SET_INFANTRY_LIGHTING_OVERRIDE
    (
        324,
        Definition::new(
            "Map_/Environment/Infantry Lighting - Set.",
            &[ParameterType::Real],
            &[
                "Set lighting percent on infantry to ",
                " (0.0==min, 1.0==normal day, 2.0==max (which is normal night).)",
            ],
        ),
    ),
    // 325: RESET_INFANTRY_LIGHTING_OVERRIDE
    (
        325,
        Definition::new(
            "Map_/Environment/Infantry Lighting - Reset.",
            &[],
            &[
                "Reset infantry lighting to the normal setting. 1.0 for the two day states, 2.0 for the two night states. (Look in GamesData.ini)",
            ],
        ),
    ),
    // 327: RESIZE_VIEW_GUARDBAND
    (
        327,
        Definition::new(
            "Map_/ Resize view guardband.",
            &[ParameterType::Real, ParameterType::Real],
            &[
                "Allow bigger objects to be perceived as onscreen near the edge (",
                ",",
                ") Width then height, in world units.",
            ],
        ),
    ),
    // 328: DELETE_ALL_UNMANNED
    (
        328,
        Definition::new(
            "Scripting_/ Delete all unmanned (sniped) vehicles.",
            &[],
            &["Delete all unmanned (sniped) vehicles."],
        ),
    ),
    // 329: CHOOSE_VICTIM_ALWAYS_USES_NORMAL
    (
        329,
        Definition::new(
            "Map_/ Force ChooseVictim to ignore game difficulty and always use Normal setting.",
            &[ParameterType::Boolean],
            &[
                "Force ChooseVictim to ignore game difficulty and always use Normal setting ",
                " (true to enable, false to disable).",
            ],
        ),
    ),
    // 342: SHOW_WEATHER
    (
        342,
        Definition::new(
            "Map/Environment/Show Weather.",
            &[ParameterType::Boolean],
            &["Show Weather = "],
        ),
    ),
];
