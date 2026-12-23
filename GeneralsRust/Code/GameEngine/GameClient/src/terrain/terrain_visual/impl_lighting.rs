// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

impl TerrainVisualImpl {
    /// One short-lived observation per direct water strike, in terrain coordinates.
    /// An empty frame clears the uniform, including on a visibility change.
    pub fn admit_water_bursts(&mut self, sources: impl IntoIterator<Item = (Vec3, f32)>) {
        self.water_bursts.fill([0.; 4]);
        for (slot, (point, seconds)) in self.water_bursts.iter_mut().zip(sources) {
            *slot = point.extend(1. + seconds).to_array();
        }
    }

    /// Bits 0 and 1 of the camera mode belong to the map's cloud and light maps.
    /// Additional surface animation follows the terrain clock and motion preference.
    pub fn set_surface_detail(&mut self, enabled: bool, reduce_motion: bool) {
        if self.surface_detail_enabled() != enabled {
            self.shroud_gpu.dirty = true;
            self.imprints.clear();
            self.scorches.scorches_in_buffer = 0;
        }
        self.surface_detail_flags = if !enabled { 0 } else if reduce_motion { 4 } else { 12 };
    }

    pub fn set_ultra_surfaces(&mut self, ultra: bool) {
        if ultra && self.surface_detail_enabled() {
            self.surface_detail_flags |= 32;
        } else {
            self.surface_detail_flags &= !32;
        }
    }

    /// Painted ground, grass and water. Shares the camera mode with the map's
    /// cloud (1), light (2), night (16) and rain (64) bits.
    pub fn set_painted_surfaces(&mut self, painted: bool) {
        if painted && self.surface_detail_enabled() {
            self.surface_detail_flags |= 128;
        } else {
            self.surface_detail_flags &= !128;
        }
    }

    pub fn painted_surfaces(&self) -> bool {
        self.surface_detail_flags & 128 != 0
    }

    /// Direction toward the sun, animation seconds and the lowest ground.
    /// Reduced motion holds the clock still.
    pub fn sky_state(&self) -> (Vec3, f32, f32) {
        let time = if self.surface_detail_flags & 8 != 0 {
            self.time
        } else {
            0.
        };
        let floor = self.height_map.as_ref().map_or(0., |map| map.min_height);
        (-self.sun_direction, time, floor)
    }

    pub fn ultra_surfaces(&self) -> bool {
        self.surface_detail_flags & 32 != 0
    }

    pub fn surface_detail_enabled(&self) -> bool {
        self.surface_detail_flags != 0
    }

    /// Enhanced render-side buoyancy for a FloatUpdate hull at `position`
    /// with Y-up `heading`. `None` in Classic, which keeps the authored sway.
    /// Uses the water shader's clock: frozen when motion is reduced.
    pub fn float_pose(
        &self,
        position: Vec3,
        heading: f32,
        radius: f32,
        stir: f32,
    ) -> Option<crate::terrain::water_buoyancy::FloatPose> {
        use crate::terrain::water_buoyancy::{afloat_weight, float_pose, HullSpan};
        if !self.surface_detail_enabled() || !position.is_finite() {
            return None;
        }
        let time = if self.surface_detail_flags & 8 != 0 { self.time } else { 0.0 };
        let column = self
            .height_map
            .as_ref()
            .map_or(f32::INFINITY, |hm| position.y - hm.get_height_at(position.x, position.z));
        let weight = if column.is_infinite() { 1.0 } else { afloat_weight(column) };
        let pose = float_pose(
            glam::Vec2::new(position.x, position.z),
            heading,
            HullSpan::from_radius(radius),
            time,
            stir,
        );
        Some(pose.scaled(weight))
    }

    /// Enhanced pose of a wreck taking on water: the swell pose fades while
    /// the hull lists toward bow or stern and settles below the surface,
    /// no deeper than the bed. `None` in Classic.
    pub fn sinking_float_pose(
        &self,
        position: Vec3,
        heading: f32,
        radius: f32,
        stir: f32,
        fraction: f32,
        bow_first: bool,
    ) -> Option<crate::terrain::water_buoyancy::FloatPose> {
        use crate::terrain::water_buoyancy::{sinking_pose, HullSpan};
        let swell = self.float_pose(position, heading, radius, stir)?;
        let column = self
            .height_map
            .as_ref()
            .map_or(f32::INFINITY, |hm| position.y - hm.get_height_at(position.x, position.z));
        let column = if column.is_infinite() { 64.0 } else { column };
        Some(sinking_pose(swell, HullSpan::from_radius(radius), fraction, column, bow_first))
    }

    /// Air escaping from up to eight sinking hulls, nearest first: per hull
    /// `[x, waterline, z, radius]` then `[flood seconds, release, seed, 0]`.
    /// The water shader draws bubbles and widening rings. Classic clears it.
    pub fn admit_sink_rings(&mut self, sources: impl IntoIterator<Item = [[f32; 4]; 2]>) {
        self.sink_rings.fill([0.; 4]);
        if !self.surface_detail_enabled() {
            return;
        }
        let live = sources
            .into_iter()
            .filter(|[site, phase]| site[3] > 0. && phase[1] > 0. && site.iter().chain(phase).all(|v| v.is_finite()));
        for (slot, [site, phase]) in self.sink_rings.chunks_exact_mut(2).zip(live) {
            slot[0] = site;
            slot[1] = phase;
        }
    }

    pub fn sink_ring_uniforms(&self) -> [[f32; 4]; 16] {
        if self.surface_detail_enabled() { self.sink_rings } else { [[0.; 4]; 16] }
    }

    pub fn night_surface_detail(&self) -> bool {
        self.surface_detail_enabled()
            && self.water_rules.time_of_day == game_engine::common::global_data::TimeOfDay::Night as u8
    }

    fn terrain_detail_mode(&self) -> f32 {
        f32::from(self.surface_detail_flags) + if self.night_surface_detail() { 16.0 } else { 0.0 }
    }

    /// Resolve once for both the rock material and the water shader. Dry
    /// props must not evict a submerged cluster from the eight visible slots.
    pub fn admit_coastal_rocks(&mut self, sources: impl IntoIterator<Item = [f32; 4]>) {
        self.coastal_rocks.fill([0.; 4]);
        if !self.surface_detail_enabled() || self.overlay.water_areas.is_empty() {
            return;
        }
        let areas = &self.overlay.water_areas;
        let polygons = &self.overlay.shoreline_water_areas;
        let wet = sources.into_iter().filter_map(|rock @ [x, y, z, radius]| {
            if radius <= 0. || !rock.iter().all(|v| v.is_finite()) {
                return None;
            }
            let point = glam::IVec3::new(x.round() as i32, z.round() as i32, 0);
            let level = areas.iter().zip(polygons)
                .filter(|(area, polygon)| !area.is_river && polygon.point_in_trigger_int(&point))
                .filter_map(|(area, _)| area.points.first().map(|p| p[1]))
                .reduce(f32::max)?;
            // Reject buried and high dry props before assigning a slot.
            let depth = level - y;
            (depth > -4. && depth < 23.).then_some([x, level, z, radius])
        });
        for (slot, waterline) in self.coastal_rocks.iter_mut().zip(wet) {
            *slot = waterline;
        }
    }

    pub fn reef_waterlines(&self) -> [[f32; 4]; 8] {
        if self.surface_detail_enabled() { self.coastal_rocks } else { [[0.; 4]; 8] }
    }

    fn surface_pulses(&self, eye: Vec3) -> SurfacePulses {
        if self.surface_detail_enabled() {
            SurfacePulses::collect(self.dynamic_lights.iter(), [eye.x, eye.z, eye.y])
        } else {
            SurfacePulses::default()
        }
    }

    /// Admit the driving client's current lights at the presentation boundary.
    pub fn admit_dynamic_lights(&mut self, lights: &[DisplayDynamicLight]) {
        if !super::chunk::same_terrain_lights(&self.dynamic_lights, lights) {
            self.dynamic_lights = Arc::from(lights);
            self.dynamic_light_revision = self.dynamic_light_revision.wrapping_add(1);
            // HeightMap.cpp's third blend layer reads getStaticDiffuse.
            // Light pulses only dirty the base terrain and the lit overlays.
        } else if self.dynamic_lights.iter().zip(lights).any(|(a, b)| {
            a.decay_frames != b.decay_frames || a.cur_decay_frames != b.cur_decay_frames
        }) {
            // Water consumes the pulse clock even while illumination is constant.
            // Keep the mesh lighting revision stable for clock-only changes.
            Arc::make_mut(&mut self.dynamic_lights).clone_from_slice(lights);
        }
    }

    /// Admit the active C++ terrain lights for this visual's world. Existing
    /// baked vertices must be regenerated when their source lighting changes.
    pub fn admit_static_lighting(&mut self, lighting: super::chunk::TerrainStaticLighting) -> bool {
        let first_admission = !std::mem::replace(&mut self.has_admitted_static_lighting, true);
        let changed = self.chunk_manager.admit_static_lighting(lighting);
        if changed || first_admission {
            self.overlay.overlays_dirty |=
                self.water_grid_enabled || !self.overlay.water_areas.is_empty();
            self.overlay.water_grid_dirty |= self.water_grid_enabled;
        }
        if !changed {
            return false;
        }
        self.static_lighting_changed();
        self.overlay_gpu_meshes_dirty = true;
        if self.height_map.is_some() {
            self.upload_extra_blend_overlay();
        }
        true
    }

    pub fn oversize_terrain(&mut self, amount: i32) {
        let Some((map_width, map_height)) = self.map_sample_dimensions() else {
            return;
        };
        if map_width <= 0 || map_height <= 0 {
            return;
        }

        let mut width = NORMAL_DRAW_WIDTH;
        let mut height = NORMAL_DRAW_HEIGHT;

        if (1..=MAX_OVERSIZE_TILES).contains(&amount) {
            width += OVERSIZE_TILES_STEP * amount;
            height += OVERSIZE_TILES_STEP * amount;
            width = width.min(map_width).max(1);
            height = height.min(map_height).max(1);
        }

        let dx = width - self.draw_width;
        let dy = height - self.draw_height;

        self.draw_width = width;
        self.draw_height = height;

        let origin_dx = dx / 2;
        let origin_dy = dy / 2;

        self.draw_origin_x -= origin_dx;
        self.draw_origin_y -= origin_dy;

        if self.draw_origin_x < 0 {
            self.draw_origin_x = 0;
        }
        if self.draw_origin_y < 0 {
            self.draw_origin_y = 0;
        }

        // Keep draw area state consistent with map bounds.
        if self.draw_width > map_width {
            self.draw_width = map_width;
        }
        if self.draw_height > map_height {
            self.draw_height = map_height;
        }

        self.oversize_amount = amount;

        // Full rebuild behavior.
        self.chunk_meshes.clear();
        self.terrain_material_bind_groups.clear();
        self.road_meshes.clear();
        self.scorch_meshes.clear();
        self.overlay_gpu_meshes_dirty = true;

        self.stats.rendered_chunks = 0;
        self.stats.triangles_rendered = 0;
        self.stats.update_time_ms = 0.0;
    }

    pub fn set_lighting(
        &mut self,
        sun_dir: Option<[f32; 3]>,
        sun_color: Option<[f32; 3]>,
        ambient: Option<[f32; 3]>,
        fog_color: Option<[f32; 3]>,
        fog_range: Option<(f32, f32)>,
    ) {
        if let Some(d) = sun_dir {
            self.sun_direction = Vec3::from_array(d);
        }
        if let Some(c) = sun_color {
            self.sun_color = c;
        }
        if let Some(a) = ambient {
            self.ambient_color = a;
        }
        if let Some(f) = fog_color {
            self.fog_color = f;
        }
        if let Some((start, end)) = fog_range {
            self.fog_start = start;
            self.fog_end = end.max(start + 1.0);
        }
    }

    #[cfg(test)]
    pub(crate) fn fog_range_span(&self) -> (f32, f32) {
        (self.fog_start, self.fog_end)
    }

    /// C++ `doTheLight` vertex bake (`BaseHeightMap.cpp:491-566`): ambient
    /// comes from light 0 only; every global light then adds
    /// `clamp(N·L, 0, 1) * diffuse`. `lights` holds (Y-up-converted light
    /// position, diffuse) pairs admitted by the receiving terrain owner.
    pub(crate) fn terrain_static_diffuse_from_normal(
        normal: Vec3,
        lights: &[(Vec3, [f32; 3])],
        ambient_color: [f32; 3],
    ) -> [f32; 4] {
        let normal = if normal.length_squared() > 1.0e-8 && normal.is_finite() {
            normal.normalize()
        } else {
            Vec3::Y
        };
        let mut red = ambient_color[0];
        let mut green = ambient_color[1];
        let mut blue = ambient_color[2];
        for (light_pos, sun_color) in lights {
            let light_ray = if light_pos.length_squared() > 1.0e-8 && light_pos.is_finite() {
                (-*light_pos).normalize()
            } else {
                Vec3::Y
            };
            let intensity = normal.dot(light_ray).max(0.0);
            red += sun_color[0] * intensity;
            green += sun_color[1] * intensity;
            blue += sun_color[2] * intensity;
        }
        [
            red.clamp(0.0, 1.0),
            green.clamp(0.0, 1.0),
            blue.clamp(0.0, 1.0),
            1.0,
        ]
    }

    /// Immutable definitions admitted by the driving application before map loading.
    /// An explicitly empty catalog is authoritative and never triggers fallback IO.
    pub fn admit_terrain_definitions(&mut self, catalog: Arc<ini_terrain::TerrainTypes>) {
        self.terrain_definitions = TerrainDefinitionOwner::Admitted(catalog);
        self.loaded_terrain_sources.clear();
    }

    fn ensure_terrain_definitions(&mut self, reference: Option<&Path>) -> TerrainResult<()> {
        if matches!(
            self.terrain_definitions,
            TerrainDefinitionOwner::Admitted(_)
        ) {
            return Ok(());
        }
        let reference = reference.or_else(|| {
            if self.filename.is_empty() {
                None
            } else {
                Some(Path::new(&self.filename))
            }
        });
        // Compatibility-only standalone discovery. Native map admission supplies
        // one explicit catalog and never reparses map-directory Terrain.ini.
        //
        // C++ loads Terrain.ini from the game FS (INIZH.big). Some extracted_big_files
        // trees contain binary/misnamed "Terrain.ini" placeholders — those must not
        // shadow the archive. Keep only UTF-8 sources that actually define Terrain.
        let candidate_loose = Self::collect_terrain_ini_sources(reference);
        let mut sources: Vec<(String, Vec<u8>)> = Vec::new();
        let mut valid_loose_paths: Vec<PathBuf> = Vec::new();
        for path in &candidate_loose {
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            if !Self::looks_like_terrain_ini_bytes(&bytes) {
                warn!(
                    "Ignoring non-terrain loose INI '{}' (corrupt extract or wrong file)",
                    path.display()
                );
                continue;
            }
            valid_loose_paths.push(path.clone());
            sources.push((path.to_string_lossy().into_owned(), bytes));
        }
        let loose_names: HashSet<String> = sources.iter().map(|(name, _)| name.clone()).collect();
        let archive_count =
            Self::append_archive_terrain_ini_sources(&valid_loose_paths, &mut sources);
        if sources.is_empty() {
            return Ok(());
        }
        let source_paths: Vec<PathBuf> = sources
            .iter()
            .map(|(name, _)| PathBuf::from(name))
            .collect();
        if source_paths == self.loaded_terrain_sources {
            return Ok(());
        }
        let parse = |sources: &[(String, Vec<u8>)]| {
            let borrowed: Vec<(&str, &[u8])> = sources
                .iter()
                .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
                .collect();
            ini_terrain::read_terrain_definition_sources(&borrowed)
        };
        // Map-directory Terrain.ini is an intentional override. If it fails to
        // parse, keep the prior catalog (C++ does not silently drop a bad map
        // override and keep the install default). Global extracted_big_files
        // placeholders are different — ignore those and retry archive-only.
        //
        // Compare via canonicalize: macOS temp paths flip between /var and
        // /private/var, so literal Path::starts_with misses map-dir overrides.
        let map_dir = reference
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .and_then(|dir| std::fs::canonicalize(&dir).ok());
        let map_override_present = map_dir.as_ref().is_some_and(|map_dir| {
            valid_loose_paths.iter().any(|path| {
                std::fs::canonicalize(path)
                    .ok()
                    .and_then(|canon| canon.parent().map(|parent| parent == map_dir.as_path()))
                    .unwrap_or(false)
            })
        });
        let catalog = match parse(&sources) {
            Ok(catalog) => catalog,
            Err(error)
                if archive_count > 0 && !loose_names.is_empty() && !map_override_present =>
            {
                warn!(
                    "Terrain mixed loose+archive parse failed ({error}); retrying archive only"
                );
                let archive_only: Vec<(String, Vec<u8>)> = sources
                    .iter()
                    .filter(|(name, _)| !loose_names.contains(name))
                    .cloned()
                    .collect();
                parse(&archive_only).map_err(TerrainError::from)?
            }
            Err(error) => return Err(error.into()),
        };
        // Failed parsing never replaces this visual's prior immutable catalog.
        self.terrain_definitions = TerrainDefinitionOwner::Standalone(Arc::new(catalog));
        self.loaded_terrain_sources = source_paths;

        let using_fallback_defaults = !self.texture_rules.is_empty()
            && self.texture_rules.iter().all(|rule| {
                self.texture_system
                    .get_texture(rule.texture_id)
                    .map(|texture| texture.diffuse_path.starts_with("Data/Terrain/"))
                    .unwrap_or(false)
            });

        if using_fallback_defaults {
            self.texture_rules.clear();
            self.source_class_texture_revision = None;
            self.stable_texture_ids_cache = None;
            self.terrain_material_bind_groups.clear();
            self.chunk_meshes.clear();
            self.road_meshes.clear();
            self.scorch_meshes.clear();
            self.overlay_gpu_meshes_dirty = true;

            self.active_chunk_texture_ids = None;
            self.ensure_default_textures();
        }

        Ok(())
    }

    fn collect_terrain_ini_sources(reference: Option<&Path>) -> Vec<PathBuf> {
        let mut sources = Vec::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();

        let base_relatives = [
            "Data/INI/Default/Terrain.ini",
            "Data/INI/Default/Terrain.INI",
            "Data/INI/Terrain.ini",
            "Data/INI/Terrain.INI",
        ];

        if let Some(reference_path) = reference {
            Self::collect_from_ancestors(reference_path, &base_relatives, &mut sources, &mut seen);
        }

        if let Ok(cwd) = std::env::current_dir() {
            Self::collect_from_root(&cwd, &base_relatives, &mut sources, &mut seen);
            for ancestor in cwd.ancestors() {
                Self::collect_from_root(ancestor, &base_relatives, &mut sources, &mut seen);
            }
        }

        let fallback_paths = [
            "windows_game/Command & Conquer Generals Zero Hour/Data/INI/Default/Terrain.ini",
            "windows_game/Command & Conquer Generals Zero Hour/Data/INI/Terrain.ini",
            "windows_game/Command & Conquer Generals/Data/INI/Default/Terrain.ini",
            "windows_game/Command & Conquer Generals/Data/INI/Terrain.ini",
            "../windows_game/Command & Conquer Generals Zero Hour/Data/INI/Default/Terrain.ini",
            "../windows_game/Command & Conquer Generals Zero Hour/Data/INI/Terrain.ini",
            "../windows_game/Command & Conquer Generals/Data/INI/Default/Terrain.ini",
            "../windows_game/Command & Conquer Generals/Data/INI/Terrain.ini",
        ];

        for fallback in fallback_paths {
            Self::push_if_exists(&mut sources, &mut seen, PathBuf::from(fallback));
        }

        if let Some(reference_path) = reference {
            if let Some(map_dir) = reference_path.parent() {
                Self::collect_map_specific_sources(map_dir, &mut sources, &mut seen);
            }
        }

        sources
    }

    /// Standalone compatibility: loose files win for each source; missing
    /// default/override sources are read as owned game-FS bytes, never tempfiles.
    fn append_archive_terrain_ini_sources(
        loose: &[PathBuf],
        sources: &mut Vec<(String, Vec<u8>)>,
    ) -> usize {
        let has_loose = |relative: &str| loose.iter().any(|path| path.ends_with(relative));
        let mut count = 0;
        for (path, first) in [
            ("Data/INI/Default/Terrain.ini", true),
            ("Data/INI/Terrain.ini", false),
        ] {
            if has_loose(path) {
                continue;
            }
            if let Some(bytes) = crate::asset_file_system::read_game_fs_bytes(path) {
                let source = (path.to_string(), bytes);
                if first {
                    sources.insert(0, source);
                } else {
                    sources.push(source);
                }
                count += 1;
            }
        }
        count
    }

    fn collect_from_ancestors(
        reference: &Path,
        relatives: &[&str],
        sources: &mut Vec<PathBuf>,
        seen: &mut HashSet<PathBuf>,
    ) {
        let mut dirs = Vec::new();

        if reference.is_dir() {
            dirs.push(reference.to_path_buf());
        } else if let Some(parent) = reference.parent() {
            dirs.push(parent.to_path_buf());
        }

        let mut current = reference.parent();
        while let Some(dir) = current {
            dirs.push(dir.to_path_buf());
            current = dir.parent();
        }

        for dir in dirs {
            Self::collect_from_root(&dir, relatives, sources, seen);
        }
    }

    fn collect_from_root(
        root: &Path,
        relatives: &[&str],
        sources: &mut Vec<PathBuf>,
        seen: &mut HashSet<PathBuf>,
    ) {
        for rel in relatives {
            Self::push_if_exists(sources, seen, root.join(rel));
            Self::push_if_exists(sources, seen, root.join("INIZH").join(rel));
        }
    }

    fn collect_map_specific_sources(
        map_dir: &Path,
        sources: &mut Vec<PathBuf>,
        seen: &mut HashSet<PathBuf>,
    ) {
        let candidates = [
            "Terrain.ini",
            "terrain.ini",
            "Terrain.INI",
            "Data/INI/Terrain.ini",
            "Data/INI/Terrain.INI",
        ];

        for candidate in &candidates {
            Self::push_if_exists(sources, seen, map_dir.join(candidate));
        }
    }

    /// Extracted BIG dumps sometimes leave binary or wrong-file "Terrain.ini".
    /// C++ never sees those; require UTF-8 text with at least one Terrain block.
    fn looks_like_terrain_ini_bytes(bytes: &[u8]) -> bool {
        let Ok(text) = std::str::from_utf8(bytes) else {
            return false;
        };
        text.lines().any(|line| {
            let trimmed = line.split(';').next().unwrap_or("").trim();
            trimmed.len() >= 7
                && trimmed[..7].eq_ignore_ascii_case("terrain")
                && trimmed
                    .chars()
                    .nth(7)
                    .map(|ch| ch.is_whitespace())
                    .unwrap_or(false)
        })
    }

    fn push_if_exists(sources: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, candidate: PathBuf) {
        if !candidate.exists() {
            return;
        }

        let canonical = candidate
            .canonicalize()
            .unwrap_or_else(|_| candidate.clone());

        if seen.insert(canonical.clone()) {
            sources.push(canonical);
        }
    }

    fn ensure_default_textures(&mut self) {
        if !self.texture_rules.is_empty() {
            return;
        }

        let mut defaults = Vec::new();

        {
            let guard = self.terrain_definitions.catalog();
            let desired_surfaces = [
                TerrainSurface::Grass,
                TerrainSurface::Rock,
                TerrainSurface::Snow,
                TerrainSurface::Sand,
            ];
            let mut used_textures = HashSet::new();

            for surface in desired_surfaces {
                let terrains = guard.get_terrains_by_surface(&surface);
                for terrain in terrains {
                    let texture = terrain.texture_name.as_str().trim();
                    if texture.is_empty() {
                        continue;
                    }
                    let Some(normalized_texture) = Self::normalize_terrain_texture_path(texture)
                    else {
                        continue;
                    };

                    let texture_key = normalized_texture.to_ascii_lowercase();
                    if !used_textures.insert(texture_key) {
                        continue;
                    }

                    if !TerrainTextures::is_available_terrain_texture_path(&normalized_texture) {
                        continue;
                    }

                    let texture_id = self.texture_system.register_texture(TerrainTexture::new(
                        0,
                        terrain.name.as_str().to_string(),
                        normalized_texture,
                    ));
                    defaults.push(texture_id);
                    break;
                }
            }
        }

        // If no INI terrain types resolve, leave rules empty (mirror C++ missing-terrain behavior).

        // Startup parity/perf: decode default terrain textures before first menu frame so
        // terrain does not appear to stream tile-by-tile after shell-map load.
        for texture_id in &defaults {
            if let Err(err) = self.texture_system.load_texture(*texture_id) {
                warn!(
                    "Failed to preload startup terrain texture {}: {}",
                    texture_id, err
                );
            }
        }

        self.build_rules_from_textures(&defaults);
    }

    fn build_rules_from_textures(&mut self, texture_ids: &[TextureId]) {
        let mut rules = Vec::new();

        for &texture_id in texture_ids {
            if rules
                .iter()
                .any(|rule: &TextureRule| rule.texture_id == texture_id)
            {
                continue;
            }

            if let Some(texture) = self.texture_system.get_texture(texture_id) {
                if let Some(terrain_type) = self.find_terrain_type_for_texture(texture) {
                    rules.push(Self::rule_from_terrain_type(texture_id, &terrain_type));
                } else {
                    rules.push(Self::derive_rule_for_texture(texture_id, &texture.name));
                }
            }
        }

        if rules.is_empty() {
            return;
        }

        rules.sort_by_key(|rule| rule.priority);
        if rules.len() > 4 {
            rules.truncate(4);
        }

        self.texture_rules = rules;
        self.source_class_texture_revision = None;
        self.stable_texture_ids_cache = None;
        self.extra_blend_upload_key = None;
        self.terrain_material_bind_groups.clear();
        self.chunk_meshes.clear();
        self.road_meshes.clear();
        self.scorch_meshes.clear();
        self.overlay_gpu_meshes_dirty = true;

        self.active_chunk_texture_ids = None;
    }

    fn derive_rule_for_texture(texture_id: TextureId, name: &str) -> TextureRule {
        Self::base_rule_for(texture_id, None, name)
    }

    fn base_rule_for(
        texture_id: TextureId,
        surface: Option<&TerrainSurface>,
        name: &str,
    ) -> TextureRule {
        let profile = if let Some(surface) = surface {
            match surface {
                TerrainSurface::Sand => (-500.0, 120.0, 0.0, 0.55, 5),
                TerrainSurface::Rock | TerrainSurface::Metal => {
                    (-500.0, 500.0, 0.6, std::f32::consts::FRAC_PI_2, 25)
                }
                TerrainSurface::Snow => (150.0, 500.0, 0.0, std::f32::consts::FRAC_PI_2, 30),
                TerrainSurface::Water => (-50.0, 20.0, 0.0, 0.4, 2),
                TerrainSurface::Dirt | TerrainSurface::Pavement | TerrainSurface::Concrete => {
                    (-500.0, 220.0, 0.0, 0.75, 12)
                }
                TerrainSurface::Wood => (-500.0, 220.0, 0.0, 0.7, 12),
                TerrainSurface::Grass => (-500.0, 200.0, 0.0, 0.7, 10),
                TerrainSurface::Custom(_) => Self::heuristic_profile(name),
            }
        } else {
            Self::heuristic_profile(name)
        };

        let (preferred_gradient, gradient_tolerance) = Self::gradient_profile(surface, name);

        TextureRule {
            texture_id,
            height_min: profile.0,
            height_max: profile.1,
            slope_min: profile.2,
            slope_max: profile.3,
            priority: profile.4,
            preferred_gradient,
            gradient_tolerance,
        }
    }

    fn heuristic_profile(name: &str) -> (f32, f32, f32, f32, u8) {
        let lower = name.to_lowercase();
        if lower.contains("sand") || lower.contains("desert") {
            (-500.0, 120.0, 0.0, 0.55, 5)
        } else if lower.contains("cliff") || lower.contains("rock") {
            (-500.0, 500.0, 0.6, std::f32::consts::FRAC_PI_2, 20)
        } else if lower.contains("snow") || lower.contains("ice") {
            (150.0, 500.0, 0.0, std::f32::consts::FRAC_PI_2, 30)
        } else if lower.contains("water") || lower.contains("sea") {
            (-50.0, 20.0, 0.0, 0.4, 2)
        } else if lower.contains("mud") || lower.contains("dirt") {
            (-500.0, 180.0, 0.0, 0.75, 15)
        } else {
            (-500.0, 200.0, 0.0, 0.7, 10)
        }
    }

    fn gradient_profile(surface: Option<&TerrainSurface>, name: &str) -> (f32, f32) {
        let from_surface = surface.and_then(|surface| match surface {
            TerrainSurface::Sand => Some((0.15, 0.3)),
            TerrainSurface::Rock | TerrainSurface::Metal => Some((0.8, 0.25)),
            TerrainSurface::Snow => Some((0.35, 0.35)),
            TerrainSurface::Water => Some((0.05, 0.2)),
            TerrainSurface::Dirt => Some((0.2, 0.35)),
            TerrainSurface::Pavement | TerrainSurface::Concrete | TerrainSurface::Wood => {
                Some((0.1, 0.3))
            }
            TerrainSurface::Grass => Some((0.18, 0.35)),
            TerrainSurface::Custom(_) => None,
        });

        if let Some(profile) = from_surface {
            return profile;
        }

        let lower = name.to_lowercase();
        if lower.contains("cliff") || lower.contains("rock") || lower.contains("ridge") {
            (0.8, 0.25)
        } else if lower.contains("sand") || lower.contains("dune") {
            (0.12, 0.3)
        } else if lower.contains("snow") || lower.contains("ice") {
            (0.35, 0.35)
        } else if lower.contains("water") || lower.contains("sea") || lower.contains("river") {
            (0.05, 0.2)
        } else if lower.contains("mud") || lower.contains("dirt") || lower.contains("soil") {
            (0.2, 0.35)
        } else if lower.contains("asphalt") || lower.contains("road") || lower.contains("pave") {
            (0.1, 0.3)
        } else {
            (-1.0, 0.4)
        }
    }

    fn find_terrain_type_for_texture(&self, texture: &TerrainTexture) -> Option<TerrainType> {
        let guard = self.terrain_definitions.catalog();

        let mut candidates: Vec<AsciiString> = Vec::new();
        if !texture.name.is_empty() {
            candidates.push(AsciiString::from(texture.name.as_str()));
        }

        if let Some(file_name) = Path::new(&texture.diffuse_path)
            .file_name()
            .and_then(|n| n.to_str())
        {
            candidates.push(AsciiString::from(file_name));
            if let Some(stem) = Path::new(file_name).file_stem().and_then(|n| n.to_str()) {
                candidates.push(AsciiString::from(stem));
            }
        }

        for candidate in &candidates {
            if let Some(terrain) = guard.find_terrain(candidate) {
                return Some(terrain.clone());
            }
        }

        if let Some(file_name) = Path::new(&texture.diffuse_path)
            .file_name()
            .and_then(|n| n.to_str())
        {
            let file_lower = file_name.to_ascii_lowercase();
            for terrain_name in guard.get_terrain_names() {
                let key = AsciiString::from(terrain_name.as_str());
                if let Some(terrain) = guard.find_terrain(&key) {
                    let texture_path = terrain.texture_name.as_str();
                    if !texture_path.is_empty() {
                        let terrain_file = Path::new(texture_path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(texture_path)
                            .to_ascii_lowercase();
                        if terrain_file == file_lower {
                            return Some(terrain.clone());
                        }
                    }
                }
            }
        }

        None
    }

    fn rule_from_terrain_type(texture_id: TextureId, terrain: &TerrainType) -> TextureRule {
        let mut rule = Self::base_rule_for(
            texture_id,
            Some(&terrain.surface_type),
            terrain.name.as_str(),
        );

        if let Some(value) =
            Self::parse_f32_property(&terrain.properties, &["HeightMin", "MinHeight"])
        {
            rule.height_min = value;
        }
        if let Some(value) =
            Self::parse_f32_property(&terrain.properties, &["HeightMax", "MaxHeight"])
        {
            rule.height_max = value;
        }
        if let Some(value) = Self::parse_f32_property(
            &terrain.properties,
            &["SlopeMin", "MinSlope", "SlopeMinDegrees"],
        ) {
            rule.slope_min = Self::normalize_slope(value);
        }
        if let Some(value) = Self::parse_f32_property(
            &terrain.properties,
            &["SlopeMax", "MaxSlope", "SlopeMaxDegrees"],
        ) {
            rule.slope_max = Self::normalize_slope(value);
        }
        if let Some(value) = Self::parse_f32_property(
            &terrain.properties,
            &["PreferredGradient", "GradientPreference"],
        ) {
            rule.preferred_gradient = value.clamp(-1.0, 1.0);
        }
        if let Some(value) =
            Self::parse_f32_property(&terrain.properties, &["GradientTolerance", "GradientRange"])
        {
            rule.gradient_tolerance = value.abs().max(0.05);
        }
        if let Some(priority) =
            Self::parse_u8_property(&terrain.properties, &["Priority", "PriorityWeight"])
        {
            rule.priority = priority;
        }

        rule
    }

    fn parse_f32_property(map: &HashMap<String, String>, keys: &[&str]) -> Option<f32> {
        for key in keys {
            if let Some(value) = map.get(*key) {
                if let Ok(parsed) = value.parse::<f32>() {
                    return Some(parsed);
                }
            }
        }
        None
    }

    fn parse_u8_property(map: &HashMap<String, String>, keys: &[&str]) -> Option<u8> {
        for key in keys {
            if let Some(value) = map.get(*key) {
                if let Ok(parsed) = value.parse::<i32>() {
                    return Some(parsed.clamp(0, 255) as u8);
                }
            }
        }
        None
    }

    fn normalize_slope(value: f32) -> f32 {
        if value > std::f32::consts::PI {
            value.to_radians()
        } else {
            value
        }
    }

    fn normalize_terrain_texture_path(path: &str) -> Option<String> {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return None;
        }

        let normalized = trimmed
            .replace('\\', "/")
            .chars()
            .filter(|c| *c != ' ')
            .collect::<String>();
        if normalized.contains('/') {
            Some(normalized)
        } else {
            Some(format!("{TERRAIN_TGA_DIR_PATH}{normalized}"))
        }
    }

    fn prepare_chunk_texture_binding(
        &mut self,
        chunk_id: ChunkId,
        texture_ids: &[TextureId; MAX_TEXTURES_PER_CHUNK],
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> TerrainResult<BindGroup> {
        let started = crate::ClientInstant::now();
        let layout = self.terrain_texture_bind_group_layout.clone().ok_or_else(|| {
            TerrainError::GPUError("terrain texture layout is not initialized".into())
        })?;

        let sampler_mode = TerrainSamplerMode::current();
        let sampler_changed = self.terrain_sampler_mode != Some(sampler_mode);
        if self.terrain_sampler.is_none() || sampler_changed {
            self.terrain_sampler = Some(device.create_sampler(&sampler_mode.to_descriptor()));
            self.terrain_sampler_mode = Some(sampler_mode);
            if sampler_changed {
                self.terrain_material_bind_groups.clear();
            }
        }

        let sampler = self
            .terrain_sampler
            .as_ref()
            .expect("terrain sampler should be initialised");

        let mut final_ids = [0; MAX_TEXTURES_PER_CHUNK];
        let fallback_texture_id = self.texture_system.first_texture_id();

        for idx in 0..MAX_TEXTURES_PER_CHUNK {
            let mut texture_id = texture_ids[idx];
            if texture_id == 0 || self.texture_system.get_texture(texture_id).is_none() {
                texture_id = fallback_texture_id.unwrap_or(0);
            }
            final_ids[idx] = texture_id;
        }

        if let Some(bind_group) = self.terrain_material_bind_groups.get(&final_ids) {
            return Ok(bind_group.clone());
        }

        // One resident texture per id. A single-material batch aliases the
        // same view at every slot so the general evaluator remains exact.
        let mut diffuse_views = Vec::with_capacity(MAX_TEXTURES_PER_CHUNK);
        for (slot, &id) in final_ids.iter().enumerate() {
            if let Some(previous) = final_ids[..slot].iter().position(|&other| other == id) {
                diffuse_views.push(Arc::clone(&diffuse_views[previous]));
                continue;
            }
            if id != 0 && let Err(err) = self.texture_system.load_texture(id) {
                warn!("Failed to load terrain texture {}: {}", id, err);
            }
            diffuse_views.push(self.texture_system.acquire_texture_view(
                id, TextureKind::Diffuse, device, queue,
                DEFAULT_TERRAIN_COLORS[slot % DEFAULT_TERRAIN_COLORS.len()],
            )?);
        }

        let mut entries: Vec<wgpu::BindGroupEntry> = Vec::with_capacity(MAX_TEXTURES_PER_CHUNK + 1);

        for binding in 0..MAX_TEXTURES_PER_CHUNK {
            entries.push(wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: wgpu::BindingResource::TextureView(diffuse_views[binding].as_ref()),
            });
        }
        entries.push(wgpu::BindGroupEntry {
            binding: MAX_TEXTURES_PER_CHUNK as u32,
            resource: wgpu::BindingResource::Sampler(sampler),
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!("Terrain Chunk {} Texture Bind Group", chunk_id)),
            layout: layout.as_ref(),
            entries: &entries,
        });
        self.terrain_material_bind_groups.insert(final_ids, bind_group.clone());

        let elapsed = started.elapsed();
        if elapsed >= std::time::Duration::from_millis(50) {
            let texture_paths: Vec<String> = final_ids
                .iter()
                .map(|texture_id| {
                    self.texture_system
                        .get_texture(*texture_id)
                        .map(|texture| texture.diffuse_path.clone())
                        .unwrap_or_else(|| format!("<unknown:{}>", texture_id))
                })
                .collect();
            warn!(
                "Terrain chunk texture binding create slow: chunk={} elapsed={:?} textures={:?} paths={:?}",
                chunk_id, elapsed, final_ids, texture_paths
            );
        }

        Ok(bind_group)
    }
}

#[cfg(test)]
mod terrain_ini_archive_tests {
    use super::*;

    fn assets_root() -> Option<PathBuf> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Main/assets");
        root.join("INIZH.big").is_file().then_some(root)
    }

    /// (a) The terrain class registry must populate from INIZH.big when no
    /// loose Terrain.ini exists — `Data\INI\Default\Terrain.ini` plus the
    /// `Data\INI\Terrain.ini` override, extracted through the game FS.
    #[test]
    fn terrain_registry_loads_from_inizh_big() {
        crate::test_support::ensure_ambient_host();
        let Some(assets) = assets_root() else {
            eprintln!("skipping: no INIZH.big under Main/assets");
            return;
        };
        crate::asset_file_system::add_game_fs_search_roots(&[assets], true);

        let mut sources = Vec::new();
        let archive_sources =
            TerrainVisualImpl::append_archive_terrain_ini_sources(&[], &mut sources);
        assert!(
            archive_sources > 0,
            "expected owned archive Terrain.ini bytes"
        );
        let borrowed: Vec<(&str, &[u8])> = sources
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect();
        let catalog = ini_terrain::read_terrain_definition_sources(&borrowed)
            .expect("retail Terrain.ini must parse");
        assert!(
            catalog.get_terrain_count() > 0,
            "terrain registry must be non-empty"
        );
        let terrain = catalog
            .find_terrain(&AsciiString::from("GrassMediumType37a"))
            .expect("known retail terrain class GrassMediumType37a");
        let texture = format!(
            "{TERRAIN_TGA_DIR_PATH}{}",
            terrain.texture_name.as_str().trim()
        );
        let resolved = TerrainTextures::resolve_texture_path(&texture)
            .expect("class texture must resolve through the game FS");
        assert!(
            resolved
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(".tga"),
            "unexpected resolved path {resolved:?}"
        );
    }
}

#[cfg(test)]
#[path = "owned_definition_tests.rs"]
mod owned_definition_tests;
