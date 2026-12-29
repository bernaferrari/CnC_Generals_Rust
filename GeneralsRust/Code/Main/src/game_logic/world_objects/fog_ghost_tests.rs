//! C++ PartitionData fog transitions through real Main actors, owned shroud
//! cells, native W3D capture, and the receiving session's ghost manager.
use super::super::*;
use super::fog_ghosts::CommittedHostGhostDraw;
use crate::assets::{AuthoredDrawPrimaryTurret, W3DMesh, W3DModel};
use generals_sim::object::ObjectShroudStatus;
use glam::Vec3 as Coord3D;
use glam::{Mat4, Vec3};

const PARENT: ObjectId = ObjectId(42);
fn world() -> GameLogic {
    building_world(Team::China)
}

fn building_world(team: Team) -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "Viewer", true));
    world.add_player(Player::new(2, Team::China, "Enemy", false));
    let mut template = ThingTemplate::new("FogBuilding");
    template.add_kind_of(KindOf::Immobile).set_health(100.0);
    if team == Team::Neutral {
        template.add_kind_of(KindOf::Structure);
    }
    world
        .definitions.templates
        .insert(template.name.clone(), template.clone());
    let mut object = Object::new(template, PARENT, team);
    object.owner_player_id = (team != Team::Neutral).then_some(2);
    object.set_position(Vec3::new(80.0, 3.0, 80.0));
    object.sensors.vision.shroud_clearing_range = 0.0;
    world.add_object(object);
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .init_shroud_grid(240.0, 240.0);
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    world
}
fn native_draw(world: &GameLogic, name: &str, generation: u64) -> CommittedHostGhostDraw {
    let object = &world.objects[&PARENT];
    let mut model = W3DModel::new(name.into());
    model.meshes.push(W3DMesh::new(name.into()));
    let render_object = model
        .capture_native_ghost_render_object(
            Mat4::from_translation(object.get_position()),
            1.75,
            0xff12_3456,
            None,
            0.0,
            &AuthoredDrawPrimaryTurret::default(),
            0.0,
            0.0,
            (0.0, 0.0),
            &[],
            &[],
            false,
        )
        .expect("real standalone native Mesh pose");
    CommittedHostGhostDraw {
        identity: world.live_draw_playback_identity(object),
        generation,
        render_objects: vec![render_object],
    }
}
fn reveal(world: &mut GameLogic) {
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .do_shroud_reveal(&Coord3D::new(80.0, 80.0, 3.0), 80.0, 1 << 1);
    world.update_main_crate_vision();
    assert_eq!(status(world), Some(ObjectShroudStatus::Clear));
}
fn fog(world: &mut GameLogic) {
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .undo_shroud_reveal(&Coord3D::new(80.0, 80.0, 3.0), 80.0, 1 << 1);
    world.update_main_crate_vision();
    assert_eq!(status(world), Some(ObjectShroudStatus::Fogged));
}
fn status(world: &GameLogic) -> Option<ObjectShroudStatus> {
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .get_host_object_shroud_status(1, PARENT.0)
}
fn captured_name(world: &GameLogic) -> &str {
    &world.fog_ghost_scene().used()[0].snapshots(1)[0]
        .render_object
        .name
}

#[test]
fn native_fog_capture_and_reveal_follow_actual_cells_without_rewriting_fog_memory() {
    let mut world = world();
    let live_shape = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: true,
        major_radius: 12.0,
        minor_radius: 8.0,
        ..Default::default()
    };
    world.set_fixture_object_geometry(PARENT, live_shape.to_host_geometry());
    world.set_fixture_object_orientation(PARENT, 0.75);
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    reveal(&mut world);
    world.admit_host_ghost_draws(vec![native_draw(&world, "BuildingBeforeFog", 7)]);
    fog(&mut world);
    let ghost = &world.fog_ghost_scene().used()[0];
    assert_eq!(
        ghost.previous_shroudedness(1),
        Some(3),
        "C++ Fogged ordinal, not PartialClear"
    );
    assert_eq!(ghost.parent_object_id(), Some(42));
    let geometry = ghost.parent_geometry().unwrap();
    assert_eq!(geometry.position, [80.0, 80.0, 3.0]);
    assert_eq!(geometry.angle, 0.75);
    assert_eq!(geometry.geometry_type, HostGeometryType::Box as u32);
    assert!(geometry.is_small);
    assert_eq!((geometry.major_radius, geometry.minor_radius), (12.0, 8.0));
    assert_eq!(captured_name(&world), "BuildingBeforeFog");
    assert_eq!(ghost.snapshots(1)[0].render_object.scale, 1.0);
    assert_eq!(ghost.snapshots(1)[0].render_object.geometry_scale, 1.75);
    assert_eq!(ghost.snapshots(1)[0].render_object.color, 0xff12_3456);
    world.admit_host_ghost_draws(vec![native_draw(&world, "UnobservedDamageModel", 8)]);
    world.update_main_crate_vision();
    assert_eq!(
        captured_name(&world),
        "BuildingBeforeFog",
        "C++ snapshots only on entering fog"
    );
    reveal(&mut world);
    assert!(!world.fog_ghost_scene().used()[0].has_snapshot(1));
    assert!(!world.fog_ghost_scene().used()[0].parent_fully_obscured());
}

#[test]
fn native_fog_respects_drawable_visibility_when_entering_fog() {
    let mut world = world();
    reveal(&mut world);
    world.admit_host_ghost_draws(vec![native_draw(&world, "HiddenBuilding", 1)]);
    world.objects.get_mut(&PARENT).unwrap().set_drawable_hidden(true);
    fog(&mut world);
    assert!(!world.fog_ghost_scene().used()[0].has_snapshot(1));

    reveal(&mut world);
    world.objects.get_mut(&PARENT).unwrap().set_drawable_hidden(false);
    world.admit_host_ghost_draws(vec![native_draw(&world, "VisibleBuilding", 2)]);
    fog(&mut world);
    assert_eq!(captured_name(&world), "VisibleBuilding");
}

#[test]
fn geometry_registration_orphans_the_existing_fog_and_rejects_stale_contacts() {
    let mut owner = world();
    let mut peer = world();
    for (world, asset) in [(&mut owner, "OriginalShape"), (&mut peer, "PeerShape")] {
        reveal(world);
        world.admit_host_ghost_draws(vec![native_draw(world, asset, 1)]);
        fog(world);
    }
    let old_ghost = owner.fog_ghost_scene().used()[0].scene_id();
    let old_contact = owner
        .partition_manager
        .receiving_contact_object(&owner.objects[&PARENT])
        .unwrap();
    let geometry = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        major_radius: 40.0,
        minor_radius: 10.0,
        ..Default::default()
    };
    owner.set_fixture_object_geometry(PARENT, geometry.to_host_geometry());
    let [linked, orphan] = owner.fog_ghost_scene().used() else {
        panic!("full geometry changes replace PartitionData and preserve the old fog snapshot");
    };
    assert_eq!(linked.parent_object_id(), Some(PARENT.0));
    assert!(!linked.has_snapshot(1));
    assert_eq!(orphan.scene_id(), old_ghost);
    assert_eq!(orphan.parent_object_id(), None);
    assert_eq!(orphan.snapshots(1)[0].render_object.name, "OriginalShape");
    assert!(!owner.partition_manager.ghost_partition_cells(old_ghost).unwrap().is_empty());
    assert!(!owner.partition_manager.contact_object_is_current(&old_contact, &owner.objects[&PARENT]));
    assert!(!owner.partition_manager.neighbor_object_ids(80.0, 80.0).contains(&PARENT.0));
    owner.update_owned_partition_with_effects(&mut Default::default()).unwrap();

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let mut receiving = GameLogic::new();
    receiving.definitions.templates = owner.definitions.templates.clone();
    receiving.add_player(Player::new(1, Team::USA, "Viewer", true));
    receiving.add_player(Player::new(2, Team::China, "Enemy", false));
    builder.restore_from_snapshot(&snapshot, &mut receiving).unwrap();
    let scene = receiving.fog_ghost_scene().used();
    assert_eq!(scene.len(), 2);
    let linked = scene.iter().find(|ghost| ghost.parent_object_id().is_some()).unwrap();
    let orphan = scene.iter().find(|ghost| ghost.parent_object_id().is_none()).unwrap();
    assert_eq!(linked.parent_object_id(), Some(PARENT.0));
    assert!(!linked.has_snapshot(1));
    assert_eq!(orphan.parent_object_id(), None);
    assert_eq!(orphan.snapshots(1)[0].render_object.name, "OriginalShape");
    assert!(!receiving.partition_manager.ghost_partition_cells(orphan.scene_id()).unwrap().is_empty());
    assert_eq!(captured_name(&peer), "PeerShape");
    assert_eq!(peer.fog_ghost_scene().used()[0].parent_object_id(), Some(PARENT.0));
}

#[test]
fn enclosing_a_fogged_actor_releases_its_live_partition_but_keeps_the_old_scene() {
    let mut world = world();
    world.roster.players.get_mut(&1).unwrap().set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    let carrier = ObjectId(43);
    world.add_object(Object::new(ThingTemplate::new("Carrier"), carrier, Team::China));
    reveal(&mut world);
    world.admit_host_ghost_draws(vec![native_draw(&world, "BeforeEnclosure", 1)]);
    fog(&mut world);
    let old_ghost = world.fog_ghost_scene().used()[0].scene_id();
    GameLogic::set_owned_containment_in_parts(
        &mut world.objects,
        &mut world.partition_manager,
        &mut world.roster.ai_groups,
        &mut world.pathfinding_system,
        PARENT,
        Some(carrier),
        true,
    );
    assert!(!world.partition_manager.is_registered(PARENT.0));
    assert!(!world.partition_manager.neighbor_object_ids(80.0, 80.0).contains(&PARENT.0));
    assert!(world.objects[&PARENT].drawable_is_effectively_hidden());
    assert_eq!(world.fog_ghost_scene().used()[0].parent_object_id(), None);
    assert_eq!(captured_name(&world), "BeforeEnclosure");
    world.update_main_crate_vision();
    GameLogic::set_owned_containment_in_parts(
        &mut world.objects,
        &mut world.partition_manager,
        &mut world.roster.ai_groups,
        &mut world.pathfinding_system,
        PARENT,
        None,
        true,
    );
    world.update_main_crate_vision();
    assert_eq!(status(&world), Some(ObjectShroudStatus::Shrouded));
    assert!(world.partition_manager.is_registered(PARENT.0));
    assert!(!world.objects[&PARENT].drawable_is_effectively_hidden());
    let [linked, orphan] = world.fog_ghost_scene().used() else {
        panic!("leaving containment creates a fresh live partition");
    };
    assert_eq!(linked.parent_object_id(), Some(PARENT.0));
    assert!(!linked.has_snapshot(1));
    assert_eq!(orphan.scene_id(), old_ghost);
    assert_eq!(orphan.parent_object_id(), None);
    assert_eq!(orphan.snapshots(1)[0].render_object.name, "BeforeEnclosure");
    reveal(&mut world);
    world.update_orphaned_host_fog_ghosts().unwrap();
    assert_eq!(world.fog_ghost_scene().used_count(), 1);
}

#[test]
fn same_id_worlds_reject_foreign_native_captures_and_keep_reset_local() {
    let mut a = world();
    let mut b = world();
    reveal(&mut a);
    reveal(&mut b);
    let a_draw = native_draw(&a, "NativeA", 1);
    let b_draw = native_draw(&b, "NativeB", 1);
    a.admit_host_ghost_draws(vec![a_draw.clone(), b_draw.clone()]);
    b.admit_host_ghost_draws(vec![b_draw, a_draw]);
    fog(&mut a);
    fog(&mut b);
    assert_eq!(captured_name(&a), "NativeA");
    assert_eq!(captured_name(&b), "NativeB");
    let before_b = b.fog_ghost_scene().clone();
    a.clear_all_objects();
    assert_eq!(a.fog_ghost_scene().used()[0].parent_object_id(), None);
    assert_eq!(b.fog_ghost_scene(), &before_b);
    drop(a);
    assert_eq!(captured_name(&b), "NativeB");
}

#[test]
fn physical_parent_removal_preserves_orphan_until_its_original_location_is_revealed() {
    let mut world = world();
    reveal(&mut world);
    world.admit_host_ghost_draws(vec![native_draw(&world, "OrphanBuilding", 1)]);
    fog(&mut world);
    assert!(world
        .take_object_for_physical_retirement(PARENT, &mut Default::default())
        .unwrap()
        .is_some());
    let old_geometry = world.fog_ghost_scene().used()[0].parent_geometry();
    world.update_host_fog_ghosts().unwrap();
    assert_eq!(captured_name(&world), "OrphanBuilding");
    assert_eq!(world.fog_ghost_scene().used()[0].parent_object_id(), None);
    // Reusing ObjectID42 at a different position cannot move the partition ghost.
    let mut replacement = Object::new(ThingTemplate::new("Replacement"), PARENT, Team::China);
    replacement.set_position(Vec3::new(200.0, 0.0, 200.0));
    world.objects.insert(PARENT, replacement);
    world.update_host_fog_ghosts().unwrap();
    assert_eq!(world.fog_ghost_scene().used()[0].parent_geometry(), old_geometry);
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .do_shroud_reveal(&Coord3D::new(80.0, 80.0, 3.0), 80.0, 1 << 1);
    world.update_host_fog_ghosts().unwrap();
    assert_eq!(world.fog_ghost_scene().used_count(), 1, "vision does not unregister orphan PartitionData");
    world.update_orphaned_host_fog_ghosts().unwrap();
    assert_eq!(world.fog_ghost_scene().used_count(), 0);
}

#[test]
fn dirty_fog_orphan_refresh_uses_the_frozen_pose_after_object_id_reuse() {
    use crate::game_logic::game_logic::host_object_footprint;
    use crate::game_logic::partition_coi::cells_touched_for_footprint;

    let mut world = world();
    let shape = HostGeometryInfo {
        authored: true,
        is_small: true,
        major_radius: 8.0,
        minor_radius: 8.0,
        ..Default::default()
    };
    world.set_fixture_object_geometry(PARENT, shape.to_host_geometry());
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    let footprint = host_object_footprint(&world.objects[&PARENT]);
    let old_cells = cells_touched_for_footprint(80.0, 80.0, footprint);
    let frozen_cells = cells_touched_for_footprint(120.0, 80.0, footprint);
    assert_ne!(old_cells, frozen_cells);
    reveal(&mut world);
    world.set_fixture_object_position(PARENT, Vec3::new(120.0, 3.0, 80.0));
    world.admit_host_ghost_draws(vec![native_draw(&world, "FrozenAfterMove", 1)]);
    fog(&mut world);

    let ghost_id = world.fog_ghost_scene().used()[0].scene_id();
    assert!(world.take_object_for_physical_retirement(PARENT, &mut Default::default()).unwrap().is_some());
    assert_eq!(world.partition_manager.ghost_partition_cells(ghost_id), Some(old_cells.as_slice()));
    let mut replacement = Object::new(world.definitions.templates["FogBuilding"].clone(), PARENT, Team::China);
    replacement.owner_player_id = Some(2);
    replacement.set_position(Vec3::new(220.0, 0.0, 205.0));
    replacement.sensors.vision.shroud_clearing_range = 0.0;
    world.add_object(replacement);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let mut receiver = GameLogic::new();
    receiver.definitions.templates = world.definitions.templates.clone();
    receiver.add_player(Player::new(1, Team::USA, "Viewer", true));
    receiver.add_player(Player::new(2, Team::China, "Enemy", false));
    builder.restore_from_snapshot(&snapshot, &mut receiver).unwrap();
    let restored = receiver.fog_ghost_scene().used().iter()
        .find(|ghost| ghost.parent_object_id().is_none()).unwrap().scene_id();

    assert_eq!(world.update_owned_partition_with_effects(&mut Default::default()).unwrap(), 0);
    assert_eq!(world.partition_manager.ghost_partition_cells(ghost_id), Some(frozen_cells.as_slice()));
    receiver.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    assert_eq!(receiver.partition_manager.ghost_partition_cells(restored), Some(frozen_cells.as_slice()));
    assert!(!world.partition_manager.neighbor_object_ids(120.0, 80.0).contains(&PARENT.0));
    assert!(world.partition_manager.neighbor_object_ids(220.0, 205.0).contains(&PARENT.0));
}

#[test]
fn boundary_rebuilds_destroyed_fogged_object_coverage_in_each_world_and_save() {
    fn old_grid(world: &mut GameLogic) {
        world.admit_camera_application_movement(game_engine::common::ini::ini_game_data::CameraMovementRules {
            partition_cell_size: 40.0,
            ..Default::default()
        });
        let shroud = world.services.world_services.shroud().clone();
        let mut shroud = shroud.lock().unwrap();
        shroud.init_shroud_grid_at_origin_with_cell_size([-80.0, -80.0], 400.0, 400.0, 40.0).unwrap();
        world.partition_manager.configure_grid_from_shroud(&shroud);
        drop(shroud);
        let object = world.objects.get_mut(&PARENT).unwrap();
        world.partition_manager.attach_receiving_object(object);
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    }
    fn admit_boundary_map(world: &mut GameLogic) {
        let mut map = game_engine::map_data::MapData::new();
        map.width = 40;
        map.height = 40;
        map.heightmap = vec![0; 1600];
        map.boundaries = vec![
            glam::IVec2::new(40, 40),
            glam::IVec2::new(32, 32),
        ];
        world.services.world_services.terrain().write().unwrap().load_map_data(map);
    }
    fn boundary(world: &mut GameLogic) {
        admit_boundary_map(world);
        world.switch_owned_map_boundary(1, &mut Default::default()).unwrap();
        assert_eq!(world.services.world_services.shroud().lock().unwrap().grid_world_origin(), Some([0.0, 0.0]));
    }
    let mut a = world();
    let mut peer = world();
    for world in [&mut a, &mut peer] {
        old_grid(world);
        reveal(world);
        world.admit_host_ghost_draws(vec![native_draw(world, "BoundaryGhost", 1)]);
        fog(world);
        assert!(world.take_object_for_physical_retirement(PARENT, &mut Default::default()).unwrap().is_some());
        assert_eq!(world.fog_ghost_scene().used()[0].parent_object_id(), None);
    }
    let a_id = a.fog_ghost_scene().used()[0].scene_id();
    boundary(&mut a);
    assert_eq!(a.fog_ghost_scene().used()[0].scene_id(), a_id);
    assert_eq!(peer.services.world_services.shroud().lock().unwrap().grid_world_origin(), Some([-80.0, -80.0]));
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&a).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = a.definitions.templates.clone();
    restored.add_player(Player::new(1, Team::USA, "Viewer", true));
    restored.add_player(Player::new(2, Team::China, "Enemy", false));
    restored.admit_camera_application_movement(game_engine::common::ini::ini_game_data::CameraMovementRules {
        partition_cell_size: 40.0,
        ..Default::default()
    });
    admit_boundary_map(&mut restored);
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    for world in [&mut a, &mut restored] {
        {
            let mut shroud = world.services.world_services.shroud().lock().unwrap();
            // Keep the real footprint fogged; the old grid indices now point
            // at 160,160, which must not release the remembered building.
            shroud.reveal_map_for_player(1).unwrap();
            shroud.do_shroud_reveal(&Coord3D::new(160.0, 160.0, 3.0), 20.0, 1 << 1);
        }
        world.update_orphaned_host_fog_ghosts().unwrap();
        assert_eq!(captured_name(world), "BoundaryGhost");
        world.services.world_services.shroud().lock().unwrap()
            .do_shroud_reveal(&Coord3D::new(80.0, 80.0, 3.0), 20.0, 1 << 1);
        world.update_orphaned_host_fog_ghosts().unwrap();
        assert!(world.fog_ghost_scene().used().is_empty());
    }
    assert_eq!(captured_name(&peer), "BoundaryGhost");
}

#[test]
fn retired_fog_memory_and_reused_id_have_distinct_visibility_across_worlds_and_restore() {
    let mut a = world();
    let mut b = world();
    for world in [&mut a, &mut b] {
        world.roster.players.get_mut(&1).unwrap().set_map_relationship(
            2,
            game_engine::common::game_common::Relationship::Enemies,
        );
        assert_eq!(
            world.player_relationship(1, 2),
            game_engine::common::game_common::Relationship::Enemies
        );
    }
    reveal(&mut a);
    reveal(&mut b);
    a.admit_host_ghost_draws(vec![native_draw(&a, "OldA", 1)]);
    b.admit_host_ghost_draws(vec![native_draw(&b, "OldB", 1)]);
    fog(&mut a);
    fog(&mut b);

    assert!(a
        .take_object_for_physical_retirement(PARENT, &mut Default::default())
        .unwrap()
        .is_some());
    assert_eq!(status(&a), None);
    assert_eq!(a.fog_ghost_scene().used()[0].parent_object_id(), None);
    assert_eq!(captured_name(&a), "OldA");
    let mut replacement = Object::new(a.definitions.templates["FogBuilding"].clone(), PARENT, Team::China);
    replacement.owner_player_id = Some(2);
    replacement.set_position(Vec3::new(80.0, 3.0, 80.0));
    replacement.sensors.vision.shroud_clearing_range = 0.0;
    a.add_object(replacement);
    a.update_main_crate_vision();
    assert_eq!(status(&a), Some(ObjectShroudStatus::Shrouded));
    assert!(a.fog_ghost_scene().used().iter().any(|ghost| {
        ghost.parent_object_id().is_none()
            && ghost.snapshots(1).iter().any(|snapshot| snapshot.render_object.name == "OldA")
    }));
    assert!(a.fog_ghost_scene().used().iter().any(|ghost| {
        ghost.parent_object_id() == Some(PARENT.0) && !ghost.has_snapshot(1)
    }));
    assert_eq!(status(&b), Some(ObjectShroudStatus::Fogged));
    assert_eq!(captured_name(&b), "OldB");

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&a).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = a.definitions.templates.clone();
    restored.add_player(Player::new(1, Team::USA, "Viewer", true));
    restored.add_player(Player::new(2, Team::China, "Enemy", false));
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    assert_eq!(
        restored.player_relationship(1, 2),
        game_engine::common::game_common::Relationship::Enemies
    );
    assert!(b
        .take_object_for_physical_retirement(PARENT, &mut Default::default())
        .unwrap()
        .is_some());
    assert_eq!(captured_name(&b), "OldB");
    restored.update_main_crate_vision();
    assert_eq!(status(&restored), Some(ObjectShroudStatus::Shrouded));
    assert!(restored.fog_ghost_scene().used().iter().any(|ghost| {
        ghost.parent_object_id().is_none()
            && ghost.snapshots(1).iter().any(|snapshot| snapshot.render_object.name == "OldA")
    }));
    reveal(&mut restored);
    restored.update_orphaned_host_fog_ghosts().unwrap();
    assert!(!restored.fog_ghost_scene().used().iter().any(|ghost| {
        ghost.parent_object_id().is_none()
            && ghost.snapshots(1).iter().any(|snapshot| snapshot.render_object.name == "OldA")
    }));
    assert_eq!(status(&b), None);
    assert_eq!(captured_name(&b), "OldB");
    b.services.world_services.shroud().lock().unwrap()
        .do_shroud_reveal(&Coord3D::new(80.0, 80.0, 3.0), 80.0, 1 << 1);
    b.update_orphaned_host_fog_ghosts().unwrap();
    assert!(b.fog_ghost_scene().used().is_empty());
}

#[test]
fn restore_links_only_real_receiving_parents_and_retains_saved_fog_continuation() {
    let mut source = world();
    reveal(&mut source);
    source.admit_host_ghost_draws(vec![native_draw(&source, "SavedNative", 3)]);
    fog(&mut source);
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut receiver = GameLogic::new();
    // C++ load reconstructs actors from the same effective content catalog.
    receiver.definitions.templates = source.definitions.templates.clone();
    receiver.add_player(Player::new(1, Team::USA, "Viewer", true));
    receiver.add_player(Player::new(2, Team::China, "Enemy", false));
    builder
        .restore_from_snapshot(&snapshot, &mut receiver)
        .unwrap();
    assert_eq!(captured_name(&receiver), "SavedNative");
    assert_eq!(
        source.fog_ghost_scene().used()[0].snapshots(1)[0]
            .render_object
            .geometry_scale,
        1.75
    );
    assert_eq!(
        receiver.fog_ghost_scene().used()[0].snapshots(1)[0]
            .render_object
            .geometry_scale,
        1.0,
        "C++ clones reset wire ObjectScale, load recreates with that value"
    );
    assert_eq!(receiver.fog_ghost_scene().used()[0].parent_object_id(), Some(42));
    receiver.update_main_crate_vision();
    assert_eq!(captured_name(&receiver), "SavedNative");
    // No source-world identity or renderer observation survived the load.
    receiver.admit_host_ghost_draws(vec![native_draw(&source, "ForeignAfterLoad", 4)]);
    assert_eq!(captured_name(&receiver), "SavedNative");
    receiver.objects.remove(&PARENT);
    receiver.restore_host_fog_ghost_links().unwrap();
    assert_eq!(receiver.fog_ghost_scene().used()[0].parent_object_id(), None);
    assert_eq!(captured_name(&source), "SavedNative");
}

#[cfg(feature = "game_client")]
#[test]
fn native_frozen_scene_materializes_actual_asset_and_remains_immutable_after_reveal() {
    let mut world = world();
    reveal(&mut world);
    world.admit_host_ghost_draws(vec![native_draw(&world, "NativeMesh", 9)]);
    fog(&mut world);
    let frozen = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    let scene = frozen.scene.w3d_ghost_scene.as_ref().unwrap();
    assert_eq!(scene.hidden_parent_object_ids, vec![42]);
    let mut asset = W3DModel::new("NativeMesh".into());
    asset.meshes.push(W3DMesh::new("NativeMesh".into()));
    let asset = std::sync::Arc::new(asset);
    let materialized =
        crate::graphics::render_item::materialize_frozen_w3d_ghost_scene(scene, |name| {
            (name == "NativeMesh").then(|| asset.clone())
        })
        .unwrap();
    assert_eq!(materialized.items.len(), 1);
    assert_eq!(materialized.items[0].state.argb_color, 0xff12_3456);
    assert_eq!(materialized.items[0].state.object_scale, 1.0);
    assert_eq!(materialized.items[0].state.geometry_scale, 1.75);
    assert!(materialized.parent_suppression.suppresses(PARENT));
    reveal(&mut world);
    let next = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    assert!(next.scene.w3d_ghost_scene.as_ref().unwrap().snapshots.is_empty());
    assert_eq!(
        scene.snapshots.len(),
        1,
        "published fog memory is immutable"
    );
}

#[test]
fn cold_and_no_coi_states_keep_previous_fog_memory_until_actual_cells_are_shrouded() {
    let mut world = world();
    reveal(&mut world);
    world.admit_host_ghost_draws(vec![native_draw(&world, "RetainedOffMap", 1)]);
    fog(&mut world);
    let snapshot = world.fog_ghost_scene().used()[0].snapshots(1)[0].clone();
    world.set_fixture_object_position(PARENT, Vec3::new(1000.0, 0.0, 1000.0));
    world.update_main_crate_vision();
    assert_eq!(status(&world), Some(ObjectShroudStatus::Shrouded));
    assert_eq!(world.fog_ghost_scene().used()[0].previous_shroudedness(1), Some(3));
    assert_eq!(world.fog_ghost_scene().used()[0].snapshots(1)[0], snapshot);
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .reset_for_new_game();
    world.update_host_fog_ghosts().unwrap();
    assert_eq!(world.fog_ghost_scene().used()[0].previous_shroudedness(1), Some(3));
    assert_eq!(world.fog_ghost_scene().used()[0].snapshots(1)[0], snapshot);
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .init_shroud_grid(240.0, 240.0);
    world.set_fixture_object_position(PARENT, Vec3::new(80.0, 3.0, 80.0));
    world.update_main_crate_vision();
    assert_eq!(status(&world), Some(ObjectShroudStatus::Shrouded));
    assert!(!world.fog_ghost_scene().used()[0].has_snapshot(1));
    assert_eq!(world.fog_ghost_scene().used()[0].previous_shroudedness(1), Some(4));
}

#[cfg(feature = "game_client")]
#[test]
fn actual_host_local_player_selection_switches_only_its_owned_ghost_scene() {
    let mut world = world();
    let mut peer = self::world();
    assert_eq!(
        world.fog_ghost_scene().local_player_index(),
        0,
        "inert constructor default"
    );
    reveal(&mut world);
    reveal(&mut peer);
    assert_eq!(
        world.fog_ghost_scene().local_player_index(),
        1,
        "actual human local selection"
    );
    world.admit_host_ghost_draws(vec![native_draw(&world, "ViewerOneMemory", 1)]);
    peer.admit_host_ghost_draws(vec![native_draw(&peer, "PeerMemory", 1)]);
    fog(&mut world);
    fog(&mut peer);
    let frozen_one = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    let peer_before = peer.fog_ghost_scene().clone();
    assert!(world.select_local_player(Some(2)));
    world.update_main_crate_vision();
    assert_eq!(world.local_player_id(), Some(2));
    assert_eq!(world.fog_ghost_scene().local_player_index(), 2);
    let frozen_two = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 2).unwrap();
    assert!(
        frozen_two
            .scene.w3d_ghost_scene
            .as_ref()
            .unwrap()
            .snapshots
            .is_empty()
    );
    assert!(
        frozen_two
            .scene.w3d_ghost_scene
            .as_ref()
            .unwrap()
            .hidden_parent_object_ids
            .is_empty()
    );
    assert_eq!(
        frozen_one
            .scene.w3d_ghost_scene
            .as_ref()
            .unwrap()
            .hidden_parent_object_ids,
        vec![42]
    );
    assert_eq!(
        world.fog_ghost_scene().used()[0].snapshots(1)[0]
            .render_object
            .name,
        "ViewerOneMemory"
    );
    assert!(world.select_local_player(Some(1)));
    world.update_main_crate_vision();
    let returned = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    assert_eq!(
        returned.scene.w3d_ghost_scene.as_ref().unwrap().snapshots[0]
            .render_object
            .render_object
            .name,
        "ViewerOneMemory"
    );
    assert_eq!(peer.fog_ghost_scene(), &peer_before);
}

#[test]
fn authored_default_draw_exclusion_and_actual_admission_list_order_match_cpp() {
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            "Object NoMemory\n KindOf = IMMOBILE\n Draw = W3DDefaultDraw Tag\n End\nEnd\n",
            "ghost-owner.ini",
        )
        .unwrap();
    let definition = parser.get_definition("NoMemory").unwrap();
    let excluded = GameLogic::build_template_from_object_definition("NoMemory", definition, None);
    assert!(excluded.draw.default_draw_without_fog_memory);
    let mut world = GameLogic::new();
    world.add_object(Object::new(excluded, ObjectId(20), Team::Neutral));
    assert_eq!(world.fog_ghost_scene().used_count(), 0);
    let mut template = ThingTemplate::new("RealImmobile");
    template.add_kind_of(KindOf::Immobile);
    world.add_object(Object::new(template.clone(), ObjectId(99), Team::Neutral));
    world.add_object(Object::new(template, ObjectId(1), Team::Neutral));
    assert_eq!(
        world
            .fog_ghost_scene()
            .used()
            .iter()
            .map(|ghost| ghost.parent_object_id())
            .collect::<Vec<_>>(),
        vec![Some(1), Some(99)]
    );
    world.update_host_fog_ghosts().unwrap();
    assert_eq!(
        world
            .fog_ghost_scene()
            .used()
            .iter()
            .map(|ghost| ghost.parent_object_id())
            .collect::<Vec<_>>(),
        vec![Some(1), Some(99)],
        "C++ insertion order survives canonical roster reconciliation"
    );
}

#[test]
fn completed_empty_native_replacement_invalidates_the_old_capture() {
    let mut world = world();
    reveal(&mut world);
    world.admit_host_ghost_draws(vec![native_draw(&world, "PreviousActualModel", 1)]);
    // Model=None/suppression is an actual absent RenderObj, not permission
    // to clone the previous model under the unchanged actor identity.
    let suppressed = W3DModel::new("SuppressedModel".into());
    let actual = suppressed.capture_native_ghost_render_object(
        Mat4::IDENTITY,
        1.0,
        0,
        None,
        0.0,
        &AuthoredDrawPrimaryTurret::default(),
        0.0,
        0.0,
        (0.0, 0.0),
        &[],
        &[],
        false,
    );
    assert!(actual.is_none());
    let identity = world.live_draw_playback_identity(&world.objects[&PARENT]);
    world.admit_host_ghost_draws(vec![CommittedHostGhostDraw {
        identity,
        generation: 2,
        render_objects: actual.into_iter().collect(),
    }]);
    fog(&mut world);
    assert!(world.fog_ghost_scene().used()[0].snapshots(1).is_empty());
    assert_eq!(
        world.fog_ghost_scene().used()[0].previous_shroudedness(1),
        Some(ObjectShroudStatus::Clear as u8)
    );
}

#[cfg(feature = "game_client")]
#[test]
fn frozen_native_capture_sources_include_only_original_eligible_actors() {
    let mut world = world();
    world.add_object(Object::new(
        ThingTemplate::new("MobileActor"),
        ObjectId(99),
        Team::USA,
    ));
    let mut default_draw = ThingTemplate::new("DefaultDrawImmobile");
    default_draw.add_kind_of(KindOf::Immobile);
    default_draw.draw.default_draw_without_fog_memory = true;
    world.add_object(Object::new(default_draw, ObjectId(100), Team::USA));
    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    assert_eq!(frame.scene.native_ghost_scale_sources.len(), 1);
    assert_eq!(
        frame.scene.native_ghost_scale_sources[&PARENT].identity,
        world.live_draw_playback_identity(&world.objects[&PARENT])
    );
    assert!(!frame.scene.native_ghost_scale_sources.contains_key(&ObjectId(99)));
    assert!(
        !frame
            .scene.native_ghost_scale_sources
            .contains_key(&ObjectId(100))
    );
}

#[test]
fn enhanced_landmark_keeps_its_last_exterior_until_reveal() {
    let mut w = building_world(Team::Neutral);
    w.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    assert!(w.needs_landmark_capture(&w.objects[&PARENT]));
    w.services.world_services.shroud().lock().unwrap()
        .set_host_object_shroud_status(1, PARENT.0, ObjectShroudStatus::Shrouded);
    w.update_host_fog_ghosts_for_viewer(1).unwrap();
    w.admit_host_ghost_draws(vec![native_draw(&w, "VillageHouse", 11)]);
    w.update_host_fog_ghosts_for_viewer(1).unwrap();
    assert_eq!(captured_name(&w), "VillageHouse");
    assert_eq!(status(&w), Some(ObjectShroudStatus::Shrouded));
    w.objects.get_mut(&PARENT).unwrap().active_body_ledger.health.current = 20.;
    w.update_host_fog_ghosts_for_viewer(1).unwrap();
    assert_eq!(captured_name(&w), "VillageHouse");
    w.services.world_services.shroud().lock().unwrap()
        .set_host_object_shroud_status(1, PARENT.0, ObjectShroudStatus::Clear);
    w.update_host_fog_ghosts_for_viewer(1).unwrap();
    assert!(!w.fog_ghost_scene().used()[0].has_snapshot(1));
    assert!(!w.needs_landmark_capture(&w.objects[&PARENT]));
}
