//! Water mesh sampling and authored configuration for the receiving world.
use glam::{Mat4, Vec3};
use generals_game_domain::terrain::WaterGridCellSnapshot;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Mutable water mesh and authored settings for the receiving simulation.
#[derive(Clone, Debug, PartialEq)]
pub struct WaterGridState {
    pub enabled: bool,
    pub transform: Mat4,
    pub resolution: (f32, f32, f32),
    pub height_clamps: (f32, f32),
    pub attenuation: (f32, f32, f32, f32),
    /// Published water samples share these sparse cells until the next edit.
    pub height_deltas: Arc<HashMap<(i32, i32), f32>>,
    pub mesh_motion: HashMap<(i32, i32), WaterGridMeshMotion>,
}

/// Original WaterMeshData fields accompanying each logical height delta.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaterGridMeshMotion {
    pub velocity: f32,
    pub status: u8,
    pub preferred_height: u8,
}

impl Default for WaterGridState {
    fn default() -> Self {
        Self {
            enabled: false,
            transform: Mat4::IDENTITY,
            resolution: (0.0, 0.0, 1.0),
            height_clamps: (0.0, 0.0),
            attenuation: (0.0, 0.0, 0.0, 0.0),
            height_deltas: Arc::default(),
            mesh_motion: HashMap::new(),
        }
    }
}

/// The GameData.INI settings for a single map.
pub struct WaterGridSettings {
    pub height_clamps: (f32, f32),
    pub position: Vec3,
    pub angle: f32,
    pub resolution: (f32, f32, f32),
    pub attenuation: (f32, f32, f32, f32),
}

/// The first configured full-path or filename match, including a save-directory
/// remap of the original campaign map.
pub fn water_grid_setting_index(map_name: &str, configured_maps: &[String]) -> Option<usize> {
    let map_name = map_name.trim();
    if map_name.is_empty() {
        return None;
    }
    let map_leaf = map_name.rsplit(['\\', '/']).next().unwrap_or(map_name);
    configured_maps.iter().position(|configured| {
        let configured = configured.trim();
        if configured.is_empty() {
            return false;
        }
        if configured.eq_ignore_ascii_case(map_name) {
            return true;
        }
        let configured_leaf = configured.rsplit(['\\', '/']).next().unwrap_or(configured);
        configured_leaf.eq_ignore_ascii_case(map_leaf)
    })
}

impl WaterGridState {
    /// Capture nonzero rows in the original row-major mesh order.
    pub fn capture_cells(&self) -> Vec<WaterGridCellSnapshot> {
        if !self.enabled {
            return Vec::new();
        }

        let keys: HashSet<_> = self
            .height_deltas
            .keys()
            .chain(self.mesh_motion.keys())
            .copied()
            .collect();
        let mut cells = Vec::with_capacity(keys.len());
        for (x, y) in keys {
            if !self.contains_saved_cell(x, y) {
                continue;
            }
            let key = (x, y);
            let height_delta = self.height_deltas.get(&key).copied().unwrap_or_default();
            let motion = self.mesh_motion.get(&key).copied().unwrap_or_default();
            if height_delta.to_bits() != 0
                || motion.velocity.to_bits() != 0
                || motion.status != 0
                || motion.preferred_height != 0
            {
                cells.push(WaterGridCellSnapshot {
                    x,
                    y,
                    height_delta,
                    velocity: motion.velocity,
                    status: motion.status,
                    preferred_height: motion.preferred_height,
                });
            }
        }
        cells.sort_unstable_by_key(|cell| (cell.y, cell.x));
        cells
    }

    /// Validate the saved continuation against this map's authored configuration.
    pub fn with_saved_cells(
        &self,
        enabled: bool,
        cells: &[WaterGridCellSnapshot],
    ) -> Result<Self, String> {
        if self.enabled != enabled {
            return Err("water-grid enabled flag differs from receiving map".into());
        }
        if !enabled {
            return if cells.is_empty() {
                Ok(self.clone())
            } else {
                Err("disabled water grid cannot carry water cells".into())
            };
        }

        // A restore replaces the sparse mesh, even when retained frames still
        // sample the previous one. Do not copy cells just to discard them.
        let mut grid = Self {
            height_deltas: Arc::default(),
            mesh_motion: HashMap::new(),
            ..*self
        };
        let heights = Arc::make_mut(&mut grid.height_deltas);
        let mut keys = HashSet::with_capacity(cells.len());
        for cell in cells {
            let key = (cell.x, cell.y);
            if !self.contains_saved_cell(cell.x, cell.y) || !keys.insert(key) {
                return Err(
                    "invalid or duplicate water-grid cell in terrain visual archive".into(),
                );
            }
            if cell.height_delta.to_bits() != 0 {
                heights.insert(key, cell.height_delta);
            }
            if cell.velocity.to_bits() != 0 || cell.status != 0 || cell.preferred_height != 0 {
                grid.mesh_motion.insert(
                    key,
                    WaterGridMeshMotion {
                        velocity: cell.velocity,
                        status: cell.status,
                        preferred_height: cell.preferred_height,
                    },
                );
            }
        }
        Ok(grid)
    }

    fn contains_saved_cell(&self, x: i32, y: i32) -> bool {
        x >= -1
            && y >= -1
            && i64::from(x) <= i64::from(self.resolution.0 as i32) + 1
            && i64::from(y) <= i64::from(self.resolution.1 as i32) + 1
    }

    pub fn height_at(&self, x: f32, y: f32) -> Option<f32> {
        self.sampling_basis()?.height_at(&self.height_deltas, x, y)
    }

    pub fn height_deltas_mut(&mut self) -> &mut HashMap<(i32, i32), f32> {
        Arc::make_mut(&mut self.height_deltas)
    }

    fn sampling_basis(&self) -> Option<GridBasis> {
        let (width, height, size) = self.resolution;
        if !self.enabled || width < 1.0 || height < 1.0 || size <= 0.0 {
            return None;
        }
        Some(GridBasis {
            inverse: self.transform.inverse(),
            resolution: self.resolution,
            base: self.transform.w_axis.z,
        })
    }

    pub(crate) fn observe_heights(&self) -> Option<WaterGridHeights> {
        Some(WaterGridHeights {
            basis: self.sampling_basis()?,
            deltas: Arc::clone(&self.height_deltas),
        })
    }

    pub fn set_resolution(&mut self, x: f32, y: f32, size: f32) {
        self.resolution.2 = size.max(f32::EPSILON);
        // W3DWater.cpp only reallocates when X changes.
        if self.resolution.0 != x {
            self.resolution.0 = x;
            self.resolution.1 = y;
            self.height_deltas = Arc::default();
            self.mesh_motion.clear();
        }
    }
    pub fn set_height(&mut self, height: f32) {
        self.transform.w_axis.z = height;
    }
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let (x, y, size) = self.resolution;
        // TerrainLogic.cpp builds integer corners before transforming them.
        let width = (x * size) as i32 as f32;
        let height = (y * size) as i32 as f32;
        let corners = [
            Vec3::ZERO,
            Vec3::new(width, 0.0, 0.0),
            Vec3::new(0.0, height, 0.0),
            Vec3::new(width, height, 0.0),
        ];
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for corner in corners {
            let point = self.transform.transform_point3(corner);
            lo = lo.min(point);
            hi = hi.max(point);
        }
        (lo, hi)
    }
    /// C++ TerrainLogic::enableWaterGrid applies the authored settings in this order.
    pub fn apply_settings(&mut self, settings: WaterGridSettings) {
        self.height_clamps = settings.height_clamps;
        self.transform =
            Mat4::from_translation(settings.position) * Mat4::from_rotation_z(settings.angle);
        self.set_resolution(
            settings.resolution.0,
            settings.resolution.1,
            settings.resolution.2,
        );
        self.attenuation = settings.attenuation;
        self.enabled = true;
    }
}

/// Keep the inverse used by every contact in a frame. The live grid can
/// change its public transform independently, so it derives a fresh basis.
#[derive(Clone)]
struct GridBasis {
    inverse: Mat4,
    resolution: (f32, f32, f32),
    base: f32,
}

impl GridBasis {
    fn height_at(&self, deltas: &HashMap<(i32, i32), f32>, x: f32, y: f32) -> Option<f32> {
        let (width, height, size) = self.resolution;
        let local = self.inverse.transform_point3(Vec3::new(x, y, 0.0));
        let gx = local.x / size;
        let gy = local.y / size;
        if gx < 0.0 || gy < 0.0 || gx > width - 1.0 || gy > height - 1.0 {
            return None;
        }
        Some(self.base + deltas.get(&(gx as i32, gy as i32)).copied().unwrap_or(0.0))
    }
}

/// An immutable height query has no mesh velocity, clamps or update state.
#[derive(Clone)]
pub(crate) struct WaterGridHeights {
    basis: GridBasis,
    deltas: Arc<HashMap<(i32, i32), f32>>,
}

impl WaterGridHeights {
    pub(crate) fn height_at(&self, x: f32, y: f32) -> Option<f32> {
        self.basis.height_at(&self.deltas, x, y)
    }
}

#[test]
fn retained_grid_shares_cells_and_keeps_its_rotated_basis_across_edits_and_restore() {
    let mut grid = WaterGridState {
        enabled: true,
        transform: Mat4::from_translation(Vec3::new(80., 30., 7.))
            * Mat4::from_rotation_z(0.72),
        resolution: (20., 15., 4.),
        ..Default::default()
    };
    grid.height_deltas_mut().insert((1, 2), 3.5);
    let saved = grid.capture_cells();
    let point = grid.transform.transform_point3(Vec3::new(6., 10., 0.));
    let first = grid.observe_heights().unwrap();
    grid.set_height(18.);
    let second = grid.observe_heights().unwrap();
    assert!(Arc::ptr_eq(&first.deltas, &grid.height_deltas));
    assert!(Arc::ptr_eq(&first.deltas, &second.deltas));
    assert_eq!(first.height_at(point.x, point.y), Some(10.5));
    assert_eq!(second.height_at(point.x, point.y), Some(21.5));
    grid.height_deltas_mut().insert((1, 2), -1.);
    assert!(!Arc::ptr_eq(&first.deltas, &grid.height_deltas));
    assert_eq!(grid.height_at(point.x, point.y), Some(17.));
    let restored = grid.with_saved_cells(true, &saved).unwrap();
    assert_eq!(restored.height_at(point.x, point.y), Some(21.5));
    grid.set_resolution(21., 15., 4.);
    assert!(grid.height_deltas.is_empty());
    assert_eq!(first.height_at(point.x, point.y), Some(10.5));
    assert_eq!(second.height_at(point.x, point.y), Some(21.5));
}

/// The highest polygon at the query point, with the grid winning a tie.
pub enum WaterSurface {
    Grid(f32),
    Polygon { trigger_id: i32, height: f32 },
}

pub fn select_water_surface(
    matching_polygons: impl Iterator<Item = (i32, f32)>,
    grid_height: impl FnOnce() -> Option<f32>,
) -> Option<WaterSurface> {
    let mut best_trigger_id = None;
    let mut best_water_z = 0.0;
    for (trigger_id, height) in matching_polygons {
        if height >= best_water_z {
            best_water_z = height;
            best_trigger_id = Some(trigger_id);
        }
    }
    // TerrainLogic::getWaterHandle lets the grid win a tie.
    if let Some(height) = grid_height()
        && height >= best_water_z
    {
        return Some(WaterSurface::Grid(height));
    }
    best_trigger_id.map(|trigger_id| WaterSurface::Polygon {
        trigger_id,
        height: best_water_z,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn sparse_snapshot_keeps_cpp_mesh_order_and_exact_motion_bits() {
        let mut grid = WaterGridState {
            enabled: true,
            resolution: (2.0, 3.0, 10.0),
            ..Default::default()
        };
        grid.height_deltas_mut()
            .extend([((3, 4), 2.0), ((1, 0), -0.0), ((0, 0), 0.0), ((4, 4), 19.0)]);
        grid.mesh_motion.insert(
            (1, 0),
            WaterGridMeshMotion {
                velocity: -0.0,
                status: 7,
                preferred_height: 9,
            },
        );
        grid.mesh_motion.insert(
            (-1, -1),
            WaterGridMeshMotion {
                preferred_height: 1,
                ..Default::default()
            },
        );

        let rows = grid.capture_cells();
        assert_eq!(
            rows.iter().map(|row| (row.x, row.y)).collect::<Vec<_>>(),
            [(-1, -1), (1, 0), (3, 4)]
        );
        assert_eq!(rows[1].height_delta.to_bits(), (-0.0f32).to_bits());
        assert_eq!(rows[1].velocity.to_bits(), (-0.0f32).to_bits());

        let restored = grid.with_saved_cells(true, &rows).unwrap();
        assert_eq!(restored.capture_cells(), rows);
        assert_eq!(
            restored.height_deltas[&(1, 0)].to_bits(),
            (-0.0f32).to_bits()
        );
        assert!(!restored.height_deltas.contains_key(&(4, 4)));
        assert!(grid.with_saved_cells(true, &[rows[0], rows[0]]).is_err());
        assert!(grid.with_saved_cells(false, &[]).is_err());
    }

    use super::*;

    #[test]
    fn mesh_query_rejects_aabb_and_requires_enable() {
        let mut grid = WaterGridState::default();
        grid.transform = Mat4::from_translation(Vec3::new(100.0, 200.0, 12.0));
        grid.resolution = (8.0, 8.0, 10.0);
        assert!(grid.height_at(100.0, 200.0).is_none());
        grid.enabled = true;
        assert!((grid.height_at(100.0, 200.0).unwrap() - 12.0).abs() < 1e-4);
        assert!(grid.height_at(0.0, 0.0).is_none());
    }
}
