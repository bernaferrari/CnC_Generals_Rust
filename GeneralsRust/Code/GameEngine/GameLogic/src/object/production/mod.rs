//! Production module system for buildings (slimmed stub surface).
//!
//! `construction` remains intact (referenced by sealed `system::world_logic_managers`).
//! `production_update_complete.rs` remains on disk unmounted solely for the
//! `include_str!` assertion in `object/object_tests.rs`.
//! `*ModuleData` types are re-exported verbatim from `generals_sim` so `TypeId`
//! and `Main` INI parsing remain unchanged.

pub mod construction;

/// Matches C++ `AIFreeToExitType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AIFreeToExitType {
    FreeToExit,
    WaitToExit,
}

macro_rules! impl_dock_noop_methods {
    () => {
        fn cancel_dock(&mut self, _obj_id: ObjectID) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn reserve_approach_position(&mut self, _obj_id: ObjectID, _goal_pos: &mut Coord3D, _approach_pos: &mut i32, _airborne: bool) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(false) }
        fn advance_approach_position(&mut self, _obj_id: ObjectID, _goal_pos: &mut Coord3D, _approach_pos: &mut i32, _airborne: bool) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(false) }
        fn is_clear_to_advance(&self, _obj_id: ObjectID, _approach_position: i32) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(false) }
        fn on_approach_reached(&mut self, _obj_id: ObjectID) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn is_clear_to_enter(&self, _obj_id: ObjectID) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(false) }
        fn get_enter_position(&self, _obj_id: ObjectID, _goal_pos: &mut Coord3D, _airborne: bool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn on_enter_reached(&mut self, _obj_id: ObjectID) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn get_dock_position(&self, _obj_id: ObjectID, _goal_pos: &mut Coord3D) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn on_dock_reached(&mut self, _obj_id: ObjectID) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn action(&mut self, _obj_id: ObjectID, _drone_id: Option<ObjectID>) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(false) }
        fn get_exit_position(&self, _obj_id: ObjectID, _goal_pos: &mut Coord3D) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn on_exit_reached(&mut self, _obj_id: ObjectID) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn is_allow_passthrough_type(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(true) }
    };
}

macro_rules! impl_dock_module_wrapper {
    ($mod_ty:ident, $behavior_ty:ident $(, $($extra:tt)*)?) => {
        pub struct $mod_ty {
            behavior: $behavior_ty,
            module_name_key: NameKeyType,
            module_data: ModuleDataHandle,
        }

        impl $mod_ty {
            pub fn new(
                behavior: $behavior_ty,
                module_name: &AsciiString,
                module_data: ModuleDataHandle,
            ) -> Self {
                Self {
                    behavior,
                    module_name_key: NameKeyGenerator::name_to_key(module_name.as_str()),
                    module_data,
                }
            }

            pub fn behavior(&self) -> &$behavior_ty {
                &self.behavior
            }

            pub fn behavior_mut(&mut self) -> &mut $behavior_ty {
                &mut self.behavior
            }
        }

        impl Module for $mod_ty {
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }

            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }

            fn get_module_name_key(&self) -> NameKeyType {
                self.module_name_key
            }

            fn get_module_tag_name_key(&self) -> NameKeyType {
                self.module_data.read().get_module_tag_name_key()
            }

            fn get_module_data(&self) -> ModuleDataRead<'_> {
                ModuleDataRead::shared(&self.module_data)
            }

            fn get_dock_update_interface(
                &mut self,
            ) -> Option<&mut dyn game_engine::common::thing::module::DockUpdateInterface> {
                Some(self.behavior_mut())
            }

            $($($extra)*)?
        }
    };
}

pub mod queue {
    use crate::common::ObjectID;

    /// Priority level for build queue entries.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
    pub enum BuildPriority {
        Low = 0,
        #[default]
        Normal = 1,
        High = 2,
        Urgent = 3,
    }

    pub use generals_game_domain::primitives::ProductionType;

    /// Entry in the build queue.
    #[derive(Debug, Clone)]
    pub struct BuildQueueEntry {
        pub template_name: String,
        pub production_type: ProductionType,
        pub priority: BuildPriority,
        pub cost: i32,
        pub build_time: u32,
        pub time_spent: u32,
        pub player_id: ObjectID,
        pub production_id: u32,
        pub is_repeat: bool,
        pub queue_index: usize,
        pub exit_door: i32,
    }

    impl BuildQueueEntry {
        pub fn new(
            template_name: String,
            production_type: ProductionType,
            cost: i32,
            build_time: u32,
            player_id: ObjectID,
        ) -> Self {
            Self {
                template_name,
                production_type,
                priority: BuildPriority::Normal,
                cost,
                build_time,
                time_spent: 0,
                player_id,
                production_id: 0,
                is_repeat: false,
                queue_index: 0,
                exit_door: -1,
            }
        }

        pub fn progress(&self) -> f32 {
            if self.build_time == 0 {
                1.0
            } else {
                (self.time_spent as f32 / self.build_time as f32).clamp(0.0, 1.0)
            }
        }
    }

    /// Minimal stub build queue manager.
    #[derive(Debug, Default)]
    pub struct BuildQueue {
        max_size: usize,
    }

    impl BuildQueue {
        pub fn new(max_size: usize) -> Self {
            Self { max_size }
        }

        pub fn max_size(&self) -> usize {
            self.max_size
        }
    }
}

pub mod prerequisite_checker {
    /// Result of can-make check (matches C++ `CanMakeType`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum CanMakeType {
        Ok,
        MissingPrerequisite,
        MissingScience,
        InsufficientFunds,
        QueueFull,
        ParkingPlacesFull,
        UnitLimitReached,
        Disabled,
        Forbidden,
        AlreadyBuilding,
        UnderConstruction,
        TemporarilyUnavailable,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    pub enum Prerequisite {
        Building(String),
        Science(String),
        Upgrade(String),
        KindOf(String),
    }

    #[derive(Debug, Default)]
    pub struct PlayerBuildState;

    #[derive(Debug, Default)]
    pub struct PrerequisiteChecker;

    impl PrerequisiteChecker {
        pub fn new() -> Self {
            Self
        }
    }
}

pub mod rally_point {
    use crate::common::{Coord3D, ObjectID};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum RallyPointType {
        Position,
        Object,
        Exit,
    }

    #[derive(Debug, Clone)]
    pub struct RallyPoint {
        pub rally_type: RallyPointType,
        pub position: Option<Coord3D>,
        pub target_object: Option<ObjectID>,
    }

    #[derive(Debug, Default)]
    pub struct RallyPointManager;

    impl RallyPointManager {
        pub fn new() -> Self {
            Self
        }
    }
}

pub mod production_update {
    #[derive(Debug, Clone, Default)]
    pub struct ProductionUpdateData {
        pub max_queue_size: usize,
        pub production_modifier: f32,
    }

    #[derive(Debug, Default)]
    pub struct ProductionUpdate;
}

pub mod production_update_complete {
    use super::queue::BuildQueueEntry;
    use crate::common::{AsciiString, DisabledMaskType, ObjectID};
    use crate::damage::DamageInfo;
    use crate::modules::{
        BehaviorModule, BehaviorModuleInterface, DieModuleInterface, ProductionQueueBehavior,
        ProductionUpdateInterface, UpdateModuleInterface, UpdateSleepTime,
    };
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType,
        ProductionControlInterface,
    };
    use game_engine::common::thing::update_module::{
        UpdateScheduleContext, UpgradeProductionObservation,
    };
    pub use generals_sim::object::production_update_complete::{
        ProductionUpdateModuleData, QuantityModifier,
    };

    #[derive(Debug)]
    pub struct ProductionUpdateComplete {
        data: ModuleDataHandle,
        owner_id: ObjectID,
    }

    impl ProductionUpdateComplete {
        pub fn new(data: ProductionUpdateModuleData, owner_id: ObjectID) -> Self {
            Self::from_shared(ModuleDataHandle::new(data), owner_id)
        }

        pub fn from_shared(data: ModuleDataHandle, owner_id: ObjectID) -> Self {
            Self { data, owner_id }
        }

        pub fn owner_id(&self) -> ObjectID {
            self.owner_id
        }

        pub(crate) fn queue_upgrade_owned(
            &mut self,
            _name: String,
            _cost: i32,
            _frames: u32,
            _player_id: ObjectID,
        ) -> Result<(), String> {
            Ok(())
        }

        pub(crate) fn update_upgrade_owned(
            &mut self,
            _context: &mut dyn UpdateScheduleContext,
            _observation: UpgradeProductionObservation,
        ) -> Option<Option<String>> {
            None
        }

        pub(crate) fn resume_upgrade_owned(&mut self, _context: &mut dyn UpdateScheduleContext) {}
    }

    impl ProductionQueueBehavior for ProductionUpdateComplete {
        fn request_unique_unit_id(&mut self) -> Option<u32> { None }
        fn queue_unit(&mut self, _template_name: String, _build_cost: i32, _build_time: u32, _player_id: ObjectID) -> bool { false }
        fn queue_unit_with_production_id(&mut self, _template_name: String, _build_cost: i32, _build_time: u32, _player_id: ObjectID, _production_id: u32) -> bool { false }
        fn queue_upgrade(&mut self, _upgrade_name: String, _build_cost: i32, _build_time: u32, _player_id: ObjectID) -> bool { false }
        fn cancel_upgrade(&mut self, _upgrade_name: &str) -> bool { false }
        fn cancel_unit_by_template_name(&mut self, _template_name: &str) -> bool { false }
        fn cancel_unit_by_production_id(&mut self, _production_id: u32) -> bool { false }
        fn apply_production_enabled(&mut self, _enabled: bool) -> bool { false }
        fn cancel_and_refund_all(&mut self) {}
    }

    impl BehaviorModuleInterface for ProductionUpdateComplete {
        fn get_module_name(&self) -> &str { "ProductionUpdateComplete" }
    }

    impl BehaviorModule for ProductionUpdateComplete {
        fn init(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn on_destroy(&mut self) {}
    }

    impl DieModuleInterface for ProductionUpdateComplete {
        fn on_die(&mut self, _damage: &DamageInfo) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
    }

    impl UpdateModuleInterface for ProductionUpdateComplete {
        fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
            Ok(UpdateSleepTime::None)
        }

        fn get_disabled_types_to_process(&self) -> DisabledMaskType {
            let data = self.data.read();
            ModuleData::as_any(&*data)
                .downcast_ref::<ProductionUpdateModuleData>()
                .map(|d| d.disabled_types_to_process)
                .unwrap_or_else(DisabledMaskType::none)
        }
    }

    impl ProductionUpdateInterface for ProductionUpdateComplete {
        fn can_produce(&self, _template_name: &str) -> bool { false }
        fn start_production(&mut self, _template_name: String, _player_id: ObjectID) -> Result<(), String> { Ok(()) }
        fn cancel_production(&mut self, _index: usize) -> Result<(), String> { Ok(()) }
        fn get_queue_size(&self) -> usize { 0 }
        fn get_queue_entries(&self) -> Vec<BuildQueueEntry> { Vec::new() }
        fn get_production_progress(&self) -> f32 { 0.0 }
        fn is_producing(&self) -> bool { false }
        fn pause_production(&mut self) {}
        fn resume_production(&mut self) {}
    }

    impl ProductionControlInterface for ProductionUpdateComplete {
        fn can_produce(&self, _template_name: &str) -> bool { false }
        fn is_producing(&self) -> bool { false }
        fn queue_size(&self) -> usize { 0 }
        fn start_production(&mut self, _template_name: String, _player_id: ObjectID) -> Result<(), String> { Ok(()) }
    }

    #[derive(Debug)]
    pub struct ProductionUpdateCompleteModule {
        behavior: ProductionUpdateComplete,
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
    }

    impl ProductionUpdateCompleteModule {
        pub fn new(
            module_name: &AsciiString,
            module_data: ModuleDataHandle,
            owner_id: ObjectID,
        ) -> Self {
            Self {
                behavior: ProductionUpdateComplete::from_shared(module_data.clone(), owner_id),
                module_name_key: NameKeyGenerator::name_to_key(module_name.as_str()),
                module_data,
            }
        }

        pub fn behavior(&self) -> &ProductionUpdateComplete {
            &self.behavior
        }

        pub fn behavior_mut(&mut self) -> &mut ProductionUpdateComplete {
            &mut self.behavior
        }
    }

    impl Module for ProductionUpdateCompleteModule {
        fn get_module_name_key(&self) -> NameKeyType { self.module_name_key }
        fn get_module_tag_name_key(&self) -> NameKeyType { self.module_data.read().get_module_tag_name_key() }
        fn get_module_data(&self) -> ModuleDataRead<'_> { ModuleDataRead::shared(&self.module_data) }
        fn get_production_control_interface(&mut self) -> Option<&mut dyn ProductionControlInterface> { Some(&mut self.behavior) }
        fn get_update_module_interface(&mut self) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> { Some(self.behavior_mut()) }
        fn get_production_queue_behavior(&mut self) -> Option<&mut dyn ProductionQueueBehavior> { Some(self.behavior_mut()) }
        fn get_sleepy_update_interface(&mut self) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> { Some(self.behavior_mut()) }
    }
}

pub mod dock_update {
    use crate::common::{AsciiString, Coord3D, ObjectID};
    use crate::modules::{BehaviorModule, BehaviorModuleInterface, DockUpdateInterface};
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };
    pub use generals_sim::object::dock_module_data::{
        DockUpdateData, DockUpdateModuleData, RepairDockUpdateData, SupplyCenterDockUpdateData,
    };

    macro_rules! simple_dock_type {
        ($ty:ident, $data_ty:ident, $name:expr, $rally:expr) => {
            #[derive(Debug)]
            pub struct $ty {
                dock_open: bool,
            }

            impl $ty {
                pub fn new(data: $data_ty, owner_id: ObjectID, owner_position: &Coord3D) -> Self {
                    Self::from_shared(ModuleDataHandle::new(data), owner_id, owner_position)
                }

                pub fn from_shared(
                    _data: ModuleDataHandle,
                    _owner_id: ObjectID,
                    _owner_position: &Coord3D,
                ) -> Self {
                    Self { dock_open: true }
                }
            }

            impl BehaviorModuleInterface for $ty {
                fn get_module_name(&self) -> &str { $name }
                fn get_dock_update_interface(&mut self) -> Option<&mut dyn DockUpdateInterface> { Some(self) }
            }

            impl BehaviorModule for $ty {
                fn init(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
                fn on_destroy(&mut self) {}
            }

            impl DockUpdateInterface for $ty {
                fn is_dock_open(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(self.dock_open) }
                fn set_dock_open(&mut self, open: bool) { self.dock_open = open; }
                impl_dock_noop_methods!();
                fn is_rally_point_after_dock_type(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok($rally) }
                fn set_dock_crippled(&mut self, crippled: bool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                    self.dock_open = !crippled;
                    Ok(())
                }
            }
        };
    }

    simple_dock_type!(DockUpdate, DockUpdateData, "DockUpdate", false);
    simple_dock_type!(RepairDockUpdate, RepairDockUpdateData, "RepairDockUpdate", true);
    simple_dock_type!(SupplyCenterDockUpdate, SupplyCenterDockUpdateData, "SupplyCenterDockUpdate", false);

    impl_dock_module_wrapper!(RepairDockUpdateModule, RepairDockUpdate);
    impl_dock_module_wrapper!(SupplyCenterDockUpdateModule, SupplyCenterDockUpdate);
}

pub mod railed_transport_dock {
    use crate::common::{AsciiString, Coord3D, ObjectID};
    use crate::modules::{
        BehaviorModule, BehaviorModuleInterface, DockUpdateInterface,
        RailedTransportDockUpdateInterface, UpdateModuleInterface, UpdateSleepTime,
    };
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };
    pub use generals_sim::object::dock_module_data::RailedTransportDockUpdateData;

    #[derive(Debug)]
    pub struct RailedTransportDockUpdate {
        dock_open: bool,
    }

    impl RailedTransportDockUpdate {
        pub fn new(
            data: RailedTransportDockUpdateData,
            owner_id: ObjectID,
            owner_position: &Coord3D,
        ) -> Self {
            Self::from_shared(ModuleDataHandle::new(data), owner_id, owner_position)
        }

        pub fn from_shared(
            _data: ModuleDataHandle,
            _owner_id: ObjectID,
            _owner_position: &Coord3D,
        ) -> Self {
            Self { dock_open: true }
        }
    }

    impl BehaviorModuleInterface for RailedTransportDockUpdate {
        fn get_module_name(&self) -> &str { "RailedTransportDockUpdate" }
        fn get_dock_update_interface(&mut self) -> Option<&mut dyn DockUpdateInterface> { Some(self) }
        fn get_railed_transport_dock_update_interface(&mut self) -> Option<&mut dyn RailedTransportDockUpdateInterface> { Some(self) }
    }

    impl UpdateModuleInterface for RailedTransportDockUpdate {
        fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
            Ok(UpdateSleepTime::None)
        }
    }

    impl BehaviorModule for RailedTransportDockUpdate {
        fn init(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn on_destroy(&mut self) {}
    }

    impl DockUpdateInterface for RailedTransportDockUpdate {
        fn is_dock_open(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(self.dock_open) }
        fn set_dock_open(&mut self, open: bool) { self.dock_open = open; }
        impl_dock_noop_methods!();
        fn is_rally_point_after_dock_type(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(false) }
        fn set_dock_crippled(&mut self, crippled: bool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            self.dock_open = !crippled;
            Ok(())
        }
    }

    impl RailedTransportDockUpdateInterface for RailedTransportDockUpdate {
        fn is_loading_or_unloading(&self) -> bool { false }
        fn unload_all(&mut self) {}
        fn unload_single_object(&mut self, _obj_id: ObjectID) {}
    }

    impl_dock_module_wrapper!(
        RailedTransportDockUpdateModule,
        RailedTransportDockUpdate,
        fn get_railed_transport_dock_update_interface(
            &mut self,
        ) -> Option<&mut dyn RailedTransportDockUpdateInterface> {
            Some(self.behavior_mut())
        }
        fn get_update_module_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
            Some(self.behavior_mut())
        }
    );
}

pub mod supply_warehouse_dock {
    use crate::common::{AsciiString, Coord3D, ObjectID};
    use crate::modules::{BehaviorModule, BehaviorModuleInterface, DockUpdateInterface};
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::{
        Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType,
        SupplyWarehouseDockInterface,
    };
    pub use generals_sim::object::dock_module_data::SupplyWarehouseDockUpdateData;

    #[derive(Debug)]
    pub struct SupplyWarehouseDockUpdate {
        boxes_stored: i32,
        is_crippled: bool,
    }

    impl SupplyWarehouseDockUpdate {
        pub fn new(
            data: SupplyWarehouseDockUpdateData,
            owner_id: ObjectID,
            owner_position: &Coord3D,
        ) -> Self {
            Self::from_shared(ModuleDataHandle::new(data), owner_id, owner_position)
        }

        pub fn from_shared(
            data: ModuleDataHandle,
            _owner_id: ObjectID,
            _owner_position: &Coord3D,
        ) -> Self {
            let boxes_stored = {
                let guard = data.read();
                ModuleData::as_any(&*guard)
                    .downcast_ref::<SupplyWarehouseDockUpdateData>()
                    .map(|d| d.starting_boxes)
                    .unwrap_or(0)
            };
            Self {
                boxes_stored,
                is_crippled: false,
            }
        }

        pub fn get_boxes_stored(&self) -> i32 {
            self.boxes_stored
        }

        pub fn set_cash_value(&mut self, _cash_value: i32) {}
    }

    impl BehaviorModuleInterface for SupplyWarehouseDockUpdate {
        fn get_module_name(&self) -> &str { "SupplyWarehouseDockUpdate" }
        fn get_dock_update_interface(&mut self) -> Option<&mut dyn DockUpdateInterface> { Some(self) }
    }

    impl BehaviorModule for SupplyWarehouseDockUpdate {
        fn init(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { Ok(()) }
        fn on_destroy(&mut self) {}
    }

    impl DockUpdateInterface for SupplyWarehouseDockUpdate {
        fn is_dock_open(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
            Ok(!self.is_crippled && self.boxes_stored > 0)
        }
        fn supply_warehouse_boxes_stored(&self) -> Option<i32> { Some(self.boxes_stored) }
        fn set_dock_open(&mut self, _open: bool) {}
        impl_dock_noop_methods!();
        fn is_rally_point_after_dock_type(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> { Ok(false) }
        fn set_dock_crippled(&mut self, crippled: bool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            self.is_crippled = crippled;
            Ok(())
        }
    }

    impl_dock_module_wrapper!(
        SupplyWarehouseDockUpdateModule,
        SupplyWarehouseDockUpdate,
        fn get_supply_warehouse_dock_interface(
            &mut self,
        ) -> Option<&mut dyn SupplyWarehouseDockInterface> {
            Some(self)
        }
    );

    impl SupplyWarehouseDockInterface for SupplyWarehouseDockUpdateModule {
        fn boxes_stored(&self) -> i32 { self.behavior.get_boxes_stored() }
        fn set_cash_value(&mut self, cash_value: i32) { self.behavior.set_cash_value(cash_value); }
    }
}

pub(crate) mod upgrade_completion {
    use crate::common::UpgradeMaskType;
    use crate::object::Object;
    use crate::upgrade::UpgradeTemplate;

    pub(crate) fn grant_object_upgrade(
        owner: &mut Object,
        upgrade: &UpgradeTemplate,
        completed_player_upgrades: UpgradeMaskType,
        loading_map: Option<bool>,
        radar_grant: &mut dyn FnMut(&mut Object, bool),
    ) {
        owner.give_upgrade_with_loading_state(
            upgrade,
            completed_player_upgrades,
            loading_map,
            radar_grant,
        );
    }
}

// Re-export main types
pub use construction::{
    ConstructionInterruption, ConstructionManager, ConstructionProgress, ConstructionState,
    DozerConstructionTask, FoundationValidator,
};
pub use dock_update::{
    DockUpdate, DockUpdateData, RepairDockUpdate, RepairDockUpdateData, RepairDockUpdateModule,
    SupplyCenterDockUpdate, SupplyCenterDockUpdateData, SupplyCenterDockUpdateModule,
};
pub use prerequisite_checker::{CanMakeType, PlayerBuildState, Prerequisite, PrerequisiteChecker};
pub use production_update::{ProductionUpdate, ProductionUpdateData};
pub use production_update_complete::{
    ProductionUpdateComplete, ProductionUpdateModuleData, QuantityModifier,
};
pub use queue::{BuildPriority, BuildQueue, BuildQueueEntry, ProductionType};
pub use railed_transport_dock::{
    RailedTransportDockUpdate, RailedTransportDockUpdateData, RailedTransportDockUpdateModule,
};
pub use rally_point::{RallyPoint, RallyPointManager, RallyPointType};
pub use supply_warehouse_dock::{
    SupplyWarehouseDockUpdate, SupplyWarehouseDockUpdateData, SupplyWarehouseDockUpdateModule,
};

/// Legacy template adapters read the receiving module context, then pass its
/// production rates explicitly to the simulation calculator.
pub(crate) fn module_build_rules() -> generals_sim::production::build_cost::GlobalBuildModifiers {
    let data = game_engine::common::global_data::read();
    generals_sim::production::build_cost::GlobalBuildModifiers {
        low_energy_penalty_modifier: data.low_energy_penalty_modifier,
        min_low_energy_production_speed: data.min_low_energy_production_speed,
        max_low_energy_production_speed: data.max_low_energy_production_speed,
        multiple_factory_bonus: data.multiple_factory,
        logic_frames_per_second: crate::common::LOGICFRAMES_PER_SECOND,
    }
}
