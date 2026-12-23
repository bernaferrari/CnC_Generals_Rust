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
    assert_eq!(prepared.geometry.size(), prepared.vertex_bytes + 9 * 4);
    assert_eq!(prepared.index_count, 6);
    assert_eq!(&*prepared.indices, &[0, 1, 2, 2, 1, 0]);
    let pose = [Mat4::IDENTITY, Mat4::from_translation(Vec3::X * 10.)];
    let [x, y, z, radius] = prepared.bounds.sphere(&pose);
    let center = Vec3::new(x, y, z);
    assert!(center.length() <= radius + 1e-5);
    assert!(center.distance(Vec3::X * 12.) <= radius + 1e-5);
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn mixed_skin_detail_matches_individual_reference_depths() {
    let gpu = request_test_gpu(Some("skin-lod"), false, false).expect("requires a GPU adapter");
    let device = gpu.wgpu_device();
    let split = device.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE);
    let format = wgpu::TextureFormat::Depth32Float;
    let mut manager = new_test_manager(gpu.clone(), format);
    let mut arena = FrameUniformArena::new(&gpu, 1 << 20);
    let target = OffscreenTarget::new(device, "skin-lod", 64, 64, format, false, true);
    let info = perspective_info();
    let mut near = make_triangle_model("near", [(-1., -1., 0.), (1., -1., 0.), (0., 1., 0.)]);
    // Use visibly different geometry so drawing the full mesh twice cannot pass.
    let mut far = make_triangle_model("far", [(-2., 0., 0.), (2., 0., 0.), (0., 2., 0.)]);
    near.triangles.push(make_tri([0, 1, 2], 0., 1.));
    near.index_count = 6;
    near.set_vertex_bone_links(vec![0; 3]);
    far.set_vertex_bone_links(vec![0; 3]);
    let far = Arc::new(far);
    near.distant = Some(far.clone());
    let near = Arc::new(near);
    let soldier = |model, x, scale, y| {
        let mut mesh = MeshClass::new();
        mesh.model = Some(model);
        mesh.transform = Mat4::from_translation(Vec3::X * x) * Mat4::from_scale(Vec3::splat(scale));
        mesh.set_bone_palette(vec![Mat4::from_translation(Vec3::Y * y)]);
        Arc::new(mesh)
    };
    let mut batch = [soldier(near.clone(), -1.5, 1., 0.), soldier(near.clone(), 1.5, 0.3, -1.)];
    let reference = [soldier(near.clone(), -1.5, 1., 0.), soldier(if split { far } else { near }, 1.5, 0.3, -1.)];
    let clip = super::super::RawSkinClip::new(vec![
        Arc::new(vec![Mat4::IDENTITY]),
        Arc::new(vec![Mat4::from_translation(-Vec3::Y)]),
        Arc::new(vec![Mat4::from_translation(Vec3::Y * 100.)]),
    ]).unwrap();
    for (soldier, phase) in batch.iter_mut().zip([0.5, 0.75]) {
        let mesh = Arc::get_mut(soldier).unwrap();
        mesh.set_raw_skin(clip.sample(phase).unwrap());
        // Both endpoints are offscreen. The cull kernel must interpolate
        // each root without disturbing either pose or the detail selection.
        let end = mesh.transform.w_axis.truncate() + Vec3::X * 32.;
        mesh.rigid_motion = Some((end, -Vec3::X * 64., 0.5));
        mesh.transform.w_axis = end.extend(1.);
    }
    let mut draw = |indirect, batch: &[Arc<MeshClass>]| {
        manager.begin_frame_caches();
        manager.reset_stats();
        arena.reset();
        let mut encoder = device.create_command_encoder(&Default::default());
        if indirect {
            let vp = info.camera.get_cached_view_projection_matrix();
            manager.prepare_indirect_frame(batch, &vp, [0., 0., 64., 64.], &mut encoder, false);
            assert_eq!(manager.indirect_batch_for(&batch[0]).unwrap().split_lod, split);
            let plan = manager.indirect_plan.as_ref().unwrap();
            assert!(Arc::ptr_eq(&plan.clips[0], &clip), "live page moved with draw order");
        } else {
            manager.clear_indirect_plan();
        }
        {
            let mut pass = target.begin_pass(&mut encoder, "skin-lod");
            if indirect {
                manager.render_pass(&mut pass, batch, &[], &info, &mut arena).unwrap();
                assert_eq!(manager.stats.draw_calls, if split { 2 } else { 1 });
            } else {
                manager.render_pass(&mut pass, &[], &reference, &info, &mut arena).unwrap();
            }
        }
        arena.flush(&gpu);
        read_back_texture(&gpu, encoder, &target.depth, 256, 64, "skin-lod")
    };
    let actual = draw(true, &batch);
    assert_eq!(draw(true, &batch), actual, "second draw must reuse the resident clip");
    let expected = draw(false, &batch);
    // A newly visible animation is drawn first. It must not evict the old one.
    let other = super::super::RawSkinClip::new(vec![
        Arc::new(vec![Mat4::from_translation(Vec3::Y * 100.)]),
        Arc::new(vec![Mat4::from_translation(Vec3::Y * 100.)]),
        Arc::new(vec![Mat4::IDENTITY]),
    ]).unwrap();
    Arc::get_mut(&mut batch[0]).unwrap().set_raw_skin(other.sample(1.5).unwrap());
    assert!(draw(true, &batch) == expected);
    // Transition through a mixed raw/controlled batch and back to a fully
    // dynamic table. Replacing a palette must retire its clip reference.
    for (i, y) in [0., -1.].into_iter().enumerate() {
        let mesh = Arc::get_mut(&mut batch[i]).unwrap();
        mesh.set_bone_palette(vec![Mat4::from_translation(Vec3::Y * y)]);
        assert!(mesh.raw_skin.is_none());
        assert!(draw(true, &batch) == expected, "dynamic pose {i} displaced a soldier");
    }
    manager.clear_indirect_plan();
    drop(other);
    drop(clip);
    assert_eq!(manager.gpu_indirect.as_ref().unwrap().live_clips().count(), 0);
    for side in [0, 32] {
        assert!(actual.chunks_exact(256).any(|row| {
            row[side * 4..(side + 32) * 4].chunks_exact(4).any(|d| d != 1f32.to_ne_bytes())
        }), "missing soldier on side {side}");
    }
    assert!(actual == expected, "GPU detail selection or palette addressing changed the depth image");
}

fn solid_texture(name: &str, rgba: [u8; 4]) -> Arc<TextureClass> {
    let mut texture = TextureClass::new(name, 1, 1);
    texture.replace_pixels(rgba.to_vec()).unwrap();
    Arc::new(texture)
}

fn perspective_info() -> RenderInfoClass {
    let mut camera = CameraClass::new();
    camera.set_clip_planes(0.1, 100.0);
    camera.set_view_matrix(Mat4::look_at_rh(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y));
    camera.set_projection_matrix(Mat4::perspective_rh(1.0, 1.0, 0.1, 100.0));
    RenderInfoClass::new(Arc::new(camera))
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
    fn replacement_changes_pixels_through_real_mesh_draw() {
        let gpu = request_test_gpu(None, false, false).expect("material draw test requires a GPU adapter");
        let mut manager = new_test_manager(Arc::clone(&gpu), wgpu::TextureFormat::Depth32Float);
        let old = solid_texture("same-name", [255, 0, 0, 255]);
        let new = solid_texture("same-name", [0, 0, 255, 255]);
        let mut material = MaterialPassClass::new();
        material.set_texture(0, Arc::clone(&old));
        material.shader.set_texturing_enable(true);
        let mut model = make_triangle_model("material-draw", [(-2.0, -2.0, 0.0), (2.0, -2.0, 0.0), (0.0, 2.0, 0.0)]);
        model.material_passes.push(material.clone());
        model.material_batches.push(MeshMaterialBatch { source_pass_index: 0, material_pass: material, face_indices: vec![0] });
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::new(model));
        let info = perspective_info();
        let mut arena = Some(FrameUniformArena::new(&gpu, 1 << 20));
        let mut draw = |manager: &mut MeshRenderManager, mesh: &MeshClass, replace_arena: bool| -> [u8; 4] {
            if replace_arena {
                drop(arena.take());
                arena = Some(FrameUniformArena::new(&gpu, 1 << 20));
            }
            let arena = arena.as_mut().unwrap();
            arena.reset();
            manager.begin_frame_caches();
            let target = OffscreenTarget::new(
                gpu.wgpu_device(), "material-draw-test", 64, 64, wgpu::TextureFormat::Depth32Float, true, false,
            );
            // The same frame arena remains alive across draws, as in the renderer.
            let mut encoder = gpu.wgpu_device().create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            {
                let mut render = target.begin_pass(&mut encoder, "material-draw-test");
                manager.render_pass(&mut render, &[Arc::new(mesh.clone())], &[], &info, arena).unwrap();
            }
            let data = read_back_texture(&gpu, encoder, &target.color, 256, target.height, "material-draw-readback");
            data[32 * 256 + 32 * 4..32 * 256 + 32 * 4 + 4].try_into().unwrap()
        };
        let red = draw(&mut manager, &mesh, false);
        mesh.replace_texture(&old, &new);
        let blue = draw(&mut manager, &mesh, false);
        assert!(red[0] > red[2] + 8, "original texture must draw red: {red:?}");
        assert!(blue[2] > blue[0] + 8, "replacement texture must draw blue: {blue:?}");

        // Draw materials obtained from real W3D chunks through the same GPU path.
        fn chunk(kind: ww3d_core::W3DChunkType, nested: bool, body: Vec<u8>) -> Vec<u8> {
            let len = body.len() as u32 | if nested { 0x8000_0000 } else { 0 };
            [kind.as_u32().to_le_bytes().to_vec(), len.to_le_bytes().to_vec(), body].concat()
        }
        fn words(values: &[u32]) -> Vec<u8> { values.iter().flat_map(|v| v.to_le_bytes()).collect() }
        fn fixture(flags: u32, wrapped: bool) -> Vec<u8> {
            use ww3d_core::W3DChunkType as C;
            let mut header = words(&[0x30000, flags]);
            header.extend_from_slice(b"Mesh\0\0\0\0\0\0\0\0\0\0\0\0");
            header.extend_from_slice(&[0; 16]);
            header.extend(words(&[1, 3, 0, 0, 0, 0, 0, 7, 1]));
            header.extend_from_slice(&[0; 40]);
            let mut vmat = words(&[4 << 16]);
            vmat.extend_from_slice(&[255, 255, 255, 0, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            vmat.extend(words(&[0, 1.0f32.to_bits(), 0]));
            let material = chunk(C::VertexMaterial, true, [
                chunk(C::VertexMaterialName, false, b"Animated\0".to_vec()),
                chunk(C::VertexMaterialInfo, false, vmat),
                chunk(C::VertexMapperArgs0, false, b"UPerSec=0.25;VPerSec=-0.5\0".to_vec()),
            ].concat());
            let pass = chunk(C::MaterialPass, true, [
                chunk(C::VertexMaterialIds, false, words(&[0])),
                chunk(C::ShaderIds, false, words(&[0])),
                chunk(C::Dcg, false, vec![255; 12]),
            ].concat());
            let materials = [
                chunk(C::MaterialInfo, false, words(&[1, 1, 1, 0])),
                chunk(C::Shaders, false, vec![3, 1, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]),
                chunk(C::VertexMaterials, true, material),
                pass,
            ].concat();
            let vbits: Vec<u32> = [-2.0f32, -2.0, 0.0, 2.0, -2.0, 0.0, 0.0, 2.0, 0.0].into_iter().map(f32::to_bits).collect();
            let nbits: Vec<u32> = [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0].into_iter().map(f32::to_bits).collect();
            let mut body = [
                chunk(C::MeshHeader3, false, header),
                chunk(C::Vertices, false, words(&vbits)),
                chunk(C::VertexNormals, false, words(&nbits)),
                chunk(C::Triangles, false, words(&[0, 1, 2, 0, 0, 0, 1.0f32.to_bits(), 0])),
            ].concat();
            if wrapped {
                body.extend(chunk(C::PrelitVertex, true, materials.clone()));
                body.extend(chunk(C::PrelitLightmapMultiPass, true, materials));
            } else {
                body.extend(materials);
            }
            chunk(C::Mesh, true, body)
        }
        let vertex = ww3d_core::w3d_format::W3D_MESH_FLAG_PRELIT_VERTEX;
        let multipass = ww3d_core::w3d_format::W3D_MESH_FLAG_PRELIT_LIGHTMAP_MULTI_PASS;
        let mut draw_fixture = |manager: &mut MeshRenderManager, flags, wrapped, replace_arena| {
            let mut assets = ww3d_assets::AssetManager::new();
            assets.load_w3d_from_bytes(&fixture(flags, wrapped)).unwrap();
            let prototype = assets.get_prototype_as::<ww3d_assets::prototypes::MeshPrototype>("Mesh").unwrap();
            let expected = if flags & multipass != 0 {
                Some(ww3d_core::PrelitMode::LightmapMultiPass)
            } else if flags & vertex != 0 {
                Some(ww3d_core::PrelitMode::Vertex)
            } else {
                None
            };
            assert_eq!(prototype.selected_prelit_mode, expected);
            let mut model = MeshModelClass::from_mesh_prototype(prototype, None).unwrap();
            let material = model.material_passes[0].clone();
            assert_eq!(material.vertex_material.as_ref().unwrap().use_lighting, expected != Some(ww3d_core::PrelitMode::Vertex));
            assert_eq!(material.mapper_id, 4);
            assert_eq!(material.mapper_args, [250, -500, 0, 0]);
            model.material_batches.push(MeshMaterialBatch { source_pass_index: 0, material_pass: material, face_indices: vec![0] });
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::new(model));
            draw(manager, &mesh, replace_arena)
        };
        let selected = draw_fixture(&mut manager, vertex | multipass, true, false);
        let ordinary = draw_fixture(&mut manager, 0, false, false);
        let vertex_only = draw_fixture(&mut manager, vertex, true, false);
        let replaced_arena_selected = draw_fixture(&mut manager, vertex | multipass, true, true);
        assert_eq!(selected, ordinary, "selected multipass must light like ordinary geometry");
        assert!(vertex_only[0] > selected[0] + 8, "vertex-lit output {vertex_only:?} must differ from dynamically lit {selected:?}");
        assert_eq!(replaced_arena_selected, selected, "replacing the uniform arena must not bind an old page");
    }

    #[test]
    fn replaced_polygon_batch_selects_new_gpu_texture_and_preserves_peer() {
        let gpu = request_test_gpu(None, false, false).expect("material-binding integration test requires a GPU adapter");
        let mut manager = MeshRenderManager::new(gpu);
        let (red, blue) = (solid_texture("same.tga", [255, 0, 0, 255]), solid_texture("same.tga", [0, 0, 255, 255]));
        let mut pass = MaterialPassClass::new();
        pass.set_texture(0, Arc::clone(&red));
        let red_view = manager.stage_resources_for(&pass, 0).view_2d;
        let mut model = MeshModelClass::new("source");
        model.material_passes.push(pass.clone());
        model.material_batches.push(MeshMaterialBatch { source_pass_index: 0, material_pass: pass, face_indices: vec![0] });
        model.triangles.push(make_tri([0, 1, 2], 1.0, 0.0));
        let shared = Arc::new(model);
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::clone(&shared));
        mesh.replace_texture(&red, &blue);
        let (_, _, updated) = material_batch_index_data(mesh.model.as_ref().unwrap()).unwrap();
        let (_, _, original) = material_batch_index_data(&shared).unwrap();
        let updated_view = manager.stage_resources_for(&updated[0], 0).view_2d;
        let original_view = manager.stage_resources_for(&original[0], 0).view_2d;
        assert!(!Arc::ptr_eq(&updated_view, &red_view));
        assert!(Arc::ptr_eq(&original_view, &red_view));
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

    #[test]
    fn utb_headless_body_mesh_paints_pixels() {
        // STANDALONE DEVICE: #[cfg(test)] UTB headless probe, not on the game path.
        let Some(gpu) = request_test_gpu(Some("utb-body-paint-test"), true, true) else { return };
        let mut manager = new_test_manager(gpu.clone(), wgpu::TextureFormat::Depth32Float);
        // 894-vertex body: 298 disjoint triangles over a 24x13-ish grid.
        let mut model = MeshModelClass::new("utb_body");
        let (mut gx, mut gy) = (0u32, 0u32);
        while model.vertices.len() + 3 <= 894 {
            let (x0, y0) = (gx as f32 * 0.22 - 2.2, gy as f32 * 0.22 - 1.5);
            for (dx, dy) in [(0.0, 0.0), (0.2, 0.0), (0.0, 0.2)] {
                model.vertices.push(W3dVectorStruct { x: x0 + dx, y: y0 + dy, z: 0.0 });
            }
            let base = model.vertices.len() as u32 - 3;
            model.triangles.push(make_tri([base, base + 1, base + 2], 0.0, 1.0));
            gx += 1;
            if gx >= 20 { gx = 0; gy += 1; }
        }
        model.vertex_count = model.vertices.len() as u32;
        model.index_count = (model.triangles.len() * 3) as u32;
        let mut mesh = MeshClass::new();
        mesh.model = Some(Arc::new(model));
        mesh.transform = Mat4::IDENTITY;

        let info = perspective_info();
        let mut arena = FrameUniformArena::new(&gpu, 1 << 20);
        let target = OffscreenTarget::new(
            gpu.wgpu_device(), "utb-body", 64, 64, wgpu::TextureFormat::Depth32Float, true, true,
        );
        let mut encoder = gpu.wgpu_device().create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("utb-body-encoder") });
        {
            let mut pass = target.begin_pass(&mut encoder, "utb-body-pass");
            pass.set_viewport(0.0, 0.0, 64.0, 64.0, 0.0, 1.0);
            pass.set_scissor_rect(0, 0, 64, 64);
            manager.render_pass(&mut pass, &[Arc::new(mesh)], &[], &info, &mut arena)
                .expect("headless mesh render_pass must succeed");
        }
        let bytes_per_row: u32 = (64u32 * 4).div_ceil(256) * 256;
        let data = read_back_texture(&gpu, encoder, &target.color, bytes_per_row, target.height, "utb-body-readback");
        let mut painted = 0usize;
        for y in 0..64usize {
            for x in 0..64usize {
                let off = y * bytes_per_row as usize + x * 4;
                if data[off] > 8 || data[off + 1] > 8 || data[off + 2] > 8 { painted += 1; }
            }
        }
        eprintln!("UTB headless body painted pixels = {painted}/4096");
        assert!(painted > 64, "headless body mesh must paint pixels, painted={painted}");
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

    #[test]
    fn skinned_mesh_submission_sorts_using_current_palette() {
        let Some(gpu) = test_gpu() else {
            eprintln!("skipping posed sorting: no WGPU adapter");
            return;
        };
        let device = gpu.wgpu_device();
        let mut manager = new_test_manager(gpu.clone(), ww3d_gpu::SCENE_DEPTH_FORMAT);
        let runtime = Arc::new(crate::process_state::Renderer3dState::new());
        StaticSortManager::set_sorting_enabled(&runtime, true);
        manager.renderer_3d = Some(runtime);

        let mut model = MeshModelClass::new("posed_sorting");
        model.vertices = [
            (-4.0, -4.0, -2.0), (4.0, -4.0, -2.0), (0.0, 4.0, -2.0),
            (-4.0, -4.0, -4.0), (4.0, -4.0, -4.0), (0.0, 4.0, -4.0),
        ].into_iter().map(|(x, y, z)| W3dVectorStruct { x, y, z }).collect();
        model.triangles = [make_tri([0, 1, 2], 0.0, 1.0), make_tri([3, 4, 5], 0.0, 1.0)].to_vec();
        model.vertex_count = 6;
        model.index_count = 6;
        model.set_vertex_bone_links(vec![0, 0, 0, 1, 1, 1]);
        model.set_flag(MeshGeometryClass::SORT, true);
        let mut material = VertexMaterialClass::new("unlit");
        material.diffuse = Vec3::ONE;
        material.specular = Vec3::ZERO;
        // Authored translucency leaves the static level at NONE (dx8renderer.cpp Register_Mesh_Type).
        material.opacity = 0.5;
        let mut material_pass = MaterialPassClass::new();
        material_pass.shader = crate::rendering::shader_system::shader::ShaderClass::get_alpha_shader();
        material_pass.vertex_material = Some(Arc::new(material));
        material_pass.diffuse_vertex_colors = Some(
            vec![Vec4::new(1.0, 0.0, 0.0, 1.0); 3]
                .into_iter()
                .chain(vec![Vec4::new(0.0, 0.0, 1.0, 1.0); 3])
                .collect(),
        );
        model.material_passes.push(material_pass);
        let model = Arc::new(model);

        let mut camera = CameraClass::new();
        camera.set_view_matrix(Mat4::IDENTITY);
        camera.set_projection_matrix(Mat4::orthographic_rh(-5.0, 5.0, -5.0, 5.0, 0.1, 100.0));
        let mut info = RenderInfoClass::new(Arc::new(camera));
        info.override_flags = RenderInfoOverrideFlags::FORCE_TWO_SIDED;
        let mut arena = FrameUniformArena::new(&gpu, 1 << 20);
        let target = OffscreenTarget::new(device, "posed-sorting", 8, 8, ww3d_gpu::SCENE_DEPTH_FORMAT, true, false);

        let mut pixels = Vec::new();
        for bone in [Mat4::IDENTITY, Mat4::from_translation(Vec3::new(0.0, 0.0, -10.0))] {
            arena.reset();
            manager.begin_frame_caches();
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::clone(&model));
            mesh.set_bone_palette_slice(&[bone, Mat4::IDENTITY]);
            assert_eq!(mesh.get_sort_level(), SORT_LEVEL_NONE);
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            {
                let mut pass = target.begin_pass(&mut encoder, "posed-sorting-pass");
                manager.render_pass(&mut pass, &[], &[Arc::new(mesh)], &info, &mut arena)
                    .expect("skinned mesh submission");
                assert_eq!(manager.sorted_batch_count(), 1, "posed mesh must reach triangle sorting");
                manager.flush_sorted(&mut pass);
                assert_eq!(manager.sorted_batch_count(), 0);
            }
            let data = read_back_texture(&gpu, encoder, &target.color, 256, target.height, "posed-sorting-readback");
            let off = 4 * 256 + 4 * 4;
            pixels.push([data[off], data[off + 1], data[off + 2]]);
        }
        eprintln!("posed sorting pixels: {pixels:?}");
        // The nearer triangle is composited last: red before posing, blue after.
        assert!(pixels[0][0] > pixels[0][2].saturating_add(20) && pixels[0][2] > 20, "{pixels:?}");
        assert!(pixels[1][2] > pixels[1][0].saturating_add(20) && pixels[1][0] > 20, "{pixels:?}");
    }
}

mod bind_cache_reuse_tests {
    use super::*;

    /// R5: a mesh drawn again on the next frame reuses its texture-stage and
    /// vertex-color bind groups; only arena-backed camera/UV groups are rebuilt.
    #[test]
    fn second_frame_reuses_static_bind_groups() {
        let Some(gpu) = request_test_gpu(Some("sorting-queue-isolation-test"), false, false) else { return };
        let mut manager = new_test_manager(gpu.clone(), wgpu::TextureFormat::Depth32Float);
        let model = Arc::new(make_triangle_model("bind_cache_triangle", [(-1.0, -1.0, 0.0), (1.0, -1.0, 0.0), (0.0, 1.0, 0.0)]));
        let meshes: Vec<Arc<MeshClass>> = (0..3).map(|_| {
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::clone(&model));
            mesh.transform = Mat4::IDENTITY;
            Arc::new(mesh)
        }).collect();
        let info = perspective_info();
        let mut arena = FrameUniformArena::new(&gpu, 1 << 20);
        let target = OffscreenTarget::new(gpu.wgpu_device(), "bind-cache", 8, 8, wgpu::TextureFormat::Depth32Float, false, false);
        let mut frame_stats = Vec::new();
        for _ in 0..2 {
            arena.reset();
            manager.begin_frame_caches();
            let mut encoder = gpu.wgpu_device().create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            {
                let mut pass = target.begin_pass(&mut encoder, "bind-cache-pass");
                manager.render_pass(&mut pass, &meshes, &[], &info, &mut arena).expect("mesh draw");
            }
            gpu.queue().submit([encoder.finish()]);
            frame_stats.push(manager.bind_cache_stats());
        }
        let (first, second) = (frame_stats[0], frame_stats[1]);
        let lookups_per_draw = 3;
        assert_eq!(first.hits + first.misses, 3 * lookups_per_draw);
        assert_eq!(first.misses, lookups_per_draw);
        assert_eq!(second.misses, 0, "{second:?}");
        assert_eq!(second.hits, 3 * lookups_per_draw);
    }

    #[test]
    fn repeated_pose_addresses_share_storage_but_not_instance_transforms() {
        let mut records = Vec::new();
        let meshes: Vec<_> = (0..128).map(|i| {
            let mut mesh = MeshClass::new();
            mesh.transform = Mat4::from_translation(Vec3::X * i as f32);
            mesh.set_bone_palette(vec![Mat4::from_translation(Vec3::Y * (i % 3) as f32)]);
            Arc::new(mesh)
        }).collect();
        pack_skin_instances(&meshes, &mut records);
        assert_eq!(records.len(), 2 * 128 + 3);
        for (i, mesh) in meshes.iter().enumerate() {
            assert_eq!(records[2 * i], mesh.transform);
            let offset = records[2 * i + 1].w_axis.w as usize;
            assert_eq!(records[offset], mesh.bone_palette_view().unwrap().matrices[0]);
        }
    }

    /// R5: skinned meshes reuse their group-2 whole-page bone storage +
    /// dynamic-offset UV bind group on frame 2+ with zero misses.
    #[test]
    fn second_frame_reuses_skinned_bind_groups() {
        let Some(gpu) = request_test_gpu(Some("sorting-queue-isolation-test"), false, false) else { return };
        let mut manager = new_test_manager(gpu.clone(), wgpu::TextureFormat::Depth32Float);
        let mut model = make_triangle_model("bind_cache_skinned_triangle", [(-1.0, -1.0, 0.0), (1.0, -1.0, 0.0), (0.0, 1.0, 0.0)]);
        model.set_flag(MeshGeometryClass::SKIN, true);
        model.vertex_influences = vec![W3dVertInfStruct { bone_idx: 1, pad: [0; 6] }; 3];
        let model = Arc::new(model);
        let mut meshes: Vec<Arc<MeshClass>> = (0..3).map(|i| {
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::clone(&model));
            mesh.transform = Mat4::from_translation(Vec3::new(i as f32, 0.0, 0.0));
            mesh.set_bone_palette(vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::new(0.0, i as f32 * 0.25, 0.0))]);
            Arc::new(mesh)
        }).collect();
        let info = perspective_info();
        let mut arena = FrameUniformArena::new(&gpu, 1 << 20);
        let target = OffscreenTarget::new(gpu.wgpu_device(), "bind-cache-skinned", 64, 64, wgpu::TextureFormat::Depth32Float, true, true);
        let mut frame_stats = Vec::new();
        let mut images = Vec::new();
        for frame in 0..5 {
            if frame == 4 {
                for (i, mesh) in meshes.iter_mut().enumerate() {
                    let mesh = Arc::make_mut(mesh);
                    mesh.set_lighting_environment(None);
                    mesh.set_presentation_opacity(0.25 * (i + 1) as f32);
                }
            }
            if frame == 3 {
                // One independently lit soldier must split the run on both sides.
                let mut light = LightEnvironmentClass::new();
                light.ambient = Vec3::splat(0.6);
                Arc::make_mut(&mut meshes[1]).set_lighting_environment(Some(Arc::new(light)));
            }
            manager.reset_stats();
            arena.reset();
            manager.begin_frame_caches();
            let mut encoder = gpu.wgpu_device().create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            {
                let mut pass = target.begin_pass(&mut encoder, "bind-cache-skinned-pass");
                // Unfaded meshes in the blended queue provide individual reference draws.
                if frame == 2 || frame == 4 {
                    manager.render_pass(&mut pass, &[], &meshes, &info, &mut arena).unwrap();
                } else {
                    manager.render_pass(&mut pass, &meshes, &[], &info, &mut arena).unwrap();
                }
                assert_eq!(manager.stats.draw_calls, if matches!(frame, 2 | 3) { 3 } else { 1 });
                assert_eq!(manager.stats.triangles_rendered, 3);
            }
            arena.flush(&gpu);
            images.push(read_back_texture(&gpu, encoder, &target.depth, 256, target.height, "material-draw-readback"));
            frame_stats.push(manager.bind_cache_stats());
        }
        assert!(images[0].chunks_exact(4).any(|d| d != 1f32.to_ne_bytes()));
        assert!(images[4].chunks_exact(4).all(|d| d == 1f32.to_ne_bytes()));
        assert!(images[0] == images[1], "cached bindings changed the depth image");
        assert!(images[0] == images[2], "instanced and individual depths differ");
        let (first, second) = (frame_stats[0], frame_stats[1]);
        let lookups_per_draw = 3;
        assert_eq!(first.hits + first.misses, lookups_per_draw);
        assert_eq!(first.misses, lookups_per_draw);
        assert_eq!(second.misses, 0, "{second:?}");
        assert_eq!(second.hits, lookups_per_draw);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod model_retirement_tests {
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
            assert!(Weak::ptr_eq(&renderer.registered_mesh_models[&key], owner));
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
    fn renderer_retires_rebuilt_models_and_preserves_live_gpu_resources() {
        let mut engine = ww3d_engine::Engine::new_headless_blocking(ww3d_engine::EngineConfig {
            width: 8, height: 8, color_format: Some(wgpu::TextureFormat::Rgba8Unorm), ..Default::default()
        }).expect("model retirement regression requires a GPU adapter");
        let gpu = engine.gpu_device();
        let mut renderer = crate::Renderer::new(Arc::clone(&gpu));
        renderer.mesh_render_manager.set_render_formats(engine.color_format(), engine.depth_format());
        let mut info = perspective_info();
        info.override_flags = RenderInfoOverrideFlags::FORCE_TWO_SIDED;
        let readback = gpu.wgpu_device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("model-retirement-readback"), size: 256 * 8,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false,
        });
        let mut draw = |renderer: &mut crate::Renderer| -> [u8; 4] {
            let mut frame = engine.begin_render().unwrap();
            renderer.render_frame(&mut frame, Some(wgpu::Color::BLACK), Some(&info)).unwrap();
            assert_eq!(renderer.mesh_stats().draw_calls, 1);
            let (target, encoder) = frame.color_texture_and_encoder();
            encoder.copy_texture_to_buffer(
                target.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(8) },
                },
                wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
            );
            engine.end_render(frame).unwrap();
            let slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| { tx.send(result).unwrap(); });
            gpu.wgpu_device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
            rx.recv().unwrap().unwrap();
            let data = slice.get_mapped_range().unwrap();
            let pixel = data[4 * 256 + 4 * 4..4 * 256 + 4 * 4 + 4].try_into().unwrap();
            drop(data);
            readback.unmap();
            pixel
        };

        let live = triangle(Vec4::new(1.0, 0.0, 0.0, 1.0));
        renderer.begin_frame().unwrap();
        renderer.queue_mesh(Arc::clone(&live)).unwrap();
        let live_resources = ModelResources::observe(&renderer, &live);
        let red = draw(&mut renderer);
        assert!(red[0] > 128 && red[2] < 8, "live mesh must render red: {red:?}");

        let mut previous: Option<ModelResources> = None;
        for _ in 0..64 {
            renderer.begin_frame().unwrap();
            if let Some(retired) = previous.take() { retired.assert_retired(); }
            assert_eq!(renderer.registered_mesh_models.len(), 1);
            assert_eq!(renderer.mesh_render_manager.preparedmodels.len(), 1);
            let retained = ModelResources::observe(&renderer, &live);
            assert!(Weak::ptr_eq(&retained.prepared, &live_resources.prepared));
            assert!(Weak::ptr_eq(&retained.geometry, &live_resources.geometry));

            let rebuilt = triangle(Vec4::new(0.0, 0.0, 1.0, 1.0));
            renderer.queue_mesh(Arc::clone(&rebuilt)).unwrap();
            previous = Some(ModelResources::observe(&renderer, &rebuilt));
            assert_eq!(renderer.registered_mesh_models.len(), 2);
            assert_eq!(renderer.mesh_render_manager.preparedmodels.len(), 2);
            let blue = draw(&mut renderer);
            assert!(blue[2] > 128 && blue[0] < 8, "new identity must render blue: {blue:?}");
            drop(rebuilt);
        }

        renderer.begin_frame().unwrap();
        previous.take().unwrap().assert_retired();
        renderer.queue_mesh(Arc::clone(&live)).unwrap();
        let retained = ModelResources::observe(&renderer, &live);
        assert!(Weak::ptr_eq(&retained.prepared, &live_resources.prepared));
        assert_eq!(renderer.registered_mesh_models.len(), 1);
        assert_eq!(renderer.mesh_render_manager.preparedmodels.len(), 1);
        assert_eq!(draw(&mut renderer), red, "live mesh must still render after retirement");
        drop(live);
        renderer.begin_frame().unwrap();
        live_resources.assert_retired();
        assert!(renderer.registered_mesh_models.is_empty());
        assert!(renderer.mesh_render_manager.preparedmodels.is_empty());
    }
}

mod indirect_draw_and_shadow_cache_tests {
    use super::*;
    use crate::bounding_volumes::aabox::AABoxClass;
    use crate::rendering::mesh_system::shadow_cache::ShadowCasterId;
    use crate::rendering::wgpu_renderer::indirect_draw::{
        CullUniforms, DrawIndexedIndirectArgs, GpuMeshPrototype, GpuObjectInstance,
        PROTO_FLAG_HIDDEN, VISIBLE_BIT, cull_instances_cpu,
    };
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
        model.index_count = 3960;
        let model = Arc::new(model);
        // Change the receiver in place, then remove the terrain pass entirely.
        for (depth, expected) in [(Some(0.2), 0), (Some(1.), 256), (Some(0.3), 0), (None, 256)] {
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
                        frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                            color: wgpu::Color::BLACK,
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
            assert_eq!(args[1], expected, "receiver depth {depth:?}");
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

    #[test]
    fn lazy_subsystems_default_to_none_and_noop_safely() {
        let Some(gpu) = request_test_gpu(Some("lazy-subsystems-test"), false, false) else {
            return;
        };
        let device = gpu.wgpu_device();
        let mut manager = MeshRenderManager::new(gpu.clone());
        assert!(manager.indirect_draw().is_none());
        assert!(manager.indirect_draw_mut().is_none());
        assert!(manager.shadow_cache().is_none());
        assert!(manager.shadow_cache_stats().is_none());
        assert_eq!(manager.prune_shadow_cache(), 0);
        assert_eq!(
            manager.invalidate_shadow_region(AABoxClass::from_min_max(
                Vec3::splat(-5.0),
                Vec3::splat(5.0),
            )),
            0
        );

        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lazy-subsystems-target"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        assert!(!manager.dispatch_indirect_cull(&mut encoder, &CullUniforms::default()));
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("lazy-subsystems-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            assert!(!manager.record_indirect_draws(&mut pass, 0..4));
        }
        gpu.queue().submit([encoder.finish()]);

        manager.begin_frame_caches();
        assert!(manager.indirect_draw().is_none());
        assert!(manager.shadow_cache().is_none());
    }

    #[test]
    fn ensure_indirect_draw_and_dispatch_cull_match_cpu_reference_without_realloc() {
        let Some(gpu) = request_test_gpu(Some("indirect-draw-wiring-test"), false, false) else {
            return;
        };
        let device = gpu.wgpu_device();
        let queue = gpu.queue();
        let mut manager = MeshRenderManager::new(gpu.clone());

        let prototypes = [
            GpuMeshPrototype::new(3, 0, 0, [0.0; 3], 1.0, 8, 0, 0),
            GpuMeshPrototype::new(6, 3, 0, [0.0; 3], 1.0, 8, 8, PROTO_FLAG_HIDDEN),
        ];
        let instances = [
            GpuObjectInstance::from_transform(
                Vec3::new(0.0, 0.0, 0.0),
                Quat::IDENTITY,
                1.0,
                &prototypes[0],
                0,
                VISIBLE_BIT,
                [0; 2],
            ),
            GpuObjectInstance::from_transform(
                Vec3::new(0.0, 0.0, 50.0),
                Quat::IDENTITY,
                1.0,
                &prototypes[0],
                0,
                VISIBLE_BIT,
                [0; 2],
            ),
            GpuObjectInstance::from_transform(
                Vec3::new(1.0, 0.0, 0.0),
                Quat::IDENTITY,
                1.0,
                &prototypes[0],
                0,
                0,
                [0; 2],
            ),
            GpuObjectInstance::from_transform(
                Vec3::new(0.0, 0.0, 0.0),
                Quat::IDENTITY,
                1.0,
                &prototypes[1],
                1,
                VISIBLE_BIT,
                [0; 2],
            ),
            GpuObjectInstance::from_transform(
                Vec3::new(-1.0, 0.5, -1.0),
                Quat::IDENTITY,
                1.0,
                &prototypes[0],
                0,
                VISIBLE_BIT,
                [0; 2],
            ),
        ];

        let cam_pos = Vec3::new(0.0, 0.0, 5.0);
        let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
        let proj = Mat4::perspective_rh(1.0, 1.0, 0.1, 100.0);
        let vp = proj * view;
        let uniforms = CullUniforms::from_view_proj(
            &vp,
            cam_pos,
            None,
            instances.len() as u32,
            prototypes.len() as u32,
        );
        let expected = cull_instances_cpu(&uniforms, &prototypes, &instances);
        assert_eq!(expected.indirect_args[0].instance_count, 2);
        assert_eq!(expected.indirect_args[1].instance_count, 0);

        let _ = manager.ensure_indirect_draw(4, 16);
        assert!(manager.indirect_draw().is_some());

        // Before prototypes are uploaded, dispatch and record both return false.
        let mut empty_encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        assert!(!manager.dispatch_indirect_cull(&mut empty_encoder, &uniforms));
        queue.submit([empty_encoder.finish()]);

        let sys = manager.indirect_draw_mut().unwrap();
        sys.upload_prototypes(device, queue, &prototypes);
        sys.upload_instances(device, queue, &instances);

        // Calling ensure_indirect_draw again preserves the allocation without reallocating.
        let _ = manager.ensure_indirect_draw(2, 8);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        assert!(manager.dispatch_indirect_cull(&mut encoder, &uniforms));

        let pipeline = noop_pipeline(device);
        let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("indirect-draw-wiring-indices"),
            size: 9 * size_of::<u32>() as u64,
            usage: wgpu::BufferUsages::INDEX,
            mapped_at_creation: false,
        });
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("indirect-draw-wiring-target"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("indirect-draw-wiring-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            assert!(manager.record_indirect_draws(&mut pass, 0..2));
            assert!(!manager.record_indirect_draws(&mut pass, 5..8));
        }
        queue.submit([encoder.finish()]);

        let sys = manager.indirect_draw().unwrap();
        assert_eq!(sys.stats().buffer_reallocations, 0);
        let gpu_args: Vec<DrawIndexedIndirectArgs> =
            readback_pod(&gpu, sys.indirect_args_buffer(), prototypes.len());
        let gpu_visible: Vec<u32> = readback_pod(&gpu, sys.visible_instance_indices_buffer(), 16);
        assert_eq!(gpu_args, expected.indirect_args);
        let mut visible_proto0 = gpu_visible[0..gpu_args[0].instance_count as usize].to_vec();
        visible_proto0.sort_unstable();
        assert_eq!(visible_proto0, vec![0, 4]);
    }

    #[test]
    fn shadow_cache_tracks_reuse_invalidation_pruning_and_manager_isolation() {
        let Some(gpu) = request_test_gpu(Some("shadow-cache-wiring-test"), false, false) else {
            return;
        };
        let mut first = MeshRenderManager::new(gpu.clone());
        let mut second = MeshRenderManager::new(gpu);
        let barracks = cube_model("barracks");
        let factory = cube_model("factory");
        let sun = Vec3::new(-0.4, -0.9, 0.1).normalize();
        let t1 = Mat4::from_translation(Vec3::new(10.0, 0.0, 10.0));
        let t2 = Mat4::from_translation(Vec3::new(80.0, 0.0, 10.0));

        // Frame 1: lazy init on `first` leaves `second` untouched.
        first.shadow_cache_mut().begin_frame(sun);
        let h1 = first
            .shadow_cache_mut()
            .upsert_static_caster(ShadowCasterId(1), &barracks, t1, 1, 0.0)
            .unwrap();
        let h2 = first
            .shadow_cache_mut()
            .upsert_static_caster(ShadowCasterId(2), &factory, t2, 1, 0.0)
            .unwrap();
        assert!(h1.rebuilt && h2.rebuilt);
        let s1 = first.shadow_cache_stats().unwrap();
        assert_eq!(s1.static_rebuilds, 2);
        assert_eq!(s1.static_hits, 0);
        assert!(s1.resident_bytes > 0);
        assert!(second.shadow_cache().is_none());
        assert!(second.shadow_cache_stats().is_none());

        // Frame 2: begin_frame_caches resets per-frame counters while reusing static entries.
        first.begin_frame_caches();
        let reset = first.shadow_cache_stats().unwrap();
        assert_eq!(reset.static_hits, 0);
        assert_eq!(reset.static_rebuilds, 0);
        assert_eq!(reset.resident_bytes, s1.resident_bytes);
        let h1_again = first
            .shadow_cache_mut()
            .upsert_static_caster(ShadowCasterId(1), &barracks, t1, 1, 0.0)
            .unwrap();
        let h2_again = first
            .shadow_cache_mut()
            .upsert_static_caster(ShadowCasterId(2), &factory, t2, 1, 0.0)
            .unwrap();
        assert!(!h1_again.rebuilt && !h2_again.rebuilt);
        let s2 = first.shadow_cache_stats().unwrap();
        assert_eq!(s2.static_hits, 2);
        assert_eq!(s2.static_rebuilds, 0);

        // Region invalidation marks only intersecting casters dirty.
        first.begin_frame_caches();
        assert_eq!(first.invalidate_shadow_region(h1.world_bounds.unwrap()), 1);
        let h1_inv = first
            .shadow_cache_mut()
            .upsert_static_caster(ShadowCasterId(1), &barracks, t1, 1, 0.0)
            .unwrap();
        let h2_inv = first
            .shadow_cache_mut()
            .upsert_static_caster(ShadowCasterId(2), &factory, t2, 1, 0.0)
            .unwrap();
        assert!(h1_inv.rebuilt && !h2_inv.rebuilt);
        let s3 = first.shadow_cache_stats().unwrap();
        assert_eq!(s3.static_rebuilds, 1);
        assert_eq!(s3.static_hits, 1);

        // Two-manager isolation across retire + prune.
        second.shadow_cache_mut().begin_frame(sun);
        second
            .shadow_cache_mut()
            .upsert_static_caster(ShadowCasterId(1), &barracks, t1, 1, 0.0)
            .unwrap();
        assert!(first.shadow_cache_mut().retire_caster(ShadowCasterId(1)));
        assert_eq!(first.prune_shadow_cache(), 1);
        assert_eq!(first.shadow_cache().unwrap().live_static_count(), 1);
        assert_eq!(second.shadow_cache().unwrap().live_static_count(), 1);
        assert!(
            second
                .shadow_cache()
                .unwrap()
                .static_entry(ShadowCasterId(1))
                .is_some()
        );
        assert_eq!(second.shadow_cache_stats().unwrap().static_rebuilds, 1);
    }
}

mod gpu_anim_batch_tests {
    use super::*;
    use crate::rendering::wgpu_renderer::gpu_anim_library::{
        ANIM_FLAG_INDEPENDENT_BLEND_TIME, AnimClipDesc, AnimInstanceParams, GpuAnimDrawBatch,
        GpuBonePose, LOOP_MODE_LOOP, LOOP_MODE_PING_PONG, NO_INDEX, pack_team_and_reaction,
    };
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

    #[test]
    fn gpu_anim_soldier_batch_rasterizes_reuses_buffers_and_coexists_with_cpu_skin() {
        let Some(gpu) = request_test_gpu(Some("gpu-anim-soldier-batch-test"), false, false) else {
            return;
        };
        let mut manager = new_test_manager(Arc::clone(&gpu), wgpu::TextureFormat::Depth32Float);

        const SOLDIERS: usize = 64;
        const BONES: usize = 6;
        const FRAMES: u32 = 8;
        let parents = [-1, 0, 1, 2, 1, 4];
        let walk_poses = build_clip_poses(&parents, FRAMES, 0.35);
        let aim_poses = build_clip_poses(&parents, FRAMES, 0.85);

        let walk_clip = manager
            .register_gpu_anim_clip(&AnimClipDesc {
                parents: &parents,
                poses: &walk_poses,
                bone_count: BONES as u32,
                frame_count: FRAMES,
                fps: 30.0,
                loop_mode: LOOP_MODE_LOOP,
                aim_bone_index: 2,
                recoil_bone_index: 3,
            })
            .expect("register walk clip");
        let walk_dup = manager
            .register_gpu_anim_clip(&AnimClipDesc {
                parents: &parents,
                poses: &walk_poses,
                bone_count: BONES as u32,
                frame_count: FRAMES,
                fps: 30.0,
                loop_mode: LOOP_MODE_LOOP,
                aim_bone_index: 2,
                recoil_bone_index: 3,
            })
            .expect("deduplicate walk clip");
        assert_eq!(walk_clip, walk_dup);
        let aim_clip = manager
            .register_gpu_anim_clip(&AnimClipDesc {
                parents: &parents,
                poses: &aim_poses,
                bone_count: BONES as u32,
                frame_count: FRAMES,
                fps: 24.0,
                loop_mode: LOOP_MODE_PING_PONG,
                aim_bone_index: 2,
                recoil_bone_index: 3,
            })
            .expect("register aim clip");

        let gpu_model = make_soldier_mesh("gpu-soldier", BONES, Vec4::new(0.1, 0.95, 0.15, 1.0));
        let mut gpu_template = MeshClass::new();
        gpu_template.model = Some(gpu_model);
        let gpu_template = Arc::new(gpu_template);

        // Coexisting CPU bone_palette soldier drawn in the same render pass in blue.
        let cpu_model = make_soldier_mesh("cpu-soldier", BONES, Vec4::new(0.1, 0.2, 0.95, 1.0));
        let cpu_soldiers: Vec<Arc<MeshClass>> = (0..2)
            .map(|i| {
                let mut mesh = MeshClass::new();
                mesh.model = Some(Arc::clone(&cpu_model));
                mesh.transform = Mat4::from_translation(Vec3::new(if i == 0 { -11.5 } else { 11.5 }, 0.0, 0.0));
                mesh.set_bone_palette(
                    (0..BONES)
                        .map(|b| Mat4::from_translation(Vec3::new(0.0, b as f32 * 0.1, 0.0)))
                        .collect(),
                );
                Arc::new(mesh)
            })
            .collect();

        let header_slots = (SOLDIERS * 2) as u32;
        let total_output_bones = header_slots + (SOLDIERS * BONES) as u32;
        let mut instances: Vec<AnimInstanceParams> = (0..SOLDIERS)
            .map(|i| {
                let col = (i % 8) as f32;
                let row = (i / 8) as f32;
                let pos = Vec3::new((col - 3.5) * 2.5, (row - 3.5) * 2.5, 0.0);
                let has_blend = i % 3 == 0;
                AnimInstanceParams {
                    world: Mat4::from_translation(pos).to_cols_array_2d(),
                    normal_row_opacity: [0.0, 0.0, 0.0, 1.0],
                    clip_id: if i % 2 == 0 { walk_clip } else { aim_clip },
                    phase: i as f32 * 0.04,
                    speed: 1.0,
                    blend_clip_id: if has_blend { aim_clip } else { NO_INDEX },
                    blend_weight: if has_blend { 0.35 } else { 0.0 },
                    team_and_reaction: pack_team_and_reaction(
                        (i % 4) as u16,
                        if i % 5 == 0 { 0.8 } else { 0.0 },
                        (i % 3) as u8,
                    ),
                    aim_yaw_pitch: [(i as f32 * 0.1).sin() * 0.4, 0.0],
                    bone_output_offset: header_slots + (i * BONES) as u32,
                    blend_phase: i as f32 * 0.02,
                    blend_speed: 1.25,
                    flags: if i % 4 == 0 {
                        ANIM_FLAG_INDEPENDENT_BLEND_TIME
                    } else {
                        0
                    },
                }
            })
            .collect();

        let mut camera = CameraClass::new();
        camera.set_clip_planes(0.1, 100.0);
        camera.set_view_matrix(Mat4::look_at_rh(
            Vec3::new(0.0, 0.0, 20.0),
            Vec3::ZERO,
            Vec3::Y,
        ));
        camera.set_projection_matrix(Mat4::orthographic_rh(-14.0, 14.0, -12.0, 12.0, 0.1, 100.0));
        let mut info = RenderInfoClass::new(Arc::new(camera));
        info.override_flags = RenderInfoOverrideFlags::FORCE_TWO_SIDED;

        let (width, height) = (128u32, 128u32);
        let bytes_per_row = (width * 4).div_ceil(256) * 256;
        let target = OffscreenTarget::new(
            gpu.wgpu_device(),
            "gpu-anim-soldier-batch",
            width,
            height,
            wgpu::TextureFormat::Depth32Float,
            true,
            false,
        );
        let mut arena = FrameUniformArena::new(&gpu, 1 << 20);

        let mut images = Vec::new();
        let mut first_buf = None;
        let mut first_gen = 0u64;
        let mut reallocs_after_frame1 = 0u64;

        for frame in 0..3 {
            arena.reset();
            manager.begin_frame_caches();
            manager.reset_stats();

            if frame == 2 {
                // Advance animation time and zero offsets to verify the helper repacks them in-place.
                for inst in &mut instances {
                    inst.phase += 0.25;
                    inst.bone_output_offset = 0;
                }
            }

            let mut encoder =
                gpu.wgpu_device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("gpu-anim-soldier-encoder"),
                    });

            let batch = if frame == 2 {
                manager
                    .dispatch_gpu_anim_soldiers(&mut encoder, &mut instances, BONES as u32)
                    .expect("dispatch_gpu_anim_soldiers")
                    .expect("soldier batch")
            } else {
                let out = manager
                    .dispatch_gpu_animations(&mut encoder, &instances, total_output_bones, true)
                    .expect("dispatch_gpu_animations")
                    .expect("anim output");
                if frame == 0 {
                    first_buf = Some(Arc::clone(&out.bones_buffer));
                    first_gen = out.buffer_generation;
                    reallocs_after_frame1 = manager
                        .gpu_anim_library()
                        .expect("gpu anim lib")
                        .buffer_reallocations();
                } else {
                    assert_eq!(out.buffer_generation, first_gen);
                    assert!(Arc::ptr_eq(first_buf.as_ref().unwrap(), &out.bones_buffer));
                    assert_eq!(
                        manager
                            .gpu_anim_library()
                            .expect("gpu anim lib")
                            .buffer_reallocations(),
                        reallocs_after_frame1,
                        "frame 2 steady-state dispatch must perform zero buffer reallocations"
                    );
                }
                GpuAnimDrawBatch {
                    bones_buffer: out.bones_buffer,
                    header_base: out.header_base,
                    instance_count: out.instance_count,
                    bone_count: BONES as u32,
                }
            };

            if frame == 2 {
                assert_eq!(
                    manager
                        .gpu_anim_library()
                        .expect("gpu anim lib")
                        .buffer_reallocations(),
                    reallocs_after_frame1,
                    "dispatch_gpu_anim_soldiers must reuse persistent buffers"
                );
                assert!(Arc::ptr_eq(first_buf.as_ref().unwrap(), &batch.bones_buffer));
            }

            {
                let mut pass = target.begin_pass(&mut encoder, "gpu-anim-soldier-pass");
                manager
                    .render_gpu_anim_batch(&mut pass, &gpu_template, &batch, &info, &mut arena)
                    .expect("render_gpu_anim_batch");
                assert_eq!(manager.stats.draw_calls, 1);
                assert_eq!(manager.stats.meshes_rendered, SOLDIERS as u32);
                assert_eq!(
                    manager.stats.triangles_rendered,
                    (SOLDIERS * BONES) as u32
                );

                // Coexist cleanly with CPU bone_palette instanced draws in the same pass.
                manager
                    .render_pass(&mut pass, &cpu_soldiers, &[], &info, &mut arena)
                    .expect("coexisting CPU bone_palette draw");
                assert_eq!(manager.stats.draw_calls, 2);
                assert_eq!(manager.stats.meshes_rendered, (SOLDIERS + 2) as u32);
            }

            images.push(read_back_texture(
                &gpu,
                encoder,
                &target.color,
                bytes_per_row,
                height,
                "gpu-anim-soldier-readback",
            ));
        }

        let green_count = |img: &[u8]| {
            count_color_pixels(img, width as usize, height as usize, bytes_per_row as usize, |r, g, b| {
                g > 100 && g > r.saturating_add(40) && g > b.saturating_add(40)
            })
        };
        let blue_count = |img: &[u8]| {
            count_color_pixels(img, width as usize, height as usize, bytes_per_row as usize, |r, g, b| {
                b > 100 && b > r.saturating_add(40) && b > g.saturating_add(40)
            })
        };

        for (frame, img) in images.iter().enumerate() {
            let green = green_count(img);
            let blue = blue_count(img);
            eprintln!("gpu_anim_soldier_batch frame {frame}: green={green}, blue={blue}");
            assert!(
                green > 256,
                "expected 64 GPU-animated soldiers to rasterize green pixels on frame {frame}, got {green}"
            );
            assert!(
                blue > 16,
                "expected coexisting CPU bone_palette soldiers to rasterize blue pixels on frame {frame}, got {blue}"
            );
        }
        assert_eq!(
            images[0], images[1],
            "identical frame 2 must produce identical pixels with reused buffers"
        );
        assert_ne!(
            images[0], images[2],
            "advancing animation phase in dispatch_gpu_anim_soldiers must change rasterized poses"
        );
    }
}
