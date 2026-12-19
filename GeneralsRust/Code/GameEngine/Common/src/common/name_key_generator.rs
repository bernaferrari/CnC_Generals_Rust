// name_key_generator.rs - Name to key registry mirroring the legacy engine

use std::cell::RefCell;
use std::collections::HashMap;

/// Name key type - must match rts::NameKeyType
pub type NameKeyType = u32;

/// Invalid name-key value (matches C++ `NAMEKEY_INVALID`)
pub const NAMEKEY_INVALID: NameKeyType = 0;
/// Maximum name-key value (matches C++ `NAMEKEY_MAX`)
pub const NAMEKEY_MAX: NameKeyType = 1 << 23;

/// Hash table size used by the legacy generator (`SOCKET_COUNT`)
const SOCKET_COUNT: usize = 45_007;

/// Bucket entry storing a generated name/key pair.
#[derive(Debug, Clone)]
struct BucketEntry {
    key: NameKeyType,
    name: String,
}

/// Explicitly owned instance of the original name-key table.
/// Move this value across content-loading threads; numeric keys are meaningful
/// only with this same namespace. Construction never installs ambient state.
#[derive(Debug, Clone)]
pub struct NameKeyNamespace {
    buckets: Vec<Vec<BucketEntry>>,
    next_id: NameKeyType,
    reverse_lookup: HashMap<NameKeyType, String>,
}

impl Default for NameKeyNamespace {
    fn default() -> Self {
        Self::new()
    }
}

impl NameKeyNamespace {
    pub fn new() -> Self {
        let mut buckets = Vec::with_capacity(SOCKET_COUNT);
        buckets.resize_with(SOCKET_COUNT, Vec::new);
        Self {
            buckets,
            next_id: 1,
            reverse_lookup: HashMap::new(),
        }
    }

    /// Look up a name without allocating a new identity.
    pub fn key_for_name(&self, name: &str) -> Option<NameKeyType> {
        let index = calc_hash(name, false);
        self.buckets[index]
            .iter()
            .rev()
            .find(|entry| entry.name == name)
            .map(|entry| entry.key)
    }

    /// Mark the allocation boundary for a fallible, exclusively owned parse.
    pub(crate) fn checkpoint(&self) -> NameKeyType {
        self.next_id
    }

    /// Discard names allocated since a checkpoint while preserving earlier keys.
    pub(crate) fn rollback(&mut self, checkpoint: NameKeyType) {
        for key in checkpoint..self.next_id {
            if let Some(name) = self.reverse_lookup.remove(&key) {
                let exact = calc_hash(&name, false);
                let folded = calc_hash(&name, true);
                self.buckets[exact].retain(|entry| entry.key != key);
                if folded != exact {
                    self.buckets[folded].retain(|entry| entry.key != key);
                }
            }
        }
        self.next_id = checkpoint;
    }

    /// Admit an already assigned identity without reusing it for another name.
    pub(crate) fn bind_existing_key(&mut self, name: &str, key: NameKeyType) -> bool {
        if let Some(existing) = self.key_for_name(name) {
            return existing == key;
        }
        if key == NAMEKEY_INVALID || key >= NAMEKEY_MAX || self.reverse_lookup.contains_key(&key) {
            return false;
        }
        let index = calc_hash(name, false);
        self.buckets[index].push(BucketEntry {
            key,
            name: name.to_string(),
        });
        self.reverse_lookup.insert(key, name.to_string());
        self.next_id = self.next_id.max(key + 1);
        true
    }

    fn reset(&mut self) {
        for bucket in &mut self.buckets {
            bucket.clear();
        }
        self.next_id = 1;
        self.reverse_lookup.clear();
    }

    fn allocate_key(&mut self, name: &str) -> NameKeyType {
        let key = self.next_id;
        debug_assert!(
            key < NAMEKEY_MAX,
            "NameKeyGenerator exhausted available key space"
        );
        // Wrapping add keeps behaviour deterministic even in release builds.
        self.next_id = self.next_id.wrapping_add(1);
        self.reverse_lookup.insert(key, name.to_string());
        key
    }

    pub fn name_to_key(&mut self, name: &str) -> NameKeyType {
        let index = calc_hash(name, false);
        if let Some(entry) = self.buckets[index]
            .iter()
            .rev()
            .find(|entry| entry.name == name)
        {
            return entry.key;
        }

        let key = self.allocate_key(name);
        self.buckets[index].push(BucketEntry {
            key,
            name: name.to_string(),
        });
        key
    }

    pub fn name_to_lowercase_key(&mut self, name: &str) -> NameKeyType {
        let index = calc_hash(name, true);
        if let Some(entry) = self.buckets[index]
            .iter()
            .rev()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
        {
            return entry.key;
        }

        let key = self.allocate_key(name);
        self.buckets[index].push(BucketEntry {
            key,
            name: name.to_string(),
        });
        key
    }

    pub fn key_to_name(&self, key: NameKeyType) -> Option<String> {
        self.reverse_lookup.get(&key).cloned()
    }
}



/// Name key generator mirroring the original C++ behaviour.
pub struct NameKeyGenerator;

impl NameKeyGenerator {
    /// Reset the generator to its initial state (`init` in the legacy engine).
    pub fn init() {
        {
            let services = crate::common::common_services::common_services();
            let mut state = services.name_key_namespace.lock().expect("NameKeyNamespace mutex poisoned");
            state.reset();
        }
    }

    /// Convert a name string to a key (case-sensitive, matches C++
    /// `NameKeyGenerator::nameToKey`).
    ///
    /// Parity citation (`GeneralsMD/Code/GameEngine/Source/Common/
    /// NameKeyGenerator.cpp`): `nameToKey` hashes with `calcHashForString`
    /// (no case folding) and matches existing entries with `strcmp`, so
    /// `"Foo"` and `"foo"` receive distinct keys. Only `nameToLowercaseKey`
    /// folds case (`calcHashForLowercaseString` + `_stricmp`). Do NOT
    /// lowercase here: every insertion/lookup pair built on this API
    /// (DamageFXStore, LocomotorStore, PlayerTemplate, FunctionLexicon,
    /// Dict/data-chunk IO) is symmetric on exact-match semantics, and
    /// folding case would merge C++-distinct keys and shift allocation
    /// order away from the legacy engine.

    /// Run a closure against the owning namespace under one lock.
    /// C++ NameKeyGenerator is a plain static used on the game thread; locking
    /// once per dict/map parse matches that cost model instead of Mutex/key.
    pub fn with_namespace<R>(f: impl FnOnce(&mut NameKeyNamespace) -> R) -> R {
        let services = crate::common::common_services::common_services();
        let mut state = services
            .name_key_namespace
            .lock()
            .expect("NameKeyNamespace mutex poisoned");
        f(&mut state)
    }

    pub fn name_to_key(name: &str) -> NameKeyType {
        if let Some(services) = crate::common::common_services::try_common_services() {
            return Self::name_to_key_on(&services, name);
        }
        // Free/test callers: ephemeral CommonServices for this intern only.
        let services = std::sync::Arc::new(crate::common::common_services::CommonServices::new());
        crate::common::common_services::with_common_services(&services, || Self::name_to_key(name))
    }

    pub fn name_to_key_on(
        services: &crate::common::common_services::CommonServices,
        name: &str,
    ) -> NameKeyType {
        services.name_key_namespace.lock().expect("NameKeyNamespace mutex poisoned").name_to_key(name)
    }

    /// Convert a name string to a key with case sensitivity explicitly requested.
    ///
    /// This is an alias for [`name_to_key`] preserved for legacy call-sites.
    pub fn name_to_key_case_sensitive(name: &str) -> NameKeyType {
        Self::name_to_key(name)
    }

    /// Convert a name to a key using case-insensitive comparison
    /// (matches `nameToLowercaseKey`).
    pub fn name_to_key_lowercase(name: &str) -> NameKeyType {
        {
            let services = crate::common::common_services::common_services();
            let mut state = services.name_key_namespace.lock().expect("NameKeyNamespace mutex poisoned");
            state.name_to_lowercase_key(name)
        }
    }

    /// Resolve a key back to the string that first produced it.
    pub fn key_to_name(key: NameKeyType) -> Option<String> {
        Self::key_to_name_on(&crate::common::common_services::common_services(), key)
    }

    pub fn key_to_name_on(
        services: &crate::common::common_services::CommonServices,
        key: NameKeyType,
    ) -> Option<String> {
        services.name_key_namespace.lock().expect("NameKeyNamespace mutex poisoned").key_to_name(key)
    }

    /// Clear all registered names (used by save/load and tests).
    pub fn reset() {
        Self::init();
    }
}


/// C++ `calcHashForString` (`lowercase == false`) / `calcHashForLowercaseString`
/// (`lowercase == true`) from NameKeyGenerator.cpp: `result = (result << 5) +
/// result + byte` with unsigned 32-bit wraparound, then `% SOCKET_COUNT`.
fn calc_hash(name: &str, lowercase: bool) -> usize {
    let mut result: u32 = 0;
    for byte in name.bytes() {
        let b = if lowercase {
            byte.to_ascii_lowercase()
        } else {
            byte
        };
        result = result.wrapping_mul(33).wrapping_add(b as u32);
    }
    (result as usize) % SOCKET_COUNT
}

#[cfg(test)]
mod tests {
    fn with_services<R>(f: impl FnOnce() -> R) -> R {
        let services = std::sync::Arc::new(crate::common::common_services::CommonServices::new());
        crate::common::common_services::with_common_services(&services, f)
    }

    use super::*;

    fn reset() {
        NameKeyGenerator::reset();
    }

    #[test]
    fn same_name_same_key() {
        with_services(|| {

            reset();
            let key1 = NameKeyGenerator::name_to_key("ActiveShroudUpgrade");
            let key2 = NameKeyGenerator::name_to_key("ActiveShroudUpgrade");
            assert_eq!(key1, key2);
            assert_ne!(key1, NAMEKEY_INVALID);
            });
    }

    #[test]
    fn different_names_unique_keys() {
        with_services(|| {

            reset();
            let key1 = NameKeyGenerator::name_to_key("ActiveShroudUpgrade");
            let key2 = NameKeyGenerator::name_to_key("ArmorUpgrade");
            assert_ne!(key1, key2);
            });
    }

    #[test]
    fn lowercase_lookup_ignores_case() {
        with_services(|| {

            reset();
            let key1 = NameKeyGenerator::name_to_key_lowercase("ControlBar.wnd:MoneyDisplay");
            let key2 = NameKeyGenerator::name_to_key_lowercase("controlbar.wnd:moneydisplay");
            assert_eq!(key1, key2);
            });
    }

    #[test]
    fn lowercase_lookup_matches_lowercase_inserted_with_sensitive_api() {
        with_services(|| {

            reset();
            let key_sensitive = NameKeyGenerator::name_to_key("controlbar.wnd:moneydisplay");
            let key_lookup = NameKeyGenerator::name_to_key_lowercase("ControlBar.wnd:MoneyDisplay");
            assert_eq!(key_sensitive, key_lookup);
            });
    }

    #[test]
    fn key_to_name_round_trips() {
        with_services(|| {

            reset();
            let key = NameKeyGenerator::name_to_key("SpectreGunshipUpdate");
            let name = NameKeyGenerator::key_to_name(key).unwrap();
            assert_eq!(name, "SpectreGunshipUpdate");
            });
    }

    #[test]
    fn reset_allocates_sequential_ids_from_one() {
        // C++ NameKeyGenerator::init/reset sets m_nextID = 1; nameToKey increments.
        with_services(|| {
            NameKeyGenerator::with_namespace(|state| {
                state.reset();
                assert_eq!(state.name_to_key("First"), 1);
                assert_eq!(state.name_to_key("Second"), 2);
                assert_eq!(state.name_to_key("Third"), 3);
                assert_eq!(state.name_to_key("First"), 1);
                assert!(state.key_to_name(0).is_none());
                assert!(state.key_to_name(999999).is_none());
            });
        });
    }

    #[test]
    fn name_to_key_is_case_sensitive_unlike_lowercase_api() {
        with_services(|| {

            // C++ nameToKey uses strcmp; nameToLowercaseKey uses _stricmp
            // and a lowercase hash, so mixed-case and lower usually differ.
            reset();
            let foo = NameKeyGenerator::name_to_key("Foo");
            let foo_lower = NameKeyGenerator::name_to_key("foo");
            assert_ne!(foo, foo_lower);
            assert_eq!(
                NameKeyGenerator::name_to_key_lowercase("Foo"),
                NameKeyGenerator::name_to_key_lowercase("foo")
            );
            assert_ne!(
                NameKeyGenerator::name_to_key("ControlBar"),
                NameKeyGenerator::name_to_key_lowercase("controlbar")
            );
            });
    }

    #[test]
    fn lowercase_lookup_prefers_newest_head_collision_like_cpp() {
        with_services(|| {

            reset();
            let lower = "aaaaaaaaaaaaaaa";
            let variant = "AAaAAaaAAAAAAAA";
            assert_eq!(calc_hash(lower, false), calc_hash(variant, false));
            assert_eq!(calc_hash(lower, true), calc_hash(variant, false));
            let first = NameKeyGenerator::name_to_key_lowercase(lower);
            let newest = NameKeyGenerator::name_to_key(variant);
            assert_ne!(first, newest);
            assert_eq!(NameKeyGenerator::name_to_key_lowercase(lower), newest);
            });
    }
    #[test]
    fn owned_namespaces_keep_original_case_allocation_and_worker_handoff() {
        let mut first = NameKeyNamespace::new();
        let original = first.name_to_key("ModelA");
        let lower = first.name_to_key("modela");
        assert_ne!(original, lower);
        let (mut first, worker_key) = std::thread::spawn(move || {
            let key = first.name_to_key("WorkerBone");
            (first, key)
        })
        .join()
        .unwrap();
        let mut peer = NameKeyNamespace::new();
        peer.name_to_key("PeerFirst");
        peer.name_to_key("PeerSecond");
        peer.name_to_key("PeerThird");
        peer.name_to_key("WorkerBone");
        assert_eq!(first.name_to_key("WorkerBone"), worker_key);
        assert_eq!(first.key_to_name(original).as_deref(), Some("ModelA"));
        assert_eq!(first.name_to_key("AfterWorker"), worker_key + 1);
        assert_ne!(peer.name_to_key("WorkerBone"), worker_key);
        assert_eq!(first.name_to_lowercase_key("MODELA"), lower);
    }
}
