use super::*;

use std::fs;
use std::io::{self, Read, Write};
use std::sync::Arc;

use crate::common::ascii_string::AsciiString;
use crate::common::system::archive_file::ArchiveFileTrait;

#[test]
fn archive_member_belongs_to_the_named_receiving_mount() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("retail.big");
    create_test_big_file(&path).unwrap();
    let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();
    let mut receiving = BigArchiveBackend::new();
    let peer = BigArchiveBackend::new();
    receiving
        .mount_archive_bytes("archives/Retail.big", bytes)
        .unwrap();
    assert!(receiving.archive_contains("retail.big", "TEST.TXT"));
    assert!(!receiving.archive_contains("other.big", "test.txt"));
    assert!(!receiving.archive_contains("retail.big", "absent.txt"));
    assert!(!peer.archive_contains("retail.big", "test.txt"));
}

#[cfg(unix)]
#[test]
fn big_backend_search_paths_dedup_canonical_aliases_first_spelling() {
    use std::os::unix::fs::symlink;

    let fixture = tempfile::tempdir().unwrap();
    let real = fixture.path().join("RealInstall");
    fs::create_dir(&real).unwrap();
    let alias = fixture.path().join("AliasInstall");
    symlink(&real, &alias).unwrap();

    for (first, second) in [(real.clone(), alias.clone()), (alias.clone(), real.clone())] {
        let mut backend = BigArchiveBackend::new();
        backend.add_search_path(&first);
        backend.add_search_path(&second);
        assert_eq!(backend.search_paths, vec![first]);
    }
}

#[test]
fn memory_big_mount_supports_streams_and_rejects_invalid_replacement() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("retail.big");
    create_test_big_file(&path).unwrap();
    let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();

    let mut disk = BigFileSystem::new();
    disk.open_archive_file(&path).unwrap();
    let mut expected = Vec::new();
    disk.open_file("test.txt", 1).unwrap().read_to_end(&mut expected).unwrap();

    let mut owner = BigFileSystem::new();
    let peer = BigFileSystem::new();
    owner.mount_archive_bytes("retail.big", bytes.clone()).unwrap();
    assert!(!peer.does_file_exist("test.txt"));
    let mut streaming = owner.open_file("TEST.TXT", 0x101).unwrap();

    assert!(
        owner.mount_archive_bytes("RETAIL.BIG", bytes[..bytes.len() - 1].into()).is_err()
    );
    assert_eq!(owner.loaded_archive_count(), 1);
    let mut actual = Vec::new();
    owner.open_file("test.txt", 1).unwrap().read_to_end(&mut actual).unwrap();
    assert_eq!(actual, expected);

    owner.close_all_archive_files();
    actual.clear();
    streaming.read_to_end(&mut actual).unwrap();
    assert_eq!(actual, expected);
}

/// BIGF stores archive length little endian and directory fields big endian.
/// Each directory record describes its own payload, including duplicate names.
pub(crate) fn write_test_big(path: impl AsRef<Path>, entries: &[(&str, &[u8])]) -> io::Result<()> {
    let data_start = 16 + entries.iter().map(|(name, _)| 9 + name.len()).sum::<usize>();
    let length = data_start + entries.iter().map(|(_, bytes)| bytes.len()).sum::<usize>();
    let mut out = io::BufWriter::new(fs::File::create(path)?);
    out.write_all(BIG_FILE_IDENTIFIER)?;
    out.write_all(&(length as u32).to_le_bytes())?;
    out.write_all(&(entries.len() as u32).to_be_bytes())?;
    out.write_all(&(data_start as u32).to_be_bytes())?;
    let mut offset = data_start;
    for (name, bytes) in entries {
        out.write_all(&(offset as u32).to_be_bytes())?;
        out.write_all(&(bytes.len() as u32).to_be_bytes())?;
        out.write_all(name.as_bytes())?;
        out.write_all(&[0])?;
        offset += bytes.len();
    }
    for (_, bytes) in entries {
        out.write_all(bytes)?;
    }
    out.flush()
}

fn create_test_big_file(path: impl AsRef<Path>) -> io::Result<()> {
    write_test_big(path, &[("test.txt", b"Hello World")])
}

#[test]
fn test_big_file_header_parsing() {
    let dir = tempfile::tempdir().unwrap();
    let test_file = dir.path().join("header.big");
    create_test_big_file(&test_file).unwrap();

    let mut big_file = BigFile::new();
    assert!(big_file.open(test_file).is_ok());

    assert!(big_file.header.is_some());
    let header = big_file.header.as_ref().unwrap();
    assert_eq!(header.magic, *BIG_FILE_IDENTIFIER);
    assert_eq!(header.file_count, 1);
}

#[test]
fn test_big_file_extraction() {
    let dir = tempfile::tempdir().unwrap();
    let test_file = dir.path().join("extract.big");
    create_test_big_file(&test_file).unwrap();

    let mut big_file = BigFile::new();
    big_file.open(test_file).unwrap();

    let mut reader = big_file.open_file("test.txt", 0).unwrap();
    let mut content = String::new();
    reader.read_to_string(&mut content).unwrap();

    assert_eq!(content, "Hello World");
}

#[test]
fn test_big_file_system() {
    let dir = tempfile::tempdir().unwrap();
    let test_file = dir.path().join("system.big");
    create_test_big_file(&test_file).unwrap();

    let mut big_system = BigFileSystem::new();
    big_system.open_archive_file(test_file).unwrap();

    assert!(big_system.does_file_exist("test.txt"));
    assert!(!big_system.does_file_exist("nonexistent.txt"));

    let loaded_files = big_system.get_loaded_big_files();
    assert_eq!(loaded_files.len(), 1);
}

#[test]
fn wildcard_matching_covers_common_patterns() {
    assert!(super::wildcard_match("music.big", "music.big"));
    assert!(super::wildcard_match("music.big", "*.big"));
    assert!(super::wildcard_match("music.big", "m?sic.*"));
    assert!(super::wildcard_match("data/audio/mix.big", "data/*/*.big"));
    assert!(!super::wildcard_match("music.big", "*.mix"));
    assert!(!super::wildcard_match("voice.big", "music.*"));
}

#[test]
fn directory_masks_respect_exact_matches() {
    use tempfile::tempdir;

    let dir = tempdir().unwrap();
    let music_path = dir.path().join("Music.big");
    let support_path = dir.path().join("Support.big");
    create_test_big_file(&music_path).unwrap();
    create_test_big_file(&support_path).unwrap();

    let mut system = BigFileSystem::new();
    system
        .load_big_files_from_directory(dir.path().to_str().unwrap(), "Music.big", false)
        .unwrap();

    assert!(system.does_file_exist("test.txt"));
    assert_eq!(system.get_loaded_big_files().len(), 1);

    let mut system_case = BigFileSystem::new();
    system_case
        .load_big_files_from_directory(dir.path().to_str().unwrap(), "support.BIG", false)
        .unwrap();
    assert_eq!(system_case.get_loaded_big_files().len(), 1);
}

#[cfg(unix)]
#[test]
fn directory_mount_keeps_linked_files_and_nested_install_dirs() {
    use std::os::unix::fs::symlink;

    let install = tempfile::tempdir().unwrap();
    let archive_dir = tempfile::tempdir().unwrap();
    let linked_archive = archive_dir.path().join("Content.big");
    create_test_big_file(&linked_archive).unwrap();
    symlink(&linked_archive, install.path().join("Linked.big")).unwrap();
    symlink(archive_dir.path(), install.path().join("Data")).unwrap();
    symlink(archive_dir.path().join("missing"), install.path().join("Broken.big")).unwrap();

    let mut system = BigFileSystem::new();
    assert!(system
        .load_big_files_from_directory(install.path().to_str().unwrap(), "*.big", false)
        .unwrap());
    let loaded = system.get_loaded_big_files();
    assert_eq!(loaded.len(), 2);
    assert!(loaded.iter().any(|path| path.as_str().ends_with("/Linked.big")));
    assert!(loaded.iter().any(|path| path.as_str().ends_with("/Data/Content.big")));
}

#[cfg(unix)]
#[test]
fn startup_scan_roots_dedup_canonical_aliases_preserving_first_spelling() {
    use std::os::unix::fs::symlink;

    let fixture = tempfile::tempdir().unwrap();
    let real = fixture.path().join("RealInstall");
    fs::create_dir(&real).unwrap();
    create_test_big_file(&real.join("Root.big")).unwrap();
    let alias = fixture.path().join("AliasInstall");
    symlink(&real, &alias).unwrap();

    for (first, second) in [(real.clone(), alias.clone()), (alias.clone(), real.clone())] {
        let mut system = BigFileSystem::new();
        system.load_startup_big_files(&[first.clone(), second]);
        assert_eq!(system.archives.len(), 1);
        assert!(system.archives[0].path.starts_with(&first));
    }
}

#[cfg(unix)]
#[test]
fn startup_directory_reuse_preserves_mount_order_aliases_and_later_mods() {
    use std::os::unix::fs::symlink;

    let install = tempfile::tempdir().unwrap();
    let root = install.path();
    let data = root.join("Data");
    let nested = data.join("Nested");
    fs::create_dir_all(&nested).unwrap();
    let nested_big = nested.join("Content.BIG");
    write_test_big(&nested_big, &[("test.txt", b"Nested Data")]).unwrap();
    create_test_big_file(&root.join("a-root.big")).unwrap();
    create_test_big_file(&root.join("ignored.mix")).unwrap();
    fs::write(nested.join("invalid.big"), b"invalid archive").unwrap();
    symlink(&nested_big, root.join("Linked.big")).unwrap();
    symlink(&data, root.join("LinkedData")).unwrap();
    symlink(root.join("missing"), root.join("Broken.big")).unwrap();

    // An invalid path at the parent can claim the same normalized spelling
    // as a valid descendant during its first enumeration. The explicit
    // descendant root must still get its own subsequent mount attempt.
    let collision = root.join("Collision");
    fs::create_dir(&collision).unwrap();
    fs::write(root.join(r"Collision\Retry.big"), b"invalid archive").unwrap();
    create_test_big_file(&collision.join("Retry.big")).unwrap();

    let roots = [
        data,
        root.to_path_buf(),
        root.join("LinkedData"),
        root.join("Data/./Nested"),
        collision.clone(),
    ];
    let mut direct = BigFileSystem::new();
    for path in &roots {
        direct
            .load_big_files_from_directory(path.to_str().unwrap(), "*.big", false)
            .unwrap();
    }
    let mut startup = BigFileSystem::new();
    startup.load_startup_big_files(&roots);
    let archive_order = |system: &BigFileSystem| {
        system
            .archives
            .iter()
            .map(|archive| archive.path.as_os_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(archive_order(&startup), archive_order(&direct));
    assert!(
        startup
            .archives
            .iter()
            .any(|archive| archive.path == collision.join("Retry.big"))
    );
    let known_virtual_paths = |system: &BigFileSystem| {
        let mut paths = system.virtual_paths();
        paths.sort_unstable();
        paths
    };
    assert_eq!(known_virtual_paths(&startup), known_virtual_paths(&direct));
    let read_member = |files: &mut BigFileSystem| {
        let mut content = String::new();
        files
            .open_file("test.txt", 0)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        content
    };
    assert_eq!(read_member(&mut startup), "Nested Data");
    assert_eq!(read_member(&mut direct), "Nested Data");
    assert_eq!(
        startup.resolve_archive_filename(&AsciiString::from("test.txt")),
        direct.resolve_archive_filename(&AsciiString::from("test.txt")),
    );

    // A root-relative mod mask still discovers a file created after startup
    // and intentionally overrides the original declared winner.
    let mod_path = nested.join("mod.big");
    write_test_big(&mod_path, &[("test.txt", b"Modded Data")]).unwrap();
    assert!(
        startup
            .load_big_files_from_directory(
                root.to_str().unwrap(),
                " Data\\Nested\\Mod.BIG ; absent.big ",
                true,
            )
            .unwrap()
    );
    assert_eq!(read_member(&mut startup), "Modded Data");
    assert!(
        startup
            .resolve_archive_filename(&AsciiString::from("test.txt"))
            .unwrap()
            .as_str()
            .ends_with("/Data/Nested/mod.big")
    );
}

#[test]
fn directory_mount_indexes_successes_in_order_despite_invalid_archive() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.big");
    let last = dir.path().join("third.big");
    create_test_big_file(&first).unwrap();
    write_test_big(&last, &[("test.txt", b"Last Loaded")]).unwrap();
    fs::write(dir.path().join("second.big"), b"invalid archive").unwrap();

    for (overwrite, expected) in [(false, "Hello World"), (true, "Last Loaded")] {
        let mut system = BigFileSystem::new();
        assert!(
            system
                .load_big_files_from_directory(
                    dir.path().to_str().unwrap(),
                    "*.big",
                    overwrite,
                )
                .unwrap()
        );
        assert_eq!(system.get_loaded_big_files().len(), 2);
        let mut content = String::new();
        system
            .open_file("test.txt", 0)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, expected);
    }
}

fn read_serial(system: &mut BigFileSystem, virtual_path: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    system
        .open_file(virtual_path, 0)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

#[test]
fn archive_metadata_matches_the_selected_entry_for_duplicate_member_names() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("maps.big");
    let name = "Maps/Probe/Probe.map";
    write_test_big(
        &path,
        &[
            (name, b"first"),
            (r"MAPS\PROBE\PROBE.MAP", b"middle"),
            (name, b"replacement"),
        ],
    )
    .unwrap();

    for (overwrite, expected) in [(false, &b"first"[..]), (true, &b"replacement"[..])] {
        let mut system = BigFileSystem::new();
        assert!(
            system
                .load_big_files_from_directory(folder.path().to_str().unwrap(), "*.big", overwrite)
                .unwrap()
        );
        let info = system.file_info(&AsciiString::from(name)).unwrap();
        let bytes = read_serial(&mut system, name);
        assert_eq!(bytes, expected);
        assert_eq!((info.size_high, info.size_low), (0, bytes.len() as i32));
        assert_eq!((info.timestamp_high, info.timestamp_low), (0, 0));
    }
}

#[test]
fn localized_mission_speech_resolves_with_the_original_event_spelling() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("SpeechEnglishZH.big");
    let member = r"Data\Audio\Speech\English\xg1hu106.wav";
    let event = r"Data\Audio\Speech\English\\xg1hu106.wav";
    write_test_big(&path, &[(member, b"speech")]).unwrap();
    let mut archive = BigFileSystem::new();
    archive.open_archive_file(&path).unwrap();
    assert!(archive.does_file_exist(event));
    assert_eq!(read_serial(&mut archive, event), b"speech");
    assert!(archive.resolve_archive_filename(&event.into()).is_some());
    let snapshot = archive.read_snapshot();
    assert!(snapshot.contains(event));
    assert_eq!(snapshot.read_file(event).unwrap().unwrap(), b"speech");
    assert!(!snapshot.contains(r"Data\Audio\Speech\xg1hu106.wav"));
}

#[test]
fn startup_scan_skips_unselected_mods_but_explicit_pack_still_mounts() {
    let root = tempfile::tempdir().unwrap();
    let pack = root.path().join("Profile/Mods/Pack");
    std::fs::create_dir_all(&pack).unwrap();
    create_test_big_file(&pack.join("Custom.big")).unwrap();
    let mut system = BigFileSystem::new();
    system.load_startup_big_files(&[root.path().to_owned()]);
    assert_eq!(system.loaded_archive_count(), 0);
    system.mount_user_mod(&pack).unwrap();
    assert_eq!(system.loaded_archive_count(), 1);
}

#[test]
fn read_snapshot_concurrent_reads_match_serial_bytes() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("concurrent.big");
    let entries: Vec<(String, Vec<u8>)> = (0..6)
        .map(|index| {
            let mut bytes = vec![0u8; 96 * 1024];
            for (byte_index, byte) in bytes.iter_mut().enumerate() {
                *byte = (index as u8).wrapping_mul(31).wrapping_add(byte_index as u8);
            }
            (format!("entry{index}.bin"), bytes)
        })
        .collect();
    let borrowed: Vec<_> = entries
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    write_test_big(&path, &borrowed).unwrap();

    let mut system = BigFileSystem::new();
    system.open_archive_file(&path).unwrap();
    let expected: Vec<Vec<u8>> = entries.iter().map(|(name, _)| read_serial(&mut system, name)).collect();
    let snapshot = system.read_snapshot();

    // Cloned disk handles share one open file description on Unix; only
    // positional reads keep this fan-out race-free. Every thread hammers
    // every entry so seeks would corrupt most reads if any crept back in.
    std::thread::scope(|scope| {
        for worker in 0..8 {
            let snapshot = &snapshot;
            let entries = &entries;
            let expected = &expected;
            scope.spawn(move || {
                for round in 0..120 {
                    for (index, (name, _)) in entries.iter().enumerate() {
                        if (index + round + worker) % 2 == 0 {
                            let bytes = snapshot.read_file(name).unwrap().unwrap();
                            assert_eq!(bytes, expected[index], "worker {worker} round {round} {name}");
                        }
                    }
                }
            });
        }
    });
}
