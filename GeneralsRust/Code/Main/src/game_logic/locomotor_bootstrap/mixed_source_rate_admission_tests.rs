use super::*;
#[test]
fn native_binding_uses_actual_common_min_rates_in_seconds() {
    let properties = HashMap::from([
        ("Speed".into(), "60".into()),
        ("MinSpeed".into(), "15".into()),
        ("MinTurnSpeed".into(), "12".into()),
        ("Acceleration".into(), "900".into()),
        ("TurnRate".into(), "90".into()),
        ("Braking".into(), "1800".into()),
        ("Surfaces".into(), "AIR".into()),
        ("Appearance".into(), "THRUST".into()),
    ]);
    let common = parse_locomotor_template_definition("ThrustRates", &properties).unwrap();
    assert_eq!(common.min_speed, 15.0);
    assert_eq!(common.min_turn_speed, 12.0);
    assert!((common.max_speed - 2.0).abs() < 0.0001);
    assert!((common.acceleration - 1.0).abs() < 0.0001);
    let host = admit_locomotor_definition(&common).unwrap();
    assert_eq!(host.min_speed, 15.0);
    assert_eq!(host.min_turn_speed, 12.0);
    assert!((host.movement.max_speed - 60.0).abs() < 0.001);
    assert!((host.movement.acceleration - 900.0).abs() < 0.01);
    assert!((host.braking - 1800.0).abs() < 0.01);
    let core = gamelogic::locomotor::ini_bridge::from_common_ini_template(&common);
    assert!((core.min_speed - 0.5).abs() < 0.0001);
    assert!((core.min_turn_speed - 0.4).abs() < 0.0001);
}
