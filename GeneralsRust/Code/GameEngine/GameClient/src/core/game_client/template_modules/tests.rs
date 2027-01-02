use super::*;
use crate::drawable::drawable::DrawableIconTemplates;
use game_engine::common::thing::module::ModuleData;

type NativeCase = (&'static str, ModuleDataHandle, fn(&dyn Module) -> bool);

fn draw_cases() -> Vec<NativeCase> {
    macro_rules! cases {
        ($(($module:ident, $data:ident)),+ $(,)?) => {
            vec![$((stringify!($module), ModuleDataHandle::new($data::new()),
                (|module: &dyn Module| module.as_any().is::<$module>()) as fn(&dyn Module) -> bool)),+]
        };
    }
    cases!(
        (W3DModelDraw, W3DModelDrawModuleData),
        (W3DDefaultDraw, W3DDefaultDrawModuleData),
        (W3DDependencyModelDraw, W3DDependencyModelDrawModuleData),
        (W3DTankDraw, W3DTankDrawModuleData),
        (W3DOverlordTankDraw, W3DOverlordTankDrawModuleData),
        (W3DOverlordAircraftDraw, W3DOverlordAircraftDrawModuleData),
        (W3DOverlordTruckDraw, W3DOverlordTruckDrawModuleData),
        (W3DPoliceCarDraw, W3DPoliceCarDrawModuleData),
        (W3DProjectileStreamDraw, W3DProjectileStreamDrawModuleData),
        (W3DRopeDraw, W3DRopeDrawModuleData),
        (W3DScienceModelDraw, W3DScienceModelDrawModuleData),
        (W3DSupplyDraw, W3DSupplyDrawModuleData),
        (W3DTankTruckDraw, W3DTankTruckDrawModuleData),
        (W3DTracerDraw, W3DTracerDrawModuleData),
        (W3DTreeDraw, W3DTreeDrawModuleData),
        (W3DPropDraw, W3DPropDrawModuleData),
        (W3DTruckDraw, W3DTruckDrawModuleData),
        (W3DLaserDraw, W3DLaserDrawModuleData),
        (W3DDebrisDraw, W3DDebrisDrawModuleData),
    )
}

fn client_cases() -> Vec<NativeCase> {
    vec![
        (
            "LaserUpdate",
            ModuleDataHandle::new(LaserUpdateModuleData::default()),
            |module| module.as_any().is::<LaserUpdateModule>(),
        ),
        (
            "BeaconClientUpdate",
            ModuleDataHandle::new(BeaconClientUpdateModuleData::default()),
            |module| module.as_any().is::<BeaconClientUpdateModule>(),
        ),
        (
            "SwayClientUpdate",
            ModuleDataHandle::new(BaseModuleData::new()),
            |module| module.as_any().is::<SwayClientUpdateModule>(),
        ),
        (
            "AnimatedParticleSysBoneClientUpdate",
            ModuleDataHandle::new(BaseModuleData::new()),
            |module| {
                module
                    .as_any()
                    .is::<AnimatedParticleSysBoneClientUpdateModule>()
            },
        ),
    ]
}

fn complete_template() -> ThingTemplate {
    let mut template = ThingTemplate::new();
    template.set_template_name("AllNativeModules".into());
    for (index, (name, data, _)) in draw_cases().into_iter().enumerate() {
        template.add_draw_module_info(
            name.into(),
            format!("DrawTag{index}").into(),
            data,
            ModuleInterfaceType::DRAW,
        );
    }
    for (index, (name, data, _)) in client_cases().into_iter().enumerate() {
        template.add_client_update_module_info(
            name.into(),
            format!("ClientTag{index}").into(),
            data,
            ModuleInterfaceType::CLIENT_UPDATE,
        );
    }
    template
}

fn basic(client: &mut GameClient, id: DrawableId) -> &mut BasicDrawable {
    client
        .find_drawable_by_id_mut(id)
        .unwrap()
        .as_any_mut()
        .downcast_mut()
        .unwrap()
}

#[test]
fn real_factory_constructs_all_nineteen_draw_and_four_client_update_classes_in_order() {
    crate::test_support::ensure_ambient_host();
    let mut a = GameClient::new().unwrap();
    let mut b = GameClient::new().unwrap();
    let mut a_keys = NameKeyNamespace::new();
    let mut b_keys = NameKeyNamespace::new();
    b_keys.name_to_key("ForeignPrefix");
    let template = complete_template();
    let a_id = a.create_drawable_from_template(&template).unwrap();
    let b_id = b.create_drawable_from_template(&template).unwrap();
    assert_eq!(a_id, b_id);
    let a_modules = basic(&mut a, a_id).get_draw_modules_mut();
    let b_modules = basic(&mut b, b_id).get_draw_modules_mut();
    assert_eq!(a_modules.len(), 23);
    assert_eq!(b_modules.len(), 23);
    for (index, ((name, _, is_expected), (a_module, b_module))) in draw_cases()
        .into_iter()
        .chain(client_cases())
        .zip(a_modules.iter_mut().zip(b_modules))
        .enumerate()
    {
        let tag = if index < 19 {
            format!("DrawTag{index}")
        } else {
            format!("ClientTag{}", index - 19)
        };
        assert_eq!(
            a_module.snapshot_module_identifier(),
            Some(tag.as_str()),
            "{name}"
        );
        assert_eq!(
            b_module.snapshot_module_identifier(),
            Some(tag.as_str()),
            "{name}"
        );
        assert_eq!(
            a_module.drawable_module_type_index(),
            usize::from(index >= 19),
            "{name}"
        );
        let a_logic = a_module.logic_module_mut().unwrap();
        let b_logic = b_module.logic_module_mut().unwrap();
        assert!(is_expected(a_logic), "actual module class {name}");
        assert!(is_expected(b_logic), "peer actual module class {name}");
        {
            let a_key = a_logic.get_module_name_key_with_namespace(&mut a_keys);
            let b_key = b_logic.get_module_name_key_with_namespace(&mut b_keys);
            assert_eq!(a_keys.key_to_name(a_key).as_deref(), Some(name));
            assert_eq!(b_keys.key_to_name(b_key).as_deref(), Some(name));
            assert_ne!(
                a_key, b_key,
                "{name} must query the supplied owner namespace"
            );
        }
        let admitted = if index < 19 {
            template.get_draw_module_info().get_nth_data(index).unwrap()
        } else {
            template.get_client_update_module_info().get_nth_data(index - 19).unwrap()
        };
        let original = admitted.read();
        let a_data = a_logic.get_module_data();
        let b_data = b_logic.get_module_data();
        assert!(std::ptr::eq(&*a_data, &*original), "{name} must share admitted data");
        assert!(std::ptr::eq(&*b_data, &*original), "peer {name} must share admitted data");
        drop((a_data, b_data, original));
        let original_tag = admitted.read().get_module_tag_name_key();
        admitted.write().set_module_tag_name_key(original_tag.wrapping_add(1));
        assert_eq!(a_logic.get_module_data().get_module_tag_name_key(), original_tag.wrapping_add(1), "{name}");
        assert_eq!(b_logic.get_module_data().get_module_tag_name_key(), original_tag.wrapping_add(1), "peer {name}");
        admitted.write().set_module_tag_name_key(original_tag);
        assert_ne!(
            a_logic as *const dyn Module as *const (), b_logic as *const dyn Module as *const (),
            "{name} must have separate receiving allocations"
        );
        if let Some(laser) = a_logic.as_any_mut().downcast_mut::<LaserUpdateModule>() {
            assert!(laser.uses_owned_services());
        }
    }
    assert_eq!(a.drawables.owned_laser_order, [a_id]);
    assert_eq!(b.drawables.owned_laser_order, [b_id]);
}

#[test]
fn actual_template_modules_restore_typed_continuation_in_bucket_order() {
    crate::test_support::ensure_ambient_host();
    let template = complete_template();
    let mut source = GameClient::new().unwrap();
    let mut receiving = GameClient::new().unwrap();
    let source_id = source.create_drawable_from_template(&template).unwrap();
    let receiving_id = receiving.create_drawable_from_template(&template).unwrap();
    assert_eq!(source_id, receiving_id);

    let archive = basic(&mut source, source_id).capture_archive().unwrap();
    let saved_tags: Vec<_> = archive
        .modules
        .iter()
        .map(|module| module.identifier.as_str())
        .collect();
    assert_eq!(
        saved_tags,
        [
            "DrawTag0", "DrawTag2", "DrawTag3", "DrawTag4", "DrawTag5", "DrawTag6",
            "DrawTag7", "DrawTag9", "DrawTag10", "DrawTag11", "DrawTag12", "DrawTag16",
            "DrawTag18", "ClientTag0", "ClientTag1", "ClientTag2",
        ]
    );
    let recipient = basic(&mut receiving, receiving_id);
    recipient
        .apply_archive(&archive, None, true, &DrawableIconTemplates::default())
        .unwrap();
    assert_eq!(recipient.get_draw_modules_mut().len(), 23);
    assert_eq!(recipient.capture_archive().unwrap(), archive);
}

fn baseline_template() -> ThingTemplate {
    let mut template = ThingTemplate::new();
    template.set_template_name("PreservedReceiver".into());
    template.add_draw_module_info(
        "W3DModelDraw".into(),
        "Baseline".into(),
        ModuleDataHandle::new(W3DModelDrawModuleData::new()),
        ModuleInterfaceType::DRAW,
    );
    template
}

#[derive(Debug, Default, Clone)]
struct BeaconDataView(BeaconClientUpdateModuleData);

impl ModuleData for BeaconDataView {
    fn set_module_tag_name_key(&mut self, key: u32) {
        self.0.module_tag_name_key = key;
    }
    fn get_module_tag_name_key(&self) -> u32 {
        self.0.module_tag_name_key
    }
    fn as_any(&self) -> &dyn std::any::Any {
        &self.0
    }
}

