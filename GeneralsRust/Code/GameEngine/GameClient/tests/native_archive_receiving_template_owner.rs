mod support;
use game_client_rust::core::game_client::{GameClient, ReceivingDrawablePolicy};
use game_client_rust::drawable::BasicDrawable;
use game_engine::common::common_services::CommonServicesScope;
use game_engine::common::{
    ini::INILoadType,
    name_key_generator::NameKeyNamespace,
    thing::{
        module::StaticGameLodLevel, module_factory::ModuleFactory,
        receiving_module_content::ReceivingModuleContent,
    },
};
fn content(namespace_prefix: &str) -> ReceivingModuleContent {
    let mut modules = ModuleFactory::new_receiving(NameKeyNamespace::new());
    if !namespace_prefix.is_empty() {
        modules
            .receiving_name_keys_mut()
            .unwrap()
            .name_to_key(namespace_prefix);
    }
    gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut modules).unwrap();
    let mut content = ReceivingModuleContent::new(modules);
    content
        .load_ini_text(
            "Object RestoreReceivingTemplate\nBuildCost = 50\nDraw = W3DTankDraw TankTag\nTreadAnimationRate = 1.5\nEnd\nEnd",
            INILoadType::Overwrite,
        )
        .unwrap();
    content
}

fn override_build_cost(base: &ReceivingModuleContent, build_cost: u32) -> ReceivingModuleContent {
    let mut content = base.clone();
    content
        .load_ini_text(
            &format!("Object RestoreReceivingTemplate\nBuildCost = {build_cost}\nEnd"),
            INILoadType::CreateOverrides,
        )
        .unwrap();
    content
}

fn policy() -> ReceivingDrawablePolicy {
    ReceivingDrawablePolicy {
        time_of_day: Some(game_client_rust::system::TimeOfDay::Afternoon),
        use_draw_module_lod: true,
        static_game_lod: StaticGameLodLevel::High,
        use_tree_sway: true,
    }
}

fn restored_tank_module_key(
    client: &mut GameClient,
    drawable_id: game_client_rust::drawable::DrawableId,
) -> u32 {
    let drawable = client.find_drawable_by_id_mut(drawable_id).unwrap();
    let basic = drawable
        .as_any_mut()
        .downcast_mut::<BasicDrawable>()
        .unwrap();
    let module = basic.get_draw_modules_mut().first_mut().unwrap();
    assert_eq!(module.snapshot_module_identifier(), Some("TankTag"));
    let module = module.logic_module_mut().unwrap();
    let guard = module.get_module_data();
    let data = guard
        .as_any()
        .downcast_ref::<gamelogic::object::draw::W3DTankDrawModuleData>()
        .unwrap();
    assert_eq!(data.tread_animation_rate, 1.5_f32 * (1.0_f32 / 30.0));
    module.get_module_tag_name_key()
}

