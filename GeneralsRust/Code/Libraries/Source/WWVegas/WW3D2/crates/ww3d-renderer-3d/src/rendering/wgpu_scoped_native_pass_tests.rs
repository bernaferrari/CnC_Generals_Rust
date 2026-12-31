use super::*;

fn frame_sort_mesh(name: &str, triangle_sort: bool) -> Arc<MeshClass> {
    use crate::material_system::{MaterialPassClass, VertexMaterialClass};
    use crate::rendering::mesh_system::{MeshGeometryClass, MeshModelClass};
    use ww3d_core::w3d_format::{W3dTriangleStruct, W3dVectorStruct};

    let mut model = MeshModelClass::new(name);
    model.vertices = [(-1.0, -1.0, -3.0), (1.0, -1.0, -3.0), (0.0, 1.0, -3.0)]
        .into_iter()
        .map(|(x, y, z)| W3dVectorStruct { x, y, z })
        .collect();
    model.triangles = vec![W3dTriangleStruct {
        vindex: [0, 1, 2],
        attributes: 0,
        normal: W3dVectorStruct { x: 0.0, y: 0.0, z: 1.0 },
        distance: 0.0,
    }];
    model.vertex_count = 3;
    model.index_count = 3;
    model.set_flag(MeshGeometryClass::SORT, triangle_sort);
    let mut material = VertexMaterialClass::new("frame-sort");
    material.diffuse = glam::Vec3::ONE;
    material.specular = glam::Vec3::ZERO;
    let mut pass = MaterialPassClass::new();
    pass.vertex_material = Some(Arc::new(material));
    pass.shader = crate::rendering::shader_system::shader::ShaderClass::get_alpha_shader();
    model.material_passes.push(pass);
    let mut mesh = MeshClass::new();
    mesh.model = Some(Arc::new(model));
    Arc::new(mesh)
}

fn authored_static_mesh(name: &str, level: u32, color: glam::Vec3) -> Arc<MeshClass> {
    let mut mesh = frame_sort_mesh(name, false);
    let model = Arc::get_mut(Arc::get_mut(&mut mesh).unwrap().model.as_mut().unwrap()).unwrap();
    model.sort_level = level;
    let material = Arc::get_mut(model.material_passes[0].vertex_material.as_mut().unwrap()).unwrap();
    material.diffuse = color;
    material.emissive = color;
    material.opacity = 0.5;
    mesh
}

fn static_sort_pixel_readback(renderer: &mut WgpuMainRenderer) -> wgpu::Buffer {
    let buffer = renderer.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("static-sort-public-call-pixel"),
        size: 256,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let destination = buffer.clone();
    renderer.enqueue_frame_work(FramePhase::Overlay2D, move |frame| {
        let (texture, encoder) = frame.color_texture_and_encoder();
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 8, y: 8, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &destination,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        Ok(())
    });
    buffer
}

fn mapped_static_sort_pixel(renderer: &WgpuMainRenderer, buffer: &wgpu::Buffer) -> [u8; 4] {
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| sender.send(result).unwrap());
    renderer.device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
    receiver.recv().unwrap().unwrap();
    let bytes = buffer.slice(..).get_mapped_range().unwrap();
    let pixel = bytes[..4].try_into().unwrap();
    drop(bytes);
    buffer.unmap();
    pixel
}

// Both exit policies bypass the ordinary static-sort flush. Keep a second
// renderer's pending mesh alive while abandoning the first one's submission,
// then drive real GPU draws to prove only the receiving frame was discarded.
#[test]
#[ignore = "requires a native GPU; run explicitly with --include-ignored"]
fn failed_or_skipped_scene_discards_only_its_frame_sorting() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).expect("native GPU");
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let mut peer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let mesh = frame_sort_mesh("abandoned", false);
    let peer_mesh = frame_sort_mesh("peer", false);
    let state = engine.lock().frame_submit_state();

    for skip_scene in [false, true] {
        renderer.begin_frame().unwrap();
        // Check lifetime before begin_frame can hide a stale queue by resetting it.
        let submitted = frame_sort_mesh("abandoned-direct", false);
        let weak = Arc::downgrade(&submitted);
        renderer.renderer.lock().unwrap().queue_mesh(submitted).unwrap();
        renderer.ww3d.add_to_static_sort_list(Arc::clone(&mesh), 1).unwrap();
        peer.ww3d.add_to_static_sort_list(Arc::clone(&peer_mesh), 1).unwrap();
        renderer.enqueue_frame_work(FramePhase::Terrain, |_| {
            Err(RendererError::InvalidOperation("expected terrain failure".into()))
        });
        let before = ww3d_engine::total_owned_submits(&state.lock());
        let result = renderer.end_frame_with_scene_policy(skip_scene, None);
        if skip_scene {
            result.unwrap();
        } else {
            assert!(format!("{:?}", result.unwrap_err()).contains("expected terrain failure"));
        }
        assert_eq!(ww3d_engine::total_owned_submits(&state.lock()), before + 1);
        assert!(!ww3d_engine::frame_is_active(&state.lock()));
        assert!(mesh_system::StaticSortManager::snapshot_static_sort_list(&renderer.renderer_3d).is_none());
        assert!(mesh_system::StaticSortManager::snapshot_static_sort_list(&peer.renderer_3d).is_some());
        assert!(weak.upgrade().is_none(), "retained abandoned mesh, skip={skip_scene}");

        renderer.begin_frame().unwrap();
        renderer.end_frame().unwrap();
        assert_eq!(renderer.stats().meshes_rendered, 0, "frame N+1 must not draw frame N's mesh");
        assert_eq!(renderer.stats().draw_calls, 0);
        peer.begin_frame().unwrap();
        peer.end_frame().unwrap();
        assert_eq!(peer.stats().meshes_rendered, 1, "the peer still draws its own mesh");
        assert!(peer.stats().draw_calls > 0);

        // New commands are for the next receiving frame. A stray end without
        // begin must not discard them.
        renderer.ww3d.add_to_static_sort_list(Arc::clone(&mesh), 1).unwrap();
        assert!(renderer.end_frame().is_err());
        renderer.begin_frame().unwrap();
        renderer.end_frame().unwrap();
        assert_eq!(renderer.stats().meshes_rendered, 1);
    }
    engine.lock().device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
}

#[test]
#[ignore = "requires a native GPU supporting two headless devices; run explicitly with --include-ignored"]
fn abandoned_scene_discards_already_recorded_triangle_batches() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).expect("native GPU");
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let peer_engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).expect("peer native GPU");
    let mut peer = WgpuMainRenderer::from_engine(peer_engine.clone(), Default::default()).unwrap();
    let peer_mesh = frame_sort_mesh("peer-triangle-batches", true);
    let mesh = frame_sort_mesh("recorded-before-failure", true);
    for skip_scene in [false, true] {
        peer.begin_frame().unwrap();
        peer.renderer.lock().unwrap().queue_mesh(Arc::clone(&peer_mesh)).unwrap();
        let mut peer_frame = peer.pending_frame.take().unwrap();
        peer.record_mesh_flush(&mut peer_frame, Some(wgpu::Color::BLACK)).unwrap();
        peer.pending_frame = Some(peer_frame);
        let peer_batches = peer.renderer.lock().unwrap().mesh_render_manager.sorted_batch_count();
        assert!(peer_batches > 0);
        renderer.begin_frame().unwrap();
        renderer.renderer.lock().unwrap().queue_mesh(Arc::clone(&mesh)).unwrap();
        if skip_scene {
            let mut frame = renderer.pending_frame.take().unwrap();
            renderer.record_mesh_flush(&mut frame, Some(wgpu::Color::BLACK)).unwrap();
            renderer.pending_frame = Some(frame);
            assert!(renderer.renderer.lock().unwrap().mesh_render_manager.sorted_batch_count() > 0);
        } else {
            let handle = renderer.renderer_handle();
            renderer.enqueue_frame_work(FramePhase::Terrain, move |frame| {
                // Fail after real mesh recording has produced triangle batches,
                // before the main renderer can reach its Sorted phase.
                let mut scene = handle.lock().unwrap();
                scene.render_frame(frame, Some(wgpu::Color::BLACK), None)?;
                assert!(scene.mesh_render_manager.sorted_batch_count() > 0);
                Err(RendererError::InvalidOperation("expected scene failure".into()))
            });
        }
        let result = renderer.end_frame_with_scene_policy(skip_scene, None);
        if skip_scene {
            result.unwrap();
        } else {
            assert!(format!("{:?}", result.unwrap_err()).contains("expected scene failure"));
        }
        assert_eq!(renderer.renderer.lock().unwrap().mesh_render_manager.sorted_batch_count(), 0);
        assert_eq!(peer.renderer.lock().unwrap().mesh_render_manager.sorted_batch_count(), peer_batches);
        assert!(peer.has_active_frame());
        peer.end_frame().unwrap();
        assert_eq!(peer.renderer.lock().unwrap().mesh_render_manager.sorted_batch_count(), 0);
        renderer.begin_frame().unwrap();
        renderer.end_frame().unwrap();
        assert_eq!(renderer.stats().draw_calls, 0);
    }
    engine.lock().device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
    peer_engine.lock().device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
}

// This exercises native wgpu submission, not a simulated callback queue. It
// needs an adapter that can create two headless devices; on Metal it also
// crosses the historical command-buffer exhaustion threshold. Periodic waits
// bound legitimate in-flight GPU work, rather than relying on driver speed.
#[test]
#[ignore = "requires a native GPU supporting two headless devices; run explicitly with --include-ignored"]
fn repeated_completion_errors_submit_and_do_not_disturb_a_peer_world() {
    let config = ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    };
    let engine = ww3d_engine::init_headless_blocking(config).expect("first GPU device");
    let peer_engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).expect("second GPU device");
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let mut peer = WgpuMainRenderer::from_engine(peer_engine.clone(), Default::default()).unwrap();
    let state = engine.lock().frame_submit_state();
    let peer_state = peer_engine.lock().frame_submit_state();
    let initial = ww3d_engine::total_owned_submits(&state.lock());
    let peer_initial = ww3d_engine::total_owned_submits(&peer_state.lock());
    let (send, recv) = std::sync::mpsc::channel();
    let mut completions = 0;
    for index in 0..4100 {
        let before = send.clone();
        renderer.enqueue_frame_work(FramePhase::Overlay2D, move |_| {
            before.send(0).unwrap();
            Err(RendererError::InvalidOperation("expected post work failure".into()))
        });
        let after = send.clone();
        renderer.enqueue_frame_work(FramePhase::Overlay2D, move |_| {
            after.send(1).unwrap();
            Ok(())
        });
        let peer_active = index % 32 == 0;
        if peer_active {
            peer.begin_frame().unwrap();
        }
        renderer.begin_frame().unwrap();
        let mut complete = |_: &mut ww3d_engine::RenderFrame| {
            completions += 1;
            Err(RendererError::InvalidOperation("expected completion failure".into()))
        };
        let err = renderer.end_frame_with_post_render(Some(&mut complete)).unwrap_err();
        assert!(format!("{err:?}").contains("expected completion failure"));
        assert_eq!(recv.try_iter().collect::<Vec<_>>(), [0, 1]);
        assert!(!ww3d_engine::frame_is_active(&state.lock()));
        assert_eq!(ww3d_engine::frame_is_active(&peer_state.lock()), peer_active);
        assert_eq!(ww3d_engine::total_owned_submits(&state.lock()) - initial, index + 1);
        if peer_active {
            peer.end_frame().unwrap();
            engine.lock().device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
            peer_engine.lock().device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
        }
    }
    assert_eq!(completions, 4100);
    assert_eq!(ww3d_engine::total_owned_submits(&peer_state.lock()) - peer_initial, 129);
    engine.lock().device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
}

// A picture is a headless observer of the same publication decision as
// a window drawable. A failed frame must still submit its owned commands.
fn request_picture(engine: &ww3d_engine::SharedEngine) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (send, receive) = std::sync::mpsc::channel();
    engine.lock().hand_picture(Box::new(move |_, _, pixels| send.send(pixels).unwrap()));
    receive
}

fn paint_recovery_frame(renderer: &mut WgpuMainRenderer) {
    renderer.begin_frame().unwrap();
    renderer.end_frame_with_post_render(Some(&mut |frame| {
        frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
            color: wgpu::Color::RED,
            depth: 1.,
        });
        Ok(())
    })).unwrap();
}

fn assert_recovery_frame_captured(
    engine: &ww3d_engine::SharedEngine,
    picture: std::sync::mpsc::Receiver<Vec<u8>>,
) {
    let mut engine = engine.lock();
    engine.device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
    // A later frame polls the completed readback.
    let frame = engine.begin_render().unwrap();
    engine.end_render(frame).unwrap();
    drop(engine);
    let pixels = picture.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(pixels, [255u8, 0, 0, 255].repeat(16 * 16));
}

#[test]
#[ignore = "requires a native GPU; run explicitly with --include-ignored"]
fn failed_scene_and_completion_submit_without_publishing() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).unwrap();
    let state = engine.lock().frame_submit_state();
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    for fail_scene in [true, false] {
        renderer.begin_frame().unwrap();
        renderer.end_frame().unwrap();
        let picture = request_picture(&engine);
        let before = ww3d_engine::total_owned_submits(&state.lock());
        if fail_scene {
            renderer.enqueue_frame_work(FramePhase::Terrain, |_| {
                Err(RendererError::InvalidOperation("failed terrain".into()))
            });
        }
        renderer.begin_frame().unwrap();
        let mut completed = false;
        let mut complete = |frame: &mut ww3d_engine::RenderFrame| {
            completed = true;
            frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                color: wgpu::Color::BLUE,
                depth: 1.,
            });
            if fail_scene {
                Ok(())
            } else {
                Err(RendererError::InvalidOperation("failed completion".into()))
            }
        };
        assert!(renderer.end_frame_with_post_render(Some(&mut complete)).is_err());
        assert_eq!(completed, !fail_scene, "failed terrain advanced scene history");
        assert!(renderer.last_window_frame_output().is_none());
        assert!(!ww3d_engine::frame_is_active(&state.lock()));
        assert_eq!(ww3d_engine::total_owned_submits(&state.lock()), before + 1);
        paint_recovery_frame(&mut renderer);
        assert_eq!(renderer.last_window_frame_output(), Some(WindowFrameOutput::Offscreen));
        assert_recovery_frame_captured(&engine, picture);
    }
}

#[test]
#[ignore = "requires a native GPU; run explicitly with --include-ignored"]
fn dropping_an_acquired_renderer_finishes_only_its_own_frame() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).unwrap();
    let mut owner = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let mut peer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let state = engine.lock().frame_submit_state();
    let initial = ww3d_engine::total_owned_submits(&state.lock());
    owner.begin_frame().unwrap();
    let runtime = Arc::clone(&owner.renderer_3d);
    let mesh = frame_sort_mesh("drop-owned-frame", false);
    owner.ww3d.add_to_static_sort_list(mesh, 1).unwrap();
    assert!(peer.begin_frame().is_err());
    let picture = request_picture(&engine);
    drop(owner);
    assert!(mesh_system::StaticSortManager::snapshot_static_sort_list(&runtime).is_none());
    assert!(!ww3d_engine::frame_is_active(&state.lock()));
    assert_eq!(ww3d_engine::total_owned_submits(&state.lock()) - initial, 1);
    paint_recovery_frame(&mut peer);
    assert_eq!(ww3d_engine::total_owned_submits(&state.lock()) - initial, 2);
    assert_recovery_frame_captured(&engine, picture);
}

#[test]
#[ignore = "requires a native GPU; run explicitly with --include-ignored"]
fn renderer_prepare_failure_releases_its_acquired_frame() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let mesh = frame_sort_mesh("prepare-failure", false);
    renderer.ww3d.add_to_static_sort_list(mesh, 1).unwrap();
    let handle = renderer.renderer.clone();
    let _ = std::thread::spawn(move || {
        let _guard = handle.lock().unwrap();
        panic!("poison renderer mutex");
    }).join();
    let state = engine.lock().frame_submit_state();
    let initial = ww3d_engine::total_owned_submits(&state.lock());
    let picture = request_picture(&engine);
    assert!(renderer.begin_frame().is_err());
    assert!(mesh_system::StaticSortManager::snapshot_static_sort_list(&renderer.renderer_3d).is_none());
    assert!(!ww3d_engine::frame_is_active(&state.lock()));
    assert_eq!(ww3d_engine::total_owned_submits(&state.lock()) - initial, 1);
    let mut peer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    paint_recovery_frame(&mut peer);
    assert_recovery_frame_captured(&engine, picture);
}

#[test]
#[ignore = "requires a native GPU; run explicitly with --include-ignored"]
fn repeated_native_post_frame_failures_finish_and_submit_each_frame() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    })
    .unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let mut failures = 0;
    let mut native = |kind, _: &mut ww3d_engine::RenderFrame| {
        assert_eq!(kind, ScopedNativePass::ClientEffects);
        failures += 1;
        Err(RendererError::InvalidOperation(
            "expected missing effect frame".into(),
        ))
    };
    let initial_submits = ww3d_engine::total_owned_submits(&engine.lock().frame_submit_state().lock());
    for _ in 0..4100 {
        renderer.enqueue_scoped_native_pass(FramePhase::Particles, ScopedNativePass::ClientEffects);
        renderer.begin_frame().unwrap();
        renderer
            .end_frame_with_scoped_native_passes(false, None, Some(&mut native))
            .unwrap();
        assert!(!ww3d_engine::frame_is_active(&engine.lock().frame_submit_state().lock()));
    }
    drop(native);
    assert_eq!(failures, 4100);
    assert_eq!(ww3d_engine::total_owned_submits(&engine.lock().frame_submit_state().lock()) - initial_submits, 4100);
    drop(renderer);
    drop(engine);
}

#[test]
#[ignore = "requires a native GPU; run explicitly with --include-ignored"]
fn scoped_native_passes_keep_callback_positions_and_borrow_only_the_driving_frame() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    })
    .unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let (send, recv) = std::sync::mpsc::channel();
    // Submit effects first. They still follow water and preserve the
    // submission order of markers and callbacks within their own phase.
    renderer.enqueue_native_pass(ScopedNativePass::ClientEffects);
    let between = send.clone();
    renderer.enqueue_frame_work(FramePhase::Particles, move |_| {
        between.send("between effects").unwrap();
        Ok(())
    });
    renderer.enqueue_native_pass(ScopedNativePass::ClientEffects);
    let first = send.clone();
    renderer.enqueue_frame_work(FramePhase::Terrain, move |_| {
        first.send("pre-before").unwrap();
        Ok(())
    });
    renderer.enqueue_scoped_native_pass(FramePhase::Terrain, ScopedNativePass::TerrainGround);
    let second = send.clone();
    renderer.enqueue_frame_work(FramePhase::Terrain, move |_| {
        second.send("pre-after").unwrap();
        Ok(())
    });
    renderer.enqueue_native_pass(ScopedNativePass::ProjectedDecalShadows);
    renderer.enqueue_scoped_native_pass(FramePhase::Trees, ScopedNativePass::TerrainTrees);
    let occluded = send.clone();
    renderer.enqueue_frame_work(FramePhase::OccludedStencil, move |_| {
        occluded.send("occluded").unwrap();
        Ok(())
    });
    let stencil = send.clone();
    renderer.enqueue_frame_work(FramePhase::StencilShadows, move |_| {
        stencil.send("stencil").unwrap();
        Ok(())
    });
    let third = send.clone();
    renderer.enqueue_frame_work(FramePhase::StaticSort, move |_| {
        third.send("post-before").unwrap();
        Ok(())
    });
    renderer.enqueue_native_pass(ScopedNativePass::TerrainWater);
    let fourth = send.clone();
    renderer.enqueue_frame_work(FramePhase::StaticSort, move |_| {
        fourth.send("post-after").unwrap();
        Ok(())
    });
    let mut native_count = 0;
    let mut scoped = |kind, _: &mut ww3d_engine::RenderFrame| {
        native_count += 1;
        send.send(match kind {
            ScopedNativePass::TerrainGround => "ground",
            ScopedNativePass::TerrainTrees => "trees",
            ScopedNativePass::ProjectedDecalShadows => "projected shadows",
            ScopedNativePass::TerrainWater => "water",
            ScopedNativePass::ClientEffects => "effects",
        })
        .unwrap();
        Ok(())
    };
    renderer.begin_frame().unwrap();
    renderer
        .end_frame_with_scoped_native_passes(false, None, Some(&mut scoped))
        .unwrap();
    assert_eq!(
        recv.try_iter().collect::<Vec<_>>(),
        [
            "pre-before",
            "ground",
            "pre-after",
            "projected shadows",
            "occluded",
            "trees",
            "stencil",
            "post-before",
            "water",
            "post-after",
            "effects",
            "between effects",
            "effects"
        ]
    );
    renderer.begin_frame().unwrap();
    renderer
        .end_frame_with_scoped_native_passes(false, None, Some(&mut scoped))
        .unwrap();
    assert!(recv.try_iter().next().is_none());
    renderer.enqueue_scoped_native_pass(FramePhase::Terrain, ScopedNativePass::TerrainGround);
    renderer.enqueue_native_pass(ScopedNativePass::ProjectedDecalShadows);
    renderer.enqueue_native_pass(ScopedNativePass::TerrainWater);
    renderer.begin_frame().unwrap();
    renderer
        .end_frame_with_scoped_native_passes(true, None, Some(&mut scoped))
        .unwrap();
    assert!(
        recv.try_iter().next().is_none(),
        "retained scene discards all scoped passes"
    );
    drop(scoped);
    assert_eq!(
        native_count, 6,
        "scoped handler never escapes its driving frame"
    );
    renderer.enqueue_scoped_native_pass(FramePhase::Terrain, ScopedNativePass::TerrainGround);
    renderer.begin_frame().unwrap();
    assert!(
        renderer.end_frame().is_err(),
        "required native pass has no substitute global owner"
    );
    assert!(!ww3d_engine::frame_is_active(&engine.lock().frame_submit_state().lock()));
    drop(renderer);
    drop(engine);
}

#[test]
#[ignore = "requires a native GPU; run explicitly with --include-ignored"]
fn frame_work_records_in_schedule_order_not_submission_order() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    })
    .unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let (send, recv) = std::sync::mpsc::channel();
    // Submit in reverse schedule order; recording must follow FRAME_SCHEDULE.
    for phase in FRAME_SCHEDULE.iter().rev().filter(|phase| !phase.is_builtin()) {
        let send = send.clone();
        let phase = *phase;
        renderer.enqueue_frame_work(phase, move |frame| {
            send.send((phase, frame.frame_index())).unwrap();
            Ok(())
        });
    }
    renderer.begin_frame().unwrap();
    renderer.end_frame().unwrap();
    let recorded: Vec<FramePhase> = recv.try_iter().map(|(phase, _)| phase).collect();
    let expected: Vec<FramePhase> = FRAME_SCHEDULE
        .iter()
        .copied()
        .filter(|phase| !phase.is_builtin())
        .collect();
    assert_eq!(recorded, expected);
    drop(renderer);
    drop(engine);
}

#[test]
fn scene_choices_and_jitter_are_independent() {
    use crate::rendering::post_process::{EdgeFilter, SceneEffects};
    let aa = SceneEffects::from_options(2, 0, 0);
    assert_eq!(aa.aa, EdgeFilter::Temporal);
    assert_eq!(aa.bloom + aa.occlusion, 0.);
    let preset = SceneEffects::from_options(-1, -1, -1);
    assert!(preset.bloom > 0. && preset.occlusion > 0.);
    let mut total = glam::Vec2::ZERO;
    for i in 0..8 {
        let p = aa.jitter(i, (3840., 2160.), glam::Mat4::IDENTITY);
        let offset = glam::Vec2::new(p.w_axis.x * 1920., p.w_axis.y * 1080.);
        assert!(offset.abs().max_element() < 0.5);
        total += offset;
    }
    assert!(total.length() < 1e-5);
}


#[test]
#[ignore = "requires a native GPU; run explicitly with --include-ignored"]
fn sorted_draw_reaches_overlay_with_identical_pixels_across_timing_samples() {
    use crate::rendering::mesh_system::MeshGeometryClass;

    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    })
    .unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine, Default::default()).unwrap();
    let mut mesh = authored_static_mesh("sorted", 0, glam::Vec3::X);
    let model = Arc::get_mut(Arc::get_mut(&mut mesh).unwrap().model.as_mut().unwrap()).unwrap();
    model.set_flag(MeshGeometryClass::SORT, true);

    let mut draw = |submit: bool| {
        renderer.begin_frame().unwrap();
        if submit {
            renderer.renderer.lock().unwrap().queue_mesh(mesh.clone()).unwrap();
        }
        let pixel = static_sort_pixel_readback(&mut renderer);
        renderer.end_frame().unwrap();
        mapped_static_sort_pixel(&renderer, &pixel)
    };
    let clear = draw(false);
    let expected = draw(true);
    assert_ne!(expected, clear);
    // Scene timing samples every 17th frame. The diagnostic pass split
    // must load the same color and depth as an uninterrupted scene pass.
    for _ in 0..17 {
        assert_eq!(draw(true), expected);
    }
    assert_eq!(draw(false), clear);
}

#[test]
#[ignore = "requires native GPU"]
fn missing_layer_receiver_cannot_publish_a_partial_scene() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).unwrap();
    let state = engine.lock().frame_submit_state();
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    for pass in [ScopedNativePass::TerrainTrees, ScopedNativePass::TerrainWater, ScopedNativePass::ClientEffects] {
        let before = ww3d_engine::total_owned_submits(&state.lock());
        let picture = request_picture(&engine);
        renderer.enqueue_native_pass(pass);
        renderer.begin_frame().unwrap();
        let mut completed = false;
        let result = renderer.end_frame_with_post_render(Some(&mut |_| {
            completed = true;
            Ok(())
        }));
        assert!(result.is_err(), "missing owner for {pass:?}");
        assert!(!completed);
        assert!(renderer.last_window_frame_output().is_none());
        assert!(!ww3d_engine::frame_is_active(&state.lock()));
        assert_eq!(ww3d_engine::total_owned_submits(&state.lock()), before + 1);
        paint_recovery_frame(&mut renderer);
        assert_recovery_frame_captured(&engine, picture);
    }
}

#[test]
#[ignore = "requires native GPU"]
fn host_repaints_without_capturing_failed_or_reused_scenes() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine.clone(), Default::default()).unwrap();
    let mut outcomes = Vec::new();
    for (skip, fail) in [(false, true), (false, false), (true, false)] {
        renderer.enqueue_native_pass(ScopedNativePass::TerrainWater);
        renderer.begin_frame().unwrap();
        let result = renderer.end_frame_with_scoped_native_passes(
            skip,
            Some(&mut |_, outcome| {
                outcomes.push(outcome);
                Ok(())
            }),
            Some(&mut |_, _| {
                assert!(!skip);
                if fail {
                    Err(RendererError::InvalidOperation("failed water".into()))
                } else {
                    Ok(())
                }
            }),
        );
        assert_eq!(result.is_err(), fail);
        assert_eq!(renderer.last_window_frame_output().is_none(), fail);
    }
    assert_eq!(outcomes, [SceneOutcome::Failed, SceneOutcome::Rendered, SceneOutcome::Retained]);
}

#[test]
#[ignore = "requires a native GPU"]
fn planned_view_survives_camera_changes_before_opaque_and_sorted() {
    use crate::rendering::mesh_system::MeshGeometryClass;
    use crate::rendering::shader_system::shader::ShaderClass;
    use glam::{Vec2, Vec3};

    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine, Default::default()).unwrap();
    let mut clipped = CameraClass::new();
    clipped.set_viewport(Vec2::ZERO, Vec2::new(0.25, 1.));
    let mut observed = Vec::new();
    let mut expected = Vec::new();
    for (sorted, change_at) in [(false, FramePhase::Terrain), (true, FramePhase::Translucent)] {
        let mut mesh = authored_static_mesh("planned-view", 0, Vec3::X);
        let model = Arc::get_mut(Arc::get_mut(&mut mesh).unwrap().model.as_mut().unwrap()).unwrap();
        if sorted {
            model.set_flag(MeshGeometryClass::SORT, true);
        } else {
            let pass = &mut model.material_passes[0];
            pass.shader = ShaderClass::get_opaque_shader();
            Arc::get_mut(pass.vertex_material.as_mut().unwrap()).unwrap().opacity = 1.;
        }
        let mut draw = |camera: Option<CameraClass>, change: bool| {
            renderer.begin_frame().unwrap();
            let handle = renderer.renderer_handle();
            if let Some(camera) = camera {
                handle.lock().unwrap().set_camera(camera);
            }
            handle.lock().unwrap().queue_mesh(mesh.clone()).unwrap();
            renderer.enqueue_frame_work(FramePhase::Terrain, |frame| {
                frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                    color: wgpu::Color::BLACK,
                    depth: 1.,
                });
                Ok(())
            });
            if change {
                let next = clipped.clone();
                renderer.enqueue_frame_work(change_at, move |_| {
                    handle.lock().unwrap().set_camera(next);
                    Ok(())
                });
            }
            let pixel = static_sort_pixel_readback(&mut renderer);
            renderer.end_frame().unwrap();
            mapped_static_sort_pixel(&renderer, &pixel)
        };
        let full = draw(Some(CameraClass::new()), false);
        let narrow = draw(Some(clipped.clone()), false);
        assert_ne!(full, narrow, "control must cover the center only in the full view");
        observed.push(draw(Some(CameraClass::new()), true));
        expected.push(full);
        assert_eq!(draw(None, false), narrow, "next frame must see the new camera");
    }
    assert_eq!(observed, expected, "late viewport replaced a planned draw");
}

#[test]
#[ignore = "requires a native GPU"]
fn planned_sun_and_depth_view_end_with_the_receiving_frame() {
    use crate::rendering::frame_graph::FrameGraphPreparedQueues;
    use crate::rendering::lighting_system::{LightClass, LightEnvironmentClass};
    use glam::{Mat4, Vec3};

    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    }).unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine, Default::default()).unwrap();
    let lighting = |direction| {
        let mut lights = LightEnvironmentClass::new();
        lights.lights.push(LightClass::directional(direction, Vec3::ONE, 1.));
        lights
    };
    let handle = renderer.renderer_handle();
    handle.lock().unwrap().set_light_environment(Some(lighting(-Vec3::Y)));
    for first in [true, false] {
        renderer.begin_frame().unwrap();
        let owner = handle.clone();
        renderer.enqueue_frame_work(FramePhase::Terrain, move |frame| {
            let mut scene = owner.lock().unwrap();
            let view = scene.frame_graph.planned_view().unwrap();
            let original = Arc::downgrade(&view.camera);
            if first {
                scene.set_light_environment(Some(lighting(Vec3::X)));
                scene.set_camera(CameraClass::new());
            }
            assert!(original.upgrade().is_some());
            frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                color: wgpu::Color::BLACK,
                depth: 1.,
            });
            Ok(())
        });
        let owner = handle.clone();
        renderer.enqueue_frame_work(FramePhase::OccludedStencil, move |_| {
            let scene = owner.lock().unwrap();
            assert!(scene.frame_graph.planned_view().is_none());
            let view = scene.frame_graph.recorded_view().unwrap();
            let sun = FrameGraphPreparedQueues::default().sun_shadows(view).direction;
            assert_eq!(sun, if first { -Vec3::Y } else { Vec3::X });
            let mut replay = scene.occlusion_render_info(7.).unwrap();
            assert!(Arc::ptr_eq(&replay.camera, &view.camera));
            let projection = view.camera.get_cached_projection_matrix();
            Arc::make_mut(&mut replay.camera).set_projection_matrix(Mat4::ZERO);
            assert_eq!(view.camera.get_cached_projection_matrix(), projection);
            assert_ne!(projection, Mat4::ZERO);
            Ok(())
        });
        renderer.end_frame().unwrap();
        let scene = handle.lock().unwrap();
        assert!(scene.frame_graph.planned_view().is_none());
        assert!(scene.frame_graph.recorded_view().is_none());
    }
}

#[path = "sun_occlusion_tests.rs"]
mod sun_occlusion_tests;

#[test]
#[ignore = "requires a native GPU"]
fn offset_tactical_view_matches_dx8_truncation_at_the_hud_edge() {
    use crate::rendering::shader_system::shader::ShaderClass;
    use glam::{Mat4, Vec2, Vec3};

    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 14,
        height: 14,
        ..Default::default()
    }).unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine, Default::default()).unwrap();
    let mut mesh = authored_static_mesh("viewport-edge", 0, Vec3::X);
    let inner = Arc::get_mut(&mut mesh).unwrap();
    inner.transform = Mat4::from_scale(Vec3::new(10., 10., 1.));
    let model = Arc::get_mut(inner.model.as_mut().unwrap()).unwrap();
    let material = &mut model.material_passes[0];
    material.shader = ShaderClass::get_opaque_shader();
    Arc::get_mut(material.vertex_material.as_mut().unwrap()).unwrap().opacity = 1.;
    let mut draw = |bottom: f32| {
        renderer.begin_frame().unwrap();
        let mut camera = CameraClass::new();
        camera.set_viewport(Vec2::new(0., 1. / 14.), Vec2::new(1., bottom / 14.));
        let handle = renderer.renderer_handle();
        handle.lock().unwrap().set_camera(camera);
        handle.lock().unwrap().queue_mesh(mesh.clone()).unwrap();
        renderer.enqueue_frame_work(FramePhase::Terrain, |frame| {
            frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                color: wgpu::Color::BLACK,
                depth: 1.,
            });
            Ok(())
        });
        let pixel = static_sort_pixel_readback(&mut renderer);
        renderer.end_frame().unwrap();
        mapped_static_sort_pixel(&renderer, &pixel)
    };
    // Read (8,8). CameraClass::Apply truncates (9/14 - 1/14) * 14
    // from 7.9999995 to 7. Row 8 therefore belongs to the HUD until
    // the lower edge moves to 10.
    let covered = draw(12.);
    let hud = draw(8.);
    assert_ne!(covered, hud);
    assert_eq!(draw(9.), hud);
    assert_eq!(draw(10.), covered);
}
