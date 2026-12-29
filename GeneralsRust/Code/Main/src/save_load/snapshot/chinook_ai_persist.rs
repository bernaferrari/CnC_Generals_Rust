//! Persist ChinookAI flight status + combat-drop (C++ ChinookAIUpdate).
//!
//! C++ `ChinookAIUpdate::xfer` v2 (`ChinookAIUpdate.cpp:1338-1361`) writes
//! SupplyTruckAI base, pending command, `m_flightStatus`,
//! `m_airfieldForHealing`, and `m_originalPos`. A Chinook mid combat-drop,
//! landing, or evac-pending takeoff keeps that pose after load. Live
//! `Object.chinook_ai` was left `None` on restore — only Listening Outpost
//! was reinstalled — so a mid-drop Chinook lost ropes/stagger and the next
//! combat-drop started from Flying.
//!
//! Stores flight continuation. Carried boxes are in the actor inventory.

use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::chinook::{ChinookAi, ChinookPendingCommand};
use serde::{Deserialize, Serialize};

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<ChinookAiRecordSnapshot>> {
    let typed = capture(game_logic);
    if typed.objects.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&typed)?;
    Ok(Some(typed))
}

pub(super) fn apply(
    saved: Option<&ChinookAiRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(typed) = saved else {
        let object_ids: Vec<_> = game_logic
            .host_objects()
            .registered_keys()
            .copied()
            .collect();
        for id in object_ids {
            if let Some(object) = game_logic.host_object_mut(id) {
                object.aircraft.chinook_ai = None;
                object.transit.passengers.is_combat_chinook_transport = false;
            }
        }
        return Ok(());
    };
    validate_typed_payload(typed)?;
    apply_payload(game_logic, typed);
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ChinookAiRecordSnapshot {
    pub objects: Vec<ChinookAiObjectSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChinookAiObjectSnapshot {
    pub object_id: u32,
    pub combat: bool,
    pub ai: ChinookAi,
}

pub(crate) fn validate_typed_payload(row: &ChinookAiRecordSnapshot) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::new();
    for object in &row.objects {
        if object.object_id == 0 || !seen.insert(object.object_id) {
            return Err(corrupted("invalid or duplicate ChinookAI object row"));
        }
        let ai = &object.ai;
        let finite_scalars = [
            ai.preferred_height,
            ai.min_drop_height,
            ai.rappel_speed,
            ai.combat_drop_dest_z,
            ai.move_to_bldg_old_preferred,
        ]
        .into_iter()
        .chain(ai.pos)
        .chain(ai.dest)
        .chain(ai.original_pos)
        .chain(ai.map_lo)
        .chain(ai.map_hi)
        .all(f32::is_finite);
        let finite_pending = match ai.pending_command {
            Some(ChinookPendingCommand::MoveTo(dest) | ChinookPendingCommand::MoveAndEvacuate { dest, .. }) => {
                dest.into_iter().all(f32::is_finite)
            }
            _ => true,
        };
        if !finite_scalars || !finite_pending {
            return Err(corrupted("non-finite ChinookAI floating-point state"));
        }
        if ai.airfield_id == Some(0) || ai.combat_drop_target == Some(0) {
            return Err(corrupted("invalid ChinookAI object reference"));
        }
        let mut rappellers = std::collections::HashSet::new();
        for job in &ai.rappel_into_jobs {
            if job.rappeller == 0 || job.building == Some(0) || !rappellers.insert(job.rappeller) {
                return Err(corrupted("invalid or duplicate rappel job"));
            }
            if !job.dest_y.is_finite() {
                return Err(corrupted("non-finite rappel destination"));
            }
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("ChinookAI lifecycle record: {error}"))
}

fn capture(game_logic: &GameLogic) -> ChinookAiRecordSnapshot {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut objects = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        let Some(ai) = object.aircraft.chinook_ai.as_ref() else {
            continue;
        };
        objects.push(ChinookAiObjectSnapshot {
            object_id: id.0,
            combat: object.is_combat_chinook_style_container(),
            ai: (**ai).clone(),
        });
    }
    ChinookAiRecordSnapshot { objects }
}

fn apply_payload(game_logic: &mut GameLogic, payload: &ChinookAiRecordSnapshot) {
    let frame = game_logic.get_current_frame() as u32;
    for entry in &payload.objects {
        let Some(object) = game_logic.host_object_mut(ObjectId(entry.object_id)) else {
            continue;
        };
        if object.aircraft.chinook_ai.is_none() {
            if entry.combat {
                object.install_combat_chinook_transport(frame);
            } else {
                object.install_chinook_transport();
            }
        }
        object.aircraft.chinook_ai = Some(Box::new(entry.ai.clone()));
        if entry.combat {
            object.transit.passengers.is_combat_chinook_transport = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use generals_sim::chinook::{ChinookAiState, ChinookFlightStatus, ChinookPendingCommand, RappelJob};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_chinook_combat_drop() {
        let mut source = GameLogic::new();
        let mut combat = ThingTemplate::new("AirF_AmericaVehicleChinook");
        crate::game_logic::host_combat_chinook::author_combat_chinook_contain(&mut combat);
        source
            .definitions.templates
            .insert("AirF_AmericaVehicleChinook".to_string(), combat);
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let bird = source
            .create_object(
                "AirF_AmericaVehicleChinook",
                Team::USA,
                Vec3::new(40.0, 80.0, 24.0),
            )
            .expect("chinook");
        {
            let frame = source.get_current_frame() as u32;
            let obj = source.host_object_mut(bird).expect("chinook");
            obj.install_combat_chinook_transport(frame);
            let ai = obj.aircraft.chinook_ai.as_mut().expect("ai");
            ai.flight_status = ChinookFlightStatus::DoingCombatDrop;
            ai.state = ChinookAiState::DoCombatDrop;
            ai.original_pos = [40.0, 80.0, 24.0];
            ai.combat_drop_next_release_frame = 90;
            ai.combat_drop_releases = 2;
            ai.combat_drop_target = Some(55);
            ai.pending_command = Some(ChinookPendingCommand::MoveAndEvacuate {
                dest: [10.0, 0.0, 12.0],
                and_exit: false,
            });
            ai.airfield_id = Some(8);
            ai.rappel_into_jobs = vec![RappelJob {
                rappeller: 101,
                building: Some(55),
                dest_y: 12.0,
            }];
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.chinook_ai.is_some(),
            "chinook_ai continuation must be captured"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.definitions.templates = source.definitions.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(bird).expect("restored chinook");
        assert!(
            loaded.aircraft.chinook_ai.is_some(),
            "chinook_ai must be reinstalled"
        );
        let ai = loaded.aircraft.chinook_ai.as_ref().expect("ai");
        assert_eq!(ai.flight_status, ChinookFlightStatus::DoingCombatDrop);
        assert_eq!(ai.state, ChinookAiState::DoCombatDrop);
        assert_eq!(ai.original_pos, [40.0, 80.0, 24.0]);
        assert_eq!(ai.combat_drop_next_release_frame, 90);
        assert_eq!(ai.combat_drop_releases, 2);
        assert_eq!(ai.combat_drop_target, Some(55));
        assert_eq!(
            ai.pending_command,
            Some(ChinookPendingCommand::MoveAndEvacuate {
                dest: [10.0, 0.0, 12.0],
                and_exit: false,
            })
        );
        assert_eq!(ai.airfield_id, Some(8));
        assert_eq!(ai.rappel_into_jobs.len(), 1);
        assert_eq!(ai.rappel_into_jobs[0].rappeller, 101);
        assert!(loaded.is_combat_chinook_style_container());
    }

    #[test]
    fn absent_suffix_is_ignored() {
        apply(None, &mut GameLogic::new()).expect("apply");
    }
}

#[cfg(test)]
mod derived_ai_idle_native_tests {
    use super::*;
    #[test]
    fn restores_pending_ai_idle() {
        use crate::game_logic::{Player, Team, ThingTemplate};
        let mut source = GameLogic::new();
        source.add_player(Player::new(1, Team::USA, "Owner", true));
        source
            .definitions.templates
            .insert("IdleNative".into(), ThingTemplate::new("IdleNative"));
        let id = source
            .create_object_for_player("IdleNative", 1, glam::Vec3::ZERO)
            .expect("object");
        let object = source.host_object_mut(id).unwrap();
        object.install_chinook_transport();
        object.aircraft.chinook_ai.as_mut().unwrap().pending_command = Some(ChinookPendingCommand::Idle);
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.chinook_ai = capture_record(&source).unwrap();
        let mut restored = GameLogic::new();
        restored.add_player(Player::new(1, Team::USA, "Owner", true));
        restored
            .definitions.templates
            .insert("IdleNative".into(), ThingTemplate::new("IdleNative"));
        let restored_id = restored
            .create_object_for_player("IdleNative", 1, glam::Vec3::ZERO)
            .expect("object");
        assert_eq!(id, restored_id);
        restored.host_object_mut(id).unwrap().aircraft.chinook_ai = None;
        apply(snapshot.lifecycle_records.chinook_ai.as_ref(), &mut restored).unwrap();
        assert_eq!(
            restored
                .host_object(id)
                .unwrap()
                .aircraft.chinook_ai
                .as_ref()
                .unwrap()
                .pending_command,
            Some(ChinookPendingCommand::Idle)
        );
    }
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;
    use generals_sim::chinook::{ChinookAiState, ChinookFlightStatus, RappelJob};

    fn sample() -> ChinookAiRecordSnapshot {
        let mut ai = ChinookAi::new_combat([-0.0, 2.0, 30.0]);
        ai.flight_status = ChinookFlightStatus::DoingCombatDrop;
        ai.state = ChinookAiState::DoCombatDrop;
        ai.preferred_height = f32::MIN_POSITIVE;
        ai.combat_drop_target = Some(12);
        ai.rappel_into_jobs = vec![RappelJob {
            rappeller: 13,
            building: Some(12),
            dest_y: 4.5,
        }];
        ChinookAiRecordSnapshot {
            objects: vec![ChinookAiObjectSnapshot {
                object_id: 9,
                combat: true,
                ai,
            }],
        }
    }

    #[test]
    fn typed_state_restoration_preserves_exact_float_bits() {
        let typed = sample();
        let bytes = generals_save::codec::encode(&typed).unwrap();
        let decoded: ChinookAiRecordSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
        assert_eq!(decoded, typed);
        assert_eq!(decoded.objects[0].ai.pos[0].to_bits(), (-0.0f32).to_bits());
    }

    #[test]
    fn malformed_rows_reject_duplicates_and_nonfinite_floats() {
        let mut duplicate = sample();
        duplicate.objects.push(duplicate.objects[0].clone());
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut nonfinite = sample();
        nonfinite.objects[0].ai.pos[1] = f32::INFINITY;
        assert!(validate_typed_payload(&nonfinite).is_err());
        let mut bad_command = sample();
        bad_command.objects[0].ai.pending_command =
            Some(ChinookPendingCommand::MoveTo([f32::NAN, 0.0, 0.0]));
        assert!(validate_typed_payload(&bad_command).is_err());
        let mut duplicate_rappel = sample();
        let job = duplicate_rappel.objects[0].ai.rappel_into_jobs[0];
        duplicate_rappel.objects[0].ai.rappel_into_jobs.push(job);
        assert!(validate_typed_payload(&duplicate_rappel).is_err());
    }
}
