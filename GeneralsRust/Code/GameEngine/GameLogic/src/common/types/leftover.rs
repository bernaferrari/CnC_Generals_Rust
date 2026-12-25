// C++ compatibility IDs, RandomVariable, leftover traits
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.

// ============================================================================
// Additional Type Aliases for C++ Compatibility
// ============================================================================
//
// The u32 id aliases (ObjectCreationListId, ParticleSystemTemplateId, FXListId,
// ParticleSystemId, WeaponTemplateId, WeaponId, DrawableId,
// AudioHandle, SpecialPowerTemplateId, SpecialPowerModuleId) moved to
// `generals_game_domain::primitives` under hq-z1ahpj.1 (re-exported via
// `pub use` in `primitives.rs`). There is no CommandButtonId alias: C++
// identifies command buttons by pointer within one ControlBar session and
// by name across boundaries, never by a numeric id.

/// Game Logic Context - provides access to game systems during updates
/// This is an alias to UpdateContext for backwards compatibility
pub type GameLogicContext<'a> = UpdateContext<'a>;

pub use generals_game_domain::weapon::TurretType;

// Command Options - bitflags for command execution options
bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct CommandOptions: u32 {
        const NONE = 0;
        const QUEUED = 1 << 0;
        const FORCE_ATTACK = 1 << 1;
        const FORCE_MOVE = 1 << 2;
        const ATTACK_MOVE = 1 << 3;
        const GUARD = 1 << 4;
        const FIRED_BY_SCRIPT = 0x0004_0000;
        const OPTION_ONE = 0x00002000;
        const OPTION_TWO = 0x00004000;
        const OPTION_THREE = 0x00008000;
    }
}

/// AI Update trait - marker for AI update modules
pub trait AIUpdate: Send + Sync {
    fn update(
        &mut self,
        context: &mut UpdateContext<'_>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

