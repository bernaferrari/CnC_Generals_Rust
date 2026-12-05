//! Shared polygon types and the legacy terrain-center query.

use crate::common::Coord3D;
use crate::helpers::TheTerrainLogic;

pub use game_engine::polygon_trigger::{
    PolygonTrigger, PolygonTriggerId, PolygonTriggerList, WaterHandle,
};

pub(crate) fn terrain_center(trigger: &PolygonTrigger) -> Coord3D {
    trigger.get_center_point(|x, y| {
        TheTerrainLogic::get().map_or(0.0, |terrain| terrain.get_ground_height(x, y, None))
    })
}
