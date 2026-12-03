//! Persist the receiving player's ordered C++ hotkey squads as typed records.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecordSnapshots};
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

const HSQD_VERSION: u32 = 1;
const NUM_HOTKEY_SQUADS: usize = 10;

/// Schema-103 typed HSQD continuation. Positional bincode framing is not wire
/// state; the row order and ten squad slots remain explicit semantic state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HotkeySquadRecordSnapshot {
    pub players: Vec<HotkeySquadPlayerSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeySquadPlayerSnapshot {
    pub player_index: i32,
    pub squads: Vec<Vec<u32>>,
}

pub(crate) fn validate_typed_payload(
    version: u32,
    payload: &HotkeySquadRecordSnapshot,
) -> SaveLoadResult<()> {
    if version != HSQD_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown HSQD suffix version {version}"
        )));
    }
    validate_hotkey_rows(payload)
}

fn validate_hotkey_rows(payload: &HotkeySquadRecordSnapshot) -> SaveLoadResult<()> {
    let mut owners = std::collections::HashSet::new();
    for player in &payload.players {
        if player.player_index < 0
            || !owners.insert(player.player_index)
            || player.squads.len() != NUM_HOTKEY_SQUADS
        {
            return Err(SaveLoadError::Corrupted(
                "invalid HSQD owner or squad count".into(),
            ));
        }
    }
    Ok(())
}

fn typed_record_from_rows(
    payload: HotkeySquadRecordSnapshot,
) -> SaveLoadResult<super::LifecycleRecordSnapshot> {
    validate_hotkey_rows(&payload)?;
    Ok(super::LifecycleRecordSnapshot::hotkey_squads(
        HSQD_VERSION,
        payload,
    ))
}

/// Build the schema-103 typed record owned by one save candidate.
pub fn typed_control_groups_record(
    owned: &ControlGroupSave,
) -> SaveLoadResult<super::LifecycleRecordSnapshot> {
    owned.validate()?;
    let mut players = Vec::with_capacity(owned.players.len());
    for (&player_index, groups) in &owned.players {
        let mut squads = vec![Vec::new(); NUM_HOTKEY_SQUADS];
        for (&slot, ids) in groups {
            squads[slot as usize] = ids.clone();
        }
        players.push(HotkeySquadPlayerSnapshot {
            player_index,
            squads,
        });
    }
    players.sort_by_key(|player| player.player_index);
    typed_record_from_rows(HotkeySquadRecordSnapshot { players })
}

/// Detached client values captured from one driving engine at its save boundary.
#[derive(Debug, Clone, Default)]
pub struct ClientSaveState {
    pub camera: Option<super::CameraPersist>,
    /// Versioned native camera state captured from the same driving engine.
    pub camera_continuation: Option<Vec<u8>>,
    pub control_groups: Option<ControlGroupSave>,
}

#[derive(Debug, Clone)]
pub struct ControlGroupSave {
    /// Detached serialization view of the receiving world's player-owned
    /// squads. This is never retained as a live runtime authority.
    pub players: BTreeMap<i32, BTreeMap<u8, Vec<u32>>>,
}

impl ControlGroupSave {
    pub(crate) fn validate(&self) -> SaveLoadResult<()> {
        if self.players.iter().any(|(player, groups)| {
            *player < 0
                || groups
                    .keys()
                    .any(|&slot| slot as usize >= NUM_HOTKEY_SQUADS)
        }) {
            return Err(SaveLoadError::Corrupted(
                "invalid client control-group owner or slot".into(),
            ));
        }
        Ok(())
    }
}

/// Absence is distinct from a player with ten explicitly empty squads.
pub fn read_typed_control_groups(
    records: &LifecycleRecordSnapshots,
) -> SaveLoadResult<Option<HashMap<i32, HashMap<u8, Vec<u32>>>>> {
    let Some(record) = &records.hotkey_squads else {
        return Ok(None);
    };
    let LifecycleRecordPayload::HotkeySquads(payload) = &record.payload else {
        return Err(SaveLoadError::Corrupted(
            "invalid typed hotkey-squad representation".into(),
        ));
    };
    validate_typed_payload(record.version, payload)?;
    Ok(Some(
        payload
            .players
            .iter()
            .map(|player| {
                let groups = player
                    .squads
                    .iter()
                    .enumerate()
                    .filter(|(_, ids)| !ids.is_empty())
                    .map(|(slot, ids)| (slot as u8, ids.clone()))
                    .collect();
                (player.player_index, groups)
            })
            .collect(),
    ))
}

/// Import the typed HSQD record into the receiving
/// Players. Validation finishes before any player is changed.
pub(crate) fn apply_control_groups_to_logic(
    game_logic: &mut GameLogic,
    groups_by_player: &HashMap<i32, HashMap<u8, Vec<u32>>>,
) -> SaveLoadResult<()> {
    let mut staged = Vec::with_capacity(groups_by_player.len());
    for (&raw_player_id, groups) in groups_by_player {
        let player_id = u32::try_from(raw_player_id)
            .map_err(|_| SaveLoadError::Corrupted("invalid hotkey squad player identity".into()))?;
        if game_logic.get_player(player_id).is_none() {
            return Err(SaveLoadError::Corrupted(format!(
                "hotkey squads reference missing player {player_id}"
            )));
        }
        let squads = std::array::from_fn(|slot| {
            groups
                .get(&(slot as u8))
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(crate::game_logic::ObjectId)
                .collect()
        });
        staged.push((player_id, squads));
    }
    staged.sort_by_key(|(player_id, _)| *player_id);
    for (player_id, squads) in staged {
        game_logic.replace_player_hotkey_squads(player_id, squads);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gamelogic::player::Player;

    fn fixture_player(index: i32) -> Player {
        let mut player = Player::new(index);
        player.init_from_dict_defaults();
        player
    }
    #[test]
    fn snapshot_round_trips_leftover_hotkey_squads() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "snapshot_round_trips_leftover_hotkey_squads",
            || {
                let mut player = fixture_player(0);
                player.process_create_team_game_message(2, &[42, 43]);

                let source = GameLogic::new();
                let builder = super::super::SnapshotBuilder::new();
                let mut snapshot = builder.create_world_snapshot(&source).expect("snapshot");
                let groups = ControlGroupSave {
                    players: BTreeMap::from([(
                        0,
                        BTreeMap::from([(
                            2,
                            player
                                .get_hotkey_squad_const(2)
                                .unwrap()
                                .get_object_ids()
                                .clone(),
                        )]),
                    )]),
                };
                snapshot.lifecycle_records.hotkey_squads =
                    Some(typed_control_groups_record(&groups).unwrap());
                let encoded = bincode_legacy::serialize(&snapshot).unwrap();
                let snapshot = super::super::decode_bincode_world_snapshot(&encoded).unwrap();
                assert!(
                    snapshot.lifecycle_records.hotkey_squads.is_some(),
                    "HSQD typed record must survive the snapshot wire"
                );

                let groups = read_typed_control_groups(&snapshot.lifecycle_records)
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    groups
                        .get(&0)
                        .and_then(|groups| groups.get(&2))
                        .map(Vec::as_slice),
                    Some(&[42, 43][..])
                );
            },
        );
    }
}

#[cfg(test)]
#[path = "hotkey_squad_ownership_tests.rs"]
mod ownership_tests;

#[cfg(test)]
mod schema103_typed_tests {
    use super::*;

    fn sample() -> HotkeySquadRecordSnapshot {
        HotkeySquadRecordSnapshot {
            players: vec![HotkeySquadPlayerSnapshot {
                player_index: 0,
                squads: (0..NUM_HOTKEY_SQUADS)
                    .map(|slot| {
                        if slot == 3 {
                            vec![42, 9001, 42]
                        } else {
                            Vec::new()
                        }
                    })
                    .collect(),
            }],
        }
    }

    #[test]
    fn typed_squads_reject_duplicate_owners_and_incomplete_slot_lists() {
        let row = sample();
        let mut duplicate = row.clone();
        duplicate.players.push(duplicate.players[0].clone());
        assert!(validate_typed_payload(HSQD_VERSION, &duplicate).is_err());
        let mut slots = row;
        slots.players[0].squads.pop();
        assert!(validate_typed_payload(HSQD_VERSION, &slots).is_err());
    }
}
