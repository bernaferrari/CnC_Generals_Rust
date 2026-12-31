use super::*;

#[test]
fn projectile_render_input_from_tank_shell() {
    let mut p = PresentationProjectile {
        driver: Default::default(),
        id: ObjectId(7),
        position: Vec3::new(1.0, 2.0, 3.0),
        velocity: Vec3::new(10.0, 0.0, 0.0),
        target_position: Vec3::new(20.0, 2.0, 3.0),
        shooter_id: ObjectId(1),
        target_id: None,
        damage: 5.0,
        lifetime: 0.1,
        max_lifetime: 2.0,
        is_homing: false,
        projectile_object_name: "GenericTankShell".into(),
        model_key: String::new(),
        model_hidden: false,

        exhaust_name: String::new(),
    };
    let input = ProjectileRenderInput::from_presentation(&p).expect("mesh key");
    assert_eq!(input.model_key.to_ascii_lowercase(), "pmgntankshell");
    let m = input.world_matrix();
    let t = m.w_axis.truncate();
    assert!((t - p.position).length() < 1e-3);

    for tangent in [Vec3::X, Vec3::Y, -Vec3::Y, Vec3::new(-1., 2., 3.), Vec3::ZERO] {
        p.velocity = tangent;
        let pose = ProjectileRenderInput::from_presentation(&p).unwrap().world_matrix();
        let expected = tangent.try_normalize().unwrap_or(Vec3::X);
        assert!(pose.x_axis.truncate().abs_diff_eq(expected, 1e-5));
        assert!(pose.w_axis.truncate().abs_diff_eq(p.position, 1e-5));
        assert!((pose.determinant() - 1.0).abs() < 1e-5);
    }

    p.model_hidden = true;
    assert!(ProjectileRenderInput::from_presentation(&p).is_none());
}

#[test]
fn hitscan_projectile_has_no_mesh_input() {
    let p = PresentationProjectile {
        driver: Default::default(),
        id: ObjectId(8),
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        target_position: Vec3::X,
        shooter_id: ObjectId(1),
        target_id: None,
        damage: 1.0,
        lifetime: 0.0,
        max_lifetime: 1.0,
        is_homing: false,
        projectile_object_name: String::new(),
        model_key: String::new(),
        model_hidden: false,

        exhaust_name: String::new(),
    };
    assert!(ProjectileRenderInput::from_presentation(&p).is_none());
}

#[test]
fn weapon_laser_presentation_freezes_laser_name() {
    let l = crate::game_logic::host_weapon_laser::WeaponLaserBeam::new(
        "PointDefenseLaserBeam",
        ObjectId(1),
        Some(ObjectId(2)),
        (0.0, 5.0, 0.0),
        (20.0, 5.0, 10.0),
        0,
    );
    let beam = PresentationLaserBeam::from_weapon_laser(&l, 0, 0.0, false);
    assert_eq!(beam.kind, PresentationLaserKind::WeaponLaser);
    assert_eq!(beam.template_name, "PointDefenseLaserBeam");
    assert!(beam.laser_bone_name.is_empty() || beam.laser_bone_name == "LASER");
    assert!(!beam.segments.is_empty());

    let l2 = crate::game_logic::host_weapon_laser::WeaponLaserBeam::with_bone(
        "PointDefenseLaserBeam",
        "LASER",
        ObjectId(1),
        Some(ObjectId(2)),
        (0.0, 5.0, 0.0),
        (20.0, 5.0, 10.0),
        0,
    );
    let beam2 = PresentationLaserBeam::from_weapon_laser(&l2, 1, 0.0, false);
    assert_eq!(beam2.laser_bone_name, "LASER");
}

/// C++ isPowerCurrentlyInUse inverts remote detonate when charge count is 0.
#[test]
fn burton_detonate_button_gray_without_remote_charges() {
    use crate::game_logic::Team;
    use crate::presentation_frame::PresentationFrame;

    let mut logic = crate::game_logic::GameLogic::new();
    // CommandButton.ini / SpecialPower.ini / CommandSet.ini rows, admitted with the
    // world's startup content (GameEngine.cpp:428-458).
    crate::fixture_content::admit_retail_remote_c4_with_actions(
        &mut logic,
        "SpecialPower SpecialAbilityColonelBurtonRemoteCharges\n Enum = SPECIAL_REMOTE_CHARGES\n ReloadTime = 0\n PublicTimer = No\nEnd\nCommandButton Command_ColonelBurtonDetonateCharges\n Command = SPECIAL_POWER\n SpecialPower = SpecialAbilityColonelBurtonRemoteCharges\n Options = NEED_SPECIAL_POWER_SCIENCE OK_FOR_MULTI_SELECT\nEnd\nCommandButton Command_Stop\n Command = STOP\nEnd\nCommandSet AmericaInfantryColonelBurtonCommandSet\n 6 = Command_ColonelBurtonDetonateCharges\n 14 = Command_Stop\nEnd\n",
    );
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let burton_id = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("burton");
    if let Some(o) = logic.host_object_mut(burton_id) {
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![burton_id];
    }
    // A remote-charge-named stray with only a generic producer bond is not a
    // live special object — SpecialAbilityUpdate.cpp:546-558 counts the real
    // planted charges (mine_data bond), not producer attribution.
    let impostor = logic
        .create_object("RemoteC4Charge", Team::USA, glam::Vec3::new(8.0, 0.0, 0.0))
        .unwrap();
    logic.host_object_mut(impostor).unwrap().work.producer_id = Some(burton_id);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    // Retail authored slot 6 (CommandSet.ini AmericaInfantryColonelBurtonCommandSet):
    // Command_ColonelBurtonDetonateCharges. C++ grays it via
    // SpecialAbilityUpdate::isPowerCurrentlyInUse inverting SPECIAL_REMOTE_CHARGES
    // at zero special objects (SpecialAbilityUpdate.cpp:546-558).
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| !c.enabled),
        "a producer-attributed stray must not enable ColonelBurtonDetonateCharges: {:?}",
        cmds.iter()
            .map(|c| (c.command_name.as_str(), c.enabled))
            .collect::<Vec<_>>()
    );

    // Clear the stray's generic producer so the positive check below is an
    // independent regression on the real placement bond alone.
    logic.host_object_mut(impostor).unwrap().work.producer_id = None;
    let charge = logic
        .place_remote_demo_charge(
            Team::USA,
            glam::Vec3::new(5.0, 0.0, 0.0),
            Some(burton_id),
            None,
        )
        .expect("charge");
    logic.host_object_mut(charge).unwrap().work.producer_id = None;
    // Rebuild the frame for local player 0.
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| c.enabled),
        "planted remote charge must enable detonate"
    );

    assert_eq!(
        logic
            .detonate_remote_demo_charges(&[burton_id])
            .unwrap(),
        1
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| !c.enabled),
        "detonating the only charge must re-gray the button"
    );

    // C++ updateContextMultiSelect: the button enables when any selected
    // planter still owns a live charge.
    let burton2_id = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            glam::Vec3::new(4.0, 0.0, 0.0),
        )
        .expect("second burton");
    logic.host_object_mut(burton2_id).unwrap().status.selected = true;
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![burton_id, burton2_id];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| !c.enabled),
        "multi-select without a live charge stays gray"
    );

    let charge2 = logic
        .place_remote_demo_charge(
            Team::USA,
            glam::Vec3::new(9.0, 0.0, 0.0),
            Some(burton2_id),
            None,
        )
        .expect("second charge");
    logic.host_object_mut(charge2).unwrap().work.producer_id = None;
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| c.enabled),
        "any selected planter with a live charge enables detonate"
    );
}

#[test]
fn complete_events_do_not_invent_unit_ready_upgrade_building_sfx() {
    let mut snap = PresentationFrame::try_build_from_logic(&mut GameLogic::new(), 0).unwrap();
    snap.events.push(PresentationEvent::ConstructionComplete {
        id: ObjectId(1),
        template: "AmericaBarracks".into(),
    });
    snap.events.push(PresentationEvent::UpgradeComplete {
        name: "Upgrade_AmericaRangerCaptureBuilding".into(),
        player_id: 0,
        team: Team::USA,
        units_affected: 1,
    });
    snap.events.push(PresentationEvent::ProductionComplete {
        producer: ObjectId(1),
        template: "AmericaInfantryRanger".into(),
        spawned: ObjectId(2),
    });
    let names: Vec<String> = snap
        .collect_audio_events()
        .into_iter()
        .map(|e| e.event_type)
        .collect();
    assert!(
        names
            .iter()
            .all(|n| n != "BuildingComplete" && n != "UnitReady" && n != "UpgradeComplete"),
        "invented complete SFX: {names:?}"
    );
}

#[test]
fn heal_and_attack_writes_never_invent_heal_or_fire_sfx() {
    // C++ plays no SFX per heal/damage HP write and none on an attack order:
    // the only retail heal sound is CrateHeal via HealCrateCollide
    // (HealCrateCollide.cpp:36-38, MiscAudio::m_crateHeal, dispatched by the
    // crate pickup path), and per-shot audio is the weapon's authored
    // FireSound via FiringTracker::shotFired (FiringTracker.cpp:144-155).
    // Per-frame "UnitHeal" mapping used to queue x26k dead ERR(no-info)
    // tokens in the windowed drive.
    let mut snap = PresentationFrame::try_build_from_logic(&mut GameLogic::new(), 0).unwrap();
    snap.events.push(PresentationEvent::HealApplied {
        target: ObjectId(1),
        health: 50.0,
    });
    snap.events.push(PresentationEvent::HealApplied {
        target: ObjectId(1),
        health: 55.0,
    });
    snap.events.push(PresentationEvent::DamageApplied {
        target: ObjectId(2),
        amount: 5.0,
        source: Some(ObjectId(1)),
        destroyed: false,
    });
    snap.events.push(PresentationEvent::AttackTargeted {
        attacker: ObjectId(1),
        target: Some(ObjectId(2)),
    });
    let names: Vec<String> = snap
        .collect_audio_events()
        .into_iter()
        .map(|e| e.event_type)
        .collect();
    assert!(
        names.iter().all(|n| n != "UnitHeal" && n != "WeaponFire"),
        "invented heal/fire SFX: {names:?}"
    );
}

#[test]
fn capture_building_button_uses_ready_and_in_use() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut ranger);
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    ranger.capture.power = crate::game_logic::CapturePowerKind::Ranger;
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let id = logic
        .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }

    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let capture = cmds
        .iter()
        .find(|c| c.command_name.to_ascii_lowercase().contains("capture"))
        .expect("capture button");
    assert_eq!(
        capture.enabled,
        frame
            .objects
            .iter()
            .find(|o| o.id == id)
            .unwrap()
            .capture.capture_power_ready,
        "button must follow capture_power_ready"
    );

    if let Some(o) = logic.host_object_mut(id) {
        o.set_status_using_ability(true);
    }
    let busy = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let busy_btn = busy
        .unit_command_buttons()
        .into_iter()
        .find(|c| c.command_name.to_ascii_lowercase().contains("capture"))
        .expect("capture button while using ability");
    assert!(!busy_btn.enabled, "in-use capture must be gray");
}

#[test]
fn audio_keeps_delivery_phases_and_plays_each_authored_explosion_sound() {
    use crate::game_logic::combat_particles::CombatParticleKind;
    use crate::game_logic::host_economy_log::{HostMoneyAudio, HostMoneyAudioEvent};

    let mut frame = PresentationFrame::try_build_from_logic(&mut GameLogic::new(), 0).unwrap();
    let unit = ObjectId(91);
    let explosion = |template: &str| PresentationEvent::ParticleSystemSpawned {
        id: 1,
        kind: CombatParticleKind::DeathExplosion,
        template_name: template.into(),
        position: Vec3::X,
    };
    frame
        .audio
        .fx_sound_names
        .insert("FX_Hit".into(), vec!["Blast".into(), "Rattle".into()]);
    frame.audio.money_audio_event_names[0] = "Spend".into();
    frame.audio.money_audio_receipts.push(HostMoneyAudioEvent {
        player_id: 3,
        kind: HostMoneyAudio::Withdraw,
    });
    frame.events = vec![
        explosion("FX_Hit"),
        PresentationEvent::OwnerChanged {
            id: unit,
            team: Team::USA,
        },
        PresentationEvent::WeaponFireLoopStopped {
            unit,
            sound: String::new(),
        },
        explosion("WeaponFX_Missing"),
        PresentationEvent::Victory {
            winner_player: Some(3),
        },
    ];

    let audio = frame.collect_audio_events();
    let names: Vec<_> = audio
        .iter()
        .map(|request| request.event_type.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "WeaponFireLoopStop",
            "Victory",
            "Spend",
            "UnitHijacked",
            "Blast",
            "Rattle",
            "Explosion"
        ]
    );
    assert!(audio[0].stop && audio[0].object_loop_stop_only);
    assert_eq!(audio[0].object_id, Some(unit));
    assert_eq!(audio[2].player_index, Some(3));
    assert!(
        audio[4..]
            .iter()
            .all(|request| request.position == Some(Vec3::X))
    );
}

#[test]
fn hud_caps_script_rows_in_name_order_after_freezing_the_world() {
    let mut logic = GameLogic::new();
    for n in (0..20).rev() {
        let key = format!("slot{n:02}");
        logic.upsert_script_named_timer(&key, format!("timer {n}"), n % 2 == 0);
        logic.set_script_cameo_flash(key, n + 1);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.indicators.named_timers.len(), 16);
    assert_eq!(frame.indicators.cameo_flash.len(), 16);
    for n in 0..16 {
        let key = format!("slot{n:02}");
        assert_eq!(
            frame.indicators.named_timers[n],
            (key.clone(), format!("timer {n}"), n % 2 == 0)
        );
        assert_eq!(frame.indicators.cameo_flash[n], (key, n as i32 + 1));
    }
}
