//! Borrow only the concrete module that implements each special-power interface.
//! Both the type test and downcast inspect the same allocation. An adapter's
//! delegated as_any must never be mistaken for the adapter itself.
use super::special_power_module::SpecialPowerModule;
use super::special_powers::{
    BaikonurLaunchPower, CashBountyPower, CashHackSpecialPower, CleanupAreaPower,
    DefectorSpecialPower, DemoralizeSpecialPower, FireWeaponPower, OclSpecialPower, SpecialAbility,
    SpyVisionSpecialPower,
};
use super::update::special_power_update::SpecialPowerUpdateModule;
use crate::modules::{SpecialPowerModuleInterface, SpecialPowerUpdateInterface};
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

pub(crate) fn module_special_power_update_interface(
    module: &mut dyn Module,
) -> Option<&mut dyn SpecialPowerUpdateInterface> {
    let concrete = module as &mut dyn Any;
    borrow_special_power!(concrete, SpecialPowerUpdateModule);
    // Update wrappers expose the interface on the installed behavior.
    macro_rules! borrow_updates {
        ($($ty:ty),+ $(,)?) => {
            $(if concrete.is::<$ty>() {
                return Some(concrete.downcast_mut::<$ty>()?.behavior_mut());
            })+
        };
    }
    borrow_updates!(
        super::behavior::special_ability_update::SpecialAbilityUpdateModule,
        super::behavior::spectre_gunship_update::SpectreGunshipUpdateModule,
        super::behavior::spectre_gunship_deployment_update::SpectreGunshipDeploymentUpdateModule,
        super::behavior::particle_uplink_cannon_update::ParticleUplinkCannonUpdateModule,
        super::behavior::battle_plan_update::BattlePlanUpdateModule,
        super::behavior::missile_launcher_building_update::MissileLauncherBuildingUpdateModule,
    );
    None
}
