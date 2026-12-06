//! Typed version-zero Drawable and GameClient continuation records.

use crate::drawable_state::DrawableModuleState;
use crate::tint_envelope::TintEnvelope;
use generals_game_domain::primitives::AudioPriority;
use serde::{Deserialize, Serialize};

pub type Matrix3x4Archive = [[f32; 4]; 3];

const IDENTITY_DRAWABLE_TRANSFORM: Matrix3x4Archive = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

/// Wheel information for vehicles (converted from C++ TWheelInfo)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WheelInfo {
    pub front_left_height_offset: f32,
    pub front_right_height_offset: f32,
    pub rear_left_height_offset: f32,
    pub rear_right_height_offset: f32,
    pub wheel_angle: f32,
    pub frames_airborne_counter: i32,
    pub frames_airborne: i32,
}

impl Default for WheelInfo {
    fn default() -> Self {
        Self {
            front_left_height_offset: 0.0,
            front_right_height_offset: 0.0,
            rear_left_height_offset: 0.0,
            rear_right_height_offset: 0.0,
            wheel_angle: 0.0,
            frames_airborne_counter: 0,
            frames_airborne: 0,
        }
    }
}

/// Locomotor information for drawable physics (converted from C++ DrawableLocoInfo)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocoInfo {
    pub pitch: f32,
    pub pitch_rate: f32,
    pub roll: f32,
    pub roll_rate: f32,
    pub yaw: f32,
    pub acceleration_pitch: f32,
    pub acceleration_pitch_rate: f32,
    pub acceleration_roll: f32,
    pub acceleration_roll_rate: f32,
    pub overlap_z_velocity: f32,
    pub overlap_z: f32,
    pub wobble: f32,
    pub yaw_modulator: f32,
    pub pitch_modulator: f32,
    pub wheel_info: WheelInfo,
}

impl Default for LocoInfo {
    fn default() -> Self {
        Self {
            pitch: 0.0,
            pitch_rate: 0.0,
            roll: 0.0,
            roll_rate: 0.0,
            yaw: 0.0,
            acceleration_pitch: 0.0,
            acceleration_pitch_rate: 0.0,
            acceleration_roll: 0.0,
            acceleration_roll_rate: 0.0,
            overlap_z_velocity: 0.0,
            overlap_z: 0.0,
            wobble: 1.0,
            yaw_modulator: 0.0,
            pitch_modulator: 0.0,
            wheel_info: WheelInfo::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum FadingMode {
    None,
    FadingIn,
    FadingOut,
}

/// Terrain decal types (converted from C++ TerrainDecalType)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TerrainDecalType {
    Demoralized,
    Horde,
    HordeWithNationalism,
    HordeVehicle,
    HordeWithNationalismVehicle,
    Crate,
    HordeWithFanaticism,
    ChemSuit,
    None,
    ShadowTexture,
}

/// Value-only animation continuation persisted by typed Drawable archives.
///
/// This is the semantic content of `Anim2D::xfer` v1. Template identity is
/// owned by the enclosing icon record; the constructor's random/default frame
/// is intentionally overwritten here exactly as the positional load did.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Anim2DArchiveState {
    pub current_frame: u16,
    pub last_update_frame: u32,
    pub status_bits: u8,
    pub min_frame: u16,
    pub max_frame: u16,
    pub frames_between_updates: u32,
    pub alpha: f32,
}

/// Types of drawable icons (converted from C++ DrawableIconType)
#[derive(Debug, Clone, Copy, PartialEq, Hash, Eq, Serialize, Deserialize)]
pub enum IconType {
    DefaultHeal,
    StructureHeal,
    VehicleHeal,
    Demoralized,
    BombTimed,
    BombRemote,
    Disabled,
    BattleplanBombard,
    BattleplanHoldTheLine,
    BattleplanSearchAndDestroy,
    Emoticon,
    Enthusiastic,
    EnthusiasticSubliminal,
    CarBomb,
}

impl IconType {
    /// C++ parity order used by Drawable::xfer icon serialization.
    /// C++ writes icon slots in fixed enum order; keep Rust stable too.
    pub const XFER_ORDER: [IconType; 14] = [
        IconType::DefaultHeal,
        IconType::StructureHeal,
        IconType::VehicleHeal,
        IconType::Demoralized,
        IconType::BombTimed,
        IconType::BombRemote,
        IconType::Disabled,
        IconType::BattleplanBombard,
        IconType::BattleplanHoldTheLine,
        IconType::BattleplanSearchAndDestroy,
        IconType::Emoticon,
        IconType::Enthusiastic,
        IconType::EnthusiasticSubliminal,
        IconType::CarBomb,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            IconType::DefaultHeal => "DefaultHeal",
            IconType::StructureHeal => "StructureHeal",
            IconType::VehicleHeal => "VehicleHeal",
            IconType::Demoralized => "Demoralized",
            IconType::BombTimed => "BombTimed",
            IconType::BombRemote => "BombRemote",
            IconType::Disabled => "Disabled",
            IconType::BattleplanBombard => "BattlePlanIcon_Bombard",
            IconType::BattleplanHoldTheLine => "BattlePlanIcon_HoldTheLine",
            IconType::BattleplanSearchAndDestroy => "BattlePlanIcon_SeekAndDestroy",
            IconType::Emoticon => "Emoticon",
            IconType::Enthusiastic => "Enthusiastic",
            IconType::EnthusiasticSubliminal => "Subliminal",
            IconType::CarBomb => "CarBomb",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "DefaultHeal" => Some(IconType::DefaultHeal),
            "StructureHeal" => Some(IconType::StructureHeal),
            "VehicleHeal" => Some(IconType::VehicleHeal),
            "Demoralized" => Some(IconType::Demoralized),
            "BombTimed" => Some(IconType::BombTimed),
            "BombRemote" => Some(IconType::BombRemote),
            "Disabled" => Some(IconType::Disabled),
            "BattlePlanIcon_Bombard" => Some(IconType::BattleplanBombard),
            "BattlePlanIcon_HoldTheLine" => Some(IconType::BattleplanHoldTheLine),
            "BattlePlanIcon_SeekAndDestroy" => Some(IconType::BattleplanSearchAndDestroy),
            "Emoticon" => Some(IconType::Emoticon),
            "Enthusiastic" => Some(IconType::Enthusiastic),
            "Subliminal" => Some(IconType::EnthusiasticSubliminal),
            "CarBomb" => Some(IconType::CarBomb),
            _ => None,
        }
    }
}

/// Typed continuation for one Anim2D-backed Drawable icon.
///
/// The positional stream's icon-count byte and fixed enum order are container
/// artifacts. The archive stores each present icon explicitly in that same
/// fixed order, preserving template identity, expiry, and animation state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawableIconArchive {
    pub icon_type: IconType,
    pub keep_till_frame: u32,
    pub template_name: String,
    pub anim: Anim2DArchiveState,
}

/// Explicit override values persisted by `DynamicAudioEventInfo::xfer_no_name`.
/// `Some` means the corresponding override bit was set; the customized audio
/// name itself is deterministic from the drawable ID and base event name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DynamicAudioOverrideArchive {
    pub loop_flag: Option<bool>,
    pub loop_count: Option<i32>,
    pub volume: Option<f32>,
    pub min_volume: Option<f32>,
    pub min_range: Option<f32>,
    pub max_range: Option<f32>,
    pub priority: Option<AudioPriority>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CustomAmbientArchive {
    None,
    Silence,
    Custom {
        base_name: String,
        overrides: DynamicAudioOverrideArchive,
    },
}

/// Continuation keyed by its receiving template module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawableModuleArchive {
    pub identifier: String,
    pub state: DrawableModuleState,
}

/// Semantic BasicDrawable continuation. Fields whose wire representation is
/// quantized by C++ (notably flash color) are stored in that quantized domain
/// so a typed round trip does not resurrect precision the native load lost.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BasicDrawableArchive {
    pub drawable_id: u32,
    pub model_condition_bits: Vec<bool>,
    pub transform: Matrix3x4Archive,
    pub selection_flash_envelope: Option<TintEnvelope>,
    pub tint_envelope: Option<TintEnvelope>,
    pub terrain_decal_type: TerrainDecalType,
    pub explicit_opacity: f32,
    pub stealth_opacity: f32,
    pub effective_stealth_opacity: f32,
    pub decal_opacity_fade_target: f32,
    pub decal_opacity_fade_rate: f32,
    pub decal_opacity: f32,
    pub object_id: u32,
    pub status_bits: u32,
    pub tint_status_bits: u32,
    pub prev_tint_status_bits: u32,
    pub fade_mode: FadingMode,
    pub time_elapsed_fade: u32,
    pub time_to_fade: u32,
    pub loco_info: Option<LocoInfo>,
    pub modules: Vec<DrawableModuleArchive>,
    pub flash_count: u32,
    pub flash_color_argb: i32,
    pub hidden: bool,
    pub hidden_by_stealth: bool,
    pub second_material_pass_opacity: f32,
    pub instance_transform: Matrix3x4Archive,
    pub instance_scale: f32,
    pub shroud_status_object_id: u32,
    pub expiration_frame: Option<u32>,
    pub icons: Vec<DrawableIconArchive>,
    pub ambient_sound_enabled: bool,
    pub ambient_sound_enabled_from_script: bool,
    pub custom_ambient: CustomAmbientArchive,
}

impl Default for BasicDrawableArchive {
    fn default() -> Self {
        Self {
            drawable_id: 1,
            model_condition_bits: vec![false; 128],
            transform: IDENTITY_DRAWABLE_TRANSFORM,
            selection_flash_envelope: None,
            tint_envelope: None,
            terrain_decal_type: TerrainDecalType::None,
            explicit_opacity: 1.0,
            stealth_opacity: 1.0,
            effective_stealth_opacity: 1.0,
            decal_opacity_fade_target: 1.0,
            decal_opacity_fade_rate: 0.0,
            decal_opacity: 1.0,
            object_id: 0,
            status_bits: 0,
            tint_status_bits: 0,
            prev_tint_status_bits: 0,
            fade_mode: FadingMode::None,
            time_elapsed_fade: 0,
            time_to_fade: 0,
            loco_info: None,
            modules: Vec::new(),
            flash_count: 0,
            flash_color_argb: 0,
            hidden: false,
            hidden_by_stealth: false,
            second_material_pass_opacity: 1.0,
            instance_transform: IDENTITY_DRAWABLE_TRANSFORM,
            instance_scale: 1.0,
            shroud_status_object_id: 0,
            expiration_frame: None,
            icons: Vec::new(),
            ambient_sound_enabled: false,
            ambient_sound_enabled_from_script: false,
            custom_ambient: CustomAmbientArchive::None,
        }
    }
}

/// C++ InGameUI::xfer stores this phase so a ready timer resumes flashing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedTimerFlashState {
    pub used_flash_color: bool,
    pub last_flash_frame: i32,
}

impl Default for NamedTimerFlashState {
    fn default() -> Self {
        Self {
            used_flash_color: true,
            last_flash_frame: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameClientDrawableArchive {
    pub template_name: String,
    /// Object ID written immediately before the Drawable payload by C++.
    /// Valid archives keep this equal to the payload's own object binding;
    /// preserving both fields lets validation reject that malformed split.
    pub object_id: u32,
    pub drawable: BasicDrawableArchive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameClientArchive {
    pub frame: u32,
    pub next_drawable_id: u32,
    /// Saveable drawables in the native roster order used by C++.
    pub drawables: Vec<GameClientDrawableArchive>,
    pub briefing_history: Vec<String>,
    pub named_timer_flash: Option<NamedTimerFlashState>,
}

impl GameClientArchive {
    pub fn validate(&self) -> Result<(), String> {
        let mut drawable_ids = std::collections::HashSet::with_capacity(self.drawables.len());
        for entry in &self.drawables {
            if entry.template_name.trim().is_empty() {
                return Err("GameClient archive contains an empty Drawable template".into());
            }
            if entry.object_id != entry.drawable.object_id {
                return Err(format!(
                    "GameClient Drawable '{}' object binding is split across the archive",
                    entry.template_name
                ));
            }
            if entry.drawable.drawable_id == 0 {
                return Err(format!(
                    "GameClient Drawable '{}' has invalid ID zero",
                    entry.template_name
                ));
            }
            if !drawable_ids.insert(entry.drawable.drawable_id) {
                return Err(format!(
                    "duplicate Drawable ID {} in GameClient archive",
                    entry.drawable.drawable_id
                ));
            }
            let mut icon_types =
                std::collections::HashSet::with_capacity(entry.drawable.icons.len());
            for icon in &entry.drawable.icons {
                if icon.template_name.trim().is_empty() {
                    return Err(format!(
                        "GameClient Drawable '{}' contains an empty icon template",
                        entry.template_name
                    ));
                }
                if !icon_types.insert(icon.icon_type) {
                    return Err(format!(
                        "GameClient Drawable '{}' contains duplicate {:?} icons",
                        entry.template_name, icon.icon_type
                    ));
                }
            }
            let mut module_tags =
                std::collections::HashSet::with_capacity(entry.drawable.modules.len());
            for module in &entry.drawable.modules {
                if module.identifier.trim().is_empty() {
                    return Err(format!(
                        "GameClient Drawable '{}' contains an unnamed module continuation",
                        entry.template_name
                    ));
                }
                if !module_tags.insert(module.identifier.as_str()) {
                    return Err(format!(
                        "GameClient Drawable '{}' contains duplicate module tag '{}'",
                        entry.template_name, module.identifier
                    ));
                }
                if !module.state.is_valid() {
                    return Err(format!(
                        "GameClient Drawable '{}' contains invalid module state for '{}'",
                        entry.template_name, module.identifier
                    ));
                }
            }
        }
        Ok(())
    }
}
