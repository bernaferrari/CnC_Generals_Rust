//! Tests for grit deposition, loose sediment, dust cooling, and water impacts.

use super::*;

#[test]
fn airborne_grit_keeps_coverage_until_the_short_expiry_tail() {
    let mut system = impact_sprite("MortarDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
    let mut sample = |left, personality| {
        let p = &mut system.particles_mut()[0];
        p.personality = personality;
        p.lifetime_left = left;
        p.size_rate = 1.;
        p.alpha = 0.4;
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&system], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
        );
        let density = frame.batches[0].vertices[0].uv_rect[3];
        frame.apply_sprite_preferences(true, false);
        let classic = &frame.batches[0].vertices[0];
        assert_eq!(classic.alpha, 0.4);
        assert_eq!(classic.uv_rect[3], 1.);
        density
    };
    assert_eq!(sample(90, 1), 0.9);
    assert_ne!(sample(5, 1), sample(5, 2));
    for seed in 1..=3 {
        assert_eq!(sample(20, seed), 0.9);
        assert!(sample(10, seed) > sample(2, seed));
        assert_eq!(sample(1, seed), 0.);
    }
}

#[test]
fn grit_deposits_only_after_rest_on_a_confirmed_surface() {
    let mut system = impact_sprite("MortarDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
    let sample = |system: &ParticleSystem, height, classic| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[system], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        frame.apply_sprite_preferences(classic, false);
        frame.soften_ground_contacts(|_, _| (height, [-0.6, 0., 0.8]));
        frame.batches[0].vertices[0]
    };
    let p = &mut system.particles_mut()[0];
    p.size_rate = 0.;
    p.size = 0.01;
    assert_eq!(sample(&system, 7., false).billboard, 1., "still moving");
    let p = &mut system.particles_mut()[0];
    p.resting_normal = Some(Vec3::new(-0.6, 0., 0.8));
    assert_eq!(sample(&system, 5., false).billboard, 0., "supported above bare terrain");
    let classic = sample(&system, 7., true);
    assert_eq!((classic.billboard, classic.size), (1., [0.01; 2]));
    let patch = sample(&system, 7., false);
    assert_eq!(patch.billboard, 0.);
    assert_eq!(patch.contact_plane, [-0.6, 0., 0.8, 1.]);
    assert!(patch.size[0] >= 2.2 && patch.uv_rect[3] > 0.3);
    system.particles_mut()[0].lifetime_left = 1;
    let end = sample(&system, 7., false);
    assert_eq!(end.size, patch.size);
    assert_eq!(end.uv_rect[3], 0.);
}

#[test]
fn ground_grit_uses_launch_surface_and_preserves_fire() {
    use crate::terrain::scorch_mesh::ImpactSurface;
    use ParticleShaderType::{Additive, Alpha};
    let grit = impact_sprite("MortarDebris", "EXDrtExp01.tga", Alpha, false);
    let fire = impact_sprite("Explosion", "EXexplo03.tga", Additive, false);
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&grit, &fire], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
    );
    assert_eq!(frame.batches[0].impact, Some(Impact::Grains { origin: Vec3::ZERO, burst_age: Some(25), energy: impact::burst_energy(grit.info()) }));
    let mut beach = frame.clone();
    frame.apply_impact_surfaces(|_, _| ImpactSurface::from_tile("GrassMediumType37a"));
    beach.apply_impact_surfaces(|_, _| ImpactSurface::from_tile("BeachSand"));
    assert!(frame.batches[0].vertices[0].size[0] < beach.batches[0].vertices[0].size[0]);
    assert_eq!(frame.batches[1], beach.batches[1]);
    let mut large = impact_sprite("MortarDebris", "EXDrtExp01.tga", Alpha, false);
    large.particles_mut()[0].size = 70.;
    let mut spray = ParticleRenderFrame::prepare_owned(
        &[&large], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
    );
    spray.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
    let clump = spray.batches[0].vertices[0];
    assert!(clump.size[0] <= 5. && clump.size[1] < clump.size[0]);
    assert_eq!(clump.size, beach.batches[0].vertices[0].size);
    let p = &mut large.particles_mut()[0];
    p.size = 0.01;
    p.resting_normal = Some(Vec3::new(-0.6, 0., 0.8));
    let mut landed = ParticleRenderFrame::prepare_owned(
        &[&large], &ParticleUniforms { source_z_up: 1, ..Default::default() },
        false, &mut |_, _| panic!("RNG"),
    );
    landed.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
    landed.soften_ground_contacts(|_, _| (7., [0., 0., 1.]));
    // A resting clump stops at its contact. The airborne fraction
    // continues to disperse without inheriting the ground decal plane.
    assert!(landed.batches[1].soil_cloud());
    let cloud = landed.batches[1].vertices[0];
    assert!(cloud.position[2] > 7. && cloud.billboard > 0.5 && cloud.alpha > 0.);
    let patch = landed.batches[0].vertices[0];
    assert_eq!(patch.size, clump.size);
    assert_eq!(patch.billboard, 0.);
    assert_eq!(patch.uv_rect, clump.uv_rect);
    assert_eq!(patch.rotation, clump.rotation);
    assert_eq!(clump.position, [3., 5., 7.]);
    assert_eq!(large.particles()[0].size, 0.01);
}

#[test]
fn loose_sediment_follows_live_grains_and_respects_surface_and_preferences() {
    use crate::terrain::scorch_mesh::ImpactSurface::{Concrete, Sand, Snow, Soil, Stone, Turf};
    let draw = |age: u32, surface, water, classic, gentle, count| {
        let mut grit = impact_sprite("MortarDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
        grit.particles_mut()[0].lifetime_left = 100 - age;
        let mut frame = ParticleRenderFrame::prepare_owned(
            &vec![&grit; count], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
        );
        frame.apply_sprite_preferences(classic, gentle);
        frame.apply_impact_contacts(|_| (surface, water));
        let resolved = frame.batches.clone();
        frame.apply_impact_contacts(|_| panic!("already resolved"));
        assert_eq!(frame.batches, resolved);
        assert_eq!(frame.source_particle_count, count);
        frame.batches
    };
    let sand = draw(4, Sand, None, false, false, 1);
    assert_eq!(sand.len(), 2);
    assert!(sand[1].soil_cloud());
    let puff = sand[1].vertices[0];
    assert!(puff.position[0] > 0. && puff.position[0] < 3.);
    assert!(puff.position[1] > 0. && puff.position[1] < 5.);
    let late = draw(25, Sand, None, false, false, 1)[1].vertices[0];
    assert!(late.color[3] == 0. && late.alpha < puff.alpha);
    assert!(late.position[2] > puff.position[2]);
    assert!(late.alpha < puff.alpha * 0.4);
    let salvo = draw(4, Sand, None, false, false, 5)[5].vertices[0];
    assert!(salvo.size[0] > puff.size[0] && salvo.alpha < puff.alpha);
    let settling = draw(34, Sand, None, false, false, 1)[1].vertices[0];
    assert!(settling.alpha > 0. && settling.alpha < late.alpha);
    let fine = draw(55, Sand, None, false, false, 1)[1].vertices[0];
    assert!(fine.alpha > 0. && fine.alpha < settling.alpha && fine.color[3] == 0.);
    let mut air = crate::terrain::terrain_visual::SurfaceAirflow::default();
    air.wind = glam::Vec2::X;
    let drift = |age| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        frame.batches = draw(age, Sand, None, false, false, 1);
        let x = frame.batches[1].vertices[0].position[0];
        frame.apply_airflow(&air, |_, _| true);
        frame.batches[1].vertices[0].position[0] - x
    };
    assert!(drift(65) > drift(55) && drift(55) > 0.);
    assert_eq!(draw(64, Turf, None, false, false, 1).len(), 1);
    assert_eq!(draw(64, Sand, None, false, false, 1).len(), 2);
    assert_eq!(draw(75, Sand, None, false, false, 1).len(), 1);
    assert_eq!(draw(90, Sand, None, false, false, 1).len(), 1);
    let soil_batch = draw(4, Soil, None, false, false, 1);
    let turf_batch = draw(4, Turf, None, false, false, 1);
    let soil = soil_batch[1].vertices[0];
    let turf = turf_batch[1].vertices[0];
    let soil_clump = soil_batch[0].vertices[0];
    let turf_clump = turf_batch[0].vertices[0];
    let snow_batch = draw(4, Snow, None, false, false, 1);
    let snow = snow_batch[1].vertices[0];
    let sand_clump = sand[0].vertices[0];
    let snow_clump = snow_batch[0].vertices[0];
    assert!(puff.alpha > soil.alpha && soil.alpha > turf.alpha);
    assert!(puff.size[0] > soil.size[0] && soil.size[0] > turf.size[0]);
    assert!(
        turf_clump.size[0] > soil_clump.size[0],
        "turf clump {}, soil clump {}", turf_clump.size[0], soil_clump.size[0],
    );
    assert!(snow.color[2] > puff.color[2]);
    assert!(
        snow_clump.size[0] < sand_clump.size[0],
        "snow clump {}, sand clump {}", snow_clump.size[0], sand_clump.size[0],
    );
    let concrete_batch = draw(4, Concrete, None, false, false, 1);
    assert_eq!(concrete_batch.len(), 2);
    let mineral = concrete_batch[1].vertices[0];
    assert!(mineral.alpha < soil.alpha);
    assert!(mineral.size[0] < soil.size[0]);
    assert!(mineral.color[2] > soil.color[2]);
    let concrete_fragment = concrete_batch[0].vertices[0];
    let stone_fragment = draw(4, Stone, None, false, false, 1)[0].vertices[0];
    let aspect = |v: crate::effects::particle_renderer::ParticleVertex| v.size[1] / v.size[0];
    assert!(aspect(concrete_fragment) < aspect(stone_fragment));
    let splash = draw(4, Sand, Some(5.), false, false, 1);
    assert_eq!(splash.len(), 2, "a hot burst in water rings the surface");
    assert_eq!(splash[1].texture_name, "EXShockWav.tga");
    assert_eq!(draw(4, Stone, None, false, false, 1).len(), 1);
    assert_eq!(draw(4, Sand, None, true, false, 1).len(), 1);
    assert_eq!(draw(4, Sand, None, false, true, 1).len(), 1);
}

#[test]
fn dust_cools_by_event_time_even_when_a_new_puff_replaces_the_first() {
    use crate::terrain::scorch_mesh::ImpactSurface::{Concrete, Sand, Snow, Stone};
    let draw = |name, birth, surface, original, gentle| {
        let mut system = impact_sprite(name, "EXSmokePuff.tga", ParticleShaderType::Alpha, false);
        let p = &mut system.particles_mut()[0];
        p.create_timestamp = birth;
        p.lifetime_left = 99;
        p.alpha = 0.4;
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&system], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
        );
        frame.apply_sprite_preferences(original, gentle);
        frame.apply_impact_surfaces(|_, _| surface);
        assert_eq!(frame.source_particle_count, 1);
        frame.batches[0].vertices[0]
    };
    for name in ["MortarDust", "ArtilleryBarrageDust", "StrategyCenterBarrageDust"] {
        let hot = draw(name, 0, Sand, false, false);
        let cold = draw(name, 30, Sand, false, false);
        assert!(hot.color[3] > 0.7 && cold.color[3] == 0.);
        assert!(hot.alpha > cold.alpha);
        assert!(cold.position[2] > hot.position[2], "cooling fines should rise");
        assert_eq!(hot, draw(name, 0, Sand, false, false));
        assert!(draw(name, 0, Sand, false, true).color[3] == 0.);
        assert!(draw(name, 30, Snow, false, false).color[2] > cold.color[2]);
        assert!(draw(name, 30, Stone, false, false).size[0] < cold.size[0]);
        let mineral = draw(name, 30, Concrete, false, false);
        let stone = draw(name, 30, Stone, false, false);
        assert!(mineral.alpha >= stone.alpha);
        assert!(mineral.size[0] > stone.size[0]);
        assert!(mineral.color[2] > stone.color[2]);
        assert_eq!(draw(name, 0, Sand, true, false), draw(name, 30, Stone, true, false));
    }
    assert!(draw("InfantryMortarDust", 0, Sand, false, false).color[3] == 0.);
}

#[test]
fn water_impact_expands_a_ripple_from_the_waterline() {
    let ring_sized = |size: f32, ticks: u32| {
        let mut system = impact_sprite_with_size(
            "MortarDust",
            "EXSmokePuff.tga",
            ParticleShaderType::Alpha,
            false,
            FieldShader::Classic,
            size,
        );
        {
            let particle = &mut system.particles_mut()[0];
            particle.personality = 6;
            particle.create_timestamp = 0;
            particle.lifetime = 100;
            particle.lifetime_left = 100 - ticks;
        }
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&system],
            &ParticleUniforms::default(),
            false,
            &mut |_, _| panic!("unexpected RNG"),
        );
        frame.apply_impact_contacts(|_| {
            (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(10.))
        });
        frame.batches
    };
    let ring_at = |ticks| ring_sized(10., ticks);
    let early_batch = ring_at(4);
    assert_eq!(early_batch.len(), 3);
    let mist = &early_batch[1];
    assert_eq!(mist.shader_type, ParticleShaderType::Alpha);
    assert!(matches!(mist.field, FieldShader::Spray { .. }));
    assert_eq!(mist.texture_name, "EXWater05.tga");
    assert_eq!(mist.vertices.len(), 1);
    assert!(mist.vertices[0].color[3] > 0.);
    let ripple = &early_batch[2];
    let early = ripple.vertices[0];
    assert_eq!(ripple.shader_type, ParticleShaderType::Additive);
    assert!(matches!(ripple.field, FieldShader::Ripple { .. }));
    assert_eq!(ripple.texture_name, "EXShockWav.tga");
    assert_eq!(early.billboard, 0.);
    assert!(early.position[2] > 10. && early.position[2] < 10.2);
    let late = ring_at(20)[2].vertices[0];
    assert!(late.size[0] > early.size[0]);
    assert!(late.alpha < early.alpha);
    assert_eq!(ring_at(16), ring_at(16));
    // Larger authored shells carry the pressure wave farther. Duration
    // scales with reach, so the wave speed stays constant.
    let small_shell = ring_sized(8., 20)[2].vertices[0];
    let large_shell = ring_sized(16., 20)[2].vertices[0];
    assert!(large_shell.size[0] > small_shell.size[0] * 1.1);
    assert!(
        ring_sized(16., 60)
            .iter()
            .any(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
    );
    let expired = ring_at(60);
    assert_eq!(expired.len(), 2);
    assert!(
        !expired
            .iter()
            .any(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
    );
}

#[test]
fn water_impact_detail_is_bounded_by_sprite_preferences() {
    let draw = |original: bool, gentle: bool| {
        let mut system = impact_sprite(
            "MortarDust",
            "EXSmokePuff.tga",
            ParticleShaderType::Alpha,
            false,
        );
        {
            let particle = &mut system.particles_mut()[0];
            particle.create_timestamp = 0;
            particle.lifetime = 100;
            particle.lifetime_left = 94;
            particle.alpha = 0.8;
        }
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&system],
            &ParticleUniforms::default(),
            false,
            &mut |_, _| panic!("unexpected RNG"),
        );
        // Production applies display preferences before resolving impacts.
        frame.apply_sprite_preferences(original, gentle);
        frame.apply_impact_contacts(|_| {
            (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(10.))
        });
        frame.batches
    };
    let enhanced = draw(false, false);
    assert_eq!(enhanced.len(), 3);
    assert!(
        enhanced
            .iter()
            .any(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
    );
    let original = draw(true, false);
    assert_eq!(original.len(), 1);
    assert!(!original.iter().any(|batch| matches!(
        batch.field,
        FieldShader::Spray { .. } | FieldShader::Ripple { .. }
    )));
    let gentle = draw(false, true);
    assert_eq!(gentle.len(), 3);
    let energetic = enhanced
        .iter()
        .find(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
        .unwrap();
    let reduced = gentle
        .iter()
        .find(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
        .unwrap();
    assert!(reduced.vertices[0].alpha < energetic.vertices[0].alpha);
    assert!(reduced.vertices[0].size[0] < energetic.vertices[0].size[0]);
}

#[test]
fn water_quenches_grains_and_drives_spray_from_the_waterline() {
    let systems = ["MortarDebris", "MortarDust"].map(|name| impact_sprite(name,
        if name == "MortarDust" { "EXSmokePuff.tga" } else { "EXDrtExp01.tga" },
        ParticleShaderType::Alpha, false));
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&systems[0], &systems[1]], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
    );
    let sample = |_| (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(10.));
    frame.apply_impact_contacts(sample);
    let grain = frame.batches[0].vertices[0];
    assert_eq!(grain.alpha, 0.);
    let spray = frame.batches[1].vertices[0];
    assert!(spray.position[2] >= 10. && spray.color[2] > spray.color[0]);
    let prepared = frame.batches.clone();
    frame.apply_impact_contacts(|_| panic!("second surface pass"));
    assert_eq!(frame.batches, prepared);
}

#[test]
fn beach_impacts_require_matching_retail_names_images_and_blends() {
    use ParticleShaderType::{Additive, Alpha};
    for (name, texture, expected) in [
        ("MortarDust", "EXSmokePuff.tga", FieldShader::Plume { motion: 0.7, density: 0.94 }),
        ("MortarDebris", "EXDrtExp01.tga", FieldShader::Grit { motion: 0.8, density: 0.9 }),
        ("ArtilleryBarrageDebris", "EXDrtExp01.tga", FieldShader::Grit { motion: 0.8, density: 0.9 }),
        ("StrategyCenterBarrageDebris", "EXDrtExp01.tga", FieldShader::Grit { motion: 0.8, density: 0.9 }),
    ] {
        let system = impact_sprite(name, texture, Alpha, false);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&system], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
        );
        assert_eq!(frame.batches[0].field, expected);
        assert!(frame.batches[0].verify_artwork);
        frame.apply_sprite_preferences(true, false);
        assert_eq!(frame.batches[0].field, FieldShader::Classic);
        assert_eq!(frame.batches[0].vertices[0].uv_rect, [0., 0., 1., 1.]);
        for other in [
            impact_sprite("Custom", texture, Alpha, false),
            impact_sprite(name, "Custom.tga", Alpha, false),
            impact_sprite(name, texture, Additive, false),
        ] {
            assert_eq!(sprite_shader(&other), FieldShader::Classic);
        }
    }
}

