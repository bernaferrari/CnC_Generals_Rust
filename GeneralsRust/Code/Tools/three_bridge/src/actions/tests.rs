use super::*;
use generals_main::parallel_harness::{HeadlessSkirmish, SharedSkirmishAssets};
use generals_sim::special_power_strikes::HostSuperweaponKind;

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
            let mut frame = game.build_presentation_frame(0).unwrap();
            frame.selected.clear();
            let buttons = actions(&frame, game.logic());
            let launch = buttons
                .iter()
                .find(|b| b.source_id == silo.0 && b.kind == "superweapon")
                .unwrap_or_else(|| panic!("missing shortcut: {buttons:?}"));
            assert!(launch.enabled, "{launch:?}");
            assert_eq!(launch.target, Aim::Ground);
            assert_eq!(launch.label, "SuperweaponNeutronMissile");
            frame.selected.push(silo);
            assert_eq!(
                actions(&frame, game.logic())
                    .iter()
                    .filter(|a| a.source_id == silo.0 && a.name == launch.name)
                    .count(),
                1
            );
            frame.selected.clear();

            let target = position + Vec3::new(-32., 0., 43.);
            let point = Some(target.to_array());
            let mut enemy = game.build_presentation_frame(1).unwrap();
            enemy.selected = vec![silo];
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
            // Even a stale ready presentation cannot authorize a second shot.
            assert!(resolve(&frame, world, silo.0, &launch.name, point, None).is_err());
            let charging = game.build_presentation_frame(0).unwrap();
            let buttons = actions(&charging, game.logic());
            let cooldown = buttons
                .iter()
                .find(|b| b.source_id == silo.0 && b.name == launch.name)
                .unwrap();
            assert!(!cooldown.enabled);
            assert!(cooldown.progress.is_some_and(|n| n < 1.));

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
            let cells = crate::combat::visible_contamination(game.logic(), &|_| true);
            assert!(
                cells.iter().any(|cell| cell[2] > 0.001
                    && (cell[0] - target.x).hypot(cell[1] - target.z) <= 220.0)
            );
            assert!(crate::combat::visible_contamination(game.logic(), &|_| false).is_empty());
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
            let pf = game.build_presentation_frame(0).unwrap();
            let buttons = actions(&pf, game.logic());
            let choice = buttons
                .iter()
                .find(|a| a.kind == "promotion" && a.enabled)
                .expect("the starting faction has a rank-one promotion");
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
            assert!(resolve(&pf, game.logic(), 0, &choice.name, None, None).is_err());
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
            let mut pf = game.build_presentation_frame(0).unwrap();
            pf.selected = vec![plant];
            let buttons = actions(&pf, game.logic());
            let upgrade = buttons
                .iter()
                .find(|a| a.label == "Upgrade_AmericaAdvancedControlRods")
                .unwrap();
            assert_eq!(upgrade.cost, Some(500));
            let order = resolve(&pf, game.logic(), plant.0, &upgrade.name, None, None).unwrap();
            game.issue(0, 10, vec![plant], order);
            game.advance();
            let mut queued = game.build_presentation_frame(0).unwrap();
            queued.selected = vec![plant];
            let charge = pf.local_supplies - queued.local_supplies;
            assert_eq!(Some(charge), upgrade.cost);
            let queue = &queued
                .objects
                .iter()
                .find(|o| o.id == plant)
                .unwrap()
                .production_queue;
            assert_eq!(queue[0].cost_supplies, charge);
            assert!(queue[0].is_upgrade);
            let panel = actions(&queued, game.logic());
            assert!(!panel.iter().any(|a| a.name == upgrade.name && a.enabled));
            let cancel = panel
                .iter()
                .find(|a| a.kind == "cancel" && a.label == upgrade.label)
                .unwrap();
            let order = resolve(&queued, game.logic(), plant.0, &cancel.name, None, None).unwrap();
            game.issue(0, 11, vec![plant], order);
            game.advance();
            let refunded = game.build_presentation_frame(0).unwrap();
            assert_eq!(refunded.local_supplies, pf.local_supplies);
            assert!(
                refunded
                    .objects
                    .iter()
                    .find(|o| o.id == plant)
                    .unwrap()
                    .production_queue
                    .is_empty()
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
