//! Ground classification and bridge decks on the receiving search grid.

use super::{
    GridCoord, ICoord2D, PATHFIND_CELL_SIZE_F, PathfindCellType as Cell,
    PathfindLayerEnum as Layer, PathfindingSystem,
};
use crate::terrain::{Bridge, TerrainLogic};
use generals_sim::terrain::Region2D;

impl PathfindingSystem {
    pub(crate) fn rebuild_from_terrain(&mut self, terrain: &TerrainLogic) {
        let limit = (terrain.get_maximum_pathfind_extent().hi.truncate() / PATHFIND_CELL_SIZE_F)
            .ceil()
            .as_uvec2();
        if (self.width(), self.height()) != (limit.x as usize, limit.y as usize) {
            *self = Self::new(limit.x as usize, limit.y as usize);
        }
        let extent = terrain.get_extent();
        if extent.hi.x > extent.lo.x && extent.hi.y > extent.lo.y {
            self.set_logical_extent(
                (extent.lo.truncate() / PATHFIND_CELL_SIZE_F)
                    .floor()
                    .as_ivec2(),
                (extent.hi.truncate() / PATHFIND_CELL_SIZE_F)
                    .ceil()
                    .as_ivec2()
                    - ICoord2D::ONE,
            );
        }
        for x in 0..self.width() as i32 {
            for y in 0..self.height() as i32 {
                let cell = GridCoord::new(x, y);
                let pos = cell.to_world(0.0);
                let kind = if terrain.is_underwater(pos.x, pos.y, None, None) {
                    Cell::Water
                } else if terrain.is_cliff_cell(pos.x, pos.y) {
                    Cell::Cliff
                } else {
                    Cell::Clear
                };
                if self.get_cell_obstacle_id(cell).is_some() {
                    self.covered.insert(cell, kind);
                } else if self.pathfinder.get_cell_type(cell) != Some(kind) {
                    self.pathfinder.set_cell_type(cell, kind);
                }
            }
        }
        self.pathfinder.refresh_pinched_cells_in_bounds(
            GridCoord::new(0, 0),
            GridCoord::new(limit.x as i32 - 1, limit.y as i32 - 1),
        );
        if !self.is_map_ready() {
            self.new_map_from_classified_cells();
        }
    }

    fn next_bridge_layer(&mut self) -> Layer {
        let id = Layer::Top as u32 + self.bridge_count;
        if id >= Layer::Wall as u32 {
            return Layer::Invalid;
        }
        self.bridge_count += 1;
        Layer::from_u32(id)
    }

    pub fn add_bridge(&mut self, (lo, hi): (GridCoord, GridCoord)) -> u32 {
        let layer = self.next_bridge_layer();
        if layer != Layer::Invalid {
            self.paint_deck(layer, lo, hi, true, |cell| {
                Some(cell.x == lo.x || cell.x == hi.x)
            });
        }
        layer as u32
    }

    pub(crate) fn add_terrain_bridge(&mut self, bridge: &Bridge) -> Layer {
        let layer = self.next_bridge_layer();
        let open =
            bridge.get_bridge_info().cur_damage_state != crate::common::BodyDamageType::Rubble;
        self.paint_bridge(bridge, layer, open);
        layer
    }

    pub(crate) fn change_terrain_bridge_state(&mut self, bridge: &Bridge, repaired: bool) {
        self.paint_bridge(bridge, bridge.get_layer(), repaired);
    }

    fn paint_bridge(&mut self, bridge: &Bridge, layer: Layer, open: bool) {
        if !layer.is_elevated() {
            return;
        }
        let bounds = bridge.get_bounds();
        let lo = GridCoord::from_world(&bounds.lo.extend(0.0));
        let hi = GridCoord::from_world(&bounds.hi.extend(0.0));
        self.paint_deck(layer, lo, hi, open, |cell| {
            let pos = cell.to_world(0.0);
            let center = pos.truncate();
            let half = PATHFIND_CELL_SIZE_F * 0.5;
            bridge
                .is_point_on_bridge(&pos)
                .then(|| bridge.is_cell_on_end(&Region2D::new(center - half, center + half)))
        });
    }

    fn paint_deck(
        &mut self,
        layer: Layer,
        lo: GridCoord,
        hi: GridCoord,
        open: bool,
        on_deck: impl Fn(GridCoord) -> Option<bool>,
    ) {
        for x in lo.x.max(0)..=hi.x.min(self.width() as i32 - 1) {
            for y in lo.y.max(0)..=hi.y.min(self.height() as i32 - 1) {
                let cell = GridCoord::new(x, y);
                let Some(end) = on_deck(cell) else { continue };
                self.pathfinder.set_cell_type_on_layer(
                    cell,
                    layer,
                    if open {
                        Cell::Clear
                    } else {
                        Cell::BridgeImpassable
                    },
                );
                if end {
                    self.pathfinder
                        .set_cell_connect_layer(cell, if open { layer } else { Layer::Invalid });
                    self.pathfinder.set_cell_connect_layer_on_layer(
                        cell,
                        layer,
                        if open { Layer::Ground } else { Layer::Invalid },
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::BridgeInfo;
    use glam::{Vec2, Vec3};

    #[test]
    fn collapse_and_repair_only_change_the_authored_deck() {
        let mut grid = PathfindingSystem::new(16, 10);
        let info = BridgeInfo::from_authored(
            Vec3::new(30., 50., 10.),
            Vec3::new(100., 50., 10.),
            40.,
            [
                Vec2::new(30., 70.),
                Vec2::new(30., 30.),
                Vec2::new(100., 30.),
                Vec2::new(100., 70.),
            ],
            1,
        )
        .unwrap();
        let mut bridge = Bridge::new(info, "test".into(), Layer::Ground);
        let river = Vec3::new(65., 55., 0.);
        grid.set_cell_type(&river, Cell::Water);
        let deck = grid.add_terrain_bridge(&bridge);
        bridge.set_layer(deck);
        assert!(deck.is_elevated());
        for (open, expected) in [(false, Cell::BridgeImpassable), (true, Cell::Clear)] {
            grid.change_terrain_bridge_state(&bridge, open);
            assert_eq!(grid.get_cell_type_at_layer(&river, deck), Some(expected));
            assert_eq!(grid.get_cell_type(&river), Some(Cell::Water));
            assert_eq!(grid.get_cell_type_at_cell(deck, 2, 5), None);
        }
    }
}
