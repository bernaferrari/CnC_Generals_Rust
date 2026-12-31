//! Trace a sun ray from real depth against a single submitted triangle.
//! No acceleration structure support or game assets are required.
use super::*;
use crate::sun_occlusion::{
    OpaqueCasterCache, OpaqueGeometry, SunOcclusion, SunOcclusionFrame, SunShadowMask,
};
use glam::{Mat4, Vec2, Vec3};
use wgpu::util::DeviceExt;

#[derive(Default)]
struct TriangleRay {
    geometry: OpaqueCasterCache<OpaqueGeometry>,
    mask: Option<SunShadowMask>,
    pipeline: Option<wgpu::ComputePipeline>,
    decline: bool,
}

impl SunOcclusion for TriangleRay {
    fn record(
        &mut self,
        input: SunOcclusionFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<&SunShadowMask> {
        assert_eq!(input.scene.casters().count(), 1);
        assert!(input.receivers.world_at([8, 8], 0.5).is_some());
        if self.decline {
            return None;
        }
        let device = input.device;
        if self
            .mask
            .as_ref()
            .is_some_and(|mask| !mask.matches(input.depth))
        {
            self.mask = None;
        }
        let mask = self
            .mask
            .get_or_insert_with(|| SunShadowMask::new(device, input.depth));
        let depth = input.depth.create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        let instances = self.geometry.prepare(input.scene, Some)?;
        let [instance] = instances.as_slice() else {
            return None;
        };
        let [triangle] = instance.resource.triangles.as_slice() else {
            return None;
        };
        let rows = instance.transform_rows();
        let vertices = triangle.map(|index| {
            let point = Vec3::from_array(instance.resource.positions[index as usize]).extend(1.);
            let dot = |start| glam::Vec4::from_slice(&rows[start..start + 4]).dot(point);
            [dot(0), dot(4), dot(8), 1.]
        });
        let mut data = input.receivers.world_from_clip.to_cols_array_2d().to_vec();
        data.push(input.receivers.viewport.rect);
        data.push(instance.toward_sun.extend(0.).to_array());
        data.extend(vertices);
        let uniforms = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("test_sun_triangle"),
            contents: bytemuck::cast_slice(&data),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let pipeline = self.pipeline.get_or_insert_with(|| {
            let shader =
                device.create_shader_module(wgpu::include_wgsl!("sun_occlusion_test.wgsl"));
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: None,
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                cache: None,
            })
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&depth),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(mask.view()),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniforms.as_entire_binding(),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(
            input.depth.width().div_ceil(8),
            input.depth.height().div_ceil(8),
            1,
        );
        Some(mask)
    }
}

#[test]
#[ignore = "requires a native GPU"]
fn enhanced_mask_samples_depth_and_falls_back_without_stale_coverage() {
    use crate::rendering::shader_system::shader::ShaderClass;
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    })
    .unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine, Default::default()).unwrap();
    let mut mesh = frame_sort_mesh("shadow-only", false);
    let model = Arc::get_mut(Arc::get_mut(&mut mesh).unwrap().model.as_mut().unwrap()).unwrap();
    // Face the sun so the fallback must extrude all three edges.
    model.triangles[0].vindex.swap(1, 2);
    model.material_passes[0].shader = ShaderClass::get_opaque_shader();
    // With the fractional viewport the center of pixel (8,8) reconstructs
    // to (1/10.5, -1/10.5, -2). The blocker is smaller than one pixel.
    let mut draw = |enhanced: bool, depth: f32, provider: Option<TriangleRay>, offset: Vec3| {
        let mut caster = MeshClass::new();
        caster.model = mesh.model.clone();
        caster.transform = Mat4::from_translation(offset + Vec3::new(1. / 10.5, -1. / 10.5, 0.5))
            * Mat4::from_scale(Vec3::new(0.04, 0.04, 1.));

        renderer.begin_frame().unwrap();
        let handle = renderer.renderer_handle();
        {
            let mut scene = handle.lock().unwrap();
            let mut camera = CameraClass::new();
            camera.set_surface_detail(enhanced);
            camera.set_viewport(Vec2::splat(2.75 / 16.), Vec2::splat(13.25 / 16.));
            camera.set_projection_matrix(Mat4::orthographic_rh(-1., 1., -1., 1., 1., 3.));
            scene.set_camera(camera);
            use crate::rendering::lighting_system::{LightClass, LightEnvironmentClass};
            let mut lights = LightEnvironmentClass::new();
            lights
                .lights
                .push(LightClass::directional(Vec3::Z, Vec3::ONE, 1.));
            scene.set_light_environment(Some(lights));
            scene.set_shadow_color_argb(0xff404040);
            if let Some(provider) = provider {
                scene.set_sun_occlusion(Some(Box::new(provider)));
            }
            scene.queue_shadow_caster(Arc::new(caster));
        }
        renderer.enqueue_frame_work(FramePhase::Terrain, move |frame| {
            frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                color: wgpu::Color::WHITE,
                depth,
            });
            Ok(())
        });
        let pixel = static_sort_pixel_readback(&mut renderer);
        renderer.end_frame().unwrap();
        let quads = handle
            .lock()
            .unwrap()
            .mesh_render_manager
            .last_shadow_volume_quads();
        (mapped_static_sort_pixel(&renderer, &pixel), quads)
    };
    let classic = draw(false, 0.5, None, Vec3::ZERO);
    let stencil = draw(true, 0.5, None, Vec3::ZERO);
    assert_eq!(classic.1, 3);
    assert_eq!(stencil.1, 3);
    let (covered, quads) = draw(true, 0.5, Some(TriangleRay::default()), Vec3::ZERO);
    assert_eq!(quads, 0);
    assert!(
        covered[0] < stencil.0[0],
        "mask {covered:?}, stencil {stencil:?}"
    );
    // Reuse the same mask. A lateral move, crossing the receiver, or clear depth must
    // remove the previous hit. No stencil contribution on any success.
    for (depth, offset) in [(0.5, Vec3::X), (0.5, Vec3::Z), (1., Vec3::ZERO)] {
        assert_eq!(draw(true, depth, None, offset), ([255; 4], 0));
    }
    assert_eq!(
        draw(
            true,
            0.5,
            Some(TriangleRay {
                decline: true,
                ..Default::default()
            }),
            Vec3::ZERO
        ),
        stencil
    );
    assert_eq!(
        draw(false, 0.5, Some(TriangleRay::default()), Vec3::ZERO),
        classic
    );
}
