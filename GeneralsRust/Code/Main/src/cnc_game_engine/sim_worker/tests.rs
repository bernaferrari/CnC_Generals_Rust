use super::*;

#[cfg(feature = "game_client")]
#[test]
#[ignore = "native GPU and game services"]
fn stalled_display_keeps_ticking_until_the_requested_observation() {
    stalled_display(Stall::Ordinary);
}

#[cfg(feature = "game_client")]
#[test]
#[ignore = "native GPU and game services"]
fn skipped_snapshots_retain_coincident_surface_hits_once() {
    stalled_display(Stall::Strike);
}

#[cfg(feature = "game_client")]
#[test]
#[ignore = "native GPU and game services"]
fn waiting_input_stops_an_overdue_batch_after_the_current_tick() {
    stalled_display(Stall::Overdue { reserved: false });
    stalled_display(Stall::Overdue { reserved: true });
}

#[cfg(feature = "game_client")]
enum Stall {
    Ordinary,
    Strike,
    Overdue { reserved: bool },
}

#[cfg(feature = "game_client")]
fn stalled_display(case: Stall) {
    let strike = matches!(case, Stall::Strike);
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 64,
        height: 64,
        ..Default::default()
    })
    .unwrap();
    let graphics = {
        let engine = engine.lock();
        GraphicsSystem::new(
            engine.device(),
            engine.queue(),
            engine.color_format(),
            engine.depth_format(),
        )
        .unwrap()
    };
    let mut owner = super::super::match_owner::MatchOwner::new(GameLogic::new());
    let original = std::ptr::from_ref(owner.host());
    let mut payload = SimPublishPayload {
        game_logic: owner.start_tick(17, None, None),
        visuals: TickVisuals::default(),
    };
    if strike {
        use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;
        use crate::game_logic::{GameMode, Team};
        let world = &mut payload.game_logic;
        world.prepare_native_command_mode(GameMode::Shell);
        world.timing.frame = 32;
        for id in 1..=2 {
            world.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
                ObjectId(9000 + id),
                Team::China,
                glam::Vec3::new(64., 0., 64.),
                0,
                id,
            );
        }
    }
    let mut order = crate::game_logic::AudioEventRequest::new("RangerVoiceMove");
    order.resolved_sound_event = true;
    order.unit_response = true;
    let mut stop =
        crate::game_logic::AudioEventRequest::new("TruckEngineLoop").with_object(ObjectId(701));
    stop.resolved_sound_event = true;
    stop.stop = true;
    stop.object_loop_stop_only = true;
    payload.game_logic.queued_audio_events.push(order);
    payload.game_logic.queued_audio_events.push(stop);
    payload.game_logic.events.economy_events.record(0, 321, 7);
    payload.game_logic.events.economy_events.record_money_audio(
        0,
        crate::game_logic::host_economy_log::HostMoneyAudio::Deposit,
    );
    payload
        .game_logic
        .feedback.eva_announcements
        .request_named("LowPower");
    payload.game_logic.queue_radar_message("first tick");
    let start = payload.game_logic.get_frame();
    let policy = super::super::native_view_effects::receiving_native_drawable_policy_for(
        &payload.game_logic,
    );
    let target = start + 12;
    let job = SimTickAndPublishJob {
        wall_period: STEP,
        next_tick: None,
        observe_frame: Some(target),
        advanced: 0,
        deferred: Default::default(),
        payload,
        scene: SceneTick {
            trees: None,
            drawables: game_client::core::scene_access::SceneOwner::new(
                game_client::core::game_client::NativeDrawableWorld::new(),
            )
            .begin_tick(),
            native_draw_world:
                game_client::core::scene_access::SceneOwner::<NativeDrawWorld>::default()
                    .begin_tick(),
            graphics_system: graphics.retained_view(),
            failed_model_resolutions: Default::default(),
        },
        animation: Default::default(),
        application_assets: Arc::new(Mutex::new(
            crate::assets::manager::AssetManager::new().unwrap(),
        )),
        pipeline_assets: None,
        audio_adapter: None,
        ui_recorder: RecordedUiEffects::new(Default::default(), false, None, Vec::new()),
        host_epoch: 17,
        local_player_id: 0,
        drawable_policy: policy,
        dt: generals_sim::time::LOGIC_FRAME_TIMESTEP,
        // This fixture checks each deferred publication individually.
        // A late OS wake may otherwise combine several ticks into one.
        budget: Some(1),
        client_frame: start,
        gather_eligible: false,
        pending_gather_attempts: Vec::new(),
        tracked_carriers: Default::default(),
        playability: Default::default(),
        with_victory: false,
        game_paused: false,
        modern_health: 0,
        modern_contrast: false,
        modern_motion: false,
        audio_observer: None,
        storage: Default::default(),
        previous_frame: None,
        pending_feedback: Vec::new(),
    };
    if let Stall::Overdue { reserved } = case {
        // Run one real job with every catch-up deadline already due. A poll
        // after publication would reserve too late to test the inner loop.
        let mut job = job;
        job.budget = None;
        job.next_tick = Some(Instant::now() - STEP * MAX_BATCH);
        let ready = parking_lot::Mutex::new(Handoff::new());
        if reserved {
            assert!(!ready.lock().reserve_for_host());
        }
        let steps = parking_lot::Mutex::new(StepExchange::default());
        let done = execute_tick_and_publish_job(job, &steps, &ready, None);
        let expected = if reserved { 1 } else { MAX_BATCH };
        assert!(matches!(done.status, SimTickStatus::Completed { .. }));
        assert_eq!(done.job.advanced, expected);
        owner.finish_tick(done.job.host_epoch, done.job.payload.game_logic).unwrap();
        assert_eq!(owner.host().get_frame(), start + expected);
        assert_eq!(ready.lock().requested, reserved);
        return;
    }
    // A receiver that already shut down cannot consume the match, its
    // scene tokens, or any queued events. Retry exactly that job.
    let mut closed = SimWorker::spawn().unwrap();
    closed.tx.send(WorkerMsg::Stop).unwrap();
    closed.handle.take().unwrap().join().unwrap();
    let job = closed
        .submit_tick_and_publish(job)
        .expect_err("receiver has exited");
    assert_eq!(
        original,
        std::ptr::from_ref(job.payload.game_logic.as_ref())
    );
    assert!(!closed.is_in_flight());
    let mut worker = SimWorker::spawn().unwrap();
    let tick = run_without_host_polls(&mut worker, job);
    let mut published = match tick.status {
        SimTickStatus::Completed { published, .. } => published,
        SimTickStatus::Failed(error) => panic!("{error}"),
        SimTickStatus::CommandBoundary(_) => panic!("unexpected command"),
    };
    owner
        .finish_tick(tick.job.host_epoch, tick.job.payload.game_logic)
        .unwrap();
    assert_eq!(std::ptr::from_ref(owner.host()), original);
    assert_eq!(owner.host().get_frame(), target);
    assert_eq!(published.meta.frame, target);
    assert_eq!(published.predecessor.unwrap().frame.0, target - 1);
    let backlog = tick.job.deferred;
    assert_eq!(backlog.effects.len(), 11);
    for (offset, (_, batch)) in backlog.effects.iter().enumerate() {
        assert_eq!(
            (batch.epoch, batch.frame_number),
            (17, start + offset as u32 + 1)
        );
    }
    if strike {
        let mut hits = Vec::new();
        for (batch, event) in &backlog.effects {
            for hit in &batch.surface_impacts {
                assert_eq!(hit.tick, event.frame_number);
                hits.push(hit.tick);
            }
        }
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0], hits[1]);
        assert!(tick.recorded_effects.surface_impacts.is_empty());
    }
    assert!(!backlog.effects[0].1.audio.events.is_empty());
    let requests: Vec<_> = backlog
        .effects
        .iter()
        .flat_map(|(effects, _)| &effects.audio_queued_events)
        .chain(&tick.recorded_effects.audio_queued_events)
        .filter(|e| matches!(e.event_type.as_str(), "RangerVoiceMove" | "TruckEngineLoop"))
        .collect();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].unit_response);
    assert!(requests[1].stop && requests[1].object_loop_stop_only);
    assert_eq!(requests[1].object_id, Some(ObjectId(701)));
    assert!(owner.host().queued_audio_events.is_empty());
    assert_eq!(tick.job.animation.millis(), 366);
    backlog
        .presentation
        .attach(Arc::make_mut(&mut published.presentation));
    let frame = &published.presentation;
    assert_eq!(
        frame
            .events
            .iter()
            .filter(|e| matches!(e, PresentationEvent::EconomyChanged { supplies: 321, .. }))
            .count(),
        1
    );
    assert_eq!(
        frame
            .events
            .iter()
            .filter(|e| matches!(e,
        PresentationEvent::RadarMessage { text, .. } if text == "first tick"))
            .count(),
        1
    );
    assert!(
        frame
            .eva.delivery
            .operations
            .contains(&EvaOperation::RequestNamed("LowPower".into()))
    );
    assert!(!worker.is_in_flight());
}

#[cfg(feature = "game_client")]
fn run_without_host_polls(
    worker: &mut SimWorker,
    mut job: Box<SimTickAndPublishJob>,
) -> SimTickAndPublishOutcome {
    // Asset loading and retrying a closed receiver can take a whole tick.
    // Start the worker deadline and the pacing assertion on the same clock.
    let started = Instant::now();
    job.next_tick = Some(started + STEP);
    assert!(worker.submit_tick_and_publish(*job).is_ok());
    // No host polls, draws or submissions for twelve logic periods.
    let timeout = started + Duration::from_secs(5);
    while Instant::now() < timeout {
        let stopped = worker
            .ready
            .lock()
            .completed
            .as_deref()
            .is_some_and(|outcome| {
                let SimWorkerOutcome::TickAndPublish(tick) = outcome;
                tick.deadline().is_none()
            });
        if stopped {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let SimWorkerOutcome::TickAndPublish(tick) = worker.wait_collect_outcome().unwrap().unwrap();
    assert!(started.elapsed() >= STEP * 11 - PRESENT_LEAD);
    tick
}

#[test]
fn command_reservation_wins_over_catch_up_then_releases_the_next_tick() {
    let mut handoff = Handoff::new();
    assert!(!handoff.reserve_for_host());
    // A stale notification must not clear the reservation.
    assert_eq!(handoff.take_for_host(), None);
    handoff.publish(10);
    assert_eq!(handoff.take_for_next_tick(), None);
    assert_eq!(handoff.take_for_host(), Some(10));
    assert!(handoff.completed.is_none());
    handoff.publish(11);
    assert_eq!(handoff.take_for_next_tick(), Some(11));
    handoff.publish(12);
    assert!(handoff.reserve_for_host());
    assert_eq!(handoff.take_for_next_tick(), None);
    assert_eq!(handoff.take_for_host(), Some(12));
}

#[test]
fn overdue_worker_cannot_starve_a_poll_that_missed_its_notification() {
    let mut handoff = Handoff::new();
    handoff.publish(1);
    // Tick 1 was already taken for catch-up before its wake was polled.
    assert_eq!(handoff.take_for_next_tick(), Some(1));
    assert_eq!(handoff.take_for_host(), None);
    handoff.publish(2);
    assert_eq!(handoff.take_for_next_tick(), None);
    assert_eq!(handoff.take_for_host(), Some(2));
    handoff.publish(3);
    assert_eq!(handoff.take_for_next_tick(), Some(3));
}

#[cfg(feature = "game_client")]
#[test]
fn burst_handoff_keeps_the_last_turn_before_forced_or_expired_collection() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use crate::presentation_frame::render_worker::{InterpKey, WorldStep};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("TurningVehicle");
    template.add_kind_of(KindOf::Vehicle);
    template.set_health(200.);
    template.set_authored_draw_models(Some("test_model"), &[]);
    logic.definitions.templates.insert(template.name.clone(), template);
    let id = logic.create_object("TurningVehicle", Team::USA, Vec3::ZERO).unwrap();
    for expired in [false, true] {
        let worker = SimWorker::spawn().unwrap();
        let base = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let replacement = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let start = logic.host_object(id).unwrap().get_position();
        let corner = start + Vec3::X * 10.;
        logic.timing.frame += 1;
        logic.set_fixture_object_position(id, corner);
        worker.steps.lock().publish(WorldStep::capture(&logic, &base, Vec::new()));
        logic.timing.frame += 1;
        logic.set_fixture_object_position(id, corner + Vec3::Z * 10.);
        worker.steps.lock().publish(WorldStep::capture(&logic, &base, Vec::new()));
        let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        if expired {
            let now = Instant::now();
            assert!(worker.steps.lock().draw_before_handoff(now));
            assert!(!worker.steps.lock().draw_before_handoff(now + STEP * MAX_BATCH));
        }
        // Same owner and tick, different collection. A stale handoff cannot
        // consume the real predecessor or apply it to a different match.
        assert!(worker.take_predecessor(&replacement, &next, base.frame.0).is_none());
        let mut peer = GameLogic::new();
        peer.timing.frame = logic.timing.frame;
        let foreign = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
        assert!(worker.take_predecessor(&base, &foreign, base.frame.0).is_none());
        assert!(worker.take_predecessor(&base, &next, next.frame.0 - 1).is_none());
        let previous = worker.take_predecessor(&base, &next, base.frame.0).unwrap();
        assert_eq!(previous.frame + 1, next.frame.0);
        let (_, delta) = previous.changes.iter()
            .find(|(key, _)| *key == InterpKey::Object(id)).unwrap();
        assert!(delta.transform_point3(start).abs_diff_eq(corner, 1e-4));
        assert!(worker.take_predecessor(&base, &next, base.frame.0).is_none());
        let steps = worker.steps.lock();
        assert_eq!(steps.pending.len(), 1);
        assert_eq!(steps.pending[0].frame, next.frame.0);
    }
}

#[cfg(feature = "game_client")]
#[test]
fn fresh_steps_bound_backlog_and_never_count_interpolated_draws() {
    let mut worker = SimWorker::spawn().unwrap();
    let step = |frame| crate::presentation_frame::render_worker::WorldStep {
        anchor: Default::default(),
        effects: Default::default(),
        frame,
        epoch: 1,
        base: 0,
        completed: Instant::now(),
        changes: Vec::new(),
    };
    for frame in 1..=MAX_BATCH + 2 {
        worker.steps.lock().publish(step(frame));
    }
    #[cfg(target_os = "macos")]
    assert!(worker.has_world_step());
    // Extra polls between display deadlines cannot consume poses.
    let now = Instant::now();
    for frame in 3..MAX_BATCH + 2 {
        assert!(worker.steps.lock().draw_before_handoff(now));
        assert!(worker.steps.lock().draw_before_handoff(now + STEP / 2));
        assert_eq!(worker.next_world_step().unwrap().frame, frame);
    }
    assert!(!worker.steps.lock().draw_before_handoff(now + STEP));
    worker.steps.lock().publish(step(MAX_BATCH + 3));
    assert!(worker.steps.lock().draw_before_handoff(now + STEP));
    // Even without any draws the host can always recover the world.
    assert!(
        !worker
            .steps
            .lock()
            .draw_before_handoff(now + STEP * MAX_BATCH)
    );
    worker.steps.lock().reset();
    #[cfg(target_os = "macos")]
    assert!(!worker.has_world_step());
    assert!(worker.next_world_step().is_none());
    worker.steps.lock().publish(step(5));
    worker.steps.lock().publish(step(6));
    assert!(
        worker
            .steps
            .lock()
            .draw_before_handoff(now + STEP * MAX_BATCH)
    );
    assert_eq!(worker.next_world_step().unwrap().frame, 5);
    // A two-step queue emptied down to one, then filled again without a
    // poll in between. It must not inherit the first queue's timeout.
    worker.steps.lock().publish(step(7));
    let later = now + STEP * (MAX_BATCH * 2);
    assert!(worker.steps.lock().draw_before_handoff(later));
    assert_eq!(worker.next_world_step().unwrap().frame, 6);
    assert!(!worker.steps.lock().draw_before_handoff(later));
    assert_eq!(worker.next_world_step().unwrap().frame, 7);
    for tick in [5, 5, 6, 6, 3, 6] {
        worker.draws.record(1, tick, None);
    }
    assert_eq!(worker.draws.rendered.fresh, 2);
    assert_eq!(worker.draws.surface.fresh, 0);
    worker.draws.record(1, 6, Some(1.0));
    worker.draws.record(1, 6, Some(1.0));
    assert_eq!(worker.draws.surface.fresh, 1);
    worker.draws.record(2, 1, Some(1.0));
    assert_eq!(worker.draws.surface.fresh, 2);
    assert_eq!(worker.draws.rendered.fresh, 3);
    assert_eq!(worker.draws.rendered.skipped, 0);
    assert_eq!(worker.draws.surface.skipped, 0);
    worker.draws.record(2, 4, Some(1.0));
    let elapsed = worker.draws.elapsed;
    worker.draws.record(2, 5, None);
    worker.draws.record(2, 4, Some(1.0));
    assert_eq!(worker.draws.surface.skipped, 2);
    assert_eq!(worker.draws.rendered.highest, Some((2, 5)));
    assert_eq!(worker.draws.rendered.skipped, 2);
    assert_eq!(worker.draws.rendered.fresh, 5);
    assert_eq!(worker.draws.elapsed, elapsed);
}

#[cfg(feature = "game_client")]
#[test]
fn surface_rollbacks_compare_adjacent_submissions_without_recounting_recovery() {
    let mut worker = SimWorker::spawn().unwrap();
    for tick in [10, 11, 10, 12] {
        worker.draws.record(1, tick, Some(1.0));
    }
    assert_eq!(worker.draws.reversals.ticks, 1);
    assert_eq!(worker.draws.surface.fresh, 3);
    assert_eq!(worker.draws.surface.skipped, 0);
    let elapsed = worker.draws.elapsed;
    worker.draws.record(1, 20, None);
    for tick in [12, 10, 10, 11, 10, 12] {
        worker.draws.record(1, tick, Some(1.0));
    }
    assert_eq!(worker.draws.reversals.ticks, 3);
    assert_eq!(worker.draws.surface.fresh, 3);
    assert_eq!(worker.draws.surface.highest, Some((1, 12)));
    assert_eq!(worker.draws.elapsed, elapsed);

    worker.draws.record(2, 1, None);
    assert_eq!(worker.draws.reversals.ticks, 3);
    worker.draws.record(2, 2, Some(1.0));
    assert_eq!(worker.draws.reversals.ticks, 0);
    assert_eq!(worker.draws.surface.fresh, 4);
    assert_eq!(worker.draws.surface.skipped, 0);
    worker.draws.record(2, 1, Some(1.0));
    assert_eq!(worker.draws.reversals.ticks, 1);
}

#[cfg(feature = "game_client")]
#[test]
fn sim_worker_spawns_and_stops_cleanly() {
    let worker = SimWorker::spawn().expect("SimWorker should spawn cleanly");
    assert!(!worker.is_in_flight());
    assert!(worker.ready.lock().completed.is_none());
    drop(worker);
}

#[cfg(feature = "game_client")]
#[test]
fn late_host_cannot_skip_checkpoints_orders_or_overflow_effect_queue() {
    let mut backlog = TickBacklog::default();
    assert!(backlog.can_advance(29, Some(30)));
    assert!(!backlog.can_advance(30, Some(30)));
    assert!(!backlog.can_advance(9, Some(0)));
    backlog.bytes = BACKLOG_BYTES - 1;
    assert!(backlog.can_advance(99, None));
    let mut logic = GameLogic::new();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let batch = TickEventBatch {
        epoch: 11,
        frame_number: frame.frame.0,
        audio: frame.resolve_audio_events_from_logic(&logic, None),
    };
    let mut effects = RecordedEffectBatch::default();
    effects.audio_receipts.push(123);
    backlog.retain(effects, batch, &mut frame);
    assert!(!backlog.can_advance(99, None));
    assert_eq!(backlog.effects[0].0.audio_receipts, [123]);
}

#[cfg(feature = "game_client")]
#[test]
fn missed_draws_deliver_repeated_radar_and_beacon_receipts_in_order_once() {
    use crate::game_logic::RadarKind;
    use generals_presentation::events::TextArg;

    let mut world = GameLogic::new();
    let mut receipts = DeferredPresentation::default();
    let positions = [glam::Vec3::X, glam::Vec3::Z, glam::Vec3::Z, glam::Vec3::Y];
    let (label, format, name) = ("GUI:BeaconPlaced", "GUI:Player", "Commander");
    let mut publish = |position| {
        world.queue_radar_label_at(
            label,
            vec![TextArg::Format(
                format.into(),
                vec![TextArg::Literal(name.into())],
            )],
            position,
            RadarKind::Ally,
        );
        world.note_replay_beacon(position);
        PresentationFrame::try_publish(&mut world, 0, None, false).unwrap()
    };

    for &position in &positions[..3] {
        let mut frame = publish(position);
        assert_eq!(frame.messages.new_beacons, [position]);
        let bytes = receipts.take_from(&mut frame);
        assert!(frame.events.is_empty() && frame.messages.new_beacons.is_empty());
        let minimum = size_of::<PresentationEvent>()
            + size_of::<glam::Vec3>()
            + 2 * size_of::<TextArg>()
            + label.len()
            + format.len()
            + name.len();
        assert!(bytes >= minimum);
    }
    let mut latest = publish(positions[3]);
    receipts.attach(&mut latest);
    let radar_positions = |frame: &PresentationFrame| {
        frame
            .events
            .iter()
            .filter_map(|event| match event {
                PresentationEvent::RadarMessage { position, .. } => Some(*position),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(radar_positions(&latest), positions);
    assert_eq!(latest.messages.new_beacons, positions);
    // All positions are within the replay marker's replacement radius.
    assert_eq!(latest.messages.beacons, [positions[3]]);
    let next = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert!(radar_positions(&next).is_empty() && next.messages.new_beacons.is_empty());
    assert_eq!(next.messages.beacons, [positions[3]]);
}

#[cfg(feature = "game_client")]
#[test]
fn missed_draws_retain_script_messages_once_in_publication_order() {
    let mut world = GameLogic::new();
    let mut receipts = DeferredPresentation::default();
    let mut hud = crate::ui::GameHUD::new();
    world.push_script_ui_message("Seen");
    let query = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    query.apply_events_to_game_hud(&mut hud);
    for text in ["First", "Again", "Again"] {
        world.push_script_ui_message(text);
        let mut frame = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
        receipts.take_from(&mut frame);
    }
    world.push_script_ui_message("Last");
    let mut latest = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    receipts.attach(&mut latest);
    let expected = ["Seen", "First", "Again", "Again", "Last"];
    assert_eq!(latest.messages.new_script_messages, expected);
    assert_eq!(latest.messages.script_messages, expected);
    latest.apply_events_to_game_hud(&mut hud);
    latest.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), expected.len());
}

#[cfg(feature = "game_client")]
#[test]
fn missed_draws_retain_order_without_replaying_a_peer_or_resolving_old_audio() {
    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    let mut receipts = DeferredPresentation::default();
    let mut shots = Vec::new();
    for n in 1..=40 {
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let shot = PresentationEvent::WeaponDischarged {
            source: ObjectId(7),
            weapon_slot: 0,
            fired_barrel: 0,
            sequence: n as u64,
            logic_frame: n,
            visual_plan: None,
        };
        shots.push(shot.clone());
        frame.events = vec![shot];
        receipts.take_from(&mut frame);
    }
    let peer_frame = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
    assert!(peer_frame.events.is_empty());
    let mut latest = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let end = PresentationEvent::WeaponFireLoopStopped {
        unit: ObjectId(7),
        sound: "last".into(),
    };
    latest.events = vec![end.clone()];
    shots.push(end);
    let audio = latest.resolve_audio_events_from_logic(&world, None);
    receipts.attach(&mut latest);
    assert_eq!(latest.events, shots);
    assert_eq!(audio.events.len(), 1);
}

#[test]
fn late_frame_batches_only_elapsed_deadlines_and_stops_for_orders() {
    let at = Instant::now();
    assert!(!another_step_due(at, None, 1, 8, None));
    assert!(!another_step_due(at - PRESENT_LEAD, Some(at), 1, 8, None));
    assert!(another_step_due(at, Some(at), 1, 8, None));
    let late = at + STEP * 9;
    assert!(!another_step_due(late, Some(at), MAX_BATCH, 11, None));
    assert!(another_step_due(late, Some(at), 1, 8, Some(9)));
    assert!(!another_step_due(late, Some(at), 2, 9, Some(9)));
    assert!(!another_step_due(late, Some(at), 1, 8, Some(0)));
}

#[test]
fn stalls_keep_bounded_debt_without_inflating_the_next_batch() {
    let now = Instant::now();
    let mut next = Some(now - STEP * 20);
    assert!(advance_sim_tick_deadline(
        &mut next,
        now,
        PRESENT_LEAD,
        STEP
    ));
    assert_eq!(next, Some(now - STEP * MAX_BATCH));
    assert!(another_step_due(now, next, 1, 1, None));
    assert!(!another_step_due(now, next, MAX_BATCH, MAX_BATCH, None));
    let mut clock = crate::cnc_game_engine::display_clock::AnimationClock::default();
    for _ in 0..30 {
        clock.advance(1);
    }
    assert_eq!(clock.millis(), 1000);
}

#[test]
fn skirmish_speed_selects_the_matching_simulation_clock() {
    use super::super::{fps_limiter::FpsLimiterState, render_limit::RenderLimit};
    let mut limiter = FpsLimiterState::new(30, true);
    let start = Instant::now();
    let mut host = RenderLimit::load(std::path::Path::new("."));
    let mut deadline = None;
    for rate in [30, 60, 45, 15, 1000, 120, 30] {
        limiter.apply_new_game(rate);
        let period = limiter.skirmish_interval();
        let cadence = period.map(|step| (7, step));
        assert!(host.begin_window(start, cadence, false, &mut deadline));
        assert_eq!(host.worker_matches_window(7, period), rate == 30);
        assert!(!host.worker_matches_window(8, period));
        // A command can arrive between the host wake and worker launch.
        assert!(!host.worker_matches_window(7, Some(STEP * 2)));
        if let Some(period) = period {
            assert!(!host.begin_window(start + period / 2, cadence, false, &mut deadline));
            assert!(host.begin_window(start + period, cadence, false, &mut deadline));
        }
    }
}

#[test]
fn resume_and_world_changes_retire_debt_but_normal_draws_keep_the_deadline() {
    use super::super::render_limit::RenderLimit;
    let start = Instant::now();
    let normal = Some((7, STEP));
    // The opt-in headroom probe runs a faster worker on a normal window.
    for period in [STEP, Duration::from_nanos(1_000_000_000 / 32)] {
        for (transition, planning) in [
            (None, false),
            (Some((8, STEP)), false),
            (Some((7, STEP * 2)), false),
            (normal, true),
        ] {
            let mut host = RenderLimit::load(std::path::Path::new("."));
            let mut next = None;
            assert!(host.begin_window(start, normal, false, &mut next));
            assert!(advance_sim_tick_deadline(
                &mut next,
                start,
                PRESENT_LEAD,
                period
            ));
            assert!(!host.begin_window(start + STEP / 2, normal, false, &mut next));
            assert_eq!(next, Some(start + period));
            host.begin_window(start + STEP, transition, planning, &mut next);
            assert!(next.is_none());
            let resumed = start + Duration::from_secs(10);
            assert!(host.begin_window(resumed, normal, false, &mut next));
            assert!(advance_sim_tick_deadline(
                &mut next,
                resumed,
                PRESENT_LEAD,
                period
            ));
            assert_eq!(next, Some(resumed + period));
            assert!(!another_step_due(resumed, next, 1, 8, None));
            assert!(!advance_sim_tick_deadline(
                &mut next,
                resumed,
                PRESENT_LEAD,
                period
            ));
        }
    }
}

#[test]
fn lead_time_deadline_admits_thirty_ticks_per_second() {
    let start = crate::platform::MonotonicInstant::now();
    let frame_dt = std::time::Duration::from_micros(16_667);
    let lead = PRESENT_LEAD;
    let mut next = None;
    let mut admitted = 0usize;
    for i in 0..60 {
        if advance_sim_tick_deadline(&mut next, start + frame_dt * i, lead, STEP) {
            admitted += 1;
        }
    }
    assert_eq!(admitted, 30);
}

#[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
#[test]
fn idle_worker_does_not_own_the_world_that_happened_to_spawn_it() {
    let caller = GameLogic::new();
    let common = Arc::downgrade(caller.services.world_services.common());
    let main = Arc::downgrade(&caller.services.main_services);
    let worker = caller.with_own_services(|| SimWorker::spawn().unwrap());
    drop(caller);
    assert!(main.upgrade().is_none(), "idle worker retained caller Main");
    assert!(common.upgrade().is_none(), "idle worker retained caller Common");
    drop(worker);
}

#[cfg(feature = "game_client")]
#[test]
fn gunfire_history_follows_each_publication_not_the_recycled_buffer() {
    use game_client::effects::particle_renderer::SmokingHull;
    let mut display = crate::cnc_game_engine::ScreenEffects::default();
    let mut worker = TickVisuals::default();
    let mut expected = SmokingHull::new(5., 0., 17);
    for tick in 1..=5 {
        worker.seed_from(&display);
        if tick == 1 {
            worker.gunfire.hulls.push(expected.clone());
        } else {
            assert_eq!(worker.gunfire.hulls, [expected.clone()], "missing history at tick {tick}");
        }
        let at = glam::Vec3::X * tick as f32;
        expected.feed(at, 0.4, tick);
        worker.gunfire.hulls[0].feed(at, 0.4, tick);
        worker.publish_to(&mut display);
        assert_eq!(display.gunfire.hulls, [expected.clone()]);
    }
}

#[cfg(feature = "game_client")]
#[test]
fn in_flight_publication_keeps_the_displayed_gas() {
    let mut display = crate::cnc_game_engine::ScreenEffects::default();
    let mut worker = TickVisuals::default();
    worker.seed_from(&display);
    display.gas_banks.rise_from(1., || std::iter::once((glam::Vec3::ZERO, 1., 0.)));
    assert!(!display.gas_banks.is_empty());
    worker.publish_to(&mut display);
    assert!(!display.gas_banks.is_empty());
    display.reset_world();
    assert!(display.gas_banks.is_empty());
}

#[cfg(feature = "game_client")]
#[test]
fn same_id_hull_cannot_survive_world_replacement_or_revive_from_spare() {
    use game_client::effects::particle_renderer::SmokingHull;
    let mut left = crate::cnc_game_engine::ScreenEffects::default();
    let mut right = crate::cnc_game_engine::ScreenEffects::default();
    let mut worker = TickVisuals::default();
    left.gunfire.hulls.push(SmokingHull::new(5., 0., 17));
    right.gunfire.hulls.push(SmokingHull::new(8., 0., 17));
    worker.seed_from(&left);
    left.reset_world();
    assert!(left.gunfire.hulls.is_empty());
    worker.seed_from(&left);
    worker.publish_to(&mut left);
    assert!(left.gunfire.hulls.is_empty());
    assert_eq!(right.gunfire.hulls, [SmokingHull::new(8., 0., 17)]);
}

#[cfg(feature = "game_client")]
#[test]
fn cached_particle_draw_survives_publication_only_in_its_own_world() {
    use crate::graphics::render_pipeline::NativeParticleFrame;
    use glam::{Mat4, Vec3};

    let mut display = crate::cnc_game_engine::ScreenEffects::default();
    let mut peer = crate::cnc_game_engine::ScreenEffects::default();
    let mut worker = TickVisuals::default();
    worker.seed_from(&display);
    display.last_prepared_particles = NativeParticleFrame::for_environment(
        Mat4::look_at_rh(Vec3::new(0., -90., 60.), Vec3::ZERO, Vec3::Z),
        Mat4::perspective_rh(0.8, 1.6, 10., 12_000.),
        Vec3::ZERO,
        1.,
        0.,
    );
    peer.last_prepared_particles = display.last_prepared_particles.clone();
    worker.publish_to(&mut display);
    assert!(display.last_prepared_particles.is_some());

    display.reset_world();
    worker.seed_from(&display);
    worker.publish_to(&mut display);
    assert!(display.last_prepared_particles.is_none());
    assert!(peer.last_prepared_particles.is_some());
}
