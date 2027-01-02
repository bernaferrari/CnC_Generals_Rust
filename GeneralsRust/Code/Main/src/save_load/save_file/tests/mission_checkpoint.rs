use super::*;

#[test]
fn concurrent_numbered_checkpoints_preserve_every_slot() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path();
    let occupied = directory.join("00000000.sav");
    std::fs::write(&occupied, b"existing checkpoint").unwrap();
    let start = std::sync::Barrier::new(4);

    std::thread::scope(|scope| {
        for player in 1_u8..=4 {
            let start = &start;
            scope.spawn(move || {
                let manager = SaveFileManager::with_save_directory(directory);
                let mut destination = directory.to_path_buf();
                let bytes = [player; 2048];
                start.wait();
                manager.publish_numbered_checkpoint(&bytes, &mut destination).unwrap();
                assert_eq!(std::fs::read(destination).unwrap(), bytes);
            });
        }
    });

    assert_eq!(std::fs::read(occupied).unwrap(), b"existing checkpoint");
    let mut players = (1..=4)
        .map(|slot| std::fs::read(directory.join(format!("{slot:08}.sav"))).unwrap()[0])
        .collect::<Vec<_>>();
    players.sort_unstable();
    assert_eq!(players, [1, 2, 3, 4]);
    assert_eq!(std::fs::read_dir(directory).unwrap().count(), 5);
}
