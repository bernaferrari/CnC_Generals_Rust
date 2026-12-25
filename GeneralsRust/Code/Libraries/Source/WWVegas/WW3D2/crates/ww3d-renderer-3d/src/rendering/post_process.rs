//! Post-Processing Effects
//!
//! Implements common post-processing effects to match C++ visual quality:
//! - Bloom (bright pass + blur + combine)
//! - Color grading (exposure, gamma, saturation)
//! - FXAA (Fast Approximate Anti-Aliasing)
//!
//! All parameters match the C++ WW3D post-processing pipeline.

use glam::Vec3;
use std::sync::Arc;
use wgpu::{CommandEncoder, Device, Queue, Texture, TextureView};

/// Bloom effect parameters (from C++)
#[derive(Debug, Clone)]
pub struct BloomSettings {
    /// Enable bloom effect
    pub enabled: bool,
    /// Threshold for bright pass (pixels brighter than this value)
    pub threshold: f32,
    /// Blur radius (number of blur passes)
    pub blur_radius: u32,
    /// Blur kernel size
    pub blur_kernel_size: u32,
    /// Bloom intensity multiplier
    pub intensity: f32,
}

impl Default for BloomSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 1.0, // HDR values above 1.0 will bloom
            blur_radius: 2,
            blur_kernel_size: 5,
            intensity: 0.8, // From C++
        }
    }
}

/// Color grading parameters (from C++)
#[derive(Debug, Clone)]
pub struct ColorGradingSettings {
    /// Enable color grading
    pub enabled: bool,
    /// Exposure adjustment (-inf to +inf, 0 = no change)
    pub exposure: f32,
    /// Gamma correction (0.1 to 5.0, 1.0 = no change, 2.2 = standard)
    pub gamma: f32,
    /// Saturation (0.0 = grayscale, 1.0 = normal, >1.0 = oversaturated)
    pub saturation: f32,
    /// Brightness adjustment
    pub brightness: f32,
    /// Contrast adjustment
    pub contrast: f32,
}

impl Default for ColorGradingSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            exposure: 0.0,
            gamma: 2.2, // Standard sRGB gamma
            saturation: 1.0,
            brightness: 0.0,
            contrast: 1.0,
        }
    }
}

/// FXAA parameters (from C++)
#[derive(Debug, Clone)]
pub struct FxaaSettings {
    /// Enable FXAA
    pub enabled: bool,
    /// Edge detection threshold (lower = more AA, but more blur)
    pub edge_threshold: f32,
    /// Edge threshold minimum
    pub edge_threshold_min: f32,
    /// Sub-pixel quality (0.0 to 1.0)
    pub subpixel_quality: f32,
}

impl Default for FxaaSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            edge_threshold: 0.063, // From C++
            edge_threshold_min: 0.0312,
            subpixel_quality: 0.75,
        }
    }
}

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
    fn test_bloom_defaults() {
        let bloom = BloomSettings::default();
        assert_eq!(bloom.threshold, 1.0);
        assert_eq!(bloom.blur_radius, 2);
        assert_eq!(bloom.intensity, 0.8);
    }

    #[test]
    fn test_color_grading_defaults() {
        let grading = ColorGradingSettings::default();
        assert_eq!(grading.gamma, 2.2);
        assert_eq!(grading.saturation, 1.0);
    }

    #[test]
    fn test_fxaa_defaults() {
        let fxaa = FxaaSettings::default();
        assert_eq!(fxaa.edge_threshold, 0.063);
        assert_eq!(fxaa.subpixel_quality, 0.75);
    }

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
    pub occlusion: f32,
    pub bloom: f32,
    /// Occlusion falloff in view units and sample stride; zero with no AO.
    pub occlusion_shape: OcclusionShape,
    /// Cloud shadows, mist, sun shafts and the painted grade.
    pub painted: bool,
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
}

impl OcclusionShape {
    /// The Low, Medium and High choices.
    pub const SCENE: Self = Self { near: 1.5, far: 7.0, stride: 5.0 };
}

impl SceneEffects {
    /// Each choice: -1 is the game's own look, 0 off, 1 to 3 how strong.
    pub fn from_options(aa: i32, occlusion: i32, bloom: i32) -> Self {
        let value = |v| if v == -1 { 2 } else { v };
        let occlusion = [0., 0.65, 1.15, 1.65].get(value(occlusion) as usize).copied().unwrap_or(0.);
        let occlusion_shape = if occlusion > 0. { OcclusionShape::SCENE } else { OcclusionShape::default() };
        Self {
            aa: match value(aa) {
                1 => EdgeFilter::Fxaa,
                2 => EdgeFilter::Temporal,
                _ => EdgeFilter::Off,
            },
            occlusion,
            bloom: match value(bloom) {
                1 => 0.13,
                2 => 0.26,
                3 => 0.42,
                _ => 0.0,
            },
            occlusion_shape,
            painted: true,
        }
    }
    pub fn jitter(self, sample: u32, size: (f32, f32), projection: glam::Mat4) -> glam::Mat4 {
        if self.aa != EdgeFilter::Temporal || size.0 < 1. || size.1 < 1. {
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
    history: Vec<TextureView>,
    write: usize,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    last_params: Option<[f32; 80]>,
    finish_groups: Option<(Texture, Vec<wgpu::BindGroup>)>,
    previous: Option<(u64, SceneRequest)>,
}

impl SceneFinish {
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
        let horizontal = make(
            "Bloom horizontal",
            if settings.bloom > 0. { size } else { tiny },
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
            f32::from(u8::from(settings.painted)),
        ]);
        let world = request.view_projection.inverse() * request.projection;
        data[44..60].copy_from_slice(&world.to_cols_array());
        let air = request.air;
        let sun = air.to_sun.normalize_or(Vec3::Y);
        data[60..64].copy_from_slice(&[sun.x, sun.y, sun.z, air.time]);
        data[64..68].copy_from_slice(&[air.floor, f32::from(u8::from(air.night)), air.cover, air.flash]);
        data[68..72].copy_from_slice(&[air.rain, air.snow, air.dust, 0.]);
        data[72..75].copy_from_slice(&air.daylight);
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
        if let Some((pipeline, bindings)) = &state.bloom {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("Full-resolution bloom"),
                color_attachments: &[attachment(&state.horizontal)],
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
            ..Default::default()
        });
        pass.set_pipeline(&state.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
        state.write = prev;
        state.previous = Some((index, request));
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
