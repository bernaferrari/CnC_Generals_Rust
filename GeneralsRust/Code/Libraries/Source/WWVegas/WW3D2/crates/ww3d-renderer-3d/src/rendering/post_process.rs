//! Optional scene effects for the native renderer. Resolve before the HUD,
//! preserving the original world, shroud and overlay draw order.

use glam::Vec3;
use wgpu::{Device, Texture, TextureView};

/// Gaussian blur utility
pub struct GaussianBlur {
    kernel_size: usize,
    weights: Vec<f32>,
}

impl GaussianBlur {
    /// Create Gaussian kernel (from C++)
    pub fn new(kernel_size: usize, sigma: f32) -> Self {
        let mut weights = Vec::with_capacity(kernel_size);
        // For odd kernel sizes, center is at (kernel_size - 1) / 2
        // This ensures symmetry around the center point
        let center = ((kernel_size - 1) / 2) as f32;

        // Calculate Gaussian weights
        let mut sum = 0.0;
        for i in 0..kernel_size {
            let x = i as f32 - center;
            let weight = (-x * x / (2.0 * sigma * sigma)).exp();
            weights.push(weight);
            sum += weight;
        }

        // Normalize
        for weight in &mut weights {
            *weight /= sum;
        }

        Self {
            kernel_size,
            weights,
        }
    }

    /// Get kernel size
    pub fn kernel_size(&self) -> usize {
        self.kernel_size
    }

    /// Get weights
    pub fn weights(&self) -> &[f32] {
        &self.weights
    }
}

/// RGB to luminance conversion (from C++)
pub fn rgb_to_luminance(color: Vec3) -> f32 {
    0.299 * color.x + 0.587 * color.y + 0.114 * color.z
}

/// Apply tone mapping (for HDR to LDR)
pub fn tone_map_reinhard(color: Vec3) -> Vec3 {
    color / (color + Vec3::ONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gaussian_blur() {
        let blur = GaussianBlur::new(5, 1.0);
        assert_eq!(blur.kernel_size(), 5);

        // Check weights sum to 1.0
        let sum: f32 = blur.weights().iter().sum();
        assert!((sum - 1.0).abs() < 0.001);
    }

    #[test]
    fn test_luminance() {
        let white = Vec3::new(1.0, 1.0, 1.0);
        let lum = rgb_to_luminance(white);
        assert!((lum - 1.0).abs() < 0.001);

        let gray = Vec3::new(0.5, 0.5, 0.5);
        let lum_gray = rgb_to_luminance(gray);
        assert!((lum_gray - 0.5).abs() < 0.001);
    }

    #[test]
    fn test_tone_mapping() {
        let hdr = Vec3::new(2.0, 3.0, 4.0);
        let ldr = tone_map_reinhard(hdr);

        // Should be in [0, 1] range
        assert!(ldr.x >= 0.0 && ldr.x <= 1.0);
        assert!(ldr.y >= 0.0 && ldr.y <= 1.0);
        assert!(ldr.z >= 0.0 && ldr.z <= 1.0);
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EdgeFilter {
    #[default]
    Off,
    Fxaa,
    Temporal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneEffects {
    pub aa: EdgeFilter,
    /// Redraw a still using the same incoming temporal sample. The image
    /// is resolved again, but does not become the next history input.
    pub hold_history: bool,
    pub occlusion: f32,
    pub bloom: f32,
    /// Occlusion falloff in view units and sample stride; zero with no AO.
    pub occlusion_shape: OcclusionShape,
    /// Cloud shadows, mist, sun shafts and the painted grade.
    pub painted: bool,
    /// Atmospheric work independent of the AA, occlusion and bloom overrides.
    pub atmosphere: Atmosphere,
    /// Number of symmetric bilinear tap pairs in each bloom direction.
    pub bloom_pairs: u8,
}

/// Increasing levels of outdoor lighting used by the scene resolve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Atmosphere {
    /// Grade, weather and distance mist.
    Light = 1,
    /// Include world-space cloud shadows.
    #[default]
    Balanced = 2,
    /// Also sample the light shaft through the air.
    High = 3,
}

/// The sky seen by the painted pass. Kept apart from [`SceneEffects`], whose
/// equality decides whether temporal history survives: this moves every frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneAir {
    /// Unit vector toward the sun, world Y up.
    pub to_sun: Vec3,
    /// Seconds on the terrain clock; frozen when motion is reduced.
    pub time: f32,
    /// Lowest ground on the map, where the mist settles.
    pub floor: f32,
    pub night: bool,
    /// Weather, each 0..1: closed cloud, rain, snow, blown sand, lightning.
    pub cover: f32,
    pub rain: f32,
    pub snow: f32,
    pub dust: f32,
    pub flash: f32,
    /// Colour of the hour, relative to the map's own light.
    pub daylight: [f32; 3],
    /// Tip of the latest bolt and its brightness.
    pub bolt: [f32; 4],
}

impl Default for SceneAir {
    fn default() -> Self {
        Self { to_sun: Vec3::Y, time: 0., floor: 0., night: false, cover: 0., rain: 0., snow: 0., dust: 0., flash: 0., daylight: [1.; 3], bolt: [0.; 4] }
    }
}

/// Where the ambient occlusion reaches: samples fade from `near` to `far`
/// view units, and the screen disk spans `stride` view units at the pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OcclusionShape {
    pub near: f32,
    pub far: f32,
    pub stride: f32,
    /// Number of depth samples in the screen disk, excluding normal reconstruction.
    pub samples: u8,
}

impl OcclusionShape {
    /// The same reach at every level. A lower sample count saves depth reads.
    pub const SCENE: Self = Self {
        near: 1.5,
        far: 7.0,
        stride: 5.0,
        samples: 8,
    };
}

impl SceneEffects {
    /// Use the balanced preset for callers without a quality selection.
    pub fn from_options(aa: i32, occlusion: i32, bloom: i32) -> Self {
        Self::for_quality(1, aa, occlusion, bloom)
    }

    /// Choose Light (0), Balanced (1) or High (2). Only -1 follows the
    /// preset, so explicit display preferences survive every tier change.
    pub fn for_quality(quality: i32, aa: i32, occlusion: i32, bloom: i32) -> Self {
        let (filter, strength) = match quality {
            0 => (1, 0),
            2 => (2, 3),
            _ => (2, 2),
        };
        let resolve = |value, preset| if value == -1 { preset } else { value };
        let (occlusion, samples) = match resolve(occlusion, strength) {
            1 => (0.65, 4),
            2 => (1.15, 8),
            3 => (1.65, 12),
            _ => (0., 0),
        };
        let (bloom, bloom_pairs) = match resolve(bloom, strength) {
            1 => (0.13, 1),
            2 => (0.26, 2),
            3 => (0.42, 3),
            _ => (0., 0),
        };
        Self {
            hold_history: false,
            aa: match resolve(aa, filter) {
                1 => EdgeFilter::Fxaa,
                2 => EdgeFilter::Temporal,
                _ => EdgeFilter::Off,
            },
            occlusion,
            bloom,
            bloom_pairs,
            occlusion_shape: if samples > 0 {
                OcclusionShape {
                    samples,
                    ..OcclusionShape::SCENE
                }
            } else {
                OcclusionShape::default()
            },
            painted: true,
            atmosphere: Atmosphere::Balanced,
        }
        .with_quality(quality)
    }

    /// Change only the atmospheric cost, retaining the resolved effect choices.
    pub fn with_quality(mut self, quality: i32) -> Self {
        self.atmosphere = match quality {
            0 => Atmosphere::Light,
            2 => Atmosphere::High,
            _ => Atmosphere::Balanced,
        };
        self
    }

    pub fn jitter(self, sample: u32, size: (f32, f32), projection: glam::Mat4) -> glam::Mat4 {
        if self.hold_history || self.aa != EdgeFilter::Temporal || size.0 < 1. || size.1 < 1. {
            return projection;
        }
        // Centered eight-sample sequence. Never change the simulation camera.
        let (x, y) = [
            (0.0625, -1.5),
            (-0.1875, 1.5),
            (0.3125, -7. / 3.),
            (-0.3125, 2. / 3.),
            (0.1875, 11. / 3.),
            (-0.0625, -11. / 3.),
            (0.4375, -2. / 3.),
            (-0.4375, 7. / 3.),
        ][sample as usize % 8];
        glam::Mat4::from_translation(Vec3::new(2. * x / size.0, 2. * y / (9. * size.1), 0.))
            * projection
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SceneRequest {
    pub settings: SceneEffects,
    pub projection: glam::Mat4,
    pub view_projection: glam::Mat4,
    pub air: SceneAir,
    pub viewport: [f32; 4],
}

pub(crate) struct SceneFinish {
    snapshot: Texture,
    snapshot_view: TextureView,
    pipeline: wgpu::RenderPipeline,
    bloom: Option<(wgpu::RenderPipeline, wgpu::BindGroup)>,
    horizontal: TextureView,
    clouds: TextureView,
    cloud_sampler: wgpu::Sampler,
    bake_clouds: Option<wgpu::RenderPipeline>,
    history: Vec<TextureView>,
    write: usize,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    last_params: Option<[f32; 80]>,
    finish_groups: Option<(Texture, Vec<wgpu::BindGroup>)>,
    previous: Option<(u64, SceneRequest)>,
}

impl SceneFinish {
    fn bloom_extent(size: wgpu::Extent3d) -> wgpu::Extent3d {
        wgpu::Extent3d {
            width: size.width.div_ceil(2),
            height: size.height.div_ceil(2),
            depth_or_array_layers: 1,
        }
    }

    fn new(
        device: &Device,
        size: wgpu::Extent3d,
        format: wgpu::TextureFormat,
        settings: SceneEffects,
    ) -> Self {
        use wgpu::*;
        let temporal = settings.aa == EdgeFilter::Temporal;
        let make = |name, size, format, usage| {
            device.create_texture(&TextureDescriptor {
                label: Some(name),
                size,
                format,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                usage: TextureUsages::TEXTURE_BINDING | usage,
                view_formats: &[],
            })
        };
        let snapshot = make("Scene color", size, format, TextureUsages::COPY_DST);
        let snapshot_view = snapshot.create_view(&Default::default());
        let shader = device.create_shader_module(include_wgsl!("shader_system/scene_finish.wgsl"));
        let pipeline_for = |entry, targets: &[Option<ColorTargetState>]| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(entry),
                layout: None,
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some("triangle"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    targets,
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&BufferDescriptor {
            label: Some("Scene reprojection"),
            size: 320,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tiny = Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        };
        // A single-channel world-space density tile. Cloud motion, sun angle
        // and weather stay in the resolve so the tile only needs baking once.
        let clouds_enabled = settings.painted && settings.atmosphere != Atmosphere::Light;
        let clouds = make(
            "Cloud density",
            if clouds_enabled {
                Extent3d {
                    width: 512,
                    height: 512,
                    ..tiny
                }
            } else {
                tiny
            },
            TextureFormat::R8Unorm,
            TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default());
        let cloud_sampler = device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let bake_clouds = clouds_enabled
            .then(|| pipeline_for("cloud_density", &[Some(TextureFormat::R8Unorm.into())]));
        let horizontal = make(
            "Bloom horizontal",
            if settings.bloom > 0. {
                Self::bloom_extent(size)
            } else {
                tiny
            },
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default());
        let bloom = (settings.bloom > 0.).then(|| {
            let pipeline = pipeline_for("bloom_x", &[Some(TextureFormat::Rgba8Unorm.into())]);
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("Extract bright pixels"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&snapshot_view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&sampler),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: params.as_entire_binding(),
                    },
                ],
            });
            (pipeline, group)
        });
        let history_format = TextureFormat::Rgba16Float;
        let mut targets = vec![Some(format.into())];
        if temporal {
            targets.push(Some(history_format.into()));
        }
        let pipeline = pipeline_for(if temporal { "temporal" } else { "finish" }, &targets);
        let history = (0..if temporal { 2 } else { 1 })
            .map(|_| {
                make(
                    "Temporal RGB and clip W",
                    if temporal { size } else { tiny },
                    history_format,
                    TextureUsages::RENDER_ATTACHMENT,
                )
                .create_view(&Default::default())
            })
            .collect();
        Self {
            snapshot,
            snapshot_view,
            pipeline,
            bloom,
            horizontal,
            clouds,
            cloud_sampler,
            bake_clouds,
            history,
            write: 0,
            sampler,
            params,
            last_params: None,
            finish_groups: None,
            previous: None,
        }
    }

    pub(crate) fn record(
        cache: &mut Option<Self>,
        frame: &mut ww3d_engine::RenderFrame,
        request: SceneRequest,
    ) {
        use wgpu::*;
        let Some(view) = frame.depth_view() else {
            return;
        };
        let source = frame.color_texture();
        let format = frame.color_format();
        let size = source.size();
        // Holding is a property of this draw, not a change of filter.
        // Keep the incoming projection paired with its history texture.
        let mut request = request;
        let hold = std::mem::take(&mut request.settings.hold_history);
        let settings = request.settings;
        let temporal = settings.aa == EdgeFilter::Temporal;
        if !source.usage().contains(TextureUsages::COPY_SRC)
            || source.sample_count() != 1
            || !view
                .texture()
                .usage()
                .contains(TextureUsages::TEXTURE_BINDING)
            || !matches!(
                format,
                TextureFormat::Rgba8Unorm
                    | TextureFormat::Rgba8UnormSrgb
                    | TextureFormat::Bgra8Unorm
                    | TextureFormat::Bgra8UnormSrgb
                    | TextureFormat::Rgba16Float
            )
            || !request.view_projection.inverse().is_finite()
        {
            return;
        }
        if cache.as_ref().is_none_or(|old| {
            old.snapshot.size() != size
                || old.snapshot.format() != format
                || (old.history.len() == 2) != temporal
                || old.bloom.is_some() != (settings.bloom > 0.)
                || (old.clouds.texture().width() > 1)
                    != (settings.painted && settings.atmosphere != Atmosphere::Light)
        }) {
            *cache = Some(Self::new(frame.device(), size, format, settings));
        }
        let Some(state) = cache.as_mut() else {
            return;
        };
        let index = frame.frame_index();
        let previous = state.previous.filter(|(i, old)| {
            i.wrapping_add(1) == index
                && old.viewport == request.viewport
                && old.settings == settings
        });
        let transform = previous.map_or(glam::Mat4::IDENTITY, |(_, old)| {
            old.view_projection * request.view_projection.inverse()
        });
        let mut data = [0f32; 80];
        data[..16].copy_from_slice(&request.projection.inverse().to_cols_array());
        data[16..32].copy_from_slice(&transform.to_cols_array());
        data[32..36].copy_from_slice(&request.viewport);
        data[36..40].copy_from_slice(&[
            settings.occlusion,
            settings.bloom,
            settings.aa as u8 as f32,
            if previous.is_some() { 1. } else { 0. },
        ]);
        let shape = settings.occlusion_shape;
        data[40..44].copy_from_slice(&[
            shape.near,
            shape.far,
            shape.stride,
            if settings.painted {
                settings.atmosphere as u8 as f32
            } else {
                0.
            },
        ]);
        let world = request.view_projection.inverse() * request.projection;
        data[44..60].copy_from_slice(&world.to_cols_array());
        let air = request.air;
        let sun = air.to_sun.normalize_or(Vec3::Y);
        data[60..64].copy_from_slice(&[sun.x, sun.y, sun.z, air.time]);
        data[64..68].copy_from_slice(&[air.floor, f32::from(u8::from(air.night)), air.cover, air.flash]);
        data[68..72].copy_from_slice(&[air.rain, air.snow, air.dust, f32::from(shape.samples)]);
        data[72..75].copy_from_slice(&air.daylight);
        data[75] = f32::from(settings.bloom_pairs);
        data[76..].copy_from_slice(&air.bolt);
        if state.last_params.as_ref() != Some(&data) {
            frame
                .queue()
                .write_buffer(&state.params, 0, bytemuck::cast_slice(&data));
            state.last_params = Some(data);
        }
        let prev = if temporal { 1 - state.write } else { 0 };
        let depth_texture = view.texture();
        let needs_rebuild = state
            .finish_groups
            .as_ref()
            .is_none_or(|(cached, _)| cached != depth_texture);
        if needs_rebuild {
            let depth = depth_texture.create_view(&TextureViewDescriptor {
                aspect: TextureAspect::DepthOnly,
                ..Default::default()
            });
            let layout = state.pipeline.get_bind_group_layout(0);
            let groups = state
                .history
                .iter()
                .map(|history_view| {
                    frame.device().create_bind_group(&BindGroupDescriptor {
                        label: Some("Scene finish inputs"),
                        layout: &layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(&state.snapshot_view),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: BindingResource::Sampler(&state.sampler),
                            },
                            BindGroupEntry {
                                binding: 2,
                                resource: state.params.as_entire_binding(),
                            },
                            BindGroupEntry {
                                binding: 3,
                                resource: BindingResource::TextureView(&depth),
                            },
                            BindGroupEntry {
                                binding: 4,
                                resource: BindingResource::TextureView(&state.horizontal),
                            },
                            BindGroupEntry {
                                binding: 5,
                                resource: BindingResource::TextureView(history_view),
                            },
                            BindGroupEntry {
                                binding: 6,
                                resource: BindingResource::TextureView(&state.clouds),
                            },
                            BindGroupEntry {
                                binding: 7,
                                resource: BindingResource::Sampler(&state.cloud_sampler),
                            },
                        ],
                    })
                })
                .collect();
            state.finish_groups = Some((depth_texture.clone(), groups));
        }
        let group = &state
            .finish_groups
            .as_ref()
            .expect("finish bind groups initialized")
            .1[prev];
        let target = frame.color_view_arc();
        let (color, encoder) = frame.color_texture_and_encoder();
        encoder.copy_texture_to_texture(
            color.as_image_copy(),
            state.snapshot.as_image_copy(),
            size,
        );
        fn attachment(view: &TextureView) -> Option<RenderPassColorAttachment<'_>> {
            Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })
        }
        frame.note_render_pass();
        if state.bake_clouds.is_some() {
            frame.note_render_pass();
        }
        if state.bloom.is_some() {
            frame.note_render_pass();
        }
        let (encoder, timing) = frame.encoder_with_timings();
        if let Some(pipeline) = state.bake_clouds.take() {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("Bake world cloud density"),
                color_attachments: &[attachment(&state.clouds)],
                timestamp_writes: timing.timestamps("cloud_bake"),
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.draw(0..3, 0..1);
        }
        if let Some((pipeline, bindings)) = &state.bloom {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("Half-resolution bloom"),
                color_attachments: &[attachment(&state.horizontal)],
                timestamp_writes: timing.timestamps("bloom_x"),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bindings, &[]);
            pass.draw(0..3, 0..1);
        }
        let targets = [attachment(&target), attachment(&state.history[state.write])];
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Scene resolve before HUD"),
            color_attachments: &targets[..if temporal { 2 } else { 1 }],
            timestamp_writes: timing.timestamps("scene_finish"),
            ..Default::default()
        });
        pass.set_pipeline(&state.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
        if temporal && hold {
            // Extend adjacency only for a valid input. A missed frame,
            // resize or viewport change must never resurrect stale color.
            state.previous = previous.map(|(_, input)| (index, input));
        } else {
            state.write = prev;
            state.previous = Some((index, request));
        }
    }
}

#[cfg(test)]
mod scene_preset_tests {
    use super::*;

    const PRESET: i32 = -1;

    #[test]
    fn the_look_is_the_middle_of_every_choice_and_each_can_be_turned_off() {
        let look = SceneEffects::from_options(PRESET, PRESET, PRESET);
        assert_eq!(look, SceneEffects::from_options(2, 2, 2));
        assert_eq!((look.aa, look.occlusion, look.bloom, look.painted), (EdgeFilter::Temporal, 1.15, 0.26, true));
        for (choice, strength) in [0.0, 0.65, 1.15, 1.65].into_iter().enumerate() {
            assert_eq!(SceneEffects::from_options(0, choice as i32, 0).occlusion, strength);
        }
        // With everything off the light of the hour still runs.
        assert_ne!(SceneEffects::from_options(0, 0, 0), SceneEffects::default());
    }

    #[test]
    fn presets_scale_sampling_and_respect_explicit_overrides() {
        for (tier, atmosphere, filter, samples, pairs) in [
            (0, Atmosphere::Light, EdgeFilter::Fxaa, 0, 0),
            (1, Atmosphere::Balanced, EdgeFilter::Temporal, 8, 2),
            (2, Atmosphere::High, EdgeFilter::Temporal, 12, 3),
        ] {
            let settings = SceneEffects::for_quality(tier, PRESET, PRESET, PRESET);
            assert_eq!((settings.atmosphere, settings.aa), (atmosphere, filter));
            assert_eq!(settings.occlusion_shape.samples, samples);
            assert_eq!(settings.bloom_pairs, pairs);
            assert_eq!(settings.occlusion > 0., samples > 0);
            assert_eq!(settings.bloom > 0., pairs > 0);
            let custom = SceneEffects::for_quality(tier, 0, 1, 1);
            assert_eq!(custom.aa, EdgeFilter::Off);
            assert_eq!(custom.atmosphere, atmosphere);
            assert_eq!(custom.occlusion_shape.samples, 4);
            assert_eq!(custom.bloom_pairs, 1);
            let mixed = SceneEffects::for_quality(tier, PRESET, 0, PRESET);
            assert_eq!((mixed.aa, mixed.bloom_pairs), (filter, pairs));
            assert_eq!(mixed.occlusion_shape, OcclusionShape::default());
        }
    }

    #[test]
    fn bloom_uses_one_quarter_as_many_pixels_and_keeps_odd_edges() {
        for (width, height, expected) in [
            (3840, 2160, (1920, 1080)),
            (63, 31, (32, 16)),
            (1, 1, (1, 1)),
        ] {
            let half = SceneFinish::bloom_extent(wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            });
            assert_eq!((half.width, half.height), expected);
        }
    }

    #[test]
    #[ignore = "requires a native WGPU device"]
    fn frozen_resolve_keeps_the_input_texture_and_camera_until_live_draws_resume() {
        let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
            width: 64,
            height: 32,
            ..Default::default()
        }).expect("native GPU");
        let mut cache = None;
        let mut render = |hold, viewport| {
            let mut frame = engine.lock().begin_render().unwrap();
            frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear {
                color: wgpu::Color::BLACK,
                depth: 0.5,
            });
            let mut settings = SceneEffects::from_options(2, 0, 0);
            settings.hold_history = hold;
            let projection = settings.jitter(1, (64., 32.), glam::Mat4::IDENTITY);
            assert_eq!(projection == glam::Mat4::IDENTITY, hold);
            SceneFinish::record(&mut cache, &mut frame, SceneRequest {
                settings,
                viewport,
                projection,
                view_projection: projection,
                air: SceneAir::default(),
            });
            let state = cache.as_ref().unwrap();
            let input = state.previous.map(|(index, request)| {
                assert_eq!(index, frame.frame_index());
                request.projection
            });
            engine.lock().end_render(frame).unwrap();
            (state.write, input)
        };
        let full = [0., 0., 1., 1.];
        let first = render(false, full);
        assert!(first.1.is_some());
        for _ in 0..3 {
            assert_eq!(render(true, full), first);
        }
        let next = render(false, full);
        assert_ne!(next.0, first.0);
        assert_eq!(render(true, [0., 0., 0.5, 1.]).1, None);
        assert_eq!(render(true, full).1, None);
        assert!(render(false, full).1.is_some());
    }

    #[test]
    #[ignore = "requires a native WGPU device"]
    fn scene_resolve_preserves_viewport_and_drops_flash_history_and_unused_targets() {
        use wgpu::*;
        let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
            width: 63,
            height: 31,
            color_format: Some(TextureFormat::Rgba8Unorm),
            ..Default::default()
        })
        .expect("native GPU");
        let device = engine.lock().device();
        let row = device.create_buffer(&BufferDescriptor {
            label: Some("Scene resolve pixel check"),
            size: 256,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut cache = None;
        let flash = Color {
            r: 1.,
            g: 0.5,
            b: 0.125,
            a: 1.,
        };
        for (tier, color, passes) in [
            (2, flash, 4),
            (2, Color::BLACK, 3),
            (1, flash, 3),
            (0, flash, 2),
        ] {
            let mut frame = engine.lock().begin_render().unwrap();
            frame.clear_scene_pass(ww3d_gpu::scene_pass::SceneClear { color, depth: 0.5 });
            SceneFinish::record(
                &mut cache,
                &mut frame,
                SceneRequest {
                    settings: SceneEffects::for_quality(tier, PRESET, PRESET, PRESET),
                    viewport: [0.25, 0., 0.75, 1.],
                    projection: glam::Mat4::IDENTITY,
                    view_projection: glam::Mat4::IDENTITY,
                    air: SceneAir::default(),
                },
            );
            let state = cache.as_ref().expect("scene resolve ran");
            assert!(state.bake_clouds.is_none());
            assert_eq!(
                state.clouds.texture().width(),
                if tier == 0 { 1 } else { 512 }
            );
            assert_eq!(
                state.horizontal.texture().width(),
                if tier == 0 { 1 } else { 32 }
            );
            assert_eq!(
                state.history[0].texture().width(),
                if tier == 0 { 1 } else { 63 }
            );
            let (texture, encoder) = frame.color_texture_and_encoder();
            encoder.copy_texture_to_buffer(
                TexelCopyTextureInfo {
                    origin: Origin3d { x: 0, y: 15, z: 0 },
                    ..texture.as_image_copy()
                },
                TexelCopyBufferInfo {
                    buffer: &row,
                    layout: TexelCopyBufferLayout::default(),
                },
                Extent3d {
                    width: 63,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            engine.lock().end_render(frame).unwrap();
            let stats = engine.lock().last_frame_stats();
            assert_eq!(stats.render_passes, passes);
            assert_eq!(stats.submission.unwrap().frame_index, stats.frame_index);
            assert!(stats.submission.unwrap().surface_present.is_none());
            assert!(stats.command_record <= stats.record_time);
            row.slice(..)
                .map_async(MapMode::Read, |result| result.unwrap());
            device.poll(PollType::wait_indefinitely()).unwrap();
            let bytes = row.slice(..).get_mapped_range().unwrap();
            if color.r == 0. {
                assert!(
                    bytes[..63 * 4]
                        .chunks_exact(4)
                        .all(|px| px == [0, 0, 0, 255])
                );
            } else {
                let center = &bytes[31 * 4..32 * 4];
                assert_eq!(&bytes[..4], &[255, 128, 32, 255]);
                assert_eq!(&bytes[62 * 4..63 * 4], &bytes[..4]);
                assert!(center[0] > center[1] && center[1] > center[2]);
                assert_ne!(center, &bytes[..4], "painted grade reached the viewport");
            }
            drop(bytes);
            row.unmap();
        }
    }

    #[test]
    fn scene_finish_shader_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("shader_system/scene_finish.wgsl"))
            .expect("scene finish parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("scene finish validates");
        // Matches the host buffer: 176 bytes, the view transform, sky and weather.
        let params = module
            .global_variables
            .iter()
            .find(|(_, var)| var.space == naga::AddressSpace::Uniform)
            .map(|(_, var)| var.ty)
            .unwrap();
        assert_eq!(module.types[params].inner.size(module.to_ctx()), 320);
    }
}
