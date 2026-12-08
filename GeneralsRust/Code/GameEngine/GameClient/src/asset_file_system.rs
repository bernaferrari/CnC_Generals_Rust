//! Virtual asset reads through the application's local and BIG archive backends.

use game_engine::common::system::file_system::get_file_system;

/// Read the selected virtual file, including loose overrides over mounted archives.
pub(crate) fn read_game_fs_bytes(virtual_path: &str) -> Option<Vec<u8>> {
    ensure_game_fs_backends();
    let file_system = get_file_system();
    // Select a concurrent snapshot only when the backend that would win the
    // serial `open_file` walk serves this path from a BIG archive. That probe
    // includes LocalFileSystem's nested loose-file-then-application-archive
    // decision, so loose overrides keep the exact serial path below. Archive
    // reads then extract through generation-validated positional IO outside
    // the filesystem lock instead of serializing extraction inside `open_file`.
    let archive_snapshot = {
        let mut fs = file_system.lock().ok()?;
        fs.archive_read_snapshot_for_file(virtual_path)
    };
    if let Some(snapshot) = archive_snapshot {
        if let Ok(Some(bytes)) = snapshot.read_file(virtual_path) {
            return Some(bytes);
        }
        // A snapshot miss or read error falls through to the exact serial
        // path, whose error behavior is the observable contract.
    }
    let mut file = {
        let mut fs = file_system.lock().ok()?;
        fs.open_file(
            virtual_path,
            game_engine::common::system::file::FileAccess::READ
                .combine(game_engine::common::system::file::FileAccess::BINARY),
        )?
    };
    // The opened reader owns an independent file handle/image cursor (BIG
    // entries clone the underlying handle at open time), so the read does not
    // need the backend lock. Holding it across the copy serialized every
    // parallel texture hydration behind one mutex.
    file.read_entire_and_close().ok()
}

/// Ensure the engine file system carries the local + BIG backends with the
/// standard runtime search roots before the first virtual asset read.
pub(crate) fn add_game_fs_search_roots(roots: &[std::path::PathBuf], reload_archives: bool) {
    use game_engine::common::system::big_file_system::BigArchiveBackend;
    use game_engine::common::system::file_system::FileSystemBackend;
    use game_engine::common::system::local_file_system::LocalFileSystem;
    use game_engine::common::system::subsystem_interface::SubsystemInterface as CommonSubsystemInterface;

    let file_system = get_file_system();
    let Ok(mut guard) = file_system.lock() else {
        return;
    };

    {
        let local_backend: &mut LocalFileSystem = guard.ensure_backend(LocalFileSystem::new);
        for path in roots {
            local_backend.add_search_path(path);
        }
    }
    {
        let big_backend: &mut BigArchiveBackend = guard.ensure_backend(BigArchiveBackend::new);
        for path in roots {
            big_backend.add_search_path(path);
        }
        if reload_archives {
            // Close and re-scan so archives in newly added roots are picked
            // up even after the backend already initialized once.
            big_backend.reset();
        }
    }

    guard.clear_cache();
    let _ = CommonSubsystemInterface::init(&mut *guard);
    drop(guard);
    // Mounted roots changed: any texture path probed against the previous
    // mount set may now resolve differently. The terrain resolution cache is
    // application-scoped like the file system itself, so the invalidation
    // lands on the same owner.
    crate::terrain::textures::invalidate_texture_resolution_caches();
}

fn ensure_game_fs_backends() {
    enum GameFsRoots {}
    game_engine::common::common_services::once_per_application::<GameFsRoots>(|| {
        let mut roots = vec![std::path::PathBuf::from(".")];
        if let Ok(cwd) = std::env::current_dir() {
            roots.push(cwd.clone());
            // Worktree retail + extracted BIG siblings (INIZH.big lives under Data/).
            roots.push(cwd.join("windows_game/Command & Conquer Generals Zero Hour"));
            roots.push(cwd.join("windows_game/Command & Conquer Generals Zero Hour/Data"));
            roots.push(cwd.join("../windows_game/Command & Conquer Generals Zero Hour"));
            roots.push(cwd.join("../windows_game/Command & Conquer Generals Zero Hour/Data"));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                roots.push(parent.to_path_buf());
            }
        }
        // A linked git worktree never contains the primary checkout's
        // windows_game assets; probe the primary checkout root as well.
        if let Some(main_root) =
            game_engine::common::system::install_layout::worktree_main_checkout_root(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")),
            )
        {
            roots.push(main_root.join("windows_game/Command & Conquer Generals Zero Hour"));
            roots.push(main_root.join("windows_game/Command & Conquer Generals Zero Hour/Data"));
        }
        if let Ok(assets) = std::env::var("GENERALS_ASSETS_DIR") {
            let assets = std::path::PathBuf::from(assets);
            roots.push(assets.clone());
            roots.push(assets.join("Data"));
            // Sibling extracted tree next to the retail install.
            if let Some(parent) = assets.parent() {
                roots.push(parent.join("extracted_big_files_v2"));
            }
        }
        add_game_fs_search_roots(&roots, true);
    });
}
