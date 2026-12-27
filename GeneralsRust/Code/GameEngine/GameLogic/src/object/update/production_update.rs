use crate::prelude::*;

pub use generals_sim::object::misc_update_data::{ProductionUpdateModuleData, QuantityModifier};

pub type ProductionID = u32;
pub const PRODUCTIONID_INVALID: ProductionID = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductionType {
    Invalid,
    Unit,
    Upgrade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanMakeType {
    Ok,
    QueueFull,
    ParkingPlacesFull,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitDoorType {
    NoneAvailable,
    NoneNeeded,
    Door(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeStatus {
    InProduction,
    Complete,
}

#[derive(Debug, Clone)]
pub struct ProductionEntry {
    pub production_type: ProductionType,
    pub object_to_produce: Option<ThingTemplateId>,
    pub upgrade_to_research: Option<UpgradeTemplateId>,
    pub production_id: ProductionID,
    pub percent_complete: f32,
    pub frames_under_construction: i32,
    pub production_quantity_total: i32,
    pub production_quantity_produced: i32,
    pub exit_door: ExitDoorType,
}

impl Default for ProductionEntry {
    fn default() -> Self {
        Self::new()
    }
}

impl ProductionEntry {
    pub fn new() -> Self {
        Self {
            production_type: ProductionType::Invalid,
            object_to_produce: None,
            upgrade_to_research: None,
            production_id: PRODUCTIONID_INVALID,
            percent_complete: 0.0,
            frames_under_construction: 0,
            production_quantity_total: 1,
            production_quantity_produced: 0,
            exit_door: ExitDoorType::NoneAvailable,
        }
    }

    pub fn one_production_successful(&mut self) {
        self.production_quantity_produced += 1;
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProductionUpdate;

impl ProductionUpdate {
    pub fn new(_thing: ThingId, _module_data: ProductionUpdateModuleData) -> Self {
        Self
    }

    pub fn can_queue_create_unit(
        &self,
        _unit_type: &dyn ThingTemplate,
        _ctx: &UpdateContext<'_>,
    ) -> CanMakeType {
        CanMakeType::Ok
    }

    pub fn queue_upgrade(
        &mut self,
        _upgrade: &UpgradeTemplate,
        _ctx: &mut UpdateContext<'_>,
    ) -> bool {
        false
    }

    pub fn cancel_upgrade(&mut self, _upgrade: &UpgradeTemplate, _ctx: &mut UpdateContext<'_>) {}

    pub fn queue_create_unit(
        &mut self,
        _unit_type: &dyn ThingTemplate,
        _production_id: ProductionID,
        _ctx: &mut UpdateContext<'_>,
    ) -> bool {
        false
    }

    pub fn update(&mut self, _ctx: &mut UpdateContext<'_>) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }

    pub fn on_die(&mut self, _damage_info: &DamageInfo, _ctx: &mut UpdateContext<'_>) {}

    pub fn set_hold_door_open(
        &mut self,
        _exit_door: ExitDoorType,
        _hold_it: bool,
        _ctx: &UpdateContext<'_>,
    ) {
    }
}
