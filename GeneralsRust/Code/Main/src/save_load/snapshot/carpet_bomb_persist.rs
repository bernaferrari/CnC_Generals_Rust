//! Persist live CarpetBomb transport deliveries (C++ DeliveringState).
//!
//! C++ `DeliveringState::xfer` (`DeliverPayloadAIUpdate.cpp:630-638`) writes
//! `m_dropDelayLeft` / `m_didOpen` so remaining payloads keep exiting after
//! load. The host payload objects themselves are ordinary contained Objects
//! and round-trip through the object snapshot; what must persist here is the
//! per-transport delivery state machine (approach/delivering phase, release
//! cursor, contained payload object ids in release order).

use crate::game_logic::host_carpet_bomb_flight::{
    CarpetBombDeliveryPhase, CarpetBombTransportDelivery, HostCarpetBombFlightRegistry,
};
use crate::game_logic::special_power_strikes::CarpetBombFactionTier;
use crate::game_logic::{GameLogic, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Typed CarpetBomb continuation. Positional bincode framing is not typed
/// state; target positions retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CarpetBombRecordSnapshot {
    pub transports_spawned: u32,
    pub bombs_scheduled: u32,
    pub bombs_dropped: u32,
    pub impacts: u32,
    #[serde(default)]
    pub impact_counted: Vec<u32>,
    pub deliveries: Vec<CarpetBombDeliverySnapshot>,
}

/// One typed per-transport delivery row. Object ids remain the owner's raw
/// ObjectId words because the legacy rows use u32.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CarpetBombDeliverySnapshot {
    pub transport_id: u32,
    pub source_id: u32,
    pub faction: Team,
    pub target_bits: [u32; 3],
    pub tier: CarpetBombFactionTier,
    pub payload_ids: Vec<u32>,
    pub next_payload: u32,
    pub phase: CarpetBombDeliveryPhaseSnapshot,
}

/// Typed mirror of the delivery state machine phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarpetBombDeliveryPhaseSnapshot {
    Approach,
    Delivering { frames_left: u32 },
    Done,
}

impl CarpetBombDeliverySnapshot {
    fn target(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.target_bits[0]),
            f32::from_bits(self.target_bits[1]),
            f32::from_bits(self.target_bits[2]),
        )
    }
}

fn phase_to_snapshot(phase: CarpetBombDeliveryPhase) -> CarpetBombDeliveryPhaseSnapshot {
    match phase {
        CarpetBombDeliveryPhase::Approach => CarpetBombDeliveryPhaseSnapshot::Approach,
        CarpetBombDeliveryPhase::Delivering { frames_left } => {
            CarpetBombDeliveryPhaseSnapshot::Delivering { frames_left }
        }
        CarpetBombDeliveryPhase::Done => CarpetBombDeliveryPhaseSnapshot::Done,
    }
}

fn phase_from_snapshot(phase: CarpetBombDeliveryPhaseSnapshot) -> CarpetBombDeliveryPhase {
    match phase {
        CarpetBombDeliveryPhaseSnapshot::Approach => CarpetBombDeliveryPhase::Approach,
        CarpetBombDeliveryPhaseSnapshot::Delivering { frames_left } => {
            CarpetBombDeliveryPhase::Delivering { frames_left }
        }
        CarpetBombDeliveryPhaseSnapshot::Done => CarpetBombDeliveryPhase::Done,
    }
}

pub(super) fn capture_record(
    world: &GameLogic,
) -> SaveLoadResult<Option<CarpetBombRecordSnapshot>> {
    let registry = &world.carpet_bomb_flight_reg;
    if registry.deliveries.is_empty()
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
        impact_counted: registry.impact_counted.clone(),
        deliveries: registry
            .deliveries
            .iter()
            .map(|delivery| CarpetBombDeliverySnapshot {
                transport_id: delivery.transport_id,
                source_id: delivery.source_id,
                faction: delivery.faction,
                target_bits: delivery.target.to_array().map(f32::to_bits),
                tier: delivery.tier,
                payload_ids: delivery.payload_ids.clone(),
                next_payload: delivery.next_payload,
                phase: phase_to_snapshot(delivery.phase),
            })
            .collect(),
    };
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
}

pub(super) fn prepare(
    payload: Option<&CarpetBombRecordSnapshot>,
    strikes: &[crate::game_logic::special_power_strikes::HostSpecialPowerStrike],
) -> SaveLoadResult<Option<CarpetBombRecordSnapshot>> {
    if let Some(row) = payload {
        validate_typed_payload(row)?;
    }
    if strikes.iter().any(|strike| {
        strike.live_carpet_delivery
            && strike.phase == crate::game_logic::special_power_strikes::HostStrikePhase::Queued
    }) && payload.is_none()
    {
        return Err(SaveLoadError::Corrupted(
            "live carpet delivery has no pending-flight continuation".into(),
        ));
    }
    Ok(payload.cloned())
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
        impact_counted: payload.impact_counted,
        deliveries: payload
            .deliveries
            .into_iter()
            .map(|delivery| CarpetBombTransportDelivery {
                transport_id: delivery.transport_id,
                source_id: delivery.source_id,
                faction: delivery.faction,
                target: delivery.target(),
                tier: delivery.tier,
                payload_ids: delivery.payload_ids,
                next_payload: delivery.next_payload,
                phase: phase_from_snapshot(delivery.phase),
            })
            .collect(),
    };
    Ok(())
}

/// Validate typed rows before any receiving world is mutated. A transport id
/// is the continuation identity of one delivery; unreleased payloads must
/// reference their pre-created contained objects.
pub(super) fn validate_typed_payload(payload: &CarpetBombRecordSnapshot) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(payload.deliveries.len());
    for delivery in &payload.deliveries {
        if delivery.transport_id == 0 {
            return Err(corrupted(
                "carpet delivery has an unbound transport; ownership cannot be restored",
            ));
        }
        if !delivery.target().is_finite() {
            return Err(corrupted("invalid carpet-bomb target"));
        }
        if !seen.insert(delivery.transport_id) {
            return Err(corrupted("duplicate carpet-bomb delivery row"));
        }
        if delivery.next_payload as usize > delivery.payload_ids.len() {
            return Err(corrupted("carpet-bomb release cursor beyond payload list"));
        }
        for index in delivery.next_payload as usize..delivery.payload_ids.len() {
            if delivery.payload_ids[index] == 0 {
                return Err(corrupted(
                    "carpet delivery has an unbound payload; transport ownership cannot be restored",
                ));
            }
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

    fn sample_delivery() -> CarpetBombDeliverySnapshot {
        CarpetBombDeliverySnapshot {
            transport_id: 11,
            source_id: 7,
            faction: Team::USA,
            target_bits: [120.0f32.to_bits(), 0.0f32.to_bits(), 40.0f32.to_bits()],
            tier: CarpetBombFactionTier::America,
            payload_ids: vec![101, 102, 103],
            next_payload: 1,
            phase: CarpetBombDeliveryPhaseSnapshot::Delivering { frames_left: 4 },
        }
    }

    fn sample_typed_payload() -> CarpetBombRecordSnapshot {
        CarpetBombRecordSnapshot {
            transports_spawned: 1,
            bombs_scheduled: 15,
            bombs_dropped: 4,
            impacts: 3,
            impact_counted: vec![101],
            deliveries: vec![sample_delivery()],
        }
    }

    #[test]
    fn snapshot_round_trips_carpet_deliveries() {
        let mut source = GameLogic::new();
        source.carpet_bomb_flight_reg.transports_spawned = 1;
        source.carpet_bomb_flight_reg.bombs_scheduled = 15;
        source.carpet_bomb_flight_reg.bombs_dropped = 4;
        source.carpet_bomb_flight_reg.impacts = 3;
        source.carpet_bomb_flight_reg.impact_counted = vec![101];
        source.carpet_bomb_flight_reg.deliveries = vec![CarpetBombTransportDelivery {
            transport_id: 11,
            source_id: 7,
            faction: Team::USA,
            target: Vec3::new(120.0, 0.0, 40.0),
            tier: CarpetBombFactionTier::America,
            payload_ids: vec![101, 102, 103],
            next_payload: 1,
            phase: CarpetBombDeliveryPhase::Delivering { frames_left: 4 },
        }];

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.carpet_bomb.is_some(),
            "the pending flight must be stored in the typed record"
        );

        let mut restored = GameLogic::new();
        restored.carpet_bomb_flight_reg.deliveries.push(
            CarpetBombTransportDelivery::new(
                99,
                0,
                Team::GLA,
                Vec3::ZERO,
                CarpetBombFactionTier::America,
                vec![5],
            ),
        );
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let reg = &restored.carpet_bomb_flight_reg;
        assert_eq!(reg.transports_spawned, 1);
        assert_eq!(reg.bombs_scheduled, 15);
        assert_eq!(reg.bombs_dropped, 4);
        assert_eq!(reg.impacts, 3);
        assert_eq!(reg.impact_counted, vec![101]);
        assert_eq!(reg.deliveries.len(), 1);
        assert_eq!(reg.deliveries[0].transport_id, 11);
        assert_eq!(reg.deliveries[0].next_payload, 1);
        assert_eq!(reg.deliveries[0].payload_ids, vec![101, 102, 103]);
        assert_eq!(
            reg.deliveries[0].phase,
            CarpetBombDeliveryPhase::Delivering { frames_left: 4 }
        );
        assert!((reg.deliveries[0].target.x - 120.0).abs() < 0.01);
    }

    #[test]
    fn unbound_transport_is_rejected_on_restore() {
        let mut payload = sample_typed_payload();
        payload.deliveries[0].transport_id = 0;
        let mut restored = GameLogic::new();
        assert!(apply(Some(payload), &mut restored).is_err());
    }

    #[test]
    fn unbound_unreleased_payload_is_rejected_on_restore() {
        let mut payload = sample_typed_payload();
        payload.deliveries[0].payload_ids[1] = 0;
        let mut restored = GameLogic::new();
        assert!(apply(Some(payload), &mut restored).is_err());
    }

    #[test]
    fn absent_record_clears_stale_deliveries() {
        let mut logic = GameLogic::new();
        logic.carpet_bomb_flight_reg.deliveries.push(
            CarpetBombTransportDelivery::new(
                2,
                1,
                Team::USA,
                Vec3::ZERO,
                CarpetBombFactionTier::America,
                vec![10],
            ),
        );
        apply(None, &mut logic).expect("apply");
        assert!(logic.carpet_bomb_flight_reg.deliveries.is_empty());
    }

    #[test]
    fn typed_carpet_bomb_payload_preserves_target_bits() {
        let mut payload = sample_typed_payload();
        payload.deliveries[0].target_bits[0] = (-0.0_f32).to_bits();
        let mut world = GameLogic::new();
        apply(Some(payload.clone()), &mut world).unwrap();
        let record = capture_record(&world).unwrap().unwrap();
        assert_eq!(record, payload);
    }

    #[test]
    fn malformed_typed_carpet_bomb_rejects_before_receiver_mutation() {
        let mut payload = sample_typed_payload();
        payload.deliveries[0].target_bits[0] = f32::NAN.to_bits();
        let mut receiving = GameLogic::new();
        let error = apply(Some(payload), &mut receiving).unwrap_err();
        assert!(
            error.to_string().contains("invalid carpet-bomb target"),
            "{error}"
        );
        assert!(receiving.carpet_bomb_flight_reg.deliveries.is_empty());
    }

    #[test]
    fn duplicate_typed_carpet_bomb_rows_are_rejected() {
        let mut payload = sample_typed_payload();
        payload.deliveries.push(sample_delivery());
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    fn admit_carpet_bomb_weapons(world: &mut GameLogic) {
        const INI: &str = "\
Weapon CarpetBombWeapon
  PrimaryDamage = 300.0
  PrimaryDamageRadius = 50.0
  DamageType = EXPLOSION
  DeathType = EXPLODED
  DamageDealtAtSelfPosition = Yes
  RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
  ProjectileObject = NONE
  WeaponSpeed = 999999
End
Weapon ChinaCarpetBombWeapon
  PrimaryDamage = 300.0
  PrimaryDamageRadius = 75.0
  DamageType = EXPLOSION
  DeathType = EXPLODED
  DamageDealtAtSelfPosition = Yes
  RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
  ProjectileObject = NONE
  WeaponSpeed = 999999
End
";
        let catalog = generals_sim::weapon::WeaponCatalog::from_ini_sources([(
            INI,
            generals_sim::weapon::WeaponDefinitionLoadType::Normal,
        )])
        .expect("carpet bomb weapon catalog");
        world.weapon_definition_base = Some(catalog.clone());
        world.weapon_definitions = Some(catalog);
    }

    fn step_carpet_world(world: &mut GameLogic, frame: u64) {
        world.set_current_frame(frame);
        world.update_carpet_bomb_flights().unwrap();
        let payloads: Vec<_> = world
            .host_objects()
            .registered_values()
            .filter(|object| object.carpet_bomb_payload && object.is_alive())
            .map(|object| object.id)
            .collect();
        for id in payloads {
            world.tick_native_lifecycle(id).unwrap();
        }
        world.fire_temporary_weapons_for_pending_deaths().unwrap();
        world.process_destroy_list();
    }

    #[test]
    fn carpet_transport_destroyed_before_release_destroys_contained_payloads_and_deals_no_damage() {
        use crate::game_logic::{KindOf, Player, ThingTemplate};

        let mut world = GameLogic::new();
        admit_carpet_bomb_weapons(&mut world);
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
        let target = Vec3::new(100.0, 0.0, 0.0);
        let transport = world
            .spawn_carpet_bomb_flight(caster, target, CarpetBombFactionTier::America)
            .unwrap();
        let mut victim_template = ThingTemplate::new("CarpetDeathVictim");
        victim_template
            .add_kind_of(KindOf::Vehicle)
            .set_health(5000.0);
        victim_template.armor = 0.0;
        world
            .templates
            .insert("CarpetDeathVictim".into(), victim_template);
        let victim = world
            .create_object("CarpetDeathVictim", Team::China, target)
            .unwrap();
        world.destroy_object(transport).unwrap();
        world.process_destroy_list();
        for frame in 1..=60 {
            step_carpet_world(&mut world, frame);
        }
        assert!(
            world
                .host_objects()
                .registered_values()
                .all(|object| !object.carpet_bomb_payload),
            "destroyed transport must destroy all still-contained payloads"
        );
        assert_eq!(world.carpet_bomb_flight_reg.bombs_dropped, 0);
        assert_eq!(world.host_object(victim).unwrap().health.current, 5000.0);
    }

    #[test]
    fn carpet_payload_release_consumes_logic_rng_and_china_uses_wider_warhead() {
        use crate::game_logic::special_power_strikes::{
            CARPET_BOMB_DROP_VARIANCE_X, CARPET_BOMB_DROP_VARIANCE_Y,
        };
        use crate::game_logic::{KindOf, Player, ThingTemplate};

        let mut world = GameLogic::new();
        admit_carpet_bomb_weapons(&mut world);
        world.add_player(Player::new(1, Team::China, "ChinaOwner", true));
        let mut caster_template = ThingTemplate::new("ChinaCarpetCaster");
        caster_template
            .add_kind_of(KindOf::Structure)
            .set_health(5000.0);
        world
            .templates
            .insert("ChinaCarpetCaster".into(), caster_template);
        let caster = world
            .create_object_for_player("ChinaCarpetCaster", 1, Vec3::ZERO)
            .unwrap();
        let target = Vec3::new(100.0, 0.0, 0.0);
        world.logic_random.seed_random(0x5A17_BEEF);
        let _transport = world
            .spawn_carpet_bomb_flight(caster, target, CarpetBombFactionTier::China)
            .unwrap();

        let expected = game_engine::common::random_value::SessionRandom::from_state(
            world.logic_random.snapshot(),
        );
        for _ in 0..CarpetBombFactionTier::China.bomb_count() {
            let _ = expected.next_real(-CARPET_BOMB_DROP_VARIANCE_X, CARPET_BOMB_DROP_VARIANCE_X);
            let _ = expected.next_real(-CARPET_BOMB_DROP_VARIANCE_Y, CARPET_BOMB_DROP_VARIANCE_Y);
        }

        // Verify the pre-created China payload arms ChinaCarpetBombWeapon (radius 75).
        let payload_id = crate::game_logic::ObjectId(
            world.carpet_bomb_flight_reg.deliveries[0].payload_ids[0],
        );
        assert_eq!(
            world.host_object(payload_id).unwrap().template_name,
            "ChinaCarpetBomb"
        );
        assert_eq!(
            world.templates["ChinaCarpetBomb"]
                .fire_weapon_when_dead_behaviors[0]
                .death_weapon
                .as_deref(),
            Some("ChinaCarpetBombWeapon")
        );

        for frame in 1..=250 {
            step_carpet_world(&mut world, frame);
            if world.carpet_bomb_flight_reg.impacts >= CarpetBombFactionTier::China.bomb_count() {
                break;
            }
        }
        assert_eq!(
            world.carpet_bomb_flight_reg.bombs_dropped,
            CarpetBombFactionTier::China.bomb_count()
        );
        assert_eq!(
            world.carpet_bomb_flight_reg.impacts,
            CarpetBombFactionTier::China.bomb_count()
        );
        assert_eq!(
            world.logic_random.seed_words(),
            expected.seed_words(),
            "each released bomb must consume exactly two logic-RNG draws (X and Y variance)"
        );
    }

    #[test]
    fn mid_delivery_save_load_does_not_double_count_already_detonated_payloads() {
        use crate::game_logic::{KindOf, Player, ThingTemplate};

        let mut source = GameLogic::new();
        admit_carpet_bomb_weapons(&mut source);
        source.add_player(Player::new(1, Team::USA, "Owner", true));
        let mut caster_template = ThingTemplate::new("CarpetMidSaveCaster");
        caster_template
            .add_kind_of(KindOf::Structure)
            .set_health(5000.0);
        source
            .templates
            .insert("CarpetMidSaveCaster".into(), caster_template);
        let caster = source
            .create_object_for_player("CarpetMidSaveCaster", 1, Vec3::ZERO)
            .unwrap();
        source
            .spawn_carpet_bomb_flight(
                caster,
                Vec3::new(100.0, 0.0, 0.0),
                CarpetBombFactionTier::America,
            )
            .unwrap();

        let mut frame = 0u64;
        while source.carpet_bomb_flight_reg.impacts < 2 && frame < 150 {
            frame += 1;
            step_carpet_world(&mut source, frame);
        }
        assert_eq!(source.carpet_bomb_flight_reg.impacts, 2);

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let mut restored = GameLogic::new();
        admit_carpet_bomb_weapons(&mut restored);
        restored.add_player(Player::new(1, Team::USA, "Owner", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();

        for step in (frame + 1)..=(frame + 260) {
            step_carpet_world(&mut source, step);
            step_carpet_world(&mut restored, step);
            assert_eq!(
                source.carpet_bomb_flight_reg.impacts,
                restored.carpet_bomb_flight_reg.impacts,
                "mid-delivery restore diverged at frame {step}"
            );
        }
        assert_eq!(
            restored.carpet_bomb_flight_reg.impacts,
            CarpetBombFactionTier::America.bomb_count()
        );
    }
}
