use super::*;

#[test]
fn collection_and_concurrent_eviction_preserve_the_live_cache_entry() {
    use std::sync::{Barrier, mpsc};

    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("unit.dat"), b"cpu payload").unwrap();
    let manager = Arc::new(
        AssetManager::new(AssetConfig {
            base_path: root.path().into(),
            enable_hot_reload: false,
            enable_validation: false,
            ..AssetConfig::default()
        })
        .unwrap(),
    );
    let load =
        || pollster::block_on(manager.load_asset("unit.dat", AssetPriority::Normal)).unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let (command, requests) = mpsc::channel();
    let (finished, completion) = mpsc::channel();
    let worker = std::thread::spawn({
        let manager = Arc::clone(&manager);
        let barrier = Arc::clone(&barrier);
        move || {
            for () in requests {
                barrier.wait();
                manager.collect_unused_before(Instant::now() + Duration::from_secs(1));
                finished.send(()).unwrap();
            }
        }
    });

    for _ in 0..64 {
        let handle = load();
        manager.release_asset(handle);
        command.send(()).unwrap();
        barrier.wait();
        let live = load();
        completion.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(manager.get_asset(live).unwrap().data, b"cpu payload");
        assert_eq!(manager.get_stats().memory_used, 11);
        manager.release_asset(live);
    }
    drop(command);
    worker.join().unwrap();

    let handle = load();
    manager.release_asset(handle);
    for _ in 0..4 {
        let asset = manager.get_asset(handle).unwrap();
        manager.register_drawable_pipeline_data(
            asset.descriptor.handle,
            vec![DrawablePipelineRegistration::Texture {
                keys: vec!["unit".into()],
                pixels: Arc::new(DecodedTexturePixels {
                    rgba: vec![0; 4],
                    width: 1,
                    height: 1,
                }),
            }],
        );
    }
    assert_eq!(manager.drawable_pipeline.lock().registrations.len(), 1);

    let evict = || {
        barrier.wait();
        pollster::block_on(manager.evict_asset(handle)).unwrap()
    };
    let (a, b) = std::thread::scope(|scope| {
        let one = scope.spawn(evict);
        let two = scope.spawn(evict);
        (one.join().unwrap(), two.join().unwrap())
    });
    assert!(matches!((a, b), (11, 0) | (0, 11)));
    assert_eq!(manager.get_stats().memory_used, 0);
    assert!(manager.drawable_pipeline.lock().registrations.is_empty());
    assert!(manager.get_asset(handle).is_none());
}

#[test]
fn garbage_collection_ages_assets_from_the_final_release() {
    pollster::block_on(async {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("unit.dat"), b"payload").unwrap();
        let manager = AssetManager::new(AssetConfig {
            base_path: root.path().into(),
            enable_hot_reload: false,
            enable_validation: false,
            ..AssetConfig::default()
        })
        .unwrap();
        let handle = manager
            .load_asset("unit.dat", AssetPriority::Normal)
            .await
            .unwrap();
        let cutoff = Instant::now();
        manager.release_asset(handle);
        manager.collect_unused_before(cutoff);
        assert_eq!(manager.get_asset(handle).unwrap().data, b"payload");

        assert_eq!(
            manager
                .load_asset("unit.dat", AssetPriority::Normal)
                .await
                .unwrap(),
            handle
        );
        manager.collect_unused_before(Instant::now() + Duration::from_secs(1));
        assert!(manager.get_asset(handle).is_some());

        manager.release_asset(handle);
        manager.collect_unused_before(Instant::now() + Duration::from_secs(1));
        assert!(manager.get_asset(handle).is_none());
        assert_eq!(manager.get_stats().memory_used, 0);
    });
}

#[test]
fn invalid_asset_cannot_enter_or_replace_the_cache() {
    pollster::block_on(async {
        let root = tempfile::tempdir().unwrap();
        let path = Path::new("unit.ini");
        let full_path = root.path().join(path);
        std::fs::write(&full_path, b"").unwrap();
        let manager = AssetManager::new(AssetConfig {
            base_path: root.path().into(),
            enable_hot_reload: false,
            enable_validation: true,
            ..AssetConfig::default()
        })
        .unwrap();
        assert!(matches!(
            manager.load_asset(path, AssetPriority::Normal).await,
            Err(AssetError::ValidationFailed { .. })
        ));

        let valid = b"Object Test\nEnd\n";
        std::fs::write(&full_path, valid).unwrap();
        let handle = manager
            .load_asset(path, AssetPriority::Normal)
            .await
            .unwrap();
        std::fs::write(&full_path, b"").unwrap();
        assert!(matches!(
            manager.reload_asset(handle, path).await,
            Err(AssetError::ValidationFailed { .. })
        ));
        assert_eq!(manager.get_asset(handle).unwrap().data, valid);
    });
}

#[test]
fn archive_reads_share_configured_precedence() {
    pollster::block_on(async {
        let root = tempfile::tempdir().unwrap();
        let name = b"Art\\Example.dat\0";
        let offset = 24 + name.len() as u32;
        let archives =
            [("first.big", b"first"), ("second.big", b"other")].map(|(archive, contents)| {
                let mut bytes = b"BIGF".to_vec();
                bytes.extend_from_slice(&(offset + contents.len() as u32).to_le_bytes());
                for value in [1, offset, offset, contents.len() as u32] {
                    bytes.extend_from_slice(&value.to_be_bytes());
                }
                bytes.extend_from_slice(name);
                bytes.extend_from_slice(contents);
                let path = root.path().join(archive);
                std::fs::write(&path, bytes).unwrap();
                path
            });
        let manager = AssetManager::new(AssetConfig {
            base_path: root.path().into(),
            archive_paths: archives.into(),
            enable_hot_reload: false,
            enable_validation: false,
            ..AssetConfig::default()
        })
        .unwrap();
        manager.load_archives().unwrap();
        let member = Path::new("art/example.dat");
        assert_eq!(manager.load_raw_data_exact(member).await.unwrap(), b"first");
        let handle = manager
            .load_asset(member, AssetPriority::Normal)
            .await
            .unwrap();
        assert_eq!(manager.get_asset(handle).unwrap().data, b"first");
        manager.release_asset(handle);
        manager.evict_asset(handle).await.unwrap();
        std::fs::create_dir(root.path().join("art")).unwrap();
        std::fs::write(root.path().join(member), b"loose").unwrap();
        assert_eq!(manager.load_raw_data_exact(member).await.unwrap(), b"loose");
        let handle = manager
            .load_asset(member, AssetPriority::Normal)
            .await
            .unwrap();
        assert_eq!(manager.get_asset(handle).unwrap().data, b"loose");
    });
}

#[test]
fn textured_model_updates_the_bound_and_rebound_display() {
    pollster::block_on(async {
        use ww3d_core::W3DChunkType;

        fn chunk(kind: W3DChunkType, data: &[u8]) -> Vec<u8> {
            [
                kind.as_u32().to_le_bytes().as_slice(),
                (data.len() as u32).to_le_bytes().as_slice(),
                data,
            ]
            .concat()
        }
        fn model(triangles: u32, texture_name: &[u8]) -> Vec<u8> {
            let mut header = [0; 120];
            header[40..44].copy_from_slice(&triangles.to_le_bytes());
            header[44..48].copy_from_slice(&3u32.to_le_bytes());
            let vertices = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.];
            let face = [0u32, 1, 2, 0, 0, 0, 0, 0];
            let triangles = face.repeat(triangles as usize);
            chunk(
                W3DChunkType::Mesh,
                &[
                    chunk(W3DChunkType::MeshHeader3, &header),
                    chunk(W3DChunkType::Vertices, bytemuck::cast_slice(&vertices)),
                    chunk(W3DChunkType::Triangles, bytemuck::cast_slice(&triangles)),
                    chunk(
                        W3DChunkType::Textures,
                        &chunk(
                            W3DChunkType::Texture,
                            &chunk(W3DChunkType::TextureName, texture_name),
                        ),
                    ),
                ]
                .concat(),
            )
        }
        let instance = wgpu::Instance::default();
        let adapter = instance.request_adapter(&Default::default()).await.unwrap();
        let (device, queue) = adapter.request_device(&Default::default()).await.unwrap();
        let device = Arc::new(device);
        let queue = Arc::new(queue);
        let pipeline = || {
            Arc::new(std::sync::Mutex::new(
                DrawableDrawPipeline::new(
                    Arc::clone(&device),
                    Arc::clone(&queue),
                    wgpu::TextureFormat::Rgba8UnormSrgb,
                )
                .unwrap(),
            ))
        };
        let root = tempfile::tempdir().unwrap();
        let path = Path::new("unit.w3d");
        let full_path = root.path().join(path);
        std::fs::write(
            &full_path,
            [model(1, b"skin.png\0"), model(2, b"detail.png\0")].concat(),
        )
        .unwrap();
        let texture_dir = root.path().join("Art/Textures");
        std::fs::create_dir_all(&texture_dir).unwrap();
        image::RgbaImage::from_pixel(1, 1, image::Rgba([100, 230, 30, 255]))
            .save(texture_dir.join("skin.png"))
            .unwrap();
        image::RgbaImage::from_pixel(1, 1, image::Rgba([25, 64, 255, 255]))
            .save(texture_dir.join("detail.png"))
            .unwrap();
        image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]))
            .save(root.path().join("fallback.png"))
            .unwrap();
        let manager = AssetManager::new(AssetConfig {
            base_path: root.path().into(),
            max_concurrent_loads: 1,
            enable_hot_reload: false,
            fallback_assets: HashMap::from([(AssetType::Texture, "fallback.png".into())]),
            ..AssetConfig::default()
        })
        .unwrap();
        let first = pipeline();
        manager.bind_drawable_pipeline(Arc::clone(&first));
        let handle = manager
            .load_asset(path, AssetPriority::Normal)
            .await
            .unwrap();
        let asset = manager.get_asset(handle).unwrap();
        let mut paths = asset
            .descriptor
            .dependencies
            .iter()
            .map(|&handle| manager.get_asset(handle).unwrap().descriptor.path.clone())
            .collect::<Vec<_>>();
        paths.sort_unstable();
        assert_eq!(
            paths,
            [
                PathBuf::from("Art/Textures/detail.png"),
                PathBuf::from("Art/Textures/skin.png"),
            ]
        );
        {
            let owner = manager.drawable_pipeline.lock();
            let (_, registrations) = owner
                .registrations
                .iter()
                .find(|(registered, _)| *registered == handle)
                .unwrap();
            let [DrawablePipelineRegistration::Mesh { draws, .. }] = registrations.as_slice()
            else {
                panic!("expected a mesh registration")
            };
            assert_eq!(draws.len(), 2);
            assert_eq!(draws[0].indices, 0..3);
            assert_eq!(draws[0].texture.as_deref(), Some("skin.png"));
            assert_eq!(draws[1].indices, 3..9);
            assert_eq!(draws[1].texture.as_deref(), Some("detail.png"));
        }
        assert_eq!(
            lock_drawable_pipeline(&first).textured_mesh_index_count("unit"),
            Some(9)
        );

        std::fs::write(&full_path, model(2, b"skin.png\0")).unwrap();
        manager.reload_asset(handle, path).await.unwrap();
        assert_eq!(
            lock_drawable_pipeline(&first).textured_mesh_index_count("unit"),
            Some(6)
        );
        let rebound = pipeline();
        manager.bind_drawable_pipeline(Arc::clone(&rebound));
        assert_eq!(
            lock_drawable_pipeline(&rebound).textured_mesh_index_count("unit"),
            Some(6)
        );

        manager.release_asset(handle);
        assert!(manager.evict_asset(handle).await.unwrap() > 0);
        assert!(!lock_drawable_pipeline(&rebound).has_mesh("unit"));
        let after_eviction = pipeline();
        manager.bind_drawable_pipeline(Arc::clone(&after_eviction));
        assert!(!lock_drawable_pipeline(&after_eviction).has_mesh("unit"));
    });
}
