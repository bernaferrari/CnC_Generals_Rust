use super::*;

#[test]
fn standalone_pilot_parachute_open_dist() {
    use crate::game_logic::host_usa_pilot::{
        EJECT_PILOT_TEMPLATE, PARACHUTE_OPEN_DIST, significantly_above_terrain_threshold,
    };

    let mut game_logic = GameLogic::new();
    let mut template = ThingTemplate::new(EJECT_PILOT_TEMPLATE);
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    game_logic.definitions.templates.insert(EJECT_PILOT_TEMPLATE.into(), template);
    let air_y = significantly_above_terrain_threshold() + PARACHUTE_OPEN_DIST + 80.0;
    let pilot_id = game_logic
        .create_object(EJECT_PILOT_TEMPLATE, Team::USA, Vec3::new(0.0, air_y, 0.0))
        .unwrap();
    game_logic.host_object_mut(pilot_id).unwrap().apply_eject_parachuting();
    let start_y = game_logic.host_object(pilot_id).unwrap().get_position().y;
    assert!(
        !game_logic
            .host_object(pilot_id)
            .unwrap()
            .is_parachute_open(),
        "starts freefall closed"
    );

    // Tick freefall until OpenDist opens the standalone chute.
    let ids = [pilot_id];
    let mut opened_y = None;
    for _ in 0..20 {
        game_logic
            .update_ai(&ids, 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        let p = game_logic.host_object(pilot_id).expect("pilot");
        if p.is_parachute_open() {
            opened_y = Some(p.get_position().y);
            break;
        }
        assert!(
            p.is_parachuting(),
            "must still be parachuting during freefall"
        );
    }
    let opened_y = opened_y.expect("OpenDist residual must open chute");
    assert_eq!(
        game_logic.usa_pilot_registry().parachute_opens,
        1,
        "parachute open counter"
    );
    let fallen = start_y - opened_y;
    assert!(
        fallen + 0.5 >= PARACHUTE_OPEN_DIST,
        "chute open residual after ≥OpenDist freefall, fallen={fallen}"
    );
    assert_eq!(
        game_logic.usa_pilot_registry().parachute_lands,
        0,
        "must not land on the open frame (still elevated)"
    );

    // Finish landing.
    for _ in 0..100 {
        game_logic
            .update_ai(&ids, 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        if game_logic.usa_pilot_registry().parachute_lands > 0 {
            break;
        }
    }
    assert_eq!(game_logic.usa_pilot_registry().parachute_lands, 1);
    assert!(
        game_logic
            .host_object(pilot_id)
            .unwrap()
            .get_position()
            .y
            .abs()
            < 0.1
    );
}

#[test]
fn standalone_pilot_parachute_pitch_roll_sway() {
    use crate::game_logic::host_usa_pilot::{
        EJECT_PILOT_TEMPLATE, PARACHUTE_OPEN_DIST, parachute_initial_pitch_rate,
        parachute_initial_roll_rate, significantly_above_terrain_threshold,
    };

    let mut game_logic = GameLogic::new();
    let mut template = ThingTemplate::new(EJECT_PILOT_TEMPLATE);
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    game_logic.definitions.templates.insert(EJECT_PILOT_TEMPLATE.into(), template);
    let air_y = significantly_above_terrain_threshold() + PARACHUTE_OPEN_DIST + 200.0;
    let pilot_id = game_logic
        .create_object(EJECT_PILOT_TEMPLATE, Team::USA, Vec3::new(0.0, air_y, 0.0))
        .unwrap();
    game_logic.host_object_mut(pilot_id).unwrap().apply_eject_parachuting();
    let ids = [pilot_id];

    // Freefall residual: pitch/roll stay 0 until open.
    for _ in 0..5 {
        game_logic
            .update_ai(&ids, 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        let p = game_logic.host_object(pilot_id).expect("pilot");
        if p.is_parachute_open() {
            break;
        }
        assert!(
            p.parachute_pitch().abs() < 1e-6 && p.parachute_roll().abs() < 1e-6,
            "freefall residual must not sway before chute opens"
        );
    }

    // Open residual then step pitch/roll spring-damper.
    let mut saw_open = false;
    let mut saw_non_zero_sway = false;
    for _ in 0..80 {
        game_logic
            .update_ai(&ids, 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        let p = game_logic.host_object(pilot_id).expect("pilot");
        if p.is_parachute_open() {
            saw_open = true;
            // Open frame seeds rates; subsequent frames integrate angles.
            if p.parachute_pitch().abs() > 1e-6 || p.parachute_roll().abs() > 1e-6 {
                saw_non_zero_sway = true;
                break;
            }
        }
        if game_logic.usa_pilot_registry().parachute_lands > 0 {
            break;
        }
    }
    assert!(saw_open, "OpenDist residual must open chute for sway");
    assert!(
        saw_non_zero_sway,
        "pitch/roll sway residual must leave zero after open frames"
    );
    assert!(
        game_logic.usa_pilot_registry().parachute_sway_ticks > 0,
        "sway counter must tick while chute open"
    );
    // Seed residual honesty: open sets deterministic mid rates.
    let open_seed_ok =
        parachute_initial_pitch_rate().abs() > 0.0 && parachute_initial_roll_rate().abs() > 0.0;
    assert!(open_seed_ok, "deterministic mid pitch/roll rate seed");

    // Land residual clears sway angles.
    for _ in 0..200 {
        game_logic
            .update_ai(&ids, 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        if game_logic.usa_pilot_registry().parachute_lands > 0 {
            break;
        }
    }
    assert_eq!(game_logic.usa_pilot_registry().parachute_lands, 1);
    let landed = game_logic.host_object(pilot_id).expect("pilot");
    assert!(!landed.is_parachuting(), "land residual clears parachuting");
    assert!(
        landed.parachute_pitch().abs() < 1e-6 && landed.parachute_roll().abs() < 1e-6,
        "land residual must clear pitch/roll sway state"
    );
}
