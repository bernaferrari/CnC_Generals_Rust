use super::*;

#[test]
fn patriot_aa_secondary_auto_fires() {
    use crate::game_logic::host_base_defense::{
        PATRIOT_AIR_DAMAGE, PATRIOT_AIR_RANGE, PATRIOT_GROUND_DAMAGE, is_patriot_battery_structure,
    };
    let (mut game_logic, patriot_id, air_id) =
        crate::game_logic::game_logic::accepted_projectile_owner_tests::
            patriot_retail_battery_tests::world_with_air_target();
    {
        let p = game_logic.host_object(patriot_id).expect("patriot");
        assert!(is_patriot_battery_structure(&p.identity.template_name));
        let prim = p.armament.weapon.as_ref().expect("ground");
        assert!((prim.damage - PATRIOT_GROUND_DAMAGE).abs() < 0.01);
        // Retail AA lives in TERTIARY (SECONDARY = assist weapon).
        let sec = p.armament.tertiary_weapon.as_deref().expect("AA");
        assert!((sec.damage - PATRIOT_AIR_DAMAGE).abs() < 0.01);
        assert!((sec.range - PATRIOT_AIR_RANGE).abs() < 1.0);
        assert!(sec.can_target_air);
        assert!(!sec.can_target_ground);
    }

    let air_hp_before = game_logic
        .host_object(air_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);
    game_logic.feedback.health_events.clear_damage();
    let assets = game_logic.application_assets().expect("retail W3D owner");
    let mut observed_aa_flight = false;
    for _ in 0..80 {
        let effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(assets.as_ref()),
            ..Default::default()
        };
        game_logic.tick_logic_frame_with_script_effects(
            LOGIC_FRAME_TIMESTEP, None, None, effects, |_| {}, |_| {},
        );
        observed_aa_flight |= game_logic.weapons.combat_system.projectiles_snapshot().iter().any(|projectile| {
            projectile.target_id == Some(air_id)
                && projectile.missile_motion.is_some()
                && (projectile.damage - PATRIOT_AIR_DAMAGE).abs() < 0.01
        });
    }
    assert!(observed_aa_flight, "retail tertiary weapon must launch an owned AA missile");
    let air_hp_after = game_logic
        .host_object(air_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        air_id,
        air_hp_before,
        air_hp_after,
    );
    assert!(
        dealt > 0.0 || air_hp_after < air_hp_before,
        "Patriot AA residual must damage aircraft (dealt={dealt}, before={air_hp_before}, after={air_hp_after})"
    );
    assert!(game_logic.patriot_aa_fires() > 0);
    assert!(game_logic.base_defense_fires() > 0);
}

#[test]
fn patriot_assisted_targeting_request_assist_range() {
    use crate::game_logic::host_base_defense::{
        PATRIOT_ASSIST_DAMAGE, PATRIOT_ASSISTING_CLIP_SIZE, PATRIOT_REQUEST_ASSIST_RANGE,
    };
    // C++ assistance uses equivalent templates, the actual requester's
    // WeaponTemplate range, and the assistant's AssistedTargetingUpdate.
    let (mut game_logic, requester_id, enemy_id) =
        crate::game_logic::game_logic::accepted_projectile_owner_tests::
            patriot_retail_battery_tests::world();
    // Three batteries consume nine Energy; admit actual retail producers.
    for z in [30.0, 50.0] {
        game_logic.create_object_for_player("AmericaPowerPlant", 0, Vec3::new(10.0, 0.0, z)).unwrap();
    }
    let assistant_id = game_logic.create_object_for_player(
        "AmericaPatriotBattery", 0,
        Vec3::new(100.0, 30.0, 100.0 + PATRIOT_REQUEST_ASSIST_RANGE * 0.5),
    ).unwrap();
    let far_id = game_logic.create_object_for_player(
        "AmericaPatriotBattery", 0, Vec3::new(10.0, 30.0, 310.0),
    ).unwrap();
    assert!(!game_logic.host_object(assistant_id).unwrap().is_disabled());
    assert!(!game_logic.host_object(far_id).unwrap().is_disabled());
    {
        let enemy = game_logic.host_object_mut(enemy_id).unwrap();
        enemy.active_body_ledger.health.current = 500.0;
        enemy.active_body_ledger.health.maximum = 500.0;
        enemy.active_body_ledger.max_health = 500.0;
    }
    // An attack may limit its own shots; the assisting AI receives its own
    // authored four-shot budget, independent of this requester's budget.
    game_logic.host_object_mut(requester_id).unwrap().set_max_shots_to_fire(1);

    let enemy_hp_before = game_logic
        .host_object(enemy_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);
    game_logic.feedback.health_events.clear_damage();

    let assets = game_logic.application_assets().expect("retail W3D owner");
    let mut observed_assist_flight = false;
    // Let the real turret aim and fire; capture the actual admitted missiles.
    for _ in 0..80 {
        let effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(assets.as_ref()),
            ..Default::default()
        };
        game_logic.tick_logic_frame_with_script_effects(
            LOGIC_FRAME_TIMESTEP, None, None, effects, |_| {}, |_| {},
        );
        observed_assist_flight |= game_logic.weapons.combat_system.projectiles_snapshot().iter().any(|p| {
            p.shooter_id == assistant_id && p.target_id == Some(enemy_id)
                && p.missile_motion.is_some()
                && (p.damage - PATRIOT_ASSIST_DAMAGE).abs() < 0.01
        });
        if game_logic.patriot_assist_requests() > 0 {
            break;
        }
    }

    assert!(
        game_logic.patriot_assist_requests() > 0,
        "RequestAssistRange residual must issue assist request"
    );
    assert!(
        game_logic.patriot_assist_accepts() >= 1,
        "near assistant must accept assist residual"
    );
    // Assist fires count at fire commit, so the same-frame
    // evidence is the AssistedTargetingUpdate TEMP lock on the assist slot.
    assert_eq!(
        game_logic.host_object(assistant_id).map(|a| (a.armament.firing.weapon_lock_type, a.armament.firing.weapon_lock_slot)),
        Some((crate::game_logic::WeaponLockType::LockedTemporarily, 1)),
        "accepted assistant must TEMP-lock AssistingWeaponSlot = SECONDARY"
    );
    // Run the complete owned AI / missile / impact phases, not just the
    // assist queue. Weapon.cpp delivers damage when each projectile detonates.
    for _ in 0..(PATRIOT_ASSISTING_CLIP_SIZE * 30) {
        let effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(assets.as_ref()),
            ..Default::default()
        };
        game_logic.tick_logic_frame_with_script_effects(
            LOGIC_FRAME_TIMESTEP, None, None, effects, |_| {}, |_| {},
        );
        observed_assist_flight |= game_logic.weapons.combat_system.projectiles_snapshot().iter().any(|p| {
            p.shooter_id == assistant_id && p.target_id == Some(enemy_id)
                && p.missile_motion.is_some()
                && (p.damage - PATRIOT_ASSIST_DAMAGE).abs() < 0.01
        });
    }
    assert!(observed_assist_flight, "assistant must launch its authored assist missile");

    let enemy_hp_after = game_logic
        .host_object(enemy_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let damage_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        enemy_hp_before,
        enemy_hp_after,
    );
    // At least one assist-scale residual hit; full clip + primary is more.
    assert!(
        damage_dealt >= PATRIOT_ASSIST_DAMAGE,
        "assist residual must contribute damage (dealt={damage_dealt}, before={enemy_hp_before}, after={enemy_hp_after})"
    );
    // Fire-commit honesty (request + accept + fire) is proven via update() in
    // patriot_assist_clip_counts_exactly_four_fire_commits_via_update.
    // Far patriot never accepted.
    assert!(
        !game_logic
            .weapons.weapon_fire.pending_patriot_assists
            .iter()
            .any(|p| p.assistant_id == far_id),
        "far patriot outside RequestAssistRange must not assist"
    );
}

/// C++ Weapon::privateFireWeapon (Weapon.cpp:2476-2478) calls
/// processRequestAssistance before delivering the shot, so a shot that kills
/// the victim still recruits a free assistant.
#[test]
fn patriot_requests_assist_before_fire_even_when_shot_kills() {
    use crate::game_logic::host_base_defense::PATRIOT_REQUEST_ASSIST_RANGE;

    let (mut game_logic, requester, enemy) =
        crate::game_logic::game_logic::accepted_projectile_owner_tests::
            patriot_retail_battery_tests::world();
    game_logic.create_object_for_player("AmericaPowerPlant", 0, Vec3::new(10., 0., 30.))
        .unwrap();
    let assistant = game_logic
        .create_object_for_player(
            "AmericaPatriotBattery",
            0,
            Vec3::new(100., 30., 100. + PATRIOT_REQUEST_ASSIST_RANGE * 0.5),
        )
        .unwrap();
    assert!(!game_logic.host_object(assistant).unwrap().is_disabled());
    game_logic.host_object_mut(requester).unwrap().set_max_shots_to_fire(1);
    game_logic.host_object_mut(enemy).unwrap().active_body_ledger.health.current = 1.;

    let assets = game_logic.application_assets().unwrap();
    let mut saw_launch = false;
    for _ in 0..120 {
        let effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(assets.as_ref()),
            ..Default::default()
        };
        game_logic.tick_logic_frame_with_script_effects(
            LOGIC_FRAME_TIMESTEP, None, None, effects, |_| {}, |_| {},
        );
        if !saw_launch && game_logic.weapons.combat_system.projectiles_snapshot().iter().any(|shot| {
            shot.shooter_id == requester && shot.target_id == Some(enemy)
        }) {
            assert!(game_logic.host_object(enemy).unwrap().is_alive());
            assert!(game_logic.patriot_assist_requests() > 0);
            assert!(game_logic.patriot_assist_accepts() >= 1);
            assert_eq!(
                game_logic.host_object(assistant).unwrap().armament.firing.weapon_lock_type,
                crate::game_logic::WeaponLockType::LockedTemporarily,
            );
            saw_launch = true;
        }
        if game_logic.host_object(enemy).is_none_or(|object| !object.is_alive()) {
            break;
        }
    }
    assert!(saw_launch);
    assert!(
        game_logic.host_object(enemy).is_none_or(|object| !object.is_alive()),
        "the admitted shot must reach and kill its target",
    );
}

/// C++ Weapon::fireWeapon only reaches privateFireWeapon (and thus
/// processRequestAssistance, Weapon.cpp:2476-2478) when the weapon is READY_TO_FIRE
/// (DelayBetweenShots / clip reload elapsed). A Patriot still reloading must not
/// request assistance or fire this frame.
#[test]
fn patriot_does_not_request_assist_while_weapon_not_ready() {
    use crate::game_logic::host_base_defense::{
        PATRIOT_PRIMARY_WEAPON, PATRIOT_REQUEST_ASSIST_RANGE, PATRIOT_SECONDARY_WEAPON,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_tank_template(&mut game_logic);
    let mut patriot_tpl = crate::game_logic::ThingTemplate::new("USA_Patriot");
    patriot_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        .set_health(600.0)
        .set_primary_weapon_name(PATRIOT_PRIMARY_WEAPON)
        .set_secondary_weapon_name(PATRIOT_SECONDARY_WEAPON);
    game_logic
        .definitions.templates
        .insert("USA_Patriot".to_string(), patriot_tpl);
    let requester_id = game_logic
        .create_object("USA_Patriot", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("requester");
    let assistant_id = game_logic
        .create_object(
            "USA_Patriot",
            Team::USA,
            Vec3::new(PATRIOT_REQUEST_ASSIST_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("assistant");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    {
        let e = game_logic.host_object_mut(enemy_id).unwrap();
        e.active_body_ledger.health.current = 1.0e6;
        e.active_body_ledger.health.maximum = 1.0e6;
        e.active_body_ledger.max_health = 1.0e6;
    }
    game_logic.timing.frame = 100;
    let now = game_logic.timing.frame as f32 * LOGIC_FRAME_TIMESTEP;
    // Both Patriots just fired: every slot is mid-reload.
    for id in [requester_id, assistant_id] {
        let o = game_logic.host_object_mut(id).unwrap();
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = now;
        }
        for slot in 0..3u8 {
            if let Some(w) = o.armament.slot_mut(slot) {
                w.last_fire_time = now;
            }
        }
    }
    let hp_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let _ = game_logic.update_combat(&[requester_id, assistant_id, enemy_id], LOGIC_FRAME_TIMESTEP);

    assert_eq!(
        game_logic.patriot_assist_requests(),
        0,
        "not-ready Patriot must not request assistance"
    );
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current,
        hp_before,
        "not-ready Patriot must not fire"
    );
}

/// C++ AssistedTargetingUpdate::assistAttack (AssistedTargetingUpdate.cpp:74-75)
/// TEMP-locks the assist slot; that AssistWeapon has no RequestAssistRange, so
/// processRequestAssistance (Weapon.cpp:2476-2478) never fans out from an
/// assisting Patriot. A TEMP-locked assistant must not re-request on its ready shot.
#[test]
fn patriot_temp_locked_assistant_does_not_re_request_assist() {
    use crate::game_logic::WeaponLockType;
    use crate::game_logic::host_base_defense::{
        PATRIOT_PRIMARY_WEAPON, PATRIOT_REQUEST_ASSIST_RANGE, PATRIOT_SECONDARY_WEAPON,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_tank_template(&mut game_logic);
    let mut patriot_tpl = crate::game_logic::ThingTemplate::new("USA_Patriot");
    patriot_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        .set_health(600.0)
        .set_primary_weapon_name(PATRIOT_PRIMARY_WEAPON)
        .set_secondary_weapon_name(PATRIOT_SECONDARY_WEAPON);
    game_logic
        .definitions.templates
        .insert("USA_Patriot".to_string(), patriot_tpl);
    let assisting_id = game_logic
        .create_object("USA_Patriot", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("assisting patriot");
    let free_id = game_logic
        .create_object(
            "USA_Patriot",
            Team::USA,
            Vec3::new(PATRIOT_REQUEST_ASSIST_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("free patriot");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    {
        let e = game_logic.host_object_mut(enemy_id).unwrap();
        e.active_body_ledger.health.current = 1.0e6;
        e.active_body_ledger.health.maximum = 1.0e6;
        e.active_body_ledger.max_health = 1.0e6;
    }
    {
        let o = game_logic.host_object_mut(assisting_id).unwrap();
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
        for slot in 0..3u8 {
            if let Some(w) = o.armament.slot_mut(slot) {
                w.last_fire_time = -10.0;
            }
        }
        assert!(o.set_weapon_lock(1, WeaponLockType::LockedTemporarily));
    }
    game_logic.timing.frame = 1;
    // Only the TEMP-locked assistant runs base-defense this frame.
    let _ = game_logic.update_combat(&[assisting_id, enemy_id], LOGIC_FRAME_TIMESTEP);

    assert_eq!(
        game_logic.patriot_assist_requests(),
        0,
        "TEMP-locked assisting Patriot must not re-request assistance"
    );
    assert!(
        !game_logic
            .weapons.weapon_fire.pending_patriot_assists
            .iter()
            .any(|p| p.assistant_id == free_id),
        "no new assistant may be recruited by an assisting Patriot"
    );
}

/// C++ AssistedTargetingUpdate::assistAttack (AssistedTargetingUpdate.cpp:74-75)
/// TEMP-locks AssistingWeaponSlot (retail SECONDARY PatriotMissileAssistWeapon)
/// and aiAttackObject(victim, AssistingClipSize=4); the nested attack machine
/// fires exactly four real shots (Object::fireCurrentWeapon --m_maxShotCount)
/// then releases the TEMP lock. Assist fires are counted at fire commit, not
/// per assist command. Driven by full `update()`.
#[test]
fn patriot_assist_clip_counts_exactly_four_fire_commits_via_update() {
    use crate::game_logic::WeaponLockType;
    use crate::game_logic::host_base_defense::{
        PATRIOT_ASSIST_WEAPON, PATRIOT_ASSISTING_CLIP_SIZE, PATRIOT_PRIMARY_WEAPON,
        PATRIOT_SECONDARY_WEAPON,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_tank_template(&mut game_logic);
    let mut patriot_tpl = crate::game_logic::ThingTemplate::new("USA_Patriot");
    patriot_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        .set_health(600.0)
        .set_primary_weapon_name(PATRIOT_PRIMARY_WEAPON)
        .set_secondary_weapon_name(PATRIOT_ASSIST_WEAPON)
        .set_tertiary_weapon_name(PATRIOT_SECONDARY_WEAPON);
    game_logic
        .definitions.templates
        .insert("USA_Patriot".to_string(), patriot_tpl);

    // Requester at origin; enemy 200 west (inside requester PRIMARY 225);
    // assistant 190 east (inside RequestAssistRange 200) -> 390 from enemy:
    // outside its own PRIMARY, inside assist range.
    let _requester_id = game_logic
        .create_object("USA_Patriot", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("requester");
    let assistant_id = game_logic
        .create_object("USA_Patriot", Team::USA, Vec3::new(190.0, 0.0, 0.0))
        .expect("assistant");
    for id in [assistant_id] {
        game_logic.host_object_mut(id).unwrap().armament.firing.fixture_assisted_targeting =
            Some(crate::game_logic::host_base_defense::RETAIL_PATRIOT_ASSIST);
    }
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(-200.0, 0.0, 0.0))
        .expect("enemy");
    {
        let e = game_logic.host_object_mut(enemy_id).unwrap();
        e.active_body_ledger.health.current = 1.0e6;
        e.active_body_ledger.health.maximum = 1.0e6;
        e.active_body_ledger.max_health = 1.0e6;
        e.movement.max_speed = 0.0;
    }

    let mut saw_temp_lock = false;
    let mut released = false;
    for _ in 0..240 {
        game_logic.update();
        let a = game_logic.host_object(assistant_id).unwrap();
        if std::env::var("PROBE_325").is_ok() {
            eprintln!(
                "f={} fires={} lock={:?}/{} max={} tgt={:?}",
                game_logic.timing.frame,
                game_logic.patriot_assist_fires(),
                a.armament.firing.weapon_lock_type,
                a.armament.firing.weapon_lock_slot,
                a.armament.firing.max_shots_to_fire,
                a.targeting.target
            );
        }
        if a.armament.firing.weapon_lock_type == WeaponLockType::LockedTemporarily {
            assert_eq!(a.armament.firing.weapon_lock_slot, 1, "assist lock on SECONDARY");
            saw_temp_lock = true;
        } else if saw_temp_lock {
            released = true;
            break;
        }
    }
    assert!(game_logic.patriot_assist_accepts() >= 1);
    assert!(saw_temp_lock, "assist must take TEMP lock on SECONDARY");
    assert!(released, "TEMP lock must release when the assist clip empties");
    assert_eq!(
        game_logic.patriot_assist_fires(),
        PATRIOT_ASSISTING_CLIP_SIZE,
        "exactly AssistingClipSize assist fire commits"
    );
}

/// C++ makeAssistanceRequest (Weapon.cpp:2865-2893) gates helpers
/// only on self / isEquivalentTo / RequestAssistRange from the requester /
/// AssistedTargetingUpdate present / isFreeToAssist (AssistedTargetingUpdate.cpp:61-70:
/// isAbleToAttack + READY_TO_FIRE). No helper-to-victim weapon-range gate and no
/// "already assisting" gate.
#[test]
fn patriot_assist_request_ignores_helper_victim_range_and_already_assisting() {
    use crate::game_logic::host_base_defense::{
        PATRIOT_PRIMARY_WEAPON, PATRIOT_REQUEST_ASSIST_RANGE, PATRIOT_SECONDARY_WEAPON,
        PendingPatriotAssist,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_tank_template(&mut game_logic);
    let mut patriot_tpl = crate::game_logic::ThingTemplate::new("USA_Patriot");
    patriot_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        .set_health(600.0)
        .set_primary_weapon_name(PATRIOT_PRIMARY_WEAPON)
        .set_secondary_weapon_name(PATRIOT_SECONDARY_WEAPON);
    game_logic
        .definitions.templates
        .insert("USA_Patriot".to_string(), patriot_tpl);
    let requester_id = game_logic
        .create_object("USA_Patriot", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("requester");
    // Helper inside RequestAssistRange of the requester, but victim far beyond
    // the helper's 450 assist-weapon range.
    let far_helper = game_logic
        .create_object(
            "USA_Patriot",
            Team::USA,
            Vec3::new(-PATRIOT_REQUEST_ASSIST_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("far helper");
    // Helper already holding a live pending assist.
    let busy_helper = game_logic
        .create_object("USA_Patriot", Team::USA, Vec3::new(0.0, 0.0, 50.0))
        .expect("busy helper");
    let victim_far = PATRIOT_REQUEST_ASSIST_RANGE * 0.5 + 600.0;
    for id in [far_helper, busy_helper] {
        game_logic.host_object_mut(id).unwrap().armament.firing.fixture_assisted_targeting =
            Some(crate::game_logic::host_base_defense::RETAIL_PATRIOT_ASSIST);
    }
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(victim_far, 0.0, 0.0))
        .expect("enemy");
    for id in [requester_id, far_helper, busy_helper] {
        let o = game_logic.host_object_mut(id).unwrap();
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
        for slot in 0..3u8 {
            if let Some(w) = o.armament.slot_mut(slot) {
                w.last_fire_time = -10.0;
            }
        }
    }
    let assist = game_logic
        .host_object(busy_helper)
        .unwrap()
        .assisted_targeting()
        .expect("assist module");
    game_logic.weapons.weapon_fire.pending_patriot_assists.push(PendingPatriotAssist::new(
        busy_helper,
        enemy_id,
        requester_id,
        0,
        "USA_Patriot",
        assist,
        false,
    ));
    game_logic.timing.frame = 1;
    game_logic.process_patriot_assist_request(requester_id, enemy_id, 0);

    let accepted: Vec<_> = game_logic
        .weapons.weapon_fire.pending_patriot_assists
        .iter()
        .map(|p| p.assistant_id)
        .collect();
    assert!(
        accepted.contains(&far_helper),
        "helper beyond assist-weapon range of victim must still accept: {accepted:?}"
    );
    assert!(
        accepted.iter().filter(|&&a| a == busy_helper).count() == 1,
        "already-assisting but ready helper must still accept (replacing, hq-2qedt.114): {accepted:?}"
    );
}

/// C++ Weapon.cpp:2477-2478 gates assistance on floating-point nonzero truth,
/// and Weapon.cpp:2906-2909 squares the signed authored range. A negative
/// nonzero RequestAssistRange therefore still recruits inside its positive
/// squared radius; it is not clamped to zero.
#[test]
fn signed_negative_request_assist_range_recruits_within_squared_radius() {
    use crate::game_logic::host_base_defense::{
        RETAIL_PATRIOT_ASSIST, PATRIOT_SECONDARY_WEAPON,
    };
    const NEGATIVE_REQUEST_WEAPON: &str = "__NegativeRequestAssistRangeWitness";
    let mut game_logic = GameLogic::new();
    let mut template = generals_sim::weapon::WeaponDefinition::new(NEGATIVE_REQUEST_WEAPON.into());
    template.request_assist_range = -100.0;
    template.primary_damage = 10.0;
    template.attack_range = 300.0;
    template.clip_size = 1;
    game_logic
        .admit_receiving_weapon_snapshot(vec![(NEGATIVE_REQUEST_WEAPON.into(), template)])
        .unwrap();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_tank_template(&mut game_logic);
    let mut tpl = crate::game_logic::ThingTemplate::new("NegativeRangePatriot");
    tpl.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        .set_health(600.0)
        .set_primary_weapon_name(NEGATIVE_REQUEST_WEAPON)
        .set_secondary_weapon_name(PATRIOT_SECONDARY_WEAPON);
    game_logic
        .definitions.templates
        .insert("NegativeRangePatriot".to_string(), tpl);

    let requester = game_logic
        .create_object("NegativeRangePatriot", Team::USA, Vec3::ZERO)
        .expect("requester");
    let near_helper = game_logic
        .create_object("NegativeRangePatriot", Team::USA, Vec3::new(60.0, 0.0, 0.0))
        .expect("near helper");
    let far_helper = game_logic
        .create_object("NegativeRangePatriot", Team::USA, Vec3::new(-101.0, 0.0, 0.0))
        .expect("far helper");
    let victim = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(200.0, 0.0, 0.0))
        .expect("victim");
    for id in [requester, near_helper, far_helper] {
        let object = game_logic.host_object_mut(id).unwrap();
        object.armament.firing.fixture_assisted_targeting = Some(RETAIL_PATRIOT_ASSIST);
        for slot in 0..3u8 {
            if let Some(weapon) = object.armament.slot_mut(slot) {
                weapon.last_fire_time = -10.0;
            }
        }
        if let Some(weapon) = object.armament.weapon.as_mut() {
            weapon.last_fire_time = -10.0;
        }
    }

    game_logic.timing.frame = 1;
    game_logic.process_patriot_assist_request(requester, victim, 0);

    assert!(
        game_logic
            .weapons.weapon_fire.pending_patriot_assists
            .iter()
            .any(|pending| pending.assistant_id == near_helper),
        "negative signed RequestAssistRange must still recruit inside radius^2"
    );
    assert!(
        !game_logic
            .weapons.weapon_fire.pending_patriot_assists
            .iter()
            .any(|pending| pending.assistant_id == far_helper),
        "the squared negative radius must still exclude assistants beyond it"
    );
}

/// C++ processRequestAssistance receives the victim object pointer from
/// privateFireWeapon and scans without re-testing victim body/aliveness
/// (Weapon.cpp:2896-2910). A still-registered dead victim is not filtered out
/// by the assistance scan itself.
#[test]
fn assist_scan_does_not_recheck_victim_aliveness() {
    use crate::game_logic::host_base_defense::{
        RETAIL_PATRIOT_ASSIST, PATRIOT_PRIMARY_WEAPON, PATRIOT_REQUEST_ASSIST_RANGE,
        PATRIOT_SECONDARY_WEAPON,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_tank_template(&mut game_logic);
    let mut tpl = crate::game_logic::ThingTemplate::new("DeadVictimAssistPatriot");
    tpl.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        .set_health(600.0)
        .set_primary_weapon_name(PATRIOT_PRIMARY_WEAPON)
        .set_secondary_weapon_name(PATRIOT_SECONDARY_WEAPON);
    game_logic
        .definitions.templates
        .insert("DeadVictimAssistPatriot".to_string(), tpl);

    let requester = game_logic
        .create_object("DeadVictimAssistPatriot", Team::USA, Vec3::ZERO)
        .expect("requester");
    let helper = game_logic
        .create_object(
            "DeadVictimAssistPatriot",
            Team::USA,
            Vec3::new(PATRIOT_REQUEST_ASSIST_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("helper");
    let victim = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(200.0, 0.0, 0.0))
        .expect("victim");
    for id in [requester, helper] {
        let object = game_logic.host_object_mut(id).unwrap();
        object.armament.firing.fixture_assisted_targeting = Some(RETAIL_PATRIOT_ASSIST);
        for slot in 0..3u8 {
            if let Some(weapon) = object.armament.slot_mut(slot) {
                weapon.last_fire_time = -10.0;
            }
        }
        if let Some(weapon) = object.armament.weapon.as_mut() {
            weapon.last_fire_time = -10.0;
        }
    }
    {
        let victim_object = game_logic.host_object_mut(victim).unwrap();
        victim_object.active_body_ledger.health.current = 0.0;
        assert!(!victim_object.is_alive());
    }

    game_logic.timing.frame = 1;
    game_logic.process_patriot_assist_request(requester, victim, 0);

    assert!(
        game_logic
            .weapons.weapon_fire.pending_patriot_assists
            .iter()
            .any(|pending| pending.assistant_id == helper),
        "C++ scans assistants for the supplied victim without an aliveness re-check"
    );
}

/// C++ assistAttack on an already-assisting helper calls
/// aiAttackObject(victim, m_clipSize) again (AssistedTargetingUpdate.cpp:74-75),
/// which re-targets and resets setMaxShotCount to the full clip
/// (AIUpdate.cpp:3417). The helper has one attack state, so a re-ask must
/// replace its pending assist, not stack a duplicate.
#[test]
fn patriot_re_ask_replaces_pending_assist_and_resets_clip() {
    use crate::game_logic::host_base_defense::{
        PATRIOT_PRIMARY_WEAPON, PATRIOT_SECONDARY_WEAPON, PendingPatriotAssist,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_tank_template(&mut game_logic);
    let mut patriot_tpl = crate::game_logic::ThingTemplate::new("USA_Patriot");
    patriot_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        .set_health(600.0)
        .set_primary_weapon_name(PATRIOT_PRIMARY_WEAPON)
        .set_secondary_weapon_name(PATRIOT_SECONDARY_WEAPON);
    game_logic
        .definitions.templates
        .insert("USA_Patriot".to_string(), patriot_tpl);
    let old_requester = game_logic
        .create_object("USA_Patriot", Team::USA, Vec3::new(0.0, 0.0, -50.0))
        .expect("old requester");
    let requester_id = game_logic
        .create_object("USA_Patriot", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("requester");
    let helper = game_logic
        .create_object("USA_Patriot", Team::USA, Vec3::new(0.0, 0.0, 50.0))
        .expect("helper");
    for id in [helper] {
        game_logic.host_object_mut(id).unwrap().armament.firing.fixture_assisted_targeting =
            Some(crate::game_logic::host_base_defense::RETAIL_PATRIOT_ASSIST);
    }
    let old_victim = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(200.0, 0.0, -50.0))
        .expect("old victim");
    let new_victim = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(200.0, 0.0, 0.0))
        .expect("new victim");
    for id in [old_requester, requester_id, helper] {
        let o = game_logic.host_object_mut(id).unwrap();
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
        for slot in 0..3u8 {
            if let Some(w) = o.armament.slot_mut(slot) {
                w.last_fire_time = -10.0;
            }
        }
    }
    let assist = game_logic
        .host_object(helper)
        .unwrap()
        .assisted_targeting()
        .expect("assist module");
    // Mid-clip: one shot left on the old victim.
    let mut mid = PendingPatriotAssist::new(helper, old_victim, old_requester, 0, "USA_Patriot", assist, false);
    mid.shots_remaining = 1;
    game_logic.weapons.weapon_fire.pending_patriot_assists.push(mid);
    game_logic.timing.frame = 1;
    game_logic.process_patriot_assist_request(requester_id, new_victim, 0);

    let mine: Vec<_> = game_logic
        .weapons.weapon_fire.pending_patriot_assists
        .iter()
        .filter(|p| p.assistant_id == helper)
        .cloned()
        .collect();
    assert_eq!(mine.len(), 1, "re-ask must replace, not stack: {mine:?}");
    assert_eq!(mine[0].victim_id, new_victim);
    assert_eq!(mine[0].requester_id, requester_id);
    assert_eq!(mine[0].shots_remaining, assist.clip_size, "clip reset to full");
}

/// An accepted assist clip records the assistant's laser family
/// from its authored PRIMARY (Lazr WeaponSet), never from a `Lazr_` prefix.
#[test]
fn patriot_assist_laser_family_keys_on_authored_weapon_not_template_name() {
    use crate::game_logic::host_base_defense::{
        LAZR_PATRIOT_ASSIST_WEAPON, LAZR_PATRIOT_PRIMARY_WEAPON, LAZR_PATRIOT_SECONDARY_WEAPON,
        PATRIOT_ASSIST_WEAPON, PATRIOT_PRIMARY_WEAPON, PATRIOT_REQUEST_ASSIST_RANGE,
        PATRIOT_SECONDARY_WEAPON,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    for (name, primary, assist, air, expected_laser) in [
        ("AmericaPatriotBattery", LAZR_PATRIOT_PRIMARY_WEAPON, LAZR_PATRIOT_ASSIST_WEAPON, LAZR_PATRIOT_SECONDARY_WEAPON, true),
        ("CustomAirDefense", LAZR_PATRIOT_PRIMARY_WEAPON, LAZR_PATRIOT_ASSIST_WEAPON, LAZR_PATRIOT_SECONDARY_WEAPON, true),
        ("Lazr_AmericaPatriotBattery", PATRIOT_PRIMARY_WEAPON, PATRIOT_ASSIST_WEAPON, PATRIOT_SECONDARY_WEAPON, false),
    ] {
        let mut game_logic = GameLogic::new();
        ensure_test_player_for_team(&mut game_logic, Team::USA);
        ensure_test_tank_template(&mut game_logic);
        let mut tpl = crate::game_logic::ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .add_kind_of(KindOf::FSBaseDefense)
            .set_health(600.0)
            .set_primary_weapon_name(primary)
            .set_secondary_weapon_name(assist)
            .set_tertiary_weapon_name(air);
        game_logic.definitions.templates.insert(name.to_string(), tpl);
        let requester = game_logic.create_object(name, Team::USA, Vec3::ZERO).expect("requester");
        let helper = game_logic
            .create_object(name, Team::USA, Vec3::new(-PATRIOT_REQUEST_ASSIST_RANGE * 0.25, 0.0, 0.0))
            .expect("helper");
        let enemy = game_logic
            .create_object("TestTank", Team::GLA, Vec3::new(200.0, 0.0, 0.0))
            .expect("enemy");
        for id in [requester, helper] {
            let o = game_logic.host_object_mut(id).unwrap();
            // Programmatic templates do not carry an admitted Behavior block.
            // Install the authored module explicitly rather than deriving it from the name.
            o.armament.firing.fixture_assisted_targeting = Some(crate::game_logic::host_base_defense::RETAIL_PATRIOT_ASSIST);
            for slot in 0..3u8 {
                if let Some(w) = o.armament.slot_mut(slot) {
                    w.last_fire_time = -10.0;
                }
            }
            if let Some(w) = o.armament.weapon.as_mut() {
                w.last_fire_time = -10.0;
            }
        }
        game_logic.timing.frame = 1;
        // The assist weapon has zero RequestAssistRange. It must not inherit
        // the request range of the primary simply because that value is zero.
        game_logic.process_patriot_assist_request(requester, enemy, 1);
        assert!(game_logic.weapons.weapon_fire.pending_patriot_assists.is_empty(), "{name}: assist weapon cannot recruit");
        game_logic.host_object_mut(helper).unwrap().armament.firing.fixture_assisted_targeting = None;
        game_logic.process_patriot_assist_request(requester, enemy, 0);
        assert!(game_logic.weapons.weapon_fire.pending_patriot_assists.is_empty(), "{name}: helper without module cannot assist");
        game_logic.host_object_mut(helper).unwrap().armament.firing.fixture_assisted_targeting =
            Some(crate::game_logic::host_base_defense::RETAIL_PATRIOT_ASSIST);
        game_logic.process_patriot_assist_request(requester, enemy, 0);
        let clip = game_logic
            .weapons.weapon_fire.pending_patriot_assists
            .iter()
            .find(|p| p.assistant_id == helper)
            .unwrap_or_else(|| panic!("{name}: helper must accept the assist request"));
        assert_eq!(clip.assistant_laser, expected_laser, "{name}");
        game_logic.weapons.weapon_fire.pending_patriot_assists.clear();
        game_logic.process_patriot_assist_request(requester, enemy, 2);
        assert!(
            game_logic.weapons.weapon_fire.pending_patriot_assists.iter().any(|p| p.assistant_id == helper),
            "{name}: the authored air weapon also requests assistance",
        );
    }
}

/// The Stinger hive identity is the authored
/// KINDOF_SPAWNS_ARE_THE_WEAPONS bit, never a `StingerSite` basename. A hive
/// without live spawns cannot fire and owns the AP Rockets refresh; a
/// Stinger-named structure without the bit is an ordinary base defense.
#[test]
fn stinger_hive_gates_key_on_spawns_are_the_weapons_not_template_name() {
    use crate::game_logic::host_base_defense::{STINGER_PRIMARY_WEAPON, STINGER_SECONDARY_WEAPON};
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    for (name, spawns_are_weapons) in [("CustomHiveDefense", true), ("GLAStingerSite", false)] {
        let mut game_logic = GameLogic::new();
        ensure_test_tank_template(&mut game_logic);
        let mut tpl = crate::game_logic::ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .add_kind_of(KindOf::FSBaseDefense)
            .set_health(400.0)
            .set_primary_weapon_name(STINGER_PRIMARY_WEAPON)
            .set_secondary_weapon_name(STINGER_SECONDARY_WEAPON);
        if spawns_are_weapons {
            tpl.add_kind_of(KindOf::SpawnsAreTheWeapons);
        }
        game_logic.definitions.templates.insert(name.to_string(), tpl);
        let site = game_logic.create_object(name, Team::GLA, Vec3::ZERO).expect("site");
        let _enemy = game_logic
            .create_object("TestTank", Team::USA, Vec3::new(40.0, 0.0, 0.0))
            .expect("enemy");
        {
            let s = game_logic.host_object_mut(site).unwrap();
            for slot in 0..3u8 {
                if let Some(w) = s.armament.slot_mut(slot) {
                    w.last_fire_time = -10.0;
                }
            }
        }
        game_logic.timing.frame = 1;
        game_logic.try_base_defense_fire(site);
        assert_eq!(
            game_logic.base_defense_fires() == 0,
            spawns_are_weapons,
            "{name}: a hive with no live spawns never fires itself"
        );
        assert_eq!(game_logic.apply_stinger_ap_rockets_upgrade(site), spawns_are_weapons, "{name}");
    }
}
