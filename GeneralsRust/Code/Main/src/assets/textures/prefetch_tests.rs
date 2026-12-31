//! Native texture loading, without an adapter or a window. TextureLoader.cpp:
//! 636–714 coalesces background requests and allows foreground completion.
#![cfg(not(target_arch = "wasm32"))]

use super::{ArchiveFileSystem, RawTexture, TextureFormat, TextureManager};
use crate::assets::archive::TextureDirectories;
use crate::assets::ww3d_asset_manager::SharedRetailContent;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const NAME: &str = "FrameProbe.tga";

fn tga(red: u8) -> [u8; 21] {
    [
        0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 24, 0x20, 0, 0, red,
    ]
}

fn archive_at(root: &Path) -> ArchiveFileSystem {
    let mut archive = ArchiveFileSystem::new();
    archive.set_local_search_roots([root.to_owned()]);
    archive
}

/// Poll only through the frame API. Worker completion cannot publish a
/// negative lookup while the receiving frame still sees an unresolved item.
fn harvest(manager: &mut TextureManager, archive: &mut ArchiveFileSystem, name: &str) {
    let mut dirs = TextureDirectories::default();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !manager.try_prime_frame_texture(archive, name, &mut dirs) {
        assert!(!manager.is_known_missing_texture(name));
        assert!(manager.get_raw_texture(name).is_none());
        assert!(
            Instant::now() < deadline,
            "texture never became ready: {name}"
        );
        std::thread::yield_now();
    }
}

fn loaded(manager: &TextureManager, name: &str, red: u8) -> Arc<RawTexture> {
    assert!(!manager.is_known_missing_texture(name));
    let raw = manager
        .get_raw_texture_shared(name)
        .expect("decoded texture");
    assert_eq!((raw.width, raw.height), (1, 1));
    assert!(matches!(raw.format, TextureFormat::TGA));
    assert_eq!(raw.data, [red, 0, 0, 255]);
    raw
}

#[test]
fn malformed_candidate_falls_through_and_duplicate_names_share_one_read() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("FrameProbe.dds"), b"broken DDS").unwrap();
    std::fs::write(root.path().join(NAME), tga(41)).unwrap();
    let mut archive = archive_at(root.path());
    let mut manager = TextureManager::new();
    let name = "FrameProbe.dds";
    manager.prefetch_frame_textures(&mut archive, [name, " FRAMEPROBE.DDS ", name].into_iter());
    assert_eq!(manager.prefetch.len(), 1);
    assert!(manager.get_raw_texture(name).is_none());
    assert!(!manager.is_known_missing_texture(name));
    harvest(&mut manager, &mut archive, name);
    let frame = loaded(&manager, "frameprobe.dds", 41);
    assert!(manager.prefetch.is_empty());

    let mut serial = TextureManager::new();
    serial.prime_raw_texture_sync(&mut archive, name).unwrap();
    let expected = loaded(&serial, name, 41);
    assert_eq!(frame.name, expected.name);
    assert_eq!(frame.has_alpha, expected.has_alpha);
    assert_eq!(frame.data, expected.data);
    assert_eq!(manager.missing_texture_total, 0);
    manager.prefetch_frame_textures(&mut archive, [name].into_iter());
    assert!(manager.prefetch.is_empty());
    assert_eq!(manager.get_cache_stats(), (1, 0));
    manager.clear_cache();
    assert_eq!(manager.get_cache_stats(), (0, 0));
    assert!(manager.get_raw_texture(name).is_none());
    assert_eq!(frame.data, expected.data);
}

#[test]
fn failed_read_becomes_one_diagnostic_only_when_harvested() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(NAME), b"broken TGA").unwrap();
    let mut archive = archive_at(root.path());
    let mut manager = TextureManager::new();
    manager.prefetch_frame_textures(&mut archive, [NAME, NAME].into_iter());
    assert_eq!(manager.prefetch.len(), 1);
    assert_eq!(manager.missing_texture_total, 0);
    assert!(!manager.is_known_missing_texture(NAME));
    harvest(&mut manager, &mut archive, NAME);
    assert!(manager.is_known_missing_texture(NAME));
    assert!(manager.get_raw_texture(NAME).is_none());
    harvest(&mut manager, &mut archive, "FRAMEPROBE.TGA");
    assert_eq!(manager.missing_texture_total, 1);
    assert!(manager.prefetch.is_empty());
}

#[test]
fn two_owners_harvest_identical_names_in_reverse_order() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    std::fs::write(a.path().join(NAME), tga(7)).unwrap();
    std::fs::write(b.path().join(NAME), tga(93)).unwrap();
    let mut first = archive_at(a.path());
    let mut second = archive_at(b.path());
    let mut one = TextureManager::new();
    let mut two = TextureManager::new();
    let catalogue = SharedRetailContent::default();
    one.shared = Some(catalogue.clone());
    two.shared = Some(catalogue);
    one.prefetch_frame_textures(&mut first, [NAME].into_iter());
    two.prefetch_frame_textures(&mut second, [NAME].into_iter());
    harvest(&mut two, &mut second, NAME);
    loaded(&two, NAME, 93);
    assert!(one.get_raw_texture(NAME).is_none());
    harvest(&mut one, &mut first, NAME);
    loaded(&one, NAME, 7);
    loaded(&two, NAME, 93);
}

#[test]
fn replacing_roots_or_clearing_before_harvest_discards_old_work() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    std::fs::write(a.path().join(NAME), tga(11)).unwrap();
    std::fs::write(b.path().join(NAME), tga(22)).unwrap();
    for clear in [false, true] {
        let mut archive = archive_at(a.path());
        let mut manager = TextureManager::new();
        manager.prefetch_frame_textures(&mut archive, [NAME].into_iter());
        assert_eq!(manager.prefetch.len(), 1);
        if clear {
            manager.clear_cache();
            assert!(manager.prefetch.is_empty());
        }
        archive.set_local_search_roots([b.path().to_owned()]);
        harvest(&mut manager, &mut archive, NAME);
        loaded(&manager, NAME, 22);
        assert!(manager.prefetch.is_empty());
    }
}

#[test]
fn foreground_request_overtakes_prefetch_and_keeps_its_cached_pixels() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(NAME), tga(67)).unwrap();
    let mut archive = archive_at(root.path());
    let mut manager = TextureManager::new();
    manager.prefetch_frame_textures(&mut archive, [NAME].into_iter());
    assert_eq!(manager.prefetch.len(), 1);
    manager.prime_raw_texture_sync(&mut archive, NAME).unwrap();
    let visible = loaded(&manager, NAME, 67);
    harvest(&mut manager, &mut archive, NAME);
    assert!(Arc::ptr_eq(&visible, &loaded(&manager, NAME, 67)));
    assert!(manager.prefetch.is_empty());
}

#[test]
fn prefetch_limits_outstanding_reads_across_requests() {
    let root = tempfile::tempdir().unwrap();
    let names = ["a.tga", "b.tga", "c.tga", "d.tga", "e.tga", "f.tga"];
    for name in names {
        std::fs::write(root.path().join(name), tga(9)).unwrap();
    }
    let mut archive = archive_at(root.path());
    let mut manager = TextureManager::new();
    manager.prefetch_frame_textures(&mut archive, names.into_iter());
    manager.prefetch_frame_textures(&mut archive, names.into_iter().rev());
    assert_eq!(manager.prefetch.len(), 4);
    for name in names {
        harvest(&mut manager, &mut archive, name);
        loaded(&manager, name, 9);
    }
    assert!(manager.prefetch.is_empty());
}

// A single BIGF member with the same virtual filename as the loose override.
fn mount_texture(archive: &mut ArchiveFileSystem, path: &Path, pixels: &[u8]) {
    let offset = 16 + 8 + NAME.len() + 1;
    let mut bytes = b"BIGF".to_vec();
    bytes.extend_from_slice(&((offset + pixels.len()) as u32).to_le_bytes());
    bytes.extend_from_slice(&1u32.to_be_bytes());
    bytes.extend_from_slice(&(offset as u32).to_be_bytes());
    bytes.extend_from_slice(&(offset as u32).to_be_bytes());
    bytes.extend_from_slice(&(pixels.len() as u32).to_be_bytes());
    bytes.extend_from_slice(NAME.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(pixels);
    std::fs::write(path, bytes).unwrap();
    archive.load_big_file(path).unwrap();
}

#[test]
fn loose_override_wins_without_replacing_the_shared_big_member() {
    let base = tempfile::tempdir().unwrap();
    let overlay = tempfile::tempdir().unwrap();
    std::fs::write(overlay.path().join(NAME), tga(51)).unwrap();
    let mut archive = archive_at(base.path());
    mount_texture(&mut archive, &base.path().join("textures.big"), &tga(32));
    assert!(archive.get_archive_filename_for_file(NAME).is_some());
    let catalogue = SharedRetailContent::default();
    let manager = || {
        let mut manager = TextureManager::new();
        manager.shared = Some(catalogue.clone());
        manager
    };
    let mut original = manager();
    original.prime_raw_texture_sync(&mut archive, NAME).unwrap();
    let archived = loaded(&original, NAME, 32);

    archive.set_local_search_roots([overlay.path().to_owned()]);
    let mut frame = manager();
    frame.prefetch_frame_textures(&mut archive, [NAME].into_iter());
    harvest(&mut frame, &mut archive, NAME);
    loaded(&frame, NAME, 51);
    let mut serial = manager();
    serial.prime_raw_texture_sync(&mut archive, NAME).unwrap();
    loaded(&serial, NAME, 51);

    archive.set_local_search_roots([base.path().to_owned()]);
    let mut peer = manager();
    peer.prime_raw_texture_sync(&mut archive, NAME).unwrap();
    assert!(Arc::ptr_eq(&archived, &loaded(&peer, NAME, 32)));
}

#[test]
fn queued_work_never_blocks_foreground_or_publishes_after_cancellation() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(NAME), tga(95)).unwrap();
    let mut archive = archive_at(root.path());
    let mut manager = TextureManager::new();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    // This closure occupies the only worker. No speculative read can run yet.
    pool.install(|| {
        manager.prefetch_frame_textures(&mut archive, [NAME].into_iter());
        assert!(!manager.try_prime_frame_texture(
            &mut archive,
            NAME,
            &mut TextureDirectories::default()
        ));
        assert!(manager.get_raw_texture(NAME).is_none());
        manager.prime_raw_texture_sync(&mut archive, NAME).unwrap();
        loaded(&manager, NAME, 95);
        assert!(manager.prefetch.is_empty());
    });
    pool.install(rayon::yield_now);
    loaded(&manager, NAME, 95);
}

#[test]
fn a_new_stream_can_replace_a_full_abandoned_batch() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(NAME), tga(66)).unwrap();
    let mut archive = archive_at(root.path());
    let mut manager = TextureManager::new();
    manager.prefetch_frame_textures(
        &mut archive,
        ["a.tga", "b.tga", "c.tga", "d.tga"].into_iter(),
    );
    harvest(&mut manager, &mut archive, NAME);
    loaded(&manager, NAME, 66);
    assert_eq!(manager.known_missing_texture_names().count(), 0);
}
