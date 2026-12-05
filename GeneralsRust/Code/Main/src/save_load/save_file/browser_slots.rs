//! Origin-local persistence for the same versioned archives used on native.

use crate::save_load::{SaveLoadError, SaveLoadResult};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{io::Cursor, path::Path};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{DomException, Storage};

fn storage_error(error: JsValue) -> SaveLoadError {
    if let Some(exception) = error.dyn_ref::<DomException>() {
        if exception.name() == "QuotaExceededError" {
            return SaveLoadError::InsufficientSpace;
        }
        return SaveLoadError::Permission(exception.message());
    }
    SaveLoadError::Permission("Browser save storage is unavailable".into())
}

fn storage() -> SaveLoadResult<Storage> {
    web_sys::window()
        .ok_or_else(|| SaveLoadError::Permission("Missing browser window".into()))?
        .local_storage()
        .map_err(storage_error)?
        .ok_or_else(|| SaveLoadError::Permission("Browser save storage is disabled".into()))
}

fn prefix(directory: &Path) -> String {
    format!("generals-rust:save:{}/", directory.display())
}

fn key(path: &Path) -> SaveLoadResult<String> {
    let directory = path.parent().ok_or(SaveLoadError::InvalidFormat)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(SaveLoadError::InvalidFormat)?;
    Ok(prefix(directory) + name)
}

pub(super) fn write(path: &Path, bytes: &[u8]) -> SaveLoadResult<()> {
    storage()?
        .set_item(&key(path)?, &STANDARD.encode(bytes))
        .map_err(storage_error)
}

pub(super) fn read(path: &Path) -> SaveLoadResult<Cursor<Vec<u8>>> {
    let data = storage()?
        .get_item(&key(path)?)
        .map_err(storage_error)?
        .ok_or_else(|| SaveLoadError::FileNotFound(path.display().to_string()))?;
    STANDARD.decode(data).map(Cursor::new).map_err(|error| {
        SaveLoadError::Corrupted(format!("Invalid browser save encoding: {error}"))
    })
}

pub(super) fn exists(path: &Path) -> SaveLoadResult<bool> {
    storage()?
        .get_item(&key(path)?)
        .map(|entry| entry.is_some())
        .map_err(storage_error)
}

pub(super) fn remove(path: &Path) -> SaveLoadResult<()> {
    let storage = storage()?;
    let key = key(path)?;
    if storage.get_item(&key).map_err(storage_error)?.is_none() {
        return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
    }
    storage.remove_item(&key).map_err(storage_error)
}

pub(super) fn filenames(directory: &Path) -> SaveLoadResult<Vec<String>> {
    let storage = storage()?;
    let prefix = prefix(directory);
    let mut names = Vec::new();
    for index in 0..storage.length().map_err(storage_error)? {
        if let Some(key) = storage.key(index).map_err(storage_error)?
            && let Some(name) = key.strip_prefix(&prefix)
            && !name.contains(['/', '\\'])
        {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}
