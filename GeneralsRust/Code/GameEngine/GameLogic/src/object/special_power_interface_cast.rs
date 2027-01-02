//! Borrow only the concrete module that implements each special-power interface.
//! Both the type test and downcast inspect the same allocation. An adapter's
//! delegated as_any must never be mistaken for the adapter itself.
use super::special_power_module::SpecialPowerModule;
use super::special_powers::{
    BaikonurLaunchPower, CashBountyPower, CashHackSpecialPower, CleanupAreaPower,
    DefectorSpecialPower, DemoralizeSpecialPower, FireWeaponPower, OclSpecialPower, SpecialAbility,
    SpyVisionSpecialPower,
};
use crate::modules::{SpecialPowerModuleInterface,};
use game_engine::common::thing::module::Module;
use std::any::Any;

macro_rules! borrow_special_power {
    ($module:ident, $($ty:ty),+ $(,)?) => {
        $(if $module.is::<$ty>() {
            return Some($module.downcast_mut::<$ty>()?);
        })+
    };
}

pub(crate) fn module_special_power_interface(
    module: &mut dyn Module,
) -> Option<&mut dyn SpecialPowerModuleInterface> {
    let concrete = module as &mut dyn Any;
    borrow_special_power!(
        concrete,
        SpecialPowerModule,
        OclSpecialPower,
        CashHackSpecialPower,
        SpyVisionSpecialPower,
        DefectorSpecialPower,
        DemoralizeSpecialPower,
        FireWeaponPower,
        BaikonurLaunchPower,
        CleanupAreaPower,
        CashBountyPower,
        SpecialAbility,
    );
    None
}

