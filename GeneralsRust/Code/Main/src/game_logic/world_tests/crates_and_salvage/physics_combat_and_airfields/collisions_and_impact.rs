use super::*;

#[test]
fn friction_slows_lateral_velocity() {
    use crate::game_logic::{
        DEFAULT_LATERAL_FRICTION_RESIDUAL, KindOf, Object, ObjectId, Team, ThingTemplate,
    };
    use glam::Vec3;
    assert!((DEFAULT_LATERAL_FRICTION_RESIDUAL - 0.15).abs() < 1e-6);
    let mut t = ThingTemplate::new("Fric");
    t.add_kind_of(KindOf::Vehicle);
    let id = ObjectId(901);
    let mut o = Object::new(t, id, Team::USA);
    o.set_orientation(0.0); // +X
    o.movement.velocity = Vec3::new(0.0, 0.0, 10.0); // pure lateral
    o.motion.physics.physics_mass = 1.0;
    o.motion.physics.lateral_friction = 0.15;
    o.motion.physics.forward_friction = 0.15;
    o.status.airborne_target = false;
    o.apply_frictional_forces(0);
    o.apply_pending_velocity_change();
    // Lateral friction force = -mass*lat_fric*lat_vel → accel reduces z
    assert!(
        o.movement.velocity.z.abs() < 10.0,
        "lateral friction should reduce |vz|, got {}",
        o.movement.velocity.z
    );
}

#[test]
fn transfer_velocity_adds_and_invalidates() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut ta = ThingTemplate::new("Ta");
    ta.add_kind_of(KindOf::Vehicle);
    let mut a = Object::new(ta, ObjectId(911), Team::USA);
    a.movement.velocity = Vec3::new(1.0, 2.0, 3.0);
    let mut tb = ThingTemplate::new("Tb");
    tb.add_kind_of(KindOf::Vehicle);
    let mut b = Object::new(tb, ObjectId(912), Team::USA);
    b.movement.velocity = Vec3::new(4.0, 0.0, 0.0);
    a.transfer_velocity_to(&mut b);
    assert!((b.movement.velocity - Vec3::new(5.0, 2.0, 3.0)).length() < 1e-5);
    let mag = b.velocity_magnitude();
    assert!((mag - (5.0f32 * 5.0 + 2.0 * 2.0 + 3.0 * 3.0).sqrt()).abs() < 1e-4);
}

#[test]
fn forward_speed_2d_signed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Fs");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(921), Team::USA);
    o.set_orientation(0.0); // +X
    o.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    assert!((o.forward_speed_2d() - 5.0).abs() < 1e-4);
    o.movement.velocity = Vec3::new(-3.0, 0.0, 0.0);
    assert!((o.forward_speed_2d() + 3.0).abs() < 1e-4);
}

#[test]
fn apply_physics_force_motive_lateral_only() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Mot");
    t.add_kind_of(KindOf::Vehicle);
    let id = ObjectId(801);
    let mut o = Object::new(t, id, Team::USA);
    o.set_orientation(0.0); // face +X
    o.motion.physics.motive_force_expires = 10;
    o.motion.physics.physics_mass = 2.0;
    // Forward force should be rejected when motive; lateral accepted.
    o.apply_physics_force(Vec3::new(10.0, 0.0, 0.0), 0); // along facing
    assert!(
        o.motion.physics.pending_velocity_change.length() < 1e-4,
        "forward force stripped when motive"
    );
    o.apply_physics_force(Vec3::new(0.0, 0.0, 10.0), 0); // lateral +Z
    // accel = force/mass lateral
    assert!(o.motion.physics.pending_velocity_change.z.abs() > 0.1, "lateral force kept");
    o.apply_pending_velocity_change();
    assert!(o.movement.velocity.z.abs() > 0.1);
}

#[test]
fn vehicle_requests_infantry_move_away() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut vt = ThingTemplate::new("VMove");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(811);
    let mut v = Object::new(vt, vid, Team::USA);
    v.motion.locomotor.cur_locomotor_name = Some("GattlingTankLocomotor".into());
    v.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    v.restore_ai_state(AIState::Moving);
    v.set_status_moving(true);
    assert!(crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(&v));
    v.movement.velocity = Vec3::new(0.0, 0.0, 3.0);
    v.set_position(Vec3::new(0.0, 0.0, 0.0));
    // Face +Z: orientation = -PI/2 with (-dz).atan2(dx) convention.
    v.set_orientation(-std::f32::consts::FRAC_PI_2);
    v.display.selection_radius = 8.0;
    // Explicitly cannot crush (and disable ensure defaults via high crushable).
    v.motion.collision.crusher_level = 0;
    logic.objects.insert(vid, v);

    let mut it = ThingTemplate::new("IMove");
    it.add_kind_of(KindOf::Infantry);
    let iid = ObjectId(812);
    let mut inf = Object::new(it, iid, Team::USA);
    inf.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
    inf.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    assert!(crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(&inf));
    inf.set_position(Vec3::new(0.0, 0.0, 4.0));
    inf.set_orientation(-std::f32::consts::FRAC_PI_2);
    inf.display.selection_radius = 5.0;
    // Not crushable by level-0 crusher; keep ensure from lowering.
    inf.motion.collision.crushable_level = 10;
    logic.objects.insert(iid, inf);

    // Direct processCollision path: ensure blocked_by geometry works.
    {
        let other = logic.objects.get(&iid).unwrap().clone();
        let v = logic.objects.get_mut(&vid).unwrap();
        // Prevent ensure_crush_levels from promoting crusher during overlap.
        let blocked = v.ai_blocked_by(&other, true);
        assert!(blocked, "vehicle should be blocked by infantry ahead");
        let force = v.ai_process_collision(&other, 0, true, true);
        assert!(!force);
        assert!(v.motion.blocking.is_blocked);
        assert_eq!(v.motion.movement_yield.request_other_move_away, Some(iid));
    }
    // C++ move-away steering is relative to the blocked unit's path
    // (AIUpdate::processCollision); give the vehicle the blocked column path.
    if let Some(v) = logic.objects.get_mut(&vid) {
        v.movement.set_path_coords(vec![Vec3::new(0.0, 0.0, 8.0), Vec3::new(0.0, 0.0, 16.0)]);
        v.movement.path_cursor = v.movement.path.cursor_at_ordinal(0);
    }
    assert!(logic.try_physics_collide(vid, iid, 8.0).unwrap());
    let inf = logic.objects.get(&iid).unwrap();
    assert_eq!(inf.motion.movement_yield.move_away_from, Some(vid));
    assert!(inf.motion.movement_yield.move_away_destination.is_some());
    assert!(inf.motion.movement_yield.move_away_frames > 0);
}

#[test]
fn ai_blocked_sets_speed_cap() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("BlkA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(701);
    let mut a = Object::new(at, aid, Team::USA);
    a.motion.locomotor.cur_locomotor_name = Some("GattlingTankLocomotor".into());
    a.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    a.restore_ai_state(AIState::Moving);
    a.set_status_moving(true);
    assert!(crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(&a));
    a.movement.velocity = Vec3::new(3.0, 0.0, 0.0); // moving +X
    a.set_position(Vec3::new(0.0, 0.0, 0.0));
    a.set_orientation(0.0); // face +X
    a.display.selection_radius = 8.0;
    a.motion.collision.crusher_level = 0;
    logic.objects.insert(aid, a);

    let mut bt = ThingTemplate::new("BlkB");
    bt.add_kind_of(KindOf::Vehicle);
    let bid = ObjectId(702);
    let mut b = Object::new(bt, bid, Team::USA);
    b.motion.locomotor.cur_locomotor_name = Some("GattlingTankLocomotor".into());
    b.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    assert!(crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(&b));
    b.set_position(Vec3::new(5.0, 0.0, 0.0)); // in front +X
    b.set_orientation(0.0);
    b.display.selection_radius = 8.0;
    b.movement.velocity = Vec3::ZERO;
    b.motion.collision.crushable_level = 10;
    logic.objects.insert(bid, b);

    assert!(logic.try_physics_collide(aid, bid, 8.0).unwrap());
    let a = logic.objects.get(&aid).unwrap();
    assert_eq!(a.motion.collision.collision_interaction.last_collidee, Some(bid));
    assert!(
        a.motion.blocking.is_blocked,
        "valid ground movers must reach the blocked branch"
    );
    // C++ calculateMaxBlockedSpeed: a stationary aligned blocker gives
    // awaySpeed/toward = 0. Verify the cap and its actual velocity effect.
    assert_eq!(a.motion.blocking.cur_max_blocked_speed, 0.0);
    assert_eq!(a.movement.velocity, Vec3::ZERO);
}

#[test]
fn panicking_infantry_stays_on_the_blocked_path() {
    use crate::game_logic::{AIState, KindOf, LocoGoalType, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("PanicA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(711);
    let mut a = Object::new(at, aid, Team::USA);
    a.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
    a.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    assert!(crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(&a));
    a.orders.is_panicking = true;
    a.restore_ai_state(AIState::Moving);
    a.motion.locomotor.locomotor_goal_type = LocoGoalType::PositionOnPath;
    a.set_status_moving(true);
    a.movement.velocity = Vec3::new(2.0, 0.0, 0.0);
    a.set_position(Vec3::new(0.0, 0.0, 0.0));
    a.set_orientation(0.0);
    a.display.selection_radius = 5.0;
    logic.objects.insert(aid, a);

    let mut bt = ThingTemplate::new("PanicB");
    bt.add_kind_of(KindOf::Infantry);
    let bid = ObjectId(712);
    let mut b = Object::new(bt, bid, Team::USA);
    b.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
    b.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    assert!(crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(&b));
    b.set_position(Vec3::new(5.0, 0.0, 0.0));
    b.set_orientation(0.0);
    b.display.selection_radius = 5.0;
    logic.objects.insert(bid, b);

    assert!(logic.try_physics_collide(aid, bid, 5.0).unwrap());
    let a = logic.objects.get(&aid).unwrap();
    assert_eq!(a.motion.collision.collision_interaction.last_collidee, Some(bid));
    assert!(
        a.motion.blocking.is_blocked,
        "MODELCONDITION_PANICKING is not AI_PANIC and must not skip the block"
    );
}

#[test]
fn collision_without_current_locomotor_does_not_mark_blocked() {
    use crate::game_logic::{AIState, KindOf, LocoGoalType, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("NoLocoA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(713);
    let mut a = Object::new(at, aid, Team::USA);
    a.restore_ai_state(AIState::Moving);
    a.motion.locomotor.locomotor_goal_type = LocoGoalType::PositionOnPath;
    a.set_status_moving(true);
    a.movement.velocity = Vec3::new(2.0, 0.0, 0.0);
    a.set_position(Vec3::ZERO);
    a.set_orientation(0.0);
    a.display.selection_radius = 5.0;
    assert!(!crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(&a));
    logic.objects.insert(aid, a);

    let mut bt = ThingTemplate::new("NoLocoB");
    bt.add_kind_of(KindOf::Infantry);
    let bid = ObjectId(714);
    let mut b = Object::new(bt, bid, Team::USA);
    b.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
    b.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    b.set_position(Vec3::new(5.0, 0.0, 0.0));
    b.set_orientation(0.0);
    b.display.selection_radius = 5.0;
    assert!(crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(&b));
    logic.objects.insert(bid, b);

    assert!(logic.try_physics_collide(aid, bid, 5.0).unwrap());
    let a = logic.objects.get(&aid).unwrap();
    assert_eq!(a.motion.collision.collision_interaction.last_collidee, Some(bid));
    assert!(
        !a.motion.blocking.is_blocked,
        "a missing current locomotor fails the C++ ground-movement gate"
    );
}

#[test]
fn partition_cell_broadphase_and_collide_force() {
    use crate::game_logic::partition_manager::PARTITION_CELL_SIZE_RESIDUAL;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;
    assert_eq!(PARTITION_CELL_SIZE_RESIDUAL, 40.0);
    let mut logic = GameLogic::new();
    // Far objects different cells — no crush.
    let mut vt = ThingTemplate::new("FarTank");
    vt.add_kind_of(KindOf::Vehicle);
    vt.set_health(100.0);
    vt.physics.crusher_level = 1;
    let template_name = vt.name.clone();
    logic.definitions.templates.insert(template_name.clone(), vt);
    let tid = logic
        .create_object(&template_name, Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("factory-admitted collision participant");
    let tank = logic.objects.get_mut(&tid).unwrap();
    tank.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    tank.display.selection_radius = 5.0;

    let mut it = ThingTemplate::new("FarInf");
    it.add_kind_of(KindOf::Infantry);
    it.set_health(100.0);
    it.physics.crusher_level = 0;
    let template_name = it.name.clone();
    logic.definitions.templates.insert(template_name.clone(), it);
    let iid = logic
        .create_object(&template_name, Team::GLA, Vec3::new(200.0, 0.0, 200.0))
        .expect("factory-admitted collision participant");
    let inf = logic.objects.get_mut(&iid).unwrap();
    inf.display.selection_radius = 5.0;

    let _ = logic.tick_physics_collisions_all();
    assert!(!logic.objects.get(&iid).unwrap().status.destroyed);
    assert!(logic.partition_manager.registered_count() >= 2);

    // allowCollideForce false on structure bounce.
    let mut st = ThingTemplate::new("StiffOff");
    st.add_kind_of(KindOf::Structure);
    st.set_health(100.0);
    logic.definitions.templates.insert("StiffOff".into(), st);
    let sid = logic
        .create_object("StiffOff", Team::China, Vec3::ZERO)
        .expect("factory-admitted structure");
    logic.objects.get_mut(&tid).unwrap().motion.collision.allow_collide_force = false;
    logic.set_fixture_object_position(tid, Vec3::new(0.0, 1.0, 0.0));
    logic.set_fixture_object_position(sid, Vec3::new(2.0, 1.0, 0.0));
    assert!(logic.try_physics_collide(tid, sid, 10.0).unwrap());
}

#[test]
fn tick_physics_collisions_all_crushes_nearby() {
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // The original crush modules. Enhanced has run_over.rs instead.
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    let mut vt = ThingTemplate::new("DispTank");
    vt.add_kind_of(KindOf::Vehicle);
    vt.set_health(100.0);
    vt.physics.crusher_level = 1;
    let template_name = vt.name.clone();
    logic.definitions.templates.insert(template_name.clone(), vt);
    let tid = logic
        .create_object(&template_name, Team::USA, Vec3::new(0.75, 0.0, 0.0))
        .expect("factory-admitted collision participant");
    let tank = logic.objects.get_mut(&tid).unwrap();
    // The integrated phase moves first, then checks overlap. Arrange a
    // frictionless crossing that ends past both infantry contact points.
    tank.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    tank.motion.physics.forward_friction = 0.0;
    tank.motion.physics.lateral_friction = 0.0;
    tank.motion.physics.aerodynamic_friction = 0.0;
    tank.motion.physics_motion.extra_friction = 0.0;
    tank.display.selection_radius = 8.0;

    let mut it = ThingTemplate::new("DispInf");
    it.add_kind_of(KindOf::Infantry);
    it.set_health(100.0);
    it.physics.crusher_level = 0;
    it.physics.crushable_level = 0;
    let template_name = it.name.clone();
    logic.definitions.templates.insert(template_name.clone(), it);
    let iid = logic
        .create_object(&template_name, Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("factory-admitted collision participant");
    let inf = logic.objects.get_mut(&iid).unwrap();
    inf.motion.collision.has_squish_collide = true;
    inf.display.selection_radius = 8.0;

    let n = logic.tick_physics_collisions_all();
    assert!(n >= 1, "nearby pair must be processed");
    let inf = logic.objects.get(&iid).unwrap();
    assert!(inf.status.destroyed);
    assert_eq!(inf.status.death.kind, HostDeathType::Crushed);
    // Overlap advanced: previous set, current cleared.
    let tank = logic.objects.get(&tid).unwrap();
    assert!(tank.motion.collision.collision_interaction.current_overlap.is_none());
}

#[test]
fn try_physics_collide_respects_ignore_and_parachute() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut ta = ThingTemplate::new("ColA");
    ta.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(401);
    let mut a = Object::new(ta, aid, Team::USA);
    a.set_position(Vec3::ZERO);
    a.movement.velocity = Vec3::new(5.0, 0.0, 0.0);

    let mut tb = ThingTemplate::new("ColB");
    tb.add_kind_of(KindOf::Infantry);
    let bid = ObjectId(402);
    let mut b = Object::new(tb, bid, Team::GLA);
    b.motion.collision.crushable_level = 0;
    b.set_position(Vec3::new(1.0, 0.0, 0.0));

    a.set_ignore_collisions_with(Some(bid));
    logic.objects.insert(aid, a);
    logic.objects.insert(bid, b);
    assert!(logic.try_physics_collide(aid, bid, 10.0).unwrap());
    // Ignored: infantry not crushed.
    assert!(!logic.objects.get(&bid).unwrap().status.destroyed);

    // Clear ignore, parachute both → skip.
    logic
        .objects
        .get_mut(&aid)
        .unwrap()
        .set_ignore_collisions_with(None);
    logic.objects.get_mut(&aid).unwrap().status.parachuting = true;
    logic.objects.get_mut(&bid).unwrap().status.parachuting = true;
    assert!(logic.try_physics_collide(aid, bid, 10.0).unwrap());
    assert!(!logic.objects.get(&bid).unwrap().status.destroyed);

    // Unmanned vehicle boarded by infantry.
    logic.objects.get_mut(&aid).unwrap().status.parachuting = false;
    logic.objects.get_mut(&bid).unwrap().status.parachuting = false;
    let mut tv = ThingTemplate::new("UnmannedV");
    tv.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(403);
    let mut v = Object::new(tv, vid, Team::Neutral);
    v.set_status_disabled_unmanned(true);
    logic.objects.insert(vid, v);
    let mut ti = ThingTemplate::new("PilotInf");
    ti.add_kind_of(KindOf::Infantry);
    let iid = ObjectId(404);
    let mut inf = Object::new(ti, iid, Team::USA);
    inf.motion.blocking.ignored_obstacle_id = Some(vid);
    logic.objects.insert(iid, inf);
    assert!(logic.try_physics_collide(iid, vid, 5.0).unwrap());
    // Reclaim residual: process_destroy_list removes the pilot (not merely
    // marks destroyed while leaving the slot occupied).
    assert!(
        logic.objects.get(&iid).is_none()
            || logic
                .objects
                .get(&iid)
                .map(|o| o.status.destroyed)
                .unwrap_or(false),
        "pilot must be destroyed or removed after unmanned reclaim"
    );
    assert!(!logic.objects.get(&vid).unwrap().status.disabled.unmanned);
    assert_eq!(logic.objects.get(&vid).unwrap().team, Team::USA);
}

#[test]
fn try_physics_collide_unmanned_recrew_requires_ignored_obstacle() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tv = ThingTemplate::new("HuskNoIgnore");
    tv.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(413);
    let mut v = Object::new(tv, vid, Team::Neutral);
    v.set_status_disabled_unmanned(true);
    logic.objects.insert(vid, v);
    let mut ti = ThingTemplate::new("BumpInf");
    ti.add_kind_of(KindOf::Infantry);
    let iid = ObjectId(414);
    let inf = Object::new(ti, iid, Team::USA);
    logic.objects.insert(iid, inf);
    assert!(logic.try_physics_collide(iid, vid, 5.0).unwrap());
    assert!(
        logic.objects.get(&iid).is_some_and(|o| o.is_alive()),
        "accidental bump must not destroy the infantry"
    );
    assert!(
        logic.objects.get(&vid).unwrap().status.disabled.unmanned,
        "accidental bump must not recrew the husk"
    );
    assert_eq!(logic.objects.get(&vid).unwrap().team, Team::Neutral);
}

#[test]
fn apply_overlap_crush_check_crushes_enemy_infantry() {
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut vt = ThingTemplate::new("TankC");
    vt.add_kind_of(KindOf::Vehicle);
    let tid = ObjectId(101);
    let mut tank = Object::new(vt, tid, Team::USA);
    tank.motion.collision.crusher_level = 1;
    tank.set_orientation(0.0);
    tank.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    tank.set_position(Vec3::new(6.0, 0.0, 0.0));
    logic.objects.insert(tid, tank);

    let mut it = ThingTemplate::new("InfC");
    it.add_kind_of(KindOf::Infantry);
    let iid = ObjectId(102);
    let mut inf = Object::new(it, iid, Team::GLA);
    inf.motion.collision.crushable_level = 0;
    inf.motion.collision.has_squish_collide = true;
    inf.display.selection_radius = 10.0;
    inf.set_position(Vec3::new(5.0, 0.0, 0.0));
    logic.objects.insert(iid, inf);

    assert!(logic.apply_overlap_crush_check(tid, iid, false).unwrap());
    let inf = logic.objects.get(&iid).unwrap();
    assert!(inf.status.destroyed);
    assert_eq!(inf.status.death.kind, HostDeathType::Crushed);
}

#[test]
fn higher_id_crusher_still_squishes() {
    // C++ both onCollide. Tank built after map infantry must still crush.
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // The original crush modules. Enhanced has run_over.rs instead.
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    let mut it = ThingTemplate::new("FirstInf");
    it.add_kind_of(KindOf::Infantry);
    it.set_health(100.0);
    it.physics.crusher_level = 0;
    it.physics.crushable_level = 0;
    let template_name = it.name.clone();
    logic.definitions.templates.insert(template_name.clone(), it);
    let iid = logic
        .create_object(&template_name, Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("factory-admitted collision participant");
    let inf = logic.objects.get_mut(&iid).unwrap();
    inf.motion.collision.has_squish_collide = true;
    inf.display.selection_radius = 8.0;

    let mut vt = ThingTemplate::new("LaterTank");
    vt.add_kind_of(KindOf::Vehicle);
    vt.set_health(100.0);
    vt.physics.crusher_level = 1;
    let template_name = vt.name.clone();
    logic.definitions.templates.insert(template_name.clone(), vt);
    let tid = logic
        .create_object(&template_name, Team::USA, Vec3::new(0.75, 0.0, 0.0))
        .expect("factory-admitted collision participant");
    let tank = logic.objects.get_mut(&tid).unwrap();
    // The integrated phase moves first, then checks overlap. Arrange a
    // frictionless crossing that ends past both infantry contact points.
    tank.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    tank.motion.physics.forward_friction = 0.0;
    tank.motion.physics.lateral_friction = 0.0;
    tank.motion.physics.aerodynamic_friction = 0.0;
    tank.motion.physics_motion.extra_friction = 0.0;
    tank.display.selection_radius = 8.0;

    let _ = logic.tick_physics_collisions_all();
    let inf = logic.objects.get(&iid).unwrap();
    assert!(inf.status.destroyed, "higher-id tank must still crush");
    assert_eq!(inf.status.death.kind, HostDeathType::Crushed);
}

#[test]
fn first_overlap_crush_requires_geom_contact() {
    // checkForOverlapCollision only runs after geomCollidesWithGeom.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut vt = ThingTemplate::new("FarTank");
    vt.add_kind_of(KindOf::Vehicle);
    let tid = ObjectId(601);
    let mut tank = Object::new(vt, tid, Team::USA);
    tank.motion.collision.crusher_level = 2;
    tank.set_orientation(0.0);
    tank.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    tank.set_position(Vec3::new(0.0, 0.0, 0.0));
    tank.display.selection_radius = 8.0;
    logic.objects.insert(tid, tank);

    let mut ct = ThingTemplate::new("FarCar");
    ct.add_kind_of(KindOf::Vehicle);
    let cid = ObjectId(602);
    let mut car = Object::new(ct, cid, Team::Neutral);
    car.motion.collision.crushable_level = 1;
    car.motion.collision.crusher_level = 0;
    car.display.selection_radius = 8.0;
    car.set_position(Vec3::new(30.0, 0.0, 0.0));
    car.active_body_ledger.health.current = 200.0;
    car.active_body_ledger.health.maximum = 200.0;
    logic.objects.insert(cid, car);

    let _ = logic.tick_physics_collisions_all();
    let tank = logic.objects.get(&tid).unwrap();
    let car = logic.objects.get(&cid).unwrap();
    assert!(
        tank.motion.collision.collision_interaction.previous_overlap.is_none(),
        "shared cell without geom contact must not stamp overlap"
    );
    assert!(
        car.is_alive() && (car.active_body_ledger.health.current - 200.0).abs() < 1e-3,
        "0-damage first-overlap must not fire without contact"
    );
}

#[test]
fn allied_player_tank_does_not_crush_friends() {
    // C++ Object.cpp:1096 ALLIES, not faction Team==. hq-atwzd.
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.alliance_team = 7;
    usa.is_alive = true;
    let mut china = Player::new(1, Team::China, "China", false);
    china.alliance_team = 7;
    china.is_alive = true;
    logic.add_player(usa);
    logic.add_player(china);

    let mut vt = ThingTemplate::new("AllyTank");
    vt.add_kind_of(KindOf::Vehicle);
    let tid = ObjectId(201);
    let mut tank = Object::new(vt, tid, Team::USA);
    tank.owner_player_id = Some(0);
    tank.motion.collision.crusher_level = 1;
    tank.set_orientation(0.0);
    tank.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    tank.set_position(Vec3::new(6.0, 0.0, 0.0));
    logic.objects.insert(tid, tank);

    let mut it = ThingTemplate::new("AllyInf");
    it.add_kind_of(KindOf::Infantry);
    let iid = ObjectId(202);
    let mut inf = Object::new(it, iid, Team::China);
    inf.owner_player_id = Some(1);
    inf.motion.collision.crushable_level = 0;
    inf.display.selection_radius = 10.0;
    inf.set_position(Vec3::new(5.0, 0.0, 0.0));
    inf.active_body_ledger.health.current = 100.0;
    inf.active_body_ledger.health.maximum = 100.0;
    logic.objects.insert(iid, inf);

    assert!(!logic.apply_overlap_crush_check(tid, iid, true).unwrap());
    let inf = logic.objects.get(&iid).unwrap();
    assert!(inf.is_alive());
    assert_ne!(inf.status.death.kind, HostDeathType::Crushed);

    // Live collide path uses object_relationship, not Team==.
    assert!(logic.try_physics_collide(tid, iid, 8.0).unwrap());
    let inf = logic.objects.get(&iid).unwrap();
    assert!(
        inf.is_alive(),
        "diplomatic ally infantry must survive crush"
    );
}

/// C++ loads Geometry from the Object INI; hand-built fixtures state the
/// authored shape that `PhysicsBehavior::onCollide` reads (an unauthored
/// template has no collision extent, so the pair would never overlap).
fn authored_bounce_geometry(
    object: &mut crate::game_logic::Object,
    geom_type: crate::game_logic::thing::HostGeometryType,
    major: f32,
    minor: f32,
    height: f32,
) {
    object.set_geometry_shape(crate::game_logic::HostGeometryInfo {
        geom_type,
        is_small: false,
        height,
        major_radius: major,
        minor_radius: minor,
        authored: true,
    });
}

#[test]
fn apply_immobile_collide_bounce_scrubs_and_pushes() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut vt = ThingTemplate::new("BounceMov");
    vt.add_kind_of(KindOf::Vehicle);
    let mid = ObjectId(81);
    let mut m = Object::new(vt, mid, Team::USA);
    m.set_position(Vec3::new(0.0, 1.0, 0.0));
    m.movement.velocity = Vec3::new(8.0, 0.0, 0.0);
    authored_bounce_geometry(&mut m, crate::game_logic::thing::HostGeometryType::Cylinder, 4.0, 4.0, 4.0);
    logic.objects.insert(mid, m);

    let mut st = ThingTemplate::new("BounceImm");
    st.add_kind_of(KindOf::Structure);
    st.add_kind_of(KindOf::Immobile);
    let iid = ObjectId(82);
    let mut s = Object::new(st, iid, Team::China);
    s.set_position(Vec3::new(5.0, 1.0, 0.0));
    authored_bounce_geometry(&mut s, crate::game_logic::thing::HostGeometryType::Box, 10.0, 10.0, 10.0);
    logic.objects.insert(iid, s);

    assert!(logic.apply_immobile_collide_bounce(mid, iid, 10.0).unwrap());
    let m = logic.objects.get(&mid).unwrap();
    // Pushed back / velocity reversed residual along -X.
    assert!(
        m.movement.velocity.x <= 0.0,
        "vel={:?}",
        m.movement.velocity
    );

    // Parachute path scrubs lateral.
    let mut pt = ThingTemplate::new("ParaMov");
    pt.add_kind_of(KindOf::Infantry);
    let pid = ObjectId(83);
    let mut p = Object::new(pt, pid, Team::USA);
    p.set_position(Vec3::new(0.0, 10.0, 0.0));
    p.movement.velocity = Vec3::new(3.0, -1.0, 0.0);
    p.set_status_parachuting(true);
    authored_bounce_geometry(&mut p, crate::game_logic::thing::HostGeometryType::Cylinder, 4.0, 4.0, 4.0);
    logic.objects.insert(pid, p);
    assert!(logic.apply_immobile_collide_bounce(pid, iid, 20.0).unwrap());
    let p = logic.objects.get(&pid).unwrap();
    assert_eq!(p.movement.velocity.x, 0.0);
    assert_eq!(p.movement.velocity.z, 0.0);
    assert!(p.get_position().x < 0.0);

    // Dead wreck still stiffness-bounces (C++ effectivelyDead hulks stay in world).
    let mut wt = ThingTemplate::new("DeadHulk");
    wt.add_kind_of(KindOf::Vehicle);
    wt.add_kind_of(KindOf::Hulk);
    let wid = ObjectId(84);
    let mut w = Object::new(wt, wid, Team::USA);
    w.set_position(Vec3::new(0.0, 1.0, 0.0));
    w.movement.velocity = Vec3::new(6.0, 0.0, 0.0);
    w.status.destroyed = true;
    w.active_body_ledger.health.current = 0.0;
    authored_bounce_geometry(&mut w, crate::game_logic::thing::HostGeometryType::Cylinder, 4.0, 4.0, 4.0);
    logic.objects.insert(wid, w);
    assert!(logic.apply_immobile_collide_bounce(wid, iid, 10.0).unwrap());
    let w = logic.objects.get(&wid).unwrap();
    assert!(
        w.movement.velocity.x <= 0.0,
        "wreck vel={:?}",
        w.movement.velocity
    );
}

#[test]
fn apply_immobile_collide_bounce_parachute_walks_contain_chain() {
    // C++ PhysicsUpdate.cpp:1322-1332 / leftover physics_collide.rs:199-221:
    // rider PARACHUTING + contained_by chute → jam the chute, not the rider.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();

    let mut st = ThingTemplate::new("ParaBld");
    st.add_kind_of(KindOf::Structure);
    st.add_kind_of(KindOf::Immobile);
    let iid = ObjectId(182);
    let mut s = Object::new(st, iid, Team::China);
    s.set_position(Vec3::new(5.0, 1.0, 0.0));
    authored_bounce_geometry(&mut s, crate::game_logic::thing::HostGeometryType::Box, 10.0, 10.0, 10.0);
    logic.objects.insert(iid, s);

    let mut ct = ThingTemplate::new("AmericaParachute");
    ct.add_kind_of(KindOf::Aircraft);
    let cid = ObjectId(181);
    let mut chute = Object::new(ct, cid, Team::USA);
    chute.set_position(Vec3::new(0.0, 12.0, 0.0));
    chute.movement.velocity = Vec3::new(3.0, -1.0, 0.5);
    authored_bounce_geometry(&mut chute, crate::game_logic::thing::HostGeometryType::Cylinder, 4.0, 4.0, 4.0);
    logic.objects.insert(cid, chute);

    let mut pt = ThingTemplate::new("ParaRider");
    pt.add_kind_of(KindOf::Infantry);
    let pid = ObjectId(180);
    let mut rider = Object::new(pt, pid, Team::USA);
    rider.set_position(Vec3::new(0.0, 10.0, 0.0));
    rider.movement.velocity = Vec3::new(3.0, -1.0, 0.5);
    rider.set_status_parachuting(true);
    rider.set_contained_by_enclosing(Some(cid), false);
    authored_bounce_geometry(&mut rider, crate::game_logic::thing::HostGeometryType::Cylinder, 4.0, 4.0, 4.0);
    logic.objects.insert(pid, rider);

    let rider_before = logic.objects.get(&pid).unwrap().get_position();
    let rider_vel_before = logic.objects.get(&pid).unwrap().movement.velocity;
    assert!(logic.apply_immobile_collide_bounce(pid, iid, 20.0).unwrap());

    let rider = logic.objects.get(&pid).unwrap();
    assert_eq!(
        rider.get_position(),
        rider_before,
        "rider must stay in harness"
    );
    assert_eq!(
        rider.movement.velocity, rider_vel_before,
        "rider lateral must not be scrubbed"
    );

    let chute = logic.objects.get(&cid).unwrap();
    assert!(
        chute.get_position().x < 0.0,
        "chute jam away from building +X, pos={:?}",
        chute.get_position()
    );
    assert_eq!(chute.movement.velocity.x, 0.0);
    assert_eq!(chute.movement.velocity.z, 0.0);
    assert_eq!(
        chute.movement.velocity.y, -1.0,
        "scrubVelocity2D keeps vertical"
    );
}

#[test]
fn collide_immobile_is_kindof_immobile_not_can_move() {
    // C++ PhysicsUpdate.cpp:1221-1222 / leftover physics_collide.rs:144:
    // otherImmobile is KINDOF_IMMOBILE only. !can_move (dead, EMP, deployed,
    // docked, or garrisoned) stays mobile-mobile processCollision.
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut vt = ThingTemplate::new("ImmGateTank");
    vt.add_kind_of(KindOf::Vehicle);
    let mid = ObjectId(91);
    let mut m = Object::new(vt.clone(), mid, Team::USA);
    m.set_position(Vec3::new(0.0, 1.0, 0.0));
    m.movement.velocity = Vec3::new(8.0, 0.0, 0.0);
    authored_bounce_geometry(&mut m, crate::game_logic::thing::HostGeometryType::Cylinder, 4.0, 4.0, 4.0);
    logic.objects.insert(mid, m);

    let spawn_other = |logic: &mut GameLogic, id: u32, name: &str, tweak: fn(&mut Object)| {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Vehicle);
        let oid = ObjectId(id);
        let mut o = Object::new(t, oid, Team::China);
        o.set_position(Vec3::new(5.0, 1.0, 0.0));
        authored_bounce_geometry(&mut o, crate::game_logic::thing::HostGeometryType::Cylinder, 4.0, 4.0, 4.0);
        tweak(&mut o);
        assert!(
            !o.can_move(),
            "{name} fixture must fail can_move so the old gate would misfire"
        );
        assert!(
            !o.is_kind_of(KindOf::Immobile),
            "{name} must not carry KINDOF_IMMOBILE"
        );
        logic.objects.insert(oid, o);
        oid
    };

    let dead = spawn_other(&mut logic, 92, "DeadWreck", |o| {
        o.status.destroyed = true;
        o.active_body_ledger.health.current = 0.0;
    });
    let emp = spawn_other(&mut logic, 93, "EmpHumvee", |o| {
        o.set_status_disabled_emp(true);
    });
    let deployed = spawn_other(&mut logic, 94, "DeployedTomahawk", |o| {
        o.set_deployed(
            true,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    });
    let garrisoned = spawn_other(&mut logic, 95, "GarrisonedHusk", |o| {
        o.restore_ai_state(AIState::Garrisoned);
    });
    let docked = spawn_other(&mut logic, 97, "DockedHumvee", |o| {
        o.restore_ai_state(AIState::Docked);
    });

    for other in [dead, emp, deployed, garrisoned, docked] {
        let before = logic.objects.get(&mid).unwrap().movement.velocity;
        assert!(
            !logic.apply_immobile_collide_bounce(mid, other, 10.0).unwrap(),
            "other {other:?} is not KINDOF_IMMOBILE"
        );
        let after = logic.objects.get(&mid).unwrap().movement.velocity;
        assert_eq!(after, before, "stiffness must not fire vs {other:?}");
    }

    let mut tree_t = ThingTemplate::new("ImmTree");
    tree_t.add_kind_of(KindOf::Immobile);
    let tid = ObjectId(96);
    let mut tree = Object::new(tree_t, tid, Team::Neutral);
    tree.set_position(Vec3::new(5.0, 1.0, 0.0));
    authored_bounce_geometry(&mut tree, crate::game_logic::thing::HostGeometryType::Cylinder, 4.0, 4.0, 4.0);
    logic.objects.insert(tid, tree);
    assert!(logic.apply_immobile_collide_bounce(mid, tid, 10.0).unwrap());

    // Pair loop: dead wreck stays mobile-mobile (last_collidee, no vel zero).
    logic.objects.get_mut(&mid).unwrap().movement.velocity = Vec3::new(8.0, 0.0, 0.0);
    logic.objects.get_mut(&mid).unwrap().motion.collision.allow_collide_force = true;
    assert!(logic.try_physics_collide(mid, dead, 10.0).unwrap());
    let tank = logic.objects.get(&mid).unwrap();
    assert_eq!(tank.motion.collision.collision_interaction.last_collidee, Some(dead));
    assert!(
        tank.movement.velocity != Vec3::ZERO,
        "mobile-mobile must not stiffness-zero vel; vel={:?}",
        tank.movement.velocity
    );
}

#[test]
fn apply_vehicle_crash_into_building_destroys() {
    use crate::game_logic::host_partition_collision_physics_residual::PHYSICS_VEHICLE_CRASHES_INTO_BUILDING_WEAPON;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut vt = ThingTemplate::new("VCrash");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(61);
    let mut v = Object::new(vt, vid, Team::USA);
    v.set_position(Vec3::new(0.0, 4.0, 0.0));
    v.movement.velocity = Vec3::new(0.0, -2.0, 0.0);
    v.active_body_ledger.health.current = 200.0;
    logic.objects.insert(vid, v);

    let mut st = ThingTemplate::new("SCrash");
    st.add_kind_of(KindOf::Structure);
    st.add_kind_of(KindOf::Immobile);
    let sid = ObjectId(62);
    logic.objects.insert(sid, Object::new(st, sid, Team::GLA));

    let w = logic
        .apply_vehicle_crash_into_immobile(vid, sid)
        .expect("crash admission")
        .expect("weapon");
    assert_eq!(w, PHYSICS_VEHICLE_CRASHES_INTO_BUILDING_WEAPON);
    assert!(logic.objects.get(&vid).unwrap().status.destroyed);
    assert!(logic.queued_audio_event_count_for_test() > 0);
}

#[test]
fn try_physics_collide_skips_container_contained() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut ct = ThingTemplate::new("FireBaseHull");
    ct.add_kind_of(KindOf::Structure);
    let cid = ObjectId(801);
    let mut hull = Object::new(ct, cid, Team::USA);
    hull.set_position(Vec3::ZERO);
    hull.display.selection_radius = 20.0;
    hull.motion.collision.allow_collide_force = true;
    logic.objects.insert(cid, hull);

    let mut it = ThingTemplate::new("FireBaseOcc");
    it.add_kind_of(KindOf::Infantry);
    let iid = ObjectId(802);
    let mut occ = Object::new(it, iid, Team::USA);
    occ.set_position(Vec3::new(1.0, 0.0, 0.0));
    occ.display.selection_radius = 8.0;
    occ.set_contained_by(Some(cid));
    occ.motion.collision.allow_collide_force = true;
    occ.orders.is_panicking = true;
    occ.movement.velocity = Vec3::new(4.0, 0.0, 0.0);
    logic.objects.insert(iid, occ);

    assert!(logic.try_physics_collide(iid, cid, 8.0).unwrap());
    let occ = logic.objects.get(&iid).unwrap();
    assert!(
        occ.motion.physics.pending_velocity_change.length_squared() < 1e-8,
        "occupant must not bounce off container; accel={:?}",
        occ.motion.physics.pending_velocity_change
    );
    assert!(
        (occ.movement.velocity.x - 4.0).abs() < 1e-4,
        "container/contained skip must not stiffness-zero vel; vel={:?}",
        occ.movement.velocity
    );
    assert_eq!(occ.motion.collision.collision_interaction.last_collidee, None);
}

#[test]
fn apply_vehicle_crash_destroys_non_vehicle_into_structure() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut it = ThingTemplate::new("TossedCrew");
    it.add_kind_of(KindOf::Infantry);
    let iid = ObjectId(63);
    let mut inf = Object::new(it, iid, Team::USA);
    inf.set_position(Vec3::new(0.0, 4.0, 0.0));
    inf.movement.velocity = Vec3::new(0.0, -2.0, 0.0);
    inf.active_body_ledger.health.current = 100.0;
    logic.objects.insert(iid, inf);

    let mut st = ThingTemplate::new("WarFactory");
    st.add_kind_of(KindOf::Structure);
    st.add_kind_of(KindOf::Immobile);
    let sid = ObjectId(64);
    logic.objects.insert(sid, Object::new(st, sid, Team::GLA));

    let w = logic
        .apply_vehicle_crash_into_immobile(iid, sid)
        .expect("crash admission")
        .expect("destroy-only residual");
    assert_eq!(w, "");
    assert!(
        logic.objects.get(&iid).unwrap().status.destroyed,
        "non-vehicle fall into structure must destroyObject"
    );
}

#[test]
fn tick_shock_stun_all_queues_bounce_audio() {
    use crate::game_logic::{
        BOUNCE_SOUND_DEFAULT, KindOf, Object, ObjectId, Team, ThingTemplate,
        bounce_sound_volume,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("BounceAud");
    tmpl.add_kind_of(KindOf::Vehicle);
    let id = ObjectId(9100);
    let mut o = Object::new(tmpl, id, Team::USA);
    o.motion.shock.stun_frames = 0;
    o.set_bounce_sound(BOUNCE_SOUND_DEFAULT);
    o.record_bounce_land(2.0);
    assert!(o.motion.collision.landing_bounce.audio_pending > 0);
    logic.objects.insert(id, o);
    let before = logic.queued_audio_event_count_for_test();
    logic.tick_shock_stun_all();
    assert!(
        logic.queued_audio_event_count_for_test() > before,
        "bounce land must queue AudioEventRequest"
    );
    let events = logic.queued_audio_events.drain_requests();
    assert!(events.iter().any(|e| e.event_type == BOUNCE_SOUND_DEFAULT));
    assert!(events.iter().any(|e| e.object_id == Some(id)));
    let v = bounce_sound_volume(0.2, 10.0);
    assert!(v >= 0.25 && v <= 1.0);
    let _ = Vec3::ZERO;
}

#[test]
fn tick_shock_stun_all_samples_terrain_surface() {
    use crate::game_logic::terrain::TerrainData;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    #[cfg(feature = "game_client")]
    {
        use game_client::terrain::height_map::HeightMap;
        let mut logic = GameLogic::new();
        let mut hm = HeightMap::new(8, 8, 100.0, 1.0);
        for h in hm.heights.iter_mut() {
            *h = 0.1;
        }
        let mut terrain = TerrainData::from_heightmap(
            hm,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(70.0, 0.0, 70.0),
            0,
        );
        let ground = terrain.height_at_world(Vec3::new(10.0, 0.0, 10.0));
        terrain.water_plane_y = Some(ground + 5.0);
        logic.battle.terrain = Some(terrain);

        // C++ TerrainLogic.cpp:2119-2155 samples logical water, independently
        // of the presentation plane. Admit the wet cell to this world's owner.
        let mut map = game_engine::map_data::MapData::new();
        map.width = 8;
        map.height = 8;
        map.heightmap = vec![0; 64];
        let mut water = game_engine::polygon_trigger::PolygonTrigger::new(
            1,
            "StunSurfaceWater".into(),
            Vec::new(),
        );
        water.set_water_area(true);
        for (x, y) in [(0, 0), (70, 0), (70, 70), (0, 70)] {
            water.add_point(glam::IVec3::new(x, y, 5));
        }
        map.polygon_triggers.push(water);
        {
            let mut logical_terrain = logic.services.world_services.terrain().write().expect("own terrain");
            logical_terrain.load_map_data(map);
            assert!(logical_terrain.is_underwater(10.0, 10.0, None, None));
        }

        let mut tmpl = ThingTemplate::new("StunSurf");
        tmpl.add_kind_of(KindOf::Vehicle);
        let id = ObjectId(9001);
        let mut o = Object::new(tmpl, id, Team::USA);
        o.set_position(Vec3::new(10.0, ground, 10.0));
        o.motion.shock.stun_frames = 10;
        o.motion.surface.cell_is_underwater = false;
        logic.objects.insert(id, o);
        logic.refresh_surface_cells_and_water_edge_damage(0.0);
        assert!(logic.objects.get(&id).unwrap().motion.surface.cell_is_underwater);
        logic.objects.get_mut(&id).unwrap().motion.surface.cell_is_underwater = false;
        logic.tick_shock_stun_all();
        let o = logic.objects.get(&id).expect("obj");
        assert!(
            o.motion.surface.cell_is_underwater,
            "tick must sample underwater from terrain water plane"
        );
    }
}

#[test]
fn shock_wave_impulse_applies_on_splash_impact() {
    let mut rule = generals_sim::weapon::WeaponDefinition::new("ShockWave".into());
    rule.shock_wave_amount = 250.0;
    rule.shock_wave_radius = 100.0;
    rule.shock_wave_taper_off = 0.75;
    let mut logic = GameLogic::new();
    {
        let mut t = ThingTemplate::new("SwVic");
        t.add_kind_of(KindOf::Vehicle);
        t.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("SwVic".into(), t);
    }
    let v1 = logic
        .create_object("SwVic", Team::China, glam::Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let v2 = logic
        .create_object("SwVic", Team::China, glam::Vec3::new(500.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.objects.get_mut(&v1) {
        o.movement.velocity = glam::Vec3::ZERO;
    }
    if let Some(o) = logic.objects.get_mut(&v2) {
        o.movement.velocity = glam::Vec3::ZERO;
    }
    let n = logic.apply_shock_wave_at_impact(
        glam::Vec3::ZERO,
        glam::Vec3::ZERO,
        80.0,
        &rule,
        None,
    );
    assert!(n >= 1, "near victim shocked n={n}");
    let s1 = logic
        .objects
        .get(&v1)
        .map(|o| o.motion.physics.pending_velocity_change.length())
        .unwrap_or(0.0);
    let s2 = logic
        .objects
        .get(&v2)
        .map(|o| o.motion.physics.pending_velocity_change.length())
        .unwrap_or(0.0);
    assert!(s1 > 0.0, "near shock acceleration {s1}");
    assert!(s2 < s1 * 0.1, "far much weaker {s2} near {s1}");
    assert!(s2 < 1e-2, "far essentially unshocked {s2}");
}

#[test]
fn direct_hit_applies_dual_radius_splash_to_neighbors() {
    let mut logic = GameLogic::new();
    {
        let mut t = ThingTemplate::new("HitGun");
        t.weapons.primary_weapon_name = Some("FireBaseHowitzerGun".into());
        t.add_kind_of(KindOf::Vehicle);
        t.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("HitGun".into(), t);
        let mut ti = ThingTemplate::new("HitTgt");
        ti.add_kind_of(KindOf::Vehicle);
        ti.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("HitTgt".into(), ti);
        let mut tn = ThingTemplate::new("HitNear");
        tn.add_kind_of(KindOf::Vehicle);
        tn.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("HitNear".into(), tn);
    }
    let gun = logic
        .create_object("HitGun", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let tgt = logic
        .create_object("HitTgt", Team::China, glam::Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    let near = logic
        .create_object("HitNear", Team::China, glam::Vec3::new(90.0, 0.0, 0.0))
        .unwrap();
    for id in [tgt, near] {
        if let Some(o) = logic.objects.get_mut(&id) {
            o.active_body_ledger.health.current = 300.0;
            o.active_body_ledger.health.maximum = 300.0;
        }
    }
    // Splash candidates come from the PartitionManager (C++ iterateObjectsInRange);
    // objects created this frame enter it at the partition update.
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let hits = logic.apply_instant_hit_splash_at(
        glam::Vec3::new(80.0, 0.0, 0.0),
        40.0,
        20.0,
        25.0,
        40.0,
        gun,
        Team::USA,
        tgt,
        None,
    ).unwrap();
    assert!(hits >= 1, "neighbor in primary ring must splash");
    let nh = logic
        .objects
        .get(&near)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(nh < 300.0 - 1.0, "near took splash nh={nh}");
    let th = logic
        .objects
        .get(&tgt)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        (th - 300.0).abs() < 0.01,
        "intended skipped by splash helper"
    );
}
