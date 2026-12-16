//! The receiving map's logical heights, boundaries, and bridge geometry.
use crate::object::BodyDamageType;
use crate::pathfinding::PathfindLayerEnum;
use crate::terrain::{BridgeList, MAP_XY_FACTOR, TerrainBoundaries, TerrainHeightMap};
use generals_game_domain::primitives::{Coord3D, Region3D};
use glam::{Vec2, Vec3};

pub struct TerrainGeometry<Name> {
    pub height_map: TerrainHeightMap,
    pub boundaries: TerrainBoundaries,
    pub bridges: BridgeList<Name, PathfindLayerEnum>,
}

impl<Name> Default for TerrainGeometry<Name> {
    fn default() -> Self {
        Self {
            height_map: TerrainHeightMap::default(),
            boundaries: TerrainBoundaries::default(),
            bridges: BridgeList::default(),
        }
    }
}

impl<Name> TerrainGeometry<Name> {
    /// Largest authored pathfinding boundary in source XYZ coordinates.
    pub fn maximum_pathfind_extent(&self) -> Region3D {
        self.extent_from_xy(self.boundaries.maximum_extent())
    }

    pub fn extent(&self) -> Region3D {
        self.extent_from_xy(self.boundaries.extent())
    }

    pub fn extent_for_saved_boundary(&self, index: i32) -> Option<Region3D> {
        Some(self.extent_from_xy(self.boundaries.extent_for_saved_boundary(index)?))
    }

    pub fn extent_including_border(&self) -> Region3D {
        let (samples_x, samples_y) = self.height_map.extents();
        let (min_z, max_z) = self.height_map.vertical_range();
        let border = self.height_map.border_size().max(0) as f32 * MAP_XY_FACTOR;
        let width = samples_x.max(0) as f32 * MAP_XY_FACTOR - border;
        let height = samples_y.max(0) as f32 * MAP_XY_FACTOR - border;
        Region3D::new(
            Coord3D::new(-border, -border, min_z),
            Coord3D::new(width, height, max_z),
        )
    }

    fn extent_from_xy(&self, extent: Vec2) -> Region3D {
        let (min_z, max_z) = self.height_map.vertical_range();
        Region3D::new(
            Coord3D::new(0.0, 0.0, min_z),
            Coord3D::new(extent.x, extent.y, max_z),
        )
    }

    /// The first covering bridge wins. A rubble span has no deck surface.
    pub fn deck_height_at(&self, x: f32, y: f32) -> Option<f32> {
        let point = Vec3::new(x, y, 0.0);
        let bridge = self.bridges.find_at(&point)?;
        (bridge.get_bridge_info().cur_damage_state != BodyDamageType::Rubble)
            .then(|| bridge.get_bridge_height(&point, None))
    }

    /// C++ TerrainLogic tests overlapping decks in bridge-list order.
    pub fn for_each_bridge_surface(
        &self,
        point: Vec3,
        mut visit: impl FnMut(PathfindLayerEnum, f32, bool),
    ) {
        self.for_each_bridge_plane(point, |layer, height, _, destroyed| {
            visit(layer, height, destroyed);
        });
    }

    /// Return both parts of the plane from the same live span, in map axes.
    pub fn for_each_bridge_plane(
        &self,
        point: Vec3,
        mut visit: impl FnMut(PathfindLayerEnum, f32, Vec3, bool),
    ) {
        for bridge in self.bridges.iter() {
            if bridge.is_point_on_bridge(&point) {
                let mut normal = Vec3::Z;
                let height = bridge.get_bridge_height(&point, Some(&mut normal));
                visit(
                    bridge.get_layer(),
                    height,
                    normal,
                    bridge.get_bridge_info().cur_damage_state == BodyDamageType::Rubble,
                );
            }
        }
    }
}
