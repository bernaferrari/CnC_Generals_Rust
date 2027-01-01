//! Host-side C++ `PartitionData` COI stamping (XZ world, Y-up).
//!
//! Real maps supply their admitted origin, dimensions and cell size.
//! Forty-unit wrappers serve the existing standalone component fixtures.
use game_engine::base_type::{real_to_int_ceil, real_to_int_floor};
use generals_game_domain::math::PortableMath as _;
use generals_game_domain::object_status::ObjectShroudStatus;

/// Matches `Main/src/game_logic/partition_manager.rs::PARTITION_CELL_SIZE_RESIDUAL`.
pub const PARTITION_CELL_SIZE_RESIDUAL: f32 = 40.0;

/// Host geometry used to stamp COI cells. Angle is yaw about Y (radians).
#[derive(Debug, Clone, Copy)]
pub struct HostPartitionFootprint {
    pub major_radius: f32,
    pub minor_radius: f32,
    pub angle: f32,
    pub is_small: bool,
    pub is_box: bool,
}

impl HostPartitionFootprint {
    pub fn small_circle(radius: f32) -> Self {
        Self {
            major_radius: radius.max(0.0),
            minor_radius: radius.max(0.0),
            angle: 0.0,
            is_small: true,
            is_box: false,
        }
    }
}

/// C++ `worldToCell` on the host XZ plane.
#[inline]
pub fn world_to_cell(x: f32, z: f32) -> (i32, i32) {
    world_to_cell_at_size([0.0, 0.0], PARTITION_CELL_SIZE_RESIDUAL, x, z)
}

#[inline]
fn world_to_cell_at_size(origin: [f32; 2], s: f32, x: f32, z: f32) -> (i32, i32) {
    (
        // C++ PartitionManager.h:1508-1509 REAL_TO_INT_FLOOR.
        real_to_int_floor((x - origin[0]) * (1.0_f64 / f64::from(s)) as f32),
        real_to_int_floor((z - origin[1]) * (1.0_f64 / f64::from(s)) as f32),
    )
}

#[inline]
pub fn world_to_cell_dist(world: f32) -> i32 {
    // C++ PartitionManager.h:1515 REAL_TO_INT_CEIL(w * m_cellSizeInv).
    real_to_int_ceil(world * (1.0_f64 / f64::from(PARTITION_CELL_SIZE_RESIDUAL)) as f32)
}

/// C++ `PartitionData::updateCellsTouched` for a host object.
pub fn cells_touched_for_footprint(x: f32, z: f32, fp: HostPartitionFootprint) -> Vec<(i32, i32)> {
    cells_touched_for_footprint_at_origin([0.0, 0.0], x, z, fp)
}

/// C++ worldToCell subtracts the driving map origin at each conversion, after
/// the footprint's world-space corner/rotation arithmetic has completed.
pub fn cells_touched_for_footprint_at_origin(
    origin: [f32; 2],
    x: f32,
    z: f32,
    fp: HostPartitionFootprint,
) -> Vec<(i32, i32)> {
    if fp.is_small {
        do_small_fill_at_origin(origin, x, z, fp.major_radius)
    } else if fp.is_box {
        do_rect_fill_at_origin(origin, x, z, fp.major_radius, fp.minor_radius, fp.angle)
    } else {
        do_circle_fill_at_origin(origin, x, z, fp.major_radius)
    }
}

pub fn do_small_fill(center_x: f32, center_z: f32, radius: f32) -> Vec<(i32, i32)> {
    do_small_fill_at_origin([0.0, 0.0], center_x, center_z, radius)
}

fn do_small_fill_at_origin(
    origin: [f32; 2],
    center_x: f32,
    center_z: f32,
    radius: f32,
) -> Vec<(i32, i32)> {
    collect_footprint(
        origin,
        center_x,
        center_z,
        HostPartitionFootprint::small_circle(radius),
    )
}

pub fn do_circle_fill(center_x: f32, center_z: f32, radius: f32) -> Vec<(i32, i32)> {
    do_circle_fill_at_origin([0.0, 0.0], center_x, center_z, radius)
}

fn do_circle_fill_at_origin(
    origin: [f32; 2],
    center_x: f32,
    center_z: f32,
    radius: f32,
) -> Vec<(i32, i32)> {
    collect_footprint(
        origin,
        center_x,
        center_z,
        HostPartitionFootprint {
            major_radius: radius,
            minor_radius: radius,
            angle: 0.0,
            is_small: false,
            is_box: false,
        },
    )
}

pub fn do_rect_fill(
    center_x: f32,
    center_z: f32,
    halfsize_x: f32,
    halfsize_z: f32,
    angle: f32,
) -> Vec<(i32, i32)> {
    do_rect_fill_at_origin(
        [0.0, 0.0],
        center_x,
        center_z,
        halfsize_x,
        halfsize_z,
        angle,
    )
}

fn do_rect_fill_at_origin(
    origin: [f32; 2],
    center_x: f32,
    center_z: f32,
    halfsize_x: f32,
    halfsize_z: f32,
    angle: f32,
) -> Vec<(i32, i32)> {
    collect_footprint(
        origin,
        center_x,
        center_z,
        HostPartitionFootprint {
            major_radius: halfsize_x,
            minor_radius: halfsize_z,
            angle,
            is_small: false,
            is_box: true,
        },
    )
}

trait FootprintSink {
    fn cell(&mut self, x: i64, z: i64);
    fn span(&mut self, lo: i64, hi: i64, z: i64) {
        for x in lo..=hi {
            self.cell(x, z);
        }
    }
}

#[derive(Default)]
struct FootprintCells {
    cells: Vec<(i32, i32)>,
    seen: std::collections::HashSet<(i32, i32)>,
}

impl FootprintSink for FootprintCells {
    fn cell(&mut self, x: i64, z: i64) {
        // Original cell indices are signed Int. Avoid overflow for invalid
        // off-map inputs; valid original indices retain first-visit order.
        if let (Ok(x), Ok(z)) = (i32::try_from(x), i32::try_from(z)) {
            let key = (x, z);
            // Typical footprints touch a handful of cells: a linear scan is
            // cheaper than hashing every sample. Large footprints switch to
            // the set (seeded with the cells so far) once past the limit.
            if self.seen.is_empty() && self.cells.len() < Self::LINEAR_DEDUP_LIMIT {
                if !self.cells.contains(&key) {
                    self.cells.push(key);
                }
                return;
            }
            if self.seen.is_empty() {
                self.seen.extend(self.cells.iter().copied());
            }
            if self.seen.insert(key) {
                self.cells.push(key);
            }
        }
    }
}

impl FootprintCells {
    const LINEAR_DEDUP_LIMIT: usize = 32;
}

fn collect_footprint(
    origin: [f32; 2],
    x: f32,
    z: f32,
    fp: HostPartitionFootprint,
) -> Vec<(i32, i32)> {
    let mut cells = FootprintCells::default();
    stamp_footprint(origin, PARTITION_CELL_SIZE_RESIDUAL, x, z, fp, &mut cells);
    cells.cells
}

/// Shared original sampler. The sink performs getCellAt admission; circle
/// scanlines can therefore be clipped before enumerating off-map coordinates.
fn stamp_footprint(
    origin: [f32; 2],
    cell_size: f32,
    x: f32,
    z: f32,
    fp: HostPartitionFootprint,
    cells: &mut impl FootprintSink,
) {
    if fp.is_small {
        let radius = fp.major_radius.min(cell_size * 0.5);
        let (x1, z1) = world_to_cell_at_size(origin, cell_size, x - radius, z - radius);
        let (x2, z2) = world_to_cell_at_size(origin, cell_size, x + radius, z + radius);
        for ix in x1 as i64..=x2 as i64 {
            for iz in z1 as i64..=z2 as i64 {
                cells.cell(ix, iz);
            }
        }
    } else if fp.is_box {
        let c = fp.angle.p_cos();
        let s = fp.angle.p_sin();
        let step_size = cell_size * 0.5;
        let ydx = s * step_size;
        let ydy = -c * step_size;
        let xdx = c * step_size;
        let xdy = s * step_size;
        let inv_times_2 = 2.0 / step_size;
        // C++ PartitionManager.cpp:1769-1770 REAL_TO_INT_CEIL.
        let nx = real_to_int_ceil(fp.major_radius * inv_times_2);
        let nz = real_to_int_ceil(fp.minor_radius * inv_times_2);
        if nx <= 0 || nz <= 0 {
            return;
        }
        let mut tl_x = x - fp.major_radius * c - fp.minor_radius * s;
        let mut tl_z = z + fp.minor_radius * c - fp.major_radius * s;
        // CPP PartitionManager.cpp:1781-1799: zero steps produce no COIs.
        for _iz in 0..nz {
            let mut sx = tl_x;
            let mut sz = tl_z;
            for _ix in 0..nx {
                let (ix, iz) = world_to_cell_at_size(origin, cell_size, sx, sz);
                cells.cell(ix as i64, iz as i64);
                sx += xdx;
                sz += xdy;
            }
            tl_x += ydx;
            tl_z += ydy;
        }
    } else {
        let (cx, cz) = world_to_cell_at_size(origin, cell_size, x, z);
        let (cx, cz) = (cx as i64, cz as i64);
        let radius = i64::from(
            real_to_int_ceil(fp.major_radius * ((1.0_f64 / f64::from(cell_size)) as f32)).max(1),
        );
        let mut y = radius - 1;
        let mut dec = 3 - 2 * radius;
        for x in 0..radius {
            cells.span(cx - x, cx + x, cz + y);
            cells.span(cx - x, cx + x, cz - y);
            cells.span(cx - y, cx + y, cz + x);
            cells.span(cx - y, cx + y, cz - x);
            if dec >= 0 {
                dec += (1 - y) << 2;
                y -= 1;
            }
            dec += (x << 2) + 6;
        }
    }
}

mod clipped;
#[cfg(test)]
pub(crate) use clipped::cells_touched_for_footprint_clipped;
pub use clipped::{cells_touched_for_footprint_on_grid, footprint_sample_cost, stamp_grid_into};

/// C++ `PartitionData::getShroudedStatus` cell mix (`PartitionManager.cpp:1615-1674`).
/// Returns `(status, ever_seen)` after applying fogged-enemy / mine / neutral-mobile rules.
pub fn mix_object_shroud_from_cells(
    coi_count: usize,
    shrouded_cells: usize,
    fogged_cells: usize,
    relationship_neutral: bool,
    immobile: bool,
    mine: bool,
    ever_seen: bool,
) -> (ObjectShroudStatus, bool) {
    if coi_count == 0 || shrouded_cells == coi_count {
        return (ObjectShroudStatus::Shrouded, false);
    }
    if shrouded_cells + fogged_cells == coi_count {
        let mut fogged = ObjectShroudStatus::Fogged;
        if relationship_neutral {
            if !immobile {
                fogged = ObjectShroudStatus::Shrouded;
            }
        } else if !(immobile && ever_seen) || mine {
            fogged = ObjectShroudStatus::Shrouded;
        }
        return (fogged, ever_seen);
    }
    if shrouded_cells == 0 && fogged_cells == 0 {
        (ObjectShroudStatus::Clear, true)
    } else {
        (ObjectShroudStatus::PartialClear, true)
    }
}

#[cfg(test)]
mod footprint_tests {
    //! Original PartitionManager.cpp row/sample order and receiving-map bounds.
    use super::*;

    fn shape(major: f32, minor: f32, angle: f32, small: bool, boxed: bool) -> HostPartitionFootprint {
        HostPartitionFootprint {
            major_radius: major,
            minor_radius: minor,
            angle,
            is_small: small,
            is_box: boxed,
        }
    }

    #[test]
    fn clipped_circle_retains_cpp_scanline_first_visit_order() {
        // PartitionManager.cpp:1810–1840 visits each admitted COI in scanline order.
        // BaseType.h's REAL_TO_INT_CEIL makes 79 use two cells and exact 80 use three.
        for (radius, expected) in [
            (79.0, [(0, 1), (0, 0), (1, 0), (1, 1)]),
            (80.0, [(0, 0), (1, 0), (0, 1), (1, 1)]),
        ] {
            assert_eq!(
                cells_touched_for_footprint_clipped(
                    [0.0; 2],
                    [2, 2],
                    20.0,
                    20.0,
                    shape(radius, radius, 0.0, false, false)
                )
                .unwrap(),
                expected,
                "world radius {radius}"
            );
        }
    }

    #[test]
    fn clipped_small_and_box_retain_cpp_edge_admission_order() {
        assert_eq!(
            cells_touched_for_footprint_clipped(
                [0.0; 2],
                [2, 2],
                0.0,
                0.0,
                shape(20.0, 20.0, 0.0, true, false)
            )
            .unwrap(),
            vec![(0, 0)]
        );
        assert_eq!(
            cells_touched_for_footprint_clipped(
                [0.0; 2],
                [2, 2],
                20.0,
                20.0,
                shape(40.0, 40.0, 0.0, false, true)
            )
            .unwrap(),
            vec![(0, 1), (1, 1), (0, 0), (1, 0)]
        );
    }

    #[test]
    fn clipped_rotated_box_applies_map_origin_after_original_corner_arithmetic() {
        assert_eq!(
            cells_touched_for_footprint_clipped(
                [160.0, -320.0],
                [2, 3],
                240.0,
                -240.0,
                shape(25.0, 12.0, 0.25, false, true)
            )
            .unwrap(),
            vec![(1, 2), (1, 1)]
        );
    }

    #[test]
    fn cpp_zero_box_steps_produce_no_cois_even_when_the_center_is_in_bounds() {
        // :1781-1799 has no forced minimum iteration and no centre fallback.
        for (major, minor) in [(0.0, 40.0), (40.0, 0.0), (0.0, 0.0)] {
            let fp = shape(major, minor, 0.25, false, true);
            assert!(cells_touched_for_footprint(80.0, 80.0, fp).is_empty());
            assert!(
                cells_touched_for_footprint_clipped([0.0; 2], [8, 8], 80.0, 80.0, fp)
                    .unwrap()
                    .is_empty()
            );
        }
    }

    #[test]
    fn clipped_large_circle_allocates_only_the_receiving_cells_and_off_map_stamps_nothing() {
        let fp = shape(40_000.0, 40_000.0, 0.0, false, false);
        let mut cells = cells_touched_for_footprint_clipped([0.0; 2], [2, 2], 0.0, 0.0, fp).unwrap();
        cells.sort_unstable();
        assert_eq!(cells, vec![(0, 0), (0, 1), (1, 0), (1, 1)]);
        assert!(
            cells_touched_for_footprint_clipped([0.0; 2], [2, 2], -80_000.0, -80_000.0, fp)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn malformed_or_unsupported_footprints_fail_before_enumeration() {
        for fp in [
            shape(f32::NAN, 1.0, 0.0, false, false),
            shape(1.0, -1.0, 0.0, false, true),
            shape(1.0, 1.0, f32::INFINITY, false, true),
            shape(f32::MAX, f32::MAX, 0.0, false, false),
            shape(12_000.0, 12_000.0, 0.0, false, true),
        ] {
            assert!(cells_touched_for_footprint_clipped([0.0; 2], [2, 2], 0.0, 0.0, fp).is_err());
        }
        assert_eq!(
            footprint_sample_cost(shape(10_240.0, 10_240.0, 0.0, false, true)),
            Ok(1 << 20)
        );
        assert!(
            cells_touched_for_footprint_clipped(
                [0.0; 2],
                [2, 2],
                f32::NAN,
                0.0,
                shape(1.0, 1.0, 0.0, true, false)
            )
            .is_err()
        );
    }

    #[test]
    fn footprint_cells_dedup_keeps_first_visit_order_past_linear_limit() {
        let samples: Vec<(i64, i64)> = (0..3)
            .flat_map(|round| (0..80i64).map(move |i| ((i * 7 + round) % 45, i % 3)))
            .collect();
        let mut cells = FootprintCells::default();
        let mut expected: Vec<(i32, i32)> = Vec::new();
        for &(x, z) in &samples {
            cells.cell(x, z);
            let key = (x as i32, z as i32);
            if !expected.contains(&key) {
                expected.push(key);
            }
        }
        assert!(expected.len() > FootprintCells::LINEAR_DEDUP_LIMIT);
        assert_eq!(cells.cells, expected);
    }
}

#[cfg(test)]
mod mix_tests {
    use super::mix_object_shroud_from_cells;
    use generals_game_domain::object_status::ObjectShroudStatus;

    #[test]
    fn map_origin_is_applied_at_small_circle_and_rotated_box_conversions() {
        use super::*;
        let origin = [160.0, -320.0];
        for (small, boxed) in [(true, false), (false, false), (false, true)] {
            let footprint = HostPartitionFootprint {
                major_radius: 25.0,
                minor_radius: 12.0,
                angle: 0.25,
                is_small: small,
                is_box: boxed,
            };
            assert_eq!(
                cells_touched_for_footprint_at_origin(origin, 180.0, -300.0, footprint),
                cells_touched_for_footprint(20.0, 20.0, footprint)
            );
        }
    }

    #[test]
    fn coi_mix_matches_partition_manager_cpp() {
        // C++ PartitionManager.cpp:1615-1674.
        let (s, seen) = mix_object_shroud_from_cells(4, 4, 0, false, true, false, true);
        assert_eq!(s, ObjectShroudStatus::Shrouded);
        assert!(!seen);

        let (s, seen) = mix_object_shroud_from_cells(4, 0, 0, false, true, false, false);
        assert_eq!(s, ObjectShroudStatus::Clear);
        assert!(seen);

        let (s, seen) = mix_object_shroud_from_cells(4, 1, 0, false, true, false, false);
        assert_eq!(s, ObjectShroudStatus::PartialClear);
        assert!(seen);

        let (s, _) = mix_object_shroud_from_cells(2, 0, 2, true, false, false, false);
        assert_eq!(
            s,
            ObjectShroudStatus::Shrouded,
            "neutral mobile fog → shroud"
        );

        let (s, _) = mix_object_shroud_from_cells(2, 0, 2, false, false, false, false);
        assert_eq!(
            s,
            ObjectShroudStatus::Shrouded,
            "unseen mobile enemy fog → shroud"
        );

        let (s, _) = mix_object_shroud_from_cells(2, 0, 2, false, true, false, true);
        assert_eq!(
            s,
            ObjectShroudStatus::Fogged,
            "seen immobile enemy stays fog ghost"
        );

        let (s, _) = mix_object_shroud_from_cells(2, 0, 2, false, true, true, true);
        assert_eq!(
            s,
            ObjectShroudStatus::Shrouded,
            "KINDOF_MINE never fog-ghosts"
        );
    }
}
