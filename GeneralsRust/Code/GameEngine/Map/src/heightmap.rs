//! HeightMapData chunk layouts from WorldHeightMap.cpp.

use crate::{BinaryReader, ChunkyMap, DecodeError, DecodeResult, find_chunk_by_label};

/// Decoded heightmap data extracted from the `HeightMapData` chunk.
#[derive(Debug, Clone)]
pub struct HeightMapData {
    pub width: i32,
    pub height: i32,
    pub border_size: i32,
    pub boundaries: Vec<(i32, i32)>,
    /// Raw 8-bit height samples in row-major order (size = width * height).
    pub data: Vec<u8>,
}

fn heightmap_reader(chunky: &ChunkyMap) -> DecodeResult<Option<(u16, BinaryReader<'_>)>> {
    let body = &chunky.bytes[chunky.body_offset..];
    Ok(find_chunk_by_label(body, &chunky.toc, "HeightMapData")?
        .map(|(version, payload)| (version, BinaryReader::new(payload))))
}

/// A height sample can require a pathfinding cell plus terrain and visibility
/// storage. Limit the product before any consumer derives an allocation.
pub const MAX_HEIGHT_SAMPLES: i32 = 4096 * 4096;

type HeightHeader = (i32, i32, i32, Vec<(i32, i32)>);

fn read_header(version: u16, reader: &mut BinaryReader<'_>) -> DecodeResult<HeightHeader> {
    let width = reader.read_i32()?;
    let height = reader.read_i32()?;
    let border = if version >= 3 { reader.read_i32()? } else { 0 };
    if width <= 0
        || height <= 0
        || width
            .checked_mul(height)
            .is_none_or(|n| n > MAX_HEIGHT_SAMPLES)
        || border < 0
        || border > width.min(height) / 2
    {
        return Err(DecodeError::new("Invalid heightmap dimensions or border"));
    }
    if version < 4 {
        return Ok((
            width,
            height,
            border,
            vec![(width - 2 * border, height - 2 * border)],
        ));
    }

    let count = usize::try_from(reader.read_i32()?)
        .map_err(|_| DecodeError::new("Negative heightmap boundary count"))?;
    if count > reader.remaining() / 8 {
        return Err(DecodeError::new("Truncated heightmap boundary list"));
    }
    let mut boundaries = Vec::with_capacity(count);
    for index in 0..count {
        let x = reader.read_i32()?;
        let y = reader.read_i32()?;
        if (1..=width).contains(&x) && (1..=height).contains(&y) {
            boundaries.push((x, y));
        } else if index == 0 {
            return Err(DecodeError::new(
                "Active map boundary lies outside the heightmap",
            ));
        } else {
            // Scripts and saves address boundaries by index. Keep a vacant
            // slot, which TerrainBoundaries rejects when asked to activate it.
            boundaries.push((0, 0));
        }
    }
    Ok((width, height, border, boundaries))
}

/// Read dimensions and the authored boundary list without copying height samples.
/// WorldHeightMap.cpp:878-886 — v4+ carries the list; older chunks fall back to
/// the single `width - 2*border` playable rectangle.
pub fn read_heightmap_boundaries(
    chunky: &ChunkyMap,
) -> DecodeResult<Option<(i32, i32, i32, Vec<(i32, i32)>)>> {
    let Some((version, mut reader)) = heightmap_reader(chunky)? else {
        return Ok(None);
    };
    read_header(version, &mut reader).map(Some)
}

/// Decode height samples with the native world boundary defaults.
pub fn decode_heightmap(chunky: &ChunkyMap) -> DecodeResult<Option<HeightMapData>> {
    let Some((version, mut reader)) = heightmap_reader(chunky)? else {
        return Ok(None);
    };
    let (width, height, border_size, boundaries) = read_header(version, &mut reader)?;
    let data_size = reader.read_i32()?;
    let expected = width * height;
    if data_size <= 0 || data_size != expected {
        return Err(DecodeError::new(format!(
            "HeightMapData has invalid dataSize={}, expected {}",
            data_size, expected
        )));
    }

    let samples = reader.read_bytes(data_size as usize)?;
    let (width, height, data) = if version == 1 {
        downsample_version_one(width, height, samples)
    } else {
        (width, height, samples.to_vec())
    };
    Ok(Some(HeightMapData {
        width,
        height,
        border_size,
        boundaries,
        data,
    }))
}

/// Keep the even-numbered rows and columns in version-one terrain.
pub fn downsample_version_one(width: i32, height: i32, samples: &[u8]) -> (i32, i32, Vec<u8>) {
    let new_width = (width + 1) / 2;
    let new_height = (height + 1) / 2;
    let mut resized = vec![0; (new_width * new_height).max(0) as usize];
    for y in 0..new_height {
        for x in 0..new_width {
            let source_index = (2 * y * width + 2 * x) as usize;
            let destination_index = (y * new_width + x) as usize;
            if let Some(&sample) = samples.get(source_index) {
                resized[destination_index] = sample;
            }
        }
    }
    (new_width, new_height, resized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn heightmap_chunk(version: u16, fields: &[i32], samples: &[u8]) -> ChunkyMap {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&((fields.len() * 4 + samples.len()) as u32).to_le_bytes());
        for field in fields {
            bytes.extend_from_slice(&field.to_le_bytes());
        }
        bytes.extend_from_slice(samples);
        ChunkyMap {
            source: "HeightFixture.map".into(),
            toc: HashMap::from([(1, "HeightMapData".to_owned())]),
            body_offset: 0,
            bytes,
        }
    }

    #[test]
    fn secondary_boundaries_preserve_indices_without_inflating_the_map() {
        let map = heightmap_chunk(
            4,
            &[5, 6, 0, 4, 2, 2, 2_000_000, 3, 3, -1, 5, 6, 30],
            &[0; 30],
        );
        let expected = [(2, 2), (0, 0), (0, 0), (5, 6)];
        assert_eq!(
            read_heightmap_boundaries(&map).unwrap().unwrap().3,
            expected
        );
        assert_eq!(
            decode_heightmap(&map).unwrap().unwrap().boundaries,
            expected
        );
    }

    #[test]
    fn reject_invalid_active_bounds_and_counts_before_reserving_memory() {
        for header in [
            &[8, 8, 0, i32::MAX][..],
            &[8, 8, 0, -1],
            &[8, 8, 0, 1, 8, 9],
            &[8, 8, -1, 0],
            &[i32::MAX, 32, 0, 0],
        ] {
            let map = heightmap_chunk(4, header, &[]);
            assert!(read_heightmap_boundaries(&map).is_err());
            assert!(decode_heightmap(&map).is_err());
        }
    }
}
