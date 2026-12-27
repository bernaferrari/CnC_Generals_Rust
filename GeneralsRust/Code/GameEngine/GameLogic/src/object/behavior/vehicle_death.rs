// ============================================================================
// Special Vehicle / Death modules
// ============================================================================

pub mod deletion_update {
    use super::*;
    pub use generals_sim::object::lifetime::DeletionUpdateModuleData;

    stub_behavior!(DeletionUpdate);
    stub_factory!(DeletionUpdateFactory, DeletionUpdate);
}

pub mod height_die_update {
    use super::*;
    pub use generals_sim::object::height_die_update::HeightDieUpdateModuleData;

    stub_behavior!(HeightDieUpdate);
    stub_factory!(HeightDieUpdateFactory, HeightDieUpdate);
}

pub mod helicopter_slow_death_behavior {
    use super::*;
    pub use generals_sim::object::slow_death_data::HelicopterSlowDeathBehaviorModuleData;

    impl crate::common::types::ModuleData for HelicopterSlowDeathBehaviorModuleData {}

    #[derive(Debug, Default, Clone, Copy)]
    pub struct HelicopterSlowDeathBehavior;

    impl HelicopterSlowDeathBehavior {
        pub fn new(_object: Arc<RwLock<Object>>, _module_data: ModuleDataHandle) -> Self {
            Self
        }
    }

    impl BehaviorModuleInterface for HelicopterSlowDeathBehavior {}
    impl UpdateModuleInterface for HelicopterSlowDeathBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_slow_death!(HelicopterSlowDeathBehavior);
    impl_noop_die!(HelicopterSlowDeathBehavior);

    stub_factory!(
        HelicopterSlowDeathBehaviorFactory,
        HelicopterSlowDeathBehavior
    );
    stub_module_wrapper!(
        HelicopterSlowDeathBehaviorModule,
        HelicopterSlowDeathBehavior
    );
}

pub mod instant_death_behavior {
    use super::*;
    pub use generals_sim::object::instant_death_behavior::InstantDeathBehaviorModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct InstantDeathBehavior;

    impl InstantDeathBehavior {
        pub fn new(_object: Arc<RwLock<Object>>, _module_data: ModuleDataHandle) -> Self {
            Self
        }

        pub(crate) fn new_for_object_id(_id: ObjectID, _data: ModuleDataHandle) -> Self {
            Self
        }
    }

    impl crate::object::die::DieModuleInterface for InstantDeathBehavior {
        fn on_die(&mut self, _object: &mut Object, _damage_info: &DamageInfo) {}
    }
}

pub mod jet_slow_death_behavior {
    use super::*;
    pub use generals_sim::object::slow_death_data::JetSlowDeathBehaviorModuleData;

    impl crate::common::types::ModuleData for JetSlowDeathBehaviorModuleData {}

    #[derive(Debug, Default, Clone, Copy)]
    pub struct JetSlowDeathBehavior;

    impl JetSlowDeathBehavior {
        pub fn new(_object: Arc<RwLock<Object>>, _module_data: ModuleDataHandle) -> Self {
            Self
        }
    }

    impl BehaviorModuleInterface for JetSlowDeathBehavior {}
    impl UpdateModuleInterface for JetSlowDeathBehavior {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }
    impl_noop_slow_death!(JetSlowDeathBehavior);
    impl_noop_die!(JetSlowDeathBehavior);

    stub_module_wrapper!(JetSlowDeathBehaviorModule, JetSlowDeathBehavior);
}

pub mod lifetime_update {
    use super::*;
    pub use generals_sim::object::lifetime::LifetimeUpdateModuleData;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct LifetimeUpdate;

    impl BehaviorModuleInterface for LifetimeUpdate {}
    impl UpdateModuleInterface for LifetimeUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    stub_factory!(LifetimeUpdateFactory, LifetimeUpdate);
    stub_module_wrapper!(LifetimeUpdateModule, LifetimeUpdate);

    impl LifetimeUpdateModule {
        pub(in crate::object) fn run_installed(
            _entry: &crate::object::ModuleEntry,
        ) -> Option<UpdateSleepTime> {
            None
        }
    }

    stub_parsed_data_factory!(lifetime_update_data_factory, LifetimeUpdateModuleData);
    stub_module_factory!(
        lifetime_update_module_factory,
        LifetimeUpdateModule,
        LifetimeUpdate,
        "LifetimeUpdate"
    );
}

pub mod neutron_blast_behavior {
    use super::*;
    pub use generals_sim::object::neutron_blast_behavior::NeutronBlastBehaviorModuleData;

    stub_behavior!(NeutronBlastBehavior);
    impl_noop_die!(NeutronBlastBehavior);
    stub_factory!(NeutronBlastBehaviorFactory, NeutronBlastBehavior);
}

pub mod neutron_missile_slow_death_update {
    use super::*;
    pub use generals_sim::object::slow_death_data::{
        BlastInfo, MAX_NEUTRON_BLASTS, NeutronMissileSlowDeathUpdateModuleData,
    };

    impl crate::common::types::ModuleData for NeutronMissileSlowDeathUpdateModuleData {}

    stub_behavior!(NeutronMissileSlowDeathUpdate);
    impl_noop_slow_death!(NeutronMissileSlowDeathUpdate);
    impl EngineModule for NeutronMissileSlowDeathUpdate {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }

        fn get_module_name_key(&self) -> NameKeyType {
            NameKeyGenerator::name_to_key("NeutronMissileSlowDeathBehavior")
        }
    }

    stub_factory!(
        NeutronMissileSlowDeathUpdateFactory,
        NeutronMissileSlowDeathUpdate
    );
    stub_module_wrapper!(
        NeutronMissileSlowDeathUpdateModule,
        NeutronMissileSlowDeathUpdate
    );

    stub_parsed_data_factory!(
        neutron_missile_slow_death_data_factory,
        NeutronMissileSlowDeathUpdateModuleData
    );

    pub fn neutron_missile_slow_death_module_factory(
        _thing: Arc<dyn ModuleThing>,
        _module_data: ModuleDataHandle,
    ) -> Box<dyn EngineModule> {
        Box::new(NeutronMissileSlowDeathUpdate)
    }
}

pub mod structure_collapse_update {
    use super::*;
    pub use generals_sim::object::structure_collapse_update::{
        SC_PHASE_COUNT, StructureCollapsePhaseType, StructureCollapseUpdateModuleData,
    };

    impl crate::common::types::ModuleData for StructureCollapseUpdateModuleData {}

    stub_behavior!(StructureCollapseUpdate);
    impl_noop_die!(StructureCollapseUpdate);
    stub_factory!(StructureCollapseUpdateFactory, StructureCollapseUpdate);
    stub_module_wrapper!(StructureCollapseUpdateModule, StructureCollapseUpdate);
}

pub mod structure_topple_update {
    use super::*;
    pub use generals_sim::object::structure_topple_update::{
        AngleFXInfo, FXBoneInfo, StructureTopplePhaseType, StructureToppleUpdateModuleData,
    };

    impl crate::common::types::ModuleData for StructureToppleUpdateModuleData {}

    stub_behavior!(StructureToppleUpdate);
    impl_noop_die!(StructureToppleUpdate);
    stub_factory!(StructureToppleUpdateFactory, StructureToppleUpdate);
    stub_module_wrapper!(StructureToppleUpdateModule, StructureToppleUpdate);
}

pub mod topple_update {
    use super::*;
    pub use generals_sim::object::topple_update::ToppleUpdateModuleData;

    pub const TOPPLE_OPTIONS_NONE: u32 = 0x0000_0000;
    pub const TOPPLE_OPTIONS_NO_BOUNCE: u32 = 0x0000_0001;
    pub const TOPPLE_OPTIONS_NO_FX: u32 = 0x0000_0002;

    impl crate::common::types::ModuleData for ToppleUpdateModuleData {}

    stub_update!(ToppleUpdate, ToppleUpdateFactory, ToppleUpdateModule);

    stub_parsed_data_factory!(topple_update_data_factory, ToppleUpdateModuleData);
    stub_module_factory!(
        topple_update_module_factory,
        ToppleUpdateModule,
        ToppleUpdate,
        "ToppleUpdate"
    );
}
