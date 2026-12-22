//! Native GPU integration tests for water ripples, collapse dust, fireballs, and smoke.

use super::*;

#[test]
#[ignore = "requires a native GPU adapter"]
fn water_impact_ripple_expands_on_native_gpu() {
    use crate::system::particle_sys::ParticleInfo;
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    if let Some(base) = std::env::var_os("GENERALS_BASE_DIR") {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let big = files.ensure_backend(BigArchiveBackend::new);
        if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            big.add_search_path(zh);
        }
        big.add_search_path(base);
        big.init();
    }
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    for texture in [
        "EXSmokePuff.tga",
        "EXWater04.tga",
        "EXWater05.tga",
        "EXShockWav.tga",
    ] {
        renderer.ensure_authored_texture_loaded(texture);
        assert!(
            renderer.retail_field_textures.contains(texture),
            "{texture} missing"
        );
    }
    let size = Extent3d {
        width: 256,
        height: 256,
        depth_or_array_layers: 1,
    };
    let color = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: ww3d_gpu::SCENE_DEPTH_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let projection = Mat4::orthographic_rh(-80., 80., -80., 80., -30., 30.).to_cols_array_2d();
    let mut render = |ticks: u32, ripple_only: bool, clear: Color, split: bool| {
        let mut template = ParticleSystemTemplate::new("MortarDust".into());
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Alpha;
        info.particle_type_name = "EXSmokePuff.tga".into();
        info.start_size.min = 8.;
        info.start_size.max = 8.;
        let mut system =
            ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        for (i, personality) in [1, 2, 3, 4, 5, 6, 7, 8].into_iter().enumerate() {
            let mut particle = Particle::new(&ParticleInfo::default(), personality, 0);
            particle.lifetime = 100;
            particle.lifetime_left = 100 - ticks;
            let angle = personality as f32 * 0.77;
            let radius = 1.4 + 1.1 * (i % 3) as f32;
            particle.position = Vec3::new(
                angle.cos() * radius,
                angle.sin() * radius * 0.7,
                -3. + 0.3 * i as f32,
            );
            particle.size = 8.;
            particle.alpha = 0.8;
            system.push_particle(particle);
        }
        let uniforms = ParticleUniforms {
            source_z_up: 1,
            projection_matrix: projection,
            ..Default::default()
        };
        let mut frame =
            ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |lo, _| lo);
        frame.apply_impact_contacts(|_| {
            (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(0.))
        });
        assert_eq!(frame.batches.len(), 4);
        if ripple_only {
            frame
                .batches
                .retain(|batch| matches!(batch.field, FieldShader::Ripple { .. }));
        }
        if split {
            let index = frame.batches.iter().position(|b| b.vertices.len() >= 2).unwrap();
            let mut tail = frame.batches[index].clone();
            tail.vertices = frame.batches[index].vertices.split_off(1);
            frame.batches.insert(index + 1, tail);
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(clear),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            renderer.render_prepared_particles(&mut pass, &frame);
        }
        if split {
            let logical = frame.batches.iter().filter(|b| !b.vertices.is_empty()).count();
            assert_eq!(renderer.stats.batches_rendered, logical);
            assert!(renderer.stats.draw_calls < renderer.stats.batches_rendered);
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 256 * 1024,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            color.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(1024),
                    rows_per_image: None,
                },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    };
    let early = render(4, true, Color::BLACK, false);
    let late = render(20, true, Color::BLACK, false);
    let unsplit = render(4, false, Color::BLACK, false);
    let split = render(4, false, Color::BLACK, true);
    assert!(unsplit == split);
    assert_eq!(early, render(4, true, Color::BLACK, false));
    if let Some(dir) = std::env::var_os("WATER_IMPACT_REVIEW_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::path::Path::new(&dir);
        image::save_buffer(
            dir.join("water-ripple-early.png"),
            &early,
            256,
            256,
            image::ColorType::Rgba8,
        )
        .unwrap();
        image::save_buffer(
            dir.join("water-ripple-late.png"),
            &late,
            256,
            256,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let water = Color {
            r: 0.025,
            g: 0.10,
            b: 0.18,
            a: 1.0,
        };
        for ticks in [6, 20] {
            let scene = render(ticks, false, water, false);
            image::save_buffer(
                dir.join(format!("water-impact-{ticks}.png")),
                &scene,
                256,
                256,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
    let footprint = |pixels: &[u8]| {
        let lit: Vec<usize> = pixels
            .chunks_exact(4)
            .enumerate()
            .filter_map(|(i, px)| {
                (u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2]) > 8).then_some(i)
            })
            .collect();
        let width = lit
            .iter()
            .map(|i| i % 256)
            .max()
            .unwrap_or(0)
            .saturating_sub(lit.iter().map(|i| i % 256).min().unwrap_or(0));
        (lit.len(), width)
    };
    let (early_count, early_width) = footprint(&early);
    let (late_count, late_width) = footprint(&late);
    assert!(early_count > 50, "early ripple is invisible: {early_count}");
    assert!(
        late_width > early_width + 12,
        "ripple did not expand: {early_width} -> {late_width}"
    );
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn collapse_dust_vents_above_the_settling_skirt_on_native_gpu() {
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    if let Some(base) = std::env::var_os("GENERALS_BASE_DIR") {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let big = files.ensure_backend(BigArchiveBackend::new);
        if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            big.add_search_path(zh);
        }
        big.add_search_path(base);
        big.init();
    }
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    renderer.ensure_authored_texture_loaded("EXSmokePuff.tga");
    assert!(renderer.retail_field_textures.contains("EXSmokePuff.tga"));
    let size = Extent3d { width: 256, height: 256, depth_or_array_layers: 1 };
    let color = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: ww3d_gpu::SCENE_DEPTH_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    // Side elevation: a horizontal camera looking along the world Y axis with
    // world Z as screen-up, so storey height reads as vertical image position.
    let view = Mat4::look_at_rh(
        Vec3::new(0., -90., 12.),
        Vec3::new(0., 0., 10.),
        Vec3::new(0., 0., 1.),
    )
    .to_cols_array_2d();
    let projection = Mat4::orthographic_rh(-60., 60., -60., 60., -200., 200.).to_cols_array_2d();
    let source = |height: f32, depth_sink: f32| CollapseDust {
        center: glam::Vec2::ZERO,
        ground: 0.,
        radius: 20.,
        age: 1.0,
        seed: 7,
        height,
        depth: depth_sink,
        opening: glam::Vec2::ZERO,
    };
    let mut render_frame = |frame: &ParticleRenderFrame, clear: Color| {
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(clear), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            renderer.render_prepared_particles(&mut pass, frame);
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 256 * 1024,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            color.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1024), rows_per_image: None },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    };
    // A top-down 60-unit patch covers 128 pixels. Its animation seed
    // must not select a single atlas column and paint the quad corners.
    let overhead = ParticleUniforms {
        source_z_up: 1,
        view_matrix: Mat4::look_at_rh(Vec3::Z * 90., Vec3::ZERO, Vec3::Y).to_cols_array_2d(),
        projection_matrix: projection,
        ..Default::default()
    };
    let mut stain = ParticleRenderFrame::prepare_owned(&[], &overhead, false, &mut |lo, _| lo);
    let ground = generals_sim::environment::landscape::Cell {
        fallout: 1.,
        ..Default::default()
    };
    stain.add_surface_transport(None, &[], &[], &[(glam::Vec2::ZERO, ground)], |_| true);
    let mark = &mut stain.batches[0].vertices[0];
    mark.size = [60.; 2];
    mark.rotation = 0.;
    let image = render_frame(&stain, Color::BLACK);
    let red = |x: usize, y: usize| image[(y * 256 + x) * 4];
    assert!(red(128, 128) > 15, "the stain must still be visible");
    for x in [73, 182] {
        for y in [73, 182] {
            assert_eq!(red(x, y), 0, "visible corner at {x}, {y}");
        }
    }
    let mut render_in_view = |height: f32, depth_sink: f32, clear: Color, view: [[f32; 4]; 4]| {
        let uniforms = ParticleUniforms {
            source_z_up: 1,
            view_matrix: view,
            projection_matrix: projection,
            ..Default::default()
        };
        let mut frame = ParticleRenderFrame::prepare_owned(&[], &uniforms, false, &mut |lo, _| lo);
        frame.add_collapse_dust(
            None,
            &[source(height, depth_sink)],
            |_| generals_sim::environment::EnvSample::default(),
            0.,
        );
        assert!(!frame.batches.is_empty(), "the cloud batch is prepared");
        render_frame(&frame, clear)
    };
    // Same cloud, same age: one mid-sink with surviving storeys, one settled.
    let black = Color::BLACK;
    let venting = render_in_view(40., 8., black, view);
    let settled = render_in_view(0., 0., black, view);
    assert_eq!(venting, render_in_view(40., 8., black, view), "the evaluation is deterministic");
    if let Some(dir) = std::env::var_os("COLLAPSE_DUST_REVIEW_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::path::Path::new(&dir);
        let backdrop = Color { r: 0.42, g: 0.36, b: 0.28, a: 1.0 };
        image::save_buffer(dir.join("collapse-venting.png"), &render_in_view(40., 8., backdrop, view), 256, 256, image::ColorType::Rgba8).unwrap();
        image::save_buffer(dir.join("collapse-settled.png"), &render_in_view(0., 0., backdrop, view), 256, 256, image::ColorType::Rgba8).unwrap();
        image::save_buffer(dir.join("collapse-crushed.png"), &render_in_view(40., 40., backdrop, view), 256, 256, image::ColorType::Rgba8).unwrap();
        // The view the player actually gets: the oblique RTS pitch.
        let rts = Mat4::look_at_rh(
            Vec3::new(0., -70., 55.),
            Vec3::new(0., 0., 5.),
            Vec3::new(0., 0., 1.),
        )
        .to_cols_array_2d();
        for (name, h, d) in [("rts-venting", 40., 8.), ("rts-crushed", 40., 40.)] {
            image::save_buffer(
                dir.join(format!("collapse-{name}.png")),
                &render_in_view(h, d, backdrop, rts),
                256,
                256,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
    // Screen rows map to world height through the elevation camera: row 0 is
    // the top of the image, so a smaller minimum row means dust higher up.
    let footprint = |pixels: &[u8]| {
        let lit: Vec<usize> = pixels
            .chunks_exact(4)
            .enumerate()
            .filter_map(|(i, px)| {
                (u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2]) > 8).then_some(i)
            })
            .collect();
        let rows = lit.iter().map(|i| i / 256);
        (lit.len(), rows.clone().min().unwrap_or(256))
    };
    let (venting_count, venting_top) = footprint(&venting);
    let (settled_count, settled_top) = footprint(&settled);
    assert!(settled_count > 50, "the settling skirt renders at all: {settled_count}");
    assert!(
        venting_count > settled_count + 200,
        "venting storeys add their own dust: {settled_count} -> {venting_count}"
    );
    assert!(
        venting_top + 12 < settled_top,
        "the jets vent above the skirt in the elevation view: top rows {venting_top} vs {settled_top}"
    );
    let crushed = render_in_view(40., 40., black, view);
    let (crushed_count, _) = footprint(&crushed);
    assert!(
        crushed_count < venting_count - 200,
        "a fully crushed structure keeps only the skirt: {venting_count} -> {crushed_count}"
    );
}

/// Renders the canonical retail explosion fireball at six points along its
/// authored hundred-frame life, so the cooling and dissipation curve can be
/// inspected as frames rather than inferred from shader constants. PNGs land
/// in GENERALS_EXPLOSION_REVIEW_DIR or /tmp/explosion-review.
#[test]
#[ignore = "requires a native GPU adapter"]
fn explosion_fireball_cools_gradually_and_dissipates_before_dying() {
    use crate::system::particle_sys::ParticleInfo;
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    let Some(base) = std::env::var_os("GENERALS_BASE_DIR") else {
        eprintln!("explosion review skips without GENERALS_BASE_DIR");
        return;
    };
    {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let big = files.ensure_backend(BigArchiveBackend::new);
        if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            big.add_search_path(zh);
        }
        big.add_search_path(base);
        big.init();
    }
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    renderer.ensure_authored_texture_loaded("EXexplo03.tga");
    assert!(
        renderer.retail_field_textures.contains("EXexplo03.tga"),
        "retail EXexplo03 missing"
    );
    let size = Extent3d { width: 256, height: 256, depth_or_array_layers: 1 };
    let color = device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format, usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC, view_formats: &[],
    });
    let depth = device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format: ww3d_gpu::SCENE_DEPTH_FORMAT, usage: TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
    });
    let projection = Mat4::orthographic_rh(-30., 30., -30., 30., -30., 30.).to_cols_array_2d();
    let mut render = |lifetime_left: u32, style| {
        let mut template = ParticleSystemTemplate::new("Explosion".into());
        template.field_shader = style;
        let info = template.info_mut();
        info.priority = ParticlePriorityType::WeaponExplosion;
        info.start_size.min = 1.;
        info.start_size.max = 1.;
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Additive;
        info.particle_type_name = "EXexplo03.tga".into();
        info.is_ground_aligned = false;
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        let mut particle = Particle::new(&ParticleInfo::default(), 3, 60);
        particle.lifetime = 100;
        particle.lifetime_left = lifetime_left;
        particle.position = Vec3::new(0., 0., 0.);
        particle.size = 22.;
        particle.color = [1., 0.68, 0.36];
        particle.alpha = 1.;
        system.push_particle(particle);
        let uniforms = ParticleUniforms { source_z_up: 1, projection_matrix: projection, ..Default::default() };
        let mut frame = ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |lo, _| lo);
        frame.scatter.index();
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()), depth_slice: None, resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(Color::BLACK), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations { load: LoadOp::Clear(1.), store: StoreOp::Store }),
                    stencil_ops: None,
                }), ..Default::default()
            });
            renderer.render_prepared_particles(&mut pass, &frame);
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
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    };
    let directory = std::env::var_os("GENERALS_EXPLOSION_REVIEW_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp/explosion-review"));
    std::fs::create_dir_all(&directory).unwrap();
    for remaining in [100u32, 98, 96] {
        let pixels = render(remaining, FieldShader::Auto);
        image::save_buffer(
            directory.join(format!("explosion-flash-{remaining}.png")),
            &pixels, 256, 256, image::ColorType::Rgba8,
        ).unwrap();
    }
    let mut frames = Vec::new();
    // Retail Explosion lives 100 ticks, but its size-1 ignition burns for
    // 18. Sample that actual interval, then check the late particle too.
    for remaining in [99u32, 96, 92, 88, 85, 82, 3] {
        let pixels = render(remaining, FieldShader::Auto);
        image::save_buffer(
            directory.join(format!("explosion-life-{remaining}.png")),
            &pixels, 256, 256, image::ColorType::Rgba8,
        ).unwrap();
        frames.push((remaining, pixels));
    }
    let classic = render(96, FieldShader::Classic);
    image::save_buffer(directory.join("explosion-life-96-classic.png"), &classic, 256, 256, image::ColorType::Rgba8).unwrap();

    // Cooling is gradual and monotonic: once the flash settles, the fireball
    // never rebrightens and never pops. Mid-life keeps a sustained rolling
    // flame instead of crashing to black, and the tail dissipates fully
    // before the particle dies so nothing vanishes at the lifetime edge.
    let luminosity = |pixels: &[u8]| {
        let mut total = 0u64;
        let mut lit = 0u32;
        let mut peak = 0u32;
        for px in pixels.chunks_exact(4) {
            let l = u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]);
            total += u64::from(l);
            lit += u32::from(l > 24);
            peak = peak.max(l);
        }
        (total, lit, peak)
    };
    let curve: Vec<(u32, u64, u32, u32)> = frames.iter()
        .map(|(remaining, pixels)| {
            let (total, lit, peak) = luminosity(pixels);
            (*remaining, total, lit, peak)
        })
        .collect();
    // The flash is bright but tiny, so total light physically grows a little
    // as the fireball expands past it; decay is monotonic once the rolling
    // fireball phase begins.
    for (young, old) in curve[1..].iter().zip(&curve[2..]) {
        assert!(
            young.1 >= old.1,
            "cooling never rebrightens: life {} total {} -> life {} total {}",
            young.0, young.1, old.0, old.1,
        );
    }
    let sustained = curve[2].1;
    let rolling = curve[1].1;
    assert!(
        sustained * 2 > rolling,
        "the fireball sustains its rolling flame through mid-life: {sustained} vs {rolling}"
    );
    assert!(
        curve[4].1 < sustained / 4,
        "the tail cools toward embers: life {} total {} vs mid-life {sustained}",
        curve[4].0, curve[4].1,
    );
    assert_eq!(curve[5].1, 0, "dissipation completes before the particle dies");
    // The flame color cools red-ward: the young core is yellow-white while
    // mid-life embers are dominated by red.
    let hue = |pixels: &[u8]| {
        let mut red = 0u64;
        let mut green = 0u64;
        for px in pixels.chunks_exact(4) {
            red += u64::from(px[0]);
            green += u64::from(px[1]);
        }
        red as f64 / green.max(1) as f64
    };
    let young_hue = hue(&frames[0].1);
    let mid_hue = hue(&frames[2].1);
    assert!(
        mid_hue > young_hue + 0.15,
        "cooling shifts the flame red-ward: young {young_hue:.2} -> mid {mid_hue:.2}"
    );
    // Classic keeps the stock flat sprite: it neither cools nor dissipates
    // through the field shader, so its mid-life frame stays byte-stable.
    assert_eq!(classic, render(96, FieldShader::Classic));
    assert_ne!(classic, frames[1].1);
}

/// Renders four personalities of the same authored smoke system at matched
/// age side by side, so repetition can be judged rather than inferred. PNGs
/// land in GENERALS_SMOKE_REVIEW_DIR or /tmp/smoke-review.
#[test]
#[ignore = "requires a native GPU adapter"]
fn smoke_personalities_differ_across_most_of_their_visible_content() {
    use crate::system::particle_sys::ParticleInfo;
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    let Some(base) = std::env::var_os("GENERALS_BASE_DIR") else {
        eprintln!("smoke review skips without GENERALS_BASE_DIR");
        return;
    };
    {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let big = files.ensure_backend(BigArchiveBackend::new);
        if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            big.add_search_path(zh);
        }
        big.add_search_path(base);
        big.init();
    }
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    renderer.ensure_authored_texture_loaded("EXCloud01.tga");
    assert!(renderer.retail_field_textures.contains("EXCloud01.tga"), "retail EXCloud01 missing");
    let size = Extent3d { width: 512, height: 256, depth_or_array_layers: 1 };
    let color = device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format, usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC, view_formats: &[],
    });
    let depth = device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format: ww3d_gpu::SCENE_DEPTH_FORMAT, usage: TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
    });
    let projection = Mat4::orthographic_rh(-60., 60., -30., 30., -30., 30.).to_cols_array_2d();
    let mut render = |lifetime_left: u32, classic| {
        let mut template = ParticleSystemTemplate::new("StructureTransitionLargeSmoke".into());
        if classic { template.field_shader = FieldShader::Classic; }
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Alpha;
        info.particle_type_name = "EXCloud01.tga".into();
        info.is_ground_aligned = false;
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        for (i, personality) in [3u32, 11, 47, 102].into_iter().enumerate() {
            let mut particle = Particle::new(&ParticleInfo::default(), personality, 60);
            particle.lifetime = 200;
            particle.lifetime_left = lifetime_left;
            particle.position = Vec3::new(-45. + 30. * i as f32, 0., 0.);
            particle.size = 24.;
            particle.color = [0.62, 0.58, 0.55];
            particle.alpha = 0.85;
            system.push_particle(particle);
        }
        let uniforms = ParticleUniforms { source_z_up: 1, projection_matrix: projection, ..Default::default() };
        let mut frame = ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |lo, _| lo);
        frame.scatter.index();
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()), depth_slice: None, resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(Color { r: 0.35, g: 0.42, b: 0.5, a: 1. }), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations { load: LoadOp::Clear(1.), store: StoreOp::Store }),
                    stencil_ops: None,
                }), ..Default::default()
            });
            renderer.render_prepared_particles(&mut pass, &frame);
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None, size: 512 * 1024, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(color.as_image_copy(), TexelCopyBufferInfo {
            buffer: &buffer, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2048), rows_per_image: None },
        }, size);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    };
    let directory = std::env::var_os("GENERALS_SMOKE_REVIEW_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp/smoke-review"));
    std::fs::create_dir_all(&directory).unwrap();
    for remaining in [170u32, 100, 40] {
        let pixels = render(remaining, false);
        image::save_buffer(directory.join(format!("smoke-personalities-{remaining}.png")), &pixels, 512, 256, image::ColorType::Rgba8).unwrap();
    }
    let classic = render(100, true);
    image::save_buffer(directory.join("smoke-personalities-100-classic.png"), &classic, 512, 256, image::ColorType::Rgba8).unwrap();

    // Repetition is measurable: compare the four strips pairwise. Classic
    // renders the authored sprite four times literally unchanged — zero
    // diversity is the retail baseline the row complains about. Enhanced
    // smoke draws its silhouette and shading from per-personality noise, so
    // most of the visible content differs between any two puffs.
    let strips = |pixels: &[u8]| {
        let mut out = Vec::new();
        for k in 0..4usize {
            let x0 = k * 128;
            let mut strip = Vec::new();
            for y in 40..216usize {
                for x in x0 + 20..x0 + 108 {
                    let i = (y * 512 + x) * 4;
                    strip.push((pixels[i], pixels[i + 1], pixels[i + 2]));
                }
            }
            out.push(strip);
        }
        out
    };
    let diversity = |pixels: &[u8]| {
        let strips = strips(pixels);
        let mut total = 0u64;
        let mut pairs = 0u32;
        for a in 0..4 {
            for b in a + 1..4 {
                pairs += 1;
                for i in 0..strips[0].len() {
                    let (x, y) = (strips[a][i], strips[b][i]);
                    total += u64::from(x.0.abs_diff(y.0))
                        + u64::from(x.1.abs_diff(y.1))
                        + u64::from(x.2.abs_diff(y.2));
                }
            }
        }
        total / pairs.max(1) as u64
    };
    let backdrop = [89u8, 107, 128];
    let signal = |pixels: &[u8]| {
        let mut total = 0u64;
        let mut count = 0u64;
        for y in 40..216usize {
            for x in 20..108usize {
                let i = (y * 512 + x) * 4;
                total += (0..3).map(|c| pixels[i + c].abs_diff(backdrop[c]) as u64).sum::<u64>();
                count += 1;
            }
        }
        total / count.max(1)
    };
    let young = render(170, false);
    let mid = render(100, false);
    assert_eq!(mid, render(100, false), "enhanced smoke is deterministic");
    let mid_diversity = diversity(&mid) as f64 / signal(&mid).max(1) as f64;
    let young_diversity = diversity(&young) as f64 / signal(&young).max(1) as f64;
    assert_eq!(diversity(&classic), 0, "classic repetition is the invariant retail baseline");
    assert!(
        mid_diversity > 0.35,
        "any two enhanced puffs differ across most of their visible content: {mid_diversity:.2}"
    );
    assert!(
        young_diversity > 0.35,
        "young puffs are just as diverse as mid-life ones: {young_diversity:.2}"
    );
}
