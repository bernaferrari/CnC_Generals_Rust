//! Real installed SpyVision disable edges, vision partition effects and saved clock.
use super::*;
use crate::common::DisabledType;
use crate::modules::ai_world::AiWorld;
use crate::object::update::spy_vision_update::SpyVisionUpdateModuleData;
use crate::player::{OwnedPowerBrownout, PowerBrownoutServices, RadarEdgeServices};
use game_engine::common::system::radar::CellShroudStatus;
use game_engine::common::thing::update_module::UpdateModulePtr;
use std::io::Cursor;

struct QuietRadar(u32);
impl RadarEdgeServices for QuietRadar {
    fn has_single_player_been_defeated(&self, _: &Player) -> bool {
        false
    }
    fn client_quiet(&self) -> bool {
        true
    }
    fn in_logic_update(&self) -> bool {
        true
    }
    fn frame(&self) -> u32 {
        self.0
    }
    fn play_radar_edge(&mut self, _: i32, _: bool) {
        panic!("quiet radar")
    }
}
fn spy_template() -> Arc<dyn ThingTemplate> {
    let mut base = DefaultThingTemplate::new("NativeOwnedSpy".into());
    base.add_kind_of(KindOf::Infantry);
    base.add_kind_of(KindOf::Powered);
    base.set_energy_production(-15);
    let mut modules = infantry_template().get_behavior_module_info().to_vec();
    modules.push(TemplateModuleInfo {
        name: "SpyVisionUpdate".into(),
        module_tag: "NativeOwnedSpyVision".into(),
        data: game_engine::common::thing::module::ModuleDataHandle::new(SpyVisionUpdateModuleData::default()),
        interface_mask: ModuleInterfaceType::UPDATE,
    });
    Arc::new(EntryTemplate { base, modules })
}
fn installed_spy(game: &NativeMatch) -> crate::object::BehaviorModuleHandle {
    game.source
        .read()
        .unwrap()
        .module_by_name(&"SpyVisionUpdate".into())
        .unwrap()
}
fn proxy(game: &NativeMatch) -> UpdateModulePtr {
    game.source
        .read()
        .unwrap()
        .named_update_registrations("SpyVisionUpdate")
        .into_iter()
        .next()
        .unwrap()
}
fn register(game: &mut NativeMatch) {
    let source = game.source.read().unwrap().get_id();
    let update = proxy(game);
    game.scheduler
        .register_sleepy_update_module(source, update, 0x3fff_ffff);
}
fn power(game: &mut NativeMatch, frame: u32, brownout: bool) -> Result<(), String> {
    power_with_current(game, frame, brownout, None)
}
fn power_with_current(
    game: &mut NativeMatch,
    frame: u32,
    brownout: bool,
    current: Option<UpdateModulePtr>,
) -> Result<(), String> {
    let source = game.source.clone();
    game.operate_with_current(frame, current, |world| {
        let (players, teams) = world.player_service_owners();
        let mut radar = QuietRadar(frame);
        let mut power = OwnedPowerBrownout {
            objects: crate::player::PowerObjectOwner::World(world),
            idle_worker_events: None,
            players,
            teams,
            radar: &mut radar,
            frame,
            special_power_uses_delay: true,

            misc_audio: None,
            audio: None,
        };
        power.apply_brownout_from_handle(0, brownout, &source)
    })
}
fn packed(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[5..9].try_into().unwrap())
}




#[test]
fn original_team_relationship_override_can_spy_the_owners_default_team() {
    let mut game =
        NativeMatch::with_source_template(150.0, container_template(), true, spy_template());
    register(&mut game);
    let team = game.source.read().unwrap().get_team().unwrap();
    game.players
        .get_player(0)
        .unwrap()
        .write()
        .unwrap()
        .set_team_relationship(&team.read().unwrap(), crate::common::Relationship::Enemies);
    let source = game.source.clone();
    game.operate(20, |world| {
        world.activate_spy_vision_owned(&source, 100).unwrap()
    });
    assert!(
        game.source.read().unwrap().is_vision_spied_by_player(0),
        "CPP visits owner row and respects team override before player identity"
    );
    assert!(game.target.read().unwrap().is_vision_spied_by_player(0));
    game.operate(21, |world| world.spy_disabled_edge(&source, true).unwrap());
    assert!(!game.source.read().unwrap().is_vision_spied_by_player(0));
    assert!(!game.target.read().unwrap().is_vision_spied_by_player(0));
}
