// Enumeration types matching C++ definitions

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

// Re-export canonical CommandSourceType from Common (matches C++ with #[repr(u32)])

// Re-export AbleToAttackType helpers from Common (C++ bitmask semantics)

// FormationID moved to `generals_game_domain::primitives` under hq-z1ahpj.1
// (re-exported via `pub use` in `primitives.rs`).

pub(crate) use generals_sim::object::VeterancyLevel;
// Re-export canonical Relationship from Common (Enemies=0, Neutral=1, Allies=2 matching C++)
pub(crate) use game_engine::common::game_common::Relationship;

// Re-export canonical DamageType/DeathType from damage_system (38/21 C++-correct variants)
