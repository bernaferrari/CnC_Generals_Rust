//! GameLOD.h value definitions and original defaults.

// ============================================================================
// Constants
// ============================================================================

// ============================================================================
// Enumerations
// ============================================================================

/// Static game LOD levels
/// Must stay in sync with StaticGameLODNames
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum StaticGameLODLevel {
    Unknown = -1,
    #[default]
    Low = 0,
    Medium = 1,
    High = 2,
    Custom = 3,
    Count = 4,
}

impl StaticGameLODLevel {
    /// Convert from string name
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "low" => Some(StaticGameLODLevel::Low),
            "medium" => Some(StaticGameLODLevel::Medium),
            "high" => Some(StaticGameLODLevel::High),
            "custom" => Some(StaticGameLODLevel::Custom),
            "unknown" => Some(StaticGameLODLevel::Unknown),
            _ => None,
        }
    }

    /// Get string name
    pub fn to_str(self) -> &'static str {
        match self {
            StaticGameLODLevel::Unknown => "Unknown",
            StaticGameLODLevel::Low => "Low",
            StaticGameLODLevel::Medium => "Medium",
            StaticGameLODLevel::High => "High",
            StaticGameLODLevel::Custom => "Custom",
            StaticGameLODLevel::Count => "Count",
        }
    }

    /// Convert to index for array access (returns None for Unknown or Count)
    pub fn to_index(self) -> Option<usize> {
        match self {
            StaticGameLODLevel::Low => Some(0),
            StaticGameLODLevel::Medium => Some(1),
            StaticGameLODLevel::High => Some(2),
            StaticGameLODLevel::Custom => Some(3),
            _ => None,
        }
    }
}

/// Dynamic game LOD levels
/// Must stay in sync with DynamicGameLODNames
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum DynamicGameLODLevel {
    Unknown = -1,
    Low = 0,
    Medium = 1,
    #[default]
    High = 2,
    VeryHigh = 3,
    Count = 4,
}

impl DynamicGameLODLevel {
    /// Convert from string name
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "low" => Some(DynamicGameLODLevel::Low),
            "medium" => Some(DynamicGameLODLevel::Medium),
            "high" => Some(DynamicGameLODLevel::High),
            "veryhigh" | "very high" | "very_high" => Some(DynamicGameLODLevel::VeryHigh),
            "unknown" => Some(DynamicGameLODLevel::Unknown),
            _ => None,
        }
    }

    /// Get string name
    pub fn to_str(self) -> &'static str {
        match self {
            DynamicGameLODLevel::Unknown => "Unknown",
            DynamicGameLODLevel::Low => "Low",
            DynamicGameLODLevel::Medium => "Medium",
            DynamicGameLODLevel::High => "High",
            DynamicGameLODLevel::VeryHigh => "VeryHigh",
            DynamicGameLODLevel::Count => "Count",
        }
    }

    /// Convert to index for array access (returns None for Unknown or Count)
    pub fn to_index(self) -> Option<usize> {
        match self {
            DynamicGameLODLevel::Low => Some(0),
            DynamicGameLODLevel::Medium => Some(1),
            DynamicGameLODLevel::High => Some(2),
            DynamicGameLODLevel::VeryHigh => Some(3),
            _ => None,
        }
    }
}

/// Particle priority type
/// Must stay in sync with ParticlePriorityNames from ParticleSys.h
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(i32)]
pub enum ParticlePriorityType {
    Invalid = 0,
    WeaponExplosion = 1,
    ScorchMark = 2,
    DustTrail = 3,
    Buildup = 4,
    DebrisTrail = 5,
    UnitDamageFx = 6,
    DeathExplosion = 7,
    SemiConstant = 8,
    Constant = 9,
    WeaponTrail = 10,
    AreaEffect = 11,
    Critical = 12,
    AlwaysRender = 13,
}

impl Default for ParticlePriorityType {
    fn default() -> Self {
        ParticlePriorityType::WeaponExplosion
    }
}

impl ParticlePriorityType {
    /// Convert from string name
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "none" | "invalid_priority" => Some(ParticlePriorityType::Invalid),
            "lowest" | "particle_priority_lowest" | "weapon_explosion" => {
                Some(ParticlePriorityType::WeaponExplosion)
            }
            "scorchmark" | "scorch_mark" => Some(ParticlePriorityType::ScorchMark),
            "dust_trail" | "dusttrail" => Some(ParticlePriorityType::DustTrail),
            "buildup" => Some(ParticlePriorityType::Buildup),
            "debris_trail" | "debristrail" => Some(ParticlePriorityType::DebrisTrail),
            "unit_damage_fx" | "unitdamagefx" => Some(ParticlePriorityType::UnitDamageFx),
            "death_explosion" | "deathexplosion" => Some(ParticlePriorityType::DeathExplosion),
            "semi_constant" | "semiconstant" => Some(ParticlePriorityType::SemiConstant),
            "constant" => Some(ParticlePriorityType::Constant),
            "weapon_trail" | "weapontrail" => Some(ParticlePriorityType::WeaponTrail),
            "area_effect" | "areaeffect" => Some(ParticlePriorityType::AreaEffect),
            "critical" => Some(ParticlePriorityType::Critical),
            "always_render" | "alwaysrender" => Some(ParticlePriorityType::AlwaysRender),
            _ => None,
        }
    }

    pub fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(ParticlePriorityType::Invalid),
            1 => Some(ParticlePriorityType::WeaponExplosion),
            2 => Some(ParticlePriorityType::ScorchMark),
            3 => Some(ParticlePriorityType::DustTrail),
            4 => Some(ParticlePriorityType::Buildup),
            5 => Some(ParticlePriorityType::DebrisTrail),
            6 => Some(ParticlePriorityType::UnitDamageFx),
            7 => Some(ParticlePriorityType::DeathExplosion),
            8 => Some(ParticlePriorityType::SemiConstant),
            9 => Some(ParticlePriorityType::Constant),
            10 => Some(ParticlePriorityType::WeaponTrail),
            11 => Some(ParticlePriorityType::AreaEffect),
            12 => Some(ParticlePriorityType::Critical),
            13 => Some(ParticlePriorityType::AlwaysRender),
            _ => None,
        }
    }

    fn to_cpp_name(self) -> &'static str {
        match self {
            ParticlePriorityType::Invalid => "NONE",
            ParticlePriorityType::WeaponExplosion => "WEAPON_EXPLOSION",
            ParticlePriorityType::ScorchMark => "SCORCHMARK",
            ParticlePriorityType::DustTrail => "DUST_TRAIL",
            ParticlePriorityType::Buildup => "BUILDUP",
            ParticlePriorityType::DebrisTrail => "DEBRIS_TRAIL",
            ParticlePriorityType::UnitDamageFx => "UNIT_DAMAGE_FX",
            ParticlePriorityType::DeathExplosion => "DEATH_EXPLOSION",
            ParticlePriorityType::SemiConstant => "SEMI_CONSTANT",
            ParticlePriorityType::Constant => "CONSTANT",
            ParticlePriorityType::WeaponTrail => "WEAPON_TRAIL",
            ParticlePriorityType::AreaEffect => "AREA_EFFECT",
            ParticlePriorityType::Critical => "CRITICAL",
            ParticlePriorityType::AlwaysRender => "ALWAYS_RENDER",
        }
    }

    /// Get string name
    pub fn to_str(self) -> &'static str {
        self.to_cpp_name()
    }
}

// ============================================================================
// Data Structures
// ============================================================================

/// Static game LOD configuration
/// Matches C++ StaticGameLODInfo from GameLOD.h lines 66-87
///
/// # C++ Definition
/// ```cpp
/// struct StaticGameLODInfo
/// {
///     Int m_minFPS;
///     Int m_minProcessorFPS;
///     Int m_sampleCount2D;
///     Int m_sampleCount3D;
///     Int m_streamCount;
///     Int m_maxParticleCount;
///     Bool m_useShadowVolumes;
///     Bool m_useShadowDecals;
///     Bool m_useCloudMap;
///     Bool m_useLightMap;
///     Bool m_showSoftWaterEdge;
///     Int m_maxTankTrackEdges;
///     Int m_maxTankTrackOpaqueEdges;
///     Int m_maxTankTrackFadeDelay;
///     Bool m_useBuildupScaffolds;
///     Bool m_useTreeSway;
///     Bool m_useEmissiveNightMaterials;
///     Bool m_useHeatEffects;
///     Int m_textureReduction;
///     Bool m_useFpsLimit;
///     Bool m_enableDynamicLOD;
///     Bool m_useTrees;
/// };
/// ```
#[derive(Debug, Clone)]
pub struct StaticGameLODInfo {
    /// Minimum fps in order to recommend this LOD
    pub min_fps: i32,
    /// Minimum CPU time (in ms) to recommend this LOD
    pub min_processor_fps: i32,
    /// How many 2-D (UI) samples to allow simultaneously
    pub sample_count_2d: i32,
    /// How many 3-D (World) samples to allow simultaneously
    pub sample_count_3d: i32,
    /// How many streaming audio things to allow simultaneously
    pub stream_count: i32,
    /// Maximum number of particles that can exist
    pub max_particle_count: i32,
    /// Use volumetric shadows if available
    pub use_shadow_volumes: bool,
    /// Use 2D Decal shadows
    pub use_shadow_decals: bool,
    /// Use cloud shadows scrolling over terrain
    pub use_cloud_map: bool,
    /// Use noise pattern over terrain to break up tiling
    pub use_light_map: bool,
    /// Feather water edge if supported by hardware
    pub show_soft_water_edge: bool,
    /// Maximum length of tank track
    pub max_tank_track_edges: i32,
    /// Maximum length of tank track before it starts fading
    pub max_tank_track_opaque_edges: i32,
    /// Maximum amount of time a tank track segment remains visible (in ms)
    pub max_tank_track_fade_delay: i32,
    /// Draw scaffold during structure building
    pub use_buildup_scaffolds: bool,
    /// Sway trees to simulate wind
    pub use_tree_sway: bool,
    /// Perform second lighting pass on night buildings
    pub use_emissive_night_materials: bool,
    /// Draw heat distortion effects
    pub use_heat_effects: bool,
    /// Reduce texture resolution by dividing in half n times
    pub texture_reduction: i32,
    /// Don't lock fps to 30hz
    pub use_fps_limit: bool,
    /// Don't do dynamic lod based on current fps
    pub enable_dynamic_lod: bool,
    /// Include trees on map
    pub use_trees: bool,
}

impl Default for StaticGameLODInfo {
    /// Default values match C++ StaticGameLODInfo constructor
    fn default() -> Self {
        Self {
            min_fps: 0,
            min_processor_fps: 0,
            sample_count_2d: 6,
            sample_count_3d: 24,
            stream_count: 2,
            max_particle_count: 2500,
            use_shadow_volumes: true,
            use_shadow_decals: true,
            use_cloud_map: true,
            use_light_map: true,
            show_soft_water_edge: true,
            max_tank_track_edges: 100,
            max_tank_track_opaque_edges: 25,
            max_tank_track_fade_delay: 300000,
            use_buildup_scaffolds: true,
            use_tree_sway: true,
            use_emissive_night_materials: true,
            use_heat_effects: true,
            texture_reduction: 0,
            use_fps_limit: true,
            enable_dynamic_lod: true,
            use_trees: true,
        }
    }
}

/// Dynamic game LOD configuration
/// Matches C++ DynamicGameLODInfo from GameLOD.h lines 89-97
///
/// # C++ Definition
/// ```cpp
/// struct DynamicGameLODInfo
/// {
///     Int m_minFPS;
///     UnsignedInt m_dynamicParticleSkipMask;
///     UnsignedInt m_dynamicDebrisSkipMask;
///     Real m_slowDeathScale;
///     ParticlePriorityType m_minDynamicParticlePriority;
///     ParticlePriorityType m_minDynamicParticleSkipPriority;
/// };
/// ```
#[derive(Debug, Clone)]
pub struct DynamicGameLODInfo {
    /// Minimum fps in order to recommend this LOD
    pub min_fps: i32,
    /// Mask used to enable rendering of every Nth particle
    pub dynamic_particle_skip_mask: u32,
    /// Mask used to enable rendering of every Nth debris
    pub dynamic_debris_skip_mask: u32,
    /// Values < 1.0f are used to accelerate deaths
    pub slow_death_scale: f32,
    /// Only priorities above/including this value are allowed to render
    pub min_dynamic_particle_priority: ParticlePriorityType,
    /// Priorities above/including this value never skip particles
    pub min_dynamic_particle_skip_priority: ParticlePriorityType,
}

impl Default for DynamicGameLODInfo {
    /// Default values match C++ DynamicGameLODInfo constructor
    fn default() -> Self {
        Self {
            min_fps: 0,
            dynamic_particle_skip_mask: 0,
            dynamic_debris_skip_mask: 0,
            slow_death_scale: 1.0,
            min_dynamic_particle_priority: ParticlePriorityType::WeaponExplosion,
            min_dynamic_particle_skip_priority: ParticlePriorityType::WeaponExplosion,
        }
    }
}

