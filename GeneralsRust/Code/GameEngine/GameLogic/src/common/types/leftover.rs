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

/// Model Condition State - represents a snapshot of model conditions
/// Alias to ModelConditionFlags for convenience
pub type ModelConditionState = ModelConditionFlags;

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

/// Random Variable - for randomized values in game logic
#[derive(Debug, Clone, Copy)]
pub struct RandomVariable {
    pub min: f32,
    pub max: f32,
}

impl RandomVariable {
    pub fn new(min: f32, max: f32) -> Self {
        Self { min, max }
    }

    pub fn constant(value: f32) -> Self {
        Self {
            min: value,
            max: value,
        }
    }

    pub fn get_random_value(&self) -> f32 {
        if self.min == self.max {
            self.min
        } else {
            get_game_logic_random_value_real(self.min, self.max)
        }
    }

    /// Alias for get_random_value (matches C++ GetValue())
    pub fn get_value(&self) -> f32 {
        self.get_random_value()
    }
}

impl Default for RandomVariable {
    fn default() -> Self {
        Self { min: 0.0, max: 0.0 }
    }
}

/// AI Update trait - marker for AI update modules
pub trait AIUpdate: Send + Sync {
    fn update(
        &mut self,
        context: &mut UpdateContext<'_>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

/// Extended Radius Decal Template - template for radius-based decals with texture
#[derive(Debug, Clone)]
pub struct RadiusDecalTemplateExt {
    pub texture: String,
    pub radius: f32,
    pub opacity_min: f32,
    pub opacity_max: f32,
}

impl Default for RadiusDecalTemplateExt {
    fn default() -> Self {
        Self {
            texture: String::new(),
            radius: 0.0,
            opacity_min: 1.0,
            opacity_max: 1.0,
        }
    }
}
