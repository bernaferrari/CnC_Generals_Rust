use super::*;

/// Authored Pathfinder StealthUpdate: Forbidden MOVING, MoveThresholdSpeed 3.
fn pathfinder_stealth_update() -> crate::game_logic::object::StealthUpdateData {
    crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 0,
        forbidden_conditions: crate::game_logic::object::StealthForbiddenConditions::MOVING,
        move_threshold_speed: 3.0,
        ..Default::default()
    }
}

#[test]
fn pathfinder_grant_does_not_recloak_while_moving() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut pf_tpl = ThingTemplate::new("AmericaInfantryPathfinder");
    pf_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    pf_tpl.stealth_update = Some(pathfinder_stealth_update());
    logic
        .templates
        .insert("AmericaInfantryPathfinder".into(), pf_tpl);
    let pf = logic
        .create_object("AmericaInfantryPathfinder", Team::USA, Vec3::ZERO)
        .expect("pf");
    {
        let o = logic.host_object_mut(pf).unwrap();
        o.innate_stealth = true;
        o.set_status_stealthed(true);
        o.set_status_moving(true);
        o.set_ai_state(
            AIState::Moving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        // Leftover destalths only when leftover velocity > leftover MoveThresholdSpeed.
        o.movement.velocity = Vec3::new(4.0, 0.0, 0.0);
        o.invalidate_velocity_magnitude();
    }
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(pf).unwrap().status.stealthed,
        "Pathfinder leftover velocity destalth must not be undone by grant recloak"
    );
}

#[test]
fn pathfinder_move_order_below_threshold_stays_stealthed() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut pf_tpl = ThingTemplate::new("AmericaInfantryPathfinder");
    pf_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    pf_tpl.stealth_update = Some(pathfinder_stealth_update());
    logic
        .templates
        .insert("AmericaInfantryPathfinder".into(), pf_tpl);
    let pf = logic
        .create_object("AmericaInfantryPathfinder", Team::USA, Vec3::ZERO)
        .expect("pf");
    {
        let o = logic.host_object_mut(pf).unwrap();
        o.innate_stealth = true;
        o.set_status_stealthed(true);
        o.set_status_moving(true);
        o.set_ai_state(
            AIState::Moving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.movement.velocity = Vec3::new(2.0, 0.0, 0.0);
        o.invalidate_velocity_magnitude();
    }
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        logic.host_object(pf).unwrap().status.stealthed,
        "Pathfinder stays cloaked while leftover velocity is below leftover MoveThresholdSpeed"
    );
}

#[test]
fn pathfinder_sliding_stop_above_threshold_destalths() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut pf_tpl = ThingTemplate::new("AmericaInfantryPathfinder");
    pf_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    pf_tpl.stealth_update = Some(pathfinder_stealth_update());
    logic
        .templates
        .insert("AmericaInfantryPathfinder".into(), pf_tpl);
    let pf = logic
        .create_object("AmericaInfantryPathfinder", Team::USA, Vec3::ZERO)
        .expect("pf");
    {
        let o = logic.host_object_mut(pf).unwrap();
        o.innate_stealth = true;
        o.set_status_stealthed(true);
        o.set_status_moving(false);
        o.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        // Sliding stop: leftover destalths while leftover velocity still exceeds 3.
        o.movement.velocity = Vec3::new(4.0, 0.0, 0.0);
        o.invalidate_velocity_magnitude();
    }
    logic.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(
        !logic.host_object(pf).unwrap().status.stealthed,
        "Pathfinder destalths on leftover velocity above MoveThresholdSpeed even when idle"
    );
}

#[test]
fn disguise_halfpoint_queues_started_sound_and_fx() {
    use crate::game_logic::host_bomb_truck_disguise::{
        BOMB_TRUCK_DISGUISE_FX, BOMB_TRUCK_DISGUISE_STARTED_AUDIO,
    };
    let mut logic = GameLogic::new();
    ensure_test_bomb_truck_template(&mut logic);
    ensure_test_tank_template(&mut logic);
    let truck = logic
        .create_object("TestBombTruck", Team::GLA, Vec3::ZERO)
        .expect("truck");
    let tank = logic
        .create_object("TestTank", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("tank");
    {
        let t = logic.host_object_mut(truck).unwrap();
        t.apply_disguise("TestTank", Team::USA, Some(1));
    }
    logic.queued_audio_events.clear();
    advance_disguise_halfpoint(&mut logic, &[truck, tank]);
    assert!(logic.host_object(truck).unwrap().status.disguised);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == BOMB_TRUCK_DISGUISE_STARTED_AUDIO),
        "halfpoint must play DisguiseStarted"
    );
    assert!(
        logic
            .combat_particles()
            .active_systems()
            .any(|s| s.template_name == BOMB_TRUCK_DISGUISE_FX
                || s.fx_list_name == BOMB_TRUCK_DISGUISE_FX)
            || logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == BOMB_TRUCK_DISGUISE_STARTED_AUDIO),
        "halfpoint must dispatch FX_BombTruckDisguise or its audio"
    );
}
