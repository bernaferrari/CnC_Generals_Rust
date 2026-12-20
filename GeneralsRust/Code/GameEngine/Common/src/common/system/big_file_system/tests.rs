use super::*;

use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::Arc;

use crate::common::ascii_string::AsciiString;
use crate::common::system::archive_file::ArchiveFileTrait;

#[test]
fn archive_member_belongs_to_the_named_receiving_mount() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("retail.big");
    create_test_big_file(path.to_str().unwrap()).unwrap();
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
    create_test_big_file(path.to_str().unwrap()).unwrap();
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

fn create_test_big_file(path: &str) -> Result<(), io::Error> {
    let mut file = fs::File::create(path)?;

    // Write BIG file header
    file.write_all(BIG_FILE_IDENTIFIER)?; // Magic
    file.write_all(&100u32.to_le_bytes())?; // Archive size
    file.write_all(&1u32.to_be_bytes())?; // File count
    file.write_all(&50u32.to_be_bytes())?; // First file offset

    // Write file entry
    file.write_all(&50u32.to_be_bytes())?; // File offset
    file.write_all(&11u32.to_be_bytes())?; // File size
    file.write_all(b"test.txt\0")?; // Filename

    // Pad to offset 50
    let current_pos = file.seek(SeekFrom::Current(0))? as usize;
    let padding = 50 - current_pos;
    file.write_all(&vec![0u8; padding])?;

    // Write file content
    file.write_all(b"Hello World")?;

    Ok(())
}

#[test]
fn test_big_file_header_parsing() {
    let test_file = "test_header.big";
    create_test_big_file(test_file).unwrap();

    let mut big_file = BigFile::new();
    assert!(big_file.open(test_file).is_ok());

    assert!(big_file.header.is_some());
    let header = big_file.header.as_ref().unwrap();
    assert_eq!(header.magic, *BIG_FILE_IDENTIFIER);
    assert_eq!(header.file_count, 1);

    // Cleanup
    let _ = fs::remove_file(test_file);
}

#[test]
fn test_big_file_extraction() {
    let test_file = "test_extract.big";
    create_test_big_file(test_file).unwrap();

    let mut big_file = BigFile::new();
    big_file.open(test_file).unwrap();

    let mut reader = big_file.open_file("test.txt", 0).unwrap();
    let mut content = String::new();
    reader.read_to_string(&mut content).unwrap();

    assert_eq!(content, "Hello World");

    // Cleanup
    let _ = fs::remove_file(test_file);
}

#[test]
fn test_big_file_system() {
    let test_file = "test_system.big";
    create_test_big_file(test_file).unwrap();

    let mut big_system = BigFileSystem::new();
    big_system.open_archive_file(test_file).unwrap();

    assert!(big_system.does_file_exist("test.txt"));
    assert!(!big_system.does_file_exist("nonexistent.txt"));

    let loaded_files = big_system.get_loaded_big_files();
    assert_eq!(loaded_files.len(), 1);

    // Cleanup
    let _ = fs::remove_file(test_file);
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
    create_test_big_file(music_path.to_str().unwrap()).unwrap();
    create_test_big_file(support_path.to_str().unwrap()).unwrap();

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
    create_test_big_file(linked_archive.to_str().unwrap()).unwrap();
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
    create_test_big_file(real.join("Root.big").to_str().unwrap()).unwrap();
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
    create_test_big_file(nested_big.to_str().unwrap()).unwrap();
    let mut nested_file = fs::OpenOptions::new()
        .write(true)
        .open(&nested_big)
        .unwrap();
    nested_file.seek(SeekFrom::Start(50)).unwrap();
    nested_file.write_all(b"Nested Data").unwrap();
    drop(nested_file);
    create_test_big_file(root.join("a-root.big").to_str().unwrap()).unwrap();
    create_test_big_file(root.join("ignored.mix").to_str().unwrap()).unwrap();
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
    create_test_big_file(collision.join("Retry.big").to_str().unwrap()).unwrap();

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
    create_test_big_file(mod_path.to_str().unwrap()).unwrap();
    let mut mod_file = fs::OpenOptions::new().write(true).open(&mod_path).unwrap();
    mod_file.seek(SeekFrom::Start(50)).unwrap();
    mod_file.write_all(b"Modded Data").unwrap();
    drop(mod_file);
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
    create_test_big_file(first.to_str().unwrap()).unwrap();
    create_test_big_file(last.to_str().unwrap()).unwrap();
    fs::write(dir.path().join("second.big"), b"invalid archive").unwrap();
    let mut file = fs::OpenOptions::new().write(true).open(&last).unwrap();
    file.seek(SeekFrom::Start(50)).unwrap();
    file.write_all(b"Last Loaded").unwrap();
    drop(file);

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

fn create_multi_entry_big_file(path: &str, entries: &[(&str, Vec<u8>)]) -> Result<(), io::Error> {
    // Same mixed-endian layout create_test_big_file produces: LE magic
    // header fields for size, BE table fields the parser expects.
    let mut table_len = 0usize;
    for (name, _) in entries {
        table_len += 8 + name.len() + 1;
    }
    let data_start = 16 + table_len;
    let mut offsets = Vec::new();
    let mut cursor = data_start;
    for (_, bytes) in entries {
        offsets.push(cursor);
        cursor += bytes.len();
    }

    let mut file = fs::File::create(path)?;
    file.write_all(BIG_FILE_IDENTIFIER)?;
    file.write_all(&(cursor as u32).to_le_bytes())?;
    file.write_all(&(entries.len() as u32).to_be_bytes())?;
    file.write_all(&(data_start as u32).to_be_bytes())?;
    for ((name, bytes), offset) in entries.iter().zip(offsets.iter()) {
        let _ = bytes;
        file.write_all(&(*offset as u32).to_be_bytes())?;
        file.write_all(&(entries.iter().find(|(n, _)| n == name).unwrap().1.len() as u32).to_be_bytes())?;
        file.write_all(name.as_bytes())?;
        file.write_all(&[0u8])?;
    }
    for (_, bytes) in entries {
        file.write_all(bytes)?;
    }
    Ok(())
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
fn localized_mission_speech_resolves_with_the_original_event_spelling() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("SpeechEnglishZH.big");
    let member = r"Data\Audio\Speech\English\xg1hu106.wav";
    let event = r"Data\Audio\Speech\English\\xg1hu106.wav";
    create_multi_entry_big_file(path.to_str().unwrap(), &[(member, b"speech".to_vec())]).unwrap();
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
    create_test_big_file(pack.join("Custom.big").to_str().unwrap()).unwrap();
    let mut system = BigFileSystem::new();
    system.load_startup_big_files(&[root.path().to_owned()]);
    assert_eq!(system.loaded_archive_count(), 0);
    system.mount_user_mod(&pack).unwrap();
    assert_eq!(system.loaded_archive_count(), 1);
}

#[test]
fn read_snapshot_matches_serial_extraction_bytes_for_disk_and_memory() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("multi.big");
    let entries: Vec<(&str, Vec<u8>)> = vec![
        ("alpha.txt", b"alpha-bytes".to_vec()),
        ("nested/beta.txt", b"beta".repeat(2048)),
        ("gamma.txt", vec![7u8; 50_000]),
    ];
    create_multi_entry_big_file(path.to_str().unwrap(), &entries).unwrap();

    let mut disk = BigFileSystem::new();
    disk.open_archive_file(&path).unwrap();
    let snapshot = disk.read_snapshot();
    assert!(snapshot.is_current_for(&disk));
    for (name, expected) in &entries {
        assert_eq!(&read_serial(&mut disk, name), expected, "serial {name}");
        assert_eq!(
            snapshot.read_file(name).unwrap().as_deref(),
            Some(expected.as_slice()),
            "snapshot {name}"
        );
    }
    assert!(snapshot.read_file("absent.txt").unwrap().is_none());
    assert!(snapshot.contains("ALPHA.TXT"));
    assert!(!snapshot.contains("absent.txt"));

    let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();
    let mut memory = BigFileSystem::new();
    memory.mount_archive_bytes("multi.big", bytes).unwrap();
    let memory_snapshot = memory.read_snapshot();
    for (name, expected) in &entries {
        assert_eq!(
            memory_snapshot.read_file(name).unwrap().as_deref(),
            Some(expected.as_slice()),
            "memory snapshot {name}"
        );
    }
}

#[test]
fn read_snapshot_replicates_override_precedence_and_detects_late_mounts() {
    let folder = tempfile::tempdir().unwrap();
    let first = folder.path().join("first.big");
    let last = folder.path().join("last.big");
    create_test_big_file(first.to_str().unwrap()).unwrap();
    create_test_big_file(last.to_str().unwrap()).unwrap();
    let mut rewrite = fs::OpenOptions::new().write(true).open(&last).unwrap();
    rewrite.seek(SeekFrom::Start(50)).unwrap();
    rewrite.write_all(b"Last Loaded").unwrap();
    drop(rewrite);

    for (overwrite, expected) in [(false, b"Hello World".to_vec()), (true, b"Last Loaded".to_vec())] {
        let mut system = BigFileSystem::new();
        system
            .load_big_files_from_directory(folder.path().to_str().unwrap(), "*.big", overwrite)
            .unwrap();
        let serial = read_serial(&mut system, "test.txt");
        assert_eq!(serial, expected);
        let snapshot = system.read_snapshot();
        assert_eq!(snapshot.read_file("test.txt").unwrap().as_deref(), Some(expected.as_slice()));

        // A late mount invalidates the captured view exactly once.
        assert!(snapshot.is_current_for(&system));
        let extra = folder.path().join("extra.big");
        create_test_big_file(extra.to_str().unwrap()).unwrap();
        system.open_archive_file(&extra).unwrap();
        assert!(!snapshot.is_current_for(&system));
        let recaptured = system.read_snapshot();
        assert!(recaptured.is_current_for(&system));
        std::fs::remove_file(&extra).unwrap();
    }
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
    let borrowed: Vec<(&str, Vec<u8>)> = entries
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.clone()))
        .collect();
    create_multi_entry_big_file(path.to_str().unwrap(), &borrowed).unwrap();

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
