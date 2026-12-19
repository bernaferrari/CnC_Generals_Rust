//! Active Body Module - Objects with health that can die and be affected by damage
//!
//! This module provides the main implementation for active bodies that have health,
//! can take damage, heal, and manage various body states in a thread-safe manner.

use super::body_module::{
    ArmorSetType, BodyDamageType, BodyError, BodyModule, BodyModuleData, BodyModuleInterface,
    BodyResult, DamageInfo, DamageInfoInput, DamageType, MaxHealthChangeType, ObjectId,
    PendingBodyHealing, VeterancyLevel,
};
use crate::ai::{the_ai, CommandSourceType};
use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::common::types::ThingTemplate;
use crate::common::{
    AsciiString, DefaultThingTemplate, KindOf, ObjectStatusTypes, PlayerMaskType, Relationship,
    FROM_BOUNDING_SPHERE_2D, INVALID_ID,
};
use crate::damage::{is_subdual_damage, DamageInfoOutput, DeathType};
use crate::helpers::{
    get_game_logic_random_value, TheAudio, TheParticleSystemManager, ThePartitionManager,
    TheThingFactory,
};
use crate::modules::AIUpdateInterfaceExt;
#[cfg(test)]
use crate::object::armor::TheArmorStore;
use crate::object::armor::{find_armor_for_body, Armor, ArmorTemplate};
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::Object;
use crate::player::{player_list, PlayerType};
use crate::system::engine_stores::{try_active_services, WorldServices};
use crate::system::game_logic::current_frame;
use game_engine::common::bit_flags::{create_armor_set_flags, ArmorSetBitFlags, ArmorSetFlags};
use game_engine::common::game_common::convert_duration_from_msecs_to_frames;
use game_engine::common::global_data;
use game_engine::common::ini::ini_damage_fx::{
    get_damage_fx_store, get_damage_fx_store_mut, init_global_damage_fx_store, DamageFX,
    DamageType as IniDamageType, Object as DamageFxObjectTrait,
};
use game_engine::common::ini::{FieldParse, INIError, INI};
use game_engine::common::thing::module::{ModuleData, ModuleDataHandle, ModuleDataView};
use std::borrow::Cow;
use std::sync::{Arc, RwLock, Weak};

#[path = "active_body_definitions.rs"]
mod definitions;
pub use definitions::BodyDefinitionCatalog;
#[path = "active_body_owned_damage.rs"]
mod owned_damage;
pub use owned_damage::{OwnedDamageObservation, OwnedDamageOutcome};

mod armor;
mod body_interface;
mod damage_apply;
mod damage_fx;
mod healing_and_health;
mod lifecycle;
mod owner_effects;

/// Wave 291: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

/// Yellow damage threshold percentage (when fear sounds play)
const YELLOW_DAMAGE_PERCENT: f32 = 0.25;

pub(crate) fn record_neutral_vehicle_sniped() {
    owner_effects::record_neutral_vehicle_sniped();
}

pub(crate) fn retaliate_nearby_friends(
    victim: &Object,
    target: crate::modules::AiCommandTarget<'_>,
) {
    owner_effects::retaliate_nearby_friends(victim, target);
}

/// Configuration data specific to active bodies
#[derive(Debug, Clone)]
pub struct ActiveBodyModuleData {
    /// Base body module data
    pub base: BodyModuleData,
    /// Maximum health this body can have
    pub max_health: f32,
    /// Initial health value
    pub initial_health: f32,
    /// Maximum subdual damage that can accumulate
    pub subdual_damage_cap: f32,
    /// How often subdual damage heals (in frames)
    pub subdual_damage_heal_rate: u32,
    /// How much subdual damage heals each time
    pub subdual_damage_heal_amount: f32,
    /// Default armor template name to apply when the body initializes
    pub default_armor_template: Option<AsciiString>,
}

impl Default for ActiveBodyModuleData {
    fn default() -> Self {
        Self {
            base: BodyModuleData::default(),
            max_health: 0.0,
            initial_health: 0.0,
            subdual_damage_cap: 0.0,
            subdual_damage_heal_rate: 0,
            subdual_damage_heal_amount: 0.0,
            default_armor_template: None,
        }
    }
}

fn parse_max_health(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.max_health = INI::parse_real(token)?;
    Ok(())
}

fn parse_initial_health(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.initial_health = INI::parse_real(token)?;
    Ok(())
}

fn parse_subdual_damage_cap(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.subdual_damage_cap = INI::parse_real(token)?;
    Ok(())
}

fn parse_subdual_damage_heal_rate(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.subdual_damage_heal_rate = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_subdual_damage_heal_amount(
    _ini: &mut INI,
    data: &mut ActiveBodyModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.subdual_damage_heal_amount = INI::parse_real(token)?;
    Ok(())
}

pub(super) const ACTIVE_BODY_FIELDS: &[FieldParse<ActiveBodyModuleData>] = &[
    FieldParse {
        token: "MaxHealth",
        parse: parse_max_health,
    },
    FieldParse {
        token: "InitialHealth",
        parse: parse_initial_health,
    },
    FieldParse {
        token: "SubdualDamageCap",
        parse: parse_subdual_damage_cap,
    },
    FieldParse {
        token: "SubdualDamageHealRate",
        parse: parse_subdual_damage_heal_rate,
    },
    FieldParse {
        token: "SubdualDamageHealAmount",
        parse: parse_subdual_damage_heal_amount,
    },
];

impl ActiveBodyModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, ACTIVE_BODY_FIELDS)
    }
}

crate::impl_legacy_module_data_via_base!(ActiveBodyModuleData, base);

fn body_damage_type_to_u32(value: BodyDamageType) -> u32 {
    match value {
        BodyDamageType::Pristine => 0,
        BodyDamageType::Damaged => 1,
        BodyDamageType::ReallyDamaged => 2,
        BodyDamageType::Rubble => 3,
    }
}

fn body_damage_type_from_u32(value: u32) -> BodyDamageType {
    match value {
        1 => BodyDamageType::Damaged,
        2 => BodyDamageType::ReallyDamaged,
        3 => BodyDamageType::Rubble,
        _ => BodyDamageType::Pristine,
    }
}

fn armor_set_flags_to_u32(flags: &ArmorSetBitFlags) -> u32 {
    let mut bits = 0u32;
    for index in 0..ArmorSetFlags::BIT_NAMES.len() {
        if flags.test(index) {
            bits |= 1u32 << index;
        }
    }
    bits
}

fn armor_set_flags_from_u32(bits: u32) -> ArmorSetBitFlags {
    let mut flags = create_armor_set_flags();
    for index in 0..ArmorSetFlags::BIT_NAMES.len() {
        flags.set(index, (bits & (1u32 << index)) != 0);
    }
    flags
}

pub(crate) type DamageTemplateLookup<'a> =
    dyn FnMut(&str) -> Result<Option<Arc<dyn ThingTemplate>>, String> + 'a;

/// Body particle system for managing visual effects
#[derive(Debug)]
struct BodyParticleSystem {
    particle_system_id: u32,
    next: Option<Box<BodyParticleSystem>>,
}

/// Mutable state owned by an active body.
#[derive(Debug)]
struct ActiveBodyState {
    /// Current health of the object
    current_health: f32,
    /// Previous health value before current change
    previous_health: f32,
    /// Maximum health this object can have
    max_health: f32,
    /// Starting health for this object
    initial_health: f32,
    /// Current subdual damage (starts at 0, goes up)
    current_subdual_damage: f32,
    /// Current damage state
    current_damage_state: BodyDamageType,
    /// Next time damage FX can be played
    next_damage_fx_time: u32,
    /// Last damage FX type played
    last_damage_fx_done: DamageType,
    /// Store last damage info received
    last_damage_info: Option<DamageInfo>,
    /// Frame of last damage dealt
    last_damage_timestamp: u32,
    /// Frame of last healing dealt
    last_healing_timestamp: u32,
    /// Front crushed state
    front_crushed: bool,
    /// Back crushed state
    back_crushed: bool,
    /// Whether last damage attacker info was cleared
    last_damage_cleared: bool,
    /// Is this object indestructible?
    indestructible: bool,
    /// Current armor set flags
    armor_set_flags: ArmorSetBitFlags,
    /// Cached mask from the last successful armor resolution
    resolved_armor_flags: ArmorSetBitFlags,
    /// Indicates the armor cache must be rebuilt before use
    armor_flags_dirty: bool,
    /// Cached damage FX name resolved from the active armor set
    current_damage_fx_name: Option<AsciiString>,
    /// Particle systems attached to this body
    particle_systems: Option<Box<BodyParticleSystem>>,
}

impl Default for ActiveBodyState {
    fn default() -> Self {
        Self {
            current_health: 0.0,
            previous_health: 0.0,
            max_health: 0.0,
            initial_health: 0.0,
            current_subdual_damage: 0.0,
            current_damage_state: BodyDamageType::Pristine,
            next_damage_fx_time: 0,
            last_damage_fx_done: DamageType::Unresistable,
            last_damage_info: None,
            last_damage_timestamp: u32::MAX, // So we don't think we just got damaged on first frame
            last_healing_timestamp: u32::MAX, // So we don't think we just got healed on first frame
            front_crushed: false,
            back_crushed: false,
            last_damage_cleared: false,
            indestructible: false,
            armor_set_flags: create_armor_set_flags(),
            resolved_armor_flags: create_armor_set_flags(),
            armor_flags_dirty: true,
            current_damage_fx_name: None,
            particle_systems: None,
        }
    }
}

/// Active body implementation
pub struct ActiveBody {
    /// Base body module
    base: BodyModule,
    /// Module-specific configuration
    module_data: ActiveBodyModuleData,
    shared_module_data: Option<ModuleDataView<ActiveBodyModuleData>>,
    /// Mutable simulation state; writes require exclusive access to this body.
    state: ActiveBodyState,
    /// Current armor. C++ `m_curArmor` is a plain member of the body the
    /// caller already owns; the outer body-module mutex is the shared handle.
    armor: Armor,
    /// Name of the currently applied armor template (if any)
    armor_template_name: Option<AsciiString>,
    /// The exact owner's immutable definition, bound during module installation.
    engine_template: Option<Arc<dyn ThingTemplate>>,
    /// Immutable effective definitions selected by this body's constructing
    /// session. None belongs only to the compatibility adapter.
    definitions: Option<Arc<BodyDefinitionCatalog>>,
    /// Armor admission owner for a compatibility body with no frozen definitions.
    armor_world: Option<Weak<WorldServices>>,
    /// Owning object ID (legacy handle lookup)
    owner_id: ObjectId,
    /// Whether to treat damage-state thresholds as structure semantics.
    ///
    /// Some tests construct bodies without an owning Object registered; this flag allows
    /// StructureBody to request structure-style damage-state transitions without relying on
    /// registry lookups.
    treat_as_structure: bool,
    /// C++ ImmortalBody::internalChangeHealth floor (ImmortalBody.cpp:34).
    /// 0 = ActiveBody (can die). 1 = ImmortalBody (never below 1 HP).
    min_health_floor: f32,
}

#[cfg(test)]
mod owned_state_xfer_tests;

#[cfg(test)]
#[test]
fn compatibility_body_needs_armor_definitions_only_for_named_armor() {
    use crate::system::engine_stores::{new_for_world, with_active_stores};

    let _serial = crate::test_sync::lock();
    let receiving = new_for_world();
    let peer = new_for_world();
    with_active_stores(&receiving, || {
        let mut body = ActiveBody::new(ActiveBodyModuleData {
            initial_health: 75.0,
            max_health: 100.0,
            ..Default::default()
        });
        assert_eq!(body.get_health(), 75.0);
        assert!(body.current_armor_template_name().is_none());
        assert!(receiving
            .services()
            .armor_defaults_initialized()
            .get()
            .is_none());

        let name = AsciiString::from("ReceivingArmor");
        let mut armor = ArmorTemplate::new();
        armor.set_coefficient(DamageType::SmallArms, 0.25);
        TheArmorStore::register_template(&name, armor);
        body.set_armor_by_name(name.clone()).unwrap();
        assert_eq!(body.current_armor_template_name(), Some(name));
        assert_eq!(
            body.adjust_damage_by_armor(DamageType::SmallArms, 20.0),
            5.0
        );
        assert!(receiving
            .services()
            .armor_defaults_initialized()
            .get()
            .is_some());
    });
    assert!(peer.services().armor_defaults_initialized().get().is_none());
}

#[cfg(all(test, feature = "engine_tests"))]
mod tests;

#[cfg(test)]
mod death_flooded_tests;

#[cfg(test)]
mod damage_state_edge_tests;

#[cfg(test)]
impl ActiveBody {
    pub(crate) fn is_bound_to_template_for_test(&self, template: &Arc<dyn ThingTemplate>) -> bool {
        self.engine_template
            .as_ref()
            .map(|bound| {
                std::ptr::eq(
                    Arc::as_ptr(bound) as *const (),
                    Arc::as_ptr(template) as *const (),
                )
            })
            .unwrap_or(false)
    }
}
