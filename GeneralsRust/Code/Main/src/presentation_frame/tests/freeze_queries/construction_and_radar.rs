use super::*;

#[test]
fn sold_status_freezes_into_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    st.construction.build_cost.supplies = 800;
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let id = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("pp");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
    }
    assert!(logic.start_sell_object(id).unwrap());
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame
        .objects
        .iter()
        .find(|o| o.id == id)
        .expect("renderable");
    assert!(ro.construction.sold, "sold residual must freeze");
    assert!(ro.selection.unselectable, "unselectable residual must freeze");
    assert!(
        (ro.visual.model_condition_bits
            & (1u128
                << crate::game_logic::host_enum_table_residual::partially_constructed_model_bit()))
            != 0
    );
}

#[test]
fn reconstructing_freezes_into_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.definitions.templates.insert("GLABarracks".into(), st);
    let id = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = true;
        o.status.reconstructing = true;
        o.life.rebuild_hole.present = false;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!(ro.construction.reconstructing);
    assert!(ro.construction.under_construction);
}

#[test]
fn production_door_opening_freezes_into_presentation() {
    use crate::game_logic::game_logic::GameLogic;
    use crate::game_logic::host_enum_table_residual::{
        door_1_opening_model_bit, host_model_condition_has,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaBarracks");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaBarracks".into(), st);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.start_production_door_cycle(0);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.production.door_phase, 1);
    assert!(host_model_condition_has(
        ro.visual.model_condition_bits,
        door_1_opening_model_bit()
    ));
    // UnitRenderInput also freezes bits.
    let uri = frame.unit_render_inputs();
    if let Some(u) = uri.iter().find(|u| u.id == id) {
        assert!(host_model_condition_has(
            u.conditions.model_condition_bits,
            door_1_opening_model_bit()
        ));
        assert_eq!(u.conditions.production_door_phase, 1);
    }
}

#[test]
fn construction_complete_freezes_into_presentation_events() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic
        .feedback.construction_events
        .record(crate::game_logic::ObjectId(42), "TestBarracks");
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::ConstructionComplete {
                    id,
                    template
                } if id.0 == 42 && template == "TestBarracks"
            )
        }),
        "expected ConstructionComplete: {:?}",
        frame.events
    );
    // drained
    assert!(logic.feedback.construction_events.pending().is_empty());
}

#[test]
fn radar_messages_freeze_into_presentation_events() {
    use glam::Vec3;
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_radar_message_at(
        "Test radar ping",
        Vec3::ZERO,
        crate::game_logic::radar_notifications::RadarKind::Generic,
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::RadarMessage { text, .. } if text.contains("Test radar")
            )
        }),
        "expected RadarMessage in presentation events: {:?}",
        frame.events
    );
}

#[test]
fn production_preview_follows_visible_selection_and_clears_when_deselected() {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    let mut builder = ThingTemplate::new("AmericaVehicleDozer");
    builder
        .set_health(100.)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Vehicle);
    world.definitions.templates.insert(builder.name.clone(), builder);
    let mut plant = ThingTemplate::new("AmericaPowerPlant");
    plant.set_health(500.).add_kind_of(KindOf::Structure);
    world.definitions.templates.insert(plant.name.clone(), plant);
    let mut scout = ThingTemplate::new("Scout");
    scout.set_health(50.).add_kind_of(KindOf::Infantry);
    world.definitions.templates.insert(scout.name.clone(), scout);
    let build = world
        .create_object_for_player("AmericaVehicleDozer", 0, Vec3::ZERO)
        .unwrap();
    let scout = world
        .create_object_for_player("Scout", 0, Vec3::X * 50.)
        .unwrap();

    world.get_player_mut(0).unwrap().selected_objects = vec![build];
    let active = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(active.commands.can_make_producer_id, Some(build.0));
    assert_eq!(active.commands.can_make_cameos[0].template_name, "AmericaPowerPlant");
    let missing = &active.commands.can_make_cameos[1];
    assert_eq!(missing.template_name, "AmericaBarracks");
    assert!(!missing.available);
    assert_eq!(missing.can_make, world.can_make_unit(build, "AmericaBarracks"));

    for selection in [vec![], vec![scout], vec![build]] {
        let hidden = selection.contains(&build);
        world
            .host_object_mut(build)
            .unwrap()
            .set_drawable_hidden(hidden);
        world.get_player_mut(0).unwrap().selected_objects = selection;
        let next = PresentationFrame::try_publish_into(
            &mut world,
            0,
            None,
            false,
            Default::default(),
            Some(&active),
        )
        .unwrap();
        assert_eq!(next.commands.can_make_producer_id, None);
        assert!(next.commands.can_make_cameos.is_empty());
        assert!(!next.selected.contains(&build));
    }
    assert_eq!(active.commands.can_make_producer_id, Some(build.0));
}

#[test]
fn production_preview_bounds_legacy_candidates_without_a_command_set() {
    use crate::game_logic::{BuildingData, BuildingType};
    let mut world = GameLogic::new();
    let mut factory = ThingTemplate::new("LegacyBarracks");
    factory.set_health(100.).add_kind_of(KindOf::Structure);
    world.definitions.templates.insert(factory.name.clone(), factory);
    for n in (0..48).rev() {
        let mut soldier = ThingTemplate::new(&format!("Soldier{n:02}"));
        soldier.set_health(100.).add_kind_of(KindOf::Infantry);
        world.definitions.templates.insert(soldier.name.clone(), soldier);
    }
    let id = world
        .create_object("LegacyBarracks", Team::USA, Vec3::ZERO)
        .unwrap();
    let factory = world.host_object_mut(id).unwrap();
    factory.status.selected = true;
    factory.status.under_construction = false;
    factory.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(frame.commands.can_make_producer_id, Some(id.0));
    assert_eq!(frame.commands.can_make_cameos.len(), 32);
    for (n, cameo) in frame.commands.can_make_cameos.iter().enumerate() {
        assert_eq!(cameo.template_name, format!("Soldier{n:02}"));
        assert_eq!(
            cameo.can_make,
            world.can_make_unit(id, &cameo.template_name)
        );
    }
}

#[test]
fn production_preview_uses_only_the_effective_command_set_in_slot_order() {
    use crate::fixture_content::{FixtureObject, admit_fixture_content_with_actions};
    use crate::game_logic::{BuildingData, BuildingType};

    let mut world = GameLogic::new();
    admit_fixture_content_with_actions(
        &mut world,
        &[
            FixtureObject::new("AmericaBarracks")
                .kind_of("STRUCTURE SELECTABLE")
                .health(1000.)
                .field("CommandSet = TrainSquad"),
            FixtureObject::new("Scout").kind_of("INFANTRY").health(50.),
            FixtureObject::new("Medic").kind_of("INFANTRY").health(50.),
            FixtureObject::new("AmericaInfantryRanger")
                .kind_of("INFANTRY")
                .health(50.),
        ],
        &[],
        "CommandButton TrainScout\n Command = UNIT_BUILD\n Object = Scout\nEnd\n\
         CommandButton TrainMedic\n Command = UNIT_BUILD\n Object = Medic\nEnd\n\
         CommandButton Halt\n Command = STOP\nEnd\n\
         CommandSet TrainSquad\n 1 = TrainScout\n 3 = TrainMedic\n 5 = TrainScout\nEnd\n\
         CommandSet NoTraining\n 1 = Halt\nEnd\n",
    );
    world.add_player(Player::new(0, Team::USA, "Local", true));
    let id = world
        .create_object_for_player("AmericaBarracks", 0, Vec3::ZERO)
        .unwrap();
    let barracks = world.host_object_mut(id).unwrap();
    barracks.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
    barracks.status.under_construction = false;
    world.get_player_mut(0).unwrap().selected_objects = vec![id];
    let active = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(active.commands.can_make_producer_id, Some(id.0));
    assert!(
        active
            .commands.can_make_cameos
            .iter()
            .map(|c| c.template_name.as_str())
            .eq(["Scout", "Medic"])
    );
    for c in &active.commands.can_make_cameos {
        assert_eq!(c.can_make, world.can_make_unit(id, &c.template_name));
    }

    world
        .host_object_mut(id)
        .unwrap()
        .set_command_set_override(Some("NoTraining".into()));
    let paused = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert!(paused.commands.can_make_cameos.is_empty());
    assert_eq!(active.commands.can_make_cameos.len(), 2);
}

#[test]
fn infantry_pose_storage_is_sparse_and_preserves_a_falling_soldier() {
    let mut world = GameLogic::new();
    let mut soldier = ThingTemplate::new("Rifleman");
    soldier.set_health(100.).add_kind_of(KindOf::Infantry);
    world.definitions.templates.insert(soldier.name.clone(), soldier);
    for n in 0..64 {
        world
            .create_object("Rifleman", Team::USA, Vec3::X * n as f32)
            .unwrap();
    }
    let standing = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(standing.objects.len(), 64);
    assert_eq!(standing.poses.object_poses.capacity(), 0);
    let id = standing.objects[17].id;
    let (soldier, partition) = world.host_object_and_partition_mut(id).unwrap();
    let pose = soldier.get_transform_matrix() * glam::Mat4::from_rotation_x(0.5);
    soldier.set_transform_matrix_with_partition_owner(pose, 1, &mut Default::default(), partition);
    let falling = PresentationFrame::try_publish_into(
        &mut world,
        0,
        None,
        false,
        Default::default(),
        Some(&standing),
    )
    .unwrap();
    assert_eq!(falling.poses.object_poses.len(), 1);
    assert_eq!(falling.poses.object_poses[&id].matrix(), pose);
    assert!(standing.poses.object_poses.is_empty());
}

#[test]
fn production_preview_skips_a_same_faction_rival_after_capture() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    world.add_player(Player::new(1, Team::USA, "Rival", false));
    let mut template = ThingTemplate::new("Builder");
    template.set_health(100.);
    template.add_kind_of(KindOf::Dozer).add_kind_of(KindOf::Vehicle);
    world.definitions.templates.insert("Builder".into(), template);
    let mine = world.create_object_for_player("Builder", 0, glam::Vec3::ZERO).unwrap();
    let rival = world.create_object_for_player("Builder", 1, glam::Vec3::X * 10.).unwrap();
    world.get_player_mut(0).unwrap().selected_objects = vec![rival, mine];
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(frame.commands.can_make_producer_id, Some(mine.0));
    world.host_object_mut(mine).unwrap().owner_player_id = Some(1);
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(frame.commands.can_make_producer_id, None);
    assert!(frame.commands.can_make_cameos.is_empty());
}

#[test]
fn construction_completion_refreshes_owned_control_bar_without_another_tick() {
    // DozerAIUpdate.cpp completion marks ControlBar dirty. Main supplies a fresh
    // immutable view of the completed owner at that same observation boundary.
    fn session() -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        let mut template = ThingTemplate::new("OwnedFactory");
        template
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0);
        template.power_plant.energy_production = Some(20);
        logic.definitions.templates.insert("OwnedFactory".into(), template);
        let id = logic
            .create_object_under_construction("OwnedFactory", Team::USA, Vec3::ZERO)
            .unwrap().expect("ObjectId");
        logic.host_object_mut(id).unwrap().status.selected = true;
        logic.get_player_mut(0).unwrap().selected_objects = vec![id];
        (logic, id)
    }
    let (mut a, id) = session();
    let (mut b, peer) = session();
    assert_eq!(id, peer);
    let before = PresentationFrame::try_build_from_logic(&mut a, 0).unwrap();
    assert_eq!(
        before.populate_command_set_strip()[0].command_name,
        "Command_CancelConstruction"
    );
    assert_eq!(before.local.power_produced, 0);
    let frame = a.timing.frame;
    let _ = a.notify_structure_construction_complete(id);
    assert_eq!(a.timing.frame, frame);
    let after = PresentationFrame::try_build_from_logic(&mut a, 0).unwrap();
    assert_eq!(after.local.power_produced, 20);
    assert!(
        !after
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .construction.under_construction
    );
    assert!(
        !after
            .populate_command_set_strip()
            .iter()
            .any(|button| button.command_name == "Command_CancelConstruction")
    );
    assert_eq!(
        before.populate_command_set_strip()[0].command_name,
        "Command_CancelConstruction"
    );
    let other = PresentationFrame::try_build_from_logic(&mut b, 0).unwrap();
    assert_eq!(other.local.power_produced, 0);
    assert_eq!(
        other.populate_command_set_strip()[0].command_name,
        "Command_CancelConstruction"
    );
}

#[test]
fn construction_completion_capture_does_not_consume_same_id_peer_output() {
    let mut owner = crate::game_logic::GameLogic::new();
    let mut peer = crate::game_logic::GameLogic::new();
    let id = crate::game_logic::ObjectId(42);
    owner.feedback.construction_events.record(id, "OwnerBarracks");
    peer.feedback.construction_events.record(id, "PeerBarracks");
    let owner_frame = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    assert!(owner_frame.events.iter().any(|event| matches!(event,
        PresentationEvent::ConstructionComplete { id: got, template } if *got == id && template == "OwnerBarracks")));
    assert!(!owner_frame.events.iter().any(|event| matches!(event,
        PresentationEvent::ConstructionComplete { template, .. } if template == "PeerBarracks")));
    assert!(peer.feedback.construction_events.has_pending(id));
    assert!(!owner.feedback.construction_events.has_pending(id));
    let peer_frame = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
    assert!(peer_frame.events.iter().any(|event| matches!(event,
        PresentationEvent::ConstructionComplete { id: got, template } if *got == id && template == "PeerBarracks")));
    assert!(!peer.feedback.construction_events.has_pending(id));
    let next_owner = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    assert!(
        !next_owner
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::ConstructionComplete { .. }))
    );
}

#[test]
fn construction_completion_output_is_not_replayed_after_snapshot_restore() {
    let mut source = crate::game_logic::GameLogic::new();
    source
        .feedback.construction_events
        .record(crate::game_logic::ObjectId(42), "CompletedBeforeSave");
    let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let mut restored = crate::game_logic::GameLogic::new();
    restored
        .feedback.construction_events
        .record(crate::game_logic::ObjectId(7), "PreviousMatch");
    crate::save_load::snapshot::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut restored, 0).unwrap();
    assert!(
        !frame
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::ConstructionComplete { .. }))
    );
    assert!(
        source
            .feedback.construction_events
            .has_pending(crate::game_logic::ObjectId(42))
    );
}
