//! Optional Enhanced sun occlusion. The renderer owns scene attachments,
//! silhouette fallback, map tint and draw order. An implementation owns only
//! its device-local resources and returns coverage for the current frame.
#[cfg(not(target_arch = "wasm32"))]
mod acceleration;
mod geometry;
#[cfg(not(target_arch = "wasm32"))]
mod hardware;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod receiver;
pub use crate::SceneViewport;
use crate::rendering::mesh_system::sun_shadow::SunShadowScene;
pub use crate::shadow_receivers::SunShadowReceivers;
pub use geometry::{OpaqueCasterCache, OpaqueGeometry, RayInstance};

/// All scene inputs are borrowed from one planned draw. The opaque pass has
/// closed, so its depth may be sampled on this encoder. Use the DepthOnly
/// aspect of the texture, and skip clear depth and pixels outside the viewport.
pub struct SunOcclusionFrame<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub scene: SunShadowScene<'a>,
    pub receivers: SunShadowReceivers,
    pub depth: &'a wgpu::Texture,
}

/// Install one implementation per renderer. Return None for unsupported
/// devices or incomplete data. No caller should submit the encoder, write
/// scene attachments or retain a previous frame's casters as current ones.
pub trait SunOcclusion: Send + Sync {
    fn record(
        &mut self,
        frame: SunOcclusionFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<&SunShadowMask>;
}

/// Full attachment resolution, red = occlusion in [0, 1]. Write every texel
/// in the scissor on each success, including zero for unshadowed pixels.
/// RGBA8 supports both storage writes and filtering on baseline WebGPU.
pub struct SunShadowMask(wgpu::TextureView);

impl SunShadowMask {
    pub fn new(device: &wgpu::Device, depth: &wgpu::Texture) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sun_occlusion"),
            size: depth.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Self(texture.create_view(&Default::default()))
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.0
    }

    pub fn matches(&self, depth: &wgpu::Texture) -> bool {
        self.0.texture().size() == depth.size()
    }
}

/// Attempt the optional path only for a usable Enhanced view. No encoder
/// borrow (and thus no pass break) when the provider is absent.
pub(crate) fn record_mask<'a>(
    provider: &'a mut Option<Box<dyn SunOcclusion>>,
    gpu: &ww3d_gpu::device::GpuDevice,
    frame: &mut ww3d_engine::RenderFrame,
    scene: SunShadowScene<'_>,
    viewport: SceneViewport,
    camera: &crate::CameraClass,
    depth: &wgpu::Texture,
) -> Option<&'a SunShadowMask> {
    let provider = provider.as_mut()?;
    let receivers = SunShadowReceivers::new(viewport, camera.get_cached_view_projection_matrix())?;
    let input = SunOcclusionFrame {
        device: gpu.wgpu_device(),
        queue: gpu.queue(),
        scene,
        receivers,
        depth,
    };
    provider
        .record(input, frame.encoder())
        .filter(|mask| mask.matches(depth))
}
