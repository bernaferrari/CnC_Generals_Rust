use generals_sim::object::stealth_update::StealthUpdateRuntime;
pub use generals_game_domain::stealth::DisguiseIdentity;
use std::any::Any;
use std::sync::{Arc, Mutex, RwLock, Weak};

use crate::common::{
    Bool, CommandSourceType, DisabledMaskType, KindOf, ObjectID, ObjectStatusMaskType,
    Real, Relationship, UnsignedInt, FROM_CENTER_2D,
};
use crate::helpers::{
    game_logic_random_value, TheAudio, TheGameLogic,
    ThePartitionManager,
};
use crate::modules::{
    UpdateModuleInterface, UPDATE_SLEEP_NONE,
};
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::{Object, ObjectScriptStatusBit};
use crate::player::{player_list, PlayerArcExt};
use game_engine::common::thing::stealth_update_data::StealthUpdateModuleData;
use game_engine::common::thing::module::{
    Module, ModuleData, ModuleDataHandle, ModuleDataView, NameKeyType, StealthDisguiseControlInterface, Thing,
};
use std::f32::consts::PI;

/// Wave 283: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

/// Handle type exposed to gameplay systems for interacting with stealth state.
#[path = "stealth_update/owned_reveal.rs"]
mod owned_reveal;

pub type StealthUpdateHandle = Arc<Mutex<StealthController>>;

// Readers frequently hold the Object lock. Controller updates can acquire that
// lock, so publish one identity through an independent, short-lived borrow.
pub(crate) type DisguiseIdentityHandle = Arc<parking_lot::RwLock<Option<DisguiseIdentity>>>;

const STEALTH_NOT_WHILE_FIRING_PRIMARY: u32 = 0x00000008;
const STEALTH_NOT_WHILE_FIRING_SECONDARY: u32 = 0x00000010;
const STEALTH_NOT_WHILE_FIRING_TERTIARY: u32 = 0x00000020;
const STEALTH_NOT_WHILE_FIRING_WEAPON: u32 = STEALTH_NOT_WHILE_FIRING_PRIMARY
    | STEALTH_NOT_WHILE_FIRING_SECONDARY
    | STEALTH_NOT_WHILE_FIRING_TERTIARY;

/// Concrete stealth controller implementing the runtime interface.
pub struct StealthController {
    owner: Option<Weak<RwLock<Object>>>,
    native_ready: bool,
    data: ModuleDataView<StealthUpdateModuleData>,
    object_id: ObjectID,
    runtime: StealthUpdateRuntime,
    disguise_identity: DisguiseIdentityHandle,
    disguise_reveal_pending: bool,
    disguise_transition_frames: UnsignedInt,
    disguise_halfpoint_reached: Bool,
    transitioning_to_disguise: Bool,
    disguised: Bool,
    xfer_restore_disguise: Bool,
}

impl std::fmt::Debug for StealthController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StealthController")
            .field("object_id", &self.object_id)
            .field("stealth_allowed_frame", &self.runtime.allowed_frame)
            .field("detection_expires_frame", &self.runtime.detection_expires_frame)
            .field("frames_granted", &self.runtime.frames_granted)
            .field("enabled", &self.runtime.enabled)
            .field("pulse_phase_rate", &self.runtime.pulse_phase_rate)
            .field("pulse_phase", &self.runtime.pulse_phase)
            .field("disguise_identity", &*self.disguise_identity.read())
            .field(
                "disguise_transition_frames",
                &self.disguise_transition_frames,
            )
            .field(
                "disguise_halfpoint_reached",
                &self.disguise_halfpoint_reached,
            )
            .field("transitioning_to_disguise", &self.transitioning_to_disguise)
            .field("disguised", &self.disguised)
            .field("xfer_restore_disguise", &self.xfer_restore_disguise)
            .finish()
    }
}

impl StealthController {
    fn new(data: ModuleDataHandle, object_id: ObjectID) -> Self {
        Self::new_at(
            data,
            object_id,
            TheGameLogic::get_frame(),
            crate::system::engine_stores::active_services().client_random_value_real(0.0, PI),
            true,
        )
    }
    fn new_at(
        data: ModuleDataHandle,
        object_id: ObjectID,
        now: u32,
        pulse: f32,
        native_ready: bool,
    ) -> Self {
        let data = ModuleDataView::new(data, |data| {
            data.as_any().downcast_ref::<StealthUpdateModuleData>().expect("incorrect StealthUpdate module data")
        });
        let (stealth_delay, starts_enabled) = {
            let data = data.read();
            (data.tuning.stealth_delay_frames, !data.tuning.disguises_as_team)
        };
        Self {
            owner: None,
            native_ready,
            data,
            object_id,
            runtime: StealthUpdateRuntime {
                allowed_frame: now.saturating_add(stealth_delay),
                enabled: starts_enabled,
                pulse_phase: pulse,
                ..Default::default()
            },
            disguise_identity: Arc::default(),
            disguise_reveal_pending: false,
            disguise_transition_frames: 0,
            disguise_halfpoint_reached: false,
            transitioning_to_disguise: false,
            disguised: false,
            xfer_restore_disguise: false,
        }
    }

    fn try_with_object<F, R>(&self, mut f: F) -> Result<R, StealthUpdateError>
    where
        F: FnMut(&mut Object) -> Result<R, StealthUpdateError>,
    {
        if let Some(owner) = &self.owner {
            let owner = owner
                .upgrade()
                .ok_or_else(|| StealthUpdateError::new("retired StealthUpdate owner"))?;
            let mut owner = owner
                .write()
                .map_err(|_| StealthUpdateError::new("StealthUpdate owner poisoned"))?;
            return f(&mut owner);
        }
        OBJECT_REGISTRY
            .with_object_mut(self.object_id, |guard| f(guard))
            .ok_or_else(|| {
                StealthUpdateError::new(format!(
                    "object {} unavailable for StealthUpdate",
                    self.object_id
                ))
            })?
    }

    fn set_status_flag(
        &self,
        mask: ObjectStatusMaskType,
        set: bool,
    ) -> Result<(), StealthUpdateError> {
        self.try_with_object(|object| {
            object.set_status(mask, set);
            Ok(())
        })
    }

    fn set_drawable_opacity(&self, pulse: Real, explicit: Option<Real>) {
        if let Some(drawable) = OBJECT_REGISTRY
            .with_object(self.object_id, |obj| obj.get_drawable())
            .flatten()
        {
            if let Ok(mut draw) = drawable.write() {
                draw.set_effective_opacity(pulse, explicit);
            }
        }
    }

    pub fn is_disguised(&self) -> bool {
        self.disguise_identity.read().is_some()
    }

    pub(crate) fn disguise_identity_handle(&self) -> DisguiseIdentityHandle {
        Arc::clone(&self.disguise_identity)
    }

    pub fn get_friendly_opacity(&self) -> Real {
        self.data.read().tuning.friendly_opacity_min
    }

    pub fn set_disguise(&mut self, identity: Option<DisguiseIdentity>, frame: UnsignedInt) {
        if let Some(identity) = identity {
            *self.disguise_identity.write() = Some(identity);
            self.disguise_reveal_pending = false;
            self.runtime.enabled = true;
            self.transitioning_to_disguise = true;
            self.disguise_transition_frames = self.data.read().tuning.disguise_transition_frames;
            self.disguise_halfpoint_reached = false;
            let owner = match &self.owner {
                Some(owner) => owner.upgrade(),
                None => TheGameLogic::find_object_by_id(self.object_id)
                    .or_else(|| OBJECT_REGISTRY.get_object(self.object_id)),
            };
            if let Some(owner) = owner {
                if let Ok(owner) = owner.read() {
                    owner.reschedule_installed_update(self.data.handle(), frame.saturating_add(1));
                }
            }
        } else if self.disguised {
            // C++ keeps m_disguised set through the reveal transition and
            // clears it only in the halfpoint visual swap.
            self.begin_disguise_reveal();
        }
    }

    fn begin_disguise_reveal(&mut self) {
        *self.disguise_identity.write() = None;
        self.disguise_reveal_pending = true;
        self.disguise_transition_frames = self.data.read().tuning.disguise_reveal_transition_frames;
        self.transitioning_to_disguise = false;
        self.disguise_halfpoint_reached = false;
    }

    pub fn enemy_detection_eva_event(&self) -> Option<String> {
        self.data.read().enemy_detection_eva_event.clone()
    }

    pub fn own_detection_eva_event(&self) -> Option<String> {
        self.data.read().own_detection_eva_event.clone()
    }

    pub fn mark_as_detected_for(&mut self, num_frames: UnsignedInt) {
        self.apply_detection(num_frames);
    }

    fn apply_detection(&mut self, num_frames: UnsignedInt) {
        let owner_id = self.calc_stealth_owner();
        let (stealth_delay, _, order_idles) = self.stealth_rules_for(owner_id);

        // C++ StealthUpdate.cpp:875-878 calls disguiseAsObject(NULL) whenever
        // a disguise template exists; that call only starts the reveal once
        // the disguise itself is installed (m_disguised).
        if self.is_disguised() {
            self.set_disguise(None, TheGameLogic::get_frame());
        }

        let now = TheGameLogic::get_frame();
        if num_frames == 0 {
            self.runtime.detection_expires_frame = now.saturating_add(stealth_delay);
        } else if self.runtime.detection_expires_frame < now.saturating_add(num_frames) {
            self.runtime.detection_expires_frame = now.saturating_add(num_frames);
        }

        if order_idles {
            self.order_idle_enemies_to_attack();
        }
    }

    fn calc_stealth_owner(&self) -> ObjectID {
        // C++ StealthUpdate.cpp:531-556 — first contained rider when UseRiderStealth.
        if dual_world_registry_unavailable() || !self.data.read().tuning.use_rider_stealth {
            return self.object_id;
        }
        OBJECT_REGISTRY
            .with_object(self.object_id, |guard| {
                let Some(contain) = guard.get_contain() else {
                    return self.object_id;
                };
                contain
                    .lock()
                    .ok()
                    .and_then(|contain_guard| {
                        contain_guard.get_contained_objects().first().copied()
                    })
                    .unwrap_or(self.object_id)
            })
            .unwrap_or(self.object_id)
    }

    fn stealth_rules_for(&self, owner_id: ObjectID) -> (UnsignedInt, u32, bool) {
        let own_rules = || {
            let data = self.data.read();
            (
                data.tuning.stealth_delay_frames,
                data.tuning.forbidden_conditions.bits(),
                data.tuning.order_idle_enemies_to_attack_me_upon_reveal,
            )
        };
        if owner_id == self.object_id {
            return own_rules();
        }
        OBJECT_REGISTRY
            .with_object(owner_id, |owner| {
                owner.get_stealth().and_then(|handle| {
                    handle.lock().ok().map(|guard| {
                        let data = guard.data.read();
                        (
                            data.tuning.stealth_delay_frames,
                            data.tuning.forbidden_conditions.bits(),
                            data.tuning.order_idle_enemies_to_attack_me_upon_reveal,
                        )
                    })
                })
            })
            .flatten()
            .unwrap_or_else(own_rules)
    }

    fn order_idle_enemies_to_attack(&self) {
        // C++ StealthUpdate.cpp:892-910 + setWakeupIfInRange 817-834.
        if dual_world_registry_unavailable() {
            return;
        }
        let Some((self_pos, self_player)) = OBJECT_REGISTRY.with_object(self.object_id, |obj| {
            (*obj.get_position(), obj.get_controlling_player())
        }) else {
            return;
        };
        let Some(self_player) = self_player else {
            return;
        };
        let __player_list_arc = player_list();
        let Ok(list) = __player_list_arc.read() else {
            return;
        };
        for player in list.iter() {
            let is_enemy = match (player.read(), self_player.read()) {
                (Ok(other), Ok(mine)) => other.get_relationship(&mine) == Relationship::Enemies,
                _ => false,
            };
            if !is_enemy {
                continue;
            }
            let _ = player.iterate_objects(|enemy| {
                if let Ok(enemy_guard) = enemy.read() {
                    if enemy_guard.get_ai().is_some() {
                        let vision = enemy_guard.get_vision_range();
                        let delta = *enemy_guard.get_position() - self_pos;
                        if delta.length() <= vision {
                            TheGameLogic::set_wake_frame(enemy_guard.get_id(), UPDATE_SLEEP_NONE);
                        }
                    }
                }
                Ok(())
            });
        }
    }

    /// Apply a temporary stealth grant (simplified parity with C++).
    pub fn receive_grant(
        &mut self,
        grant: Bool,
        frames: UnsignedInt,
        current_frame: UnsignedInt,
    ) -> Result<(), StealthUpdateError> {
        // Wave 283: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        if self.data.read().tuning.disguises_as_team {
            return Ok(());
        }

        if grant {
            self.runtime.grant(current_frame, frames);
            if let Some(object) = TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| OBJECT_REGISTRY.get_object(self.object_id))
            {
                if let Ok(guard) = object.read() {
                    guard.reschedule_installed_update(self.data.handle(), current_frame.saturating_add(1));
                }
            }
            self.set_status_flag(ObjectStatusMaskType::CAN_STEALTH, true)?;
            self.set_status_flag(ObjectStatusMaskType::STEALTHED, true)?;
        } else {
            self.runtime.revoke_grant();
            self.set_status_flag(ObjectStatusMaskType::CAN_STEALTH, false)?;
            self.set_status_flag(ObjectStatusMaskType::STEALTHED, false)?;
            // C++ StealthUpdate.cpp:203-213: markAsDetected is commented out; DETECTED untouched.
            if let Some(drawable) = OBJECT_REGISTRY
                .with_object(self.object_id, |obj_guard| obj_guard.get_drawable())
                .flatten()
            {
                if let Ok(mut draw_guard) = drawable.write() {
                    draw_guard.set_effective_opacity(1.0, None);
                }
            }
        }
        if let Some(rider_id) = OBJECT_REGISTRY
            .with_object(self.object_id, |obj_guard| {
                let contain = obj_guard.get_contain()?;
                let guard = contain.lock().ok()?;
                if !guard.is_rider_change_contain() {
                    return None;
                }
                guard.friend_get_rider()
            })
            .flatten()
        {
            let _ = OBJECT_REGISTRY.with_object_mut(rider_id, |rider_guard| {
                if let Some(stealth) = rider_guard.get_stealth() {
                    if let Ok(mut stealth_guard) = stealth.lock() {
                        let _ = stealth_guard.receive_grant(grant, frames, current_frame);
                    }
                }
            });
        }

        Ok(())
    }

    pub fn allowed_to_stealth(&self, object: &Object) -> bool {
        let status = object.get_status_bits();
        let data = self.data.read();
        status.contains(ObjectStatusMaskType::from_bits_retain(data.tuning.required_status))
            && !status.intersects(ObjectStatusMaskType::from_bits_retain(data.tuning.forbidden_status))
    }

}

/// Module wrapper that binds the controller to the object module system.
pub struct StealthUpdateModule {
    module_name_key: NameKeyType,
    data: ModuleDataView<StealthUpdateModuleData>,
    controller: StealthUpdateHandle,
    object_id: ObjectID,
    next_call_frame_and_phase: UnsignedInt,
}

impl StealthUpdateModule {
    pub fn new(
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
        object_id: ObjectID,
    ) -> Self {
        let controller = Arc::new(Mutex::new(StealthController::new(data.clone(), object_id)));
        let now = TheGameLogic::get_frame();
        let data = ModuleDataView::new(data, |data| {
            data.as_any().downcast_ref::<StealthUpdateModuleData>().expect("incorrect StealthUpdate module data")
        });
        let wake = if data.read().tuning.granted_by_special_power {
            crate::modules::UpdateSleepTime::Forever.to_u32()
        } else {
            now.saturating_add(1)
        };
        Self {
            module_name_key,
            data,
            controller,
            object_id,
            next_call_frame_and_phase: wake,
        }
    }
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.next_call_frame_and_phase
    }

    fn register_with_object(&self) {
        if self
            .controller
            .lock()
            .map(|controller| controller.owner.is_some())
            .unwrap_or(true)
        {
            return;
        }
        // Wave 283: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        let _ = OBJECT_REGISTRY.with_object_mut(self.object_id, |guard| {
            guard.set_stealth_module(self.controller.clone());
        });
    }
}

impl Module for StealthUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        ModuleData::get_module_tag_name_key(&*self.data.read())
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(self.data.handle())
    }

    fn on_object_created(&mut self) {
        self.register_with_object();
        if self.data.read().tuning.innate_stealth {
            if let Ok(guard) = self.controller.lock() {
                let _ = guard.set_status_flag(ObjectStatusMaskType::CAN_STEALTH, true);
            }
        }
    }

    fn get_stealth_disguise_control_interface(
        &mut self,
    ) -> Option<&mut dyn StealthDisguiseControlInterface> {
        Some(self)
    }

    /// C++ `UpdateModule` initial wake frame, reached through the typed
    /// `Module::get_initial_wake_frame()` accessor instead of the former
    /// `as_any().downcast_ref::<Self>()` chain in `initial_update_wake_frame`.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.initial_wake_frame())
    }
}

impl UpdateModuleInterface for StealthUpdateModule {
    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        // C++ StealthUpdate.h:103 — still ticks while DISABLED_HELD.
        DisabledMaskType::HELD
    }
}

impl StealthDisguiseControlInterface for StealthUpdateModule {
    fn set_disguise(&mut self, identity: Option<DisguiseIdentity>, current_frame: u32) {
        if let Ok(mut controller) = self.controller.lock() {
            controller.set_disguise(identity, current_frame);
        }
    }
}

/// Internal stealth error mirroring the legacy failure points.
#[derive(Debug)]
pub struct StealthUpdateError(String);

impl StealthUpdateError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for StealthUpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for StealthUpdateError {}
