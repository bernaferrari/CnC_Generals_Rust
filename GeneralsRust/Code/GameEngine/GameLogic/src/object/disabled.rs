//! Object disable timers, propagation, effects and invulnerability (Object.cpp).

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;
use crate::object::behavior::auto_heal_behavior::AutoHealBehavior;
use crate::object::update::ai_update::dozer_ai_update::DozerTask;

/// Expirations and flags must be indexed by the same canonical disable type.
pub(super) struct DisableState {
    flags: DisabledMaskType,
    until: [UnsignedInt; DISABLED_COUNT],
}

impl Default for DisableState {
    fn default() -> Self {
        Self {
            flags: DisabledMaskType::empty(),
            until: [NEVER; DISABLED_COUNT],
        }
    }
}

impl DisableState {
    const POWER: DisabledMaskType = DisabledMaskType::DISABLED_UNDERPOWERED
        .union(DisabledMaskType::DISABLED_EMP)
        .union(DisabledMaskType::DISABLED_SUBDUED)
        .union(DisabledMaskType::DISABLED_HACKED);
    const UNTINTED: DisabledMaskType = DisabledMaskType::HELD
        .union(DisabledMaskType::DISABLED_SCRIPT_DISABLED)
        .union(DisabledMaskType::DISABLED_UNMANNED);

    /// Sound is played only for the first power disable or the last recovery.
    fn power_edge(&self, kind: DisabledType, entering: bool) -> bool {
        let mut power = self.flags & Self::POWER;
        if !Self::POWER.test(kind) {
            return false;
        }
        if !entering {
            power.clear(kind);
        }
        power.is_empty()
    }

    fn set(&mut self, kind: DisabledType, index: usize, until: UnsignedInt) {
        self.until[index] = until;
        if until != NEVER {
            self.flags.set_disabled(kind);
        } else {
            self.flags.clear(kind);
        }
    }
}

impl Object {
    pub fn get_disabled_flags(&self) -> DisabledMaskType {
        self.disables.flags
    }

    pub fn is_disabled(&self) -> bool {
        self.disables.flags.any()
    }

    pub fn is_disabled_by_type(&self, disabled_type: DisabledType) -> bool {
        self.disables.flags.test(disabled_type)
    }

    pub fn set_disabled(&mut self, disabled_type: DisabledType) {
        // C++ Object.cpp:2044-2047: setDisabled is exactly the FOREVER form of
        // setDisabledUntil, including power pauses, containment propagation,
        // spawn-slave propagation, the deadline slot, and the edge callback.
        self.set_disabled_until(disabled_type, FOREVER);
    }

    /// C++ Object.cpp:2050–2187. Repeated requests can still have audio or
    /// unmanned effects even when the timer is unchanged.
    pub fn set_disabled_until(&mut self, kind: DisabledType, frame: UnsignedInt) {
        let Some(index) = kind.index() else { return };
        // An elapsed deadline ends an existing reason. Starting a pause here
        // would leave no active flag for expiry to clear and resume later.
        if frame == NEVER || frame <= self.observation_frame() {
            self.clear_disabled(kind);
            return;
        }
        let was_disabled = self.is_disabled();
        let unmanned = kind == DisabledType::DisabledUnmanned && !self.is_kind_of(KindOf::Drone);
        if unmanned {
            self.play_misc_audio_at_position(|misc| {
                misc.splatter_vehicle_pilots_brain
                    .playable_event_name()
                    .to_string()
            });
        } else if self.disables.power_edge(kind, true) {
            self.play_power_sound(true);
        }

        if self.disables.until[index] != frame {
            if kind != DisabledType::Held && !self.is_disabled_by_type(kind) {
                self.pause_all_special_powers(true);
            }
            self.disables.set(kind, index, frame);
            if !DisableState::UNTINTED.test(kind)
                && let Some(drawable) = &self.drawable
                && let Ok(mut drawable) = drawable.write()
            {
                drawable.set_tint_status(crate::object::drawable::TintStatus::DISABLED);
            }
            self.with_rider(|rider| rider.set_disabled_until(kind, frame));
            self.notify_spawn_disables(kind, Some(frame));
        }
        if unmanned {
            self.handle_unmanned_disable_side_effects();
        }
        if !was_disabled {
            self.on_disabled_edge(true);
        }
    }

    /// An explicit clear also settles other reasons due on this frame.
    pub fn clear_disabled(&mut self, kind: DisabledType) -> bool {
        if !self.clear_disable_reason(kind) {
            return false;
        }
        if self.is_disabled() {
            self.check_disabled_status();
        }
        true
    }

    /// C++ Object.cpp:2217–2306. Only a permanent disable is explicitly
    /// cleared on the rider. Finite timers expire on the rider's own update.
    /// Never rescan timers here. Only the last removal emits the enabled edge.
    fn clear_disable_reason(&mut self, kind: DisabledType) -> bool {
        let Some(index) = kind.index() else {
            return false;
        };
        if !self.is_disabled_by_type(kind) {
            return false;
        }
        if self.disables.power_edge(kind, false) {
            self.play_power_sound(false);
        }
        if kind != DisabledType::Held {
            self.pause_all_special_powers(false);
        }
        if self.disables.until[index] == FOREVER {
            self.with_rider(|rider| {
                rider.clear_disabled(kind);
            });
        }
        self.notify_spawn_disables(kind, None);
        self.disables.set(kind, index, NEVER);
        if self
            .disables
            .flags
            .difference(DisableState::UNTINTED)
            .is_empty()
            && let Some(drawable) = &self.drawable
            && let Ok(mut drawable) = drawable.write()
        {
            drawable.clear_tint_status(crate::object::drawable::TintStatus::DISABLED);
        }
        if !self.is_disabled() {
            self.on_disabled_edge(false);
        }
        true
    }

    pub fn check_disabled_status(&mut self) {
        self.expire_disables(self.observation_frame());
    }

    pub(super) fn expire_disables(&mut self, now: UnsignedInt) {
        for (index, kind) in DisabledType::CONCRETE.into_iter().enumerate() {
            let until = self.disables.until[index];
            if until != NEVER && now >= until {
                self.clear_disable_reason(kind);
            }
        }
    }

    /// Release the containment guard before invoking callbacks on another object.
    fn with_rider(&self, notify: impl FnOnce(&mut Object)) {
        let rider = self
            .installed
            .contain
            .as_ref()
            .and_then(|contain| contain.lock().ok()?.get_rider_id());
        if let Some(id) = rider
            && id != self.id
            && let Some(world) = self.observation_services()
        {
            world.object_registry().with_object_mut(id, notify);
        }
    }

    fn play_power_sound(&self, disabled: bool) {
        let structure = self.is_kind_of(KindOf::Structure);
        if !structure && !self.is_kind_of(KindOf::Vehicle) {
            return;
        }
        self.play_misc_audio_at_position(|misc| {
            let event = match (structure, disabled) {
                (true, true) => &misc.building_disabled,
                (true, false) => &misc.building_reenabled,
                (false, true) => &misc.vehicle_disabled,
                (false, false) => &misc.vehicle_reenabled,
            };
            event.playable_event_name().to_string()
        });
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

    fn notify_spawn_disables(&mut self, kind: DisabledType, until: Option<UnsignedInt>) {
        if !self.is_kind_of(KindOf::SpawnsAreTheWeapons) {
            return;
        }
        for behavior in &mut self.installed.behaviors {
            if let Ok(mut guard) = behavior.access()
                && let Some(spawn) = guard.get_spawn_behavior_interface()
            {
                match until {
                    Some(frame) => {
                        let _ = spawn.order_slaves_disabled_until(kind, frame);
                    }
                    None => {
                        let _ = spawn.order_slaves_to_clear_disabled(kind);
                    }
                }
                break;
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
                .installed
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
        let Some(ai) = self.installed.ai.clone() else {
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

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::engine_stores::new_world_services;
    use std::sync::atomic::Ordering;

    #[derive(Default)]
    struct DisableEvents(Vec<bool>);

    impl BehaviorModuleInterface for DisableEvents {
        fn on_disabled_edge(&mut self, now_disabled: bool) {
            self.0.push(now_disabled);
        }
    }

    fn observed_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
    ) -> (Object, Arc<Mutex<DisableEvents>>) {
        let mut object = Object::new_test(42, 100.0);
        object.bind_owner_world_for_test(world);
        let events = Arc::new(Mutex::new(DisableEvents::default()));
        object
            .installed
            .behaviors
            .push(BehaviorInterfaceHandle::injected(events.clone()));
        (object, events)
    }

    #[test]
    fn elapsed_deadlines_cannot_start_or_strand_a_disable() {
        let world = new_world_services();
        world
            .session_flags()
            .in_update_frame_plus_one
            .store(6, Ordering::Relaxed);
        let (mut object, events) = observed_object(&world);

        for deadline in [4, 5, NEVER] {
            object.set_disabled_until(DisabledType::Paralyzed, deadline);
        }
        assert!(!object.is_disabled());
        assert!(events.lock().unwrap().0.is_empty());

        object.set_disabled_until(DisabledType::Paralyzed, 10);
        object.set_disabled_until(DisabledType::Paralyzed, 5);
        assert!(!object.is_disabled());
        object.check_disabled_status();
        assert_eq!(events.lock().unwrap().0, [true, false]);
    }

    #[test]
    fn simultaneous_expirations_emit_one_enabled_edge() {
        let world = new_world_services();
        let frame = &world.session_flags().in_update_frame_plus_one;
        let (mut object, events) = observed_object(&world);

        frame.store(1, Ordering::Relaxed);
        object.set_disabled_until(DisabledType::Held, 5);
        object.set_disabled_until(DisabledType::Paralyzed, 5);
        frame.store(6, Ordering::Relaxed);
        object.check_disabled_status();
        assert!(!object.is_disabled());
        assert_eq!(events.lock().unwrap().0, [true, false]);

        // Clearing a permanent reason must also settle a due timer, even
        // when the regular update has not run on this frame yet.
        object.set_disabled(DisabledType::Held);
        object.set_disabled_until(DisabledType::Paralyzed, 10);
        frame.store(11, Ordering::Relaxed);
        assert!(object.clear_disabled(DisabledType::Held));
        assert!(!object.is_disabled());
        object.check_disabled_status();
        assert_eq!(events.lock().unwrap().0, [true, false, true, false]);
    }
}
