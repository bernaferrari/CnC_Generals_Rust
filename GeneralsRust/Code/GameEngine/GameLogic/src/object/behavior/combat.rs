// ============================================================================
// Combat / Weapon behaviors
// ============================================================================

pub mod countermeasures_behavior {
    
    pub(crate) use generals_sim::object::countermeasures_behavior::CountermeasuresBehaviorModuleData;
}

pub mod flight_deck_behavior {
    
    pub(crate) use generals_sim::object::flight_deck_behavior::FlightDeckBehaviorModuleData;
}

pub mod generate_minefield_behavior {
    use super::*;
    
    pub(crate) use generals_sim::object::generate_minefield_behavior::GenerateMinefieldBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub(crate) struct GenerateMinefieldBehavior;

    impl GenerateMinefieldBehavior {
    }

    impl BehaviorModuleInterface for GenerateMinefieldBehavior {}
    impl UpdateModuleInterface for GenerateMinefieldBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    stub_factory!(GenerateMinefieldBehaviorFactory, GenerateMinefieldBehavior);
}

pub mod minefield_behavior {
    use super::*;
    pub(crate) use generals_sim::object::minefield_behavior::MinefieldBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub(crate) struct MinefieldBehavior;

    impl MinefieldBehavior {
    }

    impl BehaviorModuleInterface for MinefieldBehavior {}
    impl UpdateModuleInterface for MinefieldBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    stub_factory!(MinefieldBehaviorFactory, MinefieldBehavior);
}

pub mod rebuild_hole_behavior {
    
    pub(crate) use generals_sim::object::rebuild_hole_behavior::RebuildHoleBehaviorModuleData;
}
