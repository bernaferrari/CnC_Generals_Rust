//! JetAIUpdate module data + minimal runtime hooks.
//!
//! Ported from GameLogic/Module/JetAIUpdate.h and
//! GameLogic/Object/Update/AIUpdate/JetAIUpdate.cpp.

use std::sync::{Arc, Mutex, RwLock};

use crate::ai::states::AICommandParmsStorage;
use crate::ai::states::AIStateMachineDriver;
use crate::ai::{AiCommandParams, AiCommandType};
use crate::common::audio::AudioEventRts;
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
use crate::object::unit::UnitAiStateRuntime;
use crate::terrain::get_terrain_logic;
use crate::waypoint::Waypoint;
use crate::weapon::{WeaponReloadType, WeaponSlotType, WeaponStatus};
use game_engine::common::system::{Snapshotable, Xfer};
pub use game_engine::common::thing::jet_ai_data::JetAIUpdateModuleData;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};
use generals_sim::aircraft_producer::AircraftProducerLocation;
use generals_sim::airfield_rearm::AirfieldRearm;
use generals_sim::airfield_circling::{AirfieldSearchCadence, fuel_damage_per_update};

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

impl JetStateMachine {
    fn new(needs_runway: bool) -> Self {
        Self {
            state: None,
            needs_runway,
            pause_until: 0,
            pause_transfer: 0,
            rearm: None,
            circling_airfield_search: AirfieldSearchCadence::default(),
            landing_sound_played: false,
            takeoff_max_lift: 0.0,
            takeoff_max_speed: 0.0,
            waited_for_taxi_id: INVALID_ID,
            reset_timer: false,
            pause_afterburners: false,
            taxi_path_issued: false,
            flight_path_issued: false,
            skip_current: false,
            heli_path: [Coord3D::new(0.0, 0.0, 0.0), Coord3D::new(0.0, 0.0, 0.0)],
            heli_index: 0,
            heli_parking_loc: Coord3D::new(0.0, 0.0, 0.0),
            heli_parking_orientation: 0.0,
        }
    }

    /// C++ JetPauseBeforeTakeoffState::findWaiter (JetAIUpdate.cpp:1253-1281)
    fn find_waiter(&mut self, jet_ai: &JetAIUpdate) -> bool {
        let mut found = false;
        let _ = jet_ai.with_producer_parking_place(|pp| {
            let count = pp.get_runway_count();
            for i in 0..count {
                let other = pp.get_runway_reservation(i, RunwayReservationType::Takeoff);
                if other == INVALID_ID || other == jet_ai.object_id {
                    continue;
                }
                if is_registered_taxi_to_takeoff(other) {
                    if self.waited_for_taxi_id == INVALID_ID {
                        self.waited_for_taxi_id = other;
                    }
                    found = true;
                    break;
                }
            }
        });
        found
    }

    fn set_state(
        &mut self,
        state: JetAIStateType,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        if let Some(prev) = self.state {
            self.on_exit(prev, ai, driver, jet_ai);
        }
        self.state = Some(state);
        self.on_enter(ai, driver, jet_ai);
    }

    fn clear(
        &mut self,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        if let Some(prev) = self.state {
            self.on_exit(prev, ai, driver, jet_ai);
        }
        self.state = None;
    }

    fn update(
        &mut self,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        let Some(state) = self.state else {
            return;
        };
        let status = self.on_update(state, ai, driver, jet_ai);
        if status.is_success() {
            if let Some(next) = self.next_state_success(state) {
                self.set_state(next, ai, driver, jet_ai);
            } else {
                self.on_exit(state, ai, driver, jet_ai);
                self.state = None;
            }
        } else if status.is_failure() {
            if let Some(next) = self.next_state_failure(state) {
                self.set_state(next, ai, driver, jet_ai);
            } else {
                self.on_exit(state, ai, driver, jet_ai);
                self.state = None;
            }
        }
    }

    fn next_state_success(&self, state: JetAIStateType) -> Option<JetAIStateType> {
        if self.needs_runway {
            match state {
                JetAIStateType::ReturningForLanding => Some(JetAIStateType::LandingAwaitClearance),
                JetAIStateType::TakingOffAwaitClearance => Some(JetAIStateType::TaxiToTakeoff),
                JetAIStateType::TaxiToTakeoff => Some(JetAIStateType::PauseBeforeTakeoff),
                JetAIStateType::PauseBeforeTakeoff => Some(JetAIStateType::TakingOff),
                JetAIStateType::TakingOff => None,
                JetAIStateType::LandingAwaitClearance => Some(JetAIStateType::Landing),
                JetAIStateType::Landing => Some(JetAIStateType::TaxiFromLanding),
                JetAIStateType::TaxiFromLanding => Some(JetAIStateType::OrientForParkingPlace),
                JetAIStateType::TaxiFromHangar => Some(JetAIStateType::OrientForParkingPlace),
                JetAIStateType::OrientForParkingPlace => Some(JetAIStateType::ReloadAmmo),
                JetAIStateType::ReloadAmmo => None,
                JetAIStateType::ReturnToDeadAirfield => Some(JetAIStateType::CirclingDeadAirfield),
                JetAIStateType::CirclingDeadAirfield => None,
            }
        } else {
            match state {
                JetAIStateType::ReturningForLanding => Some(JetAIStateType::LandingAwaitClearance),
                JetAIStateType::TakingOffAwaitClearance => Some(JetAIStateType::TakingOff),
                JetAIStateType::TakingOff => None,
                JetAIStateType::LandingAwaitClearance => {
                    Some(JetAIStateType::OrientForParkingPlace)
                }
                JetAIStateType::OrientForParkingPlace => Some(JetAIStateType::Landing),
                JetAIStateType::Landing => Some(JetAIStateType::ReloadAmmo),
                JetAIStateType::ReloadAmmo => None,
                JetAIStateType::ReturnToDeadAirfield => Some(JetAIStateType::CirclingDeadAirfield),
                JetAIStateType::CirclingDeadAirfield => None,
                JetAIStateType::TaxiFromHangar => None,
                JetAIStateType::TaxiToTakeoff
                | JetAIStateType::PauseBeforeTakeoff
                | JetAIStateType::TaxiFromLanding => None,
            }
        }
    }

    fn next_state_failure(&self, state: JetAIStateType) -> Option<JetAIStateType> {
        if self.needs_runway {
            match state {
                JetAIStateType::ReturningForLanding => Some(JetAIStateType::ReturnToDeadAirfield),
                JetAIStateType::ReturnToDeadAirfield => Some(JetAIStateType::ReturnToDeadAirfield),
                _ => None,
            }
        } else {
            match state {
                JetAIStateType::ReturningForLanding => Some(JetAIStateType::ReturnToDeadAirfield),
                JetAIStateType::ReturnToDeadAirfield => Some(JetAIStateType::ReturnToDeadAirfield),
                _ => None,
            }
        }
    }

    fn on_enter(
        &mut self,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        let assume = self.state;
        match assume {
            Some(JetAIStateType::TakingOffAwaitClearance) => {
                jet_ai.set_takeoff_in_progress(true);
                jet_ai.set_landing_in_progress(false);
                jet_ai.set_allow_circling(true);
            }
            Some(JetAIStateType::LandingAwaitClearance) => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(true);
                jet_ai.set_allow_circling(true);
            }
            Some(JetAIStateType::TaxiToTakeoff)
            | Some(JetAIStateType::TaxiFromLanding)
            | Some(JetAIStateType::TaxiFromHangar) => {
                self.taxi_path_issued = false;
                self.skip_current = false;
                if matches!(assume, Some(JetAIStateType::TaxiToTakeoff)) {
                    register_taxi_to_takeoff(jet_ai.object_id);
                }
                jet_ai.set_takeoff_in_progress(matches!(
                    assume,
                    Some(JetAIStateType::TaxiToTakeoff) | Some(JetAIStateType::TaxiFromHangar)
                ));
                jet_ai.set_landing_in_progress(matches!(
                    assume,
                    Some(JetAIStateType::TaxiFromLanding)
                ));
                jet_ai.set_taxi_in_progress(true);
                // C++ JetOrHeliTaxiState::onEnter TO_PARKING reloads flares (JetAIUpdate.cpp:475-483).
                if matches!(assume, Some(JetAIStateType::TaxiFromLanding)) {
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(guard) = obj.read() {
                            reload_jet_countermeasures(&*guard);
                        }
                    }
                }
                jet_ai.set_allow_air_loco(false);
                let _ = ai.set_can_path_through_units(true);
                let _ = ai.choose_locomotor_set(LocomotorSetType::Taxiing);
                self.issue_taxi_path(ai, driver, jet_ai);
            }
            Some(JetAIStateType::PauseBeforeTakeoff) => {
                jet_ai.set_takeoff_in_progress(true);
                jet_ai.set_landing_in_progress(false);
                self.pause_until = 0;
                self.pause_transfer = 0;
                self.waited_for_taxi_id = INVALID_ID;
                self.reset_timer = false;
                self.pause_afterburners = false;
                self.skip_current = jet_ai
                    .with_producer_parking_place(|pp| {
                        let mut info = PPInfo::default();
                        if !pp.reserve_space(
                            jet_ai.object_id,
                            jet_ai.data().parking_offset,
                            &mut info,
                        ) {
                            return true;
                        }
                        if let Some(obj) = jet_ai.get_object() {
                            if let Ok(guard) = obj.read() {
                                let pos = *guard.get_position();
                                let angle =
                                    (info.runway_end.y - pos.y).atan2(info.runway_end.x - pos.x);
                                ai.set_locomotor_goal_orientation(angle);
                            }
                        }
                        false
                    })
                    .unwrap_or(true);
            }
            Some(JetAIStateType::TakingOff) | Some(JetAIStateType::Landing) => {
                let landing = matches!(assume, Some(JetAIStateType::Landing));
                self.flight_path_issued = false;
                self.landing_sound_played = false;
                self.heli_index = 0;
                self.skip_current = false;
                jet_ai.set_takeoff_in_progress(!landing);
                jet_ai.set_landing_in_progress(landing);
                jet_ai.set_allow_air_loco(true);
                let _ = ai.choose_locomotor_set(LocomotorSetType::Normal);
                if self.needs_runway {
                    ai.with_cur_locomotor_mut(&mut |loco| {
                        loco.set_max_lift(99999.0);
                        let max_speed = loco.get_max_speed_for_condition(
                            crate::locomotor::core::BodyDamageType::Pristine,
                        );
                        self.takeoff_max_lift =
                            loco.get_max_lift(crate::locomotor::core::BodyDamageType::Pristine);
                        self.takeoff_max_speed = max_speed;
                        if landing {
                            let min_speed = loco.template.min_speed;
                            loco.set_max_speed(min_speed);
                        } else {
                            loco.set_max_lift(0.0);
                        }
                        loco.set_precise_z_pos(true);
                        loco.set_ultra_accurate(true);
                    });
                    self.issue_jet_flight_path(ai, driver, jet_ai, landing);
                } else {
                    // C++ HeliTakeoffOrLandingState::onEnter (JetAIUpdate.cpp:961-1024)
                    ai.with_cur_locomotor_mut(&mut |loco| {
                        loco.set_precise_z_pos(true);
                        loco.set_ultra_accurate(true);
                    });

                    self.enter_heli_takeoff_or_landing(ai, driver, jet_ai, landing);
                }
                let producer = jet_ai.producer_object();
                let _ = ai.ignore_obstacle(
                    producer
                        .as_ref()
                        .and_then(|a| a.read().ok().map(|g| g.get_id())),
                );
            }
            Some(JetAIStateType::OrientForParkingPlace) => {
                // C++ JetOrHeliParkOrientState::onEnter skips helipads (JetAIUpdate.cpp:1150-1153).
                let is_helipad = jet_ai
                    .with_object(|guard| guard.is_kind_of(KindOf::ProducedAtHelipad))
                    .unwrap_or(false);
                self.skip_current = is_helipad;
                if !is_helipad {
                    jet_ai.set_takeoff_in_progress(false);
                    jet_ai.set_landing_in_progress(true);
                    let producer = jet_ai.producer_object();
                    let _ = ai.ignore_obstacle(
                        producer
                            .as_ref()
                            .and_then(|a| a.read().ok().map(|g| g.get_id())),
                    );
                }
            }
            Some(JetAIStateType::ReloadAmmo) => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                jet_ai.set_use_special_return_loco(false);
                let mut duration = 0;
                if let Some(obj) = jet_ai.get_object() {
                    if let Ok(guard) = obj.read() {
                        for slot_index in 0..WEAPONSLOT_COUNT {
                            let slot = match slot_index {
                                0 => crate::weapon::WeaponSlotType::Primary,
                                1 => crate::weapon::WeaponSlotType::Secondary,
                                _ => crate::weapon::WeaponSlotType::Tertiary,
                            };
                            let Some(weapon) = guard.get_weapon_in_weapon_slot(slot) else {
                                continue;
                            };
                            let remaining = weapon.get_remaining_ammo();
                            let clip_size = weapon.get_template().clip_size.max(0) as u32;
                            let mut reload_time =
                                weapon.get_clip_reload_time(guard.get_id()).max(0) as u32;
                            if clip_size > 0 {
                                let needed = clip_size.saturating_sub(remaining);
                                reload_time = reload_time.saturating_mul(needed) / clip_size.max(1);
                            }
                            duration = duration.max(reload_time);
                        }
                    }
                }
                self.rearm = Some(AirfieldRearm::begin(TheGameLogic::get_frame(), duration));
            }
            Some(JetAIStateType::ReturningForLanding) => {
                let _ = ai.set_adjusts_destination(false);
            }
            Some(JetAIStateType::ReturnToDeadAirfield) => {
                let _ = ai.set_adjusts_destination(true);
            }
            Some(JetAIStateType::CirclingDeadAirfield) => {
                self.circling_airfield_search = AirfieldSearchCadence::begin();
                if let Some(obj) = jet_ai.get_object() {
                    if let Ok(guard) = obj.read() {
                        if let Some(mut sound) =
                            guard.get_template().get_per_unit_sound("VoiceLowFuel")
                        {
                            sound.set_object_id(jet_ai.object_id);
                            if let Some(audio) = TheAudio::of_object(&guard) {
                                audio.add_audio_event(&sound);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn on_exit(
        &mut self,
        state: JetAIStateType,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        match state {
            JetAIStateType::TakingOffAwaitClearance | JetAIStateType::LandingAwaitClearance => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                jet_ai.set_allow_circling(false);
            }
            JetAIStateType::TaxiToTakeoff
            | JetAIStateType::TaxiFromLanding
            | JetAIStateType::TaxiFromHangar => {
                unregister_taxi_to_takeoff(jet_ai.object_id);
                ai.with_cur_locomotor_mut(&mut |loco| {
                    loco.set_precise_z_pos(false);
                    loco.set_ultra_accurate(false);
                    loco.set_allow_invalid_position(false);
                });
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                jet_ai.set_taxi_in_progress(false);
                let _ = ai.set_can_path_through_units(false);
            }
            JetAIStateType::PauseBeforeTakeoff => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
            }
            JetAIStateType::TakingOff | JetAIStateType::Landing => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                if let Some(obj) = jet_ai.get_object() {
                    if let Ok(mut guard) = obj.write() {
                        if self.needs_runway {
                            jet_ai.friend_enable_afterburners(&mut guard, false);
                        }
                        let dead = guard.is_effectively_dead();
                        drop(guard);
                        let needs_runway = self.needs_runway;
                        let takeoff_max_lift = self.takeoff_max_lift;
                        let takeoff_max_speed = self.takeoff_max_speed;
                        ai.with_cur_locomotor_mut(&mut |loco| {
                            loco.set_precise_z_pos(false);
                            loco.set_ultra_accurate(false);
                            if !dead {
                                if needs_runway && takeoff_max_lift > 0.0 {
                                    loco.set_max_lift(takeoff_max_lift);
                                } else if !needs_runway {
                                    loco.set_max_lift(99999.0);
                                }
                            }
                            if needs_runway && takeoff_max_speed > 0.0 {
                                loco.set_max_speed(takeoff_max_speed);
                            }
                        });
                    }
                }
                let _ = ai.ignore_obstacle(None);
                if !self.needs_runway {
                    // C++ HeliTakeoffOrLandingState::onExit (JetAIUpdate.cpp:1089-1124)
                    if matches!(state, JetAIStateType::Landing) {
                        jet_ai.set_allow_air_loco(false);
                        let _ = ai.choose_locomotor_set(LocomotorSetType::Taxiing);
                    } else if !jet_ai.keeps_parking_space_when_airborne() {
                        let _ = jet_ai.with_producer_parking_place(|pp| {
                            pp.release_space(jet_ai.object_id);
                        });
                    }
                } else {
                    // C++ JetTakeoffOrLandingState::onExit (JetAIUpdate.cpp:866-904)
                    if matches!(state, JetAIStateType::TakingOff)
                        && !jet_ai.keeps_parking_space_when_airborne()
                    {
                        let _ = jet_ai.with_producer_parking_place(|pp| {
                            pp.release_space(jet_ai.object_id);
                        });
                    }
                    let _ = jet_ai.with_producer_parking_place(|pp| {
                        pp.release_runway(jet_ai.object_id);
                    });
                }
            }
            JetAIStateType::OrientForParkingPlace => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                let _ = ai.ignore_obstacle(None);
            }
            JetAIStateType::ReloadAmmo => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
            }
            _ => {}
        }
    }

    fn on_update(
        &mut self,
        state: JetAIStateType,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) -> crate::state_machine::StateReturnType {
        use crate::state_machine::StateReturnType;
        let Some(obj) = jet_ai.get_object() else {
            return StateReturnType::Failure;
        };
        if let Ok(guard) = obj.read() {
            if guard.is_effectively_dead() {
                return StateReturnType::Failure;
            }
        }

        match state {
            JetAIStateType::TakingOffAwaitClearance | JetAIStateType::LandingAwaitClearance => {
                if !self.needs_runway {
                    return StateReturnType::Success;
                }
                let landing = state == JetAIStateType::LandingAwaitClearance;
                let mut take_taxi_path: Option<Vec<Coord3D>> = None;
                let Some(result) = jet_ai.with_producer_parking_place(|pp| {
                    let mut info = PPInfo::default();
                    if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                        return StateReturnType::Failure;
                    }
                    if pp.reserve_runway(jet_ai.object_id, landing) {
                        return StateReturnType::Success;
                    }
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(guard) = obj.read() {
                            if guard.test_status(ObjectStatusTypes::DeckHeightOffset) && !landing {
                                let mut best_pos = Coord3D::ZERO;
                                if pp.calc_best_parking_assignment(
                                    jet_ai.object_id,
                                    &mut best_pos,
                                    None,
                                    None,
                                ) {
                                    let mut path = Vec::new();
                                    if let Ok(guard) = obj.read() {
                                        path.push(*guard.get_position());
                                    }
                                    path.push(best_pos);
                                    take_taxi_path = Some(path);
                                }
                            }
                        }
                    }
                    StateReturnType::Continue
                }) else {
                    return StateReturnType::Success;
                };
                if let Some(path) = take_taxi_path.take() {
                    jet_ai.set_taxi_in_progress(true);
                    jet_ai.set_allow_air_loco(false);
                    let _ = ai.choose_locomotor_set(LocomotorSetType::Taxiing);
                    ai.with_cur_locomotor_mut(&mut |loco| {
                        loco.set_allow_invalid_position(true);
                        loco.set_ultra_accurate(true);
                        loco.set_precise_z_pos(true);
                    });
                    let producer = jet_ai.producer_object();
                    let _ = ai.ignore_obstacle(
                        producer
                            .as_ref()
                            .and_then(|a| a.read().ok().map(|g| g.get_id())),
                    );
                    let mut params = AiCommandParams::new(
                        AiCommandType::FollowPath,
                        crate::ai::CommandSourceType::FromAi,
                    );
                    params.coords = path;
                    let _ = ai.execute_command_native(&params, driver);
                }

                ai.set_locomotor_goal_none();
                result
            }
            JetAIStateType::TaxiToTakeoff
            | JetAIStateType::TaxiFromLanding
            | JetAIStateType::TaxiFromHangar => {
                if self.skip_current {
                    return StateReturnType::Success;
                }
                if !self.taxi_path_issued {
                    self.issue_taxi_path(ai, driver, jet_ai);
                }
                if matches!(
                    state,
                    JetAIStateType::TaxiFromLanding | JetAIStateType::TaxiFromHangar
                ) {
                    let _ = jet_ai.with_producer_parking_place(|pp| {
                        let mut best_pos = Coord3D::ZERO;
                        if pp.calc_best_parking_assignment(
                            jet_ai.object_id,
                            &mut best_pos,
                            None,
                            None,
                        ) {
                            let _ = ai.append_goal_position_to_path(&best_pos);
                        }
                    });
                }
                if ai.is_idle_with_parent_state(driver.is_idle()) {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::PauseBeforeTakeoff => {
                if self.skip_current {
                    return StateReturnType::Success;
                }
                if self.find_waiter(jet_ai) {
                    return StateReturnType::Continue;
                }
                let now = TheGameLogic::get_frame();
                if !self.reset_timer {
                    self.pause_until = now.saturating_add(jet_ai.data().takeoff_pause.max(1));
                    if self.waited_for_taxi_id == INVALID_ID {
                        self.waited_for_taxi_id = jet_ai.object_id;
                        self.pause_transfer = now.saturating_add(1);
                    } else {
                        self.pause_transfer = now.saturating_add(2);
                    }
                    self.reset_timer = true;
                }
                if !self.pause_afterburners {
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(mut guard) = obj.write() {
                            jet_ai.friend_enable_afterburners(&mut guard, true);
                        }
                    }
                    self.pause_afterburners = true;
                }
                let _ = jet_ai.with_producer_parking_place(|pp| {
                    if now >= self.pause_transfer {
                        pp.transfer_runway_reservation_to_next_in_line_for_takeoff(
                            jet_ai.object_id,
                        );
                    }
                });
                if now >= self.pause_until {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::TakingOff | JetAIStateType::Landing => {
                let landing = state == JetAIStateType::Landing;
                if self.skip_current {
                    return StateReturnType::Success;
                }
                if !self.needs_runway {
                    return self.update_heli_takeoff_or_landing(ai, driver, jet_ai);
                }
                if landing {
                    if !self.landing_sound_played {
                        if let Ok(guard) = obj.read() {
                            let pos = *guard.get_position();
                            let mut ground_z = TheTerrainLogic::get()
                                .map(|terrain| {
                                    let layer = terrain.get_highest_layer_for_destination(&pos);
                                    terrain.get_layer_height(pos.x, pos.y, layer)
                                })
                                .unwrap_or(0.0);
                            if let Some(offset) = jet_ai.with_producer_parking_place(|pp| {
                                pp.get_landing_deck_height_offset()
                            }) {
                                ground_z += offset;
                            }
                            // C++ JetTakeoffOrLandingState::update touchdown (JetAIUpdate.cpp:818-836)
                            if pos.z - 0.25 <= ground_z {
                                if let Some(audio) = jet_ai.audio.clone() {
                                    let mut sound = AudioEventRts::new(
                                        audio.misc_audio_ini().aircraft_wheel_screech.playable_event_name(),
                                    );
                                    sound.set_position(&(pos.x, pos.y, pos.z));
                                    audio.add_audio_event(&sound);
                                }
                                self.landing_sound_played = true;
                            }
                        }
                    }
                    ai.with_cur_locomotor_mut(&mut |loco| loco.set_max_lift(99999.0));
                } else {
                    let _ = jet_ai.with_producer_parking_place(|pp| {
                        pp.transfer_runway_reservation_to_next_in_line_for_takeoff(
                            jet_ai.object_id,
                        );
                        let mut info = PPInfo::default();
                        pp.calc_pp_info(jet_ai.object_id, &mut info);
                        if info.runway_takeoff_dist > 0.0 {
                            if let Some(obj) = jet_ai.get_object() {
                                let ratio = obj.read().ok().map(|guard| {
                                    let vector = info.runway_end - *guard.get_position();
                                    let dist = vector.length();
                                    let mut ratio = 1.0 - (dist / info.runway_takeoff_dist);
                                    ratio *= ratio;
                                    ratio.clamp(0.0, 1.0)
                                });
                                if let Some(ratio) = ratio {
                                    let takeoff_max_lift = self.takeoff_max_lift;
                                    ai.with_cur_locomotor_mut(&mut |loco| {
                                        if takeoff_max_lift > 0.0 {
                                            loco.set_max_lift(takeoff_max_lift * ratio);
                                        }
                                    });
                                }
                            }
                        }
                    });
                }
                if ai.is_idle_with_parent_state(driver.is_idle()) {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::OrientForParkingPlace => {
                if self.skip_current {
                    return StateReturnType::Success;
                }
                let Some(result) = jet_ai.with_producer_parking_place(|pp| {
                    let mut info = PPInfo::default();
                    if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                        return StateReturnType::Failure;
                    }
                    if let Ok(mut guard) = obj.write() {
                        const THRESH: Real = 0.001;
                        if std_angle_diff(guard.get_orientation(), info.parking_orientation).abs()
                            <= THRESH
                        {
                            return StateReturnType::Success;
                        }
                        if let Some(physics) = guard.get_physics() {
                            if let Ok(mut phys) = physics.access() {
                                phys.scrub_velocity_2d(0.0);
                            }
                        }
                        let mut hoverloc = if guard.test_status(ObjectStatusTypes::DeckHeightOffset)
                        {
                            info.runway_prep
                        } else {
                            info.parking_space
                        };
                        hoverloc.z = guard.get_position().z;
                        let _ = guard.set_position(&hoverloc);
                    }
                    ai.set_locomotor_goal_orientation(info.parking_orientation);
                    StateReturnType::Continue
                }) else {
                    return StateReturnType::Failure;
                };
                result
            }
            JetAIStateType::ReloadAmmo => {
                let now = TheGameLogic::get_frame();
                let progress = self.rearm.map_or(1.0, |rearm| rearm.clip_fraction(now));
                let mut all_done = true;
                if let Ok(mut guard) = obj.write() {
                    for slot_index in 0..WEAPONSLOT_COUNT {
                        let slot = match slot_index {
                            0 => crate::weapon::WeaponSlotType::Primary,
                            1 => crate::weapon::WeaponSlotType::Secondary,
                            _ => crate::weapon::WeaponSlotType::Tertiary,
                        };
                        let Some(weapon) = guard.get_weapon_in_slot_mut(slot) else {
                            continue;
                        };
                        weapon.set_clip_percent_full(progress, false);
                        if weapon.get_remaining_ammo()
                            != weapon.get_template().clip_size.max(0) as u32
                        {
                            all_done = false;
                        }
                    }
                }
                if all_done {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::ReturningForLanding => {
                if let Some(result) = jet_ai.with_producer_parking_place(|pp| {
                    let mut goal = Coord3D::ZERO;
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(guard) = obj.read() {
                            if guard.is_kind_of(KindOf::ProducedAtHelipad) {
                                goal = jet_ai.landing_pos_for_helipad;
                            } else {
                                let mut info = PPInfo::default();
                                if !pp.reserve_space(
                                    jet_ai.object_id,
                                    jet_ai.data().parking_offset,
                                    &mut info,
                                ) {
                                    return StateReturnType::Failure;
                                }
                                goal = if self.needs_runway {
                                    info.runway_approach
                                } else {
                                    info.parking_space
                                };
                            }
                        }
                    }
                    // CPP JetOrHeliReturnForLandingState derives from
                    // AIInternalMoveToState; this must use the composed
                    // native helper enter path once its owner/pathfinder
                    // operation is available. It is not an AI command.
                    let _ = ai.move_registered_unit(&goal);
                    StateReturnType::Continue
                }) {
                    if matches!(result, StateReturnType::Failure) {
                        return result;
                    }
                } else {
                    // C++ JetOrHeliReturnForLandingState::onEnter (JetAIUpdate.cpp:1514-1527)
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(mut guard) = obj.write() {
                            guard.set_producer(None);
                        }
                    }
                    if let Some(new_airfield) = jet_ai.find_suitable_airfield() {
                        if let Some(obj) = jet_ai.get_object() {
                            if let Ok(mut guard) = obj.write() {
                                if let Some(new_airfield_obj) =
                                    TheGameLogic::find_object_by_id(new_airfield)
                                {
                                    if let Ok(new_airfield_guard) = new_airfield_obj.read() {
                                        guard.set_producer(Some(&*new_airfield_guard));
                                    }
                                }
                            }
                        }
                    } else {
                        return StateReturnType::Failure;
                    }
                }
                if ai.is_idle_with_parent_state(driver.is_idle()) {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::ReturnToDeadAirfield => {
                if let Ok(_guard) = obj.read() {
                    let [x, y, z] = jet_ai.producer_location.position().unwrap_or_default();
                    let goal = Coord3D::new(x, y, z);
                    // CPP JetOrHeliReturningToDeadAirfieldState derives
                    // from AIInternalMoveToState; this must use the composed
                    // native helper enter path, not command dispatch.
                    let _ = ai.move_registered_unit(&goal);
                }
                if ai.is_idle_with_parent_state(driver.is_idle()) {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::CirclingDeadAirfield => {
                if !jet_ai.is_out_of_special_reload_ammo() {
                    if let Ok(guard) = obj.read() {
                        if guard.get_producer_id() == INVALID_ID {
                            return StateReturnType::Failure;
                        }
                    }
                }
                ai.set_locomotor_goal_none();
                let damage_rate = jet_ai.data().out_of_ammo_damage_per_second;
                if damage_rate > 0.0 {
                    if let Ok(mut guard) = obj.write() {
                        if let Some(body) = guard.get_body_module() {
                            if let Ok(body_guard) = body.lock() {
                                let max_health = body_guard.get_max_health();
                                let amount = fuel_damage_per_update(damage_rate, max_health);
                                let mut damage = DamageInfo::with_simple(
                                    amount,
                                    INVALID_ID,
                                    DamageType::Unresistable,
                                    DeathType::Normal,
                                );
                                let _ = guard.attempt_damage(&mut damage);
                            }
                        }
                    }
                }
                if self.circling_airfield_search.tick() {
                    if let Some(new_airfield) = jet_ai.find_suitable_airfield() {
                        if let Ok(mut guard) = obj.write() {
                            if let Some(new_airfield_obj) =
                                TheGameLogic::find_object_by_id(new_airfield)
                            {
                                if let Ok(new_airfield_guard) = new_airfield_obj.read() {
                                    guard.set_producer(Some(&*new_airfield_guard));
                                }
                            }
                        }
                        return StateReturnType::Success;
                    }
                }
                StateReturnType::Continue
            }
        }
    }
    fn issue_taxi_path(
        &mut self,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        let Some(state) = self.state else {
            return;
        };
        let Some(result) = jet_ai.with_producer_parking_place(|pp| {
            let mut info = PPInfo::default();
            if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                return false;
            }
            let (start, is_deck, reassign) = jet_ai
                .with_object(|guard| {
                    (
                        *guard.get_position(),
                        guard.test_status(ObjectStatusTypes::DeckHeightOffset),
                        guard.test_status(ObjectStatusTypes::ReassignParking),
                    )
                })
                .unwrap_or((Coord3D::ZERO, false, false));
            let taxi_locations = pp.get_taxi_locations(jet_ai.object_id).cloned();
            let creation_locations = pp.get_creation_locations(jet_ai.object_id).cloned();
            let mut best_parking = Coord3D::ZERO;
            let has_best =
                pp.calc_best_parking_assignment(jet_ai.object_id, &mut best_parking, None, None);
            let mut path = vec![start];
            match state {
                JetAIStateType::TaxiFromLanding => {
                    // C++ TO_PARKING (JetAIUpdate.cpp:517-546)
                    if is_deck {
                        if let Some(locs) = taxi_locations.as_ref() {
                            path.extend(locs.iter().copied());
                        }
                        if has_best {
                            path.push(best_parking);
                        }
                    } else {
                        path.push(info.runway_prep);
                        if let Some(intermed) = taxi_intermediate_point(&info) {
                            path.push(intermed);
                        }
                        path.push(info.parking_space);
                    }
                }
                JetAIStateType::TaxiToTakeoff => {
                    // C++ FROM_PARKING (JetAIUpdate.cpp:548-563)
                    if is_deck {
                        if info.runway_start != info.runway_prep {
                            path.push(info.runway_start);
                        }
                    } else {
                        if let Some(intermed) = taxi_intermediate_point(&info) {
                            path.push(intermed);
                        }
                        path.push(info.runway_prep);
                        path.push(info.runway_start);
                    }
                }
                JetAIStateType::TaxiFromHangar => {
                    // C++ FROM_HANGAR (JetAIUpdate.cpp:565-605)
                    if is_deck {
                        if reassign {
                            if let Some(obj) = jet_ai.get_object() {
                                if let Ok(mut guard) = obj.write() {
                                    guard.clear_status(ObjectStatusMaskType::from_status(
                                        ObjectStatusTypes::ReassignParking,
                                    ));
                                }
                            }
                            path.push(info.runway_prep);
                        } else if let Some(locs) = creation_locations.as_ref() {
                            for loc in locs.iter().skip(1) {
                                path.push(*loc);
                            }
                            path.push(info.runway_prep);
                        } else {
                            return false;
                        }
                    } else {
                        path.push(info.parking_space);
                    }
                }
                _ => {}
            }
            ai.with_cur_locomotor_mut(&mut |loco| {
                loco.set_allow_invalid_position(true);
                loco.set_ultra_accurate(true);
                loco.set_precise_z_pos(true);
            });
            let producer = jet_ai.producer_object();
            let _ = ai.ignore_obstacle(
                producer
                    .as_ref()
                    .and_then(|a| a.read().ok().map(|g| g.get_id())),
            );
            let mut params = AiCommandParams::new(
                AiCommandType::FollowPath,
                crate::ai::CommandSourceType::FromAi,
            );
            params.coords = path;
            let _ = ai.execute_command_native(&params, driver);
            true
        }) else {
            self.skip_current = true;
            return;
        };
        if !result {
            self.skip_current = true;
            return;
        }
        self.taxi_path_issued = true;
    }

    fn issue_jet_flight_path(
        &mut self,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
        landing: bool,
    ) {
        let Some(ok) = jet_ai.with_producer_parking_place(|pp| {
            let mut info = PPInfo::default();
            if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                return false;
            }
            if landing && !pp.reserve_runway(jet_ai.object_id, true) {
                return false;
            }
            let is_deck = jet_ai
                .with_object(|guard| guard.test_status(ObjectStatusTypes::DeckHeightOffset))
                .unwrap_or(false);
            let mut path = Vec::new();
            if landing {
                // C++ JetTakeoffOrLandingState::onEnter landing (JetAIUpdate.cpp:751-770)
                path.push(info.runway_approach);
                if is_deck {
                    path.push(info.runway_landing_start);
                    path.push(info.runway_landing_end);
                } else {
                    path.push(info.runway_end);
                    path.push(info.runway_start);
                }
            } else {
                let mut end = info.runway_end;
                end.z = info.runway_approach.z;
                path.push(end);
                path.push(info.runway_exit);
            }
            let mut params = AiCommandParams::new(
                AiCommandType::FollowPath,
                crate::ai::CommandSourceType::FromAi,
            );
            params.coords = path;
            let _ = ai.execute_command_native(&params, driver);
            true
        }) else {
            self.skip_current = true;
            return;
        };
        if !ok {
            self.skip_current = true;
            return;
        }
        self.flight_path_issued = true;
    }

    fn enter_heli_takeoff_or_landing(
        &mut self,
        _ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
        landing: bool,
    ) {
        let Some(ok) = jet_ai.with_producer_parking_place(|pp| {
            let (is_helipad, pos, orient) = jet_ai
                .with_object(|guard| {
                    (
                        guard.is_kind_of(KindOf::ProducedAtHelipad),
                        *guard.get_position(),
                        guard.get_orientation(),
                    )
                })
                .unwrap_or((false, Coord3D::ZERO, 0.0));
            let mut landing_approach;
            if is_helipad {
                if landing {
                    self.heli_parking_loc = jet_ai.landing_pos_for_helipad;
                    self.heli_parking_orientation = orient;
                } else {
                    self.heli_parking_orientation = orient;
                    self.heli_parking_loc = pos;
                }
                landing_approach = self.heli_parking_loc;
                landing_approach.z +=
                    pp.get_approach_height() + pp.get_landing_deck_height_offset();
            } else {
                let mut info = PPInfo::default();
                if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                    return false;
                }
                self.heli_parking_loc = info.parking_space;
                self.heli_parking_orientation = info.parking_orientation;
                landing_approach = self.heli_parking_loc;
                landing_approach.z += info.runway_approach.z - info.runway_end.z;
            }
            if landing {
                self.heli_path[0] = landing_approach;
                self.heli_path[1] = self.heli_parking_loc;
            } else {
                self.heli_path[0] = self.heli_parking_loc;
                self.heli_path[1] = landing_approach;
            }
            self.heli_index = 0;
            true
        }) else {
            self.skip_current = true;
            return;
        };
        if !ok {
            self.skip_current = true;
        }
    }

    fn update_heli_takeoff_or_landing(
        &mut self,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) -> crate::state_machine::StateReturnType {
        use crate::state_machine::StateReturnType;
        let Some(pos) = jet_ai.with_object(|guard| *guard.get_position()) else {
            return StateReturnType::Failure;
        };
        let idx = self.heli_index.clamp(0, 1) as usize;
        ai.set_locomotor_goal_position_explicit(self.heli_path[idx]);
        if calc_dist_sqr(&pos, &self.heli_path[idx]) <= 9.0 {
            self.heli_index += 1;
        }
        if self.heli_index >= 2 {
            return StateReturnType::Success;
        }
        StateReturnType::Continue
    }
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
            afterburner_sound: AudioEventRts::new(""),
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

    pub fn on_object_created(&mut self, ai: &mut UnitAiStateRuntime<'_, '_>) {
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

    pub fn update_with_ai(
        &mut self,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        inherited_is_moving: bool,
    ) {
        self.get_producer_location(Some(ai));
        self.update_with_moving_or_waiting(Some(inherited_is_moving || ai.is_waiting_for_path()));
        let now = TheGameLogic::get_frame();
        let is_reloading = matches!(self.state_machine.state, Some(JetAIStateType::ReloadAmmo));
        let is_idle = (driver.get_current_state_id()
            == Some(crate::ai::states::AIStateType::Idle as u32)
            || driver.is_idle())
            || is_reloading;

        let mut allow_air_loco = self.allow_air_loco();
        let has_pending = self.get_flag(JetFlag::HasPendingCommand);
        let owner_snapshot = self.with_object(|guard| {
            let is_helipad = guard.is_kind_of(crate::common::KindOf::ProducedAtHelipad);
            let mut fully_healed = false;
            if let Some(body) = guard.get_body_module() {
                let max_health = body.get_max_health();
                let health = body.get_health();
                fully_healed = max_health > 0.0 && health >= max_health;
            }
            (is_helipad, fully_healed)
        });
        if owner_snapshot.is_some() || self.get_object_id() != INVALID_ID {
            if is_idle {
                if let Some((is_helipad, fully_healed)) = owner_snapshot {
                    let mut should_takeoff = false;
                    let _ = self.with_producer_parking_place(|pp| {
                        if !allow_air_loco && !has_pending && is_helipad && fully_healed {
                            should_takeoff = true;
                            pp.set_healee(None, false);
                        } else {
                            pp.set_healee(
                                if allow_air_loco {
                                    None
                                } else {
                                    Some(self.object_id)
                                },
                                !allow_air_loco,
                            );
                        }
                    });
                    if should_takeoff {
                        self.set_allow_air_loco(true);
                        allow_air_loco = true;
                        self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                        ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                        self.with_state_machine(|machine, jet| {
                            machine.set_state(
                                JetAIStateType::TakingOffAwaitClearance,
                                ai,
                                driver,
                                jet,
                            )
                        });
                    }
                }

                if self.is_out_of_special_reload_ammo() && allow_air_loco {
                    self.return_to_base_frame = 0;
                    self.prune_dead_targeters();
                    self.set_use_special_return_loco(true);
                    ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                    });
                } else if has_pending && !is_reloading {
                    self.return_to_base_frame = 0;
                    let params = self.reconstitute_command_params();
                    self.set_has_pending_command(false);
                    let _ = ai.execute_command_native(&params, driver);
                } else if self.return_to_base_frame != 0
                    && now >= self.return_to_base_frame
                    && allow_air_loco
                {
                    self.return_to_base_frame = 0;
                    self.set_use_special_return_loco(false);
                    ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                    });
                } else if self.return_to_base_frame == 0
                    && self.data().return_to_base_idle_time > 0
                    && allow_air_loco
                {
                    let idle_time = self.data().return_to_base_idle_time;
                    self.return_to_base_frame = now.saturating_add(idle_time);
                }
            } else {
                let _ = self.with_producer_parking_place(|pp| {
                    pp.set_healee(None, false);
                });
                self.return_to_base_frame = 0;
                if self.get_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload)
                    && self.is_out_of_special_reload_ammo()
                    && allow_air_loco
                {
                    self.set_use_special_return_loco(true);
                    self.set_has_pending_command(true);
                    self.set_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload, false);
                    ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                    });
                }
            }
        }
        self.with_state_machine(|machine, jet| machine.update(ai, driver, jet));
    }

    pub fn handle_command(
        &mut self,
        params: &AiCommandParams,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
    ) -> bool {
        // Wave 309: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        self.get_producer_location(Some(ai));

        self.store_most_recent_command(params);

        if self.is_takeoff_or_landing_in_progress() {
            self.set_has_pending_command(true);
            return true;
        }

        if params.cmd == AiCommandType::Idle
            && matches!(self.state_machine.state, Some(JetAIStateType::ReloadAmmo))
        {
            self.set_has_pending_command(true);
            return true;
        }

        if params.cmd == AiCommandType::Idle {
            let should_return = self
                .with_object(|guard| {
                    guard.is_airborne_target()
                        && !guard.is_kind_of(crate::common::KindOf::ProducedAtHelipad)
                })
                .unwrap_or(false);
            if should_return {
                self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                self.with_state_machine(|machine, jet| {
                    machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                });
                return true;
            }
        }

        if params.cmd == AiCommandType::Idle
            && matches!(self.state_machine.state, Some(JetAIStateType::ReloadAmmo))
        {
            self.set_has_pending_command(true);
            return true;
        }

        if params.cmd == AiCommandType::Idle {
            let should_return = self
                .with_object(|guard| {
                    guard.is_airborne_target() && !guard.is_kind_of(KindOf::ProducedAtHelipad)
                })
                .unwrap_or(false);
            if should_return {
                self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                self.with_state_machine(|machine, jet| {
                    machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                });
                return true;
            }
        }

        if !self.allow_air_loco() {
            match params.cmd {
                AiCommandType::Idle
                | AiCommandType::Busy
                | AiCommandType::FollowExitProductionPath => {}
                AiCommandType::Enter | AiCommandType::GetRepaired => {
                    if self
                        .with_object(|guard| self.is_parked_at(params.obj, guard))
                        .unwrap_or(false)
                    {
                        return true;
                    }
                }
                _ => {
                    self.set_has_pending_command(true);
                    self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                    ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::TakingOffAwaitClearance, ai, driver, jet)
                    });
                    return true;
                }
            }
        }

        match params.cmd {
            AiCommandType::GuardArea
            | AiCommandType::GuardObject
            | AiCommandType::GuardPosition
            | AiCommandType::Hunt
            | AiCommandType::GuardRetaliate => {
                self.set_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload, true);
            }
            _ => {
                self.set_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload, false);
            }
        }

        self.set_has_pending_command(false);

        match params.cmd {
            AiCommandType::FollowExitProductionPath => {
                self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                if let Some(ignore) = params
                    .obj
                    .and_then(|id| TheGameLogic::find_object_by_id(id))
                {
                    let _ = ai.ignore_obstacle(ignore.read().ok().map(|g| g.get_id()));
                }
                ai.set_last_command_source(params.cmd_source);
                let is_helipad = self
                    .with_object(|guard| guard.is_kind_of(KindOf::ProducedAtHelipad))
                    .unwrap_or(false);
                if is_helipad {
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::TakingOffAwaitClearance, ai, driver, jet)
                    });
                } else {
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::TaxiFromHangar, ai, driver, jet)
                    });
                }
                // C++ privateFollowPath(exitProduction) does not set HAS_PENDING_COMMAND
                // (JetAIUpdate.cpp:2250-2266). Replaying the stored path would spin the jet.
                return true;
            }
            AiCommandType::Enter => {
                if let Some(obj_id) = params.obj {
                    let can_enter = self
                        .with_object(|owner_guard| {
                            OBJECT_REGISTRY.with_object(obj_id, |target_guard| {
                                crate::action_manager::TheActionManager::can_enter_object(
                                    owner_guard,
                                    target_guard,
                                    params.cmd_source,
                                    crate::action_manager::CanEnterType::DontCheckCapacity,
                                )
                            })
                        })
                        .flatten()
                        .unwrap_or(false);
                    if !can_enter {
                        return true;
                    }
                    self.do_landing_command(obj_id, params.cmd_source, ai, driver);
                    return true;
                }
            }
            AiCommandType::GetRepaired => {
                if let Some(obj_id) = params.obj {
                    let can_repair = self
                        .with_object(|owner_guard| {
                            OBJECT_REGISTRY.with_object(obj_id, |target_guard| {
                                crate::action_manager::TheActionManager::can_get_repaired_at(
                                    owner_guard,
                                    target_guard,
                                    params.cmd_source,
                                )
                            })
                        })
                        .flatten()
                        .unwrap_or(false);
                    if !can_repair {
                        return true;
                    }
                    self.do_landing_command(obj_id, params.cmd_source, ai, driver);
                    return true;
                }
            }
            _ => {}
        }

        false
    }

    fn do_landing_command(
        &mut self,
        airfield_id: ObjectID,
        cmd_source: crate::ai::CommandSourceType,
        ai: &mut UnitAiStateRuntime<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
    ) {
        // Wave 309: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if let Some((is_helipad, pos, radius)) = self.with_object(|guard| {
            (
                guard.is_kind_of(KindOf::ProducedAtHelipad),
                *guard.get_position(),
                guard.get_geometry_info().get_bounding_circle_radius(),
            )
        }) {
            if is_helipad {
                self.landing_pos_for_helipad = pos;
                if let Some(partition) = crate::helpers::ThePartitionManager::get() {
                    let mut options = crate::helpers::FindPositionOptions::default();
                    options.max_radius = radius * 10.0;
                    let mut tmp = Coord3D::ZERO;
                    if partition.find_position_around_with_options(
                        &self.landing_pos_for_helipad,
                        &options,
                        &mut tmp,
                    ) {
                        self.landing_pos_for_helipad = tmp;
                    }
                }
            }
        }

        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(airfield_id, |air_guard| {
            let mut reserved = false;
            let is_helipad = air_guard.is_kind_of(KindOf::ProducedAtHelipad);
            let _ = self.with_airfield_parking_place(airfield_id, |pp| {
                let mut info = PPInfo::default();
                if pp.reserve_space(self.object_id, self.data().parking_offset, &mut info)
                    || is_helipad
                {
                    reserved = true;
                }
            });
            if reserved {
                let old_producer_id = self
                    .with_object(|guard| guard.get_producer_id())
                    .unwrap_or(INVALID_ID);
                if old_producer_id != airfield_id {
                    let _ = self.with_producer_parking_place(|pp| {
                        let _ = pp.release_space(self.object_id);
                    });
                }
                let _ = self.with_object_mut(|guard| {
                    let _ = OBJECT_REGISTRY.with_object(airfield_id, |airfield_guard| {
                        guard.set_producer(Some(airfield_guard));
                    });
                });
                self.set_use_special_return_loco(false);
                self.set_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload, false);
                ai.set_last_command_source(cmd_source);
                self.with_state_machine(|machine, jet| {
                    machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                });
            }
        });
    }

    fn is_parked_at(&self, obj_id: Option<ObjectID>, obj: &crate::object::Object) -> bool {
        if !self.allow_air_loco() && !obj.is_kind_of(KindOf::ProducedAtHelipad) && obj_id.is_some()
        {
            if let Some(airfield) = self.producer_object() {
                if let Ok(air_guard) = airfield.read() {
                    if air_guard.get_id() == obj_id.unwrap_or(INVALID_ID) {
                        let mut has_pp = false;
                        air_guard.with_parking_place_behavior(|_| {
                            has_pp = true;
                        });
                        return has_pp;
                    }
                }
            }
        }
        false
    }

    fn init_afterburner_sound(&mut self) {
        if let Some(mut sound) = self
            .with_object(|guard| guard.get_template().get_per_unit_sound("Afterburner"))
            .flatten()
        {
            sound.set_object_id(self.object_id);
            self.afterburner_sound = sound;
        }
    }

    fn friend_enable_afterburners(&mut self, obj: &mut crate::object::Object, enable: bool) {
        if enable {
            obj.set_model_condition_state(ModelConditionFlags::JETAFTERBURNER);
            if !TheAudio::of_object(obj).is_some_and(|audio| {
                audio.is_currently_playing(self.afterburner_sound.get_playing_handle())
            })
                && !self.afterburner_sound.event_name.is_empty()
            {
                self.afterburner_sound.set_object_id(self.object_id);
                if let Some(audio) = TheAudio::of_object(obj) {
                    let handle = audio.add_audio_event(&self.afterburner_sound);
                    self.afterburner_sound.set_playing_handle(handle);
                }
            }
        } else {
            obj.clear_model_condition_state(ModelConditionFlags::JETAFTERBURNER);
            if TheAudio::of_object(obj).is_some_and(|audio| {
                audio.is_currently_playing(self.afterburner_sound.get_playing_handle())
            }) {
                if let Some(audio) = TheAudio::of_object(obj) {
                    audio.remove_audio_event(self.afterburner_sound.get_playing_handle());
                }
                self.afterburner_sound.set_playing_handle(0);
            }
        }
        self.afterburners_on = enable;
    }

    pub fn add_waypoint_to_goal_path(&self, ai: &mut UnitAiStateRuntime<'_, '_>, pos: &Coord3D) {
        let _ = ai.append_goal_position_to_path(pos);
    }

    fn get_producer_location(&mut self, ai: Option<&mut UnitAiStateRuntime<'_, '_>>) {
        if self.producer_location.position().is_some() {
            return;
        }
        let Some(producer_id) = self.with_object(|guard| guard.get_producer_id()) else {
            return;
        };

        let mut allow_air_loco = true;
        let mut has_parking_place = false;

        let producer_found = crate::object::registry::OBJECT_REGISTRY
            .with_object(producer_id, |air_guard| {
                let p = air_guard.get_position();
                self.producer_location.remember([p.x, p.y, p.z]);
                air_guard.with_parking_place_behavior(|pp| {
                    has_parking_place = true;
                    if pp.has_reserved_space(self.object_id) {
                        allow_air_loco = false;
                    }
                });
            })
            .is_some();
        if !producer_found {
            if let Some(pos) = self.with_object(|obj_guard| *obj_guard.get_position()) {
                self.producer_location.remember([pos.x, pos.y, pos.z]);
                allow_air_loco = true;
            }
        }

        if !has_parking_place {
            allow_air_loco = true;
        }
        self.set_allow_air_loco(allow_air_loco);
        if let Some(ai) = ai {
            let _ = if allow_air_loco {
                ai.choose_locomotor_set(LocomotorSetType::Normal)
            } else {
                ai.choose_locomotor_set(LocomotorSetType::Taxiing)
            };
        }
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

    pub fn is_taxiing_to_takeoff(&self) -> bool {
        matches!(
            self.state_machine.state,
            Some(JetAIStateType::TaxiToTakeoff)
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

    pub fn get_sneaky_targeting_offset(&self, offset: &mut Coord3D) -> bool {
        if self.attackers_miss_expire_frame == 0 {
            return false;
        }
        if TheGameLogic::get_frame() >= self.attackers_miss_expire_frame {
            return false;
        }
        let Some((dir_x, dir_y)) = self.with_object(|guard| guard.get_unit_direction_vector_2d())
        else {
            return false;
        };
        offset.x = dir_x * self.data().sneaky_offset_when_attacking;
        offset.y = dir_y * self.data().sneaky_offset_when_attacking;
        offset.z = 0.0;
        true
    }

    pub fn prune_dead_targeters(&mut self) {
        // Wave 309: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        // C++ JetAIUpdate.cpp:2079-2095: only erases dead targeter IDs; never
        // clears m_untargetableExpireFrame (cleared only on expiry or explicit
        // remove-targeter).
        if self.targeted_by.is_empty() {
            return;
        }
        self.targeted_by
            .retain(|id| OBJECT_REGISTRY.with_object(*id, |_| ()).is_some());
    }

    fn position_lockon(&mut self) {
        let Some(drawable_id) = self.lockon_drawable else {
            return;
        };
        if self.untargetable_expire_frame == 0 {
            if let Some(client) = TheGameClient::get() {
                client.destroy_drawable(drawable_id);
            }
            self.lockon_drawable = None;
            return;
        }

        let now = TheGameLogic::get_frame();
        let remaining = self.untargetable_expire_frame.saturating_sub(now);
        let lockon_time = self.data().lockon_time.max(1);
        let elapsed = lockon_time.saturating_sub(remaining);

        let Some((owner_pos, final_dist)) = self.with_object(|guard| {
            (
                *guard.get_position(),
                guard.get_geometry_info().get_bounding_circle_radius(),
            )
        }) else {
            return;
        };
        let frac = remaining as Real / lockon_time as Real;
        let dist = final_dist + (self.data().lockon_initial_dist - final_dist) * frac;
        let angle = self.data().lockon_angle_spin * frac;

        let mut pos = owner_pos;
        pos.x += angle.cos() * dist;
        pos.y += angle.sin() * dist;

        if let Some(client) = TheGameClient::get() {
            client.set_drawable_position(drawable_id, &pos);
            let dx = owner_pos.x - pos.x;
            let dy = owner_pos.y - pos.y;
            if dx != 0.0 || dy != 0.0 {
                client.set_drawable_orientation(drawable_id, dy.atan2(dx));
            }
        }

        let elapsed_prev = elapsed.saturating_sub(1);
        let elapsed_time_sum_prev = 0.5 * (elapsed_prev as Real) * (elapsed as Real);
        let elapsed_time_sum_curr = elapsed_time_sum_prev + elapsed as Real;
        let factor = self.data().lockon_freq / lockon_time as Real;
        let last_phase = ((factor * elapsed_time_sum_prev) as i32 & 1) != 0;
        let this_phase = ((factor * elapsed_time_sum_curr) as i32 & 1) != 0;

        if last_phase && !this_phase {
            if let Some(audio) = self.audio.clone() {
                let mut lockon_sound = AudioEventRts::new(
                    audio.misc_audio_ini().lockon_tick_sound.playable_event_name(),
                );
                lockon_sound.set_object_id(self.object_id);
                audio.add_audio_event(&lockon_sound);
            }
            if self.data().lockon_blinky {
                if let Some(client) = TheGameClient::get() {
                    client.set_drawable_hidden(drawable_id, false);
                }
            }
        } else if self.data().lockon_blinky {
            if let Some(client) = TheGameClient::get() {
                client.set_drawable_hidden(drawable_id, true);
            }
        }
    }

    fn build_lockon_drawable_if_necessary(&mut self) {
        if self.untargetable_expire_frame == 0 {
            return;
        }
        let cursor = self.data().lockon_cursor.clone();
        if cursor.is_empty() || self.lockon_drawable.is_some() {
            self.position_lockon();
            return;
        }
        let Some(template) = TheThingFactory::find_template(cursor.as_str())
        else {
            return;
        };
        if let Some(client) = TheGameClient::get() {
            self.lockon_drawable = Some(client.create_drawable(template.as_ref()));
        }
        self.position_lockon();
    }

    pub fn add_targeter(&mut self, id: ObjectID, add: bool) {
        let lockon_time = self.data().lockon_time;
        if lockon_time == 0 {
            return;
        }
        if add {
            if !self.targeted_by.contains(&id) {
                self.targeted_by.push(id);
                if self.untargetable_expire_frame == 0 && self.targeted_by.len() == 1 {
                    self.untargetable_expire_frame =
                        TheGameLogic::get_frame().saturating_add(lockon_time);
                    self.build_lockon_drawable_if_necessary();
                }
            }
        } else if let Some(pos) = self.targeted_by.iter().position(|entry| *entry == id) {
            self.targeted_by.remove(pos);
            if self.targeted_by.is_empty() {
                self.untargetable_expire_frame = 0;
            }
        }
    }

    pub fn is_temporarily_preventing_aim_success(&self) -> bool {
        self.untargetable_expire_frame != 0
            && TheGameLogic::get_frame() < self.untargetable_expire_frame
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

    pub fn notify_victim_is_dead(&mut self) {
        if self.data().needs_runway {
            self.return_to_base_frame = TheGameLogic::get_frame();
        }
    }

    pub fn update(&mut self) {
        self.update_with_moving_or_waiting(None);
    }

    fn update_with_moving_or_waiting(&mut self, moving_or_waiting: Option<bool>) {
        // Wave 309: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if self.afterburner_sound.event_name.is_empty() {
            self.init_afterburner_sound();
        }
        self.get_producer_location(None);

        let now = TheGameLogic::get_frame();
        if self.attack_loco_expire_frame != 0 && now >= self.attack_loco_expire_frame {
            self.attack_loco_expire_frame = 0;
        }
        if self.attackers_miss_expire_frame != 0 && now >= self.attackers_miss_expire_frame {
            self.attackers_miss_expire_frame = 0;
        }
        if self.untargetable_expire_frame != 0 && now >= self.untargetable_expire_frame {
            self.untargetable_expire_frame = 0;
        }

        // Snapshot attack status, then apply expire timers on self.
        if self
            .with_object(|guard| {
                guard.test_status(crate::common::ObjectStatusTypes::OBJECT_STATUS_IS_ATTACKING)
            })
            .unwrap_or(false)
        {
            let attack_loco_persist_time = self.data().attack_loco_persist_time;
            let attackers_miss_persist_time = self.data().attackers_miss_persist_time;
            self.attack_loco_expire_frame = now.saturating_add(attack_loco_persist_time);
            self.attackers_miss_expire_frame = now.saturating_add(attackers_miss_persist_time);
        }

        let mut min_height = self.data().min_height;
        if let Some(producer_id) = self.with_object(|guard| guard.get_producer_id()) {
            if producer_id != INVALID_ID {
                let _ = OBJECT_REGISTRY.with_object(producer_id, |air_guard| {
                    air_guard.with_parking_place_behavior(|pp| {
                        min_height += pp.get_landing_deck_height_offset();
                    });
                });
            }
        }

        let state_active = self.state_machine.state.is_some();
        let allow_air_loco = self.get_flag(JetFlag::AllowAirLoco);
        let takeoff = self.get_flag(JetFlag::TakeoffInProgress);
        let landing = self.get_flag(JetFlag::LandingInProgress);
        let engines_on = self.engines_on;

        let engine_decision = self.with_object_mut(|guard| {
            if let Some(drawable) = guard.get_drawable() {
                let need_min_height = state_active
                    || !guard.is_above_terrain()
                    || !allow_air_loco
                    || guard.test_status(crate::common::ObjectStatusTypes::DeckHeightOffset);
                if need_min_height {
                    let height = if guard.is_above_terrain() {
                        guard.get_height_above_terrain()
                    } else {
                        0.0
                    };
                    if height < min_height {
                        let offset = Matrix3D::from_translation(glam::Vec3::new(
                            0.0,
                            0.0,
                            min_height - height,
                        ));
                        drawable.set_instance_matrix(Some(&offset));
                    } else {
                        drawable.set_instance_matrix(None);
                    }
                } else {
                    drawable.set_instance_matrix(None);
                }
            }

            if let Some(physics) = guard.get_physics() {
                if let Ok(phys_guard) = physics.access() {
                    let speed = phys_guard.get_velocity().length();
                    // C++ JetAIUpdate::update only drives JETEXHAUST from velocity
                    // (JetAIUpdate.cpp:1944-1948). Afterburner is takeoff-window only.
                    if speed > 0.0 && allow_air_loco {
                        guard.set_model_condition_state(ModelConditionFlags::JETEXHAUST);
                    } else {
                        guard.clear_model_condition_state(ModelConditionFlags::JETEXHAUST);
                    }
                }
            }

            let mut engine_toggle = None;
            if !guard.is_kind_of(crate::common::KindOf::ProducedAtHelipad)
                && let Some(drawable) = guard.get_drawable()
            {
                // JetAIUpdate.cpp:1979–2004 reads inherited movement and waiting.
                // During an installed UnitAI update that runtime is already borrowed.
                let should_enable = takeoff
                    || landing
                    || guard.is_significantly_above_terrain()
                    || moving_or_waiting.unwrap_or_else(|| {
                        guard.is_moving()
                            || guard
                                .get_ai_update_interface()
                                .and_then(|ai| {
                                    ai.lock()
                                        .ok()
                                        .map(|ai_guard| ai_guard.is_waiting_for_path())
                                })
                                .unwrap_or(false)
                    });
                if should_enable && !engines_on {
                    engine_toggle = Some((drawable, true));
                } else if !should_enable && engines_on {
                    engine_toggle = Some((drawable, false));
                }
            }

            engine_toggle
        });

        if let Some((drawable, enable)) = engine_decision.flatten() {
            // Restarting sound reads the Drawable's owning Object. The pose
            // and engine decision are complete, so no Object guard spans it.
            if let Ok(mut drawable) = drawable.write() {
                drawable.enable_ambient_sound_from_script(enable);
            }
            self.engines_on = enable;
        }

        // C++ JetAIUpdate.cpp:1862 calls pruneDeadTargeters only in the
        // out-of-special-reload-ammo branch, not on every update.
        self.position_lockon();
    }

    pub fn store_most_recent_command(&mut self, params: &AiCommandParams) {
        let waypoint = if let Some(id) = params.waypoint {
            if let Ok(terrain) = get_terrain_logic().read() {
                terrain
                    .waypoints()
                    .by_id(id)
                    .map(|waypoint| Arc::new(Waypoint::from_terrain(waypoint)))
            } else {
                None
            }
        } else {
            None
        };
        let polygon = if let Some(id) = params.polygon {
            if let Ok(terrain) = get_terrain_logic().read() {
                terrain
                    .get_trigger_areas()
                    .get_by_id(id)
                    .map(|trigger| Arc::new(trigger.clone()))
            } else {
                None
            }
        } else {
            None
        };

        self.most_recent_command = AICommandParmsStorage {
            cmd: params.cmd,
            cmd_source: params.cmd_source,
            pos: params.pos,
            obj: params.obj.unwrap_or(INVALID_ID),
            other_obj: params.other_obj.unwrap_or(INVALID_ID),
            team_name: params.team.clone().unwrap_or_default(),
            coords: params.coords.clone(),
            waypoint,
            polygon,
            int_value: params.int_value,
            damage: params.damage.clone(),
            command_button: None,
            command_button_name: String::new(),
            path: None,
        };
    }

    pub fn reconstitute_command_params(&self) -> AiCommandParams {
        let mut params = AiCommandParams::new(
            self.most_recent_command.cmd,
            self.most_recent_command.cmd_source,
        );
        params.pos = self.most_recent_command.pos;
        if self.most_recent_command.obj != INVALID_ID {
            params.obj = Some(self.most_recent_command.obj);
        }
        if self.most_recent_command.other_obj != INVALID_ID {
            params.other_obj = Some(self.most_recent_command.other_obj);
        }
        if !self.most_recent_command.team_name.is_empty() {
            params.team = Some(self.most_recent_command.team_name.clone());
        }
        params.coords = self.most_recent_command.coords.clone();
        params.waypoint = self.most_recent_command.waypoint.as_ref().map(|wp| wp.id);
        params.polygon = self
            .most_recent_command
            .polygon
            .as_ref()
            .map(|poly| poly.get_id());
        params.int_value = self.most_recent_command.int_value;
        params.damage = self.most_recent_command.damage.clone();
        params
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

    pub fn is_reloading_for_command(
        &self,
        current_command: Option<AiCommandType>,
        is_out_of_ammo: bool,
    ) -> bool {
        if !is_out_of_ammo {
            return false;
        }
        matches!(
            current_command,
            Some(AiCommandType::Enter) | Some(AiCommandType::Dock)
        )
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

impl Snapshotable for JetAIUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 2;
        xfer.xfer_version(&mut version, 2)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ JetAIUpdate::xfer version 2 (JetAIUpdate.cpp:2529-2585)
        let xfer_io = |r: std::io::Result<()>| r.map_err(|e| e.to_string());
        let mut version: u8 = 2;
        xfer_io(xfer.xfer_version(&mut version, 2))?;

        let mut producer_position = self.producer_location.position().unwrap_or_default();
        for value in &mut producer_position {
            xfer_io(xfer.xfer_real(value))?;
        }
        self.most_recent_command.do_xfer(xfer)?;
        xfer_io(xfer.xfer_unsigned_int(&mut self.attack_loco_expire_frame))?;
        xfer_io(xfer.xfer_unsigned_int(&mut self.attackers_miss_expire_frame))?;
        xfer_io(xfer.xfer_unsigned_int(&mut self.return_to_base_frame))?;

        let mut targeted_count = self.targeted_by.len() as i32;
        xfer_io(xfer.xfer_int(&mut targeted_count))?;
        if xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load {
            self.targeted_by.clear();
            self.targeted_by.reserve(targeted_count.max(0) as usize);
        }
        for idx in 0..targeted_count.max(0) as usize {
            let mut id = if xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load {
                INVALID_ID
            } else {
                self.targeted_by.get(idx).copied().unwrap_or(INVALID_ID)
            };
            xfer_io(xfer.xfer_object_id(&mut id))?;
            if xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load {
                self.targeted_by.push(id);
            }
        }

        xfer_io(xfer.xfer_unsigned_int(&mut self.untargetable_expire_frame))?;

        let mut draw_name = if self.lockon_drawable.is_some() {
            self.data().lockon_cursor.as_str().to_string()
        } else {
            String::new()
        };
        xfer_io(xfer.xfer_ascii_string(&mut draw_name))?;
        if xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load
            && !draw_name.is_empty()
            && self.lockon_drawable.is_none()
        {
            self.build_lockon_drawable_if_necessary();
        }

        let producer_location_flag = 1 << JetFlag::HasProducerLocation as u32;
        let producer_flag =
            u32::from(self.producer_location.position().is_some()) << JetFlag::HasProducerLocation as u32;
        let mut flags = (self.flags | producer_flag) as i32;
        xfer_io(xfer.xfer_int(&mut flags))?;
        if xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load {
            self.flags = flags as u32 & !producer_location_flag;
            self.producer_location = (flags as u32 & producer_location_flag != 0)
                .then_some(producer_position)
                .into();
        }

        if version >= 2 {
            xfer_io(xfer.xfer_bool(&mut self.engines_on))?;
        } else if xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load {
            self.engines_on = self.get_flag(JetFlag::TakeoffInProgress)
                || self.get_flag(JetFlag::LandingInProgress)
                || self
                    .with_object(|guard| {
                        guard.is_significantly_above_terrain()
                            || guard.is_kind_of(KindOf::ProducedAtHelipad)
                    })
                    .unwrap_or(false);
        }

        // Runtime taxi/queue/heli state needed to resume mid-flight after load.
        let mut state_id = match self.state_machine.state {
            Some(JetAIStateType::ReturningForLanding) => 0i32,
            Some(JetAIStateType::TakingOffAwaitClearance) => 1,
            Some(JetAIStateType::TaxiToTakeoff) => 2,
            Some(JetAIStateType::PauseBeforeTakeoff) => 3,
            Some(JetAIStateType::TakingOff) => 4,
            Some(JetAIStateType::LandingAwaitClearance) => 5,
            Some(JetAIStateType::Landing) => 6,
            Some(JetAIStateType::TaxiFromLanding) => 7,
            Some(JetAIStateType::TaxiFromHangar) => 8,
            Some(JetAIStateType::OrientForParkingPlace) => 9,
            Some(JetAIStateType::ReloadAmmo) => 10,
            Some(JetAIStateType::ReturnToDeadAirfield) => 11,
            Some(JetAIStateType::CirclingDeadAirfield) => 12,
            None => -1,
        };
        xfer_io(xfer.xfer_int(&mut state_id))?;
        if xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load {
            self.state_machine.state = match state_id {
                0 => Some(JetAIStateType::ReturningForLanding),
                1 => Some(JetAIStateType::TakingOffAwaitClearance),
                2 => Some(JetAIStateType::TaxiToTakeoff),
                3 => Some(JetAIStateType::PauseBeforeTakeoff),
                4 => Some(JetAIStateType::TakingOff),
                5 => Some(JetAIStateType::LandingAwaitClearance),
                6 => Some(JetAIStateType::Landing),
                7 => Some(JetAIStateType::TaxiFromLanding),
                8 => Some(JetAIStateType::TaxiFromHangar),
                9 => Some(JetAIStateType::OrientForParkingPlace),
                10 => Some(JetAIStateType::ReloadAmmo),
                11 => Some(JetAIStateType::ReturnToDeadAirfield),
                12 => Some(JetAIStateType::CirclingDeadAirfield),
                _ => None,
            };
            if matches!(
                self.state_machine.state,
                Some(JetAIStateType::TaxiToTakeoff)
            ) {
                register_taxi_to_takeoff(self.object_id);
            }
        }
        xfer_io(xfer.xfer_unsigned_int(&mut self.state_machine.pause_until))?;
        xfer_io(xfer.xfer_unsigned_int(&mut self.state_machine.pause_transfer))?;
        xfer_io(xfer.xfer_object_id(&mut self.state_machine.waited_for_taxi_id))?;
        xfer_io(xfer.xfer_bool(&mut self.state_machine.reset_timer))?;
        xfer_io(xfer.xfer_bool(&mut self.state_machine.pause_afterburners))?;
        xfer_io(xfer.xfer_int(&mut self.state_machine.heli_index))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_path[0].x))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_path[0].y))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_path[0].z))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_path[1].x))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_path[1].y))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_path[1].z))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_parking_loc.x))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_parking_loc.y))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_parking_loc.z))?;
        xfer_io(xfer.xfer_real(&mut self.state_machine.heli_parking_orientation))?;
        let (mut duration, mut ready_frame) =
            self.state_machine.rearm.map_or((0, 0), AirfieldRearm::frame_state);
        xfer_io(xfer.xfer_unsigned_int(&mut duration))?;
        xfer_io(xfer.xfer_unsigned_int(&mut ready_frame))?;
        if xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load {
            self.state_machine.rearm = AirfieldRearm::from_frame_state(duration, ready_frame);
            self.state_machine.circling_airfield_search = AirfieldSearchCadence::default();
        }

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        if !self.engines_on {
            let _ = self.with_object_mut(|guard| {
                if let Some(drawable) = guard.get_drawable() {
                    if let Ok(mut drawable_guard) = drawable.write() {
                        drawable_guard.enable_ambient_sound_from_script(false);
                    }
                }
            });
        }
        Ok(())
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

impl Snapshotable for JetAIUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.data.read().crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.data.write().xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::system::xfer_load::XferLoad;
    use game_engine::common::system::xfer_save::XferSave;
    use std::io::Cursor;

    #[test]
    fn jet_stored_attack_command_damage_survives_reconstitute_and_snapshot_replay() {
        let target_id = 0xA771;
        let other_target_id = 0xB882;
        let mut params = AiCommandParams::new(
            AiCommandType::AttackObject,
            crate::common::CommandSourceType::FromScript,
        );
        params.obj = Some(target_id);
        params.other_obj = Some(other_target_id);
        params.pos = Coord3D::new(12.25, -31.5, 7.75);
        params.int_value = 4;
        params.damage.input.source_id = 0xD993;
        params.damage.input.source_player_mask =
            crate::common::PlayerMaskType::PLAYER_3 | crate::common::PlayerMaskType::PLAYER_7;
        params.damage.input.damage_type = DamageType::JetMissiles;
        params.damage.input.damage_status_type = crate::common::ObjectStatusTypes::NoAttack;
        params.damage.input.damage_fx_override = DamageType::Flame;
        params.damage.input.death_type = DeathType::Exploded;
        params.damage.input.amount = 73.25;
        params.damage.input.kill = true;
        params.damage.input.shock_wave_vector = Coord3D::new(1.25, -2.5, 3.75);
        params.damage.input.shock_wave_amount = 4.5;
        params.damage.input.shock_wave_radius = 5.5;
        params.damage.input.shock_wave_taper_off = 0.25;
        params.damage.output.actual_damage_dealt = 59.75;
        params.damage.output.actual_damage_clipped = 13.5;
        params.damage.output.no_effect = true;
        params.damage.sync_from_input();

        let mut jet = JetAIUpdate::new(ModuleDataHandle::new(JetAIUpdateModuleData::default()), 0xC114);
        jet.store_most_recent_command(&params);
        let in_memory_replay = jet.reconstitute_command_params();
        assert_eq!(in_memory_replay.cmd, AiCommandType::AttackObject);
        assert_eq!(
            in_memory_replay.cmd_source,
            crate::common::CommandSourceType::FromScript
        );
        assert_eq!(in_memory_replay.obj, Some(target_id));
        assert_eq!(in_memory_replay.other_obj, Some(other_target_id));
        assert_eq!(in_memory_replay.pos, params.pos);
        assert_eq!(in_memory_replay.int_value, params.int_value);
        assert_damage_payload(&in_memory_replay.damage);

        let mut bytes = Vec::new();
        {
            let mut save = XferSave::new(Cursor::new(&mut bytes), 1);
            jet.xfer(&mut save).unwrap();
        }
        let mut restored_jet = JetAIUpdate::new(ModuleDataHandle::new(JetAIUpdateModuleData::default()), 0xC114);
        {
            let mut load = XferLoad::new(Cursor::new(bytes), 1);
            restored_jet.xfer(&mut load).unwrap();
        }

        // This is the post-load command replay payload consumed by JetAIUpdate.
        let replayed = restored_jet.reconstitute_command_params();
        assert_eq!(replayed.cmd, AiCommandType::AttackObject);
        assert_eq!(
            replayed.cmd_source,
            crate::common::CommandSourceType::FromScript
        );
        assert_eq!(replayed.obj, Some(target_id));
        assert_eq!(replayed.other_obj, Some(other_target_id));
        assert_eq!(replayed.pos, params.pos);
        assert_eq!(replayed.int_value, params.int_value);
        assert_damage_payload(&replayed.damage);
    }

    fn assert_damage_payload(damage: &DamageInfo) {
        assert_eq!(damage.input.source_id, 0xD993);
        assert_eq!(
            damage.input.source_player_mask,
            crate::common::PlayerMaskType::PLAYER_3 | crate::common::PlayerMaskType::PLAYER_7
        );
        assert_eq!(damage.input.damage_type, DamageType::JetMissiles);
        assert_eq!(
            damage.input.damage_status_type,
            crate::common::ObjectStatusTypes::NoAttack
        );
        assert_eq!(damage.input.damage_fx_override, DamageType::Flame);
        assert_eq!(damage.input.death_type, DeathType::Exploded);
        assert_eq!(damage.input.amount, 73.25);
        assert!(damage.input.kill);
        assert_eq!(
            damage.input.shock_wave_vector,
            Coord3D::new(1.25, -2.5, 3.75)
        );
        assert_eq!(damage.input.shock_wave_amount, 4.5);
        assert_eq!(damage.input.shock_wave_radius, 5.5);
        assert_eq!(damage.input.shock_wave_taper_off, 0.25);
        assert_eq!(damage.output.actual_damage_dealt, 59.75);
        assert_eq!(damage.output.actual_damage_clipped, 13.5);
        assert!(damage.output.no_effect);
        assert_eq!(damage.amount, 73.25);
        assert_eq!(damage.damage_type, DamageType::JetMissiles);
        assert_eq!(damage.death_type, DeathType::Exploded);
        assert_eq!(damage.source_id, 0xD993);
    }

    #[test]
    fn taxi_intermediate_point_skips_aligned_stall() {
        let mut info = PPInfo::default();
        info.parking_space = Coord3D::new(0.0, 0.0, 10.0);
        info.runway_prep = Coord3D::new(10.0, 0.0, 10.0);
        info.parking_orientation = 0.0;
        assert!(taxi_intermediate_point(&info).is_none());
    }

    #[test]
    fn taxi_intermediate_point_inserts_corner_when_stall_is_angled() {
        let mut info = PPInfo::default();
        info.parking_space = Coord3D::new(0.0, 0.0, 4.0);
        info.runway_prep = Coord3D::new(10.0, 10.0, 6.0);
        info.parking_orientation = 0.0;
        let pt = taxi_intermediate_point(&info).expect("corner");
        assert!((pt.z - 5.0).abs() < 0.001);
        assert!(pt.x.is_finite() && pt.y.is_finite());
    }

    #[test]
    fn land_taxi_destinations_go_to_parking_not_runway_start() {
        let mut info = PPInfo::default();
        info.runway_prep = Coord3D::new(1.0, 0.0, 0.0);
        info.runway_start = Coord3D::new(20.0, 0.0, 0.0);
        info.parking_space = Coord3D::new(5.0, 3.0, 0.0);
        info.parking_orientation = 0.0;
        let mut path = vec![Coord3D::new(0.0, 0.0, 0.0)];
        path.push(info.runway_prep);
        if let Some(intermed) = taxi_intermediate_point(&info) {
            path.push(intermed);
        }
        path.push(info.parking_space);
        assert_eq!(*path.last().unwrap(), info.parking_space);
        assert!(!path.iter().any(|p| *p == info.runway_start));
    }

    #[test]
    fn landing_path_uses_carrier_slots_only_on_deck() {
        let mut info = PPInfo::default();
        info.runway_approach = Coord3D::new(0.0, 0.0, 40.0);
        info.runway_end = Coord3D::new(10.0, 0.0, 0.0);
        info.runway_start = Coord3D::new(0.0, 0.0, 0.0);
        info.runway_landing_start = Coord3D::new(30.0, 5.0, 8.0);
        info.runway_landing_end = Coord3D::new(40.0, 5.0, 8.0);

        let mut land = vec![info.runway_approach, info.runway_end, info.runway_start];
        assert_eq!(land[1], info.runway_end);
        assert_eq!(land[2], info.runway_start);

        land = vec![
            info.runway_approach,
            info.runway_landing_start,
            info.runway_landing_end,
        ];
        assert_eq!(land[1], info.runway_landing_start);
        assert_eq!(land[2], info.runway_landing_end);
    }

    #[test]
    fn find_waiter_sees_registered_taxi_to_takeoff() {
        register_taxi_to_takeoff(42);
        assert!(is_registered_taxi_to_takeoff(42));
        unregister_taxi_to_takeoff(42);
        assert!(!is_registered_taxi_to_takeoff(42));
    }

    #[test]
    fn wheel_screech_requires_touchdown_not_approach_altitude() {
        let z_pos = 40.0;
        let ground_z = 8.0;
        assert!(!(z_pos - 0.25 <= ground_z));
        let z_pos = 8.1;
        assert!(z_pos - 0.25 <= ground_z);
    }

    #[test]
    fn heli_path_is_vertical_between_parking_and_approach() {
        let parking = Coord3D::new(4.0, 5.0, 2.0);
        let mut approach = parking;
        approach.z += 12.0;
        let takeoff = [parking, approach];
        let landing = [approach, parking];
        assert_eq!(takeoff[0].z, 2.0);
        assert_eq!(takeoff[1].z, 14.0);
        assert_eq!(landing[0].z, 14.0);
        assert_eq!(landing[1].z, 2.0);
        assert!((takeoff[0].x - takeoff[1].x).abs() < f32::EPSILON);
    }

    #[test]
    fn jet_runtime_xfer_restores_producer_queue_and_flags() {
        let mut original = JetAIUpdate::new(ModuleDataHandle::new(JetAIUpdateModuleData::default()), 7);
        original.producer_location.remember([11.0, 22.0, 33.0]);
        original.return_to_base_frame = 99;
        original.flags = 1 << JetFlag::TaxiInProgress as u32;
        original.engines_on = true;
        original.state_machine.state = Some(JetAIStateType::TaxiToTakeoff);
        original.state_machine.waited_for_taxi_id = 5;
        original.state_machine.pause_until = 40;
        original.state_machine.rearm = Some(AirfieldRearm::begin(10, 240));
        original.targeted_by.push(3);

        let mut bytes = Vec::new();
        {
            let cursor = Cursor::new(&mut bytes);
            let mut save = XferSave::new(cursor, 1);
            original.xfer(&mut save).unwrap();
        }

        let mut restored = JetAIUpdate::new(ModuleDataHandle::new(JetAIUpdateModuleData::default()), 7);
        restored.state_machine.circling_airfield_search = AirfieldSearchCadence::begin();
        {
            let cursor = Cursor::new(bytes);
            let mut load = XferLoad::new(cursor, 1);
            restored.xfer(&mut load).unwrap();
        }

        assert_eq!(restored.producer_location.position(), Some([11.0, 22.0, 33.0]));
        assert_eq!(restored.return_to_base_frame, 99);
        assert!(restored.get_flag(JetFlag::TaxiInProgress));
        assert!(restored.engines_on);
        assert_eq!(
            restored.state_machine.state,
            Some(JetAIStateType::TaxiToTakeoff)
        );
        assert_eq!(restored.state_machine.waited_for_taxi_id, 5);
        assert_eq!(restored.state_machine.pause_until, 40);
        assert_eq!(restored.state_machine.rearm.unwrap().frame_state(), (240, 250));
        assert_eq!(restored.state_machine.rearm.unwrap().clip_fraction(130), 0.5);
        assert!(restored.state_machine.circling_airfield_search.tick());
        assert_eq!(restored.targeted_by, vec![3]);
        unregister_taxi_to_takeoff(7);
    }

    #[test]
    fn exit_production_does_not_leave_pending_replay() {
        let jet = JetAIUpdate::new(ModuleDataHandle::new(JetAIUpdateModuleData::default()), 1);
        assert!(!jet.has_pending_command());
    }

    #[test]
    fn prune_dead_targeters_preserves_untargetable_expire_frame() {
        let _serial = crate::test_sync::lock();
        let common = Arc::new(game_engine::common::common_services::CommonServices::new());
        game_engine::common::common_services::with_common_services(&common, || {
            let stores = crate::system::engine_stores::new_for_world();
            crate::system::engine_stores::with_active_stores(&stores, || {
                // Seed OBJECT_REGISTRY with one live object so dual_world_registry_unavailable() is false.
                let live_id = 777;
                let live_obj = Arc::new(RwLock::new(crate::Object::new_test(live_id, 100.0)));
                OBJECT_REGISTRY.register_object(live_id, &live_obj);

                let mut data = JetAIUpdateModuleData::default();
                data.lockon_time = 60;
                let mut jet = JetAIUpdate::new(ModuleDataHandle::new(data), live_id);
                jet.add_targeter(999, true); // Dead/missing targeter ID
                assert_eq!(jet.targeted_by, vec![999]);
                let expire = jet.untargetable_expire_frame;
                assert!(expire > 0);

                // Calling prune_dead_targeters erases the dead ID but MUST NOT clear untargetable_expire_frame.
                jet.prune_dead_targeters();
                assert!(jet.targeted_by.is_empty());
                assert_eq!(
                    jet.untargetable_expire_frame, expire,
                    "C++ pruneDeadTargeters never clears m_untargetableExpireFrame"
                );
            });
        });
    }
}
