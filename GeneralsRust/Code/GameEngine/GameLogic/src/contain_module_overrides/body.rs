//! Body-module factory helpers (Active/Structure/Highlander/etc).
//! Split from `contain_module_overrides.rs`. Factory names stay identical.

use super::helpers::*;
use super::*;

struct BodyBindingModule<T, B>
where
    T: ModuleData + Clone + Send + Sync + std::fmt::Debug + 'static,
    B: BodyModuleInterface + 'static,
{
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
    body: Arc<Mutex<B>>,
    data_type: std::marker::PhantomData<T>,
}

impl<T, B> BodyBindingModule<T, B>
where
    T: ModuleData + Clone + Send + Sync + std::fmt::Debug + 'static,
    B: BodyModuleInterface + 'static,
{
    fn create(
        module_name: &str,
        owner_id: ObjectID,
        data: ModuleDataHandle,
        create_body: fn(T, ObjectID) -> B,
    ) -> Box<dyn Module> {
        let typed = data.read().downcast_ref::<T>().cloned();
        let Some(typed) = typed else {
            return failed_initialization_module(
                module_name,
                data,
                format!("expected module data {}", std::any::type_name::<T>()),
            );
        };
        Box::new(Self {
            module_name_key: NameKeyGenerator::name_to_key(module_name),
            body: Arc::new(Mutex::new(create_body(typed, owner_id))),
            data,
            data_type: std::marker::PhantomData,
        })
    }

    fn snapshot_body(&self) -> Result<std::sync::MutexGuard<'_, B>, String> {
        self.body
            .lock()
            .map_err(|_| "body lock poisoned during snapshot".to_string())
    }
}

impl<T, B> Module for BodyBindingModule<T, B>
where
    T: ModuleData + Clone + Send + Sync + std::fmt::Debug + 'static,
    B: BodyModuleInterface + 'static,
{
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}

/// C++ Object.cpp:396-403 caches the body from the actual new module before
/// onObjectCreated. Borrow the driving owner; never rediscover it by numeric ID.
/// The same concrete body remains behind both Object's cache and module Xfer.
pub(crate) fn install_body_for_module_with_definitions(
    module: &dyn Module,
    owner: &mut crate::object::Object,
    definitions: Option<&Arc<crate::object::body::active_body::BodyDefinitionCatalog>>,
) -> Result<bool, String> {
    macro_rules! install_body {
        ($data:ty, $body:ty $(, $active:ident)*) => {
            if let Some(binding) = module
                .as_any()
                .downcast_ref::<BodyBindingModule<$data, $body>>()
            {
                {
                    let mut runtime = binding.snapshot_body()?;
                    let active: &mut ActiveBody = (&mut *runtime)$(.$active())*;
                    match definitions {
                        Some(definitions) => active.bind_object_template_with_definitions(owner.get_template().clone(), definitions.clone()),
                        None => active.bind_compatibility_object_template(
                            owner.get_template().clone(),
                            owner.owning_world_services(),
                        ),
                    }.map_err(|err| err.to_string())?;
                }
                let body: Arc<Mutex<dyn BodyModuleInterface>> = binding.body.clone();
                owner.set_body_module(Some(body));
                owner.apply_structure_rubble_pose();
                return Ok(true);
            }
        };
    }
    if let Some(binding) = module
        .as_any()
        .downcast_ref::<BodyBindingModule<BodyModuleData, InactiveBody>>()
    {
        // InactiveBody.cpp:22-26 modifies its exact construction owner. The
        // standalone constructor is inert; installation performs this effect.
        owner.set_effectively_dead(true);
        let body: Arc<Mutex<dyn BodyModuleInterface>> = binding.body.clone();
        owner.set_body_module(Some(body));
        return Ok(true);
    }
    install_body!(ActiveBodyModuleData, ActiveBody);
    install_body!(StructureBodyModuleData, StructureBody, active_body_mut);
    install_body!(ActiveBodyModuleData, HighlanderBody, active_body_mut);
    install_body!(ActiveBodyModuleData, ImmortalBody, active_body_mut);
    install_body!(
        HiveStructureBodyModuleData,
        HiveStructureBody,
        structure_body_mut,
        active_body_mut
    );
    install_body!(UndeadBodyModuleData, UndeadBody, active_body_mut);
    Ok(false)
}

pub(super) fn parse_active_body_data(
    ini: &mut INI,
    data: &mut ActiveBodyModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_structure_body_data(
    ini: &mut INI,
    data: &mut StructureBodyModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_hive_structure_body_data(
    ini: &mut INI,
    data: &mut HiveStructureBodyModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_undead_body_data(
    ini: &mut INI,
    data: &mut UndeadBodyModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_slow_death_behavior_data(
    ini: &mut INI,
    data: &mut SlowDeathBehaviorModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

pub(super) fn parse_instant_death_behavior_data(
    ini: &mut INI,
    data: &mut InstantDeathBehaviorModuleData,
) -> Result<(), String> {
    data.parse_from_ini(ini)
        .map_err(|err| format!("{} at line {}", err, ini.get_line_num()))
}

macro_rules! body_factories {
    (
        $data_factory:ident,
        $module_factory:ident,
        $data_ty:ty,
        $module_name:literal,
        $body_ctor:expr,
        $parse_data:expr
    ) => {
        pub(super) fn $data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
            let mut data = <$data_ty>::default();
            if let Some(ini) = ini {
                if let Some(parse_data) = $parse_data {
                    if let Err(err) = parse_data(ini, &mut data) {
                        warn!("Failed to parse {} module data: {}", $module_name, err);
                    }
                }
            }
            Box::new(data)
        }

        pub(super) fn $module_factory(
            thing: Arc<dyn ModuleThing>,
            module_data: ModuleDataHandle,
        ) -> Box<dyn Module> {
            BodyBindingModule::create(
                $module_name,
                resolve_owner_id(&thing),
                module_data,
                $body_ctor,
            )
        }
    };
}

body_factories!(
    inactive_body_module_data_factory,
    inactive_body_module_factory,
    BodyModuleData,
    "InactiveBody",
    InactiveBody::new_with_owner,
    None::<fn(&mut INI, &mut BodyModuleData) -> Result<(), String>>
);
body_factories!(
    active_body_module_data_factory,
    active_body_module_factory,
    ActiveBodyModuleData,
    "ActiveBody",
    ActiveBody::new_with_owner,
    Some(parse_active_body_data)
);
body_factories!(
    structure_body_module_data_factory,
    structure_body_module_factory,
    StructureBodyModuleData,
    "StructureBody",
    StructureBody::new,
    Some(parse_structure_body_data)
);
body_factories!(
    highlander_body_module_data_factory,
    highlander_body_module_factory,
    ActiveBodyModuleData,
    "HighlanderBody",
    HighlanderBody::new,
    Some(parse_active_body_data)
);
body_factories!(
    immortal_body_module_data_factory,
    immortal_body_module_factory,
    ActiveBodyModuleData,
    "ImmortalBody",
    ImmortalBody::new,
    Some(parse_active_body_data)
);
body_factories!(
    hive_structure_body_module_data_factory,
    hive_structure_body_module_factory,
    HiveStructureBodyModuleData,
    "HiveStructureBody",
    HiveStructureBody::new,
    Some(parse_hive_structure_body_data)
);
body_factories!(
    undead_body_module_data_factory,
    undead_body_module_factory,
    UndeadBodyModuleData,
    "UndeadBody",
    UndeadBody::new,
    Some(parse_undead_body_data)
);

#[cfg(test)]
mod armor_binding_probe;
#[cfg(test)]
pub(crate) use armor_binding_probe::with_active;
#[cfg(test)]
pub(crate) use armor_binding_probe::with_active_mut;

