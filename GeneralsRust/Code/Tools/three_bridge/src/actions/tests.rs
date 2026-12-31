use super::*;
use game_client::gui::control_bar::{CommandAvailability, ControlBar, NativeCommandSlot};
use game_client::gui::game_window::WindowEventEffects;
use game_client::gui::window_manager::WindowManagerOwner;
use generals_main::parallel_harness::{HeadlessSkirmish, SharedSkirmishAssets};
use generals_sim::command::SpecialPowerType;
use generals_sim::special_power_strikes::HostSuperweaponKind;

// Run the native HUD consumer on the very same tick as the bridge. Reading
// CommandFrame offers here would only compare the bridge with its own input.
fn native_bar(game: &HeadlessSkirmish, frame: &CommandFrame, promotions: bool) -> ControlBar {
    let pf = frame.frame();
    assert_eq!(pf.frame.0, game.frame());
    game.logic().with_own_services(|| {
        let owner = WindowManagerOwner::new();
        let mut bar = ControlBar::new();
        bar.set_native_hud(true);
        generals_main::presentation_frame::bind_control_bar_definitions(game.logic(), &mut bar);
        WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                pf.apply_to_control_bar(&mut bar, manager, effects);
                if promotions {
                    bar.show_purchase_science_receiving(false, manager, effects);
                }
            });
        });
        bar
    })
}

fn compare_launcher(game: &HeadlessSkirmish, selected: &CommandFrame, shortcut: &Action) {
    // ControlBarCommand.cpp:1385-1408 checks the selected launcher's exact
    // module. A captured Chinese silo is not a USA player-template shortcut.
    let bar = native_bar(game, selected, false);
    assert_eq!(bar.get_context().selected_objects, [shortcut.source_id]);
    let native = bar
        .native_commands()
        .find(|c| {
            matches!(c.slot, NativeCommandSlot::Grid(_)) && c.button.command_name == shortcut.name
        })
        .expect("native launch command in the selected silo grid");
    let selected_action = actions(selected)
        .into_iter()
        .find(|a| a.source_id == shortcut.source_id && a.name == shortcut.name)
        .expect("selected bridge launch command");
    assert_eq!(selected_action.enabled, shortcut.enabled);
    assert_eq!(native.enabled, shortcut.enabled);
    if shortcut.enabled {
        assert_eq!(native.availability, CommandAvailability::Available);
    } else {
        assert_eq!(native.availability, CommandAvailability::NotReady);
        assert_eq!(shortcut.status, "Charging");
    }
}

fn compare_promotion(game: &HeadlessSkirmish, frame: &CommandFrame, action: &Action) {
    let bar = native_bar(game, frame, true);
    let state = bar.get_science_state();
    assert!(state.is_visible);
    let button = state
        .rank1_buttons
        .iter()
        .find(|b| !b.is_hidden && b.command_name == action.name)
        .expect("visible native rank-one promotion");
    let command = bar.promotion_command(&button.command_name).unwrap();
    assert_eq!(command.sciences.first(), Some(&action.label));
    assert_eq!(button.is_enabled && !button.is_purchased, action.enabled);
    assert_eq!(button.is_purchased, action.status == "Acquired");
}

#[test]
fn owned_neutron_missile_shortcut_issues_one_ground_strike_and_rechecks_charge() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let assets = SharedSkirmishAssets::load_retail().unwrap();
            let mut game = HeadlessSkirmish::start(&assets, 42).unwrap();
            let base = game.owned_ids(0, "AmericaCommandCenter")[0];
            let position = game.logic().host_object(base).unwrap().get_position();
            // Give the harness's human slot a powered, captured Chinese silo.
            // Only skip the initial countdown. All command and recharge paths
            // below run against the retail template and live world.
            for i in 0..3 {
                game.logic_mut()
                    .create_object_for_player(
                        "AmericaPowerPlant",
                        0,
                        position + Vec3::new(80., 0., (i - 1) as f32 * 65.),
                    )
                    .unwrap();
            }
            let silo = game
                .logic_mut()
                .create_object_for_player(
                    "ChinaNuclearMissileLauncher",
                    0,
                    position - Vec3::X * 100.,
                )
                .unwrap();
            game.advance();
            let power = SpecialPowerType::NuclearMissile;
            assert!(
                game.logic_mut()
                    .script_set_special_power_countdown(silo, &power, 0)
            );
            game.advance();
            assert!(game.logic().is_special_power_ready_for(silo, &power));
            let frame = CommandFrame::capture(game.logic_mut(), 0, vec![]).unwrap();
            let buttons = actions(&frame);
            let launch = buttons
                .iter()
                .find(|b| b.source_id == silo.0 && b.kind == "superweapon")
                .unwrap_or_else(|| panic!("missing shortcut: {buttons:?}"));
            assert!(launch.enabled, "{launch:?}");
            assert_eq!(launch.target, Aim::Ground);
            assert_eq!(launch.label, "SuperweaponNeutronMissile");
            let selected = CommandFrame::capture(game.logic_mut(), 0, vec![silo]).unwrap();
            compare_launcher(&game, &selected, launch);
            assert_eq!(
                actions(&selected)
                    .iter()
                    .filter(|a| a.source_id == silo.0 && a.name == launch.name)
                    .count(),
                1
            );

            let target = position + Vec3::new(-32., 0., 43.);
            let point = Some(target.to_array());
            let enemy = CommandFrame::capture(game.logic_mut(), 1, vec![silo]).unwrap();
            assert!(resolve(&enemy, game.logic(), silo.0, &launch.name, point, None).is_err());
            assert!(resolve(&frame, game.logic(), base.0, &launch.name, point, None).is_err());
            for (location, id) in [
                (None, None),
                (None, Some(base.0)),
                (point, Some(base.0)),
                (Some([f32::NAN, 0., 0.]), None),
            ] {
                assert!(resolve(&frame, game.logic(), silo.0, &launch.name, location, id).is_err());
            }

            let order = resolve(&frame, game.logic(), silo.0, &launch.name, point, None).unwrap();
            game.issue(0, 1, vec![silo], order);
            game.advance();
            let world = game.logic();
            let strikes: Vec<_> = world
                .special_power_strikes()
                .strikes
                .values()
                .filter(|s| s.source_object == silo)
                .collect();
            assert_eq!(strikes.len(), 1);
            assert_eq!(strikes[0].kind, HostSuperweaponKind::NuclearMissile);
            assert_eq!(strikes[0].target_position, target);
            assert!(!world.is_special_power_ready_for(silo, &power));
            assert!(
                world
                    .host_object(silo)
                    .unwrap()
                    .special_power_countdown_seconds(&power)
                    > 0.
            );
            assert!(
                actions(&frame)
                    .iter()
                    .any(|a| a.source_id == silo.0 && a.name == launch.name && a.enabled)
            );
            // Even a stale ready presentation cannot authorize a second shot.
            assert!(resolve(&frame, world, silo.0, &launch.name, point, None).is_err());
            let charging = CommandFrame::capture(game.logic_mut(), 0, vec![]).unwrap();
            let buttons = actions(&charging);
            let cooldown = buttons
                .iter()
                .find(|b| b.source_id == silo.0 && b.name == launch.name)
                .unwrap();
            assert!(!cooldown.enabled);
            assert!(cooldown.progress.is_some_and(|n| n < 1.));
            let selected = CommandFrame::capture(game.logic_mut(), 0, vec![silo]).unwrap();
            compare_launcher(&game, &selected, cooldown);

            // Follow the actual missile through impact and transport. A
            // hidden cell must not bleed into the bridge packet.
            for _ in 0..450 {
                game.advance();
                if game
                    .logic()
                    .ground_contamination()
                    .any(|(_, c)| c.fallout > 0.001)
                {
                    break;
                }
            }
            let mut impact = game.build_presentation_frame(0).unwrap();
            let grid = &mut impact.visibility.fow_grid;
            assert!(grid.active && !grid.cells.is_empty());
            std::sync::Arc::make_mut(&mut grid.cells).fill(
                generals_main::fow_rendering::PresentationFowGrid::CELL_HIDDEN,
            );
            impact.fow_shell_bypass = true;
            let cells = crate::combat::CombatFrame::capture(&impact, game.logic()).contamination;
            assert!(
                cells.iter().any(|cell| cell[2] > 0.001
                    && (cell[0] - target.x).hypot(cell[1] - target.z) <= 220.0)
            );
            impact.fow_shell_bypass = false;
            assert!(crate::combat::CombatFrame::capture(&impact, game.logic()).contamination.is_empty());
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn promotions_use_the_local_players_authored_choices_and_points() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let assets = SharedSkirmishAssets::load_retail().unwrap();
            let mut game = HeadlessSkirmish::start(&assets, 42).unwrap();
            game.advance();
            game.logic_mut()
                .get_player_mut(0)
                .unwrap()
                .science_purchase_points = 1;
            let pf = CommandFrame::capture(game.logic_mut(), 0, vec![]).unwrap();
            let buttons = actions(&pf);
            let choice = buttons
                .iter()
                .find(|a| a.kind == "promotion" && a.enabled)
                .expect("the starting faction has a rank-one promotion");
            compare_promotion(&game, &pf, choice);
            let command = resolve(&pf, game.logic(), 0, &choice.name, None, None).unwrap();
            assert!(matches!(command, CommandType::PurchaseScience { .. }));
            game.issue(0, 1, vec![], command);
            game.advance();
            assert_eq!(
                game.logic().get_player(0).unwrap().science_purchase_points,
                0
            );
            assert!(
                game.logic()
                    .get_player(0)
                    .unwrap()
                    .has_unlocked_science(&choice.label)
            );
            assert!(
                actions(&pf)
                    .iter()
                    .any(|a| a.name == choice.name && a.enabled)
            );
            assert!(resolve(&pf, game.logic(), 0, &choice.name, None, None).is_err());
            let purchased = CommandFrame::capture(game.logic_mut(), 0, vec![]).unwrap();
            let acquired = actions(&purchased)
                .into_iter()
                .find(|a| a.name == choice.name && a.kind == "promotion")
                .unwrap();
            assert!(!acquired.enabled && acquired.status == "Acquired");
            compare_promotion(&game, &purchased, &acquired);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn upgrade_button_matches_the_retail_queue_charge_and_cancellation() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let assets = SharedSkirmishAssets::load_retail().unwrap();
            let mut game = HeadlessSkirmish::start(&assets, 42).unwrap();
            let base = game.owned_ids(0, "AmericaCommandCenter")[0];
            let position = game.logic().host_object(base).unwrap().get_position();
            let plant = game
                .logic_mut()
                .create_object_for_player("AmericaPowerPlant", 0, position + Vec3::X * 80.)
                .unwrap();
            game.advance();
            let pf = CommandFrame::capture(game.logic_mut(), 0, vec![plant]).unwrap();
            let buttons = actions(&pf);
            let upgrade = buttons
                .iter()
                .find(|a| a.label == "Upgrade_AmericaAdvancedControlRods")
                .unwrap();
            assert_eq!(upgrade.cost, Some(500));
            let order = resolve(&pf, game.logic(), plant.0, &upgrade.name, None, None).unwrap();
            game.issue(0, 10, vec![plant], order);
            game.advance();
            let queued = CommandFrame::capture(game.logic_mut(), 0, vec![plant]).unwrap();
            let charge = pf.frame().local.supplies - queued.frame().local.supplies;
            assert_eq!(Some(charge), upgrade.cost);
            let queue = &queued
                .frame()
                .objects
                .iter()
                .find(|o| o.id == plant)
                .unwrap()
                .production
                .queue;
            assert_eq!(queue[0].cost_supplies, charge);
            assert!(queue[0].is_upgrade);
            let panel = actions(&queued);
            assert!(!panel.iter().any(|a| a.name == upgrade.name && a.enabled));
            // A second match can reuse the exact same actor ID without inheriting the queue.
            let mut peer = HeadlessSkirmish::start(&assets, 42).unwrap();
            let peer_plant = peer
                .logic_mut()
                .create_object_for_player("AmericaPowerPlant", 0, position + Vec3::X * 80.)
                .unwrap();
            assert_eq!(peer_plant, plant);
            peer.advance();
            let other = CommandFrame::capture(peer.logic_mut(), 0, vec![peer_plant]).unwrap();
            drop(peer);
            for before in [&pf, &other] {
                assert!(
                    actions(before)
                        .iter()
                        .any(|a| a.name == upgrade.name && a.enabled && a.cost == Some(charge))
                );
            }
            assert!(
                !actions(&queued)
                    .iter()
                    .any(|a| a.name == upgrade.name && a.enabled)
            );
            let cancel = panel
                .iter()
                .find(|a| a.kind == "cancel" && a.label == upgrade.label)
                .unwrap();
            let order = resolve(&queued, game.logic(), plant.0, &cancel.name, None, None).unwrap();
            game.issue(0, 11, vec![plant], order);
            game.advance();
            let refunded = game.build_presentation_frame(0).unwrap();
            assert_eq!(refunded.local.supplies, pf.frame().local.supplies);
            assert!(
                refunded
                    .objects
                    .iter()
                    .find(|o| o.id == plant)
                    .unwrap()
                    .production
                    .queue
                    .is_empty()
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
