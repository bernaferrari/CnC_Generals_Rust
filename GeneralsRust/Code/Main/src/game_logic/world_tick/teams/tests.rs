use crate::game_logic::TeamFactoryFixture as _;
use super::*;
use crate::game_logic::{KindOf, ObjectId, Player, Team, ThingTemplate};

/// A civilian whose authored LocomotorSet has SET_NORMAL and SET_WANDER
/// rows (C++ CivilianInfantry), with the Locomotor definitions admitted
/// into the receiving world before its Object content.
fn spawn_wander_civilian(logic: &mut GameLogic, name: &str, wander_radius: f32) -> ObjectId {
    let mut locomotors =
        game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(&format!(
            "Locomotor FixtureCivilianWalk\n Surfaces = GROUND\n Speed = 20\n Acceleration = 60\n TurnRate = 360\n Appearance = TWO_LEGS\nEnd\n\
             Locomotor FixtureCivilianWander\n Surfaces = GROUND\n Speed = 10\n Acceleration = 60\n TurnRate = 360\n Appearance = TWO_LEGS\n WanderAboutPointRadius = {wander_radius}\nEnd\n"
        ))
        .expect("civilian locomotors");
    logic
        .admit_locomotor_definitions(locomotors)
        .expect("locomotors admitted before Object content");
    crate::fixture_content::admit_fixture_objects(
        logic,
        &[crate::fixture_content::FixtureObject::new(name)
            .kind_of("INFANTRY CAN_BE_REPULSED")
            .field("Locomotor = SET_NORMAL FixtureCivilianWalk")
            .field("Locomotor = SET_WANDER FixtureCivilianWander")
            .module("Behavior = AIUpdateInterface FixtureBrain\nEnd")],
    );
    logic
        .create_object_for_player(name, 1, glam::Vec3::new(100.0, 0.0, 200.0))
        .expect("spawn wander civilian")
}

#[test]
fn wander_in_place_uses_loco_radius_and_repicks() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let id = spawn_wander_civilian(&mut logic, "CivilianInfantryWanderRadius", 50.0);
    assert!(logic.apply_unit_locomotor_set(id, "wander"));

    let origin = logic.host_object(id).unwrap().get_position();
    logic.test_host_wander_in_place(id, origin);
    let hop = logic
        .test_wander_in_place_hop(id)
        .expect("wander session started");
    // C++ AIStates.cpp:4661-4670 samples each horizontal axis separately.
    // WanderAboutPointRadius bounds a square, whose corners exceed a
    // circle of that radius; a radial test rejects valid C++ hops.
    let assert_hop = |hop: glam::Vec3| {
        for offset in [hop.x - origin.x, hop.z - origin.z] {
            assert!(
                offset.abs() <= 50.0 + 0.01,
                "hop {hop:?} axis offset {offset} exceeds authored radius 50"
            );
            let cells = offset / HOST_WANDER_CELL;
            assert!(
                (cells - cells.round()).abs() < 1.0e-4,
                "hop {hop:?} axis offset {offset} must be a whole cell"
            );
        }
        assert_eq!(hop.y, origin.y);
    };
    assert_hop(hop);

    logic.set_fixture_object_position(id, hop);
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(id) {
        obj.movement.target_position = None;
        obj.motion.navigation.requested_destination = None;
        obj.status.moving = false;
        obj.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.test_tick_host_wander_in_place();
    let next = logic
        .test_wander_in_place_hop(id)
        .expect("C++ never leaves wander-in-place until told");
    // The update branch repeats the same independent-axis sampling.
    assert_hop(next);
}

#[test]
fn wander_group_offset_zero_when_factor_non_positive() {
    let random = game_engine::common::random_value::SessionRandom::default();
    assert_eq!(sample_wander_group_offset(0.0, |lo, hi| random.next_int(lo, hi)), glam::Vec2::ZERO);
    assert_eq!(
        sample_wander_group_offset(-1.0, |lo, hi| random.next_int(lo, hi)),
        glam::Vec2::ZERO
    );
}

#[test]
fn wander_group_offset_is_cell_multiples_within_delta() {
    let factor = 2.0_f32;
    let delta = (factor + 0.5).floor() as i32;
    let random = game_engine::common::random_value::SessionRandom::default();
    let offset = sample_wander_group_offset(factor, |lo, hi| random.next_int(lo, hi));
    let cell = HOST_WANDER_CELL;
    for component in [offset.x, offset.y] {
        let cells = component / cell;
        assert!(
            (cells - cells.round()).abs() < 1.0e-4,
            "offset {component} must be a PATHFIND_CELL_SIZE_F multiple"
        );
        assert!(
            cells.abs() <= delta as f32 + 1.0e-4,
            "offset {component} outside leftover delta {delta}"
        );
    }
}

#[test]
fn wander_offsets_consume_the_borrowed_session_stream_only() {
    use game_engine::common::random_value::SessionRandom;

    let first = SessionRandom::default();
    let peer = SessionRandom::default();
    let first_reference = SessionRandom::default();
    let peer_reference = SessionRandom::default();
    first.seed_random(117);
    first_reference.seed_random(117);
    peer.seed_random(901);
    peer_reference.seed_random(901);

    let expected_first = sample_wander_group_offset(4.0, |lo, hi| first_reference.next_int(lo, hi));
    let expected_peer = sample_wander_group_offset(4.0, |lo, hi| peer_reference.next_int(lo, hi));
    let expected_first_again = sample_wander_group_offset(4.0, |lo, hi| first_reference.next_int(lo, hi));

    assert_eq!(sample_wander_group_offset(4.0, |lo, hi| first.next_int(lo, hi)), expected_first);
    assert_eq!(sample_wander_group_offset(4.0, |lo, hi| peer.next_int(lo, hi)), expected_peer);
    assert_eq!(
        sample_wander_group_offset(4.0, |lo, hi| first.next_int(lo, hi)),
        expected_first_again
    );
    assert_eq!(first.seed_words(), first_reference.seed_words());
    assert_eq!(peer.seed_words(), peer_reference.seed_words());
}

#[test]
fn host_wander_issue_path_offsets_goal_by_wander_width_factor() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let id = spawn_wander_civilian(&mut logic, "CivilianInfantryWanderWidth", 0.0);
    assert!(logic.apply_unit_locomotor_set(id, "wander"));
    let goal = glam::Vec3::new(400.0, 0.0, 500.0);
    let via = glam::Vec3::new(250.0, 0.0, 350.0);

    if let Some(obj) = logic.host_object_mut(id) {
        obj.motion.locomotor.wander_width_factor = 0.0;
        obj.movement.max_speed = 5.0;
    }
    logic.test_host_wander_issue_path(id, &[via, goal]);
    let unit = logic.host_object(id).unwrap();
    // The live target is the first path corner, not the final order goal
    // (world_paths.rs apply_computed_unit_path skips the starting node).
    // Assert both canonical final goal and retained intermediate waypoint.
    let exact = unit.motion.navigation.requested_destination.expect("zero-factor final goal");
    assert_eq!(unit.movement.path.last().copied(), Some(goal));
    assert!(unit.movement.path.iter().any(|point| *point == via));
    assert_eq!(
        unit.movement.target_position,
        unit.movement
            .path
            .get(unit.movement.path.cursor_ordinal(&unit.movement.path_cursor))
            .copied()
    );
    assert!(
        host_wander_horiz_dist_sq(exact, goal) < 0.01,
        "WanderWidthFactor 0 must keep the exact leftover goal, got {exact:?}"
    );

    if let Some(obj) = logic.host_object_mut(id) {
        obj.motion.locomotor.wander_width_factor = 2.0;
    }
    let seed = logic.timing.logic_random.seed_words();
    let expected = sample_wander_group_offset(2.0, |lo, hi| logic.timing.logic_random.next_int(lo, hi));
    logic.timing.logic_random.set_seed_words(seed);
    // C++ privateWander clears/re-enters the state for each order. Issue
    // this changed route in the same frame: a prior path timestamp must
    // not make the replacement reuse the zero-width route.
    logic.test_host_wander_issue_path(id, &[via, goal]);
    let unit = logic.host_object(id).unwrap();
    let dest = unit.motion.navigation.requested_destination.expect("offset final goal");
    let want = apply_wander_group_offset(goal, expected);
    assert_eq!(unit.movement.path.last().copied(), Some(want));
    assert!(
        unit.movement.path.iter()
            .any(|point| *point == apply_wander_group_offset(via, expected))
    );
    assert_eq!(
        unit.movement.target_position,
        unit.movement
            .path
            .get(unit.movement.path.cursor_ordinal(&unit.movement.path_cursor))
            .copied()
    );
    assert!(
        host_wander_horiz_dist_sq(dest, want) < 0.01,
        "leftover group offset dest {dest:?} != {want:?} (offset {expected:?})"
    );
    assert!(logic.test_wander_path_active(id));
}

#[test]
fn wander_path_clears_adjust_for_aircraft() {
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Raptor");
    tmpl.add_kind_of(KindOf::Aircraft);
    let id = ObjectId(77);
    let mut air = crate::game_logic::object::Object::new(tmpl, id, Team::USA);
    air.set_adjust_destinations(true);
    air.movement.max_speed = 10.0;
    logic.objects.insert(id, air);
    logic.test_host_wander_issue_path(id, &[glam::Vec3::new(80.0, 0.0, 0.0)]);
    assert!(
        !logic.host_object(id).unwrap().adjust_destinations(),
        "aircraft wander must not adjust the goal"
    );
}

fn spawn_flagged_repulsor(logic: &mut GameLogic, id: ObjectId, pos: glam::Vec3) {
    let mut tmpl = ThingTemplate::new("WanderRepulsorThreat");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.add_kind_of(KindOf::Attackable);
    let mut enemy = crate::game_logic::object::Object::new(tmpl, id, Team::GLA);
    enemy.set_position(pos);
    enemy.set_status_repulsor(true);
    logic.objects.insert(id, enemy);
}

#[test]
fn wander_in_place_bails_on_repulsor_mid_hop() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    logic.set_enable_repulsors(true);
    let id = spawn_wander_civilian(&mut logic, "CivilianInfantryWanderBail", 50.0);
    assert!(logic.apply_unit_locomotor_set(id, "wander"));
    let origin = logic.host_object(id).unwrap().get_position();
    if let Some(obj) = logic.host_object_mut(id) {
        obj.sensors.vision.vision_range = 200.0;
        obj.movement.max_speed = 5.0;
    }
    logic.test_host_wander_in_place(id, origin);
    let hop = logic
        .test_wander_in_place_hop(id)
        .expect("wander session started");
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(id) {
        obj.set_ai_state(
            AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        obj.status.moving = true;
        obj.movement.target_position = Some(hop);
        obj.motion.navigation.requested_destination = Some(hop);
    }
    spawn_flagged_repulsor(
        &mut logic,
        ObjectId(4229),
        glam::Vec3::new(origin.x + 20.0, 0.0, origin.z),
    );

    logic.test_tick_host_wander_in_place();
    assert!(
        !logic.test_wander_in_place_active(id),
        "leftover find_closest_repulsor must drop mid-hop wander"
    );
    let civ = logic.host_object(id).expect("civ");
    assert_eq!(civ.motion.movement_yield.move_away_from, Some(ObjectId(4229)));
    assert!(civ.motion.movement_yield.move_away_frames > 0);
    assert!(
        civ.orders.is_panicking,
        "leftover-bail must enter MOVE_AWAY_FROM_REPULSORS"
    );
}

#[test]
fn wander_path_bails_on_repulsor_mid_hop() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    logic.set_enable_repulsors(true);
    let id = spawn_wander_civilian(&mut logic, "CivilianInfantryWanderPathBail", 0.0);
    if let Some(obj) = logic.host_object_mut(id) {
        obj.sensors.vision.vision_range = 200.0;
        obj.movement.max_speed = 5.0;
        obj.motion.locomotor.wander_width_factor = 0.0;
    }
    let origin = logic.host_object(id).unwrap().get_position();
    let goal = glam::Vec3::new(origin.x + 200.0, origin.y, origin.z);
    logic.test_host_wander_issue_path(id, &[goal]);
    assert!(logic.test_wander_path_active(id));
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(id) {
        obj.set_ai_state(
            AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        obj.status.moving = true;
    }
    spawn_flagged_repulsor(
        &mut logic,
        ObjectId(4230),
        glam::Vec3::new(origin.x + 15.0, 0.0, origin.z),
    );

    logic.test_tick_host_wander_in_place();
    assert!(
        !logic.test_wander_path_active(id),
        "mid-hop path wander must leftover-bail on repulsor"
    );
    let civ = logic.host_object(id).expect("civ");
    assert_eq!(civ.motion.movement_yield.move_away_from, Some(ObjectId(4230)));
    assert!(civ.orders.is_panicking);
}

fn w25_guard_weapon() -> crate::game_logic::Weapon {
    crate::game_logic::Weapon {
        range: 400.0,
        can_target_ground: true,
        can_target_air: true,
        ..Default::default()
    }
}

fn w25_spawn_fighter(
    logic: &mut GameLogic,
    id: ObjectId,
    name: &str,
    team: Team,
    pos: glam::Vec3,
) {
    let mut tmpl = ThingTemplate::new(name);
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.add_kind_of(KindOf::Attackable);
    let mut obj = crate::game_logic::object::Object::new(tmpl, id, team);
    obj.set_position(pos);
    obj.sensors.vision.vision_range = 200.0;
    crate::fixture_content::arm_with_stats(&mut obj, w25_guard_weapon());
    logic.objects.insert(id, obj);
}

#[test]
fn guard_inner_skips_off_map_same_map_status() {
    // C++ PartitionFilterSameMapStatus: on-map guard ignores off-map cargo/A10.
    let mut logic = GameLogic::new();
    let gid = ObjectId(25091);
    let off_id = ObjectId(25092);
    let on_id = ObjectId(25093);
    w25_spawn_fighter(&mut logic, gid, "W25GuardOn", Team::China, glam::Vec3::ZERO);
    w25_spawn_fighter(
        &mut logic,
        off_id,
        "W25CargoOff",
        Team::USA,
        glam::Vec3::new(-300.0, 80.0, 0.0),
    );
    w25_spawn_fighter(
        &mut logic,
        on_id,
        "W25RangerOn",
        Team::USA,
        glam::Vec3::new(40.0, 0.0, 0.0),
    );
    let found = logic.scan_guard_inner_target_for_test(
        gid,
        Team::China,
        glam::Vec3::ZERO,
        200.0,
        false,
        false,
        false,
        None,
    );
    assert_eq!(found, Some(on_id), "off-map candidate must lose to on-map");
}

#[test]
fn guard_inner_acquire_uses_from_center_2d() {
    // C++ getClosestObject(..., FROM_CENTER_2D): height is ignored.
    let mut logic = GameLogic::new();
    let gid = ObjectId(25094);
    let flyer = ObjectId(25095);
    let ground = ObjectId(25096);
    w25_spawn_fighter(&mut logic, gid, "W25Guard2d", Team::China, glam::Vec3::ZERO);
    w25_spawn_fighter(
        &mut logic,
        flyer,
        "W25Comanche",
        Team::USA,
        glam::Vec3::new(20.0, 180.0, 0.0),
    );
    if let Some(o) = logic.objects.get_mut(&flyer) {
        o.status.airborne_target = true;
    }
    w25_spawn_fighter(
        &mut logic,
        ground,
        "W25GroundFar",
        Team::USA,
        glam::Vec3::new(80.0, 0.0, 0.0),
    );
    let found = logic.scan_guard_inner_target_for_test(
        gid,
        Team::China,
        glam::Vec3::ZERO,
        200.0,
        false,
        false,
        false,
        None,
    );
    assert_eq!(
        found,
        Some(flyer),
        "high flyer closer in XZ must beat farther ground unit"
    );
    assert!(
        20.0f32 * 20.0 < 80.0f32 * 80.0,
        "sanity: flyer XZ closer than ground"
    );
}

#[test]
fn guard_area_scan_skips_when_trigger_stamp_expired() {
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;
    let trigger = PolygonTrigger::new(
        25097,
        AsciiString::from("W25GuardAreaStamp"),
        vec![
            ICoord3D::new(-50, -50, 0),
            ICoord3D::new(50, -50, 0),
            ICoord3D::new(50, 50, 0),
            ICoord3D::new(-50, 50, 0),
        ],
    );
    let mut logic = GameLogic::new();
    let gid = ObjectId(25098);
    let eid = ObjectId(25099);
    w25_spawn_fighter(
        &mut logic,
        gid,
        "W25AreaGuard",
        Team::China,
        glam::Vec3::ZERO,
    );
    w25_spawn_fighter(
        &mut logic,
        eid,
        "W25AreaEnemy",
        Team::USA,
        glam::Vec3::new(10.0, 0.0, 10.0),
    );
    logic.timing.frame = 1;
    let first = logic.scan_guard_inner_target_for_test(
        gid,
        Team::China,
        glam::Vec3::ZERO,
        80.0,
        false,
        false,
        false,
        Some(&trigger),
    );
    assert_eq!(first, Some(eid), "fresh occupancy must scan");
    let rate = logic.host_guard_enemy_scan_rate();
    logic.timing.frame = 1 + rate + 5;
    let second = logic.scan_guard_inner_target_for_test(
        gid,
        Team::China,
        glam::Vec3::ZERO,
        80.0,
        false,
        false,
        false,
        Some(&trigger),
    );
    assert!(
        second.is_none(),
        "C++ lookForInnerTarget returns false after stamp+scan_rate"
    );
}

#[test]
fn guard_inner_skips_neutral_civilians_and_tech() {
    // C++ PartitionFilterRelationship ALLOW_ENEMIES: Neutral is never
    // auto-acquired. is_targetable_by_enemy_of(team) used to treat
    // Neutral != China as hostile.
    let mut logic = GameLogic::new();
    let gid = ObjectId(25120);
    let civ = ObjectId(25121);
    let derrick = ObjectId(25122);
    let enemy = ObjectId(25123);
    w25_spawn_fighter(&mut logic, gid, "W25GuardN", Team::China, glam::Vec3::ZERO);
    w25_spawn_fighter(
        &mut logic,
        civ,
        "W25Civilian",
        Team::Neutral,
        glam::Vec3::new(12.0, 0.0, 0.0),
    );
    w25_spawn_fighter(
        &mut logic,
        derrick,
        "W25OilDerrick",
        Team::Neutral,
        glam::Vec3::new(18.0, 0.0, 0.0),
    );
    w25_spawn_fighter(
        &mut logic,
        enemy,
        "W25Ranger",
        Team::USA,
        glam::Vec3::new(50.0, 0.0, 0.0),
    );
    let found = logic.scan_guard_inner_target_for_test(
        gid,
        Team::China,
        glam::Vec3::ZERO,
        200.0,
        false,
        false,
        false,
        None,
    );
    assert_eq!(
        found,
        Some(enemy),
        "closer Neutral civilian/tech must not beat farther Enemy"
    );
    logic.objects.remove(&enemy);
    let only_neutral = logic.scan_guard_inner_target_for_test(
        gid,
        Team::China,
        glam::Vec3::ZERO,
        200.0,
        false,
        false,
        false,
        None,
    );
    assert_eq!(
        only_neutral, None,
        "Neutral civilians/tech must not be auto-acquired"
    );
}

#[test]
fn guard_inner_skips_undetected_defector() {
    // C++ lookForInnerTarget ALLOW_ENEMIES uses getRelationship.
    let mut logic = GameLogic::new();
    let gid = ObjectId(25130);
    let def_id = ObjectId(25131);
    let live = ObjectId(25132);
    w25_spawn_fighter(
        &mut logic,
        gid,
        "W25GuardDef",
        Team::China,
        glam::Vec3::ZERO,
    );
    w25_spawn_fighter(
        &mut logic,
        def_id,
        "W25FlashDefector",
        Team::USA,
        glam::Vec3::new(20.0, 0.0, 0.0),
    );
    if let Some(o) = logic.objects.get_mut(&def_id) {
        o.begin_undetected_defection(0, 30, false);
    }
    w25_spawn_fighter(
        &mut logic,
        live,
        "W25LiveEnemy",
        Team::USA,
        glam::Vec3::new(60.0, 0.0, 0.0),
    );
    let found = logic.scan_guard_inner_target_for_test(
        gid,
        Team::China,
        glam::Vec3::ZERO,
        200.0,
        false,
        false,
        false,
        None,
    );
    assert_eq!(
        found,
        Some(live),
        "closer undetected defector must lose to farther Enemy"
    );
}

#[test]
fn guard_retaliate_inner_skips_neutral_civilians() {
    let mut logic = GameLogic::new();
    // These scan fixtures admit AIUpdate plus explicit authored factors.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_human: 1.1,
        guard_inner_modifier_ai: 1.8,
        ..Default::default()
    });
    let id = ObjectId(25124);
    let civ = ObjectId(25125);
    let enemy = ObjectId(25126);
    w25_spawn_fighter(&mut logic, id, "W25RetN", Team::USA, glam::Vec3::ZERO);
    if let Some(o) = logic.objects.get_mut(&id) {
        o.template_mut()
            .set_authored_ai_update_interface(Some(true));
        o.set_guard_retaliate_anchor(Some(glam::Vec3::ZERO));
    }
    w25_spawn_fighter(
        &mut logic,
        civ,
        "W25RetCiv",
        Team::Neutral,
        glam::Vec3::new(10.0, 0.0, 0.0),
    );
    w25_spawn_fighter(
        &mut logic,
        enemy,
        "W25RetEnemy",
        Team::GLA,
        glam::Vec3::new(40.0, 0.0, 0.0),
    );
    assert_eq!(
        logic.scan_guard_retaliate_inner_for_test(id),
        Some(enemy),
        "retaliate inner must leftover-filter Enemies, not Neutral"
    );
    logic.objects.remove(&enemy);
    assert_eq!(
        logic.scan_guard_retaliate_inner_for_test(id),
        None,
        "Neutral civilian must not be retaliate-acquired"
    );
}

#[test]
fn guard_retaliate_inner_skips_off_map_and_uses_2d() {
    let mut logic = GameLogic::new();
    // These scan fixtures admit AIUpdate plus explicit authored factors.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_human: 1.1,
        guard_inner_modifier_ai: 1.8,
        ..Default::default()
    });
    let id = ObjectId(25100);
    let off_id = ObjectId(25101);
    let on_id = ObjectId(25102);
    w25_spawn_fighter(&mut logic, id, "W25RetOn", Team::USA, glam::Vec3::ZERO);
    if let Some(o) = logic.objects.get_mut(&id) {
        o.template_mut()
            .set_authored_ai_update_interface(Some(true));
        o.set_guard_retaliate_anchor(Some(glam::Vec3::ZERO));
        o.owner_player_id = Some(0);
    }
    logic.add_player(Player::new(0, Team::USA, "Human", true));
    w25_spawn_fighter(
        &mut logic,
        off_id,
        "W25A10Off",
        Team::GLA,
        glam::Vec3::new(-280.0, 120.0, 0.0),
    );
    w25_spawn_fighter(
        &mut logic,
        on_id,
        "W25OnMap",
        Team::GLA,
        glam::Vec3::new(30.0, 0.0, 0.0),
    );
    assert_eq!(
        logic.scan_guard_retaliate_inner_for_test(id),
        Some(on_id),
        "retaliate must ignore off-map strike aircraft"
    );
}

#[test]
fn guard_retaliate_rescan_uses_team_attack_common_target() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    let id = ObjectId(25103);
    let dead = ObjectId(25104);
    let near = ObjectId(25105);
    let shared = ObjectId(25106);
    w25_spawn_fighter(&mut logic, id, "W25RetCommon", Team::USA, glam::Vec3::ZERO);
    if let Some(o) = logic.objects.get_mut(&id) {
        o.owner_player_id = Some(1);
        o.identity.team_instance_name = "USA_RetaliateSquad".into();
        o.begin_guard_retaliate(
            dead,
            Some(glam::Vec3::ZERO),
            None,
            logic.timing.frame,
            &mut logic.events.attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    w25_spawn_fighter(
        &mut logic,
        dead,
        "W25DeadVic",
        Team::GLA,
        glam::Vec3::new(8.0, 0.0, 0.0),
    );
    logic.objects.get_mut(&dead).unwrap().status.destroyed = true;
    logic.objects.get_mut(&dead).unwrap().active_body_ledger.health.current = 0.0;
    w25_spawn_fighter(
        &mut logic,
        near,
        "W25NearLocal",
        Team::GLA,
        glam::Vec3::new(15.0, 0.0, 0.0),
    );
    w25_spawn_fighter(
        &mut logic,
        shared,
        "W25TeamVictim",
        Team::GLA,
        glam::Vec3::new(60.0, 0.0, 0.0),
    );
    logic.bind_common_target_fixture(id, "USA_RetaliateSquad");
    logic.set_fixture_common_target(id, shared);
    let scan_deadline = logic.timing.frame;
    logic
        .unit_ai_runtime_mut(id)
        .expect("unit")
        .set_guard_scan_deadline(Some(scan_deadline));
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    assert_eq!(
        logic.objects[&id].guard_retaliate_victim(),
        Some(shared),
        "C++ lookForInnerTarget must seed nemesis from team common target first"
    );
}

#[test]
fn team_merge_rewrites_live_team_instance_name() {
    let mut logic = GameLogic::new();
    logic.add_player(
        Player::new(1, Team::USA, "PlyrAmerica", true).with_script_identity("PlyrAmerica"),
    );
    let mut tmpl = ThingTemplate::new("W29MergeRanger");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.set_health(100.0);
    logic.definitions.templates.insert("W29MergeRanger".into(), tmpl);

    let a = logic
        .create_object(
            "W29MergeRanger",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("src a");
    let b = logic
        .create_object(
            "W29MergeRanger",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 10.0),
        )
        .expect("src b");
    let keep = logic
        .create_object(
            "W29MergeRanger",
            Team::USA,
            glam::Vec3::new(40.0, 0.0, 10.0),
        )
        .expect("dest keep");
    if let Some(obj) = logic.host_object_mut(a) {
        obj.owner_player_id = Some(1);
        obj.identity.team_instance_name = "USA_SrcSquad".into();
    }
    if let Some(obj) = logic.host_object_mut(b) {
        obj.owner_player_id = Some(1);
        obj.identity.team_instance_name = "USA_SrcSquad".into();
    }
    if let Some(obj) = logic.host_object_mut(keep) {
        obj.owner_player_id = Some(1);
        obj.identity.team_instance_name = "USA_DestSquad".into();
    }

    for name in ["USA_SrcSquad", "USA_DestSquad"] {
        logic
            .team_factory
            .lock()
            .unwrap()
            .init_team_owned(name.into(), "PlyrAmerica".into(), true, None, Some(1))
            .unwrap();
    }
    for id in [a, b, keep] {
        logic.activate_team_for_host_object(id);
    }
    logic
        .merge_owned_script_team("USA_SrcSquad", "USA_DestSquad", None, None, None)
        .unwrap();

    assert_eq!(logic.objects[&a].identity.team_instance_name, "USA_DestSquad");
    assert_eq!(logic.objects[&b].identity.team_instance_name, "USA_DestSquad");
    assert_eq!(logic.objects[&keep].identity.team_instance_name, "USA_DestSquad");
    let dest = logic.host_script_team_census_member_ids("USA_DestSquad");
    assert!(dest.contains(&a.0) && dest.contains(&b.0) && dest.contains(&keep.0));
    assert!(
        logic
            .host_script_team_census_member_ids("USA_SrcSquad")
            .is_empty(),
        "census must follow rewritten team_instance_name"
    );
}

#[test]
fn team_load_transports_enters_live_transport() {
    use crate::game_logic::AIState;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "PlyrAmerica", true));
    let mut ranger = ThingTemplate::new("Scr2LoadRanger");
    ranger.add_kind_of(KindOf::Infantry);
    ranger.set_health(100.0);
    ranger.transport.transport_slot_count = Some(1);
    logic.definitions.templates.insert("Scr2LoadRanger".into(), ranger);
    let mut humvee = ThingTemplate::new("Scr2LoadHumvee");
    humvee.add_kind_of(KindOf::Vehicle);
    humvee.add_kind_of(KindOf::Transport);
    humvee.set_health(400.0);
    logic.definitions.templates.insert("Scr2LoadHumvee".into(), humvee);

    let infantry = logic
        .create_object(
            "Scr2LoadRanger",
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 50.0),
        )
        .expect("infantry");
    if let Some(obj) = logic.host_object_mut(infantry) {
        obj.owner_player_id = Some(1);
        obj.identity.team_instance_name = "USA_Convoy".into();
    }
    let transport = logic
        .create_object(
            "Scr2LoadHumvee",
            Team::USA,
            glam::Vec3::new(80.0, 0.0, 50.0),
        )
        .expect("transport");
    if let Some(obj) = logic.host_object_mut(transport) {
        obj.owner_player_id = Some(1);
        obj.identity.team_instance_name = "USA_Convoy".into();
        obj.transit.passengers.max_transport = 8;
    }

    logic
        .host_script_team_load_transport_roster(vec![infantry.0, transport.0])
        .unwrap();

    let infantry = logic.host_object(infantry).expect("infantry after");
    assert_eq!(
        infantry.targeting.target,
        Some(transport),
        "aiEnter leftover solver pair"
    );
    assert_eq!(infantry.ai_state(), AIState::Entering);
}

#[test]
fn named_fire_weapon_follows_live_waypoint_path() {
    use crate::game_logic::Weapon;
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;
    use glam::Vec3 as Coord3D;
    use game_engine::map_data::{MapData, MapWaypoint};
    use gamelogic::weapon::WeaponTemplate;

    ensure_host_weapon_store();
    let _ = gamelogic::weapon::with_weapon_store_mut(|store| {
        let mut template = store
            .find_weapon_template("ScudStormWeapon")
            .map(|wt| (**wt).clone())
            .unwrap_or_else(|| WeaponTemplate::new("ScudStormWeapon".to_string()));
        template.capable_of_following_waypoint = true;
        store.add_weapon_template(template);
    });

    let mut data = MapData::new();
    data.width = 16;
    data.height = 16;
    data.heightmap = vec![0; 256];
    data.waypoints.push(MapWaypoint {
        id: 1,
        name: "Scr2Path1".into(),
        location: Coord3D {
            x: 50.0,
            y: 50.0,
            z: 0.0,
        },
        path_label1: "Scr2Cruise".into(),
        path_label2: String::new(),
        path_label3: String::new(),
        bi_directional: false,
    });
    data.waypoints.push(MapWaypoint {
        id: 2,
        name: "Scr2Path2".into(),
        location: Coord3D {
            x: 200.0,
            y: 50.0,
            z: 0.0,
        },
        path_label1: "Scr2Cruise".into(),
        path_label2: String::new(),
        path_label3: String::new(),
        bi_directional: false,
    });
    data.waypoint_links.push((1, 2));
    let mut logic = GameLogic::new();
    // C++ loads Locomotor.ini before Object INI: a missile follows a
    // waypoint path only through its authored Locomotor.
    {
        let mut locomotors =
            game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
        locomotors
            .apply_source(
                "Locomotor Scr2MissileFlight\n Surfaces = AIR\n Speed = 225\n MinSpeed = 120\n Acceleration = 675\n Braking = 0\n TurnRate = 100\n MaxThrustAngle = 45\n AllowAirborneMotiveForce = Yes\n Appearance = THRUST\nEnd\n",
            )
            .expect("authored missile locomotor");
        logic
            .admit_locomotor_definitions(locomotors)
            .expect("locomotor admitted before Object content");
    }
    logic
        .services.world_services
        .terrain()
        .write()
        .expect("owned terrain")
        .map_state_mut().admit_geometry(data).unwrap();
    // WeaponSet.cpp findWaypointFollowingCapableWeapon accepts only weapons
    // authoring CapableOfFollowingWaypoints (Weapon.cpp:213), as retail's
    // ScudStormWeapon does.
    // ScriptActions doNamedFireWeaponFollowingWaypointPath force-fires the
    // current Weapon and routes its last shot projectile, so the launcher
    // needs an authored projectile weapon in this world.
    {
        use crate::assets::ini_template_loader::{
            WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
        };
        let mut rows = std::collections::HashMap::new();
        assert_eq!(
            parse_weapon_definitions_ini_into(
                &mut rows,
                "Weapon ScudStormWeapon\n  PrimaryDamage = 1\n  PrimaryDamageRadius = 0\n  AttackRange = 1000\n  DamageType = EXPLOSION\n  ProjectileObject = Scr2ScudMissile\n  WeaponSpeed = 30\n  DelayBetweenShots = 0\n  ClipSize = 1\n  ClipReloadTime = 0\n  PreAttackDelay = 0\n  AntiGround = Yes\n  CapableOfFollowingWaypoints = Yes\nEnd\n",
                WeaponDefinitionLoadType::Normal,
            ),
            1
        );
        let mut parser = crate::assets::ini_parser::IniParser::new();
        parser
            .parse_ini_content(
                "Object Scr2ScudMissile\n KindOf = PROJECTILE BALLISTIC_MISSILE\n Body = ActiveBody BodyTag\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = PhysicsBehavior PhysicsTag\n  Mass = 1\n End\n Locomotor = SET_NORMAL Scr2MissileFlight\n Behavior = MissileAIUpdate FlightTag\n  TryToFollowTarget = No\n  FuelLifetime = 5000\n  IgnitionDelay = 0\n End\nEnd",
                "scr2-scud-missile.ini",
            )
            .unwrap();
        let objects: Vec<_> = parser
            .get_all_definitions()
            .iter()
            .map(|(name, row)| (name.clone(), row.clone()))
            .collect();
        logic
            .admit_weapon_content_snapshot(
                rows.into_values().map(|row| (row.name.clone(), row)).collect(),
                &objects,
            )
            .unwrap();
    }
    // forceFire creates the ProjectileObject through the world's
    // ThingFactory, so the launcher and its missile are admitted Object
    // templates (PROJECTILE KindOf, MissileAIUpdate), not host stubs.
    logic
        .admit_object_ini_sources([(
            "scr2-scud-objects.ini".to_owned(),
            "Object Scr2ScudMissile\n KindOf = PROJECTILE BALLISTIC_MISSILE\n Body = ActiveBody BodyTag\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = PhysicsBehavior PhysicsTag\n  Mass = 1\n End\n Locomotor = SET_NORMAL Scr2MissileFlight\n Behavior = MissileAIUpdate FlightTag\n  TryToFollowTarget = No\n  FuelLifetime = 5000\n  IgnitionDelay = 0\n End\nEnd\nObject Scr2ScudLauncher\n KindOf = VEHICLE\n WeaponSet\n  Conditions = None\n  Weapon = PRIMARY ScudStormWeapon\n End\n Body = ActiveBody BodyTag\n  MaxHealth = 400\n  InitialHealth = 400\n End\nEnd\n".to_owned(),
        )])
        .expect("admit authored Scr2Scud objects");
    assert!(logic
        .create_projectile_for_controller_with_effects(
            "Scr2ScudMissile",
            u32::MAX,
            glam::Vec3::ZERO,
            &mut Default::default(),
        )
        .expect("absent player is not an error")
        .is_none());
    logic.add_player(Player::new(1, Team::USA, "PlyrAmerica", true));

    let id = logic
        .create_object(
            "Scr2ScudLauncher",
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 50.0),
        )
        .expect("launcher");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.owner_player_id = Some(1);
        obj.identity.name = "NamedScud".into();
        assert_eq!(obj.authored_weapon_name_for_slot(0), Some("ScudStormWeapon"));
    }

    // C++ seeds named requests on the interpreter's first update, after
    // map actors have their authored names. Exercise that phase before
    // asking the live named-weapon command to resolve the launcher.
    let engine = crate::game_logic::detached_script_interpreter();
    assert_eq!(logic.host_object_id_by_script_name("NamedScud"), None);
    logic
        .advance_script_frame_with(&engine)
        .expect("first receiving script update");
    assert_eq!(logic.host_object_id_by_script_name("NamedScud"), Some(id));

    logic.host_script_named_fire_weapon_following_path_with_effects(
        "NamedScud",
        "Scr2Cruise",
        &mut Default::default(),
    ).expect("fire waypoint projectile");

    let proj = logic
        .host_objects()
        .registered_values()
        .find(|obj| obj.is_kind_of(KindOf::Projectile) && obj.work.producer_id == Some(id))
        .expect("leftover forceFire live projectile");
    assert_eq!(proj.motion.navigation.formation_id, 0, "leaveGroup");
    let dest = proj
        .motion.navigation.requested_destination
        .or(proj.movement.target_position)
        .or_else(|| proj.movement.path.last().copied());
    assert!(
        dest.is_some_and(|p| (p.x - 200.0).abs() < 1.0 && (p.z - 50.0).abs() < 1.0),
        "projectile follows leftover waypoint path, dest={dest:?}"
    );
}
