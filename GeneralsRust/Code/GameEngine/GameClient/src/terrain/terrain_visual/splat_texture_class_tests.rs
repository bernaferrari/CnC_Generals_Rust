use super::*;

fn class(first_tile: i32, num_tiles: i32, name: &str) -> TerrainSourceTileClass {
    TerrainSourceTileClass {
        first_tile,
        num_tiles,
        width: 2,
        name: name.to_string(),
    }
}

fn bound_fixture() -> (
    TerrainTextures,
    Vec<TerrainSourceTileClass>,
    [TextureId; MAX_TEXTURES_PER_CHUNK],
    HashMap<TextureId, usize>,
) {
    let mut textures = TerrainTextures::new();
    let grass = textures.register_texture(TerrainTexture::new(
        0,
        "Grass".to_string(),
        "Art/Terrain/Grass.tga".to_string(),
    ));
    let rock = textures.register_texture(TerrainTexture::new(
        0,
        "Rock".to_string(),
        "Art/Terrain/Rock.tga".to_string(),
    ));
    let snow = textures.register_texture(TerrainTexture::new(
        0,
        "Snow".to_string(),
        "Art/Terrain/Snow.tga".to_string(),
    ));
    let dirt = textures.register_texture(TerrainTexture::new(
        0,
        "Dirt".to_string(),
        "Art/Terrain/Dirt.tga".to_string(),
    ));
    let mut stable = [grass; MAX_TEXTURES_PER_CHUNK];
    stable[..4].copy_from_slice(&[grass, rock, snow, dirt]);
    let mut slot_map = HashMap::new();
    for (slot, id) in stable.iter().enumerate() {
        slot_map.entry(*id).or_insert(slot);
    }
    let classes = vec![
        class(0, 4, "Grass"),
        class(4, 4, "Rock"),
        class(8, 4, "Snow"),
        class(12, 4, "Dirt"),
    ];
    (textures, classes, stable, slot_map)
}

