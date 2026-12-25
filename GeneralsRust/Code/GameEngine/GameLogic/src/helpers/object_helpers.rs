// FiringTracker, ObjectHeldHelper, and ObjectDisabledHelper
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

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

    /// C++ FiringTracker::xfer: version + UpdateModule base + 3 runtime fields.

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
        if let Some(owner) = TheGameLogic::find_object_by_id(self.object_id) {
            if let Ok(mut guard) = owner.write() {
                return self.update_for_owner(&mut guard, TheGameLogic::get_frame());
            }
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

