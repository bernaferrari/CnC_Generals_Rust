use super::*;
use std::f32::consts::PI;

fn sample_at(pos: Vec3, yaw: f32) -> PoseSample {
    PoseSample {
        position: pos,
        yaw,
        ..PoseSample::default()
    }
}

#[test]
fn shortest_arc_yaw_wrap_crosses_pi_not_zero() {
    let a = 3.10_f32;
    let b = -3.10_f32;

    let mid = lerp_angle_shortest(a, b, 0.5);
    assert!(
        mid.abs() > 3.10,
        "midpoint between 3.10 and -3.10 must cross ±π, got {mid}"
    );
    assert!(
        (mid.abs() - PI).abs() < 1e-4,
        "expected midpoint near ±π, got {mid}"
    );

    let mid_rev = lerp_angle_shortest(b, a, 0.5);
    assert!(
        (mid_rev.abs() - PI).abs() < 1e-4,
        "reverse midpoint must also cross ±π, got {mid_rev}"
    );

    // Verify all angular channels in PoseSample use shortest-arc interpolation.
    let prev = PoseSample {
        yaw: 3.10,
        pitch: 3.10,
        roll: -3.10,
        turret_yaw: 3.10,
        barrel_pitch: -3.10,
        ..PoseSample::default()
    };
    let curr = PoseSample {
        yaw: -3.10,
        pitch: -3.10,
        roll: 3.10,
        turret_yaw: -3.10,
        barrel_pitch: 3.10,
        ..PoseSample::default()
    };
    let interp = prev.interpolate_to(&curr, 0.5, DEFAULT_TELEPORT_THRESHOLD_SQ);
    for angle in [
        interp.yaw,
        interp.pitch,
        interp.roll,
        interp.turret_yaw,
        interp.barrel_pitch,
    ] {
        assert!(
            (angle.abs() - PI).abs() < 1e-4,
            "expected all angular fields to cross ±π, got {angle}"
        );
    }
}

#[test]
fn snap_guards_prevent_teleport_layer_and_epoch_streaks() {
    let mut interp = PresentationInterpolator::new(100.0); // 10 world units max
    let id = ObjectId(7);

    let base = PoseSample {
        position: Vec3::new(0.0, 0.0, 0.0),
        yaw: 0.25,
        scale: 1.0,
        layer: 0,
        epoch: 1,
        ..PoseSample::default()
    };

    // Teleport exceeds threshold (50^2 = 2500 > 100).
    interp.begin_logic_tick(1);
    interp.record_pose(id, base);
    interp.begin_logic_tick(2);
    let teleported = PoseSample {
        position: Vec3::new(50.0, 0.0, 0.0),
        yaw: 1.5,
        ..base
    };
    interp.record_pose(id, teleported);
    for alpha in [0.0, 0.25, 0.5, 0.75, 1.0] {
        assert_eq!(interp.interpolate_pose(id, alpha), Some(teleported));
    }

    // Layer change snaps even for a tiny displacement.
    interp.begin_logic_tick(3);
    let layer_changed = PoseSample {
        position: Vec3::new(51.0, 0.0, 0.0),
        layer: 1,
        ..teleported
    };
    interp.record_pose(id, layer_changed);
    for alpha in [0.0, 0.3, 0.9] {
        assert_eq!(interp.interpolate_pose(id, alpha), Some(layer_changed));
    }

    // Epoch change (respawn / slot reuse) snaps immediately.
    interp.begin_logic_tick(4);
    let respawned = PoseSample {
        position: Vec3::new(52.0, 0.0, 0.0),
        epoch: 2,
        ..layer_changed
    };
    interp.record_pose(id, respawned);
    for alpha in [0.0, 0.5, 1.0] {
        assert_eq!(interp.interpolate_pose(id, alpha), Some(respawned));
    }

    // Movement exactly at the threshold (10^2 == 100) still interpolates.
    interp.begin_logic_tick(5);
    let edge = PoseSample {
        position: Vec3::new(62.0, 0.0, 0.0),
        ..respawned
    };
    interp.record_pose(id, edge);
    let mid = interp.interpolate_pose(id, 0.5);
    assert_eq!(mid.map(|p| p.position.x), Some(57.0));

    // Non-finite position snaps safely instead of producing NaN streaks.
    interp.begin_logic_tick(6);
    let finite_recovery = PoseSample {
        position: Vec3::new(10.0, 2.0, 3.0),
        ..edge
    };
    interp.record_pose(
        id,
        PoseSample {
            position: Vec3::new(f32::NAN, 0.0, 0.0),
            ..edge
        },
    );
    interp.begin_logic_tick(7);
    interp.record_pose(id, finite_recovery);
    assert_eq!(interp.interpolate_pose(id, 0.5), Some(finite_recovery));
}

#[test]
fn alpha_clamping_is_bounded_and_nan_safe() {
    assert_eq!(clamp_alpha(-0.5), 0.0);
    assert_eq!(clamp_alpha(-0.0), 0.0);
    assert!(clamp_alpha(-0.0).is_sign_positive());
    assert_eq!(clamp_alpha(1.5), 1.0);
    assert_eq!(clamp_alpha(f32::NAN), 0.0);
    assert_eq!(clamp_alpha(f32::NEG_INFINITY), 0.0);
    assert_eq!(clamp_alpha(f32::INFINITY), 1.0);
    assert_eq!(clamp_alpha(0.375), 0.375);

    let mut interp = PresentationInterpolator::default();
    let id = ObjectId(1);
    let p0 = sample_at(Vec3::new(10.0, 0.0, 0.0), 0.0);
    let p1 = sample_at(Vec3::new(20.0, 0.0, 0.0), 1.0);

    interp.begin_logic_tick(0);
    interp.record_pose(id, p0);
    interp.begin_logic_tick(1);
    interp.record_pose(id, p1);

    assert_eq!(interp.interpolate_pose(id, -0.5), Some(p0));
    assert_eq!(interp.interpolate_pose(id, 1.5), Some(p1));
    assert_eq!(interp.interpolate_pose(id, f32::NAN), Some(p0));
    assert_eq!(interp.interpolate_pose(id, f32::NEG_INFINITY), Some(p0));
    assert_eq!(interp.interpolate_pose(id, f32::INFINITY), Some(p1));
}

#[test]
fn multi_rate_invariance_30_60_120_144_240_hz_over_3_seconds() {
    let rates = [30u32, 60, 120, 144, 240];
    let duration_secs = 3u32;
    let expected_sim_frames = duration_secs * 30;
    let id = ObjectId(42);
    let speed_per_sim_tick = 2.0_f32;

    let mut reference_sim_positions: Option<Vec<(u32, f32)>> = None;

    for hz in rates {
        let mut scheduler = TickScheduler::default();
        let mut interp = PresentationInterpolator::default();
        let mut sim_frame = 0u32;
        let mut sim_positions = Vec::new();

        // Seed committed frame 0 -> 1 interval before sampling at t = 0.
        interp.begin_logic_tick(0);
        interp.record_pose(id, sample_at(Vec3::new(0.0, 0.0, 0.0), 0.0));
        sim_frame += 1;
        interp.begin_logic_tick(sim_frame);
        interp.record_pose(
            id,
            sample_at(
                Vec3::new(f32::from(sim_frame as u16) * speed_per_sim_tick, 0.0, 0.0),
                0.0,
            ),
        );
        sim_positions.push((sim_frame, f32::from(sim_frame as u16) * speed_per_sim_tick));

        let frame_dt = 1.0_f64 / f64::from(hz);
        let total_render_frames = duration_secs * hz;
        let mut prev_x = -1.0_f32;
        let mut max_step_delta = 0.0_f32;
        let expected_step_delta = (speed_per_sim_tick * 30.0) / hz as f32;

        for _ in 0..total_render_frames {
            let (steps, alpha) = scheduler.advance(frame_dt);
            for _ in 0..steps {
                sim_frame += 1;
                let x = sim_frame as f32 * speed_per_sim_tick;
                interp.begin_logic_tick(sim_frame);
                interp.record_pose(id, sample_at(Vec3::new(x, 0.0, 0.0), 0.0));
                sim_positions.push((sim_frame, x));
            }

            let Some(pose) = interp.interpolate_pose(id, alpha) else {
                panic!("pose missing at {hz} Hz, sim_frame {sim_frame}");
            };
            if prev_x >= 0.0 {
                let delta = pose.position.x - prev_x;
                assert!(
                    delta >= -1e-4,
                    "backward jump at {hz} Hz: prev={prev_x}, curr={}, delta={delta}",
                    pose.position.x
                );
                if delta > max_step_delta {
                    max_step_delta = delta;
                }
            }
            prev_x = pose.position.x;
        }

        // Seeded frame 1 + exactly 90 simulated ticks over 3 seconds.
        assert_eq!(
            sim_frame,
            1 + expected_sim_frames,
            "expected identical sim frame count at {hz} Hz"
        );
        assert!(
            (max_step_delta - expected_step_delta).abs() < 1e-3,
            "jitter detected at {hz} Hz: max_delta={max_step_delta}, expected={expected_step_delta}"
        );

        if let Some(ref reference) = reference_sim_positions {
            assert_eq!(
                &sim_positions, reference,
                "simulation trajectory diverged at {hz} Hz"
            );
        } else {
            reference_sim_positions = Some(sim_positions);
        }
    }
}

#[test]
fn tick_scheduler_clamps_spiral_of_death_and_ignores_invalid_dt() {
    let mut scheduler = TickScheduler::new(DEFAULT_FIXED_DT, 4);
    assert_eq!(scheduler.advance(-1.0), (0, 0.0));
    assert_eq!(scheduler.advance(f64::NAN), (0, 0.0));
    assert_eq!(scheduler.advance(f64::INFINITY), (0, 0.0));

    // 10-second stall clamps to max_steps_per_frame with zero backlog.
    let (steps, alpha) = scheduler.advance(10.0);
    assert_eq!(steps, 4);
    assert_eq!(alpha, 0.0);
    assert_eq!(scheduler.accumulator, 0.0);

    // Next normal frame recovers immediately without stuck catch-up.
    let (steps, alpha) = scheduler.advance(DEFAULT_FIXED_DT * 0.5);
    assert_eq!(steps, 0);
    assert!((alpha - 0.5).abs() < 1e-5);
}

#[test]
fn batch_interpolation_1024_units_is_deterministic_and_zero_alloc_after_warmup() {
    const UNIT_COUNT: usize = 1_024;
    let mut interp =
        PresentationInterpolator::with_capacity(UNIT_COUNT, DEFAULT_TELEPORT_THRESHOLD_SQ);
    let mut out_a = Vec::with_capacity(UNIT_COUNT);
    let mut out_b = Vec::with_capacity(UNIT_COUNT);

    // Tick 0 (warm-up) in reverse order to also verify sorted invariant.
    interp.begin_logic_tick(0);
    for i in (0..UNIT_COUNT).rev() {
        let id = ObjectId((i as u32) * 2 + 1);
        let x = i as f32;
        interp.record_pose(id, sample_at(Vec3::new(x, 0.0, 0.0), 0.1));
    }

    let prev_cap_after_warmup = interp.previous_capacity();
    let curr_cap_after_warmup = interp.current_capacity();
    let out_a_cap_after_warmup = out_a.capacity();
    let out_b_cap_after_warmup = out_b.capacity();

    // Subsequent ticks in ascending order must never reallocate any buffer.
    for tick in 1u32..=10 {
        interp.begin_logic_tick(tick);
        for i in 0..UNIT_COUNT {
            let id = ObjectId((i as u32) * 2 + 1);
            let x = i as f32 + tick as f32;
            interp.record_pose(id, sample_at(Vec3::new(x, 0.0, tick as f32 * 0.5), 0.3));
        }
        interp.interpolate_all(0.25, &mut out_a);
        interp.interpolate_all(0.25, &mut out_b);

        assert_eq!(out_a.len(), UNIT_COUNT);
        assert_eq!(out_a, out_b);
        assert!(
            out_a.windows(2).all(|w| w[0].0 < w[1].0),
            "batch output must be strictly sorted by ObjectId"
        );
        assert_eq!(interp.previous_capacity(), prev_cap_after_warmup);
        assert_eq!(interp.current_capacity(), curr_cap_after_warmup);
        assert_eq!(out_a.capacity(), out_a_cap_after_warmup);
        assert_eq!(out_b.capacity(), out_b_cap_after_warmup);

        // Spot-check midpoint math and single-lookup parity.
        let sample_id = ObjectId(501);
        let single = interp.interpolate_pose(sample_id, 0.25);
        let batched = out_a
            .iter()
            .find(|(id, _)| *id == sample_id)
            .map(|(_, p)| *p);
        assert_eq!(single, batched);
        let expected_x = 250.0 + (tick as f32 - 1.0) + 0.25;
        assert!(
            batched.is_some_and(|p| (p.position.x - expected_x).abs() < 1e-4),
            "unexpected interpolated x: {batched:?}, expected {expected_x}"
        );
    }

    // Removed units are absent from output rather than lingering as ghosts.
    interp.begin_logic_tick(11);
    interp.record_pose(ObjectId(1), sample_at(Vec3::ZERO, 0.0));
    interp.interpolate_all(0.5, &mut out_a);
    assert_eq!(out_a.len(), 1);
    assert_eq!(out_a[0].0, ObjectId(1));
    assert_eq!(interp.interpolate_pose(ObjectId(3), 0.5), None);
}

#[test]
fn frame_budget_monitor_sums_to_8_33_and_tracks_percentiles() {
    let budget = FramePassBudget::TARGET_120HZ;
    assert!((budget.active_budget_ms() - 7.30).abs() < 1e-5);
    assert!((budget.total_ms() - TARGET_FRAME_BUDGET_MS).abs() < 1e-5);
    assert!((budget.total_ms() - 8.33).abs() < 1e-5);

    let mut monitor = FrameBudgetMonitor::<100>::with_history();
    let empty = monitor.report();
    assert_eq!(empty.sample_count, 0);
    assert!(empty.within_budget());
    assert_eq!(empty.over_budget_ratio(), 0.0);

    // Record 100 frames with total times 1.0, 2.0, ..., 100.0 * 0.1 ms = 0.1 .. 10.0 ms.
    // Frames 84..=100 (17 frames) exceed 8.33 ms.
    for i in 1u32..=100 {
        let total = i as f32 * 0.1;
        let per_pass = total / 7.0;
        monitor.record(FramePassTimings {
            terrain_vegetation_ms: per_pass,
            units_buildings_ms: per_pass,
            shadows_ms: per_pass,
            explosions_atmosphere_ms: per_pass,
            lighting_post_ms: per_pass,
            water_ms: per_pass,
            ui_composite_ms: per_pass,
        });
    }

    let report = monitor.report();
    assert_eq!(report.sample_count, 100);
    assert_eq!(report.total_frames_recorded, 100);
    assert!((report.p50_ms - 5.0).abs() < 1e-4);
    assert!((report.p95_ms - 9.5).abs() < 1e-4);
    assert!((report.p99_ms - 9.9).abs() < 1e-4);
    assert!((report.min_ms - 0.1).abs() < 1e-4);
    assert!((report.max_ms - 10.0).abs() < 1e-4);
    assert_eq!(report.over_budget_frames, 17);
    assert_eq!(report.total_over_budget_frames, 17);
    assert!(!report.within_budget());
    assert!((report.over_budget_ratio() - 0.17).abs() < 1e-5);
    assert!((report.latest_pass_deltas_ms.total_ms - (10.0 - 8.33)).abs() < 1e-4);
    assert!((report.latest_pass_deltas_ms.headroom_remaining_ms - (8.33 - 10.0)).abs() < 1e-4);

    // Overwrite the full ring with within-budget frames: window recovers,
    // while cumulative counter keeps historical over-budget frames.
    let good = FramePassTimings {
        terrain_vegetation_ms: 1.20,
        units_buildings_ms: 1.30,
        shadows_ms: 0.90,
        explosions_atmosphere_ms: 1.10,
        lighting_post_ms: 0.80,
        water_ms: 0.40,
        ui_composite_ms: 0.40,
    };
    for _ in 0..100 {
        monitor.record(good);
    }
    let recovered = monitor.report();
    assert_eq!(recovered.sample_count, 100);
    assert_eq!(recovered.total_frames_recorded, 200);
    assert_eq!(recovered.over_budget_frames, 0);
    assert_eq!(recovered.total_over_budget_frames, 17);
    assert!(recovered.within_budget());
    assert!((recovered.p50_ms - 6.10).abs() < 1e-4);
    assert!((recovered.mean_pass_deltas_ms.terrain_vegetation_ms - (-0.20)).abs() < 1e-4);
    assert!((recovered.mean_pass_deltas_ms.units_buildings_ms - (-0.20)).abs() < 1e-4);
    assert!((recovered.latest_pass_deltas_ms.headroom_remaining_ms - 2.23).abs() < 1e-4);

    // Default-capacity constructor compiles cleanly without turbofish.
    let mut default_mon = FrameBudgetMonitor::new();
    assert_eq!(default_mon.capacity(), DEFAULT_BUDGET_HISTORY);
    default_mon.record(good);
    assert_eq!(default_mon.len(), 1);
    default_mon.reset();
    assert!(default_mon.is_empty());
}
