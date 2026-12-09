//! CPP AIUpdate.cpp936–952 and DozerAIUpdate.cpp2421–2480 inherited ownership.
//! This is inherited AI/Update continuation; full DozerMachine saves reject.
use super::*;
use crate::modules::ai_world::AiWorld;
use crate::object::update::ai_update::dozer_ai_update::{
    DozerAIUpdateModule, DozerAIUpdateModuleData,
};
use std::io::Cursor;
use std::sync::Mutex;

fn template() -> Arc<dyn ThingTemplate> {
    let mut base = DefaultThingTemplate::new("OwnedDozerClock".into());
    base.add_kind_of(KindOf::Dozer);
    base.add_kind_of(KindOf::Vehicle);
    let mut data = DozerAIUpdateModuleData::default();
    data.base.set_locomotor_set_entries(
        crate::common::LocomotorSetType::Normal,
        vec!["NativeEnterGround".into()],
    );
    let _ = infantry_template();
    Arc::new(EntryTemplate {
        base,
        modules: vec![TemplateModuleInfo {
            name: "DozerAIUpdate".into(),
            module_tag: "OwnedDozerClockAI".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(data),
            interface_mask: ModuleInterfaceType::UPDATE,
        }],
    })
}
fn world() -> NativeMatch {
    NativeMatch::with_source_template(50.0, container_template(), false, template())
}
fn installed(
    game: &NativeMatch,
) -> (
    Arc<Mutex<dyn crate::modules::AIUpdateInterface>>,
    game_engine::common::thing::update_module::UpdateModulePtr,
) {
    let owner = game.source.read().unwrap();
    (
        owner.get_ai_update_interface().unwrap(),
        owner.installed_update_proxy_named("DozerAIUpdate").unwrap(),
    )
}
fn wake(game: &NativeMatch) -> u32 {
    game.source
        .read()
        .unwrap()
        .find_update_module("DozerAIUpdate")
        .unwrap()
        .with_module(|module| module.get_initial_wake_frame().unwrap())
}
fn queue(ai: &Arc<Mutex<dyn crate::modules::AIUpdateInterface>>) -> u32 {
    ai.lock()
        .unwrap()
        .unit_ai_for_test()
        .unwrap()
        .native_waypoint_observation_for_test()
        .queue_for_path_frame
}
