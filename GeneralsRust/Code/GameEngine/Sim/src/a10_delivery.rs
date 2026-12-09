//! A10 payload delivery ownership and completion for one simulation world.

use generals_game_domain::ObjectId;
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::marker::PhantomData;
use std::sync::{Arc, Weak};

/// Retail SCIENCE_A10ThunderboltMissileStrike1 residual.
pub const A10_SCIENCE_TIER1: &str = "SCIENCE_A10ThunderboltMissileStrike1";
/// Retail SCIENCE_A10ThunderboltMissileStrike2 residual.
pub const A10_SCIENCE_TIER2: &str = "SCIENCE_A10ThunderboltMissileStrike2";
/// Retail SCIENCE_A10ThunderboltMissileStrike3 residual.
pub const A10_SCIENCE_TIER3: &str = "SCIENCE_A10ThunderboltMissileStrike3";
/// Retail SUPERWEAPON_A10ThunderboltMissileStrike1 OCL residual.
pub const A10_OCL_TIER1: &str = "SUPERWEAPON_A10ThunderboltMissileStrike1";
/// Retail SUPERWEAPON_A10ThunderboltMissileStrike2 OCL residual.
pub const A10_OCL_TIER2: &str = "SUPERWEAPON_A10ThunderboltMissileStrike2";
/// Retail SUPERWEAPON_A10ThunderboltMissileStrike3 OCL residual.
pub const A10_OCL_TIER3: &str = "SUPERWEAPON_A10ThunderboltMissileStrike3";
/// Retail DeliverPayload FormationSize L1 residual (jets).
pub const A10_FORMATIONION_SIZE_L1: u32 = 1;
/// Retail DeliverPayload FormationSize L2 residual (jets).
pub const A10_FORMATIONION_SIZE_L2: u32 = 2;
/// Retail DeliverPayload FormationSize L3 residual (jets).
pub const A10_FORMATIONION_SIZE_L3: u32 = 3;
/// Residual A10 science tier (FormationSize 1/2/3 jets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum A10StrikeScienceTier {
    /// SCIENCE_A10ThunderboltMissileStrike1 → FormationSize **1**.
    #[default]
    Level1,
    /// SCIENCE_A10ThunderboltMissileStrike2 → FormationSize **2**.
    Level2,
    /// SCIENCE_A10ThunderboltMissileStrike3 → FormationSize **3**.
    Level3,
}

impl A10StrikeScienceTier {
    /// Retail DeliverPayload FormationSize for this science tier.
    pub fn formation_size(self) -> u32 {
        match self {
            A10StrikeScienceTier::Level1 => A10_FORMATIONION_SIZE_L1,
            A10StrikeScienceTier::Level2 => A10_FORMATIONION_SIZE_L2,
            A10StrikeScienceTier::Level3 => A10_FORMATIONION_SIZE_L3,
        }
    }

    /// Retail science residual name for this tier.
    pub fn science_name(self) -> &'static str {
        match self {
            A10StrikeScienceTier::Level1 => A10_SCIENCE_TIER1,
            A10StrikeScienceTier::Level2 => A10_SCIENCE_TIER2,
            A10StrikeScienceTier::Level3 => A10_SCIENCE_TIER3,
        }
    }

    /// Retail SUPERWEAPON_A10ThunderboltMissileStrikeN OCL residual name.
    pub fn ocl_name(self) -> &'static str {
        match self {
            A10StrikeScienceTier::Level1 => A10_OCL_TIER1,
            A10StrikeScienceTier::Level2 => A10_OCL_TIER2,
            A10StrikeScienceTier::Level3 => A10_OCL_TIER3,
        }
    }

    /// Map SCIENCE_A10ThunderboltMissileStrike1/2/3 (or AirF residual) to tier.
    pub fn from_science_name(name: &str) -> Option<Self> {
        let n = name.to_ascii_lowercase();
        if n.contains("a10thunderboltmissilestrike3") || n.ends_with("strike3") {
            Some(A10StrikeScienceTier::Level3)
        } else if n.contains("a10thunderboltmissilestrike2") || n.ends_with("strike2") {
            Some(A10StrikeScienceTier::Level2)
        } else if n.contains("a10thunderboltmissilestrike1")
            || n.contains("a10thunderboltmissilestrike")
            || n.ends_with("strike1")
        {
            Some(A10StrikeScienceTier::Level1)
        } else {
            None
        }
    }

    /// Select highest unlocked A10 science tier from a science name list.
    pub fn highest_from_sciences<'a, I>(sciences: I) -> Self
    where
        I: IntoIterator<Item = &'a str>,
    {
        let mut best = A10StrikeScienceTier::Level1;
        for s in sciences {
            if let Some(tier) = Self::from_science_name(s) {
                best = match (best, tier) {
                    (_, A10StrikeScienceTier::Level3) | (A10StrikeScienceTier::Level3, _) => {
                        A10StrikeScienceTier::Level3
                    }
                    (_, A10StrikeScienceTier::Level2) | (A10StrikeScienceTier::Level2, _) => {
                        A10StrikeScienceTier::Level2
                    }
                    _ => A10StrikeScienceTier::Level1,
                };
            }
        }
        best
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct A10DeliveryId(pub u32);

/// Durable ownership row for one actual A10 OCL delivery.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct A10Delivery {
    pub source_object: ObjectId,
    pub strike_id: Option<u32>,
    pub tier: A10StrikeScienceTier,
    #[serde(deserialize_with = "unique_set")]
    pub transport_ids: BTreeSet<ObjectId>,
    /// Transports which can still attempt to release payload.
    #[serde(deserialize_with = "unique_set")]
    pub active_transports: BTreeSet<ObjectId>,
    /// Missiles successfully born and not yet impacted/retired.
    #[serde(deserialize_with = "unique_set")]
    pub active_missiles: BTreeSet<ObjectId>,
    pub payload_attempts_consumed: u32,
    pub missiles_scheduled: u32,
    pub impacts: u32,
    pub launch_complete: bool,
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct A10DeliveryRegistry {
    pub transports_spawned: u32,
    pub missiles_scheduled: u32,
    pub missiles_dropped: u32,
    pub impacts: u32,
    pub next_delivery_id: u32,
    #[serde(deserialize_with = "unique_map")]
    pub deliveries: BTreeMap<A10DeliveryId, A10Delivery>,
    /// Historical ID bindings survive actor retirement for missile lineage.
    #[serde(deserialize_with = "unique_map")]
    pub transport_bindings: BTreeMap<ObjectId, A10DeliveryId>,
    #[serde(deserialize_with = "unique_map")]
    pub missile_bindings: BTreeMap<ObjectId, A10DeliveryId>,
    /// Runtime-only identity witnesses prevent a reused ObjectId from inheriting old delivery ownership.
    #[serde(skip)]
    transport_lifetimes: BTreeMap<ObjectId, Weak<()>>,
}

/// Version-zero formation state and the actors eligible to regain their
/// transport witnesses when the receiving world installs its objects.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct A10DeliveryContinuation {
    pub registry: A10DeliveryRegistry,
    #[serde(deserialize_with = "unique_set")]
    pub live_transport_bindings: BTreeSet<ObjectId>,
}

impl A10DeliveryContinuation {
    pub fn restore_registry(&self) -> A10DeliveryRegistry {
        self.registry.clone_without_lifetimes()
    }
}

// Serde's standard BTreeMap/BTreeSet readers silently merge duplicate
// identities. Fail during decoding, before application-level validation.
fn unique_map<'de, D, K, V>(deserializer: D) -> Result<BTreeMap<K, V>, D::Error>
where
    D: Deserializer<'de>,
    K: Deserialize<'de> + Ord,
    V: Deserialize<'de>,
{
    struct UniqueMap<K, V>(PhantomData<(K, V)>);

    impl<'de, K, V> Visitor<'de> for UniqueMap<K, V>
    where
        K: Deserialize<'de> + Ord,
        V: Deserialize<'de>,
    {
        type Value = BTreeMap<K, V>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a map of unique A-10 identities")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
            let mut map = BTreeMap::new();
            while let Some((id, value)) = entries.next_entry()? {
                if map.insert(id, value).is_some() {
                    return Err(de::Error::custom("duplicate A-10 map identity"));
                }
            }
            Ok(map)
        }
    }

    deserializer.deserialize_map(UniqueMap(PhantomData))
}

fn unique_set<'de, D>(deserializer: D) -> Result<BTreeSet<ObjectId>, D::Error>
where
    D: Deserializer<'de>,
{
    struct UniqueActors;

    impl<'de> Visitor<'de> for UniqueActors {
        type Value = BTreeSet<ObjectId>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a sequence of unique A-10 actor IDs")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut actors: A) -> Result<Self::Value, A::Error> {
            let mut set = BTreeSet::new();
            while let Some(id) = actors.next_element()? {
                if !set.insert(id) {
                    return Err(de::Error::custom("duplicate A-10 actor identity"));
                }
            }
            Ok(set)
        }
    }

    deserializer.deserialize_seq(UniqueActors)
}

impl Default for A10DeliveryRegistry {
    fn default() -> Self {
        Self {
            transports_spawned: 0,
            missiles_scheduled: 0,
            missiles_dropped: 0,
            impacts: 0,
            next_delivery_id: 1,
            deliveries: BTreeMap::new(),
            transport_bindings: BTreeMap::new(),
            missile_bindings: BTreeMap::new(),
            transport_lifetimes: BTreeMap::new(),
        }
    }
}

impl A10DeliveryRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
        self.next_delivery_id = 1;
    }

    /// Begin one queued or standalone delivery. IDs are never reused; exhaustion
    /// fails closed instead of wrapping onto historical bindings.
    pub fn begin_delivery(
        &mut self,
        source_object: ObjectId,
        tier: A10StrikeScienceTier,
        strike_id: Option<u32>,
    ) -> Option<A10DeliveryId> {
        let id = self.next_delivery_id.max(1);
        let next = id.checked_add(1)?;
        let delivery_id = A10DeliveryId(id);
        if self.deliveries.contains_key(&delivery_id) {
            return None;
        }
        self.next_delivery_id = next;
        self.deliveries.insert(
            delivery_id,
            A10Delivery {
                source_object,
                strike_id,
                tier,
                transport_ids: BTreeSet::new(),
                active_transports: BTreeSet::new(),
                active_missiles: BTreeSet::new(),
                payload_attempts_consumed: 0,
                missiles_scheduled: 0,
                impacts: 0,
                launch_complete: false,
                completed: false,
            },
        );
        Some(delivery_id)
    }

    pub fn bind_transport(&mut self, delivery_id: A10DeliveryId, transport_id: ObjectId) -> bool {
        if self.transport_bindings.contains_key(&transport_id) {
            return false;
        }
        let Some(delivery) = self.deliveries.get_mut(&delivery_id) else {
            return false;
        };
        delivery.transport_ids.insert(transport_id);
        delivery.active_transports.insert(transport_id);
        self.transport_bindings.insert(transport_id, delivery_id);
        self.transports_spawned = self.transports_spawned.saturating_add(1);
        true
    }

    /// Bind the actual actor lifetime immediately after its delivery ID is admitted.
    pub fn bind_transport_lifetime(
        &mut self,
        delivery_id: A10DeliveryId,
        transport_id: ObjectId,
        identity: &Arc<()>,
    ) -> bool {
        if self.transport_bindings.get(&transport_id) != Some(&delivery_id)
            || self.transport_lifetimes.contains_key(&transport_id)
        {
            return false;
        }
        self.transport_lifetimes
            .insert(transport_id, Arc::downgrade(identity));
        true
    }

    pub fn transport_lifetime_matches(
        &self,
        delivery_id: A10DeliveryId,
        transport_id: ObjectId,
        identity: &Arc<()>,
    ) -> bool {
        self.transport_bindings.get(&transport_id) == Some(&delivery_id)
            && self
                .transport_lifetimes
                .get(&transport_id)
                .is_some_and(|saved| saved.ptr_eq(&Arc::downgrade(identity)))
    }

    pub fn capture_continuation<'a>(
        &self,
        mut current_identity: impl FnMut(ObjectId) -> Option<&'a Arc<()>>,
    ) -> A10DeliveryContinuation {
        let live_transport_bindings = self
            .transport_bindings
            .iter()
            .filter_map(|(&actor, &delivery)| {
                self.transport_lifetime_matches(delivery, actor, current_identity(actor)?)
                    .then_some(actor)
            })
            .collect();
        A10DeliveryContinuation {
            registry: self.clone_without_lifetimes(),
            live_transport_bindings,
        }
    }

    fn clone_without_lifetimes(&self) -> Self {
        let mut registry = self.clone();
        registry.transport_lifetimes.clear();
        registry
    }

    /// Reattach a serialized live-original marker to the reconstructed actor.
    pub fn restore_transport_lifetime(
        &mut self,
        transport_id: ObjectId,
        identity: &Arc<()>,
    ) -> bool {
        if !self.transport_bindings.contains_key(&transport_id)
            || self.transport_lifetimes.contains_key(&transport_id)
        {
            return false;
        }
        self.transport_lifetimes
            .insert(transport_id, Arc::downgrade(identity));
        true
    }

    pub fn bind_missile(
        &mut self,
        delivery_id: A10DeliveryId,
        transport_id: ObjectId,
        missile_id: ObjectId,
    ) -> bool {
        if self.missile_bindings.contains_key(&missile_id) {
            return false;
        }
        let Some(delivery) = self.deliveries.get_mut(&delivery_id) else {
            return false;
        };
        if !delivery.transport_ids.contains(&transport_id)
            || self.transport_bindings.get(&transport_id) != Some(&delivery_id)
        {
            return false;
        }
        delivery.active_missiles.insert(missile_id);
        delivery.missiles_scheduled = delivery.missiles_scheduled.saturating_add(1);
        self.missile_bindings.insert(missile_id, delivery_id);
        self.missiles_scheduled = self.missiles_scheduled.saturating_add(1);
        self.missiles_dropped = self.missiles_dropped.saturating_add(1);
        true
    }

    pub fn delivery_for_transport(&self, id: ObjectId) -> Option<A10DeliveryId> {
        self.transport_bindings.get(&id).copied()
    }
    pub fn delivery_for_missile(&self, id: ObjectId) -> Option<A10DeliveryId> {
        self.missile_bindings.get(&id).copied()
    }
    pub fn delivery_strike_id(&self, id: A10DeliveryId) -> Option<u32> {
        self.deliveries.get(&id).and_then(|row| row.strike_id)
    }
    pub fn delivery_transport_ids(&self, id: A10DeliveryId) -> Vec<ObjectId> {
        self.deliveries
            .get(&id)
            .map(|row| row.transport_ids.iter().copied().collect())
            .unwrap_or_default()
    }
    pub fn delivery_missile_ids(&self, id: A10DeliveryId) -> Vec<ObjectId> {
        self.missile_bindings
            .iter()
            .filter_map(|(object, bound)| (*bound == id).then_some(*object))
            .collect()
    }
    pub fn finish_delivery_launch(&mut self, id: A10DeliveryId) -> bool {
        let Some(row) = self.deliveries.get_mut(&id) else {
            return false;
        };
        if row.launch_complete {
            return false;
        }
        row.launch_complete = true;
        true
    }
    pub fn delivery_is_final(&self, id: A10DeliveryId) -> bool {
        self.deliveries.get(&id).is_some_and(|row| {
            row.launch_complete
                && row.active_transports.is_empty()
                && row.active_missiles.is_empty()
        })
    }
    pub fn delivery_is_completed(&self, id: A10DeliveryId) -> bool {
        self.deliveries.get(&id).is_some_and(|row| row.completed)
    }
    pub fn finalizable_deliveries(&self) -> Vec<A10DeliveryId> {
        self.deliveries
            .iter()
            .filter_map(|(id, row)| {
                (row.launch_complete
                    && !row.completed
                    && row.active_transports.is_empty()
                    && row.active_missiles.is_empty())
                .then_some(*id)
            })
            .collect()
    }

    pub fn delivery_ids(&self) -> Vec<A10DeliveryId> {
        self.deliveries.keys().copied().collect()
    }

    /// Remove an actor from the work set while keeping its historical binding.
    pub fn note_transport_payload_exhausted(&mut self, id: A10DeliveryId, actor: ObjectId) -> bool {
        if self.transport_bindings.get(&actor) != Some(&id) {
            return false;
        }
        self.deliveries
            .get_mut(&id)
            .is_some_and(|row| row.active_transports.remove(&actor))
    }
    pub fn note_transport_exit(&mut self, id: A10DeliveryId, actor: ObjectId) -> bool {
        self.note_transport_payload_exhausted(id, actor)
    }
    pub fn complete_visible_payload_attempt(&mut self, id: A10DeliveryId, actor: ObjectId) -> bool {
        if self.transport_bindings.get(&actor) != Some(&id) {
            return false;
        }
        let Some(row) = self.deliveries.get_mut(&id) else {
            return false;
        };
        row.payload_attempts_consumed = row.payload_attempts_consumed.saturating_add(1);
        true
    }
    pub fn note_missile_impact(&mut self, id: A10DeliveryId, actor: ObjectId) -> bool {
        if self.missile_bindings.get(&actor) != Some(&id) {
            return false;
        }
        let Some(row) = self.deliveries.get_mut(&id) else {
            return false;
        };
        if !row.active_missiles.remove(&actor) {
            return false;
        }
        row.impacts = row.impacts.saturating_add(1);
        self.impacts = self.impacts.saturating_add(1);
        true
    }
    pub fn note_missile_retired_without_impact(
        &mut self,
        id: A10DeliveryId,
        actor: ObjectId,
    ) -> bool {
        if self.missile_bindings.get(&actor) != Some(&id) {
            return false;
        }
        self.deliveries
            .get_mut(&id)
            .is_some_and(|row| row.active_missiles.remove(&actor))
    }
    /// Newly-completed result preserves the distinction between standalone and
    /// strike-bound deliveries; the outer None means not a new completion.
    pub fn complete_delivery_if_final(&mut self, id: A10DeliveryId) -> Option<Option<u32>> {
        if !self.delivery_is_final(id) {
            return None;
        }
        let row = self.deliveries.get_mut(&id)?;
        if row.completed {
            return None;
        }
        row.completed = true;
        Some(row.strike_id)
    }

    pub fn record_transport(&mut self) {
        self.transports_spawned = self.transports_spawned.saturating_add(1);
    }

    pub fn record_drop(&mut self) {
        self.missiles_dropped = self.missiles_dropped.saturating_add(1);
    }

    pub fn record_impact(&mut self) {
        self.impacts = self.impacts.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_decoder_rejects_duplicate_transport_bindings() {
        let transport = ObjectId(10);
        let delivery = A10DeliveryId(1);
        // In fixed-width bincode a map is a length followed by key/value pairs.
        // Use a sequence here to encode malformed duplicate keys that a BTreeMap
        // cannot represent.
        let bytes = generals_save::codec::encode(&(
            0_u32,
            0_u32,
            0_u32,
            0_u32,
            2_u32,
            BTreeMap::<A10DeliveryId, A10Delivery>::new(),
            [(transport, delivery), (transport, delivery)].to_vec(),
            BTreeMap::<ObjectId, A10DeliveryId>::new(),
        ))
        .unwrap();
        let error = generals_save::codec::decode_exact::<A10DeliveryRegistry>(&bytes).unwrap_err();
        assert!(error.to_string().contains("duplicate A-10 map identity"));
    }

    #[test]
    fn continuation_decoder_rejects_duplicate_live_actors() {
        let actor = ObjectId(10);
        let mut registry = A10DeliveryRegistry::new();
        let delivery = registry
            .begin_delivery(ObjectId(20), A10StrikeScienceTier::Level1, None)
            .unwrap();
        assert!(registry.bind_transport(delivery, actor));
        let bytes = generals_save::codec::encode(&(registry, vec![actor, actor])).unwrap();
        let error = generals_save::codec::decode_exact::<A10DeliveryContinuation>(&bytes).unwrap_err();
        assert!(error.to_string().contains("duplicate A-10 actor identity"));
    }
    #[test]
    fn capture_selects_the_current_actor_birth_and_drops_runtime_witnesses() {
        let mut registry = A10DeliveryRegistry::new();
        let delivery = registry
            .begin_delivery(ObjectId(20), A10StrikeScienceTier::Level1, None)
            .unwrap();
        let actor = ObjectId(10);
        let original = Arc::new(());
        let same_id_replacement = Arc::new(());
        assert!(registry.bind_transport(delivery, actor));
        assert!(registry.bind_transport_lifetime(delivery, actor, &original));

        let saved = registry.capture_continuation(|_| Some(&same_id_replacement));
        assert!(saved.live_transport_bindings.is_empty());
        assert_eq!(saved.registry.delivery_for_transport(actor), Some(delivery));

        let mut saved = registry.capture_continuation(|_| Some(&original));
        assert_eq!(saved.live_transport_bindings, BTreeSet::from([actor]));
        assert!(
            !saved
                .registry
                .transport_lifetime_matches(delivery, actor, &original)
        );
        // Direct in-memory restores discard witnesses as well as wire restores.
        assert!(saved.registry.restore_transport_lifetime(actor, &original));
        let mut restored = saved.restore_registry();
        assert!(!restored.transport_lifetime_matches(delivery, actor, &original));
        assert!(restored.restore_transport_lifetime(actor, &same_id_replacement));
        assert!(restored.transport_lifetime_matches(delivery, actor, &same_id_replacement));
        assert!(registry.transport_lifetime_matches(delivery, actor, &original));
    }
}
