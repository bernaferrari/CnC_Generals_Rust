use game_engine::common::ascii_string::AsciiString;
use game_engine::common::system::big_file_system::{BIG_FILE_IDENTIFIER, BigFileSystem};
use game_engine::common::system::file_system::FilenameList;
use std::fs;
use std::io::{self, Read, Write};

fn create_test_big_file(path: &str, entries: &[(&str, &[u8])]) -> Result<(), io::Error> {
    let mut file = fs::File::create(path)?;
    let directory_size: usize = entries
        .iter()
        .map(|(name, _)| 8usize + name.len() + 1)
        .sum();
    let first_file_offset = 0x10usize + directory_size;
    let archive_size =
        first_file_offset + entries.iter().map(|(_, data)| data.len()).sum::<usize>();

    file.write_all(BIG_FILE_IDENTIFIER)?;
    file.write_all(
        &u32::try_from(archive_size)
            .expect("test archive size should fit u32")
            .to_le_bytes(),
    )?;
    file.write_all(
        &u32::try_from(entries.len())
            .expect("test entry count should fit u32")
            .to_be_bytes(),
    )?;
    file.write_all(
        &u32::try_from(first_file_offset)
            .expect("test first file offset should fit u32")
            .to_be_bytes(),
    )?;

    let mut offset = first_file_offset;
    for (name, data) in entries {
        file.write_all(
            &u32::try_from(offset)
                .expect("test file offset should fit u32")
                .to_be_bytes(),
        )?;
        file.write_all(
            &u32::try_from(data.len())
                .expect("test file size should fit u32")
                .to_be_bytes(),
        )?;
        file.write_all(name.as_bytes())?;
        file.write_all(&[0])?;
        offset += data.len();
    }

    for (_, data) in entries {
        file.write_all(data)?;
    }

    Ok(())
}

#[test]
fn open_archive_file_uses_later_archive_as_loose_override() {
    let dir = tempfile::tempdir().unwrap();
    let base_path = dir.path().join("Base.big");
    let patch_path = dir.path().join("Patch.big");
    create_test_big_file(
        base_path.to_str().unwrap(),
        &[("Data/INI/Object.ini", b"base")],
    )
    .unwrap();
    create_test_big_file(
        patch_path.to_str().unwrap(),
        &[("data\\ini\\object.ini", b"patch")],
    )
    .unwrap();

    let mut system = BigFileSystem::new();
    system.open_archive_file(&base_path).unwrap();
    system.open_archive_file(&patch_path).unwrap();

    assert!(system.does_file_exist("DATA/INI/OBJECT.INI"));

    let mut reader = system.open_file("Data/INI/Object.ini", 0).unwrap();
    let mut content = String::new();
    reader.read_to_string(&mut content).unwrap();
    assert_eq!(content, "patch");

    let owner = system
        .resolve_archive_filename(&AsciiString::from("data/ini/object.ini"))
        .expect("owner archive");
    assert!(owner.as_str().ends_with("Patch.big"));
}

#[test]
fn directory_listing_normalizes_case_and_slashes() {
    let dir = tempfile::tempdir().unwrap();
    let archive_path = dir.path().join("Assets.big");
    create_test_big_file(
        archive_path.to_str().unwrap(),
        &[
            ("Data\\INI\\Object\\AmericaVehicle.ini", b"vehicle"),
            ("Data/INI/Object/AmericaInfantry.ini", b"infantry"),
            ("Data/INI/Object/Nested/AmericaNested.ini", b"nested"),
            ("Data/INI/Upgrade.ini", b"upgrade"),
        ],
    )
    .unwrap();

    let mut system = BigFileSystem::new();
    system.open_archive_file(&archive_path).unwrap();

    let mut non_recursive = FilenameList::new();
    system.collect_matching_files(
        &AsciiString::from("data/ini/object"),
        &AsciiString::from("*.INI"),
        &mut non_recursive,
        false,
    );
    let non_recursive_files = non_recursive
        .iter()
        .map(|name| name.as_str().replace('\\', "/").to_lowercase())
        .collect::<Vec<_>>();

    assert_eq!(
        non_recursive_files,
        vec![
            "data/ini/object/americainfantry.ini".to_string(),
            "data/ini/object/americavehicle.ini".to_string(),
            "data/ini/object/nested/americanested.ini".to_string()
        ]
    );

    let mut recursive = FilenameList::new();
    system.collect_matching_files(
        &AsciiString::from("data/ini"),
        &AsciiString::from("*.ini"),
        &mut recursive,
        true,
    );

    assert_eq!(recursive.len(), 4);
    assert!(recursive.contains(&AsciiString::from("Data/INI/Upgrade.ini")));
}

#[test]
fn loading_mapped_images_keeps_a_running_archive_mounted() {
    use game_engine::common::common_services::CommonServicesScope;
    use game_engine::common::ini::ini_mapped_image::{ImageCollection, ensure_mapped_image_collection};
    use game_engine::common::system::big_file_system::BigArchiveBackend;
    use game_engine::common::system::file_system::get_file_system;
    use game_engine::common::system::subsystem_interface::SubsystemInterface;

    let _owner = CommonServicesScope::new();
    let dir = tempfile::tempdir().unwrap();
    let member = "Data/INI/MappedImages/TextureSize_512/FrameTest.ini";
    create_test_big_file(
        dir.path().join("Images.big").to_str().unwrap(),
        &[(member, b"MappedImage RenderFrameFixture\n  Texture = fixture.tga\nEnd\n")],
    )
    .unwrap();
    let fs = get_file_system();
    {
        let mut fs = fs.lock().unwrap();
        fs.ensure_backend(BigArchiveBackend::new).add_search_path(dir.path());
        fs.init().unwrap();
        assert!(fs.does_file_exist(member));
    }
    ImageCollection::load_global(512);
    assert!(fs.lock().unwrap().does_file_exist(member));
    let collection = ensure_mapped_image_collection();
    assert_eq!(
        collection.read().find_image_by_name("RenderFrameFixture").unwrap().get_filename(),
        "fixture.tga"
    );
}

#[test]
fn later_search_roots_append_without_reopening_earlier_archives() {
    use game_engine::common::system::big_file_system::BigArchiveBackend;
    use game_engine::common::system::file_system::FileSystemBackend;

    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let write_archive = |root: &std::path::Path, files: &[(&str, &[u8])]| {
        create_test_big_file(root.join("Assets.big").to_str().unwrap(), files).unwrap();
    };
    write_archive(first.path(), &[("First.txt", b"one")]);
    write_archive(second.path(), &[("Second.txt", b"two")]);
    let mut archives = BigArchiveBackend::new();
    archives.add_search_path(first.path());
    archives.init();

    // Root admission keeps the mounted index until an explicit reset.
    create_test_big_file(
        first.path().join("Added.big").to_str().unwrap(),
        &[("Added.txt", b"new")],
    )
    .unwrap();
    archives.add_search_path(second.path());
    archives.init();
    assert!(archives.does_file_exist("First.txt"));
    assert!(archives.does_file_exist("Second.txt"));
    assert!(!archives.does_file_exist("Added.txt"));

    archives.reset();
    archives.init();
    assert!(archives.does_file_exist("First.txt"));
    assert!(archives.does_file_exist("Second.txt"));
    assert!(archives.does_file_exist("Added.txt"));
}

#[test]
fn indexed_directory_listing_tracks_archive_replacement_and_removal() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("Assets.big");
    let patch = dir.path().join("Patch.big");
    create_test_big_file(
        archive.to_str().unwrap(),
        &[
            (r"Data\INI\Nested\A.ini", b"a"),
            ("Data/INI/Note.txt", b"note"),
            ("Data/INI2/Nearby.ini", b"nearby"),
        ],
    )
    .unwrap();
    create_test_big_file(
        patch.to_str().unwrap(),
        &[("data/ini/nested/a.ini", b"override"), ("data/ini/B.ini", b"b")],
    )
    .unwrap();

    let list = |system: &BigFileSystem, pattern: &str| {
        let mut files = FilenameList::new();
        system.collect_matching_files(
            &AsciiString::from(r"/DATA\INI/"),
            &AsciiString::from(pattern),
            &mut files,
            false,
        );
        files.iter().map(|name| name.as_str().to_owned()).collect::<Vec<_>>()
    };

    let mut system = BigFileSystem::new();
    system.open_archive_file(&archive).unwrap();
    assert_eq!(list(&system, "*.INI"), ["Data/INI/Nested/A.ini"]);
    assert_eq!(list(&system, "?.ini"), ["Data/INI/Nested/A.ini"]);
    assert_eq!(list(&system, ""), ["Data/INI/Nested/A.ini", "Data/INI/Note.txt"]);

    system.open_archive_file(&patch).unwrap();
    assert_eq!(list(&system, "*.ini"), ["data/ini/B.ini", "data/ini/nested/a.ini"]);
    system.close_archive_file(patch.to_str().unwrap());
    assert_eq!(list(&system, "*.ini"), ["Data/INI/Nested/A.ini"]);
    system.close_all_archive_files();
    assert!(list(&system, "*.ini").is_empty());

    system.open_archive_file(patch).unwrap();
    assert_eq!(list(&system, "*.ini"), ["data/ini/B.ini", "data/ini/nested/a.ini"]);
}

#[test]
fn buffered_big_directory_rejects_an_unterminated_entry_name() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("Truncated.big");
    create_test_big_file(archive.to_str().unwrap(), &[("Filename.ini", b"")]).unwrap();
    let file = fs::OpenOptions::new().write(true).open(&archive).unwrap();
    file.set_len(file.metadata().unwrap().len() - 1).unwrap();
    let mut system = BigFileSystem::new();
    assert_eq!(
        system.open_archive_file(archive).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof,
    );
    assert_eq!(system.total_virtual_files(), 0);
}

#[test]
fn replacing_a_patch_at_the_same_path_restores_older_members() {
    let directory = tempfile::tempdir().unwrap();
    let base = directory.path().join("Base.big");
    let patch = directory.path().join("Patch.big");
    let replacement = directory.path().join("Replacement.big");
    create_test_big_file(base.to_str().unwrap(), &[("Data/Old.ini", b"base")]).unwrap();
    create_test_big_file(
        patch.to_str().unwrap(),
        &[("Data/Old.ini", b"patch"), ("Data/Removed.ini", b"gone")],
    )
    .unwrap();
    create_test_big_file(
        replacement.to_str().unwrap(),
        &[("Data/Current.ini", b"current")],
    )
    .unwrap();

    let mut system = BigFileSystem::new();
    system.open_archive_file(&base).unwrap();
    system.open_archive_file(&patch).unwrap();
    let list = |system: &BigFileSystem| {
        let mut names = FilenameList::new();
        system.collect_matching_files(
            &AsciiString::from("Data"),
            &AsciiString::from("*.ini"),
            &mut names,
            true,
        );
        names.iter().map(|name| name.as_str().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(list(&system), ["Data/Old.ini", "Data/Removed.ini"]);

    fs::rename(replacement, &patch).unwrap();
    system.open_archive_file(&patch).unwrap();
    assert_eq!(list(&system), ["Data/Current.ini", "Data/Old.ini"]);
    let mut reader = system.open_file("Data/Old.ini", 0).unwrap();
    let mut data = String::new();
    reader.read_to_string(&mut data).unwrap();
    assert_eq!(data, "base");
}
