//! Recorded GameInfo projection. No Client lobby or current runtime roster is queried.
use super::*;
use game_engine::common::recorder::{ReplayGameInfo, ReplaySlot};

pub(crate) fn config_from_recorded_info(
    info: &ReplayGameInfo,
    definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    multiplayer: Option<&game_engine::common::ini::ini_multiplayer::MultiplayerSettings>,
) -> Result<Option<SkirmishMatchConfig>, String> {
    if info.slots.len() != MAX_SLOTS {
        return Err("recorded GameInfo has an invalid slot count".into());
    }
    let occupied = info.slots.iter().any(|slot| slot.is_occupied);
    if !occupied {
        return Ok(None);
    }
    let multiplayer = multiplayer.ok_or("receiving world has no multiplayer settings")?;
    match definitions {
        Some(store) => config_from_recorded_info_in(info, store, multiplayer),
        None => {
            game_engine::common::ini::ensure_player_templates_loaded();
            config_from_recorded_info_in(
                info,
                &game_engine::common::rts::player_template::get_player_template_store(),
                multiplayer,
            )
        }
    }
}

fn config_from_recorded_info_in(
    info: &ReplayGameInfo,
    store: &game_engine::common::rts::player_template::PlayerTemplateStore,
    multiplayer: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings,
) -> Result<Option<SkirmishMatchConfig>, String> {
    let mut slots = Vec::new();
    for (index, slot) in info.slots.iter().enumerate() {
        let active = slot.is_occupied;
        if active && (slot.color < -1 || slot.color >= multiplayer.get_num_colors()) {
            return Err(format!("recorded slot {index} has invalid color index {}", slot.color));
        }
        let (faction, selection) = if active && (slot.is_observer || slot.player_template == -2) {
            ("Observer".into(), SkirmishPlayerTemplateSelection::Observer)
        } else if active && slot.player_template >= 0 {
            let template = store
                .get_nth_player_template(slot.player_template as usize)
                .ok_or_else(|| {
                    format!(
                        "recorded slot {index} has invalid PlayerTemplate {}",
                        slot.player_template
                    )
                })?;
            let side = template.get_side();
            (
                if side.eq_ignore_ascii_case("America") {
                    "USA".into()
                } else {
                    side.to_string()
                },
                SkirmishPlayerTemplateSelection::Exact {
                    template_name: template.get_name().to_string(),
                    template_index: slot.player_template,
                },
            )
        } else if active && slot.player_template == -1 {
            ("Random".into(), SkirmishPlayerTemplateSelection::Random)
        } else if active {
            return Err(format!(
                "recorded slot {index} has unsupported PlayerTemplate {}",
                slot.player_template
            ));
        } else {
            ("USA".into(), SkirmishPlayerTemplateSelection::Random)
        };
        // GENREP encodes computer players as CE/CM/CH, without names.
        // GameInfo.cpp:207-213 supplies the localized name from slot state.
        let ai = if active && !slot.is_human && !slot.is_observer && slot.player_template != -2 {
            Some(match slot.ai_difficulty {
                1 => ("Easy", "GUI:EasyAI"),
                2 => ("Medium", "GUI:MediumAI"),
                3 => ("Hard", "GUI:HardAI"),
                n => return Err(format!("recorded slot {index} has invalid AI difficulty {n}")),
            })
        } else {
            None
        };
        slots.push(SkirmishSlotConfig {
            slot_index: index,
            is_human: slot.is_human,
            is_active: active,
            player_template: selection,
            faction,
            color_rgb: multiplayer.get_color_value(slot.color)
                .filter(|_| slot.color >= 0)
                .map(|packed| (((packed >> 16) & 255) as u8, ((packed >> 8) & 255) as u8, (packed & 255) as u8))
                .unwrap_or((0, 0, 0)),
            team: slot.team,
            start_position: slot.start_pos,
            player_name: match ai {
                Some((_, label)) if slot.name.is_empty() => label.to_owned(),
                _ => slot.name.clone(),
            },
            ai_difficulty: ai.map(|(difficulty, _)| difficulty.into()),
        });
    }
    let (limit_superweapons, extras) = MatchExtras::unpack(info.superweapon_restriction);
    Ok(Some(SkirmishMatchConfig {
        // A header is not a complete original saved GameInfo v4 record.
        source_game_info: None,
        recorded_palette: Some(std::array::from_fn(|i| info.slots.get(i).map_or(-1, |s| s.color))),
        map: info.map.clone(),
        random_seed: info.seed,
        old_factions_only: info.old_factions_only,
        rules: GameRulesSnapshot {
            starting_cash: info.starting_cash as i32,
            game_speed: 1.0,
            limit_superweapons,
            allow_tech_buildings: true,
            crates_enabled: true,
            fog_of_war: multiplayer.is_shroud_in_multiplayer,
            extras,
        },
        slots,
    }))
}

/// Observer presentation needs only the slot identity/team facts; unlike a
/// replay header, these remain available for valid native admissions that
/// cannot be serialized as GENREP.
pub(crate) fn observer_game_info(
    admission: &saved_admission::SavedSkirmishAdmission,
) -> ReplayGameInfo {
    use super::SkirmishPlayerTemplateSelection;

    let mut info = ReplayGameInfo::new();
    for source in &admission.config.slots {
        let Some(slot) = info.get_slot_mut(source.slot_index) else {
            continue;
        };
        slot.is_occupied = source.is_active;
        slot.is_human = source.is_human;
        slot.is_observer = matches!(
            &source.player_template,
            &SkirmishPlayerTemplateSelection::Observer
        );
        slot.team = source.team;
    }
    info
}

/// Recorder.cpp:466–479,611 writes the lobby before GameLogic.cpp:1228–1229
/// resolves random armies, colors and start positions. Replaying the resolved
/// choices would skip those draws and change the simulation random stream.
/// Keep the resolved admission for saves and for callers without a fresh lobby.
pub(crate) fn recording_info_for_start(
    admission: &saved_admission::SavedSkirmishAdmission,
    lobby: Option<&SkirmishMatchConfig>,
) -> Result<(ReplayGameInfo, i32), String> {
    let (mut info, local) = recording_info(admission)?;
    if let Some(lobby) = lobby {
        for slot in lobby.slots.iter().filter(|slot| slot.is_active) {
            let i = slot.slot_index;
            let recorded = info.slots.get_mut(i)
                .filter(|slot| slot.is_occupied)
                .ok_or("recording lobby slot missing from admission")?;
            if matches!(slot.player_template, SkirmishPlayerTemplateSelection::Random) {
                recorded.player_template = -1;
            }
            recorded.start_pos = slot.start_position;
            if let Some((source, _)) = &lobby.source_game_info {
                recorded.color = source.slots[i].color;
            } else if let Some(colors) = &lobby.recorded_palette {
                recorded.color = colors[i];
            }
        }
    }
    Ok((info, local))
}

/// Freeze the actual resolved start admission, never reconstruct from live players.
pub(crate) fn recording_info(
    admission: &saved_admission::SavedSkirmishAdmission,
) -> Result<(ReplayGameInfo, i32), String> {
    let config = &admission.config;
    let mut info = ReplayGameInfo::new();
    info.map = config.map.clone();
    info.seed = config.random_seed;
    info.starting_cash = config.rules.starting_cash as u32;
    info.superweapon_restriction = u32::from(config.rules.extras.pack(config.rules.limit_superweapons));
    info.old_factions_only = config.old_factions_only;
    if let Some(source) = &admission.source {
        info.crc_interval = source.crc_interval as u32;
        info.local_ip = source.local_ip;
        info.map_crc = source.map_crc;
        info.map_size = source.map_size;
        info.map_contents_mask = source.map_mask as u32;
        info.superweapon_restriction = u32::from(source.superweapon_restriction);
        info.starting_cash = source.starting_cash;
    }
    for slot in &config.slots {
        let destination = info
            .slots
            .get_mut(slot.slot_index)
            .ok_or("recording slot index out of range")?;
        if !slot.is_active {
            continue;
        }
        let template = match slot.player_template {
            SkirmishPlayerTemplateSelection::Exact { template_index, .. } => template_index,
            SkirmishPlayerTemplateSelection::Observer => -2,
            SkirmishPlayerTemplateSelection::Random => {
                return Err("recording start admission is unresolved".into());
            }
        };
        let color = if let Some(source) = &admission.source {
            source.slots[slot.slot_index].color
        } else if let Some(colors) = &config.recorded_palette {
            colors[slot.slot_index]
        } else {
            return Err(format!("native recording slot {} has no observed palette index", slot.slot_index));
        };
        if color < 0 {
            // Old native saves may contain the former white observer sentinel.
            // Reading those saves remains supported; newly written original
            // replay headers must contain a resolved authored index.
            return Err(format!(
                "recording occupied slot {} has unresolved or invalid color index {color}",
                slot.slot_index
            ));
        }
        *destination = ReplaySlot {
            name: slot.player_name.clone(),
            ip: 0,
            is_human: slot.is_human,
            is_observer: template == -2,
            is_occupied: true,
            color,
            player_template: template,
            start_pos: slot.start_position,
            team: slot.team,
            nat: 0,
            port: 0,
            accepted: true,
            has_map: true,
            ai_difficulty: match slot.ai_difficulty.as_deref() {
                Some("Easy") => 1,
                Some("Medium") => 2,
                Some("Hard" | "Brutal") => 3,
                _ if slot.is_human || template == -2 => 0,
                _ => return Err("recording AI difficulty is absent".into()),
            },
            is_open: false,
        };
    }
    Ok((
        info,
        admission.local_slot.map(|slot| slot as i32).unwrap_or(-1),
    ))
}

#[test]
fn recording_preserves_random_lobby_draws_through_genrep() {
    use game_engine::common::ini::ini_multiplayer::MultiplayerSettings;
    use game_engine::common::recorder::{Recorder, RecorderOwnerInputs};
    use game_engine::common::system::skirmish_game_info::SkirmishGameInfo;

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "recording_preserves_random_lobby_draws_through_genrep",
        || {
            let mut settings = MultiplayerSettings::new();
            for (name, color) in [("Gold", 0xffcc00), ("Red", 0xbb0000), ("Blue", 0x0000bb)] {
                settings.new_multiplayer_color_definition(name.into()).set_color(color);
            }
            let mut live = lobby_definition_tests::slot_world();
            let mut lobby = lobby_definition_tests::slot_config(
                &live,
                &golden_skirmish_config("Maps/Random/Random.map"),
            );
            lobby.random_seed = 1_825_000_913;
            lobby.slots[1].player_template = SkirmishPlayerTemplateSelection::Random;
            let mut source = SkirmishGameInfo::default();
            source.in_game = true;
            source.in_progress = true;
            source.map_name = lobby.map.clone();
            source.seed = lobby.random_seed as i32;
            source.starting_cash = lobby.rules.starting_cash as u32;
            for slot in &mut source.slots {
                slot.color = -1;
            }
            source.slots[0].color = 0;
            source.slots[0].state = 5;
            source.slots[1].state = 3;
            for slot in &mut lobby.slots {
                slot.start_position = -1;
                source.slots[slot.slot_index].team_number = slot.team;
            }
            lobby.source_game_info = Some((source, 0));
            apply_skirmish_config_with_multiplayer_settings(&mut live, &lobby, &settings).unwrap();
            let saved = live.definitions.player_setup.initial_skirmish_admission.as_ref().unwrap();
            let (info, local) = recording_info_for_start(saved, Some(&lobby)).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let inputs = RecorderOwnerInputs {
                map: lobby.map.clone(),
                seed: lobby.random_seed,
                replay_directory: dir.path().join("Replays"),
                exe_crc: 0x1234,
                ini_crc: 0x5678,
                save_stats: false,
                stats_directory: dir.path().join("Stats"),
            };
            let mut recorder = Recorder::new_owned(inputs.clone());
            recorder.set_recording_lobby(info, local);
            recorder.set_recording_match(lobby.random_seed, false);
            recorder.start_recording(1, 2, 0, 30).unwrap();
            let filename = format!("{}{}", recorder.last_replay_filename(), recorder.replay_extension());
            recorder.stop_recording();

            let mut reader = Recorder::new_owned(inputs.clone());
            assert!(reader.playback_file_owned(filename.clone(), false).unwrap());
            let header = reader.get_game_info();
            let ai = &header.slots[1];
            assert_eq!((ai.player_template, ai.color, ai.start_pos), (-1, -1, -1));
            assert_eq!(header.slots[0].color, 0);
            assert_eq!(header.slots[0].start_pos, -1);
            let mut playback = lobby_definition_tests::slot_world();
            let definitions = playback.definitions.player_setup.player_template_definitions.as_ref().unwrap();
            let replay = config_from_recorded_info(header, Some(definitions), Some(&settings))
                .unwrap().unwrap();
            assert_eq!(replay.slots[1].player_name, "GUI:MediumAI");
            playback.definitions.player_setup.multiplayer_definitions = Some(std::sync::Arc::new(settings));
            apply_skirmish_config_for_mode(&mut playback, &replay, GameMode::Replay).unwrap();
            playback.timing.replay_pending.reset_recorder_owned(inputs);
            assert!(playback.timing.replay_pending.playback_file_owned(filename, false).unwrap());
            assert!(playback.skirmish_or_ai_replay());
            assert_eq!(live.timing.logic_random.seed_words(), playback.timing.logic_random.seed_words());
            let loaded = playback.definitions.player_setup.initial_skirmish_admission.as_ref().unwrap();
            for (expected, actual) in saved.config.slots.iter().zip(&loaded.config.slots) {
                assert_eq!(expected.player_template, actual.player_template);
                assert_eq!(expected.start_position, actual.start_position);
                assert_eq!(expected.color_rgb, actual.color_rgb);
            }
        },
    );
}
