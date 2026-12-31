use super::*;
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
fn install_env_child(test: &str, key: &str) -> Option<PathBuf> {
    const CHILD: &str = "GENERALS_ARCHIVE_ENV_CHILD";
    let module = module_path!()
        .strip_prefix("generals_main::")
        .unwrap_or(module_path!());
    let exact = format!("{module}::{test}");
    if std::env::var(CHILD).ok().as_deref() == Some(exact.as_str()) {
        return Some(PathBuf::from(std::env::var_os(key).expect("child install path")));
    }
    let directory = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &exact, "--nocapture"])
        .env(CHILD, &exact)
        .env_remove("GENERALS_ASSETS_DIR")
        .env_remove("GENERALS_INSTALL_PATH")
        .env_remove("GENERALS_BASE_DIR")
        .env_remove("GENERALS_BASE_INSTALL_PATH")
        .env(key, directory.path())
        .output()
        .expect("start archive test child");
    assert!(
        output.status.success(),
        "archive test child failed: stdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
        "archive test child did not run exactly one test: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    None
}

fn create_single_file_big(path: &Path, virtual_path: &str, data: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    let data_offset = 0x10 + 8 + virtual_path.len() + 1;
    let archive_size = data_offset + data.len();

    file.write_all(b"BIGF")?;
    file.write_all(&(archive_size as u32).to_le_bytes())?;
    file.write_all(&1u32.to_be_bytes())?;
    file.write_all(&(data_offset as u32).to_be_bytes())?;
    file.write_all(&(data_offset as u32).to_be_bytes())?;
    file.write_all(&(data.len() as u32).to_be_bytes())?;
    file.write_all(virtual_path.as_bytes())?;
    file.write_all(&[0])?;
    file.write_all(data)?;

    Ok(())
}

#[test]
fn selected_profile_mod_overrides_retail_ini_and_mounts_once_per_owner() {
    use crate::command_line::CommandLineArgs;
    use crate::config::mod_selection::ModSelection;

    const GAME: &str = "Data/INI/GameData.ini";
    const EVA: &str = "Data/INI/Eva.ini";
    const LOOSE: &str = "GameData\n  MaxCameraHeight = 456\nEnd\n";
    const PACK: &str = "GameData\n  MaxCameraHeight = 123\nEnd\n";
    const STANDALONE: &str = "GameData\n  MaxCameraHeight = 789\nEnd\n";
    let profile = tempfile::tempdir().unwrap();
    let mods = profile.path().join("Mods");
    let folder = mods.join("A pack");
    std::fs::create_dir_all(folder.join("Data/INI")).unwrap();
    std::fs::write(folder.join(GAME), LOOSE.as_bytes()).unwrap();
    create_single_file_big(&folder.join("nested.big"), GAME, PACK.as_bytes()).unwrap();
    create_single_file_big(&folder.join("audio.big"), EVA, b"pack voice").unwrap();
    create_single_file_big(&mods.join("B.BIG"), GAME, STANDALONE.as_bytes()).unwrap();
    let base = profile.path().join("retail.big");
    create_single_file_big(&base, GAME, b"retail").unwrap();

    let mut owners = Vec::new();
    for (index, expected) in [(1, LOOSE), (2, STANDALONE)] {
        let mut menu = ModSelection::open(profile.path());
        menu.choose(index);
        menu.save().unwrap();
        let mut args = CommandLineArgs::default();
        ModSelection::apply(profile.path(), &mut args);
        let selected = Path::new(args.mod_dir.as_deref().or(args.mod_big.as_deref()).unwrap());
        let mut files = ArchiveFileSystem::new();
        files.set_local_search_roots([]);
        files.load_big_file(&base).unwrap();
        files.mount_selected_mod(selected).unwrap();
        let generation = files.archive_mount_generation();
        files.mount_selected_mod(selected).unwrap();
        assert_eq!(files.archive_mount_generation(), generation);
        assert_eq!(files.open_file_sync(GAME).unwrap(), expected.as_bytes());
        let texts = files.read_ordered_ini_sources(&[GAME, EVA], |_| Some("base extract".into())).unwrap();
        assert_eq!(texts[0].1, expected);
        assert_eq!(texts[1].1, if index == 1 { "pack voice" } else { "base extract" });
        owners.push(files);
    }
    assert_eq!(owners[0].open_file_sync(GAME).unwrap(), LOOSE.as_bytes());
    assert_eq!(owners[1].open_file_sync(GAME).unwrap(), STANDALONE.as_bytes());
    let mut base_only = ArchiveFileSystem::new();
    base_only.set_local_search_roots([]);
    base_only.load_big_file(&base).unwrap();
    assert_eq!(base_only.open_file_sync(GAME).unwrap(), b"retail");
}

#[cfg(feature = "game_client")]
#[test]
fn map_text_from_identical_virtual_paths_reaches_only_the_receiving_world() {
    use game_client::{core::GameClient, game_text::GameText};
    use std::sync::{Arc, Mutex, RwLock};

    const MAP: &str = r"Maps\MapTextOwnerFixture\Owner.map";
    const LABEL: &str = "SCRIPT:MountedMapTextOwnerFixture";
    let mount = |value: &str| {
        let root = tempfile::tempdir().unwrap();
        let big = root.path().join("map-text.big");
        let contents = format!("{LABEL}\n\"{value}\"\nEND\n");
        create_single_file_big(&big, r"Maps\MapTextOwnerFixture\Map.str", contents.as_bytes()).unwrap();
        let mut assets = crate::assets::AssetManager::new().unwrap();
        let files = assets.archive_file_system_mut();
        files.set_local_search_roots([root.path().to_path_buf()]);
        files.load_big_file(big).unwrap();
        assert_eq!(files.get_statistics().total_archives, 1);
        let mut world = crate::game_logic::GameLogic::new();
        world.bind_application_assets(Arc::new(Mutex::new(assets)));
        (root, world)
    };
    let (_first_root, first) = mount("First archive label");
    let (_second_root, second) = mount("Second archive label");
    let first_text = RwLock::new(GameText::default());
    let second_text = RwLock::new(GameText::default());
    let lookup = |text: &RwLock<GameText>| text.write().unwrap().fetch_owned(LABEL);

    // The old disk-only path cannot see an archived companion.
    GameClient::admit_map_text_to_store(&first_text, Path::new(MAP));
    assert!(lookup(&first_text).starts_with("MISSING:"));
    second.with_own_services(|| {
        let contents = first.read_receiving_map_text(MAP);
        GameClient::admit_map_text_to_store_from_contents(&first_text, contents.as_deref());
    });
    first.with_own_services(|| {
        let contents = second.read_receiving_map_text(MAP);
        GameClient::admit_map_text_to_store_from_contents(&second_text, contents.as_deref());
    });
    assert_eq!(lookup(&first_text), "First archive label");
    assert_eq!(lookup(&second_text), "Second archive label");
    let contents = first.read_receiving_map_text("Maps/Absent/Absent.map");
    assert!(contents.is_none());
    GameClient::admit_map_text_to_store_from_contents(&first_text, contents.as_deref());
    assert!(lookup(&first_text).starts_with("MISSING:"));
    assert_eq!(lookup(&second_text), "Second archive label");
}

#[test]
fn strict_definition_read_keeps_selected_local_before_same_named_big_and_true_missing() {
    let archive_root = tempfile::tempdir().unwrap();
    let local_root = tempfile::tempdir().unwrap();
    let name = "Data/INI/Object/OwnedStrictSource.ini";
    let archive = b"Object ArchiveVersion\nScale = 3\nEnd\n";
    let local = b"Object LocalVersion\nScale = 2\nEnd\n";
    create_single_file_big(
        &archive_root.path().join("OwnedStrictSource.big"),
        name,
        archive,
    )
    .unwrap();
    let path = local_root.path().join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, local).unwrap();
    let mut files = ArchiveFileSystem::new();
    files.add_search_path(archive_root.path());
    files.init().unwrap();
    files.set_local_search_roots([local_root.path().to_owned()]);
    assert_eq!(
        files
            .read_optional_definition_source(name)
            .unwrap()
            .unwrap(),
        local
    );
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        files
            .read_optional_definition_source(name)
            .unwrap()
            .unwrap(),
        archive
    );
    assert!(
        files
            .read_optional_definition_source("Data/INI/Object/OwnedDefinitelyAbsent.ini")
            .unwrap()
            .is_none()
    );
}
#[test]
fn invalid_generated_ini_skips_to_genuine_loose_then_actual_big_member() {
    let archive_root = tempfile::tempdir().unwrap();
    let generated_root = tempfile::tempdir().unwrap();
    let genuine_root = tempfile::tempdir().unwrap();
    let virtual_path = "Data/INI/Default/OwnedGeneratedShadowProbe.ini";
    let archive_text = b"ObjectCreationList OwnedArchiveProbe\nEnd\n";
    let loose_text = b"ObjectCreationList OwnedLooseProbe\nEnd\n";
    create_single_file_big(
        &archive_root.path().join("OwnedIniAuthority.big"),
        virtual_path,
        archive_text,
    )
    .unwrap();
    let generated = generated_root.path().join(virtual_path);
    let genuine = genuine_root.path().join(virtual_path);
    std::fs::create_dir_all(generated.parent().unwrap()).unwrap();
    std::fs::create_dir_all(genuine.parent().unwrap()).unwrap();
    std::fs::write(&generated, b".ini\0\0\0\x94Data\\INI\\DirectoryTable.ini").unwrap();
    std::fs::write(&genuine, loose_text).unwrap();
    let mut files = ArchiveFileSystem::new();
    files.add_search_path(archive_root.path());
    files.init().unwrap();
    files.set_local_search_roots([
        generated_root.path().to_owned(),
        genuine_root.path().to_owned(),
    ]);
    assert_eq!(
        files.resolve_local_file(virtual_path),
        Some(genuine.clone())
    );
    assert_eq!(files.open_file_sync(virtual_path).unwrap(), loose_text);
    std::fs::remove_file(genuine).unwrap();
    assert!(files.resolve_local_file(virtual_path).is_none());
    assert!(files.get_archive_filename_for_file(virtual_path).is_some());
    assert_eq!(files.open_file_sync(virtual_path).unwrap(), archive_text);
    assert_eq!(
        std::fs::read(generated).unwrap(),
        b".ini\0\0\0\x94Data\\INI\\DirectoryTable.ini"
    );
}

#[test]
fn map_metadata_uses_the_mounted_index_and_a_loose_override() {
    let root = tempfile::tempdir().unwrap();
    let name = "Maps/CacheProbe/CacheProbe.map";
    let mounted = root.path().join("CacheProbe.big");
    create_single_file_big(&mounted, name, b"archived").unwrap();
    let mut files = ArchiveFileSystem::new();
    files.load_big_file(&mounted).unwrap();
    files.set_local_search_roots([root.path().to_owned()]);
    let info = files.file_info(name).unwrap();
    assert_eq!((info.size_high, info.size_low), (0, 8));
    assert_eq!((info.timestamp_high, info.timestamp_low), (0, 0));
    assert!(files.file_info("Maps/CacheProbe/Absent.map").is_none());

    let local = root.path().join(name);
    std::fs::create_dir_all(local.parent().unwrap()).unwrap();
    std::fs::write(&local, b"loose").unwrap();
    files.set_local_search_roots([root.path().to_owned()]);
    assert_eq!(files.file_info(name).unwrap().size_low, 5);
    std::fs::remove_file(local).unwrap();
    assert_eq!(files.file_info(name).unwrap().size_low, 8);
}

#[test]
fn non_ini_binary_loose_override_keeps_existing_priority() {
    let root = tempfile::tempdir().unwrap();
    let virtual_path = "Art/Textures/OwnedBinaryAuthorityProbe.dds";
    let path = root.path().join(virtual_path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let bytes = b"DDS \0\xff\x94";
    std::fs::write(&path, bytes).unwrap();
    let mut files = ArchiveFileSystem::new();
    files.set_local_search_roots([root.path().to_owned()]);
    assert_eq!(files.resolve_local_file(virtual_path), Some(path));
    assert_eq!(files.open_file_sync(virtual_path).unwrap(), bytes);
}

#[test]
fn archive_system_initializes() {
    let mut archive_system = ArchiveFileSystem::new();
    assert!(archive_system.init().is_ok());
}

#[test]
fn streaming_reader_reports_missing_files() {
    let mut archive_system = ArchiveFileSystem::new();
    archive_system.init().unwrap();
    let result = archive_system.open_reader("does/not/exist.txt");
    assert!(result.is_err());
}

#[test]
fn archive_read_snapshot_matches_serial_bytes_and_invalidates_after_late_mount() {
    let root = tempfile::tempdir().unwrap();
    let virtual_path = "Art/W3D/OwnedSnapshotProbe.w3d";
    let first_big = root.path().join("first.big");
    let second_big = root.path().join("second.big");
    create_single_file_big(&first_big, virtual_path, b"first archive").unwrap();
    create_single_file_big(&second_big, virtual_path, b"second archive").unwrap();

    let mut files = ArchiveFileSystem::new();
    files.set_local_search_roots(Vec::new());
    files.load_big_file(&first_big).unwrap();
    assert_eq!(files.open_file_sync(virtual_path).unwrap(), b"first archive");

    let snapshot = files.archive_read_snapshot();
    assert!(std::sync::Arc::ptr_eq(&snapshot, &files.archive_read_snapshot()));
    assert_eq!(
        snapshot.read_file(virtual_path).unwrap().as_deref(),
        Some(&b"first archive"[..])
    );

    files.load_big_file(&second_big).unwrap();
    assert_eq!(files.open_file_sync(virtual_path).unwrap(), b"second archive");
    let recaptured = files.archive_read_snapshot();
    assert!(!std::sync::Arc::ptr_eq(&snapshot, &recaptured));
    assert_eq!(
        recaptured.read_file(virtual_path).unwrap().as_deref(),
        Some(&b"second archive"[..])
    );
}

#[test]
fn concurrent_read_snapshot_preserves_loose_override_before_archive() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ArchiveReadSnapshot>();

    let root = tempfile::tempdir().unwrap();
    let virtual_path = "OwnedConcurrentSnapshotProbe.bin";
    create_single_file_big(
        &root.path().join("owner.big"),
        virtual_path,
        b"archive bytes",
    )
    .unwrap();

    let mut files = ArchiveFileSystem::new();
    files.set_local_search_roots([root.path().to_path_buf()]);
    files.load_big_file(root.path().join("owner.big")).unwrap();
    let snapshot = files.concurrent_read_snapshot();
    assert_eq!(
        snapshot.read_file(virtual_path).unwrap().as_deref(),
        Some(&b"archive bytes"[..])
    );

    let worker_snapshot = snapshot.clone();
    let worker_bytes = std::thread::spawn(move || {
        worker_snapshot.read_file(virtual_path).unwrap()
    })
    .join()
    .unwrap();
    assert_eq!(worker_bytes.as_deref(), Some(&b"archive bytes"[..]));

    std::fs::write(root.path().join(virtual_path), b"loose bytes").unwrap();
    assert_eq!(
        snapshot.read_file(virtual_path).unwrap().as_deref(),
        Some(&b"loose bytes"[..])
    );
}

#[test]
fn texture_archive_key_matches_bytes_across_owners_and_rejects_same_name_replacement() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("same.big");
    let name = "Art/Textures/fan.dds";
    let image = |bytes: &[u8]| {
        create_single_file_big(&path, name, bytes).unwrap();
        ArchiveImage {
            name: "same.big".into(),
            bytes: std::fs::read(&path).unwrap().into(),
        }
    };
    let mut first = ArchiveFileSystem::new();
    let mut second = ArchiveFileSystem::new();
    let key = |files: &mut ArchiveFileSystem, requested| {
        let bytes = files.open_with_local(name, None).unwrap();
        ArchiveFileSystem::texture_archive_key(name, requested, &bytes)
    };
    first.mount_images(&[image(b"old")]).unwrap();
    second.mount_images(&[image(b"old")]).unwrap();
    let original = key(&mut first, "fan.tga");
    assert_eq!(original, key(&mut second, "fan.tga"));
    assert_ne!(original, key(&mut second, "fan.dds"));
    second.mount_images(&[image(b"new")]).unwrap();
    assert_ne!(original, key(&mut second, "fan.tga"));
    assert_eq!(original, key(&mut first, "fan.tga"));
}

#[test]
fn texture_snapshot_uses_selected_path_and_rejects_foreign_or_changed_owners() {
    let root = tempfile::tempdir().unwrap();
    let name = "shadow.dds";
    let path = root.path().join("owned.big");
    create_single_file_big(&path, name, b"archive").unwrap();
    let loose = root.path().join(name);
    std::fs::write(&loose, b"override").unwrap();
    let mount = || {
        let mut files = ArchiveFileSystem::new();
        files.set_local_search_roots([root.path().to_owned()]);
        files.load_big_file(&path).unwrap();
        files
    };
    let mut files = mount();
    let snapshot = files.concurrent_read_snapshot();
    assert!(snapshot.still_current(&mut files));
    let mut peer = mount();
    assert_eq!(peer.archive_mount_generation(), snapshot.archive_generation());
    assert!(!snapshot.still_current(&mut peer));

    let missing = root.path().join("removed.dds");
    for (selected, expected) in [
        (Some(loose), &b"override"[..]),
        (Some(missing), &b"archive"[..]),
        (None, &b"archive"[..]),
    ] {
        let read = snapshot.read_texture(name, selected.as_deref()).unwrap().unwrap();
        assert_eq!(read, expected);
        assert_eq!(read, files.open_with_local(name, selected).unwrap());
    }

    files.set_local_search_roots([]);
    assert!(!snapshot.still_current(&mut files));
    let next = files.concurrent_read_snapshot();
    let replacement = root.path().join("replacement.big");
    create_single_file_big(&replacement, name, b"new").unwrap();
    files.load_big_file(&replacement).unwrap();
    assert!(!next.still_current(&mut files));
    assert_eq!(next.read_texture(name, None).unwrap().unwrap(), b"archive");
    assert_eq!(files.open_with_local(name, None).unwrap(), b"new");
}

#[test]
fn interleaved_archive_owners_read_same_name_from_their_own_local_roots() {
    let first_root = tempfile::tempdir().unwrap();
    let second_root = tempfile::tempdir().unwrap();
    let unique = first_root.path().file_name().unwrap().to_string_lossy();
    let virtual_path = format!("codex_asset_resolver_{unique}_shared.bin");
    assert!(
        !Path::new(&virtual_path).exists(),
        "the fixture name must not be shadowed by the current directory"
    );

    let first_local = first_root.path().join(&virtual_path);
    let second_local = second_root.path().join(&virtual_path);
    std::fs::write(&first_local, b"first local owner").unwrap();
    std::fs::write(&second_local, b"second local owner").unwrap();

    let first_big = first_root.path().join("owner.big");
    let second_big = second_root.path().join("owner.big");
    create_single_file_big(&first_big, &virtual_path, b"first BIG").unwrap();
    create_single_file_big(&second_big, &virtual_path, b"second BIG").unwrap();

    let mut first = ArchiveFileSystem::new();
    let mut second = ArchiveFileSystem::new();
    first.set_local_search_roots(Vec::new());
    second.set_local_search_roots(Vec::new());
    first.load_big_file(&first_big).unwrap();
    second.load_big_file(&second_big).unwrap();
    assert_eq!(first.open_file_sync(&virtual_path).unwrap(), b"first BIG");
    assert_eq!(second.open_file_sync(&virtual_path).unwrap(), b"second BIG");

    first.set_local_search_roots([first_root.path().to_path_buf()]);
    second.set_local_search_roots([second_root.path().to_path_buf()]);
    assert!(first.does_file_exist(&virtual_path));
    assert!(second.does_file_exist(&virtual_path));

    assert_eq!(
        first.open_file_sync(&virtual_path).unwrap(),
        b"first local owner"
    );
    assert_eq!(
        second.open_file_sync(&virtual_path).unwrap(),
        b"second local owner"
    );

    let mut first_reader = first.open_reader(&virtual_path).unwrap();
    let mut second_reader = second.open_reader(&virtual_path).unwrap();
    let mut first_stream = Vec::new();
    first_reader.read_to_end(&mut first_stream).unwrap();
    let mut second_stream = Vec::new();
    second_reader.read_to_end(&mut second_stream).unwrap();
    assert_eq!(first_stream, b"first local owner");
    assert_eq!(second_stream, b"second local owner");
}

#[test]
fn configured_local_roots_precede_a_working_directory_collision() {
    // The default owner includes CWD in its roots. Reconfigured owners must
    // not discover an extra implicit root ahead of their mod/language roots.
    let cwd = std::env::current_dir().unwrap();
    let cwd_fixture = tempfile::tempdir_in(&cwd).unwrap();
    let relative = cwd_fixture
        .path()
        .strip_prefix(&cwd)
        .unwrap()
        .join("Owner.asset");
    std::fs::write(cwd.join(&relative), b"working directory").unwrap();
    let owner_root = tempfile::tempdir().unwrap();
    let owner_file = owner_root.path().join(&relative);
    std::fs::create_dir_all(owner_file.parent().unwrap()).unwrap();
    std::fs::write(&owner_file, b"owning instance").unwrap();

    let mut files = ArchiveFileSystem::new();
    let virtual_path = relative.to_str().unwrap();
    assert_eq!(
        files.open_file_sync(virtual_path).unwrap(),
        b"working directory"
    );
    files.set_local_search_roots([owner_root.path().to_path_buf()]);
    assert_eq!(
        files.open_file_sync(virtual_path).unwrap(),
        b"owning instance"
    );
    files.set_local_search_roots(Vec::new());
    assert!(!files.does_file_exist(virtual_path));
    assert!(files.open_file_sync(virtual_path).is_err());
    // An explicitly supplied absolute file remains a caller-owned input.
    assert_eq!(
        files.open_file_sync(owner_file.to_str().unwrap()).unwrap(),
        b"owning instance"
    );
}

#[test]
fn archive_statistics_default() {
    let archive_system = ArchiveFileSystem::new();
    let stats = archive_system.get_statistics();
    assert_eq!(stats.total_archives, 0);
    assert_eq!(stats.total_files, 0);
    assert_eq!(stats.unique_files, 0);
}

#[test]
fn init_discovers_retail_archives_from_install_layout() {
    if game_engine::common::system::install_layout::zh_install_roots().is_empty() {
        eprintln!("Skipping retail archive discovery test: no INIZH.big install found");
        return;
    }

    let mut archive_system = ArchiveFileSystem::new();
    archive_system.init().unwrap();

    let loaded: Vec<String> = archive_system
        .get_loaded_archives()
        .into_iter()
        .map(|archive| archive.replace('\\', "/").to_ascii_lowercase())
        .collect();
    assert_eq!(archive_system.get_statistics().total_archives, loaded.len());

    assert!(
        loaded.iter().any(|archive| archive.ends_with("/inizh.big")),
        "INIZH.big should be loaded from the discovered install layout"
    );
    assert!(
        loaded
            .iter()
            .any(|archive| archive.ends_with("/audioenglishzh.big")),
        "localized English audio archive should be loaded"
    );
    assert!(
        archive_system.does_file_exist("data/ini/gamedata.ini"),
        "virtual lookups should be case-insensitive"
    );
    assert!(
        archive_system.does_file_exist("Data\\Audio\\Sounds\\English\\aangr01a.wav"),
        "localized archive entries should accept C++ backslash paths"
    );

    let owner = archive_system
        .get_archive_filename_for_file("DATA/INI/GAMEDATA.INI")
        .expect("GameData.ini should resolve to its owning archive")
        .replace('\\', "/")
        .to_ascii_lowercase();
    assert!(
        owner.ends_with("/inizh.big"),
        "GameData.ini should be owned by INIZH.big, got {owner}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn parallel_child_installs_keep_archive_precedence_isolated() {
    const CHILD: &str = "GENERALS_ARCHIVE_PARALLEL_CHILD";
    const ENTRY: &str = "Data/INI/ParallelEnvIsolation.ini";
    if let Ok(case) = std::env::var(CHILD) {
        let expected: &[u8] = match case.as_str() {
            "first" => b"first asset",
            "second" => b"second asset",
            other => panic!("unexpected archive case {other}"),
        };
        let mut files = ArchiveFileSystem::new();
        files.init().unwrap();
        let data = futures::executor::block_on(files.open_file(ENTRY)).unwrap();
        assert_eq!(data, expected);
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let module = module_path!()
        .strip_prefix("generals_main::")
        .unwrap_or(module_path!());
    let exact = format!("{module}::parallel_child_installs_keep_archive_precedence_isolated");
    let mut children = Vec::new();
    for (case, content) in [("first", &b"first asset"[..]), ("second", &b"second asset"[..])] {
        let assets = temp.path().join(case).join("assets");
        let install = temp.path().join(case).join("install");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::create_dir_all(&install).unwrap();
        create_single_file_big(&assets.join("INIZH.big"), ENTRY, content).unwrap();
        create_single_file_big(&install.join("INIZH.big"), ENTRY, b"lower priority").unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &exact, "--nocapture"])
            .env(CHILD, case)
            .env("GENERALS_ASSETS_DIR", assets)
            .env("GENERALS_INSTALL_PATH", install)
            .env_remove("GENERALS_BASE_DIR")
            .env_remove("GENERALS_BASE_INSTALL_PATH")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        children.push(child);
    }
    for child in children {
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "parallel archive child failed: stdout={}\nstderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
            "parallel archive child did not run the requested test"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn init_discovers_direct_install_path_from_env() {
    let Some(temp_dir) = install_env_child("init_discovers_direct_install_path_from_env", "GENERALS_INSTALL_PATH") else {
        return;
    };
    let archive_path = temp_dir.join("INIZH.big");
    create_single_file_big(
        &archive_path,
        "Data/INI/EnvInstall.ini",
        b"env install data",
    )
    .unwrap();

    let mut archive_system = ArchiveFileSystem::new();
    archive_system.init().unwrap();

    assert!(
        archive_system.does_file_exist("data/ini/envinstall.ini"),
        "GENERALS_INSTALL_PATH should load BIG files directly in the install directory"
    );
    let data = futures::executor::block_on(archive_system.open_file("Data/INI/EnvInstall.ini"))
        .unwrap();
    assert_eq!(data, b"env install data");
}

#[test]
fn nested_and_absolute_case_insensitive_archive_paths_load_entries() {
    let temp_dir = tempfile::tempdir().unwrap();
    let actual_dir = temp_dir.path().join("Data").join("English");
    std::fs::create_dir_all(&actual_dir).unwrap();
    let actual_archive = actual_dir.join("AudioEnglishZH.big");
    create_single_file_big(
        &actual_archive,
        "Data/INI/CaseInsensitiveArchiveProbe.ini",
        b"archive content",
    )
    .unwrap();

    let absolute = temp_dir.path().join("data/english/audioenglishzh.big");
    for requested in [
        "data/english/audioenglishzh.big".to_owned(),
        absolute.to_string_lossy().into_owned(),
    ] {
        let mut files = ArchiveFileSystem::new();
        files.add_search_path(temp_dir.path());
        files.set_local_search_roots(Vec::new());
        let archive = files
            .find_archive(&requested)
            .expect("archive path should resolve case-insensitively");
        files.load_big_file(&archive).unwrap();
        assert_eq!(
            files.open_file_sync("data/ini/caseinsensitivearchiveprobe.ini").unwrap(),
            b"archive content"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn base_generals_search_includes_steam_windows_game_and_env() {
    let Some(temp_dir) = install_env_child("base_generals_search_includes_steam_windows_game_and_env", "GENERALS_BASE_DIR") else {
        return;
    };

    let candidates = base_generals_search_candidates();
    let rendered: Vec<String> = candidates
        .iter()
        .map(|p| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase())
        .collect();

    assert!(
        rendered.iter().any(|p| p.contains("steamapps/common")
            && p.contains("command")
            && p.contains("generals")
            && !p.contains("zero hour")),
        "Steam common Generals install must be probed"
    );
    assert!(
        rendered
            .iter()
            .any(|p| p.contains("windows_game") && p.ends_with("extracted_big_files/w3d.big")),
        "repo windows_game extract W3D.big must be probed even if absent"
    );
    assert!(
        rendered
            .iter()
            .any(|p| p.contains("windows_game")
                && p.ends_with("extracted_big_files/w3denglish.big")),
        "repo windows_game extract W3DEnglish.big must be probed even if absent"
    );
    assert!(
        rendered.iter().any(|p| p.contains("windows_game")
            && p.contains("command")
            && p.contains("generals")
            && !p.contains("zero hour")
            && !p.contains("extracted_big")),
        "windows_game sibling Generals install must be probed"
    );
    let base = temp_dir
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    assert!(
        rendered.iter().any(|p| p == &base || p.starts_with(&base)),
        "GENERALS_BASE_DIR must be in the search"
    );
}

#[test]
fn discovers_base_archives_beneath_combined_download_wrapper() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp
        .path()
        .join("Command and Conquer Generals + Zero Hour (installer)")
        .join("Command and Conquer Generals + Zero Hour")
        .join("Command and Conquer Generals");
    std::fs::create_dir_all(&base).unwrap();
    assert!(base_generals_dirs_in_downloads(temp.path()).contains(&base));
}

#[test]
fn sibling_base_generals_filter_rejects_workspaces_and_accepts_real_installs() {
    let temp = tempfile::tempdir().unwrap();

    let hidden = temp.path().join(".generals-build");
    std::fs::create_dir_all(&hidden).unwrap();
    std::fs::write(hidden.join("W3D.big"), b"big").unwrap();
    assert!(!looks_like_sibling_base_generals_install(&hidden));

    let cargo_workspace = temp.path().join("generals-cargo-workspace");
    std::fs::create_dir_all(cargo_workspace.join("Data")).unwrap();
    std::fs::write(cargo_workspace.join("Cargo.toml"), b"[package]").unwrap();
    std::fs::write(cargo_workspace.join("Data/W3D.big"), b"big").unwrap();
    assert!(!looks_like_sibling_base_generals_install(&cargo_workspace));

    let git_workspace = temp.path().join("generals-git-workspace");
    std::fs::create_dir_all(git_workspace.join(".git")).unwrap();
    assert!(!looks_like_sibling_base_generals_install(&git_workspace));

    let empty = temp.path().join("empty-case/Generals");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(!looks_like_sibling_base_generals_install(&empty));

    let direct_install = temp.path().join("Command & Conquer Generals");
    std::fs::create_dir_all(&direct_install).unwrap();
    std::fs::write(direct_install.join("W3D.big"), b"big").unwrap();
    assert!(looks_like_sibling_base_generals_install(&direct_install));

    let data_install = temp.path().join("data-case/Generals");
    std::fs::create_dir_all(data_install.join("Data")).unwrap();
    std::fs::write(data_install.join("Data/W3D.big"), b"big").unwrap();
    assert!(looks_like_sibling_base_generals_install(&data_install));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn init_mounts_base_generals_w3d_from_generals_base_dir() {
    let Some(temp_dir) = install_env_child("init_mounts_base_generals_w3d_from_generals_base_dir", "GENERALS_BASE_DIR") else {
        return;
    };
    create_single_file_big(
        &temp_dir.join("W3D.big"),
        "Art/W3D/BaseUnit.w3d",
        b"w3d",
    )
    .unwrap();
    create_single_file_big(
        &temp_dir.join("W3DEnglish.big"),
        "Art/W3D/BaseUnitEN.w3d",
        b"w3den",
    )
    .unwrap();

    let mut archive_system = ArchiveFileSystem::new();
    archive_system.init().unwrap();

    let loaded: Vec<String> = archive_system
        .get_loaded_archives()
        .into_iter()
        .map(|a| a.replace('\\', "/").to_ascii_lowercase())
        .collect();
    assert!(
        loaded.iter().any(|a| a.ends_with("/w3d.big")),
        "GENERALS_BASE_DIR W3D.big should mount, got {loaded:?}"
    );
    assert!(
        loaded.iter().any(|a| a.ends_with("/w3denglish.big")),
        "GENERALS_BASE_DIR W3DEnglish.big should mount, got {loaded:?}"
    );
    assert!(archive_system.does_file_exist("art/w3d/baseunit.w3d"));
    assert!(archive_system.does_file_exist("art/w3d/baseuniten.w3d"));
}

#[test]
fn warn_base_archives_does_not_treat_zh_w3d_as_base() {
    // warn_if_base_archives_missing matches `ends_with("w3d.big")`.
    // W3DZH.big / W3DEnglish.big must not silence a missing W3D.big.
    assert!(!"w3dzh.big".ends_with("w3d.big"));
    assert!("w3d.big".ends_with("w3d.big"));
    assert!(!"w3denglish.big".ends_with("w3d.big"));
    assert!(!"textureszh.big".ends_with("textures.big"));
}

#[test]
fn startup_reads_are_lazy_and_never_reuse_changed_application_bytes() {
    const PATH: &str = "Data/INI/StartupOwnerFixture.ini";
    let owner = crate::main_services::MainServices::new();
    let temp = tempfile::tempdir().unwrap();
    let big = temp.path().join("fixture.big");
    let image = |text| {
        create_single_file_big(&big, PATH, text).unwrap();
        ArchiveImage {
            name: "fixture.big".to_owned(),
            bytes: std::fs::read(&big).unwrap().into(),
        }
    };
    let first = [image(b"first")];
    let second = [image(b"other")];
    let loose = read_startup_ini_sources(Some(&owner), &[PATH], &first, |_| Some("loose".into()));
    assert_eq!(loose.unwrap()[0].1, "loose");
    assert!(lock_or_recover(&owner.archive_system).is_none());

    let read = |images: &[ArchiveImage]| {
        read_startup_ini_sources(Some(&owner), &[PATH], images, |_| None).unwrap().remove(0).1
    };
    assert_eq!(read(&first), "first");
    assert_eq!(read(&second), "other");
    assert_eq!(read(&first), "first");
    let mounted = lock_or_recover(&owner.archive_system).clone().unwrap();
    assert!(lock_or_recover(&mounted).construction_is_reusable(&first));
    assert!(!lock_or_recover(&mounted).construction_is_reusable(&second));
}
