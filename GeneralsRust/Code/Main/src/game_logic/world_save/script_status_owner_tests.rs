//! Actual Main script/map state, C++ Object.cpp1019/2015/3314/3505.
use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
use crate::save_load::snapshot::SnapshotBuilder;
use game_engine::common::{dict::Dict, well_known_keys};

fn world() -> (GameLogic, ObjectId) {
    let mut template = ThingTemplate::new("ScriptStatusOwner");
    template.add_kind_of(KindOf::Infantry);
    template.add_kind_of(KindOf::Selectable);
    world_from_template(template)
}

fn transport_world() -> (GameLogic, ObjectId) {
    let mut template = ThingTemplate::new("ScriptStatusOwner");
    template.add_kind_of(KindOf::Vehicle);
    template.add_kind_of(KindOf::Selectable);
    template.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Transport;
    template.transport.contain_module.slots = Some(2);
    world_from_template(template)
}

fn world_from_template(template: ThingTemplate) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object("ScriptStatusOwner", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    (world, id)
}

#[test]
fn script_and_map_flags_stay_in_their_world_and_survive_save() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "script_and_map_flags_stay_in_their_world_and_survive_save",
        || {
            let (mut main, id) = world();
            let (mut peer, peer_id) = world();
            assert_eq!(id, peer_id);
            assert!(!main.host_object(id).unwrap().is_script_targetable());

            let mut properties = Dict::new();
            properties.set_bool(well_known_keys::key_object_targetable(), false);
            properties.set_bool(well_known_keys::key_object_enabled(), false);
            properties.set_bool(well_known_keys::key_object_powered(), false);
            properties.set_bool(well_known_keys::key_object_unsellable(), true);
            main.apply_update_obj_values_from_map_properties(id, &properties);
            let object = main.host_object_mut(id).unwrap();
            assert!(!object.is_script_targetable());
            assert!(object.is_script_disabled());
            assert!(object.is_script_underpowered());
            assert!(object.is_script_unsellable());
            object.select();
            assert!(object.status.selected);
            object.set_status_masked(true);
            assert!(object.status.masked);
            assert!(!object.status.selected);
            object.set_script_targetable(true);
            let mut properties_without_script_flags = Dict::new();
            properties_without_script_flags
                .set_bool(well_known_keys::key_object_unsellable(), true);
            main.apply_update_obj_values_from_map_properties(id, &properties_without_script_flags);
            let unchanged = main.host_object(id).unwrap();
            assert!(unchanged.is_script_targetable());
            assert!(unchanged.is_script_disabled());
            assert!(unchanged.is_script_underpowered());
            assert!(unchanged.status.masked);
            assert!(!unchanged.status.selected);
            assert!(!peer.host_object(id).unwrap().is_script_disabled());
            assert!(!peer.host_object(id).unwrap().is_script_underpowered());
            assert!(!peer.host_object(id).unwrap().status.masked);

            let snapshotter = SnapshotBuilder::new();
            let saved = snapshotter.create_world_snapshot(&main).unwrap();
            let peer_saved = snapshotter.create_world_snapshot(&peer).unwrap();
            let (mut receiving, _) = world();
            snapshotter
                .restore_from_snapshot(&saved, &mut receiving)
                .unwrap();
            let restored = receiving.host_object(id).unwrap();
            assert!(restored.is_script_targetable());
            assert!(restored.is_script_disabled());
            assert!(restored.is_script_underpowered());
            assert!(restored.is_script_unsellable());
            assert!(restored.status.masked);
            assert!(!restored.status.selected);
            let mut targetable = Dict::new();
            targetable.set_bool(well_known_keys::key_object_targetable(), false);
            receiving.apply_update_obj_values_from_map_properties(id, &targetable);
            assert!(!receiving.host_object(id).unwrap().is_script_targetable());
            // Object::setScriptStatus dirties the receiving PartitionData.
            let (restored, partition) = receiving.host_object_and_partition_mut(id).unwrap();
            restored.set_script_disabled_with_partition_owner(false, partition);
            restored.set_script_underpowered_with_partition_owner(false, partition);
            restored.set_status_masked(false);
            assert!(!restored.is_disabled());
            assert!(!restored.status.masked);
            assert!(!restored.status.selected);
            snapshotter
                .restore_from_snapshot(&peer_saved, &mut peer)
                .unwrap();
            assert!(!peer.host_object(id).unwrap().is_script_targetable());
            assert!(!peer.host_object(id).unwrap().is_disabled());
            assert!(!peer.host_object(id).unwrap().status.masked);
            assert!(main.host_object(id).unwrap().is_script_targetable());
            assert!(main.host_object(id).unwrap().status.masked);
        },
    );
}

#[test]
fn contained_hero_query_uses_driving_main_roster_and_survives_save() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "contained_hero_query_uses_driving_main_roster_and_survives_save",
        || {
            let (mut main, carrier_id) = transport_world();
            let (peer, peer_id) = transport_world();
            assert_eq!(carrier_id, peer_id);
            let mut hero = ThingTemplate::new("OwnedPassengerHero");
            hero.add_kind_of(KindOf::Infantry);
            hero.add_kind_of(KindOf::Hero);
            main.definitions.templates.insert(hero.name.clone(), hero);
            let hero_id = main
                .create_object("OwnedPassengerHero", Team::USA, glam::Vec3::ZERO)
                .unwrap();
            // The same public Main roster used by normal containment owns
            // these identities. Hero classification does not replay entry.
            let carrier = main.host_object_mut(carrier_id).unwrap();
            assert_eq!(carrier.transit.passengers.max_transport, 2);
            assert!(carrier.add_occupant(hero_id));
            main.set_fixture_object_contained_by(hero_id, Some(carrier_id));
            assert!(main.host_object(hero_id).unwrap().is_hero());
            assert!(!main.host_object(carrier_id).unwrap().is_hero());
            assert!(main.unit_is_hero(carrier_id));
            assert!(!peer.unit_is_hero(carrier_id));
            let snapshotter = SnapshotBuilder::new();
            let saved = snapshotter.create_world_snapshot(&main).unwrap();
            let mut receiving = GameLogic::new();
            receiving.definitions.templates = main.definitions.templates.clone();
            snapshotter
                .restore_from_snapshot(&saved, &mut receiving)
                .unwrap();
            assert!(receiving.unit_is_hero(carrier_id));
            // OpenContain::removeFromContain re-adds the rider's PartitionData.
            assert!(
                receiving
                    .objects
                    .get_mut(&carrier_id)
                    .unwrap()
                    .remove_occupant_with_partition_owner(
                        hero_id,
                        &mut receiving.events.ownership_events,
                        &mut receiving.partition_manager,
                    )
            );
            assert!(!receiving.unit_is_hero(carrier_id));
            assert!(main.unit_is_hero(carrier_id));
            assert!(!peer.unit_is_hero(carrier_id));
        },
    );
}
