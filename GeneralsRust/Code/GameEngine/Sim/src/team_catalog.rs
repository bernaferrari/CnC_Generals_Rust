//! Team prototype catalog and factory identity allocation.
//!
//! Simulation-owned core of the C++ `TeamFactory` definition table and its two
//! identity counters (`Team.cpp`). Concrete Team instances and their object,
//! script, polygon, and player-notification effects remain host-owned; those
//! effects cross this module only through the explicit host port methods below.

use crate::team::{
    AttitudeType, CreateUnitsInfo, MAX_GENERIC_SCRIPTS, MAX_UNIT_TYPES, TeamPrototype,
    TeamPrototypeID, TeamID,
};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::dict::Dict;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::well_known_keys::{
    key_team_aggressiveness, key_team_all_clear_script, key_team_attack_common_target,
    key_team_auto_reinforce, key_team_avoid_threats, key_team_destroyed_threshold,
    key_team_enemy_sighted_script, key_team_executes_actions_on_create,
    key_team_generic_script_hook, key_team_home, key_team_initial_idle_frames,
    key_team_is_ai_recruitable, key_team_is_base_defense, key_team_is_perimeter_defense,
    key_team_max_instances, key_team_on_create_script, key_team_on_destroyed_script,
    key_team_on_idle_script, key_team_on_unit_destroyed_script, key_team_production_condition,
    key_team_production_priority, key_team_production_priority_failure_decrease,
    key_team_production_priority_success_increase, key_team_reinforcement_origin,
    key_team_starts_full, key_team_transport, key_team_transports_exit,
    key_team_transports_return, key_team_unit_max_count1, key_team_unit_max_count2,
    key_team_unit_max_count3, key_team_unit_max_count4, key_team_unit_max_count5,
    key_team_unit_max_count6, key_team_unit_max_count7, key_team_unit_min_count1,
    key_team_unit_min_count2, key_team_unit_min_count3, key_team_unit_min_count4,
    key_team_unit_min_count5, key_team_unit_min_count6, key_team_unit_min_count7,
    key_team_unit_type1, key_team_unit_type2, key_team_unit_type3, key_team_unit_type4,
    key_team_unit_type5, key_team_unit_type6, key_team_unit_type7,
};
use generals_game_domain::primitives::{Bool, Coord3D, Int};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// Host services needed while admitting or retiring prototype definitions.
///
/// Implementations must be bound to the owning world. The simulation catalog
/// uses this port for terrain waypoint lookup and for the legacy Player-list
/// prototype link; it never selects a process-active world by itself.
pub trait TeamCatalogHost {
    /// C++ `TeamTemplateInfo` home lookup: walk the owning terrain's waypoint
    /// chain and use the last matching location.
    fn team_home_waypoint_location(&mut self, waypoint_name: &str) -> Option<Coord3D>;

    /// Link a prototype onto its owning legacy Player and return that player's
    /// session index. Empty or unknown owners resolve to the neutral player,
    /// matching `TeamFactory::initTeam`.
    fn bind_prototype_to_owning_player(&mut self, prototype: &Arc<TeamPrototype>) -> Option<u32>;

    /// Remove the legacy Player-list link while a definition catalog is reset.
    fn unlink_prototype_from_owning_player(&mut self, prototype: &Arc<TeamPrototype>);

    /// Resolve the owner player used for subsequently constructed Team instances.
    fn controller_for_prototype_owner(&mut self, owner_name: &str) -> Option<u32>;
}

/// Team instance identity allocator owned by one world.
///
/// The Rust runtime exposes the next ID to mint. This is equivalent to the
/// C++ pre-increment counter at construction time while keeping save/restore
/// call sites explicit about which representation they consume.
#[derive(Debug, Clone)]
pub struct TeamIdAllocator {
    next_team_id: TeamID,
}

impl Default for TeamIdAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl TeamIdAllocator {
    pub fn new() -> Self {
        Self { next_team_id: 1 }
    }

    pub fn reset(&mut self) {
        self.next_team_id = 1;
    }

    pub fn next(&self) -> TeamID {
        self.next_team_id
    }

    /// Mint one instance identity. The addition intentionally mirrors the
    /// existing Rust counter operation; ordinary allocation starts at one.
    pub fn mint(&mut self) -> TeamID {
        let id = self.next_team_id;
        self.next_team_id += 1;
        id
    }

    /// Xfer restore writes the counter representation supplied by the archive.
    pub fn set_next(&mut self, next_team_id: TeamID) {
        self.next_team_id = next_team_id;
    }

    pub fn set_next_at_least_one(&mut self, next_team_id: TeamID) {
        self.next_team_id = next_team_id.max(1);
    }

    /// Account for an explicitly admitted identity when computing future IDs.
    pub fn observe_in_use(&mut self, team_id: TeamID) {
        if team_id >= self.next_team_id {
            self.next_team_id = team_id.saturating_add(1);
        }
    }

    /// C++ `TeamFactory::loadPostProcess`: scan every admitted instance after
    /// starting the counter at zero.
    pub fn restore_after_load(&mut self, in_use: impl IntoIterator<Item = TeamID>) {
        self.next_team_id = 0;
        for team_id in in_use {
            self.observe_in_use(team_id);
        }
    }
}

/// Prototype definitions, owner-visitation order, and prototype identity
/// allocation for one world. Team instances are deliberately absent: admitting
/// a concrete Team has object/script effects that remain behind host adapters.
#[derive(Debug)]
pub struct TeamPrototypeCatalog {
    prototypes: FxHashMap<String, Arc<TeamPrototype>>,
    /// Factory-wide prototype admission order; independent of Player list order.
    prototype_order: Vec<String>,
    /// Presence admits an exact session controller, including explicit absence.
    prototype_controllers: FxHashMap<String, Option<u32>>,
    /// C++ Player::m_teamList order, keyed by the receiving session player ID.
    player_prototype_order: FxHashMap<u32, Vec<String>>,
    /// Live (controller, Arc address) pairs for pending generic hooks.
    /// The catalog retains each allocation until replacement invalidates this index.
    player_prototype_membership: OnceLock<FxHashSet<(u32, usize)>>,
    next_prototype_id: TeamPrototypeID,
}

impl Default for TeamPrototypeCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl TeamPrototypeCatalog {
    pub fn new() -> Self {
        Self {
            prototypes: FxHashMap::default(),
            prototype_order: Vec::new(),
            prototype_controllers: FxHashMap::default(),
            player_prototype_order: FxHashMap::default(),
            player_prototype_membership: OnceLock::new(),
            next_prototype_id: 1,
        }
    }

    /// Definition admission for the existing mapless logical save API.
    /// Runtime script caches receive fresh owners through `try_detached_clone`.
    pub fn detached_definition_catalog(&self, names: Option<&[String]>) -> Result<Self, String> {
        let mut candidate = Self::new();
        candidate.prototype_order = self
            .prototype_order
            .iter()
            .filter(|name| names.is_none_or(|names| names.contains(name)))
            .cloned()
            .collect();
        candidate.prototype_controllers = self
            .prototype_controllers
            .iter()
            .filter(|(name, _)| names.is_none_or(|names| names.contains(name)))
            .map(|(name, owner)| (name.clone(), *owner))
            .collect();
        candidate.player_prototype_order = self
            .player_prototype_order
            .iter()
            .filter_map(|(owner, order)| {
                let order = order
                    .iter()
                    .filter(|name| names.is_none_or(|names| names.contains(name)))
                    .cloned()
                    .collect::<Vec<_>>();
                (!order.is_empty()).then_some((*owner, order))
            })
            .collect();
        candidate.next_prototype_id = self.next_prototype_id;
        for (name, definition) in &self.prototypes {
            if names.is_some_and(|names| !names.contains(name)) {
                continue;
            }
            let detached = definition.try_detached_clone()?;
            candidate.prototypes.insert(name.clone(), Arc::new(detached));
        }
        if names.is_some() {
            // A filtered catalog belongs to the incoming save. Outgoing-only
            // IDs must not affect admission of its missing default prototypes.
            candidate.restore_prototype_ids_after_load();
            candidate.next_prototype_id = candidate.next_prototype_id.max(1);
        }
        Ok(candidate)
    }

    fn clear_definitions(&mut self) {
        self.prototypes.clear();
        self.prototype_order.clear();
        self.prototype_controllers.clear();
        self.player_prototype_order.clear();
        self.player_prototype_membership.take();
        self.next_prototype_id = 1;
    }

    /// Retire all definitions. Compatibility definitions that were linked to a
    /// legacy Player are unlinked through the owning host before the table clears.
    pub fn clear_with_host(&mut self, host: &mut dyn TeamCatalogHost) {
        for prototype in self.prototypes.values().filter(|prototype| {
            !self
                .prototype_controllers
                .contains_key(prototype.get_name().as_str())
        }) {
            host.unlink_prototype_from_owning_player(prototype);
        }
        self.clear_definitions();
    }

    /// Admit one authored definition. This is the catalog portion of C++
    /// `TeamFactory::initTeam`; singleton Team construction remains with the
    /// host factory because it executes script actions and creates Team objects.
    pub fn admit_definition(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        is_singleton: Bool,
        dict: Option<&Dict>,
        controller: Option<Option<u32>>,
        host: &mut dyn TeamCatalogHost,
    ) -> Arc<TeamPrototype> {
        let mut prototype = TeamPrototype::new(name.clone());
        prototype.set_owner_name(owner);
        prototype.set_singleton(is_singleton);
        if let Some(dict) = dict {
            apply_template_dict(&mut prototype, dict, host);
        }

        prototype.set_id(self.mint_prototype_id());
        let prototype = Arc::new(prototype);
        self.admit_existing_prototype(prototype.clone());
        if let Some(controller) = controller {
            self.prototype_controllers.insert(name.to_string(), controller);
            for order in self.player_prototype_order.values_mut() {
                order.retain(|candidate| candidate != name.as_str());
            }
            if let Some(controller) = controller {
                self.player_prototype_order
                    .entry(controller)
                    .or_default()
                    .push(name.to_string());
            }
        } else {
            self.prototype_controllers.remove(name.as_str());
            if let Some(owner_id) = host.bind_prototype_to_owning_player(&prototype) {
                for order in self.player_prototype_order.values_mut() {
                    order.retain(|candidate| candidate != name.as_str());
                }
                self.player_prototype_order
                    .entry(owner_id)
                    .or_default()
                    .push(name.to_string());
            }
        }
        prototype
    }

    fn mint_prototype_id(&mut self) -> TeamPrototypeID {
        let id = self.next_prototype_id;
        self.next_prototype_id += 1;
        id
    }

    /// Admit an already constructed prototype handle. This is used by legacy
    /// serialization adapters and focused fixtures; authored admission should
    /// use `admit_definition` so ID allocation stays in this catalog.
    pub fn admit_existing_prototype(&mut self, prototype: Arc<TeamPrototype>) {
        let name = prototype.get_name().to_string();
        if !self.prototypes.contains_key(&name) {
            self.prototype_order.push(name.clone());
        }
        self.player_prototype_membership.take();
        self.prototypes.insert(name, prototype);
    }

    pub fn find_team_prototype(&self, name: &str) -> Option<Arc<TeamPrototype>> {
        self.prototypes.get(name).cloned()
    }

    pub fn contains_prototype(&self, name: &str) -> bool {
        self.prototypes.contains_key(name)
    }

    pub fn prototype_len(&self) -> usize {
        self.prototypes.len()
    }

    pub fn prototype_is_empty(&self) -> bool {
        self.prototypes.is_empty()
    }

    pub fn prototype_names(&self) -> Vec<String> {
        self.prototype_order.clone()
    }

    pub fn find_team_prototype_by_id(&self, id: TeamPrototypeID) -> Option<Arc<TeamPrototype>> {
        for prototype in self.prototypes.values() {
            if prototype.get_id() == id {
                return Some(prototype.clone());
            }
        }
        None
    }

    pub fn list_team_prototypes_in_admission_order(&self) -> Vec<Arc<TeamPrototype>> {
        self.prototype_order
            .iter()
            .filter_map(|name| self.prototypes.get(name).cloned())
            .collect()
    }

    pub fn owned_team_prototypes_for_controller(&self, controller: u32) -> Vec<Arc<TeamPrototype>> {
        self.player_prototype_order
            .get(&controller)
            .into_iter()
            .flatten()
            .filter_map(|name| self.prototypes.get(name).cloned())
            .collect()
    }

    /// Zero-allocation visit of owned prototype names in exact admission order
    /// for `controller` (or explicitly unowned prototypes when `controller` is `None`).
    /// Stops early if `visit` returns `false`.
    pub fn visit_owned_prototype_names(
        &self,
        controller: Option<u32>,
        mut visit: impl FnMut(&str) -> bool,
    ) {
        match controller {
            Some(player) => {
                if let Some(order) = self.player_prototype_order.get(&player) {
                    for name in order {
                        if self.prototypes.contains_key(name) && !visit(name) {
                            break;
                        }
                    }
                }
            }
            None => {
                for name in &self.prototype_order {
                    if self.prototype_controllers.get(name) == Some(&None)
                        && self.prototypes.contains_key(name)
                        && !visit(name)
                    {
                        break;
                    }
                }
            }
        }
    }

    /// Zero-allocation check matching `owned_team_prototypes_for_controller(controller)`
    /// membership for one exact prototype identity.
    pub fn controller_owns_prototype(&self, controller: u32, prototype: &Arc<TeamPrototype>) -> bool {
        let name = prototype.get_name().as_str();
        let Some(current) = self.prototypes.get(name) else {
            return false;
        };
        if !Arc::ptr_eq(current, prototype) {
            return false;
        }
        self.player_prototype_order
            .get(&controller)
            .is_some_and(|order| order.iter().any(|candidate| candidate == name))
    }

    pub fn player_prototype_order_index(&self, controller: u32, name: &str) -> Option<u32> {
        self.player_prototype_order
            .get(&controller)?
            .iter()
            .position(|candidate| candidate == name)
            .and_then(|index| u32::try_from(index).ok())
    }

    /// Restore a complete saved owner visitation catalog. The input has
    /// already been validated against the archive's saved indices.
    pub fn restore_player_prototype_orders(&mut self, entries: &[(String, u32, u32)]) -> bool {
        let mut grouped: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
        for (name, controller, index) in entries {
            if !self.prototypes.contains_key(name) {
                return false;
            }
            grouped.entry(*controller).or_default().push((*index, name.clone()));
        }
        for group in grouped.values_mut() {
            group.sort_by_key(|(index, _)| *index);
            if group
                .iter()
                .enumerate()
                .any(|(expected, (actual, _))| usize::try_from(*actual).ok() != Some(expected))
            {
                return false;
            }
        }
        self.player_prototype_membership.take();
        for order in self.player_prototype_order.values_mut() {
            order.retain(|name| !entries.iter().any(|(saved, _, _)| saved == name));
        }
        for (controller, group) in grouped {
            let mut restored = group.into_iter().map(|(_, name)| name).collect::<Vec<_>>();
            restored.extend(
                self.player_prototype_order
                    .remove(&controller)
                    .unwrap_or_default(),
            );
            self.player_prototype_order.insert(controller, restored);
        }
        for (name, controller, _) in entries {
            self.prototype_controllers.insert(name.clone(), Some(*controller));
        }
        true
    }

    /// Whether a live catalog entry is exactly this prototype handle and is
    /// admitted for the controller's visitation order.
    pub fn owns_prototype_for_controller(&self, controller: u32, prototype: &Arc<TeamPrototype>) -> bool {
        self.player_prototype_membership
            .get_or_init(|| {
                self.player_prototype_order
                    .iter()
                    .flat_map(|(&controller, order)| {
                        order.iter().filter_map(move |name| {
                            let current = self.prototypes.get(name)?;
                            Some((controller, Arc::as_ptr(current).addr()))
                        })
                    })
                    .collect()
            })
            .contains(&(controller, Arc::as_ptr(prototype).addr()))
    }

    /// Whether the live catalog entry is exactly this prototype handle.
    pub fn owns_prototype(&self, prototype: &Arc<TeamPrototype>) -> bool {
        self
            .prototypes
            .get(prototype.get_name().as_str())
            .is_some_and(|current| Arc::ptr_eq(current, prototype))
    }

    /// Restore the saved visitation sequence after validating every identity.
    /// Definitions not included in an older partial capsule retain their order.
    pub fn restore_prototype_admission_order(&mut self, names: &[String]) -> Result<(), String> {
        let mut seen = HashSet::new();
        for name in names {
            if !self.prototypes.contains_key(name) || !seen.insert(name.clone()) {
                return Err(format!("Invalid saved team prototype order entry {name}"));
            }
        }
        let mut order = names.to_vec();
        order.extend(
            self.prototype_order
                .iter()
                .filter(|name| !seen.contains(*name))
                .cloned(),
        );
        self.prototype_order = order;
        Ok(())
    }

    pub fn next_prototype_id(&self) -> TeamPrototypeID {
        self.next_prototype_id
    }

    pub fn set_next_prototype_id(&mut self, next_prototype_id: TeamPrototypeID) {
        self.next_prototype_id = next_prototype_id;
    }

    pub fn set_next_prototype_id_at_least_one(&mut self, next_prototype_id: TeamPrototypeID) {
        self.next_prototype_id = next_prototype_id.max(1);
    }

    /// C++ load-postprocess scan for prototype IDs. Instance IDs are scanned
    /// separately by the host factory because it owns concrete Teams.
    pub fn restore_prototype_ids_after_load(&mut self) {
        self.next_prototype_id = 0;
        for prototype in self.prototypes.values() {
            if prototype.get_id() >= self.next_prototype_id {
                self.next_prototype_id = prototype.get_id().saturating_add(1);
            }
        }
    }

    /// Replace a prototype after xfer mutates template fields stored by value.
    pub fn replace_team_prototype(&mut self, prototype: TeamPrototype) {
        self.admit_existing_prototype(Arc::new(prototype));
    }

    /// Controller-bookkeeping portion of `Team::setControllingPlayer`.
    pub fn transfer_prototype_controller(&mut self, name: &str, controller: u32) -> bool {
        if !self.prototypes.contains_key(name) {
            return false;
        }
        self.player_prototype_membership.take();
        for order in self.player_prototype_order.values_mut() {
            order.retain(|candidate| candidate != name);
        }
        self.player_prototype_order
            .entry(controller)
            .or_default()
            .push(name.to_string());
        self.prototype_controllers.insert(name.to_string(), Some(controller));
        true
    }

    pub fn admitted_prototype_controller(&self, name: &str) -> Option<Option<u32>> {
        self.prototype_controllers.get(name).copied()
    }

    pub fn restore_prototype_controller(&mut self, name: &str, controller: Option<u32>) -> bool {
        if !self.prototypes.contains_key(name) {
            return false;
        }
        self.player_prototype_membership.take();
        for order in self.player_prototype_order.values_mut() {
            order.retain(|candidate| candidate != name);
        }
        self.prototype_controllers.insert(name.to_string(), controller);
        if let Some(controller) = controller {
            self.player_prototype_order
                .entry(controller)
                .or_default()
                .push(name.to_string());
        }
        true
    }

    /// Resolve an effective controller. An explicitly admitted session value
    /// wins; compatibility definitions consult the owning host's Player list.
    pub fn controller_for_prototype_with_host(
        &self,
        prototype: &TeamPrototype,
        host: &mut dyn TeamCatalogHost,
    ) -> Option<u32> {
        if let Some(controller) = self.prototype_controllers.get(prototype.get_name().as_str()) {
            return *controller;
        }
        host.controller_for_prototype_owner(prototype.get_owner_name().as_str())
    }

    /// Adjust production priority for a team prototype at runtime.
    pub fn adjust_team_prototype_priority(&mut self, prototype_name: &str, delta: Int) -> Option<Int> {
        let prototype = self.prototypes.get(prototype_name)?.clone();
        let mut updated = (*prototype).clone();
        let next = updated.get_production_priority().saturating_add(delta);
        updated.set_production_priority(next);
        self.admit_existing_prototype(Arc::new(updated));
        Some(next)
    }

    pub fn increase_team_prototype_priority_for_success(&mut self, prototype_name: &str) -> Option<Int> {
        let prototype = self.prototypes.get(prototype_name)?.clone();
        let mut updated = (*prototype).clone();
        let delta = updated.get_production_priority_success_increase();
        let next = updated.get_production_priority().saturating_add(delta);
        updated.set_production_priority(next);
        self.admit_existing_prototype(Arc::new(updated));
        Some(next)
    }

    pub fn decrease_team_prototype_priority_for_failure(&mut self, prototype_name: &str) -> Option<Int> {
        let prototype = self.prototypes.get(prototype_name)?.clone();
        let mut updated = (*prototype).clone();
        let delta = updated.get_production_priority_failure_decrease();
        let next = updated.get_production_priority().saturating_sub(delta);
        updated.set_production_priority(next);
        self.admit_existing_prototype(Arc::new(updated));
        Some(next)
    }

    pub fn set_team_prototype_attack_priority_name(
        &mut self,
        prototype_name: &str,
        attack_priority_name: &str,
    ) -> bool {
        let Some(prototype) = self.prototypes.get(prototype_name).cloned() else {
            return false;
        };
        let mut updated = (*prototype).clone();
        updated.set_attack_priority_name(AsciiString::from(attack_priority_name));
        self.admit_existing_prototype(Arc::new(updated));
        true
    }
}

fn apply_template_dict(
    prototype: &mut TeamPrototype,
    dict: &Dict,
    host: &mut dyn TeamCatalogHost,
) {
    let unit_type_keys = [
        key_team_unit_type1(),
        key_team_unit_type2(),
        key_team_unit_type3(),
        key_team_unit_type4(),
        key_team_unit_type5(),
        key_team_unit_type6(),
        key_team_unit_type7(),
    ];
    let unit_min_keys = [
        key_team_unit_min_count1(),
        key_team_unit_min_count2(),
        key_team_unit_min_count3(),
        key_team_unit_min_count4(),
        key_team_unit_min_count5(),
        key_team_unit_min_count6(),
        key_team_unit_min_count7(),
    ];
    let unit_max_keys = [
        key_team_unit_max_count1(),
        key_team_unit_max_count2(),
        key_team_unit_max_count3(),
        key_team_unit_max_count4(),
        key_team_unit_max_count5(),
        key_team_unit_max_count6(),
        key_team_unit_max_count7(),
    ];

    for idx in 0..MAX_UNIT_TYPES {
        let type_key = unit_type_keys[idx];
        let min_key = unit_min_keys[idx];
        let max_key = unit_max_keys[idx];

        if dict.get_type(type_key).is_none() || dict.get_type(max_key).is_none() {
            continue;
        }

        let max_units = dict.get_int(max_key);
        if max_units <= 0 {
            continue;
        }
        let min_units = dict.get_int(min_key);
        let template_name = dict.get_ascii_string(type_key);
        if template_name.is_empty() {
            continue;
        }

        prototype.set_units_info(
            idx,
            CreateUnitsInfo {
                min_units,
                max_units,
                unit_thing_name: template_name,
            },
        );
    }

    // C++ Team.cpp:669-679 — teamHome walks the owning terrain's waypoint
    // chain; the last name match sets home location state.
    if dict.get_type(key_team_home()).is_some() {
        let waypoint = dict.get_ascii_string(key_team_home());
        if let Some(loc) = host.team_home_waypoint_location(&waypoint) {
            prototype.set_home_location(loc);
        }
    }

    if dict.get_type(key_team_max_instances()).is_some() {
        prototype.set_max_instances(dict.get_int(key_team_max_instances()));
    }
    if dict.get_type(key_team_production_priority()).is_some() {
        prototype.set_production_priority(dict.get_int(key_team_production_priority()));
    }
    if dict.get_type(key_team_production_priority_success_increase()).is_some() {
        prototype.set_production_priority_success_increase(
            dict.get_int(key_team_production_priority_success_increase()),
        );
    }
    if dict.get_type(key_team_production_priority_failure_decrease()).is_some() {
        prototype.set_production_priority_failure_decrease(
            dict.get_int(key_team_production_priority_failure_decrease()),
        );
    }
    if dict.get_type(key_team_is_ai_recruitable()).is_some() {
        prototype.set_ai_recruitable(dict.get_bool(key_team_is_ai_recruitable()));
    }
    if dict.get_type(key_team_is_base_defense()).is_some() {
        prototype.set_base_defense(dict.get_bool(key_team_is_base_defense()));
    }
    if dict.get_type(key_team_is_perimeter_defense()).is_some() {
        prototype.set_perimeter_defense(dict.get_bool(key_team_is_perimeter_defense()));
    }
    if dict.get_type(key_team_auto_reinforce()).is_some() {
        prototype.set_automatically_reinforce(dict.get_bool(key_team_auto_reinforce()));
    }
    if dict.get_type(key_team_aggressiveness()).is_some() {
        prototype.set_initial_team_attitude(AttitudeType::from_ini(dict.get_int(key_team_aggressiveness())));
    }
    if dict.get_type(key_team_transports_return()).is_some() {
        prototype.set_transports_return(dict.get_bool(key_team_transports_return()));
    }
    if dict.get_type(key_team_avoid_threats()).is_some() {
        prototype.set_avoid_threats(dict.get_bool(key_team_avoid_threats()));
    }
    if dict.get_type(key_team_attack_common_target()).is_some() {
        prototype.set_attack_common_target(dict.get_bool(key_team_attack_common_target()));
    }
    if dict.get_type(key_team_on_create_script()).is_some() {
        prototype.set_script_on_create(dict.get_ascii_string(key_team_on_create_script()).into());
    }
    if dict.get_type(key_team_on_idle_script()).is_some() {
        prototype.set_script_on_idle(dict.get_ascii_string(key_team_on_idle_script()).into());
    }
    if dict.get_type(key_team_initial_idle_frames()).is_some() {
        prototype.set_initial_idle_frames(dict.get_int(key_team_initial_idle_frames()));
    }
    if dict.get_type(key_team_enemy_sighted_script()).is_some() {
        prototype.set_script_on_enemy_sighted(
            dict.get_ascii_string(key_team_enemy_sighted_script()).into(),
        );
    }
    if dict.get_type(key_team_all_clear_script()).is_some() {
        prototype.set_script_on_all_clear(dict.get_ascii_string(key_team_all_clear_script()).into());
    }
    if dict.get_type(key_team_on_destroyed_script()).is_some() {
        prototype.set_script_on_destroyed(dict.get_ascii_string(key_team_on_destroyed_script()).into());
    }
    if dict.get_type(key_team_destroyed_threshold()).is_some() {
        prototype.set_destroyed_threshold(dict.get_real(key_team_destroyed_threshold()));
    }
    if dict.get_type(key_team_on_unit_destroyed_script()).is_some() {
        prototype.set_script_on_unit_destroyed(
            dict.get_ascii_string(key_team_on_unit_destroyed_script()).into(),
        );
    }
    if dict.get_type(key_team_production_condition()).is_some() {
        prototype.set_production_condition(dict.get_ascii_string(key_team_production_condition()).into());
    }
    if dict.get_type(key_team_executes_actions_on_create()).is_some() {
        prototype.set_execute_actions_on_create(dict.get_bool(key_team_executes_actions_on_create()));
    }

    let generic_base = NameKeyGenerator::key_to_name(key_team_generic_script_hook()).unwrap_or_default();
    for idx in 0..MAX_GENERIC_SCRIPTS {
        let key_name = format!("{}{}", generic_base, idx);
        let key = NameKeyGenerator::name_to_key(&key_name);
        if dict.get_type(key).is_some() {
            prototype.set_generic_script(idx, dict.get_ascii_string(key).into());
        } else {
            prototype.set_generic_script(idx, String::new().into());
        }
    }

    if dict.get_type(key_team_transport()).is_some() {
        prototype.set_transport_unit_type(dict.get_ascii_string(key_team_transport()).into());
    }
    if dict.get_type(key_team_reinforcement_origin()).is_some() {
        prototype.set_start_reinforce_waypoint(
            dict.get_ascii_string(key_team_reinforcement_origin()).into(),
        );
    }
    if dict.get_type(key_team_starts_full()).is_some() {
        prototype.set_team_starts_full(dict.get_bool(key_team_starts_full()));
    }
    if dict.get_type(key_team_transports_exit()).is_some() {
        prototype.set_transports_exit(dict.get_bool(key_team_transports_exit()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NullHost;
    impl TeamCatalogHost for NullHost {
        fn team_home_waypoint_location(&mut self, _: &str) -> Option<Coord3D> {
            None
        }
        fn bind_prototype_to_owning_player(&mut self, _: &Arc<TeamPrototype>) -> Option<u32> {
            None
        }
        fn unlink_prototype_from_owning_player(&mut self, _: &Arc<TeamPrototype>) {}
        fn controller_for_prototype_owner(&mut self, _: &str) -> Option<u32> {
            None
        }
    }

    #[test]
    fn identity_allocators_mint_observe_and_scan_independent_instances() {
        let mut team_ids = TeamIdAllocator::new();
        assert_eq!(team_ids.mint(), 1);
        assert_eq!(team_ids.mint(), 2);
        team_ids.observe_in_use(41);
        assert_eq!(team_ids.mint(), 42);
        team_ids.restore_after_load([7, 3, 41]);
        assert_eq!(team_ids.next(), 42);

        let mut first = TeamPrototypeCatalog::new();
        let mut peer = TeamPrototypeCatalog::new();
        let first_proto = first.admit_definition(
            "Shared".into(),
            "Owner".into(),
            false,
            None,
            Some(Some(7)),
            &mut NullHost,
        );
        let peer_proto = peer.admit_definition(
            "Shared".into(),
            "Owner".into(),
            false,
            None,
            Some(Some(7)),
            &mut NullHost,
        );
        assert_eq!(first_proto.get_id(), 1);
        assert_eq!(peer_proto.get_id(), 1);
        assert_eq!(first.next_prototype_id(), 2);
        assert_eq!(peer.next_prototype_id(), 2);
        first.restore_prototype_ids_after_load();
        assert_eq!(first.next_prototype_id(), 2);
        assert_eq!(peer.next_prototype_id(), 2);
    }

    #[test]
    fn catalog_preserves_admission_owner_order_and_detached_runtime_isolation() {
        let mut catalog = TeamPrototypeCatalog::new();
        catalog.admit_definition("Zulu".into(), "Owner".into(), false, None, Some(Some(7)), &mut NullHost);
        catalog.admit_definition("Alpha".into(), "Owner".into(), false, None, Some(Some(7)), &mut NullHost);
        catalog.admit_definition("Other".into(), "Owner".into(), false, None, Some(Some(8)), &mut NullHost);
        assert_eq!(catalog.prototype_names(), ["Zulu", "Alpha", "Other"]);
        assert_eq!(
            catalog
                .owned_team_prototypes_for_controller(7)
                .iter()
                .map(|prototype| prototype.get_name().to_string())
                .collect::<Vec<_>>(),
            ["Zulu", "Alpha"]
        );
        catalog
            .restore_prototype_admission_order(&["Alpha".into(), "Zulu".into(), "Other".into()])
            .unwrap();
        assert_eq!(catalog.prototype_names(), ["Alpha", "Zulu", "Other"]);
        assert!(catalog.restore_player_prototype_orders(&[
            ("Alpha".into(), 7, 0),
            ("Zulu".into(), 7, 1),
        ]));
        assert_eq!(
            catalog
                .owned_team_prototypes_for_controller(7)
                .iter()
                .map(|prototype| prototype.get_name().to_string())
                .collect::<Vec<_>>(),
            ["Alpha", "Zulu"]
        );
        let detached = catalog.detached_definition_catalog(None).unwrap();
        assert_eq!(detached.prototype_names(), catalog.prototype_names());
        assert_eq!(detached.next_prototype_id(), catalog.next_prototype_id());
    }

    #[test]
    fn generic_membership_tracks_transfers_replacements_and_restore() {
        let mut catalog = TeamPrototypeCatalog::new();
        let first = catalog.admit_definition(
            "Scout".into(), "Owner".into(), false, None, Some(Some(7)), &mut NullHost,
        );
        assert!(catalog.owns_prototype_for_controller(7, &first));
        assert!(catalog.transfer_prototype_controller("Scout", 8));
        assert!(!catalog.owns_prototype_for_controller(7, &first));
        assert!(catalog.owns_prototype_for_controller(8, &first));

        catalog.adjust_team_prototype_priority("Scout", 1).unwrap();
        assert!(!catalog.owns_prototype_for_controller(8, &first));
        let current = catalog.owned_team_prototypes_for_controller(8).pop().unwrap();
        assert!(catalog.owns_prototype_for_controller(8, &current));
        assert!(catalog.restore_player_prototype_orders(&[("Scout".into(), 5, 0)]));
        assert!(!catalog.owns_prototype_for_controller(8, &current));
        assert!(catalog.owns_prototype_for_controller(5, &current));

        assert!(catalog.restore_prototype_controller("Scout", None));
        assert!(!catalog.owns_prototype_for_controller(5, &current));
        catalog.clear_with_host(&mut NullHost);
        assert!(!catalog.owns_prototype_for_controller(5, &current));
    }
}
