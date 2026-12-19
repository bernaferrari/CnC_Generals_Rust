use super::*;

fn make_field() -> UnifiedWorldField {
    UnifiedWorldField::new(Vec2::ZERO, 256., 256.)
}

#[test]
fn surface_material_props_derive_from_material_table() {
    for m in Material::ALL {
        let p = SurfaceMaterialProps::from_material(m);
        let base = m.props();
        assert_eq!(p.friction, base.friction);
        assert_eq!(p.hardness, base.hardness);
        assert_eq!(p.density, base.density);
        assert_eq!(p.flammability, base.flammability);
        assert_eq!(p.porosity, base.porosity);
        assert_eq!(p.dust_yield, base.dust_yield);
        assert_eq!(
            p.snow_depth_factor,
            if m == Material::Snow { 1. } else { 0. }
        );
    }
}

#[test]
fn three_overlapping_blasts_superpose_smoothly_without_clipping_spikes() {
    let center = Vec3::new(128., 0., 128.);
    let single_blast = WorldImpulse::BlastWave {
        pos: center,
        radius: 64.,
        peak_pressure: 1.5,
        heat: 1.2,
        ejecta: 0.7,
    };
    let mut one = make_field();
    one.publish(single_blast);
    let s1 = one.sample(Vec2::new(128., 128.));

    let mut three = make_field();
    for offset in [Vec3::ZERO, Vec3::new(8., 0., 0.), Vec3::new(-6., 0., 6.)] {
        three.publish(WorldImpulse::BlastWave {
            pos: center + offset,
            radius: 64.,
            peak_pressure: 1.5,
            heat: 1.2,
            ejecta: 0.7,
        });
    }
    let s3 = three.sample(Vec2::new(128., 128.));

    assert!(s3.pressure > s1.pressure && s3.pressure < PRESSURE_CAP);
    assert!(s3.heat > s1.heat && s3.heat < HEAT_CAP);
    assert!(s3.disturbance > s1.disturbance && s3.disturbance < DISTURBANCE_CAP);
    assert!(s3.scorch > s1.scorch && s3.scorch < SCORCH_CAP);
    assert!(
        s3.pressure < s1.pressure * 3.,
        "soft saturation should compress peaks"
    );
}

#[test]
fn overlapping_blasts_are_order_independent() {
    let blasts = [
        WorldImpulse::BlastWave {
            pos: Vec3::new(112., 0., 120.),
            radius: 60.,
            peak_pressure: 1.4,
            heat: 0.9,
            ejecta: 0.5,
        },
        WorldImpulse::BlastWave {
            pos: Vec3::new(132., 0., 124.),
            radius: 72.,
            peak_pressure: 1.8,
            heat: 1.1,
            ejecta: 0.8,
        },
        WorldImpulse::BlastWave {
            pos: Vec3::new(120., 4., 140.),
            radius: 56.,
            peak_pressure: 1.1,
            heat: 0.7,
            ejecta: 0.6,
        },
    ];
    let perms = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let probe = Vec2::new(124., 128.);
    let mut baseline: Option<FieldSample> = None;
    for perm in perms {
        let mut field = make_field();
        for idx in perm {
            field.publish(blasts[idx]);
        }
        let sample = field.sample(probe);
        if let Some(ref base) = baseline {
            assert!(sample.wind.abs_diff_eq(base.wind, 1.0e-5));
            assert!((sample.heat - base.heat).abs() < 1.0e-5);
            assert!((sample.pressure - base.pressure).abs() < 1.0e-5);
            assert!((sample.disturbance - base.disturbance).abs() < 1.0e-5);
            assert!((sample.scorch - base.scorch).abs() < 1.0e-5);
            assert!(sample.foliage_bend.abs_diff_eq(base.foliage_bend, 1.0e-5));
        } else {
            baseline = Some(sample);
        }
    }
}

#[test]
fn rotor_downwash_bends_grass_and_pushes_wind_with_radial_symmetry() {
    let mut field = make_field();
    let center = Vec3::new(128., 12., 128.);
    field.publish(WorldImpulse::RotorDownwash {
        pos: center,
        radius: 64.,
        thrust: 1.2,
        yaw_swirl: 0.,
    });
    let east = field.sample(Vec2::new(152., 128.));
    let west = field.sample(Vec2::new(104., 128.));
    let north = field.sample(Vec2::new(128., 152.));
    let south = field.sample(Vec2::new(128., 104.));

    assert!(east.wind.x > 0. && east.foliage_bend.x > 0.);
    assert!(east.wind.abs_diff_eq(-west.wind, 1.0e-5));
    assert!(north.wind.abs_diff_eq(-south.wind, 1.0e-5));
    assert!(east.foliage_bend.abs_diff_eq(-west.foliage_bend, 1.0e-5));
    assert!((east.wind.length() - north.wind.length()).abs() < 1.0e-4);
    assert!((east.pressure - west.pressure).abs() < 1.0e-5);

    let mut swirling = make_field();
    swirling.publish(WorldImpulse::RotorDownwash {
        pos: center,
        radius: 64.,
        thrust: 1.2,
        yaw_swirl: 4.,
    });
    let sw_east = swirling.sample(Vec2::new(152., 128.));
    let sw_west = swirling.sample(Vec2::new(104., 128.));
    assert!(
        sw_east.wind.y > 0.,
        "positive yaw swirl adds tangential flow"
    );
    assert!(sw_east.wind.abs_diff_eq(-sw_west.wind, 1.0e-5));
}

#[test]
fn tank_crossing_compresses_snow_and_disturbs_soft_ground_more_than_concrete() {
    let mut field = make_field();
    field.set_materials(|p| {
        if p.x < 128. {
            Material::Snow
        } else {
            Material::Concrete
        }
    });
    let snow_pt = Vec2::new(72., 120.);
    let road_pt = Vec2::new(200., 120.);
    field.publish(WorldImpulse::VehicleTrack {
        pos: Vec3::new(snow_pt.x, 0., snow_pt.y),
        forward: Vec2::X,
        width: 24.,
        weight: 1.5,
        slip: 0.4,
    });
    field.publish(WorldImpulse::VehicleTrack {
        pos: Vec3::new(road_pt.x, 0., road_pt.y),
        forward: Vec2::X,
        width: 24.,
        weight: 1.5,
        slip: 0.4,
    });

    let snow = field.sample(snow_pt);
    let road = field.sample(road_pt);
    assert!(snow.snow_compression > 0.2);
    assert_eq!(road.snow_compression, 0.);
    assert!(snow.disturbance > road.disturbance);
    assert!(snow.traction(Material::Snow) < road.traction(Material::Concrete));
}

#[test]
fn fire_dries_ground_melts_snow_and_rain_cools_and_suppresses_dust() {
    // Fire drying wet soil.
    let mut soil = make_field();
    let pt = Vec2::new(128., 128.);
    soil.publish(WorldImpulse::Rainfall { intensity: 1. });
    for _ in 0..10 {
        soil.step(1.);
    }
    let wet_moisture = soil.sample(pt).moisture;
    assert!(wet_moisture > 0.4);
    soil.publish(WorldImpulse::Rainfall { intensity: 0. });
    soil.publish(WorldImpulse::FirePlume {
        pos: Vec3::new(pt.x, 0., pt.y),
        radius: 40.,
        heat: 2.0,
        soot: 0.5,
    });
    let mut unheated = soil.clone();
    unheated.heat.fill(0.);
    for _ in 0..10 {
        soil.step(1.);
        unheated.step(1.);
    }
    assert!(soil.sample(pt).moisture < unheated.sample(pt).moisture);

    // Fire melting compressed snow into slush.
    let mut snow = make_field();
    snow.set_materials(|_| Material::Snow);
    snow.publish(WorldImpulse::VehicleTrack {
        pos: Vec3::new(pt.x, 0., pt.y),
        forward: Vec2::X,
        width: 24.,
        weight: 2.0,
        slip: 0.2,
    });
    let comp_before = snow.sample(pt).snow_compression;
    snow.publish(WorldImpulse::FirePlume {
        pos: Vec3::new(pt.x, 0., pt.y),
        radius: 40.,
        heat: 1.8,
        soot: 0.2,
    });
    for _ in 0..5 {
        snow.step(0.5);
    }
    let melted = snow.sample(pt);
    assert!(
        melted.moisture > 0.1,
        "heat turns snow into slush: {melted:?}"
    );
    assert!(melted.snow_compression < comp_before);

    // Rain cools fire and suppresses airborne dust yield.
    let mut dry_fire = make_field();
    dry_fire.set_materials(|_| Material::Sand);
    dry_fire.publish(WorldImpulse::FirePlume {
        pos: Vec3::new(pt.x, 0., pt.y),
        radius: 40.,
        heat: 1.5,
        soot: 0.3,
    });
    let mut rain_fire = dry_fire.clone();
    rain_fire.publish(WorldImpulse::Rainfall { intensity: 1. });
    let dry_dust = dry_fire.sample(pt).dust_yield(Material::Sand);
    for _ in 0..10 {
        dry_fire.step(0.5);
        rain_fire.step(0.5);
    }
    assert!(rain_fire.sample(pt).heat < dry_fire.sample(pt).heat);
    assert!(rain_fire.sample(pt).dust_yield(Material::Sand) < dry_dust);
}

#[test]
fn sparse_active_cells_match_full_grid_and_retire_when_quiet() {
    let mut sparse = make_field();
    sparse.set_materials(|p| {
        if p.x < 40. {
            Material::Water
        } else {
            Material::Sand
        }
    });
    assert_eq!(sparse.active_cell_count(), 0);
    sparse.step(0.5);
    assert_eq!(sparse.active_cell_count(), 0);

    sparse.publish(WorldImpulse::BlastWave {
        pos: Vec3::new(128., 0., 128.),
        radius: 48.,
        peak_pressure: 1.6,
        heat: 1.0,
        ejecta: 0.8,
    });
    sparse.publish(WorldImpulse::ImpactShock {
        pos: Vec3::new(140., 0., 128.),
        velocity: Vec3::new(30., -15., 0.),
        mass: 40.,
        radius: 36.,
    });
    assert!(sparse.active_cell_count() > 0 && sparse.active_cell_count() < sparse.material.len());

    let mut dense = sparse.clone();
    for idx in 0..dense.material.len() {
        dense.schedule(idx);
    }

    for tick in 0..60 {
        let rain = if (15..20).contains(&tick) { 0.8 } else { 0. };
        sparse.publish(WorldImpulse::Rainfall { intensity: rain });
        dense.publish(WorldImpulse::Rainfall { intensity: rain });
        sparse.step(0.1);
        dense.step(0.1);
        assert_eq!(sparse.wind_x, dense.wind_x);
        assert_eq!(sparse.wind_z, dense.wind_z);
        assert_eq!(sparse.heat, dense.heat);
        assert_eq!(sparse.moisture, dense.moisture);
        assert_eq!(sparse.pressure, dense.pressure);
        assert_eq!(sparse.disturbance, dense.disturbance);
        assert_eq!(sparse.scorch, dense.scorch);
        assert_eq!(sparse.snow_compression, dense.snow_compression);
    }

    // Advance long enough for every channel (including scorch) to retire.
    for _ in 0..400 {
        sparse.step(20.);
    }
    assert_eq!(sparse.active_cell_count(), 0);
}

#[test]
fn out_of_bounds_and_non_finite_inputs_are_safe() {
    let mut field = make_field();
    let ambient = Vec2::new(3., -1.);
    field.set_ambient_wind(ambient);
    for bad in [
        Vec2::new(-10., 50.),
        Vec2::new(500., 50.),
        Vec2::new(50., -100.),
        Vec2::new(f32::NAN, 10.),
        Vec2::new(10., f32::INFINITY),
    ] {
        let s = field.sample(bad);
        assert_eq!(s.wind, saturate_vec2(ambient, WIND_CAP));
        assert_eq!(s.heat, 0.);
        assert_eq!(s.pressure, 0.);
        assert_eq!(s.moisture, 0.);
        assert!(s.foliage_bend.is_finite());
    }
    field.publish(WorldImpulse::BlastWave {
        pos: Vec3::splat(f32::NAN),
        radius: 30.,
        peak_pressure: 1.,
        heat: 1.,
        ejecta: 1.,
    });
    field.publish(WorldImpulse::Rainfall {
        intensity: f32::NAN,
    });
    assert_eq!(field.rainfall(), 0.);
    field.step(f32::NAN);
    field.step(-1.);
    assert_eq!(field.active_cell_count(), 0);
}
