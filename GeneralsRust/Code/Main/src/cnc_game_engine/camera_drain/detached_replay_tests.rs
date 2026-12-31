//! Exercise the same direct Drawable installation and scene submission as the
//! native client, with no simulation left to supply missing observations.
use super::{DirectDrawableFrame, GameClient, PresentationFrame, RenderHost};
use crate::cnc_game_engine::{
    CnCGameEngine,
    mouse::LookAtHostModes,
    native_frame_receiver::{DrawView, NativeFrameReceiver},
    tick_meta::capture_published_tick_meta_from_logic,
};
use crate::graphics::{
    GraphicsSystem,
    render_pipeline::{ModelLoading, RenderFrame, RenderPipeline},
};
use crate::match_host::SharedSkirmishAssets;
use crate::parallel_harness::HumanOrders;
use glam::Vec3;
use std::sync::{Arc, Mutex};

#[test]
#[ignore = "requires native WGPU and licensed Generals and Zero Hour archives"]
fn detached_retail_drawables_render_after_lone_eagle_is_released() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(replay)
        .unwrap()
        .join()
        .unwrap();
}

const SIDE: u32 = 128;

fn queue_scene_copy(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    ww3d: &ww3d_engine::SharedEngine,
) -> wgpu::Buffer {
    // One copy per draw. Waiting or injecting an empty frame here would
    // serialize the queue and conceal reuse of in-flight GPU resources.
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("detached retail scene"),
        size: u64::from(SIDE * SIDE * 4),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let engine = ww3d.lock();
        let texture = engine.headless_color_texture().unwrap();
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    bytes_per_row: Some(SIDE * 4),
                    ..Default::default()
                },
            },
            texture.size(),
        );
    }
    encoder.map_buffer_on_submit(&buffer, wgpu::MapMode::Read, .., |result| result.unwrap());
    queue.submit([encoder.finish()]);
    buffer
}

/// Isolate the dozer silhouette against the same map and camera with the
/// actor hidden. Ignore alpha, which can contain a post-processing mask.
fn dozer_center_x(buffer: &wgpu::Buffer, background: &wgpu::Buffer) -> f32 {
    let pixels = buffer.slice(..).get_mapped_range().unwrap();
    let control = background.slice(..).get_mapped_range().unwrap();
    let mut count = 0;
    let mut sum = 0;
    for (i, (a, b)) in pixels
        .chunks_exact(4)
        .zip(control.chunks_exact(4))
        .enumerate()
    {
        if a[..3] != b[..3] {
            count += 1;
            sum += i % SIDE as usize;
        }
    }
    assert!(
        count > 32,
        "missing dozer silhouette ({count} changed pixels)"
    );
    sum as f32 / count as f32
}

fn replay() {
    const EPOCH: u64 = 7;
    const PLAYER: u32 = HumanOrders::PLAYER;
    let definitions = SharedSkirmishAssets::load_retail().unwrap();
    let mut world = definitions.prepare_skirmish(1234).unwrap();
    world.with_own_services_mut(crate::game_logic::GameLogic::update);
    let id = world
        .host_objects()
        .registered_values()
        .find(|actor| {
            actor.owner_player_id == Some(PLAYER)
                && actor
                    .get_template()
                    .name
                    .eq_ignore_ascii_case(HumanOrders::PRODUCED_UNIT)
        })
        .expect("starting USA dozer")
        .id;
    let capture = |world: &mut crate::game_logic::GameLogic| {
        let frame = Arc::new(world.with_own_services_mut(|logic| {
            PresentationFrame::try_build_from_logic(logic, PLAYER).unwrap()
        }));
        let meta =
            capture_published_tick_meta_from_logic(world, &frame, EPOCH, PLAYER, false, true)
                .unwrap();
        (frame, meta)
    };
    // Use distinct channels to detect packed ARGB conversion mistakes.
    const TINT: u32 = 0x7f_51_8a_c3;
    world.set_fixture_shadow_tint(Some(TINT));
    let (visible, meta) = capture(&mut world);
    let center = visible.objects.by_id(id).unwrap().position;
    let view = DrawView::from_session_view(&world.view.session_view);
    let terrain = Arc::downgrade(world.services.world_services.terrain());
    // Hold tick, camera, lighting and all other actors fixed for the negative control.
    world.host_object_mut(id).unwrap().set_drawable_hidden(true);
    let (hidden, hidden_meta) = capture(&mut world);
    world.set_fixture_shadow_tint(None);
    let (untinted, _) = capture(&mut world);
    // One 30 Hz step followed by a replacement collection at the same
    // tick and a subsequent full frame. Keep an independent pixel oracle
    // by prescribing translations instead of reading the rendered roots.
    world.set_fixture_shadow_tint(Some(TINT));
    world
        .host_object_mut(id)
        .unwrap()
        .set_drawable_hidden(false);
    world.timing.frame += 1;
    world.set_fixture_object_position(id, center + Vec3::X * 12.);
    let step =
        crate::presentation_frame::render_worker::WorldStep::capture(&world, &visible, Vec::new());
    let (moved, moved_meta) = capture(&mut world);
    world.set_fixture_object_position(id, center + Vec3::X * 16.);
    let (replaced, replaced_meta) = capture(&mut world);
    world.timing.frame += 1;
    world.set_fixture_object_position(id, center + Vec3::X * 20.);
    let (next, next_meta) = capture(&mut world);

    let mut content = world
        .definitions
        .object_content
        .receiving_module_content
        .take()
        .unwrap();
    drop(world);
    drop(definitions);
    assert!(terrain.upgrade().is_none());

    let ww3d = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: SIDE,
        height: SIDE,
        ..Default::default()
    })
    .unwrap();
    let (device, queue, color, depth) = {
        let engine = ww3d.lock();
        (
            engine.device(),
            engine.queue(),
            engine.color_format(),
            engine.depth_format(),
        )
    };
    let mut assets = crate::assets::AssetManager::new().unwrap();
    pollster::block_on(assets.init(&device, &queue)).unwrap();
    let archives = assets.archive_file_system_mut();
    archives.set_local_search_roots(Vec::new());
    for path in [
        crate::fixture_content::retail_base_w3d_archive(),
        crate::fixture_content::retail_base_big_archive("Textures.big"),
        crate::fixture_content::retail_base_big_archive("Terrain.big"),
        crate::fixture_content::retail_zero_hour_big_archive("W3DZH.big"),
        crate::fixture_content::retail_zero_hour_big_archive("TexturesZH.big"),
        crate::fixture_content::retail_zero_hour_big_archive("TerrainZH.big"),
    ] {
        archives.load_big_file(path).unwrap();
    }
    let assets = Arc::new(Mutex::new(assets));
    let mut graphics_system =
        GraphicsSystem::new(device.clone(), queue.clone(), color, depth).unwrap();
    let mut render_pipeline = RenderPipeline::initialize(ww3d.clone(), &graphics_system).unwrap();
    render_pipeline.bind_application_assets(assets.clone());
    // Build the actual Lone Eagle surface from published heights. A map
    // file or a preview image must not substitute for the captured terrain.
    render_pipeline.set_presentation_frame(Some(visible.clone()));
    CnCGameEngine::apply_published_map_settings(&mut render_pipeline);
    CnCGameEngine::hydrate_published_terrain(
        &mut render_pipeline,
        &graphics_system,
        &assets,
        crate::match_host::HARNESS_MAP,
        visible.world_env.world_bounds_vec3(),
    );
    render_pipeline.sync_runtime_map_roads().unwrap();
    CnCGameEngine::apply_map_lighting(&mut graphics_system, &mut render_pipeline);
    assert_eq!(render_pipeline.shadow_color_argb(), Some(TINT));
    // WorldHeightMap.cpp:822-827 leaves the manager untouched for a missing tint.
    render_pipeline.set_presentation_frame(Some(untinted));
    CnCGameEngine::apply_published_map_settings(&mut render_pipeline);
    assert_eq!(render_pipeline.shadow_color_argb(), Some(TINT));
    render_pipeline.set_presentation_frame(Some(visible.clone()));
    let surface = render_pipeline
        .native_terrain()
        .expect("Lone Eagle terrain");
    assert!(
        surface.has_real_source_tiles(),
        "missing retail terrain tiles"
    );

    let mut render = RenderHost {
        ww3d,
        graphics_system,
        render_pipeline,
        render_interpolation: false,
        draw_module_name_cache: Default::default(),
        kind_name_cache: Default::default(),
        presentation_defer: Default::default(),
        host_direct_visual_world_epoch: EPOCH,
        settled_drawables: Default::default(),
    };
    let mut client = GameClient::new().unwrap();
    let mut bridge = game_client::render_bridge::RenderBridge::new();
    let mut modes = LookAtHostModes::default();
    let snow = game_client::snow::SnowRenderState {
        manager: Default::default(),
        definition: Default::default(),
    };
    let projection = glam::camera::rh::proj::directx::orthographic(-32., 32., -32., 32., 1., 200.);
    #[derive(Clone, Copy)]
    enum Draw {
        Collect,
        Advance,
        Repeat,
        UiOnly,
    }
    use Draw::*;
    let mut locked = visible.clone();
    Arc::make_mut(&mut locked).camera_follow_object_id = Some(id);
    let mut draw = |frame: &Arc<PresentationFrame>,
                    meta: &crate::cnc_game_engine::tick_meta::PublishedTickMeta,
                    mode: Draw,
                    pan: f32,
                    alpha: f32| {
        let reuse = matches!(mode, Advance | Repeat);
        let target = center + Vec3::X * pan;
        let eye = target + Vec3::Y * 100.;
        let camera = glam::camera::rh::view::look_at_mat4(eye, target, Vec3::NEG_Z);
        if !reuse {
            DirectDrawableFrame::published(frame, meta)
                .unwrap()
                .install(
                    &mut render,
                    &mut client,
                    Some(content.module_factory_mut()),
                    &assets,
                    meta.time_frozen,
                )
                .unwrap();
        }
        let pipeline = &mut render.render_pipeline;
        pipeline.prepare_published_units(frame);
        pipeline.begin_presentation_draw(Some(frame));
        pipeline.set_render_interpolation_enabled(true);
        if matches!(mode, Advance) {
            pipeline.advance_world_step(&step);
        }
        pipeline.set_interpolation_alpha(Some(alpha));
        pipeline.prepare_interpolation();
        let tick = pipeline
            .retained_step(frame.frame.0)
            .map_or(frame.frame.0, |s| s.0);
        pipeline.set_reuse_collected_items(reuse);
        if !reuse {
            pipeline.ensure_specialized_draw_inputs(frame, &client, EPOCH);
            pipeline.capture_direct_draw_inputs(frame, &client, EPOCH);
        }
        let mut receiver = NativeFrameReceiver {
            ground: &Default::default(),
            view: view.clone(),
            terrain: meta.terrain.as_ref().unwrap().for_draw(),
            shroud: Some(frame.fow_grid()),
            feedback: Default::default(),
            drawables: (!reuse).then(|| client.borrow_native_drawable_owner()),
            look_at_modes: &mut modes,
            world_bounds: frame.world_env.world_bounds_vec3(),
            slave_source: None,
            slave_binding_key: None,
            host_epoch: EPOCH,
            logic_frame: tick,
            use_shadow_decals: false,
        };
        if Arc::ptr_eq(frame, &locked) {
            use game_client::display::view::{FilterMode, FilterType};
            // The post-filter draw reads the receiving camera. Match it to
            // the orthographic fixture used by the ordinary scene.
            receiver.view.camera.view_matrix = camera;
            receiver.view.camera.projection_matrix = projection;
            receiver.view.camera.camera_position = eye;
            receiver.view.filter.set_filter(FilterType::BlackAndWhite);
            receiver.view.filter.set_mode(FilterMode::BWBlackAndWhite);
        }
        let result = pipeline.execute(
            &mut render.graphics_system,
            RenderFrame {
                view: &camera,
                projection: &projection,
                eye,
                model_loading: ModelLoading::Synchronous,
                skip_world_scene: matches!(mode, UiOnly),
                ..RenderFrame::for_test(&mut bridge, &mut receiver, &snow, tick)
            },
            None,
        );
        pipeline.finish_published_units(frame);
        result?;
        if matches!(mode, UiOnly) {
            assert!(!pipeline.has_collected_scene(frame));
            return Ok(None);
        }
        assert!(pipeline.has_collected_scene(frame));
        assert_eq!(pipeline.last_presentation_live_fallback_reads(), 0);
        let terrain = pipeline.native_terrain().unwrap();
        assert!(terrain.debug_visible_chunk_count() > 0);
        assert!(terrain.chunk_draw_count() > 0);
        assert_eq!(pipeline.submitted_actor(id), !Arc::ptr_eq(frame, &hidden));

        let buffer = queue_scene_copy(&device, &queue, &render.ww3d);
        Ok::<_, anyhow::Error>(Some(buffer))
    };
    // Each row specifies the snapshot, draw kind, camera pan, blend and
    // expected world X offset. A full handoff at 75% must hold the same pose.
    let frames = [
        (&visible, &meta, Collect, 0, 1., 0.),
        (&visible, &meta, Repeat, 0, 1., 0.),
        (&visible, &meta, Advance, 1, 0.25, 3.),
        (&visible, &meta, Repeat, 2, 0.5, 6.),
        (&visible, &meta, Repeat, 3, 0.75, 9.),
        (&moved, &moved_meta, Collect, 3, 0.75, 9.),
        (&replaced, &replaced_meta, Collect, 4, 0.75, 12.),
        (&replaced, &replaced_meta, Repeat, 5, 1., 16.),
        (&next, &next_meta, Collect, 6, 0.5, 18.),
    ]
    .map(|(frame, meta, mode, pan, alpha, x)| {
        let pixels = draw(frame, meta, mode, pan as f32, alpha).unwrap().unwrap();
        (pixels, pan, x)
    });
    let controls = [0., 1., 2., 3., 4., 5., 6.].map(|pan| {
        let mode = if pan == 0. { Collect } else { Repeat };
        draw(&hidden, &hidden_meta, mode, pan, 1.).unwrap().unwrap()
    });
    // Merely installing a publication cannot authorize a retained draw.
    let stale = draw(&visible, &meta, Repeat, 0., 1.).unwrap_err();
    assert!(stale.to_string().contains("meshes collected"));
    let _recovered = draw(&visible, &meta, Collect, 0., 1.).unwrap().unwrap();
    assert!(draw(&visible, &meta, UiOnly, 0., 1.).unwrap().is_none());
    assert!(draw(&visible, &meta, Repeat, 0., 1.).is_err());
    // A steady filter still redraws the world. The locked actor must remain
    // outside the monochrome capture while the simulation owns its Drawables.
    let filtered =
        [Collect, Repeat, Collect].map(|mode| draw(&locked, &meta, mode, 0., 1.).unwrap().unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let colored = filtered.each_ref().map(|image| {
        let pixels = image.slice(..).get_mapped_range().unwrap();
        pixels
            .chunks_exact(4)
            .filter(|p| p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap() > 4)
            .count()
    });
    assert!(
        colored[0] > 8 && colored[0] == colored[1] && colored[0] == colored[2],
        "locked dozer color pixels on fresh, retained and fresh draws: {colored:?}"
    );
    // The orthographic view spans 64 world units. Subtract camera motion
    // before converting the prescribed actor displacement to pixels.
    let origin = dozer_center_x(&frames[0].0, &controls[0]);
    for (i, (buffer, pan, x)) in frames.into_iter().enumerate() {
        let actual = dozer_center_x(&buffer, &controls[pan]);
        let expected = origin + (x - pan as f32) * SIDE as f32 / 64.;
        assert!(
            (actual - expected).abs() < 1.,
            "draw {i}: x={actual}, expected {expected}"
        );
    }
}

#[test]
fn drawable_metadata_rejects_a_different_publication_at_the_same_tick() {
    use crate::game_logic::GameLogic;

    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    let freeze = |world: &mut GameLogic| {
        Arc::new(PresentationFrame::try_build_from_logic(world, 0).unwrap())
    };
    let first = freeze(&mut world);
    let meta =
        capture_published_tick_meta_from_logic(&mut world, &first, 1, 0, false, true).unwrap();
    let same_tick = freeze(&mut world);
    let foreign = freeze(&mut peer);
    assert_eq!(first.frame, same_tick.frame);
    assert_eq!(first.frame, foreign.frame);
    drop(world);
    drop(peer);

    // Client-side attachment may detach the outer Arc without changing the publication.
    let mut attached = first.clone();
    Arc::make_mut(&mut attached).selected.clear();
    assert!(DirectDrawableFrame::published(&attached, &meta).is_ok());
    assert!(DirectDrawableFrame::published(&foreign, &meta).is_err());
    assert!(DirectDrawableFrame::published(&same_tick, &meta).is_err());
}
