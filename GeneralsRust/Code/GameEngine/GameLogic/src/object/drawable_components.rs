//! Private components owned by each drawable. Back-references and module lifetimes stay on Drawable.

use super::*;

#[derive(Debug)]
pub(super) struct DrawablePose {
    /// Transform and positioning
    pub(super) transform: Matrix3D,
    pub(super) instance_matrix: Option<Matrix3D>,
    pub(super) instance_scale: Real,
    pub(super) world_position: Coord3D,
    pub(super) world_rotation: Coord3D,
    pub(super) world_scale: Coord3D,
}

impl Default for DrawablePose {
    fn default() -> Self {
        Self {
            transform: Matrix3D::IDENTITY,
            instance_matrix: None,
            instance_scale: 1.0,
            world_position: Coord3D::new(0.0, 0.0, 0.0),
            world_rotation: Coord3D::new(0.0, 0.0, 0.0),
            world_scale: Coord3D::new(1.0, 1.0, 1.0),
        }
    }
}

#[derive(Debug)]
pub(super) struct DrawableVisibility {
    /// Visibility and culling
    pub(super) is_visible: bool,
    pub(super) hidden: bool,
    pub(super) hidden_by_stealth: bool,
    pub(super) always_visible: bool,   // Never culled
    pub(super) frustum_culled: bool,   // Currently frustum culled
    pub(super) occlusion_culled: bool, // Currently occlusion culled
    pub(super) distance_culled: bool,  // Currently distance culled
    pub(super) current_lod: LevelOfDetail,
    pub(super) lod_distances: [Real; 4], // Distance thresholds for LOD levels
    pub(super) fully_obscured_by_shroud: bool,
}

impl Default for DrawableVisibility {
    fn default() -> Self {
        Self {
            is_visible: true,
            hidden: false,
            hidden_by_stealth: false,
            always_visible: false,
            frustum_culled: false,
            occlusion_culled: false,
            distance_culled: false,
            current_lod: LevelOfDetail::High,
            lod_distances: [50.0, 100.0, 200.0, 400.0],
            fully_obscured_by_shroud: false,
        }
    }
}

#[derive(Debug)]
pub(super) struct DrawableGeometry {
    /// Model and geometry
    pub(super) model_name: String,
    pub(super) submesh_names: Vec<String>,
    pub(super) materials: Vec<Material>,
    pub(super) bounding_box: BoundingBox,
    pub(super) bounding_sphere: BoundingSphere,
}

#[derive(Debug)]
pub(super) struct DrawableAnimation {
    /// Animation system
    pub(super) skeleton: Vec<BoneData>,
    pub(super) clips: HashMap<String, AnimationClip>,
    pub(super) current_animation: Option<String>,
    pub(super) time: Real,
    pub(super) speed: Real,
    pub(super) state: AnimationState,
    pub(super) blend_animations: Vec<AnimationBlend>,
    pub(super) bone_transforms: Vec<Matrix3D>,
    pub(super) swaying_enabled: bool,
}

impl Default for DrawableAnimation {
    fn default() -> Self {
        Self {
            skeleton: Vec::new(),
            clips: HashMap::new(),
            current_animation: None,
            time: 0.0,
            speed: 1.0,
            state: AnimationState::Idle,
            blend_animations: Vec::new(),
            bone_transforms: Vec::new(),
            swaying_enabled: true,
        }
    }
}

#[derive(Debug)]
pub(super) struct DrawableMaterial {
    pub(super) second_material_pass_opacity: Real,
    /// Model conditions (for state-based model switching)
    pub(super) model_conditions: ModelConditionFlags,
    pub(super) conditional_models: HashMap<ModelConditionFlags, String>,
    /// Rendering properties
    pub(super) render_flags: RenderFlags,
    pub(super) draw_priority: i32, // Render order priority
    pub(super) alpha: Real,        // Overall transparency
    pub(super) color_tint: Color,  // Color tinting
}

impl Default for DrawableMaterial {
    fn default() -> Self {
        Self {
            model_conditions: ModelConditionFlags::empty(),
            conditional_models: HashMap::new(),
            render_flags: RenderFlags::CAST_SHADOW | RenderFlags::RECEIVE_SHADOW,
            draw_priority: 0,
            second_material_pass_opacity: 0.0,
            alpha: 1.0,
            color_tint: Color::white(),
        }
    }
}

#[derive(Debug)]
pub(super) struct DrawableTint {
    pub(super) indicator_color: Color,
    pub(super) selection_flash_envelope: Option<LegacyTintEnvelope>,
    pub(super) color_tint_envelope: Option<LegacyTintEnvelope>,
    pub(super) status: TintStatus,
    pub(super) previous_status: TintStatus,
    pub(super) flash_count: i32,
    pub(super) flash_color: Color,
}

impl Default for DrawableTint {
    fn default() -> Self {
        Self {
            indicator_color: Color::black(),
            selection_flash_envelope: None,
            color_tint_envelope: None,
            status: TintStatus::NONE,
            previous_status: TintStatus::NONE,
            flash_count: 0,
            flash_color: Color::white(),
        }
    }
}

#[derive(Debug)]
pub(super) struct DrawableLighting {
    /// Lighting
    pub(super) receives_lighting: bool,
    pub(super) casts_shadows: bool,
    pub(super) receives_shadows: bool,
    pub(super) self_illuminated: Real, // Self-illumination amount
}

impl Default for DrawableLighting {
    fn default() -> Self {
        Self {
            receives_lighting: true,
            casts_shadows: true,
            receives_shadows: true,
            self_illuminated: 0.0,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct DrawableDamage {
    /// Damage visualization
    pub(super) damage_states: Vec<DamageState>,
    pub(super) current_damage_state: usize,
}

#[derive(Debug, Default)]
pub(super) struct DrawableSelection {
    /// Selection and highlighting
    pub(super) is_selected: bool,
    pub(super) selection_circle: Option<SelectionCircle>,
    pub(super) health_bar: Option<HealthBar>,
}

#[derive(Debug)]
pub(super) struct DrawableDecal {
    pub(super) kind: TerrainDecalType,
    pub(super) opacity: Real,
    pub(super) opacity_fade_target: Real,
    pub(super) opacity_fade_rate: Real,
}

impl Default for DrawableDecal {
    fn default() -> Self {
        Self {
            kind: TerrainDecalType::None,
            opacity: 0.0,
            opacity_fade_target: 0.0,
            opacity_fade_rate: 0.0,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct DrawableEffects {
    /// Particle systems
    pub(super) particle_systems: Vec<ParticleSystem>,
    /// Attachments (weapons, effects, etc.)
    pub(super) attachments: HashMap<String, Attachment>,
    /// Special effects
    pub(super) active_effects: Vec<VisualEffect>,
    pub(super) timed_effects: Vec<TimedEffect>,
    /// Screen-space effects
    pub(super) screen_effects: Vec<ScreenEffect>,
}

#[derive(Debug)]
pub(super) struct DrawableStealth {
    /// Stealth and cloaking
    pub(super) stealth_factor: Real, // C++ m_stealthOpacity: minimum opacity floor while stealthed
    pub(super) effective_stealth_opacity: Real, // C++ m_effectiveStealthOpacity
    pub(super) stealth_look: StealthLookType,
    pub(super) cloak_texture: Option<String>,
    pub(super) distortion_amount: Real,
}

impl Default for DrawableStealth {
    fn default() -> Self {
        Self {
            stealth_factor: 1.0,
            effective_stealth_opacity: 1.0,
            stealth_look: StealthLookType::None,
            cloak_texture: None,
            distortion_amount: 0.0,
        }
    }
}

#[derive(Debug)]
pub(super) struct DrawableWeather {
    /// Environmental effects
    pub(super) weather_affected: bool,
    pub(super) wetness_factor: Real,    // For rain effects
    pub(super) snow_accumulation: Real, // For snow effects
}

impl Default for DrawableWeather {
    fn default() -> Self {
        Self {
            weather_affected: true,
            wetness_factor: 0.0,
            snow_accumulation: 0.0,
        }
    }
}

#[derive(Debug)]
pub(super) struct DrawableAudio {
    /// Audio integration
    pub(super) attached_sounds: Vec<AttachedSound>,
    pub(super) ambient_sound_handle: u32,
    /// The engine whose TheAudio plays `ambient_sound_handle`.
    pub(super) ambient_sound_audio: Option<crate::helpers::TheAudio>,
    pub(super) ambient_sound_enabled: Bool,
    pub(super) ambient_sound_enabled_from_script: Bool,
    pub(super) custom_sound_ambient_off: Bool,
    pub(super) custom_sound_ambient_info: Option<Arc<AudioEventInfo>>,
    pub(super) custom_sound_ambient_dynamic_info: Option<DynamicAudioEventInfo>,
}

impl Default for DrawableAudio {
    fn default() -> Self {
        Self {
            attached_sounds: Vec::new(),
            ambient_sound_handle: 0,
            ambient_sound_audio: None,
            ambient_sound_enabled: true,
            ambient_sound_enabled_from_script: true,
            custom_sound_ambient_off: false,
            custom_sound_ambient_info: None,
            custom_sound_ambient_dynamic_info: None,
        }
    }
}

#[derive(Debug)]
pub(super) struct DrawableGround {
    /// Terrain adaptation
    pub(super) terrain_following: bool,
    pub(super) ground_offset: Real,
    pub(super) slope_adaptation: Real, // How much to adapt to terrain slope
}

impl Default for DrawableGround {
    fn default() -> Self {
        Self {
            terrain_following: false,
            ground_offset: 0.0,
            slope_adaptation: 0.0,
        }
    }
}
