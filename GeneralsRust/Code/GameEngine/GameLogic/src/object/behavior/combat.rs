// ============================================================================
// Combat / Weapon behaviors
// ============================================================================

pub mod countermeasures_behavior {
    use super::*;
    pub use generals_sim::object::countermeasures_behavior::CountermeasuresBehaviorModuleData;

    pub type ObjectId = ObjectID;
    pub const INVALID_OBJECT_ID: ObjectId = INVALID_ID;

    stub_behavior!(CountermeasuresBehavior);
    impl CountermeasuresBehaviorInterface for CountermeasuresBehavior {}
    stub_factory!(CountermeasuresBehaviorFactory, CountermeasuresBehavior);
    stub_module_wrapper!(CountermeasuresBehaviorModule, CountermeasuresBehavior);
}

pub mod flight_deck_behavior {
    use super::*;
    pub use generals_sim::object::flight_deck_behavior::{
        FlightDeckBehaviorModuleData, MAX_RUNWAYS, RunwayDefinition,
    };

    pub const INVALID_OBJECT_ID: ObjectID = INVALID_ID;

    stub_behavior!(FlightDeckBehavior);
    impl FlightDeckBehavior {
        pub fn ai_do_command(
            &mut self,
            _cmd: crate::ai::AiCommandType,
            _pos: Option<Coord3D>,
            _obj: Option<ObjectID>,
            _cmd_source: CommandSourceType,
        ) {
        }
    }
    impl ParkingPlaceOwnerControlInterface for FlightDeckBehavior {
        fn defect_all_parked_units(
            &mut self,
            _new_team: Arc<RwLock<Team>>,
            _detection_time: UnsignedInt,
        ) {
        }
    }
    stub_factory!(FlightDeckBehaviorFactory, FlightDeckBehavior);
    stub_module_wrapper!(FlightDeckBehaviorModule, FlightDeckBehavior);
}

pub mod generate_minefield_behavior {
    use super::*;
    use game_engine::common::thing::update_module::OwnedMinefieldServices;
    pub use generals_sim::object::generate_minefield_behavior::GenerateMinefieldBehaviorModuleData;

    pub type ObjectId = u32;
    pub const INVALID_OBJECT_ID: ObjectId = 0;
    pub type BehaviorResult<T> = Result<T, BehaviorError>;

    #[derive(Debug, Clone)]
    pub enum BehaviorError {
        ObjectNotFound { id: ObjectId },
        MineTemplateNotFound { template: String },
        InvalidPosition,
        NoSpaceAvailable,
        ServiceUnavailable(String),
        MinefieldAlreadyGenerated,
    }

    impl std::fmt::Display for BehaviorError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{self:?}")
        }
    }

    impl std::error::Error for BehaviorError {}

    pub(crate) trait MinefieldPlacement {}

    #[derive(Debug, Default, Clone, Copy)]
    pub struct GenerateMinefieldBehavior;

    impl GenerateMinefieldBehavior {
        pub fn new_with_module_data(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }

        pub(crate) fn update_upgrade_owned(
            &mut self,
            _owner_has_upgrade: bool,
            _services: &mut dyn MinefieldPlacement,
        ) -> BehaviorResult<UpdateSleepTime> {
            Ok(UpdateSleepTime::Forever)
        }

        pub(crate) fn update_scheduled_owned(
            &mut self,
            _services: &mut dyn OwnedMinefieldServices,
        ) -> BehaviorResult<UpdateSleepTime> {
            Ok(UpdateSleepTime::Forever)
        }
    }

    impl BehaviorModuleInterface for GenerateMinefieldBehavior {}
    impl UpdateModuleInterface for GenerateMinefieldBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_die!(GenerateMinefieldBehavior);

    stub_factory!(GenerateMinefieldBehaviorFactory, GenerateMinefieldBehavior);
    stub_module_wrapper!(GenerateMinefieldBehaviorModule, GenerateMinefieldBehavior);
}

pub mod minefield_behavior {
    use super::*;
    pub use generals_sim::object::minefield_behavior::MinefieldBehaviorModuleData;

    impl crate::common::types::ModuleData for MinefieldBehaviorModuleData {}

    #[derive(Debug, Default, Clone, Copy)]
    pub struct MinefieldBehavior;

    impl MinefieldBehavior {
        pub(crate) fn new_with_birth_frame(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
            _module_birth_frame: Option<u32>,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }
    }

    impl BehaviorModuleInterface for MinefieldBehavior {}
    impl UpdateModuleInterface for MinefieldBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_damage!(MinefieldBehavior);
    impl_noop_die!(MinefieldBehavior);
    impl LandMineInterface for MinefieldBehavior {
        fn set_scoot_parms(&mut self, _start: &Coord3D, _end: &Coord3D) {}
        fn disarm(&mut self) {}
    }

    stub_factory!(MinefieldBehaviorFactory, MinefieldBehavior);
    stub_module_wrapper!(MinefieldBehaviorModule, MinefieldBehavior);
}

pub mod rebuild_hole_behavior {
    use super::*;
    pub use generals_sim::object::rebuild_hole_behavior::RebuildHoleBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct RebuildHoleBehavior;

    impl RebuildHoleBehavior {
        pub fn from_module_thing(
            _thing: Arc<dyn ModuleThing>,
            _module_data: ModuleDataHandle,
        ) -> Self {
            Self
        }

        pub(crate) fn take_worker_for_destructor(&mut self) -> Option<ObjectID> {
            None
        }
    }

    impl BehaviorModuleInterface for RebuildHoleBehavior {}
    impl UpdateModuleInterface for RebuildHoleBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl RebuildHoleBehaviorInterface for RebuildHoleBehavior {
        fn start_rebuild_process(
            &mut self,
            _rebuild_template: Arc<dyn crate::common::ThingTemplate>,
            _spawner_id: ObjectID,
        ) {
        }
        fn get_spawner_id(&self) -> ObjectID {
            INVALID_ID
        }
        fn get_reconstructed_building_id(&self) -> ObjectID {
            INVALID_ID
        }
        fn get_rebuild_template(&self) -> Option<Arc<dyn crate::common::ThingTemplate>> {
            None
        }
    }

    stub_module_wrapper!(RebuildHoleBehaviorModule, RebuildHoleBehavior);
}
