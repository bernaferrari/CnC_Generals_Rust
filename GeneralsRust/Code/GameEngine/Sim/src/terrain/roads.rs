//! Enhanced ground contact on authored roads. Classic motion does not use
//! this raster. W3DRoadBuffer::addMapObjects supplies the coordinate and width
//! conventions, while the quarter-tile contact samples are a Rust extension.
use super::MAP_XY_FACTOR;
use crate::material::Material;
use generals_game_domain::terrain::RoadSegment;
use glam::Vec2;

/// Paint over base material IDs in map order. Return mixed cells in ascending
/// index order for contact probes, the simulation checksum and saved games.
/// Invalid dimensions leave the base materials untouched.
pub fn apply_road_materials(
    (width, height, border): (i32, i32, i32),
    cells: &mut [u8],
    roads: &[RoadSegment],
) -> Option<Vec<(u32, [u8; 16])>> {
    if width <= 0 || height <= 0 || (width as usize).checked_mul(height as usize)? != cells.len() {
        return None;
    }
    let mut edges = std::collections::BTreeMap::new();
    for road in roads {
        // Road coordinates remain in authored XY. Rasterize the travelled
        // strip, excluding transparent texture shoulders.
        let a = Vec2::new(road.from[0], road.from[1]);
        let b = Vec2::new(road.to[0], road.to[1]);
        let radius = road.width * 0.5;
        let axis = b - a;
        let len_sq = axis.length_squared();
        if !len_sq.is_finite() || len_sq <= 0. || !radius.is_finite() || radius <= 0. {
            continue;
        }
        // Sample the travelled strip on a quarter-tile lattice. Retain
        // at least one sample along roads narrower than that spacing.
        let step = MAP_XY_FACTOR / 4.;
        let radius = radius.max(step * 0.5);
        let limit = Vec2::new(width as f32, height as f32);
        let tile = |p: Vec2| (p / MAP_XY_FACTOR + border as f32).clamp(Vec2::ZERO, limit);
        let lo = tile(a.min(b) - radius).floor().as_ivec2();
        let hi = tile(a.max(b) + radius).ceil().as_ivec2();
        let surface = Material::from_tile(&road.template_name);
        for row in lo.y..hi.y {
            for col in lo.x..hi.x {
                let p = (Vec2::new(col as f32, row as f32) + 0.5 - border as f32) * MAP_XY_FACTOR;
                let distance_sq = |point: Vec2| {
                    let t = ((point - a).dot(axis) / len_sq).clamp(0., 1.);
                    point.distance_squared(a + axis * t)
                };
                let i = row as usize * width as usize + col as usize;
                let distance = distance_sq(p).sqrt();
                let reach = step * 1.5 * std::f32::consts::SQRT_2;
                if distance > radius + reach {
                    continue;
                }
                if distance + reach <= radius {
                    edges.remove(&(i as u32));
                    cells[i] = surface as u8;
                    continue;
                }
                let patch = edges.entry(i as u32).or_insert([cells[i]; 16]);
                for (n, value) in patch.iter_mut().enumerate() {
                    let offset = Vec2::new((n % 4) as f32, (n / 4) as f32) - 1.5;
                    if distance_sq(p + offset * step) <= radius * radius {
                        *value = surface as u8;
                    }
                }
                if distance <= radius {
                    cells[i] = surface as u8;
                }
                if patch.iter().all(|&value| value == cells[i]) {
                    edges.remove(&(i as u32));
                }
            }
        }
    }
    Some(edges.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paving() -> RoadSegment {
        RoadSegment {
            template_name: "PavedRoad".into(),
            from: [0., 5., 80.],
            to: [10., 5., -80.],
            width: 3.,
            width_in_texture: 0.1,
            ..Default::default()
        }
    }

    #[test]
    fn crossing_roads_paint_center_and_quarter_tiles_in_map_order() {
        let horizontal = paving();
        let vertical = RoadSegment {
            template_name: "DirtRoad2".into(),
            from: [5., 0., 0.],
            to: [5., 10., 0.],
            ..paving()
        };
        let snow = Material::Snow as u8;
        let concrete = Material::Concrete as u8;
        let dirt = Material::Soil as u8;
        let mut roads = [horizontal, vertical];
        for last in [dirt, concrete] {
            let mut cells = [snow];
            let edges = apply_road_materials((1, 1, 0), &mut cells, &roads).unwrap();
            assert_eq!(cells, [last]);
            let shoulder = [snow, dirt, dirt, snow];
            let crossing = [concrete, last, last, concrete];
            let mut patch = [0; 16];
            patch[..4].copy_from_slice(&shoulder);
            patch[4..8].copy_from_slice(&crossing);
            patch[8..12].copy_from_slice(&crossing);
            patch[12..].copy_from_slice(&shoulder);
            assert_eq!(edges, [(0, patch)]);
            roads.reverse();
        }
    }

    #[test]
    fn invalid_geometry_cannot_change_the_base_materials() {
        let mut cells = [Material::Snow as u8; 2];
        let base = cells;
        let roads = [
            RoadSegment {
                width: f32::NAN,
                ..paving()
            },
            RoadSegment {
                width: -1.,
                ..paving()
            },
            RoadSegment {
                to: paving().from,
                ..paving()
            },
            RoadSegment {
                to: [f32::INFINITY, 0., 0.],
                ..paving()
            },
        ];
        assert!(
            apply_road_materials((2, 1, 0), &mut cells, &roads)
                .unwrap()
                .is_empty()
        );
        assert!(apply_road_materials((1, 1, 0), &mut cells, &[paving()]).is_none());
        assert!(apply_road_materials((i32::MAX, i32::MAX, 0), &mut cells, &[paving()]).is_none());
        assert_eq!(cells, base);
    }
}
