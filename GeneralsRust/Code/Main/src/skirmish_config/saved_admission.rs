//! Resolved initial inputs retained by one match. Current Player/Team state is
//! deliberately not a reconstruction source. GameStateMap.cpp395–426 restores
//! these before PlayerList/TeamFactory consume the prepared map sides.
use super::*;
use game_engine::common::system::skirmish_game_info::{SKIRMISH_MAX_SLOTS, SkirmishGameInfo};
use std::collections::HashSet;

type MultiplayerSettings = game_engine::common::ini::ini_multiplayer::MultiplayerSettings;

fn with_receiving_multiplayer<R>(
    settings: Option<&MultiplayerSettings>,
    f: impl FnOnce(&MultiplayerSettings) -> R,
) -> R {
    match settings {
        Some(settings) => f(settings),
        None => game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(f),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct SavedSkirmishAdmission {
    pub config: SkirmishMatchConfig,
    /// Only genuine GameInfo observations may produce original v4 bytes.
    pub source: Option<SkirmishGameInfo>,
    pub local_slot: Option<u32>,
    /// Immutable origin of the local selection, independent of whether a
    /// complete original stream can be emitted for this native admission.
    pub local_slot_from_client: bool,
}

/// The map's original scripts remain installed. Only the runtime controller
/// and the PlayerList used by client and script queries change at takeover.
pub(crate) fn sync_fork_controllers(world: &mut GameLogic) {
    use gamelogic::player::{GameDifficulty, PlayerType};

    let Some(branch) = world.definitions.player_setup.initial_skirmish_admission.as_deref() else {
        return;
    };
    let slots: Vec<_> = branch
        .config
        .slots
        .iter()
        .filter(|slot| slot.is_active)
        .map(|slot| {
            (
                slot.slot_index as u32,
                slot.is_human,
                match slot.ai_difficulty.as_deref() {
                    Some("Easy") => GameDifficulty::Easy,
                    Some("Hard" | "Brutal") => GameDifficulty::Hard,
                    _ => GameDifficulty::Normal,
                },
            )
        })
        .collect();
    for (id, human, level) in slots {
        let Some(player) = world.get_player_mut(id) else {
            continue;
        };
        if player.is_observer || player.team == crate::game_logic::Team::Neutral {
            continue;
        }
        player.is_human = human;
        player.map_side.is_skirmish_ai = !human;
        if let Ok(list) = world.services.world_services.players().read()
            && let Some(core) = list.get_player(id as i32)
            && let Ok(mut player) = core.write()
        {
            player.set_player_type(
                if human {
                    PlayerType::Human
                } else {
                    PlayerType::Computer
                },
                !human,
            );
            if !human {
                player.set_difficulty(level);
            }
        }
    }
}

fn resolved_original_color(slot: &SkirmishSlotConfig, color: i32) -> bool {
    color >= 0
        || (matches!(
            slot.player_template,
            SkirmishPlayerTemplateSelection::Observer
        ) && color == -2)
}

impl SavedSkirmishAdmission {
    #[cfg(test)]
    pub(super) fn capture(
        config: &SkirmishMatchConfig,
        assigned: &[SkirmishSlotConfig],
        resolved: &[ResolvedSkirmishEntry<'_>],
    ) -> Result<Self, String> {
        Self::capture_with_settings(config, assigned, resolved, None)
    }

    pub(super) fn capture_with_settings(
        config: &SkirmishMatchConfig,
        assigned: &[SkirmishSlotConfig],
        resolved: &[ResolvedSkirmishEntry<'_>],
        multiplayer: Option<&game_engine::common::ini::ini_multiplayer::MultiplayerSettings>,
    ) -> Result<Self, String> {
        let mut config_copy = config.clone();
        let observed = config_copy.source_game_info.take();
        config_copy.slots = assigned.to_vec();
        for slot in &mut config_copy.slots {
            if !slot.is_active {
                continue;
            }
            let selected = resolved
                .iter()
                .find(|r| r.slot.slot_index == slot.slot_index)
                .ok_or("resolved initial slot is missing")?;
            if let Some(color) = selected.color {
                slot.color_rgb = color.rgb;
            }
            if let (Some(colors), Some(color)) = (&mut config_copy.recorded_palette, selected.color) {
                colors[slot.slot_index] = color.index;
            }
            if matches!(
                slot.player_template,
                SkirmishPlayerTemplateSelection::Observer
            ) {
                continue;
            }
            slot.player_template = SkirmishPlayerTemplateSelection::Exact {
                template_name: selected.player_template.template_name.clone(),
                template_index: selected
                    .player_template
                    .template_index
                    .ok_or("resolved initial template has no index")?,
            };
        }
        let (mut source, source_local) = match observed {
            Some((info, local)) => (Some(info), u32::try_from(local).ok()),
            None => (None, None),
        };
        if let Some(info) = &mut source {
            // Random faction/start selection has now completed once, matching
            // the source's saved current fields. Original fields stay intact.
            for slot in config_copy.slots.iter().filter(|slot| slot.is_active) {
                let raw_template = match &slot.player_template {
                    SkirmishPlayerTemplateSelection::Exact { template_index, .. } => {
                        *template_index
                    }
                    SkirmishPlayerTemplateSelection::Observer => -2,
                    SkirmishPlayerTemplateSelection::Random => {
                        unreachable!("initial selection resolved")
                    }
                };
                info.slots[slot.slot_index].player_template = raw_template;
                info.slots[slot.slot_index].start_pos = slot.start_position;
                if let Some(color) = resolved
                    .iter()
                    .find(|r| r.slot.slot_index == slot.slot_index)
                    .and_then(|r| r.color)
                {
                    info.slots[slot.slot_index].color = color.index;
                }
            }
        }
        let local_slot = if source.is_some() && source_local.is_none() {
            // Before GameInfo enters inGame its local-slot query returns -1.
            // Offline admission can prove a sole human, never guess among
            // several humans (the deferred network/local-IP domain).
            let mut humans = config_copy
                .slots
                .iter()
                .filter(|s| s.is_active && s.is_human);
            let local = humans.next().map(|s| s.slot_index as u32);
            if humans.next().is_some() {
                return Err(
                    "genuine initial GameInfo has multiple humans without an explicit local slot"
                        .into(),
                );
            }
            local
        } else {
            source_local.or_else(|| {
                config_copy
                    .slots
                    .iter()
                    .filter(|s| s.is_active && s.is_human)
                    .min_by_key(|s| s.slot_index)
                    .map(|s| s.slot_index as u32)
            })
        };
        let local_slot_from_client = source.is_some();
        // Native Main already projected unresolved lobby colors into its typed
        // RGB input. Preserve that exact native input, but never turn Random
        // (-1), an invalid index, or a mismatched palette into an invented
        // original selected-color index (GameLogic.cpp763–778).
        // Availability is decided once at initial admission. Later embedded
        // scratch-map paths never replace this stored logical map identity.
        let original_record_complete = source.as_ref().is_some_and(|info| {
            // Source menu enters and starts the match before new-game admission.
            // A direct pre-start observation stays native-only; never invent flags.
            info.in_game
                && info.in_progress
                && info.map_name == config_copy.map
                && config_copy
                    .slots
                    .iter()
                    .filter(|slot| slot.is_active)
                    .all(|slot| {
                        let color = info.slots[slot.slot_index].color;
                        let agrees = |settings: &game_engine::common::ini::ini_multiplayer::MultiplayerSettings| {
                            settings.get_color_value(color).is_some_and(|packed| {
                                (
                                    ((packed >> 16) & 255) as u8,
                                    ((packed >> 8) & 255) as u8,
                                    (packed & 255) as u8,
                                ) == slot.color_rgb
                            })
                        };
                        resolved_original_color(slot, color)
                            && match multiplayer {
                                Some(settings) => agrees(settings),
                                None => game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(agrees),
                            }
                    })
        });
        if !original_record_complete {
            source = None;
        }
        let result = Self {
            config: config_copy,
            source,
            local_slot,
            local_slot_from_client,
        };
        result.validate()?;
        Ok(result)
    }

    /// Import only facts present in a genuine original v4 stream. Original
    /// GameLogic wire remains a separate capability of the save reader.
    #[cfg(test)]
    pub(crate) fn from_original_in(
        info: SkirmishGameInfo,
        store: &game_engine::common::rts::player_template::PlayerTemplateStore,
    ) -> Result<Self, String> {
        Self::from_original_with_settings(info, store, None)
    }

    pub(crate) fn from_original_with_settings(
        info: SkirmishGameInfo,
        store: &game_engine::common::rts::player_template::PlayerTemplateStore,
        multiplayer: Option<&MultiplayerSettings>,
    ) -> Result<Self, String> {
        let mut slots = Vec::with_capacity(SKIRMISH_MAX_SLOTS);
        for (index, source) in info.slots.iter().enumerate() {
            if !(0..=5).contains(&source.state) {
                return Err("invalid original GameInfo slot state".into());
            }
            let active = (2..=5).contains(&source.state);
            let (selection, faction, color) = if active {
                let (template, selection) = if source.player_template == -2 {
                    let template = store
                        .find_template("FactionObserver")
                        .filter(|template| template.is_observer())
                        .ok_or("original occupied observer requires receiving FactionObserver")?;
                    (template, SkirmishPlayerTemplateSelection::Observer)
                } else {
                    let template = store
                        .get_nth_player_template_signed(source.player_template)
                        .ok_or(
                            "original saved occupied slot has no concrete receiving PlayerTemplate",
                        )?;
                    (
                        template,
                        SkirmishPlayerTemplateSelection::Exact {
                            template_name: template.get_name().to_string(),
                            template_index: source.player_template,
                        },
                    )
                };
                if source.color < 0 && !(source.player_template == -2 && source.color == -2) {
                    return Err(format!(
                        "original saved occupied slot has unresolved or invalid color index {}",
                        source.color
                    ));
                }
                let packed = with_receiving_multiplayer(multiplayer, |settings| {
                    settings.get_color_value(source.color)
                })
                .ok_or_else(|| {
                    format!(
                        "original saved occupied slot has unresolved or invalid color index {}",
                        source.color
                    )
                })?;
                (
                    selection,
                    template.get_side().to_string(),
                    (
                        ((packed >> 16) & 255) as u8,
                        ((packed >> 8) & 255) as u8,
                        (packed & 255) as u8,
                    ),
                )
            } else {
                (
                    SkirmishPlayerTemplateSelection::Random,
                    String::new(),
                    (0, 0, 0),
                )
            };
            slots.push(SkirmishSlotConfig {
                slot_index: index,
                is_human: source.state == 5,
                is_active: active,
                player_template: selection,
                faction,
                color_rgb: color,
                team: source.team_number,
                start_position: source.start_pos,
                player_name: source.name.clone(),
                ai_difficulty: match source.state {
                    2 => Some("Easy".into()),
                    3 => Some("Medium".into()),
                    4 => Some("Hard".into()),
                    _ => None,
                },
            });
        }
        // Offline original import can prove one local human. Multiple humans
        // need the deferred network/local-IP ownership path, never a guessed ID.
        let humans: Vec<_> = slots
            .iter()
            .filter(|s| s.is_active && s.is_human)
            .map(|s| s.slot_index as u32)
            .collect();
        if humans.len() > 1 {
            return Err("original multi-human save requires explicit local slot admission".into());
        }
        let mut rules = GameRulesSnapshot::default_rules();
        rules.starting_cash = info.starting_cash as i32;
        (rules.limit_superweapons, rules.extras) =
            MatchExtras::unpack(u32::from(info.superweapon_restriction));
        rules.fog_of_war =
            with_receiving_multiplayer(multiplayer, |settings| settings.is_shroud_in_multiplayer);
        let result = Self {
            config: SkirmishMatchConfig {
                source_game_info: None,
                recorded_palette: None,
                map: info.map_name.clone(),
                random_seed: info.seed as u32,
                old_factions_only: false,
                rules,
                slots,
            },
            source: Some(info),
            local_slot: humans.first().copied(),
            local_slot_from_client: true,
        };
        result.validate_definitions_with_settings(Some(store), multiplayer)?;
        Ok(result)
    }

    #[cfg(test)]
    pub(crate) fn from_original(info: SkirmishGameInfo) -> Result<Self, String> {
        game_engine::common::ini::ensure_player_templates_loaded();
        Self::from_original_in(
            info,
            &game_engine::common::rts::player_template::get_player_template_store(),
        )
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.config.map.trim().is_empty() || !self.config.rules.game_speed.is_finite() {
            return Err("invalid saved initial Skirmish map/rules".into());
        }
        if self.config.source_game_info.is_some() {
            return Err("nested initial GameInfo observation".into());
        }
        if self.source.is_some() && self.config.recorded_palette.is_some() {
            return Err("conflicting original and replay palette provenance".into());
        }
        let mut ids = HashSet::new();
        let mut active = 0;
        for slot in &self.config.slots {
            if slot.slot_index >= SKIRMISH_MAX_SLOTS || !ids.insert(slot.slot_index) {
                return Err("invalid or duplicate saved initial Skirmish slot".into());
            }
            if !slot.is_active {
                continue;
            }
            active += 1;
            match &slot.player_template {
                SkirmishPlayerTemplateSelection::Exact {
                    template_name,
                    template_index,
                } if !template_name.is_empty() && *template_index >= 0 => {}
                SkirmishPlayerTemplateSelection::Observer => {}
                _ => {
                    return Err(format!(
                        "saved initial slot {} has no resolved PlayerTemplate",
                        slot.slot_index
                    ));
                }
            }
            if let Some(info) = &self.source {
                let raw = &info.slots[slot.slot_index];
                let state = match (slot.is_human, slot.ai_difficulty.as_deref()) {
                    (true, _) => 5,
                    (false, Some("Easy")) => 2,
                    (false, Some("Hard" | "Brutal")) => 4,
                    (false, _) => 3,
                };
                let raw_template = match &slot.player_template {
                    SkirmishPlayerTemplateSelection::Exact { template_index, .. } => {
                        *template_index
                    }
                    SkirmishPlayerTemplateSelection::Observer => -2,
                    SkirmishPlayerTemplateSelection::Random => {
                        unreachable!("resolved admission validated")
                    }
                };
                if !resolved_original_color(slot, raw.color) {
                    return Err(
                        "complete original GameInfo contains an unresolved color index".into(),
                    );
                }
                if raw.state != state
                    || raw.start_pos != slot.start_position
                    || raw.player_template != raw_template
                    || raw.team_number != slot.team
                {
                    return Err(format!(
                        "original GameInfo disagrees with saved initial slot {}",
                        slot.slot_index
                    ));
                }
            }
        }
        if active == 0 {
            return Err("saved initial Skirmish admission has no occupied slots".into());
        }
        if let Some(local) = self.local_slot {
            if !self
                .config
                .slots
                .iter()
                .any(|s| s.is_active && s.is_human && s.slot_index == local as usize)
            {
                return Err("saved initial local slot is not an occupied human".into());
            }
        }
        if self.source.is_some() && !self.local_slot_from_client {
            return Err("original GameInfo has no genuine local selection provenance".into());
        }
        if self.local_slot_from_client
            && self.local_slot.is_none()
            && self.config.slots.iter().any(|s| s.is_active && s.is_human)
        {
            return Err("genuine initial admission has no local human selection".into());
        }
        if let Some(info) = &self.source {
            if info.map_name != self.config.map {
                return Err(
                    "complete original GameInfo disagrees with admitted map identity".into(),
                );
            }
            if info.seed as u32 != self.config.random_seed
                || info.starting_cash != self.config.rules.starting_cash as u32
                || MatchExtras::unpack(u32::from(info.superweapon_restriction))
                    != (self.config.rules.limit_superweapons, self.config.rules.extras)
            {
                return Err("original GameInfo disagrees with saved initial rules".into());
            }
            let occupied = info
                .slots
                .iter()
                .filter(|s| (2..=5).contains(&s.state))
                .count();
            if occupied != active || info.slots.iter().any(|s| !(0..=5).contains(&s.state)) {
                return Err("original GameInfo occupied slot coverage differs".into());
            }
            info.validate()?;
        }
        Ok(())
    }

    /// Validate actual receiving definitions before any candidate reset/map IO.
    #[cfg(test)]
    pub(crate) fn validate_definitions(
        &self,
        definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    ) -> Result<(), String> {
        self.validate_definitions_with_settings(definitions, None)
    }

    pub(crate) fn validate_definitions_with_settings(
        &self,
        definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
        multiplayer: Option<&MultiplayerSettings>,
    ) -> Result<(), String> {
        self.validate()?;
        let _ = resolve_skirmish_slots_for_owner_with_settings(
            &self.config,
            definitions,
            &mut game_engine::common::random_value::RandomState::default(),
            multiplayer,
        )?; // all Exact; consumes no random values
        if let Some(colors) = &self.config.recorded_palette {
            for slot in self.config.slots.iter().filter(|slot| slot.is_active) {
                let color = colors[slot.slot_index];
                let agrees = with_receiving_multiplayer(multiplayer, |settings| {
                    color >= 0 && settings.get_color_value(color).is_some_and(|packed| {
                        (((packed >> 16) & 255) as u8, ((packed >> 8) & 255) as u8, (packed & 255) as u8) == slot.color_rgb
                    })
                });
                if !agrees {
                    return Err(format!("saved replay slot {} has a receiving palette/RGB disagreement", slot.slot_index));
                }
            }
        }
        if let Some(info) = &self.source {
            for slot in self.config.slots.iter().filter(|slot| slot.is_active) {
                let color = info.slots[slot.slot_index].color;
                let agrees = with_receiving_multiplayer(multiplayer, |settings| {
                    resolved_original_color(slot, color)
                        && settings.get_color_value(color).is_some_and(|packed| {
                            (
                                ((packed >> 16) & 255) as u8,
                                ((packed >> 8) & 255) as u8,
                                (packed & 255) as u8,
                            ) == slot.color_rgb
                        })
                });
                if !agrees {
                    return Err(format!(
                        "saved original slot {} has a receiving palette/RGB disagreement",
                        slot.slot_index
                    ));
                }
            }
        }
        Ok(())
    }

    /// Apply the captured local authority even when the optional original
    /// stream was omitted. C++ PlayerList::newGame has one selected pointer:
    /// explicit local selection wins; otherwise its offline first-human
    /// selection is retained, with first non-neutral as the no-human fallback.
    pub(super) fn admit_local_selection(&self, world: &mut GameLogic) {
        let selected = self
            .local_slot
            .filter(|id| world.get_player(*id).is_some())
            .or_else(|| {
                world
                    .get_players()
                    .values()
                    .filter(|player| player.is_human)
                    .map(|player| player.id)
                    .min()
            })
            .or_else(|| {
                world
                    .get_players()
                    .values()
                    .filter(|player| player.team != crate::game_logic::Team::Neutral)
                    .map(|player| player.id)
                    .min()
            });
        world.select_local_player(selected);
    }

    /// Install the same player admission kernel without reroll/reset/recorder.
    pub(crate) fn admit(&self, world: &mut GameLogic) -> Result<(), String> {
        let multiplayer = world.definitions.player_setup.multiplayer_definitions.clone();
        self.validate_definitions_with_settings(
            world.definitions.player_setup.player_template_definitions.as_ref(),
            multiplayer.as_deref(),
        )?;
        let mut resolved = resolve_skirmish_slots_for_owner_with_settings(
            &self.config,
            world.definitions.player_setup.player_template_definitions.as_ref(),
            &mut game_engine::common::random_value::RandomState::default(),
            multiplayer.as_deref(),
        )?;
        // Saved current indices are admitted exactly, never randomized again.
        if let Some(source) = &self.source {
            let palette =
                with_receiving_multiplayer(multiplayer.as_deref(), |s| s.color_definitions.clone());
            for selected in &mut resolved {
                let index = source.slots[selected.slot.slot_index].color;
                if index >= 0 {
                    let definition = palette
                        .get(index as usize)
                        .ok_or("saved selected color definition is unavailable")?;
                    let rgb = |packed: u32| {
                        (
                            ((packed >> 16) & 255) as u8,
                            ((packed >> 8) & 255) as u8,
                            (packed & 255) as u8,
                        )
                    };
                    selected.color = Some(ResolvedSkirmishColor {
                        index,
                        rgb: rgb(definition.get_color()),
                        night_rgb: rgb(definition.night_color),
                    });
                }
            }
        }
        world.clear_all_players();
        admit_resolved_slots(
            world,
            &self.config,
            &self.config.slots,
            resolved,
            multiplayer.as_deref(),
        )?;
        self.admit_local_selection(world);
        world.definitions.player_setup.initial_skirmish_admission = Some(Box::new(self.clone()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Serialize)]
    struct HistoricalConfig<'a> {
        recorded_palette: Option<[i32; MAX_SLOTS]>,
        map: &'a str,
        random_seed: u32,
        old_factions_only: bool,
        rules: &'a GameRulesSnapshot,
        slots: &'a [SkirmishSlotConfig],
    }
    #[test]
    fn genuine_source_observation_does_not_extend_historical_config_bytes() {
        let mut config = SkirmishMatchConfig {
            source_game_info: None,
            recorded_palette: None,
            map: "Map".into(),
            random_seed: 317,
            old_factions_only: false,
            rules: GameRulesSnapshot::default_rules(),
            slots: Vec::new(),
        };
        let expected = generals_save::codec::encode(&HistoricalConfig {
            recorded_palette: None,
            map: &config.map,
            random_seed: config.random_seed,
            old_factions_only: config.old_factions_only,
            rules: &config.rules,
            slots: &config.slots,
        })
        .unwrap();
        config.source_game_info = Some((SkirmishGameInfo::default(), 3));
        assert_eq!(generals_save::codec::encode(&config).unwrap(), expected);
        let decoded: SkirmishMatchConfig = generals_save::codec::decode_exact(&expected).unwrap();
        assert!(decoded.source_game_info.is_none());
    }
    #[test]
    fn ambiguous_genuine_local_slot_rejects_before_reset_or_seed_changes() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "ambiguous_genuine_local_slot_rejects_before_reset_or_seed_changes",
            || {
                let mut config = golden_skirmish_config("Lone Eagle");
                config.slots[1].is_human = true;
                config.slots[1].ai_difficulty = None;
                let mut source = SkirmishGameInfo::default();
                source.map_name = config.map.clone();
                source.seed = config.random_seed as i32;
                source.starting_cash = config.rules.starting_cash as u32;
                source.superweapon_restriction = config.rules.extras.pack(config.rules.limit_superweapons);
                for slot in &config.slots {
                    let raw = &mut source.slots[slot.slot_index];
                    raw.state = 5;
                    raw.name = slot.player_name.clone();
                    raw.start_pos = slot.start_position;
                    raw.team_number = slot.team;
                }
                config.source_game_info = Some((source, -1));
                let mut world = GameLogic::new();
                // The receiving world owns its authored Multiplayer.ini palette.
                world.definitions.player_setup.multiplayer_definitions = Some(std::sync::Arc::new(
                    crate::skirmish_config::lobby_definition_tests::slot_palette(8),
                ));
                let mut peer = GameLogic::new();
                world.add_player(Player::new(
                    23,
                    Team::USA,
                    "Receiving before rejection",
                    true,
                ));
                peer.add_player(Player::new(23, Team::GLA, "Equal-ID peer", true));
                world.set_current_frame(713);
                peer.set_current_frame(29);
                let before = (
                    world.game_mode(),
                    world.timing.frame,
                    world.timing.logic_base_seed,
                    world.timing.logic_random.seed_words(),
                );
                let peer_before = (
                    peer.game_mode(),
                    peer.timing.frame,
                    peer.timing.logic_base_seed,
                    peer.timing.logic_random.seed_words(),
                );
                let prototypes = world
                    .team_factory
                    .lock()
                    .unwrap()
                    .list_team_prototypes_in_admission_order()
                    .into_iter()
                    .map(|p| (p.get_name().to_string(), p.get_id()))
                    .collect::<Vec<_>>();
                let error = apply_skirmish_config(&mut world, &config).unwrap_err();
                assert!(
                    error.contains("multiple humans without an explicit local slot"),
                    "{error}"
                );
                assert_eq!(
                    (
                        world.game_mode(),
                        world.timing.frame,
                        world.timing.logic_base_seed,
                        world.timing.logic_random.seed_words()
                    ),
                    before
                );
                assert_eq!(
                    (
                        peer.game_mode(),
                        peer.timing.frame,
                        peer.timing.logic_base_seed,
                        peer.timing.logic_random.seed_words()
                    ),
                    peer_before
                );
                assert_eq!(
                    world.get_player(23).unwrap().name,
                    "Receiving before rejection"
                );
                assert_eq!(peer.get_player(23).unwrap().name, "Equal-ID peer");
                assert_eq!(
                    world
                        .team_factory
                        .lock()
                        .unwrap()
                        .list_team_prototypes_in_admission_order()
                        .into_iter()
                        .map(|p| (p.get_name().to_string(), p.get_id()))
                        .collect::<Vec<_>>(),
                    prototypes
                );
                assert!(world.definitions.player_setup.initial_skirmish_admission.is_none());
                assert!(peer.definitions.player_setup.initial_skirmish_admission.is_none());
            },
        );
    }
}
