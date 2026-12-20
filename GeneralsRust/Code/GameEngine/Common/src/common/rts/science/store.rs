use super::super::{AsciiString, NameKeyType};
use super::*;
use std::collections::HashMap;
use std::path::PathBuf;

use thiserror::Error;

use crate::common::name_key_generator::{NameKeyGenerator, NameKeyNamespace};
use crate::common::system::subsystem_interface::SubsystemError;

/// Science information structure
#[derive(Debug, Clone)]
pub struct ScienceInfo {
    /// The science type identifier
    pub science: ScienceType,
    /// Internal name of the science
    pub name: String,
    /// Display name for UI
    pub display_name: String,
    /// Description text
    pub description: String,
    /// Prerequisite sciences required
    pub prereq_sciences: Vec<ScienceType>,
    /// Root sciences (ultimate prerequisites)
    pub root_sciences: Vec<ScienceType>,
    /// Cost in science purchase points
    pub science_purchase_point_cost: i32,
    /// Whether this science can be granted (vs purchased)
    pub grantable: bool,
    /// Map.ini / `INI_LOAD_CREATE_OVERRIDES` stacked instance (`Overridable`).
    is_override: bool,
    /// Next override in the C++ `Overridable` chain. Lookups use the final node.
    next_override: Option<Box<ScienceInfo>>,
}

impl ScienceInfo {
    /// Create a new ScienceInfo with default values
    ///
    /// Matches C++ Science.h lines 43-47 default constructor:
    /// - m_sciencePurchasePointCost: 0 (means "cannot be purchased")
    /// - m_grantable: true (can be granted by game events)
    pub fn new<S: Into<String>>(science: ScienceType, name: S) -> Self {
        Self {
            science,
            name: name.into(),
            display_name: String::new(),
            description: String::new(),
            prereq_sciences: Vec::new(),
            root_sciences: Vec::new(),
            science_purchase_point_cost: 0, // C++ default: 0 means "not purchasable"
            grantable: true,                // C++ default: true
            is_override: false,
            next_override: None,
        }
    }

    /// Add root sciences to the provided vector
    ///
    /// If this science has no prerequisites, it's a root science.
    /// Otherwise, add the root sciences of all prerequisites.
    ///
    /// Matches C++ Science.cpp lines 102-120: ScienceInfo::addRootSciences
    /// Recursively traverses prerequisite tree to find base sciences.
    pub fn add_root_sciences(&self, roots: &mut Vec<ScienceType>, science_store: &ScienceStore) {
        // C++ Science.cpp:104-108 - If no prereqs, we're a root
        if self.prereq_sciences.is_empty() {
            // This is a root science
            if !roots.contains(&self.science) {
                roots.push(self.science);
            }
        } else {
            // C++ Science.cpp:110-119 - Otherwise, add roots of all prereqs
            // Add roots of all prerequisites
            for &prereq in &self.prereq_sciences {
                if let Some(prereq_info) = science_store.find_science_info(prereq) {
                    prereq_info.add_root_sciences(roots, science_store);
                }
            }
        }
    }

    /// C++ `Overridable::markAsOverride`.
    pub fn mark_as_override(&mut self) {
        self.is_override = true;
    }

    /// C++ `Overridable::isOverride`.
    pub fn is_override(&self) -> bool {
        self.is_override
    }

    /// C++ `Overridable::getFinalOverride`.
    pub fn get_final_override(&self) -> &ScienceInfo {
        match &self.next_override {
            Some(next) => next.get_final_override(),
            None => self,
        }
    }

    /// Mutable final override (for stacking a new map.ini instance).
    pub fn get_final_override_mut(&mut self) -> &mut ScienceInfo {
        if self.next_override.is_some() {
            match self.next_override.as_mut() {
                Some(next) => next.get_final_override_mut(),
                None => unreachable!("checked next_override.is_some()"),
            }
        } else {
            self
        }
    }

    /// C++ `Overridable::deleteOverrides` — drop stacked map.ini copies.
    pub fn delete_overrides(&mut self) {
        self.next_override = None;
    }

    fn apply_definition(
        &mut self,
        def: &mut ScienceDefinition,
        prereq_sciences: Option<Vec<ScienceType>>,
    ) {
        if let Some(display_name) = def.display_name.take() {
            self.display_name = display_name;
        }
        if let Some(description) = def.description.take() {
            self.description = description;
        }
        if let Some(prereq_sciences) = prereq_sciences {
            self.prereq_sciences = prereq_sciences;
        }
        if let Some(cost) = def.cost {
            self.science_purchase_point_cost = cost;
        }
        if let Some(grantable) = def.grantable {
            self.grantable = grantable;
        }
    }
}

/// Science store - manages all available sciences
#[derive(Debug, Clone)]
pub struct ScienceStore {
    /// Map of science type to science information
    sciences: HashMap<ScienceType, ScienceInfo>,
    /// Sciences in C++ `m_sciences` insertion order.
    science_order: Vec<ScienceType>,
    /// Internal-name key to science type mapping for quick lookups
    name_to_science: HashMap<NameKeyType, ScienceType>,
    /// A native application's names travel with its definitions, including
    /// names referenced before their Science block. Standalone compatibility
    /// stores may still use the old thread-local name registry.
    owned_names: Option<NameKeyNamespace>,
}

/// Frozen names from the application science owner, not the module namespace.
#[derive(Debug, Clone)]
pub struct ScienceNameFacts {
    definitions: ScienceStore,
    by_name: HashMap<String, ScienceType>,
    by_id: HashMap<ScienceType, String>,
}
impl Default for ScienceNameFacts {
    fn default() -> Self {
        Self {
            definitions: ScienceStore::new_owned(),
            by_name: HashMap::new(),
            by_id: HashMap::new(),
        }
    }
}
impl ScienceNameFacts {
    pub fn from_store(store: &ScienceStore) -> Self {
        let mut facts = Self {
            definitions: store.clone(),
            by_name: HashMap::new(),
            by_id: HashMap::new(),
        };
        for (&id, row) in store.iter() {
            facts.by_name.insert(row.name.clone(), id);
            facts.by_id.insert(id, row.name.clone());
        }
        facts
    }
    /// Full effective immutable definitions from the same admission as names.
    pub fn definitions(&self) -> &ScienceStore {
        &self.definitions
    }
    pub fn science(&self, name: &str) -> Option<ScienceType> {
        self.by_name.get(name).copied()
    }
    pub fn name(&self, id: ScienceType) -> Option<&str> {
        self.by_id.get(&id).map(String::as_str)
    }
}

/// Minimal interface required for science prerequisite checks.
pub trait ScienceAccess {
    fn has_science(&self, science: ScienceType) -> bool;
}

/// Intermediate representation parsed from Science INI files.
#[derive(Debug, Clone, Default)]
pub struct ScienceDefinition {
    pub name: AsciiString,
    pub display_name: Option<AsciiString>,
    pub description: Option<AsciiString>,
    pub prereq_names: Option<Vec<AsciiString>>,
    pub cost: Option<i32>,
    pub grantable: Option<bool>,
}

/// Errors that can occur while loading science data.
#[derive(Debug, Error)]
pub enum ScienceLoadError {
    #[error("I/O error while reading '{path:?}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Parse error in '{path:?}' at line {line}: {message}")]
    Parse {
        path: PathBuf,
        line: usize,
        message: String,
    },
}

impl From<ScienceLoadError> for SubsystemError {
    fn from(value: ScienceLoadError) -> Self {
        match value {
            ScienceLoadError::Io { path, source } => SubsystemError::ResourceError(format!(
                "Failed to read science file {:?}: {}",
                path, source
            )),
            ScienceLoadError::Parse {
                path,
                line,
                message,
            } => SubsystemError::InitializationFailed(format!(
                "Error parsing {:?} at line {}: {}",
                path, line, message
            )),
        }
    }
}

impl ScienceStore {
    pub fn new() -> Self {
        Self {
            sciences: HashMap::new(),
            science_order: Vec::new(),
            name_to_science: HashMap::new(),
            owned_names: None,
        }
    }

    /// Build identities in this store instead of publishing to a thread-local
    /// name registry. Cloning retains the namespace for map overrides.
    pub fn new_owned() -> Self {
        Self {
            owned_names: Some(NameKeyNamespace::new()),
            ..Self::new()
        }
    }

    fn intern_name(&mut self, name: &str) -> NameKeyType {
        match &mut self.owned_names {
            Some(names) => names.name_to_key(name),
            None => NameKeyGenerator::name_to_key(name),
        }
    }

    /// Initialize the science store
    ///
    /// Matches C++ Science.cpp lines 21-25: ScienceStore::init
    /// Clears all sciences to prepare for fresh loading.
    pub fn init(&mut self) {
        self.sciences.clear();
        self.science_order.clear();
        self.name_to_science.clear();
    }

    /// Reset the science store (clear overrides)
    ///
    /// Matches C++ Science.cpp lines 45-64: ScienceStore::reset
    /// Pops `INI_LOAD_CREATE_OVERRIDES` instances via `deleteOverrides()`.
    /// Map-only sciences (base marked override, no Science.ini entry) are removed.
    pub fn reset(&mut self) {
        self.sciences.retain(|_, info| {
            info.delete_overrides();
            !info.is_override()
        });
        self.science_order
            .retain(|science| self.sciences.contains_key(science));
        self.name_to_science
            .retain(|_, science| self.sciences.contains_key(science));
    }

    /// Resolve a definition against the receiving namespace without interning
    /// unknown names or consulting the ambient Common service.
    pub fn science_id_in_namespace(&self, name: &str, names: &NameKeyNamespace) -> ScienceType {
        let namespace = self.owned_names.as_ref().unwrap_or(names);
        namespace.key_for_name(name)
            .and_then(|key| self.name_to_science.get(&key).copied())
            .unwrap_or(SCIENCE_INVALID)
    }

    /// Get science type from internal name
    ///
    /// Matches C++ Science.cpp lines 67-74: getScienceFromInternalName
    /// Converts a string name (like "SCIENCE_PaladinTank") to a ScienceType key.
    pub fn get_science_from_internal_name(&self, name: &str) -> ScienceType {
        if name.is_empty() {
            return SCIENCE_INVALID;
        }

        let key = match &self.owned_names {
            Some(names) => match names.key_for_name(name) {
                Some(key) => key,
                None => return SCIENCE_INVALID,
            },
            None => NameKeyGenerator::name_to_key(name),
        };
        self.name_to_science
            .get(&key)
            .copied()
            .unwrap_or(SCIENCE_INVALID)
    }

    /// Get internal name for science type
    ///
    /// Matches C++ Science.cpp lines 77-83: getInternalNameForScience
    /// Converts a ScienceType back to its string name.
    pub fn get_internal_name_for_science(&self, science: ScienceType) -> AsciiString {
        self.sciences
            .get(&science)
            .map(|info| info.name.clone())
            .unwrap_or_default()
    }

    /// Find science information by type
    ///
    /// Matches C++ Science.cpp lines 124-135: findScienceInfo
    /// Internal helper to locate ScienceInfo by ScienceType.
    pub fn find_science_info(&self, science: ScienceType) -> Option<&ScienceInfo> {
        self.sciences
            .get(&science)
            .map(ScienceInfo::get_final_override)
    }

    /// Add a science to the store
    pub fn add_science(&mut self, mut info: ScienceInfo) {
        // Ensure internal identifier matches canonical hash if one was not provided
        if info.science == SCIENCE_INVALID {
            info.science = self.intern_name(&info.name) as ScienceType;
        } else if let Some(names) = &mut self.owned_names {
            // Explicit fixture/adapter identities cannot steal an identity that
            // another admitted name already owns.
            if !names.bind_existing_key(&info.name, info.science as NameKeyType) {
                info.science = names.name_to_key(&info.name) as ScienceType;
            }
        }

        // Calculate root sciences
        let mut roots = Vec::new();
        info.add_root_sciences(&mut roots, self);
        info.root_sciences = roots;

        // Add to mappings
        let key = self.intern_name(&info.name);
        self.name_to_science.insert(key, info.science);
        if !self.sciences.contains_key(&info.science) {
            self.science_order.push(info.science);
        }
        self.sciences.insert(info.science, info);
    }

    /// Merge or insert a science definition originating from INI data.
    pub fn ingest_definition(&mut self, def: ScienceDefinition) {
        self.ingest_definition_mode(def, false);
    }

    /// Ingest a science definition, stacking a C++-style override when requested.
    pub fn ingest_definition_mode(&mut self, mut def: ScienceDefinition, is_override: bool) {
        let science = self.intern_name(&def.name) as ScienceType;
        let prereq_sciences = def.prereq_names.take().map(|names| {
            names
                .into_iter()
                .map(|name| self.intern_name(&name) as ScienceType)
                .collect()
        });

        if is_override {
            if let Some(base) = self.sciences.get_mut(&science) {
                let mut stacked = base.get_final_override().clone();
                stacked.next_override = None;
                stacked.apply_definition(&mut def, prereq_sciences);
                stacked.mark_as_override();
                base.get_final_override_mut().next_override = Some(Box::new(stacked));
            } else {
                let mut info = ScienceInfo::new(science, def.name.clone());
                info.apply_definition(&mut def, prereq_sciences);
                info.mark_as_override();
                let key = self.intern_name(&info.name);
                self.name_to_science.insert(key, science);
                self.science_order.push(science);
                self.sciences.insert(science, info);
            }
            return;
        }

        let is_new_science = !self.sciences.contains_key(&science);
        let mut info = self
            .sciences
            .remove(&science)
            .unwrap_or_else(|| ScienceInfo::new(science, def.name.clone()));
        info.apply_definition(&mut def, prereq_sciences);
        let key = self.intern_name(&info.name);
        self.name_to_science.insert(key, science);
        if is_new_science {
            self.science_order.push(science);
        }
        self.sciences.insert(science, info);
    }

    /// Recompute root-science caches after bulk updates.
    /// C++ Science.cpp:163-208: overrides copy the prior `m_rootSciences` and
    /// `addRootSciences` appends without clearing, unioning old and new roots.
    pub fn rebuild_root_sciences(&mut self) {
        let keys = self.science_order.clone();
        for science in keys {
            let mut roots = self
                .find_science_info(science)
                .map(|info| info.get_final_override().root_sciences.clone())
                .unwrap_or_default();

            if let Some(info) = self.find_science_info(science) {
                info.add_root_sciences(&mut roots, self);
            }

            roots.sort();
            roots.dedup();

            if let Some(info) = self.sciences.get_mut(&science) {
                info.get_final_override_mut().root_sciences = roots;
            }
        }
    }

    /// Get science purchase cost
    ///
    /// Matches C++ Science.cpp lines 213-224: getSciencePurchaseCost
    /// Returns 0 if science is invalid or not purchasable.
    pub fn get_science_purchase_cost(&self, science: ScienceType) -> i32 {
        self.find_science_info(science)
            .map(|info| info.science_purchase_point_cost)
            .unwrap_or(0)
    }

    /// Check if science is grantable
    ///
    /// Matches C++ Science.cpp lines 227-238: isScienceGrantable
    /// Returns whether this science can be granted to a player.
    pub fn is_science_grantable(&self, science: ScienceType) -> bool {
        self.find_science_info(science)
            .map(|info| info.grantable)
            .unwrap_or(false)
    }

    /// Get name and description for a science
    ///
    /// Matches C++ Science.cpp lines 241-254: getNameAndDescription
    /// Returns display name and description for UI display.
    pub fn get_name_and_description(&self, science: ScienceType) -> Option<(String, String)> {
        self.find_science_info(science)
            .map(|info| (info.display_name.clone(), info.description.clone()))
    }

    /// Check if player has prerequisites for a science
    ///
    /// Matches C++ Science.cpp lines 257-275: playerHasPrereqsForScience
    /// Verifies player owns ALL direct prerequisites for this science.
    pub fn player_has_prereqs_for_science<A>(&self, player: &A, science: ScienceType) -> bool
    where
        A: ScienceAccess,
    {
        if let Some(info) = self.find_science_info(science) {
            // C++ Science.cpp:262-268 - Check each prereq
            for &prereq in &info.prereq_sciences {
                if !player.has_science(prereq) {
                    return false;
                }
            }
            true
        } else {
            false
        }
    }

    /// Check if player has root prerequisites for a science
    ///
    /// Matches C++ Science.cpp lines 278-296: playerHasRootPrereqsForScience
    /// Verifies player owns ALL ultimate root prerequisites.
    /// This is used to determine if science is "potentially purchasable" vs "never accessible".
    pub fn player_has_root_prereqs_for_science(
        &self,
        player: &impl ScienceAccess,
        science: ScienceType,
    ) -> bool {
        if let Some(info) = self.find_science_info(science) {
            // C++ Science.cpp:283-289 - Check each root prereq
            for &root in &info.root_sciences {
                if !player.has_science(root) {
                    return false;
                }
            }
            true
        } else {
            false
        }
    }

    /// Get purchasable sciences for a player
    ///
    /// Matches C++ Science.cpp lines 299-329: getPurchasableSciences
    /// Returns two lists:
    /// - purchasable: Sciences player can buy RIGHT NOW (has prereqs)
    /// - potentially_purchasable: Sciences player MIGHT buy later (has root prereqs but missing intermediate)
    pub fn get_purchasable_sciences(
        &self,
        player: &impl ScienceAccess,
    ) -> (Vec<ScienceType>, Vec<ScienceType>) {
        let mut purchasable = Vec::new();
        let mut potentially_purchasable = Vec::new();

        // C++ Science.cpp:305-328 - Iterate all sciences
        for &science in &self.science_order {
            let Some(info) = self.find_science_info(science) else {
                continue;
            };

            // C++ Science.cpp:309-313 - Skip if not purchasable (cost == 0)
            if info.science_purchase_point_cost == 0 {
                continue;
            }

            // C++ Science.cpp:315-318 - Skip if already owned
            if player.has_science(science) {
                continue;
            }

            // C++ Science.cpp:320-327 - Categorize by prereqs
            if self.player_has_prereqs_for_science(player, science) {
                purchasable.push(science);
            } else if self.player_has_root_prereqs_for_science(player, science) {
                potentially_purchasable.push(science);
            }
        }

        (purchasable, potentially_purchasable)
    }

    /// Check if a science type is valid
    ///
    /// Matches C++ Science.cpp lines 348-352: isValidScience
    /// Returns true if this science is defined in the store.
    pub fn is_valid_science(&self, science: ScienceType) -> bool {
        self.sciences.contains_key(&science)
    }

    /// Get all science names (for WorldBuilder)
    ///
    /// Matches C++ Science.cpp lines 89-99: friend_getScienceNames
    /// Returns list of all known science names. Used by WorldBuilder for editing.
    /// NOTE: Don't use this in RTS runtime code!
    pub fn get_science_names(&self) -> Vec<String> {
        self.science_order
            .iter()
            .filter_map(|science| self.find_science_info(*science))
            .map(|info| info.name.clone())
            .collect()
    }

    /// Get number of sciences
    pub fn get_science_count(&self) -> usize {
        self.sciences.len()
    }

    /// Returns true when no sciences have been registered yet.
    pub fn is_empty(&self) -> bool {
        self.sciences.is_empty()
    }

    /// Iterates over the science definitions currently resident in the store.
    pub fn iter(&self) -> impl Iterator<Item = (&ScienceType, &ScienceInfo)> {
        self.science_order
            .iter()
            .filter_map(|science| self.find_science_info(*science).map(|info| (science, info)))
    }
}

impl Default for ScienceStore {
    fn default() -> Self {
        Self::new()
    }
}
