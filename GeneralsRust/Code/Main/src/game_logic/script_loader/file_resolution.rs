// C++ ownership: TheFileSystem virtual-path resolution and map-file access helpers.

fn normalize_virtual_path(path: &Path) -> String {
    normalize_virtual_path_str(&path.to_string_lossy())
}

fn normalize_virtual_path_str(path: &str) -> String {
    path.replace('\\', "/").trim().trim_matches('"').to_string()
}

fn normalize_lookup_path(path: &str) -> String {
    normalize_virtual_path_str(path)
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

fn resolve_with_file_system(path: &Path) -> Option<PathBuf> {
    let normalized = normalize_virtual_path(path);
    if normalized.is_empty() {
        return None;
    }

    // Before boot there are no virtual mounts. Continue with loose files.
    let services = game_engine::common::common_services::try_common_services()?;
    if let Ok(file_system) = services.application.file_system.lock() {
        if file_system.does_file_exist(&normalized) {
            return Some(PathBuf::from(&normalized));
        }
    }

    None
}

fn read_file_bytes_via_file_system(path: &Path) -> Option<Vec<u8>> {
    let normalized = normalize_virtual_path(path);
    if normalized.is_empty() {
        return None;
    }

    let access = FileAccess::READ.combine(FileAccess::BINARY);
    let services = game_engine::common::common_services::try_common_services()?;
    let mut file = {
        let mut guard = services.application.file_system.lock().ok()?;
        guard.open_file(&normalized, access)?
    };
    file.read_entire_and_close().ok()
}

fn read_file_bytes_for_runtime(path: &Path) -> Option<Vec<u8>> {
    read_file_bytes_via_file_system(path).or_else(|| {
        let normalized = normalize_virtual_path(path);
        if normalized.is_empty() {
            None
        } else if Path::new(&normalized).exists() {
            fs::read(&normalized).ok()
        } else {
            None
        }
    })
}

fn read_text_via_file_system(path: &Path) -> Option<String> {
    let bytes = read_file_bytes_via_file_system(path)?;
    String::from_utf8(bytes).ok()
}

fn read_text_with_fallback(path: &Path) -> Option<String> {
    if let Some(contents) = read_text_via_file_system(path) {
        return Some(contents);
    }
    if normalize_lookup_path(path.to_string_lossy().as_ref()).is_empty() {
        return None;
    }
    if path.exists() {
        fs::read_to_string(path).ok()
    } else {
        None
    }
}

/// C++ loadMapINI derives a directory from pristineMapName; the original
/// geometry may be absent after a save has supplied its embedded map. Resolve
/// companions through the same virtual/native/workspace roots independently.
fn resolve_map_companion_source(map_name: &str) -> Option<PathBuf> {
    if let Some(path) = locate_map_file(map_name) {
        return Some(path);
    }
    let normalized = normalize_virtual_path_str(map_name);
    if normalized.is_empty() {
        return None;
    }
    let source = PathBuf::from(normalized);
    let directory = source.parent()?;
    let leaf = source.file_name()?;
    for name in ["Map.ini", "map.ini", "Solo.ini", "solo.ini"] {
        let companion = directory.join(name);
        if let Some(path) = locate_map_file(companion.to_string_lossy().as_ref()) {
            // This source identity supplies only the resolved directory/stem;
            // the caller still decodes geometry from the supplied ChunkyMap.
            return Some(path.parent()?.join(leaf));
        }
    }
    // A mounted filesystem may expose companion files without a native map
    // or directory. Keep the explicit virtual identity for file-level reads.
    Some(source)
}

fn first_readable_map_ini_companion(dir: &Path, names: &[&str]) -> Option<(PathBuf, String)> {
    for name in names {
        let path = dir.join(name);
        if let Some(contents) = read_text_with_fallback(&path) {
            return Some((path, contents));
        }
    }
    None
}

fn path_is_accessible(path: &Path) -> bool {
    resolve_with_file_system(path).is_some() || path.exists()
}

fn resolve_path_candidate(candidate: &Path) -> Option<PathBuf> {
    if let Some(found) = resolve_with_file_system(candidate) {
        return Some(found);
    }
    if candidate.exists() {
        return Some(candidate.to_path_buf());
    }

    None
}

fn materialize_to_temporary(path: &str, bytes: &[u8]) -> Option<PathBuf> {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    bytes.len().hash(&mut hasher);
    bytes.hash(&mut hasher);
    let filename_hash = hasher.finish();

    let path_obj = Path::new(path);
    let base = path_obj
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("asset");
    let extension = path_obj
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("bin");

    let temp_dir = env::temp_dir().join("generals_zero_hour");
    fs::create_dir_all(&temp_dir).ok()?;

    let temp_path = temp_dir.join(format!("{}_{}.{}", base, filename_hash, extension));
    if let Ok(existing) = fs::metadata(&temp_path) {
        if existing.len() == bytes.len() as u64 {
            return Some(temp_path);
        }
    }

    fs::write(&temp_path, bytes).ok()?;
    Some(temp_path)
}

fn resolve_runtime_path(path: &Path) -> Option<PathBuf> {
    let normalized = normalize_virtual_path(path);
    if normalized.is_empty() {
        return None;
    }

    let candidate = Path::new(&normalized);
    if let Some(bytes) = read_file_bytes_via_file_system(candidate) {
        return materialize_to_temporary(&normalized, &bytes);
    }

    if candidate.exists() {
        Some(candidate.to_path_buf())
    } else {
        None
    }
}

/// Public helper to resolve a map name to an on-disk .map file if present.
pub fn find_map_file(map_name: &str) -> Option<PathBuf> {
    locate_map_file(map_name)
}

pub fn inspect_map_chunks_from_chunky(chunky: &ChunkyMap) -> Option<Vec<String>> {
    let mut labels: Vec<String> = chunky.toc.values().cloned().collect();
    labels.sort();
    Some(labels)
}

/// Load and decompress a chunky map file, returning metadata for further parsing.
pub fn load_chunky_map(map_name: &str) -> LoaderResult<Option<ChunkyMap>> {
    read_map_source(map_name)?
        .map(|(path, bytes)| decode_map_bytes(path, bytes))
        .transpose()
}

// GameStateMap saves the original stream, including any map compression.
pub(crate) fn read_map_source(map_name: &str) -> LoaderResult<Option<(PathBuf, Vec<u8>)>> {
    let Some(path) = locate_map_file(map_name) else {
        return Ok(None);
    };

    let raw_bytes = read_file_bytes_for_runtime(&path).ok_or_else(|| {
        configuration_error(format!(
            "Failed to read map '{}': path not found in virtual file system",
            path.display()
        ))
    })?;
    Ok(Some((path, raw_bytes)))
}

fn decode_map_bytes(path: PathBuf, raw_bytes: Vec<u8>) -> LoaderResult<ChunkyMap> {
    let bytes = if raw_bytes.starts_with(CHUNK_MAGIC) {
        raw_bytes
    } else {
        decompress_map_bytes(&raw_bytes).map_err(|err| {
            configuration_error(format!(
                "Failed to decompress map '{}': {}",
                path.display(),
                err
            ))
        })?
    };
    Ok(ChunkyMap::decode(path, bytes)?)
}

fn owned_map_candidates(map_name: &str) -> Vec<PathBuf> {
    let normalized = normalize_virtual_path_str(map_name);
    if normalized.is_empty() {
        return Vec::new();
    }
    let path = PathBuf::from(&normalized);
    let mut candidates = if path.is_absolute() {
        vec![path.clone()]
    } else {
        build_relative_candidates(&normalized)
    };
    if path.extension().is_none() {
        if path.is_absolute() {
            let mut with_extension = path.clone();
            with_extension.set_extension("map");
            push_unique(&mut candidates, with_extension);
        } else if path.components().count() == 1 {
            push_unique(
                &mut candidates,
                PathBuf::from("Maps").join(&path).join(format!("{normalized}.map")),
            );
        }
    }
    candidates
}

/// Validate an authored map identity against the receiving mounted files.
pub(crate) fn find_owned_map_file(
    filesystem: &crate::assets::archive::ArchiveFileSystem,
    map_name: &str,
) -> Option<PathBuf> {
    owned_map_candidates(map_name)
        .into_iter()
        .find(|path| filesystem.does_file_exist(&path.to_string_lossy()))
}

/// Resolve and decode geometry using the same mounted owner as its companions.
pub(crate) fn load_owned_chunky_map(
    filesystem: &mut crate::assets::archive::ArchiveFileSystem,
    map_name: &str,
) -> LoaderResult<Option<ChunkyMap>> {
    read_owned_map_source(filesystem, map_name)?
        .map(|(path, bytes)| decode_map_bytes(path, bytes))
        .transpose()
}

pub(crate) fn read_owned_map_source(
    filesystem: &mut crate::assets::archive::ArchiveFileSystem,
    map_name: &str,
) -> LoaderResult<Option<(PathBuf, Vec<u8>)>> {
    for candidate in owned_map_candidates(map_name) {
        let filename = candidate.to_string_lossy();
        let bytes = filesystem
            .read_optional_definition_source(&filename)
            .map_err(|error| configuration_error(format!(
                "Failed to read map '{}': {error}", candidate.display()
            )))?;
        if let Some(bytes) = bytes {
            return Ok(Some((candidate, bytes)));
        }
    }
    Ok(None)
}

/// Resolve and decode geometry through an immutable read view of the same
/// mounted owner. This is the worker-side equivalent of
/// [`load_owned_chunky_map`]; candidate order, loose-file authority, decode
/// errors, and true-absence fallback remain identical.
pub(crate) fn load_owned_chunky_map_from_snapshot(
    snapshot: &crate::assets::archive::ArchiveReadSnapshot,
    map_name: &str,
) -> LoaderResult<Option<ChunkyMap>> {
    for candidate in owned_map_candidates(map_name) {
        let filename = candidate.to_string_lossy();
        let bytes = snapshot
            .read_optional_definition_source(&filename)
            .map_err(|error| configuration_error(format!(
                "Failed to read map '{}': {error}", candidate.display()
            )))?;
        if let Some(bytes) = bytes {
            return decode_map_bytes(candidate, bytes).map(Some);
        }
    }
    Ok(None)
}
