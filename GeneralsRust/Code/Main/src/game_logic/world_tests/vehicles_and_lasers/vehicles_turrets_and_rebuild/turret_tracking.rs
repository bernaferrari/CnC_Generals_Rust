use super::*;

#[test]
fn private_attack_object_enters_attack_state_machine() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("PaA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1701);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("PaV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1702);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert!(
        logic
            .private_attack_object(aid, vid, -1)
            .expect("valid private attack fixture")
    );
    assert!(logic.objects[&aid].status.weapon.aiming);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::AimAtTarget
    );
    logic.timing.frame = 1;
    logic.update_combat(&[aid], 0.0).unwrap();
    assert!(logic.objects[&aid].armament.weapon.as_ref().unwrap().last_fire_time > 0.0);
}

#[test]
fn nested_attack_machine_fires_an_explicit_tertiary_slot() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut attacker_template = ThingTemplate::new("TertiaryOnlyAttacker");
    attacker_template.add_kind_of(KindOf::Infantry);
    let attacker_id = ObjectId(1711);
    logic.objects.insert(attacker_id, {
        let mut object = Object::new(attacker_template, attacker_id, Team::USA);
        object.set_position(Vec3::ZERO);
        object.set_orientation(0.0);
        crate::fixture_content::arm_slot_with_stats(
            &mut object,
            2,
            Weapon {
                damage: 73.0,
                range: 100.0,
                reload_time: 1.0,
                last_fire_time: -10.0,
                projectile_speed: 200.0,
                ..Weapon::default()
            },
        );
        object.set_active_weapon_slot(2);
        object
    });

    let mut victim_template = ThingTemplate::new("TertiaryOnlyVictim");
    victim_template.add_kind_of(KindOf::Infantry);
    let victim_id = ObjectId(1712);
    logic.objects.insert(victim_id, {
        let mut object = Object::new(victim_template, victim_id, Team::GLA);
        object.set_position(Vec3::new(20.0, 0.0, 0.0));
        object
    });

    assert!(
        logic
            .private_attack_object(attacker_id, victim_id, -1)
            .expect("valid private attack fixture")
    );
    logic.timing.frame = 1;
    logic.update_combat(&[attacker_id], 0.0).unwrap();
    logic.timing.frame = 2;
    logic.update_combat(&[attacker_id], 0.0).unwrap();

    let attacker = logic.host_object(attacker_id).expect("attacker");
    assert_eq!(attacker.armament.firing.last_fire_slot, 2);
    assert_eq!(attacker.armament.firing.last_fire_damage, 73.0);
}

#[test]
fn turret_sm_aim_to_fire_when_aligned() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TsmA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2101);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_angle_deg = 0.0;
        o.turrets.turret_ai.turret_turn_rate_rad = 1.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("TsmV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2102);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_substate, TurretSubState::Aim);
    let r = logic.tick_turret_state_machine(aid, 10.0, 1);
    assert_eq!(r, AttackAimResult::Success);
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_substate, TurretSubState::Fire);
}

#[test]
fn turret_sm_fire_returns_to_aim() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TsmA2");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2103);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_angle_deg = 0.0;
        o.turrets.turret_ai.turret_substate = TurretSubState::Fire;
        o.turrets.turret_ai.turret_target_id = Some(ObjectId(2104));
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("TsmV2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2104);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(15.0, 0.0, 0.0));
        o
    });
    let _ = logic.tick_turret_state_machine(aid, 10.0, 1);
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_substate, TurretSubState::Aim);
}

#[test]
fn turret_sm_clear_target_holds_then_recenters() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    logic.timing.frame = 100;
    let mut at = ThingTemplate::new("TsmA3");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2105);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_angle_deg = 45.0;
        o.turrets.turret_ai.turret_natural_angle_deg = 0.0;
        o.turrets.turret_ai.turret_turn_rate_rad = 1.0;
        o.turrets.turret_ai.turret_recenter_frames = 5;
        o.turrets.turret_ai.turret_substate = TurretSubState::Aim;
        o.turrets.turret_ai.turret_target_id = Some(ObjectId(99));
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    logic.set_turret_target_object(aid, None, false);
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_substate, TurretSubState::Hold);
    assert!(logic.objects[&aid].turrets.turret_ai.turret_holding);
    // Hold not elapsed
    let _ = logic.tick_turret_state_machine(aid, 0.0, 102);
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_substate, TurretSubState::Hold);
    // Hold elapsed → Recenter
    let _ = logic.tick_turret_state_machine(aid, 0.0, 200);
    assert_eq!(
        logic.objects[&aid].turrets.turret_ai.turret_substate,
        TurretSubState::Recenter
    );
    // Recenter to natural
    for f in 201..220 {
        let r = logic.tick_turret_state_machine(aid, 0.0, f);
        if logic.objects[&aid].turrets.turret_ai.turret_substate == TurretSubState::Idle {
            assert_eq!(r, AttackAimResult::Success);
            break;
        }
    }
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_substate, TurretSubState::Idle);
    assert!(logic.objects[&aid].turrets.turret_ai.turret_angle_deg.abs() < 1.0);
}

#[test]
fn turret_sm_fire_oor_returns_to_aim() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TsmA4");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2106);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_substate = TurretSubState::Fire;
        o.turrets.turret_ai.turret_target_id = Some(ObjectId(2107));
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TsmV4");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2107);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(400.0, 0.0, 0.0));
        o
    });
    let _ = logic.tick_turret_state_machine(aid, 10.0, 1);
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_substate, TurretSubState::Aim);
}

#[test]
fn set_turret_target_object_enters_aim() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TurA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2001);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_angle_deg = 0.0;
        o.turrets.turret_ai.turret_turn_rate_rad = 0.5; // fast for test
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TurV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2002);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_target_id, Some(vid));
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_substate, TurretSubState::Aim);
    assert!(logic.objects[&aid].is_trying_to_aim_at_target(vid));
    logic.set_turret_target_object(aid, None, false);
    assert!(logic.objects[&aid].turrets.turret_ai.turret_target_id.is_none());
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_substate, TurretSubState::Hold);

    // A target lost between command admission and execution takes the same
    // hold transition, including its timer and runtime bookkeeping.
    logic.timing.frame = 41;
    logic.set_turret_target_position(aid, Some(glam::Vec3::X));
    logic.set_turret_target_object(aid, Some(ObjectId(9999)), true);
    let turret = &logic.objects[&aid].turrets;
    assert_eq!(turret.turret_ai.turret_substate, TurretSubState::Hold);
    assert_eq!(turret.turret_ai.turret_hold_until_frame, 41 + turret.turret_ai.turret_recenter_frames.max(1));
    assert!(!turret.turret_ai.turret_force_attacking);
    assert!(turret.turret_runtime.target_pos.is_none());
    assert!(turret.turret_runtime.victim_team.is_none());
}

#[test]
fn tick_turret_aim_aligns_toward_target() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TurA2");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2003);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_angle_deg = 0.0;
        // Slow turn so first tick Continues if target is behind... use front.
        o.turrets.turret_ai.turret_turn_rate_rad = 0.02;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TurV2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2004);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(50.0, 0.0, 0.0)); // +X, rel ~0
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    // Already facing: one tick should Success.
    let r = logic.tick_turret_aim(aid, 1.0);
    assert_eq!(r, AttackAimResult::Success);
}

#[test]
fn tick_turret_aim_continues_while_turning() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TurA3");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2005);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_angle_deg = 0.0;
        o.turrets.turret_ai.turret_turn_rate_rad = 0.02; // ~1.1 deg/frame
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TurV3");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2006);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        // Behind: ~180 deg turn
        o.set_position(Vec3::new(-50.0, 0.0, 0.0));
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    let r = logic.tick_turret_aim(aid, 1.0);
    assert_eq!(r, AttackAimResult::Continue);
    assert!(logic.objects[&aid].turrets.turret_ai.turret_rotating);
}

#[test]
fn turret_move_loop_plays_authored_event_and_stops() {
    use crate::game_logic::audio_dispatch_impl::{
        clear_test_template_voices, set_test_per_unit_sound,
    };
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    clear_test_template_voices();
    set_test_per_unit_sound(
        "AmericaInfantryRanger",
        "TurretMoveLoop",
        "RangerTurretMoveLoop",
    );
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AmericaInfantryRanger");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(28021);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_angle_deg = 0.0;
        o.turrets.turret_ai.turret_turn_rate_rad = 0.02;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TurVicLoop");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(28022);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(-50.0, 0.0, 0.0));
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    let r = logic.tick_turret_state_machine(aid, 1.0, 1);
    assert_eq!(r, crate::game_logic::AttackAimResult::Continue);
    assert!(logic.objects[&aid].turrets.turret_ai.turret_rotating);
    assert!(
        logic.queued_audio_events.iter().any(|e| {
            e.event_type == "RangerTurretMoveLoop"
                && e.object_id == Some(aid)
                && e.is_looping
                && !e.stop
        }),
        "TurretMoveLoop must play the INI value, not the slot token: {:?}",
        logic.queued_audio_events
    );
    assert!(
        logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != "TurretMoveLoop"),
        "must not queue the TurretMoveLoop slot token: {:?}",
        logic.queued_audio_events
    );

    logic.queued_audio_events.clear();
    if let Some(u) = logic.objects.get_mut(&aid) {
        u.turrets.turret_ai.turret_turn_rate_rad = 10.0;
    }
    let _ = logic.tick_turret_state_machine(aid, 1.0, 2);
    assert!(
        !logic.objects[&aid].turrets.turret_ai.turret_rotating,
        "fast turn should snap and clear rotating"
    );
    assert!(
        logic.queued_audio_events.iter().any(|e| {
            e.event_type == "RangerTurretMoveLoop" && e.object_id == Some(aid) && e.stop
        }),
        "stopping the turret must removeAudioEvent the authored loop: {:?}",
        logic.queued_audio_events
    );
    clear_test_template_voices();
}

#[test]
fn turret_move_loop_missing_unit_sound_stays_silent() {
    use crate::game_logic::audio_dispatch_impl::clear_test_template_voices;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    clear_test_template_voices();
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("SilentTurret");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(28023);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_angle_deg = 0.0;
        o.turrets.turret_ai.turret_turn_rate_rad = 0.02;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("SilentVic");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(28024);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(-50.0, 0.0, 0.0));
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    let _ = logic.tick_turret_state_machine(aid, 1.0, 1);
    assert!(logic.objects[&aid].turrets.turret_ai.turret_rotating);
    assert!(
        logic.queued_audio_events.iter().all(|e| {
            e.event_type != "TurretMoveLoop" && e.event_type != "SilentTurretTurretMoveLoop"
        }),
        "missing UnitSpecificSounds.TurretMoveLoop must stay silent: {:?}",
        logic.queued_audio_events
    );
}

#[test]
fn voice_rapid_fire_plays_authored_per_unit_sound() {
    use crate::game_logic::audio_dispatch_impl::{
        clear_test_template_voices, set_test_per_unit_sound,
    };
    use crate::game_logic::host_gattling_tank::GattlingFireLevel;
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    clear_test_template_voices();
    set_test_per_unit_sound(
        "ChinaTankGattling",
        "VoiceRapidFire",
        "GattlingTankVoiceRapid",
    );
    set_test_per_unit_sound(
        "ChinaGattlingCannon",
        "VoiceRapidFire",
        "GattlingCannonVoiceRapid",
    );
    set_test_per_unit_sound(
        "ChinaInfantryMiniGunner",
        "VoiceRapidFire",
        "MiniGunnerVoiceRapidFire",
    );

    let mut logic = GameLogic::new();
    let mut tank_t = ThingTemplate::new("ChinaTankGattling");
    tank_t.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic.definitions.templates.insert("ChinaTankGattling".into(), tank_t);
    let tank = logic
        .create_object("ChinaTankGattling", Team::China, Vec3::ZERO)
        .expect("tank");
    {
        let o = logic.objects.get_mut(&tank).unwrap();
        o.armament.discharge.continuous_fire_level = GattlingFireLevel::Mean.as_u8();
        o.armament.firing.consecutive_shots_at_target = 6;
        o.armament.firing.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_continuous_fire(tank, Some(ObjectId(99)), 0);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "GattlingTankVoiceRapid" && e.object_id == Some(tank) }),
        "tank VoiceRapidFire must play the authored event: {:?}",
        logic.queued_audio_events
    );

    logic.queued_audio_events.clear();
    let mut bld_t = ThingTemplate::new("ChinaGattlingCannon");
    bld_t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("ChinaGattlingCannon".into(), bld_t);
    let bld = logic
        .create_object("ChinaGattlingCannon", Team::China, Vec3::ZERO)
        .expect("cannon");
    {
        let o = logic.objects.get_mut(&bld).unwrap();
        o.armament.discharge.continuous_fire_level = GattlingFireLevel::Mean.as_u8();
        o.armament.firing.consecutive_shots_at_target = 6;
        o.armament.firing.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_building_continuous_fire(bld, Some(ObjectId(99)), 0);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "GattlingCannonVoiceRapid" && e.object_id == Some(bld) }),
        "building VoiceRapidFire must play the authored event: {:?}",
        logic.queued_audio_events
    );

    logic.queued_audio_events.clear();
    let mut mini_t = ThingTemplate::new("ChinaInfantryMiniGunner");
    mini_t.add_kind_of(KindOf::Infantry).set_health(120.0);
    logic
        .definitions.templates
        .insert("ChinaInfantryMiniGunner".into(), mini_t);
    let mini = logic
        .create_object("ChinaInfantryMiniGunner", Team::China, Vec3::ZERO)
        .expect("minigunner");
    {
        let o = logic.objects.get_mut(&mini).unwrap();
        o.armament.discharge.continuous_fire_level = GattlingFireLevel::Mean.as_u8();
        // Retail Weapon.ini Infa_MiniGunnerGun ContinuousFireTwo = 12: the shot
        // must push consecutive PAST Two (FiringTracker.cpp:117-121) to enter FAST.
        o.armament.firing.consecutive_shots_at_target = 12;
        o.armament.firing.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_minigunner_continuous_fire(mini, Some(ObjectId(99)), 0);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "MiniGunnerVoiceRapidFire" && e.object_id == Some(mini) }),
        "minigunner VoiceRapidFire must play the authored event, not Attack: {:?}",
        logic.queued_audio_events
    );
    assert!(
        logic.queued_audio_events.iter().all(|e| {
            e.event_type != "VoiceRapidFire" && e.event_type != "RedMinigunnerVoiceAttack"
        }),
        "must not queue the slot token or Attack voice: {:?}",
        logic.queued_audio_events
    );
    clear_test_template_voices();
}

#[test]
fn voice_rapid_fire_missing_unit_sound_stays_silent() {
    use crate::game_logic::audio_dispatch_impl::clear_test_template_voices;
    use crate::game_logic::host_gattling_tank::GattlingFireLevel;
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    clear_test_template_voices();
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("SilentGattling");
    t.add_kind_of(KindOf::Vehicle).set_health(100.0);
    logic.definitions.templates.insert("SilentGattling".into(), t);
    let id = logic
        .create_object("SilentGattling", Team::China, Vec3::ZERO)
        .expect("silent");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.armament.discharge.continuous_fire_level = GattlingFireLevel::Mean.as_u8();
        o.armament.firing.consecutive_shots_at_target = 6;
        o.armament.firing.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_continuous_fire(id, Some(ObjectId(99)), 0);
    assert!(
        logic.queued_audio_events.iter().all(|e| {
            e.event_type != "VoiceRapidFire" && e.event_type != "SilentGattlingVoiceRapidFire"
        }),
        "missing UnitSpecificSounds.VoiceRapidFire must stay silent: {:?}",
        logic.queued_audio_events
    );
}

#[test]
fn continuous_fire_coast_deadline_uses_fired_shot_level() {
    use crate::game_logic::host_base_defense::{
        GATTLING_BUILDING_BASE_DELAY_FRAMES, GATTLING_BUILDING_COAST_FRAMES,
    };
    use crate::game_logic::host_gattling_tank::{
        GATTLING_BASE_DELAY_FRAMES, GATTLING_COAST_FRAMES, GATTLING_CONTINUOUS_FIRE_ONE,
        GattlingFireLevel, gattling_delay_frames_for_level,
    };
    use crate::game_logic::host_minigunner::{
        MINIGUNNER_BASE_DELAY_FRAMES, MINIGUNNER_COAST_FRAMES,
    };
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    // C++ FiringTracker.cpp:106-110 + Weapon.cpp:2645-2647: the coast
    // deadline is getPossibleNextShotFrame() + coast, and the next-shot frame
    // was stamped with the FIRED shot's (pre-promotion) delay — speedUp runs
    // after firing, so a spin-up shot cools on the OLD level's delay.

    let mut logic = GameLogic::new();
    let mut tank_t = ThingTemplate::new("ChinaTankGattling");
    tank_t.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic.definitions.templates.insert("ChinaTankGattling".into(), tank_t);
    let tank = logic
        .create_object("ChinaTankGattling", Team::China, Vec3::ZERO)
        .expect("tank");
    logic.timing.frame = 100;
    // Spin-up shot: consecutive 2 → 3 > ONE(2) promotes to MEAN, but the
    // shot was FIRED at BASE, so the deadline keeps the BASE delay (12f).
    {
        let o = logic.objects.get_mut(&tank).unwrap();
        o.armament.firing.consecutive_shots_at_target = GATTLING_CONTINUOUS_FIRE_ONE;
        o.armament.firing.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_continuous_fire(tank, Some(ObjectId(99)), 0);
    {
        let o = logic.objects.get(&tank).unwrap();
        assert_eq!(o.armament.discharge.continuous_fire_level, GattlingFireLevel::Mean.as_u8());
        assert_eq!(
            o.armament.discharge.continuous_fire_coast_until_frame,
            100 + GATTLING_BASE_DELAY_FRAMES + GATTLING_COAST_FRAMES
        );
    }
    // Demoting shot: MEAN with consecutive 0 → 1 < ONE(2) cools down; count
    // and victim restart together (FiringTracker.cpp:319-321) and the
    // deadline keeps the FIRED (MEAN) delay.
    {
        let o = logic.objects.get_mut(&tank).unwrap();
        o.armament.firing.consecutive_shots_at_target = 0;
        o.armament.firing.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_continuous_fire(tank, Some(ObjectId(99)), 0);
    {
        let o = logic.objects.get(&tank).unwrap();
        assert_eq!(o.armament.discharge.continuous_fire_level, GattlingFireLevel::Base.as_u8());
        assert_eq!(o.armament.firing.consecutive_shots_at_target, 0);
        assert_eq!(o.armament.firing.consecutive_shot_target.map_or(0, |id| id.0), 0);
        assert_eq!(
            o.armament.discharge.continuous_fire_coast_until_frame,
            100 + gattling_delay_frames_for_level(GattlingFireLevel::Mean) + GATTLING_COAST_FRAMES
        );
    }

    // Structure gattling: spin-up shot fired at BASE (8f) promotes to MEAN.
    let mut bld_t = ThingTemplate::new("ChinaGattlingCannon");
    bld_t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("ChinaGattlingCannon".into(), bld_t);
    let bld = logic
        .create_object("ChinaGattlingCannon", Team::China, Vec3::ZERO)
        .expect("cannon");
    logic.timing.frame = 200;
    {
        let o = logic.objects.get_mut(&bld).unwrap();
        o.armament.firing.consecutive_shots_at_target = 1; // → 2 > ONE(1)
        o.armament.firing.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_building_continuous_fire(bld, Some(ObjectId(99)), 0);
    {
        let o = logic.objects.get(&bld).unwrap();
        assert_eq!(o.armament.discharge.continuous_fire_level, GattlingFireLevel::Mean.as_u8());
        assert_eq!(
            o.armament.discharge.continuous_fire_coast_until_frame,
            200 + GATTLING_BUILDING_BASE_DELAY_FRAMES + GATTLING_BUILDING_COAST_FRAMES
        );
    }

    // MiniGunner: spin-up shot fired at BASE (15f) promotes to MEAN at
    // consecutive 7 > ONE(6).
    let mut mini_t = ThingTemplate::new("ChinaInfantryMiniGunner");
    mini_t.add_kind_of(KindOf::Infantry).set_health(120.0);
    logic
        .definitions.templates
        .insert("ChinaInfantryMiniGunner".into(), mini_t);
    let mini = logic
        .create_object("ChinaInfantryMiniGunner", Team::China, Vec3::ZERO)
        .expect("minigunner");
    logic.timing.frame = 300;
    {
        let o = logic.objects.get_mut(&mini).unwrap();
        o.armament.firing.consecutive_shots_at_target = 6;
        o.armament.firing.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_minigunner_continuous_fire(mini, Some(ObjectId(99)), 0);
    {
        let o = logic.objects.get(&mini).unwrap();
        assert_eq!(o.armament.discharge.continuous_fire_level, GattlingFireLevel::Mean.as_u8());
        assert_eq!(
            o.armament.discharge.continuous_fire_coast_until_frame,
            300 + MINIGUNNER_BASE_DELAY_FRAMES + MINIGUNNER_COAST_FRAMES
        );
    }
}

#[test]
fn turn_turret_towards_angle_snaps_within_rate() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("Snap");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(2007), Team::USA);
    o.turrets.turret_ai.turret_enabled = true;
    o.turrets.turret_ai.turret_angle_deg = 0.0;
    o.turrets.turret_ai.turret_turn_rate_rad = 0.5;
    // desired 0.1 rad — within rate → snap success
    assert!(o.turn_turret_towards_angle_rad(0.1, 1.0, 0.035));
    assert!((o.turrets.turret_ai.turret_angle_deg.to_radians() - 0.1).abs() < 1e-4);
    assert!(!o.turrets.turret_ai.turret_rotating);
}
