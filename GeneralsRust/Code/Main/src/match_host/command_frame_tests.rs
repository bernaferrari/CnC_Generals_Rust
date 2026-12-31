use super::{HeadlessSkirmish, SharedSkirmishAssets};
use crate::command_system::CommandType;
use crate::game_logic::host_production_buildable_command_residual::{CANMAKE_NO_MONEY, CANMAKE_OK};
use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
use crate::parallel_harness::HumanOrders;
use crate::presentation_frame::CommandFrame;
use generals_presentation::command::{CommandAim, CommandKind, CommandStatus};
use glam::Vec3;

const PLAYER: u32 = HumanOrders::PLAYER;
const PLANT: &str = HumanOrders::STRUCTURE;

fn check_quote(capture: &CommandFrame, expected: u32) {
    let frame = capture.frame();
    let quote = frame
        .commands
        .can_make_cameos
        .iter()
        .find(|c| c.template_name == PLANT)
        .expect("power plant quote");
    assert_eq!(quote.can_make, expected);
    assert_eq!(quote.available, expected == CANMAKE_OK);
    #[cfg(feature = "game_client")]
    {
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let mut bar = game_client::gui::control_bar::ControlBar::new();
                frame.apply_to_control_bar(&mut bar, manager, effects);
                assert!(
                    bar.presentation_can_make()
                        .iter()
                        .any(|(name, status)| name == PLANT && *status == expected)
                );
            });
        });
    }
}

#[test]
fn local_command_selection_freezes_quotes_without_selecting_in_simulation() {
    let mut logic = GameLogic::new();
    let mut player = Player::new(PLAYER, Team::USA, "USA", true);
    player.resources.supplies = 100_000;
    logic.add_player(player);
    for name in ["AmericaCommandCenter", HumanOrders::PRODUCED_UNIT, PLANT] {
        let mut template = ThingTemplate::new(name);
        template.set_health(200.0);
        if name == HumanOrders::PRODUCED_UNIT {
            template
                .add_kind_of(KindOf::Dozer)
                .add_kind_of(KindOf::Vehicle);
        } else {
            template.add_kind_of(KindOf::Structure).set_cost(800, 0);
        }
        logic.definitions.templates.insert(name.into(), template);
    }
    let center = logic
        .create_object_for_player("AmericaCommandCenter", PLAYER, Vec3::ZERO)
        .unwrap();
    let dozer = logic
        .create_object_for_player(HumanOrders::PRODUCED_UNIT, PLAYER, Vec3::ZERO)
        .unwrap();
    logic.get_player_mut(PLAYER).unwrap().selected_objects = vec![center];
    let mut game = HeadlessSkirmish { logic };
    let before = game.build_command_frame(PLAYER, vec![dozer]).unwrap();
    assert_eq!(before.frame().commands.can_make_producer_id, Some(dozer.0));
    game.logic
        .get_player_mut(PLAYER)
        .unwrap()
        .resources
        .supplies = 0;
    let after = game.build_command_frame(PLAYER, vec![dozer]).unwrap();
    assert_eq!(before.frame().frame, after.frame().frame);
    check_quote(&before, CANMAKE_OK);
    check_quote(&after, CANMAKE_NO_MONEY);
    assert_eq!(
        game.logic.get_player(PLAYER).unwrap().selected_objects,
        [center]
    );
}

#[test]
#[ignore = "requires retail assets"]
fn retail_dozer_offer_rechecks_funds_and_match_at_placement() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(check_retail_placement)
        .unwrap()
        .join()
        .unwrap();
}

fn check_retail_placement() {
    let assets = SharedSkirmishAssets::load_retail().unwrap();
    let mut game = HeadlessSkirmish::start(&assets, 1234).unwrap();
    let mut peer = HeadlessSkirmish::start(&assets, 1234).unwrap();
    let dozer = game.owned_ids(PLAYER, HumanOrders::PRODUCED_UNIT)[0];
    assert_eq!(peer.owned_ids(PLAYER, HumanOrders::PRODUCED_UNIT)[0], dozer);
    let center = game.owned_ids(PLAYER, "AmericaCommandCenter")[0];
    let origin = game.logic.host_object(center).unwrap().get_position();
    let tick = game.frame();
    let armed = game.build_command_frame(PLAYER, vec![dozer]).unwrap();
    let frame = armed.frame();
    let button = frame
        .populate_command_set_strip()
        .into_iter()
        .find(|button| {
            frame
                .command_button_definition(&button.command_name)
                .is_some_and(|def| def.object == PLANT)
        })
        .expect("authored dozer construction button");
    let name = &button.command_name;
    let offer = armed.panel().command(dozer, name).unwrap();
    assert!(button.enabled && offer.enabled);
    assert_eq!(offer.kind, CommandKind::Build);
    assert_eq!(offer.aim(), CommandAim::Ground);
    assert_eq!(offer.label, PLANT);
    assert!(offer.cost.is_some_and(|cost| cost > 0));
    check_quote(&armed, CANMAKE_OK);

    // Require a valid placement first. An illegal site would mask both rejections.
    let site = (1..=8).flat_map(|ring| {
        (0..12).map(move |step| {
            let angle = step as f32 * std::f32::consts::TAU / 12.0;
            origin + Vec3::new(angle.cos(), 0., angle.sin()) * (40. + ring as f32 * 15.)
        })
    }).find(|&pos| matches!(
        game.resolve_command(&armed, dozer, name, Some(pos), None),
        Ok(CommandType::DozerConstruct { template_name, location, orientation })
            if template_name == PLANT && location == pos && orientation == game.placement_orientation(PLANT)
    )).expect("legal site near the command center");
    let peer_frame = peer.frame();
    assert_eq!(tick, peer_frame);
    let peer_armed = peer.build_command_frame(PLAYER, vec![dozer]).unwrap();
    peer
        .resolve_command(&peer_armed, dozer, name, Some(site), None)
        .expect("same site is valid for the peer’s own builder");
    assert!(
        peer
            .resolve_command(&armed, dozer, name, Some(site), None)
            .is_err()
    );

    // PlaceEventTranslator.cpp:160–178 checks the armed builder again after
    // funds change. ControlBarCommand.cpp:1196 keeps the button restricted.
    game.logic
        .get_player_mut(PLAYER)
        .unwrap()
        .resources
        .supplies = 0;
    assert!(
        game
            .resolve_command(&armed, dozer, name, Some(site), None)
            .is_err()
    );
    let spent = game.build_command_frame(PLAYER, vec![dozer]).unwrap();
    assert_eq!(game.frame(), tick);
    check_quote(&spent, CANMAKE_NO_MONEY);
    let disabled = spent.panel().command(dozer, name).unwrap();
    assert!(!disabled.enabled);
    assert_eq!(disabled.status, CommandStatus::Restricted);
    assert!(
        spent
            .frame()
            .populate_command_set_strip()
            .iter()
            .any(|b| b.command_name == *name && !b.enabled)
    );
    game.advance();
    assert_eq!(game.frame(), tick + 1);
    assert_eq!(peer.frame(), peer_frame);
    let preview = game.preview_commands(PLAYER, vec![dozer]).unwrap();
    let published = game.build_command_frame(PLAYER, vec![dozer]).unwrap();
    assert_eq!(preview.frame().frame.0, tick + 1);
    assert_eq!(published.frame().frame.0, tick + 1);
    check_quote(&published, CANMAKE_NO_MONEY);
    assert_eq!(
        preview.panel().command(dozer, name),
        published.panel().command(dozer, name)
    );
    assert!(!published.panel().command(dozer, name).unwrap().enabled);
    assert_eq!(armed.frame().frame.0, tick);
    check_quote(&armed, CANMAKE_OK);
}

#[test]
fn command_previews_leave_completed_money_and_audio_for_one_capture() {
    use crate::game_logic::Resources;
    use crate::game_logic::host_economy_log::{HostMoneyAudio, HostMoneyAudioEvent};
    use crate::presentation_frame::PresentationEvent;

    let mut logic = GameLogic::new();
    let mut player = Player::new(PLAYER, Team::USA, "USA", true);
    player.resources.supplies = 1_000;
    logic.add_player(player);
    let (player, events) = logic.player_and_economy_events_mut(PLAYER).unwrap();
    assert!(player.spend_resources(
        &Resources {
            supplies: 100,
            power: 0
        },
        events
    ));
    player.credit_supplies(25, events);
    events.complete_boundary();
    logic.queue_radar_message("incoming");
    logic.note_beacon_placed(glam::Vec3::Z);
    logic.push_script_ui_message("hold");

    let balances = |commands: &CommandFrame| {
        commands
            .frame()
            .events
            .iter()
            .filter_map(|event| match event {
                PresentationEvent::EconomyChanged {
                    player_id: PLAYER,
                    supplies,
                    ..
                } => Some(*supplies),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // Input can ask about the current selection several times before the
    // receiving client collects the completed frame.
    for _ in 0..3 {
        let preview = CommandFrame::preview(&mut logic, PLAYER, vec![]).unwrap();
        assert_eq!(preview.frame().local.supplies, 925);
        assert!(balances(&preview).is_empty());
        assert!(preview.frame().audio.money_audio_receipts.is_empty());
    }
    let first = CommandFrame::capture(&mut logic, PLAYER, vec![]).unwrap();
    #[cfg(feature = "game_client")]
    assert_eq!(first.frame().poses.host_physics_visuals.ordinal, 1);
    assert_eq!(balances(&first), [900, 925]);
    assert_eq!(first.frame().messages.new_beacons, [glam::Vec3::Z]);
    assert_eq!(first.frame().messages.new_script_messages, ["hold"]);
    let alert_count = |commands: &CommandFrame| commands.frame().events.iter()
        .filter(|event| matches!(event, PresentationEvent::RadarMessage { text, .. } if text == "incoming"))
        .count();
    assert_eq!(alert_count(&first), 1);
    assert_eq!(
        first.frame().audio.money_audio_receipts,
        [HostMoneyAudio::Withdraw, HostMoneyAudio::Deposit].map(|kind| HostMoneyAudioEvent {
            player_id: PLAYER,
            kind
        })
    );
    let next = CommandFrame::capture(&mut logic, PLAYER, vec![]).unwrap();
    assert!(balances(&next).is_empty());
    assert_eq!(alert_count(&next), 0);
    assert!(next.frame().messages.new_beacons.is_empty());
    assert!(next.frame().messages.new_script_messages.is_empty());
    assert_eq!(next.frame().messages.script_messages, ["hold"]);
    assert!(next.frame().audio.money_audio_receipts.is_empty());
}
