//! Borrowed driving-world terrain observations for live locomotor Z.
use crate::game_logic::{Object, PathfindingGrid, terrain::TerrainData};
use glam::Vec3;

pub(crate) struct FlightTerrainView<'a> {
    pub(crate) grid: &'a PathfindingGrid,
    pub(crate) logical: Option<&'a std::sync::RwLock<gamelogic::terrain::TerrainLogic>>,
    pub(crate) terrain: Option<&'a TerrainData>,
}

impl FlightTerrainView<'_> {
    pub(crate) fn highest_layer(&self, pos: Vec3, ground: f32, only_healthy: bool) -> u8 {
        if let Some(owner) = self.logical {
            let terrain = owner.read().unwrap_or_else(|error| error.into_inner());
            let geometry = terrain.geometry();
            if geometry.height_map.has_height_map() {
                return self.grid.highest_layer_at_or_below_in(
                    Some(geometry),
                    pos,
                    ground,
                    only_healthy,
                );
            }
        }
        self.grid.highest_layer_at_or_below(pos, ground, only_healthy)
    }

    pub(crate) fn terrain_height_if_present(&self, x: f32, z: f32) -> Option<f32> {
        if let Some(owner) = self.logical {
            let terrain = owner.read().unwrap_or_else(|error| error.into_inner());
            let height_map = &terrain.geometry().height_map;
            if height_map.extents() != (0, 0) || !height_map.samples().is_empty() {
                return Some(height_map.get_ground_height(x, z, None));
            }
        }
        self.terrain
            .map(|terrain| terrain.logic_height_at_world(Vec3::new(x, 0.0, z)))
    }

    /// Single-lock swept terrain impact test along `start -> end` for armed
    /// non-missile projectiles. Acquires the logical terrain `RwLock` at most
    /// once per projectile tick instead of once per sample.
    pub(crate) fn terrain_segment_hit(
        &self,
        start: Vec3,
        end: Vec3,
        launch_origin: Option<Vec3>,
        target_position: Vec3,
    ) -> Option<Vec3> {
        let seg = end - start;
        let seg_len_sq = seg.length_squared();
        if seg_len_sq < 1e-6 {
            return None;
        }
        let steps = (seg_len_sq.sqrt() / 5.0).ceil().clamp(1.0, 16.0) as usize;
        #[inline]
        fn scan_segment(
            start: Vec3,
            seg: Vec3,
            steps: usize,
            launch_origin: Option<Vec3>,
            target_position: Vec3,
            mut sample_ground: impl FnMut(f32, f32) -> f32,
        ) -> Option<Vec3> {
            const TERRAIN_BURIAL_TOLERANCE: f32 = 1.5;
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let sample = start + seg * t;
                if launch_origin.is_some_and(|origin| sample.distance_squared(origin) <= 64.0)
                    || sample.distance_squared(target_position) <= 25.0
                {
                    continue;
                }
                let ground_y = sample_ground(sample.x, sample.z);
                if sample.y < ground_y - TERRAIN_BURIAL_TOLERANCE {
                    return Some(Vec3::new(sample.x, ground_y, sample.z));
                }
            }
            None
        }

        if let Some(owner) = self.logical {
            let terrain = owner.read().unwrap_or_else(|error| error.into_inner());
            let height_map = &terrain.geometry().height_map;
            if height_map.extents() != (0, 0) || !height_map.samples().is_empty() {
                return scan_segment(start, seg, steps, launch_origin, target_position, |x, z| {
                    height_map.get_ground_height(x, z, None)
                });
            }
        }
        if let Some(terrain) = self.terrain {
            return scan_segment(start, seg, steps, launch_origin, target_position, |x, z| {
                terrain.logic_height_at_world(Vec3::new(x, 0.0, z))
            });
        }
        None
    }

    pub(crate) fn raw_ground(&self, pos: Vec3, fallback: f32) -> f32 {
        if let Some(owner) = self.logical {
            // One bounded observation: callbacks may change the same terrain
            // between queries, so no read guard crosses an object operation.
            let terrain = owner.read().unwrap_or_else(|error| error.into_inner());
            let height_map = &terrain.geometry().height_map;
            if height_map.extents() != (0, 0) || !height_map.samples().is_empty() {
                return height_map.get_ground_height(pos.x, pos.z, None);
            }
        }
        if let Some(terrain) = self.terrain {
            return terrain.logic_height_at_world(pos);
        }
        // Mapless objects can carry an explicit owned ground observation.
        // TerrainData and coarse caches support explicit mapless fixtures.
        // A loaded receiving logical map is authoritative above. Bridge
        // overlays remain a separate highest_surface operation.
        fallback
    }

    pub(super) fn surface_at(&self, pos: Vec3, fallback: f32) -> f32 {
        let ground = self.raw_ground(pos, fallback);
        if let Some(owner) = self.logical {
            let terrain = owner.read().unwrap_or_else(|error| error.into_inner());
            let height_map = terrain.height_map();
            if let Some(column) = terrain.regions().water_column_at(pos.x, pos.z, height_map) {
                return column.submerged_height().unwrap_or(ground);
            }
            if height_map.has_height_map() {
                return ground;
            }
        }
        self.terrain
            .and_then(|terrain| terrain.underwater_surface_at_world(pos))
            .unwrap_or(ground)
    }

    pub(crate) fn highest_surface(&self, obj: &Object) -> f32 {
        let pos = obj.get_position();
        let ground = self.raw_ground(pos, obj.ground_height);
        let layer = if obj.pathfind_layer == 1 {
            self.highest_layer(pos, ground, false)
        } else {
            obj.pathfind_layer
        };
        self.grid.layer_height_unclipped(pos, layer, ground)
    }
}

impl crate::game_logic::GameLogic {
    /// AIGroup::groupEvacuate chooses the highest surface below the current
    /// aircraft, independently of its current layer. The selected wall/bridge
    /// necessarily contains this point, so clip=true equals this height read.
    pub(crate) fn evacuation_surface_height(&self, pos: Vec3, fallback: f32) -> f32 {
        self.layer_below(pos, fallback, false).1
    }

    /// A downward step can cross a deck in one tick. Search from the start
    /// height, never from the sky (a deck overhead is not a landing).
    pub(crate) fn fall_support(&self, body: &Object, end: Vec3, start_y: f32) -> (u8, f32) {
        let probe = end.with_y(start_y.max(end.y) + 0.05);
        let (layer, height) = self.layer_below(probe, body.ground_height, true);
        (layer, self.contact_floor(body, end, height))
    }

    fn layer_below(&self, pos: Vec3, fallback: f32, healthy: bool) -> (u8, f32) {
        let view = FlightTerrainView {
            logical: Some(self.world_services.terrain().as_ref()),
            grid: &self.pathfinding_system.grid,
            terrain: self.terrain.as_ref(),
        };
        let ground = view.raw_ground(pos, fallback);
        let layer = view.highest_layer(pos, ground, healthy);
        (layer, view.grid.layer_height_unclipped(pos, layer, ground))
    }
}

#[cfg(test)]
#[path = "flight_terrain_tests.rs"]
mod tests;
