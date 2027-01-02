pub mod assault_transport_ai_update {
    
    
    
    

    pub(crate) use generals_sim::object::ai_subclass_data::AssaultTransportAIUpdateModuleData;
}

pub mod chinook_ai_update {
    

    
    
    
    
    

    pub(crate) use generals_sim::object::ai_subclass_data::ChinookAIUpdateModuleData;
}

pub mod deliver_payload_data {
    use std::sync::Arc;

    use crate::effects::FXList;
    use crate::weapon::WeaponTemplate;

    pub(crate) type DeliverPayloadData =
        generals_sim::object_creation_list::DeliverPayloadData<FXList, Arc<WeaponTemplate>>;
}

pub mod deliver_payload_ai_update {
    
    
    

    pub(crate) use game_engine::common::thing::deliver_payload_ai_data::DeliverPayloadAIUpdateModuleData;
}

pub mod deploy_style_ai_update {
    
    
    

    pub(crate) use generals_sim::object::ai_subclass_data::DeployStyleAIUpdateModuleData;
}

pub mod dozer_ai_update {
    
    

    
    
    
    
    
    
    

    pub(crate) use game_engine::common::thing::builder_ai_data::DozerAIUpdateModuleData;
    
pub(crate) use generals_sim::dozer::DozerTask;

    pub mod owned_state {
        

        #[cfg(test)]
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub(crate) struct DozerOwnedObservation {
            pub(crate) primary: u32,
            pub(crate) action: u32,
            pub(crate) goal: ObjectID,
            pub(crate) position: Coord3D,
            pub(crate) current_task: DozerTask,
            pub(crate) idle_marked: bool,
            pub(crate) enter_frame: Option<u32>,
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
}

pub mod hack_internet_ai_update {
    
    
    
    

    pub(crate) use generals_sim::object::ai_subclass_data::HackInternetAIUpdateModuleData;
}

pub mod jet_ai_update {
    
    
    

    pub(crate) use game_engine::common::thing::jet_ai_data::JetAIUpdateModuleData;
}

pub mod missile_ai_update {
    
}

pub mod railed_transport_ai_update {
    

    
    
    
    

    pub(crate) use generals_sim::object::ai_subclass_data::RailedTransportAIUpdateModuleData;
}

pub mod railroad_guide_ai_update {
    
    

    
    
    
    

    pub(crate) use generals_sim::object::railroad_guide_ai_update::RailroadBehaviorModuleData;
}

pub mod supply_truck_ai_update {
    pub(crate) use generals_sim::object::ai_subclass_data::SupplyTruckAIUpdateModuleData;

    
}

pub mod transport_ai_update {
    
    

    pub(crate) use generals_sim::object::ai_subclass_data::TransportAIUpdateModuleData;
}

pub mod wander_ai_update {
    
    
    

    pub(crate) use generals_sim::object::ai_subclass_data::WanderAIUpdateModuleData;
}

pub mod worker_ai_update {
    pub(crate) use game_engine::common::thing::builder_ai_data::WorkerAIUpdateModuleData;

    
}

pub(crate) use assault_transport_ai_update::*;
pub(crate) use chinook_ai_update::*;
pub(crate) use deliver_payload_ai_update::*;
pub(crate) use deliver_payload_data::*;
pub(crate) use deploy_style_ai_update::*;
pub use dozer_ai_update::*;
pub(crate) use hack_internet_ai_update::*;
pub(crate) use jet_ai_update::*;
pub(crate) use railed_transport_ai_update::*;
pub(crate) use supply_truck_ai_update::*;
pub(crate) use transport_ai_update::*;
pub(crate) use wander_ai_update::*;
pub(crate) use worker_ai_update::*;
