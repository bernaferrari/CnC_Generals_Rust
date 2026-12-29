use super::*;

#[test]
fn motion_within_a_sight_cell_reuses_rays_but_climbing_and_changing_allies_restamp() {
    use generals_sim::shroud::{ShroudManager, SightingLayer};
    use glam::Vec3;

    let mut map = ShroudManager::new();
    map.init_shroud_grid_at_origin_with_cell_size([0., 0.], 100., 60., 10.).unwrap();
    map.sample_sight_terrain(|x, _| (if x < 40. { 0. } else { 24. }, false));
    let mut layer = SightingLayer::default();
    let id = ObjectId(1);
    let beyond = Vec3::new(55., 15., 24.);
    for x in 11..20 {
        restamp_host_partition_look(&mut layer, &mut map, id, Vec3::new(x as f32, 15., 0.), 70., 1, 1, 0);
    }
    assert_eq!(layer.get(&id).unwrap().center.x, 19.);
    assert!(map.snapshot_state().pending_undo_shroud_reveals.is_empty());
    assert!(!map.is_position_visible(0, &beyond));
    let high = Vec3::new(19., 15., 25.);
    restamp_host_partition_look(&mut layer, &mut map, id, high, 70., 1, 1, 0);
    assert!(map.is_position_visible(0, &beyond));
    restamp_host_partition_look(&mut layer, &mut map, id, high, 70., 2, 1, 0);
    assert!(map.is_position_visible(1, &beyond));
    map.process_pending_undo_shroud_reveals(2);
    assert!(!map.is_position_visible(0, &beyond));
    assert!(!map.is_position_visible(0, &high), "no duplicate lookers remain");
    restamp_host_partition_look(&mut layer, &mut map, id, high, 10., 2, 1, 2);
    map.process_pending_undo_shroud_reveals(4);
    assert!(!map.is_position_visible(1, &beyond));
}

#[test]
fn crate_vision_uses_shroud_clearing_range_and_unlooks_on_move() {
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut tpl = ThingTemplate::new("VisionProbe");
    tpl.vision.sight_range = 100.0;
    tpl.vision.shroud_clearing_range = 240.0;
    logic.definitions.templates.insert("VisionProbe".into(), tpl);
    let id = logic
        .create_object_for_player("VisionProbe", 1, Vec3::new(10.0, 0.0, 20.0))
        .expect("spawn");

    {
        let shroud = logic.services.world_services.shroud();
        let mut mgr = shroud.lock().expect("shroud");
        mgr.init_shroud_grid(512.0, 512.0);
    }

    logic.update_main_crate_vision();
    let first = *logic.battle.vision.sightings.look.get(&id).expect("looker");
    assert!((first.range - 240.0).abs() < 0.01, "look radius {}", first.range);
    logic.update_main_crate_vision();
    assert_eq!(logic.battle.vision.sightings.look.len(), 1);

    logic.set_fixture_object_position(id, Vec3::new(80.0, 0.0, 90.0));
    logic.update_main_crate_vision();
    let moved = *logic.battle.vision.sightings.look.get(&id).expect("moved looker");
    assert!((moved.center.x - 80.0).abs() < 0.01);
    assert!((moved.center.y - 90.0).abs() < 0.01);
    assert!((moved.range - 240.0).abs() < 0.01);

    if let Some(obj) = logic.host_object_mut(id) {
        obj.active_body_ledger.health.current = 0.0;
    }
    logic.update_main_crate_vision();
    assert!(
        logic.battle.vision.sightings.look.get(&id).is_none(),
        "death must unlook"
    );
}

/// C++ PartitionManager.cpp:1582-1688 — object FOW is footprint COI mix.
#[test]
fn object_fow_uses_coi_mix_not_vision_range_circle() {
    use generals_sim::object::ObjectShroudStatus;
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::China, "China", false));

    let mut looker = ThingTemplate::new("Looker");
    looker.vision.sight_range = 100.0;
    looker.vision.shroud_clearing_range = 80.0;
    logic.definitions.templates.insert("Looker".into(), looker);

    let mut scout = ThingTemplate::new("EnemyScout");
    scout.add_kind_of(KindOf::Infantry).set_health(80.0);
    logic.definitions.templates.insert("EnemyScout".into(), scout);

    let mut bunker = ThingTemplate::new("EnemyBunker");
    bunker
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Immobile)
        .set_health(400.0);
    bunker.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Box,
        is_small: false,
        height: 20.0,
        major_radius: 20.0,
        minor_radius: 20.0,
        authored: true,
    };
    logic.definitions.templates.insert("EnemyBunker".into(), bunker);

    {
        let shroud = logic.services.world_services.shroud();
        let mut mgr = shroud.lock().expect("shroud");
        mgr.init_shroud_grid(512.0, 512.0);
    }

    let _looker_id = logic
        .create_object_for_player("Looker", 1, Vec3::new(100.0, 0.0, 100.0))
        .expect("looker");
    let near_id = logic
        .create_object_for_player("EnemyScout", 2, Vec3::new(110.0, 0.0, 100.0))
        .expect("near");
    let far_id = logic
        .create_object_for_player("EnemyScout", 2, Vec3::new(400.0, 0.0, 100.0))
        .expect("far");
    let bunker_id = logic
        .create_object_for_player("EnemyBunker", 2, Vec3::new(110.0, 0.0, 110.0))
        .expect("bunker");

    logic.update_main_crate_vision();
    {
        let shroud = logic.services.world_services.shroud();
        let mgr = shroud.lock().expect("shroud");
        assert_eq!(
            mgr.get_host_object_shroud_status(1, near_id.0),
            Some(ObjectShroudStatus::Clear),
            "enemy on revealed cells is CLEAR"
        );
        assert_eq!(
            mgr.get_host_object_shroud_status(1, far_id.0),
            Some(ObjectShroudStatus::Shrouded),
            "enemy on unrevealed cells is SHROUDED, not a VisionRange ghost"
        );
        assert_eq!(
            mgr.get_host_object_shroud_status(1, bunker_id.0),
            Some(ObjectShroudStatus::Clear)
        );
        assert!(mgr.host_object_ever_seen(1, bunker_id.0));
    }

    logic.set_fixture_object_position(_looker_id, Vec3::new(400.0, 0.0, 400.0));
    let moved_frame = logic.timing.frame;
    logic.update_main_crate_vision();
    // C++ PartitionManager.cpp:3971,4026-4037 queues the old reveal for
    // frame + UnlookPersistDuration and expires it strictly afterward.
    let persist = super::host_unlook_persist_frames();
    assert_eq!(persist, 150);
    for frame in [moved_frame, moved_frame.wrapping_add(persist)] {
        logic.timing.frame = frame;
        logic.update_main_crate_vision();
        let shroud = logic.services.world_services.shroud();
        let mgr = shroud.lock().expect("shroud");
        assert_eq!(
            mgr.get_host_object_shroud_status(1, near_id.0),
            Some(ObjectShroudStatus::Clear),
            "old reveal persists through its inclusive deadline"
        );
        assert_eq!(
            mgr.get_host_object_shroud_status(1, bunker_id.0),
            Some(ObjectShroudStatus::Clear)
        );
    }
    logic.timing.frame = moved_frame.wrapping_add(persist).wrapping_add(1);
    logic.update_main_crate_vision();
    {
        let shroud = logic.services.world_services.shroud();
        let mgr = shroud.lock().expect("shroud");
        assert_eq!(
            mgr.get_host_object_shroud_status(1, near_id.0),
            Some(ObjectShroudStatus::Shrouded),
            "mobile enemy in fog must not linger as a fog ghost"
        );
        assert_eq!(
            mgr.get_host_object_shroud_status(1, bunker_id.0),
            Some(ObjectShroudStatus::Fogged),
            "seen immobile enemy building stays FOGGED ghost"
        );
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn host_coi_visibility_and_unlook_expiry_are_instance_owned() {
    use generals_sim::object::ObjectShroudStatus;

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "host_coi_visibility_and_unlook_expiry_are_instance_owned",
        || {
            let world = |range| {
                let mut logic = GameLogic::new();
                logic.add_player(Player::new(1, Team::USA, "Viewer", true));
                logic.add_player(Player::new(2, Team::China, "Enemy", false));
                let mut looker = ThingTemplate::new("OwnedCoiLooker");
                looker.vision.shroud_clearing_range = range;
                logic.definitions.templates.insert(looker.name.clone(), looker);
                let mut enemy = ThingTemplate::new("OwnedCoiEnemy");
                enemy.add_kind_of(KindOf::Infantry);
                enemy.vision.shroud_clearing_range = 0.0;
                logic.definitions.templates.insert(enemy.name.clone(), enemy);
                logic
                    .services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .init_shroud_grid(512.0, 512.0);
                let looker_id = logic
                    .create_object_for_player("OwnedCoiLooker", 1, Vec3::new(120.0, 0.0, 120.0))
                    .unwrap();
                let enemy_id = logic
                    .create_object_for_player("OwnedCoiEnemy", 2, Vec3::new(130.0, 0.0, 120.0))
                    .unwrap();
                (logic, looker_id, enemy_id)
            };
            let status = |logic: &GameLogic, id: ObjectId| {
                logic
                    .services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .get_host_object_shroud_status(1, id.0)
            };
            let (mut a, a_looker, a_enemy) = world(80.0);
            let (mut b, b_looker, b_enemy) = world(0.0);
            assert_eq!((a_looker, a_enemy), (b_looker, b_enemy));

            // Neither stamping nor footprint sampling may touch the
            // reference runtime's process partition. The exact child
            // watchdog bounds the OLD route's recursive-lock failure.
            let foreign_partition =
                gamelogic::object::collide::partition_manager::world_partition_manager();
            let _foreign_partition = foreign_partition.write().unwrap();
            a.update_main_crate_vision();
            b.update_main_crate_vision();
            assert_eq!(status(&a, a_enemy), Some(ObjectShroudStatus::Clear));
            assert_eq!(status(&b, b_enemy), Some(ObjectShroudStatus::Shrouded));

            a.set_fixture_object_position(a_looker, Vec3::new(400.0, 0.0, 400.0));
            a.update_main_crate_vision();
            let pending = a.services.world_services.shroud().lock().unwrap().snapshot_state();
            assert_eq!(pending.pending_undo_shroud_reveals.len(), 1);
            assert_eq!(pending.pending_undo_shroud_reveals[0].expiration_frame, 150);
            b.timing.frame = 200;
            b.update_main_crate_vision();
            assert_eq!(status(&b, b_enemy), Some(ObjectShroudStatus::Shrouded));
            assert_eq!(
                a.services.world_services.shroud().lock().unwrap().snapshot_state(),
                pending,
                "B's frame cannot expire A's reveal"
            );

            // C++ PartitionManager.cpp:3971 expires only after deadline.
            a.timing.frame = 150;
            a.update_main_crate_vision();
            assert_eq!(status(&a, a_enemy), Some(ObjectShroudStatus::Clear));
            drop(_foreign_partition);
            b.reset();
            drop(b);
            assert_eq!(
                a.services.world_services.shroud().lock().unwrap().snapshot_state(),
                pending,
                "foreign reset/destruction cannot alter A's counters or queue"
            );
            a.timing.frame = 151;
            a.update_main_crate_vision();
            assert_eq!(status(&a, a_enemy), Some(ObjectShroudStatus::Shrouded));
            assert!(
                a.services.world_services
                    .shroud()
                    .lock()
                    .unwrap()
                    .snapshot_state()
                    .pending_undo_shroud_reveals
                    .is_empty()
            );
        },
    );
}

/// Object FOW mix reads leftover DiscreteCircle looker cells,
/// not world_partition_manager()'s square `±ceil(r/40)` + world `r²` reject.
#[test]
fn object_fow_mix_reads_discrete_circle_not_square() {
    use generals_sim::object::ObjectShroudStatus;
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    logic.add_player(Player::new(2, Team::China, "China", false));

    let mut looker = ThingTemplate::new("CircleLooker");
    looker.vision.sight_range = 100.0;
    looker.vision.shroud_clearing_range = 240.0;
    logic.definitions.templates.insert("CircleLooker".into(), looker);

    let mut scout = ThingTemplate::new("RimScout");
    scout.add_kind_of(KindOf::Infantry).set_health(80.0);
    scout.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Sphere,
        is_small: true,
        height: 2.0,
        major_radius: 1.0,
        minor_radius: 1.0,
        authored: true,
    };
    logic.definitions.templates.insert("RimScout".into(), scout);

    {
        let shroud = logic.services.world_services.shroud();
        let mut mgr = shroud.lock().expect("shroud");
        mgr.init_shroud_grid(512.0, 512.0);
    }

    let _looker_id = logic
        .create_object_for_player("CircleLooker", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("looker");
    // Cell (5, 3): DiscreteCircle radius 6 includes the y=3 span x=±5.
    // Square world r² from (0,0) with r=240 excludes cell-center (220,140).
    let rim_id = logic
        .create_object_for_player("RimScout", 2, Vec3::new(210.0, 0.0, 130.0))
        .expect("rim");

    logic.update_main_crate_vision();
    {
        let shroud = logic.services.world_services.shroud();
        let mgr = shroud.lock().expect("shroud");
        assert_eq!(
            mgr.get_host_object_shroud_status(1, rim_id.0),
            Some(ObjectShroudStatus::Clear),
            "rim cell on leftover DiscreteCircle must be CLEAR, not square-disk SHROUDED"
        );
    }
}

#[test]
fn looker_mask_uses_player_relationship_and_unlook_persist_150() {
    use game_engine::common::game_common::Relationship;
    use glam::Vec3;

    assert_eq!(super::host_unlook_persist_frames(), 150);

    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.alliance_team = 7;
    let mut china = Player::new(1, Team::China, "China", false);
    china.alliance_team = 7;
    logic.add_player(usa);
    logic.add_player(china);

    let mut tpl = ThingTemplate::new("AllyLooker");
    tpl.vision.sight_range = 50.0;
    tpl.vision.shroud_clearing_range = 80.0;
    logic.definitions.templates.insert("AllyLooker".into(), tpl);

    {
        let shroud = logic.services.world_services.shroud();
        let mut mgr = shroud.lock().expect("shroud");
        mgr.init_shroud_grid(512.0, 512.0);
    }

    let id = logic
        .create_object_for_player("AllyLooker", 0, Vec3::new(10.0, 0.0, 10.0))
        .expect("spawn");
    logic.update_main_crate_vision();
    let look = *logic.battle.vision.sightings.look.get(&id).expect("looker");
    assert_ne!(look.mask & (1u32 << 0), 0, "owner bit");
    assert_ne!(
        look.mask & (1u32 << 1),
        0,
        "script/skirmish ally must share look"
    );

    logic
        .roster.players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(1, Relationship::Enemies);
    assert_eq!(logic.player_relationship(1, 0), Relationship::Allies);
    logic.update_main_crate_vision();
    assert_eq!(logic.battle.vision.sightings.look.get(&id).unwrap().mask, 1);
}

#[test]
fn transport_passengers_stop_looking() {
    use crate::game_logic::{ContainModuleKind, ContainModuleMetadata};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));

    let mut chinook = ThingTemplate::new("ChinookLook");
    chinook.vision.shroud_clearing_range = 200.0;
    chinook.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(8),
        ..ContainModuleMetadata::default()
    };
    logic.definitions.templates.insert("ChinookLook".into(), chinook);

    let mut ranger = ThingTemplate::new("RangerLook");
    ranger.vision.shroud_clearing_range = 150.0;
    logic.definitions.templates.insert("RangerLook".into(), ranger);

    {
        let shroud = logic.services.world_services.shroud();
        let mut mgr = shroud.lock().expect("shroud");
        mgr.init_shroud_grid(512.0, 512.0);
    }

    let bird = logic
        .create_object_for_player("ChinookLook", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("chinook");
    let rider = logic
        .create_object_for_player("RangerLook", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("ranger");
    logic.set_fixture_object_contained_by(rider, Some(bird));
    logic.update_main_crate_vision();
    assert!(
        logic.battle.vision.sightings.look.get(&bird).is_some(),
        "container still looks"
    );
    assert!(
        logic.battle.vision.sightings.look.get(&rider).is_none(),
        "transport passenger must not look"
    );
}

#[test]
fn shroud_reveal_to_all_range_looks_for_enemies() {
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::China, "China", false));

    let mut tpl = ThingTemplate::new("StratCenter");
    tpl.vision.shroud_clearing_range = 200.0;
    tpl.vision.shroud_reveal_to_all_range = 50.0;
    logic.definitions.templates.insert("StratCenter".into(), tpl);

    {
        let shroud = logic.services.world_services.shroud();
        let mut mgr = shroud.lock().expect("shroud");
        mgr.init_shroud_grid(512.0, 512.0);
    }

    let id = logic
        .create_object_for_player("StratCenter", 0, Vec3::new(20.0, 0.0, 20.0))
        .expect("center");
    logic.update_main_crate_vision();
    let reveal = *logic.battle.vision.sightings.reveal_all.get(&id).expect("reveal-all");
    assert!((reveal.range - 50.0).abs() < 0.01);
    assert_ne!(reveal.mask & (1u32 << 1), 0, "enemy bit in reveal-all mask");
    assert_eq!(reveal.mask & (1u32 << 0), 0, "owner is not enemies/neutral");

    if let Some(obj) = logic.host_object_mut(id) {
        obj.status.stealthed = true;
        obj.status.detected = false;
        obj.status.disguised = false;
    }
    logic.update_main_crate_vision();
    assert!(
        logic.battle.vision.sightings.reveal_all.get(&id).is_none(),
        "stealthed-not-detected skips reveal-to-all"
    );
}

/// C++ Object.cpp:4961-4962 — vision-spied units look for the spy.
#[test]
fn crate_vision_spied_mask_makes_moving_looker() {
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::China, "China", false));

    let mut tpl = ThingTemplate::new("SpiedScout");
    tpl.vision.sight_range = 50.0;
    tpl.vision.shroud_clearing_range = 80.0;
    logic.definitions.templates.insert("SpiedScout".into(), tpl);

    {
        let shroud = logic.services.world_services.shroud();
        let mut mgr = shroud.lock().expect("shroud");
        mgr.init_shroud_grid(512.0, 512.0);
    }

    let id = logic
        .create_object_for_player("SpiedScout", 1, Vec3::new(10.0, 0.0, 20.0))
        .expect("spawn");
    if let Some((obj, partition)) = logic.host_object_and_partition_mut(id) {
        obj.set_vision_spied_by_player_with_partition_owner(0, true, partition);
    }
    logic.update_main_crate_vision();
    let look = *logic.battle.vision.sightings.look.get(&id).expect("looker");
    assert_ne!(look.mask & (1u32 << 1), 0, "owner still looks for self");
    assert_ne!(
        look.mask & (1u32 << 0),
        0,
        "vision_spied_mask must OR the spy into looking_mask"
    );
    assert!((look.range - 80.0).abs() < 0.01);

    logic.set_fixture_object_position(id, Vec3::new(90.0, 0.0, 110.0));
    logic.update_main_crate_vision();
    let moved = *logic.battle.vision.sightings.look.get(&id).expect("moved looker");
    assert!((moved.center.x - 90.0).abs() < 0.01);
    assert!((moved.center.y - 110.0).abs() < 0.01);
    assert_ne!(moved.mask & (1u32 << 0), 0, "spy look follows the unit");
}

/// C++ Object.cpp:5128-5140 — UC look is bounding-circle, not stored range.
#[test]
fn crate_vision_under_construction_uses_bounding_circle() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));

    let mut tpl = ThingTemplate::new("WarFactoryPad");
    tpl.vision.sight_range = 100.0;
    tpl.vision.shroud_clearing_range = 240.0;
    tpl.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 20.0,
        major_radius: 10.0,
        minor_radius: 10.0,
        authored: true,
    };
    logic.definitions.templates.insert("WarFactoryPad".into(), tpl);

    {
        let shroud = logic.services.world_services.shroud();
        let mut mgr = shroud.lock().expect("shroud");
        mgr.init_shroud_grid(512.0, 512.0);
    }

    let id = logic
        .create_object_for_player("WarFactoryPad", 1, Vec3::new(40.0, 0.0, 40.0))
        .expect("spawn");
    let expected_circle = (10.0_f32 * 10.0 + 10.0 * 10.0).sqrt();
    if let Some(obj) = logic.host_object_mut(id) {
        obj.status.under_construction = true;
        obj.sensors.vision.shroud_clearing_range = 240.0;
    }
    logic.update_main_crate_vision();
    let uc = *logic.battle.vision.sightings.look.get(&id).expect("uc looker");
    assert!(
        (uc.range - expected_circle).abs() < 0.01,
        "UC look must be bounding circle {}, got {}",
        expected_circle,
        uc.range
    );

    if let Some(obj) = logic.host_object_mut(id) {
        obj.status.under_construction = false;
    }
    logic.update_main_crate_vision();
    let done = *logic.battle.vision.sightings.look.get(&id).expect("complete looker");
    assert!(
        (done.range - 240.0).abs() < 0.01,
        "completed look uses stored ShroudClearingRange, got {}",
        done.range
    );
}

/// C++ Object.cpp:5045-5080 — live look applies Object::shroud cover.
#[test]
fn crate_vision_applies_object_shroud_cover_to_non_allies() {
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::China, "China", false));
    let mut ally = Player::new(2, Team::GLA, "GLA", false);
    ally.alliance_team = 0;
    if let Some(usa) = logic.roster.players.get_mut(&0) {
        usa.alliance_team = 0;
    }
    logic.add_player(ally);

    let mut tpl = ThingTemplate::new("CoverVan");
    tpl.vision.sight_range = 50.0;
    tpl.vision.shroud_clearing_range = 80.0;
    logic.definitions.templates.insert("CoverVan".into(), tpl);

    {
        let shroud = logic.services.world_services.shroud();
        let mut mgr = shroud.lock().expect("shroud");
        mgr.init_shroud_grid(512.0, 512.0);
    }

    let id = logic
        .create_object_for_player("CoverVan", 0, Vec3::new(30.0, 0.0, 40.0))
        .expect("spawn");
    logic.update_main_crate_vision();
    assert!(
        logic.battle.vision.sightings.cover.get(&id).is_none(),
        "default ShroudRange 0 must not cover"
    );

    assert!(logic.apply_active_shroud_upgrade(id, 175.0));
    let cover = *logic
        .battle.vision.sightings.cover
        .get(&id)
        .expect("upgrade must restamp cover immediately");
    assert!((cover.center.x - 30.0).abs() < 0.01);
    assert!((cover.center.y - 40.0).abs() < 0.01);
    assert!((cover.range - 175.0).abs() < 0.01);
    assert_eq!(cover.mask & (1u32 << 0), 0, "owner is Allies, not covered");
    assert_ne!(cover.mask & (1u32 << 1), 0, "enemy must be in shrouding mask");
    assert_eq!(
        cover.mask & (1u32 << 2),
        0,
        "script/skirmish ally must see through"
    );

    logic.set_fixture_object_position(id, Vec3::new(90.0, 0.0, 110.0));
    logic.update_main_crate_vision();
    let moved = *logic.battle.vision.sightings.cover.get(&id).expect("moved cover");
    assert!((moved.center.x - 90.0).abs() < 0.01);
    assert!((moved.center.y - 110.0).abs() < 0.01);
    assert!((moved.range - 175.0).abs() < 0.01);
    assert_ne!(moved.mask & (1u32 << 1), 0);

    if let Some(obj) = logic.host_object_mut(id) {
        obj.status.under_construction = true;
    }
    logic.update_main_crate_vision();
    assert!(
        logic.battle.vision.sightings.cover.get(&id).is_none(),
        "UNDER_CONSTRUCTION must unshroud"
    );

    if let Some(obj) = logic.host_object_mut(id) {
        obj.status.under_construction = false;
    }
    logic.update_main_crate_vision();
    assert!(logic.battle.vision.sightings.cover.get(&id).is_some());

    if let Some(obj) = logic.host_object_mut(id) {
        obj.active_body_ledger.health.current = 0.0;
    }
    logic.update_main_crate_vision();
    assert!(
        logic.battle.vision.sightings.cover.get(&id).is_none(),
        "death must unshroud"
    );
}

#[test]
fn one_scout_only_refreshes_targets_in_changed_cells() {
    use generals_sim::object::ObjectShroudStatus;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "Viewer", true));
    logic.add_player(Player::new(2, Team::China, "Enemy", false));
    let mut scout = ThingTemplate::new("Scout");
    scout.vision.shroud_clearing_range = 45.;
    logic.definitions.templates.insert(scout.name.clone(), scout);
    let mut enemy = ThingTemplate::new("Guard");
    enemy.add_kind_of(KindOf::Infantry).set_health(100.);
    enemy.vision.shroud_clearing_range = 0.;
    logic.definitions.templates.insert(enemy.name.clone(), enemy);
    let shroud = std::sync::Arc::clone(logic.services.world_services.shroud());
    {
        let mut map = shroud.lock().unwrap();
        map.init_shroud_grid(2048., 2048.);
        logic.partition_manager.configure_grid_from_shroud(&map);
    }
    let start = Vec3::new(120., 0., 120.);
    let end = Vec3::new(620., 0., 120.);
    let id = logic.create_object_for_player("Scout", 1, start).unwrap();
    let near = logic.create_object_for_player("Guard", 2, end).unwrap();
    for i in 0..100 {
        let at = Vec3::new(
            100. + (i % 10) as f32 * 70.,
            0.,
            900. + (i / 10) as f32 * 70.,
        );
        logic.create_object_for_player("Guard", 2, at).unwrap();
    }
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_main_crate_vision();
    let status = || {
        shroud
            .lock()
            .unwrap()
            .get_host_object_shroud_status(1, near.0)
    };
    assert_eq!(status(), Some(ObjectShroudStatus::Shrouded));
    logic.objects.settle(|o| o.id != id);
    logic.set_fixture_object_position(id, end);
    logic.update_main_crate_vision();
    assert_eq!(status(), Some(ObjectShroudStatus::Clear));
    assert_eq!(logic.vision_targets_visited(), 2);
    logic.update_main_crate_vision();
    assert_eq!(logic.vision_targets_visited(), 0);
    let local = logic.continuation_crc();
    logic.battle.vision.vision_pass_cache.clear();
    logic.update_main_crate_vision();
    assert_eq!(logic.vision_targets_visited(), 102);
    assert_eq!(status(), Some(ObjectShroudStatus::Clear));
    assert_eq!(logic.continuation_crc(), local);
}
