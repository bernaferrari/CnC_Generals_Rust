use super::*;

#[test]
fn carpet_bomb_params_match_retail_multi_strike() {
    let kind = HostSuperweaponKind::CarpetBomb;
    assert_eq!(kind.impact_delay_frames(), CARPET_BOMB_IMPACT_DELAY_FRAMES);
    assert!((kind.max_damage() - CARPET_BOMB_DAMAGE).abs() < 0.1);
    assert!((kind.damage_radius() - CARPET_BOMB_RADIUS).abs() < 0.1);
    assert!((kind.falloff_inner() - CARPET_BOMB_RADIUS).abs() < 0.1);
    assert!(kind.is_line_multi_strike());
    assert!(!kind.spawns_radiation());
    assert!(!kind.spawns_toxin_field());
    assert!(!kind.spawns_orbit_field());
    assert!(!kind.spawns_beam_field());
    assert!(!HostSuperweaponKind::DaisyCutter.is_line_multi_strike());
    assert_eq!(CARPET_BOMB_COUNT, 15);
    assert!((CARPET_BOMB_SPACING - 25.0).abs() < 0.1);
    assert!((CARPET_BOMB_DROP_VARIANCE_X - 30.0).abs() < 0.01);
    assert!((CARPET_BOMB_DROP_VARIANCE_Y - 40.0).abs() < 0.01);
    assert!((CARPET_BOMB_DROP_VARIANCE_Z - 0.0).abs() < 0.01);
    assert_eq!(CARPET_BOMB_DROP_DELAY_FRAMES, 9);
    // DropDelay residual: bomb i at approach + i * DropDelay.
    assert_eq!(
        carpet_bomb_impact_frame(0, 0),
        CARPET_BOMB_IMPACT_DELAY_FRAMES
    );
    assert_eq!(
        carpet_bomb_impact_frame(0, 1),
        CARPET_BOMB_IMPACT_DELAY_FRAMES + CARPET_BOMB_DROP_DELAY_FRAMES
    );
    assert_eq!(
        multi_strike_last_impact_frame(
            HostSuperweaponKind::CarpetBomb,
            0,
            ArtilleryBarrageScienceTier::Level1
        ),
        carpet_bomb_impact_frame(0, CARPET_BOMB_COUNT - 1)
    );
    let points = carpet_bomb_points(Vec3::new(100.0, 0.0, 50.0));
    assert_eq!(points.len(), CARPET_BOMB_COUNT as usize);
    // Base line still centered; DropVariance residual scatters within ±var.
    let base_center_x = 100.0;
    assert!(
        (points[7].x - base_center_x).abs() <= CARPET_BOMB_DROP_VARIANCE_X + 0.1,
        "center bomb DropVariance residual within X variance"
    );
    assert!(
        (points[0].x - (100.0 - 7.0 * CARPET_BOMB_SPACING)).abs()
            <= CARPET_BOMB_DROP_VARIANCE_X + 0.1
    );
    assert!(
        (points[14].x - (100.0 + 7.0 * CARPET_BOMB_SPACING)).abs()
            <= CARPET_BOMB_DROP_VARIANCE_X + 0.1
    );
    // Non-zero lateral scatter (Z from C++ Y variance).
    let any_z_scatter = points.iter().any(|p| (p.z - 50.0).abs() > 0.01);
    assert!(any_z_scatter, "DropVariance residual must scatter Z");
    for p in &points {
        assert!((p.z - 50.0).abs() <= CARPET_BOMB_DROP_VARIANCE_Y + 0.1);
    }
}

#[test]
fn carpet_bomb_delayed_line_multi_strike_damage() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let target = Vec3::new(0.0, 0.0, 0.0);
    let id = reg.queue(
        HostSuperweaponKind::CarpetBomb,
        ObjectId(1),
        Team::China,
        target,
        0,
    );
    assert!(
        !reg.pending_of_kind(HostSuperweaponKind::CarpetBomb)
            .is_empty()
    );
    assert_eq!(
        reg.get(id).unwrap().impact_frame,
        CARPET_BOMB_IMPACT_DELAY_FRAMES
    );

    // Place enemies at DropVariance-adjusted residual epicenters.
    // Queue used Team::China → CarpetBombFactionTier::China (10 bombs).
    let points = carpet_bomb_points_for_tier(target, CarpetBombFactionTier::China);
    let first = points[0];
    let center = points[points.len() / 2];
    let outer = *points.last().expect("outer");
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::China, true),
        (ObjectId(2), center, Team::USA, true), // center bomb (with variance)
        (ObjectId(3), outer, Team::USA, true),  // outer bomb (with variance)
        (ObjectId(4), Vec3::new(0.0, 0.0, 500.0), Team::USA, true), // far off-line
        (ObjectId(5), center, Team::China, true), // friendly
        (ObjectId(6), first, Team::USA, true),  // first bomb DropDelay residual
    ];

    // Before first bomb: no damage plan.
    assert!(
        reg.plan_due_impacts(CARPET_BOMB_IMPACT_DELAY_FRAMES - 1, &objects)
            .is_empty()
    );

    // First DropDelay wave: only bomb 0 due — not complete.
    let first_wave = reg.plan_due_impacts(CARPET_BOMB_IMPACT_DELAY_FRAMES, &objects);
    assert_eq!(first_wave.len(), 1);
    assert_eq!(first_wave[0].wave_shell_count, 1);
    assert!(!first_wave[0].is_final_wave);
    assert!(
        first_wave[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(6) && (h.damage - CARPET_BOMB_DAMAGE).abs() < 0.1)
    );
    // Center (index 7) and outer (index 14) not yet due.
    assert!(
        !first_wave[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(2))
    );
    assert!(
        !first_wave[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(3))
    );
    assert!(reg.commit_plan_deliveries(&first_wave[0]));
    reg.record_impact_wave(
        id,
        CARPET_BOMB_DAMAGE,
        1,
        0,
        first_wave[0].wave_shell_count,
        first_wave[0].is_final_wave,
        &first_wave[0].epicenters,
    );
    assert!(
        reg.completed_of_kind(HostSuperweaponKind::CarpetBomb)
            .is_empty()
    );

    // Jump to last China-tier bomb frame: remaining bombs (incl. center + outer) apply.
    let china_count = CarpetBombFactionTier::China.bomb_count();
    let last = carpet_bomb_impact_frame_for_tier(
        0,
        china_count.saturating_sub(1),
        CarpetBombFactionTier::China,
    );
    let plans = reg.plan_due_impacts(last, &objects);
    assert_eq!(plans.len(), china_count as usize - 1);
    assert!(plans.last().unwrap().is_final_wave);
    // Center + outer-bomb enemies + friendly (ALLIES residual); far excluded.
    for id in [ObjectId(2), ObjectId(3), ObjectId(5)] {
        assert!(plans.iter().any(|plan| plan.hits.iter().any(
            |hit| hit.target_id == id && (hit.damage - CARPET_BOMB_DAMAGE).abs() < 0.1
        )));
    }
    assert!(!plans.iter().any(|plan| plan.hits.iter().any(|hit| hit.target_id == ObjectId(4))));
    for plan in &plans {
        assert!(reg.commit_plan_deliveries(plan));
        reg.record_impact_wave(id, 0.0, 0, 0, plan.wave_shell_count, plan.is_final_wave, &plan.epicenters);
    }
    assert!(
        !reg.completed_of_kind(HostSuperweaponKind::CarpetBomb)
            .is_empty()
    );
    assert!(reg.radiation_fields().is_empty());
    assert!(reg.toxin_fields().is_empty());
    assert!(reg.orbit_fields().is_empty());
    assert!(reg.beam_fields().is_empty());
    assert_eq!(reg.get(id).unwrap().result.multi_strike_applied, china_count);
}

#[test]
fn carpet_bomb_drop_variance_bounds() {
    // C++ Random(-var, +var) residual bounds for host deterministic scatter.
    for i in 0..CARPET_BOMB_COUNT {
        let o = drop_variance_offset(
            i,
            CARPET_BOMB_DROP_VARIANCE_X,
            CARPET_BOMB_DROP_VARIANCE_Y,
            CARPET_BOMB_DROP_VARIANCE_Z,
        );
        assert!(o.x.abs() <= CARPET_BOMB_DROP_VARIANCE_X + 0.001);
        assert!(o.z.abs() <= CARPET_BOMB_DROP_VARIANCE_Y + 0.001);
        assert!((o.y - 0.0).abs() < 0.001, "Z variance 0 → host Y 0");
    }
    // Supply OCL has no DropVariance — zero residual is identity.
    let zero = drop_variance_offset(3, 0.0, 0.0, 0.0);
    assert!((zero.x).abs() < 0.001 && (zero.y).abs() < 0.001 && (zero.z).abs() < 0.001);
}

#[test]
fn artillery_barrage_params_match_retail_multi_shell() {
    let kind = HostSuperweaponKind::ArtilleryBarrage;
    assert_eq!(
        kind.impact_delay_frames(),
        ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES
    );
    assert!((kind.max_damage() - ARTILLERY_BARRAGE_DAMAGE).abs() < 0.1);
    assert!((kind.damage_radius() - ARTILLERY_BARRAGE_RADIUS).abs() < 0.1);
    assert!((kind.falloff_inner() - ARTILLERY_BARRAGE_RADIUS).abs() < 0.1);
    assert!(kind.is_scatter_multi_strike());
    assert!(kind.is_multi_strike());
    assert!(!kind.is_line_multi_strike());
    assert!(!kind.spawns_radiation());
    assert!(!kind.spawns_toxin_field());
    assert!(!kind.spawns_orbit_field());
    assert!(!HostSuperweaponKind::DaisyCutter.is_scatter_multi_strike());
    assert_eq!(ARTILLERY_BARRAGE_SHELL_COUNT, 12);
    assert_eq!(ARTILLERY_BARRAGE_SHELL_COUNT_L2, 24);
    assert_eq!(ARTILLERY_BARRAGE_SHELL_COUNT_L3, 36);
    assert_eq!(ArtilleryBarrageScienceTier::Level1.formation_size(), 12);
    assert_eq!(ArtilleryBarrageScienceTier::Level2.formation_size(), 24);
    assert_eq!(ArtilleryBarrageScienceTier::Level3.formation_size(), 36);
    assert_eq!(
        ArtilleryBarrageScienceTier::from_science_name("SCIENCE_ArtilleryBarrage3"),
        Some(ArtilleryBarrageScienceTier::Level3)
    );
    assert_eq!(
        ArtilleryBarrageScienceTier::highest_from_sciences([
            "SCIENCE_ArtilleryBarrage1",
            "SCIENCE_ArtilleryBarrage2",
        ]),
        ArtilleryBarrageScienceTier::Level2
    );
    assert!((ARTILLERY_BARRAGE_ERROR_RADIUS - 100.0).abs() < 0.1);
    assert!((ARTILLERY_BARRAGE_RING_RADIUS - 75.0).abs() < 0.1);
    // DelayDelivery residual: EVERY transport rolls, lead included
    // (ObjectCreationList.cpp:375-378); draw is stable for re-query.
    let lead = delay_delivery_frames(0, ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES);
    assert!(lead <= ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES);
    assert_eq!(
        lead,
        delay_delivery_frames(0, ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES)
    );
    for i in 1..12 {
        let d = delay_delivery_frames(i, ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES);
        assert!(d <= ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES);
    }
    // WeaponErrorRadius residual: index 0 spot-on; others within error radius.
    assert_eq!(
        weapon_error_radius_offset(0, ARTILLERY_BARRAGE_ERROR_RADIUS),
        Vec3::ZERO
    );
    let points = artillery_barrage_points(Vec3::new(100.0, 0.0, 50.0));
    assert_eq!(points.len(), ARTILLERY_BARRAGE_SHELL_COUNT as usize);
    // First shell at target; remaining scattered inside WeaponErrorRadius.
    assert!((points[0].x - 100.0).abs() < 0.1);
    assert!((points[0].z - 50.0).abs() < 0.1);
    let mut any_scatter = false;
    for p in points.iter().skip(1) {
        let dist = horizontal_distance(*p, Vec3::new(100.0, 0.0, 50.0));
        assert!(
            dist <= ARTILLERY_BARRAGE_ERROR_RADIUS + 0.1,
            "WeaponErrorRadius shell dist={dist}"
        );
        if dist > 0.5 {
            any_scatter = true;
        }
    }
    assert!(
        any_scatter,
        "WeaponErrorRadius residual must scatter non-lead shells"
    );
    let points_l3 = artillery_barrage_points_for_tier(
        Vec3::new(0.0, 0.0, 0.0),
        ArtilleryBarrageScienceTier::Level3,
    );
    assert_eq!(points_l3.len(), 36);
}

#[test]
fn artillery_barrage_delayed_multi_shell_scatter_damage() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let target = Vec3::new(0.0, 0.0, 0.0);
    let id = reg.queue(
        HostSuperweaponKind::ArtilleryBarrage,
        ObjectId(1),
        Team::China,
        target,
        0,
    );
    assert!(
        !reg.pending_of_kind(HostSuperweaponKind::ArtilleryBarrage)
            .is_empty()
    );
    assert_eq!(
        reg.get(id).unwrap().impact_frame,
        ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES
    );

    // Shells: center + WeaponErrorRadius residual scatter for index 1.
    let points = artillery_barrage_points(target);
    let outer = points[1];
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::China, true),
        (ObjectId(2), Vec3::new(0.0, 0.0, 0.0), Team::USA, true), // center shell
        (ObjectId(3), outer, Team::USA, true),                    // scatter shell
        (ObjectId(4), Vec3::new(0.0, 0.0, 500.0), Team::USA, true), // far
        (ObjectId(5), Vec3::new(0.0, 0.0, 0.0), Team::China, true), // friendly
    ];

    // Before impact: no damage plan.
    assert!(
        reg.plan_due_impacts(ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES - 1, &objects)
            .is_empty()
    );

    // First wave: the lead shell is due at its OWN transport DelayDelivery
    // draw (ObjectCreationList.cpp:375-378 — every transport rolls, lead
    // included); not necessarily final.
    let lead_frame = artillery_shell_impact_frame(0, 0);
    let first = reg.plan_due_impacts(lead_frame, &objects);
    let lead = first.iter().find(|plan| plan.delivery_indices == [0]).unwrap();
    assert!(lead.hits.iter().any(
        |h| h.target_id == ObjectId(2) && (h.damage - ARTILLERY_BARRAGE_DAMAGE).abs() < 0.1
    ));
    for plan in &first {
        assert!(reg.commit_plan_deliveries(plan));
        reg.record_impact_wave(id, ARTILLERY_BARRAGE_DAMAGE, 1, 0, plan.wave_shell_count, plan.is_final_wave, &plan.epicenters);
    }

    // Jump to last DelayDelivery shell frame: remaining scatter shells apply.
    let last = multi_strike_last_impact_frame(
        HostSuperweaponKind::ArtilleryBarrage,
        0,
        ArtilleryBarrageScienceTier::Level1,
    );
    let plans = reg.plan_due_impacts(last, &objects);
    if first.last().unwrap().is_final_wave {
        // All shells had DelayDelivery 0 — already complete.
        assert!(
            !reg.completed_of_kind(HostSuperweaponKind::ArtilleryBarrage)
                .is_empty()
        );
    } else {
        assert!(plans.last().unwrap().is_final_wave);
        assert!(plans.iter().chain(first.iter()).any(|plan| plan.hits.iter().any(
            |h| h.target_id == ObjectId(3) && (h.damage - ARTILLERY_BARRAGE_DAMAGE).abs() < 0.1
        )));
        assert!(!plans.iter().any(|plan| plan.hits.iter().any(|h| h.target_id == ObjectId(4))));
        for plan in &plans {
            assert!(reg.commit_plan_deliveries(plan));
            reg.record_impact_wave(id, ARTILLERY_BARRAGE_DAMAGE, 1, 0, plan.wave_shell_count, plan.is_final_wave, &plan.epicenters);
        }
        assert!(
            !reg.completed_of_kind(HostSuperweaponKind::ArtilleryBarrage)
                .is_empty()
        );
    }
    assert!(reg.radiation_fields().is_empty());
    assert!(reg.toxin_fields().is_empty());
    assert!(reg.orbit_fields().is_empty());
    assert_eq!(
        reg.get(id).unwrap().result.multi_strike_applied,
        ARTILLERY_BARRAGE_SHELL_COUNT
    );
}

#[test]
fn weapon_error_radius_and_delay_delivery() {
    // C++: formationIndex 0 spot-on; others Random(0, r) + Random(0, 2π).
    assert_eq!(
        weapon_error_radius_offset(0, ARTILLERY_BARRAGE_ERROR_RADIUS),
        Vec3::ZERO
    );
    for i in 1..36 {
        let o = weapon_error_radius_offset(i, ARTILLERY_BARRAGE_ERROR_RADIUS);
        let dist = (o.x * o.x + o.z * o.z).sqrt();
        assert!(dist <= ARTILLERY_BARRAGE_ERROR_RADIUS + 0.001);
        assert!((o.y).abs() < 0.001);
    }
    // DelayDelivery: lead rolls too (ObjectCreationList.cpp:375-378); all in [0, max].
    let lead = delay_delivery_frames(0, 90);
    assert!(lead <= 90);
    assert_eq!(lead, delay_delivery_frames(0, 90));
    let mut any_positive = false;
    for i in 0..36 {
        let d = delay_delivery_frames(i, 90);
        assert!(d <= 90);
        if d > 0 {
            any_positive = true;
        }
    }
    assert!(
        any_positive,
        "DelayDelivery residual must stagger some shells"
    );
    // Shell impact frames: base + per-transport delay (lead included).
    let lead_impact = artillery_shell_impact_frame(10, 0);
    assert!(lead_impact >= 10 + ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES);
    assert!(lead_impact <= 10 + 2 * ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES);
    assert!(artillery_shell_impact_frame(10, 5) >= 10 + ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES);
}

#[test]
fn cruise_missile_params_match_retail_moab() {
    let kind = HostSuperweaponKind::CruiseMissile;
    assert_eq!(
        kind.impact_delay_frames(),
        CRUISE_MISSILE_IMPACT_DELAY_FRAMES
    );
    assert!((kind.max_damage() - CRUISE_MISSILE_DAMAGE).abs() < 0.1);
    assert!((kind.damage_radius() - CRUISE_MISSILE_RADIUS).abs() < 0.1);
    assert!((kind.falloff_inner() - CRUISE_MISSILE_FALLOFF_INNER).abs() < 0.1);
    assert!(!kind.is_multi_strike());
    assert!(!kind.spawns_radiation());
    assert!(!kind.spawns_toxin_field());
    assert!(!kind.spawns_orbit_field());
    assert!(kind.spawns_moab_flame());
    assert!(kind.hits_allies());
    assert!(HostSuperweaponKind::DaisyCutter.spawns_moab_flame());
    assert!((MOAB_FLAME_DAMAGE - 5.0).abs() < 0.01);
    assert!((MOAB_FLAME_RADIUS - 100.0).abs() < 0.1);
    assert_eq!(kind.activate_audio(), "SuperweaponCruiseMissile");
    assert_eq!(kind.impact_audio(), "CruiseMissileImpact");
    assert_eq!(CRUISE_MISSILE_IMPACT_DELAY_FRAMES, 180);
    assert!((CRUISE_MISSILE_DAMAGE - 2000.0).abs() < 0.1);
    assert!((CRUISE_MISSILE_RADIUS - 150.0).abs() < 0.1);
}

#[test]
fn cruise_missile_delayed_area_damage_after_loft() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let target = Vec3::new(0.0, 0.0, 0.0);
    let id = reg.queue(
        HostSuperweaponKind::CruiseMissile,
        ObjectId(1),
        Team::USA,
        target,
        0,
    );
    assert!(
        !reg.pending_of_kind(HostSuperweaponKind::CruiseMissile)
            .is_empty()
    );
    assert_eq!(
        reg.get(id).unwrap().impact_frame,
        CRUISE_MISSILE_IMPACT_DELAY_FRAMES
    );

    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::USA, true),
        (ObjectId(2), Vec3::new(0.0, 0.0, 0.0), Team::GLA, true), // epicenter
        (ObjectId(3), Vec3::new(50.0, 0.0, 0.0), Team::GLA, true), // inside radius
        (ObjectId(4), Vec3::new(500.0, 0.0, 0.0), Team::GLA, true), // far
        (ObjectId(5), Vec3::new(0.0, 0.0, 0.0), Team::USA, true), // friendly (ALLIES residual)
    ];

    // Before impact: no damage plan.
    assert!(
        reg.plan_due_impacts(CRUISE_MISSILE_IMPACT_DELAY_FRAMES - 1, &objects)
            .is_empty()
    );

    let plans = reg.plan_due_impacts(CRUISE_MISSILE_IMPACT_DELAY_FRAMES, &objects);
    assert_eq!(plans.len(), 1);
    // Epicenter + near enemy + friendly (ALLIES residual); far excluded.
    // Epicenter damage = MOAB primary + MOABFlame secondary.
    let expected_epicenter = CRUISE_MISSILE_DAMAGE + MOAB_FLAME_DAMAGE;
    assert_eq!(plans[0].hits.len(), 3);
    assert!(
        plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(2) && (h.damage - expected_epicenter).abs() < 0.1)
    );
    assert!(
        plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(3) && h.damage > MOAB_FLAME_DAMAGE)
    );
    assert!(
        plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(5) && (h.damage - expected_epicenter).abs() < 0.1)
    );
    assert!(!plans[0].hits.iter().any(|h| h.target_id == ObjectId(4)));

    reg.record_impact_complete(id, expected_epicenter * 2.0, 3, 0);
    assert!(
        !reg.completed_of_kind(HostSuperweaponKind::CruiseMissile)
            .is_empty()
    );
    assert!(reg.radiation_fields().is_empty());
    assert!(reg.toxin_fields().is_empty());
    assert!(reg.orbit_fields().is_empty());
}

#[test]
fn moab_flame_and_allies() {
    // MOABFlameWeapon residual on DaisyCutter / CruiseMissile only.
    assert!(HostSuperweaponKind::DaisyCutter.spawns_moab_flame());
    assert!(HostSuperweaponKind::CruiseMissile.spawns_moab_flame());
    assert!(!HostSuperweaponKind::CarpetBomb.spawns_moab_flame());
    assert!(!HostSuperweaponKind::ArtilleryBarrage.spawns_moab_flame());
    // RadiusDamageAffects ALLIES residual for retail blast kinds.
    assert!(HostSuperweaponKind::ArtilleryBarrage.hits_allies());
    assert!(HostSuperweaponKind::CarpetBomb.hits_allies());
    assert!(HostSuperweaponKind::NuclearMissile.hits_allies());
    assert!(HostSuperweaponKind::AnthraxBomb.hits_allies());
    // Continuous field kinds keep their own filters (not primary blast ALLIES).
    assert!(!HostSuperweaponKind::SpectreGunship.hits_allies());
    assert!(!HostSuperweaponKind::ParticleCannon.hits_allies());

    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::DaisyCutter,
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        0,
    );
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::USA, true),
        (ObjectId(2), Vec3::ZERO, Team::GLA, true),
        (ObjectId(3), Vec3::new(80.0, 0.0, 0.0), Team::USA, true), // ally in flame radius
        (ObjectId(4), Vec3::new(160.0, 0.0, 0.0), Team::USA, true), // ally outside flame, in outer blast
    ];
    let plans = reg.plan_due_impacts(90, &objects);
    assert_eq!(plans.len(), 1);
    // Ally + enemy hit (ALLIES residual); source excluded.
    assert!(plans[0].hits.iter().any(|h| h.target_id == ObjectId(2)));
    assert!(plans[0].hits.iter().any(|h| h.target_id == ObjectId(3)));
    assert!(plans[0].hits.iter().any(|h| h.target_id == ObjectId(4)));
    // Epicenter enemy: primary + flame.
    let epic = plans[0]
        .hits
        .iter()
        .find(|h| h.target_id == ObjectId(2))
        .unwrap();
    assert!((epic.damage - (2000.0 + MOAB_FLAME_DAMAGE)).abs() < 0.1);
    // Outer ally at 160: falloff primary only (outside flame 100).
    let outer = plans[0]
        .hits
        .iter()
        .find(|h| h.target_id == ObjectId(4))
        .unwrap();
    assert!(outer.damage > 0.0 && outer.damage < 2000.0);
    assert!((outer.damage - MOAB_FLAME_DAMAGE).abs() > 1.0 || outer.damage < MOAB_FLAME_DAMAGE);
    // Flame residual alone would be 5; falloff primary at 160 should be non-trivial.
    let primary_only =
        HostSpecialPowerStrikeRegistry::damage_at_distance(HostSuperweaponKind::DaisyCutter, 160.0);
    assert!((outer.damage - primary_only).abs() < 0.1);
    let _ = id;
}

#[test]
fn spectre_gunship_impact_spawns_orbit_and_ticks_damage() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::SpectreGunship,
        ObjectId(1),
        Team::USA,
        Vec3::new(100.0, 0.0, 100.0),
        0,
    );
    assert!(
        !reg.pending_of_kind(HostSuperweaponKind::SpectreGunship)
            .is_empty()
    );
    assert_eq!(reg.get(id).unwrap().impact_frame, 90);

    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::USA, true),
        (ObjectId(2), Vec3::new(100.0, 0.0, 100.0), Team::GLA, true),
        (ObjectId(3), Vec3::new(100.0, 0.0, 100.0), Team::USA, true), // friendly
        (ObjectId(4), Vec3::new(900.0, 0.0, 900.0), Team::GLA, true),
    ];

    // Before orbit insertion: no plan, no orbit field.
    assert!(reg.plan_due_impacts(89, &objects).is_empty());
    assert!(reg.orbit_fields().is_empty());

    let plans = reg.plan_due_impacts(90, &objects);
    assert_eq!(plans.len(), 1);
    // No one-shot blast (max_damage = 0).
    assert!(plans[0].hits.is_empty());

    reg.record_impact_complete(id, 0.0, 0, 0);
    assert!(
        !reg.completed_of_kind(HostSuperweaponKind::SpectreGunship)
            .is_empty()
    );
    assert!(!reg.orbit_fields().is_empty());
    assert_eq!(reg.orbit_fields().len(), 1);
    assert_eq!(reg.orbit_fields()[0].parent_strike_id, id);
    assert!(reg.toxin_fields().is_empty());
    assert!(reg.radiation_fields().is_empty());

    // First orbit tick: hits are SPLIT BY STREAM — howitzer blast (r25,
    // ALLIES ENEMIES NEUTRALS) and gattling single-target pick (C++
    // EXPLOSION vs GATTLING applications). Wind the strafe aim past
    // HowitzerFollowLag (C++ :573/609-623) so the howitzer stream is hot.
    for _ in 0..SPECTRE_HOWITZER_FOLLOW_LAG_FRAMES.saturating_add(1) {
        reg.advance_orbit_strafe(90);
    }
    let orbit_plans = reg.plan_due_orbit_ticks(90, &objects, &objects);
    assert_eq!(orbit_plans.len(), 1);
    let hits = &orbit_plans[0].hits;
    let howitzer_hit = hits
        .iter()
        .find(|h| h.stream == HostSpectreOrbitDamageStream::Howitzer)
        .expect("howitzer blast hit");
    let gattling_hit = hits
        .iter()
        .find(|h| h.stream == HostSpectreOrbitDamageStream::Gattling)
        .expect("gattling pick hit");
    assert_eq!(howitzer_hit.target_id, ObjectId(2));
    assert!((howitzer_hit.damage - SPECTRE_ORBIT_DAMAGE_PER_TICK).abs() < 0.01);
    assert_eq!(gattling_hit.target_id, ObjectId(2));
    assert!((gattling_hit.damage - SPECTRE_GATTLING_DAMAGE).abs() < 0.01);
    // C++ Weapon.ini RadiusDamageAffects ALLIES ENEMIES NEUTRALS: the
    // same-team friendly at the epicenter takes the blast too.
    let friendly_hit = hits
        .iter()
        .find(|h| h.target_id == ObjectId(3))
        .expect("blast must hit the same-team friendly");
    assert_eq!(friendly_hit.stream, HostSpectreOrbitDamageStream::Howitzer);

    reg.record_orbit_tick_complete(
        orbit_plans[0].field_id,
        SPECTRE_ORBIT_DAMAGE_PER_TICK + SPECTRE_GATTLING_DAMAGE,
        2,
        0,
        90,
    );
    assert!(reg.orbit_damage_applications_total() > 0);
    assert_eq!(reg.orbit_fields()[0].gattling_ticks, 1);
    assert_eq!(
        reg.orbit_fields()[0].next_tick_frame,
        90 + SPECTRE_ORBIT_TICK_INTERVAL_FRAMES
    );
    assert_eq!(
        reg.orbit_fields()[0].next_gattling_tick_frame,
        90 + SPECTRE_GATTLING_TICK_INTERVAL_FRAMES
    );

    // Gattling-only tick after 3 frames (howitzer still waiting).
    let gattling_only = reg.plan_due_orbit_ticks(
        90 + SPECTRE_GATTLING_TICK_INTERVAL_FRAMES,
        &objects,
        &objects,
    );
    reg.record_orbit_tick_complete(
        gattling_only[0].field_id,
        SPECTRE_GATTLING_DAMAGE,
        1,
        0,
        90 + SPECTRE_GATTLING_TICK_INTERVAL_FRAMES,
    );

    // Howitzer residual after HowitzerFiringRate interval.
    let later =
        reg.plan_due_orbit_ticks(90 + SPECTRE_ORBIT_TICK_INTERVAL_FRAMES, &objects, &objects);
    assert_eq!(later.len(), 1);
    assert!(!later[0].hits.is_empty());
}

#[test]
fn spectre_gattling_skips_target_under_gunship() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let source = ObjectId(1);
    let pos = Vec3::new(100.0, 0.0, 100.0);
    let _ = reg.spawn_orbit_field(source, Team::USA, pos, 90, 1);
    // Ship passing over the reticle — leftover isFairDistanceFromShip is false.
    reg.orbit_fields_mut()[0].gunship_position = Some(pos);
    let objects = vec![
        (source, Vec3::ZERO, Team::USA, true),
        (ObjectId(2), pos, Team::GLA, true),
    ];
    let plans = reg.plan_due_orbit_ticks(90, &objects, &objects);
    assert_eq!(plans.len(), 1);
    for hit in &plans[0].hits {
        assert!(
            (hit.damage - SPECTRE_GATTLING_DAMAGE).abs() > 0.01,
            "gattling must not acquire a target under the ship"
        );
        assert!(
            (hit.damage - (SPECTRE_ORBIT_DAMAGE_PER_TICK + SPECTRE_GATTLING_DAMAGE)).abs() > 0.01,
            "gattling must not stack onto howitzer under the ship"
        );
    }
}

#[test]
fn spectre_gattling_fail_closes_without_gunship_position() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let source = ObjectId(1);
    let pos = Vec3::new(100.0, 0.0, 100.0);
    let _ = reg.spawn_orbit_field(source, Team::USA, pos, 90, 1);
    reg.orbit_fields_mut()[0].gunship_position = None;
    let objects = vec![
        (source, Vec3::ZERO, Team::USA, true),
        (ObjectId(2), pos, Team::GLA, true),
    ];
    let plans = reg.plan_due_orbit_ticks(90, &objects, &objects);
    assert_eq!(plans.len(), 1);
    for hit in &plans[0].hits {
        assert!(
            (hit.damage - SPECTRE_GATTLING_DAMAGE).abs() > 0.01,
            "missing ship position must fail-close acquire"
        );
    }
}

#[test]
fn a10_exact_delivery_credit_does_not_select_oldest_queued_strike() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let older = reg.queue(
        HostSuperweaponKind::A10Strike,
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        0,
    );
    let newer = reg.queue(
        HostSuperweaponKind::A10Strike,
        ObjectId(2),
        Team::USA,
        Vec3::X,
        0,
    );
    assert!(reg.credit_live_a10_delivery_impact(newer, 12.0, 1, 0, false, Vec3::X));
    assert_eq!(reg.get(older).unwrap().result.multi_strike_applied, 0);
    assert_eq!(reg.get(newer).unwrap().result.multi_strike_applied, 1);
    // The older strike remains untouched because credit names the newer ID;
    // zero-damage admitted A10 shots are still real events and must be allowed.
}

#[test]
fn a10_without_live_delivery_never_creates_registry_circle_damage() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::A10Strike,
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        0,
    );
    let plans = reg.plan_due_impacts(60, &[(ObjectId(2), Vec3::ZERO, Team::GLA, true)]);
    assert_eq!(plans.len(), 1);
    assert!(plans[0].hits.is_empty());
    assert_eq!(reg.get(id).unwrap().phase, HostStrikePhase::Queued);
}

#[test]
fn a10_empty_delivery_cancels_without_impact_but_prior_effect_completes() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let empty = reg.queue(
        HostSuperweaponKind::A10Strike,
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        0,
    );
    let effected = reg.queue(
        HostSuperweaponKind::A10Strike,
        ObjectId(2),
        Team::USA,
        Vec3::ZERO,
        0,
    );
    assert!(reg.finish_live_a10_delivery_without_more_effects(empty));
    assert_eq!(reg.get(empty).unwrap().phase, HostStrikePhase::Cancelled);
    assert_eq!(reg.get(empty).unwrap().result.multi_strike_applied, 0);
    assert!(reg.credit_live_a10_delivery_impact(effected, 0.0, 0, 0, false, Vec3::ZERO));
    assert_eq!(reg.get(effected).unwrap().result.multi_strike_applied, 1);
    assert!(reg.finish_live_a10_delivery_without_more_effects(effected));
    assert_eq!(reg.get(effected).unwrap().phase, HostStrikePhase::Completed);
    assert_eq!(reg.get(effected).unwrap().result.multi_strike_applied, 1);
}

#[test]
fn restore_from_snapshot_keeps_pending_impact_frame() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::DaisyCutter,
        ObjectId(9),
        Team::USA,
        Vec3::new(1.0, 0.0, 2.0),
        10,
    );
    let snap = reg.strikes_snapshot();
    let next = reg.next_id();

    let mut loaded = HostSpecialPowerStrikeRegistry::new();
    loaded.restore_from_snapshot(next, snap);
    assert_eq!(loaded.pending_count(), 1);
    let s = loaded.get(id).expect("restored strike");
    assert_eq!(s.impact_frame, 100);
    assert_eq!(s.phase, HostStrikePhase::Queued);
    assert_eq!(loaded.next_id(), next);
}

#[test]
fn scud_storm_multi_missile_scatter_and_poison() {
    // ClipSize 9 + ScatterTarget + primary/secondary + LargePoisonField.
    assert_eq!(SCUD_STORM_MISSILE_COUNT, 9);
    assert!((SCUD_STORM_SCATTER_SCALAR - 120.0).abs() < 0.1);
    assert!((SCUD_STORM_PRIMARY_DAMAGE - 500.0).abs() < 0.1);
    assert!((SCUD_STORM_PRIMARY_RADIUS - 50.0).abs() < 0.1);
    assert!((SCUD_STORM_SECONDARY_DAMAGE - 150.0).abs() < 0.1);
    assert!((SCUD_STORM_SECONDARY_RADIUS - 200.0).abs() < 0.1);
    assert_eq!(SCUD_STORM_PRE_ATTACK_FRAMES, 90);
    assert!((SCUD_STORM_POISON_DAMAGE_PER_TICK - 15.0).abs() < 0.1);
    assert!((SCUD_STORM_POISON_RADIUS - 140.0).abs() < 0.1);
    assert_eq!(SCUD_STORM_POISON_DURATION_FRAMES, 1350);

    let kind = HostSuperweaponKind::ScudStorm;
    assert!(kind.is_scud_multi_strike());
    assert!(kind.is_multi_strike());
    assert!(kind.spawns_toxin_field());
    assert!(kind.spawns_scud_poison_field());
    assert!(!HostSuperweaponKind::AnthraxBomb.spawns_scud_poison_field());
    assert_eq!(kind.impact_delay_frames(), SCUD_STORM_PRE_ATTACK_FRAMES);
    assert!((kind.max_damage() - SCUD_STORM_PRIMARY_DAMAGE).abs() < 0.1);

    // Primary/secondary step.
    assert!(
        (HostSpecialPowerStrikeRegistry::damage_at_distance(kind, 0.0) - SCUD_STORM_PRIMARY_DAMAGE)
            .abs()
            < 0.1
    );
    assert!(
        (HostSpecialPowerStrikeRegistry::damage_at_distance(kind, 50.0)
            - SCUD_STORM_PRIMARY_DAMAGE)
            .abs()
            < 0.1
    );
    assert!(
        (HostSpecialPowerStrikeRegistry::damage_at_distance(kind, 51.0)
            - SCUD_STORM_SECONDARY_DAMAGE)
            .abs()
            < 0.1
    );
    assert!(
        (HostSpecialPowerStrikeRegistry::damage_at_distance(kind, 200.0)
            - SCUD_STORM_SECONDARY_DAMAGE)
            .abs()
            < 0.1
    );
    assert!(HostSpecialPowerStrikeRegistry::damage_at_distance(kind, 201.0).abs() < 0.1);

    let target = Vec3::new(100.0, 0.0, 50.0);
    let points = scud_storm_points(target);
    assert_eq!(points.len(), SCUD_STORM_MISSILE_COUNT as usize);
    // First scatter entry (0, 0.133) * 120 → offset z ≈ 15.96
    assert!((points[0].x - 100.0).abs() < 0.1);
    assert!((points[0].z - (50.0 + 0.133 * 120.0)).abs() < 0.1);
    // Fifth entry (0.767, 0) * 120
    assert!((points[4].x - (100.0 + 0.767 * 120.0)).abs() < 0.1);
    assert!((points[4].z - 50.0).abs() < 0.1);

    // Stagger residual: first at PreAttack; later missiles draw from logic RNG.
    let scud_rng = game_engine::common::random_value::SessionRandom::default();
    assert_eq!(
        scud_missile_impact_frame(0, 0, &scud_rng),
        SCUD_STORM_PRE_ATTACK_FRAMES
    );
    let m1 = scud_missile_impact_frame(0, 1, &scud_rng);
    let m8 = scud_missile_impact_frame(0, 8, &scud_rng);
    assert!(m1 > SCUD_STORM_PRE_ATTACK_FRAMES);
    assert!(m8 > m1);
    let last = multi_strike_last_impact_frame(kind, 0, ArtilleryBarrageScienceTier::Level1);
    assert!(last >= m8);
    assert_eq!(
        last,
        SCUD_STORM_PRE_ATTACK_FRAMES
            + (SCUD_STORM_MISSILE_COUNT - 1) * SCUD_STORM_DELAY_BETWEEN_MAX_FRAMES
    );

    // Multi-wave impact + LargePoisonField on complete.
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(kind, ObjectId(1), Team::GLA, target, 0);
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::GLA, true),
        // Near first scatter epicenter (primary).
        (
            ObjectId(2),
            Vec3::new(points[0].x, 0.0, points[0].z),
            Team::USA,
            true,
        ),
        // Ally at same epicenter (ALLIES residual).
        (
            ObjectId(3),
            Vec3::new(points[0].x, 0.0, points[0].z),
            Team::GLA,
            true,
        ),
    ];

    // Before first missile: nothing.
    assert!(
        reg.plan_due_impacts(SCUD_STORM_PRE_ATTACK_FRAMES - 1, &objects)
            .is_empty()
    );

    // First missile wave.
    let plans = reg.plan_due_impacts(SCUD_STORM_PRE_ATTACK_FRAMES, &objects);
    assert_eq!(plans.len(), 1);
    assert!(!plans[0].is_final_wave);
    assert!(plans[0].wave_shell_count >= 1);
    assert!(
        plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(2)
                && (h.damage - SCUD_STORM_PRIMARY_DAMAGE).abs() < 0.1)
    );
    assert!(plans[0].hits.iter().any(|h| h.target_id == ObjectId(3)));
    assert!(reg.commit_plan_deliveries(&plans[0]));
    reg.record_impact_wave(
        id,
        SCUD_STORM_PRIMARY_DAMAGE * 2.0,
        2,
        0,
        plans[0].wave_shell_count,
        false,
        &plans[0].epicenters,
    );
    assert!(
        !reg.toxin_fields().is_empty(),
        "first Scud missile wave must spawn LargePoisonField residual"
    );
    let poison_after_first = reg.toxin_fields().len();

    // Jump to last missile: complete + more poison.
    let last_plans = reg.plan_due_impacts(last, &objects);
    assert!(last_plans.last().unwrap().is_final_wave);
    for plan in &last_plans {
        assert!(reg.commit_plan_deliveries(plan));
        reg.record_impact_wave(id, 100.0, 1, 0, plan.wave_shell_count, plan.is_final_wave, &plan.epicenters);
    }
    assert!(!reg.completed_of_kind(kind).is_empty());
    assert!(!reg.toxin_fields().is_empty());
    assert!(
        reg.toxin_fields().len() > poison_after_first,
        "later Scud missiles must spawn additional LargePoisonField residual"
    );
    let field = &reg.toxin_fields()[0];
    assert!((field.damage_per_tick - SCUD_STORM_POISON_DAMAGE_PER_TICK).abs() < 0.1);
    assert!((field.radius - SCUD_STORM_POISON_RADIUS).abs() < 0.1);
    assert_eq!(
        field.tick_interval_frames,
        SCUD_STORM_POISON_TICK_INTERVAL_FRAMES
    );
    assert_eq!(
        field.expires_frame,
        field.spawn_frame + SCUD_STORM_POISON_DURATION_FRAMES
    );

    // Poison tick uses LargePoison residual damage (one plan per field).
    let tox_objects: Vec<_> = objects
        .iter()
        .copied()
        .map(|(id, pos, team, alive)| (id, pos, team, alive, false))
        .collect();
    let tox = reg.plan_due_toxin_ticks(field.spawn_frame, &tox_objects);
    assert!(!tox.is_empty());
    assert!(tox.iter().any(|plan| {
        plan.hits.iter().any(|h| {
            h.target_id == ObjectId(2)
                && (h.damage - SCUD_STORM_POISON_DAMAGE_PER_TICK).abs() < 0.01
        })
    }));
    // ClipSize-9 per-missile residual can spawn up to 9 fields.
    assert!(reg.toxin_fields().len() <= SCUD_STORM_MISSILE_COUNT as usize);
    assert!(reg.toxin_fields_spawned_total() >= 2);
}
