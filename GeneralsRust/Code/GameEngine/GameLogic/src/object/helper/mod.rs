//! Object helper module stubs.

pub use game_engine::common::thing::update_module::UpdateSleepTime;

pub use object_defection_helper::ObjectDefectionHelper;
pub use object_helper::*;
pub use object_repulsor_helper::ObjectRepulsorHelper;
pub use object_smc_helper::ObjectSMCHelper;
pub use object_weapon_status_helper::ObjectWeaponStatusHelper;
pub use status_damage_helper::StatusDamageHelper;
pub use subdual_damage_helper::SubdualDamageHelper;
pub use temp_weapon_bonus_helper::TempWeaponBonusHelper;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisabledMaskType {
    None,
    All,
    Specific(u32),
}

impl DisabledMaskType {
    pub const DISABLEDMASK_ALL: DisabledMaskType = DisabledMaskType::All;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SleepyUpdatePhase {
    Normal,
    Final,
}

pub mod object_defection_helper {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum DefectionTimerSound {
        Tick,
        Ding,
    }

    pub(crate) fn dispatch_defection_start_effects(
        _has_drawable: bool,
        _play_voice: impl FnOnce(),
        _flash: impl FnOnce(),
        _play_tick: impl FnOnce(),
    ) {
    }

    pub(crate) fn dispatch_defection_update_effects(
        _clear_defector: bool,
        _has_drawable: bool,
        _flash: bool,
        _sound: Option<DefectionTimerSound>,
        _clear: impl FnOnce(),
        _do_flash: impl FnOnce(),
        _play_sound: impl FnOnce(DefectionTimerSound),
    ) {
    }

    #[derive(Debug)]
    pub struct ObjectDefectionHelper;

    impl ObjectDefectionHelper {
        pub fn new() -> Self {
            Self
        }

        pub fn start_defection_timer(
            &mut self,
            _num_frames: u32,
            _with_defector_fx: bool,
            _current_frame: u32,
            _is_undetected_defector: bool,
        ) {
        }

        pub fn has_timer_expired(&self, _current_frame: u32) -> bool {
            false
        }

        pub fn should_flash(&mut self, _current_frame: u32) -> (bool, Option<(f32, f32, f32)>) {
            (false, None)
        }

        pub fn is_defector_fx_enabled(&self) -> bool {
            false
        }
    }

    impl Default for ObjectDefectionHelper {
        fn default() -> Self {
            Self::new()
        }
    }
}

pub mod object_helper {
    use crate::common::UnsignedInt;
    use crate::modules::UpdateSleepTime;
    use crate::object::Object;

    pub fn sleep_until(_object: &Object, _when: UnsignedInt) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }
}

pub mod object_repulsor_helper {
    #[derive(Debug)]
    pub struct ObjectRepulsorHelper;

    impl ObjectRepulsorHelper {
        pub fn new() -> Self {
            Self
        }

        pub fn wake_for_clear(&mut self, _current_frame: u32) {}

        pub fn mark_cleared(&mut self) {}

        pub fn should_clear(&self, _current_frame: u32) -> bool {
            false
        }
    }

    impl Default for ObjectRepulsorHelper {
        fn default() -> Self {
            Self::new()
        }
    }
}

pub mod object_smc_helper {
    #[derive(Debug)]
    pub struct ObjectSMCHelper;

    impl ObjectSMCHelper {
        pub fn new() -> Self {
            Self
        }
    }

    impl Default for ObjectSMCHelper {
        fn default() -> Self {
            Self::new()
        }
    }
}

pub mod object_weapon_status_helper {
    #[derive(Debug)]
    pub struct ObjectWeaponStatusHelper;

    impl ObjectWeaponStatusHelper {
        pub fn new(_has_weapons: bool) -> Self {
            Self
        }
    }
}

pub mod status_damage_helper {
    use crate::common::ObjectID;
    use crate::modules::UpdateSleepTime;
    use crate::object::Object;

    #[derive(Debug)]
    pub struct StatusDamageHelper;

    impl StatusDamageHelper {
        pub fn new(_owner_id: ObjectID) -> Self {
            Self
        }

        pub fn get_frame_to_heal(&self) -> u32 {
            0
        }

        pub fn has_active_status(&self) -> bool {
            false
        }

        pub fn update_in_owner(
            &mut self,
            _current_frame: u32,
            _owner: &mut Object,
        ) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
}

pub mod subdual_damage_helper {
    use crate::common::ObjectID;
    use crate::modules::UpdateSleepTime;
    use crate::object::body::body_module::BodyModuleInterface;
    use std::sync::{Arc, Mutex};

    #[derive(Debug)]
    pub struct SubdualDamageHelper;

    impl SubdualDamageHelper {
        pub fn new(_owner_id: ObjectID) -> Self {
            Self
        }

        pub fn update_in_owner(
            &mut self,
            _current_frame: u32,
            _owner_body: Option<&Arc<Mutex<dyn BodyModuleInterface>>>,
        ) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
}

pub mod temp_weapon_bonus_helper {
    use crate::common::ObjectID;
    use crate::modules::UpdateSleepTime;
    use crate::object::Object;

    #[derive(Debug)]
    pub struct TempWeaponBonusHelper;

    impl TempWeaponBonusHelper {
        pub fn new(_owner_id: ObjectID) -> Self {
            Self
        }

        pub fn get_frame_to_remove(&self) -> u32 {
            0
        }

        pub fn has_active_bonus(&self) -> bool {
            false
        }

        pub fn update_in_owner(
            &mut self,
            _current_frame: u32,
            _owner: &mut Object,
        ) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
}
