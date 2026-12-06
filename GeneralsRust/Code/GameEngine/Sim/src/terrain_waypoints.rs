//! Authored waypoint roster, links and traversal for the receiving simulation.

use glam::Vec3;
use std::collections::{HashMap, HashSet};

pub type WaypointID = u32;

/// C++ `AIUpdate.cpp`: `enum {WAYPOINT_PATH_LIMIT=1024}`. Caps `link[0]` walks
/// so ShellMapMD 1-link rings (Car_Path) cannot grow an unbounded Vec.
pub const WAYPOINT_PATH_LIMIT: usize = 1024;
/// C++ `W3DView.h`: `enum {MAX_WAYPOINTS=25}` for camera path collection.
pub const CAMERA_WAYPOINT_PATH_LIMIT: usize = 25;

/// C++ WaveGuideUpdate::startMoving WaveGuide1 bind result.
#[derive(Debug, Clone, Copy)]
pub enum WaveGuide1Bind {
    Follow { first: Vec3, last: Vec3, angle: f32 },
    MissingWaypoint,
    InvalidPath,
}

/// Waypoint helper class for waypoint info in terrain logic
#[derive(Debug)]
pub struct Waypoint<Name> {
    /// Unique integer identifier
    id: WaypointID,
    /// Name
    name: Name,
    /// Location
    location: Vec3,
    /// Directed graph of waypoints (up to 8 links)
    links: Vec<WaypointID>,
    /// Path labels for waypoint classification
    path_label1: Name,
    path_label2: Name,
    path_label3: Name,
    /// Whether path is bidirectional
    bi_directional: bool,
}

impl<Name> Waypoint<Name> {
    const MAX_LINKS: usize = 8;

    pub fn new(
        id: WaypointID,
        name: Name,
        location: &Vec3,
        label1: Name,
        label2: Name,
        label3: Name,
        bi_directional: bool,
    ) -> Self {
        Self {
            id,
            name,
            location: *location,
            links: Vec::with_capacity(Self::MAX_LINKS),
            path_label1: label1,
            path_label2: label2,
            path_label3: label3,
            bi_directional,
        }
    }

    pub fn identity(&self) -> WaypointIdentity
    where
        Name: AsRef<str>,
    {
        WaypointIdentity {
            id: self.id,
            labels: [
                self.path_label1.as_ref().to_owned(),
                self.path_label2.as_ref().to_owned(),
                self.path_label3.as_ref().to_owned(),
            ],
        }
    }

    /// Get number of links from this waypoint
    pub fn get_num_links(&self) -> usize {
        self.links.len()
    }

    /// Get the nth directed link
    pub fn get_link(&self, index: usize) -> Option<WaypointID> {
        if index < self.links.len() {
            Some(self.links[index])
        } else {
            None
        }
    }

    /// Get the waypoint's name
    pub fn get_name(&self) -> &Name {
        &self.name
    }

    /// Get the waypoint ID
    pub fn get_id(&self) -> WaypointID {
        self.id
    }

    /// Get the waypoint location
    pub fn get_location(&self) -> &Vec3 {
        &self.location
    }

    /// Get path labels
    pub fn get_path_label1(&self) -> &Name {
        &self.path_label1
    }

    pub fn get_path_label2(&self) -> &Name {
        &self.path_label2
    }

    pub fn get_path_label3(&self) -> &Name {
        &self.path_label3
    }

    /// Get bidirectional flag
    pub fn get_bi_directional(&self) -> bool {
        self.bi_directional
    }

    /// Add a link to another waypoint
    pub fn add_link(&mut self, waypoint: WaypointID) {
        if self.links.len() < Self::MAX_LINKS {
            self.links.push(waypoint);
        }
    }

    pub fn has_link(&self, waypoint: WaypointID) -> bool {
        self.links.iter().any(|id| *id == waypoint)
    }

    /// Set location Z coordinate
    pub fn set_location_z(&mut self, z: f32) {
        self.location.z = z;
    }

    pub fn matches_path_label(&self, label: &str) -> bool
    where
        Name: AsRef<str>,
    {
        self.path_label1.as_ref().eq_ignore_ascii_case(label)
            || self.path_label2.as_ref().eq_ignore_ascii_case(label)
            || self.path_label3.as_ref().eq_ignore_ascii_case(label)
    }
}

/// The first and terminal identities used to publish route completion.
#[derive(Debug)]
pub struct WaypointIdentity {
    pub id: WaypointID,
    pub labels: [String; 3],
}

#[derive(Debug)]
pub struct WaypointRoute {
    pub points: Vec<Vec3>,
    first: WaypointIdentity,
    last: Option<WaypointIdentity>,
}

impl WaypointRoute {
    pub fn start_id(&self) -> WaypointID {
        self.first.id
    }

    pub fn completion(&self, exact: bool) -> Option<&WaypointIdentity> {
        if exact {
            Some(&self.first)
        } else {
            self.last.as_ref()
        }
    }
}

/// Original XYZ points delivered to the receiving camera motion kernel.
pub struct CameraWaypointPath {
    pub points: Vec<Vec3>,
    pub endpoint: Vec3,
}

#[derive(Debug, thiserror::Error)]
pub enum CameraWaypointError {
    #[error("non-finite receiving camera path start")]
    NonfiniteStart,
    #[error("camera waypoint cycle makes no admission progress")]
    Cycle,
    #[error("non-finite receiving camera waypoint")]
    NonfinitePoint,
    #[error("non-finite receiving camera waypoint distance")]
    NonfiniteDistance,
}

/// One roster per loaded terrain. The source pushes onto the front, so a
/// duplicate name or ID resolves to the newest admitted record.
#[derive(Debug)]
pub struct WaypointGraph<Name> {
    rows: Vec<Waypoint<Name>>,
    by_id: HashMap<WaypointID, usize>,
    by_name: HashMap<String, WaypointNameMatches>,
}

#[derive(Debug)]
struct WaypointNameMatches {
    newest: usize,
    oldest: usize,
}

impl<Name> Default for WaypointGraph<Name> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            by_id: HashMap::new(),
            by_name: HashMap::new(),
        }
    }
}

impl<Name: AsRef<str>> WaypointGraph<Name> {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Waypoint<Name>> {
        self.rows.iter().rev()
    }

    /// Follow the authored roster order from an ID, including its first match.
    pub fn iter_from_id(&self, id: WaypointID) -> impl Iterator<Item = &Waypoint<Name>> {
        let end = self.by_id.get(&id).map_or(0, |&index| index + 1);
        self.rows[..end].iter().rev()
    }

    pub fn clear(&mut self) {
        self.rows.clear();
        self.by_id.clear();
        self.by_name.clear();
    }

    pub fn prepend(&mut self, waypoint: Waypoint<Name>) {
        let index = self.rows.len();
        self.by_id.insert(waypoint.id, index);
        self.by_name
            .entry(waypoint.name.as_ref().to_owned())
            .and_modify(|matches| matches.newest = index)
            .or_insert(WaypointNameMatches {
                newest: index,
                oldest: index,
            });
        self.rows.push(waypoint);
    }

    pub fn by_name(&self, name: &str) -> Option<&Waypoint<Name>> {
        self.by_name
            .get(name)
            .map(|matches| &self.rows[matches.newest])
    }

    /// C++ Team home uses the last match in the newest-first roster.
    pub fn oldest_by_name(&self, name: &str) -> Option<&Waypoint<Name>> {
        self.by_name
            .get(name)
            .map(|matches| &self.rows[matches.oldest])
    }

    pub fn by_id(&self, id: WaypointID) -> Option<&Waypoint<Name>> {
        self.by_id.get(&id).map(|&index| &self.rows[index])
    }

    fn by_id_mut(&mut self, id: WaypointID) -> Option<&mut Waypoint<Name>> {
        let index = *self.by_id.get(&id)?;
        Some(&mut self.rows[index])
    }

    pub fn add_link(&mut self, id1: WaypointID, id2: WaypointID) {
        if id1 == id2 {
            return;
        }

        let should_link_back = {
            let Some(way1) = self.by_id_mut(id1) else {
                return;
            };
            if !way1.has_link(id2) {
                way1.add_link(id2);
            }
            way1.get_bi_directional()
        };

        if should_link_back {
            if let Some(way2) = self.by_id_mut(id2) {
                if !way2.has_link(id1) {
                    way2.add_link(id1);
                }
            }
        }
    }

    pub fn closest_on_path(&self, pos: &Vec3, label: &str) -> Option<&Waypoint<Name>> {
        if label.is_empty() {
            return None;
        }

        let mut best: Option<&Waypoint<Name>> = None;
        let mut best_dist_sqr = 0.0;

        for waypoint in self.iter() {
            if waypoint.matches_path_label(label) {
                let dx = waypoint.location.x - pos.x;
                let dy = waypoint.location.y - pos.y;
                let dist_sqr = dx * dx + dy * dy;
                if best.is_none() || dist_sqr < best_dist_sqr {
                    best_dist_sqr = dist_sqr;
                    best = Some(waypoint);
                }
            }
        }

        best
    }

    /// Resample at map finalization. Look up each ID on writeback to preserve
    /// the receiving roster's first-match rule for older malformed maps.
    pub fn resample_ground(&mut self, mut height_at: impl FnMut(f32, f32) -> f32) {
        let heights: Vec<_> = self
            .iter()
            .map(|waypoint| {
                let loc = waypoint.get_location();
                (waypoint.get_id(), height_at(loc.x, loc.y))
            })
            .collect();
        for (id, z) in heights {
            if let Some(waypoint) = self.by_id_mut(id) {
                waypoint.set_location_z(z);
            }
        }
    }

    /// AI paths stop when a link identity repeats or reaches the hop limit.
    pub fn walk_link0_chain<'a>(
        &'a self,
        start: &'a Waypoint<Name>,
        max_hops: usize,
    ) -> Vec<&'a Waypoint<Name>> {
        let mut out = Vec::new();
        let mut visited = HashSet::new();
        let mut current = Some(start);
        let limit = max_hops.max(1);
        while let Some(node) = current {
            if out.len() >= limit || !visited.insert(node.get_id()) {
                break;
            }
            out.push(node);
            current = node.get_link(0).and_then(|id| self.by_id(id));
        }
        out
    }

    /// Follow the first unvisited outgoing link at each step.
    pub fn walk_unvisited_links(&self, start_name: &str, max_points: usize) -> Vec<Vec3> {
        let mut points = Vec::new();
        let mut current = self.by_name(start_name).map(Waypoint::get_id);
        let mut visited = HashSet::new();
        let limit = max_points.max(1);
        while let Some(waypoint) = current.and_then(|id| self.by_id(id)) {
            if points.len() >= limit {
                break;
            }
            visited.insert(waypoint.id);
            points.push(waypoint.location);
            current = waypoint
                .links
                .iter()
                .copied()
                .find(|candidate| !visited.contains(candidate));
        }
        points
    }

    /// AIStates.cpp looks five link-zero legs ahead when computing braking distance.
    /// Closed chains may revisit nodes during those five steps.
    pub fn follow_lookahead_distance(&self, start: &Waypoint<Name>) -> f32 {
        let mut extra = crate::pathfinding::PATHFIND_CELL_SIZE_F / 10.0;
        let mut current = start;
        for _ in 0..5 {
            let Some(next) = current.get_link(0).and_then(|id| self.by_id(id)) else {
                break;
            };
            let delta = next.location - current.location;
            extra += glam::Vec2::new(delta.x, delta.y).length();
            current = next;
        }
        extra
    }

    /// A bounded AI route has a terminal identity only if it reached a null link.
    pub fn route_from(
        &self,
        label: &str,
        position: &Vec3,
        mut project: impl FnMut(Vec3) -> Vec3,
    ) -> Option<WaypointRoute> {
        let start = self.closest_on_path(position, label)?;
        let chain = self.walk_link0_chain(start, WAYPOINT_PATH_LIMIT);
        let first = chain.first()?.identity();
        let last = chain
            .last()
            .filter(|node| node.get_link(0).is_none())
            .map(|node| node.identity());
        let points = chain
            .into_iter()
            .map(|node| project(node.location))
            .collect();
        Some(WaypointRoute {
            points,
            first,
            last,
        })
    }

    /// Camera slots count accepted segments. A circular path can revisit a
    /// node after advancing a slot, while an all-short cycle is invalid.
    pub fn camera_path(
        &self,
        name: &str,
        start: Vec3,
    ) -> Result<Option<CameraWaypointPath>, CameraWaypointError> {
        if !start.is_finite() {
            return Err(CameraWaypointError::NonfiniteStart);
        }
        let Some(first) = self.by_name(name) else {
            return Ok(None);
        };
        let mut current = Some(first);
        let mut points = Vec::new();
        let mut seen = HashSet::new();
        let mut accepted = 1usize; // CPP slot1 is the receiving View position.
        let mut endpoint = start;
        while let Some(node) = current {
            if accepted >= CAMERA_WAYPOINT_PATH_LIMIT {
                break;
            }
            // Revisit is legal after progress. A ring of discarded short nodes
            // cannot finish in C++; reject that malformed input without mutating
            // the receiving camera rather than hanging or imposing a raw-hop cap.
            if !seen.insert((std::ptr::from_ref(node), accepted)) {
                return Err(CameraWaypointError::Cycle);
            }
            let location = node.get_location();
            if !location.is_finite() {
                return Err(CameraWaypointError::NonfinitePoint);
            }
            let candidate = *location;
            let next = node.get_link(0).and_then(|id| self.by_id(id));
            points.push(candidate);
            let dx = candidate.x - endpoint.x;
            let dy = candidate.y - endpoint.y;
            // Match the numeric kernel/WWMath shim: round the squared sum as
            // float before the double sqrt and final float conversion.
            let distance = f64::from(dx * dx + dy * dy).sqrt() as f32;
            if !distance.is_finite() {
                return Err(CameraWaypointError::NonfiniteDistance);
            }
            if distance < crate::terrain::MAP_XY_FACTOR {
                // CPP terminal short segment pushes the final point back into
                // the previous slot; it still determines final terrain height.
                if next.is_none() {
                    endpoint = candidate;
                }
            } else {
                accepted += 1;
                endpoint = candidate;
            }
            current = next;
        }
        Ok(Some(CameraWaypointPath { points, endpoint }))
    }

    /// The special wave route must have a single first link and a finite end.
    pub fn bind_wave_guide1(&self) -> WaveGuide1Bind {
        let Some(waypoint) = self.by_name("WaveGuide1") else {
            return WaveGuide1Bind::MissingWaypoint;
        };
        let mut last = *waypoint.get_location();
        let mut verify = Some(waypoint);
        let mut visited = HashSet::new();
        while let Some(node) = verify {
            if node.get_num_links() > 1 || !visited.insert(std::ptr::from_ref(node)) {
                return WaveGuide1Bind::InvalidPath;
            }
            last = *node.get_location();
            verify = node.get_link(0).and_then(|id| self.by_id(id));
        }
        let Some(next_id) = waypoint.get_link(0) else {
            return WaveGuide1Bind::InvalidPath;
        };
        let Some(next) = self.by_id(next_id) else {
            return WaveGuide1Bind::InvalidPath;
        };
        let angle = (next.get_location().y - waypoint.get_location().y)
            .atan2(next.get_location().x - waypoint.get_location().x);
        WaveGuide1Bind::Follow {
            first: *waypoint.get_location(),
            last,
            angle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_preserve_roster_order_and_exact_first_match() {
        let mut graph = WaypointGraph::default();
        for (id, name, x) in [
            (1, "Start", 1.0),
            (2, "Start", 2.0),
            (1, "start", 3.0),
            (4, "End", 4.0),
        ] {
            graph.prepend(Waypoint::new(
                id,
                name,
                &Vec3::new(x, 0.0, 0.0),
                "",
                "",
                "",
                false,
            ));
        }
        let roster_x: Vec<_> = graph
            .iter()
            .map(|waypoint| waypoint.get_location().x)
            .collect();
        assert_eq!(roster_x, [4.0, 3.0, 2.0, 1.0]);
        assert_eq!(graph.by_name("Start").unwrap().get_id(), 2);
        assert_eq!(graph.oldest_by_name("Start").unwrap().get_id(), 1);
        assert_eq!(graph.by_name("start").unwrap().get_location().x, 3.0);
        assert!(graph.by_name("START").is_none());

        graph.add_link(1, 4);
        let start = graph.by_id(1).unwrap();
        assert_eq!(start.get_location().x, 3.0);
        let roster_ids: Vec<_> = graph.iter_from_id(1).map(Waypoint::get_id).collect();
        let route_ids: Vec<_> = graph
            .walk_link0_chain(start, 4)
            .into_iter()
            .map(Waypoint::get_id)
            .collect();
        assert_eq!(roster_ids, [1, 2, 1]);
        assert_eq!(route_ids, [1, 4]);
        assert!(graph.iter_from_id(99).next().is_none());
        graph.add_link(4, 1);
        graph.add_link(4, 2);
        let positions = graph.walk_unvisited_links("start", 5);
        assert_eq!(
            positions.iter().map(|pos| pos.x).collect::<Vec<_>>(),
            [3.0, 4.0, 2.0]
        );

        graph.clear();
        assert_eq!(graph.iter().len(), 0);
        assert!(graph.by_id(1).is_none());
        assert!(graph.by_name("Start").is_none());
        assert!(graph.oldest_by_name("Start").is_none());
        graph.prepend(Waypoint::new(1, "Start", &Vec3::ZERO, "", "", "", false));
        assert_eq!(graph.by_name("Start").unwrap().get_location(), &Vec3::ZERO);
        assert_eq!(graph.iter_from_id(1).count(), 1);
    }

    #[test]
    fn waveguide_rejects_cycle_and_keeps_other_receiving_roster() {
        let fixture = |cycle| {
            let mut graph = WaypointGraph::default();
            for (id, name, x) in [(1, "WaveGuide1", 0.0), (2, "End", 10.0)] {
                graph.prepend(Waypoint::new(
                    id,
                    name,
                    &Vec3::new(x, 4.0, 7.0),
                    "",
                    "",
                    "",
                    false,
                ));
            }
            graph.add_link(1, 2);
            if cycle {
                graph.add_link(2, 1);
            }
            graph
        };
        let cyclic = fixture(true);
        let finite = fixture(false);
        assert!(matches!(
            cyclic.bind_wave_guide1(),
            WaveGuide1Bind::InvalidPath
        ));
        assert!(
            matches!(finite.bind_wave_guide1(), WaveGuide1Bind::Follow { first, last, angle }
            if first == Vec3::new(0.0, 4.0, 7.0) && last == Vec3::new(10.0, 4.0, 7.0) && angle == 0.0)
        );
    }
}
