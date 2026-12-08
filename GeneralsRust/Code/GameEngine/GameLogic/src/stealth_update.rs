use crate::upgrade::UpgradeTemplatePlayerExt;
use generals_sim::object::stealth_update::StealthUpdateRuntime;
pub use generals_game_domain::stealth::DisguiseIdentity;
use std::any::Any;
use std::sync::{Arc, Mutex, RwLock, Weak};

use crate::common::{
    Bool, CommandSourceType, DisabledMaskType, Int, KindOf, ObjectID, ObjectStatusMaskType,
    ObjectStatusTypes, Real, Relationship, UnsignedInt, FROM_CENTER_2D,
};
use crate::helpers::{
    game_logic_random_value, TheAudio, TheGameLogic,
    ThePartitionManager,
};
use crate::modules::{
    UpdateModuleInterface, UPDATE_SLEEP_NONE,
};
use crate::object::behavior::behavior_module::xfer_update_module_base_state;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::{Object, ObjectScriptStatusBit};
use crate::player::{player_list, PlayerArcExt};
use game_engine::common::thing::stealth_update_data::StealthUpdateModuleData;
use game_engine::common::system::xfer::XferMode;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{
    Module, ModuleData, ModuleDataHandle, ModuleDataView, NameKeyType, StealthDisguiseControlInterface, Thing,
};
use log::trace;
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

const STEALTH_NOT_WHILE_ATTACKING: u32 = 0x00000001;
const STEALTH_NOT_WHILE_MOVING: u32 = 0x00000002;
const STEALTH_NOT_WHILE_USING_ABILITY: u32 = 0x00000004;
const STEALTH_NOT_WHILE_FIRING_PRIMARY: u32 = 0x00000008;
const STEALTH_NOT_WHILE_FIRING_SECONDARY: u32 = 0x00000010;
const STEALTH_NOT_WHILE_FIRING_TERTIARY: u32 = 0x00000020;
const STEALTH_ONLY_WITH_BLACK_MARKET: u32 = 0x00000040;
const STEALTH_NOT_WHILE_TAKING_DAMAGE: u32 = 0x00000080;
const STEALTH_NOT_WHILE_RIDERS_ATTACKING: u32 = 0x00000100;
const STEALTH_NOT_WHILE_FIRING_WEAPON: u32 = STEALTH_NOT_WHILE_FIRING_PRIMARY
    | STEALTH_NOT_WHILE_FIRING_SECONDARY
    | STEALTH_NOT_WHILE_FIRING_TERTIARY;
const NEVER_FRAME: UnsignedInt = u32::MAX;

/// C++ StealthUpdate.cpp:389-392 / leftover `allowed_to_stealth_runtime`.
/// Destalth only when leftover physics velocity exceeds leftover MoveThresholdSpeed.
#[inline]
pub fn leftover_not_while_moving_destalths(
    leftover_velocity_magnitude: Real,
    leftover_move_threshold_speed: Real,
) -> bool {
    leftover_velocity_magnitude > leftover_move_threshold_speed
}

fn play_object_stealth_sound(object_id: ObjectID, stealth_on: bool) {
    let Some((mut event, audio)) = OBJECT_REGISTRY.with_object(object_id, |obj| {
        let event = if stealth_on {
            obj.get_template().get_sound_stealth_on()
        } else {
            obj.get_template().get_sound_stealth_off()
        };
        (event, TheAudio::of_object(obj))
    }) else {
        return;
    };
    event.set_object_id(object_id);
    if let Some(audio) = audio {
        audio.add_audio_event(&event);
    }
}

fn play_per_unit_sound(object_id: ObjectID, sound_name: &str) {
    let Some((mut event, audio)) = OBJECT_REGISTRY
        .with_object(object_id, |obj| {
            obj.get_template()
                .get_per_unit_sound(sound_name)
                .map(|event| (event, TheAudio::of_object(obj)))
        })
        .flatten()
    else {
        return;
    };
    event.set_object_id(object_id);
    if let Some(audio) = audio {
        audio.add_audio_event(&event);
    }
}

fn play_fx_at_object(object_id: ObjectID, fx_name: &str) {
    let Some(pos) = OBJECT_REGISTRY.with_object(object_id, |obj| *obj.get_position()) else {
        return;
    };
    if let Some(fx) = crate::helpers::TheFXListStore::find_fx_list(fx_name) {
        let _ = fx.do_fx_at_position(&pos);
    }
}

fn refresh_radar_for_object(object_id: ObjectID) {
    use game_engine::common::system::radar::{
        get_radar_system, Coord3D as RadarCoord3D, RadarObject, RadarPriorityType,
    };
    let Some(pos) = OBJECT_REGISTRY.with_object(object_id, |obj| *obj.get_position()) else {
        return;
    };
    if let Ok(mut radar) = get_radar_system().write() {
        radar.remove_object(object_id as u32);
        let mut radar_obj = RadarObject::new(object_id as u32);
        radar_obj.world_pos = RadarCoord3D::new(pos.x, pos.y, pos.z);
        radar_obj.priority = RadarPriorityType::Unit;
        radar.add_object(radar_obj);
    }
}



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

    fn current_status(&self) -> Result<ObjectStatusMaskType, StealthUpdateError> {
        // Wave 283: empty dual-world → unavailable.
        if dual_world_registry_unavailable() {
            return Err(StealthUpdateError::new("dual-world registry unavailable"));
        }

        OBJECT_REGISTRY
            .with_object(self.object_id, |guard| guard.get_status_bits())
            .ok_or_else(|| {
                StealthUpdateError::new(format!(
                    "object {} unavailable for status query",
                    self.object_id
                ))
            })
    }

    fn enforce_required_status(&self) -> Result<bool, StealthUpdateError> {
        let status = self.current_status()?;
        let data = self.data.read();
        let has_required = status.contains(ObjectStatusMaskType::from_bits_retain(data.tuning.required_status));
        let forbidden_hit = status.intersects(ObjectStatusMaskType::from_bits_retain(data.tuning.forbidden_status));
        Ok(has_required && !forbidden_hit)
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

    pub fn update_stealth(&mut self, _frame_time: f32) -> Result<(), StealthUpdateError> {
        // Wave 283: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        // C++ StealthUpdate.cpp:572-589 — restore disguise visual after xfer
        // before the enabled check (cannot swap drawables during load).
        if self.xfer_restore_disguise {
            let was_hidden = OBJECT_REGISTRY
                .with_object(self.object_id, |obj| {
                    obj.get_drawable()
                        .and_then(|d| d.read().ok().map(|g| g.is_drawable_effectively_hidden()))
                })
                .flatten()
                .unwrap_or(false);
            self.change_visual_disguise();
            if was_hidden {
                if let Some(drawable) = OBJECT_REGISTRY
                    .with_object(self.object_id, |obj| obj.get_drawable())
                    .flatten()
                {
                    if let Ok(mut draw) = drawable.write() {
                        let _ = draw.set_drawable_hidden(true);
                    }
                }
            }
        }

        if !self.runtime.enabled {
            return Ok(());
        }

        let now = TheGameLogic::get_frame();
        if OBJECT_REGISTRY
            .with_object(self.object_id, |_| ())
            .is_none()
        {
            return Ok(());
        }

        // C++ StealthUpdate.cpp:622-671 — mines stay fully hidden; disguise
        // transition swaps the drawable at halfway; otherwise pulse opacity.
        if self.update_drawable_visuals()? {
            return Ok(());
        }

        // C++ StealthUpdate.cpp:674-693 — reveal-distance detection precedes
        // the temporary-grant countdown and returns before either is reconciled.
        let reveal_too_close = OBJECT_REGISTRY
            .with_object(self.object_id, |obj_guard| {
                self.is_too_close_to_current_target(obj_guard)
            })
            .unwrap_or(false);
        if reveal_too_close {
            self.mark_as_detected();
            return Ok(());
        }

        if self.runtime.frames_granted > 0 {
            let expired = self.runtime.tick_grant();
            let from_player = OBJECT_REGISTRY
                .with_object(self.object_id, |obj_guard| {
                    obj_guard.get_ai().and_then(|ai| {
                        ai.try_lock().ok().map(|guard| {
                            guard.get_last_command_source() == CommandSourceType::FromPlayer
                        })
                    })
                })
                .flatten()
                .unwrap_or(false);
            if from_player || expired {
                let _ = self.receive_grant(false, 0, now);
            }
        }

        let stealth_owner_id = self.calc_stealth_owner();
        let stealth_delay = self.stealth_rules_for(stealth_owner_id).0;

        let (allowed, was_stealthed, was_detected, locally_controlled) = OBJECT_REGISTRY
            .with_object(self.object_id, |obj_guard| {
                let status = obj_guard.get_status_bits();
                (
                    self.allowed_to_stealth_runtime(obj_guard, now, stealth_owner_id),
                    status.contains(ObjectStatusMaskType::STEALTHED),
                    status.contains(ObjectStatusMaskType::DETECTED),
                    obj_guard.is_locally_controlled(),
                )
            })
            .unwrap_or((false, false, false, false));

        if allowed {
            // C++ StealthUpdate.cpp:719-723 — while the re-stealth delay is
            // pending, leave DETECTED and every downstream side effect frozen.
            if self.runtime.allowed_frame > now {
                return Ok(());
            }
            // C++ StealthUpdate.cpp:727-731 — SoundStealthOn when gaining STEALTHED.
            if !was_stealthed {
                play_object_stealth_sound(self.object_id, true);
            }
            self.set_status_flag(ObjectStatusMaskType::STEALTHED, true)?;
        } else {
            self.runtime.allowed_frame = now.saturating_add(stealth_delay);
            // C++ StealthUpdate.cpp:742-746 — destalth still plays SoundStealthOn.
            if was_stealthed {
                play_object_stealth_sound(self.object_id, true);
            }
            self.set_status_flag(ObjectStatusMaskType::STEALTHED, false)?;
            self.hint_detectable_while_unstealthed();
        }

        let detected = self.runtime.detection_expires_frame > now;
        if detected {
            // C++ StealthUpdate.cpp:758-763 — first DETECTED plays SoundStealthOff.
            if !was_detected {
                play_object_stealth_sound(self.object_id, false);
            }
        } else if was_detected && locally_controlled {
            // C++ StealthUpdate.cpp:771-779 — detection clear plays SoundStealthOn if local.
            play_object_stealth_sound(self.object_id, true);
        }
        self.set_status_flag(ObjectStatusMaskType::DETECTED, detected)?;

        Ok(())
    }

    /// C++ StealthUpdate.cpp:407-421 hintDetectableWhileUnstealthed.
    fn hint_detectable_while_unstealthed(&self) {
        let _ = OBJECT_REGISTRY.with_object(self.object_id, |obj| {
            let hints = self.data.read().tuning.hint_detectable_status;
            if hints & obj.get_status_bits().bits() == 0 {
                return;
            }
            if !obj.is_locally_controlled() {
                return;
            }
            if let Some(drawable) = obj.get_drawable() {
                if let Ok(mut draw) = drawable.write() {
                    draw.set_second_material_pass_opacity(1.0);
                }
            }
        });
    }

    /// Returns true if disguise-reveal finished this frame (caller should sleep).
    fn update_drawable_visuals(&mut self) -> Result<bool, StealthUpdateError> {
        let is_mine = OBJECT_REGISTRY
            .with_object(self.object_id, |obj| obj.is_kind_of(KindOf::Mine))
            .unwrap_or(false);

        if is_mine {
            self.set_drawable_opacity(0.0, Some(0.0));
            return Ok(false);
        }

        if self.disguise_transition_frames > 0 {
            self.disguise_transition_frames -= 1;
            let total_frames = if self.transitioning_to_disguise {
                self.data.read().tuning.disguise_transition_frames
            } else {
                self.data.read().tuning.disguise_reveal_transition_frames
            };
            let factor = if total_frames == 0 {
                1.0
            } else {
                1.0 - (self.disguise_transition_frames as f32 / total_frames as f32)
            };
            if factor >= 0.5 && !self.disguise_halfpoint_reached {
                self.change_visual_disguise();
                self.disguise_halfpoint_reached = true;
            }
            let opacity = (1.0 - (factor * 2.0)).abs();
            let override_opacity = if opacity < 1.0 { 0.0 } else { 1.0 };
            self.set_drawable_opacity(opacity, Some(override_opacity));
            if self.disguise_transition_frames == 0 && !self.transitioning_to_disguise {
                self.runtime.enabled = false;
                self.set_status_flag(ObjectStatusMaskType::STEALTHED, false)?;
                self.set_status_flag(ObjectStatusMaskType::DETECTED, false)?;
                return Ok(true);
            }
            return Ok(false);
        }

        let opacity = 0.5 + (self.runtime.pulse_phase.sin() * 0.5);
        self.set_drawable_opacity(opacity, None);
        self.runtime.pulse_phase += self.runtime.pulse_phase_rate;
        Ok(false)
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

    /// C++ StealthUpdate.cpp:960-1097 changeVisualDisguise.
    fn change_visual_disguise(&mut self) {
        if dual_world_registry_unavailable() {
            return;
        }

        let identity = self.disguise_identity.read().clone();
        let applying = identity.is_some();
        let revealing = !applying && self.disguise_reveal_pending;
        if !applying && !revealing {
            self.xfer_restore_disguise = false;
            return;
        }

        let snapshot = OBJECT_REGISTRY.with_object(self.object_id, |obj| {
            let selected = obj
                .get_drawable()
                .and_then(|d| d.read().ok().map(|g| g.is_selected()))
                .unwrap_or(false);
            let flags = obj
                .get_drawable()
                .and_then(|d| d.read().ok().map(|g| g.get_model_conditions()))
                .unwrap_or_default();
            let old_id = obj
                .get_drawable()
                .and_then(|d| d.read().ok().map(|g| g.get_drawable_id()));
            let pos = *obj.get_position();
            let orientation = obj.get_orientation();
            let true_template = obj.get_template().get_name().to_string();
            let own_color = obj.get_indicator_color();
            let own_night = obj.get_night_indicator_color();
            (
                selected,
                flags,
                old_id,
                pos,
                orientation,
                true_template,
                own_color,
                own_night,
            )
        });
        let Some((selected, flags, old_id, pos, orientation, true_template, own_color, own_night)) =
            snapshot
        else {
            self.xfer_restore_disguise = false;
            return;
        };

        let template_name = identity
            .as_ref()
            .map_or(true_template.as_str(), |identity| identity.template_name.as_str());

        if let Some(client) = crate::helpers::TheGameClient::get() {
            if let Some(template) = crate::helpers::TheThingFactory::find_template(template_name) {
                if let Some(old) = old_id {
                    client.destroy_drawable(old);
                }
                let new_id = client.create_drawable(template.as_ref());
                crate::system::game_logic::bind_object_and_drawable(self.object_id, new_id);
                if let Some(drawable) = OBJECT_REGISTRY
                    .with_object(self.object_id, |obj| obj.get_drawable())
                    .flatten()
                {
                    if let Ok(mut draw) = drawable.write() {
                        draw.set_orientation(orientation);
                        draw.set_model_conditions(flags);
                    }
                }
                let _ = OBJECT_REGISTRY.with_object_mut(self.object_id, |obj| {
                    if let Some(physics) = obj.get_physics() {
                        crate::modules::PhysicsBehaviorExt::reset_dynamic_physics(&physics);
                    }
                    let _ = obj.set_position(&pos);
                });

                let night = crate::helpers::TheGlobalData::get()
                    .map(|g| g.get_time_of_day() == crate::common::audio::TimeOfDay::Night)
                    .unwrap_or(false);
                let color = if let Some(identity) = &identity {
                    let disguise_idx = identity.player_index;
                    let __player_list_arc = player_list();
        let local_idx = __player_list_arc.read().ok().and_then(|list| {
                        list.get_local_player().and_then(|local| {
                            local
                                .read()
                                .ok()
                                .map(|local_guard| local_guard.get_player_index())
                        })
                    });
                    let allied_or_inactive = match local_idx {
                        Some(local_idx) => OBJECT_REGISTRY
                            .with_object(self.object_id, |obj| {
                                let Some(owner_idx) = obj.get_controlling_player_id() else {
                                    return false;
                                };
                                crate::player::with_player(owner_idx as i32, |mine| {
                                    crate::player::with_player(local_idx, |client_p| {
                                        if !client_p.is_player_active() {
                                            return true;
                                        }
                                        let Some(team_id) = client_p.get_default_team_id() else {
                                            return false;
                                        };
                                        crate::team::with_team(team_id, |team_guard| {
                                            mine.get_relationship_with_team(team_guard)
                                                == Relationship::Allies
                                        })
                                        .unwrap_or(false)
                                    })
                                    .unwrap_or(false)
                                })
                                .unwrap_or(false)
                            })
                            .unwrap_or(false),
                        None => true,
                    };
                    if allied_or_inactive {
                        if night {
                            own_night
                        } else {
                            own_color
                        }
                    } else {
                        crate::player::with_player(disguise_idx, |g| {
                            if night {
                                g.get_player_night_color()
                            } else {
                                g.get_player_color()
                            }
                        })
                        .unwrap_or(own_color)
                    }
                } else if night {
                    own_night
                } else {
                    own_color
                };
                if let Some(drawable) = OBJECT_REGISTRY
                    .with_object(self.object_id, |obj| obj.get_drawable())
                    .flatten()
                {
                    if let Ok(mut draw) = drawable.write() {
                        draw.set_indicator_color(color);
                    }
                }
                let _ = selected;
            }
        }

        if applying {
            play_per_unit_sound(self.object_id, "DisguiseStarted");
            if let Some(fx_name) = self.data.read().disguise_fx.as_ref() {
                play_fx_at_object(self.object_id, fx_name);
            }
            self.disguised = true;
            let _ = OBJECT_REGISTRY.with_object_mut(self.object_id, |obj| {
                obj.set_status(ObjectStatusMaskType::DISGUISED, true);
                obj.set_model_condition_state(crate::common::ModelConditionFlags::DISGUISED);
                if let Some(player_id) = obj.get_controlling_player_id() {
                    let _ = crate::player::with_player_mut(player_id as i32, |player_guard| {
                        player_guard
                            .get_academy_stats_mut()
                            .record_vehicle_disguised();
                    });
                }
            });
        } else {
            self.disguise_reveal_pending = false;
            let successful_reveal = OBJECT_REGISTRY
                .with_object(self.object_id, |obj| obj.get_current_victim_id().is_some())
                .unwrap_or(false);
            play_per_unit_sound(
                self.object_id,
                if successful_reveal {
                    "DisguiseRevealedSuccess"
                } else {
                    "DisguiseRevealedFailure"
                },
            );
            if let Some(fx_name) = self.data.read().disguise_reveal_fx.as_ref() {
                play_fx_at_object(self.object_id, fx_name);
            }
            self.disguised = false;
            let _ = OBJECT_REGISTRY.with_object_mut(self.object_id, |obj| {
                obj.set_status(ObjectStatusMaskType::DISGUISED, false);
                obj.clear_model_condition_state(crate::common::ModelConditionFlags::DISGUISED);
                obj.force_refresh_sub_object_upgrade_status();
            });
        }

        refresh_radar_for_object(self.object_id);
        self.xfer_restore_disguise = false;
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

    pub fn is_temporary_grant(&self) -> bool {
        self.runtime.frames_granted > 0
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

    fn disguise_xfer_fields(&self) -> (Int, String) {
        let identity = self.disguise_identity.read();
        if let Some(identity) = identity.as_ref() {
            (identity.player_index, identity.template_name.clone())
        } else {
            (if self.disguise_reveal_pending { 0 } else { -1 }, String::new())
        }
    }

    /// Get the stealth level mask (StealthForbiddenConditions bitmask)
    pub fn get_stealth_level(&self) -> UnsignedInt {
        self.data.read().tuning.forbidden_conditions.bits()
    }

    pub fn get_stealth_delay(&self) -> UnsignedInt {
        self.data.read().tuning.stealth_delay_frames
    }

    pub fn is_granted_by_special_power(&self) -> bool {
        self.data.read().tuning.granted_by_special_power
    }

    pub fn get_order_idle_enemies_to_attack_me_upon_reveal(&self) -> bool {
        self.data.read().tuning.order_idle_enemies_to_attack_me_upon_reveal
    }

    pub fn enemy_detection_eva_event(&self) -> Option<String> {
        self.data.read().enemy_detection_eva_event.clone()
    }

    pub fn own_detection_eva_event(&self) -> Option<String> {
        self.data.read().own_detection_eva_event.clone()
    }

    pub fn begin_stealth(&mut self) -> Result<(), StealthUpdateError> {
        if !self.enforce_required_status()? {
            return Err(StealthUpdateError::new(
                "stealth prerequisites not satisfied",
            ));
        }

        self.runtime.enabled = true;
        self.runtime.allowed_frame = TheGameLogic::get_frame();
        self.set_status_flag(ObjectStatusMaskType::CAN_STEALTH, true)?;
        self.set_status_flag(ObjectStatusMaskType::STEALTHED, true)?;
        trace!(
            "Object {} entered stealth (delay {} frames)",
            self.object_id,
            self.data.read().tuning.stealth_delay_frames
        );
        Ok(())
    }

    pub fn end_stealth(&mut self) -> Result<(), StealthUpdateError> {
        self.set_status_flag(ObjectStatusMaskType::STEALTHED, false)?;
        self.set_status_flag(ObjectStatusMaskType::DETECTED, false)?;
        Ok(())
    }

    pub fn mark_as_detected(&mut self) {
        self.apply_detection(0);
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

    fn allowed_to_stealth_runtime(
        &mut self,
        object: &Object,
        current_frame: UnsignedInt,
        stealth_owner_id: ObjectID,
    ) -> bool {
        // Wave 283: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        let flags = self.stealth_rules_for(stealth_owner_id).1;
        let status = object.get_status_bits();

        // C++ StealthUpdate.cpp:253-266 — pack stealth: if any slave is visible,
        // reveal everyone and refuse cloak.
        if object.is_kind_of(KindOf::SpawnsAreTheWeapons) {
            let mut all_stealthed = true;
            let _ = object.with_spawn_behavior_full_interface(|spawn| {
                if !spawn.are_all_slaves_stealthed() {
                    let _ = spawn.reveal_slaves();
                    all_stealthed = false;
                }
            });
            if !all_stealthed {
                return false;
            }
        }

        if (flags & STEALTH_NOT_WHILE_ATTACKING) != 0
            && status.contains(ObjectStatusMaskType::IS_FIRING_WEAPON)
        {
            return false;
        }

        if (flags & STEALTH_NOT_WHILE_USING_ABILITY) != 0
            && status.contains(ObjectStatusMaskType::IS_USING_ABILITY)
        {
            return false;
        }

        if (flags & STEALTH_ONLY_WITH_BLACK_MARKET) != 0
            && self.runtime.next_black_market_check_frame < current_frame
        {
            // C++ StealthUpdate.cpp:283 advances the prior schedule rather
            // than re-anchoring the cadence at the current frame.
            self.runtime.next_black_market_check_frame = self
                .runtime
                .next_black_market_check_frame
                .wrapping_add(self.data.read().tuning.black_market_check_frames)
                .wrapping_add(game_logic_random_value(0, 10));

            if !self.check_black_market_available(object) {
                return false;
            }
        }

        // C++ StealthUpdate.cpp:294 — CAN_STEALTH is tested on the stealth owner (rider).
        let can_stealth = if stealth_owner_id == self.object_id {
            status.contains(ObjectStatusMaskType::CAN_STEALTH)
        } else {
            OBJECT_REGISTRY
                .with_object(stealth_owner_id, |owner| {
                    owner
                        .get_status_bits()
                        .contains(ObjectStatusMaskType::CAN_STEALTH)
                })
                .unwrap_or(false)
        };
        if !can_stealth {
            return false;
        }

        if (flags & STEALTH_NOT_WHILE_TAKING_DAMAGE) != 0 {
            if let Some(body) = object.get_body_module() {
                if let Ok(body_guard) = body.lock() {
                    let last_damage = body_guard.get_last_damage_timestamp();
                    if last_damage != NEVER_FRAME && last_damage >= current_frame.saturating_sub(1)
                    {
                        if let Some(info) = body_guard.get_last_damage_info() {
                            if info.input.damage_type != crate::damage::DamageType::Healing {
                                return false;
                            }
                        } else {
                            return false;
                        }
                    }
                }
            }
        }

        {
            let data = self.data.read();
            let required = ObjectStatusMaskType::from_bits_retain(data.tuning.required_status);
            if !status.contains(required) {
                return false;
            }
            if status.intersects(ObjectStatusMaskType::from_bits_retain(data.tuning.forbidden_status)) {
                return false;
            }
        }

        if (flags & STEALTH_NOT_WHILE_FIRING_WEAPON) != 0
            && status.contains(ObjectStatusMaskType::IS_FIRING_WEAPON)
        {
            if (flags & STEALTH_NOT_WHILE_FIRING_WEAPON) == STEALTH_NOT_WHILE_FIRING_WEAPON {
                return false;
            }
            let last_frame = current_frame.saturating_sub(1);
            if (flags & STEALTH_NOT_WHILE_FIRING_PRIMARY) != 0 {
                if object
                    .get_weapon_in_weapon_slot(crate::weapon::WeaponSlotType::Primary)
                    .map(|weapon| weapon.get_last_shot_frame() >= last_frame)
                    .unwrap_or(false)
                {
                    return false;
                }
            }
            if (flags & STEALTH_NOT_WHILE_FIRING_SECONDARY) != 0 {
                if object
                    .get_weapon_in_weapon_slot(crate::weapon::WeaponSlotType::Secondary)
                    .map(|weapon| weapon.get_last_shot_frame() >= last_frame)
                    .unwrap_or(false)
                {
                    return false;
                }
            }
            if (flags & STEALTH_NOT_WHILE_FIRING_TERTIARY) != 0 {
                if object
                    .get_weapon_in_weapon_slot(crate::weapon::WeaponSlotType::Tertiary)
                    .map(|weapon| weapon.get_last_shot_frame() >= last_frame)
                    .unwrap_or(false)
                {
                    return false;
                }
            }
        }

        if let Some(container_id) = object.get_container_id() {
            let not_garrisonable = crate::object::registry::OBJECT_REGISTRY
                .with_object(container_id, |container_guard| {
                    let Some(contain) = container_guard.get_contain() else {
                        return false;
                    };
                    contain
                        .lock()
                        .ok()
                        .map(|contain_guard| !contain_guard.is_garrisonable())
                        .unwrap_or(false)
                })
                .unwrap_or(false);
            if not_garrisonable {
                return false;
            }
        }

        if (flags & STEALTH_NOT_WHILE_RIDERS_ATTACKING) != 0 {
            if let Some(contain) = object.get_contain() {
                if let Ok(contain_guard) = contain.lock() {
                    if contain_guard.is_passenger_allowed_to_fire(None) {
                        for rider_id in contain_guard.get_contained_objects().iter() {
                            let Some(attacking) =
                                OBJECT_REGISTRY.with_object(*rider_id, |rider_guard| {
                                    rider_guard
                                        .get_status_bits()
                                        .contains(ObjectStatusMaskType::IS_ATTACKING)
                                })
                            else {
                                continue;
                            };
                            if attacking {
                                return false;
                            }
                        }
                    }
                }
            }
        }

        if (flags & STEALTH_NOT_WHILE_MOVING) != 0 {
            if let Some(physics) = object.get_physics() {
                if let Ok(physics_guard) = physics.access() {
                    if leftover_not_while_moving_destalths(
                        physics_guard.get_velocity().length(),
                        self.data.read().tuning.move_threshold_speed,
                    ) {
                        return false;
                    }
                }
            }
        }

        if object.test_script_status_bit(ObjectScriptStatusBit::ScriptUnstealthed) {
            return false;
        }

        true
    }

    fn is_too_close_to_current_target(&self, object: &Object) -> bool {
        // Wave 283: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        if self.data.read().tuning.reveal_distance_from_target <= 0.0 {
            return false;
        }
        let Some(victim_id) = object.get_current_victim_id() else {
            return false;
        };
        let reveal_dist = self.data.read().tuning.reveal_distance_from_target;
        let Some(dist_sq) =
            crate::object::registry::OBJECT_REGISTRY.with_object(victim_id, |victim_guard| {
                ThePartitionManager::get_distance_squared(object, victim_guard, FROM_CENTER_2D)
            })
        else {
            return false;
        };
        dist_sq <= reveal_dist * reveal_dist
    }

    fn check_black_market_available(&self, owner: &Object) -> bool {
        // Wave 283: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        owner
            .with_controlling_player(|player_guard| {
                let mut has_black_market = false;
                let _ = player_guard.iterate_object_ids(|object_id| {
                    if has_black_market {
                        return Ok(());
                    }

                    let object_arc =
                        match crate::helpers::TheGameLogic::find_object_by_id(object_id).or_else(
                            || crate::object::registry::OBJECT_REGISTRY.get_object(object_id),
                        ) {
                            Some(a) => a,
                            None => return Ok(()),
                        };
                    let Ok(object_guard) = object_arc.read() else {
                        return Ok(());
                    };

                    if object_guard.is_effectively_dead() {
                        return Ok(());
                    }
                    let status = object_guard.get_status_bits();
                    if status.contains(ObjectStatusMaskType::UNDER_CONSTRUCTION)
                        || status.contains(ObjectStatusMaskType::SOLD)
                    {
                        return Ok(());
                    }

                    // C++ StealthUpdate.cpp:157-175 isBlackMarket — KindOf, not name.
                    if object_guard.is_kind_of(KindOf::FsBlackMarket) {
                        has_black_market = true;
                    }

                    Ok(())
                });
                has_black_market
            })
            .unwrap_or(false)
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

impl Snapshotable for StealthUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 2;
        xfer.xfer_version(&mut version, 2)
            .map_err(|e| e.to_string())?;
        let mut next_call_frame_and_phase = self.next_call_frame_and_phase;
        xfer_update_module_base_state(xfer, &mut next_call_frame_and_phase)?;

        let controller = self
            .controller
            .lock()
            .map_err(|_| "StealthUpdateModule: controller lock poisoned".to_string())?;

        let mut stealth_allowed_frame = controller.runtime.allowed_frame;
        xfer.xfer_unsigned_int(&mut stealth_allowed_frame)
            .map_err(|e| e.to_string())?;
        let mut detection_expires_frame = controller.runtime.detection_expires_frame;
        xfer.xfer_unsigned_int(&mut detection_expires_frame)
            .map_err(|e| e.to_string())?;
        let mut enabled = controller.runtime.enabled;
        xfer.xfer_bool(&mut enabled).map_err(|e| e.to_string())?;
        let mut pulse_phase_rate = controller.runtime.pulse_phase_rate;
        xfer.xfer_real(&mut pulse_phase_rate)
            .map_err(|e| e.to_string())?;
        let mut pulse_phase = controller.runtime.pulse_phase;
        xfer.xfer_real(&mut pulse_phase)
            .map_err(|e| e.to_string())?;
        let (mut player_index, mut template_name) = controller.disguise_xfer_fields();
        xfer.xfer_int(&mut player_index).map_err(|e| e.to_string())?;
        xfer.xfer_ascii_string(&mut template_name).map_err(|e| e.to_string())?;
        let mut disguise_transition_frames = controller.disguise_transition_frames;
        xfer.xfer_unsigned_int(&mut disguise_transition_frames)
            .map_err(|e| e.to_string())?;
        let mut disguise_halfpoint_reached = controller.disguise_halfpoint_reached;
        xfer.xfer_bool(&mut disguise_halfpoint_reached)
            .map_err(|e| e.to_string())?;
        let mut transitioning_to_disguise = controller.transitioning_to_disguise;
        xfer.xfer_bool(&mut transitioning_to_disguise)
            .map_err(|e| e.to_string())?;
        let mut disguised = controller.disguised;
        xfer.xfer_bool(&mut disguised).map_err(|e| e.to_string())?;
        if version >= 2 {
            let mut frames_granted = controller.runtime.frames_granted;
            xfer.xfer_unsigned_int(&mut frames_granted)
                .map_err(|e| e.to_string())?;
        }

        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let current_version: u8 = 2;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)
            .map_err(|e| e.to_string())?;

        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;

        let mut controller = self
            .controller
            .lock()
            .map_err(|_| "StealthUpdateModule: controller lock poisoned".to_string())?;

        xfer.xfer_unsigned_int(&mut controller.runtime.allowed_frame)
            .map_err(|e| e.to_string())?;
        xfer.xfer_unsigned_int(&mut controller.runtime.detection_expires_frame)
            .map_err(|e| e.to_string())?;
        xfer.xfer_bool(&mut controller.runtime.enabled)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut controller.runtime.pulse_phase_rate)
            .map_err(|e| e.to_string())?;
        xfer.xfer_real(&mut controller.runtime.pulse_phase)
            .map_err(|e| e.to_string())?;
        let (mut player_index, mut template_name) = controller.disguise_xfer_fields();
        xfer.xfer_int(&mut player_index).map_err(|e| e.to_string())?;
        xfer.xfer_ascii_string(&mut template_name).map_err(|e| e.to_string())?;
        if xfer.get_xfer_mode() == XferMode::Load {
            controller.disguise_reveal_pending = template_name.is_empty() && player_index != -1;
            *controller.disguise_identity.write() = (!template_name.is_empty()).then_some(
                DisguiseIdentity { template_name, player_index },
            );
        }
        xfer.xfer_unsigned_int(&mut controller.disguise_transition_frames)
            .map_err(|e| e.to_string())?;
        xfer.xfer_bool(&mut controller.disguise_halfpoint_reached)
            .map_err(|e| e.to_string())?;
        xfer.xfer_bool(&mut controller.transitioning_to_disguise)
            .map_err(|e| e.to_string())?;
        xfer.xfer_bool(&mut controller.disguised)
            .map_err(|e| e.to_string())?;
        if version >= 2 {
            xfer.xfer_unsigned_int(&mut controller.runtime.frames_granted)
                .map_err(|e| e.to_string())?;
        }
        if xfer.get_xfer_mode() == XferMode::Load {
            controller.native_ready = true;
        }

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        let mut controller = self
            .controller
            .lock()
            .map_err(|_| "StealthUpdateModule: controller lock poisoned".to_string())?;
        // C++ StealthUpdate::loadPostProcess: if (isDisguised()) where
        // isDisguised() is m_disguiseAsTemplate != NULL, not m_disguised.
        if controller.is_disguised() {
            controller.xfer_restore_disguise = true;
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::system::snapshot::Snapshotable;
    use game_engine::common::system::xfer::{XferBlockSize, XferStatus};
    use std::sync::RwLock;

    #[derive(Debug, Default)]
    struct RiderFireContain {
        riders: Vec<ObjectID>,
        passenger_fire: bool,
    }

    impl crate::modules::ContainModuleInterface for RiderFireContain {
        fn can_contain(&self, object_id: ObjectID) -> bool {
            self.riders.contains(&object_id)
        }

        fn contain_object(&mut self, object_id: ObjectID) -> Result<(), String> {
            self.riders.push(object_id);
            Ok(())
        }

        fn release_object(&mut self, object_id: ObjectID) -> Result<(), String> {
            self.riders.retain(|id| *id != object_id);
            Ok(())
        }

        fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectID]> {
            std::borrow::Cow::Borrowed(&self.riders)
        }

        fn get_contained_count(&self) -> usize {
            self.riders.len()
        }

        fn get_max_capacity(&self) -> usize {
            usize::MAX
        }

        fn is_passenger_allowed_to_fire(&self, _id: Option<ObjectID>) -> bool {
            self.passenger_fire
        }
    }

    fn objectless_unit_ai() -> crate::object::unit::UnitAIUpdate {
        crate::object::unit::UnitAIUpdate::new(
            crate::common::INVALID_ID,
            None,
            None,
            None,
            None,
            None,
            #[cfg(feature = "allow_surrender")]
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
    }

    struct MemoryXfer {
        mode: XferMode,
        buffer: Vec<u8>,
        position: usize,
        identifier: String,
    }

    impl MemoryXfer {
        fn save() -> Self {
            Self {
                mode: XferMode::Save,
                buffer: Vec::new(),
                position: 0,
                identifier: String::new(),
            }
        }

        fn load(buffer: Vec<u8>) -> Self {
            Self {
                mode: XferMode::Load,
                buffer,
                position: 0,
                identifier: String::new(),
            }
        }
    }

    impl Xfer for MemoryXfer {
        fn get_xfer_mode(&self) -> XferMode {
            self.mode
        }

        fn get_identifier(&self) -> &str {
            &self.identifier
        }

        fn set_options(&mut self, _options: u32) {}

        fn clear_options(&mut self, _options: u32) {}

        fn get_options(&self) -> u32 {
            0
        }

        fn open(&mut self, identifier: &str) -> Result<(), XferStatus> {
            self.identifier = identifier.to_string();
            Ok(())
        }

        fn close(&mut self) -> Result<(), XferStatus> {
            Ok(())
        }

        fn begin_block(&mut self) -> Result<XferBlockSize, XferStatus> {
            Ok(0)
        }

        fn end_block(&mut self) -> Result<(), XferStatus> {
            Ok(())
        }

        fn skip(&mut self, data_size: i32) -> Result<(), XferStatus> {
            self.position = self.position.saturating_add(data_size.max(0) as usize);
            Ok(())
        }

        fn xfer_snapshot(&mut self, _snapshot: &mut dyn Snapshotable) -> Result<(), XferStatus> {
            Ok(())
        }

        fn xfer_ascii_string(&mut self, ascii_string_data: &mut String) -> std::io::Result<()> {
            match self.mode {
                XferMode::Save | XferMode::Crc => {
                    let bytes = ascii_string_data.as_bytes();
                    if bytes.len() > u8::MAX as usize {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            "ASCII string too long",
                        ));
                    }
                    let mut len = bytes.len() as u8;
                    self.xfer_unsigned_byte(&mut len)?;
                    self.buffer.extend_from_slice(bytes);
                    Ok(())
                }
                XferMode::Load => {
                    let mut len = 0u8;
                    self.xfer_unsigned_byte(&mut len)?;
                    let end = self.position.saturating_add(len as usize);
                    if end > self.buffer.len() {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::UnexpectedEof,
                            "ASCII string beyond buffer",
                        ));
                    }
                    let bytes = &self.buffer[self.position..end];
                    *ascii_string_data = String::from_utf8(bytes.to_vec()).map_err(|_| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid UTF-8")
                    })?;
                    self.position = end;
                    Ok(())
                }
                _ => Ok(()),
            }
        }

        fn xfer_unicode_string(&mut self, unicode_string_data: &mut String) -> std::io::Result<()> {
            self.xfer_ascii_string(unicode_string_data)
        }

        fn xfer_implementation(&mut self, data: &mut [u8]) -> std::io::Result<()> {
            match self.mode {
                XferMode::Save | XferMode::Crc => {
                    self.buffer.extend_from_slice(data);
                    Ok(())
                }
                XferMode::Load => {
                    let end = self.position.saturating_add(data.len());
                    if end > self.buffer.len() {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::UnexpectedEof,
                            "xfer beyond buffer",
                        ));
                    }
                    data.copy_from_slice(&self.buffer[self.position..end]);
                    self.position = end;
                    Ok(())
                }
                _ => Ok(()),
            }
        }

        fn xfer_readonly(&mut self, data: &[u8]) -> std::io::Result<()> {
            match self.mode {
                XferMode::Save | XferMode::Crc => {
                    self.buffer.extend_from_slice(data);
                    Ok(())
                }
                XferMode::Load => Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "cannot load into readonly data",
                )),
                _ => Ok(()),
            }
        }
    }

    #[test]
    fn duration_fields_parse_ini_milliseconds_to_logic_frames() {
        let mut data = StealthUpdateModuleData::default();

        game_engine::common::ini::INI::new()
            .with_inline_source(
                "StealthDelay = 1000\nPulseFrequency = 1000\nDisguiseTransitionTime = 1000\nDisguiseRevealTransitionTime = 1000\nBlackMarketCheckDelay = 500\nEnd",
                |ini| data.parse_from_ini(ini),
            )
            .unwrap();

        assert_eq!(data.tuning.stealth_delay_frames, 30);
        assert_eq!(data.tuning.pulse_frames, 30);
        assert_eq!(data.tuning.disguise_transition_frames, 30);
        assert_eq!(data.tuning.disguise_reveal_transition_frames, 30);
        assert_eq!(data.tuning.black_market_check_frames, 15);
    }

    #[test]
    fn parses_status_tokens() {
        let mut data = StealthUpdateModuleData::default();
        data.set_hint_detectable_states_from_tokens(&["STEALTHED", "DETECTED"])
            .expect("hint detectable");
        data.set_required_status_from_tokens(&["+CAN_STEALTH"])
            .expect("required");
        data.set_forbidden_status_from_tokens(&["MASKED"])
            .expect("forbidden");

        assert!(ObjectStatusMaskType::from_bits_retain(data.tuning.hint_detectable_status)
            .contains(ObjectStatusMaskType::STEALTHED));
        assert!(ObjectStatusMaskType::from_bits_retain(data.tuning.hint_detectable_status)
            .contains(ObjectStatusMaskType::DETECTED));
        assert!(ObjectStatusMaskType::from_bits_retain(data.tuning.required_status)
            .contains(ObjectStatusMaskType::CAN_STEALTH));
        assert!(ObjectStatusMaskType::from_bits_retain(data.tuning.forbidden_status)
            .contains(ObjectStatusMaskType::MASKED));
    }

    #[test]
    fn begin_and_end_stealth_sets_status_flags() {
        let object_id: ObjectID = 4242;
        let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
        OBJECT_REGISTRY.register_object(object_id, &object);

        {
            let mut guard = object.write().unwrap();
            guard.set_status(ObjectStatusMaskType::CAN_STEALTH, true);
        }

        let mut data = StealthUpdateModuleData::default();
        data.set_required_status_from_tokens(&["CAN_STEALTH"])
            .unwrap();
        let data = ModuleDataHandle::new(data);
        let controller = Arc::new(Mutex::new(StealthController::new(data.clone(), object_id)));

        {
            let mut guard = controller.lock().unwrap();
            guard.begin_stealth().expect("begin stealth");
        }

        {
            let guard = object.read().unwrap();
            assert!(guard
                .get_status_bits()
                .contains(ObjectStatusMaskType::STEALTHED));
        }

        {
            let mut guard = controller.lock().unwrap();
            guard.mark_as_detected();
            guard.end_stealth().expect("end stealth");
        }

        {
            let guard = object.read().unwrap();
            assert!(!guard
                .get_status_bits()
                .contains(ObjectStatusMaskType::STEALTHED));
        }

        OBJECT_REGISTRY.unregister_object(object_id);
    }

    #[test]
    fn receive_grant_false_keeps_detected_like_cpp() {
        // C++ StealthUpdate.cpp:203-213: off-branch clears only CAN_STEALTH|STEALTHED;
        // markAsDetected is commented out, DETECTED is left untouched. [hq-2qedt.51]
        let services = crate::system::engine_stores::new_world_services();
        crate::system::engine_stores::with_world_services(&services, || {
            let object_id: ObjectID = 4251;
            let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
            OBJECT_REGISTRY.register_object(object_id, &object);
            let data = ModuleDataHandle::new(StealthUpdateModuleData::default());
            let mut controller = StealthController::new(data, object_id);
            controller.receive_grant(true, 30, 1).expect("grant on");
            object.write().unwrap().set_status(ObjectStatusMaskType::DETECTED, true);
            controller.receive_grant(false, 0, 2).expect("grant off");
            {
                let bits = object.read().unwrap().get_status_bits();
                assert!(!bits.contains(ObjectStatusMaskType::CAN_STEALTH));
                assert!(!bits.contains(ObjectStatusMaskType::STEALTHED));
                assert!(bits.contains(ObjectStatusMaskType::DETECTED));
            }
            assert_eq!(controller.runtime.frames_granted, 0);
            assert_eq!(controller.runtime.allowed_frame, NEVER_FRAME);
            OBJECT_REGISTRY.unregister_object(object_id);
            // Object drop tail needs a full AI runtime; this unit test only pins status bits.
            std::mem::forget(object);
        });
    }

    #[test]
    fn mark_as_detected_for_extends_detection_without_shortening() {
        let object_id: ObjectID = 4243;
        let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
        OBJECT_REGISTRY.register_object(object_id, &object);

        let mut data = StealthUpdateModuleData::default();
        data.tuning.stealth_delay_frames = 3;
        let data = ModuleDataHandle::new(data);
        let mut controller = StealthController::new(data, object_id);
        let now = TheGameLogic::get_frame();

        controller.mark_as_detected_for(11);
        assert_eq!(controller.runtime.detection_expires_frame, now.saturating_add(11));

        controller.mark_as_detected_for(5);
        assert_eq!(controller.runtime.detection_expires_frame, now.saturating_add(11));

        controller.mark_as_detected_for(0);
        assert_eq!(controller.runtime.detection_expires_frame, now.saturating_add(3));

        OBJECT_REGISTRY.unregister_object(object_id);
    }

    #[test]
    fn detection_does_not_cloak_a_visible_object() {
        let object_id: ObjectID = 4252;
        let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
        OBJECT_REGISTRY.register_object(object_id, &object);
        let data = ModuleDataHandle::new(StealthUpdateModuleData::default());
        let module = Arc::new(Mutex::new(StealthController::new(data, object_id)));
        object
            .write()
            .unwrap()
            .set_stealth_module(Arc::clone(&module));

        module.lock().unwrap().mark_as_detected_for(11);
        let (detected, cloaked) = {
            let object = object.read().unwrap();
            (
                object.get_status_bits().contains(ObjectStatusMaskType::DETECTED),
                object.is_stealthed(),
            )
        };
        let deadline = module.lock().unwrap().runtime.detection_expires_frame;
        OBJECT_REGISTRY.unregister_object(object_id);

        // C++ markAsDetected only extends the detection deadline; the next
        // StealthUpdate tick reconciles OBJECT_STATUS_DETECTED.
        assert!(!detected);
        assert!(deadline > 0);
        assert!(!cloaked);
    }

    #[test]
    fn reveal_distance_precedes_temporary_grant_countdown() {
        use crate::modules::AIUpdateInterface as _;

        let object_id: ObjectID = 4310;
        let victim_id: ObjectID = 4311;
        let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
        let victim = Arc::new(RwLock::new(Object::new_test(victim_id, 100.0)));
        OBJECT_REGISTRY.register_object(object_id, &object);
        OBJECT_REGISTRY.register_object(victim_id, &victim);

        let ai = Arc::new(Mutex::new(objectless_unit_ai()));
        ai.lock().unwrap().set_current_victim(Some(victim_id));
        object
            .write()
            .unwrap()
            .set_ai_update_interface(Some(ai.clone()));
        object
            .write()
            .unwrap()
            .set_status(ObjectStatusMaskType::STEALTHED, true);

        let mut data = StealthUpdateModuleData::default();
        data.tuning.stealth_delay_frames = 30;
        data.tuning.reveal_distance_from_target = 100.0;
        let mut controller = StealthController::new(ModuleDataHandle::new(data), object_id);
        controller.runtime.frames_granted = 1;

        let now = TheGameLogic::get_frame();
        controller.update_stealth(0.0).expect("reveal update");
        {
            let object = object.read().unwrap();
            assert_eq!(
                controller.runtime.frames_granted, 1,
                "C++ StealthUpdate.cpp:674-715 reveals and returns before m_framesGranted--"
            );
            assert!(object.get_status_bits().contains(ObjectStatusMaskType::STEALTHED));
            assert!(!object.get_status_bits().contains(ObjectStatusMaskType::DETECTED));
        }
        assert_eq!(
            controller.runtime.detection_expires_frame,
            now.saturating_add(30)
        );

        ai.lock().unwrap().set_current_victim(None);
        controller.update_stealth(0.0).expect("grant countdown update");
        {
            let object = object.read().unwrap();
            assert_eq!(controller.runtime.frames_granted, 0);
            assert!(!object.get_status_bits().contains(ObjectStatusMaskType::STEALTHED));
            assert!(
                object.get_status_bits().contains(ObjectStatusMaskType::DETECTED),
                "the armed expiry is reconciled after the grant countdown"
            );
        }

        OBJECT_REGISTRY.unregister_object(object_id);
        OBJECT_REGISTRY.unregister_object(victim_id);
    }

    #[test]
    fn riders_attacking_ignores_firing_weapon_without_attacking_status() {
        let object_id: ObjectID = 4312;
        let rider_id: ObjectID = 4313;
        let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
        let rider = Arc::new(RwLock::new(Object::new_test(rider_id, 100.0)));
        OBJECT_REGISTRY.register_object(object_id, &object);
        OBJECT_REGISTRY.register_object(rider_id, &rider);

        let contain: Arc<Mutex<dyn crate::modules::ContainModuleInterface>> =
            Arc::new(Mutex::new(RiderFireContain {
                riders: vec![rider_id],
                passenger_fire: true,
            }));
        {
            let mut object_guard = object.write().unwrap();
            object_guard.set_contain(Some(contain));
            object_guard.set_status(ObjectStatusMaskType::CAN_STEALTH, true);
        }

        let mut data = StealthUpdateModuleData::default();
        data.tuning.forbidden_conditions =
            generals_game_domain::stealth::StealthForbiddenConditions::RIDERS_ATTACKING;
        let mut controller = StealthController::new(ModuleDataHandle::new(data), object_id);

        {
            let object = object.read().unwrap();
            assert!(controller.allowed_to_stealth_runtime(&object, 10, object_id));
        }

        rider
            .write()
            .unwrap()
            .set_status(ObjectStatusMaskType::IS_FIRING_WEAPON, true);
        {
            let object = object.read().unwrap();
            assert!(
                controller.allowed_to_stealth_runtime(&object, 10, object_id),
                "C++ OpenContain.cpp:1528-1546 tests only OBJECT_STATUS_IS_ATTACKING"
            );
        }

        rider
            .write()
            .unwrap()
            .set_status(ObjectStatusMaskType::IS_ATTACKING, true);
        {
            let object = object.read().unwrap();
            assert!(!controller.allowed_to_stealth_runtime(&object, 10, object_id));
        }

        OBJECT_REGISTRY.unregister_object(object_id);
        OBJECT_REGISTRY.unregister_object(rider_id);
    }

    #[test]
    fn staged_module_and_controller_share_definition() {
        let data = ModuleDataHandle::new(StealthUpdateModuleData::default());
        let module = StealthUpdateModule::new_staged(7, data.clone(), 4244);
        assert!(ModuleDataHandle::ptr_eq(&data, module.data.handle()));
        let controller = module.controller.lock().unwrap();
        assert!(ModuleDataHandle::ptr_eq(&data, controller.data.handle()));
        data.write().set_module_tag_name_key(73);
        assert_eq!(module.get_module_tag_name_key(), 73);
        assert_eq!(ModuleData::get_module_tag_name_key(&*controller.data.read()), 73);
    }

    #[test]
    fn stealth_update_module_xfer_round_trips_disguise_state() {
        let data = ModuleDataHandle::new(StealthUpdateModuleData::default());
        let mut saved = StealthUpdateModule::new(7, data.clone(), 4244);
        saved.next_call_frame_and_phase = 0x5511;

        {
            let mut controller = saved.controller.lock().unwrap();
            controller.runtime.allowed_frame = 101;
            controller.runtime.detection_expires_frame = 202;
            controller.runtime.next_black_market_check_frame = 303;
            controller.runtime.enabled = false;
            controller.runtime.pulse_phase_rate = 0.37;
            controller.runtime.pulse_phase = 1.25;
            *controller.disguise_identity.write() = Some(DisguiseIdentity {
                template_name: "ChinaVehicleTroopCrawler".into(),
                player_index: 3,
            });
            controller.disguise_transition_frames = 17;
            controller.disguise_halfpoint_reached = true;
            controller.transitioning_to_disguise = true;
            controller.disguised = true;
            controller.runtime.frames_granted = 44;
        }

        let mut save_xfer = MemoryXfer::save();
        saved.xfer(&mut save_xfer).expect("save xfer");

        let mut loaded = StealthUpdateModule::new(8, data, 5252);
        let mut load_xfer = MemoryXfer::load(save_xfer.buffer);
        loaded.xfer(&mut load_xfer).expect("load xfer");
        loaded.load_post_process().expect("load post process");

        assert_eq!(loaded.object_id, 5252);
        assert_eq!(loaded.next_call_frame_and_phase, 0x5511);

        let controller = loaded.controller.lock().unwrap();
        assert_eq!(controller.runtime.allowed_frame, 101);
        assert_eq!(controller.runtime.detection_expires_frame, 202);
        assert_eq!(controller.runtime.next_black_market_check_frame, 0);
        assert!(!controller.runtime.enabled);
        assert_eq!(controller.runtime.pulse_phase_rate, 0.37);
        assert_eq!(controller.runtime.pulse_phase, 1.25);
        assert_eq!(
            *controller.disguise_identity.read(),
            Some(DisguiseIdentity {
                template_name: "ChinaVehicleTroopCrawler".into(),
                player_index: 3,
            })
        );
        assert_eq!(controller.disguise_transition_frames, 17);
        assert!(controller.disguise_halfpoint_reached);
        assert!(controller.transitioning_to_disguise);
        assert!(controller.disguised);
        assert_eq!(controller.runtime.frames_granted, 44);
        assert!(controller.xfer_restore_disguise);
    }

    #[test]
    fn stealth_update_module_exposes_disguise_control_interface() {
        let mut data = StealthUpdateModuleData::default();
        data.tuning.disguise_transition_frames = 12;
        data.tuning.disguise_reveal_transition_frames = 7;
        let data = ModuleDataHandle::new(data);
        let mut module = StealthUpdateModule::new(9, data, 4245);

        module
            .get_stealth_disguise_control_interface()
            .expect("disguise interface")
            .set_disguise(Some(DisguiseIdentity {
                template_name: "ChinaVehicleTroopCrawler".into(),
                player_index: 3,
            }), 100);

        {
            let controller = module.controller.lock().unwrap();
            assert_eq!(
                *controller.disguise_identity.read(),
                Some(DisguiseIdentity {
                    template_name: "ChinaVehicleTroopCrawler".into(),
                    player_index: 3,
                })
            );
            assert!(controller.runtime.enabled);
            assert!(controller.transitioning_to_disguise);
            assert_eq!(controller.disguise_transition_frames, 12);
            assert!(!controller.disguise_halfpoint_reached);
        }

        {
            let mut controller = module.controller.lock().unwrap();
            controller.disguised = true;
        }

        module
            .get_stealth_disguise_control_interface()
            .expect("disguise interface")
            .set_disguise(None, 110);

        let controller = module.controller.lock().unwrap();
        assert!(!controller.is_disguised());
        assert!(controller.disguise_reveal_pending);
        assert!(!controller.transitioning_to_disguise);
        assert_eq!(controller.disguise_transition_frames, 7);
        assert!(!controller.disguise_halfpoint_reached);
    }

    #[test]
    fn mark_as_detected_strips_active_disguise() {
        let object_id: ObjectID = 4246;
        let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
        OBJECT_REGISTRY.register_object(object_id, &object);

        let mut data = StealthUpdateModuleData::default();
        data.tuning.order_idle_enemies_to_attack_me_upon_reveal = true;
        data.tuning.use_rider_stealth = true;
        let mut controller = StealthController::new(ModuleDataHandle::new(data), object_id);
        controller.set_disguise(Some(DisguiseIdentity {
            template_name: "ChinaVehicleTroopCrawler".into(),
            player_index: 3,
        }), 0);
        assert!(controller.is_disguised());
        controller.disguised = true;

        controller.mark_as_detected();
        assert!(!controller.is_disguised());
        assert!(controller.runtime.detection_expires_frame > 0);

        OBJECT_REGISTRY.unregister_object(object_id);
    }

    #[test]
    fn stealth_defaults_match_cpp() {
        let data = StealthUpdateModuleData::default();
        assert_eq!(data.tuning.stealth_delay_frames, u32::MAX);
        assert_eq!(data.tuning.pulse_frames, 30);
        assert!(data.tuning.innate_stealth);
        assert!(!data.tuning.use_rider_stealth);
    }

    #[test]
    fn leftover_not_while_moving_destalths_uses_move_threshold_speed() {
        assert!(!leftover_not_while_moving_destalths(0.0, 3.0));
        assert!(!leftover_not_while_moving_destalths(3.0, 3.0));
        assert!(leftover_not_while_moving_destalths(3.1, 3.0));
        assert!(leftover_not_while_moving_destalths(0.1, 0.0));
        assert!(!leftover_not_while_moving_destalths(0.0, 0.0));
    }

    #[test]
    fn stealth_module_ticks_while_held() {
        let data = ModuleDataHandle::new(StealthUpdateModuleData::default());
        let module = StealthUpdateModule::new(1, data, 99);
        assert_eq!(
            UpdateModuleInterface::get_disabled_types_to_process(&module),
            DisabledMaskType::HELD
        );
    }
}
