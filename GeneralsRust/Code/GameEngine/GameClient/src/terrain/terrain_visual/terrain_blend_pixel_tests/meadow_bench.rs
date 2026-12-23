//! Measure identical 4K terrain passes in alternating order. No window,
//! simulation, asset loading, texture readback or presentation in the sample.
use super::*;

#[test]
#[ignore = "requires GPU timestamps, run alone with --ignored --nocapture"]
fn meadow_4k_gpu_cost() {
    measure_meadow(Comparison::Blades);
}

#[test]
#[ignore = "requires GPU timestamps, run alone with --ignored --nocapture"]
fn meadow_4k_single_top_cost() {
    measure_meadow(Comparison::SingleTop);
}

#[test]
#[ignore = "requires GPU timestamps, run alone with --ignored --nocapture"]
fn meadow_4k_marked_cost() {
    measure_meadow(Comparison::Marked);
}

enum Comparison {
    Blades,
    SingleTop,
    Marked,
}

fn measure_meadow(comparison: Comparison) {
    use flow_grid::GroundActivity;
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TIMESTAMP_QUERY,
        ..Default::default()
    }))
    .expect("meadow benchmark requires timestamp queries");
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let classes = [(
        TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 1,
            width: 1,
            name: "Grass".into(),
        },
        [70, 140, 55],
    )];
    let mut visual = live_terrain_visual(
        &device,
        &queue,
        &classes,
        HeightMap::new(64, 64, 0., 10.),
        0.7,
    );
    visual.set_surface_detail(true, false);
    let camera = Mat4::from_cols_array_2d(&[
        [1. / 240., 0., 0., 0.],
        [0., 0.005, -0.002, 0.],
        [0., 1. / 180., 0., 0.],
        [-320. / 240., -320. / 180., 0.5, 1.],
    ]);
    // At distance, keep the ground but allocate no invisible blade buffers.
    let mut far = camera;
    far.y_axis.y = 0.0005;
    let wind = [1., 0., 0.4, 0.18];
    render_terrain_in_wind(&device, &queue, &mut visual, far, 256, 256, wind);
    let distant = visual.visible_ground();
    assert!(!distant.visible.is_empty());
    assert!(distant.meadow.is_empty());
    assert!(visual.chunk_meshes.values().filter_map(|m| m.meadow.as_ref())
        .all(|patch| patch.work.get().is_none()));
    // Upload the live chunk meshes and camera once before measuring.
    let computed = render_terrain_in_wind(
        &device,
        &queue,
        &mut visual,
        camera,
        256,
        256,
        [1., 0., 0.4, 0.18],
    );
    assert!(visual.chunk_meshes.values().any(|m|
        m.meadow.as_ref().is_some_and(|patch| patch.work.get().is_some())));
    assert!(visual.visible_ground().visible.iter()
        .all(|id| visual.ground_activity(visual.chunk_meshes[id].light_bounds.as_ref()) == GroundActivity::Undisturbed));
    assert!(visual.visible_ground().visible.iter().any(|id|
        visual.chunk_meshes[id].batches.iter().any(|batch| batch.single_top)));
    // Force the uncached shader across the entire image with a neutral binding.
    // Do this both for the first frame and after a local impact rebinds relief.
    let reference = |visual: &mut TerrainVisualImpl| {
        let layout = visual.ground_memory_layout(&device);
        let neutral = TerrainVisualImpl::ground_memory_words(&device, "Uncached terrain", 4);
        let lattice = visual.ground_memory_gpu.lattice.replace(neutral).unwrap();
        assert!(lattice.size() > 16, "the measured pass must use a resident lattice");
        visual.bind_foundations(&device, &layout);
        let single = visual.single_top_pipelines.take().unwrap();
        let general = visual.terrain_pipeline.clone().unwrap();
        let forced = visual.terrain_pipeline.as_mut().unwrap();
        forced.undisturbed = general.wake.clone();
        forced.marked = general.wake.clone();
        let image = render_terrain_in_wind(&device, &queue, visual, camera, 256, 256, wind);
        visual.terrain_pipeline = Some(general);
        visual.single_top_pipelines = Some(single);
        visual.ground_memory_gpu.lattice = Some(lattice);
        visual.bind_foundations(&device, &layout);
        image
    };
    let full = reference(&mut visual);
    let changed = computed.iter().zip(&full).filter(|(a, b)| a != b).count();
    assert_eq!(changed, 0, "undisturbed shading changed meadow pixels");
    // A local impact must restore live marks immediately on the affected
    // chunks while the rest of the same draw can still use the fast path.
    let mut field = generals_sim::environment::EnvironmentField::new(Vec2::ZERO, 640., 640.);
    field.blast(Vec2::new(205., 205.), 38., 1.);
    field.crater(Vec2::new(205., 205.), 30., 1.);
    visual.sync_ground_memory(Some(&field));
    let mixed = render_terrain_in_wind(&device, &queue, &mut visual, camera, 256, 256, wind);
    let ground = visual.visible_ground();
    let active = ground.visible.iter().filter(|id|
        visual.ground_activity(visual.chunk_meshes[*id].light_bounds.as_ref()) == GroundActivity::Marked).count();
    assert!(active > 0 && active < ground.visible.len(), "active {active}/{}", ground.visible.len());
    assert!(mixed != computed, "impact has no visible effect");
    assert!(mixed == reference(&mut visual), "mixed shading disagrees with the full terrain pipeline");
    visual.sync_ground_memory(None);
    let compute = visual.meadow_compute.take().unwrap();
    let inline = render_terrain_in_wind(&device, &queue, &mut visual, camera, 256, 256, [1., 0., 0.4, 0.18]);
    let differing = computed.iter().zip(&inline).filter(|(a,b)| a.abs_diff(**b) > 1).count();
    assert!(differing < computed.len() / 1000, "meadow poses changed {differing} color channels");
    visual.meadow_compute = Some(compute);
    if matches!(comparison, Comparison::Marked) {
        for x in (20..620).step_by(90) {
            for z in (20..620).step_by(90) {
                let at = Vec2::new(x as f32, z as f32);
                field.blast(at, 42., 0.85);
                field.crater(at, 24., 1.);
            }
        }
        visual.sync_ground_memory(Some(&field));
        let marked = render_terrain_in_wind(&device, &queue, &mut visual, camera, 256, 256, wind);
        assert!(visual.visible_ground().visible.iter().all(|id|
            visual.ground_activity(visual.chunk_meshes[id].light_bounds.as_ref()) == GroundActivity::Marked));
        assert!(marked == reference(&mut visual), "marked ground differs from full shading");
    }
    let target = |format| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 3840,
                    height: 2160,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let color = target(wgpu::TextureFormat::Bgra8Unorm);
    let depth = target(TERRAIN_PIPELINES_DEPTH_FORMAT);
    const COUNT: u32 = 48;
    let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
        label: None,
        ty: wgpu::QueryType::Timestamp,
        count: 2 * COUNT,
    });
    let size = u64::from(COUNT) * 16;
    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    use wgpu::BufferUsages as Usage;
    let resolved = buffer(Usage::QUERY_RESOLVE | Usage::COPY_SRC);
    let readback = buffer(Usage::MAP_READ | Usage::COPY_DST);
    let mut encoder = device.create_command_encoder(&Default::default());
    let blades = visual.meadow_pipeline.take().unwrap();
    let single = visual.single_top_pipelines.take().unwrap();
    let general = visual.terrain_pipeline.clone().unwrap();
    let enabled = |i: u32| matches!(i % 4, 1 | 2);
    for i in 0..COUNT {
        // Vary one factor at a time. Comparing material paths keeps every
        // blade and its compute work in both sides of the pair.
        let draw_blades = !matches!(comparison, Comparison::Blades) || enabled(i);
        visual.meadow_pipeline = draw_blades.then(|| blades.clone());
        let mut top = single.clone();
        let mut mixed = general.clone();
        if matches!(comparison, Comparison::Marked) && !enabled(i) {
            mixed.marked = mixed.wake.clone();
            top.marked = top.wake.clone();
        }
        visual.terrain_pipeline = Some(mixed);
        visual.single_top_pipelines = (!matches!(comparison, Comparison::SingleTop) || enabled(i))
            .then_some(top);
        // Include the pose dispatch in the same interval as the native
        // terrain draw. The no-grass variant opens only a render pass.
        let ground = visual.prepare_ground(
            &mut encoder,
            Some(wgpu::ComputePassTimestampWrites {
                query_set: &queries,
                beginning_of_pass_write_index: Some(i * 2),
                end_of_pass_write_index: None,
            }),
        );
        assert_eq!(ground.blades, draw_blades);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("4K meadow"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                query_set: &queries,
                beginning_of_pass_write_index: (!ground.blades).then_some(i * 2),
                end_of_pass_write_index: Some(i * 2 + 1),
            }),
            ..Default::default()
        });
        visual.record_native_terrain_ground(&mut pass, true, ground);
    }
    encoder.resolve_query_set(&queries, 0..COUNT * 2, &resolved, 0);
    encoder.copy_buffer_to_buffer(&resolved, 0, &readback, 0, size);
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(20)),
        })
        .unwrap();
    rx.recv().unwrap().unwrap();
    let data = readback.slice(..).get_mapped_range().unwrap();
    let stamps: &[u64] = bytemuck::cast_slice(&data);
    // Metal can return disjoint timestamps. Drop both sides of the pair so
    // invalid counters never turn into huge durations or bias one variant.
    let ms = f64::from(queue.get_timestamp_period()) / 1e6;
    let mut samples = [Vec::new(), Vec::new()];
    for (i, pair) in stamps.chunks_exact(4).enumerate().skip(4) {
        if pair.iter().any(|&v| v == 0 || v == u64::MAX) || pair[1] <= pair[0] || pair[3] <= pair[2]
        {
            continue;
        }
        let first = usize::from(enabled(2 * i as u32));
        samples[first].push((pair[1] - pair[0]) as f64 * ms);
        samples[1 - first].push((pair[3] - pair[2]) as f64 * ms);
    }
    for (on, times) in samples.iter_mut().enumerate() {
        times.sort_by(f64::total_cmp);
        let n = times.len();
        assert!(n >= 10, "only {n} valid 4K timestamp pairs");
        eprintln!(
            "3840x2160 {}={} pairs={n}/20 median={:.3}ms p95={:.3}ms",
            match comparison {
                Comparison::Blades => "blades",
                Comparison::SingleTop => "single_top",
                Comparison::Marked => "marked",
            },
            on == 1,
            (times[(n - 1) / 2] + times[n / 2]) / 2.,
            times[(95 * n).div_ceil(100) - 1]
        );
    }
}
