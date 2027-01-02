// UpdateContext and subsystem interface traits
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.

// Missing types that are referenced in various modules
pub(crate) type DrawableID = u32;

/// Wide character type (UTF-16)
pub(crate) type WideChar = u16;

/// Unicode string type
pub(crate) type UnicodeString = std::string::String;

/// Kind of mask type for object classification (matches C++ `BitFlags<KINDOF_COUNT>`).
/// 116 retail bits (ALLOW_SURRENDER off) need more than 64 positions.
pub(crate) type KindOfMaskType = u128;

/// Alias without Type suffix (matches C++ usage)
pub(crate) type KindOfMask = KindOfMaskType;

/// Bitmask with no KindOf flags enabled.
pub(crate) const KIND_OF_MASK_NONE: KindOfMaskType = 0;

// Additional missing types found during compilation

// DamageTypeFlags is defined in src/damage.rs and re-exported via common module
// Use crate::damage::DamageTypeFlags or crate::common::DamageTypeFlags
// Helper functions for coordinate types (replaces removed impl blocks)

/// C++ `TheProjectedShadowManager->addDecal` bridge.
/// GameClient registers this so leftover GameLogic create can draw rings.
#[derive(Clone, Copy)]
pub struct ProjectedRadiusDecalHooks {
    pub add_decal: fn(
        texture: &str,
        radius: f32,
        x: f32,
        y: f32,
        z: f32,
        color_argb: u32,
        opacity: f32,
        shadow_type: u32,
    ) -> Option<u64>,
    pub set_position: fn(id: u64, x: f32, y: f32, z: f32),
    pub set_opacity: fn(id: u64, opacity: f32),
    pub set_color: fn(id: u64, color_argb: u32),
    pub release: fn(id: u64),
}

static PROJECTED_RADIUS_DECAL_HOOKS: OnceLock<ProjectedRadiusDecalHooks> = OnceLock::new();

pub fn register_projected_radius_decal_hooks(hooks: ProjectedRadiusDecalHooks) -> bool {
    PROJECTED_RADIUS_DECAL_HOOKS.set(hooks).is_ok()
}

pub(crate) use game_engine::common::thing::radius_decal_data::SHADOW_ALPHA_DECAL;

// EmissionVolumeType moved to `generals_game_domain::primitives` under
// hq-z1ahpj.1 (re-exported via `pub use` in `primitives.rs`).

/// Trait for particle system manager interface used by UpdateContext
pub(crate) trait ParticleSystemManagerInterface: std::fmt::Debug + Send + Sync {
    /// Find a particle system template by name
    fn find_template(&self, name: &str) -> Option<ParticleSystemTemplateId>;

    /// Create a particle system from a template
    fn create_particle_system(
        &self,
        template_id: ParticleSystemTemplateId,
    ) -> Option<ParticleSystemId>;

    /// Find a particle system by ID
    fn find_particle_system(&self, system_id: ParticleSystemId) -> Option<Box<dyn std::any::Any>>;

    /// Set particle system position (mirrors ParticleSystem::setPosition)
    fn set_particle_system_position(&self, system_id: ParticleSystemId, position: &Coord3D);

    /// Attach particle system to an object (mirrors ParticleSystem::attachToObject)
    fn attach_particle_system_to_object(&self, system_id: ParticleSystemId, object_id: ObjectID);

    /// Attach particle system to a drawable (mirrors ParticleSystem::attachToDrawable)
    fn attach_particle_system_to_drawable(
        &self,
        system_id: ParticleSystemId,
        drawable_id: ObjectID,
    );

    /// Set particle system local transform (mirrors ParticleSystem::setLocalTransform)
    fn set_particle_system_transform(&self, system_id: ParticleSystemId, transform: &Matrix3D);

    /// Destroy a particle system by ID
    fn destroy_particle_system(&self, system_id: ParticleSystemId);

    /// Start emitting particles from a system (mirrors ParticleSystem::start).
    fn start_particle_system(&self, _system_id: ParticleSystemId) {}

    /// Stop emitting new particles from a system (mirrors ParticleSystem::stop).
    fn stop_particle_system(&self, _system_id: ParticleSystemId) {}

    /// Mark whether the system should be saved (mirrors ParticleSystem::setSaveable).
    fn set_particle_system_saveable(&self, _system_id: ParticleSystemId, _saveable: bool) {}

    /// Rotate the particle system local transform around Z (mirrors ParticleSystem::rotateLocalTransformZ).
    fn rotate_particle_system_local_transform_z(&self, _system_id: ParticleSystemId, _angle: Real) {
    }

    /// Skip parent transform composition (mirrors ParticleSystem::setSkipParentXfrm).
    fn set_particle_system_skip_parent_xfrm(&self, _system_id: ParticleSystemId, _enable: bool) {}

    /// Scale particle velocity on an active system (mirrors ParticleSystem::setVelocityMultiplier).
    fn set_particle_system_velocity_multiplier(
        &self,
        _system_id: ParticleSystemId,
        _multiplier: &Coord3D,
    ) {
    }

    /// Scale burst count on an active system (mirrors ParticleSystem::setBurstCountMultiplier).
    fn set_particle_system_burst_count_multiplier(
        &self,
        _system_id: ParticleSystemId,
        _multiplier: Real,
    ) {
    }

    /// C++ `ParticleSystem::setSizeMultiplier`.
    fn set_particle_system_size_multiplier(&self, _system_id: ParticleSystemId, _multiplier: Real) {
    }

    /// C++ `ParticleSystem::trigger`.
    fn trigger_particle_system(&self, _system_id: ParticleSystemId) {}
}

/// Trait for FX list manager interface used by UpdateContext
/// Manages special effects execution
pub(crate) trait FXListManagerInterface: std::fmt::Debug + Send + Sync {
    /// Execute FX at a position
    fn do_fx_pos(&self, fx_list: FXListId, position: &Coord3D, matrix: Option<&Mat4>);
}

