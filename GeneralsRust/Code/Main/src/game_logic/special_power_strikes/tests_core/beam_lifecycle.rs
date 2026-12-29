use super::*;

#[test]
fn daisy_cutter_maps_from_command_powers() {
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::DaisyCutter),
        Some(HostSuperweaponKind::DaisyCutter)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::FuelAirBomb),
        Some(HostSuperweaponKind::DaisyCutter)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::Airstrike),
        Some(HostSuperweaponKind::A10Strike)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::ScudStorm),
        Some(HostSuperweaponKind::ScudStorm)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::ParticleCannon),
        Some(HostSuperweaponKind::ParticleCannon)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::NuclearMissile),
        Some(HostSuperweaponKind::NuclearMissile)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::AnthraxBomb),
        Some(HostSuperweaponKind::AnthraxBomb)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::SpectreGunship),
        Some(HostSuperweaponKind::SpectreGunship)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::CarpetBomb),
        Some(HostSuperweaponKind::CarpetBomb)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::Artillery),
        Some(HostSuperweaponKind::ArtilleryBarrage)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::CruiseMissile),
        Some(HostSuperweaponKind::CruiseMissile)
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::RadarScan),
        None
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::SpySatellite),
        None
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::CiaIntelligence),
        None
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::EmpPulse),
        None
    );
    assert_eq!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::NapalmStrike),
        Some(HostSuperweaponKind::NapalmStrike)
    );
    assert_ne!(
        HostSuperweaponKind::from_command_power(&SpecialPowerType::NapalmStrike),
        Some(HostSuperweaponKind::DaisyCutter)
    );
    assert!(
        (HostSuperweaponKind::NapalmStrike.max_damage() - NAPALM_STRIKE_PRIMARY_DAMAGE).abs() < 0.1
    );
    assert!(
        (HostSuperweaponKind::NapalmStrike.max_damage() - DAISY_CUTTER_PRIMARY_DAMAGE).abs() > 1.0
    );
}

#[test]
fn nuclear_missile_params_match_retail_blast6() {
    let kind = HostSuperweaponKind::NuclearMissile;
    assert_eq!(kind.impact_delay_frames(), 180);
    assert!((kind.max_damage() - 3500.0).abs() < 0.1);
    assert!((kind.damage_radius() - 210.0).abs() < 0.1);
    assert!((kind.falloff_inner() - 60.0).abs() < 0.1);
    assert!(kind.spawns_radiation());
    assert!(!kind.spawns_toxin_field());
    assert!(!HostSuperweaponKind::DaisyCutter.spawns_radiation());
}

#[test]
fn anthrax_bomb_params_match_retail_weapon() {
    let kind = HostSuperweaponKind::AnthraxBomb;
    assert_eq!(kind.impact_delay_frames(), 90);
    assert!((kind.max_damage() - 200.0).abs() < 0.1);
    assert!((kind.damage_radius() - 100.0).abs() < 0.1);
    assert!((kind.falloff_inner() - 100.0).abs() < 0.1);
    assert!(kind.spawns_toxin_field());
    assert!(!kind.spawns_radiation());
    assert!(!kind.spawns_orbit_field());
    assert!(!HostSuperweaponKind::DaisyCutter.spawns_toxin_field());
    assert_eq!(ANTHRAX_TOXIN_DAMAGE_PER_TICK, 40.0);
    assert_eq!(ANTHRAX_TOXIN_RADIUS, 300.0);
    assert_eq!(ANTHRAX_TOXIN_TICK_INTERVAL_FRAMES, 15);
    assert_eq!(ANTHRAX_TOXIN_DURATION_FRAMES, 1800);
}

#[test]
fn spectre_gunship_params_match_retail_orbit() {
    let kind = HostSuperweaponKind::SpectreGunship;
    assert_eq!(kind.impact_delay_frames(), 90);
    assert!((kind.max_damage() - 0.0).abs() < 0.1);
    assert!((kind.damage_radius() - SPECTRE_ORBIT_RADIUS).abs() < 0.1);
    assert!(kind.spawns_orbit_field());
    assert!(!kind.spawns_radiation());
    assert!(!kind.spawns_toxin_field());
    assert!(!kind.spawns_beam_field());
    assert!(!HostSuperweaponKind::DaisyCutter.spawns_orbit_field());
    assert_eq!(SPECTRE_ORBIT_DAMAGE_PER_TICK, 80.0);
    assert_eq!(SPECTRE_ORBIT_RADIUS, 200.0);
    assert_eq!(SPECTRE_ORBIT_TICK_INTERVAL_FRAMES, 9);
    assert_eq!(SPECTRE_ORBIT_DURATION_FRAMES, 450);
}

#[test]
fn particle_cannon_params_match_retail_continuous_beam() {
    let kind = HostSuperweaponKind::ParticleCannon;
    assert_eq!(kind.impact_delay_frames(), PARTICLE_BEAM_TRAVEL_FRAMES);
    assert_eq!(kind.impact_delay_frames(), 75);
    // Continuous beam: no one-shot impact blast.
    assert!((kind.max_damage() - 0.0).abs() < 0.1);
    assert!((kind.damage_radius() - PARTICLE_BEAM_RADIUS).abs() < 0.1);
    assert!(kind.spawns_beam_field());
    assert!(!kind.spawns_radiation());
    assert!(!kind.spawns_toxin_field());
    assert!(!kind.spawns_orbit_field());
    assert!(!HostSuperweaponKind::DaisyCutter.spawns_beam_field());
    // damagePerPulse = (105/30 * 400) / 40 = 35
    assert!((PARTICLE_BEAM_DAMAGE_PER_PULSE - 35.0).abs() < 0.01);
    assert!((PARTICLE_BEAM_RADIUS - 44.2).abs() < 0.01);
    assert_eq!(PARTICLE_BEAM_TICK_INTERVAL_FRAMES, 3);
    assert_eq!(PARTICLE_BEAM_DURATION_FRAMES, 105);
    assert_eq!(PARTICLE_BEAM_TOTAL_PULSES, 40);
    // SwathOfDeath + DamageRadiusScalar retail.
    assert!((PARTICLE_SWATH_OF_DEATH_DISTANCE - 200.0).abs() < 0.1);
    assert!((PARTICLE_SWATH_OF_DEATH_AMPLITUDE - 50.0).abs() < 0.1);
    assert!((PARTICLE_DAMAGE_RADIUS_SCALAR - 3.4).abs() < 0.01);
    // WidthGrow grow/hold/decay + RevealRange + ScorchMarks retail.
    assert_eq!(PARTICLE_WIDTH_GROW_FRAMES, 60);
    assert_eq!(
        PARTICLE_BEAM_ORBITAL_LIFETIME_FRAMES,
        PARTICLE_BEAM_DURATION_FRAMES + PARTICLE_WIDTH_GROW_FRAMES
    );
    assert!((PARTICLE_REVEAL_RANGE - 50.0).abs() < 0.01);
    assert_eq!(PARTICLE_TOTAL_SCORCH_MARKS, 20);
    assert!((PARTICLE_SCORCH_MARK_SCALAR - 2.4).abs() < 0.01);
    assert!((PARTICLE_MANUAL_DRIVING_SPEED - 20.0).abs() < 0.01);
    assert!((PARTICLE_MANUAL_FAST_DRIVING_SPEED - 40.0).abs() < 0.01);
    assert_eq!(PARTICLE_DOUBLE_CLICK_FAST_DRIVE_FRAMES, 15);
    // Intensity schedule retail.
    assert_eq!(PARTICLE_BEGIN_CHARGE_FRAMES, 150);
    assert_eq!(PARTICLE_RAISE_ANTENNA_FRAMES, 140);
    assert_eq!(PARTICLE_READY_DELAY_FRAMES, 60);
    assert_eq!(PARTICLE_BEAM_TRAVEL_FRAMES, 75);
    assert_eq!(PARTICLE_LAUNCH_FX_INTERVAL_FRAMES, 30);
    assert!(PARTICLE_BEAM_LAUNCH_FX.contains("BeamLaunch"));
    // OuterBeamWidth × scalar / retail laser radius formula.
    assert!((PARTICLE_ORBITAL_LASER_OUTER_BEAM_WIDTH - 26.0).abs() < 0.01);
    assert!((PARTICLE_ORBITAL_LASER_INNER_BEAM_WIDTH - 0.6).abs() < 0.01);
    assert_eq!(PARTICLE_ORBITAL_LASER_NUM_BEAMS, 12);
    assert!((PARTICLE_ORBITAL_LASER_SCROLL_RATE + 1.75).abs() < 0.01);
    assert!((PARTICLE_ORBITAL_LASER_TILING_SCALAR - 0.15).abs() < 0.01);
    assert_eq!(PARTICLE_ORBITAL_LASER_TEXTURE, "EXNoise02.tga");
    assert!((PARTICLE_CONNECTOR_MEDIUM_OUTER_BEAM_WIDTH - 1.2).abs() < 0.01);
    assert!((PARTICLE_CONNECTOR_INTENSE_OUTER_BEAM_WIDTH - 2.0).abs() < 0.01);
    assert!((particle_orbital_laser_template_width() - 13.0).abs() < 0.01);
    assert!((particle_orbital_laser_current_radius(100, 160) - 13.0).abs() < 0.01);
    assert!((particle_orbital_laser_draw_width(100, 160) - 26.0).abs() < 0.01);
    assert!((particle_retail_damage_radius(100, 160) - 44.2).abs() < 0.05);
    assert!((particle_orbital_laser_draw_width(100, 130) - 13.0).abs() < 0.01);
    assert!((particle_retail_damage_radius(100, 130) - 22.1).abs() < 0.05);
    // Client-effects residual matrix honesty.
    let charging = particle_client_effects_for_status(ParticleUplinkStatus::Charging);
    assert_eq!(charging.outer_intensity, ParticleIntensity::Light);
    assert_eq!(charging.connector_lasers, 0);
    let preparing = particle_client_effects_for_status(ParticleUplinkStatus::Preparing);
    assert_eq!(preparing.outer_intensity, ParticleIntensity::Medium);
    let almost = particle_client_effects_for_status(ParticleUplinkStatus::AlmostReady);
    assert_eq!(almost.connector_intensity, ParticleIntensity::Medium);
    assert_eq!(almost.connector_lasers, PARTICLE_OUTER_EFFECT_NUM_BONES);
    let ready = particle_client_effects_for_status(ParticleUplinkStatus::ReadyToFire);
    assert_eq!(ready.laser_base_intensity, ParticleIntensity::Light);
    let firing = particle_client_effects_for_status(ParticleUplinkStatus::Firing);
    assert_eq!(firing.outer_intensity, ParticleIntensity::Intense);
    assert_eq!(firing.ground_to_orbit, 1);
    let postfire = particle_client_effects_for_status(ParticleUplinkStatus::Postfire);
    assert_eq!(postfire.outer_intensity, ParticleIntensity::Medium);
    assert_eq!(postfire.ground_to_orbit, 1);
    // Grow phase: spawn frame gets first grow step so damage pulse is non-zero.
    let spawn_step = 1.0 / (PARTICLE_WIDTH_GROW_FRAMES as f32);
    assert!((particle_width_scalar(100, 100) - spawn_step).abs() < 0.01);
    assert!((particle_width_scalar(100, 130) - 0.5).abs() < 0.01);
    assert!((particle_width_scalar(100, 160) - 1.0).abs() < 0.01);
    assert!((particle_beam_damage_radius(100, 160) - PARTICLE_BEAM_RADIUS).abs() < 0.01);
    // Hold through TotalFiringTime (decay start inclusive).
    let decay_start = particle_decay_start_frame(100);
    assert_eq!(decay_start, 100 + PARTICLE_BEAM_DURATION_FRAMES);
    assert!((particle_width_scalar(100, decay_start) - 1.0).abs() < 0.01);
    // Decay half-way: scalar 0.5, death at orbital lifetime.
    let half_decay = decay_start + PARTICLE_WIDTH_GROW_FRAMES / 2;
    assert!((particle_width_scalar(100, half_decay) - 0.5).abs() < 0.01);
    assert!((particle_beam_damage_radius(100, half_decay) - 22.1).abs() < 0.1);
    let death = particle_death_frame(100);
    assert_eq!(death, 100 + PARTICLE_BEAM_ORBITAL_LIFETIME_FRAMES);
    assert!((particle_width_scalar(100, death) - 0.0).abs() < 0.01);
    assert_eq!(particle_next_scorch_frame(100, 0, death), 101);
    assert_eq!(particle_next_scorch_frame(100, 10, death), 182);
    // Original C++ component witnesses, not a pulse-index approximation.
    let building = Vec3::new(10., 30., 20.);
    let target = Vec3::new(110., 70., 80.);
    let first = particle_swath_position(
        building,
        target,
        100,
        100,
        265,
        PARTICLE_SWATH_OF_DEATH_DISTANCE,
        PARTICLE_SWATH_OF_DEATH_AMPLITUDE,
    );
    assert!((first.x - 29.9695358).abs() < 0.0002);
    assert!((first.z - 31.9817162).abs() < 0.0002);
    let midpoint = particle_swath_position(building, target, 150, 100, 200, 250., 150.);
    assert!((midpoint.x - 115.718819).abs() < 0.0002);
    assert!((midpoint.z - 83.4313049).abs() < 0.0002);
    // Fractional nextFactor schedule.
    assert_eq!(particle_next_pulse_frame(100, 0, death), 101); // strict forward when 0
    assert_eq!(particle_next_pulse_frame(100, 20, death), 182);
}

#[test]
fn particle_cannon_impact_spawns_beam_and_ticks_damage() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let target = Vec3::new(100.0, 0.0, 0.0);
    let id = reg.queue(
        HostSuperweaponKind::ParticleCannon,
        ObjectId(1),
        Team::China,
        target,
        1, // CPP startAttack clamps activation to at least frame one.
    );
    // The live host stamps authored SwathOfDeathDistance/Amplitude from the
    // source object's ParticleUplinkCannonUpdate module data; admit the same
    // retail values here.
    reg.get_mut(id).unwrap().uplink_settings.swath = ParticleSwathSettings {
        swath_of_death_distance: PARTICLE_SWATH_OF_DEATH_DISTANCE,
        swath_of_death_amplitude: PARTICLE_SWATH_OF_DEATH_AMPLITUDE,
    };
    assert!(
        !reg.pending_of_kind(HostSuperweaponKind::ParticleCannon)
            .is_empty()
    );
    assert_eq!(
        reg.get(id).unwrap().impact_frame,
        1 + PARTICLE_BEAM_TRAVEL_FRAMES
    );
    assert!(reg.beam_fields().is_empty());

    // Park the fixture victim at the cannon footprint. The actual receiving
    // position stage admits the cannon100 units west of this click.
    let swath0 = target - Vec3::X * 100.;
    assert!((swath0.x - 0.0).abs() < 0.1);
    let objects = vec![
        (ObjectId(1), Vec3::new(-500.0, 0.0, 0.0), Team::China, true),
        (ObjectId(2), swath0, Team::GLA, true), // first-pulse swath epicenter
        (ObjectId(3), Vec3::new(30.0, 0.0, 0.0), Team::GLA, true), // in radius of swath0
        (ObjectId(4), Vec3::new(500.0, 0.0, 0.0), Team::GLA, true), // far
        (ObjectId(5), swath0, Team::China, true), // friendly
    ];

    // The queued activation includes 75 frames of beam travel.
    assert!(reg.plan_due_impacts(75, &objects).is_empty());
    let impact_plans = reg.plan_due_impacts(76, &objects);
    assert_eq!(impact_plans.len(), 1);
    // Continuous beam: no one-shot impact hits.
    assert!(impact_plans[0].hits.is_empty());

    reg.record_impact_complete(id, 0.0, 0, 0);
    assert!(
        !reg.completed_of_kind(HostSuperweaponKind::ParticleCannon)
            .is_empty()
    );
    assert!(!reg.beam_fields().is_empty());
    assert_eq!(reg.beam_fields().len(), 1);
    assert_eq!(reg.beam_fields()[0].parent_strike_id, id);

    // First beam pulse on spawn frame — uses SwathOfDeath epicenter.
    // WidthGrow residual: first grow step at spawn so pulse has non-zero radius
    // but still below dist-to-ObjectId(3) (~30).
    let beam_plans = fixture_beam_ticks(&mut reg, 76, &objects);
    assert_eq!(beam_plans.len(), 1);
    assert!(
        (beam_plans[0].position.x - swath0.x).abs() < 0.1,
        "first pulse must use swath epicenter"
    );
    let spawn_step = 1.0 / (PARTICLE_WIDTH_GROW_FRAMES as f32);
    let spawn_radius = PARTICLE_BEAM_RADIUS * spawn_step;
    assert!((beam_plans[0].width_scalar - spawn_step).abs() < 0.01);
    assert!((beam_plans[0].damage_radius - spawn_radius).abs() < 0.05);
    assert_eq!(beam_plans[0].hits.len(), 2); // enemy and friendly at epicenter
    assert_eq!(beam_plans[0].hits[0].target_id, ObjectId(2));
    assert!(
        !beam_plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(3))
    );
    assert!(
        !beam_plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(4))
    );
    assert!(
        beam_plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(5))
    );

    fixture_beam_complete(
        &mut reg,
        beam_plans[0].field_id,
        PARTICLE_BEAM_DAMAGE_PER_PULSE * 2.0,
        2,
        0,
        76,
    );
    assert!(reg.beam_damage_applications_total() > 0);
    assert!(reg.beam_fields()[0].pulse.swath_applications >= 1);
    assert!(reg.beam_fields()[0].pulse.max_swath_offset > 50.0);
    // WidthGrow residual: first pulse at spawn records first grow step peak.
    let spawn_step = 1.0 / (PARTICLE_WIDTH_GROW_FRAMES as f32);
    assert!(
        (reg.beam_fields()[0].width.peak_width_scalar - spawn_step).abs() < 0.01,
        "peak_width_scalar {}",
        reg.beam_fields()[0].width.peak_width_scalar
    );
    // C++ nextFactor uses orbital lifetime: floor(165 / 40) = 4.
    let expected_next = 80;
    assert_eq!(reg.beam_fields()[0].pulse.next_tick_frame, expected_next);
    assert_eq!(reg.beam_fields()[0].pulse.pulses_made, 1);

    // Not due again until scheduled frame.
    assert!(fixture_beam_ticks(&mut reg, expected_next.saturating_sub(1), &objects).is_empty());
    let later = fixture_beam_ticks(&mut reg, expected_next, &objects);
    assert_eq!(later.len(), 1);
}

#[test]
fn particle_uplink_swath_of_death() {
    // Independently executed original C++ body at actual retail lifetime/config.
    // Its acos rotation and full3D range are not a rotated cartesian shortcut.
    let building = Vec3::new(10., 30., 20.);
    let target = Vec3::new(110., 70., 80.);
    let position = |frame| {
        particle_swath_position(
            building,
            target,
            frame,
            100,
            265,
            PARTICLE_SWATH_OF_DEATH_DISTANCE,
            PARTICLE_SWATH_OF_DEATH_AMPLITUDE,
        )
    };
    let first = position(100);
    let last_live = position(264);
    let intermediate = position(125);
    assert!((first.x - 29.9695358).abs() < 0.0002);
    assert!((first.z - 31.9817162).abs() < 0.0002);
    assert!((last_live.x - 201.408096).abs() < 0.0002);
    assert!((last_live.z - 132.624954).abs() < 0.0002);
    assert!((intermediate.z - 82.4971619).abs() < 0.0002);

    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let click = Vec3::new(0.0, 0.0, 0.0);
    let id = reg.queue(
        HostSuperweaponKind::ParticleCannon,
        ObjectId(1),
        Team::China,
        click,
        0,
    );
    reg.get_mut(id).unwrap().uplink_settings.swath = ParticleSwathSettings {
        swath_of_death_distance: PARTICLE_SWATH_OF_DEATH_DISTANCE,
        swath_of_death_amplitude: PARTICLE_SWATH_OF_DEATH_AMPLITUDE,
    };
    reg.record_impact_complete(id, 0.0, 0, 0);
    let field_id = reg.beam_fields()[0].id;
    let spawn = reg.beam_fields()[0].spawn_frame;

    // Enemy parked at click epicenter: first pulse swath is at x=-100 → miss;
    // mid pulse swath returns near origin → hit.
    let objects = vec![
        (ObjectId(1), Vec3::new(500.0, 0.0, 0.0), Team::China, true),
        (ObjectId(2), Vec3::ZERO, Team::GLA, true),
    ];
    let first = fixture_beam_ticks(&mut reg, spawn, &objects);
    assert_eq!(first.len(), 1);
    assert!(
        first[0].hits.is_empty(),
        "click-epicenter unit must miss first swath pulse at x=-100"
    );
    fixture_beam_complete(&mut reg, field_id, 0.0, 0, 0, spawn);

    // Advance pulses to mid (factor ≈ 0.5).
    let mut frame = reg.beam_fields()[0].pulse.next_tick_frame;
    while reg.beam_fields()[0].pulse.pulses_made < PARTICLE_BEAM_TOTAL_PULSES / 2 {
        let plans = fixture_beam_ticks(&mut reg, frame, &objects);
        if plans.is_empty() {
            frame = frame.saturating_add(1);
            continue;
        }
        let hits = plans[0].hits.len() as u32;
        let dmg = PARTICLE_BEAM_DAMAGE_PER_PULSE * hits as f32;
        fixture_beam_complete(&mut reg, field_id, dmg, hits, 0, frame);
        frame = reg.beam_fields()[0].pulse.next_tick_frame;
    }
    // Mid swath should have hit click-epicenter unit at least once.
    assert!(
        reg.beam_fields()[0].pulse.damage_applications > 0,
        "mid swath residual must damage unit at click epicenter"
    );
    assert!(reg.beam_fields()[0].pulse.max_swath_offset > 50.0);
}

#[test]
fn puc_disabled_aborts_live_beam_matches_cpp_mask() {
    assert!(puc_disabled_aborts_live_beam(true, false, false, false));
    assert!(puc_disabled_aborts_live_beam(false, true, false, false));
    assert!(puc_disabled_aborts_live_beam(false, false, true, false));
    assert!(puc_disabled_aborts_live_beam(false, false, false, true));
    assert!(!puc_disabled_aborts_live_beam(false, false, false, false));
}

#[test]
fn particle_cannon_owner_disable_abort_keeps_pulses_through_shortened_tail() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let target = Vec3::ZERO;
    let spawn = 10;
    let field_id = reg.spawn_beam_field(ObjectId(1), Team::USA, target, spawn, 1);
    reg.beam_fields[0].uplink_settings.swath = ParticleSwathSettings {
        swath_of_death_distance: PARTICLE_SWATH_OF_DEATH_DISTANCE,
        swath_of_death_amplitude: PARTICLE_SWATH_OF_DEATH_AMPLITUDE,
    };
    let objects = vec![
        (ObjectId(1), Vec3::new(-400.0, 0.0, 0.0), Team::USA, true),
        (ObjectId(2), target - Vec3::X * 100., Team::GLA, true),
    ];
    let first = fixture_beam_ticks(&mut reg, spawn, &objects);
    assert_eq!(first.len(), 1);
    assert!(!first[0].hits.is_empty());
    fixture_beam_complete(
        &mut reg,
        field_id,
        PARTICLE_BEAM_DAMAGE_PER_PULSE,
        1,
        0,
        spawn,
    );

    let abort_frame = spawn + 3;
    reg.abort_beam_fields_on_owner_disable(abort_frame, |id| id == ObjectId(1));
    let death = abort_frame + PARTICLE_BEAM_TRAVEL_FRAMES + PARTICLE_WIDTH_GROW_FRAMES;
    {
        let field = &reg.beam_fields()[0];
        // C++: orbitalDecayStart = now + beamTravelFrames;
        // orbitalDeathFrame = orbitalDecayStart + widthGrowFrames.
        assert_eq!(field.cycle.start_decay_frame, abort_frame + PARTICLE_BEAM_TRAVEL_FRAMES);
        assert_eq!(field.expires_frame, death);
    }
    // C++ gates pulses only on now <= orbitalDeathFrame: the abort never
    // suppresses the remaining pulses, it re-times them against the
    // shortened death frame.
    let mut frame = reg.beam_fields()[0].pulse.next_tick_frame;
    let mut pulses_after_abort = 0u32;
    while frame < death && reg.beam_fields()[0].pulse.pulses_made < PARTICLE_BEAM_TOTAL_PULSES {
        let plans = fixture_beam_ticks(&mut reg, frame, &objects);
        if plans.is_empty() {
            frame = frame.saturating_add(1);
            continue;
        }
        pulses_after_abort += 1;
        let hits = plans[0].hits.len() as u32;
        fixture_beam_complete(
            &mut reg,
            field_id,
            PARTICLE_BEAM_DAMAGE_PER_PULSE * hits as f32,
            hits,
            0,
            frame,
        );
        frame = reg.beam_fields()[0].pulse.next_tick_frame;
    }
    assert!(
        pulses_after_abort > 0,
        "C++ keeps emitting damage pulses through the abort decay tail"
    );
    assert!(reg.beam_fields()[0].pulse.pulses_made > 1);
    assert!(reg.beam_fields()[0].is_expired(death));
    assert!(fixture_beam_ticks(&mut reg, death, &objects).is_empty());
}
