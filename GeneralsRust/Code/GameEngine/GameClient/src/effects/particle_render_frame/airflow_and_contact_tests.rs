//! Tests for rotor wash, wind advection, thermal lift, and surface contacts.

use super::*;

#[test]
fn rotor_dust_tracks_clearance_material_shoreline_and_paused_time() {
    use crate::terrain::scorch_mesh::ImpactSurface::{Concrete, Sand, Stone, Snow};
    let exposed = |tick, altitude, material, shore: f32, roof: f32| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let mut wakes = [[0.; 4]; 4];
        wakes[0] = [0., altitude, 0., 40.];
        wakes[1] = [0., 13., 0., -16.];
        let mut map = crate::terrain::terrain_visual::TerrainVisualImpl::new();
        map.set_surface_detail(true, false);
        for frame in [tick - 12, tick - 6, tick] {
            map.admit_surface_wakes(wakes.map(|w| [w, w]), frame);
        }
        frame.lift_surface_particles(None, &map.surface_airflow(glam::Vec2::ZERO),
            |from, to| !(from.z > roof && to.z < roof),
            |p| {
                assert_eq!(p.z, altitude);
                (p.x < shore).then_some((10., RotorSurface::Ground(material)))
            });
        frame.batches
    };
    assert!(exposed(60, 25., Sand, 100., 18.).is_empty());
    let render = |tick, altitude, material, shore| exposed(tick, altitude, material, shore, f32::INFINITY);
    let low = render(60, 25., Sand, 100.);
    assert_eq!(low, render(60, 25., Sand, 100.));
    assert_ne!(low, render(61, 25., Sand, 100.));
    assert_eq!(low[0].vertices.len(), 18);
    assert!(render(60, 25., Stone, 100.).is_empty());
    assert!(render(60, 25., Concrete, 100.).is_empty());
    assert!(render(60, 25., Sand, -100.).is_empty());
    assert!(render(60, 150., Sand, 100.).is_empty());
    let high = render(60, 95., Sand, 100.);
    let snow = render(60, 25., Snow, 100.);
    assert!(low[0].vertices[0].alpha > high[0].vertices[0].alpha);
    assert!(snow[0].vertices[0].color[2] > low[0].vertices[0].color[2]);
    let coast = render(60, 25., Sand, 0.);
    assert!(coast[0].vertices.iter().all(|v| v.position[0] < 0. && v.position[2] >= 10.));
}

#[test]
fn rotor_disc_straddling_water_and_sand_keeps_the_same_budget() {
    use crate::terrain::{scorch_mesh::ImpactSurface::Sand, terrain_visual::TerrainVisualImpl};
    let mut map = TerrainVisualImpl::new();
    map.set_surface_detail(true, false);
    let rotor = [0., 25., 0., 40.];
    for tick in [48, 54, 60] {
        map.admit_surface_wakes([[rotor, rotor]], tick);
    }
    let render = |shelter: bool| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let mut mirror = frame.clone();
        frame.lift_surface_particles(Some(&mut mirror), &map.surface_airflow(glam::Vec2::ZERO),
            |_, to| !shelter || to.x < 0., |p| {
                Some(if p.x < 0. { (10., RotorSurface::Ground(Sand)) }
                     else { (11., RotorSurface::Water) })
            });
        assert_eq!(frame.batches, mirror.batches);
        frame.batches.remove(0).vertices
    };
    let mixed = render(false);
    assert_eq!(mixed.len(), 18);
    let (mist, sand): (Vec<&ParticleVertex>, Vec<&ParticleVertex>) = mixed.iter().partition(|p| p.color[2] > p.color[0]);
    assert!(!mist.is_empty() && !sand.is_empty());
    assert!(mist.iter().any(|p| p.alpha > 0.05));
    assert!(mist.iter().all(|p| p.position[2] >= 11. && p.size[1] < p.size[0] * 0.4));
    assert_eq!(render(true), sand.into_iter().cloned().collect::<Vec<_>>());
}

#[test]
fn rotor_dust_loses_momentum_at_a_bank_instead_of_crossing_or_climbing_it() {
    use crate::terrain::{scorch_mesh::ImpactSurface::Sand, terrain_visual::TerrainVisualImpl};
    let mut map = TerrainVisualImpl::new();
    map.set_surface_detail(true, false);
    let rotor = [0., 25., 0., 40.];
    map.admit_surface_wakes([[rotor, rotor]], 60);
    map.admit_surface_wakes([[rotor, rotor]], 72);
    let render = |bank: Option<f32>, wall: f32| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let mut mirror = frame.clone();
        frame.lift_surface_particles(Some(&mut mirror), &map.surface_airflow(glam::Vec2::ZERO),
            |_, to| to.x.hypot(to.y) < wall, |p| {
            assert_eq!(p.z, rotor[1]);
            let distance = p.x.hypot(p.y);
            let height = if (20.0..30.0).contains(&distance) { bank? } else { 0. };
            Some((height, RotorSurface::Ground(Sand)))
        });
        assert_eq!(frame.batches, mirror.batches);
        assert_eq!(frame.particles_rendered, mirror.particles_rendered);
        frame.batches.remove(0).vertices
    };
    let flat = render(Some(0.), f32::INFINITY);
    let blocked = render(Some(0.), 17.);
    assert!(blocked.iter().all(|v| v.position[0].hypot(v.position[1]) < 17.));
    assert!(flat.iter().any(|v| v.position[0].hypot(v.position[1]) > 30.));
    for bank in [None, Some(45.), Some(-45.)] {
        let stopped = render(bank, f32::INFINITY);
        assert_eq!(flat.len(), stopped.len());
        for (before, after) in flat.iter().zip(stopped) {
            assert!(after.position[0].hypot(after.position[1]) < 20.);
            assert_eq!(after.position[2], before.position[2]);
            if before.alpha > 0. {
                assert!(after.alpha < before.alpha);
            }
        }
    }
}

#[test]
fn smoke_can_escape_beyond_a_deck_edge_without_moving_the_emitter() {
    let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
    let sample = |x| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let v = &mut frame.batches[0].vertices[0];
        v.position = [x, 5., 21.];
        v.size = [12.; 2];
        frame.shelter_plumes(|from, to| {
            assert!(from.z < 10. && to.z > 21.);
            (from.x < 5.).then_some(crate::effects::particle_manager::DeckHit {
                point: from.with_z(10.), normal: -Vec3::Z,
            })
        });
        frame.batches[0].vertices[0]
    };
    let under = sample(0.);
    assert!(under.position[2] < 10. && under.ceiling_plane[2] < 0.);
    let clear = sample(6.);
    assert_eq!(clear.position[2], 21.);
    assert_eq!(clear.ceiling_plane, [0., 0., 0., 1.]);
    assert_eq!(smoke.particles()[0].position.z, 7.);
}

#[test]
fn hot_ground_lifts_and_lights_smoke_in_still_air_without_crossing_a_deck() {
    use crate::terrain::terrain_visual::SurfaceAirflow;
    let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
    let sample = |heat, ceiling| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let v = &mut frame.batches[0].vertices[0];
        v.position = [0., 5., 6.];
        v.color = [0.2; 4];
        v.size = [38.; 2];
        v.uv_rect[2] = 0.8;
        frame.apply_environment(&SurfaceAirflow::default(), |_, to| to.z < ceiling,
            |_| Some(generals_sim::environment::EnvSample { heat, ..Default::default() }));
        let v = &frame.batches[0].vertices[0];
        (v.position[2], v.color)
    };
    assert_eq!(sample(0., 30.), (6., [0.2; 4]));
    let (height, color) = sample(1., 30.);
    assert!(height > 6. && color[0] > color[1] && color[1] > color[2]);
    assert_eq!(sample(1., 7.).0, 6.);
}

#[test]
fn fire_glow_reaches_airborne_particles_by_their_scattering_surface() {
    use crate::terrain::terrain_visual::SurfaceAirflow;
    let lit = |field: FieldShader, name: &str| {
        let system = impact_sprite_with_artwork(
            name, "EXCloud01.tga", ParticleShaderType::Alpha, false, field,
        );
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&system], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let v = &mut frame.batches[0].vertices[0];
        v.position = [0., 5., 6.];
        v.color = [0.2; 4];
        v.size = [30.; 2];
        v.uv_rect[2] = 0.8;
        frame.apply_environment(&SurfaceAirflow::default(), |_, _| true,
            |_| Some(generals_sim::environment::EnvSample { heat: 1., ..Default::default() }));
        frame.batches[0].vertices[0].color
    };
    // Non-emissive airborne material is lit warm by the fire below, with
    // smoke remaining the strongest because its pale surface scatters
    // the most light.
    let plume = lit(FieldShader::Plume { motion: 1., density: 1. }, "LitSmoke");
    for (label, field) in [
        ("dust front", FieldShader::DustFront),
        ("grit", FieldShader::Grit { motion: 1., density: 1. }),
        ("spray", FieldShader::Spray { motion: 1., density: 1. }),
    ] {
        let c = lit(field, label);
        assert!(
            c[0] > 0.2 && c[0] > c[1] && c[1] > c[2],
            "{label} near fire is lit warm, not left dark: {c:?}"
        );
        assert!(
            c[0] <= plume[0] + 1e-6,
            "{label} scatters no more than pale smoke: {c:?} vs {plume:?}"
        );
    }
    assert!(plume[0] > 0.2, "smoke itself is lit: {plume:?}");
    // Emissive material is its own light source; adding fire light to it
    // would only wash out the burn.
    for (label, field) in [
        ("flame", FieldShader::Flame { motion: 1., density: 1. }),
        ("spark", FieldShader::Spark { motion: 1., density: 1. }),
        ("fireball", FieldShader::Fireball),
    ] {
        assert_eq!(lit(field, label), [0.2; 4], "{label} stays emissive-only");
    }
}

/// One airflow field, every reader: a rotor arriving over a burning hull
/// bends its smoke away, leans its flames less, lifts dust under the
/// disc, is blocked by a building, and leaves still air once it departs.
#[test]
fn a_rotor_over_a_burning_hull_bends_smoke_and_flame_then_settles() {
    use crate::terrain::terrain_visual::TerrainVisualImpl;
    let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
    let flame = impact_sprite_with_artwork(
        "FireSmall", "EXFire01.tga", ParticleShaderType::Additive, false,
        FieldShader::Flame { motion: 1., density: 1. },
    );
    let mut map = TerrainVisualImpl::new();
    map.set_surface_detail(true, false);
    let rotor = [10., 30., 20., 30.];
    map.admit_surface_wakes([[rotor, rotor]], 6);
    let wind = glam::Vec2::ZERO;
    // A wall across x = 15 shelters anything whose path to the rotor crosses it.
    let walled = |from: glam::Vec3, to: glam::Vec3| (from.x - 15.).signum() == (to.x - 15.).signum();
    let shift = |system: &ParticleSystem, air: &crate::terrain::terrain_visual::SurfaceAirflow,
                 at: [f32; 3], clear: &dyn Fn(glam::Vec3, glam::Vec3) -> bool| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[system], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let v = &mut frame.batches[0].vertices[0];
        v.position = at;
        v.size = [20.; 2];
        v.uv_rect[2] = 0.8;
        frame.apply_airflow(air, |a, b| clear(a, b));
        let p = frame.batches[0].vertices[0].position;
        glam::Vec3::from(p) - glam::Vec3::from(at)
    };
    let open = |_: glam::Vec3, _: glam::Vec3| true;
    let air = map.surface_airflow(wind);
    let fire = [22., 20., 4.];
    let smoke_shift = shift(&smoke, &air, fire, &open);
    let flame_shift = shift(&flame, &air, fire, &open);
    assert!(smoke_shift.x > 0., "smoke is pushed out from under the disc: {smoke_shift:?}");
    assert!(smoke_shift.z < 0., "and pressed down by the wash");
    assert!(flame_shift.x > 0. && flame_shift.x < smoke_shift.x, "flames lean, smoke bends more");
    assert!(air.dust_sources().next().is_some(), "dust rises under the rotor");
    // The same field, read past a building: sheltered smoke holds still.
    let sheltered = shift(&smoke, &air, fire, &walled);
    assert!(sheltered.x.abs() < 0.25 * smoke_shift.x, "{sheltered:?}");
    // After the aircraft leaves, the remembered wash decays to still air.
    map.admit_surface_wakes([], 12);
    let echo = shift(&smoke, &map.surface_airflow(wind), fire, &open);
    assert!(echo.x > 0. && echo.x < smoke_shift.x, "residual wash fades: {echo:?}");
    map.admit_surface_wakes([], 60);
    let calm = map.surface_airflow(wind);
    assert_eq!(shift(&smoke, &calm, fire, &open), glam::Vec3::ZERO, "settled");
    assert_eq!(shift(&flame, &calm, fire, &open), glam::Vec3::ZERO);
}

#[test]
fn wind_checks_intervening_banks_and_carries_rising_smoke_over_them() {
    let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
    let mut air = crate::terrain::terrain_visual::SurfaceAirflow::default();
    air.wind = glam::Vec2::X;
    let sample = |height, age| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let v = &mut frame.batches[0].vertices[0];
        v.position = [0., 5., height];
        v.size = [38.; 2];
        v.uv_rect[2] = age;
        frame.apply_airflow(&air, |from, to| {
            assert_eq!(from, glam::Vec3::new(0., 5., height));
            to.z >= 9. || !(12.0..22.0).contains(&to.x)
        });
        frame.batches[0].vertices[0].position
    };
    let low = sample(7., 0.9);
    assert!((11.3..12.).contains(&low[0]), "{low:?}");
    assert_eq!(low[1..], [5., 7.]);
    assert_eq!(sample(7., 0.6), low);
    assert_eq!(sample(7., 0.9), low);
    assert!(sample(10., 0.9)[0] > 22.);
}

#[test]
fn passing_wing_carries_cooling_material_but_leaves_flash_and_fragments_in_place() {
    use crate::terrain::terrain_visual::SurfaceAirflow;
    use generals_sim::airflow::WingWake;
    use glam::Vec3;
    let wake = WingWake::new(Vec3::new(35., 15., 5.), Vec3::X * 100., 14.).unwrap();
    let air = SurfaceAirflow::default().with_wings(std::iter::once(wake));
    let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
    let exposed = |field, age, sheltered: bool| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        frame.batches[0].field = field;
        let v = &mut frame.batches[0].vertices[0];
        v.position = [10., 5., 7.];
        v.uv_rect[2] = age;
        frame.apply_airflow(&air, |from, to| {
            if from.z > to.z {
                assert_eq!(from, Vec3::new(35., 5., 15.));
                return !sheltered;
            }
            true
        });
        frame.batches[0].vertices[0].position
    };
    let cooling = FieldShader::Combustion { motion: 1., density: 1. };
    assert_eq!(exposed(cooling, 0.7, true), [10., 5., 7.]);
    let sample = |field, age| exposed(field, age, false);
    assert_eq!(sample(cooling, 0.), [10., 5., 7.]);
    assert!(sample(cooling, 0.7)[0] > 10.);
    for fixed in [FieldShader::Burst { motion: 1., density: 1. },
                  FieldShader::Fragment { motion: 1., density: 1. }, FieldShader::Classic] {
        assert_eq!(sample(fixed, 0.7), [10., 5., 7.]);
    }
}

#[test]
fn airflow_uses_height_and_radius_and_keeps_fresh_smoke_anchored() {
    let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
    let sample = |age, altitude, x| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let v = &mut frame.batches[0].vertices[0];
        v.position = [10., 5., 7.];
        v.uv_rect[2] = age;
        let mut wakes = [[0.; 4]; 4];
        wakes[0] = [x, altitude, 5., 30.];
        frame.apply_airflow(&crate::terrain::terrain_visual::SurfaceAirflow::test_sources(wakes), |_, _| true);
        frame.batches[0].vertices[0].position
    };
    let origin = [10., 5., 7.];
    assert_eq!(sample(0., 37., 0.), origin);
    assert_eq!(sample(0.7, 6., 0.), origin);
    assert_eq!(sample(0.7, 37., 80.), origin);
    let moved = sample(0.7, 37., 0.);
    assert!(moved[0] > origin[0]);
    assert_eq!(moved[1], origin[1]);
    assert!(moved[2] < origin[2]);
    assert_eq!(sample(0.7, 37., 0.), moved);
}

#[test]
fn rotor_center_disperses_smoke_even_without_lateral_flow() {
    let mut smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
    smoke.particles_mut()[0].alpha = 1.;
    let sample = |radius, floor| {
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("RNG"),
        );
        let mut sources = [[0.; 4]; 4];
        sources[0] = [3., 28., 5., radius];
        let air = crate::terrain::terrain_visual::SurfaceAirflow::test_sources(sources);
        frame.apply_airflow(&air, |_, to| to.z >= floor);
        frame.batches[0].vertices[0]
    };
    let quiet = sample(0., 0.);
    assert_eq!(quiet, sample(-50., 0.));
    let mixed = sample(50., 0.);
    assert!(mixed.position[2] < 7. && mixed.alpha < quiet.alpha);
    assert!(mixed.size[0] > quiet.size[0] && mixed.size[1] < quiet.size[1]);
    assert_eq!(sample(50., 7.).position, quiet.position);
}

#[test]
fn spray_meets_the_exposed_surface_after_airflow_while_grains_sink() {
    use crate::effects::particle_manager::ParticleSurface;
    use crate::terrain::terrain_visual::SurfaceAirflow;
    let spray = impact_sprite("AmphibMistSide", "EXWater05.tga", ParticleShaderType::Alpha, false);
    let mut grit = impact_sprite("MortarDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
    grit.particles_mut()[0].position.z = 4.;
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&spray, &grit], &ParticleUniforms { source_z_up: 1, ..Default::default() },
        false, &mut |_, _| panic!("unexpected RNG"),
    );
    let batch = &mut frame.batches[0];
    batch.field = FieldShader::Spray { motion: 1., density: 1. };
    let mut above = batch.vertices[0];
    above.position[2] = 13.;
    batch.vertices.push(above);
    let mut sources = [[0.; 4]; 4];
    sources[0] = [0., 7., 5., -24.];
    frame.apply_impact_contacts(|_| (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(6.)));
    frame.apply_airflow(&SurfaceAirflow::test_sources(sources), |_, _| true);
    let sample = |p: Vec3| {
        if p.z >= 6. {
            assert!(p.x > 3. && p.y == 5., "expected drift before contact: {p:?}");
        }
        let deck = p.z >= 12.;
        ParticleSurface {
            height: if deck { 12. } else { 1. },
            normal: if deck { Vec3::Z } else { Vec3::new(-0.6, 0., 0.8) },
            water: Some(6.),
        }
    };
    frame.soften_surface_contacts(sample);
    for v in &frame.batches[0].vertices {
        assert_eq!(v.contact_plane[0], 0.);
        assert!((v.contact_plane[3] - 1. / 2.4).abs() < 1e-5);
    }
    let submerged = frame.batches[1].vertices[0].contact_plane;
    assert!(submerged[0] < 0. && submerged[3] > 1.);
    assert_eq!(spray.particles()[0].position, Vec3::new(3., 5., 7.));
}

#[test]
fn ground_clearance_follows_the_slope_and_skips_decals_and_custom_glows() {
    use ParticleShaderType::{Additive, Alpha};
    let dust = impact_sprite("MortarDust", "EXSmokePuff.tga", Alpha, false);
    let ground = impact_sprite("Ground", "Mark.tga", Alpha, true);
    let glow = impact_sprite("Glow", "Light.tga", Additive, false);
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&dust, &ground, &glow],
        &ParticleUniforms { source_z_up: 1, ..Default::default() },
        false, &mut |_, _| panic!("unexpected RNG"),
    );
    let original = frame.batches.clone();
    let mut samples = 0;
    frame.soften_ground_contacts(|x, y| {
        samples += 1;
        assert_eq!((x, y), (3., 5.));
        (5.5, [-0.6, 0., 0.8])
    });
    assert_eq!(samples, 1);
    assert_eq!(frame.batches.len(), 3);
    assert_eq!(frame.batches[1..], original[1..]);
    // Size 10 gives a 2.4-unit fade. From 1.5 units above this slope
    // the center has half clearance and an offset of +2 in X touches it.
    let [x, y, z, center] = frame.batches[0].vertices[0].contact_plane;
    assert!((center - 0.5).abs() < 1e-5);
    assert!((center + x * 2.).abs() < 1e-5);
    assert_eq!(y, 0.);
    assert!((z - 1. / 3.).abs() < 1e-5);
    frame.uniforms.source_z_up = 0;
    frame.soften_ground_contacts(|_, _| panic!("unconverted scene space"));
}

#[test]
fn collapse_fade_scales_with_expanding_clouds() {
    let dust = impact_sprite("StructureCollapseFinalShockwave", "EXCloud01.tga",
        ParticleShaderType::Alpha, false);
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&dust], &ParticleUniforms { source_z_up: 1, ..Default::default() },
        false, &mut |_, _| panic!("unexpected RNG"),
    );
    frame.batches[0].vertices[0].size = [125.; 2];
    frame.soften_ground_contacts(|_, _| (0., [0., 0., 1.]));
    let v = frame.batches[0].vertices[0];
    assert!((v.contact_plane[3] - 7. / 30.).abs() < 1e-5);
    assert_eq!(v.position, [3., 5., 7.]);
}

#[test]
fn impact_contacts_preserve_the_simulated_center_and_skip_classic_bursts() {
    let burst = impact_sprite(
        "BuggyMissileExplosion", "EXexplo03.tga", ParticleShaderType::Additive, false,
    );
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&burst], &ParticleUniforms { source_z_up: 1, ..Default::default() },
        false, &mut |_, _| panic!("unexpected RNG"),
    );
    let mut original = frame.clone();
    original.apply_sprite_preferences(true, false);
    original.soften_ground_contacts(|_, _| panic!("Classic should skip impact sampling"));
    frame.soften_ground_contacts(|_, _| (7., [0., 0., 1.]));
    let v = &frame.batches[0].vertices[0];
    assert_eq!(v.position, [3., 5., 7.]);
    assert_eq!(v.contact_plane[3], 0.);
    assert!((v.contact_plane[2] * 2.4 - 1.).abs() < 1e-5);
}

