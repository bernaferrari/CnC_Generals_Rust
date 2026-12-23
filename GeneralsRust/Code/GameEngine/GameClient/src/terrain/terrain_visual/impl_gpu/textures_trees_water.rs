// Included by `terrain_visual/impl_gpu.rs`: overlay/water texture bindings, tree meshes/atlas, water plane, and extra blend.

impl TerrainVisualImpl {
    fn ensure_road_texture_bind_group(&mut self, device: &wgpu::Device) {
        if self.road_texture_bind_group.is_some() && !self.road_texture_is_fallback {
            return;
        }
        // Same negative cache as water: after one failed search the gravel
        // fallback stays bound instead of re-probing Roads.ini candidates
        // every frame.
        if self.road_texture_search_exhausted {
            return;
        }
        let Some(layout) = self.road_texture_bind_group_layout.clone() else {
            return;
        };
        let Some(queue) = self.queue.clone() else {
            return;
        };

        let (texture, used_fallback, source_name) =
            match self.load_first_available_road_texture(device) {
                Some((texture, name)) => (texture, false, name),
                None => (
                    Self::create_fallback_road_texture(device, queue.as_ref()),
                    true,
                    "fallback-gravel-2x2".to_string(),
                ),
            };
        self.road_texture_search_exhausted = used_fallback;

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        if self.road_sampler.is_none() {
            self.road_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Road Texture Sampler"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                address_mode_w: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }));
        }
        let Some(sampler) = self.road_sampler.as_ref() else {
            return;
        };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Road Texture Bind Group"),
            layout: layout.as_ref(),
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
        });

        if used_fallback {
            warn!("Road texture missing; using repeatable 2x2 gravel fallback");
        } else {
            info!("Road texture bind group ready using {}", source_name);
        }
        self.road_texture = Some(texture);
        self.road_texture_bind_group = Some(bind_group);
        self.road_texture_is_fallback = used_fallback;
    }

    fn retry_pending_road_textures(&mut self, device: &wgpu::Device) {
        let mut pending = std::mem::take(&mut self.pending_road_textures);
        pending.retain(|name| !self.ensure_named_road_texture(device, name));
        self.pending_road_textures = pending;
    }

    fn ensure_named_road_texture(&mut self, device: &wgpu::Device, name: &str) -> bool {
        let key = name.to_ascii_lowercase();
        if self.road_named_bind_groups.contains_key(&key) {
            return true;
        }
        let (Some(layout), Some(sampler)) = (
            self.road_texture_bind_group_layout.as_ref(),
            self.road_sampler.as_ref(),
        ) else {
            return false;
        };
        let texture = Self::road_texture_path_candidates(name)
            .into_iter()
            .find_map(|path| {
                self.load_road_texture(device, &path)
                    .ok()
                    .map(|texture| (texture, path))
            });
        let Some((texture, source_path)) = texture else {
            warn!(
                "Roads.ini texture '{}' missing; retaining road fallback",
                name
            );
            return false;
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Authored Road Texture Bind Group"),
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
        });
        self.road_named_bind_groups.insert(
            key,
            NamedRoadBind {
                _texture: texture,
                bind_group,
            },
        );
        info!("Roads.ini texture '{}' bound from {}", name, source_path);
        true
    }

    fn wanted_snow_texture_name() -> String {
        crate::snow::get_weather_setting()
            .and_then(|s| s.read().ok().map(|g| g.snow_texture.clone()))
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "EXSnowFlake.tga".to_string())
    }

    fn ensure_snow_texture_bind_group(&mut self, device: &wgpu::Device) {
        let wanted = Self::wanted_snow_texture_name();
        self.ensure_snow_texture_bind_group_owned(device, &wanted);
    }

    fn ensure_snow_texture_bind_group_owned(&mut self, device: &wgpu::Device, wanted: &str) {
        let wanted = wanted.to_owned();
        if self.snow_texture_bind_group.is_some()
            && !self.snow_texture_is_fallback
            && self.snow_texture_name.eq_ignore_ascii_case(&wanted)
        {
            return;
        }
        // Negative cache for the current wanted name: a failed search keeps
        // the white fallback bound instead of re-probing per frame. A changed
        // Weather.ini snow texture name re-opens the search.
        if self.snow_texture_search_exhausted
            && self.snow_texture_name.eq_ignore_ascii_case(&wanted)
        {
            return;
        }
        let Some(layout) = self.road_texture_bind_group_layout.clone() else {
            return;
        };
        let Some(queue) = self.queue.clone() else {
            return;
        };

        let (texture, used_fallback, source_name) =
            match self.load_first_available_named_overlay_texture(device, &wanted) {
                Some((texture, name)) => (texture, false, name),
                None => (
                    Self::create_fallback_snow_texture(device, queue.as_ref()),
                    true,
                    "fallback-snowflake-1x1".to_string(),
                ),
            };
        self.snow_texture_search_exhausted = used_fallback;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        if self.snow_sampler.is_none() {
            self.snow_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Snow Texture Sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }));
        }
        let Some(sampler) = self.snow_sampler.as_ref() else {
            return;
        };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Snow Texture Bind Group"),
            layout: layout.as_ref(),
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
        });
        self.snow_texture = Some(texture);
        self.snow_texture_bind_group = Some(bind_group);
        self.snow_texture_name = wanted;
        self.snow_texture_is_fallback = used_fallback;
        if used_fallback {
            warn!("Snow texture missing; using white 1x1 flake fallback ({source_name})");
        }
    }

    fn wanted_scorch_texture_name() -> &'static str {
        "EXScorch01.tga"
    }

    fn ensure_scorch_texture_bind_group(&mut self, device: &wgpu::Device) {
        let wanted = Self::wanted_scorch_texture_name();
        if self.scorch_texture_bind_group.is_some()
            && !self.scorch_texture_is_fallback
            && self.scorch_texture_name.eq_ignore_ascii_case(wanted)
        {
            return;
        }
        // Negative cache for the (static) wanted scorch name, same shape as snow.
        if self.scorch_texture_search_exhausted
            && self.scorch_texture_name.eq_ignore_ascii_case(wanted)
        {
            return;
        }
        let Some(layout) = self.road_texture_bind_group_layout.clone() else {
            return;
        };
        let Some(queue) = self.queue.clone() else {
            return;
        };

        let (texture, used_fallback, source_name) =
            match self.load_first_available_named_overlay_texture(device, wanted) {
                Some((texture, name)) => (texture, false, name),
                None => (
                    Self::create_fallback_scorch_texture(device, queue.as_ref()),
                    true,
                    "fallback-exscorch-4x4".to_string(),
                ),
            };
        self.scorch_texture_search_exhausted = used_fallback;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        if self.scorch_sampler.is_none() {
            self.scorch_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Scorch Texture Sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }));
        }
        let Some(sampler) = self.scorch_sampler.as_ref() else {
            return;
        };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Scorch EXScorch01 Bind Group"),
            layout: layout.as_ref(),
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
        });
        self.scorch_texture = Some(texture);
        self.scorch_texture_bind_group = Some(bind_group);
        self.scorch_texture_name = wanted.to_string();
        self.scorch_texture_is_fallback = used_fallback;
        if used_fallback {
            warn!("EXScorch01 missing; using 4x4 burn-atlas fallback ({source_name})");
        }
    }

    fn create_fallback_scorch_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
        // 4x4 3x3-atlas analog (C++ SCORCH_PER_ROW+1). Dark brown, not road gravel.
        let mut pixels = [0u8; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..4 {
                let i = (y * 4 + x) * 4;
                let in_tile = x < 3 && y < 3;
                if in_tile {
                    pixels[i] = 42 + (x as u8) * 8;
                    pixels[i + 1] = 28 + (y as u8) * 6;
                    pixels[i + 2] = 18;
                    pixels[i + 3] = 210;
                } else {
                    pixels[i + 3] = 0;
                }
            }
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Scorch Fallback EXScorch 4x4"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(4),
            },
            wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
        );
        texture
    }

    fn load_first_available_named_overlay_texture(
        &self,
        device: &wgpu::Device,
        name: &str,
    ) -> Option<(wgpu::Texture, String)> {
        for path in Self::water_texture_path_candidates(name) {
            if TerrainTextures::is_available_terrain_texture_path(&path)
                || TerrainTextures::can_resolve_texture_path(&path)
            {
                if let Ok(texture) = self.load_texture_from_path(device, &path) {
                    return Some((texture, path));
                }
            }
            if let Ok(texture) = self.load_texture_from_path(device, &path) {
                return Some((texture, path));
            }
        }
        None
    }

    fn create_fallback_snow_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
        const PIXELS: [u8; 4] = [255, 255, 255, 220];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Snow Fallback White 1x1"),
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
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &PIXELS,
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

    fn load_first_available_road_texture(
        &self,
        device: &wgpu::Device,
    ) -> Option<(wgpu::Texture, String)> {
        for name in self.road_texture_name_candidates() {
            for path in Self::road_texture_path_candidates(&name) {
                if TerrainTextures::is_available_terrain_texture_path(&path)
                    || TerrainTextures::can_resolve_texture_path(&path)
                {
                    if let Ok(texture) = self.load_road_texture(device, &path) {
                        return Some((texture, path));
                    }
                }
                if let Ok(texture) = self.load_road_texture(device, &path) {
                    return Some((texture, path));
                }
            }
        }
        None
    }

    fn load_road_texture(&self, device: &wgpu::Device, path: &str) -> TerrainResult<wgpu::Texture> {
        // W3DRoadBuffer.cpp RoadType::loadTexture requests MIP_LEVELS_3.
        self.load_texture_from_path_with_mips(device, path, 3)
    }

    fn road_texture_name_candidates(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut push_name = |name: &str| {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return;
            }
            if !names
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
            {
                names.push(trimmed.to_string());
            }
        };

        for road in &self.road_presentation.roads {
            push_name(&road.texture);
        }

        // Retail Roads.ini Texture names (W3DRoadBuffer.cpp loadRoads firstRoad).
        for name in [
            "TRTwoLane.tga",
            "TRDirtRoad.tga",
            "TRGravelRoad.tga",
            "TRCobbRoad.tga",
            "TRFourLane.tga",
            "TRDirtPath.tga",
            "TRSidewalk.tga",
        ] {
            push_name(name);
        }
        names
    }

    fn road_texture_path_candidates(name: &str) -> Vec<String> {
        let basename = Path::new(name)
            .file_name()
            .and_then(|file| file.to_str())
            .unwrap_or(name);
        let mut paths = vec![
            format!("{TERRAIN_TGA_DIR_PATH}Road/{basename}"),
            format!("ART/Terrain/Road/{basename}"),
            format!("{TERRAIN_TGA_DIR_PATH}{basename}"),
            format!("ART/Terrain/{basename}"),
            format!("{TGA_DIR_PATH}{basename}"),
            format!("art/textures/{basename}"),
            basename.to_string(),
        ];
        if name != basename {
            paths.insert(0, name.replace('\\', "/"));
        }
        paths
    }

    fn create_fallback_road_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
        // Repeatable 2x2 gravel last resort after Art/Terrain/Road + Roads.ini probe.
        const PIXELS: [u8; 16] = [
            110, 100, 86, 255, 138, 128, 112, 255, 138, 128, 112, 255, 110, 100, 86, 255,
        ];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Road Fallback Gravel 2x2"),
            size: wgpu::Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &PIXELS,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(2),
            },
            wgpu::Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
        );
        texture
    }

    fn ensure_water_texture_bind_group(&mut self, device: &wgpu::Device) {
        if self.water_texture_bind_group.is_some() && !self.water_texture_is_fallback {
            return;
        }
        // A failed search stays failed: the teal fallback bind group is bound
        // and re-probing every frame re-read candidate paths per render call.
        // Water.ini admission clears this when the owner's effective settings change.
        if self.water_texture_search_exhausted {
            return;
        }
        let Some(layout) = self.water_texture_bind_group_layout.clone() else {
            return;
        };
        let Some(queue) = self.queue.clone() else {
            return;
        };

        let (texture, used_fallback, source_name) =
            match self.load_first_available_water_texture(device) {
                Some((texture, name)) => (texture, false, name),
                None => (
                    Self::create_fallback_water_texture(device, queue.as_ref()),
                    true,
                    "fallback-teal-1x1".to_string(),
                ),
            };
        self.water_texture_search_exhausted = used_fallback;

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        if self.water_sampler.is_none() {
            self.water_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Water Texture Sampler"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                address_mode_w: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }));
        }
        let Some(sampler) = self.water_sampler.as_ref() else {
            return;
        };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Water Texture Bind Group"),
            layout: layout.as_ref(),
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
        });

        if used_fallback {
            warn!("Water texture missing; using teal-alpha 1x1 fallback");
        } else {
            info!("Water texture bind group ready using {}", source_name);
        }
        self.water_texture = Some(texture);
        self.water_texture_bind_group = Some(bind_group);
        self.water_texture_is_fallback = used_fallback;
        self.bound_standing_water_texture = source_name;
    }

    fn load_first_available_water_texture(
        &self,
        device: &wgpu::Device,
    ) -> Option<(wgpu::Texture, String)> {
        for name in self.water_texture_name_candidates() {
            for path in Self::water_texture_path_candidates(&name) {
                if TerrainTextures::is_available_terrain_texture_path(&path)
                    || TerrainTextures::can_resolve_texture_path(&path)
                {
                    if let Ok(texture) = self.load_texture_from_path(device, &path) {
                        return Some((texture, path));
                    }
                }
                if let Ok(texture) = self.load_texture_from_path(device, &path) {
                    return Some((texture, path));
                }
            }
        }
        None
    }

    fn water_texture_name_candidates(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut push_name = |name: &str| {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return;
            }
            if !names
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
            {
                names.push(trimmed.to_string());
            }
        };

        // C++ Water.h / Water.ini StandingWaterTexture default, then WaterSet WaterTexture.
        push_name(&self.water_presentation.standing_water_texture);
        push_name(
            &self
                .water_presentation
                .setting_at(self.water_rules.time_of_day)
                .texture_name,
        );
        for name in [
            "TWWater01.tga",
            "TWWater01.dds",
            "water01.dds",
            "Water01.tga",
        ] {
            push_name(name);
        }
        names
    }

    fn water_texture_path_candidates(name: &str) -> Vec<String> {
        let basename = Path::new(name)
            .file_name()
            .and_then(|file| file.to_str())
            .unwrap_or(name);
        let mut paths = vec![
            format!("{TGA_DIR_PATH}{basename}"),
            format!("art/textures/{basename}"),
            format!("ART/Textures/{basename}"),
            format!("{TERRAIN_TGA_DIR_PATH}{basename}"),
            basename.to_string(),
        ];
        if name != basename {
            paths.insert(0, name.replace('\\', "/"));
        }
        paths
    }

    fn create_fallback_water_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
        // Teal-alpha 1x1 so the plane is visible when TWWater01 is missing.
        const PIXELS: [u8; 4] = [33, 107, 128, 178];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Water Fallback Teal 1x1"),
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
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &PIXELS,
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

    /// W3DScene::Flush calls DoTrees after opaque/occluded meshes. Its decal
    /// multiplies the receiver before any tree vertices enter this pass.
    pub fn has_native_tree_scene_draws(&self) -> bool {
        self.enabled && (!self.tree_meshes.is_empty() || self.has_projected_tree_decals())
    }

    pub fn record_native_tree_scene(&self, pass: &mut RenderPass<'_>) {
        if self.enabled {
            self.record_projected_tree_decals(pass);
            self.record_tree_draws(pass);
        }
    }

    fn record_tree_draws(&self, pass: &mut RenderPass<'_>) {
        let shroud = self
            .shroud_gpu
            .bind_group
            .as_ref()
            .or(self.shroud_gpu.neutral_bind_group.as_ref());
        let (Some(tree_pipeline), Some(camera_bg), Some(atlas_bg), Some(shroud), Some(sway_bg)) = (
            self.tree_pipeline.as_ref(),
            self.terrain_camera_bind_group.as_ref(),
            self.tree_atlas_bind_group.as_ref(),
            shroud,
            self.tree_sway_bind_group.as_ref(),
        ) else {
            return;
        };
        if self.tree_meshes.is_empty() {
            return;
        }

        pass.set_pipeline(tree_pipeline);
        pass.set_bind_group(0, camera_bg, &[]);
        // Own atlas group. Do not overwrite road/terrain bind group 1 after this pass.
        pass.set_bind_group(1, atlas_bg, &[]);
        pass.set_bind_group(2, shroud, &[]);
        pass.set_bind_group(3, sway_bg, &[]);
        for mesh in &self.tree_meshes {
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, mesh.dynamic_vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    fn has_visible_tree_mesh(&self) -> bool {
        self.tree_meshes.first().is_some_and(|mesh| mesh.index_count != 0)
    }

    pub(super) fn advance_tree_sway_uniform_for_draw(&mut self, motion: TerrainVisualMotion) {
        let factors = if self.surface_detail_enabled() {
            let Some(sample) = self.tree_buffer.sway_at_frame(motion.frame, motion.paused) else {
                return;
            };
            sample
        } else {
            if motion.paused { return; }
            self.tree_buffer.advance_classic_sway()
        };
        if let (Some(queue), Some(buffer)) =
            (self.queue.as_ref(), self.tree_sway_uniform_buffer.as_ref())
        {
            queue.write_buffer(buffer, 0, bytemuck::bytes_of(&factors));
        }
    }

    fn current_tree_object_lights(&self) -> [TreeObjectLight; TREE_MAX_GLOBAL_LIGHTS] {
        let mut lights = [TreeObjectLight::default(); TREE_MAX_GLOBAL_LIGHTS];
        lights[0] = TreeObjectLight {
            ambient: self.ambient_color,
            diffuse: self.sun_color,
            light_pos: [
                self.sun_direction.x,
                self.sun_direction.z,
                self.sun_direction.y,
            ],
        };
        lights
    }

    /// C++ `W3DTreeBuffer::drawTrees` VB fill + wgpu upload. Called every update/draw.
    pub fn update_tree_meshes(&mut self, client_random: Option<&mut game_engine::common::random_value::RandomState>) {
        self.update_tree_meshes_observed(None, client_random);
    }
    pub fn update_tree_meshes_for_motion(
        &mut self,
        motion: TerrainVisualMotion,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
    ) {
        self.update_tree_meshes_observed(Some(motion), client_random);
    }
    fn update_tree_meshes_observed(
        &mut self,
        motion: Option<TerrainVisualMotion>,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
    ) {
        self.rebind_skybox_background_for_camera();
        self.tree_buffer
            .tick_cpu(false, |_| TreeShroudStatus::Clear);
        self.finish_tree_meshes(motion, false, client_random);
    }
    pub(super) fn update_tree_meshes_after_cpu(
        &mut self,
        motion: Option<TerrainVisualMotion>,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
    ) {
        self.finish_tree_meshes(motion, true, client_random);
    }
    fn finish_tree_meshes(
        &mut self,
        motion: Option<TerrainVisualMotion>,
        sway_completed: bool,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
    ) {
        let moving_vertices_changed = self.tree_buffer.take_any_push_changed();
        if !sway_completed {
            // C++ `W3DTreeBuffer::drawTrees`: ScriptEngine breeze + versioned updateSway.
            let pause = motion.map(|motion| motion.paused).unwrap_or_else(|| {
                gamelogic::helpers::TheScriptEngine::is_time_frozen()
                    || gamelogic::helpers::TheGameLogic::is_game_paused()
            });
            if !pause {
                let breeze = motion
                    .map(|motion| motion.breeze)
                    .unwrap_or_else(script_tree_breeze);
                if let (true, Some(client_random)) = (
                    self.tree_buffer.cur_sway_version() != breeze.breeze_version,
                    client_random,
                ) {
                    self.tree_buffer.update_sway(breeze, &mut GameClientSwayRng(client_random));
                    self.overlay.last_sway_version = breeze.breeze_version;
                }
            }
        }
        let native_view = sway_completed && self.tree_buffer.has_native_view();
        if !native_view && !self.has_visible_tree_mesh() {
            if self
                .tree_buffer
                .trees()
                .iter()
                .any(|tree| tree.tree_type >= 0)
            {
                self.tree_buffer.force_vertex_rebuild();
            } else if !self.tree_buffer.need_to_update_texture()
                && self.tree_buffer.num_tiles() == 0
            {
                // C++ drawTrees processes an existing atlas even with no tree instances.
                // A prepared tile pack still needs the normal mip/LOD upload route.
                return;
            }
        }

        if (native_view || self.has_visible_tree_mesh())
            && !self.tree_buffer.need_to_update_texture()
            && !self.tree_buffer.anything_changed()
        {
            if moving_vertices_changed {
                self.update_tree_motion_gpu_ranges();
            }
            return;
        }

        // C++ `drawTrees`: if m_needToUpdateTexture then updateTexture (blit+mip+SetLOD).
        // GlobalData::m_textureReductionFactor when present; else last SetLOD / atlas_lod.
        let lod = get_global_data()
            .map(|global_data| global_data.read().texture_reduction_factor.clamp(0, 4))
            .unwrap_or_else(|| self.tree_buffer.atlas_lod());
        let repack_atlas = self.tree_buffer.need_to_update_texture()
            || self.tree_buffer.atlas_mips().is_empty();
        self.tree_buffer.sync_tree_atlas_for_draw(lod);
        let levels = self.tree_buffer.atlas_upload_levels();
        let (atlas_width, _) = self.tree_buffer.texture_size();
        let first_mip = self.tree_buffer.atlas_upload_mip_index();
        let upload_width = (atlas_width.max(1) as u32 >> first_mip).max(1);
        if repack_atlas
            || self.tree_atlas_texture.as_ref().is_none_or(|atlas| {
                atlas.width() != upload_width || atlas.mip_level_count() as usize != levels.len()
            })
        {
            self.upload_tree_atlas_texture();
        }
        if native_view && !self.tree_buffer.anything_changed() {
            return;
        }
        let lights = self.current_tree_object_lights();
        if native_view {
            // W3DTreeBuffer.cpp:675–685: the first full dirty vertex/index
            // build requests the shared decal after this pass captured its casters.
            if !self.tree_buffer.tree_types().is_empty() {
                self.request_projected_tree_decal_texture();
            }
            self.tree_buffer.load_trees_in_vertex_and_index_buffers(&lights);
        } else {
            self.tree_buffer
                .draw_trees_fill_vertex_buffer(&lights, Vec3::Z, |_| true);
        }
        self.last_tree_gpu_vertices = fill_tree_gpu_upload_vertices(self.tree_buffer.cpu_vertices());
        self.write_tree_gpu_geometry();
        self.tree_buffer.discard_pending_vertex_updates();
    }

    fn write_tree_gpu_geometry(&mut self) {
        let indices = self.tree_buffer.cpu_indices();
        let vertices = &self.last_tree_gpu_vertices;
        if vertices.is_empty() || indices.is_empty() {
            if let Some(mesh) = self.tree_meshes.first_mut() {
                mesh.index_count = 0;
            }
            return;
        }
        let (Some(device), Some(queue)) = (self.device.as_ref(), self.queue.as_ref()) else {
            return;
        };
        let static_bytes = (vertices.len() * std::mem::size_of::<TreeGpuVertexStatic>()) as u64;
        let dynamic_bytes = (vertices.len() * std::mem::size_of::<TreeGpuVertexDynamic>()) as u64;
        let index_bytes =
            (std::mem::size_of_val(indices) as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        if let Some(mesh) = self.tree_meshes.first_mut()
            && mesh.vertex_buffer.size() >= static_bytes
            && mesh.dynamic_vertex_buffer.size() >= dynamic_bytes
            && mesh.index_buffer.size() >= index_bytes
        {
            let static_vertices: Vec<_> = vertices
                .iter()
                .copied()
                .map(TreeGpuVertex::static_attributes)
                .collect();
            let dynamic_vertices: Vec<_> = vertices
                .iter()
                .copied()
                .map(TreeGpuVertex::dynamic_attributes)
                .collect();
            queue.write_buffer(&mesh.vertex_buffer, 0, cast_slice(&static_vertices));
            queue.write_buffer(&mesh.dynamic_vertex_buffer, 0, cast_slice(&dynamic_vertices));

            // Uint16 triangle lists can contain an odd number of indices.
            // WGPU copies are four-byte aligned, while only index_count is drawn.
            let bytes = cast_slice(indices);
            if index_bytes == bytes.len() as u64 {
                queue.write_buffer(&mesh.index_buffer, 0, bytes);
            } else if let Some(mut upload) = queue.write_buffer_with(
                &mesh.index_buffer,
                0,
                wgpu::BufferSize::new(index_bytes).expect("nonempty tree index upload"),
            ) {
                upload.slice(..bytes.len()).copy_from_slice(bytes);
                upload
                    .slice(bytes.len()..)
                    .copy_from_slice(bytemuck::bytes_of(&0u16));
            } else {
                mesh.index_count = 0;
                return;
            }
            mesh.index_count = indices.len() as u32;
            return;
        }
        self.tree_meshes.clear();
        self.tree_meshes.extend(Self::upload_tree_mesh(device, vertices, indices));
    }

    fn update_tree_motion_gpu_ranges(&mut self) {
        let updates = self.tree_buffer.update_moving_tree_vertex_ranges();
        let Some(queue) = self.queue.as_ref().cloned() else {
            return;
        };
        let Some(mesh) = self.tree_meshes.first() else {
            return;
        };
        for update in updates {
            let end_vertex = update.first_vertex + update.dynamic_vertices.len();
            if end_vertex > self.last_tree_gpu_vertices.len() {
                continue;
            }
            let offset = update.first_vertex * std::mem::size_of::<TreeGpuVertexDynamic>();
            queue.write_buffer(
                &mesh.dynamic_vertex_buffer,
                offset as u64,
                cast_slice(&update.dynamic_vertices),
            );
            for (cached, dynamic) in self.last_tree_gpu_vertices
                [update.first_vertex..end_vertex]
                .iter_mut()
                .zip(update.dynamic_vertices)
            {
                cached.position = dynamic.position;
                cached.fall = dynamic.fall;
                cached.scorch = dynamic.scorch;
                cached.tree_effects[1] = dynamic.darkening;
            }
        }
    }

    fn upload_tree_mesh(
        device: &wgpu::Device,
        vertices: &[TreeGpuVertex],
        indices: &[u16],
    ) -> Option<GpuTreeMesh> {
        if vertices.is_empty() || indices.is_empty() {
            return None;
        }
        let static_vertices: Vec<_> = vertices
            .iter()
            .copied()
            .map(TreeGpuVertex::static_attributes)
            .collect();
        let dynamic_vertices: Vec<_> = vertices
            .iter()
            .copied()
            .map(TreeGpuVertex::dynamic_attributes)
            .collect();
        Some(GpuTreeMesh {
            vertex_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Tree Static Attributes"),
                contents: cast_slice(&static_vertices),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            }),
            dynamic_vertex_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Tree Dynamic Position Attributes"),
                contents: cast_slice(&dynamic_vertices),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            }),
            index_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Tree Mesh Indices"),
                contents: cast_slice(indices),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            }),
            index_count: indices.len() as u32,
        })
    }

    pub fn tree_buffer_mut(&mut self) -> &mut W3DTreeBuffer {
        &mut self.tree_buffer
    }

    pub fn last_tree_gpu_vertices(&self) -> &[TreeGpuVertex] {
        &self.last_tree_gpu_vertices
    }

    pub fn last_tree_atlas_mips(&self) -> &[Vec<u8>] {
        self.tree_buffer.atlas_upload_levels()
    }

    fn upload_tree_atlas_texture(&mut self) {
        let (Some(device), Some(queue)) = (self.device.as_ref(), self.queue.as_ref()) else {
            self.tree_atlas_texture = None;
            self.tree_atlas_bind_group = None;
            return;
        };
        let levels = self.tree_buffer.atlas_upload_levels();
        if levels.is_empty() {
            self.tree_atlas_texture = None;
            self.tree_atlas_bind_group = None;
            return;
        }
        let lod = self.tree_buffer.atlas_upload_mip_index() as u32;
        let (full_w, _) = self.tree_buffer.texture_size();
        let top_w = (full_w.max(1) as u32 >> lod).max(1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("W3D Tree Atlas"),
            size: wgpu::Extent3d {
                width: top_w,
                height: top_w,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (mip, data) in levels.iter().enumerate() {
            let mip_w = (top_w >> mip as u32).max(1);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: mip as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(mip_w * 4),
                    rows_per_image: Some(mip_w),
                },
                wgpu::Extent3d {
                    width: mip_w,
                    height: mip_w,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.tree_atlas_texture = Some(texture);
        self.bind_tree_atlas_group();
    }

    fn bind_tree_atlas_group(&mut self) {
        let (Some(device), Some(layout), Some(texture)) = (
            self.device.as_ref(),
            self.tree_atlas_bind_group_layout.as_ref(),
            self.tree_atlas_texture.as_ref(),
        ) else {
            self.tree_atlas_bind_group = None;
            return;
        };
        if self.tree_atlas_sampler.is_none() {
            self.tree_atlas_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Tree Atlas Sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                // Stock WW3D bilinear mode selects one mip, then filters within it.
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..Default::default()
            }));
        }
        let Some(sampler) = self.tree_atlas_sampler.as_ref() else {
            self.tree_atlas_bind_group = None;
            return;
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.tree_atlas_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Tree Atlas Bind Group"),
            layout: layout.as_ref(),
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
        }));
    }

    fn sync_water_plane(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        if !self.config.water_enabled {
            self.water_plane = None;
            return Ok(());
        }
        // C++ Render() only draws the GlobalData-extent sea plane for
        // WATER_TYPE_2_PVSHADER (drawSea, W3DWater.cpp:1540-1543); the shipped
        // WATER_TYPE_0 path renders polygon-trigger water only.
        let Some(([min_x, min_z], [max_x, max_z], water_y)) = self.water_rules.sea_plane_bounds()
        else {
            self.water_plane = None;
            return Ok(());
        };

        // C++ WaterRenderObjClass::getClippedWaterPlane (W3DWater.cpp:1735-1738)
        // spans local [0..m_dx] x [0..m_dy] at m_level, then Set_Position
        // (waterPositionX, waterPositionY, waterPositionZ). Not centered
        // [-extent/2, +extent/2] — Alpine camera x=1362 must sit over the plane.
        // Tile 15×15 patches across GlobalData extents (do not stretch one sheet).
        let additive = self.water_presentation.additive_blending;
        let standing_tex = &self.water_presentation.standing_water_texture;
        self.water_additive_blend = additive;

        // C++ type-2 sea vertices use the ini TransparentDiffuseColor directly
        // (generateVertexBuffer, W3DWater.cpp:667), not the standing-light blend.
        let packed = pack_water_rgba_int(
            self.water_presentation
                .setting_at(self.water_rules.time_of_day)
                .transparent_diffuse_color,
        );

        let inputs = SeaPlaneInputs {
            bounds: [min_x, min_z, max_x, max_z, water_y].map(f32::to_bits),
            diffuse: packed,
        };
        let owned_device = self
            .device
            .as_deref()
            .is_some_and(|owner| std::ptr::eq(owner, device));
        if owned_device
            && self.water_plane_inputs.as_ref() == Some(&inputs)
            && let Some(mesh) = &mut self.water_plane
        {
            if &mesh.texture_name != standing_tex {
                mesh.texture_name.clone_from(standing_tex);
            }
            return Ok(());
        }

        let (patch_vertices, list_indices) = bake_water_tiles_world(
            min_x,
            min_z,
            max_x,
            max_z,
            water_y,
            packed,
        );
        if patch_vertices.is_empty() || list_indices.is_empty() {
            self.water_plane = None;
            return Ok(());
        }
        let mut vertices = fill_water_gpu_upload_vertices(&patch_vertices);
        if let Some(hm) = &self.height_map {
            for vertex in &mut vertices {
                let [x, y, z] = vertex.position;
                vertex.depth = (y - hm.get_height_at(x, z)).max(0.0);
            }
        }

        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Global Water Plane Vertex Buffer"),
            contents: cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Global Water Plane Index Buffer"),
            contents: cast_slice(&list_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        self.water_plane = Some(GpuWaterPlane {
            vertex_buffer,
            vertex_byte_range: None,
            index_buffer,
            index_count: list_indices.len() as u32,
            texture_name: standing_tex.clone(),
            jba: false,
            river: false,
        });
        self.water_plane_inputs = owned_device.then_some(inputs);

        Ok(())
    }

    /// Rebuild C++ extra-blend tile positions when the authored grid changes.
    pub fn rebuild_extra_blend_gpu_state(&mut self) {
        self.extra_blend_tile_positions = self
            .height_map
            .as_ref()
            .map(|height_map| height_map.collect_extra_blend_tile_positions())
            .unwrap_or_default();
        self.extra_blend_upload_key = None;
    }

    /// C++ extra-blend second pass: two triangles per packed tile, honoring
    /// `getExtraAlphaUVData` U/V, per-corner alpha, and `need_flip`.
    pub fn build_extra_blend_draw_mesh(&self) -> ExtraBlendDrawMesh {
        let Some(height_map) = self.height_map.as_ref() else {
            return ExtraBlendDrawMesh::default();
        };
        // Positions are stored in C++ row order. Avoid visiting cells outside
        // the vertical span when the camera moves the draw window.
        let positions = self.extra_blend_tile_positions.as_slice();
        let rows_are_packed = height_map.width <= u32::from(u16::MAX) + 1
            && height_map.height <= u32::from(u16::MAX) + 1;
        let positions = if rows_are_packed {
            let first_row = self.draw_origin_y.max(0) as u32;
            let end_row = (self.draw_origin_y + self.draw_height - 1)
                .max(self.draw_origin_y)
                .max(0) as u32;
            let start = positions.partition_point(|&p| p >> 16 < first_row);
            let end = positions.partition_point(|&p| p >> 16 < end_row);
            &positions[start..end]
        } else {
            positions
        };
        let mut mesh = height_map.build_extra_blend_draw_mesh_for_positions(
            positions,
            self.draw_origin_x,
            self.draw_origin_y,
            self.draw_width,
            self.draw_height,
        );
        for vertices in mesh.vertices.chunks_exact_mut(6) {
            let origin = extra_blend_tile_origin(vertices);
            let (x, y) = height_map_cell_at_world(
                height_map, origin[0] + height_map.scale * 0.5,
                origin[1] + height_map.scale * 0.5,
            );
            let index = height_map.get_extra_blend_tile_index(x, y);
            let Some(blend) = usize::try_from(index).ok()
                .and_then(|index| height_map.blended_tiles.get(index)) else { continue };
            let tile = blend.blend_ndx as i16;
            let cliff = class_tile_stretched(height_map, &self.source_tile_classes, x, y, tile);
            let mut flip = cpp_blend_corner_alpha(blend).1;
            if cliff {
                let h0 = height_map.get_raw_height(x, y) as i32;
                let h1 = height_map.get_raw_height(x + 1, y) as i32;
                let h2 = height_map.get_raw_height(x + 1, y + 1) as i32;
                let h3 = height_map.get_raw_height(x, y + 1) as i32;
                flip |= (h0 - h2).abs() > (h1 - h3).abs();
            }
            let mut corners = [vertices[0]; 4];
            for &vertex in vertices.iter() {
                let fx = if vertex.position[0] > origin[0] { 1.0 } else { 0.0 };
                let fy = if vertex.position[2] > origin[1] { 1.0 } else { 0.0 };
                corners[cell_corner(fx, fy)] = vertex;
            }
            let order = if flip { [1, 3, 0, 1, 2, 3] } else { [0, 2, 3, 0, 1, 2] };
            for (vertex, corner) in vertices.iter_mut().zip(order) {
                *vertex = corners[corner];
            }
        }
        mesh
    }

    fn extra_blend_mesh_to_terrain_vertices(
        &self,
        mesh: &ExtraBlendDrawMesh,
        tile_slots: Option<&[u16]>,
    ) -> Vec<TerrainVertex> {
        // C++ extra-blend tiles bake through getStaticDiffuse (doTheLight):
        // every global light contributes clamped N·L diffuse.
        let lighting = self.chunk_manager.static_lighting();
        let stable_ids = self.active_chunk_texture_ids.unwrap_or([0; MAX_TEXTURES_PER_CHUNK]);
        let mut slots = HashMap::new();
        for (slot, id) in stable_ids.iter().enumerate() {
            slots.entry(*id).or_insert(slot);
        }
        let bound_textures = BoundTerrainTextures::new(
            &self.source_tile_classes,
            &self.texture_system,
            &stable_ids,
            &slots,
        );
        let mut gpu_vertices = Vec::with_capacity(mesh.vertices.len());
        let height_map = self.height_map.as_ref();
        for (tile_index, vertices) in mesh.vertices.chunks_exact(6).enumerate() {
            let origin = extra_blend_tile_origin(vertices);
            let (x, y) = height_map.map_or((0, 0), |hm| {
                height_map_cell_at_world(
                    hm, origin[0] + hm.scale * 0.5, origin[1] + hm.scale * 0.5,
                )
            });
            let blend = height_map.and_then(|hm| {
                let index = hm.get_extra_blend_tile_index(x, y);
                (index > 0)
                    .then_some(index as usize)
                    .and_then(|index| hm.blended_tiles.get(index))
            });
            let slot = tile_slots.map_or_else(
                || {
                    blend
                        .and_then(|blend| {
                            bound_textures.texture_id((blend.blend_ndx >> 2).max(0) as u32)
                        })
                        .and_then(|id| slots.get(&id))
                        .copied()
                        .unwrap_or(0) as u16
                },
                |slots| slots[tile_index],
            );
            let mut corners = [None; 4];
            for vertex in vertices {
                let corner_x = u32::from(vertex.position[0] > origin[0]);
                let corner_y = u32::from(vertex.position[2] > origin[1]);
                let corner = (corner_x | (corner_y << 1)) as usize;
                let (normal, uv, mut color) = *corners[corner].get_or_insert_with(|| {
                    let normal = height_map.map_or(Vec3::Y, |hm| {
                        hm.render_normal_at_sample(x as u32 + corner_x, y as u32 + corner_y)
                    });
                    let uv = height_map.zip(blend).map(|(hm, blend)| {
                        let fx = ((vertex.position[0] - origin[0]) / hm.scale).clamp(0.0, 1.0);
                        let fy = ((vertex.position[2] - origin[1]) / hm.scale).clamp(0.0, 1.0);
                        class_uv_for_tile(
                            hm, &self.source_tile_classes, x, y, blend.blend_ndx as i16, fx, fy,
                        )
                    });
                    let color = Self::terrain_static_diffuse_from_normal(
                        normal, &lighting.lights, lighting.ambient,
                    );
                    (normal.to_array(), uv, color)
                });
                color[3] = vertex.color[3];
                gpu_vertices.push(TerrainVertex {
                    position: vertex.position,
                    normal,
                    tex_coords: uv.unwrap_or(vertex.tex_coords),
                    blend_indices: [slot, 0, 0, 0],
                    blend_weights: [1.0, 0.0, 0.0, 0.0],
                    blend_tex_coords: vertex.tex_coords,
                    blend_texture_slot: u32::MAX,
                    meadow_edge: [0; 4],
                    surface_cover: blend.map_or([0; 4], |layer| {
                        let id = (layer.blend_ndx >> 2).max(0) as usize;
                        surface_channels(self.source_surfaces.get(id).copied().unwrap_or_default())
                            .map(|v| (255. * v) as u8)
                    }),
                    color,
                });
            }
        }
        gpu_vertices
    }

    fn extra_blend_key(&self) -> ExtraBlendUploadKey {
        ExtraBlendUploadKey {
            draw_origin: (self.draw_origin_x, self.draw_origin_y),
            draw_size: (self.draw_width, self.draw_height),
            texture_ids: self.active_chunk_texture_ids,
        }
    }

    /// Stage extra-blend overlay data and upload its draw geometry.
    /// C++ draws this geometry as a second 3-way blend pass.
    pub fn upload_extra_blend_overlay(&mut self) {
        self.extra_blend_upload_key = None;
        self.refresh_source_class_texture_ids();
        let mesh = self.build_extra_blend_draw_mesh();
        self.extra_blend_gpu_upload.tile_count = self.extra_blend_tile_positions.len();
        self.extra_blend_gpu_upload.positions.clone_from(&self.extra_blend_tile_positions);
        self.extra_blend_gpu_upload.vertex_count = mesh.vertex_count();
        self.extra_blend_gpu_upload.index_count = mesh.index_count();
        self.extra_blend_draw_mesh = mesh;
        self.extra_blend_vertex_count = self.extra_blend_draw_mesh.vertex_count() as u32;
        self.extra_blend_index_count = self.extra_blend_draw_mesh.index_count() as u32;
        self.extra_blend_batches.clear();

        if self.extra_blend_tile_positions.is_empty() || self.extra_blend_draw_mesh.is_empty() {
            self.extra_blend_vertex_buffer = None;
            self.extra_blend_index_buffer = None;
            self.extra_blend_upload_key = Some(self.extra_blend_key());
            return;
        }
        let Some(device) = self.device.clone() else {
            self.extra_blend_vertex_buffer = None;
            self.extra_blend_index_buffer = None;
            return;
        };
        let mut tile_slots = Vec::new();
        if let Some(queue) = self.queue.clone() {
            let class_ids = &self.source_class_texture_ids;
            let fallback = self.active_chunk_texture_ids.map_or(0, |ids| ids[0]);
            let mut ids = Vec::new();
            let mut groups: Vec<(usize, usize, Vec<TextureId>)> = Vec::new();
            let mut start = 0;
            for (tile, vertices) in self.extra_blend_draw_mesh.vertices.chunks_exact(6).enumerate() {
                let id = self.height_map.as_ref().and_then(|hm| {
                    let origin = extra_blend_tile_origin(vertices);
                    let (x, y) = height_map_cell_at_world(
                        hm, origin[0] + hm.scale * 0.5, origin[1] + hm.scale * 0.5,
                    );
                    let index = hm.get_extra_blend_tile_index(x, y);
                    let blend = hm.blended_tiles.get(index as usize)?;
                    let packed = (blend.blend_ndx >> 2).max(0) as u32;
                    let class = texture_class_index_from_ndx(packed, &self.source_tile_classes)?;
                    class_ids[class]
                }).unwrap_or(fallback);
                if !ids.contains(&id) && ids.len() == MAX_TEXTURES_PER_CHUNK {
                    groups.push((start, tile, std::mem::take(&mut ids)));
                    start = tile;
                }
                let slot = match ids.iter().position(|candidate| *candidate == id) {
                    Some(slot) => slot,
                    None => { ids.push(id); ids.len() - 1 }
                };
                tile_slots.push(slot as u16);
            }
            if !ids.is_empty() {
                groups.push((start, tile_slots.len(), ids));
            }
            for (start, end, ids) in groups {
                let mut packed = [ids[0]; MAX_TEXTURES_PER_CHUNK];
                let mut slots = HashMap::new();
                for (slot, id) in ids.into_iter().enumerate() {
                    packed[slot] = id;
                    slots.insert(id, slot);
                }
                match self.prepare_chunk_texture_binding(0, &packed, &slots, device.as_ref(), queue.as_ref()) {
                    Ok(binding) => self.extra_blend_batches.push(GpuTerrainBatch {
                        single_end: start as u32 * 6,
                        indices: (start as u32 * 6)..(end as u32 * 6),
                        bind_group: binding.bind_group,
                    }),
                    Err(error) => {
                        warn!("Failed to prepare extra terrain blend materials: {}", error);
                        self.extra_blend_batches.clear();
                        self.extra_blend_vertex_buffer = None;
                        self.extra_blend_index_buffer = None;
                        return;
                    }
                }
            }
        }
        let gpu_vertices = self.extra_blend_mesh_to_terrain_vertices(
            &self.extra_blend_draw_mesh,
            (!tile_slots.is_empty()).then_some(tile_slots.as_slice()),
        );
        Self::write_reusable_terrain_buffer(
            &device,
            self.queue.as_deref(),
            &mut self.extra_blend_vertex_buffer,
            "Terrain Extra Blend Vertices",
            cast_slice(&gpu_vertices),
            wgpu::BufferUsages::VERTEX,
        );
        Self::write_reusable_terrain_buffer(
            &device,
            self.queue.as_deref(),
            &mut self.extra_blend_index_buffer,
            "Terrain Extra Blend Indices",
            cast_slice(&self.extra_blend_draw_mesh.indices),
            wgpu::BufferUsages::INDEX,
        );
        self.extra_blend_upload_key = Some(self.extra_blend_key());
    }

    fn write_reusable_terrain_buffer(
        device: &wgpu::Device,
        queue: Option<&wgpu::Queue>,
        buffer: &mut Option<wgpu::Buffer>,
        label: &str,
        contents: &[u8],
        usage: wgpu::BufferUsages,
    ) {
        if let (Some(queue), Some(existing)) = (queue, buffer.as_ref()) {
            if existing.size() >= contents.len() as u64 {
                queue.write_buffer(existing, 0, contents);
                return;
            }
        }
        *buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents,
            usage: usage | wgpu::BufferUsages::COPY_DST,
        }));
    }

    /// Increment the shipped extra-blend draw counter when overlay tiles exist.
    /// Returns whether a draw was recorded.
    pub fn extra_blend_draw(&self) -> bool {
        if self.use_3way_terrain_blends == 0 {
            return false;
        }
        if self.extra_blend_tile_count() == 0
            && self.extra_blend_gpu_upload.is_empty()
            && self.extra_blend_draw_mesh.is_empty()
        {
            return false;
        }
        self.extra_blend_draw_count.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// Second extra-blend pass over the base terrain (alpha overlay, no Z write).
    pub fn record_extra_blend_pass(&self, pass: &mut RenderPass<'_>) {
        if !self.extra_blend_draw() {
            return;
        }
        let Some(vertex_buffer) = self.extra_blend_vertex_buffer.as_ref() else {
            return;
        };
        let Some(index_buffer) = self.extra_blend_index_buffer.as_ref() else {
            return;
        };
        if self.extra_blend_index_count == 0 {
            return;
        }
        let Some(pipeline) = self
            .extra_blend_pipeline
            .as_ref()
            .or(self.terrain_pipeline.as_ref())
        else {
            return;
        };

        pass.set_pipeline(pipeline);
        if let Some(camera_bg) = &self.terrain_camera_bind_group {
            pass.set_bind_group(0, camera_bg, &[]);
        }
        if let Some(memory) = self.ground_memory_binding() {
            pass.set_bind_group(2, memory, &[]);
        }
        pass.set_vertex_buffer(0, vertex_buffer.slice(..));
        pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        if self.extra_blend_batches.is_empty() {
            // The device-only test seam can supply an already-bound material.
            if let Some(binding) = self.chunk_texture_bindings.values().next() {
                pass.set_bind_group(1, &binding.bind_group, &[]);
                pass.draw_indexed(0..self.extra_blend_index_count, 0, 0..1);
            }
        } else {
            for batch in &self.extra_blend_batches {
                pass.set_bind_group(1, &batch.bind_group, &[]);
                pass.draw_indexed(batch.indices.clone(), 0, 0..1);
            }
        }
    }

    pub fn extra_blend_tile_positions(&self) -> &[u32] {
        &self.extra_blend_tile_positions
    }

    pub fn extra_blend_tile_count(&self) -> usize {
        self.extra_blend_tile_positions.len()
    }

    pub fn last_extra_blend_gpu_upload(&self) -> &ExtraBlendGpuUpload {
        &self.extra_blend_gpu_upload
    }

    pub fn last_extra_blend_draw_mesh(&self) -> &ExtraBlendDrawMesh {
        &self.extra_blend_draw_mesh
    }

    pub fn extra_blend_draw_count(&self) -> u32 {
        self.extra_blend_draw_count.load(Ordering::Relaxed)
    }

    /// C++ `HeightMapRenderObjClass::doTheDynamicLight` on Y-up wgpu verts.
    /// Map coords are C++ Z-up: `(x, y, z) = (wgpu.x, wgpu.z, wgpu.y)`.
    pub(crate) fn bake_terrain_vertex_dynamic_light(
        position_yup: [f32; 3],
        normal_yup: [f32; 3],
        static_rgba: [f32; 4],
        lights: &[DisplayDynamicLight],
    ) -> [f32; 4] {
        if lights.is_empty() {
            return static_rgba;
        }
        let xyz = [position_yup[0], position_yup[2], position_yup[1]];
        let nrm = [normal_yup[0], normal_yup[2], normal_yup[1]];
        let packed = rgba_f32_to_bgra_u32(static_rgba);
        bgra_u32_to_rgba_f32(do_the_dynamic_light(xyz, nrm, packed, lights))
    }

    /// C++ `drawScorches` → `updateScorches` when `m_scorchesInBuffer == 0`.
    pub(crate) fn scorches_need_gpu_rebuild(&self) -> bool {
        let in_buffer = self.scorches.scorches_in_buffer;
        let count = self.scorches.len();
        if count == 0 {
            return !self.scorch_meshes.is_empty();
        }
        in_buffer == 0 || in_buffer > count as i32 || self.scorch_meshes.is_empty()
    }

    pub(crate) fn scorch_overlay_texture_name() -> &'static str {
        Self::wanted_scorch_texture_name()
    }

    pub(crate) fn scorch_bind_group_ready(&self) -> bool {
        self.scorch_texture_bind_group.is_some()
    }

    pub(crate) fn last_scorch_texture_name(&self) -> &str {
        &self.scorch_texture_name
    }
}
