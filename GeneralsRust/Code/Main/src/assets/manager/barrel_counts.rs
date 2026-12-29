////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Cached C++ `Drawable::getBarrelCount` lookups and topology prewarming.

use super::{AssetManager, ModelPrewarmStats};
use crate::assets::ini_parser::AuthoredDrawModel;
use crate::assets::models::W3DModel;
use std::collections::HashSet;

/// Stable cache identity for one exact source Draw-state selection.
///
/// A model basename is intentionally insufficient: an Object can select a
/// different set and ordering of Draw modules when its ModelCondition flags
/// change, and C++ [`Drawable::getBarrelCount`] returns the first nonzero
/// answer in that declaration order.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct WeaponBarrelCountCacheKey {
    object_name: String,
    condition_bits: u128,
}

impl WeaponBarrelCountCacheKey {
    fn new(object_name: &str, condition_bits: u128) -> Option<Self> {
        let object_name = object_name.trim();
        (!object_name.is_empty()).then(|| Self {
            object_name: object_name.to_ascii_lowercase(),
            condition_bits,
        })
    }
}

/// Reconstruct the one answer returned by C++ `Drawable::getBarrelCount` for
/// each WeaponSet slot from an already-selected source Draw-module sequence.
///
/// The caller supplies only models already resident in the AssetManager cache.
/// If an earlier Draw module cannot be validated, the whole lookup is unknown:
/// skipping it and accepting a later module would change C++'s first-nonzero
/// ordering.  Conversely, a validated module with no barrel for a slot is a
/// known zero and permits the next declared module to answer that slot.
pub(super) fn cached_weapon_barrel_counts_for_draw_models<'a, F>(
    draw_models: &[AuthoredDrawModel],
    mut cached_model: F,
) -> Option<[Option<u8>; 3]>
where
    F: FnMut(&str) -> Option<&'a W3DModel>,
{
    let mut counts = [None; 3];

    for draw_model in draw_models {
        // Once every slot has a first nonzero source answer, later modules
        // cannot affect C++ Drawable::getBarrelCount and need not be resident.
        if counts.iter().all(Option::is_some) {
            break;
        }

        let bindings = &draw_model.weapon_bone_bindings;
        if !bindings.source_fields_valid {
            return None;
        }

        // A source state with no base for an unresolved slot is a proven zero
        // for that Draw module; C++ needs no hierarchy lookup before its
        // `m_weaponBarrelInfoVec[slot]` stays empty. Do not unnecessarily
        // require/cache a model when every remaining slot is in that state.
        let unresolved_slot_has_source_base = counts.iter().enumerate().any(|(slot, count)| {
            if count.is_some() {
                return false;
            }
            let source = &bindings.slots[slot];
            source.fire_fx_bone_base.is_some()
                || source.recoil_bone_base.is_some()
                || source.muzzle_flash_bone_base.is_some()
                || source.launch_bone_base.is_some()
        });
        if !unresolved_slot_has_source_base {
            continue;
        }

        let model_key = draw_model.model_key.trim();
        if model_key.is_empty() {
            return None;
        }
        let model = cached_model(model_key)?;
        let topology = model.weapon_barrel_topology_for_authored_bindings(bindings)?;

        for (slot, count) in counts.iter_mut().enumerate() {
            if count.is_none() {
                *count = topology.barrel_count(slot as u8);
            }
        }
    }

    Some(counts)
}

impl AssetManager {
    /// Return cache-only, exact C++ `Drawable::getBarrelCount` candidates for
    /// the currently selected Object INI Draw states.
    ///
    /// Each array entry is the first validated nonzero count contributed by
    /// the source Draw modules in declaration order. `Some(None)` means every
    /// currently validated module reported zero for that slot. `None` means
    /// an earlier module or model is not resident/valid enough to prove the
    /// answer. In that case the gameplay cursor must retain its existing
    /// fail-closed one-barrel or staged-restore state; this method never opens
    /// an archive, blocks on Tokio, or falls back by template/model suffix.
    ///
    /// Positive answers are immutable asset facts for the manager lifetime,
    /// so they are memoized by exact Object identity and ModelCondition bank.
    /// Negative/unknown answers are deliberately not cached: a normal safe
    /// startup/render prewarm may make the exact source model resident later.
    pub fn cached_weapon_barrel_counts_for_object_conditions(
        &mut self,
        object_name: &str,
        condition_bits: u128,
    ) -> Option<[Option<u8>; 3]> {
        let cache_key = WeaponBarrelCountCacheKey::new(object_name, condition_bits)?;
        if let Some(counts) = self.weapon_barrel_count_cache.get(&cache_key) {
            return Some(*counts);
        }

        let draw_models =
            self.select_draw_models_for_object_conditions(object_name, condition_bits)?;
        // Hold the model-cache borrow only for the pure topology reduction.
        // The resulting counts are plain Copy values, so memoization happens
        // after that borrow ends rather than aliasing `self` mutably.
        let counts = {
            let model_cache = &self.model_cache;
            cached_weapon_barrel_counts_for_draw_models(&draw_models, |model_key| {
                model_cache
                    .get(&model_key.to_ascii_lowercase())
                    .map(AsRef::as_ref)
            })
        }?;
        self.weapon_barrel_count_cache.insert(cache_key, counts);
        Some(counts)
    }

    #[cfg(test)]
    pub(crate) fn seed_weapon_barrel_counts_for_test(
        &mut self,
        object_name: &str,
        condition_bits: u128,
        counts: [Option<u8>; 3],
    ) {
        let key = WeaponBarrelCountCacheKey::new(object_name, condition_bits).unwrap();
        self.weapon_barrel_count_cache.insert(key, counts);
    }

    /// Prewarm and memoize exact barrel-count facts for a bounded set of
    /// active Object/ModelCondition selections.
    ///
    /// This method is intended for successful map/start boundaries. It loads
    /// only Draw models whose unresolved source slots actually declare one of
    /// C++'s four barrel bases; modules with no bases are already known to
    /// return zero. A failed/malformed topology is left unknown rather than
    /// stored as a one-barrel guess, so a v4 restored cursor remains staged.
    pub fn prewarm_weapon_barrel_topologies_for_object_conditions<I>(
        &mut self,
        selections: I,
    ) -> ModelPrewarmStats
    where
        I: IntoIterator<Item = (String, u128)>,
    {
        let mut selection_keys = Vec::new();
        let mut seen_selections = HashSet::new();
        let mut model_keys = Vec::new();
        let mut seen_models = HashSet::new();

        for (object_name, condition_bits) in selections {
            let Some(cache_key) = WeaponBarrelCountCacheKey::new(&object_name, condition_bits)
            else {
                continue;
            };
            if !seen_selections.insert(cache_key.clone()) {
                continue;
            }
            if self.weapon_barrel_count_cache.contains_key(&cache_key) {
                continue;
            }

            let Some(draw_models) =
                self.select_draw_models_for_object_conditions(&object_name, condition_bits)
            else {
                continue;
            };
            for draw_model in &draw_models {
                let bindings = &draw_model.weapon_bone_bindings;
                if !bindings.source_fields_valid {
                    continue;
                }
                let has_source_base = bindings.slots.iter().any(|slot| {
                    slot.fire_fx_bone_base.is_some()
                        || slot.recoil_bone_base.is_some()
                        || slot.muzzle_flash_bone_base.is_some()
                        || slot.launch_bone_base.is_some()
                });
                let model_key = draw_model.model_key.trim();
                if has_source_base
                    && !model_key.is_empty()
                    && seen_models.insert(model_key.to_ascii_lowercase())
                {
                    model_keys.push(model_key.to_string());
                }
            }
            selection_keys.push((object_name, condition_bits));
        }

        let stats = self.prewarm_exact_w3d_models_blocking(model_keys);
        for (object_name, condition_bits) in selection_keys {
            let _ = self
                .cached_weapon_barrel_counts_for_object_conditions(&object_name, condition_bits);
        }
        stats
    }

    /// Prewarm every model that can carry one of C++'s four barrel bases for
    /// a bounded set of active Object INI identities.
    ///
    /// Unlike [`Self::prewarm_weapon_barrel_topologies_for_object_conditions`],
    /// this scans the finite authored `ConditionState` table instead of only
    /// the state active at map-load time. This matters because a unit can
    /// enter a FIRING/DAMAGED/upgrade state before its first accepted shot;
    /// loading that model from the simulation tick would be the wrong
    /// ownership and latency boundary. The later tick path still performs an
    /// exact current-state selection and accepts only cached W3D models.
    pub fn prewarm_weapon_barrel_topology_models_for_objects<I, S>(
        &mut self,
        object_names: I,
    ) -> ModelPrewarmStats
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut seen_objects = HashSet::new();
        let mut seen_models = HashSet::new();
        let mut model_keys = Vec::new();

        for object_name in object_names {
            let object_name = object_name.as_ref().trim();
            if object_name.is_empty() || !seen_objects.insert(object_name.to_ascii_lowercase()) {
                continue;
            }
            let Some(definition) = self.resolve_object_definition(object_name, None) else {
                continue;
            };

            for module in &definition.draw_modules {
                for state in &module.condition_states {
                    // C++ W3DModelDraw validates its WeaponBarrelInfo against
                    // whichever ModelConditionInfo is current, including a
                    // source-authored TransitionState.  Prewarming a finite
                    // state table is the only safe place to cover that state;
                    // a simulation-tick archive load would be the wrong
                    // ownership boundary.
                    if !state.weapon_bone_bindings.source_fields_valid {
                        continue;
                    }
                    let has_source_base = state.weapon_bone_bindings.slots.iter().any(|slot| {
                        slot.fire_fx_bone_base.is_some()
                            || slot.recoil_bone_base.is_some()
                            || slot.muzzle_flash_bone_base.is_some()
                            || slot.launch_bone_base.is_some()
                    });
                    let crate::assets::AuthoredConditionModel::Named(model_key) = &state.model
                    else {
                        continue;
                    };
                    let model_key = model_key.trim();
                    if has_source_base
                        && !model_key.is_empty()
                        && seen_models.insert(model_key.to_ascii_lowercase())
                    {
                        model_keys.push(model_key.to_string());
                    }
                }
            }
        }

        self.prewarm_exact_w3d_models_blocking(model_keys)
    }
}
