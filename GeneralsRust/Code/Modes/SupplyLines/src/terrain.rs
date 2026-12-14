use crate::game::{N, WIDTH};
use generals_map::{ChunkyMap, HeightMapData, decode_heightmap};
use std::path::PathBuf;

pub fn load(path: Option<PathBuf>) -> Result<(String, [bool; N]), String> {
    if let Some(path) = path {
        let data = std::fs::read(&path).map_err(|e| e.to_string())?;
        let data = if data.starts_with(b"EAR\0") {
            let size = data.get(4..8).ok_or("Incomplete EAR header")?;
            if u32::from_le_bytes(size.try_into().map_err(|_| "Missing map size")?)
                > 128 * 1024 * 1024
            {
                return Err("Expanded map exceeds 128 MiB".into());
            }
            eac_compression::decompress(&data).map_err(|e| e.to_string())?
        } else {
            data
        };
        let map = ChunkyMap::decode(path.clone(), data).map_err(|e| e.to_string())?;
        let height = decode_heightmap(&map)
            .map_err(|e| e.to_string())?
            .ok_or("No HeightMapData in map")?;
        let title = path
            .file_stem()
            .ok_or("Invalid map name")?
            .to_string_lossy()
            .into_owned();
        Ok((title, relief(&height)?))
    } else {
        Ok((
            "Dust Basin".into(),
            std::array::from_fn(|i| matches!(i, 0 | 4 | 7 | 11 | 13 | 17 | 20 | 24)),
        ))
    }
}

fn relief(h: &HeightMapData) -> Result<[bool; N], String> {
    let w = usize::try_from(h.width).map_err(|_| "Invalid width")?;
    let d = usize::try_from(h.height).map_err(|_| "Invalid height")?;
    let b = usize::try_from(h.border_size).map_err(|_| "Invalid border")?;
    if w < 2 * b + WIDTH || d < 2 * b + WIDTH || w.checked_mul(d) != Some(h.data.len()) {
        return Err("Invalid height field".into());
    }
    let mut ranges = [(255u8, 0u8); N];
    for y in b..d - b {
        for x in b..w - b {
            let i = (y - b) * WIDTH / (d - 2 * b) * WIDTH + (x - b) * WIDTH / (w - 2 * b);
            let z = h.data[y * w + x];
            ranges[i] = (ranges[i].0.min(z), ranges[i].1.max(z));
        }
    }
    Ok(ranges.map(|(lo, hi)| hi - lo >= 15))
}
#[test]
fn map_border_is_not_a_mountain() {
    let mut h = HeightMapData {
        width: 12,
        height: 12,
        border_size: 1,
        boundaries: vec![],
        data: vec![0; 144],
    };
    h.data[0] = 50;
    h.data[13] = 20;
    assert_eq!(relief(&h).unwrap(), std::array::from_fn(|i| i == 0));
}
