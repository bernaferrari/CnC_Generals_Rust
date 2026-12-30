// FiringTracker, ObjectHeldHelper, and ObjectDisabledHelper
//
// Split from `helpers.rs` for module-size parity.

/// Firing tracker for weapon firing statistics (matching C++ FiringTracker).
#[derive(Debug)]
pub struct FiringTracker {
    object_id: ObjectID,
    consecutive_shots: i32,
    victim_id: ObjectID,
    frame_to_start_cooldown: UnsignedInt,
    frame_to_force_reload: UnsignedInt,
    frame_to_stop_looping_sound: UnsignedInt,
    audio_handle: crate::common::audio::AudioHandle,
    /// The engine whose TheAudio is playing `audio_handle`.
    audio: Option<TheAudio>,
    last_shot_frame: UnsignedInt,
    next_call_frame_and_phase: UnsignedInt,
}

impl Drop for FiringTracker {
    fn drop(&mut self) {
        if self.audio_handle != 0 {
            if let Some(audio) = self.audio.take() {
                audio.remove_audio_event(self.audio_handle);
            }
            self.audio_handle = 0;
        }
    }
}

impl FiringTracker {
    pub fn new(object_id: ObjectID) -> Self {
        Self {
            object_id,
            consecutive_shots: 0,
            victim_id: INVALID_ID,
            frame_to_start_cooldown: 0,
            frame_to_force_reload: 0,
            frame_to_stop_looping_sound: 0,
            audio_handle: 0,
            audio: None,
            last_shot_frame: 0,
            next_call_frame_and_phase: crate::modules::UpdateSleepTime::Forever.to_u32(),
        }
    }

    pub(crate) fn last_shot_frame(&self) -> u32 {
        self.last_shot_frame
    }

    pub(crate) fn shots_at(&self, victim: ObjectID) -> i32 {
        if self.victim_id == victim {
            self.consecutive_shots
        } else {
            0
        }
    }

    /// FiringTracker.cpp:60-162. A change of target preserves spin only while coasting.
    pub(crate) fn shot_fired(
        &mut self,
        owner: &mut Object,
        rule: &crate::weapon::WeaponTemplate,
        victim: ObjectID,
        marked: bool,
        now: u32,
        next: u32,
    ) {
        use crate::common::ModelConditionFlags as Model;
        use crate::common::types::{
            WeaponBonusConditionFlags as Flags, WeaponBonusConditionType as Bonus,
        };
        if marked {
            owner.set_weapon_bonus_condition(Bonus::TargetFaerieFire);
        } else {
            owner.clear_weapon_bonus_condition(Bonus::TargetFaerieFire);
        }
        self.last_shot_frame = now;
        self.consecutive_shots = if self.victim_id == victim || now < self.frame_to_start_cooldown {
            self.consecutive_shots.saturating_add(1)
        } else {
            1
        };
        self.victim_id = victim;
        if rule.auto_reload_when_idle_frames > 0 {
            self.frame_to_force_reload = now.saturating_add(rule.auto_reload_when_idle_frames);
        }
        self.frame_to_start_cooldown = match rule.continuous_fire_coast_frames {
            0 => 0,
            coast => next.saturating_add(coast),
        };
        let flags = owner.get_weapon_bonus_condition();
        let mean = flags.contains(Flags::CONTINUOUS_FIRE_MEAN);
        let fast = flags.contains(Flags::CONTINUOUS_FIRE_FAST);
        let one = rule.continuous_fire_one_shots_needed;
        let two = rule.continuous_fire_two_shots_needed;
        if (mean && self.consecutive_shots < one) || (fast && self.consecutive_shots < two) {
            self.cool_down(owner);
        } else if !fast && self.consecutive_shots > if mean { two } else { one } {
            let (bonus, model) = if mean {
                owner.clear_weapon_bonus_condition(Bonus::ContinuousFireMean);
                (Bonus::ContinuousFireFast, Model::CONTINUOUS_FIRE_FAST)
            } else {
                (Bonus::ContinuousFireMean, Model::CONTINUOUS_FIRE_MEAN)
            };
            owner.set_weapon_bonus_condition(bonus);
            owner.clear_model_condition_state(
                Model::CONTINUOUS_FIRE_MEAN | Model::CONTINUOUS_FIRE_SLOW,
            );
            owner.set_model_condition_state(model);
        }

        if !rule.fire_sound.is_empty()
            && let Some(audio) = TheAudio::of_object(owner)
        {
            let looping = rule.fire_sound_loop_time > 0;
            if !looping
                || self.frame_to_stop_looping_sound == 0
                || !audio.is_currently_playing(self.audio_handle)
            {
                let event = game_engine::common::audio::AudioEventRts::with_object_id(
                    rule.fire_sound.name(),
                    self.object_id,
                );
                let handle = audio.add_audio_event(&event);
                if looping {
                    self.audio_handle = handle;
                    self.audio = Some(audio);
                }
            }
            self.frame_to_stop_looping_sound = if looping {
                now.saturating_add(rule.fire_sound_loop_time)
            } else {
                0
            };
        }
    }

    // C++ FiringTracker::xfer persists the tracker counters and deadlines.
    #[cfg(test)]
    pub(crate) fn set_xfer_test_state(
        &mut self,
        consecutive_shots: i32,
        victim_id: ObjectID,
        frame_to_start_cooldown: UnsignedInt,
        frame_to_force_reload: UnsignedInt,
        frame_to_stop_looping_sound: UnsignedInt,
    ) {
        self.consecutive_shots = consecutive_shots;
        self.victim_id = victim_id;
        self.frame_to_start_cooldown = frame_to_start_cooldown;
        self.frame_to_force_reload = frame_to_force_reload;
        self.frame_to_stop_looping_sound = frame_to_stop_looping_sound;
    }

    #[cfg(test)]
    pub(crate) fn xfer_test_state(&self) -> (i32, ObjectID, UnsignedInt, UnsignedInt, UnsignedInt) {
        (
            self.consecutive_shots,
            self.victim_id,
            self.frame_to_start_cooldown,
            self.frame_to_force_reload,
            self.frame_to_stop_looping_sound,
        )
    }

    pub fn update(&mut self) -> crate::modules::UpdateSleepTime {
        if let Some(owner) = TheGameLogic::find_object_by_id(self.object_id)
            && let Ok(mut guard) = owner.try_write()
        {
            return self.update_for_owner(&mut guard, TheGameLogic::get_frame());
        }
        self.calc_time_to_sleep(TheGameLogic::get_frame())
    }

    /// Update using an already-locked owner so Object::update cannot deadlock.
    pub(crate) fn update_for_owner(
        &mut self,
        owner: &mut Object,
        now: UnsignedInt,
    ) -> crate::modules::UpdateSleepTime {
        if self.frame_to_force_reload != 0 && now >= self.frame_to_force_reload {
            let _ = owner.reload_all_ammo(true);
            self.frame_to_force_reload = 0;
        }

        if self.frame_to_stop_looping_sound != 0 && now >= self.frame_to_stop_looping_sound {
            if let Some(audio) = self.audio.take() {
                audio.remove_audio_event(self.audio_handle);
            }
            self.audio_handle = 0;
            self.frame_to_stop_looping_sound = 0;
        }

        if self.frame_to_start_cooldown != 0 && now > self.frame_to_start_cooldown {
            self.frame_to_start_cooldown =
                now.saturating_add(crate::common::LOGICFRAMES_PER_SECOND);
            self.cool_down(owner);
            return crate::modules::UpdateSleepTime::Frames(crate::common::LOGICFRAMES_PER_SECOND);
        }

        let sleep = self.calc_time_to_sleep(now);
        self.next_call_frame_and_phase = match sleep {
            crate::modules::UpdateSleepTime::Forever => 0,
            crate::modules::UpdateSleepTime::None => now,
            crate::modules::UpdateSleepTime::Frames(frames) => now.saturating_add(frames),
        };
        sleep
    }

    fn calc_time_to_sleep(&self, now: UnsignedInt) -> crate::modules::UpdateSleepTime {
        if self.frame_to_stop_looping_sound == 0
            && self.frame_to_start_cooldown == 0
            && self.frame_to_force_reload == 0
        {
            return crate::modules::UpdateSleepTime::Forever;
        }

        let mut sleep_time = u32::MAX;

        if self.frame_to_stop_looping_sound != 0 {
            if self.frame_to_stop_looping_sound <= now {
                sleep_time = 0;
            } else {
                sleep_time = sleep_time.min(self.frame_to_stop_looping_sound - now);
            }
        }

        if self.frame_to_start_cooldown != 0 {
            if self.frame_to_start_cooldown <= now {
                sleep_time = 0;
            } else {
                sleep_time = sleep_time.min(self.frame_to_start_cooldown - now);
            }
        }

        if self.frame_to_force_reload != 0 {
            if self.frame_to_force_reload <= now {
                sleep_time = 0;
            } else {
                sleep_time = sleep_time.min(self.frame_to_force_reload - now);
            }
        }

        crate::modules::UpdateSleepTime::from_u32(sleep_time)
    }

    fn cool_down(&mut self, owner: &mut Object) {
        let mut clear = crate::common::ModelConditionFlags::empty();
        let mut set = crate::common::ModelConditionFlags::empty();

        let bonus_flags = owner.get_weapon_bonus_condition();
        if bonus_flags
            .contains(crate::common::types::WeaponBonusConditionFlags::CONTINUOUS_FIRE_FAST)
            || bonus_flags
                .contains(crate::common::types::WeaponBonusConditionFlags::CONTINUOUS_FIRE_MEAN)
        {
            set |= crate::common::ModelConditionFlags::CONTINUOUS_FIRE_SLOW;
            owner.clear_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::ContinuousFireFast,
            );
            owner.clear_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::ContinuousFireMean,
            );
            clear |= crate::common::ModelConditionFlags::CONTINUOUS_FIRE_FAST;
            clear |= crate::common::ModelConditionFlags::CONTINUOUS_FIRE_MEAN;
        } else {
            owner.clear_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::ContinuousFireFast,
            );
            owner.clear_weapon_bonus_condition(
                crate::common::types::WeaponBonusConditionType::ContinuousFireMean,
            );
            clear |= crate::common::ModelConditionFlags::CONTINUOUS_FIRE_FAST;
            clear |= crate::common::ModelConditionFlags::CONTINUOUS_FIRE_MEAN;
            clear |= crate::common::ModelConditionFlags::CONTINUOUS_FIRE_SLOW;
            self.frame_to_start_cooldown = 0;
        }

        let _ = owner.clear_and_set_model_condition_flags(clear, set);

        self.consecutive_shots = 0;
        self.victim_id = INVALID_ID;
    }
}

/// Object held helper (matching C++ ObjectHeldHelper)
#[derive(Debug)]
pub struct ObjectHeldHelper {
    is_held: bool,
    holder_id: ObjectID,
}

impl Default for ObjectHeldHelper {
    fn default() -> Self {
        Self::new()
    }
}

impl ObjectHeldHelper {
    pub fn new() -> Self {
        Self {
            is_held: false,
            holder_id: INVALID_ID,
        }
    }

    pub fn is_held(&self) -> bool {
        self.is_held
    }

    pub fn set_held(&mut self, held: bool, holder_id: ObjectID) {
        self.is_held = held;
        self.holder_id = if held { holder_id } else { INVALID_ID };
    }
}
