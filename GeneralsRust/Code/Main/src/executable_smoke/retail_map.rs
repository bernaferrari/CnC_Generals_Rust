//! Resolve the retail map adjacent to the configured installation.
use std::path::{Path, PathBuf};

pub(super) const LONE_EAGLE_ENTRY: &str = "Maps/Lone Eagle/Lone Eagle.map";

pub(super) fn lone_eagle_from_assets_root(assets_root: &Path) -> Option<PathBuf> {
    // GENERALS_ASSETS_DIR may point to the game installation or its Data dir.
    let installation = if assets_root
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("Data"))
    {
        assets_root.parent().unwrap_or(assets_root)
    } else {
        assets_root
    };
    let relative = Path::new(LONE_EAGLE_ENTRY);
    let mut candidates = vec![
        installation.join(relative),
        installation.join("Data").join(relative),
    ];
    if let Some(parent) = installation.parent() {
        for extract in ["extracted_big_files", "extracted_big_files_v2"] {
            candidates.push(parent.join(extract).join("MapsZH").join(relative));
        }
    }
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .map(|path| path.canonicalize().unwrap_or(path))
}

pub(super) fn lone_eagle_in_retail_archive(root: &Path) -> bool {
    use game_engine::common::{
        ascii_string::AsciiString,
        system::{big_file_system::BigFile, install_layout::find_file_case_insensitive},
    };

    let sibling_layout = if root
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("Data"))
    {
        root.parent().unwrap_or(root).to_path_buf()
    } else {
        root.join("Data")
    };
    [root, sibling_layout.as_path()]
        .into_iter()
        .filter_map(|dir| find_file_case_insensitive(dir, "MapsZH.big"))
        .any(|path| {
            let mut archive = BigFile::new();
            archive.open(path).is_ok()
                && archive
                    .archived_file_info(&AsciiString::from(LONE_EAGLE_ENTRY))
                    .is_some()
        })
}
