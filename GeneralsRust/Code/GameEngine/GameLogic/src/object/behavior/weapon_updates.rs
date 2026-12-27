// ============================================================================
// Weapon / Misc Update modules
// ============================================================================

pub mod checkpoint_update {
    use super::*;
    pub use generals_sim::object::proximity_updates::CheckpointUpdateModuleData;

    stub_behavior!(CheckpointUpdate);
    stub_factory!(CheckpointUpdateFactory, CheckpointUpdate);
}

pub mod demo_trap_update {
    use super::*;
    pub use generals_sim::object::demo_trap_update::DemoTrapUpdateModuleData;

    stub_update!(DemoTrapUpdate, DemoTrapUpdateFactory, DemoTrapUpdateModule);

    stub_parsed_data_factory!(demo_trap_update_data_factory, DemoTrapUpdateModuleData);
    stub_module_factory!(
        demo_trap_update_module_factory,
        DemoTrapUpdateModule,
        DemoTrapUpdate,
        "DemoTrapUpdate"
    );
}

pub mod dynamic_geometry_info_update {
    use super::*;
    pub use generals_sim::object::dynamic_geometry_info_update::{
        DYNAMIC_GEOMETRY_INFO_UPDATE_FIELDS, DynamicGeometryInfoUpdateModuleData,
    };

    #[derive(Debug, Default, Clone, Copy)]
    pub struct DynamicGeometryInfoUpdate;

    impl DynamicGeometryInfoUpdate {
        pub fn new(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }

        pub(crate) fn new_with_birth_frame(
            _object: Arc<RwLock<Object>>,
            _module_data: ModuleDataHandle,
            _birth_frame: Option<u32>,
        ) -> Result<Self, BoxErr> {
            Ok(Self)
        }
    }

    impl BehaviorModuleInterface for DynamicGeometryInfoUpdate {}
    impl UpdateModuleInterface for DynamicGeometryInfoUpdate {
        fn update_simple(&mut self) -> UpdateSleepTime {
            UpdateSleepTime::Forever
        }
    }

    stub_factory!(DynamicGeometryInfoUpdateFactory, DynamicGeometryInfoUpdate);
}

pub mod dynamic_shroud_clearing_range_update {
    use super::*;
    use game_engine::common::thing::module::DynamicShroudClearingRangeUpdateConfig;
    pub use generals_sim::object::dynamic_shroud::DynamicShroudState as DSCRUState;
    pub use generals_sim::object::dynamic_shroud_clearing_range_update::DynamicShroudClearingRangeUpdateModuleData;

    impl crate::common::types::ModuleData for DynamicShroudClearingRangeUpdateModuleData {
        fn get_dynamic_shroud_clearing_range_update_config(
            &self,
        ) -> Option<DynamicShroudClearingRangeUpdateConfig> {
            Some(self.to_config())
        }
    }

    stub_update!(
        DynamicShroudClearingRangeUpdate,
        DynamicShroudClearingRangeUpdateFactory,
        DynamicShroudClearingRangeUpdateModule
    );
}

pub mod fire_ocl_after_weapon_cooldown_update {
    use super::*;
    pub use generals_sim::object::fire_ocl_after_weapon_cooldown_update::FireOCLAfterWeaponCooldownUpdateModuleData;

    stub_update!(
        FireOCLAfterWeaponCooldownUpdate,
        FireOCLAfterWeaponCooldownUpdateFactory,
        FireOCLAfterWeaponCooldownUpdateModule
    );
}

pub mod firestorm_dynamic_geometry_info_update {
    use super::*;
    pub use generals_sim::helix_napalm::FIRESTORM_SYSTEMS as MAX_FIRESTORM_SYSTEMS;
    pub use generals_sim::object::firestorm_dynamic_geometry_info_update::FirestormDynamicGeometryInfoUpdateModuleData;

    pub const INVALID_PARTICLE_SYSTEM_ID: u32 = 0;

    stub_behavior!(FirestormDynamicGeometryInfoUpdate);
    stub_factory!(
        FirestormDynamicGeometryInfoUpdateFactory,
        FirestormDynamicGeometryInfoUpdate
    );
}

pub mod float_update {
    use super::*;
    stub_update!(FloatUpdate, FloatUpdateFactory, FloatUpdateModule);
}

pub mod missile_launcher_building_update {
    use super::*;
    pub use generals_sim::object::missile_launcher_building_update::MissileLauncherBuildingUpdateModuleData;

    stub_behavior!(MissileLauncherBuildingUpdate);
    impl_noop_special_power_update!(MissileLauncherBuildingUpdate);
    stub_factory!(
        MissileLauncherBuildingUpdateFactory,
        MissileLauncherBuildingUpdate
    );
    stub_module_wrapper!(
        MissileLauncherBuildingUpdateModule,
        MissileLauncherBuildingUpdate
    );
}

pub mod particle_uplink_cannon_update {
    use super::*;
    pub use generals_sim::object::particle_uplink_cannon_update::{
        PARTICLE_UPLINK_CANNON_UPDATE_FIELDS, ParticleUplinkCannonUpdateModuleData,
    };

    stub_behavior!(ParticleUplinkCannonUpdate);
    impl_noop_special_power_update!(ParticleUplinkCannonUpdate);
    stub_factory!(
        ParticleUplinkCannonUpdateFactory,
        ParticleUplinkCannonUpdate
    );
    stub_module_wrapper!(ParticleUplinkCannonUpdateModule, ParticleUplinkCannonUpdate);
}

pub mod point_defense_laser_update {
    use super::*;
    pub use generals_sim::object::point_defense_laser_update::PointDefenseLaserUpdateModuleData;

    stub_update!(
        PointDefenseLaserUpdate,
        PointDefenseLaserUpdateFactory,
        PointDefenseLaserUpdateModule
    );

    stub_parsed_data_factory!(
        point_defense_laser_update_data_factory,
        PointDefenseLaserUpdateModuleData
    );
    stub_module_factory!(
        point_defense_laser_update_module_factory,
        PointDefenseLaserUpdateModule,
        PointDefenseLaserUpdate,
        "PointDefenseLaserUpdate"
    );
}

pub mod projectile_stream_update {
    use super::*;
    pub use generals_sim::object::projectile_stream_update::ProjectileStreamUpdateModuleData;

    pub const MAX_PROJECTILE_STREAM: usize = 20;

    pub trait ProjectileStreamUpdateInterface {
        fn set_position(&mut self, new_position: &Coord3D);
        fn add_projectile(
            &mut self,
            source_id: ObjectID,
            new_id: ObjectID,
            victim_id: ObjectID,
            victim_pos: Option<&Coord3D>,
        );
    }

    stub_behavior!(ProjectileStreamUpdate);
    impl ProjectileStreamUpdateInterface for ProjectileStreamUpdate {
        fn set_position(&mut self, _new_position: &Coord3D) {}
        fn add_projectile(
            &mut self,
            _source_id: ObjectID,
            _new_id: ObjectID,
            _victim_id: ObjectID,
            _victim_pos: Option<&Coord3D>,
        ) {
        }
    }
    stub_factory!(ProjectileStreamUpdateFactory, ProjectileStreamUpdate);
    stub_module_wrapper!(ProjectileStreamUpdateModule, ProjectileStreamUpdate);

    stub_parsed_data_factory!(
        projectile_stream_update_data_factory,
        ProjectileStreamUpdateModuleData
    );
    stub_module_factory!(
        projectile_stream_update_module_factory,
        ProjectileStreamUpdateModule,
        ProjectileStreamUpdate,
        "ProjectileStreamUpdate"
    );
}

pub mod prone_update {
    use super::*;

    pub trait ProneUpdateInterface {
        fn go_prone(&mut self, damage_dealt: i32);
    }

    stub_behavior!(ProneUpdate);
    impl ProneUpdateInterface for ProneUpdate {
        fn go_prone(&mut self, _damage_dealt: i32) {}
    }
    stub_factory!(ProneUpdateFactory, ProneUpdate);
    stub_module_wrapper!(ProneUpdateModule, ProneUpdate);
}

pub mod radius_decal_update {
    use super::*;
    pub use generals_sim::object::radius_decal_update::RadiusDecalUpdateModuleData;

    pub trait RadiusDecalUpdateInterface {
        fn create_radius_decal(
            &mut self,
            template: &crate::common::RadiusDecalTemplate,
            radius: Real,
            pos: &Coord3D,
        );
        fn kill_when_no_longer_attacking(&mut self, value: bool);
        fn kill_radius_decal(&mut self);
    }

    stub_behavior!(RadiusDecalUpdate);
    impl RadiusDecalUpdateInterface for RadiusDecalUpdate {
        fn create_radius_decal(
            &mut self,
            _template: &crate::common::RadiusDecalTemplate,
            _radius: Real,
            _pos: &Coord3D,
        ) {
        }
        fn kill_when_no_longer_attacking(&mut self, _value: bool) {}
        fn kill_radius_decal(&mut self) {}
    }
    stub_factory!(RadiusDecalUpdateFactory, RadiusDecalUpdate);
    stub_module_wrapper!(RadiusDecalUpdateModule, RadiusDecalUpdate);

    pub fn radius_decal_update_data_factory(_ini: Option<&mut INI>) -> Box<dyn EngineModuleData> {
        Box::new(RadiusDecalUpdateModuleData::default())
    }
    stub_module_factory!(
        radius_decal_update_module_factory,
        RadiusDecalUpdateModule,
        RadiusDecalUpdate,
        "RadiusDecalUpdate"
    );
}

pub mod smart_bomb_target_homing_update {
    use super::*;
    pub use generals_sim::object::smart_bomb_target_homing_update::SmartBombTargetHomingUpdateModuleData;

    pub trait SmartBombTargetHomingUpdateInterface {
        fn set_target_position(&mut self, target: &Coord3D);
    }

    stub_behavior!(SmartBombTargetHomingUpdate);
    impl SmartBombTargetHomingUpdateInterface for SmartBombTargetHomingUpdate {
        fn set_target_position(&mut self, _target: &Coord3D) {}
    }
    stub_factory!(
        SmartBombTargetHomingUpdateFactory,
        SmartBombTargetHomingUpdate
    );
    stub_module_wrapper!(
        SmartBombTargetHomingUpdateModule,
        SmartBombTargetHomingUpdate
    );

    stub_parsed_data_factory!(
        smart_bomb_target_homing_update_data_factory,
        SmartBombTargetHomingUpdateModuleData
    );
    stub_module_factory!(
        smart_bomb_target_homing_update_module_factory,
        SmartBombTargetHomingUpdateModule,
        SmartBombTargetHomingUpdate,
        "SmartBombTargetHomingUpdate"
    );
}

pub mod spectre_gunship_deployment_update {
    use super::*;
    pub use generals_sim::object::spectre_gunship_deployment_update::{
        GUNSHIP_CREATE_LOC_NAMES, GUNSHIP_CREATE_LOC_TYPES, GunshipCreateLocType,
        SpectreGunshipDeploymentUpdateModuleData,
    };

    stub_behavior!(SpectreGunshipDeploymentUpdate);
    impl_noop_special_power_update!(SpectreGunshipDeploymentUpdate);
    stub_factory!(
        SpectreGunshipDeploymentUpdateFactory,
        SpectreGunshipDeploymentUpdate
    );
    stub_module_wrapper!(
        SpectreGunshipDeploymentUpdateModule,
        SpectreGunshipDeploymentUpdate
    );
}

pub mod spectre_gunship_update {
    use super::*;
    pub use generals_sim::object::spectre_gunship_update::SpectreGunshipUpdateModuleData;

    stub_behavior!(SpectreGunshipUpdate);
    impl_noop_special_power_update!(SpectreGunshipUpdate);
    stub_factory!(SpectreGunshipUpdateFactory, SpectreGunshipUpdate);
    stub_module_wrapper!(SpectreGunshipUpdateModule, SpectreGunshipUpdate);
}

pub mod sticky_bomb_update {
    use super::*;
    pub use generals_sim::object::sticky_bomb_update::StickyBombUpdateModuleData;

    impl crate::common::types::ModuleData for StickyBombUpdateModuleData {}

    stub_update!(
        StickyBombUpdate,
        StickyBombUpdateFactory,
        StickyBombUpdateModule
    );

    stub_parsed_data_factory!(sticky_bomb_update_data_factory, StickyBombUpdateModuleData);
    stub_module_factory!(
        sticky_bomb_update_module_factory,
        StickyBombUpdateModule,
        StickyBombUpdate,
        "StickyBombUpdate"
    );
}

pub mod wave_guide_update {
    use super::*;
    pub use generals_sim::object::wave_guide_update::WaveGuideUpdateModuleData;

    stub_behavior!(WaveGuideUpdate);
    stub_factory!(WaveGuideUpdateFactory, WaveGuideUpdate);
}

pub mod weapon_bonus_update {
    use super::*;
    pub use generals_sim::object::weapon_bonus_update::WeaponBonusUpdateModuleData;

    stub_update!(
        WeaponBonusUpdate,
        WeaponBonusUpdateFactory,
        WeaponBonusUpdateModule
    );
}
