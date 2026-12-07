//! A-10 formation delivery and lighting continuation.
//! Each aircraft stores its own flight state on its object record.
use crate::game_logic::special_power_strikes::{
    HostSpecialPowerStrike, HostStrikePhase, HostSuperweaponKind,
};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::a10_delivery::{A10DeliveryContinuation, A10DeliveryId, A10DeliveryRegistry};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;

/// Saved A10 flight registry and lighting. Lighting floats retain their
/// exact IEEE binary32 bits through encoding and validation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct A10FlightSnapshot {
    pub(crate) delivery: A10DeliveryContinuation,
    pub(crate) lighting: crate::game_logic::lighting_rules::LightingContinuationBits,
}

pub(super) struct Decoded {
    pub registry: A10DeliveryRegistry,
    pub live_transport_bindings: BTreeSet<ObjectId>,
    pub live_strike_ids: HashSet<u32>,
    pub lighting: Option<crate::game_logic::lighting_rules::LightingContentRules>,
}

pub(super) fn capture(world: &GameLogic) -> SaveLoadResult<A10FlightSnapshot> {
    let registry = &world.a10_strike_flight_reg;
    if registry.deliveries.values().any(|row| !row.launch_complete) {
        return Err(corrupted(
            "cannot snapshot during A10 delivery launch callbacks",
        ));
    }
    let payload = A10FlightSnapshot {
        delivery: registry.capture_continuation(|actor| {
            world
                .objects
                .get(&actor)
                .map(|object| &object.visual_draw_identity_token)
        }),
        lighting: world.capture_lighting_continuation().to_exact_bits(),
    };
    validate(&payload)?;
    Ok(payload)
}

fn lighting_bits_are_finite(
    lighting: &crate::game_logic::lighting_rules::LightingContinuationBits,
) -> bool {
    lighting
        .terrain
        .iter()
        .chain(lighting.objects.iter())
        .flatten()
        .flatten()
        .chain(lighting.infantry_light_scale.iter())
        .chain(std::iter::once(&lighting.infantry_override))
        .all(|bits| f32::from_bits(*bits).is_finite())
}

fn validate_typed_payload(payload: &A10FlightSnapshot) -> SaveLoadResult<()> {
    if payload.lighting.time_of_day > 4 {
        return Err(corrupted("invalid typed A10 lighting time-of-day"));
    }
    if !lighting_bits_are_finite(&payload.lighting) {
        return Err(corrupted("non-finite typed A10 lighting continuation"));
    }
    let delivery = &payload.delivery;
    if delivery
        .live_transport_bindings
        .iter()
        .any(|id| !delivery.registry.transport_bindings.contains_key(id))
    {
        return Err(corrupted(
            "live A10 identity has no historical transport binding",
        ));
    }
    Ok(())
}

/// Validate the typed flight and lighting state before replacing receiving objects.
pub(super) fn decode_and_validate(
    snapshot: &super::WorldSnapshot,
    receiving_world: &GameLogic,
) -> SaveLoadResult<Decoded> {
    let objects = &snapshot.objects;
    let strikes = &snapshot.special_power_strikes.strikes;
    let active_saved: Vec<_> = strikes
        .iter()
        .filter(|strike| {
            strike.kind == HostSuperweaponKind::A10Strike
                && strike.phase == HostStrikePhase::Queued
                && strike.live_a10_delivery
        })
        .collect();
    let Some(payload) = snapshot.a10_flight.as_ref() else {
        if !active_saved.is_empty() || snapshot_has_a10_actor(objects) {
            return Err(corrupted(
                "saved A10 actor or live strike lacks its flight continuation",
            ));
        }
        return Ok(Decoded {
            registry: A10DeliveryRegistry::new(),
            live_transport_bindings: BTreeSet::new(),
            live_strike_ids: HashSet::new(),
            lighting: None,
        });
    };
    validate(payload)?;
    let lighting_continuation =
        crate::game_logic::lighting_rules::LightingContinuation::from_exact_bits(&payload.lighting);
    let lighting = receiving_world
        .validate_lighting_continuation(&lighting_continuation)
        .map_err(|error| corrupted(format!("invalid lighting continuation: {error}")))?;
    let A10DeliveryContinuation {
        registry,
        live_transport_bindings,
    } = &payload.delivery;
    validate_registry(registry, live_transport_bindings, objects, strikes)?;
    let live_strike_ids = registry
        .deliveries
        .iter()
        .filter_map(|(_, row)| {
            row.strike_id.filter(|strike_id| {
                !row.completed
                    && strikes.iter().any(|strike| {
                        strike.id == *strike_id
                            && strike.kind == HostSuperweaponKind::A10Strike
                            && strike.phase == HostStrikePhase::Queued
                    })
            })
        })
        .collect::<HashSet<_>>();
    for strike in active_saved {
        if !live_strike_ids.contains(&strike.id) {
            return Err(corrupted(format!(
                "queued live A10 strike {} has no validated delivery",
                strike.id
            )));
        }
    }
    Ok(Decoded {
        registry: payload.delivery.restore_registry(),
        live_transport_bindings: live_transport_bindings.clone(),
        live_strike_ids,
        lighting: Some(lighting),
    })
}

pub(super) fn validate(payload: &A10FlightSnapshot) -> SaveLoadResult<()> {
    validate_typed_payload(payload)?;
    // Fixed-int bincode stores the lighting bit fields at the same widths as their floats.
    let size = bincode::serde::encode_into_std_write(payload, &mut std::io::sink(), bincode::config::legacy())
        .map_err(|error| corrupted(format!("A10 payload size: {error}")))?;
    if size > MAX_PAYLOAD_BYTES {
        return Err(corrupted("A10 flight continuation exceeds size limit"));
    }
    Ok(())
}

fn validate_registry(
    registry: &A10DeliveryRegistry,
    live_transport_bindings: &BTreeSet<ObjectId>,
    objects: &BTreeMap<ObjectId, super::ObjectSnapshot>,
    strikes: &[HostSpecialPowerStrike],
) -> SaveLoadResult<()> {
    if registry.next_delivery_id == 0 {
        return Err(corrupted("A10 delivery allocator is zero"));
    }
    let max_id = registry.deliveries.keys().map(|id| id.0).max().unwrap_or(0);
    if registry.next_delivery_id <= max_id {
        return Err(corrupted("A10 delivery allocator behind saved IDs"));
    }
    let mut strike_owners = HashSet::new();
    for (id, object) in objects {
        let behaviors = &object.lifecycle.behaviors;
        let has_transport = behaviors.a10_strike_transport.is_some();
        let has_missile = behaviors.projectile_flight
            .as_ref()
            .is_some_and(|projectile| projectile.a10_strike_missile);
        if has_transport
            && !registry
                .transport_bindings
                .contains_key(id)
        {
            return Err(corrupted("saved A10 transport has no delivery binding"));
        }
        if has_missile
            && !registry
                .missile_bindings
                .contains_key(id)
        {
            return Err(corrupted("saved A10 missile has no delivery binding"));
        }
    }
    for actor in live_transport_bindings {
        if !objects.contains_key(actor) || !registry.transport_bindings.contains_key(actor) {
            return Err(corrupted(
                "live A10 actor identity is absent from saved object records",
            ));
        }
    }
    for (id, row) in &registry.deliveries {
        if id.0 == 0
            || !row.launch_complete
            || row.impacts > row.missiles_scheduled
            || row.active_missiles.len() as u32 + row.impacts > row.missiles_scheduled
            || row.missiles_scheduled > (row.transport_ids.len() as u32).saturating_mul(6)
            || row.payload_attempts_consumed
                > (row.transport_ids.len() as u32)
                    .saturating_mul(generals_sim::special_power_strikes::A10_VISIBLE_NUM_BONES)
            || row
                .active_transports
                .iter()
                .any(|actor| !row.transport_ids.contains(actor))
            || row
                .active_missiles
                .iter()
                .any(|actor| !registry.missile_bindings.contains_key(actor))
            || (row.completed
                && (!row.launch_complete
                    || !row.active_transports.is_empty()
                    || !row.active_missiles.is_empty()))
        {
            return Err(corrupted(
                "invalid A10 delivery counters or active actor sets",
            ));
        }
        if let Some(strike_id) = row.strike_id {
            if !strike_owners.insert(strike_id) {
                return Err(corrupted("two A10 deliveries claim one strike"));
            }
            let strike = strikes
                .iter()
                .find(|strike| strike.id == strike_id)
                .ok_or_else(|| corrupted("A10 delivery references missing strike"))?;
            if strike.kind != HostSuperweaponKind::A10Strike
                || strike.source_object != row.source_object
                || strike.a10_tier != row.tier
            {
                return Err(corrupted("A10 delivery/strike identity mismatch"));
            }
        }
        for transport in &row.transport_ids {
            if registry.transport_bindings.get(transport) != Some(id) {
                return Err(corrupted("A10 transport binding missing or mismatched"));
            }
            if let Some(object) = objects.get(transport) {
                let is_a10_transport = object.lifecycle.behaviors.a10_strike_transport.is_some();
                if !live_transport_bindings.contains(transport) {
                    if is_a10_transport {
                        return Err(corrupted(
                            "present A10 transport has a different saved actor lifetime",
                        ));
                    }
                    continue;
                }
                if object.producer_id != Some(row.source_object) {
                    return Err(corrupted(
                        "A10 transport producer does not match delivery source",
                    ));
                }
                let residual = object.lifecycle.behaviors.a10_strike_transport
                    .as_ref()
                    .ok_or_else(|| corrupted("A10 transport residual missing"))?;
                if !residual.move_to.is_finite()
                    || !residual.target.is_finite()
                    || !residual.launch.is_finite()
                    || !residual.delivery_distance.is_finite()
                    || !residual.pre_open_distance.is_finite()
                {
                    return Err(corrupted("invalid A10 delivery course"));
                }
                let active = row.active_transports.contains(transport);
                if !active
                    && !object.status.destroyed
                    && residual.missiles_remaining() > 0
                {
                    return Err(corrupted(
                        "A10 transport with remaining payload is absent from active set",
                    ));
                }
            }
        }
        for actor in &row.active_missiles {
            if registry.missile_bindings.get(actor) != Some(id) {
                return Err(corrupted("active A10 missile binding mismatch"));
            }
        }
    }
    for (actor, id) in &registry.transport_bindings {
        if !registry
            .deliveries
            .get(id)
            .is_some_and(|row| row.transport_ids.contains(actor))
        {
            return Err(corrupted("orphan A10 transport binding"));
        }
    }
    for (actor, id) in &registry.missile_bindings {
        if !registry.deliveries.contains_key(id) {
            return Err(corrupted("unknown A10 missile delivery binding"));
        }
        // Present historical missiles must still carry the projectile-flight flag.
        if let Some(object) = objects.get(actor) {
            let is_a10_missile = object.lifecycle.behaviors.projectile_flight
                .as_ref()
                .ok_or_else(|| corrupted("bound A10 missile residual missing"))?
                .a10_strike_missile;
            if !is_a10_missile {
                return Err(corrupted(
                    "A10 missile binding points at another projectile role",
                ));
            }
            let delivery = registry
                .deliveries
                .get(id)
                .ok_or_else(|| corrupted("unknown A10 missile delivery binding"))?;
            match object.producer_id {
                None if delivery.active_missiles.contains(actor) => {
                    return Err(corrupted("active A10 missile producer link missing"));
                }
                Some(producer) if registry.transport_bindings.get(&producer) != Some(id) => {
                    return Err(corrupted(
                        "A10 missile producer belongs to another delivery",
                    ));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn snapshot_has_a10_actor(objects: &BTreeMap<ObjectId, super::ObjectSnapshot>) -> bool {
    objects.values().any(|object| {
        let behaviors = &object.lifecycle.behaviors;
        behaviors.a10_strike_transport.is_some()
            || behaviors.projectile_flight
                .as_ref()
                .is_some_and(|projectile| projectile.a10_strike_missile)
    })
}

fn corrupted(message: impl Into<String>) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team};
    use crate::save_load::snapshot::SnapshotBuilder;

    pub(super) fn owned_a10_world() -> GameLogic {
        let text = format!(
            "Object FlightSource\nKindOf = STRUCTURE\nBody = ActiveBody Body\nMaxHealth = 5000\nInitialHealth = 5000\nEnd\nEnd\nObject {}\nKindOf = VEHICLE AIRCRAFT\nBody = ActiveBody Body\nMaxHealth = 600\nInitialHealth = 600\nEnd\nEnd\nObject {}\nKindOf = PROJECTILE\nBody = ActiveBody Body\nMaxHealth = 40\nInitialHealth = 40\nEnd\nEnd\n",
            crate::game_logic::special_power_strikes::A10_TRANSPORT,
            crate::game_logic::special_power_strikes::A10_PAYLOAD_TEMPLATE,
        );
        let mut world = GameLogic::new();
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "a10_snapshot.ini".into(),
                    text,
                )])
                .unwrap(),
            )
            .unwrap();
        let mut owner = Player::new(1, Team::USA, "Snapshot Owner", true);
        owner.alliance_team = 1;
        world.add_player(owner);
        world
    }

    pub(super) fn edit_flight_snapshot(
        snapshot: &mut super::super::WorldSnapshot,
        edit: impl FnOnce(&mut A10FlightSnapshot),
    ) {
        let typed = snapshot
            .a10_flight
            .as_mut()
            .expect("saved A10 flight state");
        edit(typed);
    }

    #[test]
    fn completed_delivery_and_lighting_round_trip_through_typed_snapshot() {
        let mut source = GameLogic::new();
        let id = source
            .a10_strike_flight_reg
            .begin_delivery(
                ObjectId(999),
                crate::game_logic::special_power_strikes::A10StrikeScienceTier::Level2,
                None,
            )
            .unwrap();
        source.a10_strike_flight_reg.finish_delivery_launch(id);
        source.a10_strike_flight_reg.complete_delivery_if_final(id);
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.a10_flight = Some(capture(&source).unwrap());
        let bytes = bincode_legacy::serialize(&snapshot).unwrap();
        let snapshot = bincode_legacy::deserialize(&bytes).unwrap();
        let decoded = decode_and_validate(
            &snapshot,
            &source,
        )
        .unwrap();
        assert_eq!(decoded.registry.deliveries.len(), 1);
        assert!(decoded.registry.delivery_is_completed(A10DeliveryId(1)));
        assert!(decoded.live_strike_ids.is_empty());
        assert!(decoded.lighting.is_some());
    }

    #[test]
    fn current_transport_without_historical_binding_is_rejected_before_install() {
        let mut receiver = owned_a10_world();
        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&receiver).unwrap();
        edit_flight_snapshot(&mut snapshot, |payload| {
            payload.delivery.live_transport_bindings.insert(ObjectId(44));
        });
        assert!(builder.restore_from_snapshot(&snapshot, &mut receiver).is_err());
        assert!(receiver.a10_strike_flight_reg.transport_bindings.is_empty());
        assert!(receiver.objects.registered_is_empty());
    }

    #[test]
    fn actual_queued_a10_world_roundtrips_delivery_identity_and_live_ownership() {
        use game_engine::common::ini::ini_game_data::TimeOfDay;
        let mut source = owned_a10_world();
        source.set_receiving_time_of_day(TimeOfDay::Night);
        let builder = SnapshotBuilder::new();
        let empty_snapshot = builder.create_world_snapshot(&source).unwrap();
        let empty_flight = empty_snapshot
            .a10_flight
            .as_ref()
            .expect("empty registry still has typed A10F lighting continuation");
        assert!(empty_flight.delivery.registry.deliveries.is_empty());
        assert_eq!(
            empty_flight.lighting,
            source.capture_lighting_continuation().to_exact_bits()
        );
        assert_eq!(
            empty_flight.lighting.time_of_day,
            TimeOfDay::Night as u8
        );
        let empty_encoded = bincode_legacy::serialize(&empty_snapshot).unwrap();
        let empty_decoded = super::super::decode_bincode_world_snapshot(&empty_encoded).unwrap();
        assert_eq!(
            bincode_legacy::serialize(&empty_decoded.a10_flight).unwrap(),
            bincode_legacy::serialize(&empty_snapshot.a10_flight).unwrap(),
            "exact-bit lighting and semantic rows must survive typed archive encoding"
        );

        let source_id = source
            .create_object_for_player("FlightSource", 1, glam::Vec3::ZERO)
            .expect("admitted command source");
        let strike_id = source
            .queue_special_power_strike(
                &crate::command_system::SpecialPowerType::Airstrike,
                source_id,
                glam::Vec3::new(400.0, 0.0, 500.0),
            )
            .expect("queued A10 strike");
        let delivery_id = source
            .a10_strike_flight_reg
            .deliveries
            .iter()
            .find_map(|(id, row)| (row.strike_id == Some(strike_id)).then_some(*id))
            .expect("queued strike has actual delivery");
        let transport_ids = source
            .a10_strike_flight_reg
            .delivery_transport_ids(delivery_id);
        assert!(!transport_ids.is_empty(), "queue must birth its transport");

        let snapshot = builder.create_world_snapshot(&source).unwrap();
        assert!(
            snapshot
                .a10_flight
                .as_ref()
                .is_some_and(|flight| {
                    !flight.delivery.registry.deliveries.is_empty()
                }),
            "typed A10F continuation must be captured"
        );
        let encoded = bincode_legacy::serialize(&snapshot).unwrap();
        let decoded = super::super::decode_bincode_world_snapshot(&encoded).unwrap();
        let mut restored = owned_a10_world();
        builder
            .restore_from_snapshot(&decoded, &mut restored)
            .unwrap();

        assert_eq!(
            restored
                .a10_strike_flight_reg
                .delivery_strike_id(delivery_id),
            Some(strike_id)
        );
        assert_eq!(
            restored
                .a10_strike_flight_reg
                .delivery_transport_ids(delivery_id),
            transport_ids
        );
        assert!(
            restored
                .special_power_strikes
                .get(strike_id)
                .expect("restored queued strike")
                .live_a10_delivery
        );
        for transport_id in transport_ids {
            assert_eq!(
                restored
                    .a10_strike_flight_reg
                    .delivery_for_transport(transport_id),
                Some(delivery_id)
            );
            assert!(
                restored.objects[&transport_id]
                    .a10_strike_transport
                    .is_some()
            );
        }
    }

    #[test]
    fn active_a10_without_capsule_is_rejected_before_receiver_mutation() {
        let mut receiver = owned_a10_world();
        let source_id = receiver
            .create_object_for_player("FlightSource", 1, glam::Vec3::ZERO)
            .unwrap();
        let strike_id = receiver
            .queue_special_power_strike(
                &crate::command_system::SpecialPowerType::Airstrike,
                source_id,
                glam::Vec3::new(400.0, 0.0, 500.0),
            )
            .unwrap();
        let before_ids: Vec<_> = receiver.objects.registered_keys().copied().collect();
        let before_delivery_count = receiver.a10_strike_flight_reg.deliveries.len();
        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&receiver).unwrap();

        snapshot.a10_flight = None;

        assert!(
            builder
                .restore_from_snapshot(&snapshot, &mut receiver)
                .is_err()
        );
        assert_eq!(
            receiver
                .objects
                .registered_keys()
                .copied()
                .collect::<Vec<_>>(),
            before_ids
        );
        assert_eq!(
            receiver.a10_strike_flight_reg.deliveries.len(),
            before_delivery_count
        );
        assert!(
            receiver
                .special_power_strikes
                .get(strike_id)
                .expect("original strike remains")
                .live_a10_delivery
        );
    }

    #[test]
    fn malformed_a10_counter_and_strike_claim_reject_before_receiver_mutation() {
        let mut source = owned_a10_world();
        let source_id = source
            .create_object_for_player("FlightSource", 1, glam::Vec3::ZERO)
            .unwrap();
        source
            .queue_special_power_strike(
                &crate::command_system::SpecialPowerType::Airstrike,
                source_id,
                glam::Vec3::new(400.0, 0.0, 500.0),
            )
            .unwrap();
        let builder = SnapshotBuilder::new();
        for corruption in 0..3 {
            let mut snapshot = builder.create_world_snapshot(&source).unwrap();
            edit_flight_snapshot(&mut snapshot, |payload| {
                if corruption == 1 {
                    payload.delivery.registry.deliveries.values_mut().next().unwrap().strike_id = Some(u32::MAX);
                } else if corruption == 2 {
                    payload.delivery.registry.deliveries.values_mut().next().unwrap().transport_ids.clear();
                } else {
                    payload.delivery.registry.next_delivery_id = 0;
                }
            });
            let mut receiver = owned_a10_world();
            assert!(
                builder
                    .restore_from_snapshot(&snapshot, &mut receiver)
                    .is_err()
            );
            assert!(receiver.objects.registered_is_empty());
            assert!(receiver.a10_strike_flight_reg.deliveries.is_empty());
            assert_eq!(receiver.special_power_strikes.strike_count(), 0);
        }
    }
}

#[cfg(test)]
#[path = "a10_flight_persist_tests.rs"]
mod followup_tests;
