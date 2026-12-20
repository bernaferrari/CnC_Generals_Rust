//! Object disable-enter / invulnerable helpers (C++ Object.cpp).
//!
//! `set_disabled_until` enter-path, dozer cancel on disable-edge, and
//! `go_invulnerable` live here so `object_upgrade.rs` stays a dispatcher.

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;
use crate::object::behavior::auto_heal_behavior::AutoHealBehavior;
use crate::object::update::ai_update::dozer_ai_update::DozerTask;

impl Object {
    /// C++ `Object::setDisabledUntil` (Object.cpp:2050-2187).
    pub fn set_disabled_until(&mut self, disabled_type: DisabledType, frame: UnsignedInt) {
        // C++ Object.cpp:2052-2058: DISABLED_ANY is not a concrete disable bit.
        if disabled_type == DisabledType::DisabledAny {
            return;
        }
        let edge_case = !self.is_disabled();

        if disabled_type == DisabledType::DisabledUnmanned && !self.is_kind_of(KindOf::Drone) {
            self.play_misc_audio_at_position(|misc| {
                misc.splatter_vehicle_pilots_brain
                    .playable_event_name()
                    .to_string()
            });
        } else if matches!(
            disabled_type,
            DisabledType::DisabledUnderpowered
                | DisabledType::DisabledEmp
                | DisabledType::DisabledSubdued
                | DisabledType::DisabledHacked
        ) {
            let already_power_disabled = [
                DisabledType::DisabledUnderpowered,
                DisabledType::DisabledEmp,
                DisabledType::DisabledSubdued,
                DisabledType::DisabledHacked,
            ]
            .into_iter()
            .any(|other| self.is_disabled_by_type(other));
            if !already_power_disabled {
                if self.is_kind_of(KindOf::Structure) {
                    self.play_misc_audio_at_position(|misc| {
                        misc.building_disabled.playable_event_name().to_string()
                    });
                } else if self.is_kind_of(KindOf::Vehicle) {
                    self.play_misc_audio_at_position(|misc| {
                        misc.vehicle_disabled.playable_event_name().to_string()
                    });
                }
            }
        }

        let type_index = self.get_disabled_type_index(disabled_type);
        let frame_changed = type_index
            .map(|index| self.disabled_till_frame[index] != frame)
            .unwrap_or(true);

        if frame_changed {
            if disabled_type != DisabledType::Held && !self.is_disabled_by_type(disabled_type) {
                self.pause_all_special_powers(true);
            }

            if let Some(index) = type_index {
                self.disabled_till_frame[index] = frame;
            }
            let now = crate::helpers::TheGameLogic::get_frame();
            if frame > now {
                self.disabled_mask.set_disabled(disabled_type);
            } else {
                self.disabled_mask.clear(disabled_type);
            }

            if self.is_disabled() {
                if !matches!(
                    disabled_type,
                    DisabledType::Held
                        | DisabledType::DisabledScriptDisabled
                        | DisabledType::DisabledUnmanned
                ) {
                    if let Some(drawable) = &self.drawable {
                        if let Ok(mut draw_guard) = drawable.write() {
                            draw_guard
                                .set_tint_status(crate::object::drawable::TintStatus::DISABLED);
                        }
                    }
                }
            }

            if let Some(contain) = &self.contain {
                if let Ok(contain_guard) = contain.lock() {
                    if let Some(rider_id) = contain_guard.get_rider_id() {
                        if let Some(rider) =
                            crate::helpers::TheGameLogic::find_object_by_id(rider_id)
                        {
                            if let Ok(mut rider_guard) = rider.write() {
                                rider_guard.set_disabled_until(disabled_type, frame);
                            }
                        }
                    }
                }
            }

            if self.is_kind_of(KindOf::SpawnsAreTheWeapons) {
                self.order_spawn_slaves_disabled_until(disabled_type, frame);
            }
        }

        if disabled_type == DisabledType::DisabledUnmanned && !self.is_kind_of(KindOf::Drone) {
            self.handle_unmanned_disable_side_effects();
        }

        if edge_case {
            self.on_disabled_edge(true);
        }
    }

    fn play_misc_audio_at_position(
        &self,
        pick: impl FnOnce(&game_engine::common::ini::ini_misc_audio::MiscAudio) -> String,
    ) {
        let Some(audio) = crate::helpers::TheAudio::of_object(self) else {
            return;
        };
        let misc_audio = audio.misc_audio_ini();
        let sound_name = pick(&misc_audio);
        if sound_name.is_empty() {
            return;
        }
        let mut event = game_engine::common::audio::AudioEventRts::with_event_name(&sound_name);
        let pos = self.get_position();
        event.set_position(&game_engine::common::system::geometry::Coord3D::new(
            pos.x, pos.y, pos.z,
        ));
        audio.add_audio_event(&event);
    }

    fn order_spawn_slaves_disabled_until(
        &mut self,
        disabled_type: DisabledType,
        frame: UnsignedInt,
    ) {
        for behavior in &mut self.behaviors {
            if let Ok(mut guard) = behavior.access() {
                if let Some(spawn) = guard.get_spawn_behavior_interface() {
                    let _ = spawn.order_slaves_disabled_until(disabled_type, frame);
                    return;
                }
            }
        }
    }

    fn has_car_bomb_weapon_template_set(&self) -> bool {
        // C++ Object.cpp:2152-2155:
        // WeaponSetFlags flags;
        // flags.set(WEAPONSET_CARBOMB);
        // const WeaponTemplateSet* set = getTemplate()->findWeaponTemplateSet(flags);
        // if (set && set->testWeaponSetFlag(WEAPONSET_CARBOMB)) { ... }
        let template_sets = self.thing_template.weapon_template_sets();
        if !template_sets.is_empty() {
            let mut engine_flags = game_engine::common::bit_flags::create_weapon_set_flags();
            engine_flags.set(game_engine::common::bit_flags::WeaponSetFlags::CARBOMB, true);
            let finder =
                game_engine::common::thing::sparse_match_finder::SparseMatchFinder::new();
            return finder
                .find_best(template_sets, &engine_flags)
                .is_some_and(|set| {
                    set.types()
                        .test(game_engine::common::bit_flags::WeaponSetFlags::CARBOMB)
                });
        }
        let mut flags = crate::weapon::WeaponSetFlags::new();
        flags.set(crate::weapon::WeaponSetType::CarBomb);
        self.weapon_set
            .find_weapon_template_set(&flags)
            .is_some_and(|set| set.conditions.test(crate::weapon::WeaponSetType::CarBomb))
    }

    fn handle_unmanned_disable_side_effects(&mut self) {
        if self.has_car_bomb_weapon_template_set() {
            let sniper_id = self
                .body
                .as_ref()
                .and_then(|body| body.lock().ok())
                .and_then(|body_guard| {
                    body_guard
                        .get_last_damage_info()
                        .map(|info| info.input.source_id)
                });
            if let Some(sniper_id) = sniper_id {
                if sniper_id != INVALID_ID {
                    if let Some(sniper) = crate::helpers::TheGameLogic::find_object_by_id(sniper_id)
                    {
                        if let Ok(mut sniper_guard) = sniper.write() {
                            sniper_guard.score_the_kill(self);
                        }
                    }
                }
            }
            self.kill(None, None);
            return;
        }

        self.set_experience_and_level_with_side_effects(0, false);
        self.with_friend_module_by_name::<AutoHealBehavior, _, _>("AutoHealBehavior", |heal| {
            heal.undo_upgrade();
        });
    }

    /// C++ `Object::onDisabledEdge` dozer cancel (Object.cpp:3796-3802).
    pub(super) fn cancel_dozer_task_on_disabled_edge(&mut self, becoming_disabled: bool) {
        if !becoming_disabled {
            return;
        }
        let Some(ai) = self.ai.clone() else {
            return;
        };
        let Ok(mut ai_guard) = ai.lock() else {
            return;
        };
        let Some(dozer_ai) = ai_guard.get_dozer_ai_update_interface_mut() else {
            return;
        };
        let task = dozer_ai.get_current_task();
        if task != DozerTask::Invalid {
            dozer_ai.cancel_task(task);
        }
    }

    /// C++ `Object::goInvulnerable` (Object.cpp:6225-6233). `time` is already frames.
    pub fn go_invulnerable(&mut self, time: UnsignedInt) {
        self.friend_set_undetected_defector(time > 0);
        let is_undetected_defector = self.is_undetected_defector();
        if let Some(helper) = &mut self.defection_helper {
            let now = crate::helpers::TheGameLogic::get_frame();
            helper.start_defection_timer(time, false, now, is_undetected_defector);
        }
    }
}
