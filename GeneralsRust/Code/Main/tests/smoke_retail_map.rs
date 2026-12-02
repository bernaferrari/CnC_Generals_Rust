#[path = "../src/executable_smoke/retail_map.rs"]
mod retail_map;

#[test]
fn configured_installation_and_data_directory_resolve_only_real_maps() {
    let root = std::env::temp_dir().join(format!("generals_map_resolution_{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let installation = root.join("Command & Conquer Generals Zero Hour");
    let data = installation.join("Data");
    std::fs::create_dir_all(&data).unwrap();
    assert_eq!(retail_map::lone_eagle_from_assets_root(&installation), None);
    let extracted = root.join("extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map");
    std::fs::create_dir_all(extracted.parent().unwrap()).unwrap();
    std::fs::write(&extracted, b"map").unwrap();
    let expected = extracted.canonicalize().unwrap();
    assert_eq!(
        retail_map::lone_eagle_from_assets_root(&installation),
        Some(expected.clone())
    );
    assert_eq!(
        retail_map::lone_eagle_from_assets_root(&data),
        Some(expected)
    );
    let local = installation.join("Maps/Lone Eagle/Lone Eagle.map");
    std::fs::create_dir_all(local.parent().unwrap()).unwrap();
    std::fs::write(&local, b"local").unwrap();
    assert_eq!(
        retail_map::lone_eagle_from_assets_root(&installation),
        Some(local.canonicalize().unwrap())
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn maps_archive_must_contain_lone_eagle_in_either_retail_layout() {
    fn write_big(path: &std::path::Path, entry: &str) {
        let payload = b"map";
        let offset = (24 + entry.len() + 1) as u32;
        let mut bytes = b"BIGF".to_vec();
        bytes.extend((offset + payload.len() as u32).to_le_bytes());
        bytes.extend(1u32.to_be_bytes());
        bytes.extend(offset.to_be_bytes());
        bytes.extend(offset.to_be_bytes());
        bytes.extend((payload.len() as u32).to_be_bytes());
        bytes.extend(entry.as_bytes());
        bytes.push(0);
        bytes.extend(payload);
        std::fs::write(path, bytes).unwrap();
    }

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let data = root.join("Data");
    std::fs::create_dir(&data).unwrap();

    for location in [root, &data] {
        let path = location.join("mapszh.BIG");
        write_big(&path, r"Maps\Another Map\Another Map.map");
        assert!(!retail_map::lone_eagle_in_retail_archive(root));
        write_big(&path, r"maps\lone eagle\lone eagle.map");
        assert!(retail_map::lone_eagle_in_retail_archive(root));
        assert!(retail_map::lone_eagle_in_retail_archive(&data));
        std::fs::remove_file(path).unwrap();
    }
}
