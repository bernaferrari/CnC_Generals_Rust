use game_engine::common::common_services::CommonServicesScope;
use game_client_rust::core::game_client::{GameClient, ReceivingDrawablePolicy};
use game_client_rust::drawable::drawable::BasicDrawable;
use game_client_rust::drawable::drawable::DrawableId;
use game_engine::common::ini::INILoadType;
use game_engine::common::name_key_generator::NameKeyNamespace;
use game_engine::common::thing::module::StaticGameLodLevel;
use game_engine::common::thing::module_factory::ModuleFactory;
use game_engine::common::thing::receiving_module_content::ReceivingModuleContent;

fn roster(client: &GameClient) -> Vec<DrawableId> {
    let mut ids = Vec::new();
    client
        .iterate_drawables_in_region(None, |drawable| ids.push(drawable.get_id()))
        .unwrap();
    ids
}

