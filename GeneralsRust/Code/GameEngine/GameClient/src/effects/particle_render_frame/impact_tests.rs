//! Tests for shader selection, impact bursts, debris materials, and scene accents.

use super::*;
use crate::system::particle_sys::ParticleInfo;

#[test]
fn only_weapon_optics_get_a_compact_motor_and_classic_restores_the_atlas() {
    let render = |priority, original| {
        let mut template = ParticleSystemTemplate::new("Optics".into());
        template.artwork_shader = FieldShader::Glow { motion: 1., density: 1. };
        let info = template.info_mut();
        info.priority = priority;
        info.particle_type_name = "EXLnzFlar2.tga".into();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Additive;
        info.is_ground_aligned = false;
        let mut system = ParticleSystem::new_with_random(
            Arc::new(template), 1, false, &mut |lo, _| lo,
        );
        let mut p = Particle::new(&ParticleInfo::default(), 7, 60);
        p.lifetime = 3;
        p.lifetime_left = 2;
        p.size = 80.;
        system.push_particle(p);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&system], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
        );
        frame.apply_sprite_preferences(original, false);
        frame.batches[0].vertices[0]
    };
    let motor = render(ParticlePriorityType::WeaponTrail, false);
    assert!(motor.uv_rect[0] < 0.);
    assert!(render(ParticlePriorityType::Critical, false).uv_rect[0] >= 0.);
    let classic = render(ParticlePriorityType::WeaponTrail, true);
    assert_eq!(classic.size, [80.; 2]);
    assert_eq!(classic.uv_rect, [0., 0., 1., 1.]);
}

#[test]
fn tank_struck_sparks_keep_their_brief_directional_highlight_and_classic_is_unchanged() {
    let mut system = impact_sprite_with_artwork(
        "TankStruckSparks", "EXSpark02.tga", ParticleShaderType::Additive, false,
        FieldShader::Spark { motion: 1., density: 1. },
    );
    {
        let particle = &mut system.particles_mut()[0];
        particle.lifetime = 5;
        particle.lifetime_left = 3;
        particle.velocity = Vec3::new(2., 0., 1.);
    }
    let uniforms = ParticleUniforms::default();
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&system], &uniforms, false, &mut |_, _| unreachable!(),
    );
    assert!(matches!(frame.batches[0].field, FieldShader::Spark { .. }));
    let uv = frame.batches[0].vertices[0].uv_rect;
    assert!(uv[0] > 0. && uv[1].abs() < 0.001, "spark travel lane: {uv:?}");
    assert!((uv[2] - 0.4).abs() < 0.001, "five-tick highlight age: {uv:?}");
    frame.apply_sprite_preferences(true, false);
    assert_eq!(frame.batches[0].vertices[0].uv_rect, [0., 0., 1., 1.]);
}

#[test]
fn crushed_metal_fragments_stay_cold() {
    use crate::terrain::scorch_mesh::ImpactSurface;
    let mut system = impact_sprite("CarCrushDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
    {
        let particle = &mut system.particles_mut()[0];
        particle.personality = 2;
        particle.create_timestamp = 0;
        particle.lifetime = 25;
        particle.lifetime_left = 20;
        particle.size = 7.5;
        particle.velocity = Vec3::new(1.5, 0.25, 0.0);
        particle.last_position = particle.position - particle.velocity;
    }
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&system], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
    );
    assert!(matches!(frame.batches[0].impact, Some(Impact::Fragment { material: generals_sim::material::Material::Metal, .. })));
    frame.apply_impact_surfaces(|_, _| ImpactSurface::Concrete);
    let vertex = frame.batches[0].vertices[0];
    assert_eq!(vertex.color[3], 1.);
    assert!(vertex.color[2] > vertex.color[0]);
}

#[test]
fn tank_struck_metal_debris_becomes_heated_steel_fragments_and_classic_is_unchanged() {
    use crate::terrain::scorch_mesh::ImpactSurface;
    let mut system = impact_sprite("TankStruckDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
    {
        let particle = &mut system.particles_mut()[0];
        particle.personality = 2;
        particle.create_timestamp = 0;
        particle.lifetime = 15;
        particle.lifetime_left = 10;
        particle.size = 30.;
        particle.velocity = Vec3::new(1.5, 0.25, 0.0);
        particle.last_position = particle.position - particle.velocity;
    }
    let uniforms = ParticleUniforms::default();
    let prepare = |system: &ParticleSystem| ParticleRenderFrame::prepare_owned(
        &[system], &uniforms, false, &mut |_, _| unreachable!(),
    );
    let mut frame = prepare(&system);
    assert!(matches!(frame.batches[0].field, FieldShader::Grit { .. }));
    assert!(matches!(frame.batches[0].impact, Some(Impact::Fragment { material: generals_sim::material::Material::Metal, .. })));
    assert!(frame.batches[0].vertices[0].color[3] > 1.);

    let mut classic = prepare(&system);
    classic.apply_sprite_preferences(true, false);
    let before = classic.batches.clone();
    classic.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
    assert_eq!(classic.batches, before);

    let mut gentle = prepare(&system);
    gentle.apply_sprite_preferences(false, true);
    assert_eq!(gentle.batches[0].vertices[0].color[3], 1.);
    gentle.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
    assert_eq!(gentle.batches[0].vertices[0].color[3], 1.);

    let samples = std::cell::Cell::new(0);
    frame.apply_impact_surfaces(|_, _| {
        samples.set(samples.get() + 1);
        ImpactSurface::Sand
    });
    // One lookup per hot burst: only to find water to ring.
    assert_eq!(samples.get(), 1);
    let v = frame.batches[0].vertices[0];
    assert!((2.4..4.8).contains(&v.size[0]), "metal shard width: {}", v.size[0]);
    assert!(v.size[1] < v.size[0] * 0.7, "metal shard size: {:?}", v.size);
    assert!(v.color[2] > v.color[0], "heat-tempered steel color: {:?}", v.color);
    assert!(v.color[3] > 1., "impact heat should survive cooling resolution");
}

#[test]
fn structure_explosion_debris_becomes_masonry_fragments_and_damage_stays_cool() {
    use crate::terrain::scorch_mesh::ImpactSurface;
    use generals_sim::material::Material;
    let prepare = |system: &ParticleSystem| ParticleRenderFrame::prepare_owned(
        &[system], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
    );
    let hot_particle = |system: &mut ParticleSystem| {
        let particle = &mut system.particles_mut()[0];
        particle.personality = 2;
        particle.create_timestamp = 0;
        particle.lifetime = 15;
        particle.lifetime_left = 10;
        particle.size = 30.;
        particle.velocity = Vec3::new(1.5, 0.25, 0.0);
        particle.last_position = particle.position - particle.velocity;
    };

    // The explosion hurls heated masonry: pale neutral mineral fragments,
    // chunky rather than flaked, never the blue of heat-tempered steel
    // and never the brown of thrown soil.
    let mut system = impact_sprite(
        "StructureExplosionDebris", "EXDirtDebris.tga", ParticleShaderType::AlphaTest, false,
    );
    hot_particle(&mut system);
    let mut frame = prepare(&system);
    assert!(matches!(frame.batches[0].field, FieldShader::Grit { .. }));
    assert!(matches!(
        frame.batches[0].impact,
        Some(Impact::Fragment { material: Material::Concrete, .. })
    ));
    let mut classic = prepare(&system);
    classic.apply_sprite_preferences(true, false);
    let before = classic.batches.clone();
    classic.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
    assert_eq!(classic.batches, before);
    frame.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
    let v = frame.batches[0].vertices[0];
    assert!(v.color[0] > v.color[2], "masonry is warm-neutral, never steel blue: {:?}", v.color);
    assert!(
        v.color[0] - v.color[2] < 0.12,
        "masonry is nearly neutral, never saturated soil brown: {:?}", v.color,
    );
    assert!(v.color[3] > 1., "the explosion flash catches fast fragments");
    assert!(v.size[1] >= v.size[0] * 0.45, "masonry breaks into chunks, not flakes: {:?}", v.size);

    // Debris shed by mechanical damage is the same masonry, but cold.
    let mut damaged = impact_sprite(
        "StructureDamagedDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false,
    );
    hot_particle(&mut damaged);
    let mut frame = prepare(&damaged);
    assert!(matches!(
        frame.batches[0].impact,
        Some(Impact::Fragment { material: Material::Concrete, .. })
    ));
    frame.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
    let v = frame.batches[0].vertices[0];
    assert_eq!(v.color[3], 1.);
    assert!(v.color[0] > v.color[2], "cold masonry stays warm-neutral: {:?}", v.color);
}

#[test]
fn field_shader_combustion_cools_and_additive_fog_stays_dark() {
    let sprite = impact_sprite("Explosion", "EXexplo03.tga", ParticleShaderType::Additive, false);
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&sprite], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
    );
    let batch = &mut frame.batches[0];
    batch.field = FieldShader::Combustion { motion: 1., density: 1. };
    batch.vertices[0].color = [1.; 4];
    batch.emits_heat = false;
    assert!(frame.scene_accents(&[], 1, false, |_| true).is_empty());
    frame.batches[0].emits_heat = true;
    assert_eq!(frame.scene_accents(&[], 1, false, |_| true).len(), 1);
    frame.batches[0].vertices[0].uv_rect[2] = 0.99;
    assert!(frame.scene_accents(&[], 2, false, |_| true).is_empty());
}

#[test]
fn field_shader_scene_accents_obey_artwork_budget_and_existing_lights() {
    use ParticleShaderType::Additive;
    let burst = impact_sprite("Explosion", "EXexplo03.tga", Additive, false);
    let fire = impact_sprite("FireLarge01", "EXFire01.tga", Additive, false);
    let jet = impact_sprite("JetExhaust", "EXLnzFlar2.tga", Additive, false);
    let wreck = impact_sprite("SmolderingFire", "EXexplo03.tga", Additive, false);
    let mut frame = ParticleRenderFrame::prepare_owned(
        &[&burst, &fire, &jet, &wreck], &ParticleUniforms::default(), false,
        &mut |_, _| panic!("unexpected RNG"),
    );
    for b in &mut frame.batches {
        b.vertices[0].alpha = 0.;
        b.vertices[0].color = [1.; 4];
    }
    assert!(frame.scene_accents(&[], 1, true, |_| false).is_empty());
    assert!(frame.heat_smudges.is_empty());
    let lights = frame.scene_accents(&[], 1, false, |_| true);
    assert_eq!(lights.len(), 1);
    let flash = frame.scatter;
    assert_eq!(flash.lights[0].rgb[..3], lights[0].color);
    assert_eq!(flash.lights[1], crate::terrain::terrain_visual::flow_grid::ScatterLight::default());
    let mut invalid = lights[0].clone();
    invalid.far_atten_end = f32::NAN;
    frame.scene_accents(&[invalid], 1, false, |_| false);
    assert_eq!(frame.scatter, SurfacePulses::default());
    assert!(frame.heat_smudges.is_empty());
    assert!(frame.scene_accents(&lights, 1, true, |_| true).is_empty());
    assert_eq!(frame.scatter, flash);
    assert_eq!(frame.heat_smudges.len(), 3);
    assert!(frame.heat_smudges[2].world_pos[2] > frame.heat_smudges[1].world_pos[2]);
    frame.batches[0].vertices[0].uv_rect[2] = 0.9;
    let fire_only = frame.scene_accents(&[], 1, false, |_| true);
    assert_eq!(fire_only.len(), 1);
    assert_ne!(fire_only, frame.scene_accents(&[], 2, false, |_| true));
    let sources = frame.batches.clone();
    for i in 1..16 {
        for mut b in sources.clone() {
            b.vertices[0].position[0] += i as f32 * 100.;
            frame.batches.push(b);
        }
    }
    frame.heat_smudges.clear();
    assert_eq!(frame.scene_accents(&[], 1, true, |_| true).len(), 12);
    assert_eq!(frame.heat_smudges.len(), 12);
}

#[test]
fn overlapping_impacts_share_coverage_without_relighting_old_or_distant_bursts() {
    use crate::terrain::scorch_mesh::ImpactSurface;
    let render = |name, count, delta: Vec3, age, classic| {
        let system = impact_sprite(name, "EXexplo03.tga", ParticleShaderType::Additive, false);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &vec![&system; count], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
        );
        for (i, batch) in frame.batches.iter_mut().enumerate().skip(1) {
            let v = &mut batch.vertices[0];
            v.position = (Vec3::from(v.position) + delta * i as f32).to_array();
            v.uv_rect[2] = age;
        }
        frame.apply_sprite_preferences(classic, false);
        frame.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
        let once = frame.clone();
        frame.apply_impact_surfaces(|_, _| unreachable!());
        assert_eq!(once, frame);
        let b = &frame.batches[0];
        let mut v = b.vertices[0];
        b.compose_vertex(&mut v);
        v
    };
    let hit = |n, d| render("BuggyMissileExplosion", n, d, 0.25, false);
    let one = hit(1, Vec3::ZERO);
    let five = hit(5, Vec3::ZERO);
    assert_eq!(one, hit(5, Vec3::X * 60.));
    assert_eq!(one, hit(5, Vec3::Z * 60.));
    assert_eq!(one, render("Explosion", 5, Vec3::ZERO, 0.9, false));
    assert!(five.size[0] > hit(5, Vec3::X * 5.).size[0]);
    assert!(five.size[0] > one.size[0] * 1.1 && five.color[3] < 0.6);
    let crowd = hit(1000, Vec3::ZERO);
    assert!(crowd.size[0] < one.size[0] * 1.5 && crowd.color[3] < 0.01);
    assert!(render("StructureTransitionLargeExplosion", 1, Vec3::ZERO, 0., false).position[2] > one.position[2]);
    assert_eq!(render("Explosion", 1, Vec3::ZERO, 0., true), render("Explosion", 5, Vec3::ZERO, 0., true));
}

