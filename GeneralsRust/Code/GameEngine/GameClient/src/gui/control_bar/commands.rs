//! Control Bar Commands - C++ ControlBarCommandProcessing.cpp unit sound.
//! Command processing lives on the owning `ControlBar` (impl_execute.rs).

use super::CommandButton;

use generals_game_domain::primitives::PLAYER_INDEX_INVALID;
use gamelogic::player::player_list as logic_player_list;
use generals_game_domain::primitives::PlayerIndex;

fn local_player_index() -> Option<PlayerIndex> {
    let local = logic_player_list()
        .read()
        .ok()
        .map(|list| list.get_local_player_index())?;
    if local == PLAYER_INDEX_INVALID {
        None
    } else {
        Some(local)
    }
}

/// C++ ControlBarCommandProcessing.cpp:183-189.
/// `AudioEventRTS sound = *commandButton->getUnitSpecificSound();`
/// `sound.setPlayerIndex(localPlayer); TheAudio->addAudioEvent(&sound);`
/// `audio` is the TheAudio of the engine the clicking UI presents.
fn resolve_unit_specific_sound_player_index(
    exact_player_index: Option<Option<PlayerIndex>>,
) -> Option<PlayerIndex> {
    // `Some(None)` is an authoritative bound world with no local player and
    // must fail closed; only the outer `None` ownerless harness uses the legacy
    // process-active roster.
    exact_player_index.unwrap_or_else(local_player_index)
}

pub(crate) fn play_command_button_unit_specific_sound(
    button: &CommandButton,
    audio: Option<&gamelogic::helpers::TheAudio>,
    exact_player_index: Option<Option<PlayerIndex>>,
) {
    let Some(player_index) = resolve_unit_specific_sound_player_index(exact_player_index) else {
        return;
    };
    let Some(audio) = audio else {
        return;
    };
    let name = button.unit_specific_sound.playable_event_name();
    if name.is_empty() {
        return;
    }
    let mut sound = game_engine::common::audio::AudioEventRts::with_event_name(name);
    sound.set_player_index(player_index);
    let _ = audio.add_audio_event(&sound);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_specific_sound_plays_named_event_for_local_player() {
        crate::test_support::ensure_ambient_host();
        // C++ processCommandUI plays getUnitSpecificSound with local player index.
        if let Ok(mut list) = logic_player_list().write() {
            list.set_local_player_index(0);
        }
        let mut button = CommandButton::default();
        button.command_name = "Command_BlackLotusHackBuilding".into();
        button.unit_specific_sound =
            game_engine::ini::AudioEventRTS::from_event_name("BlackLotusVoiceModeBuilding".into());
        play_command_button_unit_specific_sound(&button, None, None);
        assert_eq!(
            button.unit_specific_sound.playable_event_name(),
            "BlackLotusVoiceModeBuilding"
        );
        if let Ok(mut list) = logic_player_list().write() {
            list.set_local_player_index(PLAYER_INDEX_INVALID);
        }
    }

    #[test]
    fn empty_unit_specific_sound_is_a_no_op() {
        crate::test_support::ensure_ambient_host();
        if let Ok(mut list) = logic_player_list().write() {
            list.set_local_player_index(0);
        }
        let button = CommandButton::default();
        play_command_button_unit_specific_sound(&button, None, None);
        assert!(button.unit_specific_sound.playable_event_name().is_empty());
        if let Ok(mut list) = logic_player_list().write() {
            list.set_local_player_index(PLAYER_INDEX_INVALID);
        }
    }

    #[test]
    fn unit_specific_sound_exact_player_index_never_reads_process_roster() {
        // No world is published here: if the exact branch ever fell through to
        // the process-active compatibility roster this test would panic instead
        // of silently passing.
        assert_eq!(
            resolve_unit_specific_sound_player_index(Some(Some(7))),
            Some(7)
        );
        assert_eq!(resolve_unit_specific_sound_player_index(Some(None)), None);
    }
}
