//! Stubbed pathfind point tests.
use super::*;

pub(super) struct UnobstructedGround;

impl PathMovementContext for UnobstructedGround {
    fn object_layer(&mut self) -> PathfindLayerEnum {
        PathfindLayerEnum::Ground
    }

    fn is_line_passable(
        &mut self,
        _layer: PathfindLayerEnum,
        _from: &Coord3D,
        _to: &Coord3D,
    ) -> bool {
        true
    }

    fn set_debug_path_position(&mut self, _position: &Coord3D) {}
}
