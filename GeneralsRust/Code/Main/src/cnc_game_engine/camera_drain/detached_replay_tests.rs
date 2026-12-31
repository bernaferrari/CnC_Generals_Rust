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
        width: 128,
        height: 128,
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
    let mut graphics_system = GraphicsSystem::new(device, queue, color, depth).unwrap();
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
        needs_scene_recollect: false,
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
    let eye = center + Vec3::Y * 100.;
    let camera = glam::camera::rh::view::look_at_mat4(eye, center, Vec3::NEG_Z);
    let projection = glam::camera::rh::proj::directx::orthographic(-32., 32., -32., 32., 1., 200.);
    let mut draw = |frame: &Arc<PresentationFrame>,
                    meta: &crate::cnc_game_engine::tick_meta::PublishedTickMeta,
                    reuse: bool| {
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
            logic_frame: frame.frame.0,
            use_shadow_decals: false,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        render
            .ww3d
            .lock()
            .hand_picture(Box::new(move |_, _, rgba| tx.send(rgba).unwrap()));
        pipeline
            .execute(
                &mut render.graphics_system,
                RenderFrame {
                    view: &camera,
                    projection: &projection,
                    eye,
                    model_loading: ModelLoading::Synchronous,
                    ..RenderFrame::for_test(&mut bridge, &mut receiver, &snow, frame.frame.0)
                },
                None,
            )
            .unwrap();
        pipeline.finish_published_units(frame);
        assert_eq!(pipeline.last_presentation_live_fallback_reads(), 0);
        let terrain = pipeline.native_terrain().unwrap();
        assert!(terrain.debug_visible_chunk_count() > 0);
        assert!(terrain.chunk_draw_count() > 0);
        let has_actor = pipeline.submitted_actor(id);
        let mut engine = render.ww3d.lock();
        engine
            .device()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let empty = engine.begin_render().unwrap();
        engine.end_render(empty).unwrap();
        (
            has_actor,
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(),
        )
    };
    let (shown, first) = draw(&visible, &meta, false);
    let (retained, again) = draw(&visible, &meta, true);
    let (masked, control) = draw(&hidden, &hidden_meta, false);
    assert!(
        shown && retained && !masked,
        "dozer submitted: {shown}, {retained}, {masked}"
    );
    let changed = |rgba: &[u8]| {
        rgba.chunks_exact(4)
            .zip(control.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count()
    };
    assert!(
        changed(&first) > 32 && changed(&again) > 32,
        "missing dozer pixels on fresh or retained draw"
    );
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
