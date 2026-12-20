//! C++ ScriptEngine::init player, skirmish AI, and multiplayer action definitions.

use super::*;

pub(super) const DEFINITIONS: &[(usize, Definition)] = &[
    // 3: VICTORY
    (
        3,
        Definition::new(
            "Multiplayer_/ Announce victory.",
            &[],
            &["Show 'Victorious' window and end game"],
        ),
    ),
    // 4: DEFEAT
    (
        4,
        Definition::new(
            "Multiplayer_/ Announce defeat.",
            &[],
            &["Show 'Defeated' window and end game"],
        ),
    ),
    // 44: SET_BASE_CONSTRUCTION_SPEED
    (
        44,
        Definition::new(
            "Player_/AI/Set the delay between building teams.",
            &[ParameterType::Side, ParameterType::Int],
            &[" ", " seconds between building teams.", ""],
        ),
    ),
    // 61: PLAYER_SELL_EVERYTHING
    (
        61,
        Definition::new(
            "Player_/Set/Set a player to sell everything.",
            &[ParameterType::Side],
            &[" ", " sells everything."],
        ),
    ),
    // 62: PLAYER_DISABLE_BASE_CONSTRUCTION
    (
        62,
        Definition::new(
            "Player_/Build/Set a player to be unable to build buildings.",
            &[ParameterType::Side],
            &[" ", " is unable to build buildings."],
        ),
    ),
    // 63: PLAYER_DISABLE_FACTORIES
    (
        63,
        Definition::new(
            "Player_/Build/Set a player to be unable to build from a specific building.",
            &[ParameterType::Side, ParameterType::ObjectType],
            &[" ", " is unable to build from "],
        ),
    ),
    // 64: PLAYER_DISABLE_UNIT_CONSTRUCTION
    (
        64,
        Definition::new(
            "Player_/Build/Set a player to be unable to build units.",
            &[ParameterType::Side],
            &[" ", " is unable to build units."],
        ),
    ),
    // 65: PLAYER_ENABLE_BASE_CONSTRUCTION
    (
        65,
        Definition::new(
            "Player_/Build/Set a player to be able to build buildings.",
            &[ParameterType::Side],
            &[" ", " is able to build buildings."],
        ),
    ),
    // 66: PLAYER_ENABLE_FACTORIES
    (
        66,
        Definition::new(
            "Player_/Build/Set a player to be able to build from a specific building.",
            &[ParameterType::Side, ParameterType::ObjectType],
            &[" ", " is able to build from "],
        ),
    ),
    // 67: PLAYER_ENABLE_UNIT_CONSTRUCTION
    (
        67,
        Definition::new(
            "Player_/Build/Set a player to be able to build units.",
            &[ParameterType::Side],
            &[" ", " is able to build units."],
        ),
    ),
    // 75: PLAYER_KILL
    (
        75,
        Definition::new(
            "Player_/Damage or Remove/Kill a player.",
            &[ParameterType::Side],
            &[
                "All of ",
                "'s buildings and units are dealt a lethal amount of damage.",
            ],
        ),
    ),
    // 84: PLAYER_TRANSFER_OWNERSHIP_PLAYER
    (
        84,
        Definition::new(
            "Player_/Transfer/Transfer assets from one player to another player.",
            &[ParameterType::Side, ParameterType::Side],
            &["All assets of ", " are transferred to "],
        ),
    ),
    // 85: NAMED_TRANSFER_OWNERSHIP_PLAYER
    (
        85,
        Definition::new(
            "Player_/Transfer/Transfer a specific unit to the control of a player.",
            &[ParameterType::Unit, ParameterType::Side],
            &[" ", " is transferred to the command of "],
        ),
    ),
    // 86: PLAYER_RELATES_PLAYER
    (
        86,
        Definition::new(
            "Player_/Alliances/Change how a player relates to another player.",
            &[
                ParameterType::Side,
                ParameterType::Side,
                ParameterType::Relation,
            ],
            &[" ", " considers ", " to be "],
        ),
    ),
    // 96: PLAYER_HUNT
    (
        96,
        Definition::new(
            "Player_/Hunt/Set all of a player's units to hunt.",
            &[ParameterType::Side],
            &[" ", " begins hunting."],
        ),
    ),
    // 110: PLAYER_GARRISON_ALL_BUILDINGS
    (
        110,
        Definition::new(
            "Player_/Garrison/Garrison as many buildings as player has units for.",
            &[ParameterType::Side],
            &[" ", " garrison buildings."],
        ),
    ),
    // 111: PLAYER_EXIT_ALL_BUILDINGS
    (
        111,
        Definition::new(
            "Player_/Garrison/All units leave their garrisons.",
            &[ParameterType::Side],
            &[" ", " evacuate."],
        ),
    ),
    // 154: PLAYER_SET_MONEY
    (
        154,
        Definition::new(
            "Player_/ Set player's money.",
            &[ParameterType::Side, ParameterType::Int],
            &["Set ", "'s money to $"],
        ),
    ),
    // 155: PLAYER_GIVE_MONEY
    (
        155,
        Definition::new(
            "Player_/ Gives/takes from player's money.",
            &[ParameterType::Side, ParameterType::Int],
            &[" ", " gets $"],
        ),
    ),
    // 185: PLAYER_SET_OVERRIDE_RELATION_TO_TEAM
    (
        185,
        Definition::new(
            "Player_/ Override a player's relationship to another team.",
            &[
                ParameterType::Side,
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
    // 186: PLAYER_REMOVE_OVERRIDE_RELATION_TO_TEAM
    (
        186,
        Definition::new(
            "Player_/ Remove an override to a player's relationship to another team.",
            &[ParameterType::Side, ParameterType::Team],
            &[" ", " uses the player relationship to "],
        ),
    ),
    // 244: SKIRMISH_BUILD_BUILDING
    (
        244,
        Definition::new(
            "Skirmish Only_/ Build a building.",
            &[ParameterType::ObjectType],
            &["Build a building of type "],
        ),
    ),
    // 245: SKIRMISH_FOLLOW_APPROACH_PATH
    (
        245,
        Definition::new(
            "Skirmish Only_/Move/Team follow approach path.",
            &[
                ParameterType::Team,
                ParameterType::SkirmishWaypointPath,
                ParameterType::Boolean,
            ],
            &[
                "Have ",
                " approach the enemy using path ",
                ", as a team is ",
            ],
        ),
    ),
    // 249: SKIRMISH_MOVE_TO_APPROACH_PATH
    (
        249,
        Definition::new(
            "Skirmish Only_/Move/Team move to approach path.",
            &[ParameterType::Team, ParameterType::SkirmishWaypointPath],
            &["Have ", " move to the start of enemy path ", "."],
        ),
    ),
    // 250: SKIRMISH_BUILD_BASE_DEFENSE_FRONT
    (
        250,
        Definition::new(
            "Skirmish Only_/Build/Build base defense on front perimeter.",
            &[],
            &["Build one additional perimeter base defenses, on the front."],
        ),
    ),
    // 251: SKIRMISH_FIRE_SPECIAL_POWER_AT_MOST_COST
    (
        251,
        Definition::new(
            "Skirmish_/ Special power -- fire at enemy's highest cost area.",
            &[ParameterType::Side, ParameterType::SpecialPower],
            &[" ", " fire "],
        ),
    ),
    // 253: PLAYER_REPAIR_NAMED_STRUCTURE
    (
        253,
        Definition::new(
            "Player_/ Repair named bridge or structure.",
            &[ParameterType::Side, ParameterType::Unit],
            &["Have ", " repair ", "."],
        ),
    ),
    // 254: SKIRMISH_BUILD_BASE_DEFENSE_FLANK
    (
        254,
        Definition::new(
            "Skirmish Only_/Build/Build base defense on flank perimeter.",
            &[],
            &["Build one additional perimeter base defenses, on the flank."],
        ),
    ),
    // 255: SKIRMISH_BUILD_STRUCTURE_FRONT
    (
        255,
        Definition::new(
            "Skirmish Only_/Build/Build structure on front perimeter.",
            &[ParameterType::ObjectType],
            &["Build one additional ", ", on the front."],
        ),
    ),
    // 256: SKIRMISH_BUILD_STRUCTURE_FLANK
    (
        256,
        Definition::new(
            "Skirmish Only_/Build/Build structure on flank perimeter.",
            &[ParameterType::ObjectType],
            &["Build one additional ", ", on the flank."],
        ),
    ),
    // 257: SKIRMISH_ATTACK_NEAREST_GROUP_WITH_VALUE
    (
        257,
        Definition::new(
            "Skirmish_/ Team attacks nearest group matching value comparison.",
            &[
                ParameterType::Team,
                ParameterType::Comparison,
                ParameterType::Int,
            ],
            &[" ", " attacks nearest group worth ", " "],
        ),
    ),
    // 258: SKIRMISH_PERFORM_COMMANDBUTTON_ON_MOST_VALUABLE_OBJECT
    (
        258,
        Definition::new(
            "Skirmish_/ Team performs command ability on most valuable object.",
            &[
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
                ParameterType::Real,
                ParameterType::Boolean,
            ],
            &[
                " ",
                " performs ",
                " on most expensive object within ",
                " ",
                " (true = all valid sources, false = first valid source).",
            ],
        ),
    ),
    // 259: SKIRMISH_WAIT_FOR_COMMANDBUTTON_AVAILABLE_ALL
    (
        259,
        Definition::new(
            "Skirmish_/ Delay a sequential script until the specified command ability is ready - all.",
            &[
                ParameterType::Side,
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
            ],
            &[" ", " 's ", " all wait until ", " is ready."],
        ),
    ),
    // 260: SKIRMISH_WAIT_FOR_COMMANDBUTTON_AVAILABLE_PARTIAL
    (
        260,
        Definition::new(
            "Skirmish_/ Delay a sequential script until the specified command ability is ready - partial.",
            &[
                ParameterType::Side,
                ParameterType::Team,
                ParameterType::CommandbuttonAllAbilities,
            ],
            &[
                " ",
                " 's ",
                " wait until at least one member is ",
                " ready.",
            ],
        ),
    ),
    // 271: PLAYER_CREATE_TEAM_FROM_CAPTURED_UNITS
    (
        271,
        Definition::new(
            "Player_/ Create team from all captured units.",
            &[ParameterType::Side, ParameterType::Team],
            &[
                " ",
                " creates a new ",
                " from units it has captured. (There's nothing quite like being assaulted by your own captured units!)",
            ],
        ),
    ),
    // 272: PLAYER_ADD_SKILLPOINTS
    (
        272,
        Definition::new(
            "Player_/Experience/Add or Subtract Skill Points.",
            &[ParameterType::Side, ParameterType::Int],
            &[" ", " is given ", " Skill Points."],
        ),
    ),
    // 273: PLAYER_ADD_RANKLEVEL
    (
        273,
        Definition::new(
            "Player_/Experience/Add or Subtract Rank Levels.",
            &[ParameterType::Side, ParameterType::Int],
            &[" ", " is given ", " Rank Levels."],
        ),
    ),
    // 274: PLAYER_SET_RANKLEVEL
    (
        274,
        Definition::new(
            "Player_/Experience/Set Rank Level.",
            &[ParameterType::Side, ParameterType::Int],
            &[" ", " is given a Rank Level of ", "."],
        ),
    ),
    // 276: PLAYER_GRANT_SCIENCE
    (
        276,
        Definition::new(
            "Player_/Science/Grant a Science to a given Player (ignoring prerequisites).",
            &[ParameterType::Side, ParameterType::Science],
            &[" ", " is granted ", "."],
        ),
    ),
    // 277: PLAYER_PURCHASE_SCIENCE
    (
        277,
        Definition::new(
            "Player_/Science/Player attempts to purchase a Science.",
            &[ParameterType::Side, ParameterType::Science],
            &[" ", " attempts to purchase Science ", "."],
        ),
    ),
    // 285: AI_PLAYER_BUILD_SUPPLY_CENTER
    (
        285,
        Definition::new(
            "Player_/AI/AI player build near a supply source.",
            &[
                ParameterType::Side,
                ParameterType::ObjectType,
                ParameterType::Int,
            ],
            &[
                "Have AI ",
                " build a ",
                " near a supply src with at least ",
                " available resources.",
            ],
        ),
    ),
    // 286: AI_PLAYER_BUILD_UPGRADE
    (
        286,
        Definition::new(
            "Player_/AI/AI player build an upgrade.",
            &[ParameterType::Side, ParameterType::Upgrade],
            &["Have AI ", " build this upgrade: "],
        ),
    ),
    // 295: LOCALDEFEAT
    (
        295,
        Definition::new(
            "Multiplayer_/ Announce local defeat.",
            &[],
            &["Show 'Game Over' window"],
        ),
    ),
    // 298: PLAYER_SCIENCE_AVAILABILITY
    (
        298,
        Definition::new(
            "Player_/Science/Set science availability.",
            &[
                ParameterType::Side,
                ParameterType::Science,
                ParameterType::ScienceAvailability,
            ],
            &[" ", " set ", " availability to ", "."],
        ),
    ),
    // 301: PLAYER_SELECT_SKILLSET
    (
        301,
        Definition::new(
            "Player_/ Set the skillset for a computer player.",
            &[ParameterType::Side, ParameterType::Int],
            &[" ", " uses skillset number ", " (1-5)."],
        ),
    ),
    // 310: PLAYER_AFFECT_RECEIVING_EXPERIENCE
    (
        310,
        Definition::new(
            "Player_/ Change the modifier to generals experience that a player receives.",
            &[ParameterType::Side, ParameterType::Real],
            &[
                " ",
                " gains experience at ",
                " times the usual rate (0.0 for no gain, 1.0 for normal rate)",
            ],
        ),
    ),
    // 311: PLAYER_EXCLUDE_FROM_SCORE_SCREEN
    (
        311,
        Definition::new(
            "Player_/Score/Exclude this player from the score screen.",
            &[ParameterType::Side],
            &["Exclude ", " from the score screen."],
        ),
    ),
    // 313: ENABLE_SCORING
    (
        313,
        Definition::new("Player_/Score/Turn on scoring.", &[], &["Turn on scoring."]),
    ),
    // 314: DISABLE_SCORING
    (
        314,
        Definition::new(
            "Player_/Score/Turn off scoring.",
            &[],
            &["Turn off scoring."],
        ),
    ),
    // 343: AI_PLAYER_BUILD_TYPE_NEAREST_TEAM
    (
        343,
        Definition::new(
            "Player_/AI/AI player build nearest specified team.",
            &[
                ParameterType::Side,
                ParameterType::ObjectType,
                ParameterType::Team,
            ],
            &["Have AI ", " build a ", " nearest team ", "."],
        ),
    ),
];
