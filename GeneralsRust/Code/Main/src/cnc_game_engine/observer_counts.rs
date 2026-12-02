//! Count each receiving world's score-visible objects once for observer UI.
use crate::game_logic::{GameLogic, KindOf};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ObserverCounts {
    pub units: i32,
    pub buildings: i32,
}

pub(crate) fn count_observer_objects(world: &GameLogic) -> HashMap<u32, ObserverCounts> {
    const SCORE: u128 = 1 << KindOf::Score as u8;
    const STRUCTURE: u128 = 1 << KindOf::Structure as u8;
    const BUILDING_SCORE: u128 =
        SCORE | 1 << KindOf::ScoreCreate as u8 | 1 << KindOf::ScoreDestroy as u8;

    let mut result: HashMap<_, ObserverCounts> = world
        .get_players()
        .keys()
        .map(|&id| (id, ObserverCounts::default()))
        .collect();
    for object in world.get_objects().registered_values() {
        let kind = object.thing().template.kind_of.bits();
        let structure = kind & STRUCTURE != 0;
        // ControlBarObserver.cpp adds three separate score queries for
        // structures, so a building with multiple score flags counts twice.
        let counted_kinds = kind & if structure { BUILDING_SCORE } else { SCORE };
        if counted_kinds == 0 {
            continue;
        }
        let Some(counts) = object.owner_player_id.and_then(|id| result.get_mut(&id)) else {
            continue;
        };
        if structure {
            counts.buildings += counted_kinds.count_ones() as i32;
        } else {
            counts.units += 1;
        }
    }
    result
}
