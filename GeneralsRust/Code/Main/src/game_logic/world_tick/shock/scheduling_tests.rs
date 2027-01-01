use super::*;
use generals_sim::world_rules::MotionRules;

const BODY: ObjectId = ObjectId(41);

fn integrate(world: &mut GameLogic) -> bool {
    world
        .integrate_owned_physics_motion_with_stun_hint(&mut Default::default())
        .unwrap()
}

fn toss(height: f32, speed: f32) -> GameLogic {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("TossedVehicle");
    template.add_kind_of(KindOf::Vehicle).set_health(1000.);
    let mut body = Object::new(template, BODY, Team::USA);
    body.set_position(Vec3::new(200., height, 200.));
    body.set_velocity_per_tick(Vec3::Y * speed);
    body.motion.physics_motion.was_airborne_last_frame = true;
    body.motion.shock.arm_no_duration_stun();
    body.motion.shock.allow_bounce = true;
    body.motion.shock.was_airborne = true;
    body.set_bounce_sound("DebrisBounce");
    body.motion.collision.immune_to_falling_damage = true;
    world.add_object(body);
    world.queued_audio_events.clear();
    world
}

#[test]
fn stunned_motion_has_one_swept_step_and_status_never_moves_the_body() {
    let mut world = toss(30., 3.);
    let g = world.objects[&BODY].gravity_per_tick_squared();
    for tick in 1..=4 {
        world.timing.frame = tick;
        assert!(integrate(&mut world));
        let before_status = world.objects[&BODY].get_position();
        let t = tick as f32;
        let expected = 30. + 3. * t + g * t * (t + 1.) * 0.5;
        assert!((before_status.y - expected).abs() < 0.0001);
        world.finish_stuns_and_queue_landing_audio();
        let body = &world.objects[&BODY];
        assert_eq!(body.get_position(), before_status);
        assert!((body.velocity_per_tick().y - (3. + g * t)).abs() < 0.0001);
        assert!(body.status.disabled.freefall && body.is_shock_stunned());
    }
}

#[test]
fn stunned_rebound_is_independent_of_where_the_tick_crosses_the_floor() {
    for height in [0.25, 3.75] {
        let mut world = toss(height, -4.);
        let body = &world.objects[&BODY];
        let g = body.gravity_per_tick_squared();
        let kick = (4. - g) * body.physics_ground_rebound();
        world.tick_shock_stun_all();
        let body = &world.objects[&BODY];
        assert_eq!(body.get_position().y, 0.);
        assert_eq!(body.movement.velocity.y, 0.);
        assert!((body.motion.physics.pending_velocity_change.y - kick * generals_sim::time::LOGIC_FRAMES_PER_SECOND).abs() < 0.0001);
        assert!(body.is_shock_stunned() && body.motion.shock.grounded_once);
        assert_eq!(body.motion.collision.landing_bounce.events, 1);
        world.timing.frame += 1;
        world.tick_shock_stun_all();
        let body = &world.objects[&BODY];
        assert!((body.get_position().y - (kick + g)).abs() < 0.0001);
        assert_eq!(body.motion.collision.landing_bounce.events, 1);
        assert_eq!(world.queued_audio_events.iter().filter(|e| e.event_type == "DebrisBounce").count(), 1);
    }
}

#[test]
fn stunned_held_cargo_never_tumbles_or_falls_out_of_its_carrier() {
    let mut world = toss(10., -4.);
    let body = world.objects.get_mut(&BODY).unwrap();
    body.status.disabled.held = true;
    body.motion.shock.pitch_rate = 0.5;
    let pose = body.get_transform_matrix();
    world.tick_shock_stun_all();
    let body = &world.objects[&BODY];
    assert_eq!(body.get_transform_matrix(), pose);
    assert_eq!(body.velocity_per_tick(), -Vec3::Y * 4.);
    assert_eq!(body.motion.collision.landing_bounce.events, 0);
}

#[test]
fn stunned_body_lands_on_its_bridge_without_resampling_the_riverbed() {
    use crate::game_logic::pathfinding::PathfindingGround;
    let mut world = toss(22., -4.);
    let grid = &mut world.pathfinding_system.grid;
    grid.stamp_bridge_deck(
        Vec3::new(160., 20., 160.),
        Vec3::new(240., 20., 160.),
        Vec3::new(160., 20., 240.),
        Vec3::new(240., 20., 240.),
        false,
        &PathfindingGround::Flat(0.),
    );
    let layer = grid.first_bridge_layer_id().expect("bridge layer");
    let body = world.objects.get_mut(&BODY).unwrap();
    body.motion.pathfind_layer = layer;
    body.motion.surface.cell_is_cliff = true;
    body.motion.surface.cell_is_underwater = true;
    world.tick_shock_stun_all();
    let body = &world.objects[&BODY];
    assert!(body.is_alive());
    assert_eq!(body.motion.surface.ground_height, 20.);
    assert_eq!(body.get_position().y, 20.);
    assert!(body.motion.physics.pending_velocity_change.y > 0.);
    assert!(!body.motion.surface.cell_is_cliff && !body.motion.surface.cell_is_underwater);
    assert!(!body.status.disabled.freefall && body.motion.shock.grounded_once);
}

#[test]
fn landing_audio_does_not_wake_a_resting_peer_or_advance_an_inactive_body() {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("FixedBody");
    template.add_kind_of(KindOf::Structure);
    let mut stationary = Object::new(template, BODY, Team::Neutral);
    stationary.set_position(Vec3::new(200., 0., 200.));
    stationary.set_bounce_sound("DebrisBounce");
    stationary.record_bounce_land(1.);
    let pose = stationary.get_transform_matrix();
    world.add_object(stationary);
    let peer = ObjectId(42);
    let mut template = ThingTemplate::new("ParkedTank");
    template.add_kind_of(KindOf::Vehicle);
    world.add_object(Object::new(template, peer, Team::USA));
    world.objects.settle(|o| o.id == peer);
    assert!(world.objects.is_resting(&peer));
    world.tick_shock_stun_all();
    let body = &world.objects[&BODY];
    assert_eq!(body.get_transform_matrix(), pose);
    assert_eq!(body.movement.velocity, Vec3::ZERO);
    assert_eq!(body.motion.collision.landing_bounce.audio_pending, 0);
    assert!(world.objects.is_resting(&peer));
}

#[test]
fn quiet_physics_keeps_clean_rows_and_still_services_yield_and_stun() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = MotionRules::Enhanced;
    let mut template = ThingTemplate::new("Hulk");
    template.add_kind_of(KindOf::Hulk);
    let mut body = Object::new(template, BODY, Team::Neutral);
    body.set_position(Vec3::new(200., 0., 200.));
    body.set_loose(Vec3::ONE).rest();
    body.clear_blocked_frame_state();
    world.add_object(body);
    world.refresh_surface_cells_and_water_edge_damage(0.);
    assert_eq!(world.objects.active_mask() & GameLogic::STUN_OR_LANDING, 0);

    world.refresh_surface_cells_and_water_edge_damage(0.);
    assert!(!integrate(&mut world));
    // Dirty rows would match every mask until the next active_mask call.
    assert_eq!(world.objects.candidates(GameLogic::STUN_OR_LANDING).count(), 0);

    world.objects[&BODY].motion.movement_yield.request_other_move_away = Some(ObjectId(7));
    assert!(!integrate(&mut world));
    assert!(world.objects[&BODY].motion.movement_yield.request_other_move_away.is_none());
    world.objects[&BODY].motion.movement_yield.move_away_frames = 1;
    assert!(!integrate(&mut world));
    assert_eq!(world.objects[&BODY].motion.movement_yield.move_away_frames, 0);

    world.objects[&BODY].motion.shock.stun_frames = 2;
    assert!(!world.objects[&BODY].needs_physics_bookkeeping());
    assert!(integrate(&mut world));
}

#[test]
fn loose_landing_schedules_audio_in_the_impact_tick() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = MotionRules::Enhanced;
    world.services.world_services.terrain().write().unwrap().height_map_mut()
        .admit(81, 81, 0, vec![0; 81 * 81]).unwrap();
    let mut body = Object::new(ThingTemplate::new("Crate"), BODY, Team::Neutral);
    body.set_position(Vec3::new(200., 0.5, 200.));
    body.motion.physics.physics_mass = 25.;
    body.motion.collision.landing_bounce.sound_name = "DebrisBounce".into();
    body.set_loose(Vec3::ONE).push(-Vec3::Y * 60., Vec3::ZERO);
    world.add_object(body);
    world.queued_audio_events.clear();
    assert_eq!(world.objects.active_mask() & GameLogic::STUN_OR_LANDING, 0);

    assert!(integrate(&mut world));
    assert!(world.objects[&BODY].motion.collision.landing_bounce.audio_pending > 0);
    world.finish_stuns_and_queue_landing_audio();
    assert_eq!(world.objects[&BODY].motion.collision.landing_bounce.audio_pending, 0);
    assert!(world.queued_audio_events.iter().any(|e| e.event_type == "DebrisBounce"));
}
