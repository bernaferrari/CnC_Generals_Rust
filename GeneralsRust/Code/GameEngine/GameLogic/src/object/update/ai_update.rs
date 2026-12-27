pub mod assault_transport_ai_update {
    use crate::ai::AiCommandParams;
    use crate::common::ObjectID;
    use crate::modules::{AIUpdateInterface, AssaultTransportAIUpdateInterface};
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::ai_subclass_data::AssaultTransportAIUpdateModuleData;

    #[derive(Debug)]
    pub struct AssaultTransportAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl AssaultTransportAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for AssaultTransportAIUpdateModule {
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

    #[derive(Debug, Default)]
    pub struct AssaultTransportAIUpdate;

    impl AssaultTransportAIUpdate {
        pub fn new(_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
            Self
        }

        pub fn handle_command(&mut self, _command: &AiCommandParams) {}

        pub fn update(
            &mut self,
            _ai: &mut dyn AIUpdateInterface,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
    }

    impl AssaultTransportAIUpdateInterface for AssaultTransportAIUpdate {
        fn begin_assault(&mut self, _designated_target: Option<ObjectID>) {}
    }
}

pub mod chinook_ai_update {
    use std::sync::{Arc, RwLock};

    use crate::ai::AiCommandParams;
    use crate::ai::states::AIStateMachineDriver;
    use crate::common::{CommandSourceType, Coord3D, ObjectID, Real};
    use crate::modules::ai_state_runtime::AiStateRuntime;
    use crate::modules::{AIUpdateInterface, SupplyTruckAIInterface};
    use crate::object::Object;
    use crate::object::production::AIFreeToExitType;
    use crate::object::unit::UnitAiStateLoan;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::ai_subclass_data::ChinookAIUpdateModuleData;

    #[derive(Debug, Default)]
    pub struct ChinookAIUpdate;

    impl ChinookAIUpdate {
        pub fn new(_data: ModuleDataHandle, _object_id: ObjectID, _player_index: i32) -> Self {
            Self
        }

        pub fn record_original_position(&mut self, _pos: Coord3D) {}

        pub fn is_doing_combat_drop(&self) -> bool {
            false
        }

        pub fn handle_command(
            &mut self,
            _params: &AiCommandParams,
            _ai: &mut dyn AIUpdateInterface,
        ) -> bool {
            false
        }

        pub fn private_idle(&mut self, _cmd_source: CommandSourceType) {}

        pub fn private_attack_object(
            &self,
            _victim_id: ObjectID,
            _max_shots_to_fire: i32,
            _cmd_source: CommandSourceType,
        ) {
        }

        pub fn is_idle(&self) -> bool {
            true
        }

        pub fn is_currently_ferrying_supplies(&self) -> bool {
            false
        }

        pub fn is_available_for_supplying(&self) -> bool {
            false
        }

        pub fn is_allowed_to_adjust_destination(&self) -> bool {
            true
        }

        pub fn get_ai_free_to_exit(&self, _exiter: &Object) -> AIFreeToExitType {
            AIFreeToExitType::FreeToExit
        }

        pub fn get_upgraded_supply_boost(&self) -> u32 {
            0
        }

        pub fn update(
            &mut self,
            _ai: &mut dyn AIUpdateInterface,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
    }

    impl SupplyTruckAIInterface for ChinookAIUpdate {
        fn get_supplies_count(&self) -> Result<i32, Box<dyn std::error::Error + Send + Sync>> {
            Ok(0)
        }

        fn get_number_boxes(&self) -> i32 {
            0
        }

        fn get_action_delay_for_dock(
            &self,
            _dock_id: ObjectID,
        ) -> Result<u32, Box<dyn std::error::Error + Send + Sync>> {
            Ok(0)
        }

        fn set_force_wanting_state(&mut self, _enabled: bool) {}

        fn is_forced_into_wanting_state(&self) -> bool {
            false
        }

        fn set_force_busy_state(&mut self, _enabled: bool) {}

        fn is_forced_into_busy_state(&self) -> bool {
            false
        }

        fn get_preferred_dock_id(&self) -> Option<ObjectID> {
            None
        }

        fn get_warehouse_scan_distance(&self, _is_ai_player: bool) -> Option<Real> {
            Some(0.0)
        }

        fn is_available_for_supplying(&self) -> bool {
            false
        }

        fn is_currently_ferrying_supplies(&self) -> bool {
            false
        }

        fn lose_one_box(&mut self) -> bool {
            false
        }

        fn gain_one_box(&mut self, _remaining_stock: i32) -> bool {
            false
        }

        fn get_upgraded_supply_boost(&self) -> u32 {
            0
        }
    }

    #[derive(Debug)]
    pub struct ChinookAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl ChinookAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for ChinookAIUpdateModule {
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
}

pub mod deliver_payload_data {
    use std::sync::Arc;

    use crate::effects::FXList;
    use crate::weapon::WeaponTemplate;

    pub type DeliverPayloadData =
        generals_sim::object_creation_list::DeliverPayloadData<FXList, Arc<WeaponTemplate>>;
}

pub mod deliver_payload_ai_update {
    use crate::common::{Bool, Coord3D, ObjectID};
    use crate::modules::{AIUpdateInterface, DeliverPayloadAIUpdateInterface};
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use game_engine::common::thing::deliver_payload_ai_data::DeliverPayloadAIUpdateModuleData;

    #[derive(Debug)]
    pub struct DeliverPayloadAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl DeliverPayloadAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for DeliverPayloadAIUpdateModule {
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

    #[derive(Debug, Default)]
    pub struct DeliverPayloadAIUpdate;

    impl DeliverPayloadAIUpdate {
        pub fn new(_module_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
            Self
        }

        pub fn update(
            &mut self,
            _ai: &mut dyn AIUpdateInterface,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }

        pub fn is_delivering_payload(&self) -> bool {
            false
        }

        pub fn get_target_pos(&self) -> &Coord3D {
            &Coord3D::ZERO
        }

        pub fn get_move_to_pos(&self) -> &Coord3D {
            &Coord3D::ZERO
        }

        pub fn is_allowed_to_respond_to_ai_commands(&self) -> bool {
            true
        }
    }

    impl DeliverPayloadAIUpdateInterface for DeliverPayloadAIUpdate {
        fn get_target_pos(&self) -> &Coord3D {
            &Coord3D::ZERO
        }

        fn get_move_to_pos(&self) -> &Coord3D {
            &Coord3D::ZERO
        }

        fn is_delivering_payload(&self) -> Bool {
            false
        }

        fn is_allowed_to_respond_to_ai_commands(&self) -> Bool {
            true
        }
    }
}

pub mod deploy_style_ai_update {
    use crate::common::ObjectID;
    use crate::modules::AIUpdateInterface;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::ai_subclass_data::DeployStyleAIUpdateModuleData;

    #[derive(Debug)]
    pub struct DeployStyleAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl DeployStyleAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for DeployStyleAIUpdateModule {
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

    #[derive(Debug, Default)]
    pub struct DeployStyleAIUpdate;

    impl DeployStyleAIUpdate {
        pub(crate) fn bind_audio(&mut self, _audio: Option<crate::helpers::TheAudio>) {}

        pub fn new(_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
            Self
        }

        pub fn update(
            &mut self,
            _ai: &mut dyn AIUpdateInterface,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
    }
}

pub mod dozer_ai_update {
    use std::any::Any;
    use std::sync::{Arc, Mutex, RwLock};

    use crate::common::{CommandSourceType, Coord3D, INVALID_ID, ObjectID, Real};
    use crate::helpers::{FindPositionOptions, TheAudio};
    use crate::modules::AIUpdateInterface;
    use crate::object::Object;
    use crate::state_machine::StateReturnType;
    use game_engine::common::audio::AudioEventRts;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };
    use generals_sim::dozer::DOZER_NUM_TASKS;

    pub use game_engine::common::thing::builder_ai_data::DozerAIUpdateModuleData;
    pub use generals_sim::dozer::{
        DozerBuildSubTask, DozerDockPoint, DozerDockPointInfo, DozerTask,
    };

    pub mod owned_state {
        use super::{Coord3D, DozerTask, ObjectID};

        #[cfg(test)]
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub(crate) struct DozerOwnedObservation {
            pub primary: u32,
            pub action: u32,
            pub goal: ObjectID,
            pub position: Coord3D,
            pub current_task: DozerTask,
            pub idle_marked: bool,
            pub enter_frame: Option<u32>,
        }
    }

    #[cfg(test)]
    pub mod construction_callback_tests {
        use std::sync::{Arc, RwLock};

        use crate::object::Object;

        pub(crate) fn complete_dozer_for_test(
            _builder: &Arc<RwLock<Object>>,
            _structure: &Arc<RwLock<Object>>,
            _rebuild: bool,
        ) {
        }
    }

    #[derive(Debug, Default)]
    pub struct DozerAIUpdate;

    impl DozerAIUpdate {
        pub(crate) fn bind_audio(&mut self, _audio: Option<TheAudio>) {}

        pub fn new(_data: ModuleDataHandle, _object_id: ObjectID) -> Self {
            Self
        }

        pub fn get_current_task(&self) -> DozerTask {
            DozerTask::Invalid
        }

        pub fn is_task_pending(&self, _task: DozerTask) -> bool {
            false
        }

        pub fn is_any_task_pending(&self) -> bool {
            false
        }

        pub fn cancel_task(&mut self, _task: DozerTask) {}

        pub(crate) fn cancel_task_bookkeeping_owned(
            &mut self,
            _task: DozerTask,
        ) -> Result<(), String> {
            Ok(())
        }

        pub(crate) fn finish_cancelled_task_on_idle_owned(
            &mut self,
            _task: DozerTask,
        ) -> Result<(), String> {
            Ok(())
        }

        pub fn on_delete(&mut self) {}

        pub fn set_build_task(
            &mut self,
            _building_id: ObjectID,
            _total_build_frames: u32,
            _max_health: f32,
            _is_rebuild: bool,
            _owner_airborne: bool,
        ) {
        }

        pub fn start_building_sound(
            &mut self,
            _sound: &AudioEventRts,
            _construction_site_id: ObjectID,
        ) {
        }

        pub fn finish_building_sound(&mut self) {}

        pub fn update(&mut self) -> StateReturnType {
            StateReturnType::Continue
        }

        pub(crate) fn update_with_ai(
            &mut self,
            _parent: &mut dyn AIUpdateInterface,
            _owner: Option<&Arc<RwLock<Object>>>,
        ) -> StateReturnType {
            StateReturnType::Continue
        }

        pub fn find_good_build_or_repair_position(
            _me: &Object,
            _target: &Object,
            _position_out: &mut Coord3D,
        ) -> bool {
            false
        }

        #[cfg(test)]
        pub(crate) fn owned_state_observation_for_test(
            &self,
        ) -> owned_state::DozerOwnedObservation {
            owned_state::DozerOwnedObservation {
                primary: 0,
                action: 0,
                goal: INVALID_ID,
                position: Coord3D::ZERO,
                current_task: DozerTask::Invalid,
                idle_marked: false,
                enter_frame: None,
            }
        }

        pub(crate) fn finish_cancelled_task_with_world(
            &mut self,
            _task: DozerTask,
            _world: &mut dyn crate::modules::ai_world::AiWorld,
        ) -> Result<(), String> {
            Ok(())
        }

        pub(crate) fn validate_owned_snapshot(&self) -> Result<(), String> {
            Ok(())
        }
    }

    impl crate::modules::DozerAIUpdateInterface for DozerAIUpdate {
        fn admit_placed_build(
            &mut self,
            _scaffold: &Object,
            _dock: Coord3D,
            _total_build_frames: u32,
            _max_health: f32,
            _frame: u32,
        ) -> Result<(), String> {
            Ok(())
        }

        fn active_build_target(&self) -> Option<ObjectID> {
            None
        }

        #[cfg(test)]
        fn owned_state_observation_for_test(&self) -> Option<owned_state::DozerOwnedObservation> {
            Some(DozerAIUpdate::owned_state_observation_for_test(self))
        }

        #[cfg(test)]
        fn construction_move_for_test(&self) -> Option<(Coord3D, bool)> {
            None
        }

        #[cfg(test)]
        fn build_dock_sub_task_for_test(&self) -> DozerBuildSubTask {
            DozerBuildSubTask::SelectBuildDockLocation
        }

        #[cfg(test)]
        fn build_end_dock_for_test(&self) -> Option<Coord3D> {
            None
        }

        fn validate_owned_snapshot(&self) -> Result<(), String> {
            Ok(())
        }

        fn finish_cancelled_task_with_world(
            &mut self,
            _task: DozerTask,
            _world: &mut dyn crate::modules::ai_world::AiWorld,
        ) -> Result<(), String> {
            Ok(())
        }

        fn set_build_task(
            &mut self,
            _building_id: ObjectID,
            _total_build_frames: u32,
            _max_health: f32,
            _is_rebuild: bool,
            _owner_airborne: bool,
        ) {
        }

        fn cancel_task(&mut self, _task: DozerTask) {}

        fn supports_owned_task_cancel(&self) -> bool {
            false
        }

        fn cancel_task_bookkeeping_owned(&mut self, _task: DozerTask) -> Result<(), String> {
            Ok(())
        }

        fn finish_cancelled_task_on_idle_owned(&mut self, _task: DozerTask) -> Result<(), String> {
            Ok(())
        }

        fn get_current_task(&self) -> DozerTask {
            DozerTask::Invalid
        }

        fn is_task_pending(&self, _task: DozerTask) -> bool {
            false
        }

        fn is_any_task_pending(&self) -> bool {
            false
        }
    }

    #[derive(Debug)]
    pub struct DozerAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
        inherited: crate::object::update::AIUpdateInterfaceModule,
    }

    impl DozerAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            let inherited =
                crate::object::update::AIUpdateInterfaceModule::new(module_name_key, data.clone());
            Self {
                module_name_key,
                data,
                inherited,
            }
        }

        pub(crate) fn set_runtime_ai(&mut self, runtime: Arc<Mutex<dyn AIUpdateInterface>>) {
            self.inherited.set_runtime_ai(runtime);
        }
    }

    impl Module for DozerAIUpdateModule {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }

        fn get_initial_wake_frame(&mut self) -> Option<u32> {
            self.inherited.get_initial_wake_frame()
        }

        fn record_scheduled_wake(
            &mut self,
            frame: u32,
            phase: game_engine::common::thing::update_module::SleepyUpdatePhase,
        ) {
            self.inherited.record_scheduled_wake(frame, phase);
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
}

pub mod hack_internet_ai_update {
    use crate::ai::AiCommandParams;
    use crate::ai::states::AIStateMachineDriver;
    use crate::common::ObjectID;
    use crate::modules::{AIUpdateInterface, HackInternetAIUpdateInterface};
    use crate::object::unit::UnitAiStateLoan;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::ai_subclass_data::HackInternetAIUpdateModuleData;

    #[derive(Debug)]
    pub struct HackInternetAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl HackInternetAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for HackInternetAIUpdateModule {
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

    #[derive(Debug, Default)]
    pub struct HackInternetAIUpdate;

    impl HackInternetAIUpdate {
        pub(crate) fn bind_audio(&mut self, _audio: Option<crate::helpers::TheAudio>) {}

        pub fn new(_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
            Self
        }

        pub fn has_pending_command(&self) -> bool {
            false
        }

        pub fn handle_command(
            &mut self,
            _params: &AiCommandParams,
            _ai: &mut dyn AIUpdateInterface,
        ) -> bool {
            false
        }

        pub fn hack_internet(&mut self) {}

        pub fn update(
            &mut self,
            _ai: &mut dyn AIUpdateInterface,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
    }

    impl HackInternetAIUpdateInterface for HackInternetAIUpdate {
        fn is_hacking(&self) -> bool {
            false
        }

        fn is_hacking_packing_or_unpacking(&self) -> bool {
            false
        }
    }
}

pub mod jet_ai_update {
    use crate::ai::states::AIStateMachineDriver;
    use crate::ai::{AiCommandParams, AiCommandType};
    use crate::common::{Bool, CommandSourceType, Coord3D, LocomotorSetType, ObjectID, Real};
    use crate::object::unit::UnitAiStateLoan;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use game_engine::common::thing::jet_ai_data::JetAIUpdateModuleData;

    #[derive(Debug, Default)]
    pub struct JetAIUpdate;

    impl JetAIUpdate {
        pub(crate) fn bind_audio(&mut self, _audio: Option<crate::helpers::TheAudio>) {}

        pub fn new(_data: ModuleDataHandle, _object_id: ObjectID) -> Self {
            Self
        }

        pub fn on_object_created(&mut self, _ai: &mut UnitAiStateLoan<'_, '_>) {}

        pub fn allow_air_loco(&self) -> bool {
            false
        }

        pub fn has_pending_command(&self) -> bool {
            false
        }

        pub fn is_takeoff_or_landing_in_progress(&self) -> bool {
            false
        }

        pub fn is_taxiing_to_parking(&self) -> bool {
            false
        }

        pub fn parking_offset(&self) -> Real {
            0.0
        }

        pub fn needs_runway(&self) -> Bool {
            false
        }

        pub fn keeps_parking_space_when_airborne(&self) -> Bool {
            false
        }

        pub fn is_out_of_special_reload_ammo(&self) -> bool {
            false
        }

        pub fn is_allowed_to_move_away_from_unit(&self) -> bool {
            true
        }

        pub fn is_doing_ground_movement(&self) -> bool {
            false
        }

        pub fn get_treat_as_aircraft_for_loco_dist_to_goal(&self) -> bool {
            false
        }

        pub fn desired_locomotor_set(&self) -> Option<LocomotorSetType> {
            None
        }

        pub fn is_reloading(&self) -> bool {
            false
        }

        pub fn handle_command(
            &mut self,
            _params: &AiCommandParams,
            _ai: &mut UnitAiStateLoan<'_, '_>,
            _driver: &mut AIStateMachineDriver<'_>,
        ) -> bool {
            false
        }

        pub fn get_sneaky_targeting_offset(&self, _offset: &mut Coord3D) -> bool {
            false
        }

        pub fn add_targeter(&mut self, _id: ObjectID, _add: bool) {}

        pub fn is_temporarily_preventing_aim_success(&self) -> bool {
            false
        }

        pub fn update_with_ai(
            &mut self,
            _ai: &mut UnitAiStateLoan<'_, '_>,
            _driver: &mut AIStateMachineDriver<'_>,
            _inherited_is_moving: bool,
        ) {
        }

        pub fn notify_victim_is_dead(&mut self) {}

        pub fn update(&mut self) {}
    }

    #[derive(Debug)]
    pub struct JetAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl JetAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for JetAIUpdateModule {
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
}

pub mod missile_ai_update {
    pub use crate::object::update::missile_ai_update::*;
}

pub mod railed_transport_ai_update {
    use std::sync::{Arc, RwLock};

    use crate::ai::states::AIStateMachineDriver;
    use crate::common::{CommandSourceType, Int, ObjectID};
    use crate::modules::AIUpdateInterface;
    use crate::object::Object;
    use crate::object::unit::UnitAiStateLoan;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::ai_subclass_data::RailedTransportAIUpdateModuleData;

    #[derive(Debug)]
    pub struct RailedTransportAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl RailedTransportAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for RailedTransportAIUpdateModule {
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

    #[derive(Debug, Default)]
    pub struct RailedTransportAIUpdate;

    impl RailedTransportAIUpdate {
        pub fn new(_data: ModuleDataHandle, _owner_id: ObjectID) -> Self {
            Self
        }

        pub fn update(
            &mut self,
            _ai: &mut dyn AIUpdateInterface,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
    }
}

pub mod railroad_guide_ai_update {
    use std::any::Any;
    use std::sync::{Arc, RwLock};

    use crate::common::Bool;
    use crate::modules::{
        BehaviorModuleInterface, CollideModuleInterface, UPDATE_SLEEP_FOREVER,
        UpdateModuleInterface, UpdateSleepTime,
    };
    use crate::object::Object as GameObject;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType, TrainControlInterface, TrainPullInfo,
    };

    pub use generals_sim::object::railroad_guide_ai_update::RailroadBehaviorModuleData;

    #[derive(Debug, Default)]
    pub struct RailroadBehavior;

    impl RailroadBehavior {
        pub fn new(
            _object: Arc<RwLock<GameObject>>,
            _module_data: ModuleDataHandle,
        ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
            Ok(Self)
        }

        pub fn set_held(&mut self, _held: Bool) {}
    }

    impl UpdateModuleInterface for RailroadBehavior {
        fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
            Ok(UPDATE_SLEEP_FOREVER)
        }
    }

    impl BehaviorModuleInterface for RailroadBehavior {
        fn get_module_name(&self) -> &'static str {
            "RailroadBehavior"
        }

        fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
            Some(self)
        }
    }

    impl CollideModuleInterface for RailroadBehavior {
        fn on_collision(
            &mut self,
            _object_id: crate::common::ObjectID,
            _other_id: crate::common::ObjectID,
        ) {
        }
    }

    pub struct RailroadBehaviorModule {
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        behavior: RailroadBehavior,
    }

    impl RailroadBehaviorModule {
        pub fn new(
            module_name_key: NameKeyType,
            data: ModuleDataHandle,
            object: Arc<RwLock<GameObject>>,
        ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
            let behavior = RailroadBehavior::new(object, data.clone())?;
            Ok(Self {
                module_name_key,
                module_data: data,
                behavior,
            })
        }

        pub fn behavior(&self) -> &RailroadBehavior {
            &self.behavior
        }

        pub fn behavior_mut(&mut self) -> &mut RailroadBehavior {
            &mut self.behavior
        }
    }

    impl Module for RailroadBehaviorModule {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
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

        fn get_train_control_interface(&mut self) -> Option<&mut dyn TrainControlInterface> {
            Some(self)
        }

        fn get_update_module_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
        {
            Some(self.behavior_mut())
        }

        fn get_sleepy_update_interface(
            &mut self,
        ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface>
        {
            Some(self.behavior_mut())
        }
    }

    impl TrainControlInterface for RailroadBehaviorModule {
        fn has_ever_been_hitched(&self) -> bool {
            false
        }

        fn get_pulled(&mut self, _info: &mut TrainPullInfo) {}

        fn set_held(&mut self, _held: Bool) {}

        fn set_train_wall(&mut self, _on: bool) {}

        fn disembark_passengers(&mut self) {}

        fn destroy_whole_train_now(&mut self) {}
    }
}

pub mod supply_truck_ai_update {
    pub use crate::ai::modules::SupplyTruckAIUpdate;
    pub use generals_sim::object::ai_subclass_data::SupplyTruckAIUpdateModuleData;

    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    #[derive(Debug)]
    pub struct SupplyTruckAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl SupplyTruckAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for SupplyTruckAIUpdateModule {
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
}

pub mod transport_ai_update {
    use crate::common::{CommandSourceType, Coord3D, ObjectID};
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::ai_subclass_data::TransportAIUpdateModuleData;

    #[derive(Debug)]
    pub struct TransportAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl TransportAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for TransportAIUpdateModule {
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

    #[derive(Debug, Default)]
    pub struct TransportAIUpdate;

    impl TransportAIUpdate {
        pub fn new(_owner_id: ObjectID) -> Self {
            Self
        }

        pub fn private_attack_object(
            &self,
            _victim_id: ObjectID,
            _max_shots_to_fire: i32,
            _cmd_source: CommandSourceType,
        ) {
        }
    }
}

pub mod wander_ai_update {
    use crate::common::ObjectID;
    use crate::modules::AIUpdateInterface;
    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    pub use generals_sim::object::ai_subclass_data::WanderAIUpdateModuleData;

    #[derive(Debug)]
    pub struct WanderAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl WanderAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for WanderAIUpdateModule {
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

    #[derive(Debug, Default)]
    pub struct WanderAIUpdate;

    impl WanderAIUpdate {
        pub fn new(_owner_id: ObjectID) -> Self {
            Self
        }

        pub fn update(
            &mut self,
            _ai: &mut dyn AIUpdateInterface,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
    }
}

pub mod worker_ai_update {
    pub use crate::ai::modules::WorkerAIUpdate;
    pub use game_engine::common::thing::builder_ai_data::WorkerAIUpdateModuleData;

    use game_engine::common::thing::module::{
        Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
    };

    #[derive(Debug)]
    pub struct WorkerAIUpdateModule {
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    }

    impl WorkerAIUpdateModule {
        pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
            Self {
                module_name_key,
                data,
            }
        }
    }

    impl Module for WorkerAIUpdateModule {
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
}

pub use assault_transport_ai_update::*;
pub use chinook_ai_update::*;
pub use deliver_payload_ai_update::*;
pub use deliver_payload_data::*;
pub use deploy_style_ai_update::*;
pub use dozer_ai_update::*;
pub use hack_internet_ai_update::*;
pub use jet_ai_update::*;
pub use missile_ai_update::*;
pub use railed_transport_ai_update::*;
pub use railroad_guide_ai_update::*;
pub use supply_truck_ai_update::*;
pub use transport_ai_update::*;
pub use wander_ai_update::*;
pub use worker_ai_update::*;
