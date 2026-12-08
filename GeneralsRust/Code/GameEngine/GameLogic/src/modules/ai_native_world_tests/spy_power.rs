//! Real installed SpyVision disable edges, vision partition effects and saved clock.
use super::*;
use crate::common::DisabledType;
use crate::modules::ai_world::AiWorld;
use crate::object::update::spy_vision_update::SpyVisionUpdateModuleData;
use crate::player::{OwnedPowerBrownout, PowerBrownoutServices, RadarEdgeServices};
use game_engine::common::system::radar::CellShroudStatus;
use game_engine::common::system::{xfer_load::XferLoad, xfer_save::XferSave};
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
fn saved(game: &NativeMatch) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    installed_spy(game)
        .with_module(|module| module.xfer(&mut XferSave::new(&mut bytes, 1)))
        .unwrap();
    bytes.into_inner()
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
fn scheduled_sabotage_expiry_reenables_the_receiving_spy() {
    let mut game = NativeMatch::with_source_template(150.0, container_template(), true, spy_template());
    let mut peer = NativeMatch::with_source_template(150.0, container_template(), true, spy_template());
    let deadline = 40;
    for game in [&mut game, &mut peer] {
        register(game);
        let source = game.source.clone();
        game.operate(20, |world| world.activate_spy_vision_owned(&source, 100)).unwrap();
        assert!(game.target.read().unwrap().is_vision_spied_by_player(0));
        let player = game.players.get_player(0).unwrap();
        {
            let mut player = player.write().unwrap();
            player.add_radar(false);
            player.get_energy_mut().add_power_production(20);
            player.get_energy_mut().set_power_sabotaged_till_frame(deadline);
        }
        power(game, 21, true).unwrap();
        assert!(!game.target.read().unwrap().is_vision_spied_by_player(0));
    }
    assert_eq!(
        game.source.read().unwrap().get_id(),
        peer.source.read().unwrap().get_id(),
    );
    let peer_before = saved(&peer);
    let drive = |game: &mut NativeMatch, frame| {
        game.with_native_services(frame, |factory, players, services, scheduler| {
            crate::modules::ai_native_world::update_game_logic_with_native_modules(
                factory, players, services, scheduler, || None,
            )
        }).unwrap();
    };
    drive(&mut game, deadline);
    let underpowered = |game: &NativeMatch| {
        game.source.read().unwrap().is_disabled_by_type(DisabledType::DisabledUnderpowered)
    };
    assert!(underpowered(&game));
    assert_eq!(saved(&game), peer_before);
    assert!(game.power_radar_edges.is_empty());
    drive(&mut game, deadline + 1);
    assert!(!underpowered(&game));
    let restored = saved(&game);
    assert_eq!(packed(&restored), ((deadline + 2) << 2) | 2);
    assert_eq!(u32::from_le_bytes(restored[15..19].try_into().unwrap()), deadline + 1);
    assert!(game.players.get_player(0).unwrap().read().unwrap().has_radar());
    assert_eq!(game.power_radar_edges, [(0, true, deadline + 1)]);
    assert!(underpowered(&peer));
    assert_eq!(saved(&peer), peer_before);
    assert!(!peer.players.get_player(0).unwrap().read().unwrap().has_radar());
    assert!(peer.power_radar_edges.is_empty());
}

#[test]
fn installed_active_spy_power_edges_change_only_driving_vision_and_preserve_saved_continuation() {
    let mut game =
        NativeMatch::with_source_template(150.0, container_template(), true, spy_template());
    let mut peer =
        NativeMatch::with_source_template(150.0, container_template(), true, spy_template());
    register(&mut game);
    register(&mut peer);
    let source = game.source.clone();
    game.operate(20, |world| {
        world.activate_spy_vision_owned(&source, 100).unwrap()
    });
    assert!(game.target.read().unwrap().is_vision_spied_by_player(0));
    assert!(!peer.target.read().unwrap().is_vision_spied_by_player(0));
    let target_position = *game.target.read().unwrap().get_position();
    assert_eq!(
        game.collision
            .partition_manager()
            .get_shroud_status_for_player(0, &target_position),
        CellShroudStatus::Clear
    );
    power(&mut game, 21, true).unwrap();
    assert!(!game.target.read().unwrap().is_vision_spied_by_player(0));
    assert!(
        !peer
            .source
            .read()
            .unwrap()
            .is_disabled_by_type(DisabledType::DisabledUnderpowered)
    );
    // C++ Object::unlook only queues the undo (Object.cpp:5016-5030);
    // PartitionManager applies it when the stamped frame is strictly in the
    // past (PartitionManager.cpp:3971-3978, stamp at 4026-4037). Even this
    // fixture's zero persist duration therefore cannot clear the looker in the
    // same operation that disables the spy.
    assert_eq!(
        game.collision
            .partition_manager()
            .get_shroud_status_for_player(0, &target_position),
        CellShroudStatus::Clear,
        "queued partition unlook is not immediate"
    );
    game.collision
        .partition_manager_mut()
        .process_pending_undo_shroud_reveals(22);
    assert_ne!(
        game.collision
            .partition_manager()
            .get_shroud_status_for_player(0, &target_position),
        CellShroudStatus::Clear,
        "expired partition looker must be undone"
    );
    let bytes = saved(&game);
    power(&mut game, 22, true).unwrap();
    assert_eq!(
        saved(&game),
        bytes,
        "repeated disabled mask does not repeat the SpyVision edge"
    );
    assert_eq!(&bytes[..5], &[2, 1, 1, 1, 1]);
    assert_eq!(bytes.len(), 19);
    assert_eq!(packed(&bytes), (0x3fff_ffff << 2) | 2);
    assert_eq!(bytes[13], 0, "disabled spy is inactive");
    assert_eq!(bytes[14], 1, "original resetTimersNextUpdate survives save");
    assert_eq!(
        u32::from_le_bytes(bytes[15..19].try_into().unwrap()),
        u32::MAX
    );
    // Receive the actual module state into a fresh same-ID owner. Its matching
    // Object disabled edge is admitted through the real power producer too.
    power(&mut peer, 22, true).unwrap();
    installed_spy(&peer)
        .with_module(|module| module.xfer(&mut XferLoad::new(Cursor::new(&bytes), 1)))
        .unwrap();
    assert_eq!(saved(&peer), bytes);
    power(&mut game, 42, false).unwrap();
    power(&mut peer, 42, false).unwrap();
    let future = saved(&game);
    assert_eq!(future, saved(&peer));
    assert_eq!(packed(&future), (43 << 2) | 2);
    assert_eq!(future[14], 1);
    assert_eq!(u32::from_le_bytes(future[15..19].try_into().unwrap()), 42);
    assert!(
        !game.target.read().unwrap().is_vision_spied_by_player(0),
        "reenable schedules update, not activation"
    );
}

#[test]
fn absent_scheduler_rejects_before_mask_and_current_proxy_preserves_its_returned_wake() {
    let mut game =
        NativeMatch::with_source_template(150.0, container_template(), true, spy_template());
    // This negative requires a genuinely absent receiving schedule, rather
    // than the now correctly admitted ordinary NativeMatch birth schedule.
    let actual_scheduler = std::mem::replace(
        &mut game.scheduler,
        crate::system::game_logic::GameLogic::new(),
    );
    let before = saved(&game);
    assert!(power(&mut game, 20, true).is_err());
    assert_eq!(saved(&game), before);
    assert!(
        !game
            .source
            .read()
            .unwrap()
            .is_disabled_by_type(DisabledType::DisabledUnderpowered)
    );
    game.scheduler = actual_scheduler;
    register(&mut game);
    let entry = installed_spy(&game);
    let before = saved(&game);
    let blocked = entry.with_module(|_| power(&mut game, 20, true));
    assert!(
        blocked.is_err(),
        "reentrant installed module lease must reject before mutation"
    );
    assert_eq!(saved(&game), before);
    assert!(
        !game
            .source
            .read()
            .unwrap()
            .is_disabled_by_type(DisabledType::DisabledUnderpowered)
    );
    let source = game.source.clone();
    let current = proxy(&game);
    let before = saved(&game);
    power_with_current(&mut game, 20, true, Some(current.clone())).unwrap();
    assert!(
        game.source
            .read()
            .unwrap()
            .is_disabled_by_type(DisabledType::DisabledUnderpowered)
    );
    let after = saved(&game);
    assert_eq!(
        packed(&after),
        packed(&before),
        "current update's returned sleep wins over setWakeFrame"
    );
    assert_eq!(
        game.scheduler.sleepy_entry_for(&current).unwrap().1,
        0x3fff_ffff
    );
    assert_eq!(after[14], 1);
    assert_eq!(
        u32::from_le_bytes(after[15..19].try_into().unwrap()),
        u32::MAX
    );
    let mut peer =
        NativeMatch::with_source_template(150.0, container_template(), true, spy_template());
    register(&mut peer);
    let peer_before = saved(&peer);
    peer.operate(21, |world| {
        assert!(world.spy_disabled_edge(&source, false).is_err())
    });
    assert_eq!(saved(&peer), peer_before);
    assert_eq!(saved(&game), after);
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
