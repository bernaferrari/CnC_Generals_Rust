//! Immutable Players/TeamFactory continuation owned by one decoded snapshot.
//! The footer is Rust snapshot metadata, not the original C++ wire format.
use super::WorldSnapshot;
use super::player_team_persist::*;
use crate::game_logic::{GameLogic, ObjectId, Player, PlayerSideRole};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::{fast_hash::FxHashMap, system::xfer_save::XferSave};
use std::collections::HashSet;
use std::io::Cursor;

const MAGIC: &[u8; 4] = b"PTSC";
const MAX_ENCODED_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq)]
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

/// Decode both candidates before returning either; failures mutate no owner.
pub fn stash_loaded_chunks(
    players: Option<&[u8]>,
    teams: Option<&[u8]>,
) -> SaveLoadResult<PlayerTeamChunks> {
    Ok(PlayerTeamChunks {
        players: match players {
            None | Some([1]) => None,
            Some(bytes) => Some(parse_players_block(bytes)?),
        },
        teams: match teams {
            None | Some([1]) => None,
            Some(bytes) => Some(parse_team_factory_block(bytes)?),
        },
    })
}

pub(crate) fn validate_host_alliances(
    world: &WorldSnapshot,
    chunks: &PlayerTeamChunks,
) -> SaveLoadResult<()> {
    if world.version < 24 {
        return Ok(());
    }
    if world.version >= 26
        && chunks
            .players
            .as_ref()
            .and_then(|p| p.host_starting_cash)
            .is_none()
    {
        return Err(SaveLoadError::Corrupted(
            "Missing session admission cash".into(),
        ));
    }
    if world.version >= 27
        && chunks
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
                "WorldSnapshot {} requires one CHUNK_Players host alliance for player {}",
                world.version, host.id
            )));
        }
        if world.version >= 25 {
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
    }
    Ok(())
}

pub(crate) fn chunks_from_world(world: &WorldSnapshot) -> SaveLoadResult<PlayerTeamChunks> {
    Ok(decode_world_capsule(world)?.0)
}

pub(super) fn validate_lifecycle_capsule(bytes: &[u8]) -> SaveLoadResult<()> {
    chunks_and_script_from_lifecycle_tail(bytes).map(|_| ())
}

pub(super) fn validate_world_capsule(world: &WorldSnapshot) -> SaveLoadResult<()> {
    decode_world_capsule(world).map(|_| ())
}

pub(super) fn decode_world_capsule(
    world: &WorldSnapshot,
) -> SaveLoadResult<(
    PlayerTeamChunks,
    Option<generals_sim::scripting::continuation::ScriptContinuation>,
)> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(&world.lifecycle_tail)?;
    let legacy = footers.get(MAGIC);
    if let Some(typed) = world.lifecycle_footers.player_team_chunks.as_ref() {
        if legacy.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed Players/teams footer".to_string(),
            ));
        }
        super::lifecycle_footers::validate_player_team_chunks(typed)?;
        return chunks_and_script_from_capsule_bytes(&typed.payload);
    }
    let Some(footer) = legacy else {
        return Ok((PlayerTeamChunks::default(), None));
    };
    let decoded = decode_legacy_payload(footer.payload)?;
    chunks_and_script_from_capsule_bytes(&decoded)
}

/// Hex was positional-frame escaping, not owner state. Decode it only at the
/// legacy migration boundary; typed schema-66 state stores the capsule body.
pub(super) fn decode_legacy_payload(encoded: &[u8]) -> SaveLoadResult<Vec<u8>> {
    if encoded.len() > MAX_ENCODED_BYTES {
        return Err(SaveLoadError::Corrupted(
            "Players/teams capsule exceeds 64 MiB".into(),
        ));
    }
    if encoded.len() % 2 != 0 {
        return Err(SaveLoadError::Corrupted(
            "Odd Players/teams capsule length".into(),
        ));
    }
    let mut bytes = Vec::with_capacity(encoded.len() / 2);
    for pair in encoded.chunks_exact(2) {
        let digit = |b: u8| -> SaveLoadResult<u8> {
            match b {
                b'0'..=b'9' => Ok(b - b'0'),
                b'a'..=b'f' => Ok(b - b'a' + 10),
                _ => Err(SaveLoadError::Corrupted(
                    "Invalid Players/teams capsule digit".into(),
                )),
            }
        };
        bytes.push(digit(pair[0])? * 16 + digit(pair[1])?);
    }
    Ok(bytes)
}

/// Validate the schema-66 typed representation before restore.
pub(super) fn validate_typed_capsule(payload: &[u8]) -> SaveLoadResult<()> {
    if payload.len() > MAX_ENCODED_BYTES / 2 {
        return Err(SaveLoadError::Corrupted(
            "Players/teams capsule exceeds 64 MiB encoded".into(),
        ));
    }
    chunks_and_script_from_capsule_bytes(payload).map(|_| ())
}

fn chunks_and_script_from_capsule_bytes(
    bytes: &[u8],
) -> SaveLoadResult<(
    PlayerTeamChunks,
    Option<generals_sim::scripting::continuation::ScriptContinuation>,
)> {
    // Original capsules contain two Option<Vec<u8>> values; the optional
    // third block carries the original ScriptEngine xfer payload.
    // Parse the envelope with borrowed slices: an untrusted vector length must
    // not allocate, and the generic legacy decoder accepts trailing bytes.
    let mut remaining = bytes;
    let players = read_capsule_block(&mut remaining)?;
    let teams = read_capsule_block(&mut remaining)?;
    let script = if remaining.is_empty() {
        None
    } else {
        remaining = remaining.strip_prefix(b"SESC").ok_or_else(|| {
            SaveLoadError::Corrupted("Unknown original-chunk capsule extension".into())
        })?;
        read_capsule_block(&mut remaining)?
    };
    let tail = script
        .map(super::persist_v18::parse_script_engine_block)
        .transpose()?
        .and_then(|continuation| continuation.tail);
    if !remaining.is_empty() {
        return Err(SaveLoadError::Corrupted(
            "Trailing Players/teams capsule bytes".into(),
        ));
    }
    Ok((stash_loaded_chunks(players, teams)?, tail))
}

fn chunks_and_script_from_lifecycle_tail(
    bytes: &[u8],
) -> SaveLoadResult<(
    PlayerTeamChunks,
    Option<generals_sim::scripting::continuation::ScriptContinuation>,
)> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    let Some(encoded) = footers.get(MAGIC).map(|footer| footer.payload) else {
        return Ok((PlayerTeamChunks::default(), None));
    };
    let decoded = decode_legacy_payload(encoded)?;
    chunks_and_script_from_capsule_bytes(&decoded)
}

fn read_capsule_block<'a>(remaining: &mut &'a [u8]) -> SaveLoadResult<Option<&'a [u8]>> {
    let invalid = || SaveLoadError::Corrupted("Invalid Players/teams capsule envelope".into());
    let (&present, rest) = remaining.split_first().ok_or_else(invalid)?;
    *remaining = rest;
    if present == 0 {
        return Ok(None);
    }
    if present != 1 {
        return Err(invalid());
    }
    let length = remaining.get(..8).ok_or_else(invalid)?;
    let length = u64::from_le_bytes(length.try_into().map_err(|_| invalid())?);
    let length = usize::try_from(length).map_err(|_| invalid())?;
    let rest = &remaining[8..];
    let block = rest.get(..length).ok_or_else(invalid)?;
    *remaining = &rest[length..];
    Ok(Some(block))
}

pub(crate) fn bind_chunks_to_world(
    world: &mut WorldSnapshot,
    chunks: &PlayerTeamChunks,
) -> SaveLoadResult<()> {
    // Historical named saves decode their original Players block before this
    // footer is rebuilt. They cannot recover a definitions base, so retain the
    // existing historical restore policy: pin cash instead of inferring it
    // from spent wallets or the receiving world's definitions. Current worlds
    // must supply source metadata and still fail through the strict writer.
    let historical = (world.version <= 26
        && chunks
            .players
            .as_ref()
            .is_some_and(|players| players.host_starting_cash_source.is_none()))
    .then(|| {
        let mut migrated = chunks.clone();
        if let Some(players) = &mut migrated.players {
            players.host_starting_cash_source = Some(HostStartingCashSource::GameInfo);
        }
        migrated
    });
    let chunks = historical.as_ref().unwrap_or(chunks);
    let encode = |players: bool| -> SaveLoadResult<Vec<u8>> {
        let mut cursor = Cursor::new(Vec::new());
        let mut xfer = XferSave::new(&mut cursor, 1);
        if players {
            write_players_block(&mut xfer, chunks)?;
        } else {
            write_team_factory_block(&mut xfer, chunks)?;
        }
        Ok(cursor.into_inner())
    };
    let players = chunks.players.as_ref().map(|_| encode(true)).transpose()?;
    let teams = chunks.teams.as_ref().map(|_| encode(false)).transpose()?;
    let script = if world.persist_v18.script_engine_tail.is_some() {
        let mut cursor = Cursor::new(Vec::new());
        let mut xfer = XferSave::new(&mut cursor, 1);
        super::persist_v18::write_script_engine_block(&mut xfer, &world.persist_v18)?;
        Some(cursor.into_inner())
    } else {
        None
    };
    let mut bytes = bincode_legacy::serialize(&(players, teams))
        .map_err(|e| SaveLoadError::Serialization(e.to_string()))?;
    if let Some(script) = script {
        bytes.extend_from_slice(b"SESC");
        bytes.extend_from_slice(
            &bincode_legacy::serialize(&Some(script))
                .map_err(|e| SaveLoadError::Serialization(e.to_string()))?,
        );
    }
    // The unescaped capsule body is the typed schema-66 representation. Hex
    // framing existed only to protect positional lifecycle byte scanning.
    if bytes.len() > MAX_ENCODED_BYTES / 2 {
        return Err(SaveLoadError::Serialization(
            "Players/teams capsule exceeds 64 MiB encoded".into(),
        ));
    }
    let typed = super::lifecycle_footers::PlayerTeamChunksFooterSnapshot { payload: bytes };
    super::lifecycle_footers::validate_player_team_chunks(&typed)?;
    let footers = super::lifecycle_records::LifecycleFooters::parse(&world.lifecycle_tail)?;
    if let Some(frame) = footers.get(MAGIC) {
        world.lifecycle_tail.drain(frame.start..frame.end);
    }
    world.lifecycle_footers.player_team_chunks = Some(typed);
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
        if chunks.teams.as_ref().is_some_and(|p| p.persist_roster) && team.members.is_none() {
            return Err(SaveLoadError::Corrupted(
                "Complete saved roster omits members".into(),
            ));
        }
        for id in team.members.iter().flatten() {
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
    if !saved_teams.persist_roster {
        return Ok(Vec::new());
    }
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
        let Some(prototype_id) = prototype.prototype_id else {
            return Ok(unplanned());
        };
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
            || factory.find_team_by_id(admission.team_id).is_some()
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
    for player in chunks.players.iter().flat_map(|p| &p.players) {
        legacy_identity_from_receiving_catalog(world, chunks, player)?;
    }
    let Some(saved) = &chunks.teams else {
        return Ok(());
    };
    let factory = world
        .team_factory
        .lock()
        .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
    if saved.persist_roster {
        let mut names = HashSet::new();
        let mut ids = HashSet::new();
        let loaded_count = factory.list_team_prototypes().len();
        if saved.prototypes.len() != loaded_count + planned_admission.len()
            || saved.prototypes.iter().any(|p| {
                !names.insert(p.team_name.as_str())
                    || p.prototype_id.is_none_or(|id| !ids.insert(id))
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
                format!("{}={} (planned)", planned.prototype_name, planned.prototype_id)
            }));
            expected.sort();
            actual.sort(); // display copies only; roster remains canonical
            return Err(SaveLoadError::Corrupted(format!(
                "Complete saved roster has invalid prototype coverage: saved_count={} loaded_count={} saved={expected:?} loaded={actual:?}",
                saved.prototypes.len(),
                loaded.len()
            )));
        }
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
        if definition
            .prototype_id
            .is_some_and(|id| id != expected_id)
        {
            return Err(SaveLoadError::Corrupted(
                "Saved prototype ID differs from loaded map".into(),
            ));
        }
    }
    if saved.persist_roster {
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
            if let Some(live) = factory.find_team_by_id(team.team_id) {
                if live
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
        }
    }
    Ok(())
}

/// Resolve old name-only relations before modifying the running session.
/// Complete saved rosters, rather than pre-load live Teams, supply identities.
fn resolve_player_team_relations(
    world: &GameLogic,
    chunks: &PlayerTeamChunks,
) -> SaveLoadResult<
    std::collections::BTreeMap<
        u32,
        std::collections::BTreeMap<u32, game_engine::common::game_common::Relationship>,
    >,
> {
    let mut players = std::collections::BTreeMap::new();
    for saved in chunks.players.iter().flat_map(|players| &players.players) {
        let mut relations = std::collections::BTreeMap::new();
        for relation in &saved.team_relations {
            let id = if relation.team_id != 0 {
                relation.team_id
            } else {
                let mut candidates = std::collections::BTreeSet::new();
                if let Some(teams) = &chunks.teams {
                    candidates.extend(
                        teams
                            .teams
                            .iter()
                            .filter(|team| {
                                team.team_name == relation.team_name && team.team_id != 0
                            })
                            .map(|team| team.team_id),
                    );
                }
                if chunks
                    .teams
                    .as_ref()
                    .is_none_or(|teams| !teams.persist_roster)
                {
                    let instances = world
                        .team_factory
                        .with_read_without_flushing(|factory| {
                            factory.find_team_instances(&relation.team_name)
                        })
                        .map_err(|error| SaveLoadError::Corrupted(error.to_string()))?;
                    for team in instances {
                        candidates.insert(
                            team.read()
                                .map_err(|error| SaveLoadError::Corrupted(error.to_string()))?
                                .get_id(),
                        );
                    }
                }
                if candidates.len() != 1 {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Player {} has ambiguous saved Team relationship {}",
                        saved.player_id, relation.team_name
                    )));
                }
                *candidates.first().expect("one candidate")
            };
            relations.insert(id, relationship_from_i32(relation.relationship));
        }
        players.insert(saved.player_id, relations);
    }
    Ok(players)
}

pub(super) fn apply_before_objects(
    world: &mut GameLogic,
    chunks: &PlayerTeamChunks,
) -> SaveLoadResult<()> {
    let player_team_relations = resolve_player_team_relations(world, chunks)?;
    // Historical saves cannot recover this input from spent wallets. Choose
    // their documented fallback, never the receiving world's prior config.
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
            let mut admitted = player.clone();
            if let Some(identity) = legacy_identity_from_receiving_catalog(world, chunks, player)? {
                admitted.host_side_identity = Some(identity);
            }
            apply_player_to_live(world, &admitted);
        }
    }
    if let Some(teams) = &chunks.teams {
        apply_teams_to_leftover(&world.team_factory, teams)?;
    }
    for (player_id, relations) in player_team_relations {
        if let Some(player) = world.get_player_mut(player_id) {
            player.team_relations = relations;
        }
    }
    // Pre-v8 host capsules lack the explicit ID. Recover only a unique
    // canonical, correctly owned default instance; ambiguity fails closed.
    let legacy_player_ids = chunks
        .players
        .as_ref()
        .into_iter()
        .flat_map(|players| &players.players)
        .filter(|saved| saved.source_version < 8 && saved.host_default_team_id.is_none())
        .map(|saved| saved.player_id)
        .collect::<Vec<_>>();
    for player_id in legacy_player_ids {
        let Some(player) = world.get_player(player_id) else {
            continue;
        };
        let name = world.default_host_team_instance_name(Some(player_id), player.team);
        let owner = player
            .script_identity()
            .ok_or_else(|| SaveLoadError::Corrupted("Missing Player Team owner identity".into()))?;
        let factory = world
            .team_factory
            .lock()
            .map_err(|error| SaveLoadError::Corrupted(error.to_string()))?;
        let prototype = factory.find_team_prototype(&name);
        let candidates = factory
            .find_team_instances(&name)
            .into_iter()
            .filter(|team| {
                team.read().is_ok_and(|team| {
                    team.get_name().as_str() == name
                        && team.get_controlling_player_id() == Some(player_id)
                })
            })
            .collect::<Vec<_>>();
        let Some(prototype) = prototype.filter(|prototype| {
            prototype.get_owner_name().as_str() == owner
                && factory
                    .owned_team_prototypes_for_controller(player_id)
                    .iter()
                    .any(|owned| std::sync::Arc::ptr_eq(owned, prototype))
        }) else {
            return Err(SaveLoadError::Corrupted(format!(
                "Legacy Player {player_id} has no owned default Team prototype"
            )));
        };
        let _ = prototype;
        if candidates.len() != 1 {
            return Err(SaveLoadError::Corrupted(format!(
                "Legacy Player {player_id} has ambiguous default Team identity"
            )));
        }
        let identity = candidates[0]
            .read()
            .map_err(|error| SaveLoadError::Corrupted(error.to_string()))?
            .get_id();
        drop(factory);
        world
            .get_player_mut(player_id)
            .expect("player was validated above")
            .default_team_id = Some(identity);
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
        let Some(team) = factory.find_team_by_id(identity) else {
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
        for &id in team.members.iter().flatten() {
            let object_id = ObjectId(id);
            if world.host_object(object_id).is_none() || bindings.insert(object_id, team).is_some() {
                return Err(SaveLoadError::Corrupted(format!(
                    "Invalid restored member {id}"
                )));
            }
        }
    }
    if let Some(order) = object_load_order
        && teams.persist_roster
    {
        // A complete TeamFactory continuation has the exact destination of
        // every recorded member. Start with the empty post-reset member lists.
        let factory = world
            .team_factory
            .lock()
            .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
        for saved in &teams.teams {
            let team = factory
                .find_team_by_id(saved.team_id)
                .ok_or_else(|| SaveLoadError::Corrupted("Restored team is absent".into()))?;
            team.write()
                .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?
                .restore_owned_members(&[]);
        }
        drop(factory);
        world
            .restore_saved_team_energy(order, |id| bindings.get(&id).map(|team| team.team_id))
            .map_err(SaveLoadError::Corrupted)?;
        return Ok(true);
    }
    // Object.cpp:853 prepends as each record is read. Team::loadPostProcess
    // validates membership and leaves that order in place. Team rows still
    // recover membership and provide the fallback for pre-OLST saves.
    let mut recreated_rosters = FxHashMap::<u32, Vec<u32>>::default();
    if let Some(order) = object_load_order {
        for object_id in order.iter().rev() {
            if let Some(team) = bindings.get(object_id) {
                recreated_rosters.entry(team.team_id).or_default().push(object_id.0);
            }
        }
    }
    let factory = world
        .team_factory
        .lock()
        .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
    for team in &teams.teams {
        if let Some(members) = &team.members {
            let members = if object_load_order.is_some() {
                recreated_rosters.get(&team.team_id).map_or(&[][..], Vec::as_slice)
            } else {
                members
            };
            let live = factory
                .find_team_by_id(team.team_id)
                .ok_or_else(|| SaveLoadError::Corrupted("Restored team is absent".into()))?;
            live.write()
                .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?
                .restore_owned_members(members);
        }
    }
    drop(factory);
    for (id, team) in bindings {
        let object = world.host_object_mut(id).expect("validated owned member");
        object.team_instance_name.clone_from(&team.team_name);
        object.team_instance_id = Some(team.team_id);
    }
    Ok(false)
}

/// Explicit standalone application. Production snapshots use the two bounded
/// phases around object reconstruction instead of a one-shot global drain.
pub fn apply_pending(world: &mut GameLogic, chunks: &PlayerTeamChunks) -> SaveLoadResult<()> {
    validate_definitions(world, chunks)?;
    apply_before_objects(world, chunks)?;
    apply_members(world, chunks, None).map(|_| ())
}

#[cfg(test)]
#[path = "player_team_chunks_tests.rs"]
mod tests;

/// Historical host capsules omitted playerName. Recover only from the exact
/// receiving default-Team definition and saved instance controller, never a
/// display label. Ambiguous/absent provenance is explicitly unsupported.
fn legacy_identity_from_receiving_catalog(
    world: &GameLogic,
    chunks: &PlayerTeamChunks,
    player: &PlayerRuntimePersist,
) -> SaveLoadResult<Option<HostSideIdentityPersist>> {
    if player.host_side_identity.as_ref().is_some_and(|identity| {
        identity.role != PlayerSideRole::Participant || !identity.authored_name.is_empty()
    }) {
        return Ok(None);
    }
    let factory = world
        .team_factory
        .lock()
        .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
    let owned = factory.owned_team_prototypes_for_controller(player.player_id);
    let mut candidates = Vec::new();
    for saved in chunks
        .teams
        .iter()
        .flat_map(|teams| &teams.teams)
        .filter(|team| team.controller == Some(player.player_id))
    {
        let Some(prototype) = factory.find_team_prototype(&saved.team_name) else {
            continue;
        };
        let owner = prototype.get_owner_name().as_str();
        if prototype.is_singleton()
            && saved.team_name == format!("team{owner}")
            && owned
                .iter()
                .any(|candidate| std::sync::Arc::ptr_eq(candidate, &prototype))
        {
            if !candidates
                .iter()
                .any(|candidate: &String| candidate == owner)
            {
                candidates.push(owner.to_owned());
            }
        }
    }
    if candidates.len() != 1 {
        return Err(SaveLoadError::Corrupted(format!(
            "Legacy Player {} has no exact saved default Team identity/controller in receiving definitions; migration is unsupported",
            player.player_id
        )));
    }
    let name = candidates.pop().unwrap();
    let role = match name.as_str() {
        "" => PlayerSideRole::Neutral,
        "ReplayObserver" => PlayerSideRole::ReplayObserver,
        _ => PlayerSideRole::Participant,
    };
    Ok(Some(HostSideIdentityPersist {
        role,
        authored_name: name,
        start_position: player
            .host_side_identity
            .as_ref()
            .map_or(-1, |identity| identity.start_position),
    }))
}
