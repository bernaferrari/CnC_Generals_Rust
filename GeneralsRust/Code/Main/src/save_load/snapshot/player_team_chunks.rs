//! Immutable Players/TeamFactory continuation owned by one decoded snapshot.
//! The live archive stores these values through Serde.
use super::WorldSnapshot;
use super::player_team_persist::*;
use crate::game_logic::{GameLogic, ObjectId, Player, PlayerSideRole};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::fast_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerTeamChunks {
    pub players: Option<PlayersChunkPersist>,
    pub teams: Option<TeamFactoryChunkPersist>,
}

pub fn stamp_from_live(world: &GameLogic) -> SaveLoadResult<PlayerTeamChunks> {
    Ok(PlayerTeamChunks {
        players: Some(capture_players_chunk(world)),
        teams: Some(capture_team_factory_chunk(&world.team_factory)?),
    })
}

pub(crate) fn validate_host_alliances(
    world: &WorldSnapshot,
    chunks: &PlayerTeamChunks,
) -> SaveLoadResult<()> {
    if chunks
        .players
        .as_ref()
        .and_then(|p| p.host_starting_cash)
        .is_none()
    {
        return Err(SaveLoadError::Corrupted(
            "Missing session admission cash".into(),
        ));
    }
    if chunks
        .players
        .as_ref()
        .and_then(|p| p.host_starting_cash_source)
        .is_none()
    {
        return Err(SaveLoadError::Corrupted(
            "Missing session cash source".into(),
        ));
    }
    let mut special_roles = HashSet::new();
    let mut authored_names = HashSet::new();
    for host in &world.players {
        let mut matches = chunks
            .players
            .iter()
            .flat_map(|p| &p.players)
            .filter(|p| p.player_id == host.id);
        let Some(saved) = matches.next() else {
            return Err(SaveLoadError::Corrupted("Missing saved host player".into()));
        };
        if saved.host_alliance_team.is_none() || matches.next().is_some() {
            return Err(SaveLoadError::Corrupted(format!(
                "WorldSnapshot requires one CHUNK_Players host alliance for player {}",
                host.id
            )));
        }
        let Some(identity) = &saved.host_side_identity else {
            return Err(SaveLoadError::Corrupted(
                "Missing player side identity".into(),
            ));
        };
        let valid = match identity.role {
            PlayerSideRole::Neutral => {
                identity.authored_name.is_empty()
                    && host.team == crate::game_logic::Team::Neutral
                    && !host.is_human
                    && special_roles.insert(1)
            }
            PlayerSideRole::ReplayObserver => {
                identity.authored_name == "ReplayObserver"
                    && host.team == crate::game_logic::Team::Neutral
                    && host.is_human
                    && special_roles.insert(2)
            }
            PlayerSideRole::Authored => {
                !identity.authored_name.is_empty() && identity.authored_name != "ReplayObserver"
            }
            PlayerSideRole::Participant => identity.authored_name != "ReplayObserver",
        };
        if !valid
            || (!identity.authored_name.is_empty()
                && !authored_names.insert(identity.authored_name.as_str()))
        {
            return Err(SaveLoadError::Corrupted(
                "Invalid or duplicate player side identity".into(),
            ));
        }
    }
    Ok(())
}

pub(crate) fn chunks_from_world(world: &WorldSnapshot) -> SaveLoadResult<PlayerTeamChunks> {
    validate_world_capsule(world)?;
    Ok(world.player_team.clone())
}

pub(super) fn validate_world_capsule(world: &WorldSnapshot) -> SaveLoadResult<()> {
    validate_typed_chunks(&world.player_team)?;
    let mut original_teams = world.objects.values().filter_map(|object| {
        match &object.object_type {
            super::ObjectTypeSnapshot::Building(building) => building.original_garrison_team_id
                .map(|id| (object.id, id)),
            _ => None,
        }
    }).peekable();
    if original_teams.peek().is_none() {
        return Ok(());
    }
    let team_ids: HashSet<_> = world.player_team.teams.iter()
        .flat_map(|factory| &factory.teams)
        .map(|team| team.team_id)
        .collect();
    for (object, team) in original_teams {
        if team == 0 || !team_ids.contains(&team) {
            return Err(SaveLoadError::Corrupted(format!(
                "Original garrison Team {team} for Object {object} is absent from the saved TeamFactory"
            )));
        }
    }
    Ok(())
}

pub(super) fn validate_typed_chunks(chunks: &PlayerTeamChunks) -> SaveLoadResult<()> {
    if let Some(players) = &chunks.players {
        if players.host_starting_cash_source.is_none() {
            return Err(SaveLoadError::Corrupted(
                "Missing current cash source".into(),
            ));
        }
        for player in &players.players {
            validate_team_relations(&player.team_relations)?;
            if player.hotkey_squads.len() != Player::HOTKEY_SQUAD_COUNT
                || player
                    .hotkey_squads
                    .iter()
                    .any(|squad| squad.len() > u16::MAX as usize)
            {
                return Err(SaveLoadError::Corrupted(
                    "invalid saved hotkey squad count".into(),
                ));
            }
        }
    }
    if let Some(teams) = &chunks.teams {
        for team in &teams.teams {
            validate_team_relations(&team.team_relations)?;
        }
    }
    Ok(())
}

fn validate_team_relations(relations: &[TeamRelPersist]) -> SaveLoadResult<()> {
    let mut ids = HashSet::with_capacity(relations.len());
    if relations
        .iter()
        .any(|relation| relation.team_id == 0 || !ids.insert(relation.team_id))
    {
        return Err(SaveLoadError::Corrupted(
            "Invalid or duplicate saved Team relationship ID".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn bind_chunks_to_world(
    world: &mut WorldSnapshot,
    chunks: &PlayerTeamChunks,
) -> SaveLoadResult<()> {
    validate_typed_chunks(chunks)?;
    world.player_team = chunks.clone();
    Ok(())
}

pub(super) fn validate_roster(
    world: &WorldSnapshot,
    chunks: &PlayerTeamChunks,
) -> SaveLoadResult<()> {
    validate_host_alliances(world, chunks)?;
    let mut players = HashSet::new();
    for player in chunks.players.iter().flat_map(|p| &p.players) {
        if !players.insert(player.player_id) {
            return Err(SaveLoadError::Corrupted("Duplicate saved player".into()));
        }
    }
    let mut teams = HashSet::new();
    let mut members = HashSet::new();
    for team in chunks.teams.iter().flat_map(|p| &p.teams) {
        if team.team_id == 0 || !teams.insert(team.team_id) {
            return Err(SaveLoadError::Corrupted(
                "Invalid or duplicate team ID".into(),
            ));
        }
        for id in &team.members {
            if !world.objects.contains_key(&ObjectId(*id)) || !members.insert(*id) {
                return Err(SaveLoadError::Corrupted(format!(
                    "Invalid or duplicate saved member {id}"
                )));
            }
        }
    }
    Ok(())
}

/// One manually admitted Player whose canonical default Team definition can be
/// reconstructed in the exact source admission order.
#[derive(Debug, Clone)]
pub(super) struct PlannedPlayerAdmission {
    player: Player,
    prototype_name: String,
    prototype_id: u32,
    team_id: u32,
}

/// Plan reconstruction of non-map Players admitted after the receiving map's
/// authored Team foundation. The plan is deliberately strict: every missing
/// prototype must be the canonical singleton default of an absent Participant,
/// and both prototype and instance IDs must be the next contiguous identities
/// that ordinary admission will mint. Anything else remains the historical
/// invalid-roster case rather than being guessed into existence.
pub(super) fn plan_saved_player_admission(
    world: &WorldSnapshot,
    chunks: &PlayerTeamChunks,
    game_logic: &GameLogic,
) -> SaveLoadResult<Vec<PlannedPlayerAdmission>> {
    let Some(saved_teams) = &chunks.teams else {
        return Ok(Vec::new());
    };
    let factory = game_logic
        .team_factory
        .lock()
        .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
    let loaded_names: HashSet<String> = factory
        .list_team_prototypes()
        .iter()
        .map(|prototype| prototype.get_name().to_string())
        .collect();
    let missing: Vec<&TeamPrototypePersist> = saved_teams
        .prototypes
        .iter()
        .filter(|prototype| !loaded_names.contains(prototype.team_name.as_str()))
        .collect();
    if missing.is_empty() {
        return Ok(Vec::new());
    }

    let mut planned = Vec::with_capacity(missing.len());
    for prototype in missing {
        let unplanned = || Vec::new();
        let prototype_id = prototype.prototype_id;
        let Some(Some(player_id)) = prototype.controller else {
            return Ok(unplanned());
        };
        if game_logic.get_player(player_id).is_some() {
            return Ok(unplanned());
        }
        let Some(snapshot_player) = world.players.iter().find(|player| player.id == player_id)
        else {
            return Ok(unplanned());
        };
        let mut player_rows = chunks
            .players
            .iter()
            .flat_map(|players| &players.players)
            .filter(|player| player.player_id == player_id);
        let Some(player_row) = player_rows.next() else {
            return Ok(unplanned());
        };
        if player_rows.next().is_some() {
            return Ok(unplanned());
        }
        let Some(identity) = &player_row.host_side_identity else {
            return Ok(unplanned());
        };
        if identity.role != PlayerSideRole::Participant || identity.authored_name.is_empty() {
            return Ok(unplanned());
        }
        let expected_name = format!("team{}", identity.authored_name);
        if prototype.team_name != expected_name {
            return Ok(unplanned());
        }
        let Some(team_id) = player_row.host_default_team_id else {
            return Ok(unplanned());
        };
        if !saved_teams.teams.iter().any(|team| {
            team.team_name == prototype.team_name
                && team.team_id == team_id
                && team.controller == Some(player_id)
        }) {
            return Ok(unplanned());
        }

        let mut player = Player::new(
            snapshot_player.id,
            snapshot_player.team,
            &snapshot_player.name,
            snapshot_player.is_human,
        );
        player.is_alive = snapshot_player.is_active;
        player.is_observer = player_row.is_observer;
        player.did_preorder = player_row.did_preorder;
        player.alliance_team = player_row.host_alliance_team.unwrap_or(-1);
        player.start_position = identity.start_position;
        player.map_side.role = identity.role;
        player.map_side.map_player_name = identity.authored_name.clone();
        planned.push(PlannedPlayerAdmission {
            player,
            prototype_name: prototype.team_name.clone(),
            prototype_id,
            team_id,
        });
    }
    planned.sort_by_key(|planned| planned.prototype_id);
    let mut expected_prototype_id = factory.get_next_team_prototype_id();
    let mut expected_team_id = factory.get_next_team_id();
    for admission in &planned {
        if admission.prototype_id != expected_prototype_id
            || admission.team_id != expected_team_id
            || factory
                .find_team_prototype_by_id(admission.prototype_id)
                .is_some()
            || factory.instances().find_by_id(admission.team_id).is_some()
        {
            return Ok(Vec::new());
        }
        expected_prototype_id = expected_prototype_id.saturating_add(1);
        expected_team_id = expected_team_id.saturating_add(1);
    }
    Ok(planned)
}

/// Admit the validated missing Players during the mutation phase. Their exact
/// default Team definitions/instances now exist before generic TeamFactory
/// validation and before `restore_all_players` re-imports full Player state.
pub(super) fn admit_planned_saved_players(
    game_logic: &mut GameLogic,
    planned: &[PlannedPlayerAdmission],
) -> SaveLoadResult<()> {
    for admission in planned {
        game_logic
            .try_add_player(admission.player.clone())
            .map_err(|error| SaveLoadError::Corrupted(error.to_string()))?;
        let player_id = admission.player.id;
        let player = game_logic.get_player(player_id).ok_or_else(|| {
            SaveLoadError::Corrupted(format!("Restored Player {player_id} was not admitted"))
        })?;
        if player.default_team_id != Some(admission.team_id) {
            return Err(SaveLoadError::Corrupted(format!(
                "Restored Player {player_id} did not mint its saved default Team"
            )));
        }
        let factory = game_logic
            .team_factory
            .lock()
            .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
        let prototype = factory
            .find_team_prototype(&admission.prototype_name)
            .ok_or_else(|| {
                SaveLoadError::Corrupted(format!(
                    "Restored Player {player_id} did not mint its saved default prototype"
                ))
            })?;
        if prototype.get_id() != admission.prototype_id {
            return Err(SaveLoadError::Corrupted(format!(
                "Restored default prototype {} has the wrong identity",
                admission.prototype_name
            )));
        }
    }
    Ok(())
}

/// Validate this domain before the direct restore API begins mutations.
pub(super) fn validate_definitions(
    world: &GameLogic,
    chunks: &PlayerTeamChunks,
) -> SaveLoadResult<()> {
    validate_definitions_with_planned_admission(world, chunks, &[])
}

/// Validate map definitions, treating only the exactly planned manual-player
/// default prototypes as admitted future definitions.
pub(super) fn validate_definitions_with_planned_admission(
    world: &GameLogic,
    chunks: &PlayerTeamChunks,
    planned_admission: &[PlannedPlayerAdmission],
) -> SaveLoadResult<()> {
    let Some(saved) = &chunks.teams else {
        return Ok(());
    };
    let factory = world
        .team_factory
        .lock()
        .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
    let mut names = HashSet::new();
    let mut ids = HashSet::new();
    let loaded_count = factory.list_team_prototypes().len();
    if saved.prototypes.len() != loaded_count + planned_admission.len()
        || saved.prototypes.iter().any(|p| {
            !names.insert(p.team_name.as_str())
                || !ids.insert(p.prototype_id)
        })
    {
        let loaded = factory.list_team_prototypes();
        let mut expected: Vec<_> = saved
            .prototypes
            .iter()
            .map(|p| format!("{}={:?}", p.team_name, p.prototype_id))
            .collect();
        let mut actual: Vec<_> = loaded
            .iter()
            .map(|p| format!("{}={}", p.get_name(), p.get_id()))
            .collect();
        actual.extend(planned_admission.iter().map(|planned| {
            format!(
                "{}={} (planned)",
                planned.prototype_name, planned.prototype_id
            )
        }));
        expected.sort();
        actual.sort(); // display copies only; roster remains canonical
        return Err(SaveLoadError::Corrupted(format!(
            "Complete saved roster has invalid prototype coverage: saved_count={} loaded_count={} saved={expected:?} loaded={actual:?}",
            saved.prototypes.len(),
            loaded.len()
        )));
    }
    for definition in &saved.prototypes {
        let expected_id = if let Some(live) = factory.find_team_prototype(&definition.team_name) {
            live.get_id()
        } else if let Some(planned) = planned_admission
            .iter()
            .find(|planned| planned.prototype_name == definition.team_name)
        {
            planned.prototype_id
        } else {
            return Err(SaveLoadError::Corrupted(format!(
                "Saved prototype {} is absent from loaded map",
                definition.team_name
            )));
        };
        if definition.prototype_id != expected_id {
            return Err(SaveLoadError::Corrupted(
                "Saved prototype ID differs from loaded map".into(),
            ));
        }
    }
    for team in &saved.teams {
        if factory.find_team_prototype(&team.team_name).is_none()
            && !planned_admission
                .iter()
                .any(|planned| planned.prototype_name == team.team_name)
        {
            return Err(SaveLoadError::Corrupted(
                "Saved instance has no loaded map prototype".into(),
            ));
        }
        if let Some(live) = factory.instances().find_by_id(team.team_id)
            && live
                .read()
                .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?
                .get_name()
                .as_str()
                != team.team_name
        {
            return Err(SaveLoadError::Corrupted(
                "Saved instance ID belongs to another prototype".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn apply_before_objects(
    world: &mut GameLogic,
    chunks: &PlayerTeamChunks,
) -> SaveLoadResult<()> {
    world.restore_session_starting_cash(
        chunks
            .players
            .as_ref()
            .and_then(|p| p.host_starting_cash)
            .unwrap_or(crate::game_logic::Player::DEFAULT_STARTING_MONEY),
        chunks
            .players
            .as_ref()
            .and_then(|p| match p.host_starting_cash_source {
                Some(HostStartingCashSource::Definitions(base)) => Some(base),
                Some(HostStartingCashSource::GameInfo) | None => None,
            }),
    );
    if let Some(players) = &chunks.players {
        for player in &players.players {
            apply_player_to_live(world, player);
        }
    }
    if let Some(teams) = &chunks.teams {
        apply_teams_to_factory(&world.team_factory, teams)?;
    }
    // The saved instance ID is the binding. Validate it against its receiving
    // Player after the TeamFactory has restored exact Team identities.
    let bindings = world
        .get_players()
        .values()
        .map(|player| (player.id, player.default_team_id))
        .collect::<Vec<_>>();
    for (player_id, identity) in bindings {
        let Some(identity) = identity else {
            continue;
        };
        let factory = world.team_factory.lock().map_err(|error| {
            SaveLoadError::Corrupted(format!("TeamFactory lock poisoned: {error}"))
        })?;
        let player = world
            .get_player(player_id)
            .ok_or_else(|| SaveLoadError::Corrupted("Missing restored Player".into()))?;
        let expected_name = world.default_host_team_instance_name(Some(player_id), player.team);
        let expected_owner = player
            .script_identity()
            .ok_or_else(|| SaveLoadError::Corrupted("Missing Player Team owner identity".into()))?;
        let Some(team) = factory.instances().find_by_id(identity) else {
            return Err(SaveLoadError::Corrupted(format!(
                "Missing default Team {identity} for Player {player_id}"
            )));
        };
        let team = team
            .read()
            .map_err(|error| SaveLoadError::Corrupted(format!("Team lock poisoned: {error}")))?;
        let prototype = factory.find_team_prototype(&expected_name);
        let prototype_owned = prototype.is_some_and(|prototype| {
            prototype.get_owner_name().as_str() == expected_owner
                && factory
                    .owned_team_prototypes_for_controller(player_id)
                    .iter()
                    .any(|owned| std::sync::Arc::ptr_eq(owned, &prototype))
        });
        if team.get_name().as_str() != expected_name
            || team.get_controlling_player_id() != Some(player_id)
            || !prototype_owned
        {
            return Err(SaveLoadError::Corrupted(format!(
                "Default Team {identity} is not Player {player_id}'s canonical default"
            )));
        }
    }
    Ok(())
}

/// Give every team its saved members in their saved order.
fn restore_rosters(world: &GameLogic, teams: &super::player_team_persist::TeamFactoryChunkPersist) -> SaveLoadResult<()> {
    let factory = world
        .team_factory
        .lock()
        .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
    for team in &teams.teams {
        let live = factory
            .instances()
            .find_by_id(team.team_id)
            .ok_or_else(|| SaveLoadError::Corrupted("Restored team is absent".into()))?;
        live.write()
            .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?
            .restore_owned_members(&team.members);
    }
    Ok(())
}

pub(super) fn apply_members(
    world: &mut GameLogic,
    chunks: &PlayerTeamChunks,
    object_load_order: Option<&[ObjectId]>,
) -> SaveLoadResult<bool> {
    let Some(teams) = &chunks.teams else {
        return Ok(false);
    };
    // Resolve all secondary references before changing any host membership.
    let mut bindings = FxHashMap::default();
    for team in &teams.teams {
        for &id in &team.members {
            let object_id = ObjectId(id);
            if world.host_object(object_id).is_none() || bindings.insert(object_id, team).is_some()
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "Invalid restored member {id}"
                )));
            }
        }
    }
    if let Some(order) = object_load_order {
        // A complete TeamFactory continuation has the exact destination of
        // every recorded member. Start with the empty post-reset member lists.
        let factory = world
            .team_factory
            .lock()
            .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
        for saved in &teams.teams {
            let team = factory
                .instances()
                .find_by_id(saved.team_id)
                .ok_or_else(|| SaveLoadError::Corrupted("Restored team is absent".into()))?;
            team.write()
                .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?
                .restore_owned_members(&[]);
        }
        drop(factory);
        world
            .restore_saved_team_energy(order, |id| bindings.get(&id).map(|team| team.team_id))
            .map_err(SaveLoadError::Corrupted)?;
        restore_rosters(world, teams)?;
        return Ok(true);
    }
    // A caller applying only this record has no Object admission phase.
    restore_rosters(world, teams)?;
    for (id, team) in bindings {
        let object = world
            .host_object_mut(id)
            .ok_or_else(|| SaveLoadError::Corrupted(format!("missing team member {}", id.0)))?;
        object
            .identity
            .team_instance_name
            .clone_from(&team.team_name);
        object.identity.team_instance_id = Some(team.team_id);
    }
    Ok(false)
}

/// Explicit standalone application. Production snapshots use the two bounded
/// phases around object reconstruction instead of a one-shot global drain.
pub fn apply_pending(world: &mut GameLogic, chunks: &PlayerTeamChunks) -> SaveLoadResult<()> {
    validate_typed_chunks(chunks)?;
    validate_definitions(world, chunks)?;
    apply_before_objects(world, chunks)?;
    apply_members(world, chunks, None).map(|_| ())
}

#[cfg(test)]
#[path = "player_team_chunks_tests.rs"]
mod tests;
