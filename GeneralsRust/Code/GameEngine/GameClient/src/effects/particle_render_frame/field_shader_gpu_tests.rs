//! Native GPU verification for field-shader edge fade, motion, lighting, and depth.

use super::*;

#[test]
#[ignore = "requires a native GPU adapter"]
fn field_shader_fades_at_edges_and_moves_inside_a_stationary_footprint() {
    use crate::system::particle_sys::ParticleInfo;
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    let size = Extent3d { width: 256, height: 256, depth_or_array_layers: 1 };
    let target = |format, usage| device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format, usage, view_formats: &[],
    });
    let color = target(format, TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
    let depth = target(ww3d_gpu::SCENE_DEPTH_FORMAT, TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING);
    // Main mounts base Generals after Zero Hour. The client-only test host
    // otherwise lacks Textures.big, which contains the original EXPuddle.
    if let Some(base) = std::env::var_os("GENERALS_BASE_DIR") {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        {
            let fs = get_file_system();
            let mut files = fs.lock().unwrap();
            let big = files.ensure_backend(BigArchiveBackend::new);
            if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
                big.add_search_path(zh);
            }
            big.add_search_path(base);
            big.init();
        }
        if let Some(source) = std::env::var_os("GENERALS_PARTICLE_INI") {
            let mut catalog = ParticleSystemManager::new();
            let parser = crate::effects::particle_ini_loader::ParticleSystemINIParser::default();
            let count = parser.load_particle_system_definitions(source, &mut catalog).unwrap();
            let mut selected = 0;
            let mut procedural = 0;
            let mut heat = 0;
            let mut materials = HashSet::new();
            let mut fallback = Vec::new();
            for template in catalog.templates.values() {

                let system = ParticleSystem::new_with_random(template.clone(), 1, false, &mut |lo, _| lo);
                let name = &system.info().particle_type_name;
                if system_is_heat_smudge(&system) {
                    heat += 1;
                    continue;
                }
                let style = sprite_shader(&system);
                if style.is_analytic() {
                    renderer.ensure_authored_texture_loaded(name);
                    assert!(renderer.unavailable_textures.contains(name), "{name}");
                    procedural += 1;
                    continue;
                }
                if style == FieldShader::Classic {
                    fallback.push(template.name());
                    continue;
                }
                if materials.insert(name.to_ascii_lowercase()) {
                    renderer.ensure_authored_texture_loaded(name);
                    assert!(renderer.retail_field_textures.contains(name), "{name}");
                }
                selected += 1;
            }
            fallback.sort_unstable();
            eprintln!("Retail coverage: {selected} textured, {procedural} analytic, {heat} heat, {} textures, {count} total definitions. Fallbacks: {fallback:?}", materials.len());
            assert_eq!(materials.len(), 74);
            assert_eq!((selected,heat), (1078,2));
            assert_eq!(procedural, 6);
            assert_eq!(fallback, ["CarCrushGlassDebris"]);
        }
        for name in [
            "EXLnzFlar2.tga", "EXexplo03.tga", "EXPuddle.tga", "EXCloud01.tga", "EXCloud02.tga", "EXSmokNew1.tga",
            "EXSmokePuff.tga", "EXDrtExp01.tga", "EXSmokePuf07.tga", "EXFire01.tga", "EXShockWav.tga", "EXWave01.tga", "EXWater04.tga",
        ] {
            renderer.ensure_authored_texture_loaded(name);
            assert!(renderer.retail_field_textures.contains(name), "{name}");
        }
    }
    let mask = image::RgbaImage::from_fn(128, 128, |x, y| {
        let l = ((x * 3 + y) % 256) as u8;
        image::Rgba([l, l, l, 255])
    });
    let image = DynamicImage::ImageRgba8(mask);
    let before = renderer.stats.gpu_memory_used;
    renderer.load_texture_image("decal-test", &image, true).unwrap();
    assert_eq!(renderer.texture_atlas["decal-test"].mip_level_count(), 1);
    renderer.load_texture_image("decal-test", &image, false).unwrap();
    assert_eq!(renderer.texture_atlas["decal-test"].mip_level_count(), 8);
    let chain_bytes = (0..8).map(|i| 4usize << (2 * i)).sum::<usize>();
    assert_eq!(renderer.stats.gpu_memory_used - before, chain_bytes);
    renderer.load_texture_image("EXPuddle.tga", &image, false).unwrap();
    // A reflected view shares the main world's field and clears with it.
    let mut scene = crate::fx_list::DisplayLightScene::default();
    for i in 0..5 {
        assert!(scene.create_pulse(crate::fx_list::DisplayLightPulse {
            pos: [64. * i as f32, 0., 5.],
            color: [0.3, 0.2, 0.1],
            inner_radius: 10.,
            outer_radius: 20.,
            increase_frames: 0,
            decay_frames: 5,
        }));
    }
    let mut main = ParticleRenderFrame::prepare_owned(
        &[], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
    );
    let mut mirror = main.clone();
    assert!(renderer.scene_accents(&mut main, Some(&mut mirror), scene.lights(), 2, true).is_empty());
    assert_eq!(main.scatter, mirror.scatter);
    assert_eq!(mirror.scatter.lights[4].center_inv_range[0], 256.);
    assert!(renderer.scene_accents(&mut main, Some(&mut mirror), &[], 3, true).is_empty());
    assert_eq!(mirror.scatter, SurfacePulses::default());

    let preceding = std::cell::Cell::new(0usize);
    let coincident = std::cell::Cell::new(1usize);
    let light = std::cell::Cell::new(ScatterLight::default());
    let hillside = std::cell::Cell::new(false);
    let copies = std::cell::Cell::new(1);
    let sources = std::cell::Cell::new(1);
    let backdrop = std::cell::Cell::new(Color::BLACK);
    let soft = std::cell::Cell::new(false);
    let occluder = std::cell::Cell::new(1.0_f32);
    let sediment_only = std::cell::Cell::new(false);
    let ceiling = std::cell::Cell::new(false);
    let mut draw = |remaining, style, name: &str| {
        let mut template = ParticleSystemTemplate::new(name.into());
        template.field_shader = style;
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = match style {
            _ if matches!(name, "MortarDebris" | "MortarDust" | "TankStruckDebris") => ParticleShaderType::Alpha,
            _ if name == "JetDebris" => ParticleShaderType::AlphaTest,
            _ if name == "exfthrower05.tga" => ParticleShaderType::Multiply,
            _ if name == "exgenbit02.tga" => ParticleShaderType::AlphaTest,
            _ if matches!(name,"exwater01.tga" | "exavalanche02.tga" | "exoilslick.tga" | "exleaflets1.tga") => ParticleShaderType::Alpha,
            _ if matches!(name, "NukeMushroomStem" | "NukeMushroomCloudRing" | "NukeShockwave" | "SmokeSmall" | "AirCarrierBowWake" | "StructureCollapseFinalShockwave") => ParticleShaderType::Alpha,
            FieldShader::Cutout { .. } => ParticleShaderType::AlphaTest,
            FieldShader::Soot { .. } => ParticleShaderType::Multiply,
            FieldShader::Puff { .. } |
            FieldShader::Spray { .. } |
            FieldShader::Frost { .. } |
            FieldShader::Oil { .. } |
            FieldShader::Fragment { .. } |
            FieldShader::Plume { .. } | FieldShader::Grit { .. } | FieldShader::Foam { .. } => ParticleShaderType::Alpha,
            _ => ParticleShaderType::Additive,
        };
        info.is_ground_aligned = !matches!(name, "MortarDebris" | "MortarDust" | "TankStruckDebris" | "JetDebris")
            && !name.starts_with("Nuke") && !hillside.get() && (name == "TestGroundFilm" || occluder.get() == 1.0);
        info.particle_type_name = match name {
            "MortarDebris" | "TankStruckDebris" | "JetDebris" => "EXDrtExp01.tga",
            "MortarDust" => "EXSmokePuff.tga",
            "FireLarge01" => "EXFire01.tga",
            "AirCarrierBowWake" => "EXWave01.tga",
            "Explosion" | "NukeMushroomExplosion" => "EXexplo03.tga",
            "NukeMushroomStem" | "NukeMushroomCloudRing" | "NukeShockwave" => "EXCloud01.tga",
            "SmokeSmall" | "StructureCollapseFinalShockwave" => "EXCloud01.tga",
            "StructureCollapseFinalExplosion" => "EXFireball03.tga",
            "StructureCollapseBurstExplosion" => "EXFire01.tga",
            _ if name.ends_with(".tga") => name,
            _ => "EXPuddle.tga",
        }.into();
        match name {
            // The retail collapse templates run through their full lifetime.
            // The default WeaponExplosion priority cools much sooner.
            "StructureCollapseFinalExplosion" | "StructureCollapseBurstExplosion" => {
                template.info_mut().priority = ParticlePriorityType::DeathExplosion;
            }
            "TankStruckDebris" => {
                template.info_mut().start_size.min = 10.;
                template.info_mut().start_size.max = 10.;
            }
            "JetDebris" => {
                template.info_mut().start_size.min = 0.25;
                template.info_mut().start_size.max = 1.;
            }
            _ => {}
        }
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        let mut particle = Particle::new(&ParticleInfo::default(), 7, 60);
        if name == "MortarDust" { particle.create_timestamp = 0; }
        particle.lifetime = 90;
        particle.lifetime_left = remaining;
        particle.position = Vec3::new(0., 0., 0.5);
        particle.size = 2.;
        if matches!(name, "TankStruckDebris" | "JetDebris") {
            particle.personality = 2;
            particle.create_timestamp = 0;
            particle.size = if name == "TankStruckDebris" { 10. } else { 0.75 };
            particle.velocity = Vec3::new(1.5, 0.25, if name == "JetDebris" { 2. } else { 0. });
            particle.last_position = particle.position - particle.velocity;
        }
        particle.color = match name {
            "FireLarge01" => [1., 0.83, 0.57],
            "AirCarrierBowWake" => [0.86, 0.95, 1.],
            "Explosion" => [1., 0.68, 0.36],
            "StructureCollapseFinalExplosion" | "StructureCollapseBurstExplosion" => [1.; 3],
            "StructureCollapseFinalShockwave" => [233./255., 227./255., 224./255.],
            "SmokeSmall" => [0.9, 0.86, 0.8],
            "TankStruckDebris" => [173./255.; 3],
            "JetDebris" => [83./255.; 3],
            "exfireball04.tga" => [1.,0.64,0.27],
            "exspark01.tga" => [1.,0.8,0.34],
            _ if name.ends_with(".tga") => [0.72,0.87,1.],
            _ => [0.32, 0.52, 1.],
        };
        particle.alpha = if name == "FireLarge01" && style == FieldShader::Auto { 0. } else { 1. };
        system.push_particle(particle);
        let uniforms = ParticleUniforms { source_z_up: 1, ..Default::default() };
        let mut frame = ParticleRenderFrame::prepare_owned(&vec![&system; sources.get()], &uniforms, false, &mut |lo, _| lo);
        if sources.get() > 1 || matches!(name, "MortarDebris" | "MortarDust" | "TankStruckDebris" | "JetDebris") {
            frame.apply_impact_surfaces(|_, _| crate::terrain::scorch_mesh::ImpactSurface::Sand);
        }
        if hillside.get() {
            frame.soften_ground_contacts(|_, _| (0.5, [0., 0.8, 0.6]));
        }
        // The identity projection only covers z=0..1. Follow the rising
        // puff so both ceiling coverage and incident light are measured
        // at the same camera depth. The motion test checks world height.
        if name == "MortarDust" {
            frame.batches[0].vertices[0].position[2] = 0.5;
        }
        if name == "TestGroundFilm" {
            let v = &mut frame.batches[0].vertices[0];
            v.position = [0., 0., 0.5];
            v.size = [1.5; 2];
            assert_eq!(v.billboard, 0.);
            assert!(frame.needs_soft_depth());
        }
        if sediment_only.get() {
            // Frame the cloud alone in the identity camera. Leave actual
            // shader time, pigment and optical density untouched.
            frame.batches.retain(|batch| batch.soil_cloud());
            let v = &mut frame.batches[0].vertices[0];
            v.position = [0., 0., 0.5];
            v.size = [1.5; 2];
        }
        if ceiling.get() {
            frame.batches[0].vertices[0].ceiling_plane = [0., -4., 0., 0.];
        }
        let first = frame.batches[0].vertices[0];
        frame.batches[0].vertices.resize(copies.get(), first);
        frame.scatter.lights[..preceding.get()].fill(ScatterLight {
            center_inv_range: [512., 0., 0., 0.25],
            rgb: [0., 1., 0., 0.],
        });
        frame.scatter.lights[preceding.get()..preceding.get() + coincident.get()].fill(light.get());
        frame.scatter.index();
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()), depth_slice: None, resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(if name=="exfthrower05.tga" || name=="exoilslick.tga" { Color::WHITE } else { backdrop.get() }), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations { load: LoadOp::Clear(occluder.get()), store: StoreOp::Store }),
                    stencil_ops: None,
                }), ..Default::default()
            });
            if soft.get() {
                drop(pass);
                renderer.render_soft_particles(&mut encoder, &color.create_view(&Default::default()),
                    &depth.create_view(&Default::default()), &frame);
            } else {
                renderer.render_prepared_particles(&mut pass, &frame);
            }
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None, size: 256 * 1024, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(color.as_image_copy(), TexelCopyBufferInfo {
            buffer: &buffer, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1024), rows_per_image: None },
        }, size);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let pixels = buffer.slice(..).get_mapped_range().unwrap().to_vec();
        pixels
    };
    if std::env::var_os("GENERALS_BASE_DIR").is_some() {
        let ignition = draw(89, FieldShader::Auto, "MortarDust");
        ceiling.set(true);
        let sheltered = draw(89, FieldShader::Auto, "MortarDust");
        ceiling.set(false);
        let coverage = |data: &[u8]| data.chunks_exact(4).filter(|px| px[0] > 0).count();
        assert!((1..coverage(&ignition)).contains(&coverage(&sheltered)));
        let cooling = draw(55, FieldShader::Auto, "MortarDust");
        assert_eq!(ignition, draw(89, FieldShader::Auto, "MortarDust"));
        let peak = |image: &[u8]| image.chunks_exact(4).map(|p| p[0]).max().unwrap();
        assert!(peak(&ignition) > peak(&cooling) && peak(&cooling) > 0);
        // A passing flash lights cooled sediment without restarting its
        // ignition clock, adding coverage or leaking into the other channels.
        light.set(ScatterLight { center_inv_range: [0., 0., 0.5, 0.12], rgb: [1., 0., 0., 0.] });
        let scattered = draw(55, FieldShader::Auto, "MortarDust");
        let mut gain = 0;
        for (lit, dark) in scattered.chunks_exact(4).zip(cooling.chunks_exact(4)) {
            assert_eq!(lit[1..], dark[1..]);
            gain = gain.max(lit[0].saturating_sub(dark[0]));
        }
        assert!(gain > 0);
        light.set(ScatterLight::default());
        assert_eq!(cooling, draw(55, FieldShader::Auto, "MortarDust"));
        sediment_only.set(true);
        let suspended = draw(35, FieldShader::Auto, "MortarDebris");
        let thinning = draw(25, FieldShader::Auto, "MortarDebris");
        assert!(peak(&suspended) > peak(&thinning) && peak(&thinning) > 0);
        sediment_only.set(false);
        let chip = draw(70, FieldShader::Auto, "MortarDebris");
        let area = chip.chunks_exact(4).filter(|px| px[0] > 0).count();
        assert!((30..16000).contains(&area), "unexpected grain footprint: {area}");
        assert_eq!(chip, draw(35, FieldShader::Auto, "MortarDebris"));
        assert_ne!(chip, draw(70, FieldShader::Classic, "MortarDebris"));
        let hot_shard = draw(85, FieldShader::Auto, "TankStruckDebris");
        let cool_shard = draw(60, FieldShader::Auto, "TankStruckDebris");
        let stock_shard = draw(85, FieldShader::Classic, "TankStruckDebris");
        assert_ne!(hot_shard, stock_shard);
        assert_eq!(hot_shard, draw(85, FieldShader::Auto, "TankStruckDebris"));
        assert!(peak(&hot_shard) > peak(&cool_shard) && peak(&cool_shard) > 0);
        let channel = |pixels: &[u8], channel: usize| pixels.chunks_exact(4)
            .map(|px| u32::from(px[channel])).sum::<u32>();
        assert!(channel(&cool_shard, 2) > channel(&cool_shard, 0));
        let jet_shard = draw(85, FieldShader::Auto, "JetDebris");
        assert!(jet_shard.chunks_exact(4).any(|px| px[..3].iter().any(|c| *c > 0)));
        assert_ne!(jet_shard, draw(85, FieldShader::Classic, "JetDebris"));
        assert_eq!(jet_shard, draw(85, FieldShader::Auto, "JetDebris"));
        for (name,style) in [
            ("exlnzflar2.tga", FieldShader::Glow { motion: 1., density: 1. }),
            ("exspark01.tga", FieldShader::Spark { motion: 1., density: 1. }),
            ("exshockwav.tga", FieldShader::Wave { motion: 1., density: 1. }),
            ("exfireball04.tga", FieldShader::Combustion { motion: 1., density: 1. }),
            ("exhack0.tga", FieldShader::Signal { motion: 1., density: 1. }),
            ("exwater01.tga", FieldShader::Spray { motion: 1., density: 1. }),
            ("exavalanche02.tga", FieldShader::Frost { motion: 1., density: 1. }),
            ("exoilslick.tga", FieldShader::Oil { motion: 1., density: 1. }),
            ("exleaflets1.tga", FieldShader::Fragment { motion: 1., density: 1. }),
            ("exgenbit02.tga", FieldShader::Cutout { motion: 1., density: 1. }),
            ("exfthrower05.tga", FieldShader::Soot { motion: 1., density: 1. }),
        ] {
            let base = draw(60, FieldShader::Classic, name);
            let enhanced = draw(60, style, name);
            assert!(base != enhanced, "unchanged material {name}");
            assert_eq!(enhanced, draw(60, style, name), "unstable material {name}");
        }
        for name in [
            "NukeMushroomExplosion", "NukeMushroomStem", "NukeMushroomCloudRing", "NukeShockwave",
            "FireLarge01", "AirCarrierBowWake", "StructureCollapseFinalShockwave",
            "StructureCollapseFinalExplosion", "StructureCollapseBurstExplosion",
        ] {
            let original = draw(60, FieldShader::Classic, name);
            let enhanced = draw(60, FieldShader::Auto, name);
            assert!(enhanced.chunks_exact(4).any(|px| px[0] > 0), "empty {name}");
            assert!(original != enhanced, "no visible change for {name}");
            assert_eq!(enhanced, draw(60, FieldShader::Auto, name));
            assert_ne!(enhanced, draw(25, FieldShader::Auto, name));
        }
        let cloud = draw(60, FieldShader::Auto, "SmokeSmall");
        let stock = draw(60, FieldShader::Classic, "SmokeSmall");
        assert_ne!(cloud, stock);
        assert_eq!(cloud, draw(60, FieldShader::Auto, "SmokeSmall"));
        assert_ne!(cloud, draw(20, FieldShader::Auto, "SmokeSmall"));
        // Compare at tick 2 of the 18-tick hot interval and after cooling.
        let original = draw(88, FieldShader::Classic, "Explosion");
        let impact = draw(88, FieldShader::Auto, "Explosion");
        let cooling = draw(15, FieldShader::Auto, "Explosion");
        let core_light = |pixels: &[u8]| -> u32 {
            pixels.chunks_exact(4).enumerate()
                .filter(|(i, _)| (96..160).contains(&(i % 256)) && (96..160).contains(&(i / 256)))
                .map(|(_, rgba)| u32::from(rgba[0]) + u32::from(rgba[1]) + u32::from(rgba[2]))
                .sum()
        };
        assert!(core_light(&impact) > core_light(&original));
        assert!(core_light(&impact) > core_light(&cooling));
        assert_eq!(impact, draw(88, FieldShader::Auto, "Explosion"));
        sources.set(5);
        let volley = draw(88, FieldShader::Auto, "Explosion");
        sources.set(1);
        let area = |pixels: &[u8]| pixels.chunks_exact(4).filter(|p| p[0] > 28).count();
        assert!(area(&volley) > area(&impact));
        assert!(area(&volley) < 3 * area(&impact));
        assert!(core_light(&volley) < core_light(&impact) * 2);
        if let Some(dir) = std::env::var_os("GENERALS_IMPACT_CAPTURE_DIR") {
            let dir = std::path::Path::new(&dir);
            for (file, pixels) in [("single.png", impact), ("cluster.png", volley)] {
                let mut image = image::RgbaImage::from_raw(256, 256, pixels).unwrap();
                for pixel in image.pixels_mut() { pixel[3] = 255; }
                image.save(dir.join(file)).unwrap();
            }
        }
    }
    // Hold the soot geometry fixed. A fifth local light still contributes,
    // with diminishing returns, and never thickens the smoke.
    let mut last_energy = 0;
    let mut previous_gain = u64::MAX;
    let mut coverage = None;
    light.set(ScatterLight { center_inv_range: [0., 0., 0., 0.25], rgb: [0.28, 0.09, 0.02, 0.] });
    for count in 0..=5 {
        coincident.set(count);
        let pixels = draw(80, FieldShader::Plume { motion: 1., density: 1. }, "SmokeSmall");
        let energy = pixels.chunks_exact(4).map(|p| p[0] as u64).sum::<u64>();
        let alpha: Vec<_> = pixels.chunks_exact(4).map(|p| p[3]).collect();
        assert_eq!(&alpha, coverage.get_or_insert_with(|| alpha.clone()));
        if count > 0 {
            assert!(energy > last_energy, "missing light {count}");
            assert!(energy - last_energy < previous_gain);
            previous_gain = energy - last_energy;
        }
        last_energy = energy;
        if [0, 1, 5].contains(&count) && let Some(dir) = std::env::var_os("GENERALS_IMPACT_CAPTURE_DIR") {
            let mut image = image::RgbaImage::from_raw(256, 256, pixels).unwrap();
            for pixel in image.pixels_mut() { pixel[3] = 255; }
            image.save(std::path::Path::new(&dir).join(format!("smoke-{count}.png"))).unwrap();
        }
    }
    coincident.set(1);
    light.set(ScatterLight::default());
    for style in [FieldShader::Plume { motion: 1., density: 1. }, FieldShader::Grit { motion: 1., density: 1. }] {
        let unlit = draw(80, style, "AnthraxFieldLarge");
        let mut flash = ScatterLight { center_inv_range: [0., 0., 0., 0.25], rgb: [1., 0., 0., 0.] };
        light.set(flash);
        let lit = draw(80, style, "AnthraxFieldLarge");
        preceding.set(31);
        assert_eq!(lit, draw(80, style, "AnthraxFieldLarge"));
        preceding.set(0);
        assert!(lit.chunks_exact(4).zip(unlit.chunks_exact(4)).any(|(a,b)| a[0] > b[0]));
        // A red light adds no green or blue. Where it saturates, the highlight
        // rolloff may only scale them down to keep the hue (Enhanced lighting).
        assert!(lit.chunks_exact(4).zip(unlit.chunks_exact(4)).all(|(a,b)| a[1] <= b[1] && a[2] <= b[2] && a[3] == b[3]));
        flash.center_inv_range[0] = 20.;
        light.set(flash);
        assert_eq!(unlit, draw(80, style, "AnthraxFieldLarge"));
        light.set(ScatterLight::default());
    }
    let burst = FieldShader::Burst { motion: 1., density: 1. };
    // Overlapping premultiplied lobes absorb the background in proportion to coverage.
    backdrop.set(Color::TRANSPARENT);
    occluder.set(0.99); // Standing sprites, clear depth behind both lobes.
    for style in [burst, FieldShader::Fireball] {
        let one = draw(80, style, "AnthraxFieldLarge");
        copies.set(2);
        let pair = draw(80, style, "AnthraxFieldLarge");
        copies.set(1);
        let mut samples = 0;
        for (a, b) in one.chunks_exact(4).zip(pair.chunks_exact(4)) {
            if (36..200).contains(&a[2]) {
                let v = f32::from(a[2]);
                let used = f32::from(a[3]);
                assert!((f32::from(b[2]) - v * (2. - used / 255.)).abs() <= 2., "{style:?} {v} -> {}", b[2]);
                samples += 1;
            }
        }
        assert!(samples > 50, "no visible overlap for {style:?}");
    }
    // A screen-only blend would leave this white background unchanged.
    backdrop.set(Color::WHITE);
    let impact = draw(80, burst, "AnthraxFieldLarge");
    assert!(impact.chunks_exact(4).filter(|p| p[0] > p[2].saturating_add(20)).count() > 100);
    let snow = draw(80, FieldShader::Fireball, "AnthraxFieldLarge");
    assert!(snow.chunks_exact(4).any(|p| p[0].abs_diff(p[2]) > 10));
    assert_eq!(&snow[..3], &[255; 3]);
    backdrop.set(Color::BLACK);
    // A roof at increasing distances behind a puff should reveal it gradually.
    soft.set(true);
    // Full-resolution and half-resolution smoke must both reject lights
    // outside their local cell, even if another part of the scene flashes.
    let smoke = FieldShader::Plume { motion: 1., density: 1. };
    occluder.set(0.99);
    let quiet = draw(80, smoke, "SmokeSmall");
    light.set(ScatterLight { center_inv_range: [200., 0., 0., 0.25], rgb: [9., 3., 1., 0.] });
    assert_eq!(quiet, draw(80, smoke, "SmokeSmall"));
    light.set(ScatterLight::default());
    // A shallow ridge passing through a deposit must fade continuously.
    // A wall in front must fully hide it. No standing particles in this batch.
    for style in [
        FieldShader::Puff { motion: 0., density: 1. },
        FieldShader::Radiance { motion: 1., density: 1. },
    ] {
        let mut energy = |z| {
            occluder.set(z);
            draw(80, style, "TestGroundFilm").chunks_exact(4)
                .map(|p| u64::from(p[0])).sum::<u64>()
        };
        assert_eq!(energy(0.2), 0);
        let rim = energy(0.38);
        let level = energy(0.5);
        assert!(0 < rim && rim < level, "{style:?}: {rim} / {level}");
        assert_eq!(level, energy(0.8));
    }
    occluder.set(0.99);
    // Validate the debris pipeline against a read-only scene depth attachment.
    let _ = draw(80, FieldShader::Cutout { motion: 1., density: 1. }, "exgenbit02.tga");
    let mut previous = 0;
    occluder.set(0.5);
    let touching = draw(80, FieldShader::Auto, "StructureCollapseFinalShockwave");
    assert!(touching.chunks_exact(4).all(|p| p[0] == 0));
    for z in [0.58, 0.71, 0.92] {
        occluder.set(z);
        let puff = draw(80, FieldShader::Auto, "StructureCollapseFinalShockwave");
        let energy: u64 = puff.chunks_exact(4).map(|p| u64::from(p[0])).sum();
        assert!(energy > previous, "depth {z} produced {energy} after {previous}");
        previous = energy;
    }
    soft.set(false);
    // A wall in front of the sprite center (z = 0.5) must occlude the rim
    // without hiding the part of a fireball projecting through the wall.
    let lit_count = |pixels: &[u8]| pixels.chunks_exact(4).filter(|p| p[2] > 0).count();
    occluder.set(0.6);
    let uncovered = draw(80, burst, "AnthraxFieldLarge");
    occluder.set(0.14);
    let exposed = draw(80, burst, "AnthraxFieldLarge");
    assert!(lit_count(&exposed) > 0 && lit_count(&exposed) < lit_count(&uncovered));
    assert_eq!(lit_count(&draw(80, FieldShader::Classic, "AnthraxFieldLarge")), 0);
    // Hold both samples upright. Exactly 1.0 selects horizontal
    // ground-film art in this fixture and would change the view axis.
    occluder.set(0.99);
    // Face a sloped bank with the center at ground level. The hot center
    // must survive, with a smooth falloff below it before depth rejection.
    for style in [
        FieldShader::Burst { motion: 1., density: 1. },
        FieldShader::Glow { motion: 1., density: 1. },
        FieldShader::Combustion { motion: 1., density: 1. },
    ] {
        let free = draw(80, style, "AnthraxFieldLarge");
        hillside.set(true);
        let contact = draw(80, style, "AnthraxFieldLarge");
        hillside.set(false);
        let blue = |pixels: &[u8], y: usize| pixels[y * 1024 + 4 * 128 + 2];
        assert_eq!(blue(&contact, 64), blue(&free, 64));
        assert!(blue(&contact, 128) > 0);
        assert!(blue(&contact, 144) < blue(&free, 144),
            "{style:?} bank {} vs open {}", blue(&contact, 144), blue(&free, 144));
        assert_eq!(blue(&contact, 175), 0);
    }
    occluder.set(1.);
    let mut render = |remaining, style| draw(remaining, style, "AnthraxFieldLarge");
    // Same filename, different pixels. Auto must preserve the authored UVs.
    let classic = render(80, FieldShader::Classic);
    assert_eq!(classic, render(80, FieldShader::Auto));
    let still = FieldShader::Mist { motion: 0., density: 1. };
    assert_eq!(render(80, still), render(15, still));
    let mist = FieldShader::Mist { motion: 1., density: 1. };
    let start = render(80, mist);
    assert_ne!(start, classic);
    assert_ne!(start, render(80, FieldShader::Mist { motion: 1., density: 0.5 }));
    assert_eq!(start, render(80, mist));
    let end = render(15, mist);
    assert_ne!(start, end);
    let radiance = FieldShader::Radiance { motion: 1., density: 1. };
    let glow = render(80, radiance);
    assert_ne!(glow, start);
    assert_eq!(glow, render(80, radiance));
    assert_ne!(glow, render(15, radiance));
    for style in [
        FieldShader::Plume { motion: 1., density: 1. },
        FieldShader::Grit { motion: 1., density: 1. },
        FieldShader::Burst { motion: 1., density: 1. },
        FieldShader::Flame { motion: 1., density: 1. },
        FieldShader::Ripple { motion: 1., density: 1. },
        FieldShader::Cutout { motion: 1., density: 1. },
        FieldShader::Point { motion: 1., density: 1. },
        FieldShader::Puff { motion: 1., density: 1. },
        FieldShader::Beacon { motion: 1., density: 1. },
        FieldShader::Glow { motion: 1., density: 1. },
        FieldShader::Spark { motion: 1., density: 1. },
        FieldShader::Wave { motion: 1., density: 1. },
        FieldShader::Combustion { motion: 1., density: 1. },
        FieldShader::Signal { motion: 1., density: 1. },
        FieldShader::Spray { motion: 1., density: 1. },
        FieldShader::Frost { motion: 1., density: 1. },
        FieldShader::Oil { motion: 1., density: 1. },
        FieldShader::Fragment { motion: 1., density: 1. },
        FieldShader::Foam { motion: 1., density: 1. },
    ] {
        let first = render(80, style);
        assert_eq!(first, render(80, style), "{style:?}");
        assert_ne!(first, render(15, style), "{style:?}");
        assert!(first.chunks_exact(4).any(|rgba| rgba[2] > 30), "{style:?} too dim");
    }
    for pixels in [start, end, glow] {
        let blue = |x: usize, y: usize| pixels[y * 1024 + 4 * x + 2];
        assert!(blue(128, 128) > 30);
        for i in 0..256 {
            assert_eq!([blue(i, 0), blue(i, 255), blue(0, i), blue(255, i)], [0; 4]);
        }
    }
}
