//! Retail/install layout discovery.
//!
//! Do not assume a repo-specific folder name. Users can put the ZH
//! install (or extracted archives) anywhere. Find it by:
//! 1. `GENERALS_INSTALL_PATH` / `GENERALS_ASSETS_DIR` / `GENERALS_BASE_INSTALL_PATH`
//! 2. cwd / exe / crate manifest ancestors
//! 3. a bounded scan for directories that contain marker `.big` files
//!    (`INIZH.big`, `GensecZH.big`, …) or extracted `INIZH`/`WindowZH` trees
//! 4. official retail directory names (`Command & Conquer Generals Zero Hour`)
//! 5. optical-drive roots (C++ `TheCDManager`)

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// C++ `areMusicFilesOnCD` archive name (Windows is case-insensitive).
pub const GENSECZH_BIG: &str = "genseczh.big";

const MARKER_BIGS: &[&str] = &[
    "inizh.big",
    "genseczh.big",
    "musiczh.big",
    "w3dzh.big",
    "textureszh.big",
    "audiozh.big",
    "englishzh.big",
];

const RETAIL_DIR_NAMES: &[&str] = &[
    "Command & Conquer Generals Zero Hour",
    "Command and Conquer Generals Zero Hour",
    "Command & Conquer Generals",
    "Command and Conquer Generals",
];

const EXTRACTED_DIR_NAMES: &[&str] = &[
    "INIZH",
    "WindowZH",
    "MapsZH",
    "EnglishZH",
    "TexturesZH",
    "W3DZH",
    "AudioZH",
];

const SKIP_DIR_NAMES: &[&str] = &[
    ".git",
    ".svn",
    ".hg",
    "node_modules",
    "target",
    "Library",
    "System Volume Information",
    "$recycle.bin",
];

const MAX_SCAN_DEPTH: usize = 3;
const MAX_SCAN_DIRS: usize = 96;

fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

fn push_unique(out: &mut Vec<PathBuf>, seen: &mut HashSet<String>, path: PathBuf) {
    if !path.exists() {
        return;
    }
    if seen.insert(path_key(&path)) {
        out.push(path);
    }
}

fn is_skip_dir_name(name: &str) -> bool {
    SKIP_DIR_NAMES
        .iter()
        .any(|skip| name.eq_ignore_ascii_case(skip))
        || name.starts_with('.')
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn is_filesystem_root_or_home(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    if let Some(home) = home_dir() {
        if path == home {
            return true;
        }
    }
    matches!(
        path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
        "Users" | "home" | "Volumes"
    )
}

/// Seed directories: env overrides, cwd, exe, crate manifest.
pub fn discovery_roots() -> Vec<PathBuf> {
    let mut seeds = Vec::new();
    for env_name in [
        "GENERALS_INSTALL_PATH",
        "GENERALS_ASSETS_DIR",
        "GENERALS_BASE_INSTALL_PATH",
    ] {
        if let Ok(value) = std::env::var(env_name) {
            seeds.push(PathBuf::from(value));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        seeds.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            seeds.push(parent.to_path_buf());
        }
    }
    if let Some(manifest) = option_env!("CARGO_MANIFEST_DIR") {
        seeds.push(PathBuf::from(manifest));
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for seed in seeds {
        push_unique(&mut out, &mut seen, seed.clone());
        for ancestor in seed.ancestors().take(8) {
            if is_filesystem_root_or_home(ancestor) {
                continue;
            }
            push_unique(&mut out, &mut seen, ancestor.to_path_buf());
        }
    }
    out
}

fn find_dir_case_insensitive(dir: &Path, name: &str) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let direct = dir.join(name);
    if direct.is_dir() {
        return Some(direct);
    }
    let want = name.to_ascii_lowercase();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let file_name = entry.file_name();
        if file_name.to_string_lossy().eq_ignore_ascii_case(&want) && entry.path().is_dir() {
            return Some(entry.path());
        }
    }
    None
}

fn zh_install_dirs_in_downloads(
    downloads: &Path,
    scan: &mut scan::DirectoryScan,
) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut frontier = vec![(downloads.to_path_buf(), 0usize)];
    while let Some((parent, depth)) = frontier.pop() {
        if depth >= 3 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&parent) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_dir()
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.to_ascii_lowercase().contains("generals"))
            })
            .collect();
        children.sort_by_key(|path| path_key(path));
        for child in children.into_iter().take(64) {
            if scan.looks_like_install(&child) {
                found.push(child.clone());
            }
            frontier.push((child, depth + 1));
        }
    }
    found
}

/// Zero Hour install dirs that actually contain `.big` archives.
pub fn zh_install_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut scan = scan::DirectoryScan::default();

    if let Some(downloads) = home_dir().map(|home| home.join("Downloads")) {
        for install in zh_install_dirs_in_downloads(&downloads, &mut scan) {
            push_unique(&mut out, &mut seen, install);
        }
    }

    for root in discovery_roots() {
        if scan.looks_like_install(&root) {
            push_unique(&mut out, &mut seen, root.clone());
        }
        for name in RETAIL_DIR_NAMES {
            let candidate = root.join(name);
            if scan.looks_like_install(&candidate) {
                push_unique(&mut out, &mut seen, candidate.clone());
            }
            let data = candidate.join("Data");
            if scan.looks_like_install(&data) {
                push_unique(&mut out, &mut seen, data);
            }
        }
        let data = root.join("Data");
        if scan.looks_like_install(&data) {
            push_unique(&mut out, &mut seen, data);
        }

        let (installs, _) = scan.scan_from(&root, MAX_SCAN_DEPTH);
        for install in installs {
            push_unique(&mut out, &mut seen, install);
        }
    }

    out
}

/// Extracted archive trees (loose files after `.big` unpack).
pub fn extracted_asset_roots() -> Vec<PathBuf> {
    extracted_asset_roots_from(&discovery_roots())
}

fn extracted_asset_roots_from(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut scan = scan::DirectoryScan::default();
    for root in roots {
        let (_, extracted) = scan.scan_from(root, MAX_SCAN_DEPTH);
        for path in extracted {
            push_unique(&mut out, &mut seen, path);
        }
    }
    out
}

/// Optical-drive style roots (C++ `TheCDManager` drive paths).
pub fn optical_drive_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    #[cfg(windows)]
    {
        for letter in b'D'..=b'Z' {
            push_unique(
                &mut out,
                &mut seen,
                PathBuf::from(format!("{}:\\", letter as char)),
            );
        }
    }

    #[cfg(not(windows))]
    {
        for mount_root in ["/Volumes", "/media", "/mnt", "/run/media"] {
            let mount_root = Path::new(mount_root);
            if !mount_root.is_dir() {
                continue;
            }
            push_unique(&mut out, &mut seen, mount_root.to_path_buf());
            if let Ok(entries) = fs::read_dir(mount_root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        push_unique(&mut out, &mut seen, path);
                    }
                }
            }
        }
    }

    out
}

/// Case-insensitive file lookup in one directory (C++ Win32 local FS).
pub fn find_file_case_insensitive(dir: &Path, name: &str) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let want = name.to_ascii_lowercase();
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        if file_name.to_string_lossy().eq_ignore_ascii_case(&want) {
            let path = entry.path();
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

/// A loose `.ini` may override the archived member only when it is a complete
/// Generals text file. Truncated extracts and BIG directory tables saved with
/// an `.ini` suffix start mid-block, contain a NUL, or begin with a lowercase
/// fragment. A repacked extract that pastes the whole catalog into one
/// `HandCreatedMappedImages.INI` (dozens of unrelated block kinds; retail
/// members have at most four) must not shadow `INIZH.big` either. A real
/// column-0 patch still wins.
pub fn ini_loose_override_is_authoritative(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return true;
    };
    if !ext.eq_ignore_ascii_case("ini") {
        return true;
    }
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    ini_bytes_are_authoritative(&bytes)
}

/// Retail `INIZH.big` members use at most four column-0 block kinds
/// (`ControlBarScheme.ini`, `multiplayer.ini`). A pasted catalog exceeds this.
const MAX_LOOSE_INI_BLOCK_KINDS: usize = 6;

pub fn ini_bytes_are_authoritative(bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.contains(&0) {
        return false;
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let Some(line) = text.lines().find(|line| !line.trim().is_empty()) else {
        return false;
    };
    if line.starts_with(|c: char| c.is_whitespace()) {
        return false;
    }
    let header_ok = if line.starts_with(';') {
        true
    } else {
        let token = line.split_whitespace().next().unwrap_or("");
        let mut chars = token.chars();
        match chars.next() {
            Some(c) if c.is_ascii_uppercase() || c == '_' => token
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'),
            _ => false,
        }
    };
    header_ok && !ini_text_mixes_unrelated_catalogs(text)
}

fn ini_text_mixes_unrelated_catalogs(text: &str) -> bool {
    let mut kinds = HashSet::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with(|c: char| c.is_whitespace()) || line.starts_with(';')
        {
            continue;
        }
        let code = line.split(';').next().unwrap_or("");
        if code.contains('=') {
            continue;
        }
        let Some(token) = code.split_whitespace().next() else {
            continue;
        };
        if token.eq_ignore_ascii_case("end")
            || !token.starts_with(|c: char| c.is_ascii_alphabetic())
        {
            continue;
        }
        kinds.insert(token.to_ascii_lowercase());
        if kinds.len() > MAX_LOOSE_INI_BLOCK_KINDS {
            return true;
        }
    }
    false
}

#[path = "install_layout/scan.rs"]
mod scan;

#[path = "install_layout/ini_resolver.rs"]
mod ini_resolver;
pub(crate) use ini_resolver::DataIniResolver;
pub use ini_resolver::resolve_data_ini_file;

/// Locate `genseczh.big` / `GensecZH.big` on CD roots or a discovered install.
pub fn find_genseczh_big() -> Option<PathBuf> {
    for root in zh_install_roots() {
        if let Some(path) = find_file_case_insensitive(&root, GENSECZH_BIG) {
            return Some(path);
        }
    }
    for drive in optical_drive_roots() {
        if let Some(path) = find_file_case_insensitive(&drive, GENSECZH_BIG) {
            return Some(path);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_genseczh_big_by_archive_marker_not_folder_name() {
        let found =
            find_genseczh_big().expect("GensecZH.big must be discoverable from cwd/exe/env");
        let name = found
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_ascii_lowercase();
        assert_eq!(name, "genseczh.big");
        assert!(found.is_file());
    }

    #[test]
    fn zh_install_roots_contain_inizh_big() {
        let roots = zh_install_roots();
        assert!(
            roots
                .iter()
                .any(|root| find_file_case_insensitive(root, "inizh.big").is_some()),
            "install discovery must locate a directory that contains INIZH.big"
        );
    }

    #[test]
    fn resolve_data_ini_file_rejects_truncated_loose_extracts() {
        let dir = std::env::temp_dir().join(format!(
            "generals-ini-override-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let fragment = dir.join("Fragment.ini");
        let table = dir.join("Table.ini");
        let patch = dir.join("Patch.ini");
        fs::write(&fragment, b" effective only against infantry.\r\nEnd\r\n").unwrap();
        fs::write(&table, b"\x00Data\\INI\\CommandMap.ini\x00").unwrap();
        fs::write(
            &patch,
            b"; patch\r\nGameData\r\n  MapName = NoName.map\r\nEnd\r\n",
        )
        .unwrap();
        assert!(!ini_loose_override_is_authoritative(&fragment));
        assert!(!ini_loose_override_is_authoritative(&table));
        assert!(ini_loose_override_is_authoritative(&patch));
        let mut pasted = String::from(";\n");
        for name in [
            "Weapon",
            "Object",
            "Armor",
            "FXList",
            "Science",
            "Locomotor",
            "Water",
        ] {
            pasted.push_str(name);
            pasted.push_str(" Example\nEnd\n");
        }
        assert!(
            !ini_bytes_are_authoritative(pasted.as_bytes()),
            "a pasted multi-catalog extract must not override INIZH.big"
        );
        let mut retail_like = String::from(";\n");
        for name in [
            "MultiplayerColor",
            "MultiplayerSettings",
            "MultiplayerStartingMoneyChoice",
            "OnlineChatColors",
        ] {
            retail_like.push_str(name);
            retail_like.push_str(" Example\nEnd\n");
        }
        assert!(ini_bytes_are_authoritative(retail_like.as_bytes()));
        assert!(ini_bytes_are_authoritative(
            b";//////////////////////////////////////////////////////////////////////////////\r\n;FILE: GameData.ini\r\n"
        ));
        let _ = fs::remove_dir_all(&dir);

        if let Some(found) = resolve_data_ini_file("Data/INI/SoundEffects.ini") {
            assert!(
                ini_loose_override_is_authoritative(&found),
                "resolved {} is not a complete INI",
                found.display()
            );
        }
    }
}

#[cfg(test)]
#[path = "install_layout/scan_tests.rs"]
mod scan_tests;
