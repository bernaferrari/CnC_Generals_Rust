//! Parallel system-font scan for the UI renderer's font database.
//!
//! ## Why this exists
//!
//! C++ never scans the system font directories: `FontLibrary::init` is empty
//! (GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GameFont.cpp:135-138),
//! fonts are loaded lazily inside `FontLibrary::getFont` (GameFont.cpp:155-203)
//! and GDI resolves system faces by name through the OS. cosmic-text's
//! `FontSystem::new()` instead scans every system font directory up front, and
//! its own documentation warns the scan "can take up to a second" in release
//! and "up to ten times longer" in debug builds (cosmic-text-0.19.0
//! src/font/system.rs:186-190). That serial scan is the boot cost measured as
//! the font-library stage; the boot machine is mostly idle while it runs.
//!
//! ## What this preserves
//!
//! The produced `Database` is byte-for-byte the one fontdb's serial
//! `Database::load_system_fonts` would build: same files, same per-file face
//! order, same global face order. cosmic-text sorts fallback candidates by
//! match quality with the face id as the final tiebreak
//! (cosmic-text-0.19.0/src/font/system.rs:30-52), so face insertion order is
//! observable and must not change. The scan below therefore:
//!
//! 1. enumerates font files serially in exactly fontdb 0.23's order
//!    (`load_system_fonts`/`load_fonts_dir_impl`/`canonicalize`,
//!    fontdb-0.23.0/src/lib.rs:304-476), including its dedup quirks,
//! 2. parses files in contiguous chunks on scoped worker threads — the same
//!    pattern as the WW3D object-INI parallel parse
//!    (Main/src/assets/ww3d_asset_manager.rs) — where each worker builds its
//!    own chunk database with `Database::load_font_file`, and
//! 3. merges faces into the output database serially, in enumeration order.
//!
//! Only the wall-clock changes; database content does not.
//!
//! ## Platform coverage
//!
//! The enumeration replication is exact for macOS and Windows, the platforms
//! whose root lists are fixed directory walks. Linux scans through fontconfig
//! aliases (fontdb-0.23.0/src/lib.rs:503-579), which also rewrites generic
//! family names; replicating that is not worth the drift risk on a platform
//! the boot measurements never exercise, so Linux/Redox/other targets keep
//! fontdb's serial scan unchanged.

use cosmic_text::fontdb::Database;

/// Load the system fonts into `db` exactly as fontdb's serial scan would,
/// parallelizing the file parsing where the scan semantics are replicated.
pub(super) fn load_system_fonts_parallel(db: &mut Database) {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let files = enumerate_system_font_files();
        load_font_files_parallel(db, &files);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        // Linux goes through fontconfig in fontdb (aliases included) and the
        // remaining targets are neither measured nor replicated; keep the
        // exact serial behavior there.
        db.load_system_fonts();
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
use cosmic_text::fontdb::FaceInfo;

#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::collections::HashSet;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::path::{Path, PathBuf};

/// Font file extensions fontdb loads, case-sensitive and in its exact match
/// shape (fontdb-0.23.0/src/lib.rs:374-376).
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn has_font_extension(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("ttf") | Some("ttc") | Some("TTF") | Some("TTC") | Some("otf") | Some("otc") | Some("OTF") | Some("OTC")
    )
}

/// fontdb 0.23 `canonicalize` (fontdb-0.23.0/src/lib.rs:308-352), replicated
/// exactly — including the quirk that its face-seeding branch can never run
/// (`entry.file_type()` does not follow symlinks, so `file_type.is_dir()` is
/// never true inside the symlink branch) and the consequence that non-symlink
/// paths are only deduplicated once some symlink has made `seen` non-empty.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn canonicalize_entry(
    path: PathBuf,
    entry: &std::fs::DirEntry,
    seen: &mut HashSet<PathBuf>,
) -> Option<(PathBuf, std::fs::FileType)> {
    let file_type = entry.file_type().ok()?;
    if !file_type.is_symlink() {
        if !seen.is_empty() {
            if seen.contains(&path) {
                return None;
            }
            seen.insert(path.clone());
        }

        return Some((path, file_type));
    }

    let stat = std::fs::metadata(&path).ok()?;
    if stat.is_symlink() {
        return None;
    }

    let canon = std::fs::canonicalize(path).ok()?;
    if seen.contains(&canon) {
        return None;
    }
    seen.insert(canon.clone());
    Some((canon, stat.file_type()))
}

/// fontdb 0.23 `load_fonts_dir_impl` (fontdb-0.23.0/src/lib.rs:354-387) as a
/// pure enumeration: depth-first in readdir order, recursing into each
/// directory as it is encountered, collecting font files instead of loading
/// them. The `seen` set is shared across the whole scan, exactly like the
/// serial implementation.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn enumerate_fonts_dir(dir: &Path, seen: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
    let fonts_dir = match std::fs::read_dir(dir) {
        Ok(dir) => dir,
        Err(_) => return,
    };

    for entry in fonts_dir.flatten() {
        let (path, file_type) = match canonicalize_entry(entry.path(), &entry, seen) {
            Some(v) => v,
            None => continue,
        };

        if file_type.is_file() {
            if has_font_extension(&path) {
                out.push(path);
            }
        } else if file_type.is_dir() {
            enumerate_fonts_dir(&path, seen, out);
        }
    }
}

/// The scan roots of fontdb 0.23 `load_system_fonts` in exact order
/// (fontdb-0.23.0/src/lib.rs:400-476), macOS edition.
#[cfg(target_os = "macos")]
fn enumerate_system_font_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    enumerate_fonts_dir(Path::new("/Library/Fonts"), &mut seen, &mut files);
    enumerate_fonts_dir(Path::new("/System/Library/Fonts"), &mut seen, &mut files);
    // Downloadable fonts, location varies on major macOS releases.
    if let Ok(dir) = std::fs::read_dir("/System/Library/AssetsV2") {
        for entry in dir {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with("com_apple_MobileAsset_Font")
            {
                enumerate_fonts_dir(&entry.path(), &mut seen, &mut files);
            }
        }
    }
    enumerate_fonts_dir(Path::new("/Network/Library/Fonts"), &mut seen, &mut files);

    if let Ok(ref home) = std::env::var("HOME") {
        let home_path = Path::new(home);
        enumerate_fonts_dir(&home_path.join("Library/Fonts"), &mut seen, &mut files);
    }
    files
}

/// The scan roots of fontdb 0.23 `load_system_fonts` in exact order
/// (fontdb-0.23.0/src/lib.rs:402-421), Windows edition.
#[cfg(target_os = "windows")]
fn enumerate_system_font_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    if let Some(ref system_root) = std::env::var_os("SYSTEMROOT") {
        let system_root_path = Path::new(system_root);
        enumerate_fonts_dir(&system_root_path.join("Fonts"), &mut seen, &mut files);
    } else {
        enumerate_fonts_dir(Path::new("C:\\Windows\\Fonts\\"), &mut seen, &mut files);
    }

    if let Ok(ref home) = std::env::var("USERPROFILE") {
        let home_path = Path::new(home);
        enumerate_fonts_dir(
            &home_path.join("AppData\\Local\\Microsoft\\Windows\\Fonts"),
            &mut seen,
            &mut files,
        );
        enumerate_fonts_dir(
            &home_path.join("AppData\\Roaming\\Microsoft\\Windows\\Fonts"),
            &mut seen,
            &mut files,
        );
    }
    files
}

/// Parse one contiguous chunk of the enumeration into a worker-local
/// database and return its faces in insertion order. `load_font_file` logs
/// and skips unreadable or malformed fonts exactly like the serial scan
/// loop, so per-file failure behavior is unchanged.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn parse_font_file_chunk(files: &[PathBuf]) -> Vec<FaceInfo> {
    let mut chunk_db = Database::new();
    for path in files {
        if let Err(e) = chunk_db.load_font_file(path) {
            log::warn!("Failed to load '{}' cause {}.", path.display(), e);
        }
    }
    chunk_db.faces().cloned().collect()
}

/// Parse `files` (in fontdb enumeration order) into `db` with the exact face
/// ordering the serial scan would produce. Workers own contiguous chunks so
/// per-file face batches concatenate in enumeration order when merged;
/// joining in chunk order keeps the merge fully deterministic. This is the
/// WW3D object-INI parallel-parse pattern (ww3d_asset_manager.rs) applied to
/// font files: parallel CPU/IO work, serial ordered merge.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn load_font_files_parallel(db: &mut Database, files: &[PathBuf]) {
    let worker_count = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(4)
        .min(files.len().max(1));
    let chunk_size = files.len().max(1).div_ceil(worker_count);
    let chunk_faces: Vec<Vec<FaceInfo>> = std::thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk_size)
            .map(|chunk| scope.spawn(move || parse_font_file_chunk(chunk)))
            .collect();
        // Join in enumeration order so faces keep exact scan precedence.
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .collect()
    });
    for faces in chunk_faces {
        for face in faces {
            db.push_face_info(face);
        }
    }
}

#[cfg(test)]
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod tests {
    use super::*;
    use cosmic_text::fontdb::Source;

    const INTER: &[u8] = include_bytes!("../tests/fixtures/fonts/Inter-Regular.ttf");
    const FIRA_MONO: &[u8] = include_bytes!("../tests/fixtures/fonts/FiraMono-Medium.ttf");

    fn face_source_path(face: &FaceInfo) -> Option<&Path> {
        // Scans only ever produce `Source::File`; shared-file mappings appear
        // later, when cosmic-text pins face data for shaping.
        match &face.source {
            Source::File(path) => Some(path.as_path()),
            _ => None,
        }
    }

    fn assert_same_face(scan_index: usize, serial: &FaceInfo, parallel: &FaceInfo) {
        assert_eq!(
            serial.post_script_name, parallel.post_script_name,
            "face {scan_index} post_script_name"
        );
        assert_eq!(
            serial.families.len(),
            parallel.families.len(),
            "face {scan_index} family count"
        );
        for (s, p) in serial.families.iter().zip(parallel.families.iter()) {
            assert_eq!(s.0, p.0, "face {scan_index} family name");
        }
        assert_eq!(serial.index, parallel.index, "face {scan_index} face index");
        assert_eq!(serial.weight, parallel.weight, "face {scan_index} weight");
        assert_eq!(serial.style, parallel.style, "face {scan_index} style");
        assert_eq!(serial.stretch, parallel.stretch, "face {scan_index} stretch");
        assert_eq!(
            serial.monospaced, parallel.monospaced,
            "face {scan_index} monospaced"
        );
        assert_eq!(
            face_source_path(serial),
            face_source_path(parallel),
            "face {scan_index} source path"
        );
    }

    /// The strong oracle: the parallel scan must produce exactly the database
    /// fontdb's own serial system scan produces on this machine — same faces,
    /// same order, same sources.
    #[test]
    fn parallel_scan_matches_fontdb_serial_system_scan() {
        let mut serial = Database::new();
        serial.load_system_fonts();
        let mut parallel = Database::new();
        load_system_fonts_parallel(&mut parallel);
        assert_eq!(
            serial.len(),
            parallel.len(),
            "parallel scan must find the same number of faces as the serial scan"
        );
        for (index, (serial_face, parallel_face)) in
            serial.faces().zip(parallel.faces()).enumerate()
        {
            assert_same_face(index, serial_face, parallel_face);
        }
    }

    /// Order oracle with controlled input: faces land in the exact order of
    /// the file list regardless of chunking, and every face of one file stays
    /// contiguous. Uses a non-alphabetical explicit list so a regression to
    /// unordered or per-worker-interleaved merging fails loudly.
    #[test]
    fn parallel_parse_preserves_enumeration_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let inter = dir.path().join("zz_inter.ttf");
        let fira = dir.path().join("aa_fira.ttf");
        let inter_two = dir.path().join("mm_inter_two.ttf");
        std::fs::write(&inter, INTER).expect("write inter");
        std::fs::write(&fira, FIRA_MONO).expect("write fira");
        std::fs::write(&inter_two, INTER).expect("write inter copy");

        // Deliberately neither alphabetical nor reverse-alphabetical.
        let files = vec![inter_two.clone(), fira.clone(), inter.clone()];
        let mut db = Database::new();
        load_font_files_parallel(&mut db, &files);

        let sources: Vec<PathBuf> = db
            .faces()
            .filter_map(|face| face_source_path(face).map(|p| p.to_path_buf()))
            .collect();
        assert_eq!(
            sources,
            vec![inter_two, fira, inter],
            "merged face order must equal the enumeration order"
        );
        let post_script_names: Vec<&str> = db
            .faces()
            .map(|face| face.post_script_name.as_str())
            .collect();
        assert_eq!(
            post_script_names.first().copied(),
            post_script_names.last().copied(),
            "the two Inter copies bracket the list with the same face"
        );
    }

    /// Enumeration equivalence oracle on a controlled tree: walking the same
    /// root with fontdb's own public `load_fonts_dir` and with this module's
    /// enumeration plus parse must produce the same ordered source list —
    /// including the symlink-canonicalization quirks, since fontdb's dedup
    /// behavior for symlinked directories is intentionally replicated.
    #[test]
    fn enumeration_matches_fontdb_load_fonts_dir() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        std::fs::write(root.join("a.ttf"), INTER).expect("write a.ttf");
        std::fs::write(root.join("b.otf"), FIRA_MONO).expect("write b.otf");
        std::fs::write(root.join("ignore.txt"), b"not a font").expect("write txt");
        let sub = root.join("sub");
        std::fs::create_dir(&sub).expect("mkdir sub");
        std::fs::write(sub.join("c.ttf"), INTER).expect("write c.ttf");
        let deep = sub.join("deep");
        std::fs::create_dir(&deep).expect("mkdir deep");
        std::fs::write(deep.join("d.ttc"), INTER).expect("write d.ttc");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&sub, root.join("linkdir")).expect("symlink");
        }

        let mut serial = Database::new();
        serial.load_fonts_dir(root);
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        enumerate_fonts_dir(root, &mut seen, &mut files);
        let mut parallel = Database::new();
        load_font_files_parallel(&mut parallel, &files);

        let serial_sources: Vec<PathBuf> = serial
            .faces()
            .filter_map(|face| face_source_path(face).map(|p| p.to_path_buf()))
            .collect();
        let parallel_sources: Vec<PathBuf> = parallel
            .faces()
            .filter_map(|face| face_source_path(face).map(|p| p.to_path_buf()))
            .collect();
        assert_eq!(
            serial_sources, parallel_sources,
            "enumeration+merge must reproduce fontdb's ordered source list"
        );
        assert!(
            !serial_sources.is_empty(),
            "fixture tree must actually exercise the scan"
        );
    }

    /// A scan of nothing stays empty rather than panicking or fabricating
    /// faces; missing roots are skipped exactly like fontdb.
    #[test]
    fn missing_directory_enumerates_to_empty() {
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        enumerate_fonts_dir(
            Path::new("/definitely/not/a/font/directory"),
            &mut seen,
            &mut files,
        );
        assert!(files.is_empty());
        let mut db = Database::new();
        load_font_files_parallel(&mut db, &files);
        assert!(db.is_empty());
    }
}
