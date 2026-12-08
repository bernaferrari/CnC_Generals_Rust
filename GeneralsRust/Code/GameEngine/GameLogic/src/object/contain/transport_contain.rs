//! Transport Contain Module
//!
//! Contain module for transport units with specialized transport functionality
//! including slot capacity, exit handling, and payload management.

#[path = "transport_owned_enter.rs"]
mod owned_enter;
#[path = "transport_owned_remove.rs"]
mod owned_remove;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock, Weak};

use super::{ContainerIniParse, ContainerInterface, ObjectTemplate, OpenContain};
use crate::ai::the_ai;
use crate::common::{
    CommandSourceType, Coord3D, DisabledType, GameResult, KindOf, Matrix3D, ModelConditionState,
    ObjectID, PathfindLayerEnum, PlayerMaskType, SECONDS_PER_LOGICFRAME_REAL, WeaponSlotType,
};
use crate::damage::DamageInfo;
use crate::helpers::TheGameLogic;
use crate::helpers::TheThingFactory;
use crate::locomotor::LocomotorSet;
use crate::modules::{
    AIAttitudeType, AIUpdateInterfaceExt, ContainModuleInterface, ContainWant, ExitDoorType,
    PhysicsBehavior, UpdateSleepTime,
};
use crate::object::{Object, ObjectArcExt};
use crate::player::Player;
use crate::weapon::WeaponSetType;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use game_engine::common::thing::module::{ModuleDataHandle, ModuleDataView};

thread_local! {
    /// Snapshot of the locomotor set whose owner is mid-chain on this thread.
    /// C++ reads `ai->getLocomotorSet()` lock-free anywhere in its
    /// single-threaded call graph — including reentrant queries issued from
    /// inside the source object's own AI update (dozer newTask →
    /// findGoodBuildOrRepairPosition → findPositionAround). The port guards AI
    /// state with a non-reentrant mutex, so a nested query cannot re-borrow it.
    /// Chain entries that already hold the borrow compute locomotor-derived
    /// data through `selected_locomotor_is_airborne`; that same borrow clones
    /// the set here, single-threaded-synchronous with the search that consumes
    /// it, so the snapshot is exactly the value C++ would read at query time.
    static REENTRANT_LOCOMOTOR_SNAPSHOT: std::cell::RefCell<Option<LocomotorSet>> =
        const { std::cell::RefCell::new(None) };
}

/// Clone of the locomotor set selected on the unit whose chain entry already
/// borrowed its AI on this thread. `None` when no chain entry snapshotted one.
pub(crate) fn reentrant_locomotor_snapshot() -> Option<LocomotorSet> {
    REENTRANT_LOCOMOTOR_SNAPSHOT.with(|slot| slot.borrow().clone())
}

/// Object.cpp3336: query the selected locomotor using the AI loan the
/// exit operation already owns; AirborneTarget is a targeting-height status.
pub(crate) fn selected_locomotor_is_airborne(ai: &dyn crate::modules::AIUpdateInterface) -> bool {
    // Chain entries call this with the parent AI borrow already held — the one
    // moment nested queries can still read the locomotor state lock-free.
    if let Some(locomotor_set) = ai.get_locomotor_set_clone() {
        REENTRANT_LOCOMOTOR_SNAPSHOT.with(|slot| *slot.borrow_mut() = Some(locomotor_set));
    }
    let mut airborne = false;
    ai.with_cur_locomotor(&mut |locomotor| {
        airborne = locomotor.get_legal_surfaces() & crate::locomotor::SURFACE_AIR != 0
    });
    airborne
}

/// CPP letRidersUpgradeWeaponSet: a non-contact damage weapon in any slot.
fn transport_rider_has_viable_weapon(rider: &Object) -> bool {
    generals_sim::weapon::transport_rider_arms_weapon_set(rider.is_kind_of(KindOf::Infantry), |slot| {
        let slot = [
            WeaponSlotType::Primary,
            WeaponSlotType::Secondary,
            WeaponSlotType::Tertiary,
        ][usize::from(slot)];
        rider
            .get_weapon_in_slot(slot.into())
            .is_some_and(|weapon| !weapon.is_contact_weapon() && weapon.is_damage_weapon())
    })
}

type ObjectId = ObjectID;

/// Initial payload configuration
#[derive(Debug, Clone)]
pub struct InitialPayload {
    pub name: String,
    pub count: i32,
}

impl Default for InitialPayload {
    fn default() -> Self {
        Self {
            name: String::new(),
            count: 0,
        }
    }
}

/// Configuration data for TransportContain module
#[derive(Debug, Clone)]
pub struct TransportContainModuleData {
    /// Configuration from parent OpenContain
    pub base: super::OpenContainModuleData,
    /// Maximum units that can be inside (slot-based)
    pub slot_capacity: i32,
    /// Exit pitch rate
    pub exit_pitch_rate: f32,
    /// Exit bone name
    pub exit_bone: String,
    /// Initial payload configuration
    pub initial_payload: InitialPayload,
    /// Health regeneration rate
    pub health_regen: f32,
    /// Exit delay in frames
    pub exit_delay: u32,
    /// Scatter nearby units on exit
    pub scatter_nearby_on_exit: bool,
    /// Orient like container on exit
    pub orient_like_container_on_exit: bool,
    /// Keep container velocity on exit
    pub keep_container_velocity_on_exit: bool,
    /// Go aggressive on exit
    pub go_aggressive_on_exit: bool,
    /// Armed riders upgrade weapon set
    pub armed_riders_upgrade_weapon_set: bool,
    /// Reset mood check time on exit
    pub reset_mood_check_time_on_exit: bool,
    /// Destroy riders who are not free to exit
    pub destroy_riders_who_are_not_free_to_exit: bool,
    /// Delay exit when in air
    pub is_delay_exit_in_air: bool,
}

impl Default for TransportContainModuleData {
    fn default() -> Self {
        let mut base = super::OpenContainModuleData::default();
        base.allow_inside_kind_of = KindOf::Infantry.cpp_mask();

        Self {
            base,
            slot_capacity: 0,
            exit_pitch_rate: 0.0,
            exit_bone: String::new(),
            initial_payload: Default::default(),
            health_regen: 0.0,
            exit_delay: 0,
            scatter_nearby_on_exit: true,
            orient_like_container_on_exit: false,
            keep_container_velocity_on_exit: false,
            go_aggressive_on_exit: false,
            armed_riders_upgrade_weapon_set: false,
            reset_mood_check_time_on_exit: true,
            destroy_riders_who_are_not_free_to_exit: false,
            is_delay_exit_in_air: false,
        }
    }
}

impl TransportContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            super::open_contain::OPEN_CONTAIN_FIELDS,
            TRANSPORT_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        super::parse_with_fields_allow_unknown(config, self, TRANSPORT_CONTAIN_FIELDS)
    }
}

impl ContainerIniParse for TransportContainModuleData {
    fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        TransportContainModuleData::parse_from_config(self, config)
    }
}

fn parse_slot_capacity(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.slot_capacity = INI::parse_int(token)?;
    Ok(())
}

fn parse_scatter_nearby_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.scatter_nearby_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_orient_like_container_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.orient_like_container_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_keep_container_velocity_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.keep_container_velocity_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_go_aggressive_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.go_aggressive_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_reset_mood_check_time_on_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.reset_mood_check_time_on_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_destroy_riders_who_are_not_free_to_exit(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.destroy_riders_who_are_not_free_to_exit = INI::parse_bool(token)?;
    Ok(())
}

fn parse_exit_bone(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.exit_bone = INI::parse_ascii_string(token)?;
    Ok(())
}

fn parse_exit_pitch_rate(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.exit_pitch_rate = INI::parse_angular_velocity_real(token)?;
    Ok(())
}

fn parse_initial_payload(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = tokens.first().ok_or(INIError::InvalidData)?;
    let count = match tokens.get(1) {
        Some(token) => INI::parse_int(token)?,
        None => 1,
    };
    data.initial_payload.name = name.to_string();
    data.initial_payload.count = count;
    Ok(())
}

fn parse_health_regen_percent_per_sec(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.health_regen = INI::parse_real(token)?;
    Ok(())
}

fn parse_exit_delay(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.exit_delay = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_armed_riders_upgrade_weapon_set(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.armed_riders_upgrade_weapon_set = INI::parse_bool(token)?;
    Ok(())
}

fn parse_delay_exit_in_air(
    _ini: &mut INI,
    data: &mut TransportContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.is_delay_exit_in_air = INI::parse_bool(token)?;
    Ok(())
}

pub(super) const TRANSPORT_CONTAIN_FIELDS: &[FieldParse<TransportContainModuleData>] = &[
    FieldParse {
        token: "Slots",
        parse: parse_slot_capacity,
    },
    FieldParse {
        token: "ScatterNearbyOnExit",
        parse: parse_scatter_nearby_on_exit,
    },
    FieldParse {
        token: "OrientLikeContainerOnExit",
        parse: parse_orient_like_container_on_exit,
    },
    FieldParse {
        token: "KeepContainerVelocityOnExit",
        parse: parse_keep_container_velocity_on_exit,
    },
    FieldParse {
        token: "GoAggressiveOnExit",
        parse: parse_go_aggressive_on_exit,
    },
    FieldParse {
        token: "ResetMoodCheckTimeOnExit",
        parse: parse_reset_mood_check_time_on_exit,
    },
    FieldParse {
        token: "DestroyRidersWhoAreNotFreeToExit",
        parse: parse_destroy_riders_who_are_not_free_to_exit,
    },
    FieldParse {
        token: "ExitBone",
        parse: parse_exit_bone,
    },
    FieldParse {
        token: "ExitPitchRate",
        parse: parse_exit_pitch_rate,
    },
    FieldParse {
        token: "InitialPayload",
        parse: parse_initial_payload,
    },
    FieldParse {
        token: "HealthRegen%PerSec",
        parse: parse_health_regen_percent_per_sec,
    },
    FieldParse {
        token: "ExitDelay",
        parse: parse_exit_delay,
    },
    FieldParse {
        token: "ArmedRidersUpgradeMyWeaponSet",
        parse: parse_armed_riders_upgrade_weapon_set,
    },
    FieldParse {
        token: "DelayExitInAir",
        parse: parse_delay_exit_in_air,
    },
];

/// Transport contain module - specialized container for transport units
#[derive(Debug)]
pub struct TransportContain {
    /// Base functionality from OpenContain
    pub base: OpenContain,
    /// Transport configuration retained for C++ behavior hooks.
    module_data: ModuleDataView<TransportContainModuleData>,
    /// Reference to the owning object
    object_id: ObjectID,
    /// Whether payload has been created
    payload_created: bool,
    /// Extra slots in use (for units that take multiple slots)
    extra_slots_in_use: i32,
    /// Slot delta added by the last successful on_containing.
    last_extra_slots_delta: i32,
    /// Frame when exit will not be busy
    frame_exit_not_busy: u32,
    /// C++ RailedTransportContain::isSpecificRiderFreeToExit — dock must be open.
    require_open_dock_to_exit: bool,
}

impl TransportContain {
    /// This container's world objects (C++ TheGameLogic of the owning engine).
    pub(crate) fn objects(&self) -> crate::object::registry::ObjectLookup {
        self.base.objects()
    }

    pub(crate) fn logic_frame(&self) -> u32 {
        self.base.logic_frame()
    }

    pub(crate) fn destroy_world_object(
        &self,
        object_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.destroy_world_object(object_id)
    }

    /// Create a new TransportContain module
    pub fn new(
        object: Weak<RwLock<Object>>,
        module_data: ModuleDataHandle,
    ) -> GameResult<Self> {
        let object_id = object
            .upgrade()
            .and_then(|arc| arc.read().ok().map(|g| g.get_id()))
            .unwrap_or(crate::common::INVALID_ID);
        Self::new_for_owner(object_id, module_data)
    }

    pub(crate) fn new_for_owner(
        object_id: ObjectID,
        module_data: ModuleDataHandle,
    ) -> GameResult<Self> {
        let base = OpenContain::new_for_owner(object_id, module_data.clone())?;
        let module_data = crate::contain_module_overrides::transport_contain_data_view(module_data);

        Ok(Self {
            base,
            module_data,
            object_id,
            payload_created: false,
            extra_slots_in_use: 0,
            last_extra_slots_delta: 0,
            frame_exit_not_busy: 0,
            require_open_dock_to_exit: false,
        })
    }

    /// Get the object this module belongs to
    pub fn get_object_id(&self) -> ObjectID {
        self.object_id
    }

    fn with_owner_object<R>(&self, f: impl FnOnce(&Object) -> R) -> Option<R> {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        self.objects().with_object(id, f)
    }

    fn with_owner_object_mut<R>(&self, f: impl FnOnce(&mut Object) -> R) -> Option<R> {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        self.objects().with_object_mut(id, f)
    }

    /// Short-lived Arc resolve; prefer `with_owner_object` / `get_object_id`.
    pub fn get_object(&self) -> Option<Arc<RwLock<Object>>> {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        self.objects().get_object(id)
    }

    /// Check if this container is valid for the given object
    pub fn is_valid_container_for(&self, obj: &Object, check_capacity: bool) -> bool {
        // C++ TransportContain::isValidContainerFor: if the rider is a special
        // zero-slot container (parachute), replace the check target with the
        // first contained infantry so a plane can accept a paratrooper.
        if let Some(rider_id) = super::unwrap_special_zero_slot_rider(obj) {
            return self.objects()
                .with_object(rider_id, |actual_obj| {
                    self.is_valid_container_for_rider(actual_obj, check_capacity)
                })
                .unwrap_or(false);
        }
        self.is_valid_container_for_rider(obj, check_capacity)
    }

    fn is_valid_container_for_rider(&self, actual_obj: &Object, check_capacity: bool) -> bool {
        let Some(owner_arc) = self.get_object() else {
            return false;
        };
        let Ok(owner) = owner_arc.try_read() else {
            return false;
        };
        self.is_valid_container_for_rider_with_owner(actual_obj, &owner, check_capacity)
    }

    fn is_valid_container_for_rider_with_owner(
        &self,
        actual_obj: &Object,
        owner: &Object,
        check_capacity: bool,
    ) -> bool {
        if !self
            .base
            .is_valid_container_for_with_owner(actual_obj, owner, check_capacity)
        {
            return false;
        }
        self.accepts_slots(actual_obj, owner, check_capacity)
    }

    fn accepts_slots(&self, actual_obj: &Object, owner: &Object, check_capacity: bool) -> bool {
        // CPP compares the controlling Player identity. IDs retain that identity
        // without rediscovering either Player through a process-global list.
        if owner.get_controlling_player_id() != actual_obj.get_controlling_player_id() {
            return false;
        }
        // Get transport slot count
        let transport_slot_count = actual_obj.get_transport_slot_count();

        // If 0, object isn't transportable
        if transport_slot_count == 0 {
            return false;
        }

        // Check capacity if requested
        if check_capacity {
            let contain_max = self.get_contain_max();
            let contain_count = self.base.get_contain_count() as i32;

            return self.extra_slots_in_use + contain_count + (transport_slot_count as i32)
                <= contain_max;
        }

        true
    }

    /// C++ OpenContain::processDamageToContained — Battle Bus / contain death rules.
    pub fn process_damage_to_contained(&mut self, percent_damage: f32) -> GameResult<()> {
        self.base.process_damage_to_contained(percent_damage)
    }

    pub fn set_require_open_dock_to_exit(&mut self, require: bool) {
        self.require_open_dock_to_exit = require;
    }

    /// Handle capture event
    pub fn on_capture(
        &mut self,
        owner: &Object,
        old_owner: Option<&Arc<RwLock<Player>>>,
        new_owner: Option<&Arc<RwLock<Player>>>,
    ) -> GameResult<()> {
        let owners_differ = match (old_owner, new_owner) {
            (Some(old), Some(new)) => !Arc::ptr_eq(old, new),
            (None, None) => false,
            _ => true,
        };
        if !owners_differ {
            return Ok(());
        }

        // C++ parity: sniped/unmanned transports dump instantly; otherwise passengers get exit orders.
        if owner.is_disabled_by_type(DisabledType::DisabledUnmanned) {
            self.base.remove_all_contained(false)?;
        } else {
            ContainModuleInterface::order_all_passengers_to_exit(
                self,
                CommandSourceType::FromAi,
                false,
            )?;
        }
        Ok(())
    }

    /// Handle death event.
    ///
    /// C++ `TransportContain` does not override `onDie`. `OpenContain::onDie`
    /// (`OpenContain.cpp:833-851`) is: DieMux applicability return →
    /// `processDamageToContained(DamagePercentToUnits)` →
    /// `killRidersWhoAreNotFreeToExit` → `removeAllContained`.
    /// Rust `OpenContain::kill_riders_who_are_not_free_to_exit` is a no-op, so
    /// Transport must run that C++ virtual after DieMux + damage%.
    pub fn on_die(&mut self, damage_info: Option<&DamageInfo>) -> GameResult<()> {
        self.on_die_for_owner(None, damage_info)
    }

    pub fn on_die_for_owner(
        &mut self,
        owner: Option<&Object>,
        damage_info: Option<&DamageInfo>,
    ) -> GameResult<()> {
        if let Some(info) = damage_info {
            let applicable = if let Some(owner) = owner {
                self.base.is_die_applicable(owner, info)
            } else {
                let Some(applicable) =
                    self.with_owner_object(|owner| self.base.is_die_applicable(owner, info))
                else {
                    return Ok(());
                };
                applicable
            };
            if !applicable {
                return Ok(());
            }
        }

        let percent = self.base.get_damage_percentage_to_units();
        if percent > 0.0 {
            if let Err(err) = self.base.process_damage_to_contained(percent) {
                log::warn!(
                    "TransportContain::on_die damage to contained failed: {}",
                    err
                );
            }
        }

        if let Err(err) = self.kill_riders_who_are_not_free_to_exit() {
            log::warn!(
                "TransportContain::on_die kill blocked riders failed: {}",
                err
            );
        }
        let object_ids: Vec<_> = self.base.get_contained_object_ids().to_vec();
        for obj_id in object_ids {
            if let Err(err) = self.remove_from_contain(obj_id, false) {
                log::warn!(
                    "TransportContain::on_die remove failed for {}: {}",
                    obj_id,
                    err
                );
            }
        }
        Ok(())
    }

    /// Handle deletion event through inherited OpenContain cleanup.
    pub fn on_delete(&mut self) -> GameResult<()> {
        self.base.on_delete()
    }

    /// Called when this object starts containing another object
    pub fn on_containing(&mut self, obj_id: ObjectID, was_selected: bool) -> GameResult<()> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        self.last_extra_slots_delta = 0;

        self.base.on_containing(obj_id, was_selected)?;

        // Set object as disabled (held)
        let Ok(mut rider) = obj.try_write() else {
            self.base.unlink_contained_id(obj_id);
            return Err("Transport rider lock busy".into());
        };
        rider.set_disabled_held(true)?;

        // Track extra slots (units can take more than 1 slot)
        let transport_slot_count = rider.get_transport_slot_count();
        debug_assert!(
            transport_slot_count > 0,
            "TransportContain contained a non-transportable rider"
        );
        let extra = (transport_slot_count as i32 - 1).max(0);
        self.extra_slots_in_use += extra;
        self.last_extra_slots_delta = extra;

        // Verify slot count is valid
        debug_assert!(
            self.extra_slots_in_use >= 0
                && self.extra_slots_in_use + self.base.get_contain_count() as i32
                    <= self.get_contain_max(),
            "Bad slot count in TransportContain"
        );
        drop(rider);

        // Set model condition LOADED when first unit enters
        if self.base.get_contain_count() == 1 {
            if let Some(drawable) = self
                .with_owner_object(|owner| owner.get_drawable())
                .flatten()
            {
                if let Ok(mut draw) = drawable.write() {
                    draw.set_model_condition_state(ModelConditionState::Loaded);
                }
            }
        }

        // Let riders upgrade weapon set if configured
        self.let_riders_upgrade_weapon_set()?;

        // Track transport occupancy on the unit itself for quick validation elsewhere.
        if let Some(owner_transport) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            self.objects().get_object(self.object_id)
        }) {
            if let Ok(mut transport_guard) = owner_transport.try_write() {
                transport_guard.set_is_transporting(true);
            }
        }

        // Handle special case: Jarmen Kell + Combat Bike weapon timer transfer
        if let Ok(rider) = obj.try_read() {
            if rider.is_kind_of(KindOf::Hero) && rider.is_kind_of(KindOf::Salvager) {
                if let Some(rider_weapon) =
                    rider.get_weapon_in_slot(WeaponSlotType::Secondary.into())
                {
                    let stats = rider_weapon.next_shot_stats();
                    drop(rider);
                    if let Some(owner_arc) = self.get_object() {
                        if let Ok(mut owner) = owner_arc.try_write() {
                            if owner.is_kind_of(KindOf::CliffJumper) {
                                if let Some(bike_weapon) =
                                    owner.get_weapon_in_slot_mut(WeaponSlotType::Secondary.into())
                                {
                                    bike_weapon.apply_next_shot_stats(stats);
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// C++ `PhysicsBehavior::getVelocity` for KeepContainerVelocityOnExit.
    /// `PhysicsBehaviorExt::get_velocity` turns a failed `try_lock` into zero.
    fn owner_exit_velocity(&self) -> GameResult<Option<Coord3D>> {
        let Some(owner_arc) = self.get_object() else {
            return Ok(None);
        };
        let physics = {
            let Ok(owner) = owner_arc.try_read() else {
                return Err("Transport owner lock busy during velocity inherit".into());
            };
            owner.get_physics()
        };
        let Some(physics) = physics else {
            return Ok(None);
        };
        let Ok(parent) = physics.try_access() else {
            return Err("Transport owner physics lock busy during velocity inherit".into());
        };
        Ok(Some(parent.get_velocity()))
    }

    /// C++ `child->applyMotiveForce(parentVelocity * mass)` and
    /// `setPitchRate(centerOfMassOffset * exitPitchRate)`.
    /// Do not call this while `rider`'s object write is held: motive force
    /// read-locks the rider, and `std` locks do not reenter.
    fn inherit_container_velocity_on_exit(
        &self,
        rider: &Arc<RwLock<Object>>,
        parent_velocity: Coord3D,
    ) -> GameResult<()> {
        let child_physics = {
            let Ok(rider_guard) = rider.try_read() else {
                return Err("Transport passenger lock busy during velocity inherit".into());
            };
            rider_guard.get_physics()
        };
        let Some(child_physics) = child_physics else {
            return Ok(());
        };
        let Ok(mut child) = child_physics.try_access() else {
            return Err("Transport rider physics lock busy during velocity inherit".into());
        };
        let mass = child.get_mass();
        let starting_force = Coord3D::new(
            parent_velocity.x * mass,
            parent_velocity.y * mass,
            parent_velocity.z * mass,
        );
        let pitch_rate = child.get_center_of_mass_offset() * self.module_data.read().exit_pitch_rate;
        child.apply_motive_force(&starting_force);
        child.set_pitch_rate(pitch_rate);
        Ok(())
    }

    /// Called when removing an object from containment
    pub fn on_removing(&mut self, obj_id: ObjectID) -> GameResult<()> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        self.base.on_removing(obj_id)?;

        // Clear disabled state
        let Ok(mut rider) = obj.try_write() else {
            return Err("Transport passenger lock busy during held clear".into());
        };
        rider.set_disabled_held(false)?;

        // Reclaim extra slots
        let transport_slot_count = rider.get_transport_slot_count();
        debug_assert!(
            transport_slot_count > 0,
            "TransportContain removed a non-transportable rider"
        );
        self.extra_slots_in_use -= (transport_slot_count - 1) as i32;

        let exit_bone = self.module_data.read().exit_bone.clone();
        if !exit_bone.is_empty() {
            if let Some(owner_arc) = self.get_object() {
                if let Ok(owner) = owner_arc.try_read() {
                    // C++ :321 sets the rider only when the bone is found.
                    let (found, bone_pos, _) =
                        owner.get_single_logical_bone_position(&exit_bone);
                    drop(owner);
                    if found {
                        let _ = rider.set_position(&bone_pos);
                    }
                }
            }
        }
        if self.module_data.read().orient_like_container_on_exit {
            if let Some(owner_arc) = self.get_object() {
                if let Ok(owner) = owner_arc.try_read() {
                    let orient = owner.get_orientation();
                    drop(owner);
                    let _ = rider.set_orientation(orient);
                }
            }
        }
        drop(rider);

        // Clear model condition LOADED when last unit exits
        if self.base.get_contain_count() == 0 {
            if let Some(owner_arc) = self.get_object() {
                if let Ok(owner) = owner_arc.try_read() {
                    let drawable = owner.get_drawable();
                    drop(owner);
                    if let Some(drawable) = drawable {
                        if let Ok(mut draw) = drawable.write() {
                            draw.clear_model_condition_state(ModelConditionState::Loaded);
                        }
                    }
                }
            }
        }

        // Update transport tracking
        if let Some(owner_transport) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            self.objects().get_object(self.object_id)
        }) {
            if let Ok(mut transport_guard) = owner_transport.try_write() {
                let still_contains = self.base.get_contain_count() > 0;
                transport_guard.set_is_transporting(still_contains);
            }
        }

        // C++ TransportContain::onRemoving KeepContainerVelocityOnExit runs
        // before the airborne fall flag. Apply it before the rider write:
        // motive force read-locks the rider.
        if self.module_data.read().keep_container_velocity_on_exit {
            if let Some(parent_velocity) = self.owner_exit_velocity()? {
                self.inherit_container_velocity_on_exit(&obj, parent_velocity)?;
            }
        }

        let owner_state = self.get_object().and_then(|owner_arc| {
            let Ok(owner) = owner_arc.try_read() else {
                return None;
            };
            let bike_secondary = if owner.is_kind_of(KindOf::CliffJumper) {
                owner
                    .get_weapon_in_slot(WeaponSlotType::Secondary.into())
                    .map(|w| w.next_shot_stats())
            } else {
                None
            };
            Some((
                owner.is_above_terrain(),
                owner.is_effectively_dead(),
                owner.is_kind_of(KindOf::CliffJumper),
                bike_secondary,
            ))
        });

        // hq-on6u2: pose under Object write, release, then AI scatter callbacks.
        let mut scatter_ai = None;
        if let Ok(mut rider) = obj.write() {
            if let Some((above_terrain, owner_dead, owner_is_bike, bike_secondary)) = owner_state {
                if above_terrain {
                    if let Some(physics) = rider.get_physics() {
                        // Object write is already held. Lock physics only.
                        let Ok(mut physics) = physics.try_access() else {
                            return Err(
                                "Transport rider physics lock busy during allow to fall".into()
                            );
                        };
                        physics.set_allow_to_fall(true);
                    }
                }
                if owner_dead {
                    scatter_ai = self.base.scatter_to_nearby_position(&mut rider)?;
                }
                if owner_is_bike
                    && rider.is_kind_of(KindOf::Hero)
                    && rider.is_kind_of(KindOf::Salvager)
                {
                    if let (Some(stats), Some(rider_weapon)) = (
                        bike_secondary,
                        rider.get_weapon_in_slot_mut(WeaponSlotType::Secondary.into()),
                    ) {
                        rider_weapon.apply_next_shot_stats(stats);
                    }
                }
            }
        }
        if let Some((ai, dest)) = scatter_ai {
            self.base.apply_scatter_ai_followup(&ai, &dest);
        }
        if self.module_data.read().go_aggressive_on_exit {
            if let Ok(rider) = obj.try_read() {
                if let Some(ai) = rider.get_ai() {
                    drop(rider);
                    if let Ok(mut ai_guard) = ai.try_lock() {
                        ai_guard.set_attitude(AIAttitudeType::Aggressive);
                    }
                }
            }
        }
        if self.module_data.read().reset_mood_check_time_on_exit {
            if let Ok(rider) = obj.try_read() {
                if let Some(ai) = rider.get_ai() {
                    drop(rider);
                    if let Ok(mut ai_guard) = ai.try_lock() {
                        ai_guard.wake_up_and_attempt_to_target();
                    }
                }
            }
        }

        // Let riders upgrade weapon set if configured
        self.let_riders_upgrade_weapon_set()?;

        self.frame_exit_not_busy =
            self.logic_frame().saturating_add(self.module_data.read().exit_delay);

        Ok(())
    }

    /// Update method called once per frame
    pub fn update(&mut self) -> GameResult<UpdateSleepTime> {
        // Create payload if not already created
        if !self.payload_created {
            if let Err(err) = self.create_payload() {
                log::warn!("TransportContain::update: createPayload failed: {}", err);
            }
        }

        if self.module_data.read().health_regen != 0.0 {
            let owner_id = self.get_object_id();
            for object_id in self.base.get_contained_object_ids().to_vec() {
                if let Some(object) = self.objects().get_object(object_id)
                {
                    let Ok(guard) = object.try_read() else {
                        log::warn!("TransportContain::update regen lock busy for {}", object_id);
                        continue;
                    };
                    let body = guard.get_body_module();
                    drop(guard);
                    let Some(body) = body else {
                        continue;
                    };
                    let Ok(body_guard) = body.try_lock() else {
                        log::warn!(
                            "TransportContain::update regen body lock busy for {}",
                            object_id
                        );
                        continue;
                    };
                    let max_health = body_guard.get_max_health();
                    let needs_healing = body_guard.get_health() < max_health && max_health > 0.0;
                    drop(body_guard);
                    if !needs_healing {
                        continue;
                    }
                    let regen = max_health * self.module_data.read().health_regen / 100.0
                        * SECONDS_PER_LOGICFRAME_REAL;
                    let Ok(mut object_guard) = object.try_write() else {
                        log::warn!(
                            "TransportContain::update regen write busy for {}",
                            object_id
                        );
                        continue;
                    };
                    if owner_id != crate::common::INVALID_ID {
                        let _ = self.objects()
                            .with_object(owner_id, |source| {
                                object_guard.attempt_healing(regen, Some(source))
                            });
                    } else {
                        let _ = object_guard.attempt_healing(regen, None);
                    }
                }
            }
        }

        match self.base.update() {
            Ok(sleep) => Ok(sleep),
            Err(err) => {
                log::warn!("TransportContain::update base update failed: {}", err);
                Ok(UpdateSleepTime::None)
            }
        }
    }

    /// Check if this is a rider change container
    pub fn is_rider_change_contain(&self) -> bool {
        false
    }

    /// Check if this is a special overlord style container
    pub fn is_special_overlord_style_container(&self) -> bool {
        false
    }

    /// Get maximum containment capacity
    pub fn get_contain_max(&self) -> i32 {
        self.module_data.read().slot_capacity
    }

    /// Get extra slots in use
    pub fn get_extra_slots_in_use(&self) -> i32 {
        self.extra_slots_in_use
    }
    pub fn release_extra_slots(&mut self, transport_slot_count: u32) {
        let extra = (transport_slot_count as i32 - 1).max(0);
        self.extra_slots_in_use = (self.extra_slots_in_use - extra).max(0);
    }

    /// Undo the slot delta recorded by the last `on_containing`, without reading the rider.
    pub fn release_last_extra_slots(&mut self) {
        self.extra_slots_in_use = (self.extra_slots_in_use - self.last_extra_slots_delta).max(0);
        self.last_extra_slots_delta = 0;
    }

    pub fn is_payload_created(&self) -> bool {
        self.payload_created
    }

    pub fn set_payload_created(&mut self, payload_created: bool) {
        self.payload_created = payload_created;
    }

    /// Check if exit is currently busy
    pub fn is_exit_busy(&self) -> bool {
        if self.module_data.read().is_delay_exit_in_air {
            if self
                .with_owner_object(|owner_guard| owner_guard.is_above_terrain())
                .unwrap_or(false)
            {
                return true;
            }
        }
        self.logic_frame() < self.frame_exit_not_busy
    }

    /// Reserve door for exit
    pub fn reserve_door_for_exit(
        &self,
        obj_type: &ObjectTemplate,
        specific_object: &Object,
    ) -> GameResult<ExitDoorType> {
        let _ = obj_type;
        if self.is_specific_rider_free_to_exit(specific_object) {
            Ok(ExitDoorType::Primary)
        } else {
            Ok(ExitDoorType::NoneAvailable)
        }
    }

    /// Unreserve door for exit.
    ///
    /// C++ `TransportContain::unreserveDoorForExit` (`TransportContain.cpp:504-508`)
    /// is an explicit no-op. Door-close countdown is armed only inside
    /// `exitObjectViaDoor` / `exitObjectInAHurry`.
    pub fn unreserve_door_for_exit(&self, exit_door: ExitDoorType) -> GameResult<()> {
        let _ = exit_door;
        Ok(())
    }

    /// Check if displayed on control bar
    pub fn is_displayed_on_control_bar(&self) -> bool {
        true
    }

    /// Kill riders who are not free to exit
    fn kill_riders_who_are_not_free_to_exit(&mut self) -> GameResult<()> {
        let contained = self.get_contained_objects().into_owned();
        for obj_id in contained {
            let Some(obj) = self.objects().get_object(obj_id) else {
                continue;
            };
            if !self.is_rider_id_free_to_exit(obj_id) {
                if self.module_data.read().destroy_riders_who_are_not_free_to_exit {
                    let _ = self.destroy_world_object(obj_id);
                } else if let Ok(mut obj_write) = obj.try_write() {
                    obj_write.kill(None, None);
                }
            }
        }
        Ok(())
    }

    /// Same check as `is_specific_rider_free_to_exit`, but the rider lock is not held
    /// across `with_cur_locomotor` (that callback write-locks the rider).
    fn is_rider_id_free_to_exit(&self, rider_id: ObjectID) -> bool {
        if self.require_open_dock_to_exit {
            let dock_open = self
                .with_owner_object(|owner| {
                    owner
                        .with_dock_update_interface(|dock| dock.is_dock_open().unwrap_or(true))
                        .unwrap_or(true)
                })
                .unwrap_or(true);
            return dock_open;
        }

        let Some(obj) = self.objects().get_object(rider_id) else {
            return false;
        };
        let Some((airborne, layer, pos, rider_ai)) = ({
            let Ok(rider) = obj.try_read() else {
                return false;
            };
            let owner_bits = self.with_owner_object(|owner| {
                let mut airborne = false;
                if let Some(ai) = owner.get_ai_update_interface() {
                    let ai_guard = match ai.try_lock() {
                        Ok(guard) => guard,
                        Err(error) => {
                            log::warn!("Transport exit owner AI unavailable: {error}");
                            return None;
                        }
                    };
                    if !matches!(
                        ai_guard.get_ai_free_to_exit(&rider),
                        crate::object::production::AIFreeToExitType::FreeToExit
                    ) {
                        return None;
                    }
                    airborne = selected_locomotor_is_airborne(&*ai_guard);
                }
                Some((airborne, owner.get_layer(), *owner.get_position()))
            });
            let rider_ai = rider.get_ai_update_interface();
            owner_bits
                .flatten()
                .map(|(airborne, layer, pos)| (airborne, layer, pos, rider_ai))
        }) else {
            return false;
        };
        if airborne {
            return true;
        }
        let Some(rider_ai) = rider_ai else {
            return false;
        };
        let mut his_loco = None;
        rider_ai.with_cur_locomotor(&mut |loco| his_loco = Some(loco.clone()));
        let Some(his_loco) = his_loco else {
            return false;
        };
        let mut loco_set = LocomotorSet::new();
        loco_set.add_locomotor("cur".to_string(), his_loco);
        let layer = generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32);
        the_ai()
            .read()
            .ok()
            .and_then(|ai| ai.pathfinder())
            .and_then(|pf| {
                pf.read()
                    .ok()
                    .map(|pf| pf.valid_movement_terrain(layer, &loco_set, &pos))
            })
            .unwrap_or(false)
    }

    /// Check if specific rider is free to exit
    fn is_specific_rider_free_to_exit(&self, obj: &Object) -> bool {
        if self.require_open_dock_to_exit {
            let dock_open = self
                .with_owner_object(|owner| {
                    owner
                        .with_dock_update_interface(|dock| dock.is_dock_open().unwrap_or(true))
                        .unwrap_or(true)
                })
                .unwrap_or(true);
            // C++ RailedTransportContain does not extend TransportContain here.
            return dock_open;
        }

        let Some((airborne, layer, pos)) = self
            .with_owner_object(|owner| {
                let mut airborne = false;
                if let Some(ai) = owner.get_ai_update_interface() {
                    let ai_guard = match ai.try_lock() {
                        Ok(guard) => guard,
                        Err(error) => {
                            log::warn!("Transport exit owner AI unavailable: {error}");
                            return None;
                        }
                    };
                    if !matches!(
                        ai_guard.get_ai_free_to_exit(obj),
                        crate::object::production::AIFreeToExitType::FreeToExit
                    ) {
                        return None;
                    }
                    airborne = selected_locomotor_is_airborne(&*ai_guard);
                }
                Some((airborne, owner.get_layer(), *owner.get_position()))
            })
            .flatten()
        else {
            return false;
        };

        // C++: airborne transports can always kick people out.
        if airborne {
            return true;
        }

        let Some(rider_ai) = obj.get_ai_update_interface() else {
            return false;
        };
        let mut his_loco = None;
        rider_ai.with_cur_locomotor(&mut |loco| his_loco = Some(loco.clone()));
        let Some(his_loco) = his_loco else {
            return false;
        };

        let mut loco_set = LocomotorSet::new();
        loco_set.add_locomotor("cur".to_string(), his_loco);
        let layer = generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32);
        the_ai()
            .read()
            .ok()
            .and_then(|ai| ai.pathfinder())
            .and_then(|pf| {
                pf.read()
                    .ok()
                    .map(|pf| pf.valid_movement_terrain(layer, &loco_set, &pos))
            })
            .unwrap_or(false)
    }

    /// Check if passenger is allowed to fire
    pub fn is_passenger_allowed_to_fire(&self, id: Option<ObjectID>) -> bool {
        // C++ TransportContain::isPassengerAllowedToFire: infantry only,
        // then Overlord-style parent nest, else OpenContain.
        if let Some(obj_id) = id {
            if let Some(passenger) = self.objects().get_object(obj_id) {
                if let Ok(passenger_guard) = passenger.try_read() {
                    if !passenger_guard.is_kind_of(KindOf::Infantry) {
                        return false;
                    }
                } else {
                    return false;
                }
            }
        }

        if let Some(parent_id) = self
            .with_owner_object(|owner| owner.get_contained_by())
            .flatten()
        {
            if let Some(parent) = self.objects().get_object(parent_id) {
                let Ok(parent_guard) = parent.try_read() else {
                    return false;
                };
                if let Some(contain) = parent_guard.get_contain() {
                    let Ok(contain_guard) = contain.try_lock() else {
                        return false;
                    };
                    if contain_guard.is_special_overlord_style_container() {
                        return contain_guard.is_passenger_allowed_to_fire(id);
                    }
                }
            }
        }

        self.base.is_passenger_allowed_to_fire(id)
    }

    /// Create initial payload
    fn create_payload(&mut self) -> GameResult<()> {
        if self.payload_created {
            return Ok(());
        }

        let (payload_name, payload_count, owner_team) = self
            .with_owner_object(|owner_guard| {
                let (name, count) = {
                    let data = self.module_data.read();
                    (data.initial_payload.name.clone(), data.initial_payload.count.max(0))
                };
                (
                    name,
                    count,
                    owner_guard
                        .get_controlling_player()
                        .and_then(|player| player.read().ok().and_then(|p| p.get_default_team())),
                )
            })
            .unwrap_or_else(|| (String::new(), 0, None));

        if payload_count == 0 || payload_name.is_empty() {
            self.payload_created = true;
            return Ok(());
        }

        let Some(template) = TheThingFactory::find_template(&payload_name) else {
            log::warn!(
                "TransportContain payload template '{}' not found; skipping payload",
                payload_name
            );
            self.payload_created = true;
            return Ok(());
        };

        let factory = match TheThingFactory::get() {
            Ok(factory) => factory,
            Err(err) => return Err(err.to_string().into()),
        };
        self.base.enable_load_sounds(false);
        let mut added_any = false;

        for _ in 0..payload_count {
            let payload = if let Some(team_arc) = &owner_team {
                let Ok(team_guard) = team_arc.try_read() else {
                    self.base.enable_load_sounds(true);
                    if added_any {
                        self.payload_created = true;
                    }
                    return Err("Transport team lock busy".into());
                };
                factory.new_object(template.clone(), &*team_guard)
            } else {
                factory.new_object_optional_team(template.clone(), None)
            };

            let Ok(payload_obj) = payload else {
                log::warn!(
                    "TransportContain failed to create payload '{}' for owner",
                    payload_name
                );
                continue;
            };

            let Ok(guard) = payload_obj.try_read() else {
                if let Ok(guard) = payload_obj.try_write() {
                    let payload_id = guard.get_id();
                    drop(guard);
                    let _ = self.destroy_world_object(payload_id);
                }
                self.base.enable_load_sounds(true);
                if added_any {
                    self.payload_created = true;
                }
                return Err("Transport payload lock busy".into());
            };
            let payload_id = guard.get_id();
            let can_add = self.is_valid_container_for(&*guard, true);
            drop(guard);
            if can_add {
                if let Err(err) = self.add_to_contain(payload_id) {
                    let _ = self.destroy_world_object(payload_id);
                    self.base.enable_load_sounds(true);
                    if added_any {
                        self.payload_created = true;
                    }
                    return Err(err);
                }
                added_any = true;
            } else {
                let _ = self.destroy_world_object(payload_id);
                log::warn!(
                    "TransportContain payload '{}' could not be inserted (container full/invalid)",
                    payload_name
                );
            }
        }

        self.base.enable_load_sounds(true);
        self.payload_created = true;
        Ok(())
    }

    /// Let riders upgrade weapon set (matches C++ letRidersUpgradeWeaponSet)
    fn let_riders_upgrade_weapon_set(&mut self) -> GameResult<()> {
        // Check if this feature is enabled
        if !self.module_data.read().armed_riders_upgrade_weapon_set {
            return Ok(());
        }

        {
            let mut any_rider_has_viable_weapon = false;
            let mut every_rider_read = true;

            // Check all riders for viable weapons
            for rider_id in self.base.get_contained_object_ids().to_vec() {
                let Some(rider_obj) = self.objects().get_object(rider_id)
                else {
                    continue;
                };
                let Ok(rider) = rider_obj.try_read() else {
                    every_rider_read = false;
                    continue;
                };
                any_rider_has_viable_weapon |= transport_rider_has_viable_weapon(&rider);

                if any_rider_has_viable_weapon {
                    break;
                }
            }

            if every_rider_read {
                if let Some(owner_arc) = self.get_object() {
                    if let Ok(mut owner_mut) = owner_arc.try_write() {
                        if any_rider_has_viable_weapon {
                            owner_mut.set_weapon_set_flag(WeaponSetType::PlayerUpgrade);
                        } else {
                            owner_mut.clear_weapon_set_flag(WeaponSetType::PlayerUpgrade);
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Serialize state for save/load
    pub fn save_state(&self) -> GameResult<HashMap<String, Vec<u8>>> {
        let mut state = HashMap::new();

        // Save base state
        let base_state = self.base.save_state()?;
        for (key, value) in base_state {
            state.insert(format!("base_{}", key), value);
        }

        // Save transport-specific state
        state.insert(
            "payload_created".to_string(),
            vec![if self.payload_created { 1 } else { 0 }],
        );
        state.insert(
            "extra_slots_in_use".to_string(),
            self.extra_slots_in_use.to_le_bytes().to_vec(),
        );
        state.insert(
            "frame_exit_not_busy".to_string(),
            self.frame_exit_not_busy.to_le_bytes().to_vec(),
        );

        Ok(state)
    }

    /// Deserialize state for save/load
    pub fn load_state(&mut self, state: &HashMap<String, Vec<u8>>) -> GameResult<()> {
        // Extract base state
        let mut base_state = HashMap::new();
        for (key, value) in state {
            if let Some(base_key) = key.strip_prefix("base_") {
                base_state.insert(base_key.to_string(), value.clone());
            }
        }

        // Load base state
        self.base.load_state(&base_state)?;

        // Load transport-specific state
        if let Some(data) = state.get("payload_created") {
            self.payload_created = data.get(0).copied().unwrap_or(0) != 0;
        }

        if let Some(data) = state.get("extra_slots_in_use") {
            if data.len() >= 4 {
                let bytes: [u8; 4] = data[0..4]
                    .try_into()
                    .map_err(|_| "Invalid extra_slots_in_use data")?;
                self.extra_slots_in_use = i32::from_le_bytes(bytes);
            }
        }

        if let Some(data) = state.get("frame_exit_not_busy") {
            if data.len() >= 4 {
                let bytes: [u8; 4] = data[0..4]
                    .try_into()
                    .map_err(|_| "Invalid frame_exit_not_busy data")?;
                self.frame_exit_not_busy = u32::from_le_bytes(bytes);
            }
        }

        Ok(())
    }

    /// Post-process after loading
    pub fn load_post_process(&mut self) -> GameResult<()> {
        self.base.load_post_process()
    }

    /// Add object to containment
    pub fn add_to_contain(&mut self, obj_id: ObjectID) -> GameResult<()> {
        if super::should_cancel_containment_after_booby_trap(
            &self.objects(),
            {
                let id = self.get_object_id();
                if id == crate::common::INVALID_ID {
                    None
                } else {
                    Some(id)
                }
            },
            obj_id,
        ) {
            return Ok(());
        }

        let obj = self.objects()
            .get_object(obj_id)
            .ok_or("Transport contain object not found")?;

        let was_selected = obj
            .try_read()
            .ok()
            .and_then(|guard| guard.get_drawable())
            .and_then(|drawable| drawable.try_read().ok().map(|draw| draw.is_selected()))
            .unwrap_or(false);

        {
            let Ok(obj_ref) = obj.try_read() else {
                return Err("Transport passenger lock busy".into());
            };
            if !self.is_valid_container_for(&*obj_ref, true) {
                return Err("Object not valid for this transport container".into());
            }
            let already_listed = self.base.get_contained_object_ids().contains(&obj_id);
            let contained_by = obj_ref.get_contained_by();
            if contained_by.is_some()
                && (already_listed || contained_by != Some(self.get_object_id()))
            {
                return Ok(());
            }
        }

        self.add_to_contain_list(obj_id)?;
        let should_remove_from_world = obj
            .try_read()
            .map(|obj_guard| self.base.is_enclosing_container_for(&*obj_guard))
            .unwrap_or(false);
        if should_remove_from_world {
            let _ = self.base.add_or_remove_obj_from_world(obj_id, false);
        }
        self.base.redeploy_occupants()?;
        if let Err(err) = self.on_containing(obj_id, was_selected) {
            self.base.unlink_contained_id(obj_id);
            if should_remove_from_world {
                let _ = self.base.add_or_remove_obj_from_world(obj_id, true);
            }
            let _ = self.base.redeploy_occupants();
            return Err(err);
        }
        self.base.do_load_sound();
        Ok(())
    }

    /// Add object to contain list (internal method)
    pub fn add_to_contain_list(&mut self, obj_id: ObjectID) -> GameResult<()> {
        self.base.add_to_contain_list(obj_id)
    }

    /// Remove object from containment
    pub fn remove_from_contain(
        &mut self,
        obj_id: ObjectID,
        expose_stealth_units: bool,
    ) -> GameResult<()> {
        self.remove_passenger(obj_id, expose_stealth_units, true)
            .map(|_| ())
    }

    pub(crate) fn remove_passenger(
        &mut self,
        obj_id: ObjectID,
        expose_stealth_units: bool,
        run_exit_hook: bool,
    ) -> GameResult<(bool, bool)> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok((false, false));
        };

        if !self.base.get_contained_object_ids().contains(&obj_id) {
            return Ok((false, false));
        }

        let Some(stealth_garrison) = self.base.remove_from_contain_list(obj_id) else {
            return Err("Transport passenger lock busy".into());
        };
        // C++ OpenContain::removeFromContainViaIterator (`OpenContain.cpp:621-633`):
        // KINDOF_STEALTH_GARRISON + exposeStealthUnits → stealth->markAsDetected().
        if expose_stealth_units {
            if let Ok(obj_guard) = obj.try_read() {
                if obj_guard.is_kind_of(KindOf::StealthGarrison) {
                    if let Some(stealth) = obj_guard.get_stealth() {
                        if let Ok(mut stealth_guard) = stealth.lock() {
                            stealth_guard.mark_as_detected();
                        }
                    }
                }
            }
        }
        let should_add_to_world = obj
            .try_read()
            .map(|obj_guard| self.base.is_enclosing_container_for(&*obj_guard))
            .unwrap_or(false);
        if should_add_to_world {
            let _ = self.base.add_or_remove_obj_from_world(obj_id, true);
            let owner_id = self.get_object_id();
            if owner_id != crate::common::INVALID_ID {
                if let Some(owner_arc) = self.get_object() {
                    if let Ok(owner_guard) = owner_arc.try_read() {
                        let pos = *owner_guard.get_position();
                        let layer = owner_guard.get_layer();
                        drop(owner_guard);
                        if let Ok(mut obj_guard) = obj.try_write() {
                            let _ = obj_guard.set_position(&pos);
                            obj_guard.set_layer(layer);
                        }
                    }
                }
            }
        }
        self.base.do_unload_sound();
        if !run_exit_hook {
            return Ok((stealth_garrison, should_add_to_world));
        }
        if let Err(err) = self.on_removing(obj_id) {
            let _ = self.base.add_to_contain_list_id(obj_id, stealth_garrison);
            if should_add_to_world {
                let _ = self.base.add_or_remove_obj_from_world(obj_id, false);
            }
            return Err(err);
        }

        if self.base.note_removed_from(obj_id).is_err() {
            self.base.note_removed_from(obj_id)?;
        }
        Ok((stealth_garrison, should_add_to_world))
    }

    /// Check if this is an enclosing container for the given object
    pub fn is_enclosing_container_for(&self, obj: &Object) -> bool {
        // Transport containers enclose their contents
        // Could add transport-specific logic here if needed
        self.base.is_enclosing_container_for(obj)
    }

    /// Redeploy all occupants from the transport
    pub fn redeploy_occupants(&mut self) -> GameResult<()> {
        // Delegate to base implementation which removes all and places at container position
        self.base.redeploy_occupants()
    }

    /// Get container pips info for UI display
    pub fn get_container_pips_info(&self) -> (i32, i32) {
        // For transport containers, we need to account for extra slots
        let total = self.get_contain_max();
        let full = self.base.get_contain_count() as i32 + self.extra_slots_in_use;
        (total, full)
    }
}

impl Snapshotable for TransportContain {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::crc(&self.base, xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;

        Snapshotable::xfer(&mut self.base, xfer)?;
        xfer.xfer_bool(&mut self.payload_created)
            .map_err(|e| e.to_string())?;
        xfer.xfer_int(&mut self.extra_slots_in_use)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut self.frame_exit_not_busy)
            .map_err(|e| e.to_string())?;

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Snapshotable::load_post_process(&mut self.base)
    }
}

impl ContainModuleInterface for TransportContain {
    fn bind_owning_world(&mut self, world: &std::sync::Weak<crate::system::engine_stores::WorldServices>) {
        self.base.bind_owning_world(world);
    }

    fn supports_owned_numbered_exit(&self) -> bool {
        self.module_data.read().base.number_of_exit_paths > 0
    }
    fn finish_owned_numbered_exit(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> crate::modules::OwnedContainExitPath {
        self.base.finish_numbered_exit_with_world(world)
    }
    fn supports_owned_zero_path_exit(&self) -> bool {
        self.module_data.read().base.number_of_exit_paths <= 0
    }
    fn finish_owned_zero_path_exit(&mut self, world: &mut dyn crate::modules::ai_world::AiWorld) {
        self.base.finish_zero_path_exit_with_world(world);
    }
    fn supports_owned_enter(&self) -> bool {
        true
    }
    fn requires_owned_weapon_refresh(&self) -> bool {
        self.module_data.read().armed_riders_upgrade_weapon_set
    }
    fn remove_from_contain_with_world(
        &mut self,
        id: ObjectID,
        expose: bool,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.remove_with_world(id, expose, world)
    }
    fn add_to_contain_with_world(
        &mut self,
        id: ObjectID,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.enter_with_world(id, world)
    }

    fn set_rally_point(&mut self, pos: Coord3D) {
        self.base.set_rally_point(pos);
    }

    fn get_rally_point(&self) -> Option<Coord3D> {
        self.base.get_rally_point()
    }

    fn exit_object_via_door(
        &mut self,
        obj_id: ObjectID,
        door: ExitDoorType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if matches!(door, ExitDoorType::None | ExitDoorType::NoneAvailable)
            || self.objects()
                .get_object(obj_id)
                .is_none()
        {
            return Ok(());
        }
        // C++ virtual removeFromContain runs TransportContain::onRemoving,
        // before the inherited OpenContain exit placement and door animation.
        self.remove_from_contain(obj_id, false)?;
        self.base
            .exit_removed_object_via_door(obj_id)
            .map_err(|e| e.into())
    }

    fn exit_object_in_a_hurry(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.objects()
            .get_object(obj_id)
            .is_none()
        {
            return Ok(());
        }
        self.remove_from_contain(obj_id, false)?;
        self.base
            .exit_removed_object_in_a_hurry(obj_id)
            .map_err(|e| e.into())
    }

    fn can_contain(&self, object_id: ObjectID) -> bool {
        self.objects()
            .with_object(object_id, |obj_guard| {
                self.is_valid_container_for(obj_guard, true)
            })
            .unwrap_or(false)
    }

    fn contain_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.add_to_contain(object_id).map_err(|e| e.to_string())
    }

    fn release_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.remove_from_contain(object_id, false)
            .map_err(|e| e.to_string())
    }

    fn remove_from_contain(
        &mut self,
        object_id: ObjectID,
        expose_stealth: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        TransportContain::remove_from_contain(self, object_id, expose_stealth).map_err(|e| e.into())
    }

    fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectID]> {
        ContainModuleInterface::get_contained_objects(&self.base)
    }

    fn get_contained_count(&self) -> usize {
        ContainModuleInterface::get_contained_count(&self.base)
    }

    fn get_player_who_entered(&self) -> PlayerMaskType {
        self.base.get_player_who_entered()
    }

    fn get_max_capacity(&self) -> usize {
        let max = self.get_contain_max();
        if max < 0 { usize::MAX } else { max as usize }
    }

    fn get_container_pips_to_show(&self) -> (i32, i32, bool) {
        let (total, full) = self.get_container_pips_info();
        (total, full, true)
    }

    fn snapshot_crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::crc(self, xfer)
    }

    fn snapshot_xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }

    fn snapshot_load_post_process_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.base.load_post_process_with_world(world)
    }
    fn exit_busy_with_observations(&self, frame: u32, above_terrain: bool) -> bool {
        self.module_data.read().is_delay_exit_in_air && above_terrain || frame < self.frame_exit_not_busy
    }
    fn snapshot_load_post_process(&mut self) -> Result<(), String> {
        Snapshotable::load_post_process(self)
    }

    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        TransportContain::update(self).map_err(|e| e.into())
    }

    fn on_damage(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_damage(damage_info).map_err(|e| e.into())
    }

    fn on_die(
        &mut self,
        damage_info: Option<&DamageInfo>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        TransportContain::on_die(self, damage_info).map_err(|e| e.into())
    }

    fn on_die_with_owner(
        &mut self,
        owner: &Object,
        damage_info: Option<&DamageInfo>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        TransportContain::on_die_for_owner(self, Some(owner), damage_info).map_err(|e| e.into())
    }

    fn on_collide_enter(
        &mut self,
        other_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if !self.base.collide_enter_eject_foreign(other_id)? {
            return Ok(());
        }
        let Some(other) = self.objects().get_object(other_id) else {
            return Ok(());
        };
        let valid = other
            .try_read()
            .map(|guard| self.is_valid_container_for(&*guard, true))
            .unwrap_or(false);
        if valid {
            self.add_to_contain(other_id)?;
        }
        Ok(())
    }

    fn is_valid_container_for(&self, obj: &Object, check_capacity: bool) -> bool {
        TransportContain::is_valid_container_for(self, obj, check_capacity)
    }

    fn is_valid_container_for_with_world(
        &self,
        obj: &Object,
        owner: &Object,
        capacity: bool,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> bool {
        if let Some(rider_id) = super::unwrap_special_zero_slot_rider(obj) {
            if rider_id == owner.get_id() || rider_id == obj.get_id() {
                return false;
            }
            let Some(rider) = world.object(rider_id) else {
                return false;
            };
            let Ok(rider) = rider.read() else {
                return false;
            };
            return self
                .base
                .is_valid_container_for_with_world(&rider, owner, capacity, world)
                && self.accepts_slots(&rider, owner, capacity);
        }
        self.base
            .is_valid_container_for_with_world(obj, owner, capacity, world)
            && self.accepts_slots(obj, owner, capacity)
    }

    fn is_valid_container_for_with_owner(
        &self,
        obj: &Object,
        owner: &Object,
        check_capacity: bool,
    ) -> bool {
        // Special zero-slot wrappers retain their existing inner-rider
        // resolution boundary until the caller supplies that third Object.
        // Even here the owner is the supplied borrow, never rediscovered.
        if let Some(rider_id) = super::unwrap_special_zero_slot_rider(obj) {
            return self.objects()
                .with_object(rider_id, |rider| {
                    self.is_valid_container_for_rider_with_owner(rider, owner, check_capacity)
                })
                .unwrap_or(false);
        }
        self.is_valid_container_for_rider_with_owner(obj, owner, check_capacity)
    }

    fn add_to_contain(
        &mut self,
        obj: &Object,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.contain_object(obj.get_id()).map_err(|e| e.into())
    }

    fn add_to_contain_list(
        &mut self,
        obj: &Object,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        TransportContain::add_to_contain_list(self, obj.get_id()).map_err(|e| e.into())
    }

    fn enable_load_sounds(
        &mut self,
        enabled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.enable_load_sounds(enabled);
        Ok(())
    }

    fn on_object_wants_to_enter_or_exit(
        &mut self,
        obj: &Object,
        want: ContainWant,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_object_wants_to_enter_or_exit(obj, want);
        Ok(())
    }

    fn is_immune_to_clear_building_attacks(&self) -> bool {
        true
    }

    fn on_capture(
        &mut self,
        owner: &Object,
        old_owner: Option<&Arc<RwLock<Player>>>,
        new_owner: Option<&Arc<RwLock<Player>>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        TransportContain::on_capture(self, owner, old_owner, new_owner).map_err(|e| e.into())
    }

    fn is_passenger_allowed_to_fire(&self, id: Option<ObjectID>) -> bool {
        TransportContain::is_passenger_allowed_to_fire(self, id)
    }

    fn passes_weapon_bonus_to_passengers(&self) -> bool {
        self.base.passes_weapon_bonus_to_passengers()
    }

    fn set_passenger_allowed_to_fire(&mut self, allowed: bool) {
        self.base.set_passenger_allowed_to_fire(allowed);
    }

    fn has_objects_wanting_to_enter_or_exit(&self) -> bool {
        self.base.has_objects_wanting_to_enter_or_exit()
    }

    fn is_special_overlord_style_container(&self) -> bool {
        TransportContain::is_special_overlord_style_container(self)
    }

    fn is_rider_change_contain(&self) -> bool {
        TransportContain::is_rider_change_contain(self)
    }

    fn on_selling(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_selling().map_err(|e| e.into())
    }

    fn supports_owned_lifecycle(&self) -> bool {
        true
    }
    fn owned_physical_members(&self) -> Option<Vec<ObjectID>> {
        Some(self.base.get_contained_object_ids().to_vec())
    }
    fn owned_death_policy(
        &self,
        owner: &Object,
        damage: &DamageInfo,
    ) -> Option<crate::modules::OwnedContainDeathPolicy> {
        let mut policy =
            crate::modules::ContainModuleInterface::owned_death_policy(&self.base, owner, damage)?;
        policy.destroy_blocked = Some(self.module_data.read().destroy_riders_who_are_not_free_to_exit);
        Some(policy)
    }
    fn supports_owned_redeployment(&self) -> bool {
        true
    }
    fn begin_owned_redeployment(&mut self) -> Vec<ObjectID> {
        self.base.begin_owned_redeployment()
    }
    fn owned_next_firepoint(&mut self, bones: &[Matrix3D]) -> Option<Matrix3D> {
        self.base.owned_next_firepoint(bones)
    }
    fn owned_firepoint_index(&self) -> usize {
        self.base.owned_firepoint_index()
    }
    fn advance_owned_firepoint(&mut self) {
        self.base.advance_owned_firepoint();
    }
    fn redeploy_riders_at(&mut self, owner_pos: &Coord3D, fire_points: &[Matrix3D]) {
        self.base.redeploy_riders_at(owner_pos, fire_points);
    }

    fn passengers_in_turret(&self) -> bool {
        self.base.passengers_in_turret()
    }

    fn on_containing(
        &mut self,
        obj_id: ObjectID,
        was_selected: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        TransportContain::on_containing(self, obj_id, was_selected).map_err(|e| e.into())
    }

    fn on_removing(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        TransportContain::on_removing(self, obj_id).map_err(|e| e.into())
    }

    fn remove_all_contained(
        &mut self,
        expose_stealth: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let object_ids: Vec<_> = self.base.get_contained_object_ids().to_vec();
        for obj_id in object_ids {
            if let Err(err) = self.remove_from_contain(obj_id, expose_stealth) {
                log::warn!(
                    "TransportContain::remove_all_contained failed for {}: {}",
                    obj_id,
                    err
                );
            }
        }
        Ok(())
    }

    fn harm_and_force_exit_all_contained(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let object_ids = self.base.get_contained_object_ids().to_vec();
        for obj_id in object_ids {
            if let Err(err) = self.remove_from_contain(obj_id, true) {
                log::warn!(
                    "TransportContain::harm_and_force_exit failed for {}: {}",
                    obj_id,
                    err
                );
                continue;
            }
            if let Some(obj) = self.objects().get_object(obj_id) {
                if let Ok(mut guard) = obj.try_write() {
                    let _ = guard.attempt_damage(damage_info);
                }
            }
        }
        Ok(())
    }

    fn kill_all_contained(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let object_ids = self.base.get_contained_object_ids().to_vec();
        for obj_id in object_ids {
            if let Err(err) = self.remove_from_contain(obj_id, true) {
                log::warn!(
                    "TransportContain::kill_all_contained failed for {}: {}",
                    obj_id,
                    err
                );
                continue;
            }
            if let Some(obj) = self.objects().get_object(obj_id) {
                if let Ok(mut guard) = obj.try_write() {
                    guard.kill(None, None);
                }
            }
        }
        Ok(())
    }

    fn reserve_door_for_exit(
        &mut self,
        _spawner: Option<&Object>,
        spawn: Option<&Object>,
    ) -> ExitDoorType {
        let Some(obj) = spawn else {
            return ExitDoorType::Primary;
        };
        if self.is_specific_rider_free_to_exit(obj) {
            ExitDoorType::Primary
        } else {
            ExitDoorType::NoneAvailable
        }
    }

    fn is_displayed_on_control_bar(&self) -> bool {
        TransportContain::is_displayed_on_control_bar(self)
    }

    fn process_damage_to_contained(&mut self, percent_damage: f32) {
        let _ = TransportContain::process_damage_to_contained(self, percent_damage);
    }
}

impl ContainerInterface for TransportContain {
    fn can_contain(&self, obj: &Object) -> bool {
        self.is_valid_container_for(obj, true)
    }

    fn add_object(&mut self, obj_id: ObjectID) -> GameResult<()> {
        self.add_to_contain(obj_id)
    }

    fn remove_object(&mut self, obj_id: ObjectID) -> GameResult<()> {
        self.remove_from_contain(obj_id, false)
    }

    fn get_usage(&self) -> (u32, u32) {
        let current = self.base.get_contain_count();
        let max = match self.get_contain_max() {
            super::CONTAIN_MAX_UNKNOWN => u32::MAX,
            value if value < 0 => u32::MAX,
            value => value as u32,
        };
        (current, max)
    }
}

#[cfg(test)]
#[path = "transport_admission_tests.rs"]
mod transport_admission_tests;

#[cfg(test)]
#[path = "transport_door_exit_tests.rs"]
mod door_exit_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{DefaultThingTemplate, ObjectStatusMaskType};
    use crate::object::registry::OBJECT_REGISTRY;
    use crate::player::{Player, ThePlayerList};
    use crate::team::Team;

    #[test]
    fn test_transport_contain_creation() {
        let module_data = TransportContainModuleData {
            slot_capacity: 8,
            exit_delay: 30,
            go_aggressive_on_exit: true,
            ..Default::default()
        };

        assert_eq!(module_data.slot_capacity, 8);
        assert_eq!(module_data.exit_delay, 30);
        assert_eq!(module_data.go_aggressive_on_exit, true);
    }

    #[test]
    fn test_initial_payload() {
        let payload = InitialPayload {
            name: "Infantry".to_string(),
            count: 5,
        };

        assert_eq!(payload.name, "Infantry");
        assert_eq!(payload.count, 5);
    }

    fn reset_players() {
        let __player_list_arc = ThePlayerList();
        let mut list = __player_list_arc.write().expect("player list write");
        list.clear();
        list.add_player(Arc::new(RwLock::new(Player::new(0))));
    }

    fn owned_object(name: &str, id: ObjectID, player_index: u32) -> Arc<RwLock<Object>> {
        let team = Arc::new(RwLock::new(Team::new(
            format!("{name}Team").into(),
            id + 10_000,
        )));
        team.write()
            .expect("team write")
            .set_controlling_player_id(Some(player_index));
        let template = Arc::new(DefaultThingTemplate::new(name.to_string()));
        Object::new_with_id(template, id, ObjectStatusMaskType::none(), Some(team))
            .expect("owned test object")
    }

    fn slotted_passenger(name: &str, id: ObjectID, slots: i32) -> Arc<RwLock<Object>> {
        let team = Arc::new(RwLock::new(Team::new(
            format!("{name}Team").into(),
            id + 10_000,
        )));
        team.write()
            .expect("team write")
            .set_controlling_player_id(Some(0));
        let mut template = DefaultThingTemplate::new(name.to_string());
        let mut fields = HashMap::new();
        fields.insert("KindOf".to_string(), "INFANTRY".to_string());
        fields.insert("TransportSlotCount".to_string(), slots.to_string());
        template
            .parse_object_fields_from_ini(&fields)
            .expect("valid template fixture");
        Object::new_with_id(
            Arc::new(template),
            id,
            ObjectStatusMaskType::none(),
            Some(team),
        )
        .expect("slotted passenger")
    }

    fn transport_for(owner: &Arc<RwLock<Object>>, slots: i32) -> TransportContain {
        let data = TransportContainModuleData {
            slot_capacity: slots,
            ..Default::default()
        };
        crate::object::contain::bound_to_test_world(TransportContain::new(Arc::downgrade(owner), ModuleDataHandle::new(crate::contain_module_overrides::ContainModuleDataAdapter::new(data))).expect("transport contain"))
    }

    #[test]
    fn trait_containment_uses_transport_slots_like_cpp() {
        let _lock = crate::test_sync::lock();
        reset_players();
        let owner = owned_object("TransportOwner", 95001, 0);
        let passenger = slotted_passenger("TwoSlotPassenger", 95002, 2);
        let mut contain = transport_for(&owner, 3);

        assert_eq!(contain.get_contain_max(), 3);
        assert!(contain.is_valid_container_for(&passenger.read().expect("passenger read"), true));
        ContainModuleInterface::contain_object(&mut contain, 95002).expect("contain passenger");

        assert_eq!(ContainModuleInterface::get_contained_count(&contain), 1);
        assert_eq!(contain.get_extra_slots_in_use(), 1);
        assert_eq!(contain.get_container_pips_info(), (3, 2));
        assert_eq!(
            ContainModuleInterface::get_container_pips_to_show(&contain),
            (3, 2, true)
        );
        assert_eq!(
            passenger.read().expect("passenger read").get_contained_by(),
            Some(95001)
        );

        OBJECT_REGISTRY.unregister_object(95001);
        OBJECT_REGISTRY.unregister_object(95002);
        ThePlayerList().write().expect("player list write").clear();
    }

    /// C++ each GameEngine's TransportContain resolves riders through its own
    /// TheGameLogic (TransportContain.cpp addToContain via OpenContain). Two
    /// worlds with the same ids take turns on ONE thread: a transport bound to
    /// world A, driven while world B is published, loads and unloads world A's
    /// rider only.
    #[test]
    fn transports_resolve_their_own_world_when_worlds_take_turns_on_one_thread() {
        use crate::system::engine_stores::{with_active_stores, EngineStores};
        let _lock = crate::test_sync::lock();
        let common = Arc::new(game_engine::common::common_services::CommonServices::new());
        game_engine::common::common_services::with_common_services(&common, || {
            let world_a = Arc::new(EngineStores::new_for_world());
            let world_b = Arc::new(EngineStores::new_for_world());
            const OWNER: ObjectID = 95101;
            const RIDER: ObjectID = 95102;
            let build = |stores: &Arc<EngineStores>, tag: &str| {
                with_active_stores(stores, || {
                    reset_players();
                    let owner = owned_object(&format!("TurnTransport{tag}"), OWNER, 0);
                    let rider = slotted_passenger(&format!("TurnRider{tag}"), RIDER, 1);
                    let mut contain = transport_for(&owner, 2);
                    ContainModuleInterface::bind_owning_world(
                        &mut contain,
                        &Arc::downgrade(stores.services()),
                    );
                    (owner, rider, contain)
                })
            };
            let (_owner_a, rider_a, mut transport_a) = build(&world_a, "A");
            let (_owner_b, rider_b, mut transport_b) = build(&world_b, "B");
            let contained_by = |rider: &Arc<RwLock<Object>>| rider.read().expect("rider").get_contained_by();

            with_active_stores(&world_b, || {
                ContainModuleInterface::contain_object(&mut transport_a, RIDER).expect("load A");
            });
            assert_eq!(contained_by(&rider_a), Some(OWNER), "world A's rider boarded A");
            assert_eq!(contained_by(&rider_b), None, "world B's same-id rider untouched");
            assert_eq!(transport_a.get_extra_slots_in_use(), 0);

            with_active_stores(&world_a, || {
                ContainModuleInterface::contain_object(&mut transport_b, RIDER).expect("load B");
            });
            with_active_stores(&world_b, || {
                ContainModuleInterface::release_object(&mut transport_a, RIDER).expect("unload A");
            });
            assert_eq!(contained_by(&rider_a), None, "world A's rider left A");
            assert_eq!(contained_by(&rider_b), Some(OWNER), "world B's rider still aboard B");
            assert_eq!(ContainModuleInterface::get_contained_count(&transport_a), 0);
            assert_eq!(ContainModuleInterface::get_contained_count(&transport_b), 1);

            // Exit delays and busy windows read the owning world's frame
            // (C++ TheGameLogic->getFrame()), not the published one's.
            use std::sync::atomic::Ordering::Relaxed;
            world_a.services().session_flags().in_update_frame_plus_one.store(101, Relaxed);
            world_b.services().session_flags().in_update_frame_plus_one.store(201, Relaxed);
            with_active_stores(&world_b, || assert_eq!(transport_a.logic_frame(), 100));
            with_active_stores(&world_a, || assert_eq!(transport_b.logic_frame(), 200));
            for stores in [&world_a, &world_b] {
                stores.services().session_flags().in_update_frame_plus_one.store(0, Relaxed);
            }
            // Local-player / indicator reads use the owning world's roster.
            with_active_stores(&world_b, || {
                assert!(Arc::ptr_eq(&transport_a.base.players().expect("bound"), world_a.services().players()));
            });

            for stores in [&world_a, &world_b] {
                with_active_stores(stores, || {
                    OBJECT_REGISTRY.unregister_object(OWNER);
                    OBJECT_REGISTRY.unregister_object(RIDER);
                    ThePlayerList().write().expect("player list write").clear();
                });
            }
        });
    }

    #[test]
    fn trait_release_uses_transport_removal_hook_like_cpp() {
        let _lock = crate::test_sync::lock();
        reset_players();
        let owner = owned_object("TransportReleaseOwner", 95003, 0);
        let passenger = slotted_passenger("TransportReleasePassenger", 95004, 2);
        let mut contain = transport_for(&owner, 3);

        ContainModuleInterface::contain_object(&mut contain, 95004).expect("contain passenger");
        ContainModuleInterface::release_object(&mut contain, 95004).expect("release passenger");

        assert_eq!(ContainModuleInterface::get_contained_count(&contain), 0);
        assert_eq!(contain.get_extra_slots_in_use(), 0);
        assert_eq!(
            passenger.read().expect("passenger read").get_contained_by(),
            None
        );

        OBJECT_REGISTRY.unregister_object(95003);
        OBJECT_REGISTRY.unregister_object(95004);
        ThePlayerList().write().expect("player list write").clear();
    }

    #[test]
    fn slot_count_reads_template_field_not_contain_capacity_like_cpp() {
        let _lock = crate::test_sync::lock();
        reset_players();

        // Infantry with a parsed TransportSlotCount and no contain module:
        // C++ Object::getTransportSlotCount returns the template field
        // (Object.cpp:702), not a contain-module capacity.
        let passenger = slotted_passenger("SlotFieldPassenger", 95005, 2);
        assert_eq!(
            passenger
                .read()
                .expect("passenger read")
                .get_transport_slot_count(),
            2
        );

        // A garrisonable building's contain capacity must not leak into its
        // own transport slot count.
        let building = owned_object("GarrisonableBuilding", 95006, 0);
        let data = super::super::OpenContainModuleData {
            contain_max: 20,
            ..Default::default()
        };
        let contain = crate::object::contain::bound_to_test_world(OpenContain::new(Arc::downgrade(&building), ModuleDataHandle::new(crate::contain_module_overrides::ContainModuleDataAdapter::new(data))).expect("building contain"));
        building
            .write()
            .expect("building write")
            .set_contain(Some(Arc::new(Mutex::new(contain))));
        assert_eq!(
            building
                .read()
                .expect("building read")
                .get_transport_slot_count(),
            0
        );

        OBJECT_REGISTRY.unregister_object(95005);
        OBJECT_REGISTRY.unregister_object(95006);
        ThePlayerList().write().expect("player list write").clear();
    }

    #[test]
    fn special_zero_slot_container_sums_rider_slots_like_cpp() {
        let _lock = crate::test_sync::lock();
        reset_players();

        let chute_owner = owned_object("ParachuteContainer", 95007, 0);
        let chute = crate::object::contain::bound_to_test_world(super::super::ParachuteContain::new(
            Arc::downgrade(&chute_owner),
            ModuleDataHandle::new(crate::contain_module_overrides::ContainModuleDataAdapter::new(
                super::super::ParachuteContainModuleData::default(),
            )),
        )
        .expect("chute contain"));
        let chute: Arc<Mutex<dyn ContainModuleInterface>> = Arc::new(Mutex::new(chute));
        chute_owner
            .write()
            .expect("chute write")
            .set_contain(Some(Arc::clone(&chute)));

        // Empty parachute reports zero slots (C++ count starts at 0).
        assert_eq!(
            chute_owner
                .read()
                .expect("chute read")
                .get_transport_slot_count(),
            0
        );

        let rider = slotted_passenger("ChuteRider", 95008, 2);
        // Full C++ attach path (onContaining incl. positionRider re-entry).
        ContainModuleInterface::contain_object(&mut *chute.lock().expect("chute lock"), 95008)
            .expect("attach rider");
        // C++ sums the riders' slot counts for special zero-slot containers
        // (Object.cpp:704-715).
        assert_eq!(
            chute_owner
                .read()
                .expect("chute read")
                .get_transport_slot_count(),
            2
        );

        OBJECT_REGISTRY.unregister_object(95007);
        OBJECT_REGISTRY.unregister_object(95008);
        ThePlayerList().write().expect("player list write").clear();
    }

    #[derive(Debug, Default)]
    struct ExitRecord {
        motive: Option<Coord3D>,
        pitch: f32,
    }

    #[derive(Debug)]
    struct ExitPhysics {
        vel: Coord3D,
        mass: f32,
        com: f32,
        record: Arc<Mutex<ExitRecord>>,
    }

    impl PhysicsBehavior for ExitPhysics {
        fn update(&mut self, _dt: f32) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
        fn get_velocity(&self) -> Coord3D {
            self.vel
        }
        fn set_velocity(&mut self, velocity: &Coord3D) {
            self.vel = *velocity;
        }
        fn is_on_ground(&self) -> bool {
            true
        }
        fn get_mass(&self) -> f32 {
            self.mass
        }
        fn get_center_of_mass_offset(&self) -> f32 {
            self.com
        }
        fn apply_motive_force(&mut self, force: &Coord3D) {
            self.record.lock().expect("exit record").motive = Some(*force);
        }
        fn set_pitch_rate(&mut self, rate: f32) {
            self.record.lock().expect("exit record").pitch = rate;
        }
    }

    fn attach_exit_physics(
        obj: &Arc<RwLock<Object>>,
        vel: Coord3D,
        mass: f32,
        com: f32,
    ) -> (Arc<Mutex<dyn PhysicsBehavior>>, Arc<Mutex<ExitRecord>>) {
        let record = Arc::new(Mutex::new(ExitRecord::default()));
        let physics: Arc<Mutex<dyn PhysicsBehavior>> = Arc::new(Mutex::new(ExitPhysics {
            vel,
            mass,
            com,
            record: Arc::clone(&record),
        }));
        obj.write()
            .expect("attach physics")
            .set_physics(Some(Arc::clone(&physics)));
        (physics, record)
    }

    fn velocity_transport(owner: &Arc<RwLock<Object>>, pitch: f32) -> TransportContain {
        let data = TransportContainModuleData {
            slot_capacity: 4,
            keep_container_velocity_on_exit: true,
            exit_pitch_rate: pitch,
            reset_mood_check_time_on_exit: false,
            ..Default::default()
        };
        crate::object::contain::bound_to_test_world(TransportContain::new(Arc::downgrade(owner), ModuleDataHandle::new(crate::contain_module_overrides::ContainModuleDataAdapter::new(data))).expect("velocity transport"))
    }

    #[test]
    fn on_removing_copies_parent_velocity_and_fall_pitch() {
        let _lock = crate::test_sync::lock();
        reset_players();
        let owner = owned_object("VelTransport", 95121, 0);
        let rider = slotted_passenger("VelRider", 95122, 1);
        let _parent = attach_exit_physics(&owner, Coord3D::new(3.0, -4.0, 1.5), 10.0, 0.0);
        let (_child, child_record) =
            attach_exit_physics(&rider, Coord3D::new(0.0, 0.0, 0.0), 2.0, 4.0);
        let mut contain = velocity_transport(&owner, 0.25);

        contain.on_removing(95122).expect("velocity inherit");

        let recorded = child_record.lock().expect("child record");
        assert_eq!(recorded.motive, Some(Coord3D::new(6.0, -8.0, 3.0)));
        assert_eq!(recorded.pitch, 1.0);
        drop(recorded);

        let still_owner = owned_object("ZeroVelTransport", 95123, 0);
        let still_rider = slotted_passenger("ZeroVelRider", 95124, 1);
        let _still_parent =
            attach_exit_physics(&still_owner, Coord3D::new(0.0, 0.0, 0.0), 1.0, 0.0);
        let (_still_child, still_record) =
            attach_exit_physics(&still_rider, Coord3D::new(1.0, 0.0, 0.0), 3.0, 2.0);
        let mut still = velocity_transport(&still_owner, 0.5);
        still
            .on_removing(95124)
            .expect("real zero velocity is success");
        let recorded = still_record.lock().expect("zero record");
        assert_eq!(recorded.motive, Some(Coord3D::new(0.0, 0.0, 0.0)));
        assert_eq!(recorded.pitch, 1.0);

        OBJECT_REGISTRY.unregister_object(95121);
        OBJECT_REGISTRY.unregister_object(95122);
        OBJECT_REGISTRY.unregister_object(95123);
        OBJECT_REGISTRY.unregister_object(95124);
        ThePlayerList().write().expect("player list write").clear();
    }

    #[test]
    fn missing_exit_bone_preserves_rider_position_like_cpp() {
        // C++ TransportContain.cpp:315-326 sets the rider position only when
        // the drawable reports exactly one pristine ExitBone position.
        let _lock = crate::test_sync::lock();
        let common = Arc::new(game_engine::common::common_services::CommonServices::new());
        let services = crate::system::engine_stores::new_world_services();
        game_engine::common::common_services::with_common_services(&common, || {
            crate::system::engine_stores::with_world_services(&services, missing_exit_bone_body)
        });
    }

    fn missing_exit_bone_body() {
        reset_players();
        let owner = owned_object("NoBoneTransport", 95141, 0);
        let rider = slotted_passenger("NoBoneRider", 95142, 1);
        let _ = owner
            .write()
            .expect("owner")
            .set_position(&Coord3D::new(100.0, 50.0, 0.0));
        let _ = rider
            .write()
            .expect("rider")
            .set_position(&Coord3D::new(5.0, 6.0, 0.0));
        let data = TransportContainModuleData {
            slot_capacity: 4,
            exit_bone: "ExitStart".to_string(),
            reset_mood_check_time_on_exit: false,
            ..Default::default()
        };
        let mut contain = crate::object::contain::bound_to_test_world(TransportContain::new(Arc::downgrade(&owner), ModuleDataHandle::new(crate::contain_module_overrides::ContainModuleDataAdapter::new(data))).expect("transport"));

        contain.on_removing(95142).expect("missing bone removal");

        let pos = *rider.read().expect("rider").get_position();
        assert_eq!((pos.x, pos.y), (5.0, 6.0));

        OBJECT_REGISTRY.unregister_object(95141);
        OBJECT_REGISTRY.unregister_object(95142);
        ThePlayerList().write().expect("player list write").clear();
        // Object::drop runs the destructor tail through the Core AI runtime,
        // which this bounded contain fixture does not install.
        std::mem::forget(contain);
        std::mem::forget(owner);
        std::mem::forget(rider);
    }

    #[test]
    fn on_removing_physics_lock_failure_is_not_zero_velocity_success() {
        let _lock = crate::test_sync::lock();
        reset_players();
        let owner = owned_object("BusyParentTransport", 95131, 0);
        let rider = slotted_passenger("BusyParentRider", 95132, 1);
        let (parent, _parent_record) =
            attach_exit_physics(&owner, Coord3D::new(9.0, 1.0, 0.0), 1.0, 0.0);
        let (_child, child_record) =
            attach_exit_physics(&rider, Coord3D::new(0.0, 0.0, 0.0), 5.0, 2.0);
        let mut contain = velocity_transport(&owner, 0.5);
        let _busy_parent = parent.lock().expect("hold parent physics");

        let err = contain.on_removing(95132);
        assert!(
            err.is_err(),
            "parent physics lock failure must not report success"
        );
        let recorded = child_record.lock().expect("child record");
        assert!(
            recorded.motive.is_none(),
            "lock failure must not apply a zero-velocity force"
        );
        assert_eq!(recorded.pitch, 0.0);
        drop(recorded);
        drop(_busy_parent);

        let owner = owned_object("BusyChildTransport", 95133, 0);
        let rider = slotted_passenger("BusyChildRider", 95134, 1);
        let _parent = attach_exit_physics(&owner, Coord3D::new(9.0, 1.0, 0.0), 1.0, 0.0);
        let (child, child_record) =
            attach_exit_physics(&rider, Coord3D::new(0.0, 0.0, 0.0), 5.0, 2.0);
        let mut contain = velocity_transport(&owner, 0.5);
        let _busy_child = child.lock().expect("hold rider physics");

        let err = contain.on_removing(95134);
        assert!(
            err.is_err(),
            "rider physics lock failure must not report success"
        );
        let recorded = child_record.lock().expect("child record");
        assert!(recorded.motive.is_none());
        assert_eq!(recorded.pitch, 0.0);

        OBJECT_REGISTRY.unregister_object(95131);
        OBJECT_REGISTRY.unregister_object(95132);
        OBJECT_REGISTRY.unregister_object(95133);
        OBJECT_REGISTRY.unregister_object(95134);
        ThePlayerList().write().expect("player list write").clear();
    }
}
