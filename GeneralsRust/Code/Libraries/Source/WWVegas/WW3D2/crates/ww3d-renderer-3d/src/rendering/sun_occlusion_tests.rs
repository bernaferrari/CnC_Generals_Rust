//! Exercise the same depth and moving triangle on baseline compute and
//! native ray queries. Neither test requires game assets.
use super::*;
use crate::sun_occlusion::receiver::ReceiverPass;
use crate::sun_occlusion::{
    OpaqueCasterCache, OpaqueGeometry, SunOcclusion, SunOcclusionFrame, SunShadowMask,
};
use glam::{Mat4, Vec2, Vec3};
use wgpu::util::DeviceExt;

#[derive(Default)]
struct TriangleRay {
    geometry: OpaqueCasterCache<OpaqueGeometry>,
    pass: Option<ReceiverPass>,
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
        let blockers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("test_sun_triangle"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let pass = self.pass.get_or_insert_with(|| {
            ReceiverPass::new(device, include_str!("sun_occlusion_test.wgsl"))
        });
        Some(pass.record(
            &input,
            encoder,
            instance.toward_sun,
            blockers.as_entire_binding(),
        ))
    }
}

#[test]
#[ignore = "requires a native GPU"]
fn enhanced_mask_samples_depth_and_falls_back_without_stale_coverage() {
    exercise_shadows(None);
}

#[test]
#[ignore = "requires a native GPU supporting experimental wgpu ray queries"]
#[expect(
    unsafe_code,
    reason = "wgpu requires explicit opt-in on this isolated test device"
)]
fn hardware_ray_shadows_track_the_same_moving_blocker() {
    let instance = Arc::new(wgpu::Instance::default());
    let required_features = wgpu::Features::EXPERIMENTAL_RAY_QUERY;
    let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
        .into_iter()
        .find(|adapter| {
            adapter.features().contains(required_features)
                && adapter.limits().max_sampled_textures_per_shader_stage >= 17
        })
        .expect("requires a ray-query adapter supporting the terrain layout");
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor {
            required_features,
            required_limits: adapter
                .limits()
                .using_minimum_supported_acceleration_structure_values(),
            // SAFETY: This explicit hardware test opts into wgpu's experimental
            // implementation risk only on a dedicated test device. Report any
            // unsoundness upstream. Production never requests experimental APIs.
            experimental_features: unsafe { wgpu::ExperimentalFeatures::enabled() },
            ..Default::default()
        }),
    )
    .unwrap();
    exercise_shadows(Some(ww3d_engine::HostGpu {
        instance,
        adapter,
        device: Arc::new(device),
        queue: Arc::new(queue),
    }));
}

enum Provider {
    Keep,
    Install,
    Decline,
}

fn exercise_shadows(host: Option<ww3d_engine::HostGpu>) {
    use crate::rendering::shader_system::shader::ShaderClass;
    let config = ww3d_engine::EngineConfig {
        width: 16,
        height: 16,
        ..Default::default()
    };
    let engine = match &host {
        Some(host) => ww3d_engine::init_headless_on(config, host),
        None => ww3d_engine::init_headless_blocking(config),
    }
    .unwrap();
    let mut renderer = WgpuMainRenderer::from_engine(engine, Default::default()).unwrap();
    let mut mesh = frame_sort_mesh("shadow-only", false);
    let model = Arc::get_mut(Arc::get_mut(&mut mesh).unwrap().model.as_mut().unwrap()).unwrap();
    // Face the sun so the fallback must extrude all three edges.
    model.triangles[0].vindex.swap(1, 2);
    model.material_passes[0].shader = ShaderClass::get_opaque_shader();
    // With the fractional viewport the center of pixel (8,8) reconstructs
    // to (1/10.5, -1/10.5, -2). The blocker is smaller than one pixel.
    let mut draw = |enhanced: bool, depth: f32, provider: Provider, offsets: &[Vec3]| {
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
            match provider {
                Provider::Keep => {}
                Provider::Install if host.is_some() => assert!(scene.try_enable_ray_shadows()),
                Provider::Install => {
                    scene.set_sun_occlusion(Some(Box::new(TriangleRay::default())));
                    // A failed opt-in must leave the existing provider intact.
                    assert!(!scene.try_enable_ray_shadows());
                }
                Provider::Decline => scene.set_sun_occlusion(Some(Box::new(TriangleRay {
                    decline: true,
                    ..Default::default()
                }))),
            }
            for &offset in offsets {
                let mut caster = MeshClass::new();
                caster.model = mesh.model.clone();
                caster.transform =
                    Mat4::from_translation(offset + Vec3::new(1. / 10.5, -1. / 10.5, 0.5))
                        * Mat4::from_scale(Vec3::new(0.04, 0.04, 1.));

                scene.queue_shadow_caster(Arc::new(caster));
            }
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
    let classic = draw(false, 0.5, Provider::Keep, &[Vec3::ZERO]);
    let stencil = draw(true, 0.5, Provider::Keep, &[Vec3::ZERO]);
    assert_eq!(classic.1, 3);
    assert_eq!(stencil.1, 3);
    let (covered, quads) = draw(true, 0.5, Provider::Install, &[Vec3::ZERO]);
    assert_eq!(quads, 0);
    assert!(
        covered[0] < stencil.0[0],
        "mask {covered:?}, stencil {stencil:?}"
    );
    if host.is_some() {
        // Only the second instance hits. Removing it must clear the tail of
        // the reused TLAS, even when slot zero keeps the very same model.
        assert_eq!(
            draw(true, 0.5, Provider::Keep, &[Vec3::X, Vec3::ZERO]),
            (covered, 0)
        );
        assert_eq!(draw(true, 0.5, Provider::Keep, &[Vec3::X]), ([255; 4], 0));
        assert_eq!(draw(true, 0.5, Provider::Keep, &[Vec3::ZERO]), (covered, 0));
    }
    // Reuse the same mask. A lateral move, crossing the receiver, or clear depth must
    // remove the previous hit. No stencil contribution on any success.
    for (depth, offset) in [(0.5, Vec3::X), (0.5, Vec3::Z), (1., Vec3::ZERO)] {
        assert_eq!(draw(true, depth, Provider::Keep, &[offset]), ([255; 4], 0));
    }
    assert_eq!(draw(true, 0.5, Provider::Decline, &[Vec3::ZERO]), stencil);
    assert_eq!(draw(false, 0.5, Provider::Install, &[Vec3::ZERO]), classic);
}
