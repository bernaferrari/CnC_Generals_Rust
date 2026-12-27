use super::super::*;
use crate::game_logic::{GameMode, KindOf, Player, ThingTemplate};
use crate::skirmish_config::golden_skirmish_config;

mod hud_and_events;
mod overlays_and_selection;
mod receiving_frames;
mod unit_rendering;
mod visibility_and_disguise;

/// Bootstrap the same isolated catalog and player slots as an in-game HUD.
fn hud_skirmish(
    map: &str,
    objects: &[crate::fixture_content::FixtureObject],
) -> crate::game_logic::GameLogic {
    let mut logic = crate::game_logic::GameLogic::new();
    crate::fixture_content::admit_fixture_objects(&mut logic, objects);
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(
        &mut logic,
        &golden_skirmish_config(map),
    )
    .expect("HUD skirmish");
    logic
}
