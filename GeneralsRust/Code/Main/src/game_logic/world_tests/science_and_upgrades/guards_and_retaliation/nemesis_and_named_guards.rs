use super::*;

#[test]
fn tn_guard_nemesis_uses_tunnel_attack_goal() {
    // C++ AITNGuardIdleState::lookForInnerTarget: tunnel getAI()->getGoalObject()
    // ENEMIES become the shared nemesis even when the tunnel took no damage.
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = guard_test_world();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.alliance_team = 0;
    let mut gla = Player::new(1, Team::GLA, "GLA AI", false);
    gla.alliance_team = 1;
    logic.add_player(usa);
    logic.add_player(gla);

    let tnl = create_test_tunnel_network(&mut logic, glam::Vec3::ZERO);
    if let Some(o) = logic.host_object_mut(tnl) {
        o.owner_player_id = Some(1);
    }

    let mut rebel = ThingTemplate::new("GLARebelGoal");
    rebel.set_authored_ai_update_interface(Some(true));
    rebel
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic.definitions.templates.insert("GLARebelGoal".into(), rebel);
    let uid = logic
        .create_object("GLARebelGoal", Team::GLA, glam::Vec3::new(1.0, 0.0, 0.0))
        .expect("rebel");
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(uid) {
        u.owner_player_id = Some(1);
        u.set_guard_target_data(Some(tnl));
        arm_guard(u);
        u.identity.team_instance_name = "GLA_TunnelGuard".into();
        u.set_contained_by_with_partition_owner(Some(tnl), true, fixture_partition_u);
    }

    let mut et = ThingTemplate::new("USARangerGoal");
    et.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic.definitions.templates.insert("USARangerGoal".into(), et);
    let eid = logic
        .create_object("USARangerGoal", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("enemy");
    if let Some(e) = logic.host_object_mut(eid) {
        e.owner_player_id = Some(0);
    }

    let gla_key = logic
        .host_object(tnl)
        .map(|o| o.tunnel_system_key())
        .expect("tn key");
    logic.economy.infrastructure.tunnel_network.on_tunnel_created(gla_key, tnl);
    assert!(logic.economy.infrastructure.tunnel_network.record_enter(gla_key, uid, tnl));

    logic.objects.get_mut(&tnl).unwrap().targeting.target = Some(eid);
    let _ = logic.update_support_states(&[tnl, uid, eid], 1.0 / 30.0);
    assert_eq!(
        logic
            .economy.infrastructure.tunnel_network
            .get_cur_nemesis_id(gla_key, logic.timing.frame),
        Some(eid),
        "tunnel getGoalObject must become the shared nemesis"
    );
    assert!(
        logic.host_object(uid).unwrap().transit.contained_by.is_none(),
        "pool must sally against the tunnel's attack victim"
    );
}

#[test]
fn tn_guard_nemesis_skips_no_effect_and_stale_scan() {
    // C++ TunnelContain::update (TunnelContain.cpp:466): lastDamageTimestamp +
    // LOGICFRAMES_PER_SECOND > getFrame() (30 frames, not GuardEnemyScanRate).
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = guard_test_world();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.alliance_team = 0;
    let mut gla = Player::new(1, Team::GLA, "GLA AI", false);
    gla.alliance_team = 1;
    logic.add_player(usa);
    logic.add_player(gla);

    let tnl = create_test_tunnel_network(&mut logic, glam::Vec3::ZERO);
    if let Some(o) = logic.host_object_mut(tnl) {
        o.owner_player_id = Some(1);
    }

    let mut et = ThingTemplate::new("StatusDmgSrc");
    et.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic.definitions.templates.insert("StatusDmgSrc".into(), et);
    let eid = logic
        .create_object("StatusDmgSrc", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("enemy");
    if let Some(e) = logic.host_object_mut(eid) {
        e.owner_player_id = Some(0);
    }

    let gla_key = logic
        .host_object(tnl)
        .map(|o| o.tunnel_system_key())
        .expect("tn key");
    logic.economy.infrastructure.tunnel_network.on_tunnel_created(gla_key, tnl);

    {
        let o = logic.objects.get_mut(&tnl).unwrap();
        o.condition.damage.last_damage_source = Some(eid);
        o.active_body_ledger.last_damage_timestamp = Some(logic.timing.frame);
        o.active_body_ledger.last_damage_info_type = Some(DamageType::Status);
    }
    let _ = logic.update_support_states(&[tnl, eid], 1.0 / 30.0);
    assert!(
        logic
            .economy.infrastructure.tunnel_network
            .get_cur_nemesis_id(gla_key, logic.timing.frame)
            .is_none(),
        "no-effect (status) damage must not rally the tunnel-guard pool"
    );

    // Damage older than GuardEnemyScanRate (15) but within LOGICFRAMES_PER_SECOND (30)
    // must still reach TunnelTracker::updateNemesis (TunnelContain.cpp:466).
    let scan_rate = logic.host_guard_enemy_scan_rate().max(1);
    let one_sec = game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
    assert!(scan_rate < one_sec);
    logic.timing.frame = one_sec;
    {
        let o = logic.objects.get_mut(&tnl).unwrap();
        o.active_body_ledger.last_damage_info_type = Some(DamageType::Bullet);
        o.active_body_ledger.last_damage_timestamp = Some(0);
    }
    let _ = logic.update_support_states(&[tnl, eid], 1.0 / 30.0);
    assert!(
        logic
            .economy.infrastructure.tunnel_network
            .get_cur_nemesis_id(gla_key, logic.timing.frame)
            .is_none(),
        "stale last-damage at or past LOGICFRAMES_PER_SECOND (30) must not write nemesis"
    );

    logic.timing.frame = scan_rate + 5;
    {
        let o = logic.objects.get_mut(&tnl).unwrap();
        o.active_body_ledger.last_damage_timestamp = Some(0);
    }
    let _ = logic.update_support_states(&[tnl, eid], 1.0 / 30.0);
    assert_eq!(
        logic
            .economy.infrastructure.tunnel_network
            .get_cur_nemesis_id(gla_key, logic.timing.frame),
        Some(eid),
        "damage between GuardEnemyScanRate (15) and LOGICFRAMES_PER_SECOND (30) must write nemesis"
    );

    logic.economy.infrastructure.tunnel_network.clear_nemesis(gla_key);
    logic.timing.frame = one_sec;
    {
        let o = logic.objects.get_mut(&tnl).unwrap();
        o.active_body_ledger.last_damage_timestamp = Some(1);
    }
    let _ = logic.update_support_states(&[tnl, eid], 1.0 / 30.0);
    assert_eq!(
        logic
            .economy.infrastructure.tunnel_network
            .get_cur_nemesis_id(gla_key, logic.timing.frame),
        Some(eid),
        "fresh health-damaging hit inside LOGICFRAMES_PER_SECOND must write nemesis"
    );
}

#[test]
fn tn_guard_nemesis_rejects_unattackable_damager() {
    // C++ lookForInnerTarget: getAbleToAttackSpecificObject(
    // ATTACK_TUNNEL_NETWORK_GUARD) — Unattackable must not hijack the slot.
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = guard_test_world();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA AI", false));

    let tnl = create_test_tunnel_network(&mut logic, glam::Vec3::ZERO);
    if let Some(o) = logic.host_object_mut(tnl) {
        o.owner_player_id = Some(1);
    }

    let mut rebel = ThingTemplate::new("GLARebelGate");
    rebel.set_authored_ai_update_interface(Some(true));
    rebel
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic.definitions.templates.insert("GLARebelGate".into(), rebel);
    let uid = logic
        .create_object("GLARebelGate", Team::GLA, glam::Vec3::new(1.0, 0.0, 0.0))
        .expect("rebel");
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(uid) {
        u.owner_player_id = Some(1);
        u.set_guard_target_data(Some(tnl));
        arm_guard(u);
        u.identity.team_instance_name = "GLA_TunnelGate".into();
        u.set_contained_by_with_partition_owner(Some(tnl), true, fixture_partition_u);
    }

    let mut et = ThingTemplate::new("UnattackableSrc");
    et.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Unattackable)
        .set_health(100.0);
    logic.definitions.templates.insert("UnattackableSrc".into(), et);
    let eid = logic
        .create_object(
            "UnattackableSrc",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("enemy");
    if let Some(e) = logic.host_object_mut(eid) {
        e.owner_player_id = Some(0);
    }

    let gla_key = logic
        .host_object(tnl)
        .map(|o| o.tunnel_system_key())
        .expect("tn key");
    logic.economy.infrastructure.tunnel_network.on_tunnel_created(gla_key, tnl);
    assert!(logic.economy.infrastructure.tunnel_network.record_enter(gla_key, uid, tnl));

    {
        let o = logic.objects.get_mut(&tnl).unwrap();
        o.condition.damage.last_damage_source = Some(eid);
        o.active_body_ledger.last_damage_timestamp = Some(logic.timing.frame);
        o.active_body_ledger.last_damage_info_type = Some(crate::game_logic::combat::DamageType::Bullet);
    }
    let _ = logic.update_support_states(&[tnl, uid, eid], 1.0 / 30.0);
    assert!(
        logic
            .economy.infrastructure.tunnel_network
            .get_cur_nemesis_id(gla_key, logic.timing.frame)
            .is_none(),
        "unattackable damager must not hijack the shared nemesis slot"
    );
    assert_eq!(
        logic.host_object(uid).unwrap().transit.contained_by,
        Some(tnl),
        "pool must stay inside when the damager is not attackable"
    );
}

#[test]
fn named_guard_outer_geometry_is_owner_local_with_same_ids_and_reset() {
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;
    const NAME: &str = "OwnerGuardPolygon";
    const GUARD: ObjectId = ObjectId(6301);
    const PREY: ObjectId = ObjectId(6302);
    fn area(min: i32, max: i32) -> PolygonTrigger {
        PolygonTrigger::new(
            6300,
            AsciiString::from(NAME),
            vec![
                ICoord3D::new(min, min, 0),
                ICoord3D::new(max, min, 0),
                ICoord3D::new(max, max, 0),
                ICoord3D::new(min, max, 0),
            ],
        )
    }
    fn participants(world: &mut GameLogic) {
        let mut template = ThingTemplate::new("OwnedNamedGuard");
        template
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Attackable);
        let mut guard = guard_test_object(template, GUARD, Team::China);
        guard.set_position(Vec3::new(300.0, 0.0, 300.0));
        guard.set_guard_position_data(Some(Vec3::new(300.0, 0.0, 300.0)));
        guard.set_guard_area_trigger(Some(NAME.into()));
        guard.sensors.vision.vision_range = 100.0;
        arm_guard(&mut guard);
        guard.set_ai_state(
            AIState::Attacking,
            world.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        guard.set_guard_chase_phase(GuardChasePhase::Outer);
        guard.set_guard_chase_give_up_frame(Some(world.timing.frame.saturating_add(10_000)));
        guard.status.attacking = true;
        // Hand-built mid-chase state must go through raw insertion like the
        // sibling chase fixtures; add_object admission resets AI to Idle.
        world.objects.insert(GUARD, guard);
        let (_, outer) = world.host_std_guard_ranges(GUARD);
        let radius = area(0, 600).get_radius();
        assert!(radius > outer && outer > 0.0);
        let mid = (outer + radius) * 0.5;
        let mut template = ThingTemplate::new("OwnedNamedPrey");
        template
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Attackable);
        let mut prey = Object::new(template, PREY, Team::USA);
        prey.set_position(Vec3::new(300.0 + mid, 0.0, 300.0));
        world.objects.insert(PREY, prey);
        world.objects.get_mut(&GUARD).unwrap().targeting.target = Some(PREY);
    }
    let mut a = guard_test_world();
    let mut b = guard_test_world();
    let mut absent = guard_test_world();
    a.host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[area(0, 600)]);
    b.host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[area(260, 340)]);
    for world in [&mut a, &mut b, &mut absent] {
        participants(world);
    }
    assert_eq!(
        a.host_named_guard_area_polygon(NAME).unwrap().1,
        area(0, 600).get_radius()
    );
    assert_eq!(
        b.host_named_guard_area_polygon(NAME).unwrap().1,
        area(260, 340).get_radius()
    );
    assert!(absent.host_named_guard_area_polygon(NAME).is_none());
    for world in [&mut b, &mut absent, &mut a] {
        let _ = world.update_support_states(&[GUARD, PREY], 1.0 / 30.0);
    }
    assert_eq!(
        a.objects[&GUARD].targeting.target,
        Some(PREY),
        "owned large polygon extends outer chase"
    );
    assert_eq!(
        b.objects[&GUARD].targeting.target, None,
        "same named small polygon does not extend outer chase"
    );
    assert_eq!(
        absent.objects[&GUARD].targeting.target, None,
        "missing geometry retains ordinary vision outer range"
    );
    b.reset();
    // Existing reset clears trigger occupancy, retaining admitted map geometry.
    assert_eq!(
        b.host_named_guard_area_polygon(NAME).unwrap().1,
        area(260, 340).get_radius()
    );
    b.host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[area(0, 600)]);
    drop(b);
    drop(absent);
    let _ = a.update_support_states(&[GUARD, PREY], 1.0 / 30.0);
    assert_eq!(
        a.objects[&GUARD].targeting.target,
        Some(PREY),
        "other owner's reset/re-admission/drop cannot change A's polygon chase"
    );
    a.reset();
    assert_eq!(
        a.host_named_guard_area_polygon(NAME).unwrap().1,
        area(0, 600).get_radius()
    );
}

#[test]
fn named_guard_center_height_uses_driving_world_after_other_owner_reset_and_drop() {
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;
    const NAME: &str = "OwnedGuardHeight";
    fn admit(world: &mut GameLogic, height: f32) {
        let width = world.pathfinding_system.grid.width() as u32;
        let rows = world.pathfinding_system.grid.height() as u32;
        assert!(width > 0 && rows > 0);
        assert!(world.restore_terrain_heights_from_grid(
            width,
            rows,
            &vec![height; (width * rows) as usize],
        ));
        let polygon = PolygonTrigger::new(
            6350,
            AsciiString::from(NAME),
            vec![
                ICoord3D::new(10, 20, 0),
                ICoord3D::new(31, 20, 0),
                ICoord3D::new(31, 43, 0),
                ICoord3D::new(10, 43, 0),
            ],
        );
        world
            .host_trigger_world
            .lock()
            .unwrap()
            .set_trigger_areas(&[polygon]);
    }
    fn center(world: &GameLogic, height: f32) {
        let (center, radius, polygon) = world.host_named_guard_area_polygon(NAME).unwrap();
        // Preserve the original integer-bounds midpoint, including half cells.
        assert_eq!(center, Vec3::new(20.5, height, 31.5));
        assert_eq!(radius, polygon.get_radius());
        assert!(polygon.point_in_trigger(&glam::Vec2::new(20.5, 31.5)));
        assert!(!polygon.point_in_trigger(&glam::Vec2::new(32.0, 31.5)));
    }
    let mut a = guard_test_world();
    let mut b = guard_test_world();
    let absent = guard_test_world();
    admit(&mut a, 12.0);
    admit(&mut b, 36.0);
    center(&a, 12.0);
    center(&b, 36.0);
    assert!(absent.host_named_guard_area_polygon(NAME).is_none());
    b.reset();
    // Reset retains map geometry but clears its admitted height cache.
    center(&b, 0.0);
    center(&a, 12.0);
    admit(&mut b, 48.0);
    center(&b, 48.0);
    center(&a, 12.0);
    drop(b);
    drop(absent);
    center(&a, 12.0);
    a.reset();
    center(&a, 0.0);
    admit(&mut a, 24.0);
    center(&a, 24.0);
}

#[test]
fn tn_guard_replaces_hidden_nemesis_in_same_scan() {
    use crate::game_logic::{KindOf, ThingTemplate};
    use glam::Vec3;

    let mut world = guard_test_world();
    // Unassigned lobby teams are neutral even across different factions.
    world.get_player_mut(0).unwrap().alliance_team = 0;
    world.get_player_mut(2).unwrap().alliance_team = 1;
    let tunnel = create_test_tunnel_network(&mut world, Vec3::ZERO);
    world.host_object_mut(tunnel).unwrap().owner_player_id = Some(2);
    let key = world.host_object(tunnel).unwrap().tunnel_system_key();
    world
        .economy
        .infrastructure
        .tunnel_network
        .on_tunnel_created(key, tunnel);
    let mut enemy = ThingTemplate::new("GuardEnemy");
    enemy
        .set_health(100.0)
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable);
    world
        .definitions
        .templates
        .insert("GuardEnemy".into(), enemy);
    let first = world
        .create_object_for_player("GuardEnemy", 0, Vec3::X * 10.0)
        .unwrap();
    let next = world
        .create_object_for_player("GuardEnemy", 0, Vec3::X * 20.0)
        .unwrap();

    // TunnelTracker.cpp:87-129 keeps the first valid target, then checks
    // its visibility before considering the next entrance report.
    for (goal, hidden, expected) in [
        (first, false, first),
        (next, false, first),
        (next, true, next),
    ] {
        world
            .host_object_mut(first)
            .unwrap()
            .set_status_stealthed(hidden);
        world.host_object_mut(tunnel).unwrap().targeting.target = Some(goal);
        world.update_support_states(&[tunnel], 1.0 / 30.0).unwrap();
        assert_eq!(
            world
                .economy
                .infrastructure
                .tunnel_network
                .get_cur_nemesis_id(key, world.timing.frame),
            Some(expected),
            "goal={goal:?} first enemy hidden={hidden}",
        );
        world.timing.frame += 1;
    }
}
