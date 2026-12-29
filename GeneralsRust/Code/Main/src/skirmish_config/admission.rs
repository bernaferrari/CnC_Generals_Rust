//! Slot resolution and skirmish admission into Main `GameLogic`.

use super::*;

fn resolve_skirmish_slots<'a>(
    config: &'a SkirmishMatchConfig,
    definitions: &game_engine::common::rts::player_template::PlayerTemplateStore,
    random: &mut game_engine::common::random_value::RandomState,
    multiplayer: Option<&game_engine::common::ini::ini_multiplayer::MultiplayerSettings>,
) -> Result<Vec<ResolvedSkirmishEntry<'a>>, String> {
    let mut active_slots: Vec<&SkirmishSlotConfig> =
        config.slots.iter().filter(|slot| slot.is_active).collect();
    if active_slots.is_empty() {
        return Err("skirmish config produced no active players".into());
    }
    active_slots.sort_by_key(|slot| slot.slot_index);

    let mut previous_slot = None;
    for slot in &active_slots {
        if slot.slot_index >= MAX_SLOTS {
            return Err(format!(
                "Skirmish slot {} is outside C++ MAX_SLOTS ({MAX_SLOTS})",
                slot.slot_index
            ));
        }
        if previous_slot == Some(slot.slot_index) {
            return Err(format!(
                "Skirmish slot {} appears more than once",
                slot.slot_index
            ));
        }
        previous_slot = Some(slot.slot_index);
    }

    // Validate every requested name/index pair before any GameLogic reset.
    // Random identities are the only selections that C++ resolves at game
    // start, after `InitGameLogicRandom(GameInfo::getSeed())`.
    let mut exact: Vec<Option<(PlayerTemplateIdentity, Team)>> =
        Vec::with_capacity(active_slots.len());
    let mut needs_random = false;
    for slot in &active_slots {
        match &slot.player_template {
            SkirmishPlayerTemplateSelection::Exact {
                template_name,
                template_index,
            } => exact.push(Some(resolve_exact_skirmish_template_in(
                template_name,
                *template_index,
                definitions,
            )?)),
            SkirmishPlayerTemplateSelection::Observer => {
                exact.push(Some(resolve_observer_skirmish_template(definitions)?));
            }
            SkirmishPlayerTemplateSelection::Random => {
                needs_random = true;
                exact.push(None);
            }
        }
    }

    let candidates = needs_random
        .then(|| random_skirmish_template_candidates_in(config.old_factions_only, definitions));
    if needs_random && candidates.as_ref().is_some_and(Vec::is_empty) {
        return Err("no eligible PlayerTemplate is available for Random Skirmish selection".into());
    }

    if config.recorded_palette.is_some() && multiplayer.is_none() {
        return Err("replay palette requires receiving world multiplayer settings".into());
    }

    // CPP checkForDuplicateColors descends slots, preserving the first index.
    // The temporary selection stream is installed into the receiving match once.
    let mut colors = config.source_game_info.as_ref()
        .map(|(source, _)| source.slots.iter().map(|s| s.color).collect::<Vec<_>>())
        .or_else(|| config.recorded_palette.map(|colors| colors.to_vec()));
    let palette = match multiplayer {
        Some(settings) => settings.color_definitions.clone(),
        None => game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(|settings| {
            settings.color_definitions.clone()
        }),
    };
    if let Some(colors) = colors.as_mut() {
        for slot in active_slots.iter().rev() {
            let color = colors[slot.slot_index];
            if color >= 0 && (color as usize) < palette.len() {
                colors[slot.slot_index] = -1;
                if !colors.contains(&color) {
                    colors[slot.slot_index] = color;
                }
            }
        }
        let random = active_slots
            .iter()
            .filter(|s| colors[s.slot_index] == -1)
            .count();
        let available = (0..palette.len())
            .filter(|index| !colors.contains(&(*index as i32)))
            .count();
        if available < random {
            return Err(format!(
                "not enough authored colors for occupied Random slots: palette={} random={random} available={available} colors={colors:?}",
                palette.len()
            ));
        }
    }
    // Caller supplies the driving match's seeded scoped stream; never
    // broadcast to other sessions or the process fallback here.
    active_slots
        .into_iter()
        .zip(exact)
        .map(|(slot, resolved)| {
            let (player_template, team) = match resolved {
                Some(resolved) => resolved,
                None => resolve_random_skirmish_template(
                    config.random_seed,
                    candidates
                        .as_deref()
                        .expect("random candidates validated above"),
                    random,
                )?,
            };
            // CPP populateRandomSideAndColor resolves color immediately after
            // this slot's faction, before advancing to the next occupied slot.
            let color = if let Some(colors) = colors.as_mut() {
                let mut index = colors[slot.slot_index];
                if index == -1 {
                    loop {
                        index = random.next_int(0, palette.len() as i32 - 1);
                        if !colors.contains(&index) {
                            break;
                        }
                    }
                    colors[slot.slot_index] = index;
                }
                // Occupied observers use the same selected authored colors as
                // every other slot (CPP GameLogic.cpp763–778). -2 identifies
                // the template; it is never a newly admitted color selection.
                let definition = usize::try_from(index)
                    .ok()
                    .and_then(|i| palette.get(i))
                    .ok_or("invalid authored selected color index")?;
                let rgb = |packed: u32| {
                    (
                        ((packed >> 16) & 255) as u8,
                        ((packed >> 8) & 255) as u8,
                        (packed & 255) as u8,
                    )
                };
                Some(ResolvedSkirmishColor {
                    index,
                    rgb: rgb(definition.get_color()),
                    night_rgb: rgb(definition.night_color),
                })
            } else {
                None
            };
            Ok(ResolvedSkirmishEntry {
                slot,
                player_template,
                team,
                color,
            })
        })
        .collect()
}

#[cfg(test)]
pub(super) fn resolve_skirmish_slots_for_owner<'a>(
    config: &'a SkirmishMatchConfig,
    definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    random: &mut game_engine::common::random_value::RandomState,
) -> Result<Vec<ResolvedSkirmishEntry<'a>>, String> {
    resolve_skirmish_slots_for_owner_with_settings(config, definitions, random, None)
}

pub(super) fn resolve_skirmish_slots_for_owner_with_settings<'a>(
    config: &'a SkirmishMatchConfig,
    definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    random: &mut game_engine::common::random_value::RandomState,
    multiplayer: Option<&game_engine::common::ini::ini_multiplayer::MultiplayerSettings>,
) -> Result<Vec<ResolvedSkirmishEntry<'a>>, String> {
    match definitions {
        Some(definitions) => resolve_skirmish_slots(config, definitions, random, multiplayer),
        None => {
            game_engine::common::ini::ensure_player_templates_loaded();
            resolve_skirmish_slots(
                config,
                &game_engine::common::rts::player_template::get_player_template_store(),
                random,
                multiplayer,
            )
        }
    }
}

/// Apply full skirmish configuration to the authoritative Main GameLogic.
///
/// This is the shipped offline match-start path for C++ GameInfo slots. Every
/// active human/AI resolves and binds its exact PlayerTemplate before the
/// caller can load a map; base `Team` is only an auxiliary routing value.
pub fn apply_skirmish_config(
    logic: &mut GameLogic,
    config: &SkirmishMatchConfig,
) -> Result<(), String> {
    apply_skirmish_config_for_mode(logic, config, GameMode::Skirmish)
}

pub(crate) fn apply_skirmish_config_for_mode(
    logic: &mut GameLogic,
    config: &SkirmishMatchConfig,
    mode: GameMode,
) -> Result<(), String> {
    let settings = logic.definitions.player_setup.multiplayer_definitions.clone();
    apply_skirmish_config_for_mode_with_settings(logic, config, mode, settings.as_deref(), None)
}

pub(crate) fn apply_skirmish_config_for_mode_with_effects(
    logic: &mut GameLogic,
    config: &SkirmishMatchConfig,
    mode: GameMode,
    effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
) -> Result<(), String> {
    let settings = logic.definitions.player_setup.multiplayer_definitions.clone();
    apply_skirmish_config_for_mode_with_settings(
        logic,
        config,
        mode,
        settings.as_deref(),
        Some(effects),
    )
}

/// Apply a skirmish using the setup's own authored multiplayer settings.
///
/// The receiving world should also have its own player-template definitions
/// admitted before this call. This supplies the multiplayer settings for
/// admission; it does not replace the other engine startup services.
pub fn apply_skirmish_config_with_multiplayer_settings(
    logic: &mut GameLogic,
    config: &SkirmishMatchConfig,
    multiplayer: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings,
) -> Result<(), String> {
    apply_skirmish_config_for_mode_with_settings(
        logic,
        config,
        GameMode::Skirmish,
        Some(multiplayer),
        None,
    )
}

fn apply_skirmish_config_for_mode_with_settings(
    logic: &mut GameLogic,
    config: &SkirmishMatchConfig,
    mode: GameMode,
    multiplayer: Option<&game_engine::common::ini::ini_multiplayer::MultiplayerSettings>,
    mut effects: Option<&mut crate::game_logic::ScriptPresentationEffects<'_>>,
) -> Result<(), String> {
    // Bind this world's Common/World/Main for player-template resolve and start.
    logic.with_own_services_mut(|logic| {
        // Validate/resolve the candidate without changing an existing match on
        // error. Replay admission uses the same GameInfo seed in this config.
        let mut selection = game_engine::common::random_value::RandomState::default();
        selection.seed_random(config.random_seed);
        let resolved_slots = resolve_skirmish_slots_for_owner_with_settings(
            config,
            logic.definitions.player_setup.player_template_definitions.as_ref(),
            &mut selection,
            multiplayer,
        )?;
        // New admission metadata must reject before reset/seed side effects. This
        // scratch validation does not perform start selection or retain a second owner.
        saved_admission::SavedSkirmishAdmission::capture_with_settings(
            config,
            &config.slots,
            &resolved_slots,
            multiplayer,
        )?;
        if let Some(effects) = effects.as_deref_mut() {
            logic
                .validate_reset_with_effects(effects)
                .map_err(|error| error.to_string())?;
        }
        logic.set_logic_random_seed(config.random_seed);
        let stream = logic.timing.logic_random.clone();
        game_engine::common::random_value::with_session_random(&stream, || {
            if let Some(effects) = effects {
                logic
                    .start_new_game_for_resolved_players_with_effects(mode, effects)
                    .map_err(|error| error.to_string())?;
            } else {
                logic.start_new_game_for_resolved_players(mode)?;
            }
            // Carry faction-selection draws into the admitted match stream before
            // the subsequent start-position selection.
            logic.timing.logic_random.set_seed_words(selection.seed_words());

            let mut assigned = config.slots.clone();
            populate_random_start_position(&mut assigned, &config.map, &logic.timing.logic_random);

            let admission = saved_admission::SavedSkirmishAdmission::capture_with_settings(
                config,
                &assigned,
                &resolved_slots,
                multiplayer,
            )?;
            admit_resolved_slots(logic, config, &assigned, resolved_slots, multiplayer)?;
            admission.admit_local_selection(logic);
            logic.definitions.player_setup.initial_skirmish_admission = Some(Box::new(admission));
            logic.definitions.player_setup.multiplayer_definitions =
                multiplayer.map(|settings| std::sync::Arc::new(settings.clone()));
            if mode == GameMode::Replay {
                logic.apply_replay_observer_as_local_player();
            }
            Ok(())
        })
    })
}

/// The ordinary player admission kernel, also used with already-resolved saved
/// inputs. Restore never runs faction/start selection, seeding or recorder setup.
pub(super) fn admit_resolved_slots(
    logic: &mut GameLogic,
    config: &SkirmishMatchConfig,
    assigned: &[SkirmishSlotConfig],
    resolved_slots: Vec<ResolvedSkirmishEntry<'_>>,
    multiplayer: Option<&game_engine::common::ini::ini_multiplayer::MultiplayerSettings>,
) -> Result<(), String> {
    // GameInfo stores unsigned Money; the UI snapshot's Int is its bit
    // representation, including zero and values above i32::MAX.
    let cash = config.rules.starting_cash as u32;
    logic.set_session_starting_cash(cash);
    let mut human_id: Option<u32> = None;

    for resolved in resolved_slots {
        let mut selected_slot = resolved.slot.clone();
        if let Some(color) = resolved.color {
            selected_slot.color_rgb = color.rgb;
        }
        let slot = &selected_slot;
        let night_rgb = resolved
            .color
            .map(|color| color.night_rgb)
            .unwrap_or_else(|| {
                crate::game_logic::host_gamedata_lobby::multiplayer_night_rgb_for_day(
                    slot.color_rgb,
                )
            });
        let team = resolved.team;
        let player_id = slot.slot_index as u32;
        let start_position = assigned
            .iter()
            .find(|s| s.slot_index == slot.slot_index)
            .map(|s| s.start_position)
            .unwrap_or(slot.start_position);
        let mut player = Player::new(player_id, team, &slot.player_name, slot.is_human);
        // CPP GameLogic1308 authors from the occupied lobby slot, not its
        // rank among occupied slots. Retain that identity before map load.
        player.map_side.map_player_name = format!("player{}", slot.slot_index);
        // C++ Player::init starts with GameInfo cash, then an authored
        // non-zero PlayerTemplate Money value may replace it.
        player.resources.supplies = cash;
        player.color_rgb = slot.color_rgb;
        player.color_night_rgb = night_rgb;

        player.start_position = start_position;
        player.alliance_team = slot.team;
        logic.add_player(player);

        // This binds the exact template's side, starting money, sciences,
        // production maps, and starting assets *before* map load. Reapply
        // GameInfo slot fields that C++ Player::initFromDict applies after
        // Player::init(PlayerTemplate), especially playerColor.
        if !logic.bind_player_template_identity(player_id, resolved.player_template) {
            return Err(format!(
                "validated Skirmish PlayerTemplate failed to bind for slot {}",
                slot.slot_index
            ));
        }
        // `player_template_bindings` is session state retained by Main's
        // map-load preserve path. This is the resolved concrete identity;
        // downstream setup must use it rather than revisit this `Random`
        // declaration and roll a second time.
        let player = logic.get_player_mut(player_id).ok_or_else(|| {
            format!(
                "Skirmish player {} disappeared while binding its PlayerTemplate",
                slot.slot_index
            )
        })?;
        player.color_rgb = slot.color_rgb;
        player.color_night_rgb = night_rgb;

        player.start_position = start_position;
        player.alliance_team = slot.team;
        let is_observer = player.is_observer;
        if is_observer {
            player.is_alive = false;
        }
        let _ = player;

        if is_observer {
            if let Ok(mut shroud) = logic.services.world_services.shroud().lock() {
                let _ = shroud.reveal_map_for_player_permanently(player_id);
            }
            if slot.is_human {
                logic.set_radar_forced(true);
                if human_id.is_none() {
                    human_id = Some(player_id);
                }
            }
            continue;
        }

        if slot.is_human && human_id.is_none() {
            human_id = Some(player_id);
        }

        if !slot.is_human {
            let difficulty = slot
                .ai_difficulty
                .as_deref()
                .map(parse_difficulty)
                .unwrap_or(AIDifficulty::Medium);
            logic.add_ai_opponent(player_id, team, difficulty);
            logic.set_ai_difficulty(player_id, difficulty);
        }
    }

    // Apply skirmish game rules that the host currently models.
    // FOW: enable/disable shroud evaluation path on GameLogic when supported.
    logic.set_skirmish_rules(
        config.rules.fog_of_war,
        config.rules.crates_enabled,
        config.rules.limit_superweapons,
        config.rules.allow_tech_buildings,
        config.rules.game_speed,
    );
    logic.set_match_extras(config.rules.extras);

    // C++ startNewGame: ReplayObserver + MultiplayerScripts.scb when numTeams > 1.
    if let Some(settings) = multiplayer {
        let _ = logic.ensure_replay_observer_player_with_settings(settings);
    } else {
        let _ = logic.ensure_replay_observer_player();
    }
    logic.install_replay_observer_side();
    logic.set_install_multiplayer_scripts(skirmish_num_teams(&assigned) > 1);

    let _ = human_id;
    Ok(())
}

/// Client GameInfo identifies the local human, who need not be the host.
/// Standalone skirmishes without a local slot retain their first-human fallback.
pub fn local_faction_from_config(config: &SkirmishMatchConfig) -> String {
    let local = config.source_game_info.as_ref().and_then(|(_, id)| usize::try_from(*id).ok());
    config
        .slots
        .iter()
        .find(|s| s.is_human && s.is_active && local.is_none_or(|id| id == s.slot_index))
        .map(|s| s.faction.clone())
        .unwrap_or_else(|| "USA".into())
}
