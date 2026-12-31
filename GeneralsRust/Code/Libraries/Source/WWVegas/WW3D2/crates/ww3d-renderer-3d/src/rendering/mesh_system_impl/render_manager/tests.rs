//! Unit and GPU readback regression tests for [`MeshRenderManager`].

use super::MeshRenderManager;
use super::draw_pass::ConsecutiveCommandState;
use super::gpu_upload::{PreparedMeshModel, material_batch_index_data, round_stones, stone_texture};
use super::skin_batch::pack_skin_instances;
use crate::material_system::{MaterialPassClass, VertexMaterialClass};
use crate::render_object_system::{RenderInfoClass, RenderInfoOverrideFlags};
use crate::rendering::camera_system::CameraClass;
use crate::rendering::frame_uniform_arena::FrameUniformArena;
use crate::rendering::lighting_system::LightEnvironmentClass;
use crate::rendering::mesh_system::{
    MeshClass, MeshGeometryClass, MeshMaterialBatch, MeshModelClass, SORT_LEVEL_NONE,
    StaticSortManager,
};
use crate::texture_system::TextureClass;
use glam::{Mat4, Vec3, Vec4};
use std::sync::Arc;
use ww3d_core::w3d_format::{W3dTriangleStruct, W3dVectorStruct, W3dVertInfStruct};
use ww3d_gpu::device::GpuDevice;

#[test]
fn projected_shroud_uses_projection_lanes_and_clear_visibility() {
    let projection = super::ProjectedShroudProjection {
        uv_scale: [0.5, 0.75],
        uv_offset: [-0.25, 0.125],
        shroud_color: [0.1, 0.2, 0.3],
        content_fingerprint: 17,
    };
    let draw = super::ModelDraw::projected_shroud(Mat4::IDENTITY, projection);
    assert_eq!(draw.slot, 1);
    assert_eq!(draw.uniform.material_diffuse, [0.5, 0.75, -0.25, 0.125]);
    assert_eq!(draw.uniform.material_overrides, [0.1, 0.2, 0.3, 1.0]);
    assert_eq!(draw.uniform.texture_stage_mask, [0; 4]);
    assert_eq!(draw.uniform.visibility_alpha, 1.0);
}

#[test]
fn mesh_uniform_packs_construction_and_preserves_frozen_visibility() {
    let mut mesh = MeshClass::new();
    mesh.construction_front = Some((12.5, 1));
    mesh.set_frozen_fow_visibility(super::super::FrozenFowVisibility::new(0.23, 0.61, 0.47));
    let info = RenderInfoClass::new(Arc::new(CameraClass::new()));
    let stages = super::super::materials::StageMasks {
        mask: 3,
        cube_mask: 1,
        hints: 4,
        alpha_mask: 2,
        uv_channels: 5,
    };
    let draw = super::ModelDraw::surface(&mesh, &info, &stages, 1 << 13, None, 0.25);
    let uniform = draw.uniform;
    assert_eq!(uniform.texture_stage_mask, [3, 4, 2, 1 | (1 << 13)]);
    assert_eq!(uniform.texture_stage_uv_map, [5, 12.5f32.to_bits(), 2, 0]);
    assert_eq!(uniform.material_overrides[0], info.alpha_override * 0.25);
    assert_eq!(
        (
            uniform.visibility_alpha,
            uniform.visibility_falloff,
            uniform.is_explored
        ),
        (0.23, 0.61, 0.47)
    );
}

fn request_test_gpu(
    label: Option<&str>,
    downlevel_limits: bool,
    force_fallback: bool,
) -> Option<Arc<GpuDevice>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: force_fallback,
        apply_limit_buckets: false,
    }))
    .ok()?;
    let required_limits = if downlevel_limits {
        wgpu::Limits::downlevel_defaults()
    } else {
        adapter.limits()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label,
        required_features: adapter.features() & wgpu::Features::INDIRECT_FIRST_INSTANCE,
        required_limits,
        ..Default::default()
    }))
    .ok()?;
    Some(Arc::new(GpuDevice::from_shared(Arc::new(device), Arc::new(queue))))
}

fn new_test_manager(gpu: Arc<GpuDevice>, depth_format: wgpu::TextureFormat) -> MeshRenderManager {
    let mut manager = MeshRenderManager::new(gpu);
    manager.set_render_formats(wgpu::TextureFormat::Rgba8Unorm, Some(depth_format));
    manager
}

struct OffscreenTarget {
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth: wgpu::Texture,
    depth_view: wgpu::TextureView,
    height: u32,
}

impl OffscreenTarget {
    fn new(
        device: &wgpu::Device,
        label: &str,
        width: u32,
        height: u32,
        depth_format: wgpu::TextureFormat,
        color_copy_src: bool,
        depth_copy_src: bool,
    ) -> Self {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let make = |format, copy_src| {
            let base = wgpu::TextureUsages::RENDER_ATTACHMENT;
            let usage = if copy_src { base | wgpu::TextureUsages::COPY_SRC } else { base };
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label), size, mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
            })
        };
        let color = make(wgpu::TextureFormat::Rgba8Unorm, color_copy_src);
        let depth = make(depth_format, depth_copy_src);
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        Self { color, color_view, depth, depth_view, height }
    }

    fn begin_pass<'a>(&'a self, encoder: &'a mut wgpu::CommandEncoder, label: &str) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        })
    }
}

fn read_back_texture(
    gpu: &GpuDevice,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    bytes_per_row: u32,
    height: u32,
    label: &str,
) -> Vec<u8> {
    let readback = gpu.wgpu_device().create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes_per_row as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    gpu.queue().submit(Some(encoder.finish()));
    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| { let _ = tx.send(result); });
    gpu.wgpu_device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range().unwrap().to_vec();
    readback.unmap();
    data
}

fn make_tri(vindex: [u32; 3], ny: f32, nz: f32) -> W3dTriangleStruct {
    W3dTriangleStruct { vindex, attributes: 0, normal: W3dVectorStruct { x: 0.0, y: ny, z: nz }, distance: 0.0 }
}

fn make_triangle_model(name: &str, verts: [(f32, f32, f32); 3]) -> MeshModelClass {
    let mut model = MeshModelClass::new(name);
    model.vertices = verts.into_iter().map(|(x, y, z)| W3dVectorStruct { x, y, z }).collect();
    model.triangles.push(make_tri([0, 1, 2], 0.0, 1.0));
    model.vertex_count = 3;
    model.index_count = 3;
    model
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn distant_skin_shares_geometry_and_contributes_to_posed_bounds() {
    let gpu = request_test_gpu(None, false, false).expect("mesh upload requires a GPU adapter");
    let mut near = make_triangle_model("near", [(0., 0., 0.), (1., 0., 0.), (0., 1., 0.)]);
    let mut far = make_triangle_model("far", [(0., 0., 0.), (2., 0., 0.), (0., 2., 0.)]);
    near.triangles.push(make_tri([2, 1, 0], 0., 1.));
    near.index_count = 6;
    near.set_vertex_bone_links(vec![0; 3]);
    far.set_vertex_bone_links(vec![1; 3]);
    near.distant = Some(Arc::new(far));

    let prepared = PreparedMeshModel::from_model(gpu.wgpu_device(), &near).unwrap();
    assert_eq!(prepared.distant_range, Some((6, 3)));
    assert_eq!(prepared.vertex_count, 6);
    assert_eq!(prepared.field_vertices.as_ref().unwrap().size(), 6 * 36);
    assert_eq!(prepared.index_format, wgpu::IndexFormat::Uint16);
    assert_eq!(prepared.geometry.size(), prepared.vertex_bytes + 10 * 2);
    assert_eq!(prepared.index_count, 6);
    assert_eq!(&*prepared.indices, &[0, 1, 2, 2, 1, 0]);
    let pose = [Mat4::IDENTITY, Mat4::from_translation(Vec3::X * 10.)];
    let [x, y, z, radius] = prepared.bounds.sphere(&pose);
    let center = Vec3::new(x, y, z);
    assert!(center.length() <= radius + 1e-5);
    assert!(center.distance(Vec3::X * 12.) <= radius + 1e-5);

    // Each range fits by itself, but the rebased far range crosses 65535.
    near.vertices.resize(65_535, near.vertices[0]);
    near.vertex_count = near.vertices.len() as u32;
    near.set_vertex_bone_links(vec![0; near.vertices.len()]);
    let wide = PreparedMeshModel::from_model(gpu.wgpu_device(), &near).unwrap();
    assert_eq!(wide.index_format, wgpu::IndexFormat::Uint32);
    assert_eq!(wide.geometry.size(), wide.vertex_bytes + 9 * 4);
}

fn solid_texture(name: &str, rgba: [u8; 4]) -> Arc<TextureClass> {
    let mut texture = TextureClass::new(name, 1, 1);
    texture.replace_pixels(rgba.to_vec()).unwrap();
    Arc::new(texture)
}

mod per_mesh_lighting_tests {
    use super::*;

    #[test]
    fn rounded_stone_keeps_split_uvs_and_a_continuous_ridge() {
        for name in ["Art/Textures/PMRocks02.dds", "PRgrey.tga", "PMlsclusters_D.tga", "PMRocksnow"] {
            assert!(stone_texture(name));
        }
        for name in ["PMWallStn1.tga", "rockets", "PMRocks02_logo.dds"] {
            assert!(!stone_texture(name));
        }
        let mut data = Vec::new();
        for (x, y, u) in [
            (-1., 1., 0.), (1., 1., 0.), (0., 0., 0.),
            (-1., 1., 1.), (1., 1., 1.), (0., 2., 1.),
        ] {
            data.extend([x, y, 0., x, 1., 0., u, 0., 0., 0., 0., 0., 0., 0.]);
        }
        let (mesh, indices) = round_stones(&data, &[0, 1, 2, 4, 3, 5], false).unwrap();
        assert_eq!(indices.len(), 24);
        assert!(indices.iter().all(|&i| (i as usize) < mesh.len() / 14));
        let (a, b) = (&mesh[6 * 14..7 * 14], &mesh[9 * 14..10 * 14]);
        assert_eq!(a[..6], b[..6]);
        assert!(a[1] > 0.95 && a[6] == 0. && b[6] == 1.);
        assert!(mesh[2 * 14 + 1] < 0.);
        assert_eq!(data[2 * 14 + 1], 0.);
        assert!(round_stones(&data, &[0, 1, 100], false).is_none());
    }

    #[test]
    fn consecutive_commands_require_matching_pipeline_slot_handle_and_offsets() {
        let mut state = ConsecutiveCommandState::default();
        let (pipeline, group) = (Arc::new(11), Arc::new(21));
        assert!(state.pipeline_needs_set(&pipeline));
        assert!(!state.pipeline_needs_set(&pipeline));
        for slot in 0..4 {
            for offsets in [&[][..], &[0], &[256], &[256, 0], &[256, 512]] {
                assert!(state.group_needs_set(slot, &group, offsets));
                assert!(!state.group_needs_set(slot, &group, offsets));
            }
        }
        assert!(state.group_needs_set(1, &Arc::new(21), &[256, 512]));
        assert!(state.group_needs_set(2, &group, &[256, 512, 0]));
        assert!(state.group_needs_set(2, &group, &[256, 512]));
        assert!(!state.group_needs_set(0, &group, &[256, 512]));
        assert!(state.pipeline_needs_set(&Arc::new(12)));
        for slot in 0..4 {
            assert!(state.group_needs_set(slot, &group, &[256, 512]));
        }
    }

    #[test]
    fn distinct_same_name_owned_textures_have_distinct_gpu_views() {
        let gpu = request_test_gpu(None, false, false).expect("texture-cache integration test requires a GPU adapter");
        let mut first = MeshRenderManager::new(Arc::clone(&gpu));
        let mut second = MeshRenderManager::new(gpu);
        let (red, blue) = (solid_texture("same.tga", [255, 0, 0, 255]), solid_texture("same.tga", [0, 0, 255, 255]));
        let mut pass = MaterialPassClass::new();
        pass.set_texture(0, Arc::clone(&red));
        let red_view = first.stage_resources_for(&pass, 0).view_2d;
        let red_again = first.stage_resources_for(&pass, 0).view_2d;
        assert!(Arc::ptr_eq(&red_view, &red_again));
        pass.set_texture(0, Arc::clone(&blue));
        let blue_view = first.stage_resources_for(&pass, 0).view_2d;
        assert!(!Arc::ptr_eq(&red_view, &blue_view), "same-name textures must not alias");
        let red_owner = Arc::downgrade(&red);
        drop(red);
        assert!(red_owner.upgrade().is_none(), "the renderer must not retain the world texture");
        let peer_view = second.stage_resources_for(&pass, 0).view_2d;
        assert!(!Arc::ptr_eq(&blue_view, &peer_view));
        drop(first);
        assert!(Arc::ptr_eq(&peer_view, &second.stage_resources_for(&pass, 0).view_2d));
    }

    #[test]
    fn first_bind_texture_cache_reuses_views_within_its_renderer_only() {
        // C++ assetmgr.cpp:1030-1050 looks up the lowercase name before
        // creating a texture. WGPU resources additionally belong to a device.
        // STANDALONE DEVICE: offscreen texture-cache test, not on the game path.
        let gpu = request_test_gpu(Some("texture-cache-ownership-test"), true, false)
            .expect("texture-cache integration test requires a GPU adapter");
        let mut first = MeshRenderManager::new(Arc::clone(&gpu));
        let mut second = MeshRenderManager::new(gpu);
        let mut texture = TextureClass::new("Unit.TGA", 1, 1);
        texture.replace_pixels(vec![255, 0, 0, 255]).unwrap();
        let retained = first.ensure_gpu_texture_view(&texture).unwrap();
        texture.name = "unit.tga".to_owned();
        let again = first.ensure_gpu_texture_view(&texture).unwrap();
        assert!(Arc::ptr_eq(&retained, &again));
        let independent = second.ensure_gpu_texture_view(&texture).unwrap();
        assert!(!Arc::ptr_eq(&retained, &independent));
        drop(first);
        assert!(Arc::ptr_eq(&independent, &second.ensure_gpu_texture_view(&texture).unwrap()));
        let gpu_texture = second.gpu_device.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: Some("owner-view-test"),
            size: wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let owner_view = gpu_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let wrapped = TextureClass::from_gpu_texture("owner-view", owner_view.clone()).unwrap();
        let cached = second.ensure_gpu_texture_view(&wrapped).unwrap();
        assert_eq!(*cached, owner_view);
        assert!(Arc::ptr_eq(&cached, &second.ensure_gpu_texture_view(&wrapped).unwrap()));
    }

    #[test]
    fn mesh_owned_lighting_overrides_only_the_selected_render_info() {
        let mut scene_info = RenderInfoClass::new(Arc::new(CameraClass::new()));
        scene_info.frame_count = 37;
        scene_info.set_lighting_environment(LightEnvironmentClass::new());

        let mut mesh = MeshClass::new();
        let selected = MeshRenderManager::render_info_for_mesh(&mesh, &scene_info);
        assert!(std::ptr::eq(selected.as_ref(), &scene_info));

        let mesh_environment = Arc::new(LightEnvironmentClass::new());
        mesh.set_lighting_environment(Some(Arc::clone(&mesh_environment)));
        let selected = MeshRenderManager::render_info_for_mesh(&mesh, &scene_info);

        assert_eq!(selected.frame_count, 37);
        assert!(selected.lighting.is_some());
        assert!(
            mesh.get_lighting_environment().is_some_and(|env| Arc::ptr_eq(env, &mesh_environment)),
            "the MeshClass keeps ownership of the exact environment selected for this draw"
        );
    }

}

mod sorting_queue_isolation_tests {
    use super::*;

    fn test_gpu() -> Option<Arc<GpuDevice>> {
        // STANDALONE DEVICE: #[cfg(test)] sorting-queue isolation probe, not on the game path.
        request_test_gpu(Some("sorting-queue-isolation-test"), false, false)
    }

    fn node(device: &wgpu::Device, pipeline: &Arc<wgpu::RenderPipeline>, z: f32) -> ww3d_gpu::SortingNode {
        ww3d_gpu::SortingNode {
            state: ww3d_gpu::SortingState {
                vertex_buffer: Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("sorting-isolation"), size: 64, usage: wgpu::BufferUsages::VERTEX, mapped_at_creation: false,
                })),
                pipeline: Arc::clone(pipeline),
                bind_groups: Vec::new(),
                bind_group_offsets: Vec::new(),
            },
            geometry: ww3d_gpu::SortingGeometry {
                positions: Arc::from(vec![Vec3::new(0.0, 0.0, z), Vec3::new(1.0, 0.0, z), Vec3::new(0.0, 1.0, z)]),
                skinned_positions: None,
                indices: Arc::from(vec![0, 1, 2]),
                index_range: 0..3,
                world_view: Mat4::IDENTITY,
            },
        }
    }

    fn position_pipeline(device: &wgpu::Device) -> Arc<wgpu::RenderPipeline> {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sorting-isolation"),
            source: wgpu::ShaderSource::Wgsl(
                "@vertex fn vs(@location(0) p: vec3<f32>) -> @builtin(position) vec4<f32> { return vec4<f32>(p, 1.0); }
                 @fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }".into(),
            ),
        });
        Arc::new(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sorting-isolation"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module, entry_point: Some("vs"), compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module, entry_point: Some("fs"), compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        }))
    }

    /// C++ `SortingRendererClass` is static; two Rust renderers in one process
    /// must not see or flush each other's sorted triangles.
    #[test]
    fn two_renderers_keep_independent_sorting_queues() {
        let Some(gpu) = test_gpu() else { return };
        let device = gpu.wgpu_device();
        let mut first = MeshRenderManager::new(gpu.clone());
        let mut second = MeshRenderManager::new(gpu.clone());
        let pipeline = position_pipeline(device);
        first.sorting.insert_triangles(node(device, &pipeline, -5.0));
        first.sorting.insert_triangles(node(device, &pipeline, -9.0));
        second.sorting.insert_triangles(node(device, &pipeline, -1.0));
        assert_eq!(first.sorted_batch_count(), 2);
        assert_eq!(second.sorted_batch_count(), 1);

        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sorting-isolation-target"),
            size: wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sorting-isolation-flush"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None, occlusion_query_set: None, timestamp_writes: None, multiview_mask: None,
            });
            first.flush_sorted(&mut pass);
        }
        gpu.queue().submit([encoder.finish()]);
        assert_eq!(first.sorted_batch_count(), 0, "flush drains only its owner");
        assert_eq!(second.sorted_batch_count(), 1, "peer queue is untouched");
        second.discard_sorted();
        assert_eq!(second.sorted_batch_count(), 0);
    }

}

mod bind_cache_reuse_tests {
    use super::*;

}

#[cfg(not(target_arch = "wasm32"))]
mod model_retirement_tests {
    #[test]
    #[ignore = "CPU submission timing with a headless GPU adapter"]
    fn model_submission_micro() {
        use std::time::Instant;

        const MODELS: usize = 8;
        const INSTANCES: usize = 1024;
        const WARMUP: usize = 30;
        const TRIALS: usize = 120;

        let gpu = request_test_gpu(None, false, false).expect("mesh upload requires a GPU adapter");
        let mut renderer = crate::Renderer::new(gpu);
        let info = RenderInfoClass::new(Arc::new(CameraClass::new()));
        let models: Vec<_> = (0..MODELS)
            .map(|i| {
                let color = Vec4::new(i as f32 / MODELS as f32, 0.5, 1.0, 1.0);
                triangle(color).model.as_ref().unwrap().clone()
            })
            .collect();
        let meshes: Vec<_> = (0..INSTANCES)
            .map(|i| {
                let mut mesh = MeshClass::new();
                mesh.model = Some(Arc::clone(&models[i % MODELS]));
                mesh.transform = Mat4::from_translation(Vec3::new(
                    (i % 32) as f32 * 5.0,
                    (i / 32) as f32 * 5.0,
                    0.0,
                ));
                Arc::new(mesh)
            })
            .collect();

        let mut samples = Vec::with_capacity(TRIALS);
        for trial in 0..WARMUP + TRIALS {
            renderer.begin_frame().unwrap();
            let start = Instant::now();
            for mesh in &meshes {
                renderer.queue_mesh_with_shadow(Arc::clone(mesh), true).unwrap();
            }
            let flush = renderer.frame_graph.drain_main(info.clone());
            let elapsed = start.elapsed();
            if trial >= WARMUP {
                samples.push(elapsed);
            }
            assert_eq!(renderer.registered_mesh_models.len(), MODELS);
            assert!(flush.non_mesh_static.is_empty());
            let queues = flush.queues;
            assert!(queues.alpha.is_empty() && queues.additive.is_empty());
            assert!(queues.decals.is_empty() && queues.static_sorted.is_empty());
            for draws in [&queues.opaque, &queues.shadow_casters] {
                assert_eq!(draws.len(), INSTANCES);
                assert!(draws.iter().zip(&meshes).all(|(a, b)| Arc::ptr_eq(a, b)));
            }
        }
        samples.sort_unstable();
        let us = |p: usize| samples[(TRIALS * p).div_ceil(100) - 1].as_secs_f64() * 1e6;
        eprintln!(
            "model_submission_micro models={MODELS} opaque={INSTANCES} shadow={INSTANCES} warmup={WARMUP} trials={TRIALS} p50_us={:.3} p95_us={:.3}",
            us(50), us(95),
        );
    }

    use super::*;
    use std::sync::Weak;

    struct ModelResources {
        model: Weak<MeshModelClass>,
        prepared: Weak<PreparedMeshModel>,
        geometry: Weak<wgpu::Buffer>,
        positions: Weak<[Vec3]>,
        cpu_indices: Weak<[u32]>,
        material: Weak<VertexMaterialClass>,
    }

    impl ModelResources {
        fn observe(renderer: &crate::Renderer, mesh: &MeshClass) -> Self {
            let model = mesh.model.as_ref().unwrap();
            let key = Arc::as_ptr(model) as usize;
            let (owner, prepared) = &renderer.mesh_render_manager.preparedmodels[&key];
            assert!(Weak::ptr_eq(owner, &Arc::downgrade(model)));
            assert!(Weak::ptr_eq(&renderer.registered_mesh_models[&key].owner, owner));
            assert_eq!(prepared.geometry.size(), prepared.vertex_bytes + 4 * u64::from(prepared.index_count));
            Self {
                model: Arc::downgrade(model),
                prepared: Arc::downgrade(prepared),
                geometry: Arc::downgrade(&prepared.geometry),
                positions: Arc::downgrade(&prepared.positions),
                cpu_indices: Arc::downgrade(&prepared.indices),
                material: Arc::downgrade(prepared.material_passes[0].vertex_material.as_ref().unwrap()),
            }
        }

        fn assert_retired(&self) {
            assert!(self.model.upgrade().is_none(), "registry retained the source model");
            assert!(self.prepared.upgrade().is_none(), "prepared GPU cache retained the model");
            assert!(self.geometry.upgrade().is_none(), "geometry buffer still owned");
            assert!(self.positions.upgrade().is_none(), "prepared positions still owned");
            assert!(self.cpu_indices.upgrade().is_none(), "prepared indices still owned");
            assert!(self.material.upgrade().is_none(), "prepared material still owned");
        }
    }

    fn triangle(color: Vec4) -> Arc<MeshClass> {
        // Rebuilt point groups retain a name but allocate independent models:
        // pointgr.rs set_arrays -> ensure_mesh -> build_render_mesh -> queue_mesh.
        let mut model = make_triangle_model("rebuilt-point-group", [(-2.0, -2.0, 0.0), (2.0, -2.0, 0.0), (0.0, 2.0, 0.0)]);
        let mut material = VertexMaterialClass::new("retired-material");
        material.use_lighting = false;
        let mut pass = MaterialPassClass::new();
        pass.vertex_material = Some(Arc::new(material));
        pass.diffuse_vertex_colors = Some(vec![color; 3]);
        model.material_passes.push(pass);
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::new(model));
        Arc::new(mesh)
    }

    #[test]
    fn cached_materials_keep_batch_shadow_rules_and_instance_overrides() {
        use crate::rendering::frame_graph::{FrameGraphQueue, ModelSubmission};
        use crate::rendering::shader_system::{AlphaTestType, ShaderClass};

        let mut mesh = triangle(Vec4::ONE);
        let instance = Arc::get_mut(&mut mesh).unwrap();
        let model = Arc::get_mut(instance.model.as_mut().unwrap()).unwrap();
        let mut glass = MaterialPassClass::new();
        glass.shader = ShaderClass::get_alpha_shader();
        model.material_passes.push(glass);
        let mixed = ModelSubmission::analyse(instance.model.as_deref());
        assert_eq!(mixed.color_queue(instance), FrameGraphQueue::Alpha);
        assert!(mixed.casts_shadow(instance), "solid hull behind glass");
        instance.is_decal_instance = true;
        assert!(!mixed.casts_shadow(instance));
        instance.is_decal_instance = false;
        instance.set_presentation_opacity(0.5);
        assert!(!mixed.casts_shadow(instance));
        instance.set_presentation_opacity(1.0);

        // Explicit per-face batches take priority over the authored pass list.
        let model = Arc::get_mut(instance.model.as_mut().unwrap()).unwrap();
        let mut cutout = MaterialPassClass::new();
        cutout.shader.set_alpha_test(AlphaTestType::Enable);
        model.material_batches.push(MeshMaterialBatch {
            source_pass_index: 0,
            material_pass: cutout,
            face_indices: vec![0],
        });
        let foliage = ModelSubmission::analyse(instance.model.as_deref());
        assert!(!foliage.casts_shadow(instance));
    }

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn registered_materials_follow_model_lifetime_across_color_and_shadow_draws() {
        use crate::rendering::shader_system::ShaderClass;

        let gpu = request_test_gpu(None, false, false).expect("mesh upload requires a GPU adapter");
        let mut renderer = crate::Renderer::new(gpu);
        let info = RenderInfoClass::new(Arc::new(CameraClass::new()));
        let mut solid = triangle(Vec4::ONE);
        let mut faded = MeshClass::new();
        faded.model = solid.model.clone();
        faded.set_presentation_opacity(0.5);
        let faded = Arc::new(faded);
        for _ in 0..2 {
            renderer.begin_frame().unwrap();
            renderer.queue_mesh_with_shadow(faded.clone(), true).unwrap();
            renderer.queue_mesh_with_shadow(solid.clone(), true).unwrap();
            assert_eq!(renderer.registered_mesh_models.len(), 1);
            let queues = renderer.frame_graph.drain_main(info.clone()).queues;
            assert_eq!(queues.opaque.len(), 1);
            assert!(Arc::ptr_eq(&queues.opaque[0], &solid));
            assert_eq!(queues.alpha.len(), 1);
            assert!(Arc::ptr_eq(&queues.alpha[0], &faded));
            assert_eq!(queues.shadow_casters.len(), 1);
            assert!(Arc::ptr_eq(&queues.shadow_casters[0], &solid));
        }
        drop(faded);
        let old = ModelResources::observe(&renderer, &solid);
        // Same name and revision, but replacement materials must be reclassified.
        let model = Arc::get_mut(&mut solid).unwrap().model.as_mut().unwrap();
        let pass = &mut Arc::make_mut(model).material_passes[0];
        pass.shader = ShaderClass::get_alpha_shader();
        pass.vertex_material = None;
        renderer.queue_mesh_with_shadow(solid.clone(), true).unwrap();
        let queues = renderer.frame_graph.drain_main(info.clone()).queues;
        assert!(queues.opaque.is_empty() && queues.shadow_casters.is_empty());
        assert_eq!(queues.alpha.len(), 1);
        assert!(Arc::ptr_eq(&queues.alpha[0], &solid));
        renderer.begin_frame().unwrap();
        assert_eq!(renderer.registered_mesh_models.len(), 1);
        old.assert_retired();
    }

}

mod indirect_draw_and_shadow_cache_tests {
    use super::*;
    use crate::bounding_volumes::aabox::AABoxClass;
    use crate::rendering::mesh_system::shadow_cache::ShadowCasterId;
    use crate::rendering::wgpu_renderer::indirect_draw::{CullUniforms, DrawIndexedIndirectArgs, GpuMeshPrototype, GpuObjectInstance, VISIBLE_BIT};
    use glam::Quat;
    use std::mem::size_of;

    fn cube_model(name: &str) -> Arc<MeshModelClass> {
        let pts = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let quads = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [1, 2, 6, 5],
            [0, 4, 7, 3],
        ];
        let mut model = MeshModelClass::new(name);
        model.vertices = pts
            .into_iter()
            .map(|[x, y, z]| W3dVectorStruct { x, y, z })
            .collect();
        for q in quads {
            for vindex in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                model.triangles.push(W3dTriangleStruct {
                    vindex,
                    attributes: 0,
                    normal: W3dVectorStruct {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    distance: 0.0,
                });
            }
        }
        Arc::new(model)
    }

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn field_skin_matches_the_original_stream_at_both_detail_levels() {
        use crate::rendering::wgpu_main_renderer::{FramePhase, ScopedNativePass, WgpuMainRenderer};

        let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
            width: 64,
            height: 64,
            ..Default::default()
        }).unwrap();
        let mut renderer = WgpuMainRenderer::from_engine(engine, Default::default()).unwrap();
        let handle = renderer.renderer_handle();
        let mut camera = CameraClass::new();
        camera.set_view_matrix(Mat4::IDENTITY);
        camera.set_projection_matrix(Mat4::IDENTITY);
        handle.lock().unwrap().set_camera(camera);

        // The first and last keys shift the two tunics in opposite directions.
        // Halfway samples exercise HRawAnim's nearest-even frame selection.
        let clip = crate::rendering::mesh_system::RawSkinClip::new(
            [-0.125, 0., 0.125].map(|y| {
                Arc::new(vec![Mat4::ZERO, Mat4::from_translation(Vec3::Y * y)])
            }).into(),
        ).unwrap();
        #[derive(Clone, Copy, PartialEq)]
        enum Pose { Bind, Direct, Raw }
        let mut draw = |packed: bool, scale: f32, pose: Pose| {
            let make_skin = || {
                let mut model = make_triangle_model("field", [(-0.3, -0.4, 0.5), (0.3, -0.4, 0.5), (0., 0.4, 0.5)]);
                model.set_vertex_bone_links(vec![1; 3]);
                model.triangles.push(make_tri([2, 1, 0], 0., -1.));
                model.index_count = 6;
                model
            };
            let mut model = make_skin();
            if packed {
                // The same visible geometry in both ranges. An extra degenerate
                // triangle makes the secondary range strictly smaller.
                model.distant = Some(Arc::new(make_skin()));
                model.triangles.push(make_tri([0, 0, 0], 0., 1.));
                model.index_count = 9;
            }
            let mut pass = MaterialPassClass::new();
            let mut mat = VertexMaterialClass::new("tunic");
            mat.use_lighting = false;
            mat.diffuse = Vec3::ONE;
            pass.vertex_material = Some(Arc::new(mat));
            pass.set_texture(0, solid_texture("cloth", [30, 170, 240, 255]));
            model.material_passes.push(pass);
            let model = Arc::new(model);
            // Force the compatible raster fallback on this renderer alone.
            let saved = if pose == Pose::Direct {
                Some(handle.lock().unwrap().mesh_render_manager.gpu_indirect.take().unwrap())
            } else {
                None
            };
            renderer.begin_frame().unwrap();
            for x in [-0.5, 0.5] {
                let mut mesh = MeshClass::new();
                mesh.model = Some(model.clone());
                mesh.set_transform(Mat4::from_translation(Vec3::X * x) * Mat4::from_scale(Vec3::splat(scale)));
                let phase = if pose == Pose::Bind { 1. } else { x + 1. };
                let frame = clip.sample(phase).unwrap();
                if pose == Pose::Raw {
                    mesh.set_raw_skin(frame);
                } else {
                    mesh.set_shared_bone_palette(frame.palette().clone());
                }
                handle.lock().unwrap().queue_mesh(Arc::new(mesh)).unwrap();
            }
            let mut target = None;
            renderer.enqueue_scoped_native_pass(FramePhase::Terrain, ScopedNativePass::TerrainGround);
            renderer.end_frame_with_scoped_native_passes(false, None, Some(&mut |_, frame| {
                target = Some(frame.color_view_arc());
                frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                    color: wgpu::Color::BLACK,
                    depth: 1.,
                });
                Ok(())
            })).unwrap();
            let mut owner = handle.lock().unwrap();
            if let Some(indirect) = saved {
                assert!(owner.mesh_render_manager.gpu_indirect.replace(indirect).is_none());
            }
            if pose == Pose::Raw {
                let indirect = owner.mesh_render_manager.gpu_indirect.as_ref().unwrap();
                assert!(indirect.live_clips().any(|c| Arc::ptr_eq(&c, &clip)));
            }
            let gpu = owner.gpu_device();
            let encoder = gpu.wgpu_device().create_command_encoder(&Default::default());
            let image = read_back_texture(gpu, encoder, target.unwrap().texture(), 256, 64, "field");
            for x in [16, 48] {
                let offset = (32 * 64 + x) * 4;
                assert_ne!(image[offset..offset + 3], image[..3]);
            }
            image
        };
        for scale in [1., 0.18] {
            let reference = draw(false, scale, Pose::Bind);
            let field = draw(true, scale, Pose::Bind);
            assert!(reference == field, "changed skin pixels at scale {scale}");
            let direct = draw(false, scale, Pose::Direct);
            let sampled = draw(true, scale, Pose::Raw);
            assert!(direct != reference, "pose had no visible effect at scale {scale}");
            assert!(direct == sampled, "raw skin changed pixels at scale {scale}");
        }
    }

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn terrain_and_crowd_share_current_depth_without_lag_or_stale_instances() {
        use crate::rendering::wgpu_main_renderer::{
            FramePhase, ScopedNativePass, WgpuMainRenderer,
        };

        let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
            width: 64,
            height: 64,
            ..Default::default()
        })
        .unwrap();
        let mut renderer = WgpuMainRenderer::from_engine(engine, Default::default()).unwrap();
        let handle = renderer.renderer_handle();
        let mut camera = CameraClass::new();
        camera.set_view_matrix(Mat4::IDENTITY);
        camera.set_projection_matrix(Mat4::IDENTITY);
        handle.lock().unwrap().set_camera(camera);

        // Real opaque batches, above the threshold for reading scene depth.
        let mut model = make_triangle_model(
            "crowd",
            [(-0.05, -0.05, 0.7), (0.05, -0.05, 0.7), (0.0, 0.05, 0.7)],
        );
        model.triangles.resize(1320, make_tri([0, 1, 2], 0., 1.));
        model.triangles[1] = make_tri([2, 1, 0], 0., -1.);
        model.index_count = 3960;
        let model = Arc::new(model);
        // Change the receiver in place, then remove the terrain pass entirely.
        for (depth, expected) in [(Some(0.2), 0), (Some(1.), 256), (Some(0.3), 0), (None, 256)] {
            let mut receiver = None;
            renderer.begin_frame().unwrap();
            {
                let mut owner = handle.lock().unwrap();
                for _ in 0..256 {
                    let mut mesh = MeshClass::new();
                    mesh.model = Some(Arc::clone(&model));
                    owner.queue_mesh(Arc::new(mesh)).unwrap();
                }
            }
            if depth.is_some() {
                renderer.enqueue_scoped_native_pass(
                    FramePhase::Terrain,
                    ScopedNativePass::TerrainGround,
                );
            }
            renderer
                .end_frame_with_scoped_native_passes(
                    false,
                    None,
                    Some(&mut |kind, frame| {
                        assert_eq!(kind, ScopedNativePass::TerrainGround);
                        receiver = Some(frame.color_view_arc());
                        frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                            color: wgpu::Color { r: 0.1, g: 0.5, b: 0.8, a: 1. },
                            depth: depth.unwrap(),
                        });
                        Ok(())
                    }),
                )
                .unwrap();
            let owner = handle.lock().unwrap();
            let buffer = owner
                .mesh_render_manager
                .gpu_indirect
                .as_ref()
                .unwrap()
                .indirect_buffer()
                .expect("crowd reached the indirect path");
            let args = readback_pod::<u32>(owner.gpu_device(), buffer, 5);
            assert_eq!(args[0], 3960);
            // Apple GPUs keep depth on tile and reject hidden pixels in the
            // hardware depth test. Other backends compact this dense batch.
            let submitted = if cfg!(target_vendor = "apple") { 256 } else { expected };
            assert_eq!(args[1], submitted, "receiver depth {depth:?}");
            if let Some(view) = receiver {
                let gpu = owner.gpu_device();
                let encoder = gpu.wgpu_device().create_command_encoder(&Default::default());
                let image = read_back_texture(gpu, encoder, view.texture(), 256, 64, "receiver");
                let visible = (30..34).any(|y| (30..34).any(|x| {
                    let offset = (y * 64 + x) * 4;
                    image[offset..offset + 3] != image[..3]
                }));
                assert_eq!(visible, expected != 0, "visible pixels at depth {depth:?}");
            }
        }
    }

    fn readback_pod<T: bytemuck::Pod>(
        gpu: &GpuDevice,
        buffer: &wgpu::Buffer,
        count: usize,
    ) -> Vec<T> {
        let device = gpu.wgpu_device();
        let byte_len = (count * size_of::<T>()) as u64;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("indirect-draw-wiring-readback"),
            size: byte_len,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, byte_len);
        gpu.queue().submit([encoder.finish()]);

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();
        let out = bytemuck::cast_slice(&data).to_vec();
        drop(data);
        staging.unmap();
        out
    }

    fn noop_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("indirect-draw-wiring-noop"),
            source: wgpu::ShaderSource::Wgsl(
                "@vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
                 @fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }"
                    .into(),
            ),
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("indirect-draw-wiring-noop"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    }

}

mod gpu_anim_batch_tests {
    use super::*;
    use crate::rendering::wgpu_renderer::gpu_anim_library::{ANIM_FLAG_INDEPENDENT_BLEND_TIME, AnimClipDesc, AnimInstanceParams, GpuBonePose, NO_INDEX};
    use glam::Quat;

    fn make_soldier_mesh(name: &str, bone_count: usize, color: Vec4) -> Arc<MeshModelClass> {
        let mut model = MeshModelClass::new(name);
        // One small triangle attached rigidly to each bone so every skeleton
        // level contributes visible pixels when posed by GPU compute or CPU.
        for bone in 0..bone_count {
            let y_off = bone as f32 * 0.25 - 0.6;
            let base = model.vertices.len() as u32;
            for (dx, dy) in [(-0.45, -0.35), (0.45, -0.35), (0.0, 0.45)] {
                model.vertices.push(W3dVectorStruct {
                    x: dx,
                    y: y_off + dy,
                    z: 0.0,
                });
                model.vertex_influences.push(W3dVertInfStruct {
                    bone_idx: bone as u16,
                    pad: [0; 6],
                });
            }
            model
                .triangles
                .push(make_tri([base, base + 1, base + 2], 0.0, 1.0));
        }
        model.set_flag(MeshGeometryClass::SKIN, true);
        model.vertex_count = model.vertices.len() as u32;
        model.index_count = (model.triangles.len() * 3) as u32;

        let mut material = VertexMaterialClass::new(&format!("{name}-mat"));
        material.use_lighting = false;
        material.diffuse = Vec3::ONE;
        material.specular = Vec3::ZERO;
        let mut pass = MaterialPassClass::new();
        pass.vertex_material = Some(Arc::new(material));
        pass.diffuse_vertex_colors = Some(vec![color; model.vertices.len()]);
        model.material_passes.push(pass);
        Arc::new(model)
    }

    fn build_clip_poses(
        parents: &[i32],
        frame_count: u32,
        angle_scale: f32,
    ) -> Vec<GpuBonePose> {
        let bone_count = parents.len();
        let mut poses = Vec::with_capacity(frame_count as usize * bone_count);
        for f in 0..frame_count {
            let t = f as f32 / frame_count.max(1) as f32;
            for b in 0..bone_count {
                let phase = t * std::f32::consts::TAU + b as f32 * 0.4;
                let tr = if b == 0 {
                    Vec3::new(0.0, phase.sin() * 0.15, 0.0)
                } else {
                    Vec3::new(0.12, 0.18, 0.0)
                };
                let rot = Quat::from_rotation_z(phase.sin() * angle_scale);
                poses.push(GpuBonePose::from_trs(tr, rot, 1.0));
            }
        }
        poses
    }

    fn count_color_pixels(
        data: &[u8],
        width: usize,
        height: usize,
        bytes_per_row: usize,
        pred: impl Fn(u8, u8, u8) -> bool,
    ) -> usize {
        let mut count = 0usize;
        for y in 0..height {
            for x in 0..width {
                let off = y * bytes_per_row + x * 4;
                if pred(data[off], data[off + 1], data[off + 2]) {
                    count += 1;
                }
            }
        }
        count
    }

}
