////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// FILE: damage_fx.rs ///////////////////////////////////////////////////////////////////////////////
// Author: Steven Johnson, November 2001
// Desc:   DamageFX descriptions
///////////////////////////////////////////////////////////////////////////////////////////////////

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::common::name_key_generator::{NameKeyGenerator, NameKeyType};

/// Number of damage types (matches C++ Damage.h)
pub const DAMAGE_NUM_TYPES: usize = 38;

/// Veterancy levels
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VeterancyLevel {
    Regular = 0,
    Veteran = 1,
    Elite = 2,
    Hero = 3,
}

pub const LEVEL_FIRST: VeterancyLevel = VeterancyLevel::Regular;
pub const LEVEL_LAST: VeterancyLevel = VeterancyLevel::Hero;
pub const LEVEL_COUNT: usize = 4;

/// Damage types
pub type DamageType = usize;

/// Forward declarations
pub trait Object {
    fn get_veterancy_level(&self) -> VeterancyLevel;
}

pub trait FXList: Send + Sync {
    fn do_fx_obj(&self, victim: Option<&dyn Object>, source: Option<&dyn Object>);
}

pub type ConstFxListPtr = Option<std::sync::Arc<dyn FXList>>;

/// Damage FX structure for a specific damage type and veterancy level
#[derive(Clone)]
struct DamageFXData {
    /// Throttle time for damage FX
    damage_fx_throttle_time: u32,
}

impl Default for DamageFXData {
    fn default() -> Self {
        Self {
            damage_fx_throttle_time: 0,
        }
    }
}

impl DamageFXData {
    fn clear(&mut self) {
        self.damage_fx_throttle_time = 0;
    }
}

/// DamageFX class - describes how an object reacts to taking damage
#[derive(Clone)]
pub struct DamageFX {
    /// Damage FX data indexed by [damage_type][veterancy_level]
    dfx: [[DamageFXData; LEVEL_COUNT]; DAMAGE_NUM_TYPES],
}

impl Default for DamageFX {
    fn default() -> Self {
        Self::new()
    }
}

impl DamageFX {
    /// Create a new DamageFX
    pub fn new() -> Self {
        Self {
            dfx: std::array::from_fn(|_| std::array::from_fn(|_| DamageFXData::default())),
        }
    }

    /// Clear all damage FX data
    pub fn clear(&mut self) {
        for dt in 0..DAMAGE_NUM_TYPES {
            for v in 0..LEVEL_COUNT {
                self.dfx[dt][v].clear();
            }
        }
    }

    /// Get damage FX throttle time
    pub fn get_damage_fx_throttle_time(
        &self,
        damage_type: DamageType,
        source: Option<&dyn Object>,
    ) -> u32 {
        let vet_level =
            source.map_or(VeterancyLevel::Regular, |s| s.get_veterancy_level()) as usize;
        self.dfx[damage_type][vet_level].damage_fx_throttle_time
    }
}

/// DamageFX Store - holds all DamageFX instances
pub struct DamageFXStore {
    dfx_map: HashMap<NameKeyType, DamageFX>,
}

impl Default for DamageFXStore {
    fn default() -> Self {
        Self::new()
    }
}

impl DamageFXStore {
    /// Create a new DamageFX store
    pub fn new() -> Self {
        Self {
            dfx_map: HashMap::new(),
        }
    }

    /// C++ DamageFXStore::init is empty.
    pub fn init(&mut self) {}

    /// C++ DamageFXStore::reset is empty — definitions survive match reset.
    pub fn reset(&mut self) {}

    /// Update the store (per-frame update)
    pub fn update(&mut self) {
        // Update logic would go here
    }

    /// Find a DamageFX by name
    pub fn find_damage_fx(&self, name: &str) -> Option<&DamageFX> {
        let name_key = self.name_to_key(name);
        self.dfx_map.get(&name_key)
    }

    /// Add or update a DamageFX
    pub fn add_damage_fx(&mut self, name: &str, damage_fx: DamageFX) {
        let name_key = self.name_to_key(name);
        self.dfx_map.insert(name_key, damage_fx);
    }

    /// Convert name to key using the global name-key generator.
    fn name_to_key(&self, name: &str) -> NameKeyType {
        NameKeyGenerator::name_to_key(name)
    }
}

/// Initialize the damage FX store on the published CommonServices.
pub fn initialize_damage_fx_store() {
    let services = crate::common::common_services::common_services();
    *services.damage_fx_store.lock() = DamageFXStore::new();
}

/// C++ parity: Initialize global damage type flags.
/// In C++, this sets DAMAGE_TYPE_FLAGS_ALL via SET_ALL_DAMAGE_TYPE_BITS macro.
/// In Rust, the all-flag is a compile-time constant; this call is a no-op but preserved
/// for API parity and potential future mutable state.
pub fn init_damage_type_flags() {
    // No-op: Damage type flags are constants in Rust.
}

/// Veterancy level names for parsing
pub const VETERANCY_NAMES: &[&str] = &["REGULAR", "VETERAN", "ELITE", "HERO"];

/// Parse veterancy level from name
pub fn parse_veterancy_level(name: &str) -> Option<VeterancyLevel> {
    match name.to_uppercase().as_str() {
        "REGULAR" => Some(VeterancyLevel::Regular),
        "VETERAN" => Some(VeterancyLevel::Veteran),
        "ELITE" => Some(VeterancyLevel::Elite),
        "HERO" => Some(VeterancyLevel::Hero),
        _ => None,
    }
}
