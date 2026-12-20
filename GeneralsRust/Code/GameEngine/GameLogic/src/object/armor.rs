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

#[derive(Debug, Error)]
pub enum ArmorLoadError {
    #[error("Armor INI file not found")]
    FileNotFound,
    #[error("IO error while reading armor data: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Content(#[from] ArmorParseError),
}

pub fn load_armor_templates_from_path<P: AsRef<Path>>(path: P) -> Result<usize, ArmorLoadError> {
    let content = fs::read_to_string(&path)?;
    load_armor_templates_from_str(&content, Some(path.as_ref()))
}

pub fn load_armor_templates_from_str(
    content: &str,
    source: Option<&Path>,
) -> Result<usize, ArmorLoadError> {
    let parsed = parse_armor_templates(content)?;
    if parsed.is_empty() {
        return Err(ArmorParseError::Empty.into());
    }
    let services = crate::system::engine_stores::active_services();
    Ok(admit_armor_templates(&services, parsed, source, false))
}

fn load_armor_templates_into(
    services: &WorldServices,
    content: &str,
    source: Option<&Path>,
    only_if_empty: bool,
) -> Result<usize, ArmorLoadError> {
    let parsed = parse_armor_templates(content)?;
    if parsed.is_empty() {
        return Err(ArmorParseError::Empty.into());
    }
    Ok(admit_armor_templates(
        services,
        parsed,
        source,
        only_if_empty,
    ))
}

fn admit_armor_templates(
    services: &WorldServices,
    parsed: Vec<(String, ArmorTemplate)>,
    source: Option<&Path>,
    only_if_empty: bool,
) -> usize {
    let count = parsed.len();
    {
        let armor_lock = services.armor_definitions();
        let mut store = armor_lock.write();
        if only_if_empty && !store.is_empty() {
            return 0;
        }
        store.clear();
        for (name, template) in parsed {
            store.register_template(&name, template);
        }
    }

    log::info!(
        "Loaded {} armor templates{}",
        count,
        source
            .map(|p| format!(" from {}", p.display()))
            .unwrap_or_default()
    );

    count
}

fn default_armor_paths() -> [PathBuf; 3] {
    [
        PathBuf::from("windows_game/extracted_big_files/INIZH/Data/INI/Armor.ini"),
        PathBuf::from("windows_game/extracted_big_files_v2/INI/Armor.ini"),
        PathBuf::from("Data/INI/Armor.ini"),
    ]
}

fn load_default_templates_internal(
    services: &WorldServices,
    paths: &[PathBuf],
    use_archive: bool,
) -> Result<(), ArmorLoadError> {
    if !services.armor_definitions().read().is_empty() {
        return Ok(());
    }

    for path in paths {
        if path.exists() {
            let content = fs::read_to_string(path)?;
            load_armor_templates_into(services, &content, Some(path), true)?;
            return Ok(());
        }
    }

    if use_archive {
        load_armor_from_retail_archive(services)
    } else {
        Err(ArmorLoadError::FileNotFound)
    }
}

fn load_armor_from_retail_archive(services: &WorldServices) -> Result<(), ArmorLoadError> {
    for root in game_engine::common::system::install_layout::zh_install_roots() {
        for name in ["INIZH.big", "inizh.big"] {
            let Some(big_path) =
                game_engine::common::system::install_layout::find_file_case_insensitive(
                    &root, name,
                )
            else {
                continue;
            };
            let mut big = game_engine::common::system::big_file_system::BigFile::new();
            if big.open(&big_path).is_err() {
                continue;
            }
            let entry = big
                .entries()
                .iter()
                .find(|entry| {
                    entry
                        .filename
                        .replace('\\', "/")
                        .eq_ignore_ascii_case("data/ini/armor.ini")
                })
                .cloned();
            let Some(entry) = entry else {
                continue;
            };
            let Ok(bytes) = big.extract_file_data(&entry) else {
                continue;
            };
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            load_armor_templates_into(services, &text, Some(big_path.as_path()), true)?;
            return Ok(());
        }
    }
    Err(ArmorLoadError::FileNotFound)
}

fn ensure_default_templates_loaded_in(
    services: &WorldServices,
    paths: &[PathBuf],
    use_archive: bool,
) {
    services.armor_defaults_initialized().get_or_init(|| {
        if let Err(err) = load_default_templates_internal(services, paths, use_archive) {
            log::warn!("Armor templates could not be loaded: {err}");
        }
    });
}


fn ensure_receiving_armor_defaults(services: &WorldServices) {
    if services.armor_defaults_initialized().get().is_none() {
        ensure_default_templates_loaded_in(services, &default_armor_paths(), true);
    }
}

pub(crate) fn find_armor_for_body(
    services: &WorldServices,
    name: &AsciiString,
) -> Option<Arc<ArmorTemplate>> {
    ensure_receiving_armor_defaults(services);
    services
        .armor_definitions()
        .read()
        .shared_template(name.as_str())
}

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
