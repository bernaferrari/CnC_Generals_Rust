use super::*;
#[test]
fn source_zero_speed_hover_freefall_has_no_invented_motion_rates() {
    let mut source = LocomotorTemplate::new("SourceFreeFall".into());
    source.surfaces.0 = crate::game_logic::object::LOCO_SURFACE_AIR;
    source.appearance = SourceLocomotorAppearance::Hover;
    source.behavior_z = game_engine::common::ini::LocomotorBehaviorZ::SurfaceRelativeHeight;
    source.max_speed = 0.;
    source.max_speed_damaged = 0.;
    source.acceleration = 0.;
    source.acceleration_damaged = 0.;
    source.max_turn_rate = 0.;
    source.max_turn_rate_damaged = 0.;
    source.lift = 0.;
    source.lift_damaged = 0.;
    source.speed_limit_z = 999999.;
    source.preferred_height = -1.;
    let binding = admit_locomotor_definition(&source).unwrap();
    assert_eq!(binding.movement.max_speed, 0.);
    assert_eq!(binding.movement.acceleration, 0.);
    assert_eq!(binding.movement.turn_rate, 0.);
    assert_eq!(binding.max_speed_damaged, 0.);
    assert_eq!(binding.acceleration_damaged, 0.);
    assert_eq!(binding.turn_rate_damaged, 0.);
    let mut object = crate::game_logic::Object::new(
        crate::game_logic::ThingTemplate::new("SourceFreeFallActor"),
        crate::game_logic::ObjectId(92),
        crate::game_logic::Team::USA,
    );
    apply_host_locomotor_binding(&mut object, &binding);
    assert_eq!(object.movement.max_speed, 0.);
    assert_eq!(object.movement.acceleration, 0.);
    assert_eq!(object.movement.turn_rate, 0.);
    // C++ Locomotor ctor keeps m_maxLift = BIGNUM; getMaxLift uses template lift.
    assert_eq!(object.motion.locomotor.max_lift, DEFAULT_HOST_LIFT_CAP);
    assert_eq!(object.max_lift_per_tick_squared(), 0.);
}
#[test]
fn source_damaged_zero_is_not_omitted_negative_sentinel() {
    let mut source = LocomotorTemplate::new("SourceDamageZero".into());
    source.surfaces.0 = crate::game_logic::object::LOCO_SURFACE_AIR;
    source.max_speed = 2.;
    source.acceleration = 0.1;
    source.max_turn_rate = 0.2;
    source.max_speed_damaged = 0.;
    source.acceleration_damaged = 0.;
    source.max_turn_rate_damaged = 0.;
    let zero = admit_locomotor_definition(&source).unwrap();
    assert_eq!(
        (
            zero.max_speed_damaged,
            zero.acceleration_damaged,
            zero.turn_rate_damaged
        ),
        (0., 0., 0.)
    );
    source.max_speed_damaged = -1.;
    source.acceleration_damaged = -1.;
    source.max_turn_rate_damaged = -1.;
    let omitted = admit_locomotor_definition(&source).unwrap();
    assert_eq!(omitted.max_speed_damaged, omitted.movement.max_speed);
    assert_eq!(omitted.acceleration_damaged, omitted.movement.acceleration);
    assert_eq!(omitted.turn_rate_damaged, omitted.movement.turn_rate);
}
