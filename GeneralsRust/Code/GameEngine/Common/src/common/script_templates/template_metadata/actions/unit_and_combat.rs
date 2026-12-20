//! C++ ScriptEngine::init unit and attack priority set action definitions.

use super::*;

pub(super) const DEFINITIONS: &[(usize, Definition)] = &[
    // 23: CREATE_OBJECT
    (
        23,
        Definition::new(
            "Unit_/Spawn/Spawn object.",
            &[
                ParameterType::ObjectType,
                ParameterType::Team,
                ParameterType::Coord3D,
                ParameterType::Angle,
            ],
            &[
                "Spawn object ",
                " in ",
                " at position (",
                "), rotated ",
                " .",
            ],
        ),
    ),
    // 38: MOVE_NAMED_UNIT_TO
    (
        38,
        Definition::new(
            "Unit_/Move/Move a specific unit to a location.",
            &[ParameterType::Unit, ParameterType::Waypoint],
            &["Move ", " to ", "."],
        ),
    ),
    // 39: NAMED_ATTACK_NAMED
    (
        39,
        Definition::new(
            "Unit_/Attack/Set unit to attack another unit.",
            &[ParameterType::Unit, ParameterType::Unit],
            &[" ", " begin attack on "],
        ),
    ),
    // 40: CREATE_NAMED_ON_TEAM_AT_WAYPOINT
    (
        40,
        Definition::new(
            "Unit_/Spawn/Spawn -- named unit on a team at a waypoint.",
            &[
                ParameterType::Unit,
                ParameterType::ObjectType,
                ParameterType::Team,
                ParameterType::Waypoint,
            ],
            &["Spawn ", " of type ", " on ", " at waypoint "],
        ),
    ),
    // 41: CREATE_UNNAMED_ON_TEAM_AT_WAYPOINT
    (
        41,
        Definition::new(
            "Unit_/Spawn/Spawn -- unnamed unit on a team at a waypoint.",
            &[
                ParameterType::ObjectType,
                ParameterType::Team,
                ParameterType::Waypoint,
            ],
            &["Spawn unit of type ", " on ", " at waypoint "],
        ),
    ),
    // 42: NAMED_APPLY_ATTACK_PRIORITY_SET
    (
        42,
        Definition::new(
            "AttackPrioritySet_/Apply/Unit/Apply unit's attack priority set.",
            &[ParameterType::Unit, ParameterType::AttackPrioritySet],
            &["Have ", " use ", "."],
        ),
    ),
    // 43: TEAM_APPLY_ATTACK_PRIORITY_SET
    (
        43,
        Definition::new(
            "AttackPrioritySet_/Apply/Team/Apply a team's attack priority set.",
            &[ParameterType::Team, ParameterType::AttackPrioritySet],
            &["Have ", " use ", "."],
        ),
    ),
    // 45: NAMED_SET_ATTITUDE
    (
        45,
        Definition::new(
            "Unit_/Mood/Set the general attitude of a specific unit.",
            &[ParameterType::Unit, ParameterType::AiMood],
            &[" ", " changes his attitude to "],
        ),
    ),
    // 47: NAMED_ATTACK_AREA
    (
        47,
        Definition::new(
            "Unit_/Attack/Set a specific unit to attack a specific trigger area.",
            &[ParameterType::Unit, ParameterType::TriggerArea],
            &[" ", " attacks anything in "],
        ),
    ),
    // 48: NAMED_ATTACK_TEAM
    (
        48,
        Definition::new(
            "Unit_/Attack/Set a specific unit to attack a team.",
            &[ParameterType::Unit, ParameterType::Team],
            &[" ", " attacks "],
        ),
    ),
    // 52: NAMED_ENTER_NAMED
    (
        52,
        Definition::new(
            "Unit_/Transport/Transport -- load unit into specific.",
            &[ParameterType::Unit, ParameterType::Unit],
            &[" ", " loads into "],
        ),
    ),
    // 54: NAMED_EXIT_ALL
    (
        54,
        Definition::new(
            "Unit_/Transport/Transport -- unload units from specific.",
            &[ParameterType::Unit],
            &[" ", " unloads."],
        ),
    ),
    // 56: NAMED_FOLLOW_WAYPOINTS
    (
        56,
        Definition::new(
            "Unit_/Move/Set a specific unit to follow a waypoint path.",
            &[ParameterType::Unit, ParameterType::WaypointPath],
            &[" ", " follows waypoints, beginning at "],
        ),
    ),
    // 57: NAMED_GUARD
    (
        57,
        Definition::new(
            "Unit_/Move/Set to guard.",
            &[ParameterType::Unit],
            &[" ", " begins guarding."],
        ),
    ),
    // 59: NAMED_HUNT
    (
        59,
        Definition::new(
            "Unit_/Hunt/Set a specific unit to hunt.",
            &[ParameterType::Unit],
            &[" ", " begins hunting."],
        ),
    ),
    // 70: NAMED_DAMAGE
    (
        70,
        Definition::new(
            "Unit_/Damage/Deal damage to a specific unit.",
            &[ParameterType::Unit, ParameterType::Int],
            &[" ", " takes ", " points of damage."],
        ),
    ),
    // 71: NAMED_DELETE
    (
        71,
        Definition::new(
            "Unit_/Damage or Remove/Delete a specific unit.",
            &[ParameterType::Unit],
            &[" ", " is removed from the world."],
        ),
    ),
    // 73: NAMED_KILL
    (
        73,
        Definition::new(
            "Unit_/Damage or Remove/Kill a specific unit.",
            &[ParameterType::Unit],
            &[" ", "is dealt a lethal amount of damage."],
        ),
    ),
    // 104: EXIT_SPECIFIC_BUILDING
    (
        104,
        Definition::new(
            "Unit_/Garrison/Empty a specific building.",
            &[ParameterType::Unit],
            &[" ", " empties."],
        ),
    ),
    // 107: NAMED_GARRISON_SPECIFIC_BUILDING
    (
        107,
        Definition::new(
            "Unit_/Garrison/Garrison a specific building with a specific unit.",
            &[ParameterType::Unit, ParameterType::Unit],
            &[" ", " garrison building "],
        ),
    ),
    // 108: NAMED_GARRISON_NEAREST_BUILDING
    (
        108,
        Definition::new(
            "Unit_/Garrison/Garrison a nearby building with a specific unit.",
            &[ParameterType::Unit],
            &[" ", " garrison a nearby building."],
        ),
    ),
    // 109: NAMED_EXIT_BUILDING
    (
        109,
        Definition::new(
            "Unit_/Garrison/Exit the building the unit is in.",
            &[ParameterType::Unit],
            &[" ", " leaves the building."],
        ),
    ),
    // 129: SET_ATTACK_PRIORITY_THING
    (
        129,
        Definition::new(
            "AttackPrioritySet_/Set/Modify a set's priority for a single unit type.",
            &[
                ParameterType::AttackPrioritySet,
                ParameterType::ObjectType,
                ParameterType::Int,
            ],
            &["For ", " set the priority of object type ", " to "],
        ),
    ),
    // 130: SET_ATTACK_PRIORITY_KIND_OF
    (
        130,
        Definition::new(
            "AttackPrioritySet_/Set/Modify a set's priorities for all of a kind.",
            &[
                ParameterType::AttackPrioritySet,
                ParameterType::KindOfParam,
                ParameterType::Int,
            ],
            &["For ", " set the priority of object type ", " to "],
        ),
    ),
    // 131: SET_DEFAULT_ATTACK_PRIORITY
    (
        131,
        Definition::new(
            "AttackPrioritySet_/Set/Specify the set's default priority.",
            &[ParameterType::AttackPrioritySet, ParameterType::Int],
            &["For ", " set the default priority to "],
        ),
    ),
    // 142: NAMED_SET_STOPPING_DISTANCE
    (
        142,
        Definition::new(
            "Unit_/Move/Set stopping distance for current locomotor.",
            &[ParameterType::Unit, ParameterType::Real],
            &["Set stopping distance for ", " to ", "."],
        ),
    ),
    // 158: NAMED_HIDE_SPECIAL_POWER_DISPLAY
    (
        158,
        Definition::new(
            "Unit_/ Special power countdown timer -- hide.",
            &[ParameterType::Unit],
            &["Hides special power countdowns for ", "."],
        ),
    ),
    // 159: NAMED_SHOW_SPECIAL_POWER_DISPLAY
    (
        159,
        Definition::new(
            "Unit_/ Special power countdown timer -- display.",
            &[ParameterType::Unit],
            &["Shows special power countdowns for ", "."],
        ),
    ),
    // 164: NAMED_STOP_SPECIAL_POWER_COUNTDOWN
    (
        164,
        Definition::new(
            "Unit_/ Special power countdown timer -- pause.",
            &[ParameterType::Unit, ParameterType::SpecialPower],
            &["Pause ", "'s ", " countdown."],
        ),
    ),
    // 165: NAMED_START_SPECIAL_POWER_COUNTDOWN
    (
        165,
        Definition::new(
            "Unit_/ Special power countdown timer -- resume.",
            &[ParameterType::Unit, ParameterType::SpecialPower],
            &["Resume ", "'s ", " countdown."],
        ),
    ),
    // 166: NAMED_SET_SPECIAL_POWER_COUNTDOWN
    (
        166,
        Definition::new(
            "Unit_/ Special power countdown timer -- set.",
            &[
                ParameterType::Unit,
                ParameterType::SpecialPower,
                ParameterType::Int,
            ],
            &["Set ", "'s ", " to ", " seconds."],
        ),
    ),
    // 167: NAMED_ADD_SPECIAL_POWER_COUNTDOWN
    (
        167,
        Definition::new(
            "Unit_/ Special power countdown timer -- add seconds.",
            &[
                ParameterType::Unit,
                ParameterType::SpecialPower,
                ParameterType::Int,
            ],
            &[" ", "'s ", " has ", " seconds added to it."],
        ),
    ),
    // 168: NAMED_FIRE_SPECIAL_POWER_AT_WAYPOINT
    (
        168,
        Definition::new(
            "Unit_/ Special power -- fire at location.",
            &[
                ParameterType::Unit,
                ParameterType::SpecialPower,
                ParameterType::Waypoint,
            ],
            &[" ", " fires ", " at ", "."],
        ),
    ),
    // 169: NAMED_FIRE_SPECIAL_POWER_AT_NAMED
    (
        169,
        Definition::new(
            "Unit_/ Special power -- fire at unit.",
            &[
                ParameterType::Unit,
                ParameterType::SpecialPower,
                ParameterType::Unit,
            ],
            &[" ", " fires ", " at ", "."],
        ),
    ),
    // 174: NAMED_STOP
    (
        174,
        Definition::new(
            "Unit_/ Set a specific unit to stop.",
            &[ParameterType::Unit],
            &[" ", " stops."],
        ),
    ),
    // 182: NAMED_FIRE_WEAPON_FOLLOWING_WAYPOINT_PATH
    (
        182,
        Definition::new(
            "Unit_/ Fire waypoint-weapon following waypoint path.",
            &[ParameterType::Unit, ParameterType::WaypointPath],
            &[
                " ",
                " fire waypoint-weapon following waypoints starting at ",
                ".",
            ],
        ),
    ),
    // 187: UNIT_EXECUTE_SEQUENTIAL_SCRIPT
    (
        187,
        Definition::new(
            "Unit_/ Set a specific unit to execute a script sequentially.",
            &[ParameterType::Unit, ParameterType::Script],
            &[" ", " executes ", " sequentially."],
        ),
    ),
    // 188: UNIT_EXECUTE_SEQUENTIAL_SCRIPT_LOOPING
    (
        188,
        Definition::new(
            "Unit_/ Set a specific unit to execute a looping sequential script.",
            &[
                ParameterType::Unit,
                ParameterType::Script,
                ParameterType::Int,
            ],
            &[" ", " executes ", " sequentially, ", " times. (0=forever)"],
        ),
    ),
    // 189: UNIT_STOP_SEQUENTIAL_SCRIPT
    (
        189,
        Definition::new(
            "Unit_/ Set a specific unit to stop executing a sequential script.",
            &[ParameterType::Unit],
            &[" ", " stops executing."],
        ),
    ),
    // 193: UNIT_GUARD_FOR_FRAMECOUNT
    (
        193,
        Definition::new(
            "Unit_/ Set to guard for some number of frames.",
            &[ParameterType::Unit, ParameterType::Int],
            &[" ", " guards for ", " frames."],
        ),
    ),
    // 194: UNIT_IDLE_FOR_FRAMECOUNT
    (
        194,
        Definition::new(
            "Unit_/ Set to idle for some number of frames.",
            &[ParameterType::Unit, ParameterType::Int],
            &[" ", " idles for ", " frames."],
        ),
    ),
    // 198: NAMED_USE_COMMANDBUTTON_ABILITY_ON_NAMED
    (
        198,
        Definition::new(
            "Unit_/ Use commandbutton ability on an object.",
            &[
                ParameterType::Unit,
                ParameterType::CommandbuttonAbility,
                ParameterType::Unit,
            ],
            &[" ", " use ", " on ", "."],
        ),
    ),
    // 199: NAMED_USE_COMMANDBUTTON_ABILITY_AT_WAYPOINT
    (
        199,
        Definition::new(
            "Unit_/ Use commandbutton ability at a waypoint.",
            &[
                ParameterType::Unit,
                ParameterType::CommandbuttonAbility,
                ParameterType::Waypoint,
            ],
            &[" ", " use ", " at ", "."],
        ),
    ),
    // 207: UNIT_DESTROY_ALL_CONTAINED
    (
        207,
        Definition::new(
            "Unit_/ Kill all units contained within a specific transport or structure.",
            &[ParameterType::Unit],
            &["All units inside ", " are killed."],
        ),
    ),
    // 212: WAREHOUSE_SET_VALUE
    (
        212,
        Definition::new(
            "Unit_/ Set cash value of Warehouse.",
            &[ParameterType::Unit, ParameterType::Int],
            &[
                "Warehouse named ",
                " is set to having ",
                " dollars worth of boxes. ",
            ],
        ),
    ),
    // 224: SET_CAVE_INDEX
    (
        224,
        Definition::new(
            "Unit_/ Set Cave connectivity index.",
            &[ParameterType::Unit, ParameterType::Int],
            &[
                "Cave named ",
                " is set to being connected to all caves of index ",
                ", but only if both Cave listings have no occupants. ",
            ],
        ),
    ),
    // 225: NAMED_SET_HELD
    (
        225,
        Definition::new(
            "Unit_/Move/Set unit to be held in place, ignoring Physics, Locomotors, etc.",
            &[ParameterType::Unit, ParameterType::Boolean],
            &["Set Held status for ", " to ", "."],
        ),
    ),
    // 226: NAMED_SET_TOPPLE_DIRECTION
    (
        226,
        Definition::new(
            "Unit_/ Set topple direction.",
            &[ParameterType::Unit, ParameterType::Coord3D],
            &[" ", " will topple towards ", " if destroyed."],
        ),
    ),
    // 227: UNIT_MOVE_TOWARDS_NEAREST_OBJECT_TYPE
    (
        227,
        Definition::new(
            "Unit_/ Move unit towards the nearest object of a specific type.",
            &[
                ParameterType::Unit,
                ParameterType::ObjectType,
                ParameterType::TriggerArea,
            ],
            &[" ", " will move towards the nearest ", " within "],
        ),
    ),
    // 231: NAMED_SET_REPULSOR
    (
        231,
        Definition::new(
            "Unit_/Internal/Repulsor/Set the REPULSOR flag of a specific unit.",
            &[ParameterType::Unit, ParameterType::Boolean],
            &[" ", " REPULSOR flag is "],
        ),
    ),
    // 240: NAMED_USE_COMMANDBUTTON_ABILITY
    (
        240,
        Definition::new(
            "Unit_/ Use commandbutton ability.",
            &[ParameterType::Unit, ParameterType::CommandbuttonAbility],
            &[" ", " use ", "."],
        ),
    ),
    // 282: NAMED_FOLLOW_WAYPOINTS_EXACT
    (
        282,
        Definition::new(
            "Unit_/Move/Set a specific unit to EXACTLY follow a waypoint path.",
            &[ParameterType::Unit, ParameterType::WaypointPath],
            &[" ", " EXACTLY follows waypoints, beginning at "],
        ),
    ),
    // 284: NAMED_SET_EMOTICON
    (
        284,
        Definition::new(
            "Unit_/ Set emoticon for duration (-1.0 permanent, otherwise duration in sec).",
            &[
                ParameterType::Unit,
                ParameterType::Emoticon,
                ParameterType::Real,
            ],
            &[" ", " use ", " emoticon for ", " seconds."],
        ),
    ),
    // 291: NAMED_SET_STEALTH_ENABLED
    (
        291,
        Definition::new(
            "Unit_/Status/Stealth set enabled or disabled.",
            &[ParameterType::Unit, ParameterType::Boolean],
            &["Set ", " stealth ability to ", "."],
        ),
    ),
    // 299: UNIT_AFFECT_OBJECT_PANEL_FLAGS
    (
        299,
        Definition::new(
            "Unit_/ Affect flags set on object panel.",
            &[
                ParameterType::Unit,
                ParameterType::ObjectPanelFlag,
                ParameterType::Boolean,
            ],
            &[" ", " changes the value of flag ", " to ", "."],
        ),
    ),
    // 303: NAMED_FACE_NAMED
    (
        303,
        Definition::new(
            "Unit_/ Set unit to face another unit.",
            &[ParameterType::Unit, ParameterType::Unit],
            &[" ", " begin facing "],
        ),
    ),
    // 304: NAMED_FACE_WAYPOINT
    (
        304,
        Definition::new(
            "Unit_/ Set unit to face a waypoint.",
            &[ParameterType::Unit, ParameterType::Waypoint],
            &[" ", " begin facing "],
        ),
    ),
    // 309: UNIT_SPAWN_NAMED_LOCATION_ORIENTATION
    (
        309,
        Definition::new(
            "Unit_/ Spawn -- named unit on a team at a position with an orientation.",
            &[
                ParameterType::Unit,
                ParameterType::ObjectType,
                ParameterType::Team,
                ParameterType::Coord3D,
                ParameterType::Angle,
            ],
            &[
                "Spawn ",
                " of type ",
                " on team ",
                " at position (",
                "), rotated ",
                " .",
            ],
        ),
    ),
    // 333: SET_TRAIN_HELD
    (
        333,
        Definition::new(
            "Unit/ Set a train to stay at a station. TRUE = stay. FALSE = go-ahead.",
            &[ParameterType::Unit, ParameterType::Boolean],
            &[" ", " sets its held status to "],
        ),
    ),
    // 334: NAMED_SET_EVAC_LEFT_OR_RIGHT
    (
        334,
        Definition::new(
            "Unit/ Set which side of a container (likely a train) you want the riders to exit on.",
            &[ParameterType::Unit, ParameterType::LeftOrRight],
            &[" ", " will exit its riders on its "],
        ),
    ),
    // 337: NAMED_USE_COMMANDBUTTON_ABILITY_USING_WAYPOINT_PATH
    (
        337,
        Definition::new(
            "Unit_/ Use commandbutton ability using a waypoint path.",
            &[
                ParameterType::Unit,
                ParameterType::CommandbuttonAbility,
                ParameterType::WaypointPath,
            ],
            &[" ", " use ", " to follow ", " path."],
        ),
    ),
    // 338: NAMED_SET_UNMANNED_STATUS
    (
        338,
        Definition::new(
            "Unit_/Status/Make unmanned.",
            &[ParameterType::Unit],
            &["Make ", " unmanned."],
        ),
    ),
    // 340: NAMED_SET_BOOBYTRAPPED
    (
        340,
        Definition::new(
            "Unit_/Status/Add boobytrap.",
            &[ParameterType::ObjectType, ParameterType::Unit],
            &["Add boobytrap of type ", " to ", "."],
        ),
    ),
];
