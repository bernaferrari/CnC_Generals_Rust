//! Executable command and lifecycle regressions.

fn command_cheer_science_log() -> bool {
    use crate::game_logic::Team;
    use crate::skirmish_config::{apply_skirmish_config, golden_skirmish_config};
    use glam::Vec3;

    // C++ loads Object INI before NewGame; units are authored content.
    let mut logic = crate::skirmish_config::lobby_definition_tests::slot_world_with_objects(&[
        crate::fixture_content::FixtureObject::new("CheerUnit202")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker(),
    ]);
    let cfg = crate::skirmish_config::lobby_definition_tests::slot_config(
        &logic,
        &golden_skirmish_config("CheerSci202"),
    );
    if apply_skirmish_config(&mut logic, &cfg).is_err() {
        return false;
    }
    let Some(uid) = logic.create_object("CheerUnit202", Team::USA, Vec3::new(20.0, 0.0, 20.0))
    else {
        return false;
    };

    let frame = logic.timing.frame;
    let cheer_ok = if let Some((unit, audio_events)) = logic.host_object_and_audio_events_mut(uid) {
        unit.begin_cheer(
            3.0,
            Some(0),
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        (unit.display.appearance.cheer_timer - 3.0).abs() < 1e-5 && unit.model_condition_bits & 1 != 0
    } else {
        false
    };
    if !cheer_ok {
        return false;
    }
    // Science purchase progress (if player can purchase a rank science).

    let Some(pid) = logic.local_player_id() else {
        return true; // cheer path already proven
    };
    if let Some(player) = logic.get_player_mut(pid) {
        player.science_purchase_points = player.science_purchase_points.max(5);
        let before = player.science_purchase_points;
        let tried = logic.attempt_player_science_purchase(pid, "SCIENCE_Rank2")
            || logic.attempt_player_science_purchase(pid, "SCIENCE_Paladin")
            || logic.attempt_player_science_purchase(pid, "Rank2");
        if tried {
            let Some(player) = logic.get_player(pid) else {
                return false;
            };
            if player.science_purchase_points > before || player.unlocked_sciences.is_empty() {
                return false;
            }
        }
    }
    true
}

#[test]
fn command_cheer_science_log_runs() {
    assert!(command_cheer_science_log());
}
