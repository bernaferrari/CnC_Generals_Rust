//! Persist live CarpetBomb `pending_drops` (C++ DeliveringState).
//!
//! C++ `DeliveringState::xfer` (`DeliverPayloadAIUpdate.cpp:630-638`) writes
//! `m_dropDelayLeft` / `m_didOpen` so remaining payloads keep exiting after
//! load. Leftover `DeliverPayloadAIUpdate` has those fields but no instance
//! Snapshotable xfer. Live host schedules the remaining line on
//! `HostCarpetBombFlightRegistry.pending_drops`, which was live-only — save
//! mid-run wiped the queue and cancelled the rest of the stick.
//!
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_carpet_bomb_flight::{
    HostCarpetBombFlightRegistry, PendingCarpetBombDrop,
};
use crate::game_logic::{GameLogic, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const CBPD_MAGIC: &[u8; 4] = b"CBPD";
const CBPD_VERSION: u32 = 2;
// Version 1 did not record launch faction. It cannot recover that faction if
// the launcher or transport changed hands, so decoding it must fail closed.

/// Schema-81 typed CarpetBomb continuation. Positional bincode framing is not
/// typed state; target positions retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarpetBombRecordSnapshot {
    pub transports_spawned: u32,
    pub bombs_scheduled: u32,
    pub bombs_dropped: u32,
    pub impacts: u32,
    pub pending_drops: Vec<CarpetBombDropSnapshot>,
}

/// One typed pending carpet-bomb payload row. `source_id` and `transport_id`
/// remain the owner's raw ObjectId words because the legacy row uses u32.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarpetBombDropSnapshot {
    pub drop_frame: u32,
    pub target_bits: [u32; 3],
    pub source_id: u32,
    pub faction: Team,
    pub bomb_index: u32,
    pub transport_id: u32,
}

impl CarpetBombDropSnapshot {
    fn target(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.target_bits[0]),
            f32::from_bits(self.target_bits[1]),
            f32::from_bits(self.target_bits[2]),
        )
    }
}

pub(super) fn capture_record(
    world: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let registry = &world.carpet_bomb_flight_reg;
    if registry.pending_drops.is_empty()
        && registry.transports_spawned == 0
        && registry.bombs_scheduled == 0
        && registry.bombs_dropped == 0
        && registry.impacts == 0
    {
        return Ok(None);
    }
    let payload = CarpetBombRecordSnapshot {
        transports_spawned: registry.transports_spawned,
        bombs_scheduled: registry.bombs_scheduled,
        bombs_dropped: registry.bombs_dropped,
        impacts: registry.impacts,
        pending_drops: registry
            .pending_drops
            .iter()
            .map(|drop| CarpetBombDropSnapshot {
                drop_frame: drop.drop_frame,
                target_bits: drop.target.to_array().map(f32::to_bits),
                source_id: drop.source_id,
                faction: drop.faction,
                bomb_index: drop.bomb_index,
                transport_id: drop.transport_id,
            })
            .collect(),
    };
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::carpet_bomb_drops(
        CBPD_VERSION,
        payload,
    )))
}

fn decode(records: &LifecycleRecords<'_>) -> SaveLoadResult<Option<CarpetBombRecordSnapshot>> {
    let Some(record) = records.get(CBPD_MAGIC) else {
        return Ok(None);
    };
    if record.version() != CBPD_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown CBPD record version {}",
            record.version()
        )));
    }
    let Some(LifecycleRecordPayload::CarpetBombDrops(payload)) = record.typed_payload() else {
        return Err(corrupted("invalid typed carpet-bomb representation"));
    };
    validate_typed_payload(payload)?;
    Ok(Some(payload.clone()))
}

pub(super) fn prepare(
    records: &LifecycleRecords<'_>,
    strikes: &[crate::game_logic::special_power_strikes::HostSpecialPowerStrike],
) -> SaveLoadResult<Option<CarpetBombRecordSnapshot>> {
    let payload = decode(records)?;
    if strikes.iter().any(|strike| {
        strike.live_carpet_delivery
            && strike.phase == crate::game_logic::special_power_strikes::HostStrikePhase::Queued
    }) && payload.is_none()
    {
        return Err(SaveLoadError::Corrupted(
            "live carpet delivery has no pending-flight continuation".into(),
        ));
    }
    Ok(payload)
}

pub(super) fn apply(
    payload: Option<CarpetBombRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(payload) = payload else {
        game_logic.carpet_bomb_flight_reg = HostCarpetBombFlightRegistry::default();
        return Ok(());
    };
    validate_typed_payload(&payload)?;
    game_logic.carpet_bomb_flight_reg = HostCarpetBombFlightRegistry {
        transports_spawned: payload.transports_spawned,
        bombs_scheduled: payload.bombs_scheduled,
        bombs_dropped: payload.bombs_dropped,
        impacts: payload.impacts,
        pending_drops: payload
            .pending_drops
            .into_iter()
            .map(|drop| PendingCarpetBombDrop {
                drop_frame: drop.drop_frame,
                target: drop.target(),
                source_id: drop.source_id,
                faction: drop.faction,
                bomb_index: drop.bomb_index,
                transport_id: drop.transport_id,
            })
            .collect(),
    };
    Ok(())
}

/// Validate typed rows before any receiving world is mutated. A transport plus
/// bomb index is the continuation identity of one still-contained payload.
pub(super) fn validate_typed_payload(payload: &CarpetBombRecordSnapshot) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(payload.pending_drops.len());
    for drop in &payload.pending_drops {
        if drop.transport_id == 0 {
            return Err(corrupted(
                "carpet delivery has an unbound payload; transport ownership cannot be restored",
            ));
        }
        if !drop.target().is_finite() {
            return Err(corrupted("invalid carpet-bomb target"));
        }
        if !seen.insert((drop.transport_id, drop.bomb_index)) {
            return Err(corrupted("duplicate carpet-bomb payload row"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("carpet-bomb continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn concurrent_carpet_payloads_keep_transport_producers_and_damage_source_after_restore() {
        use crate::game_logic::special_power_strikes::CarpetBombFactionTier;
        use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

        fn players(world: &mut GameLogic) {
            world.add_player(Player::new(1, Team::USA, "First", true));
            world.add_player(Player::new(2, Team::USA, "Second", false));
        }

        let mut source = GameLogic::new();
        players(&mut source);
        let mut template = ThingTemplate::new("CarpetOwnerCaster");
        template.add_kind_of(KindOf::Structure).set_health(5000.0);
        source
            .templates
            .insert("CarpetOwnerCaster".into(), template);
        let first = source
            .create_object_for_player("CarpetOwnerCaster", 1, Vec3::ZERO)
            .unwrap();
        let second = source
            .create_object_for_player("CarpetOwnerCaster", 2, Vec3::new(200.0, 0.0, 0.0))
            .unwrap();
        let first_transport = source
            .spawn_carpet_bomb_flight(
                first,
                Vec3::new(100.0, 0.0, 0.0),
                CarpetBombFactionTier::America,
            )
            .unwrap();
        let second_transport = source
            .spawn_carpet_bomb_flight(
                second,
                Vec3::new(800.0, 0.0, 0.0),
                CarpetBombFactionTier::America,
            )
            .unwrap();
        let drop_frame = source.carpet_bomb_flight_reg.pending_drops[0].drop_frame;
        let impact = source.carpet_bomb_flight_reg.pending_drops[0].target;
        let mut victim_template = ThingTemplate::new("CarpetDamageVictim");
        victim_template
            .add_kind_of(KindOf::Vehicle)
            .set_health(5000.0);
        victim_template.armor = 0.0;
        source
            .templates
            .insert("CarpetDamageVictim".into(), victim_template);
        let victim = source
            .create_object("CarpetDamageVictim", Team::China, impact)
            .unwrap();
        source.host_object_mut(first_transport).unwrap().team = Team::China;
        source.destroy_object(first).unwrap();
        source.destroy_object(second).unwrap();
        source.process_destroy_list();

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let mut restored = GameLogic::new();
        players(&mut restored);
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();
        for world in [&mut source, &mut restored] {
            world.set_current_frame(u64::from(drop_frame));
            world.update_carpet_bomb_flights();
            let payloads: Vec<_> = world
                .host_objects()
                .registered_values()
                .filter(|object| object.carpet_bomb_payload)
                .collect();
            assert_eq!(payloads.len(), 2);
            let first_bomb = payloads
                .iter()
                .find(|payload| payload.producer_id == Some(first_transport))
                .unwrap()
                .id;
            for transport in [first_transport, second_transport] {
                let payload = payloads
                    .iter()
                    .find(|payload| payload.producer_id == Some(transport))
                    .unwrap();
                assert_eq!(payload.team, Team::USA);
            }
            for frame in (drop_frame + 1)..=(drop_frame + 5) {
                world.set_current_frame(u64::from(frame));
                world.update_carpet_bomb_flights();
            }
            let victim = world.host_object(victim).unwrap();
            assert_eq!(
                victim.health.current, 4700.0,
                "one payload applies one 300 damage impact"
            );
            assert_eq!(victim.last_damage_source, Some(first_bomb));
        }
    }

    #[test]
    fn carpet_transport_destroyed_before_release_cannot_spawn_or_damage() {
        use crate::game_logic::special_power_strikes::CarpetBombFactionTier;
        use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

        let mut world = GameLogic::new();
        world.add_player(Player::new(1, Team::USA, "Owner", true));
        let mut caster_template = ThingTemplate::new("CarpetDeathCaster");
        caster_template
            .add_kind_of(KindOf::Structure)
            .set_health(5000.0);
        world
            .templates
            .insert("CarpetDeathCaster".into(), caster_template);
        let caster = world
            .create_object_for_player("CarpetDeathCaster", 1, Vec3::ZERO)
            .unwrap();
        let transport = world
            .spawn_carpet_bomb_flight(
                caster,
                Vec3::new(100.0, 0.0, 0.0),
                CarpetBombFactionTier::America,
            )
            .unwrap();
        let impact = world.carpet_bomb_flight_reg.pending_drops[0].target;
        let mut victim_template = ThingTemplate::new("CarpetDeathVictim");
        victim_template
            .add_kind_of(KindOf::Vehicle)
            .set_health(5000.0);
        world
            .templates
            .insert("CarpetDeathVictim".into(), victim_template);
        let victim = world
            .create_object("CarpetDeathVictim", Team::China, impact)
            .unwrap();
        world.destroy_object(transport).unwrap();
        world.process_destroy_list();
        world.set_current_frame(1000);
        world.update_carpet_bomb_flights();
        assert!(
            world
                .host_objects()
                .registered_values()
                .all(|object| !object.carpet_bomb_payload)
        );
        assert_eq!(world.host_object(victim).unwrap().health.current, 5000.0);
    }

    #[test]
    fn snapshot_round_trips_carpet_pending_drops() {
        let mut source = GameLogic::new();
        source.carpet_bomb_flight_reg.transports_spawned = 1;
        source.carpet_bomb_flight_reg.bombs_scheduled = 15;
        source.carpet_bomb_flight_reg.bombs_dropped = 4;
        source.carpet_bomb_flight_reg.impacts = 3;
        source.carpet_bomb_flight_reg.pending_drops = vec![
            PendingCarpetBombDrop {
                drop_frame: 80,
                target: Vec3::new(120.0, 0.0, 40.0),
                source_id: 7,
                faction: crate::game_logic::Team::USA,
                bomb_index: 4,
                transport_id: 11,
            },
            PendingCarpetBombDrop {
                drop_frame: 89,
                target: Vec3::new(145.0, 0.0, 40.0),
                source_id: 7,
                faction: crate::game_logic::Team::China,
                bomb_index: 5,
                transport_id: 11,
            },
        ];

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(CBPD_MAGIC)
                .is_some(),
            "the pending flight must be stored in the typed record"
        );

        let mut restored = GameLogic::new();
        // Stale queue must be replaced, not merged.
        restored
            .carpet_bomb_flight_reg
            .pending_drops
            .push(PendingCarpetBombDrop {
                drop_frame: 1,
                target: Vec3::ZERO,
                source_id: 0,
                faction: crate::game_logic::Team::GLA,
                bomb_index: 0,
                transport_id: 99,
            });
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let reg = &restored.carpet_bomb_flight_reg;
        assert_eq!(reg.transports_spawned, 1);
        assert_eq!(reg.bombs_scheduled, 15);
        assert_eq!(reg.bombs_dropped, 4);
        assert_eq!(reg.impacts, 3);
        assert_eq!(reg.pending_drops.len(), 2);
        assert_eq!(reg.pending_drops[0].drop_frame, 80);
        assert_eq!(reg.pending_drops[0].bomb_index, 4);
        assert_eq!(reg.pending_drops[0].faction, crate::game_logic::Team::USA);
        assert_eq!(reg.pending_drops[0].transport_id, 11);
        assert_eq!(reg.pending_drops[1].drop_frame, 89);
        assert_eq!(reg.pending_drops[1].faction, crate::game_logic::Team::China);
        assert_eq!(reg.pending_drops[1].transport_id, 11);
        assert!((reg.pending_drops[0].target.x - 120.0).abs() < 0.01);
    }

    #[test]
    fn unbound_pending_payload_is_rejected_on_restore() {
        let mut payload = sample_typed_payload();
        payload.pending_drops[0].transport_id = 0;
        let mut restored = GameLogic::new();
        assert!(apply(Some(payload), &mut restored).is_err());
    }

    #[test]
    fn factionless_version_one_delivery_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.carpet_bomb = Some(
            super::super::LifecycleRecordSnapshot::carpet_bomb_drops(1, sample_typed_payload()),
        );
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        assert!(decode(&records).is_err());
    }

    #[test]
    fn absent_record_clears_stale_pending_drops() {
        let mut logic = GameLogic::new();
        logic
            .carpet_bomb_flight_reg
            .pending_drops
            .push(PendingCarpetBombDrop {
                drop_frame: 10,
                target: Vec3::ZERO,
                source_id: 1,
                faction: crate::game_logic::Team::USA,
                bomb_index: 0,
                transport_id: 2,
            });
        apply(None, &mut logic).expect("apply");
        assert!(logic.carpet_bomb_flight_reg.pending_drops.is_empty());
    }

    fn sample_drop(bomb_index: u32) -> CarpetBombDropSnapshot {
        CarpetBombDropSnapshot {
            drop_frame: 80 + bomb_index,
            target_bits: [120.0f32.to_bits(), 0.0f32.to_bits(), 40.0f32.to_bits()],
            source_id: 7,
            faction: crate::game_logic::Team::USA,
            bomb_index,
            transport_id: 11,
        }
    }

    fn sample_typed_payload() -> CarpetBombRecordSnapshot {
        CarpetBombRecordSnapshot {
            transports_spawned: 1,
            bombs_scheduled: 15,
            bombs_dropped: 4,
            impacts: 3,
            pending_drops: vec![sample_drop(4), sample_drop(5)],
        }
    }

    #[test]
    fn typed_carpet_bomb_payload_preserves_target_bits() {
        let mut payload = sample_typed_payload();
        payload.pending_drops[0].target_bits[0] = (-0.0_f32).to_bits();
        let mut world = GameLogic::new();
        apply(Some(payload.clone()), &mut world).unwrap();
        let record = capture_record(&world).unwrap().unwrap();
        assert_eq!(
            record.payload,
            LifecycleRecordPayload::CarpetBombDrops(payload)
        );
    }

    #[test]
    fn malformed_typed_carpet_bomb_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source
            .carpet_bomb_flight_reg
            .pending_drops
            .push(PendingCarpetBombDrop {
                drop_frame: 80,
                target: Vec3::new(120.0, 0.0, 40.0),
                source_id: 7,
                faction: crate::game_logic::Team::USA,
                bomb_index: 4,
                transport_id: 11,
            });
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::CarpetBombDrops(payload) = &mut snapshot
            .lifecycle_records
            .carpet_bomb
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-81 CBPD payload must be typed state");
        };
        payload.pending_drops[0].target_bits[0] = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving
            .carpet_bomb_flight_reg
            .pending_drops
            .push(PendingCarpetBombDrop {
                drop_frame: 1,
                target: Vec3::ZERO,
                source_id: 2,
                faction: crate::game_logic::Team::GLA,
                bomb_index: 0,
                transport_id: 99,
            });
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid carpet-bomb target"),
            "{error}"
        );
        assert_eq!(receiving.carpet_bomb_flight_reg.pending_drops.len(), 1);
        assert_eq!(
            receiving.carpet_bomb_flight_reg.pending_drops[0].transport_id,
            99
        );
    }

    #[test]
    fn duplicate_typed_carpet_bomb_rows_are_rejected() {
        let mut payload = sample_typed_payload();
        payload.pending_drops.push(sample_drop(4));
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn carpet_bomb_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::CarpetBombDrops(sample_typed_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic CBPD payload on CPRJ must be rejected"),
            Err(error) => error,
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
