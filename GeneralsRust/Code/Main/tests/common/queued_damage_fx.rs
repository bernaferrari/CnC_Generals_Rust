//! Weapon and effect list content for damage tests, and the sounds the lists play.
use generals_main::game_logic::GameLogic;
use generals_sim::weapon::{
    WeaponDefinition, WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
};
use std::collections::HashMap;

/// Parse one authored weapon through the same parser as receiving startup.
pub fn parse_weapon_source(source: &str) -> (String, WeaponDefinition) {
    let mut definitions = HashMap::new();
    assert_eq!(
        parse_weapon_definitions_ini_into(
            &mut definitions,
            source,
            WeaponDefinitionLoadType::Normal
        ),
        1,
    );
    definitions.into_iter().next().unwrap()
}

/// Admit one list per level, each with the one sound [`take_sounds`] looks for.
pub fn admit_fx_lists(world: &mut GameLogic, source: &str, rows: &str) {
    assert_eq!(world.admit_fx_source(source).unwrap(), 3);
    for level in ["Regular", "Veteran", "Elite"] {
        assert_eq!(
            world.fx_list_sound_names(&format!("FX_{rows}_{level}")),
            [format!("Sound_{rows}_{level}")]
        );
    }
}

/// Sounds the lists of `rows` have queued since the last call, in order.
pub fn take_sounds(world: &mut GameLogic, rows: &str) -> Vec<String> {
    let prefix = format!("Sound_{rows}_");
    let (played, other) = world
        .queued_audio_events
        .drain_requests()
        .into_iter()
        .partition::<Vec<_>, _>(|event| event.event_type.starts_with(&prefix));
    world.queued_audio_events.restore_requests(other);
    played.into_iter().map(|event| event.event_type).collect()
}
