//! Ground classification and bridge decks on the receiving search grid.

use super::PathfindingSystem;

impl PathfindingSystem {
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
