//! Initial transport disabled-mask tests.

use super::*;
fn carrier() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("ChinaVehicleTroopCrawler");
    template.add_kind_of(KindOf::Vehicle).set_health(240.0);
    world
        .definitions.templates
        .insert("ChinaVehicleTroopCrawler".into(), template);
    let id = world
        .create_object("ChinaVehicleTroopCrawler", Team::China, Vec3::ZERO)
        .unwrap();
    world.timing.frame = 1;
    (world, id)
}
#[test]
fn source_transport_none_mask_defers_every_disabled_bit_then_runs_when_cleared() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "source_transport_none_mask_defers_every_disabled_bit_then_runs_when_cleared",
        || {
            let cases: &[fn(&mut Object, bool)] = &[
                |o, v| o.status.disabled.default = v,
                |o, v| o.status.disabled.unmanned = v,
                |o, v| o.status.disabled.underpowered = v,
                |o, v| o.status.disabled.hacked = v,
                |o, v| o.status.disabled.emp = v,
                |o, v| o.status.disabled.paralyzed = v,
                |o, v| o.status.disabled.subdued = v,
                |o, v| o.status.disabled.freefall = v,
                |o, v| o.status.disabled.script_disabled = v,
                |o, v| o.status.disabled.script_underpowered = v,
                |o, v| o.status.disabled.held = v,
                |o, v| o.status.disabled.awestruck = v,
                |o, v| o.status.disabled.brainwashed = v,
            ];
            for set in cases {
                let (mut world, id) = carrier();
                set(world.objects.get_mut(&id).unwrap(), true);
                world
                    .update_initial_transport_payloads_with_effects(&mut Default::default())
                    .unwrap();
                assert!(!world.objects[&id].transit.passengers.initial_transport_payload_created);
                assert!(world.objects[&id].transit.occupants.is_empty());
                set(world.objects.get_mut(&id).unwrap(), false);
                world.timing.frame = 2;
                world
                    .update_initial_transport_payloads_with_effects(&mut Default::default())
                    .unwrap();
                assert!(world.objects[&id].transit.passengers.initial_transport_payload_created);
                assert_eq!(world.objects[&id].transit.occupants.len(), 8);
            }
        },
    );
}
#[test]
fn dying_still_due_transport_is_not_silently_filtered_by_generic_alive_check() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "dying_still_due_transport_is_not_silently_filtered_by_generic_alive_check",
        || {
            let (mut world, id) = carrier();
            world.objects.get_mut(&id).unwrap().status.effectively_dead = true;
            assert!(!world.objects[&id].is_alive());
            assert!(!world.objects[&id].has_disabled_type());
            world
                .update_initial_transport_payloads_with_effects(&mut Default::default())
                .unwrap();
            assert!(world.objects[&id].transit.passengers.initial_transport_payload_created);
        },
    );
}
