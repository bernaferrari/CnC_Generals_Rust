//! C++ ScriptEngine::init team action definitions.

use super::*;

pub(super) const DEFINITIONS: &[(usize, Definition)] = &[
    // 12: DAMAGE_MEMBERS_OF_TEAM
    (
        12,
        Definition::new(
            "Team_/Damage/Damage the members of a team.",
            &[ParameterType::Team, ParameterType::Real],
            &["Damage ", ", amount=", " (-1==kill)."],
        ),
    ),
    // 13: MOVE_TEAM_TO
    (
        13,
        Definition::new(
            "Team_/Move/Set to move to a location.",
            &[ParameterType::Team, ParameterType::Waypoint],
            &["Move ", " to ", "."],
        ),
    ),
    // 33: TEAM_ATTACK_TEAM
    (
        33,
        Definition::new(
            "Team_/Attack/Set to attack -- another team.",
            &[ParameterType::Team, ParameterType::Team],
            &[" ", " begin attack on "],
        ),
    ),
    // 34: CREATE_REINFORCEMENT_TEAM
    (
        34,
        Definition::new(
            "Team_/ Spawn a reinforcement team.",
            &[ParameterType::Team, ParameterType::Waypoint],
            &["Spawn an instance of ", " at ", "."],
        ),
    ),
    // 36: TEAM_FOLLOW_WAYPOINTS
    (
        36,
        Definition::new(
            "Team_/Move/Set to follow a waypoint path.",
            &[
                ParameterType::Team,
                ParameterType::WaypointPath,
                ParameterType::Boolean,
            ],
            &["Have ", " follow ", " , as a team is "],
        ),
    ),
    // 37: TEAM_SET_STATE
    (
        37,
        Definition::new(
            "Team_/Misc/Team custom state - set state.",
            &[ParameterType::Team, ParameterType::TeamState],
            &["Set ", " to ", "."],
        ),
    ),
    // 46: TEAM_SET_ATTITUDE
    (
        46,
        Definition::new(
            "Team_/Mood/Set the general attitude of a team.",
            &[ParameterType::Team, ParameterType::AiMood],
            &[" ", " change their attitude to "],
        ),
    ),
    // 49: TEAM_ATTACK_AREA
    (
        49,
        Definition::new(
            "Team_/Attack/Set to attack -- trigger area.",
            &[ParameterType::Team, ParameterType::TriggerArea],
            &[" ", " attack anything in "],
        ),
    ),
    // 50: TEAM_ATTACK_NAMED
    (
        50,
        Definition::new(
            "Team_/Attack/Set to attack -- specific unit.",
            &[ParameterType::Team, ParameterType::Unit],
            &[" ", " attacks "],
        ),
    ),
    // 51: TEAM_LOAD_TRANSPORTS
    (
        51,
        Definition::new(
            "Team_/Transport/Transport -- automatically load.",
            &[ParameterType::Team],
            &[" ", " load into transports."],
        ),
    ),
    // 53: TEAM_ENTER_NAMED
    (
        53,
        Definition::new(
            "Team_/Transport/Transport -- load team into specific.",
            &[ParameterType::Team, ParameterType::Unit],
            &[" ", " attempt to load into "],
        ),
    ),
    // 55: TEAM_EXIT_ALL
    (
        55,
        Definition::new(
            "Team_/Transport/Transport -- unload team from all.",
            &[ParameterType::Team],
            &[" ", " unload."],
        ),
    ),
    // 58: TEAM_GUARD
    (
        58,
        Definition::new(
            "Team_/Guard/Set to guard -- current location.",
            &[ParameterType::Team],
            &[" ", " begins guarding."],
        ),
    ),
    // 60: TEAM_HUNT
    (
        60,
        Definition::new(
            "Team_/Hunt/Set to hunt.",
            &[ParameterType::Team],
            &[" ", " begins hunting."],
        ),
    ),
    // 69: BUILD_TEAM
    (
        69,
        Definition::new(
            "Team_/AI/Start building a team.",
            &[ParameterType::Team],
            &["Start building team "],
        ),
    ),
    // 72: TEAM_DELETE
    (
        72,
        Definition::new(
            "Team_/Damage or Remove/Delete a team.",
            &[ParameterType::Team],
            &[" ", " is removed from the world."],
        ),
    ),
    // 74: TEAM_KILL
    (
        74,
        Definition::new(
            "Team_/Damage or Remove/Kill an entire team.",
            &[ParameterType::Team],
            &[" ", " is dealt a lethal amount of damage."],
        ),
    ),
    // 91: TEAM_AVAILABLE_FOR_RECRUITMENT
    (
        91,
        Definition::new(
            "Team_/AI/Set whether members of a team can be recruited into another team.",
            &[ParameterType::Team, ParameterType::Boolean],
            &[" ", " sets their willingness to join teams to "],
        ),
    ),
    // 92: TEAM_COLLECT_NEARBY_FOR_TEAM
    (
        92,
        Definition::new(
            "Team_/AI/Set to collect nearby units.",
            &[ParameterType::Team],
            &[" ", " attempts to collect nearby units for a team."],
        ),
    ),
    // 93: TEAM_MERGE_INTO_TEAM
    (
        93,
        Definition::new(
            "Team_/Merge/Merge a team into another team.",
            &[ParameterType::Team, ParameterType::Team],
            &[" ", " merges onto "],
        ),
    ),
    // 103: TEAM_GARRISON_SPECIFIC_BUILDING
    (
        103,
        Definition::new(
            "Team_/Garrison/Garrison a specific building with a team.",
            &[ParameterType::Team, ParameterType::Unit],
            &[" ", " enters into building named "],
        ),
    ),
    // 105: TEAM_GARRISON_NEAREST_BUILDING
    (
        105,
        Definition::new(
            "Team_/Garrison/Garrison a nearby building with a team.",
            &[ParameterType::Team],
            &[" ", " garrison a nearby building."],
        ),
    ),
    // 106: TEAM_EXIT_ALL_BUILDINGS
    (
        106,
        Definition::new(
            "Team_/Garrison/Exit all buildings a team is in.",
            &[ParameterType::Team],
            &[" ", " exits all buildings."],
        ),
    ),
    // 112: TEAM_WANDER
    (
        112,
        Definition::new(
            "Team_/Move/Set to follow a waypoint path -- wander.",
            &[ParameterType::Team, ParameterType::WaypointPath],
            &["Have ", " wander along "],
        ),
    ),
    // 113: TEAM_PANIC
    (
        113,
        Definition::new(
            "Team_/Move/Set to follow a waypoint path -- panic.",
            &[ParameterType::Team, ParameterType::WaypointPath],
            &["Have ", " move in panic along "],
        ),
    ),
    // 141: SET_STOPPING_DISTANCE
    (
        141,
        Definition::new(
            "Team_/Move/Set stopping distance for each unit's current locomotor.",
            &[ParameterType::Team, ParameterType::Real],
            &["Set stopping distances for ", " to ", "."],
        ),
    ),
    // 153: TEAM_TRANSFER_TO_PLAYER
    (
        153,
        Definition::new(
            "Team_/ Transfer control of a team to a player.",
            &[ParameterType::Team, ParameterType::Side],
            &["Control of ", " transfers to "],
        ),
    ),
    // 175: TEAM_STOP
    (
        175,
        Definition::new(
            "Team_/ Set to stop.",
            &[ParameterType::Team],
            &[" ", " stops."],
        ),
    ),
    // 176: TEAM_STOP_AND_DISBAND
    (
        176,
        Definition::new(
            "Team_/ Set to stop, then disband.",
            &[ParameterType::Team],
            &[" ", " stops, then disbands."],
        ),
    ),
    // 177: RECRUIT_TEAM
    (
        177,
        Definition::new(
            "Team_/Create/Recruit a team.",
            &[ParameterType::Team, ParameterType::Real],
            &[
                "Recruit an instance of ",
                ", maximum recruiting distance (feet):",
                ".",
            ],
        ),
    ),
    // 178: TEAM_SET_OVERRIDE_RELATION_TO_TEAM
    (
        178,
        Definition::new(
            "Team_/ Override a team's relationship to another team.",
            &[
                ParameterType::Team,
                ParameterType::Team,
                ParameterType::Relation,
            ],
            &[
                " ",
                " considers ",
                " to be ",
                " (rather than using the the player relationship).",
            ],
        ),
    ),
    // 179: TEAM_REMOVE_OVERRIDE_RELATION_TO_TEAM
    (
        179,
        Definition::new(
            "Team_/ Remove an override to a team's relationship to another team.",
            &[ParameterType::Team, ParameterType::Team],
            &[" ", " uses the player relationship to "],
        ),
    ),
    // 180: TEAM_REMOVE_ALL_OVERRIDE_RELATIONS
    (
        180,
        Definition::new(
            "Team_/ Remove all overrides to team's relationship to teams and/or players.",
            &[ParameterType::Team],
            &[
                " ",
                " uses the player relationship to all other teams and players.",
            ],
        ),
    ),
    // 183: TEAM_SET_OVERRIDE_RELATION_TO_PLAYER
    (
        183,
        Definition::new(
            "Team_/ Override a team's relationship to another player.",
            &[
                ParameterType::Team,
                ParameterType::Side,
                ParameterType::Relation,
            ],
            &[
                " ",
                " considers ",
                " to be ",
                " (rather than using the the player relationship).",
            ],
        ),
    ),
    // 184: TEAM_REMOVE_OVERRIDE_RELATION_TO_PLAYER
    (
        184,
        Definition::new(
            "Team_/ Remove an override to a team's relationship to another player.",
            &[ParameterType::Team, ParameterType::Side],
            &[" ", " uses the player relationship to "],
        ),
    ),
    // 190: TEAM_EXECUTE_SEQUENTIAL_SCRIPT
    (
        190,
        Definition::new(
            "Team_/ Execute script sequentially -- start.",
            &[ParameterType::Team, ParameterType::Script],
            &[" ", " executes ", " sequentially."],
        ),
    ),
    // 191: TEAM_EXECUTE_SEQUENTIAL_SCRIPT_LOOPING
    (
        191,
        Definition::new(
            "Team_/ Execute script sequentially -- looping.",
            &[
                ParameterType::Team,
                ParameterType::Script,
                ParameterType::Int,
            ],
            &[" ", " executes ", " sequentially, ", " times. (0=forever)"],
        ),
    ),
    // 192: TEAM_STOP_SEQUENTIAL_SCRIPT
    (
        192,
        Definition::new(
            "Team_/ Execute script sequentially -- stop.",
            &[ParameterType::Team],
            &[" ", " stops executing."],
        ),
    ),
    // 195: TEAM_GUARD_FOR_FRAMECOUNT
    (
        195,
        Definition::new(
            "Team_/ Set to guard -- number of frames.",
            &[ParameterType::Team, ParameterType::Int],
            &[" ", " guards for ", " frames."],
        ),
    ),
    // 196: TEAM_IDLE_FOR_FRAMECOUNT
    (
        196,
        Definition::new(
            "Team_/ Set to idle for some number of frames.",
            &[ParameterType::Team, ParameterType::Int],
            &[" ", " idles for ", " frames."],
        ),
    ),
    // 202: TEAM_GUARD_POSITION
    (
        202,
        Definition::new(
            "Team_/Guard/Set to guard -- location.",
            &[ParameterType::Team, ParameterType::Waypoint],
            &[" ", " begins guarding at "],
        ),
    ),
    // 203: TEAM_GUARD_OBJECT
    (
        203,
        Definition::new(
            "Team_/Guard/Set to guard -- specific unit.",
            &[ParameterType::Team, ParameterType::Unit],
            &[" ", " begins guarding "],
        ),
    ),
    // 204: TEAM_GUARD_AREA
    (
        204,
        Definition::new(
            "Team_/Guard/Set to guard -- area.",
            &[ParameterType::Team, ParameterType::TriggerArea],
            &[" ", " begins guarding "],
        ),
    ),
    // 228: TEAM_MOVE_TOWARDS_NEAREST_OBJECT_TYPE
    (
        228,
        Definition::new(
            "Team_/ Move team towards the nearest object of a specific type.",
            &[
                ParameterType::Team,
                ParameterType::ObjectType,
                ParameterType::TriggerArea,
            ],
            &[" ", " will move towards the nearest ", " within "],
        ),
    ),
    // 232: TEAM_SET_REPULSOR
    (
        232,
        Definition::new(
            "Team_/Internal/Repulsor/Set the REPULSOR flag of a team.",
            &[ParameterType::Team, ParameterType::Boolean],
            &[" ", " REPULSOR flag is "],
        ),
    ),
    // 233: TEAM_WANDER_IN_PLACE
    (
        233,
        Definition::new(
            "Team_/Move/Set to wander around current location.",
            &[ParameterType::Team],
            &["Have ", " wander around it's current location."],
        ),
    ),
    // 234: TEAM_INCREASE_PRIORITY
    (
        234,
        Definition::new(
            "Team_/AI/Increase priority by Success Priority Increase amount.",
            &[ParameterType::Team],
            &[
                "Increase the AI priority for",
                "  by its Success Priority Increase amount.",
            ],
        ),
    ),
    // 235: TEAM_DECREASE_PRIORITY
    (
        235,
        Definition::new(
            "Team_/AI/Reduce priority by Failure Priority Decrease amount.",
            &[ParameterType::Team],
            &[
                "Reduce the AI priority for",
                "  by its Failure Priority Decrease amount.",
            ],
        ),
    ),
    // 238: TEAM_USE_COMMANDBUTTON_ABILITY_ON_NAMED
    (
        238,
        Definition::new(
            "Team_/ Use commandbutton ability on an object.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
                ParameterType::Unit,
            ],
            &[" ", " use ", " on ", "."],
        ),
    ),
    // 239: TEAM_USE_COMMANDBUTTON_ABILITY_AT_WAYPOINT
    (
        239,
        Definition::new(
            "Team_/ Use commandbutton ability at a waypoint.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
                ParameterType::Waypoint,
            ],
            &[" ", " use ", " at ", "."],
        ),
    ),
    // 241: TEAM_USE_COMMANDBUTTON_ABILITY
    (
        241,
        Definition::new(
            "Team_/ Use commandbutton ability.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
            ],
            &[" ", " use ", "."],
        ),
    ),
    // 261: TEAM_SPIN_FOR_FRAMECOUNT
    (
        261,
        Definition::new(
            "Team_/ Set to continue current action for some number of frames.",
            &[ParameterType::Team, ParameterType::Int],
            &[
                " ",
                " continue their current action for at least ",
                " frames.",
            ],
        ),
    ),
    // 262: TEAM_ALL_USE_COMMANDBUTTON_ON_NAMED
    (
        262,
        Definition::new(
            "Team_/ Use command ability -- all -- named enemy",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
            ],
            &[" ", " use ", "  on "],
        ),
    ),
    // 263: TEAM_ALL_USE_COMMANDBUTTON_ON_NEAREST_ENEMY_UNIT
    (
        263,
        Definition::new(
            "Team_/ Use command ability -- all -- nearest enemy unit",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
            ],
            &[" ", " use ", "  on nearest enemy unit."],
        ),
    ),
    // 264: TEAM_ALL_USE_COMMANDBUTTON_ON_NEAREST_GARRISONED_BUILDING
    (
        264,
        Definition::new(
            "Team_/ Use command ability -- all -- nearest enemy garrisoned building.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
            ],
            &[" ", " use ", "  on nearest enemy garrisoned building."],
        ),
    ),
    // 265: TEAM_ALL_USE_COMMANDBUTTON_ON_NEAREST_KINDOF
    (
        265,
        Definition::new(
            "Team_/ Use command ability -- all -- nearest enemy object with kind of.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
                ParameterType::KindOfParam,
            ],
            &[" ", " use ", "  on nearest enemy with ", ""],
        ),
    ),
    // 266: TEAM_ALL_USE_COMMANDBUTTON_ON_NEAREST_ENEMY_BUILDING
    (
        266,
        Definition::new(
            "Team_/ Use command ability -- all -- nearest enemy building.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
            ],
            &[" ", " use ", "  on nearest enemy building."],
        ),
    ),
    // 267: TEAM_ALL_USE_COMMANDBUTTON_ON_NEAREST_ENEMY_BUILDING_CLASS
    (
        267,
        Definition::new(
            "Team_/ Use command ability -- all -- nearest enemy building kindof.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
                ParameterType::KindOfParam,
            ],
            &[" ", " use ", "  on nearest enemy building with "],
        ),
    ),
    // 268: TEAM_ALL_USE_COMMANDBUTTON_ON_NEAREST_OBJECTTYPE
    (
        268,
        Definition::new(
            "Team_/ Use command ability -- all -- nearest object type.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
                ParameterType::ObjectType,
            ],
            &[" ", " use ", " on nearest object of type ", "."],
        ),
    ),
    // 269: TEAM_PARTIAL_USE_COMMANDBUTTON
    (
        269,
        Definition::new(
            "Team_/ Use command ability -- partial -- self.",
            &[
                ParameterType::Real,
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
            ],
            &[" ", "% of ", " perform ", "."],
        ),
    ),
    // 270: TEAM_CAPTURE_NEAREST_UNOWNED_FACTION_UNIT
    (
        270,
        Definition::new(
            "Team_/ Capture unowned faction unit -- nearest.",
            &[ParameterType::Team],
            &[" ", " capture the nearest unowned faction unit."],
        ),
    ),
    // 278: TEAM_HUNT_WITH_COMMAND_BUTTON
    (
        278,
        Definition::new(
            "Team_/Hunt/Set to hunt using commandbutton ability.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
            ],
            &[" ", " begins hunting using ", "."],
        ),
    ),
    // 279: TEAM_WAIT_FOR_NOT_CONTAINED_ALL
    (
        279,
        Definition::new(
            "Team_/ Delay a sequential script until the team is no longer contained - all",
            &[ParameterType::Team],
            &[" ", " all delay until they are no longer contained."],
        ),
    ),
    // 280: TEAM_WAIT_FOR_NOT_CONTAINED_PARTIAL
    (
        280,
        Definition::new(
            "Team_/ Delay a sequential script until the team is no longer contained - partial",
            &[ParameterType::Team],
            &[
                " ",
                " delay until at least one of them is no longer contained.",
            ],
        ),
    ),
    // 281: TEAM_FOLLOW_WAYPOINTS_EXACT
    (
        281,
        Definition::new(
            "Team_/Move/Set to EXACTLY follow a waypoint path.",
            &[
                ParameterType::Team,
                ParameterType::WaypointPath,
                ParameterType::Boolean,
            ],
            &["Have ", " EXACTLY follow ", " , as a team is "],
        ),
    ),
    // 283: TEAM_SET_EMOTICON
    (
        283,
        Definition::new(
            "Team_/ Set emoticon for duration (-1.0 permanent, otherwise duration in sec).",
            &[
                ParameterType::Team,
                ParameterType::Emoticon,
                ParameterType::Real,
            ],
            &[" ", " use ", " emoticon for ", " seconds."],
        ),
    ),
    // 292: TEAM_SET_STEALTH_ENABLED
    (
        292,
        Definition::new(
            "Team_/Status/Stealth set enabled or disabled.",
            &[ParameterType::Team, ParameterType::Boolean],
            &["Set ", " stealth ability to ", "."],
        ),
    ),
    // 300: TEAM_AFFECT_OBJECT_PANEL_FLAGS
    (
        300,
        Definition::new(
            "Team_/ Affect flags set on object panel - all.",
            &[
                ParameterType::Team,
                ParameterType::ObjectPanelFlag,
                ParameterType::Boolean,
            ],
            &[" ", " change the value of flag ", " to ", "."],
        ),
    ),
    // 305: TEAM_FACE_NAMED
    (
        305,
        Definition::new(
            "Team_/ Set team to face another unit.",
            &[ParameterType::Team, ParameterType::Unit],
            &[" ", " begin facing "],
        ),
    ),
    // 306: TEAM_FACE_WAYPOINT
    (
        306,
        Definition::new(
            "Team_/ Set team to face a waypoint.",
            &[ParameterType::Team, ParameterType::Waypoint],
            &[" ", " begin facing "],
        ),
    ),
    // 312: TEAM_GUARD_SUPPLY_CENTER
    (
        312,
        Definition::new(
            "Team_/Guard/Set to guard a supply source.",
            &[ParameterType::Team, ParameterType::Int],
            &[
                "Have Team ",
                " guard attacked or closest supply src with at least ",
                " available resources",
            ],
        ),
    ),
    // 322: TEAM_GUARD_IN_TUNNEL_NETWORK
    (
        322,
        Definition::new(
            "Team_/ Set to guard - from inside tunnel network.",
            &[ParameterType::Team],
            &[" ", " Enter and guard from tunnel network."],
        ),
    ),
    // 326: TEAM_DELETE_LIVING
    (
        326,
        Definition::new(
            "Team_/Damage or Remove/Delete a team, but ignore dead guys.",
            &[ParameterType::Team],
            &["Each living member of team ", " is removed from the world."],
        ),
    ),
    // 339: TEAM_SET_UNMANNED_STATUS
    (
        339,
        Definition::new(
            "Team_/Status/Make unmanned.",
            &[ParameterType::Team],
            &["Make ", " unmanned."],
        ),
    ),
    // 341: TEAM_SET_BOOBYTRAPPED
    (
        341,
        Definition::new(
            "Team_/Status/Add boobytrap.",
            &[ParameterType::ObjectType, ParameterType::Team],
            &["Add boobytrap of type ", " to team ", "."],
        ),
    ),
];
