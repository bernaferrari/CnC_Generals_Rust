//! Actual encoded native owner continuation, independent of template names.
use super::*;
use crate::game_logic::native_lifecycle::NativeLifecycleState;
use crate::game_logic::{Team, ThingTemplate};
use generals_sim::object::lifetime::LifecycleDeadline;
use glam::Vec3;

fn lifecycle_source(name: &str, delay: u32) -> String {
    format!(
        "Object {name}\nKindOf = IMMOBILE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = LifetimeUpdate LifeA\nMinLifetime = {delay}\nMaxLifetime = {delay}\nEnd\nBehavior = DeletionUpdate DeleteB\nMinLifetime = 7000\nMaxLifetime = 7000\nEnd\nBehavior = HeightDieUpdate HeightC\nTargetHeight = 4\nOnlyWhenMovingDown = Yes\nInitialDelay = 1000\nEnd\nEnd"
    )
}
fn admit_source(world: &mut GameLogic, text: String, path: &str) {
    let content =
        crate::assets::ReceivingObjectContent::from_sources([(path.to_owned(), text)]).unwrap();
    world.admit_receiving_module_content(content).unwrap();
}
fn template(name: &str, delay: u32) -> ThingTemplate {
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&lifecycle_source(name, delay), "native-lifecycle-save.ini")
        .unwrap();
    GameLogic::build_template_from_object_definition(
        name,
        parser.get_definition(name).unwrap(),
        None,
    )
}

#[test]
fn encoded_native_modules_restore_fresh_and_in_place_without_constructor_draws() {
    let name = "SavedLifecycleOrdinary";
    let mut source = GameLogic::new();
    source.timing.frame = 11;
    source.view.draw_effects.native_hulk_max_lifetime_override = 77;
    source.definitions.templates.insert(name.into(), template(name, 5000));
    admit_source(
        &mut source,
        lifecycle_source(name, 5000),
        "native-lifecycle-save.ini",
    );
    let id = source
        .create_object(name, Team::USA, Vec3::new(3.0, 50.0, 7.0))
        .unwrap();
    let runtime = source
        .objects
        .get_mut(&id)
        .unwrap()
        .life.native_lifecycle
        .as_mut()
        .unwrap();
    runtime.states[2] = NativeLifecycleState::HeightDie {
        earliest_frame: 41,
        last_position: Vec3::new(-0.0, 51.0, f32::MIN_POSITIVE),
        has_died: false,
        particles_destroyed: true,
    };
    let expected = runtime.clone();
    source.timing.frame = 40;
    let builder = super::super::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    let saved_runtime = decoded.objects[&id]
        .lifecycle
        .native_lifecycle
        .as_ref()
        .unwrap();
    let NativeLifecycleState::HeightDie { last_position, .. } = saved_runtime.states[2] else {
        panic!("HeightDie state must remain in its authored slot");
    };
    assert_eq!(last_position.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(last_position.z.to_bits(), f32::MIN_POSITIVE.to_bits());

    let mut malformed = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    let runtime = malformed
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .native_lifecycle
        .as_mut()
        .unwrap();
    runtime.states.swap(0, 2);
    let bad_bytes = generals_save::codec::encode(&malformed).unwrap();
    assert!(super::super::decode_bincode_world_snapshot(&bad_bytes).is_err());

    for definitions_loaded in [false, true] {
        let mut receiving = GameLogic::new();
        receiving.view.draw_effects.native_hulk_max_lifetime_override = 999;
        if definitions_loaded {
            receiving
                .definitions.templates
                .insert(name.into(), template(name, 5000));
            admit_source(
                &mut receiving,
                lifecycle_source(name, 5000),
                "native-lifecycle-save.ini",
            );
        } else {
            // The object record supplies the definitions for this standalone receiver.
            // Die execution requires an independently admitted immutable roster.
            let mut receiving_definition = ThingTemplate::new(name);
            receiving_definition.modules.native_die_declarations =
                template(name, 5000).modules.native_die_declarations;
            receiving
                .definitions.templates
                .insert(name.into(), receiving_definition);
        }
        builder
            .restore_from_snapshot(&decoded, &mut receiving)
            .unwrap();
        assert_eq!(
            receiving.objects[&id].life.native_lifecycle.as_ref(),
            Some(&expected)
        );
        assert_eq!(
            receiving.objects[&id]
                .thing()
                .template
                .modules.native_lifecycle_definitions
                .as_deref(),
            Some(expected.definitions.as_ref())
        );
        assert_eq!(receiving.view.draw_effects.native_hulk_max_lifetime_override, 77);
    }
    source.view.draw_effects.native_hulk_max_lifetime_override = 888;
    source
        .objects
        .get_mut(&id)
        .unwrap()
        .life.native_lifecycle
        .as_mut()
        .unwrap()
        .states[0] = NativeLifecycleState::Lifetime {
        die_frame: LifecycleDeadline::from_frame(9999),
        active: false,
    };
    builder
        .restore_from_snapshot(&decoded, &mut source)
        .unwrap();
    assert_eq!(
        source.objects[&id].life.native_lifecycle.as_ref(),
        Some(&expected)
    );
    assert_eq!(source.view.draw_effects.native_hulk_max_lifetime_override, 77);
}

#[test]
fn receiving_definition_mismatch_keeps_world_and_override_unchanged() {
    let name = "SavedLifecycleMismatch";
    let mut source = GameLogic::new();
    source.definitions.templates.insert(name.into(), template(name, 5000));
    admit_source(
        &mut source,
        lifecycle_source(name, 5000),
        "native-lifecycle-save.ini",
    );
    source.create_object(name, Team::USA, Vec3::ZERO).unwrap();
    source.view.draw_effects.native_hulk_max_lifetime_override = 77;
    let builder = super::super::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let mut receiving = GameLogic::new();
    receiving
        .definitions.templates
        .insert(name.into(), template(name, 6000));
    admit_source(
        &mut receiving,
        lifecycle_source(name, 6000),
        "native-lifecycle-save.ini",
    );
    receiving.timing.frame = 99;
    receiving.view.draw_effects.native_hulk_max_lifetime_override = 123;
    let id = receiving
        .create_object(name, Team::China, Vec3::new(9.0, 8.0, 7.0))
        .unwrap();
    let expected = receiving.objects[&id].life.native_lifecycle.clone();
    assert!(
        builder
            .restore_from_snapshot(&saved, &mut receiving)
            .is_err()
    );
    assert_eq!(receiving.timing.frame, 99);
    assert_eq!(receiving.view.draw_effects.native_hulk_max_lifetime_override, 123);
    assert_eq!(receiving.objects[&id].life.native_lifecycle, expected);
    assert_eq!(
        receiving.objects[&id].get_position(),
        Vec3::new(9.0, 8.0, 7.0)
    );
}

#[test]
fn bound_empty_deceptive_name_stays_empty_after_fresh_encoded_restore() {
    let name = "PoisonFieldSmall";
    let mut parser = crate::assets::IniParser::new();
    let source_text = format!(
        "Object {name}\nKindOf = IMMOBILE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nEnd\nEnd"
    );
    parser
        .parse_ini_content(&source_text, "native-empty-save.ini")
        .unwrap();
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        name.into(),
        GameLogic::build_template_from_object_definition(
            name,
            parser.get_definition(name).unwrap(),
            None,
        ),
    );
    admit_source(&mut source, source_text.clone(), "native-empty-save.ini");
    let id = source.create_object(name, Team::USA, Vec3::ZERO).unwrap();
    let builder = super::super::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut receiving = GameLogic::new();
    receiving
        .definitions.templates
        .insert(name.into(), source.definitions.templates[name].clone());
    admit_source(&mut receiving, source_text, "native-empty-save.ini");
    builder
        .restore_from_snapshot(&decoded, &mut receiving)
        .unwrap();
    let object = &receiving.objects[&id];
    let runtime = object.life.native_lifecycle.as_ref().unwrap();
    assert!(runtime.definitions.is_empty());
    assert!(runtime.states.is_empty());
    assert!(object.life.demise.lifetime_update.is_none());
    assert!(object.life.demise.height_die.is_none());
}

fn single_lifetime_source(name: &str) -> String {
    format!(
        "Object {name}\nBody = ActiveBody BodyTag\nMaxHealth = 100\nEnd\nBehavior = LifetimeUpdate SavedLife\nMinLifetime = 5000\nMaxLifetime = 5000\nEnd\nEnd"
    )
}

#[test]
fn explicit_empty_roster_round_trips_and_missing_or_conflicting_state_is_rejected() {
    let name = "AuthoredEmptyPoisonFieldSmall";
    let mut source = GameLogic::new();
    let mut definition = ThingTemplate::new(name);
    definition.modules.native_lifecycle_definitions = Some(Box::new([]));
    source.definitions.templates.insert(name.into(), definition.clone());
    let id = source.create_object(name, Team::USA, Vec3::ZERO).unwrap();
    let builder = super::super::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();

    let mut receiving = GameLogic::new();
    receiving.definitions.templates.insert(name.into(), definition);
    builder
        .restore_from_snapshot(&decoded, &mut receiving)
        .unwrap();
    let runtime = receiving.objects[&id].life.native_lifecycle.as_ref().unwrap();
    assert!(runtime.definitions.is_empty());
    assert!(runtime.states.is_empty());
    assert!(receiving.objects[&id].life.demise.lifetime_update.is_none());
    assert!(receiving.objects[&id].life.demise.height_die.is_none());

    receiving.timing.frame = 77;
    let mut missing = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    missing
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .native_lifecycle = None;
    assert!(
        builder
            .restore_from_snapshot(&missing, &mut receiving)
            .is_err()
    );

    let mut conflicting = decoded;
    conflicting
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .behaviors
        .lifetime_update = Some(generals_sim::object::lifetime::LifetimeTimer {
        expire_at_frame: 90,
        active: true,
    });
    assert!(
        builder
            .restore_from_snapshot(&conflicting, &mut receiving)
            .is_err()
    );
    assert_eq!(receiving.timing.frame, 77);
    assert!(
        receiving.objects[&id]
            .life.native_lifecycle
            .as_ref()
            .unwrap()
            .states
            .is_empty()
    );
}

#[test]
fn pending_and_completed_empty_transport_restore_continue_once_through_real_snapshot() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "pending_and_completed_empty_transport_restore_continue_once_through_real_snapshot",
        || {
            fn install(world: &mut GameLogic, name: &str) {
                let mut definition = ThingTemplate::new(name);
                definition
                    .add_kind_of(crate::game_logic::KindOf::Vehicle)
                    .set_health(240.0);
                world.definitions.templates.insert(name.into(), definition);
            }
            for (name, payload_count) in [
                ("ChinaVehicleTroopCrawler", 8),
                ("ChinaVehicleListeningOutpost", 2),
            ] {
                let builder = super::super::SnapshotBuilder::new();
                let mut source = GameLogic::new();
                install(&mut source, name);
                let id = source
                    .create_object(name, Team::China, Vec3::new(31.0, 47.0, 0.0))
                    .unwrap();
                assert!(source.objects[&id].transit.occupants.is_empty());
                assert!(!source.objects[&id].transit.passengers.initial_transport_payload_created);
                for completed in [false, true] {
                    if completed {
                        source.timing.frame = 1;
                        source
                            .update_initial_transport_payloads_with_effects(&mut Default::default())
                            .unwrap();
                        assert_eq!(source.objects[&id].transit.occupants.len(), payload_count);
                        let children = source.objects[&id].transit.occupants.clone();
                        source.objects.get_mut(&id).unwrap().transit.occupants.clear();
                        for child in children {
                            source.objects.remove(&child);
                        }
                    }
                    let snapshot = builder.create_world_snapshot(&source).unwrap();
                    let encoded = generals_save::codec::encode(&snapshot).unwrap();
                    let decoded = super::super::decode_bincode_world_snapshot(&encoded).unwrap();
                    let mut receiving = GameLogic::new();
                    install(&mut receiving, name);
                    builder
                        .restore_from_snapshot(&decoded, &mut receiving)
                        .unwrap();
                    assert!(
                        receiving.objects[&id].transit.occupants.is_empty(),
                        "restore cannot run creation"
                    );
                    assert_eq!(
                        receiving.objects[&id].transit.passengers.initial_transport_payload_created,
                        completed
                    );
                    assert_eq!(
                        receiving.objects[&id].get_position(),
                        Vec3::new(31.0, 47.0, 0.0)
                    );
                    receiving.timing.frame = 1;
                    receiving
                        .update_initial_transport_payloads_with_effects(&mut Default::default())
                        .unwrap();
                    assert_eq!(
                        receiving.objects[&id].transit.occupants.len(),
                        if completed { 0 } else { payload_count }
                    );
                    assert!(receiving.objects[&id].transit.passengers.initial_transport_payload_created);
                    receiving.timing.frame = 2;
                    receiving
                        .update_initial_transport_payloads_with_effects(&mut Default::default())
                        .unwrap();
                    assert_eq!(
                        receiving.objects[&id].transit.occupants.len(),
                        if completed { 0 } else { payload_count }
                    );
                }
            }
        },
    );
}

#[test]
fn encoded_hulk_lifetime_restores_only_to_the_receiving_owner() {
    let foreign = gamelogic::helpers::TheGameLogic::get_hulk_max_lifetime_override();
    let mut source = GameLogic::new();
    source.view.draw_effects.native_hulk_max_lifetime_override = 77;
    let builder = super::super::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    assert_eq!(saved.native_hulk_max_lifetime_override, 77);
    let mut peer = GameLogic::new();
    peer.view.draw_effects.native_hulk_max_lifetime_override = 123;
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut receiving = GameLogic::new();
    receiving.view.draw_effects.native_hulk_max_lifetime_override = 999;
    builder
        .restore_from_snapshot(&decoded, &mut receiving)
        .unwrap();
    assert_eq!(receiving.view.draw_effects.native_hulk_max_lifetime_override, 77);
    assert_eq!(source.view.draw_effects.native_hulk_max_lifetime_override, 77);
    assert_eq!(peer.view.draw_effects.native_hulk_max_lifetime_override, 123);
    assert_eq!(
        gamelogic::helpers::TheGameLogic::get_hulk_max_lifetime_override(),
        foreign
    );
}
