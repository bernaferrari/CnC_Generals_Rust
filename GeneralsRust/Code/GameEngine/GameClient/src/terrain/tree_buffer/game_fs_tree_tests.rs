#[cfg(test)]
mod game_fs_tree_tests {
    use super::*;

    fn assets_root() -> Option<std::path::PathBuf> {
        if let Some(retail) = std::env::var_os("GENERALS_RETAIL_DIR") {
            let root = std::path::PathBuf::from(retail).join("Data");
            assert!(root.join("TerrainZH.big").is_file(), "mounted retail terrain archive");
            return Some(root);
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Main/assets");
        root.join("TerrainZH.big").is_file().then_some(root)
    }

    /// Retail `PT*.tga` tree billboards exist only inside TerrainZH.big;
    /// the header probe and tile loader must go through the game FS.
    #[test]
    fn tree_billboard_textures_load_from_terrainzh_big() {
        crate::test_support::ensure_ambient_host();
        let Some(assets) = assets_root() else {
            eprintln!("skipping: no TerrainZH.big under Main/assets");
            return;
        };
        crate::asset_file_system::add_game_fs_search_roots(&[assets], true);

        // NatureProp.ini's CINETreeDogwood1/2 share PTDogwod01.tga even
        // though their model material textures differ. Blossom spans four
        // atlas tiles, so it also witnesses the reversal of packed tile rows.
        let cases = [
            ("PTBlossom01", "PTBlossom01.tga", 128),
            ("PTDogwodHI1", "PTDogwod01.tga", 64),
            ("PTDogwodHI2", "PTDogwod01.tga", 64),
            ("PTPine02", "PTPine02.tga", 64),
        ];
        let mut buffer = W3DTreeBuffer::new();
        for (model, texture, _) in cases {
            buffer.add_tree_type(TreeModuleData {
                model_name: model.into(),
                texture_name: texture.into(),
                ..Default::default()
            }, TreeSphere::default()).unwrap();
        }
        buffer.sync_tree_atlas_for_draw(0);
        let (atlas_width, _) = buffer.texture_size();
        let atlas = &buffer.atlas_upload_levels()[0];
        for (i, (_, texture, width)) in cases.iter().enumerate() {
            let bytes = crate::asset_file_system::read_game_fs_bytes(&format!("Art/Terrain/{texture}"))
                .or_else(|| crate::asset_file_system::read_game_fs_bytes(&format!("Art/Textures/{texture}")))
                .expect("authored TextureName in retail terrain assets");
            assert_eq!((bytes[0], bytes[2], bytes[16], bytes[17]), (0, 2, 32, 8));
            assert_eq!(u16::from_le_bytes([bytes[12], bytes[13]]) as usize, *width);
            assert_eq!(u16::from_le_bytes([bytes[14], bytes[15]]) as usize, *width);
            let (x, y) = buffer.tree_types()[i].texture_origin;
            let stride = width * 4;
            let rows = bytes[18..18 + stride * width].chunks_exact(stride).rev();
            for (row, expected) in rows.enumerate() {
                let offset = ((y as usize + row) * atlas_width as usize + x as usize) * 4;
                assert_eq!(&atlas[offset..offset + stride], expected, "{texture} atlas row {row}");
            }
        }
        assert_eq!(buffer.tree_types()[1].texture_origin, buffer.tree_types()[2].texture_origin);
    }

    #[test]
    fn missing_tree_texture_does_not_invent_an_atlas_tile() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer.add_tree_type(TreeModuleData {
            model_name: "MissingTreeArtFixture".into(),
            texture_name: "MissingTreeArtFixture.tga".into(),
            ..Default::default()
        }, TreeSphere::default()).unwrap();
        buffer.sync_tree_atlas_for_draw(0);
        assert_eq!(buffer.tree_types()[0].num_tiles, 0);
        assert_eq!(buffer.tree_types()[0].tile_width, 0);
        assert!(buffer.atlas_upload_levels().is_empty());
    }

    #[test]
    fn tree_texture_uses_the_texture_directory_only_when_terrain_art_cannot_be_opened() {
        let mut tga = vec![0; 18 + TREE_TILE_DATA_LEN];
        tga[2] = 2;
        tga[12] = 64;
        tga[14] = 64;
        tga[16] = 32;
        tga[17] = 8;

        let mut opened = Vec::new();
        let result = load_tree_texture_source("Fixture.tga", &mut |path| {
            opened.push(path.to_owned());
            (path == "Art/Textures/Fixture.tga").then(|| tga.clone())
        });
        assert!(result.is_some());
        assert_eq!(opened, ["Art/Terrain/Fixture.tga", "Art/Textures/Fixture.tga"]);

        opened.clear();
        let result = load_tree_texture_source("Fixture.tga", &mut |path| {
            opened.push(path.to_owned());
            Some(Vec::new())
        });
        assert!(result.is_none());
        assert_eq!(opened, ["Art/Terrain/Fixture.tga"]);
    }
}
