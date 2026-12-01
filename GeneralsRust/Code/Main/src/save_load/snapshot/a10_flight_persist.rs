//! Versioned Main-owned A10 delivery registry continuation.
//! Actor and projectile bincode layouts remain unchanged; durable ObjectId
//! bindings are stored only in this lifecycle-tail capsule.
use crate::game_logic::host_a10_strike_flight::{
    A10DeliveryId, HostA10StrikeDelivery, HostA10StrikeFlightRegistry,
};
use crate::game_logic::special_power_strikes::{
    HostSpecialPowerStrike, HostStrikePhase, HostSuperweaponKind,
};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const MAGIC: &[u8; 4] = b"A10F";
const VERSION: u32 = 2;
const MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;

/// Schema-116 semantic A10F payload. The registry rows are explicit save
/// state rather than an opaque bincode capsule; lighting floats are exact
/// IEEE binary32 bits until validation converts them back to the runtime
/// continuation shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct A10FlightPayloadSnapshot {
    pub(crate) registry: A10FlightRegistrySnapshot,
    pub(crate) lighting: crate::game_logic::lighting_rules::LightingContinuationBitsV1,
}

#[derive(Serialize, Deserialize)]
struct Payload {
    registry: A10FlightRegistrySnapshot,
    lighting: crate::game_logic::lighting_rules::LightingContinuationV1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct A10FlightRegistrySnapshot {
    pub(crate) transports_spawned: u32,
    pub(crate) missiles_scheduled: u32,
    pub(crate) missiles_dropped: u32,
    pub(crate) impacts: u32,
    pub(crate) next_delivery_id: u32,
    pub(crate) deliveries: Vec<(A10DeliveryId, A10FlightDeliverySnapshot)>,
    pub(crate) transport_bindings: Vec<(ObjectId, A10DeliveryId)>,
    pub(crate) live_transport_bindings: Vec<ObjectId>,
    pub(crate) missile_bindings: Vec<(ObjectId, A10DeliveryId)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct A10FlightDeliverySnapshot {
    pub(crate) source_object: ObjectId,
    pub(crate) strike_id: Option<u32>,
    pub(crate) tier: crate::game_logic::special_power_strikes::A10StrikeScienceTier,
    pub(crate) transport_ids: Vec<ObjectId>,
    pub(crate) active_transports: Vec<ObjectId>,
    pub(crate) active_missiles: Vec<ObjectId>,
    pub(crate) payload_attempts_consumed: u32,
    pub(crate) missiles_scheduled: u32,
    pub(crate) impacts: u32,
    pub(crate) launch_complete: bool,
    pub(crate) completed: bool,
}

impl A10FlightRegistrySnapshot {
    fn from_registry(registry: &HostA10StrikeFlightRegistry, world: &GameLogic) -> Self {
        Self {
            transports_spawned: registry.transports_spawned,
            missiles_scheduled: registry.missiles_scheduled,
            missiles_dropped: registry.missiles_dropped,
            impacts: registry.impacts,
            next_delivery_id: registry.next_delivery_id,
            deliveries: registry
                .deliveries
                .iter()
                .map(|(id, row)| {
                    (
                        *id,
                        A10FlightDeliverySnapshot {
                            source_object: row.source_object,
                            strike_id: row.strike_id,
                            tier: row.tier,
                            transport_ids: row.transport_ids.iter().copied().collect(),
                            active_transports: row.active_transports.iter().copied().collect(),
                            active_missiles: row.active_missiles.iter().copied().collect(),
                            payload_attempts_consumed: row.payload_attempts_consumed,
                            missiles_scheduled: row.missiles_scheduled,
                            impacts: row.impacts,
                            launch_complete: row.launch_complete,
                            completed: row.completed,
                        },
                    )
                })
                .collect(),
            transport_bindings: registry
                .transport_bindings
                .iter()
                .map(|(id, delivery)| (*id, *delivery))
                .collect(),
            live_transport_bindings: registry
                .transport_bindings
                .keys()
                .filter_map(|id| {
                    let actor = world.objects.get(id)?;
                    registry
                        .transport_lifetime_matches_current_actor(
                            *id,
                            &actor.visual_draw_identity_token,
                        )
                        .then_some(*id)
                })
                .collect(),
            missile_bindings: registry
                .missile_bindings
                .iter()
                .map(|(id, delivery)| (*id, *delivery))
                .collect(),
        }
    }
}

impl A10FlightRegistrySnapshot {
    fn into_registry(
        self,
    ) -> SaveLoadResult<(
        HostA10StrikeFlightRegistry,
        std::collections::BTreeSet<ObjectId>,
    )> {
        let mut deliveries = std::collections::BTreeMap::new();
        for (id, row) in self.deliveries {
            let transport_ids =
                unique_set(row.transport_ids, "duplicate transport ID in delivery")?;
            let active_transports =
                unique_set(row.active_transports, "duplicate active transport ID")?;
            let active_missiles = unique_set(row.active_missiles, "duplicate active missile ID")?;
            if deliveries
                .insert(
                    id,
                    HostA10StrikeDelivery {
                        source_object: row.source_object,
                        strike_id: row.strike_id,
                        tier: row.tier,
                        transport_ids,
                        active_transports,
                        active_missiles,
                        payload_attempts_consumed: row.payload_attempts_consumed,
                        missiles_scheduled: row.missiles_scheduled,
                        impacts: row.impacts,
                        launch_complete: row.launch_complete,
                        completed: row.completed,
                    },
                )
                .is_some()
            {
                return Err(corrupted("duplicate A10 delivery ID"));
            }
        }
        let transport_bindings =
            unique_map(self.transport_bindings, "duplicate A10 transport binding")?;
        let live_transport_bindings = unique_set(
            self.live_transport_bindings,
            "duplicate live A10 transport identity",
        )?;
        if live_transport_bindings
            .iter()
            .any(|id| !transport_bindings.contains_key(id))
        {
            return Err(corrupted(
                "live A10 identity has no historical transport binding",
            ));
        }
        let missile_bindings = unique_map(self.missile_bindings, "duplicate A10 missile binding")?;
        let registry = HostA10StrikeFlightRegistry {
            transports_spawned: self.transports_spawned,
            missiles_scheduled: self.missiles_scheduled,
            missiles_dropped: self.missiles_dropped,
            impacts: self.impacts,
            next_delivery_id: self.next_delivery_id,
            deliveries,
            transport_bindings,
            missile_bindings,
            transport_lifetimes: std::collections::BTreeMap::new(),
        };
        Ok((registry, live_transport_bindings))
    }
}

fn unique_set(
    values: Vec<ObjectId>,
    message: &str,
) -> SaveLoadResult<std::collections::BTreeSet<ObjectId>> {
    let mut set = std::collections::BTreeSet::new();
    for value in values {
        if !set.insert(value) {
            return Err(corrupted(message));
        }
    }
    Ok(set)
}
fn unique_map<K: Ord, V>(
    values: Vec<(K, V)>,
    message: &str,
) -> SaveLoadResult<std::collections::BTreeMap<K, V>> {
    let mut map = std::collections::BTreeMap::new();
    for (key, value) in values {
        if map.insert(key, value).is_some() {
            return Err(corrupted(message));
        }
    }
    Ok(map)
}

pub(super) struct Decoded {
    pub registry: HostA10StrikeFlightRegistry,
    pub live_transport_bindings: std::collections::BTreeSet<ObjectId>,
    pub live_strike_ids: HashSet<u32>,
    pub lighting: Option<crate::game_logic::lighting_rules::LightingContentRules>,
}

pub(super) fn capture_footer(world: &GameLogic) -> SaveLoadResult<super::A10FlightFooterSnapshot> {
    let registry = &world.a10_strike_flight_reg;
    if registry.deliveries.values().any(|row| !row.launch_complete) {
        return Err(corrupted(
            "cannot snapshot during A10 delivery launch callbacks",
        ));
    }
    let payload = A10FlightPayloadSnapshot {
        registry: A10FlightRegistrySnapshot::from_registry(registry, world),
        lighting: world.capture_lighting_continuation().to_exact_bits(),
    };
    validate_typed_capsule(VERSION, &payload)?;
    Ok(super::A10FlightFooterSnapshot { frame_version: VERSION, payload })
}

#[cfg(test)]
pub(super) fn append_to_lifecycle_tail(
    bytes: &mut Vec<u8>,
    world: &GameLogic,
) -> SaveLoadResult<()> {
    let payload = encode_legacy_payload(&capture_footer(world)?.payload)?;
    let len = u32::try_from(payload.len()).map_err(|_| corrupted("A10 registry too large"))?;
    bytes.extend_from_slice(&payload);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&len.to_le_bytes());
    bytes.extend_from_slice(MAGIC);
    Ok(())
}

fn typed_payload_from_legacy(payload: Payload) -> A10FlightPayloadSnapshot {
    A10FlightPayloadSnapshot {
        registry: payload.registry,
        lighting: payload.lighting.to_exact_bits(),
    }
}

fn legacy_payload_from_typed(payload: &A10FlightPayloadSnapshot) -> Payload {
    Payload {
        registry: payload.registry.clone(),
        lighting: crate::game_logic::lighting_rules::LightingContinuationV1::from_exact_bits(
            &payload.lighting,
        ),
    }
}

fn lighting_bits_are_finite(
    lighting: &crate::game_logic::lighting_rules::LightingContinuationBitsV1,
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

fn validate_typed_payload(payload: &A10FlightPayloadSnapshot) -> SaveLoadResult<()> {
    if payload.lighting.version != 1 {
        return Err(corrupted("unsupported typed A10 lighting continuation version"));
    }
    if payload.lighting.time_of_day > 4 {
        return Err(corrupted("invalid typed A10 lighting time-of-day"));
    }
    if !lighting_bits_are_finite(&payload.lighting) {
        return Err(corrupted("non-finite typed A10 lighting continuation"));
    }
    // Reject duplicate row identities and live bindings without historical
    // ownership before restore. Cross-object/strike validation remains in
    // decode_and_validate because it needs the complete snapshot context.
    payload.registry.clone().into_registry()?;
    Ok(())
}

/// Lift one legacy bincode A10F body into schema-116 semantic rows. Exact
/// consumption rejects trailing bytes before the detached frame is drained;
/// float bits are preserved through the exact lighting conversion.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<A10FlightPayloadSnapshot> {
    let typed = typed_payload_from_legacy(decode_payload_bytes(payload)?);
    validate_typed_payload(&typed)?;
    Ok(typed)
}

/// Re-encode the exact legacy module payload for migration compatibility.
pub(super) fn encode_legacy_payload(payload: &A10FlightPayloadSnapshot) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(payload)?;
    bincode_legacy::serialize(&legacy_payload_from_typed(payload))
        .map_err(|error| corrupted(format!("A10 typed payload re-encode: {error}")))
}

/// Decode and cross-check before restore retires any receiving objects.
/// Schema-116 typed state is authoritative; a legacy A10F frame remains readable
/// only when no typed counterpart exists.
pub(super) fn decode_and_validate(
    snapshot: &super::WorldSnapshot,
    lifecycle: &super::lifecycle_tail::LifecycleTail,
    receiving_world: &GameLogic,
) -> SaveLoadResult<Decoded> {
    let payload = decode_snapshot_capsule(snapshot)?;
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
    let Some(payload) = payload else {
        if !active_saved.is_empty() || snapshot_has_a10_actor(lifecycle)? {
            return Err(corrupted(
                "saved A10 actor or live strike lacks its registry capsule",
            ));
        }
        return Ok(Decoded {
            registry: HostA10StrikeFlightRegistry::new(),
            live_transport_bindings: std::collections::BTreeSet::new(),
            live_strike_ids: HashSet::new(),
            lighting: None,
        });
    };
    let lighting = receiving_world
        .validate_lighting_continuation(&payload.lighting)
        .map_err(|error| corrupted(format!("invalid lighting continuation: {error}")))?;
    let (registry, live_transport_bindings) = payload.registry.into_registry()?;
    validate_registry(
        &registry,
        &live_transport_bindings,
        objects,
        strikes,
        lifecycle,
    )?;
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
        registry,
        live_transport_bindings,
        live_strike_ids,
        lighting: Some(lighting),
    })
}

/// Eager capsule validation shared by the footer boundary peel and the
/// payload reader; rejects malformed payloads before their owner runs.
pub(super) fn validate_capsule_payload(payload: &[u8]) -> SaveLoadResult<()> {
    let _ = decode_legacy_payload(payload)?;
    Ok(())
}

/// Validate the versioned typed representation before restore. This is the
/// same owner row validation as the positional peel, without depending on
/// byte positions that typed serde state intentionally does not have.
pub(super) fn validate_typed_capsule(
    frame_version: u32,
    payload: &A10FlightPayloadSnapshot,
) -> SaveLoadResult<()> {
    if frame_version != VERSION {
        return Err(corrupted(format!(
            "unsupported A10 capsule version {frame_version}"
        )));
    }
    validate_typed_payload(payload)?;
    // Fixed-int bincode stores the lighting bit fields at the same widths as their floats.
    let size = bincode::serde::encode_into_std_write(payload, &mut std::io::sink(), bincode::config::legacy())
        .map_err(|error| corrupted(format!("A10 payload size: {error}")))?;
    if size > MAX_PAYLOAD_BYTES {
        return Err(corrupted("A10 capsule exceeds size limit"));
    }
    Ok(())
}

fn decode_snapshot_capsule(snapshot: &super::WorldSnapshot) -> SaveLoadResult<Option<Payload>> {
    let legacy = decode_suffix(&snapshot.lifecycle_tail)?;
    if let Some(typed) = snapshot.lifecycle_footers.a10_flight.as_ref() {
        if legacy.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed A10 flight footer".to_string(),
            ));
        }
        super::lifecycle_footers::validate_a10_flight(typed)?;
        return Ok(Some(legacy_payload_from_typed(&typed.payload)));
    }
    Ok(legacy)
}

fn decode_payload_bytes(bytes: &[u8]) -> SaveLoadResult<Payload> {
    let (payload, consumed): (Payload, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy())
            .map_err(|error| corrupted(format!("A10 capsule decode: {error}")))?;
    if consumed != bytes.len() {
        return Err(corrupted("A10 capsule payload has trailing bytes"));
    }
    Ok(payload)
}

fn decode_suffix(bytes: &[u8]) -> SaveLoadResult<Option<Payload>> {
    // The footer index locates A10F by tag; its trailer was already validated
    // during the boundary peel.
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    let Some(footer_frame) = footers.get(MAGIC) else {
        return Ok(None);
    };
    decode_payload_bytes(footer_frame.payload).map(Some)
}

fn validate_registry(
    registry: &HostA10StrikeFlightRegistry,
    live_transport_bindings: &std::collections::BTreeSet<ObjectId>,
    objects: &BTreeMap<ObjectId, super::ObjectSnapshot>,
    strikes: &[HostSpecialPowerStrike],
    lifecycle: &super::lifecycle_tail::LifecycleTail,
) -> SaveLoadResult<()> {
    if registry.next_delivery_id == 0 {
        return Err(corrupted("A10 delivery allocator is zero"));
    }
    let max_id = registry.deliveries.keys().map(|id| id.0).max().unwrap_or(0);
    if registry.next_delivery_id <= max_id {
        return Err(corrupted("A10 delivery allocator behind saved IDs"));
    }
    let envelopes: HashMap<u32, &crate::save_load::snapshot::lifecycle_envelope::EntityLifecycleEnvelope> = lifecycle
        .envelopes
        .iter()
        .map(|e| (e.entity_id, e))
        .collect();
    let producers: HashMap<u32, u32> = lifecycle
        .producer_links
        .iter()
        .map(|link| (link.entity_id, link.producer_id))
        .collect();
    if envelopes.len() != lifecycle.envelopes.len()
        || producers.len() != lifecycle.producer_links.len()
    {
        return Err(corrupted(
            "duplicate lifecycle identity while validating A10 bindings",
        ));
    }
    let mut strike_owners = HashSet::new();
    for envelope in &lifecycle.envelopes {
        let has_transport = envelope
            .module_states
            .iter()
            .any(|module| module.tag == "A10StrikeTransport");
        let has_missile = match envelope
            .module_states
            .iter()
            .find_map(|module| crate::game_logic::object::entity_lifecycle_projectiles::projectile_module_a10_missile(&module.tag, &module.payload))
        {
            Some(flag) => flag.map_err(|error| corrupted(format!("projectile lifecycle decode: {error}")))?,
            None => false,
        };
        if has_transport
            && !registry
                .transport_bindings
                .contains_key(&ObjectId(envelope.entity_id))
        {
            return Err(corrupted("saved A10 transport has no delivery binding"));
        }
        if has_missile
            && !registry
                .missile_bindings
                .contains_key(&ObjectId(envelope.entity_id))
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
                    .saturating_mul(crate::game_logic::host_a10_strike_flight::A10_NUM_BONES)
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
                let envelope = envelopes.get(&transport.0);
                let is_a10_transport = envelope.is_some_and(|envelope| {
                    envelope
                        .module_states
                        .iter()
                        .any(|module| module.tag == "A10StrikeTransport")
                });
                if !live_transport_bindings.contains(transport) {
                    if is_a10_transport {
                        return Err(corrupted(
                            "present A10 transport has a different saved actor lifetime",
                        ));
                    }
                    continue;
                }
                if producers.get(&transport.0) != Some(&row.source_object.0) {
                    return Err(corrupted(
                        "A10 transport producer does not match delivery source",
                    ));
                }
                let envelope = envelopes
                    .get(&transport.0)
                    .ok_or_else(|| corrupted("A10 transport lifecycle envelope missing"))?;
                let module = envelope
                    .module_states
                    .iter()
                    .find(|module| module.tag == "A10StrikeTransport")
                    .ok_or_else(|| corrupted("A10 transport residual missing"))?;
                let residual: crate::game_logic::host_a10_strike_flight::HostA10StrikeFlightData =
                    bincode_legacy::deserialize(&module.payload)
                        .map_err(|e| corrupted(format!("A10 transport residual decode: {e}")))?;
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
                    && residual.transport_alive
                    && residual.missiles_remaining > 0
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
        if objects.contains_key(actor) {
            let envelope = envelopes
                .get(&actor.0)
                .ok_or_else(|| corrupted("bound A10 missile envelope missing"))?;
            let is_a10_missile = envelope
                .module_states
                .iter()
                .find_map(|module| crate::game_logic::object::entity_lifecycle_projectiles::projectile_module_a10_missile(&module.tag, &module.payload))
                .ok_or_else(|| corrupted("bound A10 missile residual missing"))?
                .map_err(|e| corrupted(format!("A10 missile residual decode: {e}")))?;
            if !is_a10_missile {
                return Err(corrupted(
                    "A10 missile binding points at another projectile role",
                ));
            }
            let delivery = registry
                .deliveries
                .get(id)
                .ok_or_else(|| corrupted("unknown A10 missile delivery binding"))?;
            if delivery.active_missiles.contains(actor) && !producers.contains_key(&actor.0) {
                return Err(corrupted("active A10 missile producer link missing"));
            }
            if let Some(producer) = producers.get(&actor.0) {
                if registry.transport_bindings.get(&ObjectId(*producer)) != Some(id) {
                    return Err(corrupted(
                        "A10 missile producer belongs to another delivery",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn snapshot_has_a10_actor(
    lifecycle: &super::lifecycle_tail::LifecycleTail,
) -> SaveLoadResult<bool> {
    for envelope in &lifecycle.envelopes {
        if envelope
            .module_states
            .iter()
            .any(|module| module.tag == "A10StrikeTransport")
        {
            return Ok(true);
        }
        if let Some(flag) = envelope.module_states.iter().find_map(|module| {
            crate::game_logic::object::entity_lifecycle_projectiles::projectile_module_a10_missile(
                &module.tag,
                &module.payload,
            )
        }) {
            if flag.map_err(|error| corrupted(format!("projectile lifecycle decode: {error}")))? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn corrupted(message: impl Into<String>) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_a10_strike_flight::A10DeliveryId;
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

    pub(super) fn rewrite_capsule(
        snapshot: &mut super::super::WorldSnapshot,
        edit: impl FnOnce(&mut A10FlightPayloadSnapshot),
    ) {
        let typed = snapshot
            .lifecycle_footers
            .a10_flight
            .as_mut()
            .expect("typed A10F footer");
        edit(&mut typed.payload);
    }

    #[test]
    fn registry_capsule_roundtrips_before_later_footer() {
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
        let mut bytes = Vec::new();
        append_to_lifecycle_tail(&mut bytes, &source).unwrap();
        super::super::construction_completion_persist::append_to_lifecycle_tail(
            &mut bytes, &source,
        );
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_tail = bytes;
        let decoded = decode_and_validate(
            &snapshot,
            &super::super::lifecycle_tail::LifecycleTail::default(),
            &source,
        )
        .unwrap();
        assert_eq!(decoded.registry.deliveries.len(), 1);
        assert!(decoded.registry.delivery_is_completed(A10DeliveryId(1)));
        assert!(decoded.live_strike_ids.is_empty());
        assert!(decoded.lighting.is_some());
    }

    #[test]
    fn duplicate_wire_bindings_are_rejected_before_registry_install() {
        let decoded = A10FlightRegistrySnapshot {
            transports_spawned: 0,
            missiles_scheduled: 0,
            missiles_dropped: 0,
            impacts: 0,
            next_delivery_id: 2,
            deliveries: vec![(
                A10DeliveryId(1),
                A10FlightDeliverySnapshot {
                    source_object: ObjectId(9),
                    strike_id: None,
                    tier: crate::game_logic::special_power_strikes::A10StrikeScienceTier::Level1,
                    transport_ids: vec![ObjectId(10)],
                    active_transports: Vec::new(),
                    active_missiles: Vec::new(),
                    payload_attempts_consumed: 0,
                    missiles_scheduled: 0,
                    impacts: 0,
                    launch_complete: true,
                    completed: false,
                },
            )],
            transport_bindings: vec![
                (ObjectId(10), A10DeliveryId(1)),
                (ObjectId(10), A10DeliveryId(1)),
            ],
            live_transport_bindings: Vec::new(),
            missile_bindings: Vec::new(),
        }
        .into_registry();
        assert!(decoded.is_err());
    }

    #[test]
    fn actual_queued_a10_world_roundtrips_delivery_identity_and_live_ownership() {
        use game_engine::common::ini::ini_game_data::TimeOfDay;
        let mut source = owned_a10_world();
        source.set_receiving_time_of_day(TimeOfDay::Night);
        let builder = SnapshotBuilder::new();
        let empty_snapshot = builder.create_world_snapshot(&source).unwrap();
        let empty_footer = empty_snapshot
            .lifecycle_footers
            .a10_flight
            .as_ref()
            .expect("empty registry still has typed A10F lighting continuation");
        assert!(empty_footer.payload.registry.deliveries.is_empty());
        assert_eq!(
            empty_footer.payload.lighting,
            source.capture_lighting_continuation().to_exact_bits()
        );
        assert_eq!(
            empty_footer.payload.lighting.time_of_day,
            TimeOfDay::Night as u8
        );
        let empty_encoded = bincode_legacy::serialize(&empty_snapshot).unwrap();
        let empty_decoded = super::super::decode_bincode_world_snapshot(&empty_encoded).unwrap();
        assert_eq!(
            empty_decoded.lifecycle_footers.a10_flight.as_ref(),
            Some(empty_footer),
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
                .lifecycle_footers
                .a10_flight
                .as_ref()
                .is_some_and(|footer| {
                    footer.frame_version == 2 && !footer.payload.registry.deliveries.is_empty()
                }),
            "typed A10F continuation must be captured"
        );
        assert!(
            super::super::lifecycle_records::LifecycleFooters::parse(&snapshot.lifecycle_tail)
                .unwrap()
                .get(MAGIC)
                .is_none(),
            "schema-116 lifecycle tail must not contain a legacy A10F frame"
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

        snapshot.lifecycle_footers.a10_flight = None;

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
            rewrite_capsule(&mut snapshot, |payload| {
                if corruption == 1 {
                    payload.registry.deliveries[0].1.strike_id = Some(u32::MAX);
                } else if corruption == 2 {
                    payload.registry.deliveries[0].1.transport_ids.clear();
                } else {
                    payload.registry.next_delivery_id = 0;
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
