use super::*;

#[test]
fn move_destination_freezes_from_host_movement() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = crate::game_logic::ThingTemplate::new("MoveDestU");
    t.set_health(40.0);
    t.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic.definitions.templates.insert("MoveDestU".into(), t);
    let id = logic
        .create_object(
            "MoveDestU",
            crate::game_logic::Team::USA,
            glam::Vec3::new(1.0, 0.0, 1.0),
        )
        .expect("u");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.movement.target_position = Some(glam::Vec3::new(9.0, 0.0, 4.0));
        obj.targeting.target = Some(crate::game_logic::ObjectId(99));
        obj.movement.set_path_coords(vec![
            glam::Vec3::new(1.0, 0.0, 1.0),
            glam::Vec3::new(9.0, 0.0, 4.0),
        ]);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.orders.move_destination, Some(glam::Vec3::new(9.0, 0.0, 4.0)));
    assert_eq!(ro.orders.attack_target, Some(crate::game_logic::ObjectId(99)));
    assert_eq!(ro.path_waypoints.len(), 2);
}

#[test]
fn projectiles_freeze_from_combat_system() {
    let mut logic = crate::game_logic::GameLogic::new();
    let weapon = crate::game_logic::Weapon::default();
    let pid = logic.combat_system_mut().fire_projectile(
        glam::Vec3::new(0.0, 0.0, 0.0),
        glam::Vec3::new(100.0, 0.0, 0.0),
        &weapon,
        crate::game_logic::ObjectId(1),
        Some(crate::game_logic::ObjectId(2)),
        200.0,
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.effects.projectiles.iter().any(|p| p.id == pid),
        "expected projectile {pid:?} in {:?}",
        frame.effects.projectiles.iter().map(|p| p.id).collect::<Vec<_>>()
    );
    assert!(
        frame
            .effects.projectiles
            .iter()
            .any(|p| (p.target_position.x - 100.0).abs() < 0.1),
        "target pos frozen"
    );
}

#[test]
fn combat_damage_does_not_spawn_floating_text() {
    // C++ addFloatingText is cash-only. DamageApplied stays an event, not a floater.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.feedback.health_events.clear_damage();
    let target = super::super::admit_health_fixture_objects(&mut logic, 11);
    let (object, events) = logic.host_object_and_health_events_mut(target).unwrap();
    object.take_damage_from(25.0, Some(crate::game_logic::ObjectId(1)), 0, events);
    assert_eq!(object.active_body_ledger.health.current, 75.0);
    let _ = logic.feedback.health_events.drain_damage();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame
            .effects.floating_texts
            .iter()
            .all(|t| !matches!(t.kind, PresentationFloatingTextKind::CombatDamage)),
        "retail addFloatingText is cash-only, no CombatDamage -N: {:?}",
        frame
            .effects.floating_texts
            .iter()
            .map(|t| (&t.kind, &t.text))
            .collect::<Vec<_>>()
    );
}

#[test]
fn damage_applied_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.feedback.health_events.clear_damage();
    let target = super::super::admit_health_fixture_objects(&mut logic, 8);
    let (object, events) = logic.host_object_and_health_events_mut(target).unwrap();
    object.take_damage_from(12.5, Some(crate::game_logic::ObjectId(1)), 0, events);
    assert_eq!(object.active_body_ledger.health.current, 87.5);
    let _ = logic.feedback.health_events.drain_damage();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::DamageApplied {
                    target,
                    amount,
                    destroyed: false,
                    ..
                } if target.0 == 8 && (*amount - 12.5).abs() < 0.01
            )
        }),
        "expected DamageApplied: {:?}",
        frame.events
    );
}

#[test]
fn move_ordered_freezes_only_completed_observations_from_its_producing_world() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut other = crate::game_logic::GameLogic::new();
    let unit = crate::game_logic::ObjectId(4);
    logic
        .feedback.movement_events
        .record(7, unit, Some([10.0, 0.0, 20.0]));
    let session = logic.feedback.movement_events.session().clone();
    let _ = logic.feedback.movement_events.drain_for_host_boundary();
    // A same-thread world cannot consume the producer's completed output.
    let foreign = PresentationFrame::try_build_from_logic(&mut other, 0).unwrap();
    assert!(
        !foreign
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::MoveOrdered { .. }))
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|event| matches!(
            event,
            PresentationEvent::MoveOrdered {
                unit: observed, destination, session: observed_session, logic_frame, sequence,
            } if *observed == unit && *destination == [10.0, 0.0, 20.0]
                && *observed_session == session && *logic_frame == 7 && *sequence == 1
        )),
        "expected producing-world MoveOrdered: {:?}",
        frame.events
    );
    let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        !next
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::MoveOrdered { .. }))
    );
    logic
        .feedback.movement_events
        .record(8, unit, Some([30.0, 0.0, 40.0]));
    let unfinished = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        !unfinished
            .events
            .iter()
            .any(|event| matches!(event, PresentationEvent::MoveOrdered { .. })),
        "presentation must not finish a pending simulation operation"
    );
    assert!(logic.feedback.movement_events.has_pending(unit));
}

#[test]
fn attack_targeted_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.events.attack_events.record(
        crate::game_logic::ObjectId(2),
        crate::game_logic::ObjectId(5),
    );
    logic.events.attack_events.complete_boundary();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::AttackTargeted {
                    attacker,
                    target: Some(t)
                } if attacker.0 == 2 && t.0 == 5
            )
        }),
        "expected AttackTargeted: {:?}",
        frame.events
    );
}

#[test]
fn owner_changed_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.events.ownership_events.record(
        crate::game_logic::ObjectId(7),
        crate::game_logic::Team::China,
        None,
    );
    logic.events.ownership_events.complete_boundary();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::OwnerChanged {
                    id,
                    team: crate::game_logic::Team::China
                } if id.0 == 7
            )
        }),
        "expected OwnerChanged: {:?}",
        frame.events
    );
}

#[test]
fn production_complete_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.events.production_events.record_complete(
        crate::game_logic::ObjectId(1),
        "TestRanger",
        crate::game_logic::ObjectId(9),
    );
    logic.events.production_events.complete_boundary();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::ProductionComplete {
                    producer,
                    template,
                    spawned
                } if producer.0 == 1 && spawned.0 == 9 && template == "TestRanger"
            )
        }),
        "expected ProductionComplete: {:?}",
        frame.events
    );
}

#[test]
fn presentation_feeds_shake_skybox_superweapon() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_pending_screen_shake(2);
    logic.queue_pending_screen_shake(5);
    logic.set_script_skybox_enabled_for_test(true);
    logic.set_script_superweapon_display_enabled_for_test(false);
    logic.set_script_named_timer_display_shown_for_test(true);
    logic.hide_script_superweapon_object_for_test(crate::game_logic::ObjectId(42));

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(frame.camera.screen_shakes.contains(&2));
    assert!(frame.camera.screen_shakes.contains(&5));
    assert!(frame.effects.script_skybox_enabled);
    assert!(!frame.indicators.superweapon_display_enabled);
    assert!(frame.indicators.named_timer_display_shown);
    assert!(frame.indicators.superweapon_hidden_objects.contains(&42));

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(ui.screen_shakes.contains(&5));
    assert!(ui.script_skybox_enabled);
    assert!(!ui.superweapon_display_enabled);
    assert!(ui.named_timer_display_shown);
    assert!(ui.superweapon_hidden_objects.contains(&42));
}

#[test]
fn presentation_feeds_camera_controls() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_pending_camera_zoom(0.55, 1.5);
    logic.queue_pending_camera_zoom_reset();
    logic.queue_pending_camera_pitch(-0.2, 0.8);
    logic.queue_pending_camera_rotate(1.0, 2.0);
    logic.queue_pending_camera_look_toward(glam::Vec3::new(10.0, 0.0, 20.0), 1.0);
    logic.set_pending_camera_look_toward_reverse_rotation(true);
    logic.queue_pending_camera_slave_enable("AmericaSpyDrone", "Bone01");
    logic.upsert_script_named_timer("TimerA", "00:30", true);
    logic.set_script_cameo_flash("Command_AmericaRanger", 3);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.camera.zoom, Some((0.55, 1.5)));
    assert!(frame.camera.zoom_reset);
    assert_eq!(frame.camera.pitch, Some((-0.2, 0.8)));
    assert_eq!(frame.camera.rotate, Some((1.0, 2.0)));
    assert_eq!(frame.look_toward.position, Some([10.0, 0.0, 20.0]));
    assert!(frame.look_toward.reverse_rotation);
    assert_eq!(
        frame
            .camera.slave_enable
            .as_ref()
            .map(|(t, b)| (t.as_str(), b.as_str())),
        Some(("AmericaSpyDrone", "Bone01"))
    );
    assert!(!frame.camera.slave_disable);
    // C++ W3DView::cameraDisableSlaveMode clears the active latch immediately.
    // The pending observation must reflect the latest admitted request, not
    // resurrect an earlier enable merely to preserve an obsolete queue mirror.
    logic.queue_pending_camera_slave_disable();
    let disabled = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(disabled.camera.slave_disable);
    assert!(disabled.camera.slave_enable.is_none());
    assert!(logic.view.session_view.camera.camera_slave_mode.is_none());
    assert!(
        frame
            .indicators.named_timers
            .iter()
            .any(|(n, t, c)| n == "TimerA" && t == "00:30" && *c)
    );
    assert!(
        frame
            .indicators.cameo_flash
            .iter()
            .any(|(b, c)| b == "Command_AmericaRanger" && *c == 3)
    );

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.camera_zoom, Some((0.55, 1.5)));
    assert!(ui.camera_zoom_reset);
    assert!(ui.named_timers.iter().any(|(n, _, _)| n == "TimerA"));
    assert!(
        ui.cameo_flash
            .iter()
            .any(|(b, c)| b.contains("Ranger") && *c == 3)
    );
}

#[test]
fn presentation_feeds_script_camera() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.set_script_time_frozen_for_test(true);
    logic.queue_pending_script_fps_limit(15);
    logic.queue_pending_view_guardband(0.25, -0.10);
    logic.queue_pending_camera_focus(glam::Vec3::new(100.0, 0.0, 200.0));
    logic.queue_pending_camera_bw_mode(true, 30);
    logic.queue_pending_camera_shaker(glam::Vec3::new(40.0, 3.0, -80.0), 2.5, 0.4, 120.0);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(frame.timing.script_time_frozen);
    assert!(frame.timing.time_frozen_for_simulation);
    assert_eq!(frame.timing.script_fps_limit, Some(15));
    assert_eq!(frame.camera.view_guardband, Some((0.25, -0.10)));
    assert_eq!(frame.camera.focus, Some([100.0, 0.0, 200.0]));
    assert_eq!(frame.camera.bw_mode, Some((true, 30)));
    assert!(
        frame
            .camera.shakers
            .iter()
            .any(|(pos, a, d, r)| (pos[0] - 40.0).abs() < 1e-5
                && (pos[1] - 3.0).abs() < 1e-5
                && (pos[2] + 80.0).abs() < 1e-5
                && (*a - 2.5).abs() < 1e-5
                && (*d - 0.4).abs() < 1e-5
                && (*r - 120.0).abs() < 1e-5)
    );

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(ui.script_time_frozen);
    assert!(ui.time_frozen_for_simulation);
    assert_eq!(ui.script_fps_limit, Some(15));
    assert_eq!(ui.view_guardband, Some((0.25, -0.10)));
    assert_eq!(ui.camera_focus, Some([100.0, 0.0, 200.0]));
    assert_eq!(ui.camera_bw_mode, Some((true, 30)));
    assert!(!ui.camera_shakers.is_empty());
}

#[test]
fn presentation_feeds_media_queue() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_pending_movie("EALogo.bik");
    logic.queue_pending_radar_movie("RadarIntro.bik");
    logic.queue_pending_music_stop();
    logic.queue_pending_popup_message("General, hold the line!");

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.messages.pending_movie.as_deref(), Some("EALogo.bik"));
    assert_eq!(frame.messages.pending_radar_movie.as_deref(), Some("RadarIntro.bik"));
    assert!(frame.messages.pending_music_stop);
    assert!(
        frame
            .messages.pending_popup_messages
            .iter()
            .any(|m| m.message.contains("hold the line"))
    );

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.pending_movie.as_deref(), Some("EALogo.bik"));
    assert_eq!(ui.pending_radar_movie.as_deref(), Some("RadarIntro.bik"));
    assert!(ui.pending_music_stop);
    assert!(
        ui.pending_popup_messages
            .iter()
            .any(|m| m.contains("hold the line"))
    );
}

#[test]
fn presentation_feeds_mission_objectives() {
    use crate::game_logic::{Player, Team};
    use crate::ui::objectives::{ObjectiveCategory, ObjectiveDisplay, ObjectiveStatus};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "ObjP", true));
    logic.upsert_mission_objective(ObjectiveDisplay {
        id: Some("OBJ_HOLD".into()),
        title: "Hold the ridge".into(),
        description: "Defend until reinforcements arrive.".into(),
        status: ObjectiveStatus::Active,
        progress: Some((1, 3)),
        category: ObjectiveCategory::Primary,
    });
    logic.upsert_mission_objective(ObjectiveDisplay {
        id: Some("OBJ_SCOUT".into()),
        title: "Scout the pass".into(),
        description: "Reveal the northern FOW.".into(),
        status: ObjectiveStatus::Completed,
        progress: None,
        category: ObjectiveCategory::Secondary,
    });

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame
            .messages.objectives
            .iter()
            .any(|o| o.title.contains("Hold the ridge") && o.status == ObjectiveStatus::Active),
        "objectives: {:?}",
        frame.messages.objectives
    );
    assert!(
        frame
            .messages.objectives
            .iter()
            .any(|o| o.id.as_deref() == Some("OBJ_SCOUT"))
    );

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.objectives.len(), frame.messages.objectives.len());
    assert!(
        ui.objectives
            .iter()
            .any(|o| o.title.contains("Hold the ridge"))
    );
    assert!(ui.objectives.iter().any(|o| {
        o.id.as_deref() == Some("OBJ_SCOUT") && o.status == ObjectiveStatus::Completed
    }));
}

#[test]
fn presentation_feeds_script_and_cinematic_ui() {
    use crate::game_logic::{Player, Team};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "ScriptP", true));
    if let Some(p) = logic.get_player_mut(0) {
        p.radar_count = 1;
        p.radar_disabled = false;
    }
    logic.push_script_ui_message("Objective updated: Hold the ridge");
    logic.set_cinematic_letterbox(true);
    logic.set_cinematic_text(Some("Incoming transmission...".into()));
    logic.set_military_caption(Some("General: Hold the line!".into()));
    logic.set_radar_forced(true);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame
            .messages.script_messages
            .iter()
            .any(|m| m.contains("Hold the ridge"))
    );
    assert!(frame.captions.cinematic_letterbox);
    assert_eq!(
        frame.captions.cinematic_text.as_deref(),
        Some("Incoming transmission...")
    );
    assert_eq!(
        frame.captions.military_caption.as_deref(),
        Some("General: Hold the line!")
    );
    assert!(frame.indicators.radar_forced);
    assert!(frame.indicators.radar_ui_enabled);

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(
        ui.script_messages
            .iter()
            .any(|m| m.contains("Hold the ridge"))
    );
    assert!(ui.cinematic_letterbox);
    assert_eq!(
        ui.cinematic_text.as_deref(),
        Some("Incoming transmission...")
    );
    assert_eq!(
        ui.military_caption.as_deref(),
        Some("General: Hold the line!")
    );
    assert!(ui.radar_forced);
    assert!(ui.radar_enabled);

    // InGameUI.cpp:4039 removes the previous caption before replacement.
    // Reusing the UI state must also clear expired messages and cinematic text.
    logic.set_military_caption(None);
    logic.set_cinematic_text(None);
    let mut next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    next.messages.script_messages.clear();
    next.apply_to_ui_state(&mut ui);
    assert!(ui.script_messages.is_empty());
    assert!(ui.cinematic_text.is_none());
    assert!(ui.military_caption.is_none());
    assert!(frame.captions.military_caption.is_some());
}

#[test]
fn presentation_feeds_radar_into_ui_state() {
    use glam::Vec3;
    let mut logic = crate::game_logic::GameLogic::new();
    logic.queue_radar_message_at(
        "Enemy spotted north",
        Vec3::new(100.0, 0.0, 200.0),
        crate::game_logic::radar_notifications::RadarKind::Attack,
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(frame.events.iter().any(|e| {
        matches!(
            e,
            PresentationEvent::RadarMessage {
                text,
                kind: 1,
                position,
                ..
            } if text.contains("Enemy") && (position.x - 100.0).abs() < 0.1
        )
    }));

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(
        ui.radar_messages.iter().any(|m| m.contains("Enemy")),
        "radar text: {:?}",
        ui.radar_messages
    );
    assert!(
        ui.radar_events
            .iter()
            .any(|e| e.kind == crate::ui::RadarPingKind::Attack),
        "radar events: {:?}",
        ui.radar_events
    );
    assert!(
        ui.radar_pings
            .iter()
            .any(|p| (p.position.x - 100.0).abs() < 0.1),
        "radar pings: {:?}",
        ui.radar_pings
    );
    assert_eq!(ui.last_radar_ping.map(|p| p.x), Some(100.0));

    // Text-only messages still advance the rolling feed, but leave the
    // previous spatial ping and its history intact.
    let mut next = frame;
    next.events = (0..34)
        .map(|i| PresentationEvent::RadarMessage {
            team: crate::game_logic::Team::USA,
            text: format!("message {i}"),
            args: Vec::new(),
            position: Vec3::ZERO,
            kind: 0,
        })
        .collect();
    next.apply_to_ui_state(&mut ui);
    assert_eq!(ui.radar_messages.len(), 32);
    assert_eq!(ui.radar_messages[0], "message 2");
    assert_eq!(ui.radar_events.len(), 35);
    assert_eq!(ui.radar_pings.len(), 1);
    assert_eq!(ui.last_radar_ping.map(|p| p.x), Some(100.0));
}
