// ============================================================================
// Weapon / Misc Update modules
// ============================================================================

pub mod checkpoint_update {
    
    pub(crate) use generals_sim::object::proximity_updates::CheckpointUpdateModuleData;
}

pub mod demo_trap_update {
    
    pub(crate) use generals_sim::object::demo_trap_update::DemoTrapUpdateModuleData;
}

pub mod dynamic_geometry_info_update {
    
    
pub(crate) use generals_sim::object::dynamic_geometry_info_update::DynamicGeometryInfoUpdateModuleData;
}

pub mod dynamic_shroud_clearing_range_update {
    
    
    
    pub(crate) use generals_sim::object::dynamic_shroud_clearing_range_update::DynamicShroudClearingRangeUpdateModuleData;

}

pub mod fire_ocl_after_weapon_cooldown_update {
    
    pub(crate) use generals_sim::object::fire_ocl_after_weapon_cooldown_update::FireOCLAfterWeaponCooldownUpdateModuleData;
}

pub mod firestorm_dynamic_geometry_info_update {
    
    
    pub(crate) use generals_sim::object::firestorm_dynamic_geometry_info_update::FirestormDynamicGeometryInfoUpdateModuleData;
}

pub mod float_update {
    
}

pub mod missile_launcher_building_update {
    
    pub(crate) use generals_sim::object::missile_launcher_building_update::MissileLauncherBuildingUpdateModuleData;

}

pub mod particle_uplink_cannon_update {
    
    
pub(crate) use generals_sim::object::particle_uplink_cannon_update::ParticleUplinkCannonUpdateModuleData;

}

pub mod point_defense_laser_update {
    
    pub(crate) use generals_sim::object::point_defense_laser_update::PointDefenseLaserUpdateModuleData;
}

pub mod projectile_stream_update {
    
    pub(crate) use generals_sim::object::projectile_stream_update::ProjectileStreamUpdateModuleData;
}

pub mod prone_update {
    
}

pub mod radius_decal_update {
    
    pub(crate) use generals_sim::object::radius_decal_update::RadiusDecalUpdateModuleData;
}

pub mod smart_bomb_target_homing_update {
    
    pub(crate) use generals_sim::object::smart_bomb_target_homing_update::SmartBombTargetHomingUpdateModuleData;
}

pub mod spectre_gunship_deployment_update {
    
    
pub(crate) use generals_sim::object::spectre_gunship_deployment_update::SpectreGunshipDeploymentUpdateModuleData;

}

pub mod spectre_gunship_update {
    
    pub(crate) use generals_sim::object::spectre_gunship_update::SpectreGunshipUpdateModuleData;

}

pub mod sticky_bomb_update {
    
    pub(crate) use generals_sim::object::sticky_bomb_update::StickyBombUpdateModuleData;

}

pub mod wave_guide_update {
    
    pub(crate) use generals_sim::object::wave_guide_update::WaveGuideUpdateModuleData;
}

pub mod weapon_bonus_update {
    
    pub(crate) use generals_sim::object::weapon_bonus_update::WeaponBonusUpdateModuleData;
}
