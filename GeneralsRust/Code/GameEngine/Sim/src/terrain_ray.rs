//! Original BaseHeightMap::Cast_Ray over a receiving world's borrowed bytes.
//! Inputs and outputs use original XYZ (height Z), never Main's Y-up layout.
use crate::terrain::{MAP_HEIGHT_SCALE, MAP_XY_FACTOR};
use glam::Vec3;
use ww3d_collision::{
    AABoxClass,
    intersection::CastResult,
    segment_cast::{cast_aabox, cast_triangle, triangle_normal},
};

/// No allocation, owner publication, or alternate height buffer.
#[derive(Clone, Copy)]
pub struct TerrainHeightSamples<'a> {
    samples: &'a [u8],
    width: i32,
    height: i32,
    border: i32,
}

/// Outcome of a ray cast with a fresh original collision result.
pub struct TerrainRayCast {
    /// Whether the source triangle walk found a hit.
    pub hit: bool,
    /// Contact and surface recorded by the original ordered collision walk.
    pub result: CastResult,
}

impl<'a> TerrainHeightSamples<'a> {
    /// Borrow the complete bordered grid after checking its dimensions and length.
    pub fn new(samples: &'a [u8], width: i32, height: i32, border: i32) -> Result<Self, String> {
        let len = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)));
        // Leave room for the source overhang, expanded cells and index border.
        if width <= 0
            || height <= 0
            || border < 0
            || width
                .checked_add(border)
                .and_then(|n| n.checked_add(border))
                .and_then(|n| n.checked_add(132))
                .is_none()
            || height
                .checked_add(border)
                .and_then(|n| n.checked_add(border))
                .and_then(|n| n.checked_add(132))
                .is_none()
            || len != Some(samples.len())
        {
            return Err("invalid terrain ray byte grid dimensions/border/sample count".into());
        }
        Ok(Self {
            samples,
            width,
            height,
            border,
        })
    }

    fn clipped_height(self, x: i32, y: i32) -> i32 {
        let x = x.clamp(0, self.width - 1) as usize;
        let y = y.clamp(0, self.height - 1) as usize;
        self.samples[y * self.width as usize + x] as i32
    }

    /// The finite source Cast_Ray operation. A malformed grid/ray is an error,
    /// distinct from a valid ray that misses the receiving terrain.
    pub fn cast_ray(self, start: Vec3, end: Vec3) -> Result<TerrainRayCast, String> {
        let displacement = end - start;
        if !start.is_finite() || !end.is_finite() || !displacement.is_finite() {
            return Err("nonfinite terrain ray segment".into());
        }
        let reverse_displacement = start - end;
        let overhang = 64 + self.border;
        let mut bounds = AABoxClass::from_min_max(
            Vec3::new(
                -MAP_XY_FACTOR * overhang as f32,
                -MAP_XY_FACTOR * overhang as f32,
                -MAP_XY_FACTOR,
            ),
            Vec3::new(
                MAP_XY_FACTOR * (self.width + overhang) as f32,
                MAP_XY_FACTOR * (self.height + overhang) as f32,
                MAP_HEIGHT_SCALE * 255. + MAP_XY_FACTOR,
            ),
        );
        let mut p0 = start;
        let mut p1 = end;
        let mut cells = [0_i32; 4];
        for pass in 0..3 {
            let mut clipping = CastResult {
                compute_contact_point: true,
                ..Default::default()
            };
            if cast_aabox(
                start,
                displacement,
                bounds.center,
                bounds.extent,
                &mut clipping,
            ) {
                if !clipping.start_bad {
                    p0 = clipping.contact_point;
                }
                clipping.fraction = 1.;
                clipping.start_bad = false;
                if cast_aabox(
                    end,
                    reverse_displacement,
                    bounds.center,
                    bounds.extent,
                    &mut clipping,
                ) && !clipping.start_bad
                {
                    p1 = clipping.contact_point;
                }
            } else {
                if pass == 0 {
                    return Ok(TerrainRayCast {
                        hit: false,
                        result: CastResult::default(),
                    });
                }
                break;
            }
            let (x0, x1) = if p0.x > p1.x {
                (p1.x, p0.x)
            } else {
                (p0.x, p1.x)
            };
            let (y0, y1) = if p0.y > p1.y {
                (p1.y, p0.y)
            } else {
                (p0.y, p1.y)
            };
            cells = [
                source_height_cell_floor(x0 / MAP_XY_FACTOR)?,
                source_ceil(x1 / MAP_XY_FACTOR)?,
                source_height_cell_floor(y0 / MAP_XY_FACTOR)?,
                source_ceil(y1 / MAP_XY_FACTOR)?,
            ];
            let [sx, ex, sy, ey] = cells;
            let mut minimum = 255;
            let mut maximum = 0;
            for y in sy..=ey {
                for x in sx..=ex {
                    let value = self.clipped_height(x + self.border, y + self.border);
                    minimum = minimum.min(value);
                    maximum = maximum.max(value);
                }
            }
            bounds = AABoxClass::from_min_max(
                Vec3::new(
                    MAP_XY_FACTOR * (sx - 1) as f32,
                    MAP_XY_FACTOR * (sy - 1) as f32,
                    MAP_HEIGHT_SCALE * (minimum - 1) as f32,
                ),
                Vec3::new(
                    MAP_XY_FACTOR * (ex + 1) as f32,
                    MAP_XY_FACTOR * (ey + 1) as f32,
                    MAP_HEIGHT_SCALE * (maximum + 1) as f32,
                ),
            );
        }
        let [sx, ex, sy, ey] = cells.map(|n| n + self.border);
        let mut result = CastResult {
            compute_contact_point: true,
            ..Default::default()
        };
        let mut hit = false;
        for offset in [1, 3] {
            for y in (sy - offset)..=(ey + offset) {
                for x in (sx - offset)..=(ex + offset) {
                    let point = |x: i32, y: i32| {
                        Vec3::new(
                            MAP_XY_FACTOR * (x - self.border) as f32,
                            MAP_XY_FACTOR * (y - self.border) as f32,
                            MAP_HEIGHT_SCALE * self.clipped_height(x, y) as f32,
                        )
                    };
                    let p0 = point(x, y);
                    let p1 = point(x + 1, y);
                    let p2 = point(x + 1, y + 1);
                    let p3 = point(x, y + 1);
                    // Preserve the source logical OR: after the first hit no
                    // later triangle collision is called, despite the comment
                    // in C++ suggesting that a closer hit might be considered.
                    let bottom = [p0, p1, p2];
                    hit = hit
                        || cast_triangle(
                            start,
                            displacement,
                            &bottom,
                            triangle_normal(&bottom),
                            &mut result,
                        );
                    if result.start_bad {
                        return Ok(TerrainRayCast { hit: true, result });
                    }
                    let top = [p2, p3, p0];
                    hit = hit
                        || cast_triangle(
                            start,
                            displacement,
                            &top,
                            triangle_normal(&top),
                            &mut result,
                        );
                    if hit {
                        result.surface_type = 13;
                    }
                }
            }
        }
        Ok(TerrainRayCast { hit, result })
    }
}

// BaseType.h's fast_float_floor/ceil subtract/add the preceding f32 of 1
// before truncation. In particular, negative exact integers need this original
// operation, not mathematical floor. Integer conversion follows finite PC24
// source inputs, with explicit rejection outside Rust's checked index domain.
fn source_integer(value: f32) -> Result<i32, String> {
    if !value.is_finite() || value <= i32::MIN as f32 + 256. || value >= i32::MAX as f32 - 256. {
        return Err("terrain ray cell coordinate exceeds checked index domain".into());
    }
    Ok(value.trunc() as i32)
}
/// Original BaseHeightMap FAST_REAL_FLOOR in its checked Int domain.
pub fn source_height_cell_floor(value: f32) -> Result<i32, String> {
    source_integer(if value.is_sign_negative() {
        value - f32::from_bits(0x3f7fffff)
    } else {
        value
    })
}
fn source_ceil(value: f32) -> Result<i32, String> {
    source_integer(if !value.is_sign_negative() {
        value + f32::from_bits(0x3f7fffff)
    } else {
        value
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_fast_cell_conversion_preserves_negative_integer_and_signed_zero_cases() {
        assert_eq!(source_height_cell_floor(-1.).unwrap(), -2);
        assert_eq!(source_ceil(1.).unwrap(), 2);
        assert_eq!(source_height_cell_floor(-0.).unwrap(), 0);
        assert_eq!(source_ceil(0.).unwrap(), 0);
        assert_eq!(source_height_cell_floor(-1.25).unwrap(), -2);
        assert_eq!(source_ceil(1.25).unwrap(), 2);
    }
}
