// ============================================================================
// Special Vehicle / Death modules
// ============================================================================

pub mod deletion_update {
    
    pub(crate) use generals_sim::object::lifetime::DeletionUpdateModuleData;
}

pub mod height_die_update {
    
    pub(crate) use generals_sim::object::height_die_update::HeightDieUpdateModuleData;
}

pub mod helicopter_slow_death_behavior {
    
    pub(crate) use generals_sim::object::slow_death_data::HelicopterSlowDeathBehaviorModuleData;


}

pub mod instant_death_behavior {
    
    pub(crate) use generals_sim::object::instant_death_behavior::InstantDeathBehaviorModuleData;
}

pub mod jet_slow_death_behavior {
    
    pub(crate) use generals_sim::object::slow_death_data::JetSlowDeathBehaviorModuleData;


}

pub mod lifetime_update {
    
    pub(crate) use generals_sim::object::lifetime::LifetimeUpdateModuleData;
}

pub mod neutron_blast_behavior {
    
    pub(crate) use generals_sim::object::neutron_blast_behavior::NeutronBlastBehaviorModuleData;

}

pub mod neutron_missile_slow_death_update {
    
    
pub(crate) use generals_sim::object::slow_death_data::NeutronMissileSlowDeathUpdateModuleData;


}

pub mod structure_collapse_update {
    
    
pub(crate) use generals_sim::object::structure_collapse_update::StructureCollapseUpdateModuleData;


}

pub mod structure_topple_update {
    
    
pub(crate) use generals_sim::object::structure_topple_update::StructureToppleUpdateModuleData;


}

pub mod topple_update {
    
    pub(crate) use generals_sim::object::topple_update::ToppleUpdateModuleData;

}
