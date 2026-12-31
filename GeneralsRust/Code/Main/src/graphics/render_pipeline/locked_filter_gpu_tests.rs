//! Actual ForwardPass scene/filter/specific-draw ordering witness.
//! CPP W3DView.cpp1525–1574; this is not full rendered-match equivalence.
use super::*;
use game_client::display::shader_filter::ShaderFilterResources;
use game_client::display::view::{FilterMode, FilterType, Vector2};
use game_client::display::view_filter::ViewFilterState;
use generals_sim::object::ObjectShroudStatus;

fn triangle(name: &str, color: Vec3) -> Arc<MeshModelClass> {
    let mut model = MeshModelClass::new(name);
    model.vertices = [(-0.25, -0.35), (0.25, -0.35), (0.0, 0.35)]
        .into_iter()
        .map(|(x, y)| W3dVectorStruct { x, y, z: 0.5 })
        .collect();
    for vindex in [[0, 1, 2], [0, 2, 1]] {
        model.triangles.push(W3dTriangleStruct {
            vindex,
            attributes: 0,
            normal: W3dVectorStruct {
                x: 0.,
                y: 0.,
                z: 1.,
            },
            distance: 0.,
        });
    }
    model.vertex_count = 3;
    model.index_count = 6;
    let mut material = VertexMaterialClass::new(name);
    material.diffuse = color;
    material.ambient = color;
    material.use_lighting = false;
    let mut pass = MaterialPassClass::new();
    pass.vertex_material = Some(Arc::new(material));
    pass.shader = ShaderClass::get_opaque_shader();
    pass.shader.set_texturing(TexturingType::Disable);
    model.material_passes.push(pass);
    Arc::new(model)
}

fn item(id: u32, name: &str, position: Vec3) -> RenderItem {
    let mut item = RenderItem::new(
        ObjectID(id),
        name.into(),
        0,
        position,
        Mat4::from_translation(position),
        &W3DMaterial::default(),
        RenderPass::ForwardOpaque,
    );
    item.set_frozen_direct_scene_shroud(FrozenDirectSceneShroudRenderState {
        final_status: ObjectShroudStatus::Clear,
        pushes_projected_shroud_pass: false,
    });
    item
}

fn readback_buffer(device: &wgpu::Device, name: &str) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(name),
        size: 256 * 32,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    })
}
fn copy_frame(frame: &mut ww3d_engine::RenderFrame, buffer: &wgpu::Buffer) {
    let (texture, encoder) = frame.color_texture_and_encoder();
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(32),
            },
        },
        wgpu::Extent3d {
            width: 32,
            height: 32,
            depth_or_array_layers: 1,
        },
    );
}
fn pixels(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Vec<u8> {
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range().unwrap();
    let bytes = mapped.to_vec();
    drop(mapped);
    buffer.unmap();
    bytes
}
fn pixel(bytes: &[u8], x: usize, y: usize) -> [u8; 3] {
    let offset = y * 256 + x * 4;
    bytes[offset..offset + 3].try_into().unwrap()
}
fn brightness(rgb: [u8; 3]) -> u8 {
    *rgb.iter().max().unwrap()
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated GPU acceptance"]
fn locked_drawable_is_excluded_from_capture_redrawn_with_post_filter_camera_before_overlay() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .expect("actual ForwardPass GPU witness requires a native device");
    let _engine_scope = engine.clone();
    let device = engine.lock().device();
    let queue = engine.lock().queue();
    let format = engine.lock().color_format();
    let mut graphics = GraphicsSystem::new(
        device.clone(),
        queue.clone(),
        format,
        engine.lock().depth_format(),
    )
    .unwrap();
    let mut forward = ForwardPass::initialize(engine.clone(), &graphics).unwrap();
    let locked = item(7, "locked", Vec3::new(-0.45, -0.2, 0.));
    let ordinary = item(8, "ordinary", Vec3::new(0., 0.65, 0.));
    for (item, color) in [
        (&locked, Vec3::new(1., 0., 0.)),
        (&ordinary, Vec3::new(0., 1., 0.)),
    ] {
        let key = format!(
            "{}::{}::{}",
            item.model_name, item.mesh_index, item.material_key
        );
        forward.cache_mesh(key, triangle(&item.model_name, color));
    }
    let binding = FrozenDirectDrawableSceneCandidate {
        host_epoch: 3,
        object_id: ObjectID(7),
        drawable_id: 9,
        binding_generation: 11,
        raw_status: ObjectShroudStatus::Clear,
        effectively_dead: false,
    };
    let items = [locked, ordinary];
    let mut filter = ViewFilterState::new();
    filter.set_filter(FilterType::BlackAndWhite);
    filter.set_mode(FilterMode::BWBlackAndWhite);
    let mut resources = ShaderFilterResources::default();
    let mut overlay_calls = 0;
    for skip_scene in [false, true] {
        forward.mesh_cache_key.clear();
        let scene = readback_buffer(&device, "pre-filter-scene");
        let filtered = readback_buffer(&device, "post-filter-before-locked");
        let overlay = readback_buffer(&device, "overlay-observes-specific-draw");
        let mut post = |frame: &mut ww3d_engine::RenderFrame, _graphics: &mut GraphicsSystem| {
            copy_frame(frame, &scene);
            let composite = filter.composite(Vector2::zero());
            assert!(resources.prepare(&device, &queue, format, 32, 32, &composite));
            let step = filter.post_render(1, Vector2::zero());
            let dest = frame.color_view_arc();
            let (texture, encoder) = frame.color_texture_and_encoder();
            assert!(resources.composite_retained_view_filter(
                &device,
                &queue,
                encoder,
                &dest,
                texture,
                format,
                32,
                32,
                &composite,
                &step,
                !skip_scene
            ));
            copy_frame(frame, &filtered);
            Ok(Some(FilterCameraMatrices {
                view: Mat4::from_translation(Vec3::new(0.9, 0., 0.)),
                projection: Mat4::IDENTITY,
                position: Vec3::ZERO,
            }))
        };
        let mut paint_overlay = |frame: &mut ww3d_engine::RenderFrame| {
            overlay_calls += 1;
            copy_frame(frame, &overlay);
            Ok(())
        };
        forward
            .render(
                &mut graphics,
                forward_render::ForwardScene {
                    skip_scene,
                    locked_binding: Some(binding),
                    ..forward_render::ForwardScene::new(&items, Mat4::IDENTITY, Mat4::IDENTITY, Vec3::ZERO)
                },
                forward_render::FrameOverlays {
                    post_render: Some(&mut post),
                    post_draw_overlay: Some(&mut paint_overlay),
                    ..Default::default()
                },
            )
            .unwrap();
        let scene = pixels(&device, &scene);
        let filtered = pixels(&device, &filtered);
        let final_image = pixels(&device, &overlay);
        assert!(resources.has_scene_capture_for(32, 32, format));
        if !skip_scene {
            assert_eq!(
                forward.renderer.stats().meshes_rendered,
                2,
                "current frame statistics include the ordinary and post-filter batches"
            );
            assert!(
                brightness(pixel(&scene, 9, 20)) < 8,
                "locked triangle must not enter the actual scene/filter capture"
            );
            assert!(
                brightness(pixel(&scene, 16, 5)) > 32,
                "ordinary mesh must enter the actual scene"
            );
            assert!(
                brightness(pixel(&filtered, 23, 20)) < 8,
                "capture and filter must complete before the specific draw"
            );
            assert!(
                brightness(pixel(&final_image, 23, 20)) > 32,
                "overlay must observe actual locked mesh at the updated camera position"
            );
            assert!(
                brightness(pixel(&final_image, 9, 20)) < 8,
                "specific draw must use the postRender camera, not the old camera"
            );
            let ordinary = pixel(&final_image, 16, 5);
            assert!(
                ordinary.iter().max().unwrap() - ordinary.iter().min().unwrap() <= 3,
                "ordinary green geometry must actually pass through black-and-white filter"
            );
            let locked = pixel(&final_image, 23, 20);
            assert!(
                locked.iter().max().unwrap() - locked.iter().min().unwrap() > 32,
                "red locked geometry must remain unfiltered after the actual specific draw"
            );
        } else {
            assert!(forward.mesh_cache_key.is_empty(), "a retained image resolved mesh models");
            assert_eq!(
                forward.renderer.stats().meshes_rendered,
                0,
                "retained offers must not publish the prior scene's counts"
            );
            assert_eq!(
                pixel(&filtered, 23, 20),
                pixel(&final_image, 23, 20),
                "skipRender must not redraw the locked mesh over the retained filtered capture"
            );
            assert!(
                brightness(pixel(&final_image, 23, 20)) < 8,
                "retained capture must not contain the prior frame's locked redraw"
            );
        }
    }
    assert_eq!(overlay_calls, 2, "overlay belongs to each current frame");
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated GPU acceptance"]
fn rigid_hanim_uses_the_child_transform_without_sampling_a_skin_palette() {
    use crate::assets::models::test_animation::{motion, raw_animation};
    use crate::assets::{
        W3DMesh, W3dAnimationBinding, W3dHierarchy, W3dHlod, W3dHlodLod, W3dHlodSubObject, W3dPivot,
    };

    let (device, mut graphics, mut forward) = headless_scene();

    let mut model = W3DModel::new("fixture".into());
    model.hierarchy = Some(W3dHierarchy {
        name: "FIXTURE_SKL".into(),
        pivots: [("ROOT", u32::MAX), ("CHILD", 0)]
            .into_iter()
            .map(|(name, parent_idx)| W3dPivot {
                name: name.into(),
                parent_idx,
                translation: [0.; 3],
                euler_angles: [0.; 3],
                rotation: [0., 0., 0., 1.],
            })
            .collect(),
        pivot_fixups: Vec::new(),
    });
    let mut rigid_source = W3DMesh::new("rigid".into());
    rigid_source.container_name = "FIXTURE_HLOD".into();
    model.meshes.push(rigid_source);
    model.hlods.push(W3dHlod {
        version: 0x0001_0000,
        name: "FIXTURE_HLOD".into(),
        hierarchy_name: "FIXTURE_SKL".into(),
        lods: vec![W3dHlodLod {
            max_screen_size: f32::MAX,
            subobjects: vec![W3dHlodSubObject {
                name: "FIXTURE_HLOD.rigid".into(),
                bone_index: 1,
            }],
        }],
        aggregates: None,
        proxies: None,
        has_unrendered_aggregates: false,
        has_invalid_trailing_records: false,
    });
    model.animations.push(raw_animation(
        "MOVE",
        "FIXTURE_SKL",
        2,
        30,
        vec![motion(1, 0, 0, 1, vec![0.0, 0.55])],
        Vec::new(),
    ));
    let mut rigid = item(7, "fixture", Vec3::new(-0.55, -0.25, 0.));
    let mut skin = item(8, "fixture", Vec3::new(0.15, 0.55, 0.));
    skin.mesh_index = 1;
    for item in [&mut rigid, &mut skin] {
        item.animation_binding = Some(W3dAnimationBinding::local(0));
        item.animation_frame = 1.0;
    }
    let (child, visible) = model
        .mesh_local_transform_and_visibility_for_binding(
            0,
            rigid.animation_binding.as_ref(),
            rigid.animation_frame,
        )
        .unwrap();
    assert!(visible);
    assert_eq!(child.w_axis.x, 0.55);
    rigid.set_mesh_local_transform(child);
    graphics.cache_model("fixture".into(), model);

    let rigid_model = triangle("rigid", Vec3::X);
    let mut skin_model = triangle("skin", Vec3::Y);
    Arc::get_mut(&mut skin_model)
        .unwrap()
        .set_vertex_bone_links(vec![1; 3]);
    for (item, model) in [(&rigid, rigid_model), (&skin, skin_model)] {
        forward.cache_mesh(
            format!(
                "{}::{}::{}",
                item.model_name, item.mesh_index, item.material_key
            ),
            model,
        );
    }

    let skin_instance = forward
        .prepare_mesh_instance(&graphics, &skin, None)
        .unwrap()
        .unwrap();
    assert_eq!(
        skin_instance.bone_palette_view().unwrap().matrices[1],
        child
    );
    let rigid_instance = forward
        .prepare_mesh_instance(&graphics, &rigid, None)
        .unwrap()
        .unwrap();
    assert_eq!(rigid_instance.transform, rigid.world_matrix * child);
    assert!(
        rigid_instance.bone_palette_view().is_none(),
        "rigid mesh sampled an unused palette"
    );

    let mut render = |rigid: RenderItem, label| {
        draw_scene(
            &device, &mut graphics, &mut forward,
            forward_render::ForwardScene::new(&[rigid, skin.clone()], Mat4::IDENTITY, Mat4::IDENTITY, Vec3::ZERO),
            label,
        )
    };
    let actual = render(rigid.clone(), "rigid-without-palette");
    // This explicitly owned source still evaluates the same animation palette
    // that the ordinary rigid path evaluated before the optimization.
    rigid.bone_palette_source = RenderItemBonePaletteSource::HierarchyBindPose;
    let with_palette = render(rigid, "rigid-with-palette-control");
    for row in 0..32 {
        let range = row * 256..(row * 256 + 32 * 4);
        assert_eq!(actual[range.clone()], with_palette[range]);
    }
    assert!(
        brightness(pixel(&actual, 16, 20)) > 32,
        "animated rigid child"
    );
    assert!(
        brightness(pixel(&actual, 27, 8)) > 32,
        "actual skinned child"
    );
    assert!(
        brightness(pixel(&actual, 18, 8)) < 8,
        "unposed skin position"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "emp_scene_lighting_gpu_tests.rs"]
mod emp_scene_lighting_gpu_tests;

#[test]
#[ignore = "requires native WGPU"]
fn type_two_sea_mirrors_visible_meshes_and_clears_departed_objects() {
    use ww3d_renderer_3d::rendering::wgpu_main_renderer::{FramePhase, ScopedNativePass};

    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
    let device = engine.lock().device();
    let queue = engine.lock().queue();
    let format = engine.lock().color_format();
    let mut graphics = GraphicsSystem::new(
        device.clone(),
        queue.clone(),
        format,
        engine.lock().depth_format(),
    )
    .unwrap();
    let mut forward = ForwardPass::initialize(engine.clone(), &graphics).unwrap();
    let mut terrain = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
    let map = game_client::terrain::height_map::HeightMap::new(8, 8, 159.375, 10.);
    terrain.load_heightmap_from_data(map, None, None).unwrap();
    let mut rules = terrain.water_rules();
    rules.water_type = 2;
    rules.position = [-1., 0., -0.2];
    rules.extent = [100., 100.];
    terrain.admit_water_rules(rules);
    assert_eq!(terrain.visible_sea_level(Mat4::IDENTITY), Some(-0.2));
    terrain
        .init_gpu_resources(device.clone(), queue.clone())
        .unwrap();
    let (_, mirror, _) = terrain.sea_mirror_targets(Mat4::IDENTITY).unwrap();
    assert_eq!(mirror.texture().width(), 256);
    assert!(
        terrain
            .sea_mirror_targets(Mat4::from_translation(Vec3::X * 4.))
            .is_none()
    );
    let boat = item(8, "boat", Vec3::new(0., 0.35, 0.));
    let key = format!(
        "{}::{}::{}",
        boat.model_name, boat.mesh_index, boat.material_key
    );
    forward.cache_mesh(key, triangle(&boat.model_name, Vec3::X));
    // First share the normal boat, then route the same geometry exclusively
    // to the mirror (a leak would light up the main pixel). Finally move it
    // completely above the main frame while preserving its reflected center.
    // A particle-only frame checks that the main camera upload cannot
    // overwrite the reflected camera before their shared queue submission.
    for (present, mirror_only, offset, particles) in [
        (true, false, 0., false),
        (true, true, 0., false),
        (true, true, 0.7, false),
        (false, false, 0., true),
        (false, false, 0., false),
    ] {
        let view = Mat4::from_translation(Vec3::Y * offset);
        let mut boat = item(8, "boat", Vec3::new(0., 0.35 + offset, 0.));
        boat.sea_mirror_only = mirror_only;
        let items = if present {
            std::slice::from_ref(&boat)
        } else {
            &[]
        };
        let scene = readback_buffer(&device, "normal camera");
        let reflected = readback_buffer(&device, "reflected camera");
        let mut read = |frame: &mut ww3d_engine::RenderFrame| {
            copy_frame(frame, &scene);
            // The reflected center is y = 2 * -0.2 - 0.35 = -0.75.
            // The pre-flipped target therefore stores the center at row 32.
            let mut src = mirror.texture().as_image_copy();
            src.origin = wgpu::Origin3d {
                x: 112,
                y: 16,
                z: 0,
            };
            frame.encoder().copy_texture_to_buffer(
                src,
                wgpu::TexelCopyBufferInfo {
                    buffer: &reflected,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(32),
                    },
                },
                wgpu::Extent3d {
                    width: 32,
                    height: 32,
                    depth_or_array_layers: 1,
                },
            );
            Ok(())
        };
        forward
            .renderer
            .enqueue_scoped_native_pass(FramePhase::Terrain, ScopedNativePass::TerrainGround);
        forward
            .renderer
            .enqueue_scoped_native_pass(FramePhase::StaticSort, ScopedNativePass::TerrainWater);
        if particles {
            use game_client::effects::particle_manager::{
                ParticlePriorityType, ParticleShaderType, ParticleSystemManager,
                ParticleSystemTemplate, ParticleType,
            };
            use game_client::effects::particle_system::{Particle, ParticleInfo};

            let mut manager = ParticleSystemManager::new();
            let mut template = ParticleSystemTemplate::new("Sea test".into());
            let info = template.info_mut();
            info.particle_type = ParticleType::Particle;
            info.shader_type = ParticleShaderType::Alpha;
            info.priority = ParticlePriorityType::AlwaysRender;
            info.particle_type_name = "default".into();
            info.is_ground_aligned = false;
            manager
                .create_particle_system_with_id_and_random(
                    &Arc::new(template),
                    1,
                    false,
                    &mut |lo, _| lo,
                )
                .unwrap();
            let mut particle = Particle::new(&ParticleInfo::default(), 0, 0);
            particle.position = Vec3::new(0., 0.5, 0.35);
            particle.color = [1.; 3];
            particle.alpha = 1.;
            particle.size = 0.25;
            particle.lifetime_left = 10;
            manager.admit_particle(1, particle).unwrap();
            let prepared = ForwardPass::prepare_client_particles(
                &mut manager,
                view,
                Mat4::IDENTITY,
                Vec3::ZERO,
                0.,
                -1.,
                Some(-0.2),
            )
            .unwrap();
            assert!(forward.enqueue_client_effect_draw(
                FilterCameraMatrices {
                    view,
                    projection: Mat4::IDENTITY,
                    position: Vec3::ZERO,
                },
                0.,
                -1.,
                vec![],
                Some(prepared),
            ));
        }
        forward
            .render(
                &mut graphics,
                forward_render::ForwardScene {
                    native_terrain: Some(&terrain),
                    ..forward_render::ForwardScene::new(items, view, Mat4::IDENTITY, -Vec3::Y * offset)
                },
                forward_render::FrameOverlays {
                    post_draw_overlay: Some(&mut read),
                    ..Default::default()
                },
            )
            .unwrap();
        let mirror_pixels = pixels(&device, &reflected);
        let sample = pixel(&mirror_pixels, 16, 16);
        assert_eq!(
            brightness(sample) > 32,
            present || particles,
            "mirror pixel {sample:?} particles={particles}"
        );
        if present || particles {
            let main = pixels(&device, &scene);
            assert_eq!(brightness(pixel(&main, 16, 10)) > 32, !mirror_only);
        }
    }
    rules.water_type = 0;
    terrain.admit_water_rules(rules);
    assert_eq!(terrain.visible_sea_level(Mat4::IDENTITY), None);
    assert!(terrain.sea_mirror_targets(Mat4::IDENTITY).is_none());
}

#[test]
fn building_pick_leaves_space_beside_an_animated_tower_for_the_unit_behind() {
    use super::forward_render::rigid_building_pick;
    let mut tower = item(7, "tower", Vec3::new(4., 0., 0.));
    tower.set_mesh_local_transform(Mat4::from_translation(Vec3::Y));
    let key = format!(
        "{}::{}::{}",
        tower.model_name, tower.mesh_index, tower.material_key
    );
    let tower_mesh = forward_render::CachedMesh::new(triangle("tower", Vec3::ONE));
    let cache = HashMap::from([(key, Arc::new(tower_mesh))]);
    let pick = |x, id| {
        rigid_building_pick(
            std::slice::from_ref(&tower),
            &cache,
            ObjectID(id),
            Vec3::new(x, 1., 1.),
            Vec3::new(x, 1., 0.),
            0.2,
        )
    };
    assert_eq!(pick(4., 7), Some(0.5));
    assert_eq!(pick(4.2, 7), None);
    assert_eq!(pick(4., 9), Some(0.2));
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated GPU acceptance"]
fn mesh_zoom_keeps_diffuse_lighting_stable_across_camera_distances() {
    let (device, mut graphics, mut forward) = headless_scene();
    let panel = item(7, "paint", Vec3::ZERO);
    let mut mesh = triangle("paint", Vec3::splat(0.65));
    let model = Arc::get_mut(&mut mesh).unwrap();
    model.normals = (0..3)
        .map(|_| W3dVectorStruct {
            x: 0.,
            y: 0.,
            z: 1.,
        })
        .collect();
    let material = model.material_passes[0].vertex_material.as_mut().unwrap();
    Arc::get_mut(material).unwrap().use_lighting = true;
    let key = format!(
        "{}::{}::{}",
        panel.model_name, panel.mesh_index, panel.material_key
    );
    forward.cache_mesh(key, mesh);
    let lighting = CachedLighting {
        sun_direction: Some([0., 0., -1.]),
        sun_color: Some([0.5; 3]),
        ambient_color: Some([0.3; 3]),
        ..Default::default()
    };
    let projection = Mat4::perspective_rh(0.6, 1., 0.1, 30.);
    let mut samples = Vec::new();
    for distance in [1.5, 2., 2.5, 3., 3.5, 3., 2.5, 2., 1.5] {
        let eye = Vec3::Z * distance;
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let image = draw_scene(
            &device, &mut graphics, &mut forward,
            forward_render::ForwardScene {
                lighting: Some(&lighting),
                ..forward_render::ForwardScene::new(std::slice::from_ref(&panel), view, projection, eye)
            },
            "zoom lighting sample",
        );
        samples.push(brightness(pixel(&image, 16, 16)));
    }
    assert!(samples[0] > 16, "lit panel missing: {samples:?}");
    assert!(
        samples.iter().all(|v| v.abs_diff(samples[0]) <= 1),
        "{samples:?}"
    );
}

fn headless_scene() -> (Arc<wgpu::Device>, GraphicsSystem, ForwardPass) {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
    let (device, queue, format, depth_format) = {
        let handle = engine.lock();
        (
            handle.device(),
            handle.queue(),
            handle.color_format(),
            handle.depth_format(),
        )
    };
    let graphics = GraphicsSystem::new(device.clone(), queue, format, depth_format).unwrap();
    let forward = ForwardPass::initialize(engine, &graphics).unwrap();
    (device, graphics, forward)
}

fn draw_scene(
    device: &wgpu::Device,
    graphics: &mut GraphicsSystem,
    forward: &mut ForwardPass,
    scene: forward_render::ForwardScene<'_>,
    label: &str,
) -> Vec<u8> {
    let image = readback_buffer(device, label);
    let mut read = |frame: &mut ww3d_engine::RenderFrame| {
        copy_frame(frame, &image);
        Ok(())
    };
    forward
        .render(
            graphics,
            scene,
            forward_render::FrameOverlays {
                post_draw_overlay: Some(&mut read),
                ..Default::default()
            },
        )
        .unwrap();
    pixels(device, &image)
}

/// Render successive frozen poses with the game's enhanced missile geometry,
/// isolating mesh pixels by subtracting the same pass with no projectile.
pub(crate) fn rocket_centers(
    shots: [&crate::presentation_frame::ProjectileRenderInput; 2],
) -> [f32; 2] {
    let (device, mut graphics, mut forward) = headless_scene();
    let camera = Vec3::new(45., 4., 39.);
    let view = Mat4::from_translation(-camera);
    let projection = Mat4::orthographic_rh(-16., 16., -16., 16., 0.1, 64.);
    let mut draw = |items: &[RenderItem]| {
        draw_scene(
            &device, &mut graphics, &mut forward,
            forward_render::ForwardScene::new(items, view, projection, camera),
            "missile",
        )
    };
    let empty = draw(&[]);
    shots.map(|shot| {
        let mut rocket = RenderItem::new_presentation_projectile(
            shot.id, shot.model_key.clone(), 0, shot.position, shot.world_matrix(),
            &W3DMaterial::default(), RenderPass::ForwardOpaque,
        );
        let kind = crate::game_logic::rocket::Rocket::of(&shot.projectile_object_name).unwrap();
        field_model::missile::fly(&mut rocket, kind);
        let image = draw(&[rocket]);
        let mut sum = 0;
        let mut count = 0;
        for y in 0..32 {
            for x in 0..32 {
                if pixel(&image, x, y) != pixel(&empty, x, y) {
                    sum += x;
                    count += 1;
                }
            }
        }
        assert!(count >= 8, "no visible missile silhouette ({count} pixels)");
        sum as f32 / count as f32
    })
}
