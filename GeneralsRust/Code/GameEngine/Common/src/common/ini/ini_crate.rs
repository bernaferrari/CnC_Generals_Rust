//! INI Crate parsing module.
//!
//! Author: Graham Smallwood Feb 2002 (C++), converted to Rust
//! Desc: Parses CrateData blocks from INI files.
//!
//! This module handles the INI-level parsing of `CrateData` blocks.  The parsed
//! data is stored in a simple intermediate form (`ParsedCrateTemplate`).  The
//! GameLogic layer (specifically `object::crate_system::CrateSystem`) consumes
//! this data to build the runtime crate templates.
//!
//! C++ reference:
//!   - GameLogic/CrateSystem.h  -- CrateTemplate, CrateSystem
//!   - GameLogic/System/CrateSystem.cpp -- parseCrateTemplateDefinition
//!
//! INI block format (matches C++ TheCrateTemplateFieldParseTable):
//! ```ini
//! CrateData CrateTemplateName
//!   CreationChance = 0.3           // Real -- probability this template triggers
//!   VeterancyLevel = Veteran       // VeterancyLevel name (Regular/Veteran/Elite/Heroic)
//!   KilledByType = INFANTRY        // KindOf bitmask (KindOfMaskType::parseFromINI)
//!   KillerScience = ScienceName    // ScienceType (INI::parseScience)
//!   CrateObject CrateObjName 0.5  // name + Real chance (repeatable, parseCrateCreationEntry)
//!   OwnedByMaker = yes             // Bool
//! End
//! ```

use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;

use super::ini::{INI, INIError, INIResult};
use crate::common::system::kind_of::KIND_OF_BIT_NAMES;

// ---------------------------------------------------------------------------
// Parsed (intermediate) types -- INI-only, no gameplay dependencies
// ---------------------------------------------------------------------------

/// A single crate creation entry as parsed from INI.
/// Matches C++ `crateCreationEntry` struct.
#[derive(Debug, Clone)]
pub struct ParsedCrateCreationEntry {
    pub crate_name: String,
    pub crate_chance: f32,
}

/// Intermediate crate template data parsed from INI.
/// Matches C++ `CrateTemplate` fields exactly.
///
/// This is the Common-layer representation.  The GameLogic layer converts
/// this into the runtime `object::crate_system::CrateTemplate`.
#[derive(Debug, Clone)]
pub struct ParsedCrateTemplate {
    pub name: String,
    pub creation_chance: f32,
    /// Veterancy level name as string (e.g. "Regular", "Veteran").
    /// Empty string means "no restriction" (equivalent to C++ LEVEL_INVALID).
    pub veterancy_level: String,
    /// KindOf bitmask value (parsed from hex or name).
    pub killed_by_type_kindof: u128,
    /// Killer science name as string.
    pub killer_science: String,
    /// List of possible crates with weighted chances.
    pub possible_crates: Vec<ParsedCrateCreationEntry>,
    pub is_owned_by_maker: bool,
}

impl ParsedCrateTemplate {
    pub fn new(name: String) -> Self {
        Self {
            name,
            creation_chance: 0.0,
            veterancy_level: String::new(),
            killed_by_type_kindof: 0,
            killer_science: String::new(),
            possible_crates: Vec::new(),
            is_owned_by_maker: false,
        }
    }
}

// For backward compatibility -- re-export old names that may be used elsewhere.
// These are DEPRECATED; use ParsedCrateTemplate / ParsedCrateSystem instead.
// Removed deprecated type aliases: CrateTemplate, CrateContentType, CrateRarity.
// Use ParsedCrateTemplate / ParsedCrateSystem instead.

// ---------------------------------------------------------------------------
// ParsedCrateSystem -- stores all parsed crate templates
// ---------------------------------------------------------------------------

/// INI-layer crate template store.
/// Matches C++ `CrateSystem` template vector.
#[derive(Debug, Clone)]
pub struct ParsedCrateSystem {
    templates: HashMap<String, ParsedCrateTemplate>,
    template_order: Vec<String>,
}

impl ParsedCrateSystem {
    pub fn new() -> Self {
        Self {
            templates: HashMap::new(),
            template_order: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.templates.clear();
        self.template_order.clear();
    }

    pub fn insert(&mut self, template: ParsedCrateTemplate) {
        let name = template.name.clone();
        if !self.templates.contains_key(&name) {
            self.template_order.push(name.clone());
        }
        self.templates.insert(name, template);
    }

    pub fn get(&self, name: &str) -> Option<&ParsedCrateTemplate> {
        self.templates.get(name)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut ParsedCrateTemplate> {
        self.templates.get_mut(name)
    }

    /// Import the CrateData declarations from the mixed stock Crate.ini.
    /// Object rows belong to the receiving ThingFactory source stream.
    pub fn apply_mixed_source(&mut self, source: &str) -> INIResult<()> {
        use crate::common::thing::thing_template::ObjectIniFields;
        let lines: Vec<_> = source.lines().collect();
        let mut index = 0;
        while index < lines.len() {
            let header = lines[index].split(';').next().unwrap_or_default().trim();
            let Some(kind) = header.split_whitespace().next() else {
                index += 1;
                continue;
            };
            let (_, next) = ObjectIniFields::capture_body(&lines, index + 1);
            if kind.eq_ignore_ascii_case("CrateData") {
                let text = lines[index..next].join("\n");
                INI::new().with_inline_source(&text, |ini| {
                    ini.read_line()?;
                    parse_crate_template_definition_into(ini, self)
                })?;
            }
            index = next;
        }
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.templates.len()
    }

    pub fn is_empty(&self) -> bool {
        self.templates.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ParsedCrateTemplate> {
        self.template_order
            .iter()
            .filter_map(|n| self.templates.get(n))
    }

    pub fn names(&self) -> &[String] {
        &self.template_order
    }
}

impl Default for ParsedCrateSystem {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Global singleton (Common-layer)
// ---------------------------------------------------------------------------

/// Ensure the crate system exists.
pub fn ensure_crate_system() -> crate::common::owned_lock::ProjectedRwLock<
    crate::common::ini_stores::GameplayIniDefs,
    ParsedCrateSystem,
> {
    crate::common::common_services::common_services().ini.crate_system_handle()
}

/// Initialize (clear) the crate system.
pub fn initialize_crate_system() {
    let system = ensure_crate_system();
    system.write().reset();
}

/// Get a handle to the crate system if initialized.
pub fn get_crate_system() -> Option<
    crate::common::owned_lock::ProjectedRwLock<
        crate::common::ini_stores::GameplayIniDefs,
        ParsedCrateSystem,
    >,
> {
    Some(crate::common::common_services::common_services().ini.crate_system_handle())
}

// ---------------------------------------------------------------------------
// INI Parsing
// ---------------------------------------------------------------------------

/// Parse a CrateData block from INI.
///
/// This matches C++ `CrateSystem::parseCrateTemplateDefinition`:
/// 1. Read the template name token
/// 2. Check if template already exists (for override support)
/// 3. Parse fields using the C++ field parse table
pub fn parse_crate_template_definition(ini: &mut INI) -> INIResult<()> {
    let system = ensure_crate_system();
    parse_crate_template_definition_into(ini, &mut system.write())
}

fn parse_crate_template_definition_into(
    ini: &mut INI,
    system: &mut ParsedCrateSystem,
) -> INIResult<()> {
    let name = ini.get_next_value_token().ok_or(INIError::InvalidData)?;
    if system.get(&name).is_none() {
        let mut template = system
            .get("DefaultCrate")
            .cloned()
            .unwrap_or_else(|| ParsedCrateTemplate::new(name.clone()));
        template.name.clone_from(&name);
        system.insert(template);
    }

    // 3. Parse fields. The block callback is entered while `ini.buffer` still
    // contains the `CrateData <name>` header. Field values therefore have to
    // be read from subsequent lines, just like C++ `initFromINI`; consuming
    // tokens from the header made the old port return immediately and left
    // `CreationChance` to be misread as a top-level block.
    let template = system.get_mut(&name).expect("admitted CrateData name");

    while let Some(field) = ini.get_next_field() {
        let values: Vec<String> = ini
            .get_line_tokens()
            .into_iter()
            .skip(1)
            .filter(|token| *token != "=")
            .map(str::to_owned)
            .collect();

        match field.as_str() {
            // Matches C++: { "CreationChance", INI::parseReal, ... }
            "CreationChance" => {
                let token_str = values.first().ok_or(INIError::InvalidData)?;
                let val = INI::parse_real(&token_str)?;
                template.creation_chance = val;
            }

            // Matches C++: { "VeterancyLevel", INI::parseIndexList, TheVeterancyNames, ... }
            "VeterancyLevel" => {
                template.veterancy_level = values.first().ok_or(INIError::InvalidData)?.clone();
            }

            // Matches C++: { "KilledByType", KindOfMaskType::parseFromINI, ... }
            "KilledByType" => {
                if values.is_empty() {
                    return Err(INIError::InvalidData);
                }
                template.killed_by_type_kindof = parse_kind_of_mask(&values.join(" "));
            }

            // Matches C++: { "KillerScience", INI::parseScience, ... }
            "KillerScience" => {
                template.killer_science = values.first().ok_or(INIError::InvalidData)?.clone();
            }

            // Matches C++: { "CrateObject", CrateTemplate::parseCrateCreationEntry, ... }
            // C++ format: CrateObject <crateName> <crateChance>
            "CrateObject" => {
                let crate_name = values.first().ok_or(INIError::InvalidData)?.clone();
                let chance_str = values.get(1).ok_or(INIError::InvalidData)?;
                let chance: f32 = chance_str.parse().map_err(|_| INIError::InvalidData)?;
                template.possible_crates.push(ParsedCrateCreationEntry {
                    crate_name,
                    crate_chance: chance,
                });
            }

            // Matches C++: { "OwnedByMaker", INI::parseBool, ... }
            "OwnedByMaker" => {
                let token_str = values.first().ok_or(INIError::InvalidData)?;
                let val = INI::parse_bool(&token_str)?;
                template.is_owned_by_maker = val;
            }

            // C++ `initFromINI` rejects unknown fields in a known block.
            _ => return Err(INIError::UnknownToken),
        }
    }

    Ok(())
}

/// Parse a KindOf bitmask from string.
/// C++ uses `KindOfMaskType::parseFromINI` which processes space-separated
/// KindOf flag names into a bitmask.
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
        let name = part.trim().to_ascii_uppercase();
        if let Some(index) = KIND_OF_BIT_NAMES
            .iter()
            .position(|bit_name| *bit_name == name.as_str())
        {
            if index < u128::BITS as usize {
                mask |= 1u128 << index;
            }
        }
    }
    mask
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parsed_crate_template_defaults() {
        let tmpl = ParsedCrateTemplate::new("TestCrate".to_string());
        assert_eq!(tmpl.name, "TestCrate");
        assert_eq!(tmpl.creation_chance, 0.0);
        assert!(tmpl.veterancy_level.is_empty());
        assert_eq!(tmpl.killed_by_type_kindof, 0);
        assert!(tmpl.killer_science.is_empty());
        assert!(tmpl.possible_crates.is_empty());
        assert!(!tmpl.is_owned_by_maker);
    }

    #[test]
    fn test_parsed_crate_system_insert_and_get() {
        let mut system = ParsedCrateSystem::new();
        let tmpl = ParsedCrateTemplate::new("Crate1".to_string());
        system.insert(tmpl);

        assert_eq!(system.len(), 1);
        assert!(system.get("Crate1").is_some());
        assert!(system.get("NonExistent").is_none());
    }

    #[test]
    fn test_parsed_crate_system_iteration_order() {
        let mut system = ParsedCrateSystem::new();
        system.insert(ParsedCrateTemplate::new("A".to_string()));
        system.insert(ParsedCrateTemplate::new("B".to_string()));
        system.insert(ParsedCrateTemplate::new("C".to_string()));

        let names: Vec<&str> = system.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["A", "B", "C"]);
    }

    #[test]
    fn test_parse_kind_of_mask_hex() {
        assert_eq!(parse_kind_of_mask("0x1"), 1u128);
        assert_eq!(parse_kind_of_mask("0xFF"), 255u128);
        assert_eq!(parse_kind_of_mask("0"), 0u128);
    }

    #[test]
    fn test_parse_kind_of_mask_name() {
        assert_eq!(parse_kind_of_mask("INFANTRY"), 1u128 << 8);
        assert_eq!(parse_kind_of_mask("VEHICLE"), 1u128 << 9);
        assert_eq!(parse_kind_of_mask("STRUCTURE"), 1u128 << 7);
        assert_eq!(parse_kind_of_mask("DOZER"), 1u128 << 12);
        // C++ KindOf.h:38-43,70-84: the retail layout omits ALLOW_SURRENDER.
        assert_eq!(parse_kind_of_mask("CLEANUP_HAZARD"), 1u128 << 51);
        assert_eq!(parse_kind_of_mask("UNKNOWN_TYPE"), 0);
    }

    #[test]
    fn test_parse_kind_of_mask_multiple_names() {
        assert_eq!(
            parse_kind_of_mask("INFANTRY VEHICLE|STRUCTURE"),
            (1u128 << 8) | (1u128 << 9) | (1u128 << 7)
        );
    }

    #[test]
    fn test_global_crate_system() {
        let system = ensure_crate_system();
        {
            let mut guard = system.write();
            guard.reset();
            guard.insert(ParsedCrateTemplate::new("GlobalTest".to_string()));
            assert_eq!(guard.len(), 1);
        }
        // Clean up
        system.write().reset();
    }
}
