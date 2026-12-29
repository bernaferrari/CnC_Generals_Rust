use super::*;

#[test]
fn attack_ground_advances_reload_without_victim() {
    let mut game_logic = GameLogic::new();
    let attacker_id = setup_ground_attacker(
        &mut game_logic,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 0.0),
    );

    game_logic.timing.frame = 60; // t=1s
    let last_fire_before = game_logic
        .host_object(attacker_id)
        .and_then(|obj| obj.armament.weapon.as_ref())
        .map(|weapon| weapon.last_fire_time)
        .unwrap_or_default();

    game_logic.update_combat(&[attacker_id], 1.0 / 60.0)
        .expect("ground attack combat update");

    let last_fire_after = game_logic
        .host_object(attacker_id)
        .and_then(|obj| obj.armament.weapon.as_ref())
        .map(|weapon| weapon.last_fire_time)
        .unwrap_or_default();
    assert!(
        last_fire_after > last_fire_before,
        "ground attack should consume a shot even when no unit is hit"
    );
}

#[test]
fn force_attack_ground_can_damage_friendlies() {
    let mut game_logic = GameLogic::new();
    let attacker_id = setup_ground_attacker(
        &mut game_logic,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(15.0, 0.0, 0.0),
    );
    let friendly_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(15.0, 0.0, 0.0))
        .expect("friendly should be created from template");

    game_logic.timing.frame = 60; // t=1s
    let health_before = game_logic
        .host_object(friendly_id)
        .expect("friendly should exist")
        .active_body_ledger.health
        .current;

    game_logic.update_combat(&[attacker_id, friendly_id], 1.0 / 60.0)
        .expect("ground attack combat update");
    // update_combat accepts the shot; the production projectile phase then
    // applies its (sub-frame) delivery.
    game_logic.drain_pending_projectiles_into_combat();

    let health_after = game_logic
        .host_object(friendly_id)
        .expect("friendly should exist")
        .active_body_ledger.health
        .current;
    assert!(
        health_after < health_before,
        "forced ground attack should allow friendly fire like classic force-fire behavior"
    );
}
