//! Runtime-host preview used before a live frame is available.
pub(super) fn load() -> (Vec<u8>, f32) {
    use game_engine::common::system::file::FileAccess;
    let language = crate::assets::manager::AssetManager::runtime_language();
    let candidates = [
        format!("Data/{language}/Art/Textures/loadpageuserinterface.tga"),
        format!("Data/{language}/Art/Textures/TitleScreenuserinterface.tga"),
        "Art/Textures/loadpageuserinterface.tga".into(),
        "Art/Textures/TitleScreenuserinterface.tga".into(),
        "MapsZH/Maps/ShellMapMD/ShellMapMD.tga".into(),
    ];

    // Mounted files retain priority over all loose-file candidates.
    let mounted = game_engine::common::system::file_system::get_file_system();
    for from_archive in [true, false] {
        for path in &candidates {
            let bytes = if from_archive {
                mounted.lock().ok().and_then(|mut fs| {
                    fs.open_file(path, FileAccess::READ.combine(FileAccess::BINARY))?
                        .read_entire_and_close()
                        .ok()
                })
            } else {
                std::fs::read(path).ok()
            };
            if let Some((png, luma)) = bytes.as_deref().and_then(backdrop_png) {
                return (png, luma);
            }
        }
    }
    build_procedural_fallback_png()
}

fn backdrop_png(bytes: &[u8]) -> Option<(Vec<u8>, f32)> {
    // TGA has no reliable magic prefix for image::load_from_memory.
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Tga).ok()?;
    let rgba = image.into_rgba8();
    if rgba.is_empty() {
        return None;
    }
    let luma = rgba
        .pixels()
        .map(|pixel| 0.2126 * pixel[0] as f32 + 0.7152 * pixel[1] as f32 + 0.0722 * pixel[2] as f32)
        .sum::<f32>()
        / (rgba.len() / 4) as f32;
    let mut png = Vec::new();
    rgba.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some((png, luma))
}

fn build_procedural_fallback_png() -> (Vec<u8>, f32) {
    let width = 1280u32;
    let height = 720u32;
    let mut rgba = image::RgbaImage::new(width, height);
    for y in 0..height {
        let v = y as f32 / (height.saturating_sub(1).max(1)) as f32;
        for x in 0..width {
            let u = x as f32 / (width.saturating_sub(1).max(1)) as f32;
            let r = (22.0 + 26.0 * (1.0 - v) + 12.0 * u).clamp(0.0, 255.0) as u8;
            let g = (34.0 + 38.0 * (1.0 - v)).clamp(0.0, 255.0) as u8;
            let b = (48.0 + 58.0 * v).clamp(0.0, 255.0) as u8;
            rgba.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }

    let mut png_bytes = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut png_bytes);
    if image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .is_ok()
    {
        return (png_bytes, 96.0);
    }
    // Minimal opaque PNG if the in-memory encoder rejects the fallback.
    (
        vec![
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 96, 96, 96,
            248, 15, 0, 1, 4, 1, 0, 95, 161, 122, 86, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ],
        0.0,
    )
}
#[test]
fn presentation_regression_runtime_backdrop_decodes_tga_without_a_magic_header() {
    let mut tga = vec![0u8; 18];
    tga[2] = 2;
    tga[12] = 1;
    tga[14] = 1;
    tga[16] = 24;
    tga.extend([0, 0, 255]);
    let (png, luma) = backdrop_png(&tga).expect("one red TGA pixel");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!((luma - 54.213).abs() < 0.01);
    assert!(backdrop_png(&tga[..17]).is_none());
}
