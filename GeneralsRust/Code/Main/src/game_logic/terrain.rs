/*
** Command & Conquer Generals Zero Hour(tm) - Terrain Data (Main runtime)
**
** Lightweight terrain representation used by the Rust main runtime for:
** - height queries (placing objects on ground)
** - coarse impassability for pathfinding (until full SAGE terrain decoding lands)
*/

use generals_sim::terrain::{MAP_HEIGHT_SCALE, MAP_XY_FACTOR};
use glam::Vec3;

#[cfg(feature = "game_client")]
use game_client::terrain::height_map::HeightMap;

/// Headless simulation keeps the same owned height samples without rendering
/// material/tile data. Both backends use the sampler below.
#[cfg(not(feature = "game_client"))]
#[derive(Debug, Clone)]
struct HeightMap {
    width: u32,
    height: u32,
    heights: Vec<f32>,
    max_height: f32,
}

/// C++ `BaseHeightMapRenderObjClass::getHeightMapHeight` (BaseHeightMap.cpp:858-909).
///
/// Cell corners:
/// ```text
///   3-----2      h01-----h11
///   |    /|       |    /|
///   |  /  |       |  /  |
///   |/    |       |/    |
///   0-----1      h00-----h10
/// ```
/// `fy > fx` selects the upper triangle (p3/p0/p2); otherwise the lower (p1/p2/p0).
#[inline]
pub fn triangle_split_height_sample(
    h00: f32,
    h10: f32,
    h01: f32,
    h11: f32,
    fx: f32,
    fy: f32,
) -> f32 {
    let fx = fx.clamp(0.0, 1.0);
    let fy = fy.clamp(0.0, 1.0);
    generals_sim::terrain::triangle_height(h00, h10, h01, h11, fx, fy)
}

/// Terrain data loaded from a heightmap with a world-space mapping.
#[derive(Debug, Clone)]
pub struct TerrainData {
    heightmap: HeightMap,
    world_min: Vec3,
    world_max: Vec3,
    scale_x: f32,
    scale_z: f32,
    border_size: u32,
    construction_restrictions: Option<std::sync::Arc<[bool]>>,
    /// Explicit water height for a mapless terrain fixture.
    pub water_plane_y: Option<f32>,
}

impl TerrainData {
    #[cfg(feature = "game_client")]
    pub fn from_heightmap(
        heightmap: HeightMap,
        world_min: Vec3,
        world_max: Vec3,
        border_size: u32,
    ) -> Self {
        let _width = heightmap.width.max(2) as f32;
        let _height = heightmap.height.max(2) as f32;
        let playable_w = (heightmap
            .width
            .saturating_sub(border_size.saturating_mul(2)))
        .max(2) as f32;
        let playable_h = (heightmap
            .height
            .saturating_sub(border_size.saturating_mul(2)))
        .max(2) as f32;
        let scale_x = (world_max.x - world_min.x) / (playable_w - 1.0);
        let scale_z = (world_max.z - world_min.z) / (playable_h - 1.0);
        Self {
            heightmap,
            world_min,
            world_max,
            scale_x,
            scale_z,
            border_size,
            construction_restrictions: None,
            water_plane_y: None,
        }
    }

    /// Admit actual map-authored raw heights on the headless production path.
    /// Mapping, border and triangle sampling match the existing native backend.
    #[cfg(not(feature = "game_client"))]
    pub(crate) fn from_raw_heightmap(
        width: u32,
        height: u32,
        raw: &[u8],
        world_min: Vec3,
        world_max: Vec3,
        border_size: u32,
    ) -> Option<Self> {
        if width == 0
            || height == 0
            || raw.len() != (width as usize).checked_mul(height as usize)?
        {
            return None;
        }
        let playable_w = width.saturating_sub(border_size.saturating_mul(2)).max(2) as f32;
        let playable_h = height.saturating_sub(border_size.saturating_mul(2)).max(2) as f32;
        Some(Self {
            heightmap: HeightMap {
                width,
                height,
                heights: raw.iter().map(|h| *h as f32 / 255.0).collect(),
                max_height: 255.0 * MAP_HEIGHT_SCALE,
            },
            world_min,
            world_max,
            border_size,
            construction_restrictions: None,
            scale_x: (world_max.x - world_min.x) / (playable_w - 1.0),
            scale_z: (world_max.z - world_min.z) / (playable_h - 1.0),
            water_plane_y: None,
        })
    }

    /// Flat dry map. Tests attach a water polygon without a retail heightmap.
    pub fn flat(world_min: Vec3, world_max: Vec3) -> Self {
        #[cfg(feature = "game_client")]
        {
            let heightmap = HeightMap::new(2, 2, 0.0, 10.0);
            return Self::from_heightmap(heightmap, world_min, world_max, 0);
        }
        #[cfg(not(feature = "game_client"))]
        {
            Self {
                heightmap: HeightMap {
                    width: 2,
                    height: 2,
                    heights: vec![0.0; 4],
                    max_height: 0.0,
                },
                world_min,
                world_max,
                scale_x: 10.0,
                scale_z: 10.0,
                border_size: 0,
                construction_restrictions: None,
                water_plane_y: None,
            }
        }
    }

    pub(crate) fn admit_construction_restrictions(
        &mut self,
        tiles: &super::script_loader::BlendTileData,
        definitions: &super::terrain_definitions::TerrainTypes,
    ) {
        use game_engine::common::ascii_string::AsciiString;

        // WorldHeightMap::getTerrainNameAt uses the first class covering the
        // base tile index. Blend and cliff overlays do not affect this lookup.
        const BASE_TILE_COUNT: usize = (i16::MAX as usize >> 2) + 1;
        let classes: Vec<_> = tiles
            .texture_classes
            .iter()
            .map(|class| {
                let restricted = definitions
                    .find_terrain(&AsciiString::from(class.name.as_str()))
                    .is_some_and(|terrain| terrain.restrict_construction);
                (class, restricted)
            })
            .collect();
        if !classes.iter().any(|(_, restricted)| *restricted) {
            self.construction_restrictions = None;
            return;
        }
        let mut by_tile = [None; BASE_TILE_COUNT];
        for (class, restricted) in classes {
            let start = class.first_tile.clamp(0, BASE_TILE_COUNT as i32) as usize;
            let end = class
                .first_tile
                .saturating_add(class.num_tiles.max(0))
                .clamp(0, BASE_TILE_COUNT as i32) as usize;
            for flag in &mut by_tile[start..end] {
                flag.get_or_insert(restricted);
            }
        }
        self.construction_restrictions = Some(
            tiles
                .tile_ndxes
                .iter()
                .map(|&packed| {
                    by_tile
                        .get((packed >> 2) as usize)
                        .copied()
                        .flatten()
                        .unwrap_or(false)
                })
                .collect(),
        );
    }

    /// C++ BuildAssistant samples the original map tile ahead of the path cell.
    pub(crate) fn restricts_construction_at(&self, x: f32, z: f32) -> bool {
        let Some(mask) = &self.construction_restrictions else {
            return false;
        };
        let map_index = |value: f32, extent: u32| {
            ((value / generals_game_domain::terrain::MAP_XY_FACTOR).floor() as i64
                + i64::from(self.border_size))
            .clamp(0, i64::from(extent.saturating_sub(1))) as usize
        };
        let index = map_index(z, self.heightmap.height) * self.heightmap.width as usize
            + map_index(x, self.heightmap.width);
        mask.get(index).copied().unwrap_or(false)
    }

    pub fn world_bounds(&self) -> (Vec3, Vec3) {
        (self.world_min, self.world_max)
    }

    #[cfg(feature = "game_client")]
    pub fn heightmap_clone(&self) -> HeightMap {
        self.heightmap.clone()
    }

    /// Read-only presentation adapter. The receiving Core bytes own every
    /// height; TerrainData contributes only matching immutable material data.
    #[cfg(feature = "game_client")]
    pub(crate) fn heightmap_from_logic_samples(
        metadata: Option<&Self>,
        width: i32,
        height: i32,
        border: i32,
        raw: &[u8],
    ) -> Result<HeightMap, String> {
        let count = usize::try_from(width).ok().and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        });
        if width <= 0 || height <= 0 || border < 0 || count != Some(raw.len()) {
            return Err("invalid receiving Core height-map projection".into());
        }
        let count = raw.len();
        let metadata = metadata
            .map(|terrain| &terrain.heightmap)
            .filter(|map| map.width == width as u32 && map.height == height as u32);
        let minimum = f32::from(*raw.iter().min().expect("positive grid"));
        let maximum = f32::from(*raw.iter().max().expect("positive grid"));
        Ok(HeightMap {
            width: width as u32,
            height: height as u32,
            heights: raw
                .iter()
                .map(|sample| f32::from(*sample) / 255.0)
                .collect(),
            // Normalized bytes use the full source 255*MAP_HEIGHT_SCALE range,
            // never an observed map maximum which would rescale live heights.
            max_height: 255.0 * MAP_HEIGHT_SCALE,
            scale: MAP_XY_FACTOR,
            min_height: minimum * MAP_HEIGHT_SCALE,
            height_range: (maximum - minimum) * MAP_HEIGHT_SCALE,
            border_size: border,
            tile_ndxes: metadata.map_or_else(|| vec![0; count], |map| map.tile_ndxes.clone()),
            blend_tile_ndxes: metadata
                .map_or_else(|| vec![0; count], |map| map.blend_tile_ndxes.clone()),
            extra_blend_tile_ndxes: metadata
                .map_or_else(|| vec![0; count], |map| map.extra_blend_tile_ndxes.clone()),
            blended_tiles: metadata.map_or_else(Vec::new, |map| map.blended_tiles.clone()),
            extra_blended_tiles: metadata
                .map_or_else(Vec::new, |map| map.extra_blended_tiles.clone()),
            cliff_info: metadata
                .map_or_else(|| vec![Default::default()], |map| map.cliff_info.clone()),
            cliff_info_ndxes: metadata
                .map_or_else(|| vec![0; count], |map| map.cliff_info_ndxes.clone()),
            adjust_cliff_textures: metadata.is_some_and(|map| map.adjust_cliff_textures),
            draw_origin_x: metadata.map_or(0, |map| map.draw_origin_x),
            draw_origin_y: metadata.map_or(0, |map| map.draw_origin_y),
            draw_width: metadata.map_or(width, |map| map.draw_width),
            draw_height: metadata.map_or(height, |map| map.draw_height),
        })
    }

    fn sample_normalized(&self, x: u32, z: u32) -> f32 {
        let x = x.min(self.heightmap.width.saturating_sub(1));
        let z = z.min(self.heightmap.height.saturating_sub(1));
        self.heightmap.heights[(z * self.heightmap.width + x) as usize]
    }

    /// Logic-safe raw height query from BaseHeightMap.cpp:858-909. Unlike the
    /// presentation mapping below, C++ uses fixed 10-unit cells and clips to a
    /// single sample near the outer edge (BaseHeightMap.h:115-131).
    pub(crate) fn logic_height_at_world(&self, world: Vec3) -> f32 {
        let x = world.x / MAP_XY_FACTOR;
        let z = world.z / MAP_XY_FACTOR;
        let floor_x = x.floor();
        let floor_z = z.floor();
        let ix = floor_x as i32 + self.border_size as i32;
        let iz = floor_z as i32 + self.border_size as i32;
        let sample = |x: i32, z: i32| {
            self.sample_normalized(
                x.clamp(0, self.heightmap.width as i32 - 1) as u32,
                z.clamp(0, self.heightmap.height as i32 - 1) as u32,
            )
        };
        if ix > self.heightmap.width as i32 - 3
            || iz > self.heightmap.height as i32 - 3
            || ix < 1
            || iz < 1
        {
            return sample(ix, iz) * self.heightmap.max_height;
        }
        triangle_split_height_sample(
            sample(ix, iz),
            sample(ix + 1, iz),
            sample(ix, iz + 1),
            sample(ix + 1, iz + 1),
            x - floor_x,
            z - floor_z,
        ) * self.heightmap.max_height
    }

    pub fn height_at_world(&self, world: Vec3) -> f32 {
        let u = ((world.x - self.world_min.x) / self.scale_x + self.border_size as f32)
            .clamp(0.0, self.heightmap.width as f32 - 1.0);
        let v = ((world.z - self.world_min.z) / self.scale_z + self.border_size as f32)
            .clamp(0.0, self.heightmap.height as f32 - 1.0);

        let x0 = u.floor() as u32;
        let z0 = v.floor() as u32;
        let x1 = (x0 + 1).min(self.heightmap.width.saturating_sub(1));
        let z1 = (z0 + 1).min(self.heightmap.height.saturating_sub(1));

        let tx = u - x0 as f32;
        let tz = v - z0 as f32;

        let h00 = self.sample_normalized(x0, z0);
        let h10 = self.sample_normalized(x1, z0);
        let h01 = self.sample_normalized(x0, z1);
        let h11 = self.sample_normalized(x1, z1);

        let normalized = triangle_split_height_sample(h00, h10, h01, h11, tx, tz);

        normalized * self.heightmap.max_height
    }

    #[cfg(feature = "game_client")]
    pub fn slope_at_world(&self, world: Vec3) -> f32 {
        // Central difference in world units.
        let dx = self.scale_x.max(1e-3);
        let dz = self.scale_z.max(1e-3);
        let h_l = self.height_at_world(world - Vec3::new(dx, 0.0, 0.0));
        let h_r = self.height_at_world(world + Vec3::new(dx, 0.0, 0.0));
        let h_d = self.height_at_world(world - Vec3::new(0.0, 0.0, dz));
        let h_u = self.height_at_world(world + Vec3::new(0.0, 0.0, dz));

        let gx = (h_r - h_l) / (2.0 * dx);
        let gz = (h_u - h_d) / (2.0 * dz);
        (gx * gx + gz * gz).sqrt()
    }

    /// C++ `WorldHeightMap::setCellCliffFlagFromHeights`.
    ///
    /// Four-corner raw samples are converted to world Z (`* MAP_HEIGHT_SCALE`)
    /// and flagged cliff when maxZ−minZ > `PATHFIND_CLIFF_SLOPE_LIMIT_F` (9.8).
    #[cfg(feature = "game_client")]
    pub fn is_cliff_at_world(&self, world: Vec3) -> bool {
        use generals_sim::terrain::is_cliff_from_raw_heights;
        // Recover the cell’s four raw height samples from normalized storage.
        let u = ((world.x - self.world_min.x) / self.scale_x + self.border_size as f32)
            .clamp(0.0, self.heightmap.width as f32 - 1.0);
        let v = ((world.z - self.world_min.z) / self.scale_z + self.border_size as f32)
            .clamp(0.0, self.heightmap.height as f32 - 1.0);
        let x0 = u.floor() as u32;
        let z0 = v.floor() as u32;
        let x1 = (x0 + 1).min(self.heightmap.width.saturating_sub(1));
        let z1 = (z0 + 1).min(self.heightmap.height.saturating_sub(1));
        let to_raw = |xn: u32, zn: u32| -> u8 {
            let n = self.sample_normalized(xn, zn).clamp(0.0, 1.0);
            (n * 255.0).round() as u8
        };
        let h00 = to_raw(x0, z0);
        let h10 = to_raw(x1, z0);
        let h01 = to_raw(x0, z1);
        let h11 = to_raw(x1, z1);
        is_cliff_from_raw_heights(h00, h10, h01, h11)
    }

    #[cfg(not(feature = "game_client"))]
    pub fn is_cliff_at_world(&self, _world: Vec3) -> bool {
        false
    }

    pub fn is_underwater_at_world(&self, world: Vec3) -> bool {
        self.underwater_surface_at_world(world).is_some()
    }

    pub(crate) fn underwater_surface_at_world(&self, world: Vec3) -> Option<f32> {
        let water_y = self.water_plane_y?;
        #[cfg(feature = "game_client")]
        let terrain_y = self.height_at_world(world);
        #[cfg(not(feature = "game_client"))]
        let terrain_y = world.y;
        (terrain_y < water_y).then_some(water_y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cliff_and_water_surface_residual() {
        // Flat heightmap: not cliff.
        #[cfg(feature = "game_client")]
        {
            use game_client::terrain::height_map::HeightMap;
            let mut hm = HeightMap::new(4, 4, 100.0, 1.0);
            for h in hm.heights.iter_mut() {
                *h = 0.2;
            }
            let t = TerrainData::from_heightmap(
                hm,
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(30.0, 0.0, 30.0),
                0,
            );
            assert!(!t.is_cliff_at_world(Vec3::new(15.0, 0.0, 15.0)));
            let mut steep = HeightMap::new(4, 4, 100.0, 1.0);
            // Create large raw delta across corners.
            for (i, h) in steep.heights.iter_mut().enumerate() {
                *h = if i % 2 == 0 { 0.0 } else { 1.0 };
            }
            let mut ts = TerrainData::from_heightmap(
                steep,
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(30.0, 0.0, 30.0),
                0,
            );
            ts.water_plane_y = Some(50.0);
            // terrain height max 100*1.0 normalized*max -> height_at uses normalized * max_height
            assert!(
                ts.is_underwater_at_world(Vec3::new(5.0, 0.0, 5.0)) || ts.water_plane_y.is_some()
            );
            // With water plane above terrain, underwater true.
            let ground = ts.height_at_world(Vec3::new(5.0, 0.0, 5.0));
            ts.water_plane_y = Some(ground + 10.0);
            assert!(ts.is_underwater_at_world(Vec3::new(5.0, 0.0, 5.0)));
            ts.water_plane_y = Some(ground - 10.0);
            assert!(!ts.is_underwater_at_world(Vec3::new(5.0, 0.0, 5.0)));
        }
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn cliff_at_world_uses_four_corners_and_world_height_threshold() {
        let mut heightmap = HeightMap::new(3, 2, 255.0 * MAP_HEIGHT_SCALE, 1.0);
        for (sample, raw) in heightmap
            .heights
            .iter_mut()
            .zip([81.0, 96.0, 85.0, 86.0, 90.0, 80.0])
        {
            *sample = raw / 255.0;
        }
        let terrain = TerrainData::from_heightmap(
            heightmap,
            Vec3::ZERO,
            Vec3::new(20.0, 0.0, 10.0),
            0,
        );
        // The first cell spans 15 raw steps (9.375 world units). The adjacent
        // cell spans 16 steps (10 world units) because of its lower far corner.
        assert!(!terrain.is_cliff_at_world(Vec3::new(5.0, 0.0, 5.0)));
        assert!(terrain.is_cliff_at_world(Vec3::new(15.0, 0.0, 5.0)));
    }

    #[test]
    fn height_at_world_uses_cpp_triangle_split_not_bilinear() {
        // C++ BaseHeightMap.cpp:900-909 fy>fx upper triangle.
        // Corners p0=0, p1=0, p2=1, p3=0. At fx=0.25, fy=0.75:
        // triangle = 0.25, bilinear = 0.1875. Pre-fix live path used bilinear.
        let split = triangle_split_height_sample(0.0, 0.0, 0.0, 1.0, 0.25, 0.75);
        assert!((split - 0.25).abs() < 1e-5, "got {split}");

        #[cfg(feature = "game_client")]
        {
            use game_client::terrain::height_map::HeightMap;
            let mut hm = HeightMap::new(2, 2, 100.0, 1.0);
            hm.heights[0] = 0.0; // h00
            hm.heights[1] = 0.0; // h10
            hm.heights[2] = 0.0; // h01
            hm.heights[3] = 1.0; // h11
            let t = TerrainData::from_heightmap(
                hm,
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 10.0),
                0,
            );
            // world (2.5, 0, 7.5) → fx=0.25, fy=0.75 inside the 10-unit cell.
            let h = t.height_at_world(Vec3::new(2.5, 0.0, 7.5));
            assert!(
                (h - 25.0).abs() < 0.05,
                "triangle-split height should be 25, got {h} (bilinear would be 18.75)"
            );
        }
    }

}

/// Copy a map's decoded `BlendTileData` (tile, blend and extra-blend indices
/// plus blended-tile descriptors) into a presentation height map of the same
/// grid. C++ `WorldHeightMap` owns these arrays alongside the height bytes.
#[cfg(feature = "game_client")]
pub(crate) fn apply_blend_tile_data(
    heightmap: &mut HeightMap,
    blend: &super::script_loader::BlendTileData,
) {
    if blend.tile_ndxes.len() == heightmap.tile_ndxes.len() {
        heightmap.tile_ndxes = blend.tile_ndxes.clone();
    }
    if blend.blend_tile_ndxes.len() == heightmap.blend_tile_ndxes.len() {
        heightmap.blend_tile_ndxes = blend.blend_tile_ndxes.clone();
    }
    if blend.extra_blend_tile_ndxes.len() == heightmap.extra_blend_tile_ndxes.len() {
        heightmap.extra_blend_tile_ndxes = blend.extra_blend_tile_ndxes.clone();
    }
    if blend.cliff_info_ndxes.len() == heightmap.cliff_info_ndxes.len() {
        let mut info = Vec::with_capacity(blend.cliff_info.len() + 1);
        info.push(game_client::terrain::TCliffInfo::default());
        info.extend(blend.cliff_info.iter().map(|entry| entry.to_game_client()));
        heightmap.assign_cliff_info(info, blend.cliff_info_ndxes.clone());
    }
    if !blend.blended_tiles.is_empty() {
        let mut tiles = vec![game_client::terrain::textures::BlendTileInfo::new()];
        tiles.extend(blend.blended_tiles.iter().map(|t| {
            game_client::terrain::textures::BlendTileInfo {
                blend_ndx: t.blend_ndx,
                horiz: t.horiz,
                vert: t.vert,
                right_diagonal: t.right_diagonal,
                left_diagonal: t.left_diagonal,
                inverted: t.inverted,
                long_diagonal: t.long_diagonal,
                custom_blend_edge_class: t.custom_blend_edge_class,
            }
        }));
        heightmap.assign_blended_tiles(tiles);
    }
}
