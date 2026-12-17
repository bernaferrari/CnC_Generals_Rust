//! C++-matching terrain scorch buffer + GPU mesh bake.
//!
//! Oracle:
//! - `BaseHeightMapRenderObjClass::addScorch` (BaseHeightMap.cpp:2020)
//! - `BaseHeightMapRenderObjClass::updateScorches` (BaseHeightMap.cpp:1881)
//! - `W3DGameClient::addScorch` → `TheTerrainRenderObject->addScorch`
//!
//! FXList `TerrainScorchFXNugget` and GameLogic `TheGameClient->addScorch`
//! land here instead of a generic timed decal.

use crate::terrain::textures::FLIPPED_MASK;
use generals_sim::terrain::{MAP_HEIGHT_SCALE, MAP_XY_FACTOR};
pub use generals_game_domain::terrain::ScorchMark;

fn height_map_cell_flip(map: &crate::terrain::height_map::HeightMap, x: i32, y: i32) -> bool {
    if x < 0 || y < 0 {
        return false;
    }
    let idx = (y as u32 as usize)
        .saturating_mul(map.width as usize)
        .saturating_add(x as u32 as usize);
    if let Some(&ndx) = map.cliff_info_ndxes.get(idx) {
        if ndx > 0 {
            if let Some(info) = map.cliff_info.get(ndx as usize) {
                if info.flip {
                    return true;
                }
            }
        }
    }
    let blend_ndx = map.blend_tile_ndxes.get(idx).copied().unwrap_or(0);
    if blend_ndx > 0 {
        if let Some(tile) = map.blended_tiles.get(blend_ndx as usize) {
            return (tile.inverted & FLIPPED_MASK) != 0;
        }
    }
    false
}

/// C++ `MAX_SCORCH_MARKS`.
pub const MAX_SCORCH_MARKS: usize = 500;
/// C++ `SCORCH_MARKS_IN_TEXTURE`.
pub const SCORCH_MARKS_IN_TEXTURE: i32 = 9;
/// C++ `SCORCH_PER_ROW`.
pub const SCORCH_PER_ROW: i32 = 3;
/// C++ `MAX_SCORCH_VERTEX`.
pub const MAX_SCORCH_VERTEX: usize = 8194;
/// C++ `MAX_SCORCH_INDEX`.
pub const MAX_SCORCH_INDEX: usize = 6 * 8194;
/// C++ `amtToFloat = MAP_HEIGHT_SCALE/10`.
pub const SCORCH_FLOAT_AMOUNT: f32 = MAP_HEIGHT_SCALE / 10.0;

/// C++ `BaseHeightMapRenderObjClass::updateScorches` static diffuse packing.
/// `REAL_TO_INT` truncates toward zero; the source does not clamp channels.
pub fn scorch_diffuse_bgra(ambient: [f32; 3], diffuse: [f32; 3]) -> u32 {
    let red = ((ambient[0] + diffuse[0] / 2.0) * 255.0) as i32 as u32;
    let green = ((ambient[1] + diffuse[1] / 2.0) * 255.0) as i32 as u32;
    let blue = ((ambient[2] + diffuse[2] / 2.0) * 255.0) as i32 as u32;
    blue | (green << 8) | (red << 16) | (255 << 24)
}

/// C++ `VertexFormatXYZDUV1` scorch vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScorchVertex {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub diffuse: u32,
    pub u1: f32,
    pub v1: f32,
    /// Presentation-only atlas cell and stable per-impact rotation/scale.
    pub(crate) variation: u32,
}

/// Baked scorch overlay (CPU mirror of `m_vertexScorch` / `m_indexScorch`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScorchGpuMesh {
    pub vertices: Vec<ScorchVertex>,
    pub indices: Vec<u16>,
}

/// Shared by airborne dirt and persistent ground marks. The numeric codes
/// occupy the upper three bits of the GPU variation lane (road.wgsl).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ImpactSurface {
    #[default]
    Soil,
    Turf,
    Sand,
    Snow,
    Stone,
    Concrete,
}

impl ImpactSurface {
    pub fn from_material(material: generals_sim::material::Material) -> Self {
        use generals_sim::material::Material;
        match material {
            Material::Snow => Self::Snow,
            Material::Turf => Self::Turf,
            Material::Sand => Self::Sand,
            Material::Stone => Self::Stone,
            Material::Concrete => Self::Concrete,
            _ => Self::Soil,
        }
    }

    pub fn from_tile(name: &str) -> Self {
        Self::from_material(generals_sim::material::Material::from_tile(name))
    }
}

/// Height + flip queries used by `updateScorches`.
pub trait ScorchHeightSource {
    fn impact_surface(&self, _x: f32, _y: f32) -> ImpactSurface {
        ImpactSurface::Soil
    }
    fn x_extent(&self) -> i32;
    fn y_extent(&self) -> i32;
    fn border_size(&self) -> i32;
    /// C++ `getClipHeight(x,y) * MAP_HEIGHT_SCALE` (clamped indices).
    fn clip_height_world(&self, x: i32, y: i32) -> f32;
    /// C++ `WorldHeightMap::getFlipState`.
    fn flip_state(&self, x: i32, y: i32) -> bool;
}

impl ScorchHeightSource for crate::terrain::height_map::HeightMap {
    fn x_extent(&self) -> i32 {
        self.width as i32
    }

    fn y_extent(&self) -> i32 {
        self.height as i32
    }

    fn border_size(&self) -> i32 {
        self.border_size
    }

    fn clip_height_world(&self, x: i32, y: i32) -> f32 {
        let max_x = self.width.saturating_sub(1);
        let max_y = self.height.saturating_sub(1);
        let cx = x.clamp(0, max_x as i32) as u32;
        let cy = y.clamp(0, max_y as i32) as u32;
        self.world_height_at_index(cx, cy)
    }

    fn flip_state(&self, x: i32, y: i32) -> bool {
        height_map_cell_flip(self, x, y)
    }
}

/// Live scorch list (C++ `m_scorches` + `m_numScorches` + `m_scorchesInBuffer`).
#[derive(Debug, Clone, Default)]
pub struct TerrainScorchBuffer {
    scorches: Vec<ScorchMark>,
    // Physical hits precede decal deduplication. Only the live native FX
    // adapter writes here. Loading authored decals does not ignite them.
    impacts: Vec<ScorchMark>,
    /// C++ `m_scorchesInBuffer`; `0` after add forces a rebuild.
    pub scorches_in_buffer: i32,
}

impl TerrainScorchBuffer {
    pub fn new() -> Self {
        Self {
            scorches: Vec::with_capacity(MAX_SCORCH_MARKS),
            impacts: Vec::new(),
            scorches_in_buffer: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.scorches.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scorches.is_empty()
    }

    pub fn marks(&self) -> &[ScorchMark] {
        &self.scorches
    }

    /// C++ `clearAllScorches`.
    pub fn clear(&mut self) {
        self.scorches.clear();
        self.impacts.clear();
        self.scorches_in_buffer = 0;
    }

    pub fn impact(&mut self, mark: ScorchMark) {
        self.impacts.push(mark);
        self.add_scorch(mark.location, mark.radius, mark.scorch_type);
    }

    pub fn finish_impacts(&mut self, output: &mut Vec<ScorchMark>) {
        output.clear();
        std::mem::swap(output, &mut self.impacts);
    }

    /// C++ `BaseHeightMapRenderObjClass::addScorch`.
    /// Returns `false` when the mark is treated as a duplicate.
    pub fn add_scorch(&mut self, location: [f32; 3], radius: f32, scorch_type: i32) -> bool {
        if self.scorches.len() >= MAX_SCORCH_MARKS {
            self.scorches.remove(0);
        }

        let limit = radius / 4.0;
        for existing in &self.scorches {
            if (existing.location[0] - location[0]).abs() < limit
                && (existing.location[1] - location[1]).abs() < limit
                && (radius - existing.radius).abs() < limit
                && existing.scorch_type == scorch_type
            {
                return false;
            }
        }

        self.scorches.push(ScorchMark {
            location,
            radius,
            scorch_type,
        });
        self.scorches_in_buffer = 0;
        true
    }

    /// C++ `updateScorches` vertex/index bake.
    pub fn update_scorches(
        &mut self,
        height: &dyn ScorchHeightSource,
        diffuse: u32,
    ) -> ScorchGpuMesh {
        if self.scorches.is_empty() {
            return ScorchGpuMesh::default();
        }

        let mut mesh = ScorchGpuMesh::default();
        self.scorches_in_buffer = 0;
        let border = height.border_size();
        let x_extent = height.x_extent();
        let y_extent = height.y_extent();

        for mark in self.scorches.iter().rev() {
            self.scorches_in_buffer += 1;
            let radius = mark.radius;
            let loc = mark.location;
            let mut ty = mark.scorch_type;
            if ty < 0 || ty >= SCORCH_MARKS_IN_TEXTURE {
                ty = 0;
            }

            let mut min_x = ((loc[0] - radius) / MAP_XY_FACTOR).floor() as i32;
            let mut min_y = ((loc[1] - radius) / MAP_XY_FACTOR).floor() as i32;
            if min_x < -border {
                min_x = -border;
            }
            if min_y < -border {
                min_y = -border;
            }
            let mut max_x = ((loc[0] + radius) / MAP_XY_FACTOR).ceil() as i32;
            let mut max_y = ((loc[1] + radius) / MAP_XY_FACTOR).ceil() as i32;
            max_x += 1;
            max_y += 1;
            if max_x > x_extent - border {
                max_x = x_extent - border;
            }
            if max_y > y_extent - border {
                max_y = y_extent - border;
            }

            let start_vertex = mesh.vertices.len();
            let columns = max_x.saturating_sub(min_x).max(0) as usize;
            let rows = max_y.saturating_sub(min_y).max(0) as usize;
            mesh.vertices.reserve(
                columns.saturating_mul(rows).min(MAX_SCORCH_VERTEX - start_vertex),
            );
            let u_offset = (ty % SCORCH_PER_ROW) as f32 * 1.5;
            let v_offset = (ty / SCORCH_PER_ROW) as f32 * 1.5;
            // Seed once per impact, independent of draw order and gameplay RNG.
            let mut seed = loc[0].to_bits().rotate_left(13) ^ loc[1].to_bits() ^ radius.to_bits().rotate_left(7);
            seed ^= seed >> 16;
            seed = seed.wrapping_mul(0x7feb_352d);
            seed ^= seed >> 15;
            let surface = height.impact_surface(loc[0], loc[1]);
            let variation = ((surface as u32) << 29) | ((seed << 4) & 0x1fff_ffff) | ty as u32;
            let diameter = 2.0 * radius;
            let atlas_width = SCORCH_PER_ROW as f32 + 1.0;
            for j in min_y..max_y {
                let y = j as f32 * MAP_XY_FACTOR;
                let v1 = (v_offset + 0.5 + (y - loc[1]) / diameter) / atlas_width;
                for i in min_x..max_x {
                    if mesh.vertices.len() >= MAX_SCORCH_VERTEX {
                        return mesh;
                    }
                    let the_z =
                        SCORCH_FLOAT_AMOUNT + height.clip_height_world(i + border, j + border);
                    let x = i as f32 * MAP_XY_FACTOR;
                    let u1 = (u_offset + 0.5 + (x - loc[0]) / diameter) / atlas_width;
                    mesh.vertices.push(ScorchVertex {
                        x,
                        y,
                        z: the_z,
                        diffuse,
                        u1,
                        v1,
                        variation,
                    });
                }
            }

            let stride = columns as u16;
            let index_count = rows.saturating_sub(1)
                .saturating_mul(columns.saturating_sub(1))
                .saturating_mul(6);
            mesh.indices.reserve(index_count.min(MAX_SCORCH_INDEX - mesh.indices.len()));
            if columns < 2 {
                continue;
            }
            for j in 0..(max_y - min_y - 1) {
                let row_base = start_vertex as u16 + (j as u16) * stride;
                let y_ndx = j + min_y + border;
                for i in 0..(max_x - min_x - 1) {
                    if mesh.indices.len() + 6 > MAX_SCORCH_INDEX {
                        return mesh;
                    }
                    let first = row_base + i as u16;
                    let second = first + 1;
                    let third = second + stride;
                    let fourth = first + stride;
                    let indices = if height.flip_state(i + min_x + border, y_ndx) {
                        [second, fourth, first, second, third, fourth]
                    } else {
                        [first, third, fourth, first, second, third]
                    };
                    mesh.indices.extend_from_slice(&indices);
                }
            }
        }

        mesh
    }
}

// Scorch marks belong to the receiving TerrainVisualSystem. Ownerless free
// helpers route through that visual owner; without one the operation is ephemeral.
fn with_scorch_buffer<R>(f: impl FnOnce(&mut TerrainScorchBuffer) -> R) -> R {
    if let Ok(mut guard) = crate::terrain::terrain_visual::get_terrain_visual() {
        if let Some(visual) = guard.as_mut() {
            return f(visual.scorches_mut());
        }
    }
    let mut ephemeral = TerrainScorchBuffer::new();
    f(&mut ephemeral)
}



/// C++ `GameClientRandomValue(SCORCH_1, SCORCH_4)` when FX type is `RANDOM` / `< 0`.
pub fn resolve_scorch_type(rng: &mut game_engine::common::random_value::RandomState, scorch: i32) -> i32 {
    if scorch < 0 {
        // SCORCH_1 = 0 ..= SCORCH_4 = 3 (GameType.h:70-75).
        crate::GameClientRandomValue!(rng, 0, 3)
    } else {
        scorch
    }
}

/// C++ `TheGameClient->addScorch(pos, radius, type)`.
pub fn add_terrain_scorch(location: [f32; 3], radius: f32, scorch_type: i32) -> bool {
    with_scorch_buffer(|buffer| buffer.add_scorch(location, radius, scorch_type))
}

pub fn clear_terrain_scorches() {
    with_scorch_buffer(TerrainScorchBuffer::clear);
}

pub fn terrain_scorch_marks() -> Vec<ScorchMark> {
    with_scorch_buffer(|buffer| buffer.marks().to_vec())
}

pub fn terrain_scorch_count() -> usize {
    with_scorch_buffer(|buffer| buffer.len())
}

/// C++ `m_scorchesInBuffer`. `0` after `addScorch` forces `updateScorches`.
pub fn terrain_scorches_in_buffer() -> i32 {
    with_scorch_buffer(|buffer| buffer.scorches_in_buffer)
}

/// Bake the live FX/GameClient scorch buffer against a height source.
pub fn bake_terrain_scorch_gpu_mesh(
    height: &dyn ScorchHeightSource,
    diffuse: u32,
) -> ScorchGpuMesh {
    with_scorch_buffer(|buffer| buffer.update_scorches(height, diffuse))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scorch_diffuse_uses_cpp_ambient_plus_half_primary_diffuse() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            scorch_diffuse_bgra([0.1, 0.2, 0.3], [0.2, 0.4, 0.6]),
            0xFF33_6699
        );
        // C++ packs unbounded channel ints directly: green over 255 bleeds
        // into the red byte instead of being clamped first.
        assert_eq!(
            scorch_diffuse_bgra([0.0, 1.1, 0.0], [0.0, 0.4, 0.0]),
            0xFF01_4B00
        );
    }

    struct MockHeight {
        flip: bool,
    }

    impl ScorchHeightSource for MockHeight {
        fn x_extent(&self) -> i32 {
            4
        }
        fn y_extent(&self) -> i32 {
            4
        }
        fn border_size(&self) -> i32 {
            0
        }
        fn clip_height_world(&self, _x: i32, _y: i32) -> f32 {
            0.0
        }
        fn flip_state(&self, _x: i32, _y: i32) -> bool {
            self.flip
        }
    }

    #[test]
    fn scorch_variation_is_per_impact_and_preserves_the_atlas_cell() {
        crate::test_support::ensure_ambient_host();
        let bake = |x| {
            let mut buffer = TerrainScorchBuffer::new();
            buffer.add_scorch([x, 10.0, 0.0], 15.0, 7);
            let mesh = buffer.update_scorches(&MockHeight { flip: false }, 0xFFFFFFFF);
            let variation = mesh.vertices[0].variation;
            assert_eq!(variation & 15, 7);
            assert!(mesh.vertices.iter().all(|v| v.variation == variation));
            variation
        };
        assert_eq!(bake(10.0), bake(10.0));
        assert_ne!(bake(10.0), bake(20.0));
    }

    struct PavedHeight;

    impl ScorchHeightSource for PavedHeight {
        fn impact_surface(&self, _x: f32, _y: f32) -> ImpactSurface {
            ImpactSurface::Concrete
        }
        fn x_extent(&self) -> i32 {
            4
        }
        fn y_extent(&self) -> i32 {
            4
        }
        fn border_size(&self) -> i32 {
            0
        }
        fn clip_height_world(&self, _x: i32, _y: i32) -> f32 {
            0.0
        }
        fn flip_state(&self, _x: i32, _y: i32) -> bool {
            false
        }
    }

    #[test]
    fn concrete_is_a_distinct_impact_surface_in_the_persistent_mark() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(ImpactSurface::from_tile("AsphaltRoad"), ImpactSurface::Concrete);
        assert_eq!(ImpactSurface::from_tile("PavedRoad"), ImpactSurface::Concrete);
        assert_eq!(ImpactSurface::from_material(generals_sim::material::Material::Concrete), ImpactSurface::Concrete);
        assert_eq!(ImpactSurface::from_tile("RockyCliff"), ImpactSurface::Stone);

        let bake = |height: &dyn ScorchHeightSource| {
            let mut buffer = TerrainScorchBuffer::new();
            buffer.add_scorch([10.0, 10.0, 0.0], 15.0, 7);
            buffer.update_scorches(height, 0xFFFFFFFF).vertices[0].variation
        };
        let soil = bake(&MockHeight { flip: false });
        let concrete = bake(&PavedHeight);
        assert_eq!(soil >> 29, ImpactSurface::Soil as u32);
        assert_eq!(concrete >> 29, ImpactSurface::Concrete as u32);
        assert_eq!(concrete & 0x1fff_ffff, soil & 0x1fff_ffff);
    }

    #[test]
    fn cell_flip_selects_cpp_scorch_diagonal_and_index_order() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = TerrainScorchBuffer::new();
        buffer.add_scorch([10.0, 10.0, 0.0], 20.0, 0);
        let unflipped = buffer.update_scorches(&MockHeight { flip: false }, 0xFFFFFFFF);
        buffer.scorches_in_buffer = 0;
        let flipped = buffer.update_scorches(&MockHeight { flip: true }, 0xFFFFFFFF);
        assert!(!unflipped.indices.is_empty());
        assert_eq!(unflipped.indices.len(), flipped.indices.len());
        assert_ne!(unflipped.indices, flipped.indices);
        // BaseHeightMap.cpp:1970-1988, with this fixture's row stride of 4.
        // Both diagonals preserve winding; the flip selects p1-p3 instead
        // of p0-p2. Assert both full triangles, not an unrelated index pair.
        assert_eq!(&unflipped.indices[..6], &[0, 5, 4, 0, 1, 5]);
        assert_eq!(&flipped.indices[..6], &[1, 4, 0, 1, 5, 4]);
    }

    #[test]
    fn height_map_reads_cliff_and_blend_flip_bits() {
        crate::test_support::ensure_ambient_host();
        let mut map = crate::terrain::height_map::HeightMap::new(4, 4, 10.0, 1.0);
        map.cliff_info.push(crate::terrain::height_map::TCliffInfo {
            flip: true,
            ..crate::terrain::height_map::TCliffInfo::default()
        });
        map.cliff_info_ndxes[1] = (map.cliff_info.len() - 1) as i16;
        assert!(height_map_cell_flip(&map, 1, 0));
        assert!(!height_map_cell_flip(&map, 0, 0));

        let mut blend = crate::terrain::textures::BlendTileInfo::new();
        blend.inverted = FLIPPED_MASK;
        map.blended_tiles
            .push(crate::terrain::textures::BlendTileInfo::new());
        map.blended_tiles.push(blend);
        map.blend_tile_ndxes[2] = 1;
        assert!(height_map_cell_flip(&map, 2, 0));
    }

    #[test]
    fn random_scorch_type_comes_from_seeded_client_stream() {
        crate::test_support::ensure_ambient_host();
        use game_engine::common::random_value::RandomState;

        // Explicit scorch types pass through untouched.
        assert_eq!(resolve_scorch_type(&mut Default::default(), 2), 2);

        // C++ FXList.cpp:433 draws GameClientRandomValue(SCORCH_1, SCORCH_4)
        // from the seeded client stream (RandomValue.cpp:353-371), so the same
        // seed must reproduce the same scorch. thread_rng was non-reproducible.
        let mut rng = RandomState::default();
        rng.seed_random(20260829);
        let first = resolve_scorch_type(&mut rng, -1);
        let mut rng = RandomState::default();
        rng.seed_random(20260829);
        let second = resolve_scorch_type(&mut rng, -1);

        assert!(
            (0..=3).contains(&first),
            "scorch {first} outside SCORCH_1..SCORCH_4"
        );
        assert_eq!(first, second);
    }
}


#[test]
fn physical_hits_survive_decal_deduplication_and_eviction() {
    let mut buffer = TerrainScorchBuffer::new();
    let hit = ScorchMark { location: [5., 9., 0.], radius: 2., scorch_type: 0 };
    for i in 0..MAX_SCORCH_MARKS {
        buffer.add_scorch([100. + i as f32, 0., 0.], 1., 0);
    }
    let mut batch = Vec::new();
    for n in [5, 0, 1] {
        for _ in 0..n { buffer.impact(hit); }
        buffer.finish_impacts(&mut batch);
        assert_eq!(batch, vec![hit; n]);
        assert_eq!(buffer.marks().iter().filter(|m| **m == hit).count(), 1);
    }
    buffer.impact(hit);
    buffer.clear();
    buffer.finish_impacts(&mut batch);
    assert!(batch.is_empty());
}
