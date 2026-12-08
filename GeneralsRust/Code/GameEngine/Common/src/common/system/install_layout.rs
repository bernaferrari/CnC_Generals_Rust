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
use std::io::BufRead;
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

/// Boot-scale cache of host install-layout discovery.
///
/// The discovery result is a pure function of host filesystem state (env,
/// cwd, exe path, directory trees), identical for every game instance in the
/// process and invariant across a boot. Before this cache existed, every INI
/// lookup, archive mount and store bootstrap re-ran the same bounded
/// recursive scans — dozens of passes over the same trees in one boot, most
/// of the serial startup cost in the subsystem sequence. The cache lives on
/// the owning application (never a process static), so two game instances
/// each scan once instead of every consumer rescanning. Without published
/// services (standalone probes) the scan runs uncached, exactly as before.
///
/// Lazily initialized per field so a consumer that only needs one primitive
/// never pays for the others. The scan workers below do not touch services,
/// so the `OnceLock` initializers cannot re-enter the extension table.
#[derive(Default)]
struct InstallLayoutScan {
    discovery_roots: std::sync::OnceLock<Vec<PathBuf>>,
    zh_install_roots: std::sync::OnceLock<Vec<PathBuf>>,
    extracted_asset_roots: std::sync::OnceLock<Vec<PathBuf>>,
}

impl InstallLayoutScan {
    fn discovery_roots(&self) -> &Vec<PathBuf> {
        self.discovery_roots.get_or_init(discovery_roots_uncached)
    }

    fn zh_install_roots(&self) -> &Vec<PathBuf> {
        self.zh_install_roots
            .get_or_init(|| zh_install_roots_from(self.discovery_roots()))
    }

    fn extracted_asset_roots(&self) -> &Vec<PathBuf> {
        self.extracted_asset_roots
            .get_or_init(|| extracted_asset_roots_from_uncached(self.discovery_roots()))
    }
}

fn application_scan_cache() -> Option<std::sync::Arc<InstallLayoutScan>> {
    let services = crate::common::common_services::try_common_services()?;
    Some(services.application.extension(InstallLayoutScan::default))
}

/// Seed directories: env overrides, cwd, exe, crate manifest.
pub fn discovery_roots() -> Vec<PathBuf> {
    if let Some(scan) = application_scan_cache() {
        return scan.discovery_roots().clone();
    }
    discovery_roots_uncached()
}

/// Resolve the primary checkout root when `seed` lives inside a linked git
/// worktree (`.git` is a file, not a directory).
///
/// Retail asset bundles (`windows_game/` installs, extracted BIG trees) are
/// commonly symlinked or placed only in the primary checkout. Tests and asset
/// discovery running in a worktree (`git worktree add`, CI scratch checkouts)
/// walk ancestors that never contain those assets, so discovery fails even
/// though the machine has them. The worktree's `.git` file names its gitdir;
/// the gitdir's `commondir` file points back at the shared `.git` directory,
/// whose parent is the primary checkout root.
///
/// Returns `None` in a normal checkout, outside any repository, or when the
/// git metadata is unreadable — discovery then behaves exactly as before.
pub fn worktree_main_checkout_root(seed: &Path) -> Option<PathBuf> {
    for dir in seed.ancestors().take(10) {
        let dotgit = dir.join(".git");
        if dotgit.is_dir() {
            // Ordinary checkout root: no separate primary checkout to find.
            return None;
        }
        if !dotgit.is_file() {
            continue;
        }
        let content = fs::read_to_string(&dotgit).ok()?;
        let gitdir_line = content
            .lines()
            .find_map(|line| line.strip_prefix("gitdir:"))?;
        let gitdir = gitdir_line.trim();
        let gitdir = if Path::new(gitdir).is_absolute() {
            PathBuf::from(gitdir)
        } else {
            dir.join(gitdir)
        };
        let main_git = match fs::read_to_string(gitdir.join("commondir")) {
            Ok(commondir) => {
                let commondir = commondir.trim();
                if Path::new(commondir).is_absolute() {
                    PathBuf::from(commondir)
                } else {
                    gitdir.join(commondir)
                }
            }
            // No commondir file: a `.git` *file* never belongs to the primary
            // checkout itself, so treat the gitdir as-is; its parent is still
            // the best available guess.
            Err(_) => gitdir,
        };
        let main_git = main_git.canonicalize().unwrap_or(main_git);
        return main_git.parent().map(|parent| parent.to_path_buf());
    }
    None
}
fn discovery_roots_uncached() -> Vec<PathBuf> {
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

    // A linked worktree never contains the primary checkout's asset symlinks;
    // seed discovery with the primary checkout root as well so machines that
    // have retail assets still resolve them.
    let main_checkouts: Vec<PathBuf> = seeds
        .iter()
        .filter_map(|seed| worktree_main_checkout_root(seed))
        .collect();
    seeds.extend(main_checkouts);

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
    if let Some(scan) = application_scan_cache() {
        return scan.zh_install_roots().clone();
    }
    zh_install_roots_from(&discovery_roots_uncached())
}

fn zh_install_roots_from(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut scan = scan::DirectoryScan::default();

    if let Some(downloads) = home_dir().map(|home| home.join("Downloads")) {
        for install in zh_install_dirs_in_downloads(&downloads, &mut scan) {
            push_unique(&mut out, &mut seen, install);
        }
    }

    for root in roots {
        if scan.looks_like_install(root) {
            push_unique(&mut out, &mut seen, root.to_path_buf());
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

        let (installs, _) = scan.scan_from(root, MAX_SCAN_DEPTH);
        for install in installs {
            push_unique(&mut out, &mut seen, install);
        }
    }

    out
}

/// Extracted archive trees (loose files after `.big` unpack).
pub fn extracted_asset_roots() -> Vec<PathBuf> {
    if let Some(scan) = application_scan_cache() {
        return scan.extracted_asset_roots().clone();
    }
    extracted_asset_roots_from_uncached(&discovery_roots_uncached())
}

fn extracted_asset_roots_from(roots: &[PathBuf]) -> Vec<PathBuf> {
    // The resolver passes the shared discovery roots here; when those exact
    // roots already have a cached scan on this application, reuse it instead
    // of rescanning the same trees per lookup. Any other root set is scanned
    // fresh, exactly as before.
    if let Some(scan) = application_scan_cache() {
        if roots == scan.discovery_roots().as_slice() {
            return scan.extracted_asset_roots().clone();
        }
    }
    extracted_asset_roots_from_uncached(roots)
}

fn extracted_asset_roots_from_uncached(roots: &[PathBuf]) -> Vec<PathBuf> {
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
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    ini_reader_is_authoritative(std::io::BufReader::new(file))
}

/// Retail `INIZH.big` members use at most four column-0 block kinds
/// (`ControlBarScheme.ini`, `multiplayer.ini`). A pasted catalog exceeds this.
const MAX_LOOSE_INI_BLOCK_KINDS: usize = 6;

pub fn ini_bytes_are_authoritative(bytes: &[u8]) -> bool {
    ini_reader_is_authoritative(bytes)
}

/// Streaming equivalent of the loose-INI authority truth table. The large
/// retail/extracted INI files this gate inspects can be tens of megabytes;
/// authority only needs line structure, UTF-8 validity, and the absence of
/// NUL bytes, so never admit the whole file into memory just to answer it.
///
/// `BufRead::read_line` is still the exact UTF-8 gate: it reports InvalidData
/// for malformed input anywhere in the stream. NUL and catalog checks are
/// line-local, while the first-nonempty-line check preserves `str::lines`
/// terminator handling by stripping `\n` and then a `\r` belonging to CRLF.
fn ini_reader_is_authoritative<R: BufRead>(mut reader: R) -> bool {
    let mut kinds = HashSet::new();
    let mut saw_first_nonempty = false;
    let mut line = String::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => return false,
        }

        if line.contains('\0') {
            return false;
        }

        let mut text_line = line.as_str();
        if let Some(stripped) = text_line.strip_suffix('\n') {
            text_line = stripped;
            if let Some(stripped) = text_line.strip_suffix('\r') {
                text_line = stripped;
            }
        }

        if !saw_first_nonempty {
            if text_line.trim().is_empty() {
                // Whitespace-only prologues are allowed before the first real
                // line, exactly like `text.lines().find(!trim().is_empty())`.
            } else {
                saw_first_nonempty = true;
                if text_line.starts_with(|c: char| c.is_whitespace())
                    || !ini_line_is_respected_block_header(text_line)
                {
                    return false;
                }
            }
        }

        if let Some(kind) = ini_line_catalog_kind(text_line) {
            kinds.insert(kind);
            if kinds.len() > MAX_LOOSE_INI_BLOCK_KINDS {
                return false;
            }
        }
    }

    saw_first_nonempty
}

fn ini_line_is_respected_block_header(line: &str) -> bool {
    if line.starts_with(';') {
        return true;
    }
    let token = line.split_whitespace().next().unwrap_or("");
    let mut chars = token.chars();
    match chars.next() {
        Some(c) if c.is_ascii_uppercase() || c == '_' => token
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'),
        _ => false,
    }
}

fn ini_line_catalog_kind(line: &str) -> Option<String> {
    if line.is_empty() || line.starts_with(|c: char| c.is_whitespace()) || line.starts_with(';') {
        return None;
    }
    let code = line.split(';').next().unwrap_or("");
    if code.contains('=') {
        return None;
    }
    let token = code.split_whitespace().next()?;
    if token.eq_ignore_ascii_case("end") || !token.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(token.to_ascii_lowercase())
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

    fn loose_ini_test_dir(test_name: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "generals-loose-ini-{test_name}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn loose_ini_authority_truth_table_file_rows() {
        let dir = loose_ini_test_dir("file-rows");

        // Non-INI paths are outside this filter entirely: they are authoritative
        // without even requiring the path to exist or be readable.
        assert!(ini_loose_override_is_authoritative(
            &dir.join("missing-text-file.txt")
        ));
        assert!(ini_loose_override_is_authoritative(
            &dir.join("missing-extensionless-file")
        ));

        // Missing and unreadable .ini candidates cannot override archive members.
        assert!(!ini_loose_override_is_authoritative(
            &dir.join("Missing.ini")
        ));
        let unreadable = dir.join("Unreadable.ini");
        fs::create_dir(&unreadable).unwrap();
        assert!(
            !ini_loose_override_is_authoritative(&unreadable),
            "a directory or otherwise unreadable .ini path must fail closed"
        );

        let empty = dir.join("Empty.ini");
        fs::write(&empty, b"").unwrap();
        assert!(!ini_loose_override_is_authoritative(&empty));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn loose_ini_authority_truth_table_content_rows() {
        let dir = loose_ini_test_dir("content-rows");
        let write_case = |name: &str, bytes: &[u8]| -> PathBuf {
            let path = dir.join(name);
            fs::write(&path, bytes).unwrap();
            path
        };

        let whitespace_only = write_case("WhitespaceOnly.ini", b" \r\n\t\n");
        assert!(!ini_loose_override_is_authoritative(&whitespace_only));

        let nul_anywhere = write_case(
            "NulAnywhere.ini",
            b"; valid comment\nGameData\nEnd\nlater-text\x00after-valid-header\n",
        );
        assert!(
            !ini_loose_override_is_authoritative(&nul_anywhere),
            "NUL anywhere in the file rejects the loose override"
        );

        let invalid_utf8_anywhere = write_case(
            "InvalidUtf8Anywhere.ini",
            b"GameData\nEnd\nvalid prefix\n\xFF\xFEafter-valid-header\n",
        );
        assert!(
            !ini_loose_override_is_authoritative(&invalid_utf8_anywhere),
            "invalid UTF-8 anywhere in the file rejects the loose override"
        );

        let leading_whitespace = write_case(
            "LeadingWhitespace.ini",
            b"\n  GameData\nEnd\n",
        );
        assert!(
            !ini_loose_override_is_authoritative(&leading_whitespace),
            "the first nonempty line must start at column zero"
        );

        let lowercase_fragment = write_case(
            "LowercaseFragment.ini",
            b"effective only against infantry.\r\nEnd\r\n",
        );
        assert!(!ini_loose_override_is_authoritative(&lowercase_fragment));

        let punctuation_fragment = write_case(
            "PunctuationFragment.ini",
            b"-not-a-block-header\nEnd\n",
        );
        assert!(!ini_loose_override_is_authoritative(&punctuation_fragment));

        let uppercase_header = write_case(
            "UppercaseHeader.ini",
            b"GameData\r\n  MapName = NoName.map\r\nEnd\r\n",
        );
        assert!(ini_loose_override_is_authoritative(&uppercase_header));

        let underscore_header = write_case("_UnderscoreHeader.ini", b"_CustomBlock Example\nEnd\n");
        assert!(ini_loose_override_is_authoritative(&underscore_header));

        let comment_header = write_case(
            "CommentHeader.ini",
            b";//////////////////////////////////////////////////////////////////////////////\r\n;FILE: GameData.ini\r\n",
        );
        assert!(ini_loose_override_is_authoritative(&comment_header));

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
        let mixed_catalogs = write_case("MixedCatalogs.ini", pasted.as_bytes());
        assert!(
            !ini_loose_override_is_authoritative(&mixed_catalogs),
            "more than six unrelated top-level block kinds is a pasted catalog"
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
        let retail_catalog = write_case("RetailCatalog.ini", retail_like.as_bytes());
        assert!(ini_loose_override_is_authoritative(&retail_catalog));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn loose_ini_streaming_scanner_matches_byte_truth_table_oracles() {
        // These rows pin the exact pre-streaming truth table through the public
        // byte helper, which now shares the same scanner implementation.
        let rows: &[(&[u8], bool)] = &[
            (b"", false),
            (b"\0", false),
            (b"GameData\nEnd\n\0", false),
            (b"GameData\nEnd\n\xC3\x28", false),
            (b"\n \t\r\n", false),
            (b"\n  GameData\nEnd\n", false),
            (b"gameData\nEnd\n", false),
            (b"GameData\nEnd\n", true),
            (b"_GameData\nEnd\n", true),
            (b"; FILE: GameData.ini\r\n", true),
        ];
        for (bytes, expected) in rows {
            assert_eq!(
                ini_bytes_are_authoritative(bytes),
                *expected,
                "unexpected authority for {:?}",
                String::from_utf8_lossy(bytes)
            );
        }
    }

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
