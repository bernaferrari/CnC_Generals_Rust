//! Crate System Module
//!
//! FILE: crate_system.rs
//! Author: Graham Smallwood Feb 2002 (C++), converted to Rust
//! Desc: System responsible for Crates as code objects - ini, new/delete etc
//!
//! This module manages crate templates that define the conditions and types of crates
//! that can be created in the game. It matches the C++ CrateSystem implementation.
//!
//! C++ locations:
//!   - Include/GameLogic/CrateSystem.h
//!   - Source/GameLogic/System/CrateSystem.cpp

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::common::science::{SCIENCE_INVALID, ScienceType};
use crate::common::{kind_of_indices, kindof_from_name};
use game_engine::common::ini::ParsedCrateSystem;
use game_engine::common::system::kind_of::KIND_OF_BIT_NAMES;
use generals_sim::crate_drop::{CrateTemplate, veterancy_level_from_ini_name};

// ---------------------------------------------------------------------------
// CrateSystem
// ---------------------------------------------------------------------------

/// Crate System - subsystem responsible for managing crate templates.
/// Matches C++ `CrateSystem` class (SubsystemInterface).
///
/// The C++ CrateSystem is a singleton (`TheCrateSystem`) registered as a
/// subsystem.  The Rust version exposes the same lookup / registration API
/// behind a lazy-static global.
pub struct CrateSystem {
    /// Map of template name -> template (fast lookup).
    templates: HashMap<String, CrateTemplate>,

    /// Ordered list of template names, mirroring C++ `m_crateTemplateVector`.
    /// Used for iteration in the same order templates were registered.
    template_order: Vec<String>,
}

impl CrateSystem {
    /// Create a new crate system.
    /// Matches C++ `CrateSystem::CrateSystem()`
    pub fn new() -> Self {
        Self {
            templates: HashMap::new(),
            template_order: Vec::new(),
        }
    }

    /// Initialize the crate system (calls reset).
    /// Matches C++ `CrateSystem::init()`
    pub fn init(&mut self) {
        self.reset();
    }

    /// Reset the system. Removes override templates while keeping base
    /// definitions intact, mirroring C++ `reset()`.
    pub fn reset(&mut self) {
        // C++ reset: iterate vector, call deleteOverrides, erase base entries
        // that were themselves overrides. We keep non-override entries.
        let mut to_remove = Vec::new();
        for name in &self.template_order {
            if let Some(tmpl) = self.templates.get(name) {
                if tmpl.is_override {
                    to_remove.push(name.clone());
                }
            }
        }
        for name in &to_remove {
            self.templates.remove(name);
            self.template_order.retain(|n| n != name);
        }
    }

    /// Update is a no-op (matches C++ `void update(){}`)
    pub fn update(&mut self) {}

    // ---- Lookup -----------------------------------------------------------

    /// Find a crate template by name (immutable).
    /// Matches C++ `CrateSystem::findCrateTemplate`
    pub fn find_crate_template(&self, name: &str) -> Option<&CrateTemplate> {
        self.templates.get(name)
    }

    /// Find a crate template by name (mutable).
    /// Matches C++ `CrateSystem::friend_findCrateTemplate`
    pub fn find_crate_template_mut(&mut self, name: &str) -> Option<&mut CrateTemplate> {
        self.templates.get_mut(name)
    }

    /// Host residual lookup: CrateData names are compared case-insensitively.
    pub fn find_crate_template_ci(&self, name: &str) -> Option<&CrateTemplate> {
        if let Some(found) = self.templates.get(name) {
            return Some(found);
        }
        self.templates
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, tmpl)| tmpl)
    }

    // ---- Registration ------------------------------------------------------

    /// Create a new crate template. If a "DefaultCrate" template exists, its
    /// fields are copied into the new template first (C++ parity).
    /// Matches C++ `CrateSystem::newCrateTemplate`
    pub fn new_crate_template(&mut self, name: String) -> &mut CrateTemplate {
        let mut template = CrateTemplate::new(name.clone());

        // C++: copy from DefaultCrate if present
        if let Some(default) = self.templates.get("DefaultCrate") {
            template.copy_from(default);
        }

        template.name = name.clone();
        self.template_order.push(name.clone());
        match self.templates.entry(name) {
            std::collections::hash_map::Entry::Occupied(mut occupied) => {
                occupied.insert(template);
                occupied.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(vacant) => vacant.insert(template),
        }
    }

    /// Create a new crate template override based on an existing entry.
    /// Matches C++ `CrateSystem::newCrateTemplateOverride`
    pub fn new_crate_template_override(&mut self, name: &str) -> Option<&mut CrateTemplate> {
        let existing = self.templates.get(name)?.clone();
        let mut override_tmpl = existing;
        override_tmpl.is_override = true;

        self.templates.insert(name.to_string(), override_tmpl);
        self.template_order.push(name.to_string());
        self.templates.get_mut(name)
    }

    /// Register a pre-built template (inserts if name doesn't already exist).
    /// Matches the spirit of C++ push_back into the vector.
    pub fn register_template(&mut self, template: CrateTemplate) {
        let name = template.name.clone();
        if !self.templates.contains_key(&name) {
            self.template_order.push(name.clone());
        }
        self.templates.insert(name, template);
    }

    /// Feed `ParsedCrateSystem` (Crate.ini) into the live leftover CrateSystem.
    pub fn import_from_parsed(&mut self, parsed: &ParsedCrateSystem) {
        for tmpl in parsed.iter() {
            self.register_template(CrateTemplate::from_parsed_with_science(
                tmpl,
                parse_science_type,
            ));
        }
    }

    /// Insert template (C++ semantics: first one wins unless explicitly overriding).
    pub fn insert_template(&mut self, template: CrateTemplate) {
        self.register_template(template);
    }

    // ---- Utilities ---------------------------------------------------------

    /// Check if a template exists.
    pub fn has_template(&self, name: &str) -> bool {
        self.templates.contains_key(name)
    }

    /// Get the number of templates.
    pub fn get_template_count(&self) -> usize {
        self.templates.len()
    }

    /// Get all template names in registration order.
    pub fn get_template_names(&self) -> &[String] {
        &self.template_order
    }

    /// Iterate over all templates (in registration order).
    pub fn templates(&self) -> impl Iterator<Item = &CrateTemplate> {
        self.template_order
            .iter()
            .filter_map(|name| self.templates.get(name))
    }

    /// Remove a template by name.
    pub fn remove_template(&mut self, name: &str) -> bool {
        if self.templates.remove(name).is_some() {
            self.template_order.retain(|n| n != name);
            true
        } else {
            false
        }
    }
}

impl Default for CrateSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for CrateSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrateSystem")
            .field("template_count", &self.templates.len())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Global singleton
// ---------------------------------------------------------------------------

/// The published world's crate system (C++ `TheCrateSystem`), seeded from
/// the parsed INI definitions on first use.
pub fn get_crate_system() -> Arc<RwLock<CrateSystem>> {
    let crates = Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .crates,
    );
    sync_runtime_crate_system_from_parsed(&crates);
    crates
}

fn sync_runtime_crate_system_from_parsed(crates: &RwLock<CrateSystem>) {
    {
        let Ok(runtime) = crates.read() else {
            return;
        };
        if runtime.get_template_count() > 0 {
            return;
        }
    }
    let Some(parsed) = game_engine::common::ini::get_crate_system() else {
        return;
    };
    let parsed_guard = parsed.read();
    if parsed_guard.is_empty() {
        return;
    }

    let Ok(mut runtime) = crates.write() else {
        return;
    };
    if runtime.get_template_count() > 0 {
        return;
    }
    runtime.import_from_parsed(&parsed_guard);
}

// ---------------------------------------------------------------------------
// INI Field Parsing
// ---------------------------------------------------------------------------

/// Parse a `CrateData` block from INI.
/// Matches C++ `CrateSystem::parseCrateTemplateDefinition`
///
/// Expected INI format:
/// ```ini
/// CrateData CrateTemplateName
///   CreationChance = 0.3           % Real
///   VeterancyLevel = Veteran       % VeterancyLevel name
///   KilledByType = INFANTRY        % KindOf bitmask
///   KillerScience = ScienceName    % ScienceType
///   CrateObject CrateObjName 0.5  % name + chance (repeating)
///   OwnedByMaker = yes             % Bool
/// End
/// ```
pub fn parse_crate_template_definition(
    ini: &mut game_engine::common::ini::INI,
) -> Result<(), game_engine::common::ini::INIError> {
    use game_engine::common::ini::INIResult;

    // Read the crate template name token
    let name = ini
        .get_next_value_token()
        .ok_or(game_engine::common::ini::INIError::InvalidData)?;

    let system = get_crate_system();
    let mut system_guard = system
        .write()
        .map_err(|_| game_engine::common::ini::INIError::UnknownError)?;

    // Check for existing template (C++ parseCrateTemplateDefinition logic)
    let template_ref = if system_guard.find_crate_template(&name).is_some() {
        // Template already exists -- create an override
        system_guard.new_crate_template_override(&name)
    } else {
        // New template
        Some(system_guard.new_crate_template(name.clone()))
    };

    let template = template_ref.ok_or(game_engine::common::ini::INIError::UnknownError)?;

    // Parse fields until End
    while let Some(token) = ini.get_next_token_or_null() {
        match token.as_str() {
            "End" => break,
            "CreationChance" => {
                let token_str = ini.get_next_token()?;
                let val = game_engine::common::ini::INI::parse_real(&token_str)?;
                template.creation_chance = val;
            }
            "VeterancyLevel" => {
                let level_str = ini.get_next_token()?;
                template.veterancy_level = Some(veterancy_level_from_ini_name(&level_str));
            }
            "KilledByType" => {
                let kind_str = ini.get_next_token()?;
                template.killed_by_type_kindof = parse_kind_of_mask(&kind_str);
            }
            "KillerScience" => {
                let sci_str = ini.get_next_token()?;
                template.killer_science_name = sci_str.clone();
                template.killer_science = parse_science_type(&sci_str);
            }

            "CrateObject" => {
                let crate_name = ini.get_next_token()?;
                let chance_str = ini.get_next_token()?;
                let chance: f32 = chance_str
                    .parse()
                    .map_err(|_| game_engine::common::ini::INIError::InvalidData)?;
                template.add_possible_crate(crate_name, chance);
            }
            "OwnedByMaker" => {
                let token_str = ini.get_next_token()?;
                let val = game_engine::common::ini::INI::parse_bool(&token_str)?;
                template.is_owned_by_maker = val;
            }
            _ => {
                // Unknown field -- skip (C++ would log a warning)
            }
        }
    }

    Ok(())
}

/// Public C++ `KindOfMaskType::parseFromINI` for host CreateCrateDie.
pub fn killed_by_type_mask_from_ini(token: &str) -> u128 {
    parse_kind_of_mask(token)
}

/// Parse a KindOf mask from a string token.
/// C++ uses `KindOfMaskType::parseFromINI` which processes flag names into
/// the engine bit layout. Hex masks are accepted for compatibility.
fn parse_kind_of_mask(token: &str) -> u128 {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return 0;
    }

    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        return u128::from_str_radix(hex, 16).unwrap_or(0);
    }

    let mut mask = 0u128;
    for part in trimmed.split(|ch: char| ch.is_whitespace() || ch == '|') {
        let name = part.trim();
        if name.is_empty() {
            continue;
        }
        if let Some(index) = kind_of_bit_index_from_name(name) {
            mask |= 1u128 << index;
        }
    }
    mask
}

fn kind_of_bit_index_from_name(name: &str) -> Option<u32> {
    let upper = name.trim().to_ascii_uppercase();
    if let Some(index) = KIND_OF_BIT_NAMES
        .iter()
        .position(|bit_name| *bit_name == upper.as_str())
    {
        return (index < u128::BITS as usize).then_some(index as u32);
    }

    kindof_from_name(&upper).and_then(|kind| {
        kind_of_indices(kind)
            .iter()
            .copied()
            .find(|index| *index < u128::BITS)
    })
}

fn parse_science_type(token: &str) -> ScienceType {
    if token.is_empty() {
        return SCIENCE_INVALID;
    }
    game_engine::common::rts::get_science_store()
        .map(|store| store.get_science_from_internal_name(token))
        .unwrap_or(SCIENCE_INVALID)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
