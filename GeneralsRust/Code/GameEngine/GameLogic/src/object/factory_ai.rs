//! Unit AI runtime preparation for ObjectFactory.

use super::*;

/// Keep the first authored entry of each kind. Component installation and
/// primary AI selection must refer to exactly the same definitions.
#[derive(Default)]
struct AiDefinitions<'a> {
    primary: Option<&'a ModuleDataHandle>,
    railed: Option<&'a ModuleDataHandle>,
    hack: Option<&'a ModuleDataHandle>,
    assault: Option<&'a ModuleDataHandle>,
    deliver: Option<&'a ModuleDataHandle>,
    deploy: Option<&'a ModuleDataHandle>,
    chinook: Option<&'a ModuleDataHandle>,
    jet: Option<&'a ModuleDataHandle>,
    dozer: Option<&'a ModuleDataHandle>,
    worker: Option<&'a ModuleDataHandle>,
    supply: Option<&'a ModuleDataHandle>,
    transport: Option<&'a ModuleDataHandle>,
    wander: Option<&'a ModuleDataHandle>,
}

impl<'a> AiDefinitions<'a> {
    fn collect(template: &'a dyn ThingTemplate, native: bool) -> Result<Self, String> {
        let mut definitions = Self::default();
        if native && template.is_kind_of(KindOf::Harvester) {
            return Err(
                "receiving Unit constructor does not admit specialized AI birth callbacks".into(),
            );
        }
        for entry in template.get_behavior_module_info() {
            let name = entry.name.as_str();
            if native && name != "AIUpdateInterface" {
                let data = entry.data.read();
                if data.is_ai_module_data()
                    && !(name == "DozerAIUpdate"
                        && data.downcast_ref::<DozerAIUpdateModuleData>().is_some())
                {
                    return Err(
                        "receiving Unit constructor does not admit specialized AI birth callbacks"
                            .into(),
                    );
                }
            }
            let slot = match name {
                "AIUpdateInterface" => &mut definitions.primary,
                "RailedTransportAIUpdate" => &mut definitions.railed,
                "HackInternetAIUpdate" => &mut definitions.hack,
                "AssaultTransportAIUpdate" => &mut definitions.assault,
                "DeliverPayloadAIUpdate" => &mut definitions.deliver,
                "DeployStyleAIUpdate" => &mut definitions.deploy,
                "ChinookAIUpdate" => &mut definitions.chinook,
                "JetAIUpdate" => &mut definitions.jet,
                "DozerAIUpdate" => &mut definitions.dozer,
                "WorkerAIUpdate" => &mut definitions.worker,
                "SupplyTruckAIUpdate" => &mut definitions.supply,
                "TransportAIUpdate" => &mut definitions.transport,
                "WanderAIUpdate" => &mut definitions.wander,
                _ => continue,
            };
            slot.get_or_insert(&entry.data);
        }
        Ok(definitions)
    }

    /// Preserve factory precedence independently of template order, cloning
    /// only the selected base rather than every specialized definition.
    fn primary_data(&self) -> Option<AIUpdateModuleData> {
        fn base<T: 'static>(
            data: Option<&ModuleDataHandle>,
            project: fn(&T) -> &AIUpdateModuleData,
        ) -> Option<AIUpdateModuleData> {
            Some(project(data?.read().downcast_ref::<T>()?).clone())
        }

        base::<AIUpdateModuleData>(self.primary, |data| data)
            .or_else(|| base::<RailedTransportAIUpdateModuleData>(self.railed, |data| &data.base))
            .or_else(|| base::<HackInternetAIUpdateModuleData>(self.hack, |data| &data.base))
            .or_else(|| base::<AssaultTransportAIUpdateModuleData>(self.assault, |data| &data.base))
            .or_else(|| base::<DeliverPayloadAIUpdateModuleData>(self.deliver, |data| &data.base))
            .or_else(|| base::<DeployStyleAIUpdateModuleData>(self.deploy, |data| &data.base))
            .or_else(|| base::<ChinookAIUpdateModuleData>(self.chinook, |data| &data.base))
            .or_else(|| base::<JetAIUpdateModuleData>(self.jet, |data| &data.base))
            .or_else(|| base::<DozerAIUpdateModuleData>(self.dozer, |data| &data.base))
            .or_else(|| base::<WorkerAIUpdateModuleData>(self.worker, |data| &data.base))
            .or_else(|| base::<SupplyTruckAIUpdateModuleData>(self.supply, |data| &data.base))
            .or_else(|| base::<TransportAIUpdateModuleData>(self.transport, |data| &data.base))
            .or_else(|| base::<WanderAIUpdateModuleData>(self.wander, |data| &data.base))
    }
}

pub(in crate::object) fn prepare_unit_ai(
    base_object: &Arc<RwLock<Object>>,
    template: &dyn ThingTemplate,
    object_id: ObjectID,
    lookup: Option<&mut crate::locomotor::LocomotorTemplateLookup<'_>>,
) -> Result<Arc<Mutex<UnitAIUpdate>>, String> {
    let definitions = AiDefinitions::collect(template, lookup.is_some())?;
    let ai_update_module_data = definitions.primary_data();
    let (object_audio, player_index, position) = {
        let owner = base_object.read().map_err(|_| "Unit AI owner poisoned")?;
        (
            crate::helpers::TheAudio::of_object(&owner),
            owner.get_controlling_player_id().unwrap_or(0) as PlayerIndex,
            *owner.get_position(),
        )
    };
    let supply_player = player_index as crate::supply_system::PlayerIndex;
    let supply_ai = template.is_kind_of(KindOf::Harvester).then(|| {
        let mut ai = match definitions.supply {
            Some(data) => {
                SupplyTruckAIUpdate::new_with_module_data(data.clone(), object_id, supply_player)
            }
            None => SupplyTruckAIUpdate::new(
                SupplyTruckAIUpdateData::default(),
                object_id,
                supply_player,
            ),
        };
        ai.bind_owner(base_object);
        ai
    });
    let worker_ai = definitions.worker.map(|data| {
        let mut ai = WorkerAIUpdate::new_with_module_data(data.clone(), object_id, supply_player);
        ai.bind_owner(base_object);
        ai
    });
    let dozer_ai = definitions.dozer.map(|data| {
        let mut ai = DozerAIUpdate::new(data.clone(), object_id);
        ai.bind_audio(object_audio.clone());
        ai
    });
    let chinook_ai = definitions.chinook.map(|data| {
        let mut ai = ChinookAIUpdate::new(data.clone(), object_id, player_index);
        ai.record_original_position(position);
        ai
    });
    let jet_ai = definitions.jet.map(|data| {
        let mut ai = JetAIUpdate::new(data.clone(), object_id);
        ai.bind_audio(object_audio.clone());
        ai
    });
    let railed_transport_ai = definitions
        .railed
        .map(|data| RailedTransportAIUpdate::new(data.clone(), object_id));
    let hack_internet_ai = definitions.hack.map(|data| {
        let mut ai = HackInternetAIUpdate::new(data.clone(), object_id);
        ai.bind_audio(object_audio.clone());
        ai
    });
    let assault_transport_ai = definitions
        .assault
        .map(|data| AssaultTransportAIUpdate::new(data.clone(), object_id));
    let deliver_payload_ai = definitions
        .deliver
        .map(|data| DeliverPayloadAIUpdate::new(data.clone(), object_id));
    let deploy_style_ai = definitions.deploy.map(|data| {
        let mut ai = DeployStyleAIUpdate::new(data.clone(), object_id);
        ai.bind_audio(object_audio);
        ai
    });
    let transport_ai = definitions
        .transport
        .filter(|data| data.is::<TransportAIUpdateModuleData>())
        .map(|_| TransportAIUpdate::new(object_id));
    let wander_ai = definitions
        .wander
        .filter(|data| data.is::<WanderAIUpdateModuleData>())
        .map(|_| WanderAIUpdate::new(object_id));

    let mut ai_update = UnitAIUpdate::new_for_object(
        object_id,
        base_object,
        crate::object::unit::UnitAiComponents {
            supply_truck_ai: supply_ai,
            chinook_ai,
            jet_ai,
            worker_ai,
            dozer_ai,
            railed_transport_ai,
            hack_internet_ai,
            assault_transport_ai,
            deliver_payload_ai,
            transport_ai,
            deploy_style_ai,
            wander_ai,
        },
    );

    if let Some(data) = ai_update_module_data {
        if let Some(lookup) = lookup {
            ai_update.apply_factory_ai_update_module_data_with_locomotors(&data, lookup)?;
        } else {
            ai_update.apply_factory_ai_update_module_data(&data);
        }
    }
    Ok(Arc::new(Mutex::new(ai_update)))
}
