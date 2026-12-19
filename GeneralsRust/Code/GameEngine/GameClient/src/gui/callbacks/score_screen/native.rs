//! ScoreScreen.cpp data and lifecycle for hosts that own their presentation.
//! No window tree is needed to rank the outgoing roster or advance a campaign.
use super::*;

pub struct Row {
    pub label: String,
    pub color: u32,
    pub icon: String,
    /// The seven retail columns, followed by total spending for economic comparisons.
    pub counters: Option<[i32; 8]>,
}

impl Row {
    fn player(player: &ScoreScreenPlayerSnapshot, generic: bool) -> Self {
        let score = &player.score_keeper;
        Self {
            label: if generic {
                "GUI:Player".into()
            } else {
                player.display_name.clone()
            },
            color: player.color_argb,
            icon: player.side_icon.clone(),
            counters: (!player.is_observer).then(|| {
                [
                    score.get_total_units_built(),
                    score.get_total_units_lost(),
                    score.get_total_units_destroyed(),
                    score.get_total_buildings_built(),
                    score.get_total_buildings_lost(),
                    score.get_total_buildings_destroyed(),
                    score.get_total_money_earned(),
                    score.get_total_money_spent(),
                ]
            }),
        }
    }
}

pub fn rows(snapshot: &ScoreScreenAcademySnapshot) -> Vec<Row> {
    let roster = snapshot.player_roster.as_deref().unwrap_or_default();
    if snapshot
        .replay_multiplayer
        .unwrap_or(snapshot.is_single_player != Some(true))
    {
        return ranked_snapshot_players(roster)
            .1
            .into_values()
            .rev()
            .map(|p| Row::player(p, false))
            .collect();
    }
    let Some(local) = roster.iter().find(|p| p.is_local).and_then(|p| {
        if p.is_observer {
            roster.iter().find(|p| p.is_human)
        } else {
            Some(p)
        }
    }) else {
        return Vec::new();
    };
    let mut rows = vec![Row::player(local, true)];
    for (label, score, color) in
        campaign_side_rows(roster, local, snapshot.is_single_player == Some(true))
    {
        rows.push(Row {
            label,
            color,
            icon: score.side_icon,
            counters: Some([
                score.total_units_built,
                score.total_units_lost,
                score.total_units_destroyed,
                score.total_buildings_built,
                score.total_buildings_lost,
                score.total_buildings_destroyed,
                score.total_money_earned,
                score.total_money_spent,
            ]),
        });
    }
    rows
}

pub fn begin(snapshot: &ScoreScreenAcademySnapshot, effects: &mut WindowEventEffects<'_>) {
    let roster = snapshot.player_roster.as_deref().unwrap_or_default();
    let local = roster.iter().find(|p| p.is_local);
    let mode = if snapshot.replay_multiplayer.is_some() {
        ScoreScreenType::Replay
    } else if snapshot.is_single_player == Some(true) {
        if let Some(manager) = effects.campaign_manager.as_deref_mut() {
            if let Some(player) = local {
                manager.set_rank_points(player.rank_points);
            }
            manager.set_game_difficulty(match snapshot.session_difficulty {
                Some(0) => CampaignDifficulty::Easy,
                Some(2) => CampaignDifficulty::Hard,
                _ => CampaignDifficulty::Normal,
            });
        }
        ScoreScreenType::SinglePlayer
    } else if snapshot.is_skirmish == Some(true) {
        if let (Some(player), Some(outcome)) =
            (local.filter(|p| !p.is_observer), snapshot.skirmish_outcome)
        {
            let setup = get_skirmish_setup(effects.window_manager_owner);
            let setup = match setup.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            persist_snapshot_skirmish_honors(
                setup.lobby(),
                player,
                &outcome,
                &player.score_keeper,
                snapshot.end_frame,
            );
        }
        ScoreScreenType::Skirmish
    } else {
        ScoreScreenType::Lan
    };
    *effects.score_screen_mut() = ScoreScreenState {
        screen_type: mode,
        play_music: true,
        need_finish_singleplayer_init: mode == ScoreScreenType::SinglePlayer,
        ..Default::default()
    };
}

#[derive(Default)]
pub struct CampaignUpdate {
    pub checkpoint: Option<CampaignCheckpoint>,
    pub challenge: Option<(String, String)>,
    pub waiting: bool,
    pub next: Option<&'static str>,
}

pub fn tick(effects: &mut WindowEventEffects<'_>) -> CampaignUpdate {
    let mut update = CampaignUpdate::default();
    if std::mem::take(&mut effects.score_screen_mut().need_finish_singleplayer_init) {
        finish_single_player_init(effects, Some(&mut update));
        if update.checkpoint.is_some() {
            finalize_single_player_init(effects);
        }
    }
    update_final_victory_movie_wait(effects);
    update.waiting = effects.score_screen().waiting_for_final_victory_movie;
    if !update.waiting {
        update_score_screen_music(effects);
    }
    if effects.score_screen().screen_type == ScoreScreenType::SinglePlayer {
        update.next = effects.campaign_manager.as_deref().map(|manager| {
            if effects.score_screen().button_is_finish_campaign {
                "GUI:EndCampaign"
            } else if manager.is_victorious() || update.checkpoint.is_some() {
                "GUI:SaveAndContinue"
            } else {
                "GUI:Retry"
            }
        });
    }
    update
}

pub fn leave(effects: &mut WindowEventEffects<'_>, advance: bool) {
    if effects.has_menu_audio() {
        effects.stop_the_music_fade();
    }
    *effects.score_screen_mut() = ScoreScreenState::default();
    if advance {
        // The native owner has already checked the installation and retains
        // the report on failure so the player can retry without a WND modal.
        request_next_campaign_game(effects);
    } else if let Some(manager) = effects.campaign_manager.as_deref_mut() {
        manager.set_campaign("");
    }
}

pub fn save_replay(
    inputs: &crate::gui::shell::replay_menu::ReplayMenuInputs,
    name: &str,
    overwrite: bool,
) -> std::io::Result<bool> {
    let name = name.trim();
    let invalid = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Choose a different replay name.",
        )
    };
    if name.is_empty()
        || name.ends_with('.')
        || name.eq_ignore_ascii_case(&inputs.last_replay_filename)
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    let path = |name: &str| {
        inputs
            .replay_directory
            .join(format!("{}{}", name, inputs.replay_extension))
    };
    let target = path(name);
    if !overwrite && target.try_exists()? {
        return Ok(false);
    }
    crate::gui::shell::replay_menu::copy_replay_file(&path(&inputs.last_replay_filename), &target)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::game_common::Relationship;

    fn player(id: i32, earned: i32) -> ScoreScreenPlayerSnapshot {
        let mut score_keeper = game_engine::common::rts::score_keeper::ScoreKeeper::new();
        score_keeper.add_money_earned(earned);
        score_keeper.add_money_spent(earned / 2);
        ScoreScreenPlayerSnapshot {
            id,
            player_name: format!("player{id}"),
            display_name: format!("Commander {id}"),
            side: "USA".into(),
            base_side: "USA".into(),
            color_argb: 0xff112233,
            side_icon: "USA".into(),
            score_screen_image: String::new(),
            is_local: id == 0,
            is_observer: false,
            is_human: id == 0,
            is_neutral: false,
            is_active: true,
            has_objects: true,
            list_in_score_screen: true,
            relationship_to_local: Relationship::Enemies,
            rank_points: 0,
            score_keeper,
        }
    }

    #[test]
    fn scores_use_outgoing_roster_and_campaign_aggregation_without_a_layout() {
        let mut snapshot = ScoreScreenAcademySnapshot {
            end_frame: 120,
            show_advice: false,
            advice: Default::default(),
            player_roster: Some(vec![player(0, 300), player(1, 700), player(2, 100)]),
            is_single_player: Some(false),
            is_skirmish: Some(true),
            session_difficulty: None,
            skirmish_outcome: None,
            replay_multiplayer: None,
            map_name: String::new(),
            recorded_replay: None,
        };
        let ranked = rows(&snapshot);
        assert_eq!(ranked.len(), 3);
        assert_eq!(ranked[0].label, "Commander 1");
        assert_eq!(&ranked[1].counters.unwrap()[6..], &[300, 150]);
        snapshot.is_single_player = Some(true);
        snapshot.is_skirmish = Some(false);
        let campaign = rows(&snapshot);
        assert_eq!(campaign.len(), 2);
        assert_eq!(campaign[0].label, "GUI:Player");
        assert_eq!(campaign[1].label, "GUI:USAEnemies");
        assert_eq!(&campaign[1].counters.unwrap()[6..], &[800, 400]);
        snapshot.replay_multiplayer = Some(true);
        snapshot.player_roster.as_mut().unwrap()[2].is_observer = true;
        let replay = rows(&snapshot);
        assert_eq!(replay.len(), 3);
        assert!(replay[2].counters.is_none());
    }

    #[test]
    fn named_replay_requires_confirmation_and_preserves_the_last_recording() {
        use crate::gui::shell::replay_menu::{ReplayMenuInputs, ReplayMenuMetadataPolicy};
        let dir = tempfile::tempdir().unwrap();
        let inputs = ReplayMenuInputs {
            replay_directory: dir.path().to_owned(),
            replay_extension: ".rep".into(),
            last_replay_filename: "00000000".into(),
            current_version: String::new(),
            current_version_number: 0,
            current_exe_crc: 0,
            current_ini_crc: 0,
            metadata: ReplayMenuMetadataPolicy {
                limits: game_engine::common::recorder::ReplayMenuMetadataLimits {
                    color_count: 0,
                    player_template_count: 0,
                },
                slot_labels: Default::default(),
                map_extension: ".map".into(),
            },
            map_cache: std::sync::Arc::new(std::sync::Mutex::new(
                crate::map_util::MapCache::new_owned(),
            )),
        };
        let source = dir.path().join("00000000.rep");
        let target = dir.path().join("My game.rep");
        std::fs::write(&source, b"recording").unwrap();
        std::fs::write(&target, b"prior").unwrap();
        for invalid in ["", " ", "00000000", "other/path", "..\\escape"] {
            assert!(save_replay(&inputs, invalid, true).is_err());
        }
        assert!(!save_replay(&inputs, "My game", false).unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), b"prior");
        assert!(save_replay(&inputs, "My game", true).unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), b"recording");
        assert_eq!(std::fs::read(&source).unwrap(), b"recording");
    }
}
