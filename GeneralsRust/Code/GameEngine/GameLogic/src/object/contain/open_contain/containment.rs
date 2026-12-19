//! Core boarding, collision ejection, roster management, removal, and containment callbacks.

use std::sync::{Arc, RwLock};

use super::OpenContain;
use crate::common::audio::AudioEventRts;
use crate::common::{CommandSourceType, GameResult, KindOf, ObjectID, ThingTemplate};
use crate::damage::DamageInfo;
use crate::error::GameLogicError as GameError;
use crate::helpers::TheAudio;
use crate::object::Object;
use crate::object::drawable::DrawableArcExt;

impl OpenContain {
    /// Add object to containment
    pub fn add_to_contain(&mut self, obj_id: ObjectID) -> GameResult<()> {
        let owner_id = if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            Some(self.object_id)
        };
        if super::super::should_cancel_containment_after_booby_trap(
            &self.objects(),
            owner_id,
            obj_id,
        ) {
            return Ok(());
        }

        let obj = self
            .objects()
            .get_object(obj_id)
            .ok_or("Contain object not found")?;

        let was_selected = obj
            .try_read()
            .ok()
            .and_then(|guard| guard.get_drawable())
            .and_then(|drawable| drawable.try_read().ok().map(|draw| draw.is_selected()))
            .unwrap_or(false);

        let Ok(obj_guard) = obj.try_read() else {
            return Err(GameError::LockError.into());
        };
        let is_stealth_garrison = obj_guard.is_kind_of(KindOf::StealthGarrison);
        if !self.is_valid_container_for(&*obj_guard, true) {
            return Err("Object not valid for this container".into());
        }
        if obj_guard.get_contained_by().is_some() {
            return Ok(());
        }
        let enclosing = self.is_enclosing_container_for(&*obj_guard);
        drop(obj_guard);

        self.add_to_contain_list_id(obj_id, is_stealth_garrison)?;

        if enclosing {
            let _ = self.add_or_remove_obj_from_world(obj_id, false);
        }

        self.redeploy_occupants()?;
        if let Err(err) = self.on_containing(obj_id, was_selected) {
            if self.remove_from_contain_list(obj_id).is_some() && enclosing {
                let _ = self.add_or_remove_obj_from_world(obj_id, true);
            }
            let _ = self.redeploy_occupants();
            return Err(err);
        }
        self.do_load_sound();
        Ok(())
    }

    /// C++ `OpenContain::onCollide` (`OpenContain.cpp:758-815`).
    pub fn on_collide_enter(&mut self, other_id: ObjectID) -> GameResult<()> {
        if !self.collide_enter_eject_foreign(other_id)? {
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

    /// Enter-target check and foreign-rider eject. `true` means the subclass should
    /// run its own `is_valid_container_for` and `add_to_contain`.
    pub fn collide_enter_eject_foreign(&mut self, other_id: ObjectID) -> GameResult<bool> {
        if other_id == crate::common::INVALID_ID || other_id == self.object_id {
            return Ok(false);
        }
        let Some(other) = self.objects().get_object(other_id) else {
            return Ok(false);
        };
        let wants_enter = {
            let Ok(guard) = other.try_read() else {
                return Ok(false);
            };
            let Some(ai) = guard.get_ai_update_interface() else {
                return Ok(false);
            };
            let Ok(ai_guard) = ai.try_lock() else {
                return Ok(false);
            };
            ai_guard.get_enter_target() == Some(self.object_id)
        };
        if !wants_enter {
            return Ok(false);
        }
        let Ok(other_guard) = other.try_read() else {
            return Ok(false);
        };
        let other_player = other_guard.get_controlling_player();
        drop(other_guard);
        for rider_id in self.contained_object_ids.clone() {
            let Some(rider) = self.objects().get_object(rider_id) else {
                continue;
            };
            let Ok(rider_guard) = rider.try_read() else {
                continue;
            };
            let rider_player = rider_guard.get_controlling_player();
            drop(rider_guard);
            let same_player = match (&other_player, &rider_player) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            if same_player {
                continue;
            }
            let Ok(guard) = rider.try_read() else {
                continue;
            };
            let stealth = if guard.is_kind_of(KindOf::StealthGarrison) {
                guard.get_stealth()
            } else {
                None
            };
            let ai = guard.get_ai_update_interface();
            drop(guard);
            if ai.is_some() {
                if let Some(stealth) = stealth
                    && let Ok(mut stealth_guard) = stealth.try_lock()
                {
                    stealth_guard.mark_as_detected();
                }
                if let Ok(mut rider_guard) = rider.try_write() {
                    rider_guard.ai_pending_exit = Some(false);
                    rider_guard.ai_pending_exit_source = CommandSourceType::FromAi;
                    rider_guard.ai_pending_exit_obj = Some(self.object_id);
                }
            } else {
                self.remove_from_contain(rider_id, true)?;
            }
        }
        Ok(true)
    }

    /// Resolve contained members for the duration of a caller (owned Arcs, not stored).
    fn resolve_contained_objects(&self) -> Vec<Arc<RwLock<Object>>> {
        self.contained_object_ids
            .iter()
            .filter_map(|&id| self.objects().get_object(id))
            .collect()
    }

    /// Add object to contain list (can be overridden by inheritors)
    pub fn add_to_contain_list(&mut self, obj_id: ObjectID) -> GameResult<()> {
        let is_stealth_garrison = self
            .objects()
            .get_object(obj_id)
            .and_then(|obj| {
                obj.read()
                    .ok()
                    .map(|guard| guard.is_kind_of(KindOf::StealthGarrison))
            })
            .unwrap_or(false);
        self.add_to_contain_list_id(obj_id, is_stealth_garrison)
    }

    pub fn add_to_contain_list_id(
        &mut self,
        obj_id: ObjectID,
        is_stealth_garrison: bool,
    ) -> GameResult<()> {
        if self.contained_object_ids.contains(&obj_id) {
            return Ok(());
        }
        self.contained_object_ids.push(obj_id);
        if is_stealth_garrison {
            self.stealth_units_contained = self.stealth_units_contained.saturating_add(1);
        }
        Ok(())
    }

    /// Remove object from contain list without triggering containment callbacks.
    pub fn remove_from_contain_list(&mut self, object_id: ObjectID) -> Option<bool> {
        if !self.contained_object_ids.iter().any(|&id| id == object_id) {
            return None;
        }
        let Some(obj) = self.objects().get_object(object_id) else {
            self.contained_object_ids.retain(|&id| id != object_id);
            return Some(false);
        };
        let Ok(guard) = obj.try_read() else {
            return None;
        };
        let is_stealth_garrison = guard.is_kind_of(KindOf::StealthGarrison);
        drop(guard);
        self.contained_object_ids.retain(|&id| id != object_id);
        if is_stealth_garrison {
            self.stealth_units_contained = self.stealth_units_contained.saturating_sub(1);
        }
        Some(is_stealth_garrison)
    }

    /// Drop an id with no rider lock and no stealth adjustment.
    /// Used when the rider lock is already known busy.
    pub fn unlink_contained_id(&mut self, object_id: ObjectID) {
        self.contained_object_ids.retain(|&id| id != object_id);
    }

    fn sync_removed_rider_from_owner(&self, obj: &Arc<RwLock<Object>>, enclosing: bool) {
        if self.get_object_id() == crate::common::INVALID_ID {
            return;
        }
        let Some(owner_arc) = self.get_object() else {
            return;
        };
        let Ok(owner_guard) = owner_arc.try_read() else {
            return;
        };
        let pos = *owner_guard.get_position();
        let layer = owner_guard.get_layer();
        drop(owner_guard);
        let Ok(mut obj_guard) = obj.try_write() else {
            return;
        };
        if enclosing && let Err(err) = obj_guard.set_position(&pos) {
            log::warn!(
                "OpenContain::remove_from_contain failed to place object {}: {}",
                obj_guard.get_id(),
                err
            );
        }
        obj_guard.set_layer(layer);
    }

    /// Remove object from containment
    pub fn remove_from_contain(
        &mut self,
        obj_id: ObjectID,
        expose_stealth_units: bool,
    ) -> GameResult<()> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        if self.object_id != crate::common::INVALID_ID {
            let Ok(obj_guard) = obj.try_read() else {
                return Err(GameError::LockError.into());
            };
            if obj_guard.get_contained_by() != Some(self.object_id) {
                return Ok(());
            }
        }

        if !self.contained_object_ids.contains(&obj_id) {
            return Ok(());
        }

        let Some(stealth_garrison) = self.remove_from_contain_list(obj_id) else {
            return Err(GameError::LockError.into());
        };

        if expose_stealth_units {
            let stealth = obj.try_read().ok().and_then(|obj_guard| {
                if obj_guard.is_kind_of(KindOf::StealthGarrison) {
                    obj_guard.get_stealth()
                } else {
                    None
                }
            });
            if let Some(stealth) = stealth
                && let Ok(mut stealth_guard) = stealth.lock()
            {
                stealth_guard.mark_as_detected();
            }
        }
        let enclosing = obj
            .try_read()
            .map(|g| self.is_enclosing_container_for(&*g))
            .unwrap_or(false);
        if enclosing {
            let _ = self.add_or_remove_obj_from_world(obj_id, true);
        }
        self.sync_removed_rider_from_owner(&obj, enclosing);
        self.do_unload_sound();
        if let Err(err) = self
            .on_removing(obj_id)
            .and_then(|()| self.note_removed_from(obj_id))
        {
            let _ = self.add_to_contain_list_id(obj_id, stealth_garrison);
            if enclosing {
                let _ = self.add_or_remove_obj_from_world(obj_id, false);
            }
            return Err(err);
        }
        Ok(())
    }

    /// Remove all contained objects
    pub fn remove_all_contained(&mut self, expose_stealth_units: bool) -> GameResult<()> {
        let object_ids = self.contained_object_ids.clone();
        for obj_id in object_ids {
            if let Err(err) = self.remove_from_contain(obj_id, expose_stealth_units) {
                log::warn!(
                    "OpenContain::remove_all_contained failed for {}: {}",
                    obj_id,
                    err
                );
            }
        }
        Ok(())
    }

    /// Kill all contained objects.
    ///
    /// C++ OpenContain::killAllContained (OpenContain.cpp:411-438) erases the
    /// roster entry first, then runs only the two containment callbacks and
    /// kills the rider. It deliberately does not use removeFromContain: the
    /// rider is not re-registered in the world, is not teleported back to the
    /// container center, and stealth riders are not exposed merely because the
    /// container was cleared by a kill-all attack.
    pub fn kill_all_contained(&mut self) -> GameResult<()> {
        while let Some(&obj_id) = self.contained_object_ids.first() {
            let obj = self.objects().get_object(obj_id);
            let stealth_garrison = match self.remove_from_contain_list(obj_id) {
                Some(flag) => flag,
                None => {
                    self.unlink_contained_id(obj_id);
                    false
                }
            };
            let _ = stealth_garrison;

            if let Err(err) = self.on_removing(obj_id) {
                log::warn!(
                    "OpenContain::kill_all_contained onRemoving failed for {}: {}",
                    obj_id,
                    err
                );
            }
            if let Err(err) = self.note_removed_from(obj_id) {
                log::warn!(
                    "OpenContain::kill_all_contained onRemovedFrom failed for {}: {}",
                    obj_id,
                    err
                );
            }
            if let Some(obj) = obj
                && let Ok(mut guard) = obj.try_write()
            {
                guard.kill(None, None);
            }
        }

        Ok(())
    }

    /// Force all contained objects to exit and apply damage.
    /// Matches C++ OpenContain::harmAndForceExitAllContained.
    pub fn harm_and_force_exit_all_contained(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> GameResult<()> {
        while let Some(&obj_id) = self.contained_object_ids.first() {
            let obj = self.objects().get_object(obj_id);
            if let Err(err) = self.remove_from_contain(obj_id, true) {
                log::warn!(
                    "OpenContain::harmAndForceExitAllContained failed for {}: {}",
                    obj_id,
                    err
                );
                if self.contained_object_ids.first() == Some(&obj_id) {
                    self.contained_object_ids.remove(0);
                }
                continue;
            }
            if let Some(obj) = obj
                && let Ok(mut guard) = obj.try_write()
            {
                let _ = guard.attempt_damage(damage_info);
            }
        }

        Ok(())
    }

    fn play_owner_template_sound(&self, select: impl FnOnce(&dyn ThingTemplate) -> AudioEventRts) {
        let Some(owner_arc) = self.get_object() else {
            return;
        };
        let Ok(owner) = owner_arc.try_read() else {
            return;
        };
        let object_id = owner.get_id();
        let mut event = select(owner.get_template().as_ref());
        let audio = TheAudio::of_object(&owner);
        drop(owner);
        event.set_object_id(object_id);
        if let Some(audio) = audio {
            audio.add_audio_event(&event);
        }
    }

    /// Called when this object starts containing another object
    pub fn on_containing(&mut self, obj_id: ObjectID, was_selected: bool) -> GameResult<()> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        let _ = was_selected;

        // Object-level containment processing (matches C++ Object::onContainedBy).
        let container_id = self.get_object_id();
        if container_id == crate::common::INVALID_ID {
            return Err(GameError::ModuleError("OpenContain has no owning object".into()).into());
        }
        let (is_enclosing, entered_mask) = obj
            .try_read()
            .ok()
            .map(|guard| {
                let enclosing = self.is_enclosing_container_for(&*guard);
                let mask = guard.get_controlling_player().and_then(|player| {
                    player
                        .try_read()
                        .ok()
                        .map(|player_guard| player_guard.get_player_mask())
                });
                (enclosing, mask)
            })
            .unwrap_or((false, None));
        if let Ok(mut contained) = obj.try_write() {
            contained
                .on_contained_by_enclosing(container_id, is_enclosing)
                .map_err(|e| GameError::ModuleError(e.to_string()))?;
            if let Some(mask) = entered_mask {
                self.player_who_entered = mask;
            }
        } else {
            return Err(
                GameError::ModuleError("Passenger lock busy during onContainedBy".into()).into(),
            );
        }

        // C++ OpenContain::onContaining: template SoundEnter (gated by load-sounds-enabled).
        if self.load_sounds_enabled {
            self.play_owner_template_sound(ThingTemplate::get_sound_enter);
        }
        // Module EnterSound is doLoadSound, called from add_to_contain.

        Ok(())
    }

    /// Called when removing an object from containment
    pub fn on_removing(&mut self, obj_id: ObjectID) -> GameResult<()> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        // C++ OpenContain::onRemoving plays SoundExit and SoundFalling.
        // onRemovedFrom runs after that, in removeFromContainViaIterator.
        self.play_owner_template_sound(ThingTemplate::get_sound_exit);
        if let Ok(obj_guard) = obj.try_read() {
            let mut falling = obj_guard.get_template().get_sound_falling();
            falling.set_object_id(obj_guard.get_id());
            if let Some(audio) = TheAudio::of_object(&obj_guard) {
                audio.add_audio_event(&falling);
            }
        }
        Ok(())
    }

    /// C++ `rider->onRemovedFrom`, after `Contain::onRemoving` returns.
    pub fn note_removed_from(&self, obj_id: ObjectID) -> GameResult<()> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };
        let container_id = self.get_object_id();
        if container_id == crate::common::INVALID_ID {
            return Err(GameError::ModuleError("OpenContain has no owning object".into()).into());
        }
        if let Ok(mut contained) = obj.try_write() {
            contained
                .on_removed_from(container_id)
                .map_err(|e| GameError::ModuleError(e.to_string()))?;
            Ok(())
        } else {
            Err(GameError::ModuleError("Passenger lock busy during onRemovedFrom".into()).into())
        }
    }

    /// Enable or disable load sounds.
    pub fn enable_load_sounds(&mut self, enabled: bool) {
        self.load_sounds_enabled = enabled;
    }

    /// Play a load sound (once per frame when enabled).
    pub fn do_load_sound(&mut self) {
        let name = self
            .module_data
            .read()
            .enter_sound
            .as_ref()
            .map(|s| s.get_event_name().to_string());
        let now = self.logic_frame();
        let audio = self.owning_world().map(|world| TheAudio::of(&world));
        super::leftover_do_load_sound(
            audio.as_ref(),
            name.as_deref(),
            self.get_object_id(),
            self.load_sounds_enabled,
            now,
            &mut self.last_load_sound_frame,
        );
    }

    /// Play unload sound.
    /// Matches C++ OpenContain::doUnloadSound via leftover TheAudio.
    pub fn do_unload_sound(&mut self) {
        let name = self
            .module_data
            .read()
            .exit_sound
            .as_ref()
            .map(|s| s.get_event_name().to_string());
        let now = self.logic_frame();
        let audio = self.owning_world().map(|world| TheAudio::of(&world));
        super::leftover_do_unload_sound(
            audio.as_ref(),
            name.as_deref(),
            self.get_object_id(),
            now,
            &mut self.last_unload_sound_frame,
        );
    }
}
