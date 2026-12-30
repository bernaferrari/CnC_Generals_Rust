//! Shared factory helpers/wrappers for module-override registration.
//! Split from `contain_module_overrides.rs`. Observable factory behavior is unchanged.

use super::*;

pub(super) fn resolve_owner_id(thing: &Arc<dyn ModuleThing>) -> ObjectID {
    thing
        .as_object()
        .map(ModuleObjectTrait::get_object_id)
        .unwrap_or(INVALID_ID)
}

pub(super) fn resolve_owner_info(thing: &Arc<dyn ModuleThing>) -> (ObjectID, Coord3D) {
    let owner_id = resolve_owner_id(thing);
    let position = TheGameLogic::find_object_by_id(owner_id)
        .and_then(|object| object.read().ok().map(|guard| *guard.get_position()))
        .unwrap_or_default();
    (owner_id, position)
}

/// Error carrier for the engine's infallible create-proc ABI. ModuleFactory
/// rejects it before installation or scheduling; it never substitutes behavior.
struct RejectedModule {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
    error: String,
}

impl RejectedModule {
    fn new(module_name: &str, data: ModuleDataHandle, error: String) -> Self {
        Self {
            module_name_key: NameKeyGenerator::name_to_key(module_name),
            data,
            error,
        }
    }
}

impl Module for RejectedModule {
    fn validate_initialization(&self) -> Result<(), String> {
        Err(self.error.clone())
    }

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

pub(super) fn failed_initialization_module(
    module_name: &str,
    module_data: ModuleDataHandle,
    error: String,
) -> Box<dyn Module> {
    Box::new(RejectedModule::new(module_name, module_data, error))
}

type ConstructorResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The registration ABI cannot return Result. Validate the data before
/// construction, and forward either failure to ModuleFactory's admission gate.
pub(super) fn with_module_data<D: ModuleData>(
    name: &str,
    data: ModuleDataHandle,
    build: impl FnOnce(ModuleDataHandle) -> Box<dyn Module>,
) -> Box<dyn Module> {
    if !data.is::<D>() {
        return failed_initialization_module(
            name,
            data,
            format!("expected module data {}", std::any::type_name::<D>()),
        );
    }
    build(data)
}

pub(super) fn checked_module<D: ModuleData, T>(
    name: &str,
    data: ModuleDataHandle,
    create: impl FnOnce(ModuleDataHandle) -> ConstructorResult<T>,
    wrap: impl FnOnce(T, ModuleDataHandle) -> Box<dyn Module>,
) -> Box<dyn Module> {
    with_module_data::<D>(name, data, |data| match create(data.clone()) {
        Ok(value) => wrap(value, data),
        Err(error) => failed_initialization_module(name, data, error.to_string()),
    })
}

pub(super) fn wrapped_behavior<D: ModuleData, T, M: Module + 'static>(
    name: &str,
    data: ModuleDataHandle,
    create: impl FnOnce(ModuleDataHandle) -> ConstructorResult<T>,
    wrap: fn(T, &AsciiString, ModuleDataHandle) -> M,
) -> Box<dyn Module> {
    checked_module::<D, _>(name, data, create, |behavior, data| {
        Box::new(wrap(behavior, &AsciiString::from(name), data))
    })
}

pub(super) fn missing_owner_module(
    module_name: &str,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    failed_initialization_module(
        module_name,
        module_data,
        "supplied module owner unavailable".into(),
    )
}

pub(super) fn missing_owner_module_auto(
    module_name: &str,
    module_data: &ModuleDataHandle,
) -> Box<dyn Module> {
    missing_owner_module(module_name, module_data.clone())
}

pub(super) fn resolve_drawable_id(thing: &Arc<dyn ModuleThing>) -> u32 {
    thing
        .as_drawable()
        .map(ModuleDrawableTrait::get_drawable_id)
        .unwrap_or(INVALID_ID)
}

pub(super) fn owner_weak(owner_id: ObjectID) -> Weak<RwLock<crate::object::Object>> {
    TheGameLogic::find_object_by_id(owner_id)
        .map(|arc| Arc::downgrade(&arc))
        .unwrap_or_default()
}

#[derive(Debug)]
pub(crate) struct ActiveBehaviorModule<T: BehaviorModuleInterface + 'static> {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
    behavior: T,
}

impl<T: BehaviorModuleInterface + 'static> ActiveBehaviorModule<T> {
    pub(crate) fn new(module_name: &str, data: ModuleDataHandle, behavior: T) -> Self {
        Self {
            module_name_key: NameKeyGenerator::name_to_key(module_name),
            data,
            behavior,
        }
    }

    pub(crate) fn behavior(&self) -> &T {
        &self.behavior
    }

    pub(crate) fn behavior_mut(&mut self) -> &mut T {
        &mut self.behavior
    }
}

impl<T: BehaviorModuleInterface + 'static> Module for ActiveBehaviorModule<T> {
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_deletion_lifetime_interface(&mut self) -> Option<&mut dyn DeletionLifetimeInterface> {
        self.behavior.get_deletion_lifetime_interface()
    }

    /// Sleepy-update dispatch delegates to the inner behavior's explicit
    /// opt-in, so only the wrapper instantiations that the previous type-test
    /// table listed take part (C++: only classes deriving `UpdateModule`
    /// answer the `DynamicInterfaceCast(UPDATE)` query).
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        self.behavior.get_sleepy_update_interface()
    }

    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        // Preserve the inner class's explicit opt-in for phase and disabled
        // metadata, just as the update dispatcher does. Physics is phase 1.
        self.behavior.get_sleepy_update_interface()
    }

    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        self.behavior.behavior_initial_wake_frame()
    }

    fn record_scheduled_wake(
        &mut self,
        frame: u32,
        phase: game_engine::common::thing::update_module::SleepyUpdatePhase,
    ) {
        if let Some(update) = self.behavior.get_sleepy_update_interface() {
            update.record_scheduled_wake(frame, phase);
        }
    }
}

pub(super) fn active_behavior_module<TBehavior, TData>(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
    module_name: &str,
    create: impl FnOnce(
        Arc<RwLock<crate::object::Object>>,
        ModuleDataHandle,
    ) -> Result<TBehavior, Box<dyn std::error::Error + Send + Sync>>,
) -> Box<dyn Module>
where
    TBehavior: BehaviorModuleInterface + 'static,
    TData: ModuleData + 'static,
{
    checked_module::<TData, _>(
        module_name,
        module_data,
        |data| create(crate::object::supplied_module_owner(thing.as_ref())?, data),
        |behavior, data| Box::new(ActiveBehaviorModule::new(module_name, data, behavior)),
    )
}

#[derive(Debug)]
struct ActiveCreateModule<T: CreateInterface + Send + Sync + 'static> {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
    create: T,
}

impl<T: CreateInterface + Send + Sync + 'static> ActiveCreateModule<T> {
    fn new(module_name: &str, data: ModuleDataHandle, create: T) -> Self {
        Self {
            module_name_key: NameKeyGenerator::name_to_key(module_name),
            data,
            create,
        }
    }
}

impl<T: CreateInterface + Send + Sync + 'static> Module for ActiveCreateModule<T> {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }

    fn get_create_interface(&self) -> Option<&dyn CreateInterface> {
        Some(&self.create)
    }
}

#[derive(Debug)]
struct NoopCreateModule;

impl CreateInterface for NoopCreateModule {
    fn on_create(&self) {}

    fn on_build_complete(&self) {}

    fn should_do_on_build_complete(&self) -> bool {
        false
    }
}

macro_rules! parsed_create_factories {
    ($data_factory:ident, $module_factory:ident, $data_ty:ty, $module_name:literal) => {
        pub(super) fn $data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
            let mut data = <$data_ty>::default();
            if let Some(ini) = ini {
                if let Err(err) = data.parse_from_ini(ini) {
                    warn!(
                        "Failed to parse {} module data at line {}: {}",
                        $module_name,
                        ini.get_line_num(),
                        err
                    );
                }
            }
            Box::new(data)
        }

        pub(super) fn $module_factory(
            _thing: Arc<dyn ModuleThing>,
            module_data: ModuleDataHandle,
        ) -> Box<dyn Module> {
            with_module_data::<$data_ty>($module_name, module_data, |data| {
                Box::new(ActiveCreateModule::new(
                    $module_name,
                    data,
                    NoopCreateModule,
                ))
            })
        }
    };
}

macro_rules! empty_create_factories {
    ($data_factory:ident, $module_factory:ident, $module_name:literal) => {
        pub(super) fn $data_factory(_ini: Option<&mut INI>) -> Box<dyn ModuleData> {
            Box::new(CreateModuleData::default())
        }

        pub(super) fn $module_factory(
            _thing: Arc<dyn ModuleThing>,
            module_data: ModuleDataHandle,
        ) -> Box<dyn Module> {
            with_module_data::<CreateModuleData>($module_name, module_data, |data| {
                Box::new(ActiveCreateModule::new(
                    $module_name,
                    data,
                    NoopCreateModule,
                ))
            })
        }
    };
}

parsed_create_factories!(
    grant_upgrade_create_data_factory,
    grant_upgrade_create_module_factory,
    GrantUpgradeCreateModuleData,
    "GrantUpgradeCreate"
);
parsed_create_factories!(
    lock_weapon_create_data_factory,
    lock_weapon_create_module_factory,
    LockWeaponCreateModuleData,
    "LockWeaponCreate"
);
empty_create_factories!(
    preorder_create_data_factory,
    preorder_create_module_factory,
    "PreorderCreate"
);
empty_create_factories!(
    special_power_create_data_factory,
    special_power_create_module_factory,
    "SpecialPowerCreate"
);
empty_create_factories!(
    supply_center_create_data_factory,
    supply_center_create_module_factory,
    "SupplyCenterCreate"
);
empty_create_factories!(
    supply_warehouse_create_data_factory,
    supply_warehouse_create_module_factory,
    "SupplyWarehouseCreate"
);
parsed_create_factories!(
    veterancy_gain_create_data_factory,
    veterancy_gain_create_module_factory,
    VeterancyGainCreateModuleData,
    "VeterancyGainCreate"
);

macro_rules! active_behavior_factories {
    ($data_factory:ident, $module_factory:ident, $data_ty:ty, $behavior_ty:ty, $module_name:literal) => {
        pub(super) fn $data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
            let mut data = <$data_ty>::default();
            if let Some(ini) = ini {
                if let Err(err) = data.parse_from_ini(ini) {
                    warn!(
                        "Failed to parse {} module data at line {}: {}",
                        $module_name,
                        ini.get_line_num(),
                        err
                    );
                }
            }
            Box::new(data)
        }

        pub(super) fn $module_factory(
            thing: Arc<dyn ModuleThing>,
            module_data: ModuleDataHandle,
        ) -> Box<dyn Module> {
            active_behavior_module::<$behavior_ty, $data_ty>(
                thing,
                module_data,
                $module_name,
                <$behavior_ty>::new_with_module_data,
            )
        }
    };
}

#[test]
fn factory_rejects_wrong_data_and_retired_owners_before_installation() -> Result<(), String> {
    use crate::object::{Object, ObjectThingHandle};
    use game_engine::common::thing::module::ModuleInterfaceType;
    use game_engine::common::thing::module_factory::ModuleFactory;

    let mut factory = ModuleFactory::new();
    register_module_overrides(&mut factory)?;
    let behavior = ModuleType::Behavior;
    factory.ensure_module_entry(behavior, "TransitionDamageFX", ModuleInterfaceType::DAMAGE);

    let owner = Arc::new(RwLock::new(Object::new_test(7, 100.0)));
    let thing = Arc::new(ObjectThingHandle::new(&owner));
    for (name, interface) in [
        ("ActiveBody", ModuleInterfaceType::BODY),
        ("OpenContain", ModuleInterfaceType::CONTAIN),
        ("HealCrateCollide", ModuleInterfaceType::COLLIDE),
        ("GrantUpgradeCreate", ModuleInterfaceType::CREATE),
        ("ProductionUpdate", ModuleInterfaceType::UPDATE),
    ] {
        factory.ensure_module_entry(behavior, name, interface);
        let wrong_data = ModuleDataHandle::new(BaseModuleData::new());
        let error = factory
            .new_module(thing.clone(), name, wrong_data, behavior)
            .err()
            .ok_or_else(|| format!("factory installed {name} with the wrong data"))?;
        assert!(error.contains("expected module data"), "{name}: {error}");
    }

    // A live, unpublished owner is enough. Its weak handle must not keep it
    // alive or let a later module bind to a different object with the same ID.
    let data = ModuleDataHandle::new(TransitionDamageFXModuleData::default());
    let _installed =
        factory.new_module(thing.clone(), "TransitionDamageFX", data.clone(), behavior)?;
    drop(owner);
    let error = factory
        .new_module(thing, "TransitionDamageFX", data, behavior)
        .err()
        .ok_or("factory installed damage FX on a retired owner")?;
    assert!(error.contains("owner has retired"), "{error}");
    Ok(())
}
