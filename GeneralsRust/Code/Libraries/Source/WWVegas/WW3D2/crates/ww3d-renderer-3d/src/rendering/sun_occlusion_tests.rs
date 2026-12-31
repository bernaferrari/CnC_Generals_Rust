//! A depth-reading compute pass exercises the same contract a ray query would
//! use. No acceleration structure support or game assets are required.
use super::*;
use crate::sun_occlusion::{SunOcclusion, SunOcclusionFrame, SunShadowMask};

#[derive(Default)]
struct CenterMask {
    mask: Option<SunShadowMask>,
    decline: bool,
}

impl SunOcclusion for CenterMask {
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
        let mask = self
            .mask
            .get_or_insert_with(|| SunShadowMask::new(device, input.depth));
        let depth = input.depth.create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("test_sun_occlusion"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
                @group(0) @binding(0) var depth: texture_depth_2d;
                @group(0) @binding(1) var mask: texture_storage_2d<rgba8unorm, write>;
                @compute @workgroup_size(8,8)
                fn main(@builtin(global_invocation_id) id: vec3u) {
                    let hit = all(id.xy == vec2u(8)) && textureLoad(depth, id.xy, 0) < 1.;
                    textureStore(mask, id.xy, vec4f(select(0., 1., hit)));
                }
            "#
                .into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &shader,
            entry_point: None,
            compilation_options: Default::default(),
            cache: None,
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
            ],
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(2, 2, 1);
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
    // Face the default sun so the fallback must extrude all three edges.
    model.triangles[0].vindex.swap(1, 2);
    model.material_passes[0].shader = ShaderClass::get_opaque_shader();
    let mut draw = |enhanced: bool, depth: f32, provider: Option<CenterMask>| {
        renderer.begin_frame().unwrap();
        let handle = renderer.renderer_handle();
        {
            let mut scene = handle.lock().unwrap();
            let mut camera = CameraClass::new();
            camera.set_surface_detail(enhanced);
            scene.set_camera(camera);
            scene.set_shadow_color_argb(0xff404040);
            scene.set_sun_occlusion(provider.map(|p| Box::new(p) as Box<dyn SunOcclusion>));
            scene.queue_shadow_caster(mesh.clone());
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
    let classic = draw(false, 0.5, None);
    let stencil = draw(true, 0.5, None);
    assert_eq!(classic.1, 3);
    assert_eq!(stencil.1, 3);
    let (covered, quads) = draw(true, 0.5, Some(CenterMask::default()));
    assert_eq!(quads, 0);
    assert!(
        covered[0] < stencil.0[0],
        "mask {covered:?}, stencil {stencil:?}"
    );
    assert_eq!(draw(true, 1., Some(CenterMask::default())), ([255; 4], 0));
    assert_eq!(
        draw(
            true,
            0.5,
            Some(CenterMask {
                decline: true,
                ..Default::default()
            })
        ),
        stencil
    );
    assert_eq!(draw(false, 0.5, Some(CenterMask::default())), classic);
}
