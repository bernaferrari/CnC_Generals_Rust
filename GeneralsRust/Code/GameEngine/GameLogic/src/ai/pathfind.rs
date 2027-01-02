//! Legacy AI route nodes. Grid search lives in the simulation pathfinder.



slotmap::new_key_type! { pub(crate) struct PathNodeKey; }

pub(crate) use generals_sim::pathfinding::PathfindLayerEnum;

impl From<crate::ai::pathfinding_system::PathfindLayerEnum> for PathfindLayerEnum {
    fn from(layer: crate::ai::pathfinding_system::PathfindLayerEnum) -> Self {
        match layer {
            crate::ai::pathfinding_system::PathfindLayerEnum::Air => PathfindLayerEnum::Top,
            crate::ai::pathfinding_system::PathfindLayerEnum::Invalid => PathfindLayerEnum::Invalid,
            _ => PathfindLayerEnum::Ground,
        }
    }
}

#[cfg(test)]
#[path = "pathfind_point_tests.rs"]
mod point_tests;
