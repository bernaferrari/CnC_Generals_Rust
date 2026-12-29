use super::*;

#[test]
fn spectre_orbit_time_science_tier() {
    assert_eq!(
        SpectreGunshipScienceTier::Level1.orbit_duration_frames(),
        300
    );
    assert_eq!(
        SpectreGunshipScienceTier::Level2.orbit_duration_frames(),
        450
    );
    assert_eq!(
        SpectreGunshipScienceTier::Level3.orbit_duration_frames(),
        600
    );
    assert_eq!(
        SpectreGunshipScienceTier::from_science_name("SCIENCE_SpectreGunship3"),
        Some(SpectreGunshipScienceTier::Level3)
    );
    assert_eq!(
        SpectreGunshipScienceTier::from_science_name("SCIENCE_SpectreGunship1"),
        Some(SpectreGunshipScienceTier::Level1)
    );
    assert_eq!(
        SpectreGunshipScienceTier::highest_from_sciences([
            "SCIENCE_SpectreGunship1",
            "SCIENCE_SpectreGunship2",
        ]),
        SpectreGunshipScienceTier::Level2
    );
    assert_eq!(
        SpectreGunshipScienceTier::highest_from_sciences([
            "SCIENCE_SpectreGunship1",
            "SCIENCE_SpectreGunship3",
        ]),
        SpectreGunshipScienceTier::Level3
    );
    // No spectre science → default Level2 (retail 15s OrbitTime).
    assert_eq!(
        SpectreGunshipScienceTier::highest_from_sciences(["SCIENCE_Rank3"]),
        SpectreGunshipScienceTier::Level2
    );

    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue_with_tiers(
        HostSuperweaponKind::SpectreGunship,
        ObjectId(1),
        Team::USA,
        Vec3::new(0.0, 0.0, 0.0),
        0,
        ArtilleryBarrageScienceTier::Level1,
        SpectreGunshipScienceTier::Level3,
    );
    assert_eq!(
        reg.get(id).unwrap().spectre_tier,
        SpectreGunshipScienceTier::Level3
    );
    reg.record_impact_complete(id, 0.0, 0, 0);
    assert_eq!(reg.orbit_fields().len(), 1);
    assert_eq!(
        reg.orbit_fields()[0].expires_frame,
        90 + SpectreGunshipScienceTier::Level3.orbit_duration_frames()
    );

    // Level1 shorter orbit.
    let mut reg2 = HostSpecialPowerStrikeRegistry::new();
    let id2 = reg2.queue_with_tiers(
        HostSuperweaponKind::SpectreGunship,
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        0,
        ArtilleryBarrageScienceTier::Level1,
        SpectreGunshipScienceTier::Level1,
    );
    reg2.record_impact_complete(id2, 0.0, 0, 0);
    assert_eq!(
        reg2.orbit_fields()[0].expires_frame,
        90 + SpectreGunshipScienceTier::Level1.orbit_duration_frames()
    );
}

#[test]
fn spectre_gattling_and_howitzer() {
    assert_eq!(SPECTRE_HOWITZER_RADIUS, 25.0);
    assert_eq!(SPECTRE_HOWITZER_RANDOM_OFFSET, 20.0);
    assert_eq!(SPECTRE_GATTLING_DAMAGE, 90.0);
    assert_eq!(SPECTRE_GATTLING_TICK_INTERVAL_FRAMES, 3);
    // Offset residual stays within RandomOffsetForHowitzer.
    for i in 0..16 {
        let o = spectre_howitzer_offset(i);
        assert!(o.x.abs() <= SPECTRE_HOWITZER_RANDOM_OFFSET + 1e-3);
        assert!(o.z.abs() <= SPECTRE_HOWITZER_RANDOM_OFFSET + 1e-3);
        assert!(o.y.abs() < 1e-5);
    }

    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::SpectreGunship,
        ObjectId(1),
        Team::USA,
        Vec3::new(0.0, 0.0, 0.0),
        0,
    );
    reg.record_impact_complete(id, 0.0, 0, 0);

    // Enemy far from reticle (outside howitzer 25) but inside orbit 200:
    // gattling only.
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::USA, true),
        (ObjectId(2), Vec3::new(100.0, 0.0, 0.0), Team::GLA, true),
        (ObjectId(3), Vec3::new(10.0, 0.0, 0.0), Team::GLA, true), // near reticle
    ];
    let plans = reg.plan_due_orbit_ticks(90, &objects, &objects);
    assert_eq!(plans.len(), 1);
    // Near enemy: howitzer (possibly offset) and/or gattling nearest.
    // Far enemy at 100: only gattling if nearer than 3? nearest is 3 at dist 10.
    // Gattling picks nearest = ObjectId(3) at ~10.
    // Howitzer: epicenter near 0 with offset ≤20; ObjectId(3) at 10 may be in r25.
    assert!(plans[0].hits.iter().any(|h| h.target_id == ObjectId(3)));
    // Object 2 at 100 is outside howitzer and not nearest for gattling.
    assert!(!plans[0].hits.iter().any(|h| h.target_id == ObjectId(2)));
}

#[test]
fn scud_storm_anthrax_upgrade_secondary_and_poison() {
    // Base residual.
    assert!((ScudStormAnthraxTier::Base.secondary_damage() - 150.0).abs() < 0.1);
    assert!((ScudStormAnthraxTier::Base.poison_damage_per_tick() - 15.0).abs() < 0.1);
    assert!((ScudStormAnthraxTier::Base.primary_damage() - 500.0).abs() < 0.1);
    // Anthrax Beta upgraded: Secondary 200 + poison 25.
    assert!((ScudStormAnthraxTier::AnthraxBeta.secondary_damage() - 200.0).abs() < 0.1);
    assert!((ScudStormAnthraxTier::AnthraxBeta.poison_damage_per_tick() - 25.0).abs() < 0.1);
    assert!((ScudStormAnthraxTier::AnthraxBeta.primary_damage() - 500.0).abs() < 0.1);
    // Chem Gamma: Primary 550 + Secondary 200 + poison 25.
    assert!((ScudStormAnthraxTier::AnthraxGamma.primary_damage() - 550.0).abs() < 0.1);
    assert!((ScudStormAnthraxTier::AnthraxGamma.secondary_damage() - 200.0).abs() < 0.1);
    assert!((ScudStormAnthraxTier::AnthraxGamma.poison_damage_per_tick() - 25.0).abs() < 0.1);

    assert_eq!(
        ScudStormAnthraxTier::highest_from_upgrades(["Upgrade_GLAAnthraxBeta"]),
        ScudStormAnthraxTier::AnthraxBeta
    );
    assert_eq!(
        ScudStormAnthraxTier::highest_from_upgrades([
            "Upgrade_GLAAnthraxBeta",
            "Chem_Upgrade_GLAAnthraxGamma",
        ]),
        ScudStormAnthraxTier::AnthraxGamma
    );
    assert_eq!(
        ScudStormAnthraxTier::highest_from_upgrades(["SCIENCE_Rank3"]),
        ScudStormAnthraxTier::Base
    );

    // Damage step residual for upgraded Secondary 200.
    assert!(
        (HostSpecialPowerStrikeRegistry::damage_at_distance_with_scud_tier(
            HostSuperweaponKind::ScudStorm,
            100.0,
            ScudStormAnthraxTier::AnthraxBeta,
        ) - 200.0)
            .abs()
            < 0.1
    );
    assert!(
        (HostSpecialPowerStrikeRegistry::damage_at_distance_with_scud_tier(
            HostSuperweaponKind::ScudStorm,
            0.0,
            ScudStormAnthraxTier::AnthraxGamma,
        ) - 550.0)
            .abs()
            < 0.1
    );

    // Host path: queue with Beta → secondary 200 hit + poison 25 field.
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let target = Vec3::new(0.0, 0.0, 0.0);
    let id = reg.queue_with_all_tiers(
        HostSuperweaponKind::ScudStorm,
        ObjectId(1),
        Team::GLA,
        target,
        0,
        ArtilleryBarrageScienceTier::Level1,
        SpectreGunshipScienceTier::Level2,
        ScudStormAnthraxTier::AnthraxBeta,
        A10StrikeScienceTier::Level1,
        HostStrikePhase::Queued,
        false,
    );
    assert_eq!(
        reg.get(id).unwrap().scud_anthrax_tier,
        ScudStormAnthraxTier::AnthraxBeta
    );
    let points = scud_storm_points(target);
    // Unit in secondary ring (between 50 and 200) of first epicenter.
    let secondary_pos = Vec3::new(points[0].x + 80.0, 0.0, points[0].z);
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::GLA, true),
        (ObjectId(2), secondary_pos, Team::USA, true),
    ];
    let plans = reg.plan_due_impacts(SCUD_STORM_PRE_ATTACK_FRAMES, &objects);
    assert_eq!(plans.len(), 1);
    assert!(plans[0].hits.iter().any(|h| {
        h.target_id == ObjectId(2) && (h.damage - SCUD_STORM_SECONDARY_DAMAGE_UPGRADED).abs() < 0.1
    }));
    assert!(reg.commit_plan_deliveries(&plans[0]));
    reg.record_impact_wave(
        id,
        SCUD_STORM_SECONDARY_DAMAGE_UPGRADED,
        1,
        0,
        plans[0].wave_shell_count,
        false,
        &plans[0].epicenters,
    );
    assert!(!reg.toxin_fields().is_empty());
    let field = &reg.toxin_fields()[0];
    assert!((field.damage_per_tick - SCUD_STORM_POISON_DAMAGE_UPGRADED).abs() < 0.1);
    assert!((field.radius - SCUD_STORM_POISON_RADIUS).abs() < 0.1);
}

#[test]
fn spectre_continuous_fire_rof() {
    // Interval residual: base 3; MEAN floor(3/2)=1; FAST floor(3/3)=1.
    assert_eq!(spectre_gattling_interval_frames(0), 3);
    assert_eq!(spectre_gattling_interval_frames(1), 3);
    assert_eq!(spectre_gattling_interval_frames(2), 1); // > ContinuousFireOne=1
    assert_eq!(spectre_gattling_interval_frames(3), 1); // > ContinuousFireTwo=2
    // Howitzer: FIXED 9f every shot — createAndFireTempWeapon builds a FRESH
    // temp weapon per shot (:583), so the SpectreHowitzerGun ContinuousFire
    // ROF fields never engage (no 6f/4f ramp). The MEAN/FAST constants stay
    // honesty residuals only.
    assert_eq!(spectre_howitzer_interval_frames(0), 9);
    assert_eq!(spectre_howitzer_interval_frames(1), 9);
    assert_eq!(spectre_howitzer_interval_frames(2), 9);
    assert_eq!(spectre_howitzer_interval_frames(3), 9);

    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::SpectreGunship,
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        0,
    );
    reg.record_impact_complete(id, 0.0, 0, 0);
    assert_eq!(reg.orbit_fields().len(), 1);
    let field_id = reg.orbit_fields()[0].id;
    let spawn = reg.orbit_fields()[0].spawn_frame;

    // Tick 1 at spawn: the gattling advances, but the howitzer stream stays
    // COLD — C++ fires it only after the gattling strafe wind settles for
    // more than HowitzerFollowLag (12f) (.cpp:573, 609-623). A bare registry
    // harness has no wind: consecutive/ticks stay 0 while the interval still
    // advances.
    reg.record_orbit_tick_complete(field_id, 90.0, 1, 0, spawn);
    {
        let f = &reg.orbit_fields()[0];
        assert_eq!(f.gattling_consecutive, 1);
        assert_eq!(f.howitzer_consecutive, 0);
        assert_eq!(f.howitzer_ticks, 0);
        assert_eq!(f.gattling_fire_level, 0);
        assert_eq!(f.gattling_rof_mean_applications, 0);
        assert_eq!(f.gattling_rof_fast_applications, 0);
        assert_eq!(f.next_gattling_tick_frame, spawn + 3);
        assert_eq!(f.next_tick_frame, spawn + 9);
    }

    // Tick 2 at spawn+3: consecutive → MEAN for gattling (WeaponBonus 200%).
    reg.record_orbit_tick_complete(field_id, 90.0, 1, 0, spawn + 3);
    {
        let f = &reg.orbit_fields()[0];
        assert_eq!(f.gattling_consecutive, 2);
        assert_eq!(f.gattling_fire_level, 1);
        assert_eq!(f.gattling_rof_mean_applications, 1);
        assert_eq!(f.gattling_rof_fast_applications, 0);
        assert_eq!(f.next_gattling_tick_frame, spawn + 3 + 1);
        // Howitzer not due at +3 (next is spawn+9).
        assert_eq!(f.howitzer_consecutive, 0);
    }

    // Third gattling tick → FAST + VoiceRapidFire residual cue (WeaponBonus 300%).
    reg.record_orbit_tick_complete(field_id, 90.0, 1, 0, spawn + 4);
    {
        let f = &reg.orbit_fields()[0];
        assert_eq!(f.gattling_consecutive, 3);
        assert_eq!(f.gattling_fire_level, 2);
        assert_eq!(f.gattling_rof_mean_applications, 1);
        assert_eq!(f.gattling_rof_fast_applications, 1);
        assert!(f.rapid_fire_voice_cues >= 1);
    }
    assert_eq!(
        SPECTRE_VOICE_RAPID_FIRE_AUDIO,
        "SpectreGunshipVoiceRapidFire"
    );
    assert!(reg.orbit_fields()[0].model_condition_mean_sets >= 1);
    assert!(reg.orbit_fields()[0].model_condition_fast_sets >= 1);
    // Wind the strafe aim past HowitzerFollowLag (13 settled frames walk,
    // C++ :609-623) so the howitzer may finally fire, then tick at spawn+9:
    // consecutive/level counters advance (honesty residual) but the NEXT
    // interval stays the FIXED 9f cadence — no ROF ramp on the orbit howitzer.
    for _ in 0..SPECTRE_HOWITZER_FOLLOW_LAG_FRAMES.saturating_add(1) {
        reg.advance_orbit_strafe(spawn + 9);
    }
    reg.record_orbit_tick_complete(field_id, 80.0, 1, 0, spawn + 9);
    {
        let f = &reg.orbit_fields()[0];
        assert_eq!(f.howitzer_consecutive, 1);
        assert_eq!(f.howitzer_ticks, 1);
        assert_eq!(f.howitzer_fire_level, 0);
        assert_eq!(f.next_tick_frame, spawn + 9 + 9);
    }
    // A second settled shot crosses ContinuousFireOne (consecutive 2 > 1 →
    // MEAN level honesty residual) — yet the interval stays FIXED 9f.
    for _ in 0..SPECTRE_HOWITZER_FOLLOW_LAG_FRAMES.saturating_add(1) {
        reg.advance_orbit_strafe(spawn + 18);
    }
    reg.record_orbit_tick_complete(field_id, 80.0, 1, 0, spawn + 18);
    {
        let f = &reg.orbit_fields()[0];
        assert_eq!(f.howitzer_consecutive, 2);
        assert_eq!(f.howitzer_ticks, 2);
        assert_eq!(f.howitzer_fire_level, 1);
        assert_eq!(f.next_tick_frame, spawn + 18 + 9);
    }
}

#[test]
fn spectre_continuous_fire_coast_cooldown() {
    // ContinuousFireCoast = 2000 ms → 60 frames @ 30 FPS.
    assert_eq!(SPECTRE_CONTINUOUS_FIRE_COAST_FRAMES, 60);
    // coast_until = frame + interval + coast
    assert_eq!(spectre_coast_until_after_shot(100, 3), 100 + 3 + 60);
    // Within coast window → no spin-down.
    assert!(spectre_coast_spin_down(50, 100, 2, 5).is_none());
    // Past coast with MEAN/FAST → cool to base.
    assert_eq!(spectre_coast_spin_down(101, 100, 2, 5), Some((0, 0)));
    // Past coast but already base + zero consecutive → no-op.
    assert!(spectre_coast_spin_down(101, 100, 0, 0).is_none());

    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::SpectreGunship,
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        0,
    );
    reg.record_impact_complete(id, 0.0, 0, 0);
    let field_id = reg.orbit_fields()[0].id;
    let spawn = reg.orbit_fields()[0].spawn_frame;

    // Ramp gattling to FAST (3 consecutive shots).
    reg.record_orbit_tick_complete(field_id, 90.0, 1, 0, spawn);
    reg.record_orbit_tick_complete(field_id, 90.0, 1, 0, spawn + 3);
    reg.record_orbit_tick_complete(field_id, 90.0, 1, 0, spawn + 4);
    {
        let f = &reg.orbit_fields()[0];
        assert_eq!(f.gattling_fire_level, 2);
        assert_eq!(f.gattling_consecutive, 3);
        assert!(f.gattling_coast_until_frame > spawn + 4);
    }
    let coast_until = reg.orbit_fields()[0].gattling_coast_until_frame;

    // Jump past ContinuousFireCoast without further shots → spin-down.
    reg.apply_orbit_coast_cooldown(coast_until + 1);
    {
        let f = &reg.orbit_fields()[0];
        assert_eq!(f.gattling_consecutive, 0);
        assert_eq!(f.gattling_fire_level, 0);
        assert_eq!(f.gattling_coast_until_frame, 0);
        assert!(f.gattling_coast_applications >= 1);
        // Howitzer may also cool if its coast was armed earlier.
    }

    // After cool-down, next shot restarts at base interval residual.
    reg.record_orbit_tick_complete(field_id, 90.0, 1, 0, coast_until + 1);
    {
        let f = &reg.orbit_fields()[0];
        assert_eq!(f.gattling_consecutive, 1);
        assert_eq!(f.gattling_fire_level, 0);
        assert_eq!(
            f.next_gattling_tick_frame,
            coast_until + 1 + SPECTRE_GATTLING_TICK_INTERVAL_FRAMES
        );
    }
    // MODELCONDITION_CONTINUOUS_FIRE_SLOW residual on coolDown.
    assert!(
        reg.orbit_fields()[0].model_condition_slow_sets >= 1,
        "coolDown must set CONTINUOUS_FIRE_SLOW residual"
    );
}

#[test]
fn spectre_howitzer_orbit_cadence_is_fixed_nine_frames() {
    // C++ :493 fires on `frame % HowitzerFiringRate(9f) < 1` via
    // createAndFireTempWeapon (:583) — a fresh temp weapon per shot, so
    // consecutive howitzer shots NEVER ramp below the 9f cadence even deep
    // into a continuous barrage.
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::SpectreGunship,
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        0,
    );
    reg.record_impact_complete(id, 0.0, 0, 0);
    let field_id = reg.orbit_fields()[0].id;
    let spawn = reg.orbit_fields()[0].spawn_frame;
    let mut frame = spawn;
    // C++ FollowLag 12f (SpectreGunshipUpdate.cpp:596-623): wind the aim
    // counter past the lag so every tick in the loop fires the howitzer.
    for _ in 0..13 {
        reg.advance_orbit_strafe(spawn);
    }
    for expected_shot in 1..=6 {
        reg.record_orbit_tick_complete(field_id, 80.0, 1, 0, frame);
        let f = &reg.orbit_fields()[0];
        assert_eq!(f.howitzer_ticks, expected_shot, "howitzer fired this frame");
        assert_eq!(
            f.next_tick_frame,
            frame + SPECTRE_ORBIT_TICK_INTERVAL_FRAMES,
            "shot {} must schedule +9f, not a ROF ramp",
            expected_shot
        );
        frame = f.next_tick_frame;
    }
}

#[test]
fn spectre_solo_science_maps_to_default_450_frame_orbit() {
    // SCIENCE_SpectreGunshipSolo (vanilla USA — no RequiredScience deployment
    // module) carries the retail default OrbitTime 15000 ms → 450 frames
    // (= Level2 semantics), NOT the AirF Level1 10000 ms orbit.
    assert_eq!(
        SpectreGunshipScienceTier::from_science_name("SCIENCE_SpectreGunshipSolo"),
        Some(SpectreGunshipScienceTier::Level2)
    );
    assert_eq!(
        SpectreGunshipScienceTier::from_science_name("SCIENCE_SpectreGunshipSolo")
            .unwrap()
            .orbit_duration_frames(),
        450
    );
    // AirF tier names keep the 10000/15000/20000 mapping.
    assert_eq!(
        SpectreGunshipScienceTier::from_science_name("SCIENCE_SpectreGunship1"),
        Some(SpectreGunshipScienceTier::Level1)
    );
    assert_eq!(
        SpectreGunshipScienceTier::from_science_name("SCIENCE_SpectreGunship2"),
        Some(SpectreGunshipScienceTier::Level2)
    );
    assert_eq!(
        SpectreGunshipScienceTier::from_science_name("SCIENCE_SpectreGunship3"),
        Some(SpectreGunshipScienceTier::Level3)
    );
    // A vanilla player with NO Spectre sciences still casts the default 450f
    // orbit (highest_from_sciences default).
    assert_eq!(
        SpectreGunshipScienceTier::highest_from_sciences([] as [&str; 0]).orbit_duration_frames(),
        450
    );
}

#[test]
fn spectre_ai_wide_acquire_steers_position_to_shoot_at() {
    // C++ :530-556 — for non-human controllers, when the reticle holds no
    // valid target the wide AttackAreaRadius search acquires one and
    // m_positionToShootAt snaps to the acquired position so both streams
    // track it. Human-controlled ships never wide-acquire.
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let source = ObjectId(1);
    let pos = Vec3::new(100.0, 0.0, 100.0);
    let _ = reg.spawn_orbit_field(source, Team::USA, pos, 90, 1);
    reg.note_spectre_ai_controller(source);
    let enemy_pos = Vec3::new(100.0, 0.0, 200.0); // 100 from reticle, inside 200
    let objects = vec![
        (source, Vec3::ZERO, Team::USA, true),
        (ObjectId(2), enemy_pos, Team::GLA, true),
    ];
    let plans = reg.plan_due_orbit_ticks(90, &objects, &objects);
    assert_eq!(plans.len(), 1);
    let wide = plans[0]
        .wide_acquire_position
        .expect("AI wide acquire must steer the aim");
    assert!((wide.x - enemy_pos.x).abs() < 0.01);
    assert!((wide.z - enemy_pos.z).abs() < 0.01);

    // Human-controlled ship: no wide acquire, no steering.
    let mut reg2 = HostSpecialPowerStrikeRegistry::new();
    let _ = reg2.spawn_orbit_field(ObjectId(1), Team::USA, pos, 90, 1);
    let plans2 = reg2.plan_due_orbit_ticks(90, &objects, &objects);
    assert_eq!(plans2.len(), 1);
    assert!(plans2[0].wide_acquire_position.is_none());
    assert!(plans2[0].hits.is_empty());
}

#[test]
fn next_strike_selects_delivery_before_reading_targets() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let later = reg.queue(HostSuperweaponKind::ArtilleryBarrage, ObjectId(1), Team::China, Vec3::ZERO, 0);
    let earlier = reg.queue(HostSuperweaponKind::ArtilleryBarrage, ObjectId(2), Team::China, Vec3::ZERO, 1);
    let origin = Vec3::ZERO;
    let distant = Vec3::new(1_000.0, 0.0, 0.0);
    let strike = reg.get_mut(later).unwrap();
    strike.targets.points = vec![origin, distant];
    strike.targets.shell_frames = vec![200, 199];
    let strike = reg.get_mut(earlier).unwrap();
    strike.targets.points = vec![origin, distant];
    strike.targets.shell_frames = vec![198, 199];

    assert!(reg.plan_next_due_impact::<[(ObjectId, Vec3, Team, bool); 0]>(197, || {
        panic!("an idle strike must not observe the object roster")
    }).is_none());

    let roster = [(ObjectId(3), origin, Team::USA, true)];
    let first = reg.plan_next_due_impact(200, || &roster).unwrap();
    assert_eq!((first.strike_id, first.delivery_indices.as_slice()), (earlier, &[0][..]));
    assert_eq!(first.hits[0].target_id, ObjectId(3));
    assert!(!first.is_final_wave);
    assert!(reg.commit_plan_deliveries(&first));

    // A movement callback may move the target before the next delivery.
    let moved = [(ObjectId(3), distant, Team::USA, true)];
    let second = reg.plan_next_due_impact(200, || &moved).unwrap();
    assert_eq!((second.strike_id, second.delivery_indices.as_slice()), (later, &[1][..]));
    assert_eq!(second.hits[0].target_id, ObjectId(3));
    assert!(!second.is_final_wave);
    assert!(reg.commit_plan_deliveries(&second));

    let last_earlier = reg.plan_next_due_impact(200, || &moved).unwrap();
    assert_eq!((last_earlier.strike_id, last_earlier.delivery_indices.as_slice()), (earlier, &[1][..]));
    assert!(last_earlier.is_final_wave);
}

#[test]
fn independently_delayed_deliveries_are_not_a_formation_prefix() {
    for kind in [HostSuperweaponKind::ArtilleryBarrage, HostSuperweaponKind::ScudStorm, HostSuperweaponKind::CarpetBomb] {
        let mut reg = HostSpecialPowerStrikeRegistry::new();
        let id = reg.queue(kind, ObjectId(1), Team::China, Vec3::ZERO, 0);
        let strike = reg.get_mut(id).unwrap();
        let start = strike.impact_frame;
        // Distinct, widely separated epicenters make the damage consumer
        // identify which delivery was actually planned.
        strike.targets.points = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(1000.0, 0.0, 0.0), Vec3::new(2000.0, 0.0, 0.0)];
        strike.targets.shell_frames = vec![start + 2, start, start];
        let objects = [
            (ObjectId(2), Vec3::ZERO, Team::USA, true),
            (ObjectId(3), Vec3::new(1000.0, 0.0, 0.0), Team::USA, true),
            (ObjectId(4), Vec3::new(2000.0, 0.0, 0.0), Team::USA, true),
        ];
        let overdue = reg.plan_due_impacts(start + 2, &objects);
        assert_eq!(overdue.iter().map(|plan| plan.delivery_indices[0]).collect::<Vec<_>>(), [1, 2, 0]);
        assert!(!overdue[0].is_final_wave && !overdue[1].is_final_wave && overdue[2].is_final_wave);
        let first_overdue = reg.plan_next_due_impact(start + 2, || &objects).unwrap();
        assert_eq!(first_overdue.delivery_indices, [1]);
        assert_eq!(first_overdue.hits[0].target_id, ObjectId(3));
        assert!(!first_overdue.is_final_wave);
        let first = reg.plan_due_impacts(start, &objects);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].delivery_indices, [1]);
        assert_eq!(first[1].delivery_indices, [2]);
        assert_eq!(first[0].hits.iter().map(|hit| hit.target_id).collect::<Vec<_>>(), [ObjectId(3)]);
        assert_eq!(first[1].hits.iter().map(|hit| hit.target_id).collect::<Vec<_>>(), [ObjectId(4)]);
        for plan in &first {
            assert!(reg.commit_plan_deliveries(plan));
            reg.record_impact_wave(id, 0.0, 1, 0, plan.wave_shell_count, plan.is_final_wave, &plan.epicenters);
        }
        assert!(reg.plan_due_impacts(start, &objects).is_empty());
        assert!(!reg.commit_plan_deliveries(&first[0]));
        let last = reg.plan_due_impacts(start + 2, &objects).remove(0);
        assert_eq!(last.delivery_indices, [0]);
        assert_eq!(last.hits.iter().map(|hit| hit.target_id).collect::<Vec<_>>(), [ObjectId(2)]);
        assert!(last.is_final_wave);
        assert!(reg.commit_plan_deliveries(&last));
        reg.record_impact_wave(id, 0.0, 1, 0, last.wave_shell_count, last.is_final_wave, &last.epicenters);
        assert!(reg.plan_due_impacts(start + 3, &objects).is_empty());
    }
}
