//! Object helper module stubs.

pub(crate) use game_engine::common::thing::update_module::UpdateSleepTime;

pub(crate) use object_defection_helper::ObjectDefectionHelper;
pub(crate) use object_repulsor_helper::ObjectRepulsorHelper;
pub(crate) use object_smc_helper::ObjectSMCHelper;
pub(crate) use object_weapon_status_helper::ObjectWeaponStatusHelper;
pub(crate) use status_damage_helper::StatusDamageHelper;
pub(crate) use subdual_damage_helper::SubdualDamageHelper;
pub(crate) use temp_weapon_bonus_helper::TempWeaponBonusHelper;

pub mod object_defection_helper {

    #[derive(Debug)]
    pub(crate) struct ObjectDefectionHelper;

    impl ObjectDefectionHelper {
        pub(crate) fn new() -> Self {
            Self
        }
    }

    impl Default for ObjectDefectionHelper {
        fn default() -> Self {
            Self::new()
        }
    }
}

pub mod object_helper {
    
    
    
}

pub mod object_repulsor_helper {
    #[derive(Debug)]
    pub(crate) struct ObjectRepulsorHelper;

    impl ObjectRepulsorHelper {
        pub(crate) fn new() -> Self {
            Self
        }

        pub(crate) fn wake_for_clear(&mut self, _current_frame: u32) {}
    }

    impl Default for ObjectRepulsorHelper {
        fn default() -> Self {
            Self::new()
        }
    }
}

pub mod object_smc_helper {
    #[derive(Debug)]
    pub(crate) struct ObjectSMCHelper;

    impl ObjectSMCHelper {
        pub(crate) fn new() -> Self {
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
    pub(crate) struct ObjectWeaponStatusHelper;

    impl ObjectWeaponStatusHelper {
    }
}

pub mod status_damage_helper {
    
    
    

    #[derive(Debug)]
    pub(crate) struct StatusDamageHelper;

    impl StatusDamageHelper {
    }
}

pub mod subdual_damage_helper {
    
    
    
    

    #[derive(Debug)]
    pub(crate) struct SubdualDamageHelper;

    impl SubdualDamageHelper {
    }
}

pub mod temp_weapon_bonus_helper {
    
    
    

    #[derive(Debug)]
    pub(crate) struct TempWeaponBonusHelper;

    impl TempWeaponBonusHelper {
    }
}
