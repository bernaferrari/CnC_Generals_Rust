//! Retail archive reader, W3D model serializer, and texture PNG encoder.
//!
//! Zero process globals: every cache and archive reader is owned by `BridgeAssets`.

use crate::wire::{
    WireW3DAnimation, WireW3DHierarchy, WireW3DHlodSubObject, WireW3DMaterial, WireW3DMesh,
    WireW3DModel, WireW3DPivot,
};
use anyhow::Result;
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use generals_main::assets::{
    ArchiveFileSystem, AuthoredDrawModel, BlendMode, TextureManager, W3DLoader, W3DMesh, W3DModel,
    W3dAnimationBinding,
    hlod_child_is_dazzle, hlod_child_is_emitter, should_skip_obbox_child,
};
use generals_main::graphics::render_item::{
    mesh_uses_house_color_vertex_material, texture_uses_house_color_remap,
};
use glam::{Mat4, Quat, Vec3};
use image::{DynamicImage, ImageFormat, RgbaImage};
use log::{debug, info, warn};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use ww3d_assets::image::{
    DdsCompression, decode_dxt1, decode_dxt3, decode_dxt5, load_dds_from_memory,
};

const W3D_MESH_FLAG_HIDDEN: u32 = 0x0000_1000;
const W3D_MESH_FLAG_TWO_SIDED: u32 = 0x0000_2000;
const W3D_MESH_FLAG_GEOMETRY_TYPE_MASK: u32 = 0x00FF_0000;
const W3D_MESH_FLAG_GEOMETRY_TYPE_CAMERA_ALIGNED: u32 = 0x0001_0000;
const W3D_MESH_FLAG_GEOMETRY_TYPE_SKIN: u32 = 0x0002_0000;
const W3D_MESH_FLAG_GEOMETRY_TYPE_CAMERA_ORIENTED: u32 = 0x0006_0000;

pub fn weapon_slots(draw: &AuthoredDrawModel) -> Vec<crate::wire::WireWeaponSlot> {
    if !draw.weapon_bone_bindings.source_fields_valid {
        return Vec::new();
    }
    let mut weapons = Vec::new();
    for (i, slot) in draw.weapon_bone_bindings.slots.iter().enumerate() {
        if slot.fire_fx_bone_base.is_some() || slot.recoil_bone_base.is_some()
            || slot.muzzle_flash_bone_base.is_some() || slot.launch_bone_base.is_some()
        {
            weapons.push(crate::wire::WireWeaponSlot {
                slot: i as u8,
                fire: slot.fire_fx_bone_base.clone(),
                recoil: slot.recoil_bone_base.clone(),
                muzzle: slot.muzzle_flash_bone_base.clone(),
                launch: slot.launch_bone_base.clone(),
            });
        }
    }
    weapons
}

pub fn recoil(draw: &AuthoredDrawModel) -> Option<[f32; 4]> {
    let k = &draw.recoil_kinematics;
    (k.is_visual_usable() && draw.weapon_bone_bindings.slots.iter().any(|s| s.recoil_bone_base.is_some()))
        .then(|| [k.initial_recoil_per_logic_frame(), k.max_recoil_distance(),
            k.recoil_damping(), k.recoil_settle_per_logic_frame()])
}

pub fn turrets(draw: &AuthoredDrawModel) -> Vec<crate::wire::WireTurret> {
    let t = &draw.primary_turret;
    let mut turrets = Vec::new();
    if !t.turret_fields_valid() {
        return turrets;
    }
    if t.has_primary_bone() {
        turrets.push(crate::wire::WireTurret {
            alternate: false, yaw: t.yaw_bone.clone(), pitch: t.pitch_bone.clone(),
            yaw_offset: t.yaw_art_angle_radians(), pitch_offset: t.pitch_art_angle_radians(),
        });
    }
    if t.has_alternate_turret() {
        turrets.push(crate::wire::WireTurret {
            alternate: true, yaw: t.alternate_yaw_bone.clone(), pitch: t.alternate_pitch_bone.clone(),
            yaw_offset: t.alternate_yaw_art_angle_radians(), pitch_offset: t.alternate_pitch_art_angle_radians(),
        });
    }
    turrets
}

/// Swap Y and Z to convert between C++ W3D Z-up and Three.js / Rust Y-up.
/// Symmetric involution (`A * A == I`).
#[inline]
pub fn w3d_matrix_to_render_basis(m: Mat4) -> Mat4 {
    let axis = Mat4::from_cols_array(&[
        1.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ]);
    axis * m * axis
}

#[inline]
pub fn f32_slice_b64(values: &[f32]) -> String {
    B64.encode(bytemuck::cast_slice(values))
}

#[inline]
pub fn i16_slice_b64(values: &[i16]) -> String {
    B64.encode(bytemuck::cast_slice(values))
}

#[inline]
pub fn u16_slice_b64(values: &[u16]) -> String {
    B64.encode(bytemuck::cast_slice(values))
}

#[inline]
pub fn u32_slice_b64(values: &[u32]) -> String {
    B64.encode(bytemuck::cast_slice(values))
}

#[inline]
pub fn u8_slice_b64(values: &[u8]) -> String {
    B64.encode(values)
}

pub struct BridgeAssets {
    archive_system: ArchiveFileSystem,
    w3d_loader: W3DLoader,
    texture_manager: TextureManager,
    loaded_archives: Vec<String>,
    all_models: Vec<String>,
    model_stems_lower: HashSet<String>,
    all_maps: Vec<String>,
    all_textures: Vec<String>,
    texture_index: HashMap<String, String>,
    /// Mapping from `Terrain.ini` class name (lowercased) -> texture filename.
    terrain_texture_map: HashMap<String, String>,
    model_cache: HashMap<String, Option<Arc<WireW3DModel>>>,
    png_cache: HashMap<String, Option<Arc<Vec<u8>>>>,
    /// Fallback model keys extracted from loaded GameLogic templates / INI (template -> model).
    template_models: HashMap<String, String>,
    /// Tree texture overrides from `W3DTreeDraw` `TextureName = ...` (template -> texture).
    template_textures: HashMap<String, String>,
}

impl generals_three_transport::AssetSource for BridgeAssets {
    fn list_maps(&self) -> &[String] {
        self.list_maps()
    }

    fn list_models(&self) -> &[String] {
        self.list_models()
    }

    fn load_model(&mut self, name: &str) -> Option<Arc<WireW3DModel>> {
        self.load_model(name)
    }

    fn load_texture_png(&mut self, name: &str) -> Option<Arc<Vec<u8>>> {
        self.load_texture_png(name)
    }
}

impl BridgeAssets {
    pub fn mount(install_root: Option<&Path>) -> Result<Self> {
        let mut archive_system = ArchiveFileSystem::new();
        let install = install_root.map(Path::to_owned).or_else(|| {
            ["windows_game", "../windows_game", "../../windows_game", "../../../windows_game"]
                .into_iter().map(PathBuf::from).find(|path| path.is_dir())
        });
        let mut roots = Vec::new();
        if let Some(root) = install {
            // Match native split installations. This loader overwrites entries,
            // so the expansion archives must be loaded last.
            let configured = ["GENERALS_BASE_DIR", "GENERALS_BASE_INSTALL_PATH"]
                .into_iter().filter_map(std::env::var_os).map(PathBuf::from);
            let siblings = ["Command and Conquer Generals", "Command & Conquer Generals", "Generals"]
                .into_iter().filter_map(|name| root.parent().map(|parent| parent.join(name)));
            let base = configured.chain(siblings).find(|path| path != &root && path.is_dir());
            for dir in base.into_iter().chain([root]) {
                let data = dir.join("Data");
                let english = data.join("English");
                roots.push(dir);
                roots.extend([data, english].into_iter().filter(|path| path.is_dir()));
            }
        }

        archive_system.set_local_search_roots(roots.clone());
        for root in &roots {
            archive_system.add_search_path(root);
            if let Err(err) = archive_system.load_big_files_from_directory(root, "*.big") {
                debug!("BIG scan in {} skipped: {err}", root.display());
            }
        }

        let loaded_archives = archive_system.get_loaded_archives();
        let all_files = archive_system.list_all_files();

        let mut models_set = HashSet::new();
        let mut model_stems_lower = HashSet::new();
        let mut maps_set = HashSet::new();
        let mut textures_set = HashSet::new();
        let mut texture_index = HashMap::new();
        let mut prop_ini_paths = Vec::new();

        for path in all_files {
            let normalized = path.replace('\\', "/");
            let lower = normalized.to_ascii_lowercase();
            let base = normalized.rsplit('/').next().unwrap_or(&normalized);
            if lower.ends_with(".w3d") {
                let stem = base.strip_suffix(".w3d")
                    .or_else(|| base.strip_suffix(".W3D"))
                    .unwrap_or(base);
                models_set.insert(stem.to_string());
                model_stems_lower.insert(stem.to_ascii_lowercase());
            } else if lower.ends_with(".map") {
                maps_set.insert(normalized.clone());
            } else if lower.ends_with(".ini")
                && lower.contains("data/ini/object/")
                && (lower.contains("nature")
                    || lower.contains("tree")
                    || lower.contains("shrub")
                    || lower.contains("prop")
                    || lower.contains("rock")
                    || lower.contains("flora")
                    || lower.contains("civilian"))
            {
                prop_ini_paths.push(path);
            } else if lower.ends_with(".dds") || lower.ends_with(".tga") || lower.ends_with(".bmp") {
                textures_set.insert(base.to_string());
                let base_lower = base.to_ascii_lowercase();
                texture_index.entry(base_lower.clone()).or_insert_with(|| normalized.clone());
                if let Some(stem) = base_lower
                    .strip_suffix(".dds")
                    .or_else(|| base_lower.strip_suffix(".tga"))
                    .or_else(|| base_lower.strip_suffix(".bmp"))
                {
                    texture_index.entry(stem.to_string()).or_insert_with(|| normalized.clone());
                }
            }
        }

        let mut all_models: Vec<String> = models_set.into_iter().collect();
        all_models.sort_unstable_by_key(|s| s.to_ascii_lowercase());
        let mut all_maps: Vec<String> = maps_set.into_iter().collect();
        all_maps.sort_unstable_by_key(|s| s.to_ascii_lowercase());
        let mut all_textures: Vec<String> = textures_set.into_iter().collect();
        all_textures.sort_unstable_by_key(|s| s.to_ascii_lowercase());

        info!(
            "BridgeAssets mounted {} archives ({} models, {} maps, {} textures)",
            loaded_archives.len(),
            all_models.len(),
            all_maps.len(),
            all_textures.len()
        );

        let mut texture_manager = TextureManager::new();
        let _ = texture_manager.warmup_texture_path_index(&archive_system);

        // Parse `Data/INI/Terrain.ini` (and `TerrainZH.ini` if present) so map tile
        // texture class names like `CliffMediumType6snow` resolve to their exact `.tga`.
        let mut terrain_texture_map = HashMap::new();
        for ini_path in [
            "Data/INI/Terrain.ini",
            "Data\\INI\\Terrain.ini",
            "Data/INI/TerrainZH.ini",
            "Data\\INI\\TerrainZH.ini",
        ] {
            if let Ok(bytes) = archive_system.open_file_sync(ini_path) {
                let text = String::from_utf8_lossy(&bytes);
                parse_terrain_ini_textures(&text, &mut terrain_texture_map);
            }
        }
        info!("Parsed {} Terrain.ini texture class mappings", terrain_texture_map.len());

        // Parse W3DTreeDraw / W3DModelDraw model names and tree texture overrides from Nature/Tree/Prop object INIs.
        let mut template_models = HashMap::new();
        let mut template_textures = HashMap::new();
        for ini_path in prop_ini_paths {
            if let Ok(bytes) = archive_system.open_file_sync(&ini_path) {
                let text = String::from_utf8_lossy(&bytes);
                parse_object_ini_models(&text, &mut template_models, &mut template_textures);
            }
        }
        info!(
            "Parsed {} tree/prop Object INI model mappings ({} texture overrides)",
            template_models.len(),
            template_textures.len()
        );

        Ok(Self {
            archive_system,
            w3d_loader: W3DLoader::new(),
            texture_manager,
            loaded_archives,
            all_models,
            model_stems_lower,
            all_maps,
            all_textures,
            texture_index,
            terrain_texture_map,
            model_cache: HashMap::new(),
            png_cache: HashMap::new(),
            template_models,
            template_textures,
        })
    }

    pub fn loaded_archives(&self) -> &[String] {
        &self.loaded_archives
    }

    pub fn list_models(&self) -> &[String] {
        &self.all_models
    }

    pub fn list_maps(&self) -> &[String] {
        &self.all_maps
    }

    pub fn texture_count(&self) -> usize {
        self.all_textures.len()
    }

    pub fn register_template_model(&mut self, template_name: &str, model_key: &str) {
        let key = template_name.trim().to_ascii_lowercase();
        let model = model_key.trim();
        if !key.is_empty() && !model.is_empty() {
            self.template_models.entry(key).or_insert_with(|| model.to_string());
        }
    }

    pub fn lookup_template_model(&self, template_name: &str) -> Option<String> {
        let key = template_name.trim().to_ascii_lowercase();
        self.template_models.get(&key).cloned()
    }

    pub fn lookup_template_texture(&self, template_name: &str) -> Option<String> {
        let key = template_name.trim().to_ascii_lowercase();
        self.template_textures.get(&key).cloned()
    }

    pub fn has_model_stem(&self, requested: &str) -> bool {
        let trimmed = requested.trim();
        if trimmed.is_empty() {
            return false;
        }
        let clean = trimmed
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(trimmed)
            .trim_end_matches(".w3d")
            .trim_end_matches(".W3D");
        let lower = clean.to_ascii_lowercase();
        if self.model_stems_lower.contains(&lower) {
            return true;
        }
        if let Some((prefix, _)) = lower.split_once('.') {
            return self.model_stems_lower.contains(prefix);
        }
        false
    }

    /// Resolve a terrain texture class name (e.g. `Grass`, `TLGrass01.tga`) to a
    /// concrete archive filename that `GET /api/texture/:name` can decode.
    pub fn resolve_terrain_texture_name(&self, class_name: &str) -> Option<String> {
        let trimmed = class_name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let base = trimmed.replace('\\', "/");
        let leaf = base.rsplit('/').next().unwrap_or(&base);
        let leaf_lower = leaf.to_ascii_lowercase();
        if let Some(mapped) = self.terrain_texture_map.get(&leaf_lower) {
            let mleaf = mapped.replace('\\', "/");
            let mleaf = mleaf.rsplit('/').next().unwrap_or(&mleaf).to_ascii_lowercase();
            if let Some(full) = self.texture_index.get(&mleaf) {
                return Some(full.rsplit('/').next().unwrap_or(full).to_string());
            }
            let mstem = mleaf
                .strip_suffix(".tga")
                .or_else(|| mleaf.strip_suffix(".dds"))
                .or_else(|| mleaf.strip_suffix(".bmp"))
                .unwrap_or(&mleaf);
            for ext in ["tga", "dds", "bmp"] {
                if let Some(full) = self.texture_index.get(&format!("{mstem}.{ext}")) {
                    return Some(full.rsplit('/').next().unwrap_or(full).to_string());
                }
            }
            return Some(mleaf);
        }
        if let Some(full) = self.texture_index.get(&leaf_lower) {
            return Some(full.rsplit('/').next().unwrap_or(full).to_string());
        }
        let stem = leaf_lower
            .strip_suffix(".tga")
            .or_else(|| leaf_lower.strip_suffix(".dds"))
            .or_else(|| leaf_lower.strip_suffix(".bmp"))
            .unwrap_or(&leaf_lower);
        for candidate in [
            format!("{stem}.tga"),
            format!("{stem}.dds"),
            format!("{stem}01.tga"),
            format!("{stem}01.dds"),
            format!("{stem}02.tga"),
            format!("t{stem}.tga"),
            format!("t{stem}01.tga"),
        ] {
            if let Some(full) = self.texture_index.get(&candidate) {
                return Some(full.rsplit('/').next().unwrap_or(full).to_string());
            }
        }
        if self.texture_index.contains_key(stem) {
            return self
                .texture_index
                .get(stem)
                .map(|full| full.rsplit('/').next().unwrap_or(full).to_string());
        }
        None
    }

    pub fn load_model(&mut self, requested: &str) -> Option<Arc<WireW3DModel>> {
        let trimmed = requested.trim();
        if trimmed.is_empty() {
            return None;
        }
        let cache_key = trimmed.to_ascii_lowercase();
        if let Some(cached) = self.model_cache.get(&cache_key) {
            return cached.clone();
        }

        // Geometry~Hierarchy.Clip is a motion-only model request. It keeps
        // the existing model endpoint and both caches keyed by the full
        // binding, without transmitting the geometry again as states change.
        if let Some((geometry, identity)) = trimmed.split_once('~') {
            let clip = self.draw_clip(geometry, identity)?;
            let wire = Arc::new(WireW3DModel {
                name: trimmed.to_owned(),
                resolved_from: geometry.to_owned(),
                bounds_min: [0.; 3],
                bounds_max: [0.; 3],
                meshes: Vec::new(),
                hierarchy: None,
                hlod_sub_objects: Vec::new(),
                animations: vec![clip],
            });
            self.model_cache.insert(cache_key, Some(Arc::clone(&wire)));
            return Some(wire);
        }

        let mut candidates = vec![trimmed.to_string()];
        if let Some(mapped) = self.template_models.get(&cache_key) {
            candidates.push(mapped.clone());
        }
        // Handle dotted HLOD/mesh sub-object requests like `AVDozer.AVDozer`.
        if let Some((prefix, _)) = trimmed.split_once('.') {
            candidates.push(prefix.to_string());
        }

        let mut loaded: Option<(String, W3DModel)> = None;
        for cand in &candidates {
            let clean = cand
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(cand)
                .trim_end_matches(".w3d")
                .trim_end_matches(".W3D");
            if clean.is_empty() {
                continue;
            }
            match self.w3d_loader.load_model_sync(&mut self.archive_system, clean) {
                Ok(model) => {
                    loaded = Some((clean.to_string(), model));
                    break;
                }
                Err(err) => {
                    debug!("W3D load miss for '{clean}' (from '{trimmed}'): {err}");
                }
            }
        }

        let wire = loaded.map(|(resolved, model)| {
            Arc::new(serialize_w3d_model(&model, trimmed, &resolved))
        });
        self.model_cache.insert(cache_key, wire.clone());
        wire
    }

    fn draw_clip(&mut self, geometry: &str, identity: &str) -> Option<WireW3DAnimation> {
        if !self.has_model_stem(geometry) || !identity.contains('.') {
            return None;
        }
        let model = self.w3d_loader.load_model_sync(&mut self.archive_system, geometry).ok()?;
        let binding = match model.local_animation_binding_for_draw_identity(identity) {
            Some(binding) => binding,
            None => {
                let clip = self.w3d_loader
                    .load_companion_animation_sync(&mut self.archive_system, identity).ok()?;
                W3dAnimationBinding::companion(identity, Arc::new(clip))
            }
        };
        // Reject a matching leaf on the wrong skeleton, including compressed
        // motions with more pivots than the receiving HTree.
        let (frames, rate) = model.animation_binding_metadata(&binding)?;
        sample_motion(identity, frames, rate, model.hierarchy.as_ref()?.pivots.len(),
            |frame| model.sample_animation_binding(&binding, frame))
    }

    pub fn load_texture_png(&mut self, requested: &str) -> Option<Arc<Vec<u8>>> {
        let trimmed = requested.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
            return None;
        }
        let cache_key = trimmed.to_ascii_lowercase();
        if let Some(cached) = self.png_cache.get(&cache_key) {
            return cached.clone();
        }

        let mut png_bytes = self.decode_texture_via_manager(trimmed);
        if png_bytes.is_none() {
            // Try direct archive lookup (handles terrain/road/skybox textures stored under Data/Terrain etc.).
            if let Some(direct) = self.decode_texture_direct(trimmed) {
                png_bytes = Some(direct);
            }
        }
        if png_bytes.is_none() {
            if let Some(resolved) = self.resolve_terrain_texture_name(trimmed) {
                png_bytes = self
                    .decode_texture_via_manager(&resolved)
                    .or_else(|| self.decode_texture_direct(&resolved));
            }
        }

        let result = png_bytes.map(Arc::new);
        self.png_cache.insert(cache_key, result.clone());
        result
    }

    fn decode_texture_via_manager(&mut self, name: &str) -> Option<Vec<u8>> {
        if self.texture_manager.prime_raw_texture_sync(&mut self.archive_system, name).is_err() {
            return None;
        }
        let raw = self.texture_manager.get_raw_texture(name)?;
        if raw.width == 0 || raw.height == 0 {
            return None;
        }
        let rgba: Vec<u8> = match raw.dds_compression {
            Some(DdsCompression::Dxt1) => decode_dxt1(&raw.data, raw.width, raw.height).ok()?,
            Some(DdsCompression::Dxt3) => decode_dxt3(&raw.data, raw.width, raw.height).ok()?,
            Some(DdsCompression::Dxt5) => decode_dxt5(&raw.data, raw.width, raw.height).ok()?,
            None => raw.data.clone(),
        };
        let expected = (raw.width as usize).checked_mul(raw.height as usize)?.checked_mul(4)?;
        if rgba.len() != expected {
            return None;
        }
        encode_rgba_to_png(&rgba, raw.width, raw.height)
    }

    fn decode_texture_direct(&mut self, name: &str) -> Option<Vec<u8>> {
        let leaf = name.replace('\\', "/");
        let leaf = leaf.rsplit('/').next().unwrap_or(&leaf).to_ascii_lowercase();
        let stem = leaf
            .strip_suffix(".tga")
            .or_else(|| leaf.strip_suffix(".dds"))
            .or_else(|| leaf.strip_suffix(".bmp"))
            .unwrap_or(&leaf);
        let archive_path = self
            .texture_index
            .get(&leaf)
            .or_else(|| self.texture_index.get(stem))?
            .clone();
        let bytes = self.archive_system.open_file_sync(&archive_path).ok()?;
        Self::decode_texture_bytes(&archive_path, &bytes)
    }

    fn decode_texture_bytes(archive_path: &str, bytes: &[u8]) -> Option<Vec<u8>> {
        let ext = archive_path
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "dds" {
            if let Ok(dds) = load_dds_from_memory(bytes) {
                let first_len = dds.level_sizes.first().copied().map(|s| s as usize).unwrap_or(dds.data.len());
                let slice = dds.data.get(..first_len).unwrap_or(&dds.data);
                let rgba = match dds.compression {
                    Some(DdsCompression::Dxt1) => decode_dxt1(slice, dds.width, dds.height).ok()?,
                    Some(DdsCompression::Dxt3) => decode_dxt3(slice, dds.width, dds.height).ok()?,
                    Some(DdsCompression::Dxt5) => decode_dxt5(slice, dds.width, dds.height).ok()?,
                    None => slice.to_vec(),
                };
                if let Some(png) = encode_rgba_to_png(&rgba, dds.width, dds.height) {
                    return Some(png);
                }
            }
        }
        let format = match ext.as_str() {
            "tga" => Some(ImageFormat::Tga),
            "bmp" => Some(ImageFormat::Bmp),
            "png" => Some(ImageFormat::Png),
            "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
            "dds" => Some(ImageFormat::Dds),
            _ => None,
        };
        let img = if let Some(fmt) = format {
            image::load_from_memory_with_format(bytes, fmt)
                .or_else(|_| image::load_from_memory(bytes))
                .ok()?
        } else {
            image::load_from_memory(bytes).ok()?
        };
        let rgba = img.to_rgba8();
        encode_rgba_to_png(rgba.as_raw(), rgba.width(), rgba.height())
    }
}

fn parse_object_ini_models(
    text: &str,
    out: &mut HashMap<String, String>,
    tex_out: &mut HashMap<String, String>,
) {
    let mut current_obj: Option<String> = None;
    let mut depth: i32 = 0;
    let mut in_tree_draw = false;
    let mut in_default_state = false;
    for raw_line in text.lines() {
        let line = raw_line.split(';').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(head) = parts.next() else {
            continue;
        };
        if current_obj.is_none() {
            if head.eq_ignore_ascii_case("Object") || head.eq_ignore_ascii_case("ObjectReskin") {
                current_obj = parts.next().map(|s| s.to_ascii_lowercase());
                depth = 1;
                in_tree_draw = false;
                in_default_state = false;
            }
            continue;
        }
        if head.eq_ignore_ascii_case("End") {
            depth -= 1;
            if depth <= 0 {
                current_obj = None;
                depth = 0;
                in_tree_draw = false;
                in_default_state = false;
            } else if depth == 1 {
                in_tree_draw = false;
                in_default_state = false;
            } else if depth == 2 {
                in_default_state = false;
            }
            continue;
        }
        if head.eq_ignore_ascii_case("Draw") && line.contains('=') {
            if let Some((_, rhs)) = line.split_once('=') {
                let draw_type = rhs.trim().split_whitespace().next().unwrap_or("");
                in_tree_draw = draw_type.eq_ignore_ascii_case("W3DTreeDraw");
                depth += 1;
            }
            continue;
        }
        if head.eq_ignore_ascii_case("DefaultConditionState")
            || head.eq_ignore_ascii_case("ConditionState")
            || head.eq_ignore_ascii_case("Behavior")
            || head.eq_ignore_ascii_case("Body")
            || head.eq_ignore_ascii_case("ClientUpdate")
            || head.eq_ignore_ascii_case("ModelConditionState")
        {
            depth += 1;
            if head.eq_ignore_ascii_case("DefaultConditionState")
                || (head.eq_ignore_ascii_case("ConditionState")
                    && line.split_once('=').is_some_and(|(_, state)| state.trim().eq_ignore_ascii_case("NONE")))
            {
                in_default_state = true;
            }
            continue;
        }
        if let Some(obj_key) = current_obj.as_ref() {
            if in_tree_draw && head.eq_ignore_ascii_case("TextureName") {
                if let Some((_, rhs)) = line.split_once('=') {
                    let tex = rhs.trim().split_whitespace().next().unwrap_or("");
                    if !tex.is_empty() && !tex.eq_ignore_ascii_case("NONE") {
                        tex_out.insert(obj_key.clone(), tex.to_string());
                    }
                }
            } else if (in_tree_draw && head.eq_ignore_ascii_case("ModelName"))
                || (in_default_state && head.eq_ignore_ascii_case("Model"))
            {
                if let Some((_, rhs)) = line.split_once('=') {
                    let model = rhs.trim().split_whitespace().next().unwrap_or("");
                    if !model.is_empty() && !model.eq_ignore_ascii_case("NONE") {
                        if in_tree_draw {
                            out.insert(obj_key.clone(), model.to_string());
                        } else {
                            out.entry(obj_key.clone()).or_insert_with(|| model.to_string());
                        }
                    }
                }
            }
        }
    }
}

fn parse_terrain_ini_textures(text: &str, out: &mut HashMap<String, String>) {
    let mut current_class: Option<String> = None;
    for raw_line in text.lines() {
        let line = raw_line.split(';').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(head) = parts.next() else {
            continue;
        };
        if head.eq_ignore_ascii_case("Terrain") {
            current_class = parts.next().map(|s| s.to_ascii_lowercase());
        } else if head.eq_ignore_ascii_case("End") {
            current_class = None;
        } else if head.eq_ignore_ascii_case("Texture") {
            if let Some(class_key) = current_class.as_ref() {
                if let Some((_, rhs)) = line.split_once('=') {
                    let tex = rhs.trim().split_whitespace().next().unwrap_or("");
                    if !tex.is_empty() {
                        out.insert(class_key.clone(), tex.to_string());
                    }
                }
            }
        }
    }
}

fn encode_rgba_to_png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let img: RgbaImage = RgbaImage::from_raw(width, height, rgba.to_vec())?;
    let dyn_img = DynamicImage::ImageRgba8(img);
    let mut out = Vec::new();
    dyn_img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).ok()?;
    Some(out)
}

fn should_skip_mesh(mesh: &W3DMesh) -> bool {
    if mesh.is_source_hidden() || (mesh.source_attributes & W3D_MESH_FLAG_HIDDEN) != 0 {
        return true;
    }
    if mesh.vertices.is_empty() || mesh.indices.is_empty() {
        return true;
    }
    let leaf = mesh.name.rsplit('.').next().unwrap_or(&mesh.name).to_ascii_uppercase();
    if leaf == "BOUNDINGBOX"
        || leaf.starts_with("OBBOX")
        || leaf.starts_with("PICKBOX")
        || leaf.starts_with("COLBOX")
        || leaf.starts_with("SHADOW") && leaf.contains("VOLUME")
        || leaf.starts_with("HOUSECOLOR_BOX")
    {
        return true;
    }
    false
}

fn blend_mode_label(mode: BlendMode) -> &'static str {
    match mode {
        BlendMode::Opaque => "opaque",
        BlendMode::Alpha => "alpha",
        BlendMode::Additive => "additive",
        BlendMode::Modulate => "modulate",
    }
}

fn compute_bind_global_render_matrices(model: &W3DModel) -> Option<WireW3DHierarchy> {
    let hier = model.hierarchy.as_ref()?;
    let n = hier.pivots.len();
    let mut source_locals = Vec::with_capacity(n);
    let mut source_globals = Vec::with_capacity(n);
    let mut wire_pivots = Vec::with_capacity(n);

    for (i, p) in hier.pivots.iter().enumerate() {
        let q = Quat::from_xyzw(p.rotation[0], p.rotation[1], p.rotation[2], p.rotation[3]);
        let q = if q.length_squared() > 1e-8 { q.normalize() } else { Quat::IDENTITY };
        let t = Vec3::from_array(p.translation);
        let local_src = Mat4::from_rotation_translation(q, t);
        let parent_idx = if p.parent_idx == u32::MAX || (p.parent_idx as usize) >= i {
            -1
        } else {
            p.parent_idx as i32
        };
        let global_src = if parent_idx >= 0 {
            source_globals[parent_idx as usize] * local_src
        } else {
            local_src
        };
        source_locals.push(local_src);
        source_globals.push(global_src);

        let local_render = w3d_matrix_to_render_basis(local_src);
        let global_render = w3d_matrix_to_render_basis(global_src);
        wire_pivots.push(WireW3DPivot {
            name: p.name.clone(),
            parent_index: parent_idx,
            local_matrix: local_render.to_cols_array(),
            bind_global_matrix: global_render.to_cols_array(),
        });
    }

    Some(WireW3DHierarchy {
        name: hier.name.clone(),
        pivots: wire_pivots,
    })
}

pub fn is_env_tex(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.starts_with("lakedusk") || lower.starts_with("envmap") || lower.starts_with("reflect")
}

// MeshModelClass::read_texture_ids (meshmdlio.cpp) accepts a single texture
// or one ID per polygon. Preserve the HLOD child name on every part so one
// visibility or bone binding continues to address the entire source mesh.
struct TexturePart<'a> {
    texture: Option<&'a str>,
    vertices: Vec<usize>,
    indices: Vec<u32>,
}

fn texture_parts<'a>(mesh: &'a W3DMesh, fallback: Option<&'a str>) -> Vec<TexturePart<'a>> {
    let ids = mesh
        .per_pass_stage_texture_ids
        .first()
        .and_then(|stages| stages.first())
        .map_or(&[][..], Vec::as_slice);
    let resolve = |id| match id {
        u32::MAX => None, // explicitly untextured polygon
        // A reflective material can put the environment map in stage zero.
        // Keep the diffuse layer chosen from the remaining stages in that case.
        _ => mesh.texture_name_from_library(id).filter(|s| !is_env_tex(s)).or(fallback),
    };
    if ids.len() <= 1 || ids.len() * 3 != mesh.indices.len() {
        let texture = match ids {
            [id] => resolve(*id),
            _ => fallback,
        };
        return vec![TexturePart {
            texture,
            vertices: (0..mesh.vertices.len()).collect(),
            indices: mesh.indices.clone(),
        }];
    }

    // Partition in first-use order and compact all vertex channels together.
    // Copying a whole building for every sign, roof and window would also
    // leave the part bounds (used for culling and picking) artificially large.
    let mut parts = Vec::new();
    let mut slots = HashMap::new();
    let mut remap = HashMap::new();
    for (&id, triangle) in ids.iter().zip(mesh.indices.chunks_exact(3)) {
        if triangle.iter().any(|&i| i as usize >= mesh.vertices.len()) {
            continue;
        }
        let slot = *slots.entry(id).or_insert_with(|| {
            parts.push(TexturePart {
                texture: resolve(id),
                vertices: Vec::new(),
                indices: Vec::new(),
            });
            parts.len() - 1
        });
        let part = &mut parts[slot];
        for &i in triangle {
            let index = *remap.entry((id, i)).or_insert_with(|| {
                part.vertices.push(i as usize);
                (part.vertices.len() - 1) as u32
            });
            part.indices.push(index);
        }
    }
    parts
}

fn sample_motion(
    name: &str,
    num_frames: u32,
    frame_rate: u32,
    pivot_count: usize,
    mut sample: impl FnMut(f32) -> Option<Vec<[f32; 16]>>,
) -> Option<WireW3DAnimation> {
    if num_frames == 0 || pivot_count == 0 {
        return None;
    }
    // Keep source-frame resolution for ordinary clips. Choose actual frame
    // indices for long animations so HRawAnim never truncates a fractional
    // sample into a different pose from the advertised time.
    let count = num_frames.min(120);
    let mut sample_frames = Vec::with_capacity(count as usize);
    let mut matrices = Vec::with_capacity(count as usize * pivot_count * 16);
    for i in 0..count {
        let frame = (i as f32 * (num_frames - 1) as f32 / (count - 1).max(1) as f32).round();
        let bones = sample(frame)?;
        if bones.len() != pivot_count { return None; }
        sample_frames.push(frame);
        for bone in bones {
            let m = w3d_matrix_to_render_basis(Mat4::from_cols_array(&bone));
            matrices.extend_from_slice(&m.to_cols_array());
        }
    }
    Some(WireW3DAnimation {
        name: name.to_owned(),
        frame_rate: frame_rate.max(1),
        num_frames,
        pivot_count,
        sample_frames,
        global_matrices_b64: f32_slice_b64(&matrices),
    })
}

fn serialize_w3d_model(model: &W3DModel, resolved_from: &str, name: &str) -> WireW3DModel {
    let mut bounds_min = Vec3::splat(f32::INFINITY);
    let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);

    let hierarchy = compute_bind_global_render_matrices(model);

    // Collect HLOD sub-object mappings (from primary HLOD's highest-detail LOD).
    let mut hlod_sub_objects = Vec::new();
    let mut hidden_obbox_children: HashSet<String> = HashSet::new();
    if let Some(hlod) = model.hlods.first() {
        if let Some(top_lod) = hlod.lods.last() {
            for sub in &top_lod.subobjects {
                if should_skip_obbox_child(model, &sub.name) {
                    hidden_obbox_children.insert(sub.name.to_ascii_lowercase());
                    continue;
                }
                let is_emitter = hlod_child_is_emitter(model, &sub.name).is_some();
                let is_dazzle = hlod_child_is_dazzle(model, &sub.name).is_some();
                hlod_sub_objects.push(WireW3DHlodSubObject {
                    mesh_name: sub.name.clone(),
                    bone_index: sub.bone_index,
                    is_aggregate: false,
                    is_emitter,
                    is_dazzle,
                });
            }
        }
        if let Some(agg) = &hlod.aggregates {
            for sub in &agg.subobjects {
                hlod_sub_objects.push(WireW3DHlodSubObject {
                    mesh_name: sub.name.clone(),
                    bone_index: sub.bone_index,
                    is_aggregate: true,
                    is_emitter: false,
                    is_dazzle: false,
                });
            }
        }
    }

    let mut meshes = Vec::new();
    for mesh in &model.meshes {
        if should_skip_mesh(mesh) {
            continue;
        }
        if hidden_obbox_children.contains(&mesh.name.to_ascii_lowercase()) {
            continue;
        }

        let vcount = mesh.vertices.len();
        let stage0_uvs = mesh
            .stage_texcoords
            .first()
            .filter(|s| s.len() == vcount);
        let vert_uvs_all_zero = mesh
            .vertices
            .iter()
            .all(|v| v.uv[0] == 0.0 && v.uv[1] == 0.0);

        let geom_type = mesh.source_attributes & W3D_MESH_FLAG_GEOMETRY_TYPE_MASK;
        let is_skin = geom_type == W3D_MESH_FLAG_GEOMETRY_TYPE_SKIN
            || mesh.vertex_influences.as_ref().is_some_and(|v| v.len() == vcount);
        let is_camera_aligned = geom_type == W3D_MESH_FLAG_GEOMETRY_TYPE_CAMERA_ALIGNED;
        let is_camera_oriented = geom_type == W3D_MESH_FLAG_GEOMETRY_TYPE_CAMERA_ORIENTED;
        let is_two_sided = mesh.is_source_two_sided()
            || (mesh.source_attributes & W3D_MESH_FLAG_TWO_SIDED) != 0;

        let tex_name = mesh
            .material
            .texture_name
            .clone()
            .filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("none") && !is_env_tex(s))
            .or_else(|| {
                mesh.per_pass_stage_texture_names
                    .iter()
                    .flat_map(|stages| stages.iter())
                    .flat_map(|names| names.iter())
                    .find(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("none") && !is_env_tex(s))
                    .cloned()
            })
            .or_else(|| {
                mesh.texture_library
                    .iter()
                    .find(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("none") && !is_env_tex(s))
                    .cloned()
            })
            .or_else(|| {
                mesh.material
                    .texture_name
                    .clone()
                    .filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("none"))
            });

        let is_house_color_mesh = mesh_uses_house_color_vertex_material(&mesh.name);

        let local_transform = if mesh.vertices_in_render_space {
            mesh.transform
        } else {
            w3d_matrix_to_render_basis(mesh.transform)
        };

        for part in texture_parts(mesh, tex_name.as_deref()) {
            let mut positions = Vec::with_capacity(part.vertices.len() * 3);
            let mut normals = Vec::with_capacity(part.vertices.len() * 3);
            let mut uvs = Vec::with_capacity(part.vertices.len() * 2);
            let mut colors = Vec::with_capacity(part.vertices.len() * 4);

            for &i in &part.vertices {
                let v = &mesh.vertices[i];
                positions.extend_from_slice(&v.position);
                normals.extend_from_slice(&v.normal);
                let uv = if vert_uvs_all_zero {
                    stage0_uvs.map_or(v.uv, |s| s[i])
                } else {
                    v.uv
                };
                uvs.extend_from_slice(&uv);
                colors.extend_from_slice(&v.color);
                let p = Vec3::from_array(v.position);
                if p.is_finite() {
                    bounds_min = bounds_min.min(p);
                    bounds_max = bounds_max.max(p);
                }
            }

            let bone_indices_b64 = if is_skin {
                mesh.vertex_influences.as_ref().and_then(|infs| {
                    if infs.len() == vcount {
                        let indices: Vec<u16> = part.vertices.iter().map(|&i| infs[i].bone_idx).collect();
                        Some(u16_slice_b64(&indices))
                    } else {
                        None
                    }
                })
            } else {
                None
            };

            meshes.push(WireW3DMesh {
                name: mesh.name.clone(),
                container_name: mesh.container_name.clone(),
                vertex_count: part.vertices.len(),
                index_count: part.indices.len(),
                positions_b64: f32_slice_b64(&positions),
                normals_b64: f32_slice_b64(&normals),
                uvs_b64: f32_slice_b64(&uvs),
                colors_b64: f32_slice_b64(&colors),
                indices_b64: u32_slice_b64(&part.indices),
                bone_indices_b64,
                is_skin,
                is_camera_aligned,
                is_camera_oriented,
                is_two_sided,
                is_house_color_mesh,
                has_explicit_vertex_colors: mesh.has_explicit_vertex_colors,
                local_transform: local_transform.to_cols_array(),
                material: WireW3DMaterial {
                    name: mesh.material.name.clone(),
                    diffuse: mesh.material.diffuse_color.to_array(),
                    specular: mesh.material.specular_color.to_array(),
                    emissive: mesh.material.emissive_color.to_array(),
                    shininess: mesh.material.shininess,
                    opacity: mesh.material.opacity,
                    blend_mode: blend_mode_label(mesh.material.blend_mode).to_string(),
                    alpha_test: mesh.material.alpha_test_enabled,
                    alpha_ref: mesh.material.alpha_reference,
                    texture_name: part.texture.map(str::to_owned),
                    uses_zhc_texture: part.texture.is_some_and(texture_uses_house_color_remap),
                    u_per_sec: mesh.material.u_per_sec,
                    v_per_sec: mesh.material.v_per_sec,
                    u_scale: mesh.material.u_scale,
                    v_scale: mesh.material.v_scale,
                },
            });
        }
    }

    if !bounds_min.is_finite() {
        bounds_min = Vec3::ZERO;
        bounds_max = Vec3::ZERO;
    }

    let pivot_count = model.hierarchy.as_ref().map_or(0, |h| h.pivots.len());
    let animations = model.animations.iter().take(6).enumerate().filter_map(|(i, a)| {
        sample_motion(&a.name, a.num_frames, a.frame_rate, pivot_count, |frame| {
            model.sample_animation(i, frame)
        })
    }).collect();

    if meshes.is_empty() {
        warn!("Model '{name}' (from '{resolved_from}') serialized with 0 visible meshes");
    }

    WireW3DModel {
        name: name.to_string(),
        resolved_from: resolved_from.to_string(),
        bounds_min: bounds_min.to_array(),
        bounds_max: bounds_max.to_array(),
        meshes,
        hierarchy,
        hlod_sub_objects,
        animations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_block_dds(four_cc: [u8; 4], block: &[u8]) -> Vec<u8> {
        use bytemuck::Zeroable;
        use ww3d_assets::image::dds::DdsHeader;

        let mut header = DdsHeader::zeroed();
        header.size = 124;
        header.flags = 0x81007; // Caps, dimensions, pixel format and linear size.
        header.width = 4;
        header.height = 4;
        header.pitch_or_linear_size = block.len() as u32;
        header.mip_map_count = 1;
        header.pixel_format.size = 32;
        header.pixel_format.flags = 4; // FourCC
        header.pixel_format.four_cc = u32::from_le_bytes(four_cc);
        header.caps.caps1 = 0x1000;
        let mut bytes = b"DDS ".to_vec();
        bytes.extend_from_slice(bytemuck::bytes_of(&header));
        bytes.extend_from_slice(block);
        bytes
    }

    #[test]
    fn direct_dds_to_png_preserves_color_and_block_alpha() {
        // BC1 selector 3 selects transparent black when color0 <= color1.
        let transparent = [0, 0, 255, 255, 255, 255, 255, 255];
        let red = [0, 0xf8, 0, 0, 0, 0, 0, 0];
        let explicit = [[0xaa; 8], red].concat();
        let interpolated = [[200, 100, 0, 0, 0, 0, 0, 0], red].concat();
        for (code, block, pixel) in [
            (*b"DXT1", &transparent[..], [0u8, 0, 0, 0]),
            (*b"DXT3", &explicit[..], [255, 0, 0, 170]),
            (*b"DXT5", &interpolated[..], [255, 0, 0, 200]),
        ] {
            let bytes = single_block_dds(code, block);
            let png = BridgeAssets::decode_texture_bytes("Art/Textures/sample.DDS", &bytes).unwrap();
            let image = image::load_from_memory_with_format(&png, ImageFormat::Png)
                .unwrap()
                .into_rgba8();
            assert_eq!(image.dimensions(), (4, 4));
            assert_eq!(image.into_raw(), pixel.repeat(16), "{code:?}");
        }
    }

    #[test]
    fn direct_dds_to_png_rejects_invalid_header_and_truncated_block() {
        let mut bytes = single_block_dds(*b"DXT1", &[0; 8]);
        bytes.pop();
        for invalid in [b"invalid".as_slice(), &bytes[..64], &bytes[..]] {
            assert!(BridgeAssets::decode_texture_bytes("broken.dds", invalid).is_none());
        }
    }

    #[test]
    fn companion_clips_require_the_selected_hierarchy() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(check_retail_companion)
            .unwrap()
            .join()
            .unwrap();
    }

    fn check_retail_companion() {
        let retail = generals_main::match_host::SharedSkirmishAssets::load_retail().unwrap();
        let mut assets = BridgeAssets::mount(retail.install_root()).unwrap();
        let worker = assets.load_model("UIWRKR_SKN").unwrap();
        let clip = assets.load_model("UIWRKR_SKN~uiwrkr_skl.uiwrkr_rna").unwrap();
        let motion = &clip.animations[0];
        assert!(clip.meshes.is_empty());
        assert_eq!(motion.pivot_count, worker.hierarchy.as_ref().unwrap().pivots.len());
        assert_eq!(motion.sample_frames[0], 0.);
        assert_eq!(motion.sample_frames.last().copied(), Some((motion.num_frames - 1) as f32));
        let samples = B64.decode(&motion.global_matrices_b64).unwrap();
        let stride = motion.pivot_count * 16 * 4;
        assert_eq!(samples.len(), stride * motion.sample_frames.len());
        assert_ne!(&samples[..stride], &samples[stride..2 * stride]);
        assert!(assets.load_model("CVTaxi02~uiwrkr_skl.uiwrkr_rna").is_none());
    }

    #[test]
    fn polygon_textures_keep_winding_shared_vertices_and_untextured_faces() {
        let mut mesh = W3DMesh::new("BUILDING".into());
        mesh.vertices.resize(5, bytemuck::Zeroable::zeroed());
        mesh.indices = vec![4, 2, 3, 2, 1, 0, 3, 1, 4, 1, 2, 4];
        mesh.texture_library = vec!["slab.tga".into(), "roof.tga".into()];
        mesh.per_pass_stage_texture_ids = vec![vec![vec![1, 0, 1, u32::MAX]]];
        let parts = texture_parts(&mesh, Some("fallback.tga"));
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].texture, Some("roof.tga"));
        assert_eq!(parts[0].vertices, [4, 2, 3, 1]);
        assert_eq!(parts[0].indices, [0, 1, 2, 2, 3, 0]);
        assert_eq!(parts[1].texture, Some("slab.tga"));
        assert_eq!(parts[1].vertices, [2, 1, 0]);
        assert_eq!(parts[2].texture, None);
        mesh.per_pass_stage_texture_ids = vec![vec![vec![1]]];
        let single = texture_parts(&mesh, None);
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].texture, Some("roof.tga"));
        assert_eq!(single[0].indices, mesh.indices);
        mesh.texture_library[1] = "LAKEDUSK.tga".into();
        let reflective = texture_parts(&mesh, Some("warehouse.tga"));
        assert_eq!(reflective[0].texture, Some("warehouse.tga"));
    }
}
