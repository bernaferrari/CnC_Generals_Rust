//! Polygon trigger system for script areas
//! Matches C++ PolygonTrigger.h/PolygonTrigger.cpp

use crate::common::ascii_string::AsciiString;
use crate::common::system::geometry::{ICoord2D as BoundsPoint, IRegion2D};
use crate::common::system::{Snapshotable, Xfer, XferMode};
use generals_game_domain::polygons::TriggerArea;
use glam::{IVec2 as ICoord2D, IVec3 as ICoord3D, Vec2 as Coord2D, Vec3 as Coord3D};
use std::sync::{Arc, OnceLock};

mod map_chunk;
pub use map_chunk::{PolygonTriggerList, decode_polygon_triggers};

/// Polygon trigger identifier.
pub type PolygonTriggerId = i32;

/// Water handle for polygon water areas (matches C++ WaterHandle).
#[derive(Debug, Clone, Copy)]
pub struct WaterHandle {
    polygon_id: PolygonTriggerId,
}

impl WaterHandle {
    pub fn new(polygon_id: PolygonTriggerId) -> Self {
        Self { polygon_id }
    }

    pub fn get_polygon_id(&self) -> PolygonTriggerId {
        self.polygon_id
    }
}

/// Polygon trigger structure
/// Matches C++ PolygonTrigger class from PolygonTrigger.h
#[derive(Debug, Clone)]
pub struct PolygonTrigger {
    id: PolygonTriggerId,
    trigger_name: AsciiString,
    layer_name: AsciiString,
    points: Vec<ICoord3D>,
    bounds: IRegion2D,
    radius: f32,
    bounds_needs_update: bool,
    axis_aligned_rectangle: bool,
    scanlines: OnceLock<Option<Arc<PolygonScanlines>>>,
    export_with_scripts: bool,
    is_water_area: bool,
    is_river: bool,
    river_start: i32,
    should_render: bool,
    selected: bool,
}

impl TriggerArea for PolygonTrigger {
    fn trigger_id(&self) -> i32 {
        self.get_id()
    }

    fn trigger_name(&self) -> &str {
        self.get_trigger_name().as_str()
    }

    fn trigger_bounds(&self) -> Option<([i32; 2], [i32; 2])> {
        let bounds = self.get_bounds();
        Some(([bounds.lo.x, bounds.lo.y], [bounds.hi.x, bounds.hi.y]))
    }

    fn contains_trigger_point(&self, x: i32, y: i32) -> bool {
        self.point_in_trigger_int(&ICoord3D::new(x, y, 0))
    }
}

impl PolygonTrigger {
    pub fn new(id: PolygonTriggerId, name: AsciiString, points: Vec<ICoord3D>) -> Self {
        let mut trigger = Self {
            id,
            trigger_name: name,
            layer_name: AsciiString::new(),
            points,
            bounds: IRegion2D::default(),
            radius: 0.0,
            bounds_needs_update: true,
            axis_aligned_rectangle: false,
            scanlines: OnceLock::new(),
            export_with_scripts: false,
            is_water_area: false,
            is_river: false,
            river_start: 0,
            should_render: true,
            selected: false,
        };
        trigger.update_bounds();
        trigger
    }

    pub fn get_id(&self) -> PolygonTriggerId {
        self.id
    }

    pub fn get_trigger_name(&self) -> &AsciiString {
        &self.trigger_name
    }

    /// C++ compares `PolygonTrigger*` to the same list node.
    /// Rust stores value clones, so the stable handle is the list id.
    pub fn same_list_node(&self, other: &PolygonTrigger) -> bool {
        if self.id != 0 && other.id != 0 {
            self.id == other.id
        } else {
            self.trigger_name == other.trigger_name
        }
    }

    pub fn set_trigger_name(&mut self, name: AsciiString) {
        self.trigger_name = name;
    }

    pub fn get_layer_name(&self) -> &AsciiString {
        &self.layer_name
    }

    pub fn set_layer_name(&mut self, name: AsciiString) {
        self.layer_name = name;
    }

    pub fn set_should_render(&mut self, toggle: bool) {
        self.should_render = toggle;
    }

    pub fn get_should_render(&self) -> bool {
        self.should_render
    }

    pub fn set_selected(&mut self, toggle: bool) {
        self.selected = toggle;
    }

    pub fn get_selected(&self) -> bool {
        self.selected
    }

    pub fn do_export_with_scripts(&self) -> bool {
        self.export_with_scripts
    }

    pub fn set_do_export_with_scripts(&mut self, val: bool) {
        self.export_with_scripts = val;
    }

    pub fn is_water_area(&self) -> bool {
        self.is_water_area
    }

    pub fn set_water_area(&mut self, val: bool) {
        self.is_water_area = val;
    }

    pub fn is_river(&self) -> bool {
        self.is_river
    }

    pub fn set_river(&mut self, val: bool) {
        self.is_river = val;
    }

    pub fn get_river_start(&self) -> i32 {
        self.river_start
    }

    pub fn set_river_start(&mut self, val: i32) {
        self.river_start = val;
    }

    pub fn get_num_points(&self) -> i32 {
        self.points.len() as i32
    }

    pub fn get_point(&self, ndx: i32) -> Option<&ICoord3D> {
        if self.points.is_empty() {
            return None;
        }
        let mut index = ndx;
        if index < 0 {
            index = 0;
        }
        if index as usize >= self.points.len() {
            index = (self.points.len() - 1) as i32;
        }
        self.points.get(index as usize)
    }

    pub fn add_point(&mut self, point: ICoord3D) {
        self.points.push(point);
        self.update_bounds();
    }

    pub fn set_point(&mut self, point: ICoord3D, ndx: i32) {
        if ndx < 0 {
            return;
        }
        let ndx = ndx as usize;
        if ndx == self.points.len() {
            self.add_point(point);
            return;
        }
        if ndx > self.points.len() {
            return;
        }
        self.points[ndx] = point;
        self.update_bounds();
    }

    pub fn insert_point(&mut self, point: ICoord3D, ndx: i32) {
        if ndx < 0 {
            return;
        }
        let ndx = ndx as usize;
        if ndx == self.points.len() {
            self.add_point(point);
            return;
        }
        if ndx > self.points.len() {
            return;
        }
        self.points.insert(ndx, point);
        self.update_bounds();
    }

    pub fn delete_point(&mut self, ndx: i32) {
        if ndx < 0 {
            return;
        }
        let ndx = ndx as usize;
        if ndx >= self.points.len() {
            return;
        }
        self.points.remove(ndx);
        self.update_bounds();
    }

    /// Return the center with its height sampled from the receiving terrain.
    pub fn get_center_point(&self, ground_height: impl FnOnce(f32, f32) -> f32) -> Coord3D {
        let bounds = self.get_bounds();
        let center_x = (bounds.lo.x + bounds.hi.x) as f32 / 2.0;
        let center_y = (bounds.lo.y + bounds.hi.y) as f32 / 2.0;
        Coord3D::new(center_x, center_y, ground_height(center_x, center_y))
    }

    pub fn get_radius(&self) -> f32 {
        self.get_cached_radius()
    }

    pub fn get_bounds(&self) -> IRegion2D {
        if self.bounds_needs_update {
            return compute_bounds(&self.points).0;
        }
        self.bounds
    }

    pub fn get_bounds_min(&self) -> ICoord2D {
        let point = self.get_bounds().lo;
        ICoord2D::new(point.x, point.y)
    }

    pub fn get_bounds_max(&self) -> ICoord2D {
        let point = self.get_bounds().hi;
        ICoord2D::new(point.x, point.y)
    }

    pub fn get_water_handle(&self) -> Option<WaterHandle> {
        if self.is_water_area {
            Some(WaterHandle::new(self.id))
        } else {
            None
        }
    }

    pub fn is_valid(&self) -> bool {
        !self.points.is_empty()
    }

    /// Check if a point is inside the trigger area
    /// Matches C++ pointInTrigger using ray casting algorithm
    pub fn point_in_trigger(&self, point: &Coord2D) -> bool {
        let point = ICoord3D::new(point.x as i32, point.y as i32, 0);
        self.point_in_trigger_int(&point)
    }

    pub fn point_in_trigger_int(&self, point: &ICoord3D) -> bool {
        let bounds = self.get_bounds();
        if point.x < bounds.lo.x {
            return false;
        }
        if point.y < bounds.lo.y {
            return false;
        }
        if point.x > bounds.hi.x {
            return false;
        }
        if point.y > bounds.hi.y {
            return false;
        }

        if self.axis_aligned_rectangle && !self.bounds_needs_update {
            // The original ray includes the right/top edges and excludes the
            // left/bottom edges. The outer bounds check already handled the highs.
            return point.x > bounds.lo.x && point.y > bounds.lo.y;
        }
        if self.points.len() >= 12 {
            if let Some(scanlines) = self.scanlines.get_or_init(|| {
                PolygonScanlines::build(&self.points, bounds).map(Arc::new)
            }) {
                return scanlines.contains(point);
            }
        }
        self.crosses_odd_number_of_edges(point)
    }

    fn crosses_odd_number_of_edges(&self, point: &ICoord3D) -> bool {
        let mut inside = false;
        let num_points = self.points.len();
        for i in 0..num_points {
            let pt1 = self.points[i];
            let pt2 = if i == num_points - 1 {
                self.points[0]
            } else {
                self.points[i + 1]
            };

            if pt1.y == pt2.y {
                continue;
            }
            if pt1.y < point.y && pt2.y < point.y {
                continue;
            }
            if pt1.y >= point.y && pt2.y >= point.y {
                continue;
            }
            if pt1.x < point.x && pt2.x < point.x {
                continue;
            }

            let dy = pt2.y - pt1.y;
            let dx = pt2.x - pt1.x;
            let intersection_x =
                pt1.x as f32 + (dx as f32 * (point.y - pt1.y) as f32) / (dy as f32);
            if intersection_x >= point.x as f32 {
                inside = !inside;
            }
        }

        inside
    }

    fn get_cached_radius(&self) -> f32 {
        if self.bounds_needs_update {
            return compute_bounds(&self.points).1;
        }
        self.radius
    }

    fn update_bounds(&mut self) {
        self.scanlines.take();
        let (bounds, radius) = compute_bounds(&self.points);
        self.bounds = bounds;
        self.radius = radius;
        self.axis_aligned_rectangle = is_axis_aligned_rectangle(&self.points, bounds);
        self.bounds_needs_update = false;
    }
}

/// Store the sorted integer X values at which the edges stop crossing the ray
/// on each scanline. Counting the remaining crossings gives the same parity.
#[derive(Debug)]
struct PolygonScanlines {
    first_y: i32,
    row_ends: Vec<usize>,
    crossings: Vec<i32>,
}

impl PolygonScanlines {
    fn build(points: &[ICoord3D], bounds: IRegion2D) -> Option<Self> {
        const EXACT_INTEGER: i32 = 1 << 24;
        const MAX_ROWS: i32 = 16_384;
        const MAX_CROSSINGS: usize = 262_144;
        let row_count = bounds.hi.y.checked_sub(bounds.lo.y)?;
        if !(1..=MAX_ROWS).contains(&row_count)
            || bounds.lo.x < -EXACT_INTEGER
            || bounds.hi.x > EXACT_INTEGER
            || points.iter().any(|point| {
                !(-EXACT_INTEGER..=EXACT_INTEGER).contains(&point.x)
                    || !(bounds.lo.y..=bounds.hi.y).contains(&point.y)
            })
        {
            return None;
        }

        let edges = || points.iter().zip(points.iter().cycle().skip(1));
        let mut crossing_count = 0;
        for (a, b) in edges() {
            crossing_count += a.y.abs_diff(b.y) as usize;
            if crossing_count > MAX_CROSSINGS {
                return None;
            }
        }
        let first_y = bounds.lo.y + 1;
        let mut rows = vec![Vec::new(); row_count as usize];
        for (a, b) in edges() {
            let dy = b.y - a.y;
            if dy == 0 {
                continue;
            }
            let dx = b.x - a.x;
            for y in (a.y.min(b.y) + 1)..=a.y.max(b.y) {
                let intersection = a.x as f32 + (dx as f32 * (y - a.y) as f32) / dy as f32;
                // Keep the original integer endpoint comparison as well as
                // the floating-point intersection comparison.
                let last_x = (intersection.floor() as i32).min(a.x.max(b.x));
                rows[(y - first_y) as usize].push(last_x);
            }
        }
        let mut crossings = Vec::with_capacity(crossing_count);
        let mut row_ends = Vec::with_capacity(rows.len() + 1);
        row_ends.push(0);
        for mut row in rows {
            row.sort_unstable();
            crossings.extend(row);
            row_ends.push(crossings.len());
        }
        Some(Self {
            first_y,
            row_ends,
            crossings,
        })
    }

    fn contains(&self, point: &ICoord3D) -> bool {
        if point.y < self.first_y {
            return false;
        }
        let row = (point.y - self.first_y) as usize;
        let crossings = &self.crossings[self.row_ends[row]..self.row_ends[row + 1]];
        (crossings.len() - crossings.partition_point(|&x| x < point.x)) % 2 != 0
    }
}

fn is_axis_aligned_rectangle(points: &[ICoord3D], bounds: IRegion2D) -> bool {
    let same_xy = |a: &ICoord3D, b: &ICoord3D| a.x == b.x && a.y == b.y;
    let points = match points {
        [first, _, _, _, last] if same_xy(first, last) => &points[..4],
        [_, _, _, _] => points,
        _ => return false,
    };
    if bounds.lo.x == bounds.hi.x || bounds.lo.y == bounds.hi.y
        || bounds.hi.y.checked_sub(bounds.lo.y).is_none()
    {
        return false;
    }

    let mut corners = 0u8;
    for (index, point) in points.iter().enumerate() {
        let on_left = point.x == bounds.lo.x;
        let on_bottom = point.y == bounds.lo.y;
        if !(on_left || point.x == bounds.hi.x) || !(on_bottom || point.y == bounds.hi.y) {
            return false;
        }
        let other = &points[(index + 1) % 4];
        if (point.x == other.x) == (point.y == other.y) {
            return false;
        }
        let corner = u8::from(on_left) + (u8::from(on_bottom) << 1);
        corners |= 1 << corner;
    }
    corners == 0b1111
}

impl Snapshotable for PolygonTrigger {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        let _ = xfer.xfer_version(&mut version, 1);
        let mut v = self.points.len() as i32;
        let _ = xfer.xfer_int(&mut v);
        for pt in &self.points {
            let mut px = pt.x;
            let _ = xfer.xfer_int(&mut px);
            let mut py = pt.y;
            let _ = xfer.xfer_int(&mut py);
            let mut pz = pt.z;
            let _ = xfer.xfer_int(&mut pz);
        }
        let mut v = self.bounds.lo.x;
        let _ = xfer.xfer_int(&mut v);
        let mut v = self.bounds.lo.y;
        let _ = xfer.xfer_int(&mut v);
        let mut v = self.bounds.hi.x;
        let _ = xfer.xfer_int(&mut v);
        let mut v = self.bounds.hi.y;
        let _ = xfer.xfer_int(&mut v);
        let mut v = self.radius;
        let _ = xfer.xfer_real(&mut v);
        let mut v = self.bounds_needs_update;
        let _ = xfer.xfer_bool(&mut v);
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 1;
        let _ = xfer.xfer_version(&mut version, 1);

        let mut num_points = self.points.len() as i32;
        let _ = xfer.xfer_int(&mut num_points);

        let loading = xfer.get_xfer_mode() == XferMode::Load;
        if loading {
            self.scanlines.take();
            self.points.clear();
            self.points.reserve(num_points.max(0) as usize);
        }

        for index in 0..num_points {
            let mut point = if loading {
                ICoord3D::ZERO
            } else {
                self.points[index as usize]
            };
            let _ = xfer.xfer_int(&mut point.x);
            let _ = xfer.xfer_int(&mut point.y);
            let _ = xfer.xfer_int(&mut point.z);
            if loading {
                self.points.push(point);
            }
        }

        let mut bounds = self.bounds;
        let _ = xfer.xfer_int(&mut bounds.lo.x);
        let _ = xfer.xfer_int(&mut bounds.lo.y);
        let _ = xfer.xfer_int(&mut bounds.hi.x);
        let _ = xfer.xfer_int(&mut bounds.hi.y);
        self.bounds = bounds;

        let _ = xfer.xfer_real(&mut self.radius);
        let _ = xfer.xfer_bool(&mut self.bounds_needs_update);

        if loading {
            if self.bounds_needs_update {
                self.update_bounds();
            } else {
                self.axis_aligned_rectangle = is_axis_aligned_rectangle(&self.points, self.bounds);
            }
        }
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

fn compute_bounds(points: &[ICoord3D]) -> (IRegion2D, f32) {
    let big = 0x7ffff0;
    let mut bounds = IRegion2D::new(BoundsPoint::new(big, big), BoundsPoint::new(-big, -big));
    for point in points {
        if point.x < bounds.lo.x {
            bounds.lo.x = point.x;
        }
        if point.y < bounds.lo.y {
            bounds.lo.y = point.y;
        }
        if point.x > bounds.hi.x {
            bounds.hi.x = point.x;
        }
        if point.y > bounds.hi.y {
            bounds.hi.y = point.y;
        }
    }
    let half_width = (bounds.hi.x - bounds.lo.x) as f32 / 2.0;
    let half_height = (bounds.hi.y + bounds.lo.y) as f32 / 2.0;
    let radius = (half_height * half_height + half_width * half_width).sqrt();
    (bounds, radius)
}

#[cfg(test)]
mod trigger_enter_exit_tests {
    use super::*;

    #[test]
    fn rectangle_cutoff_matches_original_ray_across_every_edge() {
        let point = |x, y| ICoord3D::new(x, y, 0);
        let corners = [point(-6, -3), point(-6, 4), point(8, 4), point(8, -3)];
        for points in [
            corners.to_vec(),
            corners.into_iter().rev().collect(),
            corners.into_iter().chain([corners[0]]).collect(),
        ] {
            let trigger = PolygonTrigger::new(17, "Perimeter".into(), points);
            assert!(trigger.axis_aligned_rectangle);
            for x in -6..=8 {
                for y in -3..=4 {
                    let at = point(x, y);
                    assert_eq!(trigger.point_in_trigger_int(&at), trigger.crosses_odd_number_of_edges(&at));
                }
            }
        }
        let bow = PolygonTrigger::new(18, "BowTie".into(), [corners[0], corners[2], corners[1], corners[3]].to_vec());
        assert!(!bow.axis_aligned_rectangle);
    }

    #[test]
    fn polygon_scanlines_match_the_ray_and_refresh_after_edits_and_load() {
        use crate::common::system::{xfer_load::XferLoad, xfer_save::XferSave};
        use std::io::Cursor;

        let points = [
            (-24, -16), (14, -16), (24, -7), (8, -1), (23, 8), (6, 17),
            (-2, 12), (-11, 17), (-24, 8), (-7, -1), (-24, -7), (-24, -16),
        ].map(|(x, y)| ICoord3D::new(x, y, 5));
        let assert_matches_ray = |trigger: &PolygonTrigger| {
            let bounds = trigger.get_bounds();
            for y in bounds.lo.y..=bounds.hi.y {
                for x in bounds.lo.x..=bounds.hi.x {
                    let point = ICoord3D::new(x, y, 0);
                    assert_eq!(
                        trigger.point_in_trigger_int(&point),
                        trigger.crosses_odd_number_of_edges(&point),
                        "at {point:?}",
                    );
                }
            }
            assert!(trigger.scanlines.get().is_some_and(Option::is_some));
        };

        let mut trigger = PolygonTrigger::new(21, "River".into(), points.to_vec());
        assert_matches_ray(&trigger);
        let mut receiver = trigger.clone();
        trigger.set_point(ICoord3D::new(-19, 10, 2), 2);
        assert_matches_ray(&trigger);
        assert_matches_ray(&receiver);

        let mut bytes = Vec::new();
        trigger.xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1)).unwrap();
        receiver.xfer(&mut XferLoad::new(Cursor::new(bytes), 1)).unwrap();
        assert_matches_ray(&receiver);
        assert_eq!(trigger.get_point(2), receiver.get_point(2));

        let reverse = PolygonTrigger::new(22, "Reverse".into(), points.into_iter().rev().collect());
        assert_matches_ray(&reverse);
    }

    fn square(id: PolygonTriggerId, name: &str) -> PolygonTrigger {
        PolygonTrigger::new(
            id,
            AsciiString::from(name),
            vec![
                ICoord3D::new(0, 0, 0),
                ICoord3D::new(10, 0, 0),
                ICoord3D::new(10, 10, 0),
                ICoord3D::new(0, 10, 0),
            ],
        )
    }

    #[test]
    fn loading_a_polygon_recomputes_the_rectangle_classification() {
        use crate::common::system::{xfer_load::XferLoad, xfer_save::XferSave};
        use std::io::Cursor;

        let mut triangle = PolygonTrigger::new(1, "Triangle".into(), vec![
            ICoord3D::new(0, 0, 0),
            ICoord3D::new(10, 0, 0),
            ICoord3D::new(0, 10, 0),
        ]);
        let probe = ICoord3D::new(9, 9, 0);
        assert!(!triangle.point_in_trigger_int(&probe));

        let mut bytes = Vec::new();
        triangle.xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1)).unwrap();
        let mut receiving = square(1, "Square");
        assert!(receiving.point_in_trigger_int(&probe));
        receiving.xfer(&mut XferLoad::new(Cursor::new(bytes), 1)).unwrap();
        assert!(!receiving.point_in_trigger_int(&probe));
    }

    #[test]
    fn exit_classification_uses_old_ipos_not_new() {
        let trigger = square(1, "Area");
        let old_i_pos = ICoord3D::new(5, 5, 0);
        let new_i_pos = ICoord3D::new(15, 15, 0);
        assert!(
            trigger.point_in_trigger_int(&old_i_pos),
            "old cell is inside; C++ Object.cpp:2599 exits from this cell"
        );
        assert!(
            !trigger.point_in_trigger_int(&new_i_pos),
            "new cell is outside"
        );
    }

    #[test]
    fn never_tracked_polygon_can_still_be_entered() {
        let trigger = square(2, "Untracked");
        let new_i_pos = ICoord3D::new(5, 5, 0);
        assert!(
            trigger.point_in_trigger_int(&new_i_pos),
            "C++ Object.cpp:2615 walks every PolygonTrigger, including never-tracked ones"
        );
    }

    #[test]
    fn same_list_node_matches_cloned_trigger_not_pointer() {
        // C++ Object.cpp:2526 `m_triggerInfo[i].pTrigger == pTrigger`
        let a = square(7, "Zone");
        let b = square(7, "Zone");
        assert!(a.same_list_node(&b));
        assert!(!a.same_list_node(&square(8, "Zone")));
    }
}
