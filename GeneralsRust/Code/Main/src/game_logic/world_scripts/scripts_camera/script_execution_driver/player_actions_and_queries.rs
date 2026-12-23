//! Player identity, economy, science, rank, victory, and AI-player script operations.
use super::*;

impl HostScriptExecutionDriver<'_> {
    pub(super) fn drive_script_player_name_token(
        &mut self,
        raw: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<Option<String>> {
        match self.query_script_player_id(raw, current_player) {
            Some(id) => ScriptOwnerQuery::Present(
                self.world
                    .players
                    .get(&id)
                    .map(|player| player.map_side.map_player_name.clone()),
            ),
            None => {
                use generals_sim::scripting::program::{
                    LOCAL_PLAYER, THE_PLAYER, THIS_PLAYER, THIS_PLAYER_ENEMY,
                };
                let authored_selector = matches!(
                    raw,
                    LOCAL_PLAYER | THE_PLAYER | THIS_PLAYER | THIS_PLAYER_ENEMY
                );
                if authored_selector {
                    ScriptOwnerQuery::Present(None)
                } else {
                    ScriptOwnerQuery::Present(Some(raw.to_string()))
                }
            }
        }
    }

    pub(super) fn drive_side_script_current_player(&self, side_index: usize) -> ScriptOwnerQuery<Option<String>> {
        // ScriptEngine.cpp:5555-5557 reads the PlayerList slot at the script
        // list's ordinal, not the side dictionary's player-name key.
        let player = u32::try_from(side_index)
            .ok()
            .and_then(|id| self.world.players.get(&id));
        ScriptOwnerQuery::Present(player.map(|player| player.map_side.map_player_name.clone()))
    }

    pub(super) fn drive_current_player_ai_difficulty(
        &self,
        player: &str,
    ) -> ScriptOwnerQuery<generals_sim::scripting::program_execution::ScriptDifficulty> {
        use generals_sim::scripting::program_execution::ScriptDifficulty;

        if let Some((cached_name, cached_result)) = self.cached_player_difficulty.borrow().as_ref()
        {
            if cached_name == player {
                return *cached_result;
            }
        }
        let difficulty = self.world.authored_script_player_id(player)
            .and_then(|id| self.world.ai_manager.ai_difficulty(id));
        let result = difficulty.map_or(ScriptOwnerQuery::Missing, |difficulty| {
            ScriptOwnerQuery::Present(ScriptDifficulty::from(difficulty))
        });
        *self.cached_player_difficulty.borrow_mut() = Some((player.to_owned(), result));
        result
    }

    pub(super) fn drive_local_victory_state(
        &self,
    ) -> generals_sim::scripting::world::ScriptOwnerQuery<(bool, bool, bool)> {
        let victory = &self.world.victory_conditions;
        let players = &self.world.players;
        generals_sim::scripting::world::ScriptOwnerQuery::Present((
            crate::game_logic::victory_conditions::host_is_local_allied_victory(
                victory,
                players,
                self.world.player_template_definitions.as_ref(),
                self.world.local_player_id(),
            ),
            crate::game_logic::victory_conditions::host_is_local_allied_defeat(
                victory,
                players,
                self.world.player_template_definitions.as_ref(),
                self.world.local_player_id(),
            ),
            crate::game_logic::victory_conditions::host_local_player_defeated(
                victory,
                players,
                self.world.local_player_id(),
            ),
        ))
    }

    pub(super) fn drive_player_relates(
        &mut self,
        source: &str,
        destination: &str,
        relationship: Relationship,
        current: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        // ScriptActions.cpp resolves the destination first. Resolving the
        // enemy alias can advance the active AI's enemy-acquisition clock.
        let destination = self.query_script_player_id(destination, current);
        let source = self.query_script_player_id(source, current);
        if let Some((source, destination)) = source.zip(destination)
            && let Some(player) = self.world.players.get_mut(&source)
        {
            player.set_map_relationship(destination, relationship);
            // The next path query in this script walk must see the new relation.
            self.world.refresh_pathfind_ally_masks();
        }
        Some(Ok(()))
    }

    pub(super) fn drive_prioritize_skirmish_building(
        &mut self,
        template: &str,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        if let Some(id) = current_player.and_then(|name| self.world.authored_script_player_id(name)) {
            self.world.ai_manager.build_specific_ai_building(id, template);
        }
        Some(Ok(()))
    }

    pub(super) fn drive_player_hunt(
        &mut self,
        player: &str,
        current: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        if let Some(id) = self.query_script_player_id(player, current) {
            self.world.apply_script_player_hunt(id);
        }
        Some(Ok(()))
    }

    pub(super) fn drive_exclude_player_from_score(
        &mut self,
        player: &str,
        current: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        if let Some(id) = self.query_script_player_id(player, current)
            && let Some(player) = self.world.players.get_mut(&id)
        {
            player.list_in_score_screen = false;
        }
        Some(Ok(()))
    }

    pub(super) fn drive_kill_player(
        &mut self,
        player: &str,
        current: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        if let Some(id) = self.script_player_id(player, current) {
            return Some(self.world.kill_player_with_interpreter_with_effects(
                id,
                self.interpreter,
                &mut self.ui,
            ));
        }
        Some(Ok(()))
    }

    pub(super) fn drive_money(
        &mut self,
        request: &generals_sim::scripting::world::HostScriptMoneyRequest,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        use generals_sim::scripting::world::HostScriptMoneyRequest;
        let (player, amount) = match request {
            HostScriptMoneyRequest::Set { player, amount }
            | HostScriptMoneyRequest::Give { player, amount } => (player, *amount),
        };
        if let Some(id) = self.script_player_id(player, current_player) {
            match request {
                HostScriptMoneyRequest::Set { .. } => {
                    self.world.host_script_set_player_money(id, amount);
                }
                HostScriptMoneyRequest::Give { .. } => {
                    self.world.host_script_give_player_money(id, amount);
                }
            }
        }
        Some(Ok(()))
    }

    pub(super) fn drive_transfer_player_assets(
        &mut self,
        source: &str,
        destination: &str,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let (Some(source), Some(destination)) = (
            self.script_player_id(source, current_player),
            self.script_player_id(destination, current_player),
        ) else {
            return Some(Ok(()));
        };
        Some(self.world.host_script_transfer_assets_from_with_effects(
            destination,
            source,
            &mut self.ui,
        ))
    }

    pub(super) fn drive_sell_everything(
        &mut self,
        player: &str,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        if let Some(player) = self.script_player_id(player, current_player) {
            return Some(self.world
                .apply_owned_sell_everything_with_effects(player, &mut self.ui));
        }
        Some(Ok(()))
    }

    pub(super) fn drive_player_discovered_by(&self, owner: u32, viewer: u32) -> ScriptOwnerQuery<bool> {
        let shroud = self
            .world
            .world_services
            .shroud()
            .lock()
            .expect("owned player discovery visibility");
        let found = self
            .world
            .host_objects()
            .registered_values()
            .filter(|object| object.owner_player_id == Some(owner))
            .any(|object| {
                matches!(
                    shroud.get_host_object_shroud_status(viewer, object.id.0),
                    Some(
                        generals_sim::object::ObjectShroudStatus::Clear
                            | generals_sim::object::ObjectShroudStatus::PartialClear
                    )
                )
            });
        ScriptOwnerQuery::Present(found)
    }

    pub(super) fn drive_player_was_attacked(&self, player: u32, attacker: u32) -> bool {
        self.world
            .get_player(player)
            .is_some_and(|player| player.get_attacked_by(attacker as i32))
    }

    pub(super) fn drive_receiving_player_query_name(
        &self,
        name: &str,
        current: Option<&str>,
    ) -> ScriptOwnerQuery<String> {
        self.script_player_id(name, current)
            .and_then(|id| self.world.player_name(id))
            .map_or(ScriptOwnerQuery::Missing, ScriptOwnerQuery::Present)
    }

    pub(super) fn drive_skirmish_player_can_build_any(
        &mut self,
        player: &str,
        mask: u32,
        object_types: &[String],
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<(u32, bool)> {
        if self.world.uses_legacy_script_bindings() {
            return ScriptOwnerQuery::Unavailable;
        }
        let Some(player) = self
            .query_condition_player_id(player, mask, current_player)
            .and_then(|id| self.world.players.get(&id))
        else {
            return ScriptOwnerQuery::Missing;
        };
        ScriptOwnerQuery::Present((
            1u32.checked_shl(player.id).unwrap_or(0),
            object_types
                .iter()
                .any(|name| self.world.script_player_can_build_template(player, name)),
        ))
    }

    pub(super) fn drive_player_construction(
        &mut self,
        request: &ScriptPlayerConstructionRequest,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        let player_token = match request {
            ScriptPlayerConstructionRequest::Units { player, .. }
            | ScriptPlayerConstructionRequest::Base { player, .. }
            | ScriptPlayerConstructionRequest::Factories { player, .. } => player.as_str(),
        };
        let Some(player_id) = self.script_player_id(player_token, current_player) else {
            return Some(Ok(()));
        };
        match request {
            ScriptPlayerConstructionRequest::Units { enabled, .. } => {
                if let Some(player) = self.world.players.get_mut(&player_id) {
                    player.set_can_build_units(*enabled);
                }
            }
            ScriptPlayerConstructionRequest::Base { enabled, .. } => {
                if let Some(player) = self.world.players.get_mut(&player_id) {
                    player.set_can_build_base(*enabled);
                }
            }
            ScriptPlayerConstructionRequest::Factories {
                template, enabled, ..
            } => {
                self.world
                    .host_set_objects_enabled(player_id, template, *enabled, &mut self.ui);
            }
        }
        Some(Ok(()))
    }

    pub(super) fn drive_player_acquired_science_source(
        &mut self,
        player: &str,
        player_mask: u32,
        science: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<(usize, Option<ScienceType>)> {
        let Some(id) = self.query_condition_player_id(player, player_mask, current_player)
            .filter(|id| self.world.players.contains_key(id)) else {
            return ScriptOwnerQuery::Missing;
        };
        let science = self.world.receiving_module_content.as_ref()
            .and_then(|content| content.science_facts_ref().science(science));
        ScriptOwnerQuery::Present((id as usize, science))
    }

    pub(super) fn drive_player_can_purchase_science(&self, player: u32, science: &str) -> ScriptOwnerQuery<bool> {
        let Some((player, content)) = self.world.get_player(player)
            .zip(self.world.receiving_module_content.as_ref()) else {
            return ScriptOwnerQuery::Missing;
        };
        ScriptOwnerQuery::Present(player.science_purchase_cost_with_facts(
            science, content.science_facts_ref(),
        ).is_some())
    }

    pub(super) fn drive_player_science_action(
        &mut self,
        player: &str,
        science: &str,
        grant: bool,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        use game_engine::common::message_stream::ReceivingRankScienceUi;

        let Some((player, _, _)) = self.script_science_source(player, 0, science, current_player)
        else {
            return Some(Ok(()));
        };
        let player = player.id;
        let is_local = self.world.local_player_id() == Some(player);
        let ui = &mut self.ui.ui;
        let view = &mut self.ui.view;
        let mut callback_error = None;
        self.world.apply_receiving_science_action(
            player,
            science,
            grant,
            self.interpreter.map(crate::game_logic::ScriptExecution::interpreter),
            &mut |event| {
                if is_local || event == ReceivingRankScienceUi::ScienceAdded {
                    if let Some(ui) = ui.as_deref_mut() {
                        ui.rank_science_event(event);
                    } else if let Some(view) = view.as_deref_mut()
                        && let Err(error) = view.admission_rank_event(event)
                    {
                        callback_error.get_or_insert(error);
                    }
                }
            },
        );
        Some(match callback_error {
            Some(error) => Err(generals_sim::GameLogicError::Configuration(error)),
            None => Ok(()),
        })
    }

    pub(super) fn drive_player_science_availability(
        &mut self,
        player: &str,
        science: &str,
        availability: generals_sim::science::ScienceAvailabilityType,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<()> {
        let Some((player, _, _)) = self.script_science_source(player, 0, science, current_player)
        else {
            return ScriptOwnerQuery::Missing;
        };
        let player_id = player.id;
        let Some(player) = self.world.get_player_mut(player_id) else {
            return ScriptOwnerQuery::Missing;
        };
        player.apply_science_availability(science, availability);
        ScriptOwnerQuery::Present(())
    }

    pub(super) fn drive_player_rank(
        &mut self,
        request: &ScriptPlayerRankRequest,
        current_player: Option<&str>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        use ScriptPlayerRankRequest as Request;
        use game_engine::common::message_stream::{
            ReceivingRankScienceAction as Action, ReceivingRankScienceUi,
        };
        use generals_sim::GameLogicError;

        let token = match request {
            Request::SetRankLevelLimit { limit } => {
                self.world.set_rank_level_limit(*limit);
                return Some(Ok(()));
            }
            Request::AddSkillPoints { player, .. }
            | Request::AddRankLevel { player, .. }
            | Request::SetRankLevel { player, .. }
            | Request::AffectReceivingExperience { player, .. } => player,
        };
        let Some(id) = self.script_player_id(token, current_player) else {
            return Some(Ok(()));
        };
        let Some(player) = self.world.players.get_mut(&id) else {
            return Some(Ok(()));
        };
        let current = player.rank_level.max(1);
        let action = match request {
            Request::AddSkillPoints { delta, .. } => Action::AddSkillPoints(*delta),
            Request::AddRankLevel { delta, .. } => {
                let rank = (i64::from(current) + i64::from(*delta)).clamp(1, i64::from(u32::MAX));
                Action::SetRank(rank as u32)
            }
            Request::SetRankLevel { level, .. } => Action::SetRank((*level).max(1) as u32),
            Request::AffectReceivingExperience { modifier, .. } => {
                player.skill_points_modifier = *modifier;
                return Some(Ok(()));
            }
            Request::SetRankLevelLimit { .. } => unreachable!("handled without a player"),
        };
        let mut general_name = None;
        if let Action::SetRank(requested) = action {
            let count = self
                .world
                .world_services
                .common()
                .ini
                .gameplay_defs
                .read()
                .rank
                .get_rank_level_count();
            let target = requested
                .min(self.world.rank_level_limit() as u32)
                .min(count as u32);
            if count > 0 && target < current {
                let fetched = if let Some(ui) = self.ui.ui.as_deref_mut() {
                    ui.game_text("SCIENCE:GeneralName")
                } else if let Some(view) = self.ui.view.as_deref_mut() {
                    view.admission_rank_text("SCIENCE:GeneralName")
                        .map_err(GameLogicError::Configuration)
                } else {
                    Err(GameLogicError::Configuration(
                        "script rank reset requires receiving GameText".into(),
                    ))
                };
                match fetched {
                    Ok(name) => general_name = Some(name),
                    Err(error) => return Some(Err(error)),
                }
            }
        }

        let is_local = self.world.local_player_id() == Some(id);
        let ui = &mut self.ui.ui;
        let view = &mut self.ui.view;
        let mut callback_error = None;
        let result = self.world.apply_receiving_rank_science(
            id,
            action,
            general_name,
            self.interpreter.map(crate::game_logic::ScriptExecution::interpreter),
            &mut |event| {
                if is_local || event == ReceivingRankScienceUi::ScienceAdded {
                    if let Some(ui) = ui.as_deref_mut() {
                        ui.rank_science_event(event);
                    } else if let Some(view) = view.as_deref_mut() {
                        if let Err(error) = view.admission_rank_event(event) {
                            callback_error.get_or_insert(error);
                        }
                    }
                }
            },
        );
        Some(
            callback_error
                .map_or(result, Err)
                .map_err(GameLogicError::Configuration),
        )
    }

    pub(super) fn drive_script_event_player_slot(
        &mut self,
        player: &str,
        mask: u32,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<usize> {
        if self.world.uses_legacy_script_bindings() {
            return ScriptOwnerQuery::Unavailable;
        }
        // The installed offline script list and notifications use the host ID.
        match self.condition_player_id(player, mask, current_player) {
            ScriptOwnerQuery::Present(id) => ScriptOwnerQuery::Present(id as usize),
            ScriptOwnerQuery::Missing => ScriptOwnerQuery::Missing,
            ScriptOwnerQuery::Unavailable => ScriptOwnerQuery::Unavailable,
        }
    }

    pub(super) fn drive_condition_player_id(
        &mut self,
        player: &str,
        mask: u32,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<u32> {
        self.query_condition_player_id(player, mask, current_player)
            .filter(|id| self.world.players.contains_key(id))
            .map_or(ScriptOwnerQuery::Missing, ScriptOwnerQuery::Present)
    }

    pub(super) fn drive_player_faction(&self, player_id: u32) -> Option<&str> {
        use crate::game_logic::host_faction_skirmish_residual::{
            SIDE_AMERICA, SIDE_CHINA, SIDE_CIVILIAN, SIDE_GLA, SIDE_OBSERVER,
        };

        let player = self.world.get_player(player_id)?;
        if let Some(identity) = self.world.player_template_identity(player_id) {
            let template = identity.resolve_in(self.world.player_template_definitions.as_ref()?)?;
            return Some(template.get_side());
        }
        Some(if player.is_observer {
            SIDE_OBSERVER
        } else {
            match player.team {
                Team::USA => SIDE_AMERICA,
                Team::China => SIDE_CHINA,
                Team::GLA => SIDE_GLA,
                Team::Neutral => SIDE_CIVILIAN,
            }
        })
    }

    pub(super) fn drive_ai_player(
        &mut self,
        request: ScriptAiPlayerRequest<'_>,
    ) -> Option<generals_sim::GameLogicResult<()>> {
        match request {
            ScriptAiPlayerRequest::BuildUpgrade { player, upgrade } => {
                if let Some(id) = self.world.host_player_id_for_script_token(player) {
                    self.world.build_owned_script_ai_upgrade(id, upgrade);
                }
            }
            ScriptAiPlayerRequest::BuildNearest {
                player,
                building,
                team,
                calling,
                condition,
            } => {
                return Some(self.world.apply_owned_script_build_nearest(
                    player, building, team, calling, condition, &mut self.ui,
                ));
            }
            ScriptAiPlayerRequest::BaseDefense {
                player,
                structure,
                flank,
            } => {
                self.world
                    .apply_owned_script_base_defense(player, structure, flank);
            }
            ScriptAiPlayerRequest::FireSpecialPower { player, power } => {
                let mut manager = std::mem::take(&mut self.world.ai_manager);
                manager.fire_skirmish_special_power_at_most_cost(self.world, player, power);
                self.world.ai_manager = manager;
            }
            ScriptAiPlayerRequest::BuildTeam { team } => {
                self.world.apply_owned_script_team_build_with_effects(
                    team,
                    None,
                    self.interpreter,
                    &mut self.ui,
                )
            }
            ScriptAiPlayerRequest::RecruitTeam { team, radius } => {
                self.world.apply_owned_script_team_build_with_effects(
                    team,
                    Some(radius),
                    self.interpreter,
                    &mut self.ui,
                )
            }
            ScriptAiPlayerRequest::BuildSupplyCenter {
                player,
                building,
                cash,
                current_player,
            } => {
                let ordinary = self
                    .world
                    .host_player_id_for_script_token(player)
                    .filter(|id| {
                        self.world.ai_manager.ai_players.get(id)
                            .is_some_and(|ai| ai.ordinary_timing.is_some())
                    });
                if let Some(id) = ordinary {
                    let Some(build) = self.world.prepare_ordinary_script_supply_build(id, building, cash)
                    else {
                        return Some(Ok(()));
                    };
                    let enemy = if build.toward_enemy {
                        self.supply_build_script_enemy(current_player)
                    } else {
                        None
                    };
                    self.world.admit_ordinary_script_supply_build(
                        id, building, build, enemy, &mut self.ui,
                    );
                    return Some(Ok(()));
                }
                self.world
                    .apply_owned_script_supply_build(player, building, cash);
            }
            ScriptAiPlayerRequest::RepairNamed { player, structure } => {
                self.world.apply_owned_script_ai_repair(player, structure);
            }
            ScriptAiPlayerRequest::SelectSkillset {
                player,
                script_skillset,
            } => {
                if let Some(pid) = self.world.host_player_id_for_script_token(player) {
                    if let Some(ai) = self.world.ai_manager.ai_players.get_mut(&pid) {
                        // CPP doAffectPlayerSkillset decrements exactly once.
                        ai.select_skillset(script_skillset - 1);
                    }
                }
            }
            ScriptAiPlayerRequest::SetTeamDelay { player, seconds } => {
                if let Some(pid) = self.world.host_player_id_for_script_token(player) {
                    if let Some(ai) = self.world.ai_manager.ai_players.get_mut(&pid) {
                        ai.set_team_delay_seconds(seconds);
                    }
                }
            }
        }
        Some(Ok(()))
    }

    pub(super) fn drive_player_census(
        &mut self,
        player: &str,
        player_mask: u32,
        current_player: Option<&str>,
        scope: generals_sim::scripting::world::ScriptPlayerCensusScope,
    ) -> ScriptOwnerQuery<(i32, generals_sim::scripting::world::HostScriptPlayerCensus)> {
        use generals_sim::scripting::world::ScriptPlayerCensusScope;

        let Some(id) = self.query_condition_player_id(player, player_mask, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        let census = match scope {
            ScriptPlayerCensusScope::MoneyAndPower => self.world.owned_host_player_economy_for(id),
            ScriptPlayerCensusScope::ObjectCounts => self.world.owned_script_building_census_for(id),
            ScriptPlayerCensusScope::TemplateCounts => self.world.players.get(&id).map(|_| Default::default()),
        };
        match census {
            Some(census) => ScriptOwnerQuery::Present((id as i32, census)),
            None => ScriptOwnerQuery::Missing,
        }
    }

    pub(super) fn drive_player_template_count(
        &self,
        player: i32,
        templates: &[String],
        ignore_dead: bool,
    ) -> ScriptOwnerQuery<Option<i32>> {
        let templates: Vec<_> = templates
            .iter()
            .filter_map(|name| self.world.templates.get(name))
            .collect();
        if templates.is_empty() {
            return ScriptOwnerQuery::Present(None);
        }
        // Team.cpp:1593–1616 counts an object against its first equivalent
        // candidate, regardless of how many entries in the list match it.
        let count = self.world.host_objects().census().filter(|(object, _)| {
            self.world.object_owned_by_player(object, player as u32)
                && !object.status.under_construction
                && (!ignore_dead || !object.status.effectively_dead)
                && templates.iter().any(|template| object.get_template().is_equivalent_to(template))
        }).map(|(_, n)| n as i32).sum();
        ScriptOwnerQuery::Present(Some(count))
    }

    pub(super) fn drive_player_has_any_objects(
        &self,
        player: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<bool> {
        let Some(player) = self
            .script_player_id(player, current_player)
            .filter(|id| self.world.players.contains_key(id))
        else {
            return ScriptOwnerQuery::Missing;
        };
        // CPP Team::hasAnyObjects1751: exact status/kind filters. Other
        // legacy census exclusions do not alter this owner's condition.
        ScriptOwnerQuery::Present(self.world.host_objects().registered_values().any(|object| {
            self.world.object_owned_by_player(object, player)
                && !object.status.effectively_dead
                && !object.status.destroyed
                && !object.is_kind_of(KindOf::Projectile)
                && !object.is_kind_of(KindOf::Inert)
                && !object.is_kind_of(KindOf::Mine)
        }))
    }

    pub(super) fn drive_player_supply_source(
        &mut self,
        token: &str,
        player_mask: u32,
        current_player: Option<&str>,
        query: ScriptSupplyQuery,
    ) -> ScriptOwnerQuery<(u32, bool)> {
        let Some(player) = self
            .query_condition_player_id(token, player_mask, current_player)
            .filter(|id| self.world.players.contains_key(id))
        else {
            return ScriptOwnerQuery::Missing;
        };
        let player_mask = 1u32.checked_shl(player).unwrap_or(0);
        let value = match query {
            ScriptSupplyQuery::Safe { minimum_cash } => {
                // AIPlayer.cpp:966,2164 checks getAiEnemy only within
                // findSupplyCenter, after the script condition cache admits this query.
                self.world.query_owned_ai_enemy(player);
                self.world
                    .ai_manager
                    .ai_players
                    .get(&player)
                    .is_none_or(|ai| ai.is_supply_source_safe(self.world, minimum_cash))
            }
            ScriptSupplyQuery::Attacked => {
                let Some(mut ai) = self.world.ai_manager.ai_players.remove(&player) else {
                    return ScriptOwnerQuery::Present((player_mask, false));
                };
                let attacked = ai.is_supply_source_attacked(self.world);
                self.world.ai_manager.ai_players.insert(player, ai);
                attacked
            }
        };
        ScriptOwnerQuery::Present((player_mask, value))
    }

    pub(super) fn drive_sequential_current_player(
        &self,
        object_id: u32,
        team_id: Option<u32>,
    ) -> ScriptOwnerQuery<Option<String>> {
        let player = if let Some(object) = self.world.host_object(ObjectId(object_id)) {
            object.owner_player_id
        } else if let Some(id) = team_id {
            let Some(team) = self.owned_team(id) else {
                return ScriptOwnerQuery::Missing;
            };
            let owner = team
                .read()
                .expect("owned sequential team controller")
                .get_controlling_player_id();
            owner
        } else {
            None
        };
        // CPP7888: object controller precedes team controller; only SkirmishAI
        // becomes the sequential current player. Human/absent owners are final.
        ScriptOwnerQuery::Present(
            player
                .filter(|id| self.world.ai_manager.ai_players.contains_key(id))
                .and_then(|id| self.world.players.get(&id))
                .map(|player| Self::player_script_name(player).to_string()),
        )
    }
}
