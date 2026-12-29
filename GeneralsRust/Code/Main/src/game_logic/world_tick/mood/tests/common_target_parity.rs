use super::*;
use crate::game_logic::{
    GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate, Weapon,
};

fn adjust_goal_to_ground(
    logic: &GameLogic,
    cell: crate::game_logic::pathfinding::GridPos,
    center: bool,
) -> glam::Vec3 {
    let ground_owner = logic.services.world_services.terrain();
    let ground_loan = ground_owner
        .read()
        .unwrap_or_else(|error| error.into_inner());
    let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
        ground_loan.geometry(),
        logic.scenario.map_load.map_loaded,
        logic.battle.terrain.as_ref(),
        &logic.pathfinding_system.grid,
    );
    logic
        .pathfinding_system
        .grid
        .adjust_coord_to_ground_cell(cell, center, &ground_source)
}

fn rebuild_dynamic_obstacles(logic: &mut GameLogic) {
    let ground_owner = logic.services.world_services.terrain();
    let ground_loan = ground_owner
        .read()
        .unwrap_or_else(|error| error.into_inner());
    let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
        ground_loan.geometry(),
        logic.scenario.map_load.map_loaded,
        logic.battle.terrain.as_ref(),
        &logic.pathfinding_system.grid,
    );
    logic
        .pathfinding_system
        .grid
        .update_dynamic_obstacles(logic.objects.read(), &ground_source);
}

#[test]
fn set_common_target_skips_easy_and_human() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::USA, "Human", true));
    let mut ranger = ThingTemplate::new("W21Ranger");
    ranger.add_kind_of(KindOf::Infantry);
    ranger.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("W21Ranger".into(), ranger);
    let attacker = logic
        .create_object("W21Ranger", Team::USA, glam::Vec3::ZERO)
        .expect("atk");
    if let Some(o) = logic.host_object_mut(attacker) {
        o.owner_player_id = Some(1);
        o.identity.team_instance_name = "USA_AttackSquad".into();
    }
    let victim = logic
        .create_object("W21Ranger", Team::GLA, glam::Vec3::new(12.0, 0.0, 0.0))
        .expect("vic");

    logic.bind_common_target_fixture(attacker, "USA_AttackSquad");
    logic.admit_session_difficulty(0);
    logic.set_host_team_common_target(attacker, Some(victim));
    assert!(
        logic.fixture_common_target(attacker).is_none(),
            "Easy must not seed a shared victim"
    );

    logic.admit_session_difficulty(1);
    if let Some(o) = logic.host_object_mut(attacker) {
        o.owner_player_id = Some(2);
    }
    logic.set_fixture_team_controller(attacker, 2);
    logic.set_host_team_common_target(attacker, Some(victim));
    assert!(
        logic.fixture_common_target(attacker).is_none(),
            "human teams must not seed a shared victim"
    );

    if let Some(o) = logic.host_object_mut(attacker) {
        o.owner_player_id = Some(1);
    }
    logic.set_fixture_team_controller(attacker, 1);
    logic.set_host_team_common_target(attacker, Some(victim));
    assert_eq!(
        logic.fixture_common_target(attacker),
        Some(victim),
            "computer Medium may share a victim"
    );
}

#[test]
fn set_common_target_uses_controller_difficulty_not_session() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_ai_opponent(1, Team::USA, crate::ai::AIDifficulty::Easy);
    let mut ranger = ThingTemplate::new("W26RangerCtrl");
    ranger.add_kind_of(KindOf::Infantry);
    ranger.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("W26RangerCtrl".into(), ranger);
    let attacker = logic
        .create_object("W26RangerCtrl", Team::USA, glam::Vec3::ZERO)
        .expect("atk");
    if let Some(o) = logic.host_object_mut(attacker) {
        o.owner_player_id = Some(1);
        o.identity.team_instance_name = "USA_AttackSquad".into();
    }
    let victim = logic
        .create_object("W26RangerCtrl", Team::GLA, glam::Vec3::new(12.0, 0.0, 0.0))
        .expect("vic");

    logic.bind_common_target_fixture(attacker, "USA_AttackSquad");
    logic.admit_session_difficulty(2);
    logic.set_host_team_common_target(attacker, Some(victim));
    assert!(
        logic.fixture_common_target(attacker).is_none(),
            "Easy controller in a Hard session must not seed a shared victim"
    );

    logic.set_ai_difficulty(1, crate::ai::AIDifficulty::Hard);
    logic.admit_session_difficulty(0);
    logic.set_host_team_common_target(attacker, Some(victim));
    assert_eq!(
        logic.fixture_common_target(attacker),
        Some(victim),
            "Hard controller in an Easy session may share a victim"
    );
}

#[test]
fn get_common_target_clears_garrisoned_and_aircraft() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    let mut ranger = ThingTemplate::new("W21Ranger2");
    ranger.add_kind_of(KindOf::Infantry);
    ranger.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("W21Ranger2".into(), ranger);
    let mut jet = ThingTemplate::new("W21Jet");
    jet.add_kind_of(KindOf::Aircraft);
    jet.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("W21Jet".into(), jet);

    let attacker = logic
        .create_object("W21Ranger2", Team::USA, glam::Vec3::ZERO)
        .expect("atk");
    if let Some(o) = logic.host_object_mut(attacker) {
        o.owner_player_id = Some(1);
        o.identity.team_instance_name = "USA_AttackSquad2".into();
    }
    let plane = logic
        .create_object("W21Jet", Team::GLA, glam::Vec3::new(20.0, 40.0, 0.0))
        .expect("plane");
    logic.bind_common_target_fixture(attacker, "USA_AttackSquad2");
    logic.set_fixture_common_target(attacker, plane);
    assert!(logic.host_team_common_target(attacker).is_none());
    assert!(
        logic.fixture_common_target(attacker).is_none(),
            "aircraft common target must be cleared"
    );

    let garrisoned = logic
        .create_object("W21Ranger2", Team::GLA, glam::Vec3::new(8.0, 0.0, 0.0))
        .expect("garr");
    if let Some(o) = logic.host_object_mut(garrisoned) {
        o.transit.contained_by = Some(crate::game_logic::ObjectId(99));
    }
    logic.set_fixture_common_target(attacker, garrisoned);
    assert!(logic.host_team_common_target(attacker).is_none());
    assert!(
        logic.fixture_common_target(attacker).is_none(),
            "garrisoned common target must be cleared"
    );
}

#[test]
fn detected_stealthed_idle_requires_stealthed_bit() {
    use game_engine::common::thing::ai_update_data::{
        AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_STEALTHED,
    };
    let mut logic = GameLogic::new();
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_outer_modifier_ai: 2.2,
        ..Default::default()
    });
    logic.timing.frame = 100;
    let mut at = ThingTemplate::new("StealthScout");
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    at.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData::default());
    let mut granted_template = at.clone();
    granted_template.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        granted_by_special_power: true,
        ..Default::default()
    });
    let aid = ObjectId(2601);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o.orders.ai_attitude = 0;
        o.sensors.vision.vision_range = 200.0;
        o.orders.next_mood_check_time = 0;
        o.orders.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE;
        o.status.stealthed = true;
        o.status.detected = true;
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 80.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("StealthVic");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(2602);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
        o
    });
    assert!(
        logic.get_next_mood_target(aid, true, true).is_none(),
            "DETECTED must not lift the STEALTHED idle veto"
    );
    if let Some(o) = logic.objects.get_mut(&aid) {
        o.orders.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE | AUTO_ACQUIRE_IDLE_STEALTHED;
        o.orders.next_mood_check_time = 0;
    }
    assert_eq!(
        logic.get_next_mood_target(aid, true, true),
        Some(vid),
            "Stealthed INI bit must allow idle acquire"
    );
    let granted_id = ObjectId(2603);
    let mut granted = Object::new(granted_template, granted_id, Team::USA);
    granted.set_position(glam::Vec3::ZERO);
    granted.orders.ai_attitude = 0;
    granted.sensors.vision.vision_range = 200.0;
    granted.orders.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE;
    granted.status.stealthed = true;
    crate::fixture_content::arm_with_stats(
        &mut granted,
        Weapon {
            range: 80.0,
            damage: 10.0,
            can_target_ground: true,
            ..Default::default()
        },
    );
    logic.objects.insert(granted_id, granted);
    assert_eq!(
        logic.get_next_mood_target(granted_id, true, true),
        Some(vid),
            "authored special-power stealth permits idle acquisition even before a grant"
    );
}

#[test]
fn mood_scan_ignores_insignificant_buildings() {
    use game_engine::common::thing::ai_update_data::{
        AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS,
    };
    let mut logic = GameLogic::new();
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_outer_modifier_ai: 2.2,
        ..Default::default()
    });
    let mut definitions = logic.definitions.map_definitions.ai_definitions.data().clone();
    definitions.attack_ignore_insignificant_buildings = true;
    logic.set_ai_definition_base(definitions);
    logic.timing.frame = 100;
    let mut at = ThingTemplate::new("MoodHutAtk");
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2701);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o.orders.ai_attitude = 0;
        o.sensors.vision.vision_range = 200.0;
        o.orders.next_mood_check_time = 0;
        o.orders.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE | AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS;
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 80.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut hut_t = ThingTemplate::new("CivilianHut");
    hut_t.add_kind_of(KindOf::Structure);
    hut_t.add_kind_of(KindOf::Attackable);
    let hut = ObjectId(2702);
    logic.objects.insert(hut, {
        let mut o = Object::new(hut_t, hut, Team::GLA);
        o.set_position(glam::Vec3::new(30.0, 0.0, 0.0));
        o
    });
    assert!(
        logic.get_next_mood_target(aid, true, true).is_none(),
            "ATTACK_BUILDINGS + ignore-insig must skip civilian huts"
    );
    if let Some(o) = logic.objects.get_mut(&aid) {
        o.orders.next_mood_check_time = 0;
    }
    let mut inf_t = ThingTemplate::new("MoodHutInf");
    inf_t.add_kind_of(KindOf::Infantry);
    inf_t.add_kind_of(KindOf::Attackable);
    let inf = ObjectId(2703);
    logic.objects.insert(inf, {
        let mut o = Object::new(inf_t, inf, Team::GLA);
        o.set_position(glam::Vec3::new(45.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_next_mood_target(aid, true, true),
        Some(inf),
            "ignore-insig must still acquire units"
    );
}

#[test]
fn resting_infantry_keep_watch_and_wake_on_orders_and_impact() {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("Sentry");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.);
    template.set_authored_ai_update_interface(Some(true));
    let id = ObjectId(2710);
    let mut sentry = Object::new(template, id, Team::USA);
    sentry.motion.pathfind_layer = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
    sentry.set_position(glam::Vec3::ZERO);
    crate::fixture_content::arm_with_stats(
        &mut sentry,
        Weapon {
            range: 120.,
            can_target_ground: true,
            damage: 5.,
            ..Default::default()
        },
    );
    sentry.orders.auto_acquire_idle_bits =
        game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
    sentry.set_auto_acquire_when_idle(true);
    sentry.orders.mood_attack_check_rate = 30;
    world.objects.insert(id, sentry);
    world.settle_ground_units();
    assert!(
        !world.objects.is_resting(&id),
            "idle entry still owes a mood reset"
    );
    world.apply_pending_idle_mood_reset(id);
    world.objects.schedule_mood_scan(id, 31);
    world.settle_ground_units();
    assert!(world.objects.is_resting(&id));
    let ember = 1u128 << crate::game_logic::host_enum_table_residual::smoldering_model_bit();
    world.objects.get_mut(&id).unwrap().model_condition_bits |= ember;
    world.settle_ground_units();
    assert!(!world.objects.is_resting(&id), "embers still heat the ground");
    world.objects.get_mut(&id).unwrap().model_condition_bits &= !ember;
    world.settle_ground_units();
    assert!(world.objects.is_resting(&id));
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.integrate_owned_physics_motion_with_effects(&mut Default::default()).unwrap();
    assert!(world.objects.is_resting(&id), "checking for loose debris woke a sentry");
    world.timing.frame = 30;
    world.tick_mood_auto_acquire_for_test(&[id]);
    assert_eq!(world.objects[&id].orders.next_mood_check_time, 31);
    world.timing.frame = 31;
    world.tick_mood_auto_acquire_for_test(&[id]);
    assert_eq!(world.objects[&id].orders.next_mood_check_time, 61);
    assert!(
        world.objects.is_resting(&id),
            "scheduling a scan is not movement"
    );

    world.services.world_services.shroud().lock().unwrap()
        .init_shroud_grid_at_origin_with_cell_size([0., 0.], 100., 60., 10.).unwrap();
    world.update_main_crate_vision();
    assert_eq!(world.vision_work().0, 1);
    world.update_main_crate_vision();
    assert_eq!(world.vision_work().0, 0, "resting observer must reuse its sighting");
    world.host_object_mut(id).unwrap().status.selected = true;
    assert!(!world.objects.is_resting(&id));
    world.update_main_crate_vision();
    assert_eq!(world.vision_work().0, 1, "mutating the sentry wakes its observer");
    world.settle_ground_units();
    assert!(!world.objects.is_resting(&id));
    world.host_object_mut(id).unwrap().status.selected = false;
    world.settle_ground_units();
    assert!(world.objects.is_resting(&id));
    world
        .host_object_mut(id)
        .unwrap()
        .abilities.special_powers.authored_special_power_timers
        .insert(1, (2., 0));
    world.settle_ground_units();
    assert!(!world.objects.is_resting(&id), "active timer must continue");
    world
        .host_object_mut(id)
        .unwrap()
        .abilities.special_powers.authored_special_power_timers
        .insert(1, (2., 1));
    world.settle_ground_units();
    assert!(
        world.objects.is_resting(&id),
            "paused timer can wait for a write"
    );
    world
        .host_object_mut(id)
        .unwrap()
        .apply_physics_force(glam::Vec3::X, 31);
    assert!(!world.objects.is_resting(&id));
    world.settle_ground_units();
    assert!(!world.objects.is_resting(&id));
}

#[test]
fn find_closest_enemy_rejects_opposite_off_map() {
    use crate::game_logic::find_enemy_flags;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("HuntOnMap");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2710);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 9999.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    let mut et = ThingTemplate::new("HuntOffMapCargo");
    et.add_kind_of(KindOf::Aircraft);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(2711);
    let (_, mx) = logic.world_bounds();
    let off = glam::Vec3::new(mx.x + 200.0, 0.0, mx.z + 200.0);
    logic.objects.insert(eid, {
        let mut o = Object::new(et, eid, Team::GLA);
        o.set_position(off);
        // Detached Object fixture: the owning boundary callback normally
        // writes this status when the object is admitted or moved.
        o.status.off_map = true;
        o
    });
    assert!(
        logic
            .find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK)
            .is_none(),
            "on-map hunt must not acquire off-map cargo/A10"
    );
}

#[test]
fn find_closest_enemy_ranks_by_bounding_sphere_2d() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, ObjectType, find_enemy_flags};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("HuntHullRanker");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    at.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Sphere,
        is_small: true,
        height: 5.0,
        major_radius: 5.0,
        minor_radius: 5.0,
        authored: true,
    };
    let aid = ObjectId(2720);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 9999.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });

    let mut bt = ThingTemplate::new("HuntHullBuilding");
    bt.add_kind_of(KindOf::Structure);
    bt.add_kind_of(KindOf::Attackable);
    bt.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Sphere,
        is_small: false,
        height: 50.0,
        major_radius: 50.0,
        minor_radius: 50.0,
        authored: true,
    };
    let bid = ObjectId(2721);
    logic.objects.insert(bid, {
        let mut o = Object::new(bt, bid, Team::GLA);
        o.identity.object_type = ObjectType::Building;
        o.set_position(glam::Vec3::new(200.0, 0.0, 0.0));
        o
    });

    let mut it = ThingTemplate::new("HuntHullInfantry");
    it.add_kind_of(KindOf::Infantry);
    it.add_kind_of(KindOf::Attackable);
    it.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Sphere,
        is_small: true,
        height: 5.0,
        major_radius: 5.0,
        minor_radius: 5.0,
        authored: true,
    };
    let iid = ObjectId(2722);
    logic.objects.insert(iid, {
        let mut o = Object::new(it, iid, Team::GLA);
        o.set_position(glam::Vec3::new(180.0, 0.0, 0.0));
        o
    });

    // Center: infantry 180 < building 200. Hull: building 145 < infantry 170.
    // C++ AI.cpp:624 applies PartitionFilterRejectBuildings without the
    // ATTACK_BUILDINGS qualifier, independently of distance ranking.
    assert_eq!(
        logic.find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK),
        Some(iid)
    );
    assert_eq!(
        logic.find_closest_enemy(
            aid,
            9999.9,
            find_enemy_flags::CAN_ATTACK | find_enemy_flags::ATTACK_BUILDINGS,
        ),
        Some(bid),
            "FROM_BOUNDINGSPHERE_2D ranks nearer hull (building) over nearer center (infantry)"
    );
}

#[test]
fn find_closest_enemy_uses_exact_disguise_player_on_the_same_faction() {
    use crate::game_logic::Player;
    use game_engine::common::game_common::Relationship;
    let mut logic = GameLogic::new();
    let mut observer = Player::new(1, Team::USA, "Observer", true);
    let mut enemy = Player::new(2, Team::China, "Enemy", false);
    let same_faction_enemy = Player::new(3, Team::USA, "EnemyUS", false);
    observer.set_map_relationship(2, Relationship::Enemies);
    observer.set_map_relationship(3, Relationship::Enemies);
    enemy.set_map_relationship(1, Relationship::Enemies);
    logic.add_player(observer);
    logic.add_player(enemy);
    logic.add_player(same_faction_enemy);

    let source_id = ObjectId(2740);
    let mut source = Object::new(ThingTemplate::new("ObserverUnit"), source_id, Team::USA);
    source.owner_player_id = Some(1);
    source.set_position(glam::Vec3::ZERO);
    logic.objects.insert(source_id, source);

    let target_id = ObjectId(2741);
    let mut template = ThingTemplate::new("CloakedDisguiser");
    template.add_kind_of(KindOf::Disguiser);
    let mut target = Object::new(template, target_id, Team::China);
    target.owner_player_id = Some(2);
    target.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
    target.status.stealthed = true;
    target.status.disguised = true;
    target.sensors.disguise.shown_template = Some("CopiedUSAUnit".into());
    target.sensors.disguise.shown_team = Some(Team::USA);
    target.sensors.disguise.shown_player_id = Some(1);
    logic.objects.insert(target_id, target);

    assert_eq!(logic.find_closest_enemy(source_id, 100.0, 0), None);
    logic
        .objects
        .get_mut(&target_id)
        .unwrap()
        .sensors.disguise.shown_player_id = Some(3);
    assert_eq!(
        logic.find_closest_enemy(source_id, 100.0, 0),
        Some(target_id)
    );
}

#[test]
fn find_closest_enemy_checks_garrisons_apparent_owner_and_first_passenger() {
    use crate::game_logic::{
        BuildingData, BuildingType, ContainModuleKind, ContainModuleMetadata, Player,
        find_enemy_flags,
    };
    use game_engine::common::game_common::Relationship;

    let mut logic = GameLogic::new();
    let mut observer = Player::new(1, Team::USA, "Observer", true);
    let mut enemy = Player::new(2, Team::China, "Enemy", false);
    observer.set_map_relationship(2, Relationship::Enemies);
    enemy.set_map_relationship(1, Relationship::Enemies);
    logic.add_player(observer);
    logic.add_player(enemy);

    let source_id = ObjectId(2742);
    let mut source = Object::new(ThingTemplate::new("ObserverUnit"), source_id, Team::USA);
    source.owner_player_id = Some(1);
    source.set_position(glam::Vec3::ZERO);
    logic.objects.insert(source_id, source);

    let first_id = ObjectId(2743);
    let second_id = ObjectId(2744);
    for id in [first_id, second_id] {
        let mut rider = Object::new(ThingTemplate::new("StealthRider"), id, Team::China);
        rider.owner_player_id = Some(2);
        rider.set_position(glam::Vec3::new(1000.0, 0.0, 0.0));
        rider.status.stealthed = true;
        rider.status.detected = id == second_id;
        logic.objects.insert(id, rider);
    }

    let target_id = ObjectId(2745);
    let mut template = ThingTemplate::new("OccupiedGarrison");
    template.add_kind_of(KindOf::Structure);
    template.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(4),
        ..Default::default()
    };
    let mut target = Object::new(template, target_id, Team::China);
    target.owner_player_id = Some(2);
    target.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
    let mut building = BuildingData::new(BuildingType::Bunker);
    building.garrisoned_units = vec![first_id, second_id];
    building.max_garrison = 4;
    target.work.building_data = Some(Box::new(building));
    logic.objects.insert(target_id, target);

    let search = |logic: &GameLogic| {
        logic.find_closest_enemy(source_id, 100.0, find_enemy_flags::ATTACK_BUILDINGS)
    };
    assert_eq!(
        search(&logic),
        None,
            "a detected second rider does not reveal the garrison"
    );
    logic.objects.get_mut(&first_id).unwrap().status.detected = true;
    assert_eq!(
        search(&logic),
        Some(target_id),
            "the first rider reveals the garrison"
    );
    logic.objects.get_mut(&first_id).unwrap().status.detected = false;

    let building = logic
        .objects
        .get_mut(&target_id)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap();
    building.hide_garrisoned_state = true;
    building.original_team = Some(Team::USA);
    building.original_garrison_player_id = Some(1);
    assert_eq!(
        search(&logic),
        Some(target_id),
            "the apparent original owner is allied"
    );
}

#[test]
fn find_closest_enemy_skips_undetected_defector() {
    // C++ PartitionFilterLiveMapEnemies uses getRelationship == ENEMIES.
    use crate::game_logic::{Player, find_enemy_flags};
    use game_engine::common::game_common::Relationship;
    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "PlyrAmerica", true);
    let mut gla = Player::new(1, Team::GLA, "PlyrGLA", false);
    usa.set_map_relationship(1, Relationship::Enemies);
    gla.set_map_relationship(0, Relationship::Enemies);
    logic.add_player(usa);
    logic.add_player(gla);

    let mut at = ThingTemplate::new("HuntDefectorOwner");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2730);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 9999.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });

    let mut dt = ThingTemplate::new("FlashingDefector");
    dt.add_kind_of(KindOf::Infantry);
    dt.add_kind_of(KindOf::Attackable);
    let did = ObjectId(2731);
    logic.objects.insert(did, {
        let mut o = Object::new(dt, did, Team::GLA);
        o.owner_player_id = Some(1);
        o.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        o.begin_undetected_defection(0, 30, false);
        o
    });

    let mut et = ThingTemplate::new("LiveEnemy");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(2732);
    logic.objects.insert(eid, {
        let mut o = Object::new(et, eid, Team::GLA);
        o.owner_player_id = Some(1);
        o.set_position(glam::Vec3::new(80.0, 0.0, 0.0));
        o
    });

    assert_eq!(
        logic.find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK),
        Some(eid),
            "closer undetected defector must lose to farther live enemy"
    );

    if let Some(o) = logic.objects.get_mut(&aid) {
        o.begin_undetected_defection(0, 30, false);
    }
    assert!(
        logic
            .find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK)
            .is_none(),
            "undetected defector hunter must not auto-acquire"
    );
}

#[test]
fn idle_enter_delays_the_mood_check_then_jitters_once() {
    use game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
    let mut logic = GameLogic::new();
    // C++ resetNextMoodCheckTime uses AIData.forceIdleFramesCount.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        force_idle_frames_count: 3,
        ..Default::default()
    });
    // The victim jet authors JetAIUpdate LockonTime: JetAIUpdate::addTargeter
    // keeps a targeter list only for a nonzero lockon (JetAIUpdate.cpp:1667).
    logic
        .admit_object_ini_sources([(
            "idle-mood.ini".into(),
                "Object Ranger\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface AI\n End\nEnd\n\
                 Object TestStealthFighter\n KindOf = AIRCRAFT\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = JetAIUpdate AI\n LockonTime = 1000\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    let jet_id = logic
        .create_object(
            "TestStealthFighter",
            Team::GLA,
            glam::Vec3::new(500.0, 0.0, 500.0),
        )
        .expect("jet");
    logic.timing.frame = 50;
    let id = logic
        .create_object("Ranger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    let frame = logic.timing.frame;
    if let Some(o) = logic.host_object_mut(id) {
        // AIUpdateInterface::onObjectCreated runs initDefaultState after
        // Object caches m_ai (Object.cpp:426, AIUpdate.cpp:603-612), so
        // AIIdleState::onEnter resets the mood check at spawn
        // (AIStates.cpp:1297-1298, AIUpdate.cpp:4443-4448).
        assert_eq!(
            (o.orders.next_mood_check_time, o.orders.randomly_offset_mood_check),
            (53, true),
                "spawn starts in Idle and must arm resetNextMoodCheckTime"
        );
        o.set_ai_state(
            crate::game_logic::AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert!(o.orders.idle_mood_reset_pending);
        o.orders.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE;
        o.orders.mood_attack_check_rate = 30;
        o.motion.navigation.requested_victim_id = Some(ObjectId(4));
        o.targeting.target = Some(jet_id);
        o.motion.locomotor.locomotor_goal_type = crate::game_logic::object::LocoGoalType::PositionOnPath;
    }
    logic
        .host_object_mut(jet_id)
        .expect("jet")
        .aircraft.jet_ai
        .targeted_by
        .push(id);
    logic.apply_pending_idle_mood_reset(id);
    let o = logic.host_object(id).expect("ranger");
    assert_eq!(o.orders.next_mood_check_time, 53);
    assert!(o.orders.randomly_offset_mood_check);
    assert!(!o.orders.idle_mood_reset_pending);
    assert_eq!(o.motion.navigation.requested_victim_id, Some(ObjectId(4)));
    assert!(o.targeting.target.is_none());
    assert!(
        logic
            .host_object(jet_id)
            .expect("jet")
            .aircraft.jet_ai
            .targeted_by
            .is_empty()
    );
    assert_eq!(
        o.motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::None
    );
    assert!(logic.get_next_mood_target(id, true, true).is_none());
    assert!(logic.host_object(id).unwrap().orders.randomly_offset_mood_check);

    let frame = logic.timing.frame;
    if let Some(o) = logic.host_object_mut(id) {
        o.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert!(!o.orders.idle_mood_reset_pending, "already idle must not rearm");
    }

    logic.timing.frame = 53;
    logic.timing.logic_random.seed_random(0xC0FFEE);
    let jitter = logic.timing.logic_random.next_int(-15, 15);
    logic.timing.logic_random.seed_random(0xC0FFEE);
    assert!(logic.get_next_mood_target(id, true, true).is_none());
    let o = logic.host_object(id).expect("ranger");
    assert!(!o.orders.randomly_offset_mood_check);
    assert_eq!(
        o.orders.next_mood_check_time,
        (53i32 + 30).wrapping_add(jitter) as u32
    );
}

#[test]
fn owned_idle_entry_commits_mood_now_and_doinit_consumes_only_receiving_leaf() {
    let mut logic = GameLogic::new();
    // AIData ForceIdleMSEC authored as 3 frames; the C++ default is 1
    // (AI.cpp:884).
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        force_idle_frames_count: 3,
        ..Default::default()
    });
    // setCurrentVictim(NULL) drops the targeter through the victim's own
    // AI (AIUpdate.cpp:4180-4183); JetAIUpdate keeps that list only for a
    // nonzero LockonTime (JetAIUpdate.cpp:1667).
    logic
        .admit_object_ini_sources([(
            "idle-entry.ini".into(),
                "Object Ranger\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface AI\n End\nEnd\n\
                 Object TestStealthFighter\n KindOf = AIRCRAFT\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = JetAIUpdate AI\n LockonTime = 1000\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    let jet_id = logic
        .create_object(
            "TestStealthFighter",
            Team::GLA,
            glam::Vec3::new(500.0, 0.0, 500.0),
        )
        .expect("jet");
    logic.timing.frame = 50;
    let id = logic
        .create_object("Ranger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    let frame = logic.timing.frame;
    if let Some(unit) = logic.host_object_mut(id) {
        unit.set_ai_state(
            crate::game_logic::AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.targeting.target = Some(jet_id);
        unit.motion.locomotor.locomotor_goal_type = crate::game_logic::object::LocoGoalType::PositionOnPath;
    }
    logic
        .host_object_mut(jet_id)
        .expect("target")
        .aircraft.jet_ai
        .targeted_by
        .push(id);

    assert!(
        logic
            .unit_command_set_ai_state(id, crate::game_logic::AIState::Idle)
            .expect("owned Idle entry")
    );
    {
        let unit = logic.host_object(id).expect("ranger");
        assert_eq!(unit.orders.next_mood_check_time, 53);
        assert!(unit.orders.randomly_offset_mood_check);
        assert!(!unit.orders.idle_mood_reset_pending);
        assert!(unit.unit_ai_runtime.machine().idle_initialized);
    }

    logic.apply_pending_idle_mood_reset(id);
    let unit = logic.host_object(id).expect("ranger");
    assert_eq!(
        unit.orders.next_mood_check_time, 53,
            "doInit does not re-enter Idle"
    );
    assert!(!unit.unit_ai_runtime.machine().idle_initialized);
    assert!(unit.targeting.target.is_none());
    assert_eq!(
        unit.motion.locomotor.locomotor_goal_type,
        crate::game_logic::object::LocoGoalType::None
    );
    assert!(
        logic
            .host_object(jet_id)
            .expect("target")
            .aircraft.jet_ai
            .targeted_by
            .is_empty()
    );
}

#[test]
fn idle_frame_one_snaps_onto_the_stored_goal_cell() {
    let mut logic = GameLogic::new();
    logic.timing.frame = 1;
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let start = glam::Vec3::new(3.0, 0.0, 3.0);
    let id = logic
        .create_object("Ranger", Team::USA, start)
        .expect("ranger");
    let binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
        "BasicHumanLocomotor",
    )
    .expect("authored infantry locomotor");
    let unit = logic.host_object_mut(id).expect("ranger");
    unit.motion.locomotor.locomotor_set_names = vec!["BasicHumanLocomotor".into()];
    unit.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(unit, &binding);
    let radius = logic.host_object(id).expect("ranger").display.selection_radius;
    let cell_size = logic.pathfinding_system.grid.grid_size();
    let (_, center) = crate::game_logic::PathfindingGrid::radius_and_center(radius, cell_size);
    let cell = logic
        .pathfinding_system
        .grid
        .cell_for_unit_position(start, center);
    let expected = adjust_goal_to_ground(&logic, cell, center);
    assert!(
        (expected.x - start.x).abs() > 0.1,
            "the fixture must not already sit on the cell point"
    );
    logic.apply_pending_idle_mood_reset(id);
    let (stored, snapped_pos) = {
        let o = logic.host_object(id).expect("ranger");
        (o.motion.navigation.pathfind_goal_cell, o.get_position())
    };
    assert_eq!(stored, (cell.x, cell.y));
    assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(cell), id.0);
    rebuild_dynamic_obstacles(&mut logic);
    assert_eq!(
        logic.pathfinding_system.grid.ground_goal_unit(cell),
        id.0,
            "the occupancy rebuild must keep the stored idle cell"
    );
    assert!(
        (snapped_pos.x - expected.x).abs() < 0.01 && (snapped_pos.z - expected.z).abs() < 0.01,
            "frame <= 1 must setPosition to the stored goal cell"
    );

    let frame = logic.timing.frame;
    if let Some(o) = logic.host_object_mut(id) {
        o.set_ai_state(
            crate::game_logic::AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.set_fixture_object_position(id, start);
    logic.timing.frame = 2;
    logic.apply_pending_idle_mood_reset(id);
    let o = logic.host_object(id).expect("ranger");
    assert_eq!(o.get_position(), start, "later frames must not slide");
    assert_eq!(o.motion.navigation.pathfind_goal_cell, (cell.x, cell.y));
    let far = glam::Vec3::new(80.0, 0.0, 80.0);
    let frame = logic.timing.frame;
    if let Some(o) = logic.host_object_mut(id) {
        o.set_ai_state(
            crate::game_logic::AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.set_fixture_object_position(id, far);
    logic.timing.frame = 5;
    logic.apply_pending_idle_mood_reset(id);
    assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(cell), 0);
    let o = logic.host_object(id).expect("ranger");
    assert_ne!(o.motion.navigation.pathfind_goal_cell, (cell.x, cell.y));
    let moved = crate::game_logic::pathfinding::GridPos::new(
        o.motion.navigation.pathfind_goal_cell.0,
        o.motion.navigation.pathfind_goal_cell.1,
    );
    assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(moved), id.0);
}

#[test]
fn finished_move_does_not_keep_the_old_idle_goal() {
    let mut logic = GameLogic::new();
    logic.timing.frame = 1;
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let start = glam::Vec3::new(3.0, 0.0, 3.0);
    let id = logic
        .create_object("Ranger", Team::USA, start)
        .expect("ranger");
    logic.apply_pending_idle_mood_reset(id);
    let idle_cell = {
        let o = logic.host_object(id).expect("ranger");
        crate::game_logic::pathfinding::GridPos::new(
            o.motion.navigation.pathfind_goal_cell.0,
            o.motion.navigation.pathfind_goal_cell.1,
        )
    };
    let far = glam::Vec3::new(80.0, 0.0, 80.0);
    if let Some(o) = logic.host_object_mut(id) {
        o.movement.set_path_coords(vec![start, far]);
        o.movement.target_position = Some(far);
    }
    rebuild_dynamic_obstacles(&mut logic);
    assert_eq!(
        logic.pathfinding_system.grid.ground_goal_unit(idle_cell),
        0,
            "a live path must reserve its goal, not the old idle cell"
    );
    if let Some(o) = logic.host_object_mut(id) {
        o.movement.path.clear();
        o.movement.target_position = None;
    }
    logic.set_fixture_object_position(id, far);
    rebuild_dynamic_obstacles(&mut logic);
    assert_eq!(
        logic.pathfinding_system.grid.ground_goal_unit(idle_cell),
        0,
            "after the move, the pre-move idle cell must not be reserved"
    );
    let o = logic.host_object(id).expect("ranger");
    assert_eq!(
        (o.motion.navigation.pathfind_goal_cell.0, o.motion.navigation.pathfind_goal_cell.1),
        (idle_cell.x, idle_cell.y),
            "the stale field is what the rebuild must ignore"
    );
}

#[test]
fn ground_movement_keeps_the_cpp_exceptions() {
    use crate::game_logic::PathfindingGrid;
    let mut heli_template = ThingTemplate::new("AmericaVehicleComanche");
    heli_template.add_kind_of(KindOf::Aircraft);
    // Retail Comanche authors KindOf PRODUCED_AT_HELIPAD.
    heli_template.add_kind_of(KindOf::ProducedAtHelipad);
    let mut heli = Object::new(heli_template, ObjectId(1), Team::USA);
    heli.motion.locomotor.loco_appearance = crate::game_logic::object::LocomotorAppearance::Thrust;
    heli.motion.locomotor.cur_locomotor_name = Some("ComancheLocomotor".into());
    heli.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    assert!(GameLogic::object_is_produced_at_helipad(&heli));
    assert!(
        !PathfindingGrid::is_doing_ground_movement(&heli),
            "an air-only locomotor is not ground movement"
    );
    heli.status.disabled.unmanned = true;
    assert!(PathfindingGrid::is_doing_ground_movement(&heli));
    assert!(PathfindingGrid::is_doing_ground_movement_full(&heli));

    let mut tank = Object::new(ThingTemplate::new("Tank"), ObjectId(2), Team::USA);
    tank.motion.locomotor.locomotor_set_names = vec!["Basic".into()];
    assert!(!PathfindingGrid::is_doing_ground_movement(&tank));
    assert!(
        !PathfindingGrid::is_doing_ground_movement_full(&tank),
            "a set with no current locomotor is not ground movement"
    );
    tank.motion.locomotor.cur_locomotor_name = Some("Basic".into());
    tank.status.disabled.held = true;
    assert!(!PathfindingGrid::is_doing_ground_movement(&tank));
    assert!(!PathfindingGrid::is_doing_ground_movement_full(&tank));
    tank.status.disabled.held = false;
    tank.set_position(glam::Vec3::new(0.0, 5.0, 0.0));
    tank.motion.surface.ground_height = 0.0;
    tank.motion.physics_motion.allow_to_fall = true;
    assert!(!PathfindingGrid::is_doing_ground_movement(&tank));
    assert!(!PathfindingGrid::is_doing_ground_movement_full(&tank));
    tank.motion.physics_motion.allow_to_fall = false;
    assert!(PathfindingGrid::is_doing_ground_movement(&tank));
    assert!(PathfindingGrid::is_doing_ground_movement_full(&tank));
}
