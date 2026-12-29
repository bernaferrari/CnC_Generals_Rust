use super::*;

#[test]
fn receiving_frame_freezes_object_orders_body_and_containment() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::{KindOf, Team};
    use crate::game_logic::{
        Resources,
        buildings::{BuildingData, BuildingType, ProductionItem, ProductionKind},
        pathfinding::PathRoute,
    };
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = crate::skirmish_config::lobby_definition_tests::slot_world_with_objects(&[
        FixtureObject::new("OvlU")
            .kind_of("STRUCTURE SELECTABLE HARVESTER")
            .health(100.0),
        FixtureObject::new("FrameRider")
            .kind_of("INFANTRY")
            .health(40.0),
    ]);
    let cfg = golden_skirmish_config("FrameOrders");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("cfg");
    let id = logic
        .create_object("OvlU", Team::USA, glam::Vec3::new(2.0, 0.0, 2.0))
        .expect("id");
    let first_rider = logic
        .create_object("FrameRider", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let second_rider = logic
        .create_object("FrameRider", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let path = [glam::Vec3::new(2., 0., 4.), glam::Vec3::new(8., 1., 2.)];
    {
        use crate::game_logic::Weapon;
        let obj = logic.host_object_mut(id).expect("obj");
        obj.status.selected = true;
        obj.status.stealthed = true;
        obj.status.detected = false;
        obj.orders.command_set_override = Some("Command_FrameOrder".into());
        obj.sensors.detector.enabled = true;
        crate::fixture_content::arm_slot_with_stats(
            obj,
            0,
            Weapon {
                damage: 15.0,
                range: 120.0,
                min_range: 0.0,
                reload_time: 1.0,
                last_fire_time: 0.0,
                last_fire_frame: 0,
                ammo: None,
                clip_size: 0,
                clip_reload_time: 0.0,
                can_target_air: false,
                can_target_ground: true,
                projectile_speed: 0.0,
                pre_attack_delay: 0.0,
                splash_radius: 0.0,
                suspend_fx_frame: 0,
                reloading_clip: false,
                last_bonus_rof: 0.0,
                next_fire_frame: 0,
                reload_started_frame: 0,
                frame_clock_active: false,
                frame_clock_status: Default::default(),
            },
        );
        obj.targeting.force_attack = true;
        obj.display.appearance.show_health_bar = false;
        obj.movement.path = PathRoute::from_coords(path.to_vec());
        let mut building = BuildingData::new(BuildingType::Bunker);
        building
            .garrisoned_units
            .extend([second_rider, first_rider]);
        building.production_queue.push(ProductionItem {
            runtime_entry_identity: 1,
            template_name: "Upgrade_FrameOrder".into(),
            progress: 0.5,
            total_time: 2.0,
            construction_frames: 15,
            cost: Resources {
                supplies: 80,
                ..Default::default()
            },
            quantity_total: 1,
            quantity_produced: 0,
            kind: ProductionKind::Upgrade,
        });
        obj.work.building_data = Some(Box::new(building));
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.position, glam::Vec3::new(2.0, 0.0, 2.0));
    assert!(ro.selected);
    assert!(ro.stealth.stealthed && !ro.stealth.detected && ro.stealth.effectively_stealthed);
    assert_eq!(ro.commands.command_set_override, "Command_FrameOrder");
    assert!(ro.stealth.is_detector && ro.orders.force_attack);
    assert!(!ro.indicators.show_health_bar);
    assert!((ro.weapon.range - 120.0).abs() < 0.01);
    assert_eq!(
        *ro.kind_of,
        [KindOf::Structure, KindOf::Selectable, KindOf::Attackable, KindOf::Harvester]
    );
    assert_eq!(ro.path_waypoints.as_ref(), &path[..]);
    assert_eq!(ro.occupants.garrisoned_units, [second_rider, first_rider]);
    assert_eq!(ro.production.queue.len(), 1);
    assert_eq!(ro.production.queue[0].template_name, "Upgrade_FrameOrder");
    assert_eq!(ro.production.queue[0].progress_ratio, 0.25);
    assert!(ro.production.queue[0].is_upgrade);

    let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.objects, next.objects);
}

#[test]
fn receiving_roster_preserves_real_actor_ids_model_and_command_order() {
    use crate::game_logic::Object;
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("PublicationSource");
    template.set_health(100.0).set_model("publication_model");
    let first_id = ObjectId(42);
    logic.add_object(Object::new(template, first_id, Team::USA));
    logic
        .host_object_mut(first_id)
        .unwrap()
        .orders.command_set_override = Some("Command_Publication".into());
    let first = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

    let mut template = ThingTemplate::new("PublicationSecond");
    template.set_health(20.0).set_model("second_model");
    let second_id = ObjectId(17);
    logic.add_object(Object::new(template, second_id, Team::USA));
    let (object, partition) = logic.host_object_and_partition_mut(second_id).unwrap();
    let position = Vec3::new(10.0, 2.0, 3.0);
    object.set_position_with_partition_owner(position, 0, &mut Default::default(), partition);
    object.set_orientation_with_partition_owner(0.25, partition);

    let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(first.renderable_object_ids(), [first_id]);
    assert_eq!(next.renderable_object_ids(), [second_id, first_id]);
    let second = &next.objects[0];
    assert_eq!(second.visual.model_key.as_deref(), Some("second_model"));
    assert_eq!(second.position, position);
    assert_eq!(second.orientation, 0.25);
    assert_eq!(second.health_current, 20.0);
    let source = &next.objects[1];
    assert_eq!(source.visual.model_key.as_deref(), Some("publication_model"));
    assert_eq!(source.commands.command_set_override, "Command_Publication");
    assert_eq!(
        next.poses.direct_host_drawables
            .iter()
            .map(|draw| draw.object.id)
            .collect::<Vec<_>>(),
        [second_id, first_id]
    );
}

#[test]
fn receiving_presentation_retains_unattackable_weaponset_override() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    use crate::unit_control::UnitControlSystem;

    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("OverlayUnattackable");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("UnattackableVictim").kind_of("INFANTRY UNATTACKABLE").health(100.0).walker(),
        ],
    );
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    let id = logic
        .create_object(
            "UnattackableVictim",
            Team::GLA,
            glam::Vec3::new(2.0, 0.0, 2.0),
        )
        .expect("object");

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let object = frame.objects.iter().find(|object| object.id == id).unwrap();
    assert!(object.selection.unattackable);
    assert!(!UnitControlSystem::presentation_is_attackable(object));
}

#[test]
fn native_frames_keep_receiving_player_facts() {
    use crate::game_logic::Player;

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "PlayerLocal", true));
    world.add_player(Player::new(3, Team::GLA, "PlayerOpponent", false));

    let mut peer = GameLogic::new();
    peer.add_player(Player::new(0, Team::USA, "PlayerLocal", true));
    peer.add_player(Player::new(3, Team::GLA, "PlayerOpponent", false));
    peer.get_player_mut(0).unwrap().color_rgb = (5, 6, 7);

    let local = world.get_player_mut(0).unwrap();
    local.is_alive = false;
    local.radar_count = 3;
    local.radar_disabled = true;
    local.cash_bounty_percent = 0.25;
    local.color_rgb = (9, 8, 7);
    world.get_player_mut(3).unwrap().color_rgb = (25, 50, 75);

    for with_victory in [false, true] {
        let frame = PresentationFrame::try_publish(
            &mut world,
            0,
            None,
            with_victory,
        )
        .unwrap();
        assert!(!frame.local.is_alive);
        assert_eq!(frame.local.radar_count, 3);
        assert!(frame.local.radar_disabled);
        assert_eq!(frame.local.cash_bounty_percent, 0.25);
        assert_eq!(frame.local.color_rgb, (9, 8, 7));
        assert_eq!(
            frame
                .players
                .iter()
                .map(|p| (p.id, p.is_alive, p.color_rgb))
                .collect::<Vec<_>>(),
            [(0, false, (9, 8, 7)), (3, true, (25, 50, 75))]
        );

        let peer_frame = PresentationFrame::try_publish(
            &mut peer,
            0,
            None,
            with_victory,
        )
        .unwrap();
        assert!(peer_frame.local.is_alive);
        assert_eq!(peer_frame.local.color_rgb, (5, 6, 7));
    }
}

#[test]
fn hidden_actor_stays_in_the_receiving_roster_without_a_drawable() {
    use crate::game_logic::Object;
    use crate::unit_control::UnitControlSystem;

    let mut template = ThingTemplate::new("RosterInfantry");
    template.set_health(100.0);
    template.set_model("airngr_skn");
    template.add_kind_of(KindOf::Infantry);
    template.add_kind_of(KindOf::Selectable);
    template.add_kind_of(KindOf::Attackable);
    let id = ObjectId(42);
    let mut world = GameLogic::new();
    world.add_object(Object::new(template.clone(), ObjectId(1), Team::USA));
    let earlier = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let position = glam::Vec3::new(36.0, 0.0, 24.0);
    world.add_object(Object::new(template.clone(), id, Team::USA));
    let (actor, partition) = world.host_object_and_partition_mut(id).unwrap();
    actor.set_position_with_partition_owner(position, 0, &mut Default::default(), partition);
    actor.set_drawable_hidden(true);

    let mut peer = GameLogic::new();
    peer.add_object(Object::new(template, id, Team::USA));
    let visible = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
    assert!(visible.unit_render_inputs().iter().any(|input| input.id == id));

    for with_victory in [false, true] {
        let frame = PresentationFrame::try_publish(
            &mut world,
            0,
            None,
            with_victory,
        )
        .unwrap();
        let row = frame
            .objects
            .iter()
            .find(|row| row.id == id)
            .expect("hidden actor row");
        assert!(row.drawable_hidden);
        assert_eq!(row.position, position);
        assert_eq!(row.health_current, 100.0);
        assert!(!UnitControlSystem::presentation_is_selectable(row));
        assert!(frame.poses.direct_host_drawables.iter().all(|draw| draw.object.id != id));
        assert!(frame.unit_render_inputs().iter().all(|input| input.id != id));
        assert!(!frame.renderable_object_ids().contains(&id));
        assert_eq!(
            UnitControlSystem::pick_object_id_at_world_from_presentation(
                &frame, position, Some(Team::USA), true, 2.0,
            ),
            None
        );
        assert_eq!(
            crate::pick_ray::pick_object_id_along_camera_ray(
                &frame,
                position + glam::Vec3::Y * 15.0,
                position - glam::Vec3::Y * 15.0,
                Some(Team::USA),
                true,
            ),
            None
        );
        let encoded = generals_save::codec::encode(row).unwrap();
        let decoded: RenderableObject = generals_save::codec::decode_exact(&encoded).unwrap();
        assert!(decoded.drawable_hidden);
    }
    assert!(earlier.objects.iter().all(|row| row.id != id));

    world.host_object_mut(id).unwrap().set_drawable_hidden(false);
    let revealed = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert!(revealed.unit_render_inputs().iter().any(|input| input.id == id));
}

#[test]
fn native_frames_read_body_and_pose_from_receiving_objects() {
    use crate::game_logic::Object;
    use generals_sim::object::BodyDamageType;

    let id = ObjectId(42);
    let mut template = ThingTemplate::new("PublicationUnit");
    template.set_health(100.0);
    let mut world = GameLogic::new();
    world.add_object(Object::new(template.clone(), id, Team::USA));
    let mut peer = GameLogic::new();
    peer.add_object(Object::new(template, id, Team::USA));

    let first = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let (object, partition) = world.host_object_and_partition_mut(id).unwrap();
    let position = glam::Vec3::new(24.0, 4.0, 35.0);
    object.set_position_with_partition_owner(position, 0, &mut Default::default(), partition);
    object.set_orientation_with_partition_owner(1.25, partition);
    object.active_body_ledger.health.current = 37.0;
    object.active_body_ledger.health.maximum = 150.0;
    object.active_body_ledger.max_health = 150.0;
    object.active_body_ledger.body_damage_state = BodyDamageType::ReallyDamaged;

    for with_victory in [false, true] {
        let frame = PresentationFrame::try_publish(
            &mut world,
            0,
            None,
            with_victory,
        )
        .unwrap();
        let row = frame.objects.iter().find(|row| row.id == id).unwrap();
        assert_eq!(row.position, position);
        assert_eq!(row.orientation, 1.25);
        assert_eq!((row.health_current, row.health_max), (37.0, 150.0));
        assert_eq!(
            row.damage.body_damage_state,
            BodyDamageType::ReallyDamaged.ordinal()
        );
        assert!(!row.destroyed);
    }

    let frame =
        PresentationFrame::try_publish(&mut peer, 0, None, false)
            .unwrap();
    let row = frame.objects.iter().find(|row| row.id == id).unwrap();
    assert_eq!(row.health_current, 100.0);
    assert!(!row.destroyed);
    let earlier = first.objects.iter().find(|row| row.id == id).unwrap();
    assert_eq!(earlier.position, glam::Vec3::ZERO);
    assert_eq!(earlier.health_current, 100.0);
}

#[test]
fn native_publication_tracks_registered_visible_objects_at_the_frame_boundary() {
    use crate::game_logic::Object;

    let mut template = ThingTemplate::new("RosterInfantry");
    template.set_health(100.0);
    template.set_model("airngr_skn");
    template.add_kind_of(KindOf::Infantry);
    let survivor = ObjectId(3);
    let removed = ObjectId(42);
    let admitted = ObjectId(24);
    let mut world = GameLogic::new();
    world.add_object(Object::new(template.clone(), removed, Team::USA));
    world.add_object(Object::new(template.clone(), survivor, Team::USA));

    let first =
        PresentationFrame::try_publish(&mut world, 0, None, false)
            .unwrap();
    assert_eq!(first.renderable_object_ids(), [survivor, removed]);

    world.destroy_object(removed).unwrap();
    world.process_destroy_list();
    world.add_object(Object::new(template, admitted, Team::USA));
    let next =
        PresentationFrame::try_publish(&mut world, 0, None, true)
            .unwrap();
    assert_eq!(next.renderable_object_ids(), [survivor, admitted]);
    assert_eq!(
        next.unit_render_inputs().iter().map(|draw| draw.id).collect::<Vec<_>>(),
        [survivor, admitted],
    );
    assert_eq!(first.renderable_object_ids(), [survivor, removed]);
}

#[test]
fn ordinary_and_victory_publication_share_receiving_player_facts() {
    use crate::game_logic::GameLogic;
    use crate::skirmish_config::golden_skirmish_config;

    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("OverlayEconPower");
    logic
        .admit_object_ini_sources(std::iter::empty())
        .expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("cfg");
    // Host starting cash from golden config.
    let host_cash = logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert!(host_cash > 0, "host must have cash");
    // Author the receiving Main player; the projection copies completed fields.
    let player = logic.get_player_mut(0).unwrap();
    player.resources.supplies = host_cash.saturating_add(1234);
    player.power_available = 77;
    player.power_produced = 88;
    player.power_consumed = 11;
    player.is_alive = false;
    player.radar_count = 3;
    player.radar_disabled = true;
    player.cash_bounty_percent = 0.25;
    player.color_rgb = (9, 8, 7);
    player.rank_level = 3;
    player.skill_points = 400;
    player.science_purchase_points = 2;
    player.unlocked_sciences.insert("SCIENCE_TestRank".into());
    player.shared_special_power_cooldowns.insert(
        crate::command_system::SpecialPowerType::ParticleCannon,
        42.0,
    );
    player
        .shared_special_power_cooldowns
        .insert(crate::command_system::SpecialPowerType::ScudStorm, 0.0);
    let ordinary = PresentationFrame::try_publish(
        &mut logic, 0, None, false,
    )
    .unwrap();
    let frame =
        PresentationFrame::try_publish(&mut logic, 0, None, true)
            .unwrap();
    for frame in [&ordinary, &frame] {
        assert_eq!(frame.local.supplies, host_cash.saturating_add(1234));
        assert_eq!(frame.local.power, 77);
        assert_eq!(frame.local.power_produced, 88);
        assert_eq!(frame.local.power_consumed, 11);
    }
    // Radar and roster values share the same player owner as cash and power.
    assert!(!frame.local.is_alive);
    assert_eq!(frame.local.radar_count, 3);
    assert!(frame.local.radar_disabled);
    assert!((frame.local.cash_bounty_percent - 0.25).abs() < 1e-5);
    assert_eq!(frame.local.color_rgb, (9, 8, 7));
    assert_eq!(frame.local.rank_level, 3);
    assert_eq!(frame.local.skill_points, 400);
    assert_eq!(frame.local.science_purchase_points, 2);
    assert!(
        frame
            .local.unlocked_sciences
            .iter()
            .any(|s| s == "SCIENCE_TestRank")
    );
    assert_eq!(frame.indicators.superweapon_timers, ordinary.indicators.superweapon_timers);
    let player = frame
        .players
        .iter()
        .find(|p| p.id == frame.local.player_id)
        .unwrap();
    assert!(!player.is_alive);
    assert_eq!(player.color_rgb, (9, 8, 7));
}

#[test]
fn unit_display_info_carries_command_set_override() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::Team;
    let mut logic = hud_skirmish(
        "HudCmdSetInfo",
        &[FixtureObject::new("HudBarracks").kind_of("SELECTABLE STRUCTURE").health(500.0)],
    );
    let id = logic
        .create_object("HudBarracks", Team::USA, glam::Vec3::new(1.0, 0.0, 1.0))
        .expect("id");
    {
        use crate::game_logic::{BuildingData, BuildingType};
        let obj = logic.host_object_mut(id).expect("obj");
        obj.status.selected = true;
        obj.identity.object_type = crate::game_logic::ObjectType::Building;
        obj.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
        obj.work.construction.percent = 1.0;
        obj.status.under_construction = false;
        obj.orders.command_set_override = Some("CommandSetAmericaBarracks".into());
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let infos = frame.selected_unit_display_infos();
    let info = infos.iter().find(|i| i.object_id == id).expect("info");
    assert!(info.can_produce);
    assert_eq!(info.command_set_override, "CommandSetAmericaBarracks");
}
