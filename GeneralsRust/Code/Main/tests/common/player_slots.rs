use game_engine::common::game_common::MAX_PLAYER_COUNT;
use generals_main::game_logic::GameLogic;

/// Read the actual roster after loading a map, including any synthetic observers.
/// Callers can admit these distinct controllers in whichever order they need.
pub(super) fn free_player_ids<const N: usize>(world: &GameLogic) -> [u32; N] {
    let mut free = (0..MAX_PLAYER_COUNT as u32).filter(|&id| world.get_player(id).is_none());
    std::array::from_fn(|_| {
        free.next()
            .unwrap_or_else(|| panic!("fixture needs {N} free player slots"))
    })
}
