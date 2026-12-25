//! Armor templates and store (Rust port of C++ `Armor.h` / `Armor.cpp`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;

use crate::common::AsciiString;
use crate::system::engine_stores::WorldServices;
pub use generals_sim::armor::{Armor, ArmorTemplate};
use generals_sim::armor::{ArmorParseError, parse_armor_templates};

/// The legacy admission surface for callers with a published Core world.
pub struct TheArmorStore;

impl TheArmorStore {
    /// Register (or overwrite) a template under the supplied name.
    pub fn register_template(name: &AsciiString, template: ArmorTemplate) -> Arc<ArmorTemplate> {
        let services = crate::system::engine_stores::active_services();
        let template = Arc::new(template);
        services
            .armor_definitions()
            .write()
            .register_shared_template(name.as_str(), Arc::clone(&template));
        template
    }

    /// Locate a template and retain its immutable value.
    pub fn find_template(name: &AsciiString) -> Option<Arc<ArmorTemplate>> {
        crate::system::engine_stores::active_services()
            .armor_definitions()
            .read()
            .shared_template(name.as_str())
    }

    pub fn template_count() -> usize {
        crate::system::engine_stores::active_services()
            .armor_definitions()
            .read()
            .len()
    }

    /// Clear definitions on the compatibility reset surface used by fixtures.
    pub fn reset() {
        crate::system::engine_stores::active_services()
            .armor_definitions()
            .write()
            .clear();
    }
}
