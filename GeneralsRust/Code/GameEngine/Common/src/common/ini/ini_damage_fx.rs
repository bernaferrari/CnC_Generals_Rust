//! INI parsing for DamageFX definitions
//!
//! This module handles parsing DamageFX entries from INI files.
//! DamageFX describes how objects react to taking damage (audio/visual effects).
//!
//! Author: Steven Johnson, November 2001
//! Rust port: 2025

use crate::common::common_services::{CommonServices, common_services, with_common_services};
use crate::common::owned_lock::{OwnedReadGuard, OwnedWriteGuard};
use std::collections::HashMap;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::common::audio::AudioEventRts;
use crate::common::audio::game_audio::{get_global_audio_manager, initialize_global_audio_manager};
use crate::common::game_common::ObjectShroudStatus;
use crate::common::ini::ini::{FieldParse, INI, INIError, INIResult};
use crate::common::ini::ini_fx_list::{
    FXNugget, fx_list_obj_runtime_on, fx_obj_is_visible_with_runtime,
    record_dispatched_fx_nugget_on,
};

/// Damage types enum
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DamageType {
    Explosion = 0,
    Crush = 1,
    ArmorPiercing = 2,
    SmallArms = 3,
    Gattling = 4,
    Radiation = 5,
    Flame = 6,
    Laser = 7,
    Sniper = 8,
    Poison = 9,
    Healing = 10,
    Unresistable = 11,
    Water = 12,
    Deploy = 13,
    Surrender = 14,
    Hack = 15,
    KillPilot = 16,
    Penalty = 17,
    Falling = 18,
    Melee = 19,
    Disarm = 20,
    HazardCleanup = 21,
    ParticleBeam = 22,
    Toppling = 23,
    InfantryMissile = 24,
    AuroraBomb = 25,
    LandMine = 26,
    JetMissiles = 27,
    StealthJetMissiles = 28,
    MolotovCocktail = 29,
    ComancheVulcan = 30,
    SubdualMissile = 31,
    SubdualVehicle = 32,
    SubdualBuilding = 33,
    SubdualUnresistable = 34,
    Microwave = 35,
    KillGarrisoned = 36,
    Status = 37,
}

/// Level count for different damage intensities
pub const LEVEL_COUNT: usize = 4;

/// C++ `MAX_BONE_POINTS` in FXListAtBonePosFXNugget (FXList.cpp:732).
pub const FX_LIST_AT_BONE_POS_MAX_BONE_POINTS: usize = 40;

/// Bone-point query matching C++
/// `Drawable::getCurrentClientBonePositions(name, start, pos[], mtx[], max)`:
/// `start == 0` is the unadorned bone name only, `start >= 1` walks
/// `Name01`.. up to `max_bones` points. Each entry is (bonePos, boneMtx
/// column-major 4x4).
pub type FxBonePosQuery =
    fn(object_id: u32, bone_name: &str, start: i32, max_bones: usize) -> Vec<([f32; 3], [f32; 16])>;

/// Register the live client bone-point query (C++ FXList.cpp:711-728).
pub fn register_fx_bone_pos_runtime(query: FxBonePosQuery) {
    let services = crate::common::common_services::common_services();
    *services
        .system
        .fx_bone_pos_runtime
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(query);
}

pub fn clear_fx_bone_pos_runtime() {
    let services = crate::common::common_services::common_services();
    *services
        .system
        .fx_bone_pos_runtime
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = None;
}

pub fn fx_bone_pos_runtime() -> Option<FxBonePosQuery> {
    fx_bone_pos_runtime_on(&common_services())
}

fn fx_bone_pos_runtime_on(services: &CommonServices) -> Option<FxBonePosQuery> {
    *services
        .system
        .fx_bone_pos_runtime
        .lock()
        .unwrap_or_else(|p| p.into_inner())

}

pub const DAMAGE_NUM_TYPES: usize = 38;

/// FX list reference (stores FX list name for lazy resolution against FXListStore).
pub type ConstFXListPtr = Option<String>;

/// Object trait for damage source/victim
pub trait Object {
    fn get_name(&self) -> &str;
    fn get_id(&self) -> u32;
    fn get_veterancy_level(&self) -> usize {
        0
    }
    /// C++ `Object::getShroudedStatus`. Default None = unknown (treated visible).
    fn get_shrouded_status(&self) -> Option<ObjectShroudStatus> {
        None
    }
}

/// Individual damage FX configuration for a specific damage type and level
#[derive(Debug, Clone)]
pub struct DamageFXEntry {
    /// Damage threshold for using major FX instead of minor FX
    pub amount_for_major_fx: f32,
    /// Major damage FX list to execute
    pub major_damage_fx_list: ConstFXListPtr,
    /// Minor damage FX list to execute
    pub minor_damage_fx_list: ConstFXListPtr,
    /// Throttle time to prevent FX spam
    pub damage_fx_throttle_time: u32,
}

impl Default for DamageFXEntry {
    fn default() -> Self {
        Self {
            amount_for_major_fx: 0.0,
            major_damage_fx_list: None,
            minor_damage_fx_list: None,
            damage_fx_throttle_time: 0,
        }
    }
}

/// A DamageFX object describes how an object reacts to taking damage
///
/// Every unit with a Body module has a DamageFX object. When it receives damage,
/// it asks its DamageFX module to produce an appropriate a/v effect, which can
/// vary by type of damage and amount ("minor" or "major").
///
/// Notes:
/// - Every damage type can have a "minor" and/or "major" effect
/// - If damage exceeds threshold or no "minor" effect exists, major effect is used
/// - DamageFX is shared between multiple units; there should be only one instance
/// - All methods are immutable to enforce thread safety
#[derive(Debug, Clone)]
pub struct DamageFX {
    /// FX entries for each damage type and level
    dfx: [[DamageFXEntry; LEVEL_COUNT]; DAMAGE_NUM_TYPES],
}

impl Default for DamageFX {
    fn default() -> Self {
        Self {
            dfx: std::array::from_fn(|_| std::array::from_fn(|_| DamageFXEntry::default())),
        }
    }
}

impl DamageFX {
    /// Create a new DamageFX instance
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear all damage FX data
    pub fn clear(&mut self) {
        self.dfx = std::array::from_fn(|_| std::array::from_fn(|_| DamageFXEntry::default()));
    }

    /// Execute damage FX for specified damage type and amount
    ///
    /// # Arguments
    /// * `damage_type` - Type of damage taken
    /// * `damage_amount` - Amount of damage
    /// * `source` - Optional damage source object
    /// * `victim` - Optional victim object
    pub fn do_damage_fx(
        &self,
        damage_type: DamageType,
        damage_amount: f32,
        source: Option<&dyn Object>,
        victim: Option<&dyn Object>,
    ) {
        if let Some(fx_list) = self.get_damage_fx_list(damage_type, damage_amount, source) {
            Self::execute_selected_fx_list(&fx_list, source, victim);
        }
    }

    /// Execute an already selected list through the existing client runtime
    /// and Common fallback. Selection/throttle owners can release definition
    /// guards before admitting synchronous FX callbacks.
    pub fn execute_selected_fx_list(
        fx_list_name: &str,
        source: Option<&dyn Object>,
        victim: Option<&dyn Object>,
    ) {
        Self::execute_selected_fx_list_on(&common_services(), fx_list_name, source, victim);
    }

    /// Select the runtime, visibility, definitions and nested lists on the
    /// receiving engine, without publishing its services for the traversal.
    pub fn execute_selected_fx_list_on(
        services: &Arc<CommonServices>,
        fx_list_name: &str,
        source: Option<&dyn Object>,
        victim: Option<&dyn Object>,
    ) {
        Self::execute_selected_fx_list_with_sound(services, fx_list_name, source, victim, &mut |name, target| {
            // Only standalone admission still needs the legacy audio manager.
            with_common_services(services, || Self::play_sound_nugget(name, target));
        });
    }

    /// Run the receiving catalog and emit fallback sounds at their authored
    /// nugget positions in the walk. A registered runtime that handles the
    /// list owns playback and bypasses the fallback callback.
    pub fn execute_selected_fx_list_with_sound(
        services: &CommonServices,
        fx_list_name: &str,
        source: Option<&dyn Object>,
        victim: Option<&dyn Object>,
        emit_sound: &mut dyn FnMut(&str, Option<u32>),
    ) {
        // C++ DamageFX.cpp:73 calls FXList::doFXObj with victim, then source.
        let victim_id = victim.map(|obj| obj.get_id());
        let source_id = source.map(|obj| obj.get_id());
        let victim_shroud = victim.and_then(|obj| obj.get_shrouded_status());
        let runtime = fx_list_obj_runtime_on(services);

        if runtime
            .as_ref()
            .is_some_and(|runtime| runtime.do_fx_obj(fx_list_name, victim_id, source_id))
        {
            return;
        }

        // Release the catalog read before a nugget can dispatch a nested list
        // or reenter the receiving engine through an authored callback.
        let fx_list = services.ini.fx_list.read().find_shared(fx_list_name);
        let Some(fx_list) = fx_list else {
            return;
        };
        if !fx_obj_is_visible_with_runtime(victim_id, victim_shroud, || {
            fx_list_obj_runtime_on(services)
        }) {
            return;
        }

        for nugget in &fx_list.nuggets {
            Self::dispatch_nugget(services, nugget, source, victim, emit_sound);
        }
    }

    /// C++ `FXListAtBonePosFXNugget::doFXObj` (FXList.cpp:681-735): walk the
    /// victim's `BoneName` then `BoneName01`..`BoneName40` bone points and run
    /// the nested FXList at each bone. Returns false when no bone runtime is
    /// registered or the victim exposes no bones (caller falls back).
    fn execute_fx_list_at_bones(
        services: &CommonServices,
        nested: &str,
        bone_name: &str,
        victim: Option<&dyn Object>,
        emit_sound: &mut dyn FnMut(&str, Option<u32>),
    ) -> bool {
        if bone_name.is_empty() {
            return false;
        }
        let Some(query) = fx_bone_pos_runtime_on(services) else {
            return false;
        };
        let Some(victim) = victim else {
            return false;
        };
        let mut any = false;
        for start in [0, 1] {
            let bones = query(
                victim.get_id(),
                bone_name,
                start,
                FX_LIST_AT_BONE_POS_MAX_BONE_POINTS,
            );
            for _ in bones {
                Self::execute_selected_fx_list_with_sound(services, nested, None, Some(victim), emit_sound);
                any = true;
            }
        }
        any
    }

    fn dispatch_nugget(
        services: &CommonServices,
        nugget: &FXNugget,
        source: Option<&dyn Object>,
        victim: Option<&dyn Object>,
        emit_sound: &mut dyn FnMut(&str, Option<u32>),
    ) {
        record_dispatched_fx_nugget_on(services, nugget.dispatched_kind());
        match nugget {
            FXNugget::Sound { name } => {
                let name = name.as_str();
                if !name.is_empty() && !name.eq_ignore_ascii_case("NoSound") {
                    emit_sound(name, victim.or(source).map(Object::get_id));
                }
            }
            FXNugget::FXListAtBonePos {
                fx_name, bone_name, ..
            } => {
                let nested = fx_name.as_str();
                if !nested.is_empty() && !nested.eq_ignore_ascii_case("None") {
                    // C++ FXList.cpp:690-696 — doFxAtBones(primary, 0) then
                    // (primary, 1) walking BoneName, BoneName01…BoneName40.
                    // C++ doFxAtBones only runs the nested list per bone point
                    // found on the drawable; no drawable / no bones runs nothing
                    // (no body-center substitute).
                    let _ = Self::execute_fx_list_at_bones(
                        services, nested, bone_name.as_str(), victim, emit_sound,
                    );
                }
            }
            FXNugget::Tracer { .. }
            | FXNugget::RayEffect { .. }
            | FXNugget::LightPulse { .. }
            | FXNugget::ViewShake { .. }
            | FXNugget::TerrainScorch { .. }
            | FXNugget::ParticleSystem { .. } => {
                // C++ runs these in FXList.cpp:799-803 (Tracer 137-191,
                // RayEffect 260-288, LightPulse 304-338, ViewShake 341-381,
                // TerrainScorch 384-441, ParticleSystem 474-662); every kind
                // visits here and is recorded. Rendering stays owned by the
                // registered GameClient FXList::doFXObj runner.
            }
        }
    }

    fn play_sound_nugget(sound_name: &str, target: Option<u32>) {
        let mut event = AudioEventRts::with_event_name(sound_name);
        if let Some(target) = target {
            event.set_object_id(target);
        }

        let manager = get_global_audio_manager().unwrap_or_else(initialize_global_audio_manager);
        let mut manager = manager.lock().expect("audio manager mutex poisoned");
        if let Some(info) = manager
            .find_audio_event_info(event.get_event_name())
            .or_else(|| manager.new_audio_event_info(event.get_event_name().to_string()))
        {
            event.set_audio_event_info(info.clone());
            event.set_volume(info.volume);
        }
        let _ = manager.add_audio_event(&event);
    }

    /// Get throttle time for damage FX
    pub fn get_damage_fx_throttle_time(
        &self,
        damage_type: DamageType,
        source: Option<&dyn Object>,
    ) -> u32 {
        let type_index = self.damage_type_to_index(damage_type);
        if type_index < DAMAGE_NUM_TYPES {
            let level_index = source
                .map(|obj| obj.get_veterancy_level())
                .unwrap_or(0)
                .min(LEVEL_COUNT.saturating_sub(1));
            self.dfx[type_index][level_index].damage_fx_throttle_time
        } else {
            0
        }
    }

    /// Get appropriate FX list for damage type and amount
    pub fn get_damage_fx_list(
        &self,
        damage_type: DamageType,
        damage_amount: f32,
        source: Option<&dyn Object>,
    ) -> ConstFXListPtr {
        if damage_amount == 0.0 {
            return None;
        }

        let type_index = self.damage_type_to_index(damage_type);
        if type_index >= DAMAGE_NUM_TYPES {
            return None;
        }

        let level_index = source
            .map(|obj| obj.get_veterancy_level())
            .unwrap_or(0)
            .min(LEVEL_COUNT.saturating_sub(1));
        let entry = &self.dfx[type_index][level_index];

        // Choose major or minor FX based on damage amount
        if damage_amount >= entry.amount_for_major_fx {
            entry.major_damage_fx_list.clone()
        } else {
            entry.minor_damage_fx_list.clone()
        }
    }

    /// Install major/minor FXList names for every veterancy slot of `damage_type`.
    pub fn set_major_minor_fx(
        &mut self,
        damage_type: DamageType,
        major: Option<String>,
        minor: Option<String>,
        amount_for_major_fx: f32,
    ) {
        let type_index = self.damage_type_to_index(damage_type);
        if type_index >= DAMAGE_NUM_TYPES {
            return;
        }
        for level in 0..LEVEL_COUNT {
            self.dfx[type_index][level].major_damage_fx_list = major.clone();
            self.dfx[type_index][level].minor_damage_fx_list = minor.clone();
            self.dfx[type_index][level].amount_for_major_fx = amount_for_major_fx;
        }
    }

    /// Install major/minor FXList for one veterancy slot (C++ m_dfx[dt][v]).
    pub fn set_major_minor_fx_at_level(
        &mut self,
        damage_type: DamageType,
        level: usize,
        major: Option<String>,
        minor: Option<String>,
        amount_for_major_fx: f32,
    ) {
        let type_index = self.damage_type_to_index(damage_type);
        if type_index >= DAMAGE_NUM_TYPES || level >= LEVEL_COUNT {
            return;
        }
        self.dfx[type_index][level].major_damage_fx_list = major;
        self.dfx[type_index][level].minor_damage_fx_list = minor;
        self.dfx[type_index][level].amount_for_major_fx = amount_for_major_fx;
    }

    /// Convert damage type to array index
    fn damage_type_to_index(&self, damage_type: DamageType) -> usize {
        damage_type as usize
    }

    /// Parse damage FX entry from INI.
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), String> {
        ini.init_from_ini_with_fields(self, FIELD_PARSE_TABLE)
            .map_err(|error| error.to_string())
    }
}

const DAMAGE_TYPE_NAMES: &[(&str, DamageType)] = &[
    ("EXPLOSION", DamageType::Explosion),
    ("CRUSH", DamageType::Crush),
    ("ARMOR_PIERCING", DamageType::ArmorPiercing),
    ("SMALL_ARMS", DamageType::SmallArms),
    ("GATTLING", DamageType::Gattling),
    ("RADIATION", DamageType::Radiation),
    ("FLAME", DamageType::Flame),
    ("LASER", DamageType::Laser),
    ("SNIPER", DamageType::Sniper),
    ("POISON", DamageType::Poison),
    ("HEALING", DamageType::Healing),
    ("UNRESISTABLE", DamageType::Unresistable),
    ("WATER", DamageType::Water),
    ("DEPLOY", DamageType::Deploy),
    ("SURRENDER", DamageType::Surrender),
    ("HACK", DamageType::Hack),
    ("KILLPILOT", DamageType::KillPilot),
    ("KILL_PILOT", DamageType::KillPilot),
    ("PENALTY", DamageType::Penalty),
    ("FALLING", DamageType::Falling),
    ("MELEE", DamageType::Melee),
    ("DISARM", DamageType::Disarm),
    ("HAZARD_CLEANUP", DamageType::HazardCleanup),
    ("PARTICLE_BEAM", DamageType::ParticleBeam),
    ("TOPPLING", DamageType::Toppling),
    ("INFANTRY_MISSILE", DamageType::InfantryMissile),
    ("AURORA_BOMB", DamageType::AuroraBomb),
    ("LAND_MINE", DamageType::LandMine),
    ("JET_MISSILES", DamageType::JetMissiles),
    ("STEALTHJET_MISSILES", DamageType::StealthJetMissiles),
    ("MOLOTOV_COCKTAIL", DamageType::MolotovCocktail),
    ("COMANCHE_VULCAN", DamageType::ComancheVulcan),
    ("SUBDUAL_MISSILE", DamageType::SubdualMissile),
    ("SUBDUAL_VEHICLE", DamageType::SubdualVehicle),
    ("SUBDUAL_BUILDING", DamageType::SubdualBuilding),
    ("SUBDUAL_UNRESISTABLE", DamageType::SubdualUnresistable),
    ("MICROWAVE", DamageType::Microwave),
    ("KILL_GARRISONED", DamageType::KillGarrisoned),
    ("STATUS", DamageType::Status),
];

const VETERANCY_NAMES: &[&str] = &["REGULAR", "VETERAN", "ELITE", "HEROIC"];

fn parse_damage_index(name: &str) -> Option<usize> {
    let name = name.trim();
    for (candidate, damage_type) in DAMAGE_TYPE_NAMES {
        if name.eq_ignore_ascii_case(candidate) {
            return Some(*damage_type as usize);
        }
    }
    None
}

fn parse_veterancy_index(name: &str) -> Option<usize> {
    for (index, candidate) in VETERANCY_NAMES.iter().enumerate() {
        if name.eq_ignore_ascii_case(candidate) {
            return Some(index.min(LEVEL_COUNT.saturating_sub(1)));
        }
    }
    None
}

fn parse_common_stuff(
    args: &[&str],
    expect_veterancy: bool,
) -> INIResult<(usize, usize, usize, usize, usize)> {
    let mut idx = 0;
    let (vet_first, vet_last) = if expect_veterancy {
        let vet_name = args.get(idx).ok_or(INIError::InvalidData)?;
        idx += 1;
        let vet = parse_veterancy_index(vet_name).ok_or(INIError::InvalidData)?;
        (vet, vet)
    } else {
        (0, LEVEL_COUNT.saturating_sub(1))
    };

    let damage_name = args.get(idx).ok_or(INIError::InvalidData)?;
    idx += 1;

    let (damage_first, damage_last) = if damage_name.eq_ignore_ascii_case("Default") {
        (0, DAMAGE_NUM_TYPES.saturating_sub(1))
    } else {
        let damage = parse_damage_index(damage_name).ok_or(INIError::InvalidData)?;
        (damage, damage)
    };

    Ok((vet_first, vet_last, damage_first, damage_last, idx))
}

fn parse_fx_list_name(args: &[&str]) -> INIResult<Option<String>> {
    if args.is_empty() {
        return Err(INIError::InvalidData);
    }

    let joined = args.join(" ");
    let name = INI::parse_ascii_string(&joined)?;
    if name.eq_ignore_ascii_case("None") || name.eq_ignore_ascii_case("NULL") {
        return Ok(None);
    }
    Ok(Some(name))
}

fn parse_amount_common(
    damage_fx: &mut DamageFX,
    args: &[&str],
    expect_veterancy: bool,
) -> INIResult<()> {
    let (vet_first, vet_last, damage_first, damage_last, idx) =
        parse_common_stuff(args, expect_veterancy)?;
    let value = args.get(idx).ok_or(INIError::InvalidData)?;
    let amount = value.parse::<f32>().map_err(|_| INIError::InvalidData)?;

    for damage_index in damage_first..=damage_last {
        for vet_index in vet_first..=vet_last {
            damage_fx.dfx[damage_index][vet_index].amount_for_major_fx = amount;
        }
    }
    Ok(())
}

fn parse_major_common(
    damage_fx: &mut DamageFX,
    args: &[&str],
    expect_veterancy: bool,
) -> INIResult<()> {
    let (vet_first, vet_last, damage_first, damage_last, idx) =
        parse_common_stuff(args, expect_veterancy)?;
    let fx_list = parse_fx_list_name(&args[idx..])?;

    for damage_index in damage_first..=damage_last {
        for vet_index in vet_first..=vet_last {
            damage_fx.dfx[damage_index][vet_index].major_damage_fx_list = fx_list.clone();
        }
    }
    Ok(())
}

fn parse_minor_common(
    damage_fx: &mut DamageFX,
    args: &[&str],
    expect_veterancy: bool,
) -> INIResult<()> {
    let (vet_first, vet_last, damage_first, damage_last, idx) =
        parse_common_stuff(args, expect_veterancy)?;
    let fx_list = parse_fx_list_name(&args[idx..])?;

    for damage_index in damage_first..=damage_last {
        for vet_index in vet_first..=vet_last {
            damage_fx.dfx[damage_index][vet_index].minor_damage_fx_list = fx_list.clone();
        }
    }
    Ok(())
}

fn parse_time_common(
    damage_fx: &mut DamageFX,
    args: &[&str],
    expect_veterancy: bool,
) -> INIResult<()> {
    let (vet_first, vet_last, damage_first, damage_last, idx) =
        parse_common_stuff(args, expect_veterancy)?;
    let value = args.get(idx).ok_or(INIError::InvalidData)?;
    // C++ DamageFX.cpp:223-224 parseTime → INI::parseDurationUnsignedInt
    // (INI.cpp:1693-1697) = ceil(msec * 30 / 1000).
    let throttle = INI::parse_duration_unsigned_int(value)?;

    for damage_index in damage_first..=damage_last {
        for vet_index in vet_first..=vet_last {
            damage_fx.dfx[damage_index][vet_index].damage_fx_throttle_time = throttle;
        }
    }
    Ok(())
}

pub fn parse_amount(_ini: &mut INI, damage_fx: &mut DamageFX, args: &[&str]) -> INIResult<()> {
    parse_amount_common(damage_fx, args, false)
}

pub fn parse_major_fx_list(
    _ini: &mut INI,
    damage_fx: &mut DamageFX,
    args: &[&str],
) -> INIResult<()> {
    parse_major_common(damage_fx, args, false)
}

pub fn parse_minor_fx_list(
    _ini: &mut INI,
    damage_fx: &mut DamageFX,
    args: &[&str],
) -> INIResult<()> {
    parse_minor_common(damage_fx, args, false)
}

pub fn parse_time(_ini: &mut INI, damage_fx: &mut DamageFX, args: &[&str]) -> INIResult<()> {
    parse_time_common(damage_fx, args, false)
}

pub fn parse_veterancy_amount(
    _ini: &mut INI,
    damage_fx: &mut DamageFX,
    args: &[&str],
) -> INIResult<()> {
    parse_amount_common(damage_fx, args, true)
}

pub fn parse_veterancy_major_fx_list(
    _ini: &mut INI,
    damage_fx: &mut DamageFX,
    args: &[&str],
) -> INIResult<()> {
    parse_major_common(damage_fx, args, true)
}

pub fn parse_veterancy_minor_fx_list(
    _ini: &mut INI,
    damage_fx: &mut DamageFX,
    args: &[&str],
) -> INIResult<()> {
    parse_minor_common(damage_fx, args, true)
}

pub fn parse_veterancy_time(
    _ini: &mut INI,
    damage_fx: &mut DamageFX,
    args: &[&str],
) -> INIResult<()> {
    parse_time_common(damage_fx, args, true)
}

pub const FIELD_PARSE_TABLE: &[FieldParse<DamageFX>] = &[
    FieldParse {
        token: "AmountForMajorFX",
        parse: parse_amount,
    },
    FieldParse {
        token: "MajorFX",
        parse: parse_major_fx_list,
    },
    FieldParse {
        token: "MinorFX",
        parse: parse_minor_fx_list,
    },
    FieldParse {
        token: "ThrottleTime",
        parse: parse_time,
    },
    FieldParse {
        token: "VeterancyAmountForMajorFX",
        parse: parse_veterancy_amount,
    },
    FieldParse {
        token: "VeterancyMajorFX",
        parse: parse_veterancy_major_fx_list,
    },
    FieldParse {
        token: "VeterancyMinorFX",
        parse: parse_veterancy_minor_fx_list,
    },
    FieldParse {
        token: "VeterancyThrottleTime",
        parse: parse_veterancy_time,
    },
];

/// Store for managing all DamageFX instances in the game
///
/// The "store" used to hold all DamageFXs in existence. Usually used when creating
/// an Object (actually, a Body module), but can be used at any time after that.
/// It is explicitly OK to swap an Object's DamageFX out at any given time.
#[derive(Debug, Clone)]
pub struct DamageFXStore {
    /// Map of DamageFX instances by name
    damage_fx_map: HashMap<String, DamageFX>,
}

impl Default for DamageFXStore {
    fn default() -> Self {
        Self::new()
    }
}

impl DamageFXStore {
    /// Create a new DamageFXStore
    pub fn new() -> Self {
        Self {
            damage_fx_map: HashMap::new(),
        }
    }

    /// Apply authored rows to this catalog without publishing a global store.
    /// Each redefinition starts cleared, as in DamageFXStore::parseDamageFXDefinition.
    /// A malformed DamageFX definition leaves the receiving catalog unchanged.
    pub fn apply_source(&mut self, source: &str) -> INIResult<usize> {
        let mut candidate = self.clone();
        let mut ini = INI::new();
        let count = ini.with_inline_source(source, |ini| {
            let mut count = 0;
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    break;
                }
                let tokens = ini.get_line_tokens();
                if tokens
                    .first()
                    .is_some_and(|key| key.eq_ignore_ascii_case("DamageFX"))
                    && tokens.get(1) != Some(&"=")
                {
                    let (name, definition) =
                        Self::parse_entry(ini).map_err(|_| INIError::InvalidData)?;
                    candidate.add_damage_fx(name, definition);
                    count += 1;
                } else if !tokens.is_empty() {
                    ini.skip_current_definition()?;
                }
            }
            Ok(count)
        })?;
        *self = candidate;
        Ok(count)
    }

    /// C++ DamageFXStore::init is empty — parsed definitions survive.
    pub fn init(&mut self) {}

    /// C++ DamageFXStore::reset is empty — the map is not a per-match table.
    pub fn reset(&mut self) {}

    /// Update the damage FX store (called per frame)
    pub fn update(&mut self) {
        // Update logic here if needed
    }

    /// Find DamageFX by name
    ///
    /// # Arguments
    /// * `name` - Name of the DamageFX to find
    ///
    /// # Returns
    /// Reference to the DamageFX if found, None otherwise
    pub fn find_damage_fx(&self, name: &str) -> Option<&DamageFX> {
        self.damage_fx_map.get(name)
    }

    /// Add or update a DamageFX in the store
    pub fn add_damage_fx(&mut self, name: String, damage_fx: DamageFX) {
        self.damage_fx_map.insert(name, damage_fx);
    }

    /// Remove a DamageFX from the store
    pub fn remove_damage_fx(&mut self, name: &str) -> Option<DamageFX> {
        self.damage_fx_map.remove(name)
    }

    /// Get all DamageFX names
    pub fn get_damage_fx_names(&self) -> Vec<&String> {
        self.damage_fx_map.keys().collect()
    }

    fn parse_entry(ini: &mut INI) -> Result<(String, DamageFX), String> {
        let tokens = ini.get_line_tokens();
        let name = tokens
            .iter()
            .skip(1)
            .find(|token| **token != "=")
            .ok_or_else(|| "Expected DamageFX name".to_string())?
            .to_string();

        let mut damage_fx = DamageFX::new();
        damage_fx.clear();
        damage_fx.parse_from_ini(ini)?;

        Ok((name, damage_fx))
    }

    /// Parse DamageFX definition from INI into the compatibility registry.
    pub fn parse_damage_fx_definition(ini: &mut INI) -> Result<(), String> {
        let (name, damage_fx) = Self::parse_entry(ini)?;

        if let Some(mut store) = get_damage_fx_store_mut() {
            store.add_damage_fx(name, damage_fx);
        }

        Ok(())
    }
}

/// Initialize the global damage FX store

/// Get reference to global damage FX store
/// Get mutable reference to global damage FX store

fn ini_damage_fx_cell() -> Option<std::sync::Arc<parking_lot::RwLock<DamageFXStore>>> {
    // Fail closed when CommonServices is unbound (unit combat paths).
    crate::common::common_services::try_common_services()
        .map(|services| std::sync::Arc::clone(&services.ini.damage_fx))
}

/// Initialize the damage FX store on the published CommonServices.
pub fn init_global_damage_fx_store() {
    let Some(cell) = ini_damage_fx_cell() else {
        return;
    };
    let mut guard = cell.write();
    guard.init();
}

/// Get reference to the instance damage FX store
pub fn get_damage_fx_store() -> Option<OwnedReadGuard<DamageFXStore>> {
    let cell = ini_damage_fx_cell()?;
    Some(cell.read_arc())
}

/// Get mutable reference to the instance damage FX store
pub fn get_damage_fx_store_mut() -> Option<OwnedWriteGuard<DamageFXStore>> {
    let cell = ini_damage_fx_cell()?;
    Some(cell.write_arc())
}

/// INI parsing function (matches C++ interface)
///
/// This is the main entry point for parsing DamageFX definitions from INI files
pub fn parse_damage_fx_definition(ini: &mut INI) -> Result<(), String> {
    DamageFXStore::parse_damage_fx_definition(ini)
}

#[cfg(test)]
mod tests {
    use crate::common::common_services::CommonServicesScope;
    use super::*;

    struct TestObject {
        name: String,
        id: u32,
        shroud: Option<ObjectShroudStatus>,
    }

    impl Object for TestObject {
        fn get_name(&self) -> &str {
            &self.name
        }

        fn get_id(&self) -> u32 {
            self.id
        }

        fn get_shrouded_status(&self) -> Option<ObjectShroudStatus> {
            self.shroud
        }
    }

    fn test_object(name: &str, id: u32) -> TestObject {
        TestObject {
            name: name.to_string(),
            id,
            shroud: None,
        }
    }

    #[test]
    fn test_damage_fx_creation() {
        let damage_fx = DamageFX::new();
        assert_eq!(
            damage_fx.get_damage_fx_throttle_time(DamageType::Explosion, None),
            0
        );
    }

    #[test]
    fn test_damage_fx_store() {
        let mut store = DamageFXStore::new();
        store.init();

        let damage_fx = DamageFX::new();
        store.add_damage_fx("test_fx".to_string(), damage_fx);

        assert!(store.find_damage_fx("test_fx").is_some());
        assert!(store.find_damage_fx("nonexistent").is_none());

        let names = store.get_damage_fx_names();
        assert_eq!(names.len(), 1);
        assert_eq!(names[0], "test_fx");
    }

    #[test]
    fn test_damage_type_mapping() {
        let damage_fx = DamageFX::new();

        // Test all damage types map to valid indices
        assert!(damage_fx.damage_type_to_index(DamageType::Explosion) < DAMAGE_NUM_TYPES);
        assert!(damage_fx.damage_type_to_index(DamageType::ArmorPiercing) < DAMAGE_NUM_TYPES);
        assert!(damage_fx.damage_type_to_index(DamageType::Flame) < DAMAGE_NUM_TYPES);
        assert!(damage_fx.damage_type_to_index(DamageType::Laser) < DAMAGE_NUM_TYPES);
        assert!(damage_fx.damage_type_to_index(DamageType::Sniper) < DAMAGE_NUM_TYPES);
        assert!(damage_fx.damage_type_to_index(DamageType::Poison) < DAMAGE_NUM_TYPES);
        assert!(damage_fx.damage_type_to_index(DamageType::Healing) < DAMAGE_NUM_TYPES);
        assert!(damage_fx.damage_type_to_index(DamageType::Unresistable) < DAMAGE_NUM_TYPES);
    }

    #[test]
    fn zero_damage_returns_no_fx_like_cpp() {
        let mut damage_fx = DamageFX::new();
        let entry = &mut damage_fx.dfx[DamageType::Explosion as usize][0];
        entry.amount_for_major_fx = 0.0;
        entry.major_damage_fx_list = Some("MajorExplosionFX".to_string());
        entry.minor_damage_fx_list = Some("MinorExplosionFX".to_string());

        assert_eq!(
            damage_fx.get_damage_fx_list(DamageType::Explosion, 0.0, None),
            None
        );
    }

    #[test]
    fn throttle_time_parses_msec_as_frames_like_cpp() {
        // C++ DamageFX.cpp:214-224 parseTime → INI::parseDurationUnsignedInt.
        // 1000 msec @ 30 fps = 30 frames (ceil(1000*30/1000)).
        let mut damage_fx = DamageFX::new();
        let mut ini = INI::new();
        parse_time(&mut ini, &mut damage_fx, &["Default", "1000"]).unwrap();
        assert_eq!(
            damage_fx.get_damage_fx_throttle_time(DamageType::Explosion, None),
            30
        );
        let mut one_second = DamageFX::new();
        parse_time(&mut ini, &mut one_second, &["Default", "1s"]).unwrap();
        assert_eq!(
            one_second.get_damage_fx_throttle_time(DamageType::Explosion, None),
            30
        );
    }

    #[test]
    fn do_damage_fx_runs_all_nuggets_and_respects_shroud() {
        // C++ DamageFX.cpp:73 → FXList::doFXObj (FXList.cpp:794-804).
        use crate::common::ascii_string::AsciiString;
        use crate::common::ini::ini_fx_list::{
            CameraShakeType, DispatchedFxNugget, FXList, ScorchType, clear_fx_list_obj_runtime,
            get_fx_list_store_mut, take_dispatched_fx_nuggets,
        };

        clear_fx_list_obj_runtime();
        let _ = take_dispatched_fx_nuggets();

        let mut fx_list = FXList::new(AsciiString::from("DamageFX_AllNuggets"));
        fx_list.add_nugget(FXNugget::Sound {
            name: AsciiString::from("BuildingLightDamage"),
        });
        fx_list.add_nugget(FXNugget::LightPulse {
            color: (1.0, 0.0, 0.0),
            radius: 20.0,
            radius_as_percent_of_object_size: 0.0,
            increase_frames: 3,
            decrease_frames: 6,
        });
        fx_list.add_nugget(FXNugget::ViewShake {
            shake_type: CameraShakeType::Normal,
        });
        fx_list.add_nugget(FXNugget::TerrainScorch {
            scorch_type: ScorchType::Scorch1,
            radius: 12.0,
        });
        fx_list.add_nugget(FXNugget::ParticleSystem {
            name: AsciiString::from("Sparks"),
            count: 1,
            offset: (0.0, 0.0, 0.0),
            radius: 0.0.into(),
            height: 0.0.into(),
            initial_delay: 0.0.into(),
            rotate_x: 0.0,
            rotate_y: 0.0,
            rotate_z: 0.0,
            orient_to_object: false,
            ricochet: false,
            attach_to_object: false,
            create_at_ground_height: false,
            use_callers_radius: false,
        });
        get_fx_list_store_mut().add_fx_list(fx_list);

        let mut damage_fx = DamageFX::new();
        damage_fx.dfx[DamageType::Explosion as usize][0].major_damage_fx_list =
            Some("DamageFX_AllNuggets".to_string());

        let source = test_object("Attacker", 1);
        let victim = test_object("Victim", 2);
        damage_fx.do_damage_fx(DamageType::Explosion, 50.0, Some(&source), Some(&victim));

        let dispatched = crate::common::ini::ini_fx_list::take_dispatched_fx_nuggets();
        assert!(
            dispatched
                .iter()
                .any(|n| matches!(n, DispatchedFxNugget::Sound(_))),
            "Sound nugget must run"
        );
        assert!(
            dispatched.contains(&DispatchedFxNugget::LightPulse),
            "LightPulse must run, not Sound-only"
        );
        assert!(
            dispatched.contains(&DispatchedFxNugget::ViewShake(CameraShakeType::Normal)),
            "ViewShake must run"
        );
        assert!(
            dispatched.contains(&DispatchedFxNugget::TerrainScorch(ScorchType::Scorch1)),
            "TerrainScorch must run"
        );
        assert!(
            dispatched
                .iter()
                .any(|n| matches!(n, DispatchedFxNugget::ParticleSystem(name) if name == "Sparks")),
            "ParticleSystem must run"
        );

        let fogged = TestObject {
            name: "Fogged".to_string(),
            id: 3,
            shroud: Some(ObjectShroudStatus::Fogged),
        };
        damage_fx.do_damage_fx(DamageType::Explosion, 50.0, Some(&source), Some(&fogged));
        assert!(
            take_dispatched_fx_nuggets().is_empty(),
            "C++ FXList.cpp:796 skips every nugget when primary is fogged"
        );
    }

    #[test]
    fn detached_damage_fx_uses_receiving_catalog_for_every_nested_bone() {
        use crate::common::ini::ini_fx_list::{DispatchedFxNugget, FXList, ScorchType};

        fn first_bone(id: u32, name: &str, start: i32, _: usize) -> Vec<([f32; 3], [f32; 16])> {
            assert_eq!((id, name), (7, "Muzzle"));
            if start == 0 {
                vec![([10.0, 0.0, 0.0], [0.0; 16])]
            } else {
                Vec::new()
            }
        }

        let receiving = Arc::new(CommonServices::new());
        let peer = Arc::new(CommonServices::new());
        for (owner, radius, sound) in [(&receiving, 2.0, "ReceivingImpact"), (&peer, 5.0, "PeerImpact")] {
            let mut outer = FXList::new("Outer".into());
            outer.add_nugget(FXNugget::FXListAtBonePos {
                fx_name: "Nested".into(),
                bone_name: "Muzzle".into(),
                orient_to_bone: true,
            });
            let mut nested = FXList::new("Nested".into());
            nested.add_nugget(FXNugget::TerrainScorch {
                scorch_type: if radius < 3.0 { ScorchType::Scorch1 } else { ScorchType::Scorch2 },
                radius,
            });
            nested.add_nugget(FXNugget::Sound { name: sound.into() });
            let mut catalog = owner.ini.fx_list.write();
            catalog.add_fx_list(outer);
            catalog.add_fx_list(nested);
            *owner.system.fx_bone_pos_runtime.lock().unwrap() = Some(first_bone);
        }

        let victim = test_object("Victim", 7);
        with_common_services(&peer, || {
            DamageFX::execute_selected_fx_list_on(&receiving, "Outer", None, Some(&victim));
            assert!(Arc::ptr_eq(&common_services(), &peer));
            assert!(peer.system.dispatched_fx_nuggets.lock().unwrap().is_empty());
            assert!(get_global_audio_manager().is_none());
        });
        assert_eq!(
            *receiving.system.dispatched_fx_nuggets.lock().unwrap(),
            [
                DispatchedFxNugget::FXListAtBonePos("Nested".into()),
                DispatchedFxNugget::TerrainScorch(ScorchType::Scorch1),
                DispatchedFxNugget::Sound("ReceivingImpact".into()),
            ]
        );
        with_common_services(&receiving, || {
            let manager = get_global_audio_manager().expect("receiving audio manager");
            let manager = manager.lock().unwrap();
            assert!(manager.find_audio_event_info("ReceivingImpact").is_some());
            assert!(manager.find_audio_event_info("PeerImpact").is_none());
        });
    }

    #[test]
    fn fx_list_at_bone_pos_without_bones_runs_nothing_at_body_center() {
        // C++ FXList.cpp:681-728: doFxAtBones(primary, 0/1) runs the nested
        // list once per bone point; with no drawable/bones it runs nothing.
        use crate::common::ascii_string::AsciiString;
        use crate::common::ini::ini_fx_list::{
            DispatchedFxNugget, FXList, clear_fx_list_obj_runtime, get_fx_list_store_mut,
            take_dispatched_fx_nuggets,
        };
        let _scope = CommonServicesScope::new();
        clear_fx_list_obj_runtime();
        clear_fx_bone_pos_runtime();
        let _ = take_dispatched_fx_nuggets();

        let mut nested = FXList::new(AsciiString::from("BoneWalk_Nested"));
        nested.add_nugget(FXNugget::ViewShake {
            shake_type: crate::common::ini::ini_fx_list::CameraShakeType::Normal,
        });
        get_fx_list_store_mut().add_fx_list(nested);
        let mut outer = FXList::new(AsciiString::from("BoneWalk_Outer"));
        outer.add_nugget(FXNugget::FXListAtBonePos {
            fx_name: AsciiString::from("BoneWalk_Nested"),
            bone_name: AsciiString::from("Muzzle"),
            orient_to_bone: false,
        });
        get_fx_list_store_mut().add_fx_list(outer);

        let victim = test_object("Victim", 7);
        DamageFX::execute_selected_fx_list("BoneWalk_Outer", None, Some(&victim));
        let dispatched = take_dispatched_fx_nuggets();
        assert!(dispatched.contains(&DispatchedFxNugget::FXListAtBonePos(
            "BoneWalk_Nested".to_string()
        )));
        assert!(
            !dispatched
                .iter()
                .any(|n| matches!(n, DispatchedFxNugget::ViewShake(_))),
            "no bones must not run the nested list at body center: {dispatched:?}"
        );
    }

    #[test]
    fn negative_damage_picks_minor_fx_list() {
        // C++ DamageFX.cpp:84-91: only exact 0.0 nulls the list; negative uses minor.
        let mut damage_fx = DamageFX::new();
        let entry = &mut damage_fx.dfx[DamageType::Explosion as usize][0];
        entry.amount_for_major_fx = 10.0;
        entry.major_damage_fx_list = Some("MajorExplosionFX".to_string());
        entry.minor_damage_fx_list = Some("MinorExplosionFX".to_string());
        assert_eq!(
            damage_fx.get_damage_fx_list(DamageType::Explosion, -1.0, None),
            Some("MinorExplosionFX".to_string())
        );
    }

    #[test]
    fn test_do_damage_fx() {
        let damage_fx = DamageFX::new();
        let source = test_object("Attacker", 1);
        let victim = test_object("Victim", 2);

        // This should not panic
        damage_fx.do_damage_fx(DamageType::Explosion, 50.0, Some(&source), Some(&victim));
    }

    #[test]
    fn test_global_store_init() {
        let _scope = CommonServicesScope::new();
        init_global_damage_fx_store();

        assert!(get_damage_fx_store().is_some());

        if let Some(mut store) = get_damage_fx_store_mut() {
            let damage_fx = DamageFX::new();
            store.add_damage_fx("global_test".to_string(), damage_fx);
        }

        if let Some(store) = get_damage_fx_store() {
            assert!(store.find_damage_fx("global_test").is_some());
        }
    }

    #[test]
    fn init_and_reset_do_not_wipe_parsed_fx() {
        let _scope = CommonServicesScope::new();
        // C++ DamageFX.cpp:266-273 — init/reset are empty; the catalog is not
        // a per-match table. dispatch_armor_damage_fx used to call
        // init_global_damage_fx_store on every hit, which wiped INI FX.
        let mut store = DamageFXStore::new();
        store.add_damage_fx("TankExplosion".to_string(), DamageFX::new());
        store.init();
        store.reset();
        assert!(store.find_damage_fx("TankExplosion").is_some());

        init_global_damage_fx_store();
        if let Some(mut global) = get_damage_fx_store_mut() {
            global.add_damage_fx("SurviveInit".to_string(), DamageFX::new());
            global.init();
            global.reset();
        }
        let global = get_damage_fx_store().expect("global store");
        assert!(global.find_damage_fx("SurviveInit").is_some());
    }
}
