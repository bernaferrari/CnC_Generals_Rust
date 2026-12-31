//! ControlBarCommand.cpp:1170–1200 restricts an unaffordable UNIT_BUILD.
//! The displayed quote belongs to a tick. Dispatch still checks the producer.
use super::*;

const DOZER: &str = "AmericaVehicleDozer";

fn training(frame: &CommandFrame) -> Action {
    actions(frame)
        .into_iter()
        .find(|a| a.kind == "train" && a.label == DOZER)
        .expect("retail USA command center trains a dozer")
}

#[test]
fn training_rechecks_funds_and_replays_the_same_native_queue() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(check_training)
        .unwrap()
        .join()
        .unwrap();
}

fn check_training() {
    let assets = SharedSkirmishAssets::load_retail().unwrap();
    let mut game = HeadlessSkirmish::start(&assets, 42).unwrap();
    let center = game.owned_ids(0, "AmericaCommandCenter")[0];
    let quote = game.preview_commands(0, vec![center]).unwrap();
    let cost = training(&quote).cost.expect("authored dozer price");
    assert!(cost > 0);
    game.scenario_logic_mut()
        .get_player_mut(0)
        .unwrap()
        .resources
        .supplies = cost;

    // Queue exactly one unit through the bridge. Buying it leaves no funds
    // for another order even though the factory still has spare queue slots.
    let ready = game.build_command_frame(0, vec![center]).unwrap();
    let offer = training(&ready);
    assert_eq!(offer.source_id, center.0);
    assert_eq!(ready.frame().local.supplies, cost);
    let train = resolve(&ready, &game, center.0, &offer.name, None, None).unwrap();
    assert!(
        matches!(&train, CommandType::QueueUnitCreate { template_name, quantity: 1 } if template_name == DOZER)
    );
    game.issue(0, 1, vec![center], train);
    game.advance();
    let spent = game.build_command_frame(0, vec![center]).unwrap();
    assert_eq!(spent.frame().frame.0, ready.frame().frame.0 + 1);
    assert_eq!(spent.frame().local.supplies, 0);
    assert!(resolve(&spent, &game, center.0, &offer.name, None, None).is_err());
    assert!(
        resolve(&ready, &game, center.0, &offer.name, None, None).is_err(),
        "an enabled button from the preceding tick cannot authorize a second purchase"
    );

    let cancel = actions(&spent)
        .into_iter()
        .find(|a| a.kind == "cancel" && a.label == DOZER)
        .unwrap();
    let undo = resolve(&spent, &game, center.0, &cancel.name, None, None).unwrap();
    game.issue(0, 2, vec![center], undo);
    game.advance();
    let refunded = game.build_command_frame(0, vec![center]).unwrap();
    assert_eq!(refunded.frame().frame.0, spent.frame().frame.0 + 1);
    assert_eq!(refunded.frame().local.supplies, cost);
    assert!(resolve(&spent, &game, center.0, &cancel.name, None, None).is_err());
    assert!(resolve(&refunded, &game, center.0, &offer.name, None, None).is_ok());

    // Reuse one real HUD out of order after refund. A read of the live world
    // would silently enable the middle tick and empty its queue.
    with_native_bar(&game, |bar, manager, effects| {
        for (frame, queued) in [
            (&spent, true),
            (&ready, false),
            (&refunded, false),
            (&spent, true),
        ] {
            frame.frame().apply_to_control_bar(bar, manager, effects);
            let native = bar
                .native_commands()
                .find(|c| {
                    matches!(c.slot, NativeCommandSlot::Grid(_))
                        && c.button.command_name == offer.name
                })
                .expect("native USA training command");
            let bridge = training(frame);
            assert_eq!(bridge.source_id, center.0);
            assert_eq!(bridge.enabled, native.enabled);
            assert_eq!(native.enabled, !queued);
            assert_eq!(
                native.availability,
                if queued {
                    CommandAvailability::Restricted
                } else {
                    CommandAvailability::Available
                }
            );
            assert_eq!(bridge.status, if queued { "Restricted" } else { "" });
            let queue = bar.get_build_queue_data();
            let cancels: Vec<_> = actions(frame)
                .into_iter()
                .filter(|a| a.kind == "cancel")
                .collect();
            assert_eq!(queue.len(), usize::from(queued));
            assert_eq!(cancels.len(), queue.len());
            if queued {
                assert_eq!(queue[0].upgrade_name, DOZER);
                assert!(cancels[0].enabled);
                assert_eq!(cancels[0].source_id, center.0);
                assert_eq!(cancels[0].label, queue[0].upgrade_name);
            }
        }
    });
}
