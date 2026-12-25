// Included by `terrain_visual/impl_gpu.rs`: color/breeze/blend/surface helpers, height adapters, and road lighting batches.

fn rgba_f32_to_bgra_u32(color: [f32; 4]) -> u32 {
    let r = (color[0].clamp(0.0, 1.0) * 255.0) as u32;
    let g = (color[1].clamp(0.0, 1.0) * 255.0) as u32;
    let b = (color[2].clamp(0.0, 1.0) * 255.0) as u32;
    let a = (color[3].clamp(0.0, 1.0) * 255.0) as u32;
    b | (g << 8) | (r << 16) | (a << 24)
}

fn bgra_u32_to_rgba_f32(packed: u32) -> [f32; 4] {
    let b = (packed & 0xFF) as f32 / 255.0;
    let g = ((packed >> 8) & 0xFF) as f32 / 255.0;
    let r = ((packed >> 16) & 0xFF) as f32 / 255.0;
    let a = ((packed >> 24) & 0xFF) as f32 / 255.0;
    [r, g, b, a]
}

/// Live `GameClientRandomValue` stream for C++ `W3DTreeBuffer::updateSway`.
struct GameClientSwayRng<'a>(&'a mut game_engine::common::random_value::RandomState);

impl crate::terrain::TreeRandom for GameClientSwayRng<'_> {
    fn int_range(&mut self, min: i32, max: i32) -> i32 {
        self.0.next_int(min, max)
    }

    fn real_range(&mut self, min: f32, max: f32) -> f32 {
        self.0.next_real(min, max)
    }
}

/// C++ `TheScriptEngine->getBreezeInfo()`, or ScriptEngine reset defaults.
fn script_tree_breeze() -> crate::terrain::BreezeInfo {
    if let Ok(guard) = gamelogic::get_script_engine().read() {
        if let Some(engine) = guard.as_ref() {
            return tree_breeze_from_script(&engine.get_breeze_info());
        }
    }
    tree_breeze_from_script(&generals_sim::scripting::frame::BreezeInfo::new())
}

fn tree_breeze_from_script(
    info: &generals_sim::scripting::frame::BreezeInfo,
) -> crate::terrain::BreezeInfo {
    crate::terrain::BreezeInfo {
        breeze_version: i32::from(info.breeze_version),
        lean: info.lean,
        intensity: info.intensity,
        direction_vec: glam::Vec2::new(info.direction_vec[0], info.direction_vec[1]),
        randomness: info.randomness,
        breeze_period: i32::from(info.breeze_period.max(1)),
    }
}

fn height_map_cell_at_world(hm: &HeightMap, world_x: f32, world_z: f32) -> (i32, i32) {
    let max_x = hm.width.saturating_sub(1) as i32;
    let max_y = hm.height.saturating_sub(1) as i32;
    let scale = if hm.scale.abs() <= f32::EPSILON {
        1.0
    } else {
        hm.scale
    };
    let x = ((world_x / scale).floor() as i32 + hm.border_size).clamp(0, max_x);
    let y = ((world_z / scale).floor() as i32 + hm.border_size).clamp(0, max_y);
    (x, y)
}
/// C++ `WorldHeightMap::getAlphaUVData` (WorldHeightMap.cpp:2042-2134) corner
/// coverage table: 255 = the blend texture covers the corner, 0 = the base
/// texture shows. `BlendTileInfo.inverted` packs INVERTED_MASK 0x1 /
/// FLIPPED_MASK 0x2 (TileData.h:27-28). Returns the blend-texture coverage
/// (0..1) at the vertex sitting at fraction (fx, fy) inside the cell, with
/// corner 0=(x0,z0), 1=(x1,z0), 2=(x1,z1), 3=(x0,z1) matching the C++
/// U/V corner ordering. Edge gradients stand in for the alpha-edge texture
/// art (the diagonal alpha halves across the cell, flipped covers invert);
/// `longDiagonal` doubles the gradient so the blend spans the whole cell.
/// `customBlendEdgeClass >= 0` disables the alpha blend entirely (C++ :2023).
/// Cell corner (C++ vertex order 0..3: (x0,y0), (x1,y0), (x1,y1), (x0,y1))
/// of a vertex at fraction `(fx, fy)` inside its cell.
fn cell_corner(fx: f32, fy: f32) -> usize {
    match (fx > 0.5, fy > 0.5) {
        (false, false) => 0,
        (true, false) => 1,
        (true, true) => 2,
        (false, true) => 3,
    }
}

/// C++ `WorldHeightMap::getAlphaUVData` (WorldHeightMap.cpp:2042-2134): the
/// blend layer's per-corner alpha (0..1) and whether the cell's triangles
/// are split along the other diagonal (`needFlip`).
fn cpp_blend_corner_alpha(blend: &crate::terrain::textures::BlendTileInfo) -> ([f32; 4], bool) {
    use crate::terrain::textures::{FLIPPED_MASK, INVERTED_MASK};
    let inverted = blend.inverted & INVERTED_MASK != 0;
    let mut alpha = [0u8; 4];
    let mut flip = false;
    if blend.horiz != 0 {
        flip = blend.inverted & FLIPPED_MASK != 0;
        if inverted {
            alpha[0] = 255;
            alpha[3] = 255;
        } else {
            alpha[1] = 255;
            alpha[2] = 255;
        }
    }
    if blend.vert != 0 {
        flip = blend.inverted & FLIPPED_MASK != 0;
        if inverted {
            alpha[0] = 255;
            alpha[1] = 255;
        } else {
            alpha[2] = 255;
            alpha[3] = 255;
        }
    }
    if blend.right_diagonal != 0 {
        if inverted {
            alpha[1] = 255;
            if blend.long_diagonal != 0 {
                alpha[0] = 255;
                alpha[2] = 255;
            }
        } else {
            flip = true;
            alpha[2] = 255;
            if blend.long_diagonal != 0 {
                alpha[1] = 255;
                alpha[3] = 255;
            }
        }
    }
    if blend.left_diagonal != 0 {
        if inverted {
            flip = true;
            alpha[0] = 255;
            if blend.long_diagonal != 0 {
                alpha[1] = 255;
                alpha[3] = 255;
            }
        } else {
            alpha[3] = 255;
            if blend.long_diagonal != 0 {
                alpha[0] = 255;
                alpha[2] = 255;
            }
        }
    }
    if blend.custom_blend_edge_class >= 0 {
        alpha = [0; 4];
        flip = false;
    }
    (alpha.map(|a| f32::from(a) / 255.0), flip)
}

fn texture_class_index_from_ndx(
    packed_tile: u32,
    classes: &[TerrainSourceTileClass],
) -> Option<usize> {
    // packed_tile is already tileNdx>>2 (HeightMap::get_packed_terrain_tile_at_world).
    // C++ WorldHeightMap::getTextureClassFromNdx walks firstTile/numTiles;
    // tile 0 is a valid class when firstTile == 0.
    let tile = packed_tile as i32;
    for (idx, class) in classes.iter().enumerate() {
        if class.first_tile < 0 || class.num_tiles <= 0 {
            continue;
        }
        if tile >= class.first_tile && tile < class.first_tile.saturating_add(class.num_tiles) {
            return Some(idx);
        }
    }
    None
}

fn texture_matches_class_name(texture: &TerrainTexture, class_name: &str) -> bool {
    let class = class_name.trim();
    if class.is_empty() {
        return false;
    }
    if texture.name.eq_ignore_ascii_case(class) {
        return true;
    }
    let class_l = class.to_ascii_lowercase();
    let path = texture.diffuse_path.replace('\\', "/").to_ascii_lowercase();
    if path.contains(&class_l) {
        return true;
    }
    std::path::Path::new(&texture.diffuse_path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.eq_ignore_ascii_case(class))
}

/// Former four-vertices-per-cell layout, retained as a differential test
/// reference for the indexed ground mesh.
#[cfg(test)]
fn expand_cells_to_unique_vertices(
    vertices: &[TerrainVertex],
    indices: &[u32],
    colors: &[[f32; 4]],
) -> (Vec<TerrainVertex>, Vec<u32>, Vec<[f32; 4]>, Vec<[f32; 2]>) {
    let is_cell_list = indices.len() % 6 == 0
        && indices
            .chunks_exact(6)
            .all(|q| q[3] == q[0] && q[4] == q[2]);
    if !is_cell_list {
        let centers = vertices
            .iter()
            .map(|v| [v.position[0], v.position[2]])
            .collect();
        return (
            vertices.to_vec(),
            indices.to_vec(),
            colors.to_vec(),
            centers,
        );
    }
    let cells = indices.len() / 6;
    let mut out_vertices = Vec::with_capacity(cells * 4);
    let mut out_colors = Vec::with_capacity(cells * 4);
    let mut centers = Vec::with_capacity(cells * 4);
    let mut out_indices = Vec::with_capacity(indices.len());
    for quad in indices.chunks_exact(6) {
        let corners = [quad[0], quad[1], quad[2], quad[5]];
        let [Some(a), Some(b), Some(c), Some(d)] =
            corners.map(|index| vertices.get(index as usize).copied())
        else {
            continue;
        };
        let corner_vertices = [a, b, c, d];
        let center = corner_vertices.iter().fold([0.0f32; 2], |acc, v| {
            [acc[0] + v.position[0] * 0.25, acc[1] + v.position[2] * 0.25]
        });
        let base = u32::try_from(out_vertices.len()).unwrap_or(u32::MAX);
        for (&i, vertex) in corners.iter().zip(corner_vertices) {
            out_colors.push(colors.get(i as usize).copied().unwrap_or(vertex.color));
            out_vertices.push(vertex);
            centers.push(center);
        }
        out_indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (out_vertices, out_indices, out_colors, centers)
}

fn surface_channels(surface: crate::terrain::scorch_mesh::ImpactSurface) -> [f32; 4] {
    use crate::terrain::scorch_mesh::ImpactSurface::*;
    match surface {
        Sand => [1., 0., 0., 0.],
        Snow => [0., 1., 0., 0.],
        Stone => [0., 0., 1., 0.],
        Concrete => [0., 0., 0., 1.],
        Turf | Soil => [0.; 4],
    }
}

// A duplicated vertex gets the same cover on either side of a material
// batch or chunk seam. Calculate once at mesh upload, never per frame.
fn surface_corner(
    map: &HeightMap, surfaces: &[crate::terrain::scorch_mesh::ImpactSurface],
    tiles: &[Option<TileData>], p: [f32; 3],
) -> ([u8; 4], [u8; 4]) {
    use crate::terrain::scorch_mesh::ImpactSurface;
    let half = 0.5 * map.scale;
    let mut coverage = [0f32; 4];
    let mut natural = true;
    let mut authored = false;
    let mut sum = [0u16; 3];
    let mut green_min = 255;
    let mut green_max = -255;
    for dx in [-half, half] {
        for dz in [-half, half] {
            let (x, y) = height_map_cell_at_world(map, p[0] + dx, p[2] + dz);
            let id = (map.get_tile_index(x, y) >> 2).max(0) as usize;
            let surface = surfaces.get(id).copied().unwrap_or_default();
            let mut channels = surface_channels(surface);
            let layer = map.get_blend_tile_index(x, y);
            if layer > 0 && let Some(blend) = map.blended_tiles.get(layer as usize) {
                authored = true;
                let other = (blend.blend_ndx >> 2).max(0) as usize;
                let target = surface_channels(surfaces.get(other).copied().unwrap_or_default());
                let corner = cell_corner(u8::from(dx < 0.) as f32, u8::from(dz < 0.) as f32);
                let alpha = cpp_blend_corner_alpha(blend).0[corner];
                for (value, to) in channels.iter_mut().zip(target) {
                    *value += (to - *value) * alpha;
                }
            }
            for (total, weight) in coverage.iter_mut().zip(channels) {
                *total += weight;
            }
            if matches!(surface, ImpactSurface::Stone | ImpactSurface::Concrete) {
                natural = false;
                continue;
            }
            let Some(Some(tile)) = tiles.get(id) else {
                natural = false;
                continue;
            };
            // Even two quarters of one Grass class can depict bare soil
            // and lush foliage. Use their existing 1x1 mip to tell them apart.
            let bgra = tile.get_rgb_data_for_width(1);
            let green = i32::from(bgra[1]) - i32::from(bgra[2].max(bgra[0]));
            green_min = green_min.min(green);
            green_max = green_max.max(green);
            for k in 0..3 { sum[k] += u16::from(bgra[2 - k]); }
        }
    }
    let cover = coverage.map(|w| (w * (255. / 4.)).round() as u8);
    if !natural { return ([0; 4], cover); }
    // Never override a map-painted blend with the mean of unrelated neighbours.
    // On raw natural seams share the tint, including transitions without green.
    let strength = if authored {
        0
    } else if coverage[..2].iter().any(|&w| w > 0. && w < 4.) {
        255
    } else {
        ((green_max - green_min - 2) * 14).min(green_max * 24).clamp(0, 255)
    };
    ([(sum[0]/4) as u8, (sum[1]/4) as u8, (sum[2]/4) as u8, strength as u8], cover)
}

fn surface_at(
    map: &HeightMap,
    surfaces: &[crate::terrain::scorch_mesh::ImpactSurface],
    x: f32,
    y: f32,
) -> crate::terrain::scorch_mesh::ImpactSurface {
    surfaces.get(map.get_packed_terrain_tile_at_world(x, y) as usize)
        .copied().unwrap_or_default()
}

/// C++ WorldHeightMap caches primary getAlphaUVData's triangle orientation
/// for the receiver meshes (WorldHeightMap.cpp:2168–2181). Derive the same
/// orientation from the admitted map and classes so ground and overlays
/// agree, including after height edits and texture-class replacement.
struct TerrainReceiverHeight<'a> {
    map: &'a HeightMap,
    surfaces: &'a [crate::terrain::scorch_mesh::ImpactSurface],
    classes: &'a [TerrainSourceTileClass],
}

impl ScorchHeightSource for TerrainReceiverHeight<'_> {
    fn impact_surface(&self, x: f32, y: f32) -> crate::terrain::scorch_mesh::ImpactSurface {
        surface_at(self.map, self.surfaces, x, y)
    }

    fn x_extent(&self) -> i32 {
        self.map.x_extent()
    }

    fn y_extent(&self) -> i32 {
        self.map.y_extent()
    }

    fn border_size(&self) -> i32 {
        self.map.border_size()
    }

    fn clip_height_world(&self, x: i32, y: i32) -> f32 {
        self.map.clip_height_world(x, y)
    }

    fn flip_state(&self, x: i32, y: i32) -> bool {
        let blend_index = self.map.get_blend_tile_index(x, y);
        let blend = (blend_index > 0)
            .then(|| self.map.blended_tiles.get(blend_index as usize))
            .flatten();
        let tile = blend.map_or_else(|| self.map.get_tile_index(x, y), |info| info.blend_ndx as i16);
        authored_cell_flip(self.map, self.classes, x, y, tile, blend)
    }
}

struct TerrainScorchHeight<'a> {
    ground: TerrainReceiverHeight<'a>,
    road_surfaces: &'a RoadImpactSurfaces,
}

impl ScorchHeightSource for TerrainScorchHeight<'_> {
    fn impact_surface(&self, x: f32, y: f32) -> crate::terrain::scorch_mesh::ImpactSurface {
        self.road_surfaces
            .at(x, y)
            .unwrap_or_else(|| self.ground.impact_surface(x, y))
    }

    fn x_extent(&self) -> i32 {
        self.ground.x_extent()
    }

    fn y_extent(&self) -> i32 {
        self.ground.y_extent()
    }

    fn border_size(&self) -> i32 {
        self.ground.border_size()
    }

    fn clip_height_world(&self, x: i32, y: i32) -> f32 {
        self.ground.clip_height_world(x, y)
    }

    fn flip_state(&self, x: i32, y: i32) -> bool {
        self.ground.flip_state(x, y)
    }
}

fn authored_cell_flip(
    hm: &HeightMap,
    classes: &[TerrainSourceTileClass],
    x: i32,
    y: i32,
    tile: i16,
    blend: Option<&crate::terrain::textures::BlendTileInfo>,
) -> bool {
    let flip = blend.is_some_and(|blend| cpp_blend_corner_alpha(blend).1);
    let stretched = class_tile_stretched(hm, classes, x, y, tile);
    if !stretched {
        return flip;
    }
    let h0 = hm.get_raw_height(x, y) as i32;
    let h1 = hm.get_raw_height(x + 1, y) as i32;
    let h2 = hm.get_raw_height(x + 1, y + 1) as i32;
    let h3 = hm.get_raw_height(x, y + 1) as i32;
    (h0 - h2).abs() > (h1 - h3).abs()
}

/// Whether getUVForTileIndex returned TRUE, rather than merely having
/// produced UV coordinates. A missing source class cannot be stretched.
fn class_tile_stretched(hm: &HeightMap, classes: &[TerrainSourceTileClass], x: i32, y: i32, tile: i16) -> bool {
    let packed = ((tile as i32 >> 2).max(0)) as u32;
    if texture_class_index_from_ndx(packed, classes).is_none() {
        return false;
    }
    match cliff_info_for_tile(hm, classes, x, y, tile) {
        Some((info, _)) => info.flip,
        None => hm.get_uv_for_tile_index((y * hm.width as i32 + x) as usize, tile, false).stretched,
    }
}

/// An authored cliff applies to every tile in its texture class, not just
/// the exact source tile (WorldHeightMap.cpp:1724-1751).
fn cliff_info_for_tile<'a>(
    hm: &'a HeightMap,
    classes: &[TerrainSourceTileClass],
    x: i32,
    y: i32,
    tile: i16,
) -> Option<(&'a crate::terrain::TCliffInfo, usize)> {
    if !hm.adjust_cliff_textures { return None; }
    let index = hm.cliff_info_ndxes.get((y * hm.width as i32 + x) as usize).copied()?;
    if index <= 0 { return None; }
    let info = hm.cliff_info.get(index as usize)?;
    let tile_class = texture_class_index_from_ndx((i32::from(tile) >> 2).max(0) as u32, classes)?;
    let cliff_class = texture_class_index_from_ndx((info.tile_index >> 2).max(0) as u32, classes)?;
    (tile_class == cliff_class).then_some((info, tile_class))
}

/// C++ `loadSetting` packs `RGBAColorInt` as A<<24 | R<<16 | G<<8 | B.
fn pack_water_rgba_int(color: (f32, f32, f32, f32)) -> u32 {
    let r = color.0.round().clamp(0.0, 255.0) as u32;
    let g = color.1.round().clamp(0.0, 255.0) as u32;
    let b = color.2.round().clamp(0.0, 255.0) as u32;
    let a = color.3.round().clamp(0.0, 255.0) as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}

/// Keep the full GPU batch and authored triangle order, but bound CPU lighting
/// to small contiguous stretches of road. A flash near one end of a highway
/// should not relight every vertex on the map.
struct RoadVertexLighting {
    vertices: Vec<RoadVertex>,
    static_diffuse: Vec<u32>,
    spans: Vec<RoadLightSpan>,
}

struct RoadLightSpan {
    bounds: Option<(Vec2, Vec2)>,
    lit: bool,
}

impl RoadLightSpan {
    fn new(vertices: &[RoadVertex]) -> Self {
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for vertex in vertices {
            let point = Vec2::new(vertex.position[0], vertex.position[2]);
            if !point.is_finite() {
                return Self { bounds: None, lit: false };
            }
            min = min.min(point);
            max = max.max(point);
        }
        Self { bounds: Some((min, max)), lit: false }
    }

    fn intersects(&self, light: &DisplayDynamicLight) -> bool {
        // Same inclusive XY rejection as do_road_dynamic_light.
        light.enabled && light.far_attenuation && self.bounds.is_none_or(|(min, max)| {
            let [x, y, _] = light.pos;
            let radius = light.far_atten_end;
            !(x - radius > max.x || x + radius < min.x
                || y - radius > max.y || y + radius < min.y)
        })
    }
}

impl RoadVertexLighting {
    const SPAN: usize = 32;

    fn new(vertices: Vec<RoadVertex>) -> Self {
        Self {
            static_diffuse: vertices.iter().map(|vertex| vertex.diffuse).collect(),
            spans: vertices.chunks(Self::SPAN).map(RoadLightSpan::new).collect(),
            vertices,
        }
    }

    fn relight(&mut self, lights: &[DisplayDynamicLight]) -> bool {
        let mut changed = false;
        for ((vertices, bases), span) in self.vertices.chunks_mut(Self::SPAN)
            .zip(self.static_diffuse.chunks(Self::SPAN))
            .zip(&mut self.spans)
        {
            let active = lights.iter().any(|light| span.intersects(light));
            if !active && !span.lit {
                continue;
            }
            // Visit a previously lit span once more when the last light leaves.
            span.lit = false;
            for (vertex, &base) in vertices.iter_mut().zip(bases) {
                let [x, z, y] = vertex.position;
                let diffuse = if active {
                    super::w3d_overlay_mesh::do_road_dynamic_light([x, y, z], base, lights)
                } else {
                    base
                };
                span.lit |= diffuse != base;
                if diffuse != vertex.diffuse {
                    changed = true;
                    vertex.diffuse = diffuse;
                    vertex.color = super::w3d_overlay_mesh::unpack_bgra_rgb(diffuse);
                }
            }
        }
        changed
    }
}

/// Combine contiguous material runs without changing the triangle order of
/// translucent road sections. The color and shroud passes replay these buffers.
struct RoadMeshBatches<'a> {
    device: &'a wgpu::Device,
    lights: &'a [DisplayDynamicLight],
    meshes: Vec<GpuLitRoadMesh>,
    vertices: Vec<RoadVertex>,
    indices: Vec<u32>,
    texture_name: String,
    diffuse_mode: RoadDiffuseMode,
    vertex_limit: usize,
    index_limit: usize,
}

impl<'a> RoadMeshBatches<'a> {
    fn new(device: &'a wgpu::Device, lights: &'a [DisplayDynamicLight]) -> Self {
        let max_bytes = device.limits().max_buffer_size;
        let element_limit = |size: u64| (max_bytes / size).min(u64::from(u32::MAX)) as usize;
        Self {
            device,
            lights,
            meshes: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            texture_name: String::new(),
            diffuse_mode: RoadDiffuseMode::Compatibility,
            vertex_limit: element_limit(std::mem::size_of::<RoadVertex>() as u64),
            index_limit: element_limit(std::mem::size_of::<u32>() as u64),
        }
    }

    fn append(
        &mut self,
        texture_name: &str,
        diffuse_mode: RoadDiffuseMode,
        vertices: &[RoadVertex],
        indices: impl ExactSizeIterator<Item = u32>,
    ) {
        if !self.vertices.is_empty()
            && (!self.texture_name.eq_ignore_ascii_case(texture_name)
                || self.diffuse_mode != diffuse_mode
                || self.vertices.len().saturating_add(vertices.len()) > self.vertex_limit
                || self.indices.len().saturating_add(indices.len()) > self.index_limit)
        {
            self.flush();
        }
        if self.vertices.is_empty() {
            self.texture_name = texture_name.to_owned();
            self.diffuse_mode = diffuse_mode;
        }
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(vertices);
        self.indices.extend(indices.map(|index| base + index));
    }

    fn flush(&mut self) {
        if self.vertices.is_empty() || self.indices.is_empty() {
            return;
        }
        let mut lighting = RoadVertexLighting::new(std::mem::take(&mut self.vertices));
        lighting.relight(self.lights);
        if let Some(mut draw) = TerrainVisualImpl::upload_overlay_mesh(
            self.device,
            "Road Mesh",
            &lighting.vertices,
            &self.indices,
        ) {
            draw.set_texture_name(std::mem::take(&mut self.texture_name));
            draw.diffuse_mode = self.diffuse_mode;
            self.meshes.push(GpuLitRoadMesh { draw, lighting, relight_slots: [None, None], relight_slot: 0 });
        }
        self.indices.clear();
    }

    fn finish(mut self) -> Vec<GpuLitRoadMesh> {
        self.flush();
        self.meshes
    }
}

/// Resolve the exact Roads.ini texture for a map road or bridge. Synthetic
/// joins carry the source RoadTypeId, so they keep the same source art.
fn authored_road_texture_name<'a>(
    road_name: &str,
    metadata: Option<&str>,
    roads: &'a game_engine::common::ini::ini_road::TerrainRoadPresentation,
) -> &'a str {
    let road_type_id = metadata.and_then(|metadata| {
        metadata
            .split_whitespace()
            .find_map(|part| part.strip_prefix("RoadTypeId="))
            .and_then(|value| value.parse::<u32>().ok())
    });
    roads
        .roads
        .iter()
        .find(|road| road.name.eq_ignore_ascii_case(road_name))
        .or_else(|| road_type_id.and_then(|id| roads.roads.iter().find(|road| road.id == id)))
        .or_else(|| {
            roads
                .bridges
                .iter()
                .find(|bridge| bridge.name.eq_ignore_ascii_case(road_name))
        })
        .map(|road| road.texture.as_str().trim())
        .unwrap_or_default()
}

/// Classify opaque cells inside one texture batch without duplicating the
/// mesh. The normal thresholds leave room for interpolation error around
/// the shader's side projection (0.19) and outcrop (1 - 0.035) cutoffs.
fn partition_top_cells(vertices: &[TerrainVertex], indices: &mut [u32]) -> u32 {
    let mut end = 0;
    // A triangle list may end with a single face. Leave it in the general batch.
    for start in (0..indices.len() / 6 * 6).step_by(6) {
        let cell = &indices[start..start + 6];
        if cell.iter().all(|&index| {
            let Some(v) = vertices.get(index as usize) else { return false };
            let [x, y, z] = v.normal;
            x.abs() <= 0.18 && z.abs() <= 0.18 && y >= 0.97
        }) {
            if start != end {
                let (before, after) = indices.split_at_mut(start);
                before[end..end + 6].swap_with_slice(&mut after[..6]);
            }
            end += 6;
        }
    }
    end as u32
}
