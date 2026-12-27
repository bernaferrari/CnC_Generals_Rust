use crate::prelude::*;

pub use generals_sim::object::misc_update_data::HelicopterSlowDeathUpdateModuleData;

#[derive(Debug, Clone, Default)]
pub struct HelicopterSlowDeathUpdate;

impl HelicopterSlowDeathUpdate {
    pub fn new(
        _thing: ThingId,
        _module_data: HelicopterSlowDeathUpdateModuleData,
        _ctx: &GameLogicContext<'_>,
    ) -> Self {
        Self
    }

    pub fn update(&mut self, _ctx: &mut UpdateContext<'_>) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }
}
