use crate::assets::BridgeAssets;
use std::io::Cursor;

// 120×96 SelectPortrait rectangles in the retail 512px MappedImages tables.
// Only coordinates belong in source control. Art is decoded on the player's PC.
const PORTRAITS: [(&str, u32, u32); 15] = [
    ("SNUserInterface512_002", 367, 1),
    ("SAUserInterface512_003", 1, 197),
    ("SAUserInterface512_002", 245, 99),
    ("SAUserInterface512_002", 1, 295),
    ("SUUserInterface512_002", 367, 197),
    ("SAUserInterface512_003", 367, 99),
    ("SUUserInterface512_002", 123, 197),
    ("SUUserInterface512_001", 1, 393),
    ("SUUserInterface512_002", 245, 295),
    ("SUUserInterface512_002", 1, 1),
    ("SAUserInterface512_001", 367, 1),
    ("SUUserInterface512_002", 1, 393),
    ("SUUserInterface512_003", 1, 1),
    ("SNUserInterface512_002", 1, 393),
    ("SUUserInterface512_002", 245, 393),
];
pub fn image(assets: &mut BridgeAssets, index: usize) -> Option<Vec<u8>> {
    let &(atlas, x, y) = PORTRAITS.get(index)?;
    let bytes = assets.load_texture_png(&format!("{atlas}.tga"))?;
    let image = image::load_from_memory(&bytes)
        .ok()?
        .crop_imm(x, y, 120, 96);
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}
