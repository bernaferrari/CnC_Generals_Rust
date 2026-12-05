use game_engine::common::ini::ini::{INI, INILoadType};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_animation::{
    ensure_anim2d_collection, initialize_anim2d_collection,
};
use game_engine::common::ini::ini_game_data::ensure_global_data;
use game_engine::common::ini::ini_mapped_image::{
    ICoord2D, Image, ensure_mapped_image_collection, init_global_mapped_image_collection,
    parse_image_coords,
};
use game_engine::common::system::big_file_system::BigArchiveBackend;
use game_engine::common::system::file::FileAccess;
use game_engine::common::system::file_system::get_file_system;
use game_engine::common::system::local_file_system::LocalFileSystem;
use game_engine::common::system::subsystem_interface::SubsystemInterface;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static MAPPED_IMAGE_TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn parse_image_coords_accepts_space_separated_subtokens() {
    let mut image = Image::new();
    image.set_texture_width(128);
    image.set_texture_height(64);

    let mut ini = INI::new();
    parse_image_coords(
        &mut ini,
        &mut image,
        &["Left", "16", "Top", "8", "Right", "80", "Bottom", "40"],
    )
    .expect("coords parse should accept spaced subtoken form");

    assert_eq!(image.get_image_size(), ICoord2D::new(64, 32));
    let uv = image.get_uv();
    assert!((uv.left - (16.0 / 128.0)).abs() < 1e-6);
    assert!((uv.top - (8.0 / 64.0)).abs() < 1e-6);
    assert!((uv.right - (80.0 / 128.0)).abs() < 1e-6);
    assert!((uv.bottom - (40.0 / 64.0)).abs() < 1e-6);
}

#[test]
fn parse_mapped_image_definition_overwrites_in_place_with_raw_texture_present() {
    let _lock = MAPPED_IMAGE_TEST_LOCK.lock().unwrap();
    init_global_mapped_image_collection();
    let collection_handle = ensure_mapped_image_collection();
    {
        let mut collection = collection_handle.write();
        collection.clear();
        let mut existing = Image::new();
        existing.set_name("RawTextureImage".to_string());
        existing.set_filename("old_texture.tga".to_string());
        existing.set_texture_width(64);
        existing.set_texture_height(64);
        existing.set_raw_texture_data(vec![1, 2, 3, 4]);
        collection.add_image(existing);
    }

    let mut ini = INI::new();
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let ini_path = std::env::temp_dir().join(format!("mapped_image_parity_{unique}.ini"));
    let ini_text = "\
MappedImage RawTextureImage
  Texture = new_texture.tga
  TextureWidth = 256
  TextureHeight = 128
  Coords = Left 0 Top 0 Right 64 Bottom 32
End
";
    std::fs::write(&ini_path, ini_text).expect("write mapped image ini");
    let load_result = ini.load(&ini_path, INILoadType::Overwrite);
    let _ = std::fs::remove_file(&ini_path);
    assert!(load_result.is_ok(), "mapped image parse should succeed");

    let collection = collection_handle.read();
    let parsed = collection
        .find_image_by_name("RawTextureImage")
        .expect("parsed image should exist");
    assert_eq!(parsed.get_filename(), "new_texture.tga");
    assert_eq!(parsed.get_texture_size(), ICoord2D::new(256, 128));
    assert_eq!(parsed.get_image_size(), ICoord2D::new(64, 32));
    assert!(
        parsed.get_raw_texture_data().is_some(),
        "raw texture payload should remain present after in-place parse"
    );
}

#[test]
fn init_restores_first_load_and_scan_animation_side_effects() {
    // C++ GameClient.cpp allocates the mapped-image collection, loads it once,
    // and then initializes Anim2D. The Rust startup bootstrap may call the
    // subsystem init shims again after that load; those init calls must not
    // throw away the one-shot admission or force another scan of the loose
    // MappedImages tree. Removing the fixture before re-init is deliberate:
    // a rescan cannot rediscover either definition, while the required cached
    // restore can.
    let _lock = MAPPED_IMAGE_TEST_LOCK.lock().unwrap();

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!(
        "mapped-image-cache-{}-{unique}",
        std::process::id()
    ));
    let mapped_dir = root.join("INI").join("MappedImages");
    std::fs::create_dir_all(&mapped_dir).unwrap();
    std::fs::write(
        mapped_dir.join("CacheFixture.ini"),
        "MappedImage CacheScanFrame000\n\
           Texture = cache-scan.tga\n\
           TextureWidth = 512\n\
           TextureHeight = 512\n\
           Coords = Left:0 Top:0 Right:32 Bottom:32\n\
         End\n\
         Animation CacheScanAnimation\n\
           NumberImages = 1\n\
           Image = CacheScanFrame000\n\
           AnimationMode = LOOP\n\
           AnimationDelay = 1\n\
         End\n",
    )
    .unwrap();

    initialize_anim2d_collection();
    init_global_mapped_image_collection();
    ensure_global_data()
        .write()
        .set_path_user_data(root.to_string_lossy().into_owned());

    game_engine::common::ini::ini_mapped_image::ImageCollection::load_global(512);

    let image_before = {
        let collection = ensure_mapped_image_collection();
        let collection = collection.read();
        collection
            .find_image_by_name("CacheScanFrame000")
            .cloned()
            .expect("fixture image must be admitted by the initial load")
    };
    {
        let animations = ensure_anim2d_collection();
        let animations = animations.read();
        let template = animations
            .find_template(&AsciiString::from("CacheScanAnimation"))
            .expect("Animation block in the scanned INI must keep its parse-time admission");
        assert_eq!(
            template.read().get_frame_name(0),
            Some("CacheScanFrame000")
        );
    }

    std::fs::remove_dir_all(&root).unwrap();

    // Same order as initialize_ini_systems: animation init first, mapped-image
    // init second. Re-init must restore the immutable first-load admission,
    // not clear it and not rediscover it from the now-deleted loose tree.
    initialize_anim2d_collection();
    init_global_mapped_image_collection();

    let image_after = {
        let collection = ensure_mapped_image_collection();
        let collection = collection.read();
        collection
            .find_image_by_name("CacheScanFrame000")
            .cloned()
            .expect("re-init must restore the cached image instead of rescanning")
    };
    assert_eq!(image_after.get_filename(), image_before.get_filename());
    assert_eq!(image_after.get_image_size(), image_before.get_image_size());
    assert_eq!(image_after.get_texture_size(), image_before.get_texture_size());

    let animations = ensure_anim2d_collection();
    let animations = animations.read();
    let template = animations
        .find_template(&AsciiString::from("CacheScanAnimation"))
        .expect("re-init must preserve the scan-time Animation admission");
    assert_eq!(
        template.read().get_frame_name(0),
        Some("CacheScanFrame000")
    );
}

#[test]
fn common_mapped_image_load_finds_shell_menu_images_from_repo_assets() {
    let _lock = MAPPED_IMAGE_TEST_LOCK.lock().unwrap();
    init_global_mapped_image_collection();
    game_engine::common::ini::ini_mapped_image::ImageCollection::load_global(512);

    let collection_handle = ensure_mapped_image_collection();
    let collection = collection_handle.read();
    let total = collection.len();
    let backdrop = collection.find_image_by_name("MainMenuBackdrop");
    let ruler = collection.find_image_by_name("MainMenuRuler");
    let logo = collection.find_image_by_name("GeneralsLogo");
    let pulse = collection.find_image_by_name("MainMenuPulse");

    assert!(
        backdrop.is_some(),
        "MainMenuBackdrop missing from common mapped image load; total={total}"
    );
    assert!(
        ruler.is_some(),
        "MainMenuRuler missing from common mapped image load; total={total}"
    );
    assert!(
        logo.is_some(),
        "GeneralsLogo missing from common mapped image load; total={total}"
    );
    assert!(
        pulse.is_some(),
        "MainMenuPulse missing from common mapped image load; total={total}"
    );

    let backdrop = backdrop.unwrap();
    let filename = backdrop.get_filename().to_ascii_lowercase();
    assert!(
        filename.contains("mainmenubackdrop"),
        "unexpected MainMenuBackdrop filename: {}",
        backdrop.get_filename()
    );

    let roots: Vec<PathBuf> = std::env::current_dir()
        .ok()
        .into_iter()
        .flat_map(|cwd| cwd.ancestors().map(PathBuf::from).collect::<Vec<_>>())
        .collect();
    assert!(
        !roots.is_empty(),
        "repo-root ancestor discovery unexpectedly empty"
    );
}

#[test]
fn load_global_finishes_quickly_and_imports_images() {
    // C++ ImageCollection::load (Image.cpp:208-232) loads TextureSize_N then
    // HandCreated once from the live INI root. Discovery must not walk every
    // cwd/exe ancestor × extracted_asset_roots() or boot hangs.
    let _lock = MAPPED_IMAGE_TEST_LOCK.lock().unwrap();
    init_global_mapped_image_collection();

    let started = std::time::Instant::now();
    game_engine::common::ini::ini_mapped_image::ImageCollection::load_global(512);
    let elapsed = started.elapsed();
    assert!(
        elapsed.as_secs() < 10,
        "ImageCollection::load_global hung or was too slow: {elapsed:?}"
    );

    let collection = ensure_mapped_image_collection();
    let collection = collection.read();
    assert!(
        collection.len() > 0,
        "load_global finished in {elapsed:?} but imported no images"
    );
    assert!(
        collection.find_image_by_name("MainMenuBackdrop").is_some()
            || collection.find_image_by_name("MainMenuPulse").is_some()
            || collection.enum_image(0).is_some(),
        "expected at least one imported mapped image after load_global"
    );
}

#[test]
fn shell_menu_mapped_images_report_raw_texture_state() {
    let _lock = MAPPED_IMAGE_TEST_LOCK.lock().unwrap();
    init_global_mapped_image_collection();
    game_engine::common::ini::ini_mapped_image::ImageCollection::load_global(512);

    let collection_handle = ensure_mapped_image_collection();
    let collection = collection_handle.read();

    for name in [
        "MainMenuBackdrop",
        "MainMenuPulse",
        "GeneralsLogo",
        "MainMenuRuler",
    ] {
        let image = collection
            .find_image_by_name(name)
            .unwrap_or_else(|| panic!("expected mapped image '{name}'"));
        eprintln!(
            "SHELL_MAPPED_IMAGE {name} file={} raw={} status=0x{:08x} size={}x{} tex={}x{}",
            image.get_filename(),
            image.get_raw_texture_data().is_some(),
            image.get_status(),
            image.get_image_size().x,
            image.get_image_size().y,
            image.get_texture_size().x,
            image.get_texture_size().y,
        );
    }
}

fn configure_repo_asset_filesystem() {
    let fs = get_file_system();
    let mut guard = fs.lock().expect("FileSystem mutex poisoned");
    let _ = guard.reset();

    let cwd = std::env::current_dir().expect("cwd");
    let mut search_paths = vec![
        cwd.join("windows_game"),
        cwd.join("windows_game/Command & Conquer Generals Zero Hour"),
        cwd.join("windows_game/extracted_big_files"),
        cwd.join("windows_game/extracted_big_files/TexturesZH"),
        cwd.join("windows_game/extracted_big_files/EnglishZH"),
        cwd.join("windows_game/extracted_big_files_v2"),
        cwd.join("windows_game/extracted_big_files_v2/TexturesZH"),
        cwd.join("windows_game/extracted_big_files_v2/EnglishZH"),
    ];
    for ancestor in cwd.ancestors() {
        search_paths.push(ancestor.join("windows_game"));
        search_paths.push(ancestor.join("windows_game/Command & Conquer Generals Zero Hour"));
        search_paths.push(ancestor.join("windows_game/extracted_big_files"));
        search_paths.push(ancestor.join("windows_game/extracted_big_files/TexturesZH"));
        search_paths.push(ancestor.join("windows_game/extracted_big_files/EnglishZH"));
        search_paths.push(ancestor.join("windows_game/extracted_big_files_v2"));
        search_paths.push(ancestor.join("windows_game/extracted_big_files_v2/TexturesZH"));
        search_paths.push(ancestor.join("windows_game/extracted_big_files_v2/EnglishZH"));
    }

    {
        let backend: &mut LocalFileSystem = guard.ensure_backend(LocalFileSystem::new);
        for path in &search_paths {
            backend.add_search_path(path);
        }
    }
    {
        let backend: &mut BigArchiveBackend = guard.ensure_backend(BigArchiveBackend::new);
        for path in &search_paths {
            backend.add_search_path(path);
        }
    }

    guard.clear_cache();
    let _ = guard.init();
}

#[test]
fn mounted_filesystem_opens_available_shell_menu_art_from_repo_assets() {
    let _lock = MAPPED_IMAGE_TEST_LOCK.lock().unwrap();
    configure_repo_asset_filesystem();

    let fs = get_file_system();
    let mut guard = fs.lock().expect("FileSystem mutex poisoned");

    let candidates = [
        "MainMenuBackdropuserinterface.tga",
        "Art/Textures/MainMenuBackdropuserinterface.tga",
        "SCShellUserInterface512_001.tga",
        "Data/English/Art/Textures/SCShellUserInterface512_001.tga",
        "GeneralsLogouserinterface.tga",
        "Art/Textures/GeneralsLogouserinterface.tga",
        "SCSmShellUserInterface512_001.tga",
        "Data/English/Art/Textures/SCSmShellUserInterface512_001.tga",
        "MainMenuRuleruserinterface.tga",
        "Art/Textures/MainMenuRuleruserinterface.tga",
    ];

    let mut resolved = Vec::new();
    for candidate in candidates {
        if let Some(mut file) = guard.open_file(candidate, FileAccess::READ) {
            let bytes = file
                .read_entire_and_close()
                .expect("shell art bytes should be readable");
            assert!(
                !bytes.is_empty(),
                "shell art '{}' opened but returned no payload",
                candidate
            );
            resolved.push(candidate);
        }
    }

    assert!(
        resolved
            .iter()
            .any(|path| path.contains("SCSmShellUserInterface512_001")),
        "failed to open shell atlas art via mounted filesystem; resolved={resolved:?}"
    );
    assert!(
        resolved
            .iter()
            .any(|path| path.contains("SCShellUserInterface512_001")),
        "failed to open MainMenuPulse shell atlas art via mounted filesystem; resolved={resolved:?}"
    );
    assert!(
        resolved
            .iter()
            .any(|path| path.contains("SCSmShellUserInterface512_001")),
        "failed to open GeneralsLogo atlas art via mounted filesystem; resolved={resolved:?}"
    );
    assert!(
        resolved.iter().any(|path| path.contains("MainMenuRuler")),
        "failed to open MainMenuRuler shell art via mounted filesystem; resolved={resolved:?}"
    );
}

#[test]
fn mounted_archive_index_reports_shell_menu_art_candidates() {
    let _lock = MAPPED_IMAGE_TEST_LOCK.lock().unwrap();
    configure_repo_asset_filesystem();

    let fs = get_file_system();
    let mut guard = fs.lock().expect("FileSystem mutex poisoned");
    let backend: &mut BigArchiveBackend = guard
        .get_backend_mut::<BigArchiveBackend>()
        .expect("BIG backend should exist");

    let virtual_paths = backend.virtual_paths();
    let shell_candidates: Vec<_> = virtual_paths
        .into_iter()
        .filter(|path| {
            let lower = path.to_ascii_lowercase();
            lower.contains("mainmenu")
                || lower.contains("generalslogo")
                || lower.contains("scsmshell")
                || lower.contains("scshell")
        })
        .collect();

    eprintln!("SHELL_ARCHIVE_CANDIDATES {}", shell_candidates.len());
    for path in &shell_candidates {
        eprintln!("SHELL_ARCHIVE_PATH {path}");
    }

    assert!(
        shell_candidates.iter().any(|path| path
            .to_ascii_lowercase()
            .contains("scsmshelluserinterface512_001")),
        "expected shell archive atlas path to exist; candidates={shell_candidates:?}"
    );
    assert!(
        shell_candidates.iter().any(|path| path
            .to_ascii_lowercase()
            .contains("scshelluserinterface512_001")),
        "expected shell pulse atlas path to exist; candidates={shell_candidates:?}"
    );
}
