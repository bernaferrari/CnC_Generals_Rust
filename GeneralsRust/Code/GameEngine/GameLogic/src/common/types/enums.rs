// ObjectStatus, DisabledType, weapons, and KindOf enums
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.

// Enumeration types matching C++ definitions

pub(crate) use generals_sim::object::ObjectStatusTypes;

/// Disabled types (matching C++ DisabledType order).
///
/// Definition hoisted into `Common` (`common::thing::update_module`) alongside
/// `DisabledMaskType`, which its helpers take as an argument. Re-exported here
/// so the `crate::common::DisabledType` path stays stable.
pub(crate) use game_engine::common::thing::update_module::DisabledType;

pub(crate) use generals_sim::weapon::WeaponSlotType;

bitflags! {
    /// Script-driven status overrides (`ObjectScriptStatusBit` in C++).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) struct ObjectScriptStatusBits: u8 {
        const DISABLED    = 0x01;
        const UNPOWERED   = 0x02;
        const UNSELLABLE  = 0x04;
        const UNSTEALTHED = 0x08;
        const TARGETABLE  = 0x10;
    }
}

pub(crate) use generals_sim::object::ObjectShroudStatus;

// Re-export canonical CommandSourceType from Common (matches C++ with #[repr(u32)])
pub(crate) use game_engine::common::game_common::CommandSourceType;


// Re-export AbleToAttackType helpers from Common (C++ bitmask semantics)


pub(crate) use generals_sim::weapon::WeaponBonusConditionType;

/// Pathfind layer enum (matching C++ PathfindLayerEnum)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum PathfindLayerEnum {
    Invalid = 0,
    Ground = 1,
    Top = 2,
    Bridge1 = 3,
    Bridge2 = 4,
    Bridge3 = 5,
    Bridge4 = 6,
    Bridge5 = 7,
    Bridge6 = 8,
    Bridge7 = 9,
    Bridge8 = 10,
    Bridge9 = 11,
    Bridge10 = 12,
    Bridge11 = 13,
    Bridge12 = 14,
    /// C++ `LAYER_WALL = 15`.
    Wall = 15,
    /// Leftover extras — not present in C++ PathfindLayerEnum.
    Tunnel = 16,
    Water = 17,
    Air = 18,
    Last = 19,
}

impl PathfindLayerEnum {
    pub(crate) fn from_u32(value: u32) -> Self {
        match value {
            0 => PathfindLayerEnum::Invalid,
            1 => PathfindLayerEnum::Ground,
            2 => PathfindLayerEnum::Top,
            3 => PathfindLayerEnum::Bridge1,
            4 => PathfindLayerEnum::Bridge2,
            5 => PathfindLayerEnum::Bridge3,
            6 => PathfindLayerEnum::Bridge4,
            7 => PathfindLayerEnum::Bridge5,
            8 => PathfindLayerEnum::Bridge6,
            9 => PathfindLayerEnum::Bridge7,
            10 => PathfindLayerEnum::Bridge8,
            11 => PathfindLayerEnum::Bridge9,
            12 => PathfindLayerEnum::Bridge10,
            13 => PathfindLayerEnum::Bridge11,
            14 => PathfindLayerEnum::Bridge12,
            15 => PathfindLayerEnum::Wall,
            16 => PathfindLayerEnum::Tunnel,
            17 => PathfindLayerEnum::Water,
            18 => PathfindLayerEnum::Air,
            19 => PathfindLayerEnum::Last,
            _ => PathfindLayerEnum::Invalid,
        }
    }
}

// FormationID moved to `generals_game_domain::primitives` under hq-z1ahpj.1
// (re-exported via `pub use` in `primitives.rs`).

pub(crate) use generals_sim::object::VeterancyLevel;
// Re-export canonical Relationship from Common (Enemies=0, Neutral=1, Allies=2 matching C++)
pub(crate) use game_engine::common::game_common::Relationship;

// Re-export canonical DamageType/DeathType from damage_system (38/21 C++-correct variants)

pub(crate) use generals_sim::kind_of::classic::KindOf;
