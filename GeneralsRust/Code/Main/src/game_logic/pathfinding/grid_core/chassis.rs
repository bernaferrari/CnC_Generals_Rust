//! Swept chassis contacts for steering, pivoting and ground movement.
//! All three paths use the same oriented footprint against grid obstacles.
use super::*;

impl PathfindingGrid {
    /// Continuous separating-axis test between an oriented chassis and the
    /// solid cells it crosses. Path nodes alone cannot catch a grazing flank.
    pub(crate) fn chassis_contact(
        &self,
        from: Vec3,
        to: Vec3,
        forward: glam::Vec2,
        radii: glam::Vec2,
        crush: bool,
    ) -> Option<(Vec3, glam::Vec2)> {
        self.sweep_chassis(from, to, forward, radii, true, |cell| {
            self.blocks_body(cell, crush, [None; 2])
        })
    }

    /// A planned passing lane must be clear even at its start. Only a unit
    /// already touching a wall can use steering's overlap escape rule.
    pub(crate) fn passing_lane_end(
        &self,
        from: Vec3,
        to: Vec3,
        forward: glam::Vec2,
        radii: glam::Vec2,
        crush: bool,
    ) -> Option<Vec3> {
        self.sweep_chassis(from, to, forward, radii, false, |cell| {
            self.blocks_body(cell, crush, [None; 2])
        })
        .map(|(point, _)| point)
    }

    // While steering out, the rear can still overlap the last
    // blocked shoulder cell. Check for new obstructions ahead.
    pub(crate) fn steering_contact(
        &self,
        from: Vec3,
        to: Vec3,
        forward: glam::Vec2,
        radii: glam::Vec2,
        crush: bool,
    ) -> Option<Vec3> {
        self.chassis_contact(from, to, forward, radii, crush)
            .map(|(point, _)| point)
    }

    fn sweep_chassis(
        &self,
        from: Vec3,
        to: Vec3,
        forward: glam::Vec2,
        radii: glam::Vec2,
        allow_exit: bool,
        blocks: impl Fn(GridPos) -> bool,
    ) -> Option<(Vec3, glam::Vec2)> {
        use glam::Vec2;
        let delta = Vec2::new(to.x - from.x, to.z - from.z);
        if (allow_exit && delta == Vec2::ZERO) || !delta.is_finite() || !radii.is_finite() {
            return None;
        }
        let side = forward.perp();
        let bounds = forward.abs() * radii.x + side.abs() * radii.y;
        let offset = Vec3::new(bounds.x, 0., bounds.y);
        let lo = self.world_to_grid(from.min(to) - offset);
        let hi = self.world_to_grid(from.max(to) + offset);
        let half = self.grid_size * 0.5;
        let start = Vec2::new(from.x, from.z);
        let mut earliest = 1.0_f32;
        let mut normal = Vec2::ZERO;
        let (left, right) = (lo.x.max(0), hi.x.min(self.width() - 1));
        // A diagonal sweep touches a strip, not its entire bounding box.
        // Clip the center's time interval to each row expanded by the hull.
        // One spare cell at either end covers rounding at grid boundaries.
        let strip = right.saturating_sub(left) > 6 && delta.y.abs() > self.grid_size;
        for y in lo.y.max(0)..=hi.y.min(self.height() - 1) {
            let (first, last) = if strip {
                let z = self.origin.z + y as f32 * self.grid_size - start.y;
                let x_at = |offset: f32| start.x + delta.x * (offset / delta.y).clamp(0., 1.);
                let a = x_at(z - bounds.y);
                let b = x_at(z + self.grid_size + bounds.y);
                let column = |x: f32| ((x - self.origin.x) / self.grid_size) as i32;
                (
                    left.max(column(a.min(b) - bounds.x).saturating_sub(1)),
                    right.min(column(a.max(b) + bounds.x).saturating_add(1)),
                )
            } else {
                (left, right)
            };
            'cell: for x in first..=last {
                let cell = GridPos { x, y };
                if !blocks(cell) {
                    continue;
                }
                // Object rasterization expands even a point to a full grid cell.
                // Use the stamped sample center for these cells to avoid counting
                // half a cell of extra padding on each side of narrow passages.
                // The centerline guard below still blocks the full occupied cell.
                let padding = if self.obstacle_owner(cell).is_some() {
                    0.
                } else {
                    half
                };
                let relative = start - (self.cell_corner_xz(cell) + Vec2::splat(half));
                let mut entry = f32::NEG_INFINITY;
                let mut exit = earliest;
                let mut axis_hit = Vec2::ZERO;
                let mut depth = f32::INFINITY;
                for axis in [Vec2::X, Vec2::Y, forward, side] {
                    let extent = padding * axis.abs().element_sum()
                        + radii.x * axis.dot(forward).abs()
                        + radii.y * axis.dot(side).abs();
                    let p = relative.dot(axis);
                    let v = delta.dot(axis);
                    if v.abs() < 1e-6 {
                        // sin(PI) is a few ulps from zero. An exact fit
                        // must clear in both directions of the same lane.
                        if p.abs() + 1e-5 >= extent {
                            continue 'cell;
                        }
                        // A stationary pose has no entry time. Return the
                        // shallowest separating axis for a blocked turn.
                        if delta == Vec2::ZERO && extent - p.abs() < depth {
                            depth = extent - p.abs();
                            axis_hit = p.signum() * axis;
                        }
                        continue;
                    }
                    let a = (-extent - p) / v;
                    let b = (extent - p) / v;
                    if a.min(b) > entry {
                        entry = a.min(b);
                        axis_hit = -v.signum() * axis;
                    }
                    exit = exit.min(a.max(b));
                    if entry >= exit {
                        continue 'cell;
                    }
                }
                // A real vehicle may leave its factory. A proposed lane
                // starting inside a wall has no usable length at all.
                if !allow_exit && entry < 0. && exit > 0. {
                    return Some((from, axis_hit));
                }
                if entry >= 0. && entry < earliest {
                    earliest = entry;
                    normal = axis_hit;
                }
            }
        }
        if normal == Vec2::ZERO {
            return None;
        }
        let t = (earliest - 0.01 / delta.length()).max(0.);
        Some((from.lerp(to, t), normal))
    }

    /// Production exits and construction routes can start inside a
    /// footprint. Limit that permission to the assigned building while
    /// its leg is active, and to the one he still stands in: a new order
    /// halfway out of the factory must not shut its door on him. An attack
    /// target or neighboring wall stays solid.
    fn route_access(&self, obj: &Object) -> [Option<u32>; 2] {
        let assigned = obj.motion.blocking.ignored_obstacle_id.filter(|&target| {
            obj.work.producer_id == Some(target)
                || obj.dozer_task_build_target() == Some(target)
                || obj.dozer_task_repair_target() == Some(target)
        });
        let here = self.world_to_grid(obj.get_position());
        let around = (obj.motion.pathfind_layer == PathfindLayerEnum::Ground as u8
            && self.cell_type(here) == PathfindCellType::Obstacle)
            .then(|| self.obstacle_owner(here))
            .flatten();
        [assigned.map(|id| id.0), around.map(|(owner, _, _)| owner)]
    }

    fn blocks_body(&self, cell: GridPos, crush: bool, sites: [Option<u32>; 2]) -> bool {
        self.is_static_blocked(cell)
            && !(crush && self.is_obstacle_fence(cell))
            && !(sites != [None; 2]
                && self.cell_type(cell) == PathfindCellType::Obstacle
                && self
                    .obstacle_owner(cell)
                    .is_some_and(|(owner, _, _)| sites.contains(&Some(owner))))
    }

    /// A long chassis reaches a low deck before its center can change layers.
    /// Only the overhang may clear the under-deck stamp, and only while
    /// approaching a live connector on the route. Railings remain solid.
    fn overhangs_bridge_entry(&self, obj: &Object, from: Vec3, to: Vec3, cell: GridPos) -> bool {
        if self.cell_type(cell) != PathfindCellType::BridgeImpassable
            || obj.motion.pathfind_layer != PathfindLayerEnum::Ground as u8
            || !obj.road_chassis()
            || !obj.is_alive()
        {
            return false;
        }
        // The active point can still be the last ground node at the ramp.
        let motion = &obj.movement;
        let Some(layer) = motion
            .path
            .iter_from_raw(motion.path_cursor.current())
            .take(2)
            .filter_map(|(_, node)| node.layer)
            .find(|&id| id > PathfindLayerEnum::Ground as u8 && id < LAYER_WALL_ID)
        else {
            return false;
        };
        let Some(span) = self
            .bridge_layers
            .iter()
            .find(|b| b.id == layer && !b.destroyed)
        else {
            return false;
        };
        if !matches!(
            span.cells.get(&(cell.x, cell.y)),
            Some((PathfindCellType::Clear, _))
        ) {
            return false;
        }

        // Project the center's course to the entry line, half a cell
        // before the bridge end (cell_is_bridge_entry). A side approach
        // or an approach from the wrong elevation must not board the deck.
        let a = (span.from_left + span.from_right) * 0.5;
        let b = (span.to_left + span.to_right) * 0.5;
        let axis = (b - a).with_y(0.).normalize_or_zero();
        let step = (to - from).with_y(0.);
        let along = step.dot(axis);
        if along.abs() < 1e-6 {
            return false;
        }
        let ahead = if along > 0. {
            (a - from).dot(axis)
        } else {
            (from - b).dot(axis)
        };
        if ahead < 0. {
            return false;
        }
        let entry = from + step * ((ahead - 0.5 * self.grid_size).max(0.) / along.abs());
        let gate = self.world_to_grid(entry);
        self.ground_connect_layer(gate) == layer
            && !self.blocks_ground(gate, obj.ground_surfaces(), obj.motion.collision.crusher_level > 0)
            && self.object_interacts_with_bridge_layer(entry, 0., obj.motion.pathfind_layer, layer)
    }

    /// Side clearance belongs to the hull. Surface permissions belong to
    /// the point of support. A tank can overhang a bank, but cannot drive
    /// down it. A bridge entry uses the next node's layer instead of the
    /// water underneath. Inert debris only collides with solid geometry.
    fn ground_hit(&self, obj: &Object, from: Vec3, to: Vec3) -> Option<(Vec3, Vec3)> {
        if from.x == to.x && from.z == to.z {
            return None;
        }
        let crush = obj.motion.collision.crusher_level > 0;
        let site = self.route_access(obj);
        let center = self.first_blocked_crossing(from, to, |cell| {
            if self.is_static_blocked(cell) {
                return self.blocks_body(cell, crush, site);
            }
            if self.cell_type(cell) == PathfindCellType::Clear
                || !(obj.road_chassis() || obj.motion.locomotor.loco_appearance == LocomotorAppearance::LegsTwo)
                || !obj.is_alive()
                || obj.motion.navigation.allow_invalid_position
            {
                return false;
            }
            let motion = &obj.movement;
            let deck = motion
                .path_cursor
                .current()
                .and_then(|i| motion.path.node(i))
                .and_then(|node| node.layer)
                .filter(|&next| next != PathfindLayerEnum::Ground as u8);
            if deck.is_some() && self.host_deck_layer_at(cell) == deck {
                return false;
            }
            self.blocks_ground(cell, obj.ground_surfaces(), crush)
        });
        let geom = obj.geometry_info();
        if obj.wedged()
            || !geom.authored
            || geom.geom_type != crate::game_logic::HostGeometryType::Box
            || geom.major_radius <= 0.
            || geom.minor_radius <= 0.
        {
            return center;
        }
        let radii = glam::Vec2::new(geom.major_radius, geom.minor_radius);
        let end = center.map_or(to, |(point, _)| point);
        self.sweep_chassis(
            from,
            end,
            obj.unit_direction_vector_2d(),
            radii,
            true,
            |cell| {
                self.blocks_body(cell, crush, site)
                    && !self.overhangs_bridge_entry(obj, from, end, cell)
            },
        )
        .map(|(stop, axis)| (stop, Vec3::new(-axis.y, 0., axis.x)))
        .or(center)
    }

    /// Enclose the whole arc in a box aligned with its midpoint. A corner
    /// can cross a wall even when both end poses fit. In the midpoint frame,
    /// sin bounds each corner's transverse travel and 1 - cos bounds the
    /// translation from rotating around an offset axle.
    pub(in crate::game_logic) fn pivot_arc_clear(
        &self,
        obj: &Object,
        arm: f32,
        middle: f32,
        half_turn: f32,
    ) -> bool {
        self.pivot_contact(obj, arm, middle, half_turn).is_none()
    }

    fn pivot_contact(
        &self,
        obj: &Object,
        arm: f32,
        middle: f32,
        half_turn: f32,
    ) -> Option<glam::Vec2> {
        if obj.wedged() {
            return None;
        }
        let from = obj.get_position();
        let (sin, cos) = (obj.get_orientation() + middle).p_sin_cos();
        let heading = glam::Vec2::new(cos, -sin);
        let shift = (obj.unit_direction_vector_2d() - heading) * arm;
        let at = from + Vec3::new(shift.x, 0., shift.y);
        let geom = obj.geometry_info();
        let (long, wide) = (geom.major_radius, geom.minor_radius);
        let (s, c) = half_turn.min(std::f32::consts::FRAC_PI_2).p_sin_cos();
        let radii = glam::Vec2::new(
            long + wide * s + arm.abs() * (1. - c),
            wide + (long + arm.abs()) * s,
        );
        let site = self.route_access(obj);
        self.sweep_chassis(at, at, heading, radii, false, |cell| {
            self.blocks_body(cell, obj.motion.collision.crusher_level > 0, site)
                && !self.overhangs_bridge_entry(obj, obj.get_position(), at, cell)
        })
        .map(|(_, normal)| normal)
    }

    /// A stationary hull against a jamb cannot rotate further around its
    /// center. The wall reaction pushes it along the separating axis. Use
    /// the corner's travel as the displacement limit, then sweep as usual.
    pub(in crate::game_logic) fn pivot_runout(
        &self,
        obj: &Object,
        goal: Vec3,
        max_turn: f32,
    ) -> Option<Vec3> {
        let angle = obj.relative_angle_2d_to(goal).clamp(-max_turn, max_turn);
        if angle.abs() < 1e-4 {
            return None;
        }
        let normal = self.pivot_contact(obj, 0., angle, 0.)?;
        let geom = obj.geometry_info();
        let reach = geom.major_radius.p_hypot(geom.minor_radius);
        Some(Vec3::new(normal.x, 0., normal.y) * (angle.abs() * reach))
    }

    /// A correction around another body can enter cells the original
    /// step never visited. Recheck it without generating another slide.
    pub(crate) fn ground_step_clear(&self, obj: &Object, from: Vec3, to: Vec3) -> bool {
        self.ground_hit(obj, from, to).is_none()
    }

    /// Can the chassis start this leg at its current orientation? A driver
    /// can turn as it advances. Check the first half-width of the route at
    /// today's yaw, then leave the remaining route to the heading sweep.
    pub(in crate::game_logic) fn can_enter_heading(
        &self,
        obj: &Object,
        heading: Vec3,
        distance: f32,
    ) -> bool {
        let from = obj.get_position();
        let reach = obj.geometry_info().minor_radius.max(1.).min(distance);
        self.ground_step_clear(obj, from, from + heading * reach)
    }

    pub(crate) fn march_contact(
        &self,
        obj: &Object,
        from: Vec3,
        to: Vec3,
        rules: generals_sim::world_rules::MotionRules,
    ) -> Option<(Vec3, Vec3)> {
        if !rules.enhanced() && obj.motion.locomotor.loco_appearance != LocomotorAppearance::LegsTwo {
            return self
                .ground_hit(obj, from, to)
                .map(|(stop, _)| (stop, Vec3::ZERO));
        }
        self.ground_contact(obj, from, to)
    }

    /// A short powered step, an inertial step and a correction must agree
    /// on the first obstacle. Keep the unspent tangent until a second face.
    pub(crate) fn ground_contact(
        &self,
        obj: &Object,
        from: Vec3,
        to: Vec3,
    ) -> Option<(Vec3, Vec3)> {
        let (stop, tangent) = self.ground_hit(obj, from, to)?;
        let slide = stop + tangent * (to - stop).dot(tangent);
        if let Some((corner, _)) = self.ground_hit(obj, stop, slide) {
            return Some((corner, Vec3::ZERO));
        }
        Some((slide, tangent * obj.physical_velocity().dot(tangent)))
    }
}

#[cfg(test)]
#[test]
fn diagonal_hull_scans_a_strip_and_keeps_every_possible_contact() {
    use glam::Vec2;
    let grid = PathfindingGrid::new(1600., 1600., 10.);
    let radii = Vec2::new(14., 6.);
    let facing = Vec2::new(0.8, 0.6);
    for end in [(1385., 1470.), (1385., 125.), (170., 1440.), (95., 95.)] {
        let from = Vec3::new(800., 0., 800.);
        let to = Vec3::new(end.0, 0., end.1);
        let visited = std::cell::RefCell::new(std::collections::HashSet::new());
        assert_eq!(
            grid.sweep_chassis(from, to, facing, radii, true, |p| {
                visited.borrow_mut().insert((p.x, p.y));
                false
            }),
            None
        );
        let visited = visited.into_inner();
        assert!(visited.len() < 1000);
        // Independent sample of the entire expanded footprint along the leg.
        for i in 0..=500 {
            let p = from.lerp(to, i as f32 / 500.);
            for x in -14..=14 {
                for z in -6..=6 {
                    let d = facing * x as f32 + facing.perp() * z as f32;
                    let c = grid.world_to_grid(p + Vec3::new(d.x, 0., d.y));
                    assert!(visited.contains(&(c.x, c.y)), "missed {c:?} toward {to:?}");
                }
            }
        }
    }
}
