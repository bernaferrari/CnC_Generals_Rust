//! JetAIUpdate module data + minimal runtime hooks.
//!
//! Ported from GameLogic/Module/JetAIUpdate.h and
//! GameLogic/Object/Update/AIUpdate/JetAIUpdate.cpp.

use std::sync::{Arc, RwLock};

use crate::ai::states::AICommandParmsStorage;
use crate::ai::states::AIStateMachineDriver;
use crate::ai::{AiCommandParams, AiCommandType};
use game_engine::common::audio::AudioEventRts;
use crate::common::{
    AsciiString, Bool, Coord3D, DrawableID, INVALID_ID, KindOf, LocomotorSetType, Matrix3D,
    ModelConditionFlags, ObjectID, ObjectStatusMaskType, ObjectStatusTypes, Real, UnsignedInt,
    WEAPONSLOT_COUNT,
};
use crate::damage::{DamageInfo, DamageType, DeathType};
use crate::helpers::{TheAudio, TheGameClient, TheGameLogic, TheTerrainLogic, TheThingFactory};
use crate::modules::BehaviorModuleInterface;
use crate::modules::BodyModuleInterfaceExt;
use crate::modules::ai_state_runtime::AiStateRuntime;
use crate::object::behavior::behavior_module::{PPInfo, RunwayReservationType};
use crate::object::drawable::DrawableArcExt;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::unit::UnitAiStateLoan;
use crate::terrain::get_terrain_logic;
use crate::waypoint::Waypoint;
use crate::weapon::{WeaponReloadType, WeaponSlotType, WeaponStatus};
pub use game_engine::common::thing::jet_ai_data::JetAIUpdateModuleData;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};
use generals_sim::aircraft_producer::AircraftProducerLocation;
use generals_sim::airfield_rearm::AirfieldRearm;
use generals_sim::airfield_circling::{AirfieldSearchCadence, fuel_damage_per_update};

mod commands;
mod lockon;
mod state_machine;
mod update;
#[cfg(test)]
mod tests;

/// Wave 309: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

fn std_angle_diff(a: Real, b: Real) -> Real {
    let mut d = a - b;
    const PI: Real = std::f32::consts::PI;
    const TWO_PI: Real = 2.0 * PI;
    while d > PI {
        d -= TWO_PI;
    }
    while d < -PI {
        d += TWO_PI;
    }
    d
}

/// C++ JetAIUpdate.cpp:424-447 intersectInfiniteLine2D
fn intersect_infinite_line_2d(
    ax: Real,
    ay: Real,
    ao: Real,
    cx: Real,
    cy: Real,
    co: Real,
    ix: &mut Real,
    iy: &mut Real,
) -> bool {
    let bx = ax + ao.cos();
    let by = ay + ao.sin();
    let dx = cx + co.cos();
    let dy = cy + co.sin();
    let denom = (bx - ax) * (dy - cy) - (by - ay) * (dx - cx);
    if denom == 0.0 {
        return false;
    }
    let r = ((ay - cy) * (dx - cx) - (ax - cx) * (dy - cy)) / denom;
    *ix = ax + r * (bx - ax);
    *iy = ay + r * (by - ay);
    true
}

fn taxi_intermediate_point(info: &PPInfo) -> Option<Coord3D> {
    let orient = (info.runway_prep.y - info.parking_space.y)
        .atan2(info.runway_prep.x - info.parking_space.x);
    if std_angle_diff(orient, info.parking_orientation).abs() <= std::f32::consts::PI / 128.0 {
        return None;
    }
    let mut pt = Coord3D::new(0.0, 0.0, (info.parking_space.z + info.runway_prep.z) * 0.5);
    if intersect_infinite_line_2d(
        info.parking_space.x,
        info.parking_space.y,
        info.parking_orientation,
        info.runway_prep.x,
        info.runway_prep.y,
        info.parking_orientation + std::f32::consts::PI / 2.0,
        &mut pt.x,
        &mut pt.y,
    ) {
        Some(pt)
    } else {
        None
    }
}

fn calc_dist_sqr(a: &Coord3D, b: &Coord3D) -> Real {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    let dz = a.z - b.z;
    dx * dx + dy * dy + dz * dz
}

/// C++ JetAIUpdate.cpp:103-123 getPP — dead/sold/non-airfield producers are dropped.
fn airfield_is_usable(guard: &crate::object::Object) -> bool {
    !guard.is_effectively_dead()
        && guard.is_kind_of(KindOf::FSAirfield)
        && !guard.test_status(ObjectStatusTypes::Sold)
}

fn reload_jet_countermeasures(obj: &crate::object::Object) {
    let Some(mut module) = obj.get_countermeasures_behavior_interface() else {
        return;
    };
    let Ok(mut guard) = module.access() else {
        return;
    };
    if let Some(cbi) = guard.get_countermeasures_behavior_interface() {
        let _ = cbi.reload_countermeasures();
    }
}

fn register_taxi_to_takeoff(id: ObjectID) {
    let services = crate::system::engine_stores::active_services();
    if let Ok(mut ids) = services.taxi_to_takeoff().lock() {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
}

fn unregister_taxi_to_takeoff(id: ObjectID) {
    let services = crate::system::engine_stores::active_services();
    if let Ok(mut ids) = services.taxi_to_takeoff().lock() {
        ids.retain(|entry| *entry != id);
    }
}

fn is_registered_taxi_to_takeoff(id: ObjectID) -> bool {
    let services = crate::system::engine_stores::active_services();
    services
        .taxi_to_takeoff()
        .lock()
        .map(|ids| ids.contains(&id))
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JetFlag {
    HasPendingCommand = 0,
    AllowAirLoco = 1,
    HasProducerLocation = 2,
    TakeoffInProgress = 3,
    LandingInProgress = 4,
    UseSpecialReturnLoco = 5,
    AllowCircling = 6,
    AllowInterruptAndResumeOfCurStateForReload = 7,
    TaxiInProgress = 8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JetAIStateType {
    ReturningForLanding,
    TakingOffAwaitClearance,
    TaxiToTakeoff,
    PauseBeforeTakeoff,
    TakingOff,
    LandingAwaitClearance,
    Landing,
    TaxiFromLanding,
    TaxiFromHangar,
    OrientForParkingPlace,
    ReloadAmmo,
    ReturnToDeadAirfield,
    CirclingDeadAirfield,
}

struct JetStateMachine {
    state: Option<JetAIStateType>,
    needs_runway: bool,
    pause_until: UnsignedInt,
    pause_transfer: UnsignedInt,
    rearm: Option<AirfieldRearm>,
    circling_airfield_search: AirfieldSearchCadence,
    landing_sound_played: bool,
    takeoff_max_lift: Real,
    takeoff_max_speed: Real,
    waited_for_taxi_id: ObjectID,
    reset_timer: bool,
    pause_afterburners: bool,
    taxi_path_issued: bool,
    flight_path_issued: bool,
    skip_current: bool,
    heli_path: [Coord3D; 2],
    heli_index: i32,
    heli_parking_loc: Coord3D,
    heli_parking_orientation: Real,
}

/// JetAIUpdate runtime state (port of C++ JetAIUpdate fields).
pub struct JetAIUpdate {
    /// C++ TheAudio of the engine this Object was born into.
    audio: Option<crate::helpers::TheAudio>,
    object_id: ObjectID,
    data: ModuleDataHandle,
    producer_location: AircraftProducerLocation,
    most_recent_command: AICommandParmsStorage,
    afterburner_sound: AudioEventRts,
    afterburners_on: bool,
    attack_loco_expire_frame: UnsignedInt,
    attackers_miss_expire_frame: UnsignedInt,
    return_to_base_frame: UnsignedInt,
    targeted_by: Vec<ObjectID>,
    untargetable_expire_frame: UnsignedInt,
    lockon_drawable: Option<DrawableID>,
    flags: u32,
    landing_pos_for_helipad: Coord3D,
    engines_on: Bool,
    suppress_command_store: Bool,
    state_machine: JetStateMachine,
}

impl JetAIUpdate {
    /// Bind the engine this module's Object was assembled in.
    pub(crate) fn bind_audio(&mut self, audio: Option<crate::helpers::TheAudio>) {
        self.audio = audio;
    }

    pub fn new(data: ModuleDataHandle, object_id: ObjectID) -> Self {
        let needs_runway = data.read().downcast_ref::<JetAIUpdateModuleData>().expect("JetAIUpdate data type").needs_runway;
        Self {
            audio: None,
            object_id,
            data,
            producer_location: AircraftProducerLocation::default(),
            most_recent_command: Self::default_command_storage(),
            afterburner_sound: AudioEventRts::default(),
            afterburners_on: false,
            attack_loco_expire_frame: 0,
            attackers_miss_expire_frame: 0,
            return_to_base_frame: 0,
            targeted_by: Vec::new(),
            untargetable_expire_frame: 0,
            lockon_drawable: None,
            flags: 0,
            landing_pos_for_helipad: Coord3D::new(0.0, 0.0, 0.0),
            engines_on: false,
            suppress_command_store: false,
            state_machine: JetStateMachine::new(needs_runway),
        }
    }

    fn data(&self) -> parking_lot::MappedRwLockReadGuard<'_, JetAIUpdateModuleData> {
        game_engine::common::thing::module::ModuleDataGuard::map(self.data.read(), |data| {
            data.downcast_ref::<JetAIUpdateModuleData>().expect("JetAIUpdate data type")
        })
    }

    fn default_command_storage() -> AICommandParmsStorage {
        AICommandParmsStorage {
            cmd: AiCommandType::NoCommand,
            cmd_source: crate::common::CommandSourceType::FromAi,
            pos: Coord3D::new(0.0, 0.0, 0.0),
            obj: INVALID_ID,
            other_obj: INVALID_ID,
            team_name: String::new(),
            coords: Vec::new(),
            waypoint: None,
            polygon: None,
            int_value: 0,
            damage: crate::common::DamageInfo::new(),
            command_button: None,
            command_button_name: String::new(),
            path: None,
        }
    }

    fn get_object(&self) -> Option<Arc<std::sync::RwLock<crate::object::Object>>> {
        // Wave 309: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        OBJECT_REGISTRY.get_object(self.object_id)
    }

    fn get_object_id(&self) -> ObjectID {
        self.object_id
    }

    fn with_object<R>(&self, f: impl FnOnce(&crate::object::Object) -> R) -> Option<R> {
        if self.object_id == INVALID_ID {
            return None;
        }
        OBJECT_REGISTRY.with_object(self.object_id, f)
    }

    fn with_object_mut<R>(&self, f: impl FnOnce(&mut crate::object::Object) -> R) -> Option<R> {
        if self.object_id == INVALID_ID {
            return None;
        }
        OBJECT_REGISTRY.with_object_mut(self.object_id, f)
    }

    fn producer_object(&self) -> Option<Arc<RwLock<crate::object::Object>>> {
        let producer_id = self
            .with_object(|guard| guard.get_producer_id())
            .unwrap_or(INVALID_ID);
        TheGameLogic::find_object_by_id(producer_id)
    }

    fn with_producer_parking_place<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(
            &mut dyn crate::object::behavior::behavior_module::ParkingPlaceBehaviorInterface,
        ) -> R,
    {
        let airfield = self.producer_object()?;
        let guard = airfield.read().ok()?;
        if !airfield_is_usable(&guard) {
            return None;
        }
        let mut func = func;
        guard.with_parking_place_behavior(|parking| func(parking))
    }

    fn with_airfield_parking_place<F, R>(&self, airfield_id: ObjectID, func: F) -> Option<R>
    where
        F: FnMut(
            &mut dyn crate::object::behavior::behavior_module::ParkingPlaceBehaviorInterface,
        ) -> R,
    {
        let airfield = TheGameLogic::find_object_by_id(airfield_id)?;
        let guard = airfield.read().ok()?;
        if !airfield_is_usable(&guard) {
            return None;
        }
        let mut func = func;
        guard.with_parking_place_behavior(|parking| func(parking))
    }

    fn find_suitable_airfield(&self) -> Option<ObjectID> {
        let Some((pos, off_map)) =
            self.with_object(|guard| (*guard.get_position(), guard.is_off_map()))
        else {
            return None;
        };
        let Some(partition) = crate::helpers::ThePartitionManager::get() else {
            return None;
        };
        partition.get_closest_object(&pos, 999999.0, |candidate| {
            if !candidate.is_kind_of(KindOf::FSAirfield) || candidate.is_off_map() != off_map {
                return false;
            }
            if candidate.is_effectively_dead() {
                return false;
            }
            if candidate.test_status(ObjectStatusTypes::UnderConstruction)
                || candidate.test_status(ObjectStatusTypes::Sold)
            {
                return false;
            }
            let allied = self
                .with_object(|jet_guard| {
                    matches!(
                        jet_guard.relationship_to(candidate),
                        crate::common::Relationship::Allies
                    )
                })
                .unwrap_or(false);
            if !allied {
                return false;
            }
            let mut ok = false;
            candidate.with_parking_place_behavior(|pp| {
                let mut info = PPInfo::default();
                ok = pp.reserve_space(self.object_id, 0.0, &mut info);
            });
            ok
        })
    }

    pub fn on_object_created(&mut self, ai: &mut UnitAiStateLoan<'_, '_>) {
        self.set_allow_air_loco(false);
        let _ = ai.choose_locomotor_set(LocomotorSetType::Taxiing);
        self.engines_on = true;
    }

    fn with_state_machine<R>(
        &mut self,
        mut func: impl FnMut(&mut JetStateMachine, &mut JetAIUpdate) -> R,
    ) -> R {
        let needs_runway = self.state_machine.needs_runway;
        let mut machine =
            std::mem::replace(&mut self.state_machine, JetStateMachine::new(needs_runway));
        let result = func(&mut machine, self);
        self.state_machine = machine;
        result
    }

    fn get_flag(&self, flag: JetFlag) -> bool {
        (self.flags & (1 << flag as u32)) != 0
    }

    fn set_flag(&mut self, flag: JetFlag, value: bool) {
        if value {
            self.flags |= 1 << flag as u32;
        } else {
            self.flags &= !(1 << flag as u32);
        }
    }

    pub fn set_takeoff_in_progress(&mut self, value: bool) {
        self.set_flag(JetFlag::TakeoffInProgress, value);
    }

    pub fn set_landing_in_progress(&mut self, value: bool) {
        self.set_flag(JetFlag::LandingInProgress, value);
    }

    pub fn set_taxi_in_progress(&mut self, value: bool) {
        self.set_flag(JetFlag::TaxiInProgress, value);
    }

    pub fn set_allow_air_loco(&mut self, value: bool) {
        self.set_flag(JetFlag::AllowAirLoco, value);
    }

    pub fn allow_air_loco(&self) -> bool {
        self.get_flag(JetFlag::AllowAirLoco)
    }

    pub fn allow_circling(&self) -> bool {
        self.get_flag(JetFlag::AllowCircling)
    }

    pub fn set_suppress_command_store(&mut self, value: bool) {
        self.suppress_command_store = value;
    }

    pub fn suppress_command_store(&self) -> bool {
        self.suppress_command_store
    }

    pub fn set_has_pending_command(&mut self, value: bool) {
        self.set_flag(JetFlag::HasPendingCommand, value);
    }

    pub fn has_pending_command(&self) -> bool {
        self.get_flag(JetFlag::HasPendingCommand)
    }

    pub fn pending_command_type(&self) -> Option<AiCommandType> {
        if self.has_pending_command() {
            Some(self.most_recent_command.cmd)
        } else {
            None
        }
    }

    pub fn set_allow_circling(&mut self, value: bool) {
        self.set_flag(JetFlag::AllowCircling, value);
    }

    pub fn set_use_special_return_loco(&mut self, value: bool) {
        self.set_flag(JetFlag::UseSpecialReturnLoco, value);
    }

    pub fn is_takeoff_or_landing_in_progress(&self) -> bool {
        self.get_flag(JetFlag::TakeoffInProgress) || self.get_flag(JetFlag::LandingInProgress)
    }

    pub fn is_taxiing_to_parking(&self) -> bool {
        matches!(
            self.state_machine.state,
            Some(JetAIStateType::TaxiFromHangar)
                | Some(JetAIStateType::TaxiFromLanding)
                | Some(JetAIStateType::OrientForParkingPlace)
                | Some(JetAIStateType::ReloadAmmo)
                | Some(JetAIStateType::TakingOffAwaitClearance)
                | Some(JetAIStateType::TaxiToTakeoff)
                | Some(JetAIStateType::PauseBeforeTakeoff)
                | Some(JetAIStateType::TakingOff)
        )
    }

    pub fn parking_offset(&self) -> Real {
        self.data().parking_offset
    }

    pub fn needs_runway(&self) -> Bool {
        self.data().needs_runway
    }

    pub fn keeps_parking_space_when_airborne(&self) -> Bool {
        self.data().keeps_parking_space_when_airborne
    }

    pub fn should_block_idle(&self, pending_command: Option<AiCommandType>) -> bool {
        pending_command.is_some() || self.get_flag(JetFlag::HasPendingCommand)
    }

    pub fn is_out_of_special_reload_ammo(&self) -> bool {
        self.with_object(|guard| {
            let mut specials = 0;
            let mut out = 0;
            for slot_index in 0..WEAPONSLOT_COUNT {
                let slot = match slot_index {
                    0 => WeaponSlotType::Primary,
                    1 => WeaponSlotType::Secondary,
                    _ => WeaponSlotType::Tertiary,
                };
                let Some(weapon) = guard.get_weapon_in_weapon_slot(slot) else {
                    continue;
                };
                if weapon.get_template().reload_type != WeaponReloadType::ReturnToBaseToReload {
                    continue;
                }
                specials += 1;
                if weapon.peek_status_at(crate::helpers::TheGameLogic::get_frame()) == WeaponStatus::OutOfAmmo {
                    out += 1;
                }
            }
            specials > 0 && out == specials
        })
        .unwrap_or(false)
    }

    pub fn is_allowed_to_move_away_from_unit(&self) -> bool {
        if !self.get_flag(JetFlag::AllowAirLoco)
            || self.get_flag(JetFlag::TakeoffInProgress)
            || self.get_flag(JetFlag::LandingInProgress)
        {
            return false;
        }
        true
    }

    pub fn is_doing_ground_movement(&self) -> bool {
        false
    }

    pub fn get_treat_as_aircraft_for_loco_dist_to_goal(&self) -> bool {
        if self.get_flag(JetFlag::TaxiInProgress) {
            return false;
        }
        true
    }

    pub fn desired_locomotor_set(&self) -> Option<LocomotorSetType> {
        if !self.get_flag(JetFlag::AllowAirLoco) {
            return Some(LocomotorSetType::Taxiing);
        }
        if self.attack_loco_expire_frame != 0 {
            return Some(self.data().attacking_loco);
        }
        if self.get_flag(JetFlag::UseSpecialReturnLoco) {
            return Some(self.data().returning_loco);
        }
        None
    }

    pub fn is_reloading(&self) -> bool {
        matches!(self.state_machine.state, Some(JetAIStateType::ReloadAmmo))
    }
}

impl Drop for JetAIUpdate {
    fn drop(&mut self) {
        if let Some(producer_id) = self.with_object(|guard| guard.get_producer_id()) {
            let _ =
                crate::object::registry::OBJECT_REGISTRY.with_object(producer_id, |air_guard| {
                    air_guard.with_parking_place_behavior(|pp| {
                        pp.release_space(self.object_id);
                    });
                });
        }

        if let Some(drawable_id) = self.lockon_drawable.take() {
            if let Some(client) = TheGameClient::get() {
                client.destroy_drawable(drawable_id);
            }
        }

        if self.audio.as_ref().is_some_and(|audio| {
            audio.is_currently_playing(self.afterburner_sound.get_playing_handle())
        }) {
            if let Some(audio) = self.audio.clone() {
                audio.remove_audio_event(self.afterburner_sound.get_playing_handle());
            }
            self.afterburner_sound.set_playing_handle(0);
        }
    }
}


/// Module wrapper for JetAIUpdate to align with module system expectations.
#[derive(Debug)]
pub struct JetAIUpdateModule {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
}

impl JetAIUpdateModule {
    pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
        Self {
            module_name_key,
            data,
        }
    }
}

impl Module for JetAIUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}
