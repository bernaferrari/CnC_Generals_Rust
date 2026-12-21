//! Texture uploading, procedural fallback texture, bind-group caching, and heat-haze scene copy.

use image::{DynamicImage, GenericImageView};
use wgpu::util::DeviceExt;

use super::{ParticleRenderer, sprite_material};

fn is_default_or_empty_texture(name: &str) -> bool {
    name.trim().is_empty() || name.eq_ignore_ascii_case("default")
}

fn texture_byte_size(texture: &wgpu::Texture) -> usize {
    (0..texture.mip_level_count())
        .map(|level| {
            let w = (texture.width() >> level).max(1) as usize;
            let h = (texture.height() >> level).max(1) as usize;
            w * h * 4
        })
        .sum()
}

impl ParticleRenderer {
    /// Load texture for particles.
    pub fn load_texture(
        &mut self,
        name: &str,
        texture_data: &[u8],
    ) -> Result<(), Box<dyn std::error::Error>> {
        if texture_data.is_empty() {
            return Err("Texture data is empty".into());
        }

        let image = image::load_from_memory(texture_data)?;
        self.load_texture_image(name, &image, false)
    }

    /// Upload an already decoded texture.  The engine filesystem resolver
    /// produces decoded TGA/DDS images for authored particle names, while the
    /// asset pipeline uses [`Self::load_texture`] for raw loaded bytes.
    pub(super) fn load_texture_image(
        &mut self,
        name: &str,
        image: &DynamicImage,
        clamp: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let rgba = image.to_rgba8();
        let (width, height) = image.dimensions();

        // Retain the original texels for close-ups. The trilinear sprite
        // sampler needs the smaller levels when the camera pulls back.
        // Clamped decals intentionally retain their single authored level.
        let texture = if clamp {
            self.device.create_texture_with_data(
                &self.queue,
                &wgpu::TextureDescriptor {
                    label: Some("Decal Texture"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &rgba,
            )
        } else {
            ww3d_gpu::mips::create_rgba8_texture_with_mips(
                &self.device,
                &self.queue,
                "Particle Texture",
                wgpu::TextureFormat::Rgba8Unorm,
                width,
                height,
                &rgba,
            )
        };
        let uploaded = texture_byte_size(&texture);
        let bind_group = Self::create_texture_bind_group(
            &self.device,
            &self.texture_bind_group_layout,
            &texture,
            if clamp { &self.decal_sampler } else { &self.sprite_sampler },
        );

        let replaced = self.texture_atlas.insert(name.to_string(), texture);
        self.stats.gpu_memory_used = self
            .stats
            .gpu_memory_used
            .saturating_sub(replaced.as_ref().map_or(0, texture_byte_size))
            .saturating_add(uploaded);
        let bg_aliases: Vec<String> = self
            .texture_bind_groups
            .keys()
            .filter(|existing| existing.as_str() != name && existing.eq_ignore_ascii_case(name))
            .cloned()
            .collect();
        for alias in &bg_aliases {
            self.texture_bind_groups
                .insert(alias.clone(), bind_group.clone());
        }
        self.texture_bind_groups
            .insert(name.to_string(), bind_group);
        // An archive may become available after an early presentation frame,
        // or AssetManager may upload the same texture later.  A successful
        // upload must reopen the exact-name path rather than preserve an old
        // miss forever.
        // Fingerprint decoded pixels once per upload, independent of container.
        if let Some((w, h, hash, _)) = sprite_material(name) {
            if (width, height) == (w, h) && crc32fast::hash(rgba.as_raw()) == hash {
                self.retail_field_textures.insert(name.to_owned());
                for alias in bg_aliases {
                    self.retail_field_textures.insert(alias);
                }
            } else {
                self.retail_field_textures
                    .retain(|existing| !existing.eq_ignore_ascii_case(name));
            }
        }
        self.unavailable_textures
            .retain(|existing| !existing.eq_ignore_ascii_case(name));
        Ok(())
    }

    /// Zero-allocation case-insensitive check against textures already uploaded
    /// or already marked unavailable on this renderer instance. When an entry
    /// matches under a different ASCII casing, record an exact-case alias so
    /// subsequent lookups hit the fast O(1) path without re-querying disk or
    /// duplicating GPU textures.
    fn cache_case_insensitive_hit(&mut self, name: &str) -> bool {
        if let Some((existing_key, existing_bg)) = self
            .texture_bind_groups
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
        {
            let bg = existing_bg.clone();
            let is_retail = self.retail_field_textures.contains(existing_key.as_str());
            self.texture_bind_groups.insert(name.to_owned(), bg);
            if is_retail {
                self.retail_field_textures.insert(name.to_owned());
            } else {
                self.retail_field_textures.remove(name);
            }
            self.unavailable_textures.remove(name);
            return true;
        }
        if self
            .unavailable_textures
            .iter()
            .any(|key| key.eq_ignore_ascii_case(name))
        {
            self.unavailable_textures.insert(name.to_owned());
            return true;
        }
        false
    }

    fn ensure_texture_loaded(&mut self, name: &str, clamp: bool, kind_label: &str) {
        if is_default_or_empty_texture(name)
            || self.texture_bind_groups.contains_key(name)
            || self.unavailable_textures.contains(name)
            || self.cache_case_insensitive_hit(name)
        {
            return;
        }
        match crate::display::image::load_image_from_engine_filesystem(name) {
            Ok(image) => {
                if let Err(error) = self.load_texture_image(name, &image, clamp) {
                    log::warn!("failed to upload {kind_label} texture {name}: {error}");
                    self.unavailable_textures.insert(name.to_string());
                }
            }
            Err(error) => {
                log::debug!("{kind_label} texture {name} is unavailable: {error}");
                self.unavailable_textures.insert(name.to_string());
            }
        }
    }

    /// Resolve `name` at most once per renderer instance and report whether its
    /// uploaded pixels match the retail artwork fingerprint.
    pub(super) fn is_retail_field_texture_loaded(&mut self, name: &str) -> bool {
        if is_default_or_empty_texture(name) {
            return false;
        }
        if self.retail_field_textures.contains(name) {
            return true;
        }
        if self.texture_bind_groups.contains_key(name)
            || self.unavailable_textures.contains(name)
        {
            return false;
        }
        self.ensure_authored_texture_loaded(name);
        self.retail_field_textures.contains(name)
    }

    pub(super) fn ensure_authored_texture_loaded(&mut self, name: &str) {
        self.ensure_texture_loaded(name, false, "particle");
    }

    /// C++ decal textures use clamp and no mip filtering.
    pub(super) fn ensure_clamped_decal_texture(&mut self, name: &str) {
        self.ensure_texture_loaded(name, true, "decal");
    }

    /// Preload exact `ParticleName` assets before the first live effect frame.
    ///
    /// This is the WGPU counterpart of C++
    /// `ParticleSystemManager::preloadAssets` → `Display::preloadTextureAssets`.
    /// Callers may invoke this repeatedly (including every frame), so negative
    /// entries in `unavailable_textures` are preserved instead of re-statting
    /// missing or procedural assets. Explicit uploads via [`Self::load_texture`]
    /// clear matching negative entries automatically.
    pub fn preload_authored_textures(&mut self, names: &[String]) {
        for name in names {
            self.ensure_authored_texture_loaded(name);
        }
    }

    pub(super) fn texture_bind_group_or_default(&self, name: &str) -> &wgpu::BindGroup {
        self.texture_bind_groups
            .get(name)
            .unwrap_or(&self.default_bind_group)
    }

    pub(super) fn scene_copy_bind_group_or_default(&self) -> &wgpu::BindGroup {
        self.scene_copy_bind_group
            .as_ref()
            .unwrap_or(&self.default_bind_group)
    }

    /// Create default white texture.
    pub(super) fn create_default_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> wgpu::Texture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Default Particle Texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        // Upload white pixel directly via queue write so fallback particles
        // always have defined contents even before any encoder is submitted.
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        texture
    }

    pub(super) fn create_sprite_sampler(device: &wgpu::Device, clamp: bool) -> wgpu::Sampler {
        let address = if clamp {
            wgpu::AddressMode::ClampToEdge
        } else {
            wgpu::AddressMode::Repeat
        };
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some(if clamp {
                "Decal Texture Sampler"
            } else {
                "Particle Texture Sampler"
            }),
            address_mode_u: address,
            address_mode_v: address,
            address_mode_w: address,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: if clamp {
                wgpu::MipmapFilterMode::Nearest
            } else {
                wgpu::MipmapFilterMode::Linear
            },
            ..Default::default()
        })
    }

    /// Create bind group for texture.
    pub(super) fn create_texture_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        texture: &wgpu::Texture,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Particle Texture Bind Group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    pub(super) fn create_heat_haze_sampler(device: &wgpu::Device) -> wgpu::Sampler {
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Heat Haze Scene Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        })
    }

    /// C++ `W3DSmudgeManager::render` `background->Copy(..., backBuffer)`.
    pub(super) fn copy_scene_for_heat_haze(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
    ) {
        if !source.usage().contains(wgpu::TextureUsages::COPY_SRC) || source.sample_count() != 1 {
            return;
        }
        let size = source.size();
        let format = source.format();
        let rebuild = self
            .scene_copy
            .as_ref()
            .is_none_or(|tex| tex.size() != size || tex.format() != format);
        if rebuild {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Heat Haze Scene Copy"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Heat Haze Scene Bind Group"),
                layout: &self.texture_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.heat_haze_sampler),
                    },
                ],
            });
            self.scene_copy = Some(texture);
            self.scene_copy_bind_group = Some(bind_group);
        }
        let Some(dest) = self.scene_copy.as_ref() else {
            return;
        };
        encoder.copy_texture_to_texture(
            source.as_image_copy(),
            dest.as_image_copy(),
            wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
        );
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn try_headless_renderer() -> Option<ParticleRenderer> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).ok()?;
        ParticleRenderer::new_with_depth_format(
            Arc::new(device),
            Arc::new(queue),
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureFormat::Depth32Float,
        )
        .ok()
    }

    #[test]
    fn texture_cache_preserves_negative_entries_and_aliases_case_insensitively() {
        crate::test_support::ensure_ambient_host();
        let Some(mut renderer) = try_headless_renderer() else {
            return;
        };

        // Preload must not evict negative entries recorded on this renderer.
        let missing = "DefinitelyMissing_ParticleTexture_ZZZ.tga";
        let missing_upper = "DEFINITELYMISSING_PARTICLETEXTURE_ZZZ.TGA";
        renderer.unavailable_textures.insert(missing.to_string());
        renderer.preload_authored_textures(&[missing.to_string(), missing_upper.to_string()]);
        assert!(renderer.unavailable_textures.contains(missing));
        assert!(renderer.unavailable_textures.contains(missing_upper));
        assert!(!renderer.is_retail_field_texture_loaded(missing_upper));

        // Empty, whitespace, and case-variant "default" names are ignored cleanly.
        for skipped in ["", "   ", "default", "Default", "DEFAULT"] {
            assert!(!renderer.is_retail_field_texture_loaded(skipped));
            renderer.ensure_authored_texture_loaded(skipped);
            assert!(!renderer.unavailable_textures.contains(skipped));
            assert!(!renderer.texture_bind_groups.contains_key(skipped));
        }

        // Case-variant hits reuse the existing texture without duplicating GPU memory.
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([255, 255, 255, 255]),
        ));
        renderer
            .load_texture_image("CachedTest.tga", &image, false)
            .unwrap();
        let mem_after_upload = renderer.stats.gpu_memory_used;
        let atlas_len = renderer.texture_atlas.len();
        renderer.retail_field_textures.insert("CachedTest.tga".to_string());

        assert!(renderer.is_retail_field_texture_loaded("cachedtest.tga"));
        assert!(renderer.texture_bind_groups.contains_key("cachedtest.tga"));
        assert!(renderer.retail_field_textures.contains("cachedtest.tga"));
        assert_eq!(renderer.stats.gpu_memory_used, mem_after_upload);
        assert_eq!(renderer.texture_atlas.len(), atlas_len);

        // Explicit upload reopens matching negative entries across ASCII case.
        renderer
            .unavailable_textures
            .insert("reopened_tex.tga".to_string());
        renderer
            .load_texture_image("REOPENED_TEX.TGA", &image, false)
            .unwrap();
        assert!(!renderer.unavailable_textures.contains("reopened_tex.tga"));
        assert!(renderer.texture_bind_groups.contains_key("REOPENED_TEX.TGA"));
    }

    #[test]
    fn load_texture_image_updates_existing_case_aliases() {
        crate::test_support::ensure_ambient_host();
        let Some(mut renderer) = try_headless_renderer() else {
            return;
        };
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            4,
            4,
            image::Rgba([10, 20, 30, 255]),
        ));
        renderer
            .load_texture_image("EXexplo03.tga", &image, false)
            .unwrap();
        renderer.retail_field_textures.insert("EXexplo03.tga".to_string());
        assert!(renderer.is_retail_field_texture_loaded("exexplo03.tga"));
        assert!(renderer.retail_field_textures.contains("exexplo03.tga"));

        // Replacing with non-matching pixels clears retail flag on every alias.
        renderer
            .load_texture_image("EXexplo03.tga", &image, false)
            .unwrap();
        assert!(!renderer.retail_field_textures.contains("EXexplo03.tga"));
        assert!(!renderer.retail_field_textures.contains("exexplo03.tga"));
    }
}
