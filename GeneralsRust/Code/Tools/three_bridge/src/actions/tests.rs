use super::*;
use game_client::gui::control_bar::{CommandAvailability, ControlBar, NativeCommandSlot};
use game_client::gui::game_window::WindowEventEffects;
use game_client::gui::window_manager::{WindowManager, WindowManagerOwner};
use generals_main::match_host::{HeadlessSkirmish, SharedSkirmishAssets};
use generals_sim::command::SpecialPowerType;
use generals_sim::special_power_strikes::HostSuperweaponKind;

// Run the native HUD consumer on the very same tick as the bridge. Reading
// CommandFrame offers here would only compare the bridge with its own input.
fn native_bar(game: &HeadlessSkirmish, frame: &CommandFrame, promotions: bool) -> ControlBar {
    let pf = frame.frame();
    assert_eq!(pf.frame.0, game.frame());
    with_native_bar(game, |bar, manager, effects| {
        pf.apply_to_control_bar(bar, manager, effects);
        if promotions {
            bar.show_purchase_science_receiving(false, manager, effects);
        }
    })
}

fn with_native_bar(
    game: &HeadlessSkirmish,
    draw: impl FnOnce(&mut ControlBar, &mut WindowManager, &mut WindowEventEffects<'_>),
) -> ControlBar {
    game.logic().with_own_services(|| {
        let owner = WindowManagerOwner::new();
        let mut bar = ControlBar::new();
        bar.set_native_hud(true);
        generals_main::presentation_frame::bind_control_bar_definitions(game.logic(), &mut bar);
        WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| draw(&mut bar, manager, effects));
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
                game.scenario_logic_mut()
                    .create_object_for_player(
                        "AmericaPowerPlant",
                        0,
                        position + Vec3::new(80., 0., (i - 1) as f32 * 65.),
                    )
                    .unwrap();
            }
            let silo = game
                .scenario_logic_mut()
                .create_object_for_player(
                    "ChinaNuclearMissileLauncher",
                    0,
                    position - Vec3::X * 100.,
                )
                .unwrap();
            game.advance();
            let power = SpecialPowerType::NuclearMissile;
            assert!(
                game.scenario_logic_mut()
                    .script_set_special_power_countdown(silo, &power, 0)
            );
            game.advance();
            assert!(game.logic().is_special_power_ready_for(silo, &power));
            let frame = game.build_command_frame(0, vec![]).unwrap();
            let buttons = actions(&frame);
            let launch = buttons
                .iter()
                .find(|b| b.source_id == silo.0 && b.kind == "superweapon")
                .unwrap_or_else(|| panic!("missing shortcut: {buttons:?}"));
            assert!(launch.enabled, "{launch:?}");
            assert_eq!(launch.target, Aim::Ground);
            assert_eq!(launch.label, "SuperweaponNeutronMissile");
            let selected = game.build_command_frame(0, vec![silo]).unwrap();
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
            let enemy = game.build_command_frame(1, vec![silo]).unwrap();
            assert!(resolve(&enemy, &game, silo.0, &launch.name, point, None).is_err());
            assert!(resolve(&frame, &game, base.0, &launch.name, point, None).is_err());
            for (location, id) in [
                (None, None),
                (None, Some(base.0)),
                (point, Some(base.0)),
                (Some([f32::NAN, 0., 0.]), None),
            ] {
                assert!(resolve(&frame, &game, silo.0, &launch.name, location, id).is_err());
            }

            let order = resolve(&frame, &game, silo.0, &launch.name, point, None).unwrap();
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
            assert!(resolve(&frame, &game, silo.0, &launch.name, point, None).is_err());
            let charging = game.build_command_frame(0, vec![]).unwrap();
            let buttons = actions(&charging);
            let cooldown = buttons
                .iter()
                .find(|b| b.source_id == silo.0 && b.name == launch.name)
                .unwrap();
            assert!(!cooldown.enabled);
            assert!(cooldown.progress.is_some_and(|n| n < 1.));
            let selected = game.build_command_frame(0, vec![silo]).unwrap();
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
            // Use the replay observer for the complete footprint, then check
            // the player's view against its own captured grid at the same tick.
            let observer = game.scenario_logic_mut().ensure_replay_observer_player();
            game.scenario_logic_mut().reveal_replay_observer_map();
            let (_, impact) = game.capture_scene(observer, vec![]).unwrap().into_parts();
            assert!(
                impact.contamination.iter().any(|cell| cell[2] > 0.001
                    && (cell[0] - target.x).hypot(cell[1] - target.z) <= 220.0)
            );
            let (local, filtered) = game.capture_scene(0, vec![]).unwrap().into_parts();
            let grid = &local.frame().visibility.fow_grid;
            assert!(grid.active && !grid.cells.is_empty());
            let visible: Vec<_> = impact.contamination.into_iter().filter(|cell| {
                grid.state_at_world_xy(cell[0], cell[1])
                    == generals_main::fow_rendering::PresentationFowGrid::CELL_VISIBLE
            }).collect();
            assert_eq!(filtered.contamination, visible);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn burton_plants_and_detonates_his_first_remote_charge() {
    const PLANT: &str = "Command_ColonelBurtonRemoteDemoCharge";
    const DETONATE: &str = "Command_ColonelBurtonDetonateCharges";
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let assets = SharedSkirmishAssets::load_retail().unwrap();
            let mut game = HeadlessSkirmish::start(&assets, 42).unwrap();
            let base = game.owned_ids(0, "AmericaCommandCenter")[0];
            let position = game.logic().host_object(base).unwrap().get_position();
            let burton = game
                .scenario_logic_mut()
                .create_object_for_player(
                    "AmericaInfantryColonelBurton",
                    0,
                    position + Vec3::X * 80.,
                )
                .unwrap();
            let barracks = game
                .scenario_logic_mut()
                .create_object_for_player("GLABarracks", 1, position + Vec3::X * 100.)
                .unwrap();
            game.advance();
            let frame = game.build_command_frame(0, vec![burton]).unwrap();
            let bar = native_bar(&game, &frame, false);
            let panel = actions(&frame);
            // SpecialAbilityUpdate.cpp:546–557 checks the command's context
            // option because both buttons share a single remote-charge module.
            for (name, target, availability) in [
                (PLANT, Aim::Object, CommandAvailability::Available),
                (DETONATE, Aim::None, CommandAvailability::Restricted),
            ] {
                let native = bar
                    .native_commands()
                    .find(|c| {
                        matches!(c.slot, NativeCommandSlot::Grid(_))
                            && c.button.command_name == name
                    })
                    .unwrap_or_else(|| panic!("missing native {name}"));
                assert_eq!(native.availability, availability, "{name}");
                let action = panel
                    .iter()
                    .find(|a| a.source_id == burton.0 && a.name == name)
                    .unwrap_or_else(|| panic!("missing {name} in {panel:?}"));
                assert_eq!(action.label, "SpecialAbilityColonelBurtonRemoteCharges");
                assert_eq!(action.enabled, native.enabled, "{action:?}");
                assert_eq!(action.target, target);
                assert_eq!(
                    action.status,
                    if native.enabled { "" } else { "No charges" }
                );
                assert!(resolve(&frame, &game, burton.0, name, None, None).is_err());
            }
            assert!(frame.power_order(game.logic(), burton, PLANT, PowerTarget::None).is_none());
            let order = resolve(&frame, &game, burton.0, PLANT, None, Some(barracks.0)).unwrap();
            assert!(matches!(
                &order,
                CommandType::DoSpecialPowerWithMetadata {
                    power_type: SpecialPowerType::BurtonRemoteCharges,
                    target: PowerTarget::Object(id),
                    ..
                } if *id == barracks
            ));
            game.issue(0, 1, vec![burton], order);
            // Start in planting range and let the authored unpack timer run.
            assert!(
                (0..450).any(|_| {
                    game.advance();
                    game.logic().hero_abilities().remote_charges_planted > 0
                }),
                "Burton never planted the charge"
            );
            let charges = game.owned_ids(0, "RemoteC4Charge");
            assert_eq!(charges.len(), 1);
            let retained = actions(&frame);
            assert!(retained.iter().any(|a| a.name == PLANT && a.enabled));
            assert!(retained.iter().any(|a| a.name == DETONATE && !a.enabled));

            let armed = game.build_command_frame(0, vec![burton]).unwrap();
            let native = native_bar(&game, &armed, false);
            assert!(
                native
                    .native_commands()
                    .any(|c| c.button.command_name == DETONATE && c.enabled)
            );
            assert!(
                actions(&armed)
                    .iter()
                    .any(|a| a.name == DETONATE && a.enabled)
            );
            assert!(resolve(&armed, &game, burton.0, DETONATE, None, Some(barracks.0)).is_err());
            let order = resolve(&armed, &game, burton.0, DETONATE, None, None).unwrap();
            assert!(matches!(order, CommandType::DetonateRemoteDemoCharges));
            game.issue(0, 2, vec![burton], order);
            game.advance();
            assert_eq!(game.logic().hero_abilities().remote_charges_detonated, 1);
            assert!(
                game.logic()
                    .host_object(charges[0])
                    .is_none_or(|o| !o.is_alive()),
                "the detonation order left Burton's charge live"
            );
            let spent = game.build_command_frame(0, vec![burton]).unwrap();
            assert!(
                actions(&armed)
                    .iter()
                    .any(|a| a.name == DETONATE && a.enabled)
            );
            assert!(resolve(&armed, &game, burton.0, DETONATE, None, None).is_err());
            assert!(
                actions(&spent)
                    .iter()
                    .any(|a| a.name == DETONATE && !a.enabled)
            );
            assert!(resolve(&spent, &game, burton.0, DETONATE, None, None).is_err());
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
            game.scenario_logic_mut()
                .get_player_mut(0)
                .unwrap()
                .science_purchase_points = 1;
            let pf = game.build_command_frame(0, vec![]).unwrap();
            let buttons = actions(&pf);
            let choice = buttons
                .iter()
                .find(|a| a.kind == "promotion" && a.enabled)
                .expect("the starting faction has a rank-one promotion");
            compare_promotion(&game, &pf, choice);
            let command = resolve(&pf, &game, 0, &choice.name, None, None).unwrap();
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
            assert!(resolve(&pf, &game, 0, &choice.name, None, None).is_err());
            let purchased = game.build_command_frame(0, vec![]).unwrap();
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
            // Mirror scripts/check-live-placement.mjs. The camera picks this
            // terrain point on Lone Eagle. All three selections precede tick 2.
            let builder = game.owned_ids(0, "AmericaVehicleDozer")[0];
            let select = |game: &mut HeadlessSkirmish, cid, id| {
                game.issue(0, cid, vec![id], CommandType::CreateSelectedGroup {
                    create_new: true,
                    units: vec![id],
                });
            };
            assert_eq!(game.frame(), 1);
            select(&mut game, 100, builder);
            select(&mut game, 101, base);
            select(&mut game, 102, builder);
            let build = game.build_command_frame(0, vec![builder]).unwrap();
            let name = "Command_ConstructAmericaPowerPlant";
            let bar = native_bar(&game, &build, false);
            assert!(bar.native_commands().any(|c| c.button.command_name == name && c.enabled));
            assert!(actions(&build).iter().any(|a| {
                a.name == name && a.enabled && a.source_id == builder.0 && a.cost == Some(800)
            }));
            let site = [592.62836, 12.5, 1649.033];
            let order = resolve(&build, &game, builder.0, name, Some(site), None).unwrap();
            game.issue(0, 103, vec![builder], order);
            game.advance();
            let sites = game.construction(0, "AmericaPowerPlant");
            assert_eq!(sites.len(), 1);
            let plant = sites[0].0;
            // The browser samples every 60 ticks. This is the first completed
            // sample for this site, not an assertion about the exact finish tick.
            for _ in 0..11 {
                let sample = game.construction(0, "AmericaPowerPlant");
                assert!(matches!(sample.as_slice(), [(id, true, _)] if *id == plant));
                for _ in 0..60 {
                    game.advance();
                }
            }
            assert_eq!(game.frame(), 662);
            let sample = game.construction(0, "AmericaPowerPlant");
            assert!(matches!(sample.as_slice(), [(id, false, _)] if *id == plant));
            select(&mut game, 104, plant);
            let pf = game.build_command_frame(0, vec![plant]).unwrap();
            assert_eq!(pf.frame().local.supplies, 9200);
            let buttons = actions(&pf);
            let upgrade = buttons
                .iter()
                .find(|a| a.label == "Upgrade_AmericaAdvancedControlRods")
                .unwrap();
            assert_eq!(upgrade.cost, Some(500));
            let order = resolve(&pf, &game, plant.0, &upgrade.name, None, None).unwrap();
            game.issue(0, 105, vec![plant], order);
            game.advance();
            let queued = game.build_command_frame(0, vec![plant]).unwrap();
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
            // ControlBarCommand.cpp:1244–1250 rejects the same object
            // upgrade while queued, even with funds for another purchase.
            assert!(queued.frame().local.supplies >= charge);
            assert!(resolve(&pf, &game, plant.0, &upgrade.name, None, None).is_err());
            // Replay the command row without the world, command catalog or
            // presentation frame. Another world can reuse the producer ID.
            let detached = queued.panel().selection.unwrap().clone();
            let panel = actions(&queued);
            assert!(!panel.iter().any(|a| a.name == upgrade.name && a.enabled));
            // A second match can reuse the exact same actor ID without inheriting the queue.
            let mut peer = HeadlessSkirmish::start(&assets, 42).unwrap();
            let peer_plant = peer
                .scenario_logic_mut()
                .create_object_for_player("AmericaPowerPlant", 0, position + Vec3::X * 80.)
                .unwrap();
            assert_eq!(peer_plant, plant);
            peer.advance();
            let other = peer.build_command_frame(0, vec![peer_plant]).unwrap();
            // The same enabled upgrade and object ID exist in both matches.
            // An offer from one match cannot authorize a command in its peer.
            assert!(resolve(&pf, &peer, plant.0, &upgrade.name, None, None).is_err());
            assert!(resolve(&other, &peer, plant.0, &upgrade.name, None, None).is_ok());
            // A quote remains visible while a different order spends the last
            // supplies. Recheck the exact price even without a tick change.
            let set_cash = |peer: &mut HeadlessSkirmish, amount| {
                peer.scenario_logic_mut().get_player_mut(0).unwrap().resources.supplies = amount;
            };
            set_cash(&mut peer, charge - 1);
            assert!(resolve(&other, &peer, plant.0, &upgrade.name, None, None).is_err());
            set_cash(&mut peer, charge);
            assert!(resolve(&other, &peer, plant.0, &upgrade.name, None, None).is_ok());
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
            let order = resolve(&queued, &game, plant.0, &cancel.name, None, None).unwrap();
            game.issue(0, 106, vec![plant], order);
            game.advance();
            let refunded = game.build_command_frame(0, vec![plant]).unwrap();
            assert_eq!(queued.frame().frame.0, 663);
            assert_eq!(refunded.frame().frame.0, 664);
            // The producer can accept the original offer again after refund.
            assert!(resolve(&pf, &game, plant.0, &upgrade.name, None, None).is_ok());
            assert!(resolve(&refunded, &game, plant.0, &upgrade.name, None, None).is_ok());
            assert!(resolve(&queued, &game, plant.0, &cancel.name, None, None).is_err());
            let replay = panel_actions(CommandPanel {
                selection: Some(&detached),
                ..Default::default()
            });
            let captured: Vec<_> = panel.iter().filter(|a| a.source_id == plant.0).collect();
            assert_eq!(
                serde_json::to_value(replay).unwrap(),
                serde_json::to_value(captured).unwrap()
            );
            assert_eq!(refunded.frame().local.supplies, pf.frame().local.supplies);
            assert!(
                refunded
                    .frame()
                    .objects
                    .iter()
                    .find(|o| o.id == plant)
                    .unwrap()
                    .production
                    .queue
                    .is_empty()
            );

            // The live plant is now idle. Replay older frames on one HUD to
            // catch both live queue reads and cached state from the last draw.
            with_native_bar(&game, |bar, manager, effects| {
                let mut slot = None;
                for (frame, pending) in [
                    (&pf, false),
                    (&queued, true),
                    (&refunded, false),
                    (&queued, true),
                ] {
                    frame.frame().apply_to_control_bar(bar, manager, effects);
                    assert_eq!(bar.get_context().selected_objects, [plant.0]);
                    let native = bar
                        .native_commands()
                        .find(|c| {
                            matches!(c.slot, NativeCommandSlot::Grid(_))
                                && c.button.command_name == upgrade.name
                        })
                        .expect("native control rods upgrade");
                    assert_eq!(*slot.get_or_insert(native.slot), native.slot);
                    // ControlBarCommand.cpp:1244–1250 disables a duplicate
                    // object upgrade even when the player can afford it.
                    let expected = if pending {
                        CommandAvailability::CantAfford
                    } else {
                        CommandAvailability::Available
                    };
                    assert_eq!(native.availability, expected);
                    assert_eq!(native.enabled, !pending);
                    let panel = actions(frame);
                    let bridge = panel.iter().find(|a| a.name == upgrade.name).unwrap();
                    assert_eq!(bridge.enabled, native.enabled);
                    assert_eq!(bridge.status == "Queued", pending);
                    assert_eq!(bridge.cost, (!pending).then_some(charge));
                    assert_eq!(
                        panel.iter().any(|a| a.name == cancel.name && a.enabled),
                        pending
                    );
                }
            });
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn placement_keeps_the_offered_dozer_and_rechecks_the_current_selection() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let assets = SharedSkirmishAssets::load_retail().unwrap();
            let mut game = HeadlessSkirmish::start(&assets, 42).unwrap();
            game.advance();
            let builder = game.owned_ids(0, "AmericaVehicleDozer")[0];
            let center = game.owned_ids(0, "AmericaCommandCenter")[0];
            let frame = game.build_command_frame(0, vec![builder]).unwrap();
            let offer = actions(&frame)
                .into_iter()
                .find(|a| a.kind == "build" && a.label == "AmericaPowerPlant")
                .unwrap();
            let bar = native_bar(&game, &frame, false);
            let native = bar
                .native_commands()
                .find(|c| {
                    matches!(c.slot, NativeCommandSlot::Grid(_))
                        && c.button.command_name == offer.name
                })
                .unwrap();
            assert!(native.enabled && offer.enabled);
            assert_eq!(offer.source_id, builder.0);
            assert_eq!(offer.target, Aim::Ground);
            // The local selection precedes the next simulation command phase.
            assert_eq!(frame.frame().commands.can_make_producer_id, Some(builder.0));
            assert!(offer.cost.is_some_and(|cost| cost > 0));

            let hq = game.logic().host_object(center).unwrap().get_position();
            use generals_main::game_logic::host_production_buildable_command_residual::LBC_OK;
            let site = (1..=8)
                .flat_map(|ring| {
                    (0..12).map(move |step| {
                        let angle = step as f32 * std::f32::consts::TAU / 12.;
                        hq + Vec3::new(angle.cos(), 0., angle.sin()) * (40. + ring as f32 * 15.)
                    })
                })
                .find(|&at| {
                    game.logic().legal_build_code_at_for_builder(
                        frame.frame().local_team(), at, &offer.label, Some(builder),
                    ) == LBC_OK
                })
                .expect("legal power plant site");
            let point = Some(site.to_array());
            game.advance();
            let changed = game.build_command_frame(0, vec![center]).unwrap();
            assert_eq!(changed.frame().commands.can_make_producer_id, Some(center.0));
            assert_eq!(frame.frame().commands.can_make_producer_id, Some(builder.0));
            assert!(resolve(&changed, &game, builder.0, &offer.name, point, None).is_err());
            let current = game.build_command_frame(0, vec![builder]).unwrap();
            for (location, id) in [
                (None, None),
                (Some([f32::NAN, 0., 1.]), None),
                (None, Some(center.0)),
                (point, Some(center.0)),
                (Some(hq.to_array()), None),
            ] {
                assert!(resolve(&current, &game, builder.0, &offer.name, location, id).is_err());
            }
            let order = resolve(&current, &game, builder.0, &offer.name, point, None).unwrap();
            let CommandType::DozerConstruct {
                ref template_name,
                location,
                orientation,
            } = order
            else {
                panic!("expected construction")
            };
            assert_eq!(template_name, &offer.label);
            assert_eq!(location, site);
            assert_eq!(orientation, game.placement_orientation(template_name));
            game.issue(0, 1, vec![builder], order);
            game.advance();
            let sites = game.construction(0, &offer.label);
            assert_eq!(sites.len(), 1);
            assert_eq!(
                game.logic()
                    .host_object(sites[0].0)
                    .unwrap()
                    .work
                    .construction
                    .builder_id,
                Some(builder)
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn strategy_center_and_rebel_commands_match_the_native_grid() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let assets = SharedSkirmishAssets::load_retail().unwrap();
            let mut game = HeadlessSkirmish::start(&assets, 42).unwrap();
            let base = game.owned_ids(0, "AmericaCommandCenter")[0];
            let at = game.logic().host_object(base).unwrap().get_position();
            let center = game.scenario_logic_mut()
                .create_object_for_player("AmericaStrategyCenter", 0, at + Vec3::X * 150.)
                .unwrap();
            let rebel = game.scenario_logic_mut()
                .create_object_for_player("GLAInfantryRebel", 0, at + Vec3::Z * 60.)
                .unwrap();
            game.advance();
            let plans = game.build_command_frame(0, vec![center]).unwrap();
            let bar = native_bar(&game, &plans, false);
            let panel = actions(&plans);
            let mut orders = Vec::new();
            for (name, expected) in [
                ("Command_InitiateBattlePlanBombardment", SpecialPowerType::BattlePlanBombardment),
                ("Command_InitiateBattlePlanHoldTheLine", SpecialPowerType::BattlePlanHoldTheLine),
                ("Command_InitiateBattlePlanSearchAndDestroy", SpecialPowerType::BattlePlanSearchAndDestroy),
            ] {
                let native = bar.native_commands().find(|c| c.button.command_name == name)
                    .unwrap_or_else(|| panic!("missing native {name}: {:?}", bar.native_commands().map(|c| c.button.command_name).collect::<Vec<_>>()));
                let shown = panel.iter().find(|a| a.name == name)
                    .unwrap_or_else(|| panic!("missing {name} in {panel:?}"));
                assert_eq!(shown.enabled, native.enabled, "{shown:?}, {:?}", native.availability);
                assert_eq!(shown.label, name);
                assert_eq!(shown.target, Aim::None);
                assert!(resolve(&plans, &game, center.0, name, None, Some(base.0)).is_err());
                let order = resolve(&plans, &game, center.0, name, None, None).unwrap();
                assert!(matches!(&order, CommandType::DoSpecialPower { power_type, target: PowerTarget::None } if *power_type == expected));
                orders.push(order);
            }
            game.issue(0, 1, vec![center], orders.remove(0));
            game.advance();
            assert_eq!(game.logic().battle_plans().selection_count(), 1);
            assert_eq!(game.logic().battle_plans().selections()[0].strategy_center_id, Some(center));
            let active = game.build_command_frame(0, vec![center]).unwrap();
            let name = "Command_InitiateBattlePlanBombardment";
            let native = native_bar(&game, &active, false);
            let current = native.native_commands().find(|c| c.button.command_name == name).unwrap();
            let observed = actions(&active).into_iter().find(|a| a.name == name).unwrap();
            assert_eq!(observed.enabled, current.enabled);
            assert_eq!(observed.status == "Active", current.availability == CommandAvailability::Active);
            assert!(actions(&plans).iter().any(|a| a.name == name && a.enabled));

            let trap = "Command_GLAInfantryRebelBoobyTrapAttack";
            let locked = game.build_command_frame(0, vec![rebel]).unwrap();
            assert!(resolve(&locked, &game, rebel.0, trap, None, Some(base.0)).is_err());
            // Use the retail producer and let its completion callback unpause
            // the Rebel module. Editing the player's upgrade list skips it.
            let barracks = game.scenario_logic_mut()
                .create_object_for_player("GLABarracks", 0, at - Vec3::X * 150.)
                .unwrap();
            game.advance();
            let producer = game.build_command_frame(0, vec![barracks]).unwrap();
            let upgrade = "Command_UpgradeGLAInfantryRebelBoobyTrapAttack";
            let research = resolve(&producer, &game, barracks.0, upgrade, None, None).unwrap();
            game.issue(0, 2, vec![barracks], research);
            for _ in 0..1200 {
                game.advance();
            }
            assert!(game.logic().get_player(0).unwrap()
                .has_unlocked_upgrade("Upgrade_GLAInfantryRebelBoobyTrapAttack"));
            let other = game
                .scenario_logic_mut()
                .create_object_for_player("GLABarracks", 1, at + Vec3::X * 80.)
                .unwrap();
            game.advance();
            let armed = game.build_command_frame(0, vec![rebel]).unwrap();
            let native = native_bar(&game, &armed, false);
            let button = native.native_commands().find(|c| c.button.command_name == trap).unwrap();
            let action = actions(&armed).into_iter().find(|a| a.name == trap).unwrap();
            assert_eq!(action.enabled, button.enabled, "{action:?}, {:?}", button.availability);
            assert_eq!(action.target, Aim::Object);
            assert!(resolve(&armed, &game, rebel.0, trap, None, None).is_err());
            assert!(resolve(&armed, &game, rebel.0, trap, None, Some(rebel.0)).is_err());
            assert!(matches!(resolve(&armed, &game, rebel.0, trap, None, Some(base.0)).unwrap(),
                CommandType::PlantBoobyTrap { target_id } if target_id == base));
            let target = Some(other.0);
            assert!(resolve(&armed, &game, rebel.0, trap, None, target).is_err());
            game.scenario_logic_mut()
                .get_player_mut(0)
                .unwrap()
                .set_map_relationship(1, game_engine::common::game_common::Relationship::Neutral);
            assert!(matches!(resolve(&armed, &game, rebel.0, trap, None, target).unwrap(),
                CommandType::PlantBoobyTrap { target_id } if target_id == other));
            game.scenario_logic_mut().destroy_object(other).unwrap();
            assert!(resolve(&armed, &game, rebel.0, trap, None, target).is_err());
            assert!(!actions(&locked).iter().any(|a| a.name == trap && a.enabled));
        })
        .unwrap()
        .join()
        .unwrap();
}

mod training;
