//! Die / slow-death module factories.
//! Split from `contain_module_overrides.rs`. Factory names stay identical.

use super::body::{parse_instant_death_behavior_data, parse_slow_death_behavior_data};
use super::helpers::*;
use super::*;

pub(super) fn parse_die_data(ini: &mut INI, data: &mut DieModuleData) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_upgrade_die_data(
    ini: &mut INI,
    data: &mut UpgradeDieModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_create_object_die_data(
    ini: &mut INI,
    data: &mut CreateObjectDieModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_create_crate_die_data(
    ini: &mut INI,
    data: &mut CreateCrateDieModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_fx_list_die_data(
    ini: &mut INI,
    data: &mut FXListDieModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_crush_die_data(
    ini: &mut INI,
    data: &mut CrushDieModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_eject_pilot_die_data(
    ini: &mut INI,
    data: &mut EjectPilotDieModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_rebuild_hole_expose_die_data(
    ini: &mut INI,
    data: &mut RebuildHoleExposeDieModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_special_power_completion_die_data(
    ini: &mut INI,
    data: &mut SpecialPowerCompletionDieModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_dam_die_data(ini: &mut INI, data: &mut DamDieModuleData) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn build_die_module(
    module_name: &str,
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
    create_die: fn(Arc<RwLock<crate::object::Object>>, ModuleDataHandle) -> Box<dyn DieModuleInterface>,
) -> Box<dyn Module> {
    let object_id = resolve_owner_id(&thing);
    let Some(object) = TheGameLogic::find_object_by_id(object_id) else {
        return missing_owner_module(module_name, module_data);
    };
    let die_module = create_die(Arc::clone(&object), module_data.clone());
    Box::new(DieModuleWrapper::new(
        &AsciiString::from(module_name),
        module_data,
        object,
        die_module,
    ))
}

macro_rules! die_factories {
    (
        $data_factory:ident,
        $module_factory:ident,
        $data_ty:ty,
        $module_name:literal,
        $die_ty:ty,
        $parse_data:expr
    ) => {
        pub(super) fn $data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
            let mut data = <$data_ty>::default();
            if let Some(ini) = ini {
                if let Err(err) = $parse_data(ini, &mut data) {
                    warn!("Failed to parse {} module data: {}", $module_name, err);
                }
            }
            Box::new(data)
        }

        pub(super) fn $module_factory(
            thing: Arc<dyn ModuleThing>,
            module_data: ModuleDataHandle,
        ) -> Box<dyn Module> {
            build_die_module(
                $module_name,
                thing,
                module_data,
                |object, data| Box::new(<$die_ty>::new(object, data)),
            )
        }
    };
}

#[derive(Debug)]
struct NoopDieModule;

impl NoopDieModule {
    fn new(_object: Arc<RwLock<crate::object::Object>>, _module_data: ModuleDataHandle) -> Self {
        Self
    }
}

impl DieModuleInterface for NoopDieModule {
    fn on_die(
        &mut self,
        _object: &mut crate::object::Object,
        _damage_info: &crate::damage::DamageInfo,
    ) {
    }
}

die_factories!(
    destroy_die_module_data_factory,
    destroy_die_module_factory,
    DieModuleData,
    "DestroyDie",
    NoopDieModule,
    parse_die_data
);
die_factories!(
    keep_object_die_module_data_factory,
    keep_object_die_module_factory,
    DieModuleData,
    "KeepObjectDie",
    NoopDieModule,
    parse_die_data
);
die_factories!(
    upgrade_die_module_data_factory,
    upgrade_die_module_factory,
    UpgradeDieModuleData,
    "UpgradeDie",
    NoopDieModule,
    parse_upgrade_die_data
);
die_factories!(
    create_object_die_module_data_factory,
    create_object_die_module_factory,
    CreateObjectDieModuleData,
    "CreateObjectDie",
    NoopDieModule,
    parse_create_object_die_data
);
die_factories!(
    create_crate_die_module_data_factory,
    create_crate_die_module_factory,
    CreateCrateDieModuleData,
    "CreateCrateDie",
    NoopDieModule,
    parse_create_crate_die_data
);
die_factories!(
    fx_list_die_module_data_factory,
    fx_list_die_module_factory,
    FXListDieModuleData,
    "FXListDie",
    NoopDieModule,
    parse_fx_list_die_data
);
die_factories!(
    crush_die_module_data_factory,
    crush_die_module_factory,
    CrushDieModuleData,
    "CrushDie",
    NoopDieModule,
    parse_crush_die_data
);
die_factories!(
    eject_pilot_die_module_data_factory,
    eject_pilot_die_module_factory,
    EjectPilotDieModuleData,
    "EjectPilotDie",
    NoopDieModule,
    parse_eject_pilot_die_data
);
die_factories!(
    rebuild_hole_expose_die_module_data_factory,
    rebuild_hole_expose_die_module_factory,
    RebuildHoleExposeDieModuleData,
    "RebuildHoleExposeDie",
    NoopDieModule,
    parse_rebuild_hole_expose_die_data
);
die_factories!(
    special_power_completion_die_module_data_factory,
    special_power_completion_die_module_factory,
    SpecialPowerCompletionDieModuleData,
    "SpecialPowerCompletionDie",
    NoopDieModule,
    parse_special_power_completion_die_data
);
die_factories!(
    dam_die_module_data_factory,
    dam_die_module_factory,
    DamDieModuleData,
    "DamDie",
    NoopDieModule,
    parse_dam_die_data
);
die_factories!(
    instant_death_behavior_module_data_factory,
    instant_death_behavior_module_factory,
    InstantDeathBehaviorModuleData,
    "InstantDeathBehavior",
    InstantDeathBehavior,
    parse_instant_death_behavior_data
);

pub(super) fn slow_death_behavior_module_data_factory(
    ini: Option<&mut INI>,
) -> Box<dyn ModuleData> {
    let mut data = SlowDeathBehaviorModuleData::new();
    if let Some(ini) = ini {
        if let Err(err) = parse_slow_death_behavior_data(ini, &mut data) {
            warn!("Failed to parse SlowDeathBehavior module data: {}", err);
        }
    }
    Box::new(data)
}

pub(super) fn slow_death_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    let object_id = resolve_owner_id(&thing);
    let Some(object) = TheGameLogic::find_object_by_id(object_id) else {
        return missing_owner_module("SlowDeathBehavior", module_data);
    };
    Box::new(
        SlowDeathBehavior::new(object, module_data)
            .expect("SlowDeathBehavior failed to initialize from module data"),
    )
}

pub(super) fn helicopter_slow_death_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = HelicopterSlowDeathBehaviorModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse HelicopterSlowDeathBehavior module data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

pub(super) fn helicopter_slow_death_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    let object_id = resolve_owner_id(&thing);
    let Some(object) = TheGameLogic::find_object_by_id(object_id) else {
        return missing_owner_module("HelicopterSlowDeathBehavior", module_data);
    };
    let behavior = HelicopterSlowDeathBehavior::new(object, module_data.clone());
    let module_name = AsciiString::from("HelicopterSlowDeathBehavior");
    Box::new(HelicopterSlowDeathBehaviorModule::new(
        behavior,
        &module_name,
        module_data,
    ))
}

pub(super) fn poisoned_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = PoisonedBehaviorModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse PoisonedBehavior module data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

pub(super) fn poisoned_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    let object_id = resolve_owner_id(&thing);
    let Some(object) = TheGameLogic::find_object_by_id(object_id) else {
        return missing_owner_module("PoisonedBehavior", module_data);
    };
    let behavior = PoisonedBehavior::new(object, module_data.clone());
    let module_name = AsciiString::from("PoisonedBehavior");
    Box::new(PoisonedBehaviorModule::new(
        behavior,
        &module_name,
        module_data,
    ))
}

pub(super) fn jet_slow_death_behavior_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = JetSlowDeathBehaviorModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse JetSlowDeathBehavior module data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

pub(super) fn jet_slow_death_behavior_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    let object_id = resolve_owner_id(&thing);
    let Some(object) = TheGameLogic::find_object_by_id(object_id) else {
        return missing_owner_module("JetSlowDeathBehavior", module_data);
    };
    let behavior = JetSlowDeathBehavior::new(object, module_data.clone());
    let module_name = AsciiString::from("JetSlowDeathBehavior");
    Box::new(JetSlowDeathBehaviorModule::new(
        behavior,
        &module_name,
        module_data,
    ))
}

/// Native catalogs construct the real death behaviors without publishing or
/// resolving an owner through the compatibility registry.
pub(crate) fn register_owned_death_constructors(
    factory: &mut game_engine::common::thing::module_factory::ModuleFactory,
) -> Result<(), String> {
    factory.register_override(
        "InstantDeathBehavior",
        ModuleType::Behavior,
        instant_death_behavior_module_factory_owned,
        instant_death_behavior_module_data_factory,
    )?;
    factory.register_override(
        "SlowDeathBehavior",
        ModuleType::Behavior,
        slow_death_behavior_module_factory_owned,
        slow_death_behavior_module_data_factory,
    )
}
fn instant_death_behavior_module_factory_owned(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    let id = resolve_owner_id(&thing);
    Box::new(DieModuleWrapper::new_for_object_id(
        &AsciiString::from("InstantDeathBehavior"),
        module_data.clone(),
        id,
        Box::new(InstantDeathBehavior::new_for_object_id(id, module_data)),
    ))
}
fn slow_death_behavior_module_factory_owned(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    let id = resolve_owner_id(&thing);
    Box::new(
        SlowDeathBehavior::new_with_object_id(id, module_data)
            .expect("admitted SlowDeath module definition"),
    )
}
