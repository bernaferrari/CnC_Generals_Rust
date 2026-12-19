//! Core `ThingTemplate` constants, enums, shadow flags, and audio containers.
use super::*;

/// Maximum number of upgrade cameos
pub const MAX_UPGRADE_CAMEO_UPGRADES: usize = 5;

/// Number of weapon slots (primary, secondary, tertiary)
pub const WEAPON_SLOT_COUNT: usize = 3;

/// Experience levels
pub const LEVEL_COUNT: usize = 4;

/// Use experience value for skill value sentinel
pub(super) const USE_EXP_VALUE_FOR_SKILL_VALUE: i32 = -999;

/// Thing template audio types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum ThingTemplateAudioType {
    VoiceSelect = 0,
    VoiceGroupSelect,
    VoiceSelectElite,
    VoiceMove,
    VoiceAttack,
    VoiceEnter,
    VoiceFear,
    VoiceCreated,
    VoiceNearEnemy,
    VoiceTaskUnable,
    VoiceTaskComplete,
    VoiceMeetEnemy,
    SoundMoveStart,
    SoundMoveStartDamaged,
    SoundMoveLoop,
    SoundMoveLoopDamaged,
    SoundAmbient,
    SoundAmbientDamaged,
    SoundAmbientReallyDamaged,
    SoundAmbientRubble,
    SoundStealthOn,
    SoundStealthOff,
    SoundCreated,
    SoundOnDamaged,
    SoundOnReallyDamaged,
    SoundEnter,
    SoundExit,
    SoundPromotedVeteran,
    SoundPromotedElite,
    SoundPromotedHero,
    VoiceGarrison,
    SoundFalling,
    #[cfg(feature = "allow_surrender")]
    VoiceSurrender,
    VoiceDefect,
    VoiceAttackSpecial,
    VoiceAttackAir,
    VoiceGuard,
    Count,
}

pub(super) fn object_audio_field_type(field: &str) -> Option<ThingTemplateAudioType> {
    match field {
        "VoiceSelect" => Some(ThingTemplateAudioType::VoiceSelect),
        "VoiceGroupSelect" => Some(ThingTemplateAudioType::VoiceGroupSelect),
        "VoiceMove" => Some(ThingTemplateAudioType::VoiceMove),
        "VoiceAttack" => Some(ThingTemplateAudioType::VoiceAttack),
        "VoiceEnter" => Some(ThingTemplateAudioType::VoiceEnter),
        "VoiceFear" => Some(ThingTemplateAudioType::VoiceFear),
        "VoiceSelectElite" => Some(ThingTemplateAudioType::VoiceSelectElite),
        "VoiceCreated" => Some(ThingTemplateAudioType::VoiceCreated),
        "VoiceTaskUnable" => Some(ThingTemplateAudioType::VoiceTaskUnable),
        "VoiceTaskComplete" => Some(ThingTemplateAudioType::VoiceTaskComplete),
        "VoiceMeetEnemy" => Some(ThingTemplateAudioType::VoiceNearEnemy),
        "VoiceGarrison" => Some(ThingTemplateAudioType::VoiceGarrison),
        "VoiceDefect" => Some(ThingTemplateAudioType::VoiceDefect),
        "VoiceAttackSpecial" => Some(ThingTemplateAudioType::VoiceAttackSpecial),
        "VoiceAttackAir" => Some(ThingTemplateAudioType::VoiceAttackAir),
        "VoiceGuard" => Some(ThingTemplateAudioType::VoiceGuard),
        "SoundMoveStart" => Some(ThingTemplateAudioType::SoundMoveStart),
        "SoundMoveStartDamaged" => Some(ThingTemplateAudioType::SoundMoveStartDamaged),
        "SoundMoveLoop" => Some(ThingTemplateAudioType::SoundMoveLoop),
        "SoundMoveLoopDamaged" => Some(ThingTemplateAudioType::SoundMoveLoopDamaged),
        "SoundAmbient" => Some(ThingTemplateAudioType::SoundAmbient),
        "SoundAmbientDamaged" => Some(ThingTemplateAudioType::SoundAmbientDamaged),
        "SoundAmbientReallyDamaged" => Some(ThingTemplateAudioType::SoundAmbientReallyDamaged),
        "SoundAmbientRubble" => Some(ThingTemplateAudioType::SoundAmbientRubble),
        "SoundStealthOn" => Some(ThingTemplateAudioType::SoundStealthOn),
        "SoundStealthOff" => Some(ThingTemplateAudioType::SoundStealthOff),
        "SoundCreated" => Some(ThingTemplateAudioType::SoundCreated),
        "SoundOnDamaged" => Some(ThingTemplateAudioType::SoundOnDamaged),
        "SoundOnReallyDamaged" => Some(ThingTemplateAudioType::SoundOnReallyDamaged),
        "SoundEnter" => Some(ThingTemplateAudioType::SoundEnter),
        "SoundExit" => Some(ThingTemplateAudioType::SoundExit),
        "SoundPromotedVeteran" => Some(ThingTemplateAudioType::SoundPromotedVeteran),
        "SoundPromotedElite" => Some(ThingTemplateAudioType::SoundPromotedElite),
        "SoundPromotedHero" => Some(ThingTemplateAudioType::SoundPromotedHero),
        "SoundFallingFromPlane" => Some(ThingTemplateAudioType::SoundFalling),
        _ => None,
    }
}

/// Audio array for template sounds (sparse storage: most of the 35+ slots are
/// empty on any given ThingTemplate, so storing only populated entries cuts
/// `sizeof(ThingTemplate)` by ~8.5 KB and avoids ~20 MB per session).
#[derive(Debug, Clone, Default)]
pub struct AudioArray {
    audio: Vec<(ThingTemplateAudioType, AudioEventRts)>,
}

impl AudioArray {
    pub fn new() -> Self {
        Self { audio: Vec::new() }
    }

    pub fn get(&self, audio_type: ThingTemplateAudioType) -> Option<&AudioEventRts> {
        self.audio
            .iter()
            .find_map(|(k, v)| (*k == audio_type).then_some(v))
    }

    pub fn set(&mut self, audio_type: ThingTemplateAudioType, audio: AudioEventRts) {
        if let Some((_, slot)) = self.audio.iter_mut().find(|(k, _)| *k == audio_type) {
            *slot = audio;
        } else {
            self.audio.push((audio_type, audio));
        }
    }

    pub(super) fn clear(&mut self, audio_type: ThingTemplateAudioType) {
        if let Some(pos) = self.audio.iter().position(|(k, _)| *k == audio_type) {
            self.audio.swap_remove(pos);
        }
    }
}

/// Build completion types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildCompletionType {
    Invalid = 0,
    AppearsAtRallyPoint,
    PlacedByPlayer,
}

/// Buildable status
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildableStatus {
    Yes = 0,
    IgnorePrerequisites,
    No,
    OnlyByAi,
}

/// Radar priority types
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadarPriorityType {
    Invalid = 0,
    NotOnRadar,
    Structure,
    Unit,
    LocalUnitOnly,
}

/// Editor sorting types, preserving C++ Common/ThingSort.h discriminants.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorSortingType {
    None = 0,
    Structure,
    Infantry,
    Vehicle,
    Shrubbery,
    MiscManMade,
    MiscNatural,
    Debris,
    System,
    Audio,
    Test,
    ForReview,
    Road,
    Waypoint,
    NumSortingTypes,
}

/// Shadow types. Values match C++ `Shadow.h` (`TheShadowNames` / `parseBitString8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShadowType(pub u8);

impl ShadowType {
    pub const None: Self = Self(0);
    pub const Decal: Self = Self(0x01);
    pub const Volume: Self = Self(0x02);
    pub const Projection: Self = Self(0x04);
    pub const DynamicProjection: Self = Self(0x08);
    pub const DirectionalProjection: Self = Self(0x10);
    pub const AlphaDecal: Self = Self(0x20);
    pub const AdditiveDecal: Self = Self(0x40);

    pub fn bits(self) -> u8 {
        self.0
    }

    pub fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) != 0
    }
}

/// Per-unit sound map type
pub type PerUnitSoundMap = HashMap<AsciiString, AudioEventRts>;

pub type PerUnitFxMap = HashMap<AsciiString, Option<Arc<crate::common::ini::ini_fx_list::FXList>>>;
