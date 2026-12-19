//! Image/video RGBA texture upload and bounded texture bind-group caching.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use wgpu::{
    BindGroup, BindGroupLayout, Device, Extent3d, Origin3d, Queue, Sampler, TexelCopyBufferLayout,
    TexelCopyTextureInfo, Texture, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureView, TextureViewDescriptor,
};

use super::UIRenderer;
use super::pipelines::create_texture_bind_group;

/// Upper bound on cached texture bind groups. Bind groups are cheap to
/// rebuild, so drop the whole cache past the cap instead of tracking LRU.
/// Normal UIs use a few dozen textures and never reach it.
pub(super) const TEXTURE_BIND_GROUP_CACHE_CAP: usize = 128;

/// Upper bound on reusable per-slot video textures kept resident on `UIRenderer`.
pub(super) const VIDEO_TEXTURE_CACHE_CAP: usize = 32;

fn rgba_byte_len(width: u32, height: u32, data: &[u8]) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    let expected_len = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    (data.len() >= expected_len).then_some(expected_len)
}

fn write_rgba_texture(queue: &Queue, texture: &Texture, width: u32, height: u32, data: &[u8]) {
    let expected_len = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    let bytes_per_row = width.saturating_mul(4);
    let aligned_bytes_per_row = (bytes_per_row + 255) & !255;
    let (payload, stride): (Cow<'_, [u8]>, u32) = if aligned_bytes_per_row == bytes_per_row {
        (Cow::Borrowed(&data[..expected_len]), bytes_per_row)
    } else {
        let row_bytes = bytes_per_row as usize;
        let aligned_row_bytes = aligned_bytes_per_row as usize;
        let mut padded = vec![0u8; aligned_row_bytes * height as usize];
        for row in 0..height as usize {
            let src_start = row * row_bytes;
            let dst_start = row * aligned_row_bytes;
            padded[dst_start..dst_start + row_bytes]
                .copy_from_slice(&data[src_start..src_start + row_bytes]);
        }
        (Cow::Owned(padded), aligned_bytes_per_row)
    };

    queue.write_texture(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        &payload,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(stride),
            rows_per_image: Some(height),
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

pub(super) fn create_rgba_texture(
    device: &Device,
    queue: &Queue,
    label: &str,
    width: u32,
    height: u32,
    data: &[u8],
) -> Texture {
    let texture = device.create_texture(&TextureDescriptor {
        label: Some(label),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    write_rgba_texture(queue, &texture, width, height, data);
    texture
}

pub(super) fn get_or_insert_texture_bind_group<'a>(
    cache: &'a mut HashMap<TextureView, BindGroup>,
    device: &Device,
    layout: &BindGroupLayout,
    sampler: &Sampler,
    texture: &TextureView,
) -> &'a BindGroup {
    if !cache.contains_key(texture) {
        if cache.len() >= TEXTURE_BIND_GROUP_CACHE_CAP {
            cache.clear();
        }
        let bind_group =
            create_texture_bind_group(device, layout, texture, sampler, "UI Texture Bind Group");
        cache.insert(texture.clone(), bind_group);
    }
    &cache[texture]
}

/// Immutable device service split from mutable widget cache ownership.
/// Device/queue concurrency is native WGPU service concurrency, not GUI state.
pub(crate) struct UiTextureUpload<'a> {
    pub(super) device: &'a Device,
    pub(super) queue: &'a Queue,
    pub(super) default_texture: &'a Arc<TextureView>,
}

impl UiTextureUpload<'_> {
    pub(crate) fn update_or_create_rgba(
        &self,
        slot: &mut Option<Arc<TextureView>>,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Arc<TextureView> {
        if rgba_byte_len(width, height, data).is_none() {
            return self.default_texture.clone();
        }
        let target_extent = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if let Some(existing) = slot.as_ref() {
            let tex = existing.texture();
            if !Arc::ptr_eq(existing, self.default_texture)
                && tex.size() == target_extent
                && tex.format() == TextureFormat::Rgba8Unorm
                && tex.usage().contains(TextureUsages::COPY_DST)
            {
                write_rgba_texture(self.queue, tex, width, height, data);
                return existing.clone();
            }
        }
        let view = self.create_rgba(width, height, data);
        *slot = Some(view.clone());
        view
    }

    pub(crate) fn create_rgba(&self, width: u32, height: u32, data: &[u8]) -> Arc<TextureView> {
        if rgba_byte_len(width, height, data).is_none() {
            return self.default_texture.clone();
        }
        let texture = create_rgba_texture(
            self.device,
            self.queue,
            "UI Video Texture",
            width,
            height,
            data,
        );
        Arc::new(texture.create_view(&TextureViewDescriptor::default()))
    }
}

impl UIRenderer {
    pub(super) fn texture_upload(&self) -> UiTextureUpload<'_> {
        UiTextureUpload {
            device: &self.device,
            queue: &self.queue,
            default_texture: &self.default_texture,
        }
    }

    /// Create a transient RGBA texture for immediate use.
    pub fn create_texture_from_rgba(
        &self,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Arc<TextureView> {
        self.texture_upload().create_rgba(width, height, data)
    }

    /// Update a resident RGBA texture for `slot_key` in place when dimensions
    /// match, allocating a new GPU texture only on first use or size change.
    pub fn update_or_create_video_texture(
        &mut self,
        slot_key: u64,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Arc<TextureView> {
        if !self.video_textures.contains_key(&slot_key)
            && self.video_textures.len() >= VIDEO_TEXTURE_CACHE_CAP
        {
            self.video_textures.clear();
        }
        let upload = UiTextureUpload {
            device: &self.device,
            queue: &self.queue,
            default_texture: &self.default_texture,
        };
        let mut slot = self.video_textures.remove(&slot_key);
        let view = upload.update_or_create_rgba(&mut slot, width, height, data);
        if self.projection.start.is_some() {
            self.projection
                .video
                .insert((*view).clone(), (width, height, data.to_vec()));
        }
        if let Some(cached) = slot {
            self.video_textures.insert(slot_key, cached);
        }
        view
    }

    pub(crate) fn native_widget_services(
        &mut self,
    ) -> (
        &mut crate::gui::w3d_gadget_draw::NativeWidgetDrawState,
        UiTextureUpload<'_>,
    ) {
        (
            &mut self.native_widget_state,
            UiTextureUpload {
                device: &self.device,
                queue: &self.queue,
                default_texture: &self.default_texture,
            },
        )
    }
}
