//! INI parsing for GameLOD definitions
//!
//! This module handles the StaticGameLOD and DynamicGameLOD blocks of GameLOD.ini.
//! The hardware tables of 2003 (LODPreset, BenchProfile, ReallyLowMHz) are not
//! kept: `common::game_lod` asks the graphics chip itself.
//!
//! C++ Reference: GeneralsMD/Code/GameEngine/Source/Common/GameLOD.cpp
//! C++ Header: GeneralsMD/Code/GameEngine/Include/Common/GameLOD.h
//!
//! Rust port: 2025

use crate::common::owned_lock::{OwnedReadGuard, OwnedWriteGuard};
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::common::ini::{INI, INIError, INIResult};

mod definitions;
pub use definitions::{
    DynamicGameLODInfo, DynamicGameLODLevel, ParticlePriorityType, StaticGameLODInfo,
    StaticGameLODLevel,
};

impl ParticlePriorityType {
    fn parse_cpp_index_list_token(s: &str) -> Option<Self> {
        if let Ok(index) = s.parse::<usize>() {
            return ParticlePriorityType::from_index(index);
        }
        ParticlePriorityType::from_str(s)
    }
}

fn ini_field_key_value<'a>(tokens: &'a [&'a str]) -> (&'a str, &'a str) {
    let raw = tokens.first().copied().unwrap_or("");
    if let Some((key, value)) = raw.split_once('=') {
        let value = value.trim();
        if !value.is_empty() {
            return (key, value);
        }
        let value = tokens
            .iter()
            .skip(1)
            .copied()
            .find(|token| *token != "=")
            .unwrap_or("");
        return (key, value);
    }
    let value = tokens
        .iter()
        .skip(1)
        .copied()
        .find(|token| *token != "=")
        .unwrap_or("");
    (raw, value)
}

fn parse_cpp_yes_no_bool(token: &str) -> INIResult<bool> {
    match token.to_ascii_lowercase().as_str() {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_cpp_int_bits_as_u32(token: &str) -> INIResult<u32> {
    Ok(INI::parse_int(token)? as u32)
}

// ============================================================================
// Game LOD Manager
// ============================================================================

/// Game LOD Manager
/// Matches C++ GameLODManager from GameLOD.h
pub struct GameLODManager {
    /// Static LOD info for each level
    pub static_game_lod_info: [StaticGameLODInfo; 4],
    /// Dynamic LOD info for each level
    pub dynamic_game_lod_info: [DynamicGameLODInfo; 4],

    /// C++ GameLOD.cpp186–208: no static level has been applied at construction.
    current_static_lod: StaticGameLODLevel,
    ideal_static_lod: StaticGameLODLevel,

    /// Current dynamic LOD. C++ `m_currentDynamicLOD`, default HIGH.
    current_dynamic_lod: DynamicGameLODLevel,
    /// Particles generated since the last dynamic LOD apply. C++ `m_numParticleGenerations`.
    num_particle_generations: i32,
    /// Runtime particle skip mask copied from DynamicGameLODInfo. C++ `m_dynamicParticleSkipMask`.
    dynamic_particle_skip_mask: i32,
    /// Debris generated since the last dynamic LOD apply. C++ `m_numDebrisGenerations`.
    num_debris_generations: i32,
    /// Runtime debris skip mask copied from DynamicGameLODInfo. C++ `m_dynamicDebrisSkipMask`.
    dynamic_debris_skip_mask: i32,
    /// Values < 1.0 accelerate deaths. C++ `m_slowDeathScale`.
    slow_death_scale: f32,
    /// Minimum particle priority that may still render. C++ `m_minDynamicParticlePriority`.
    min_dynamic_particle_priority: ParticlePriorityType,
    /// Priorities at/above this never skip. C++ `m_minDynamicParticleSkipPriority`.
    min_dynamic_particle_skip_priority: ParticlePriorityType,
}

impl Default for GameLODManager {
    fn default() -> Self {
        Self::new()
    }
}

impl GameLODManager {
    pub fn new() -> Self {
        Self {
            static_game_lod_info: [
                StaticGameLODInfo::default(),
                StaticGameLODInfo::default(),
                StaticGameLODInfo::default(),
                StaticGameLODInfo::default(),
            ],
            dynamic_game_lod_info: [
                DynamicGameLODInfo::default(),
                DynamicGameLODInfo::default(),
                DynamicGameLODInfo::default(),
                DynamicGameLODInfo::default(),
            ],
            current_static_lod: StaticGameLODLevel::Unknown,
            ideal_static_lod: StaticGameLODLevel::Unknown,
            current_dynamic_lod: DynamicGameLODLevel::High,
            num_particle_generations: 0,
            dynamic_particle_skip_mask: 0,
            num_debris_generations: 0,
            dynamic_debris_skip_mask: 0,
            slow_death_scale: 1.0,
            min_dynamic_particle_priority: ParticlePriorityType::WeaponExplosion,
            min_dynamic_particle_skip_priority: ParticlePriorityType::WeaponExplosion,
        }
    }

    /// Initialize the manager (clear all existing data)
    pub fn init(&mut self) {
        self.static_game_lod_info = [
            StaticGameLODInfo::default(),
            StaticGameLODInfo::default(),
            StaticGameLODInfo::default(),
            StaticGameLODInfo::default(),
        ];
        self.dynamic_game_lod_info = [
            DynamicGameLODInfo::default(),
            DynamicGameLODInfo::default(),
            DynamicGameLODInfo::default(),
            DynamicGameLODInfo::default(),
        ];
        self.current_dynamic_lod = DynamicGameLODLevel::High;
        self.num_particle_generations = 0;
        self.dynamic_particle_skip_mask = 0;
        self.num_debris_generations = 0;
        self.dynamic_debris_skip_mask = 0;
        self.slow_death_scale = 1.0;
        self.min_dynamic_particle_priority = ParticlePriorityType::WeaponExplosion;
        self.min_dynamic_particle_skip_priority = ParticlePriorityType::WeaponExplosion;
    }

    pub fn get_static_lod_level(&self) -> StaticGameLODLevel {
        self.current_static_lod
    }
    pub(crate) fn set_current_static_lod_level(&mut self, level: StaticGameLODLevel) {
        self.current_static_lod = level;
    }
    pub(crate) fn get_ideal_static_lod_level(&self) -> StaticGameLODLevel {
        self.ideal_static_lod
    }
    pub(crate) fn set_ideal_static_lod_level(&mut self, level: StaticGameLODLevel) {
        self.ideal_static_lod = level;
    }

    /// Get static LOD index from name
    /// Matches C++ GameLODManager::getStaticGameLODIndex
    pub fn get_static_game_lod_index(&self, name: &str) -> Option<usize> {
        StaticGameLODLevel::from_str(name).and_then(|level| level.to_index())
    }

    /// Get dynamic LOD index from name
    /// Matches C++ GameLODManager::getDynamicGameLODIndex
    pub fn get_dynamic_game_lod_index(&self, name: &str) -> Option<usize> {
        DynamicGameLODLevel::from_str(name).and_then(|level| level.to_index())
    }

    /// Current dynamic LOD level.
    /// Matches C++ `GameLODManager::getDynamicLODLevel`.
    pub fn get_dynamic_lod_level(&self) -> DynamicGameLODLevel {
        self.current_dynamic_lod
    }

    /// Set the current dynamic LOD level and apply skip masks / death scale.
    /// Matches C++ `GameLODManager::setDynamicLODLevel`.
    pub fn set_dynamic_lod_level(&mut self, level: DynamicGameLODLevel) -> bool {
        if level == DynamicGameLODLevel::Unknown || self.current_dynamic_lod == level {
            return false;
        }
        self.current_dynamic_lod = level;
        self.apply_dynamic_lod_level(level);
        true
    }

    /// Copy skip masks and related runtime fields from the selected DynamicGameLODInfo.
    /// Matches C++ `GameLODManager::applyDynamicLODLevel`.
    fn apply_dynamic_lod_level(&mut self, level: DynamicGameLODLevel) {
        let Some(index) = level.to_index() else {
            return;
        };
        let info = self.dynamic_game_lod_info[index].clone();

        self.num_particle_generations = 0;
        self.dynamic_particle_skip_mask = info.dynamic_particle_skip_mask as i32;

        self.num_debris_generations = 0;
        self.dynamic_debris_skip_mask = info.dynamic_debris_skip_mask as i32;

        self.slow_death_scale = info.slow_death_scale;
        self.min_dynamic_particle_priority = info.min_dynamic_particle_priority;
        self.min_dynamic_particle_skip_priority = info.min_dynamic_particle_skip_priority;
    }

    /// Skip every Nth particle based on the current dynamic LOD mask.
    /// Matches C++ `GameLODManager::isParticleSkipped`:
    /// `return (++m_numParticleGenerations & m_dynamicParticleSkipMask) != m_dynamicParticleSkipMask;`
    ///
    /// Mask 0 never skips (`(++n & 0) != 0` is always false).
    pub fn is_particle_skipped(&mut self) -> bool {
        self.num_particle_generations = self.num_particle_generations.wrapping_add(1);
        (self.num_particle_generations & self.dynamic_particle_skip_mask)
            != self.dynamic_particle_skip_mask
    }

    /// Skip every Nth debris based on the current dynamic LOD mask.
    /// Matches C++ `GameLODManager::isDebrisSkipped`:
    /// `return (++m_numDebrisGenerations & m_dynamicDebrisSkipMask) != m_dynamicDebrisSkipMask;`
    ///
    /// Mask 0 never skips (`(++n & 0) != 0` is always false).
    pub fn is_debris_skipped(&mut self) -> bool {
        self.num_debris_generations = self.num_debris_generations.wrapping_add(1);
        (self.num_debris_generations & self.dynamic_debris_skip_mask)
            != self.dynamic_debris_skip_mask
    }

    /// Runtime debris skip mask (C++ `m_dynamicDebrisSkipMask`).
    pub fn dynamic_debris_skip_mask(&self) -> i32 {
        self.dynamic_debris_skip_mask
    }

    /// Matches C++ `GameLODManager::getSlowDeathScale`.
    pub fn get_slow_death_scale(&self) -> f32 {
        self.slow_death_scale
    }

    /// Matches C++ `GameLODManager::getMinDynamicParticlePriority`.
    pub fn get_min_dynamic_particle_priority(&self) -> ParticlePriorityType {
        self.min_dynamic_particle_priority
    }

    /// Matches C++ `GameLODManager::getMinDynamicParticleSkipPriority`.
    pub fn get_min_dynamic_particle_skip_priority(&self) -> ParticlePriorityType {
        self.min_dynamic_particle_skip_priority
    }

    /// Parse static game LOD definition
    /// Matches C++ INI::parseStaticGameLODDefinition
    pub fn parse_static_game_lod_definition(&mut self, ini: &mut INI) -> INIResult<()> {
        // Read the level name
        let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;

        let index = self
            .get_static_game_lod_index(&name)
            .ok_or(INIError::InvalidData)?;
        let lod_info = &mut self.static_game_lod_info[index];

        // Parse fields until End
        loop {
            ini.read_line()?;
            let tokens = ini.get_line_tokens();
            if tokens.iter().any(|token| token.eq_ignore_ascii_case("End")) {
                break;
            }
            if ini.is_eof() {
                return Err(INIError::MissingEndToken);
            }
            if tokens.is_empty() {
                continue;
            }
            let (key, value_str) = ini_field_key_value(&tokens);

            // Parse fields based on C++ TheStaticGameLODFieldParseTable
            match key.to_ascii_lowercase().as_str() {
                "minimumfps" => {
                    lod_info.min_fps = INI::parse_int(value_str)?;
                }
                "minimumprocessorfps" => {
                    lod_info.min_processor_fps = INI::parse_int(value_str)?;
                }
                "samplecount2d" => {
                    lod_info.sample_count_2d = INI::parse_int(value_str)?;
                }
                "samplecount3d" => {
                    lod_info.sample_count_3d = INI::parse_int(value_str)?;
                }
                "streamcount" => {
                    lod_info.stream_count = INI::parse_int(value_str)?;
                }
                "maxparticlecount" => {
                    lod_info.max_particle_count = INI::parse_int(value_str)?;
                }
                "useshadowvolumes" => {
                    lod_info.use_shadow_volumes = parse_cpp_yes_no_bool(value_str)?;
                }
                "useshadowdecals" => {
                    lod_info.use_shadow_decals = parse_cpp_yes_no_bool(value_str)?;
                }
                "usecloudmap" => {
                    lod_info.use_cloud_map = parse_cpp_yes_no_bool(value_str)?;
                }
                "uselightmap" => {
                    lod_info.use_light_map = parse_cpp_yes_no_bool(value_str)?;
                }
                "showsoftwateredge" => {
                    lod_info.show_soft_water_edge = parse_cpp_yes_no_bool(value_str)?;
                }
                "maxtanktrackedges" => {
                    lod_info.max_tank_track_edges = INI::parse_int(value_str)?;
                }
                "maxtanktrackopaqueedges" => {
                    lod_info.max_tank_track_opaque_edges = INI::parse_int(value_str)?;
                }
                "maxtanktrackfadedelay" => {
                    lod_info.max_tank_track_fade_delay = INI::parse_int(value_str)?;
                }
                "usebuildupscaffolds" => {
                    lod_info.use_buildup_scaffolds = parse_cpp_yes_no_bool(value_str)?;
                }
                "usetreesway" => {
                    lod_info.use_tree_sway = parse_cpp_yes_no_bool(value_str)?;
                }
                "useemissivenightmaterials" => {
                    lod_info.use_emissive_night_materials = parse_cpp_yes_no_bool(value_str)?;
                }
                "useheateffects" => {
                    lod_info.use_heat_effects = parse_cpp_yes_no_bool(value_str)?;
                }
                "texturereductionfactor" => {
                    lod_info.texture_reduction = INI::parse_int(value_str)?;
                }
                _ => {
                    // Unknown field - silently ignore like C++
                }
            }
        }

        Ok(())
    }

    /// Parse dynamic game LOD definition
    /// Matches C++ INI::parseDynamicGameLODDefinition
    pub fn parse_dynamic_game_lod_definition(&mut self, ini: &mut INI) -> INIResult<()> {
        // Read the level name
        let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;

        let index = self
            .get_dynamic_game_lod_index(&name)
            .ok_or(INIError::InvalidData)?;
        let lod_info = &mut self.dynamic_game_lod_info[index];

        // Parse fields until End. The retail file's last End has no newline,
        // so EOF is set on that same read; recognize End before treating EOF
        // as a missing terminator. C++ also splits `Key=Value`.
        loop {
            ini.read_line()?;
            let tokens = ini.get_line_tokens();
            if tokens.iter().any(|token| token.eq_ignore_ascii_case("End")) {
                break;
            }
            if ini.is_eof() {
                return Err(INIError::MissingEndToken);
            }
            if tokens.is_empty() {
                continue;
            }
            let (key, value_str) = ini_field_key_value(&tokens);

            // Parse fields based on C++ TheDynamicGameLODFieldParseTable
            match key.to_ascii_lowercase().as_str() {
                "minimumfps" => {
                    lod_info.min_fps = INI::parse_int(value_str)?;
                }
                "particleskipmask" => {
                    lod_info.dynamic_particle_skip_mask = parse_cpp_int_bits_as_u32(value_str)?;
                }
                "debrisskipmask" => {
                    lod_info.dynamic_debris_skip_mask = parse_cpp_int_bits_as_u32(value_str)?;
                }
                "slowdeathscale" => {
                    lod_info.slow_death_scale = INI::parse_real(value_str)?;
                }
                "minparticlepriority" => {
                    lod_info.min_dynamic_particle_priority =
                        ParticlePriorityType::parse_cpp_index_list_token(value_str)
                            .ok_or(INIError::InvalidData)?;
                }
                "minparticleskippriority" => {
                    lod_info.min_dynamic_particle_skip_priority =
                        ParticlePriorityType::parse_cpp_index_list_token(value_str)
                            .ok_or(INIError::InvalidData)?;
                }
                _ => {
                    // Unknown field - silently ignore like C++
                }
            }
        }

        Ok(())
    }

}

// ============================================================================
// Global Instance Management
// ============================================================================

/// Get the global Game LOD Manager (read access)

/// Get the global Game LOD Manager (write access)
/// Initialize the global Game LOD Manager
/// C++ `TheGameLODManager->isParticleSkipped()`.
pub fn is_particle_skipped() -> bool {
    get_game_lod_manager_mut().is_particle_skipped()
}

/// C++ `TheGameLODManager->isDebrisSkipped()`.
/// OCL generic-debris spawn should skip when this returns true.
pub fn is_debris_skipped() -> bool {
    get_game_lod_manager_mut().is_debris_skipped()
}

/// C++ `TheGameLODManager->setDynamicLODLevel(level)`.
pub fn set_dynamic_lod_level(level: DynamicGameLODLevel) -> bool {
    get_game_lod_manager_mut().set_dynamic_lod_level(level)
}

/// C++ `TheGameLODManager->getDynamicLODLevel()`.
pub fn get_dynamic_lod_level() -> DynamicGameLODLevel {
    get_game_lod_manager().get_dynamic_lod_level()
}

// ============================================================================
// INI Parser Functions
// ============================================================================

fn ini_game_lod_cell() -> std::sync::Arc<parking_lot::RwLock<GameLODManager>> {
    std::sync::Arc::clone(&crate::common::common_services::common_services().ini.game_lod)
}

pub fn get_game_lod_manager() -> OwnedReadGuard<GameLODManager> {
    let cell = ini_game_lod_cell();
    cell.read_arc()
}

pub fn get_game_lod_manager_mut() -> OwnedWriteGuard<GameLODManager> {
    let cell = ini_game_lod_cell();
    cell.write_arc()
}

pub fn init_game_lod_manager() {
    ini_game_lod_cell().write().init();
}

/// Parse StaticGameLOD block from INI
/// This is the main entry point for the INI parser
/// Matches C++ INI::parseStaticGameLODDefinition
pub fn parse_static_game_lod_definition(ini: &mut INI) -> Result<(), String> {
    let mut manager = get_game_lod_manager_mut();
    manager
        .parse_static_game_lod_definition(ini)
        .map_err(|e| format!("StaticGameLOD parse error: {:?}", e))
}

/// Parse DynamicGameLOD block from INI
/// This is the main entry point for the INI parser
/// Matches C++ INI::parseDynamicGameLODDefinition
pub fn parse_dynamic_game_lod_definition(ini: &mut INI) -> Result<(), String> {
    let mut manager = get_game_lod_manager_mut();
    manager
        .parse_dynamic_game_lod_definition(ini)
        .map_err(|e| format!("DynamicGameLOD parse error: {:?}", e))
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
#[path = "ini_game_lod/tests.rs"]
mod tests;
