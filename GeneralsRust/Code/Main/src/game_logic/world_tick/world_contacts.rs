//! Passive responses for contacts admitted by the world partition.
//! Accumulate before committing so crowded objects never move once per neighbor.
use super::super::*;
use super::movement_support::valid_movement_terrain_at;
use generals_sim::pathfinding::PathfindLayerEnum;

#[derive(Default)]
pub(super) struct WorldContacts {
    changes: std::collections::BTreeMap<u32, Correction>,
}

struct Correction {
    actor: std::sync::Arc<()>,
    start: Vec3,
    push: Vec3,
    limit: f32,
}

enum Body {
    Flying,
    Walker(f32),
    Chassis(Vec3),
    LooseStone,
    FixedStone(f32),
}

impl Body {
    fn of(o: &Object, frame: u32) -> Option<Self> {
        if o.status.destroyed
            || o.status.no_collisions
            || o.is_kind_of(KindOf::NoCollide)
            || o.contained_by.is_some()
            || frame < o.ignore_collisions_until_frame
            || o.allow_invalid_position
            || o.is_kind_of(KindOf::Projectile)
            || o.is_physics_held()
        {
            return None;
        }
        if o.is_kind_of(KindOf::Aircraft) {
            // Landing gear, parked aircraft and carried loads stay with their owners.
            return (o.is_alive()
                && !o.is_disabled()
                && !o.is_parachuting()
                && !o.is_kind_of(KindOf::Immobile)
                && !o.jet_ai.takeoff_in_progress
                && !o.jet_ai.landing_in_progress
                && !o.precise_z_pos
                && o.allow_collide_force
                && o.get_position().y > o.ground_height + 0.05)
                .then_some(Self::Flying);
        }
        if o.pathfind_layer != PathfindLayerEnum::Ground as u8
            || (o.get_position().y - o.ground_height).abs() > 0.05
        {
            return None;
        }
        if o.is_kind_of(KindOf::Immobile) {
            // Authored obstacles already have their own collision response.
            if o.geometry_info().authored {
                return None;
            }
            return match o.get_template().name.as_str() {
                "RockClusterSmall01" | "RockClusterSmallSnow01" => Some(Self::LooseStone),
                "RockClusterMedium01"
                | "RockClusterMediumSnow01"
                | "RockClusterLarge01"
                | "RockClusterLargeSnow01"
                | "Rocks1Brown"
                | "Rocks2Brown"
                | "Rocks3Brown" => {
                    Some(Self::FixedStone(o.physics_collide_circle_radius().min(6.)))
                }
                _ => None,
            };
        }
        if !o.is_alive() || o.is_disabled() || o.is_parachuting() {
            return None;
        }
        match o.loco_appearance {
            LocomotorAppearance::LegsTwo if o.is_kind_of(KindOf::Infantry) => Some(Self::Walker(
                o.physics_collide_circle_radius().clamp(1.5, 3.0),
            )),
            LocomotorAppearance::Motorcycle
            | LocomotorAppearance::Treads
            | LocomotorAppearance::WheelsFour => {
                Some(Self::Chassis(o.movement.velocity.with_y(0.)))
            }
            _ => None,
        }
    }
}

// Minimum displacement of a disc out of a footprint. Use the nearest
// face for embedded centers and the actual corner for glancing contact.
fn separate(shape: &Object, delta: Vec3, radius: f32) -> Vec3 {
    let g = super::collide_dispatch::host_object_footprint(shape);
    let mut offset = delta;
    let mut clearance = radius;
    if g.is_box && g.major_radius > 0. && g.minor_radius > 0. {
        let dir = shape.unit_direction_vector_2d();
        let f = Vec3::new(dir.x, 0., dir.y);
        let side = Vec3::new(-dir.y, 0., dir.x);
        let (x, z) = (delta.dot(f), delta.dot(side));
        let dx = g.major_radius - x.abs();
        let dz = g.minor_radius - z.abs();
        if dx >= 0. && dz >= 0. {
            return if dx < dz {
                f * (dx + radius).copysign(x)
            } else {
                side * (dz + radius).copysign(z)
            };
        }
        offset = f * (-dx).max(0.).copysign(x) + side * (-dz).max(0.).copysign(z);
    } else {
        clearance += shape.physics_collide_circle_radius();
    }
    offset.try_normalize().unwrap_or(Vec3::X) * (clearance - offset.length()).max(0.)
}

// The partition already admitted the exact geometry. Resolve remaining
// penetration along its shortest axis, keeping the normal stable at rest.
fn separation(a: &Object, b: &Object, delta: Vec3) -> Vec3 {
    // Canonical order also settles ties between identical aligned boxes.
    if a.id.0 > b.id.0 {
        return -separation(b, a, -delta);
    }
    let footprint = |o: &Object| {
        let g = super::collide_dispatch::host_object_footprint(o);
        let d = o.unit_direction_vector_2d();
        (g.is_box && g.major_radius > 0. && g.minor_radius > 0.).then_some([
            (Vec3::new(d.x, 0., d.y), g.major_radius),
            (Vec3::new(-d.y, 0., d.x), g.minor_radius),
        ])
    };
    match (footprint(a), footprint(b)) {
        (Some(left), Some(right)) => {
            let mut depth = f32::INFINITY;
            let mut normal = Vec3::ZERO;
            for (axis, _) in left.into_iter().chain(right) {
                let span: f32 = left
                    .into_iter()
                    .chain(right)
                    .map(|(dir, extent)| axis.dot(dir).abs() * extent)
                    .sum();
                let distance = axis.dot(delta);
                let overlap = span - distance.abs();
                if overlap <= 0. {
                    return Vec3::ZERO;
                }
                if overlap < depth {
                    depth = overlap;
                    normal = if distance < 0. { -axis } else { axis };
                }
            }
            normal * depth
        }
        (None, Some(_)) => -separate(b, -delta, a.physics_collide_circle_radius()),
        _ => separate(a, delta, b.physics_collide_circle_radius()),
    }
}

fn air_separation(a: &Object, b: &Object, delta: Vec3) -> Vec3 {
    use super::physics::collision_center_lift;
    let center = |o: &Object| o.get_position().y + collision_center_lift(o);
    let half_height = |o: &Object| {
        let lift = collision_center_lift(o);
        if lift > 0. {
            lift
        } else {
            o.physics_collide_sphere_radius()
        }
    };
    let dy = center(b) - center(a);
    let overlap = half_height(a) + half_height(b) - dy.abs();
    if overlap <= 0. {
        return Vec3::ZERO;
    }
    let lateral = separation(a, b, delta);
    // Coplanar formations part sideways. Only separate vertically when
    // already stacked, so a level pass never drives one aircraft down.
    if dy.abs() > 0.05 && overlap < lateral.length() {
        Vec3::Y * overlap.copysign(dy)
    } else {
        lateral
    }
}

impl WorldContacts {
    // Limit the pair before dividing by mass so loaded transports yield less.
    // Position stabilization never integrates thrust or applies a second impulse.
    fn split(&mut self, a: &Object, b: &Object, push: Vec3, limit: f32) {
        let push = push.clamp_length_max(limit);
        let share = b.physics_get_mass() / (a.physics_get_mass() + b.physics_get_mass());
        self.add(a, -push * share, limit);
        self.add(b, push * (1. - share), limit);
    }

    fn add(&mut self, o: &Object, push: Vec3, limit: f32) {
        if !push.is_finite() || push == Vec3::ZERO {
            return;
        }
        self.changes
            .entry(o.id.0)
            .or_insert_with(|| Correction {
                actor: o.visual_draw_identity_token.clone(),
                start: o.get_position(),
                push: Vec3::ZERO,
                limit,
            })
            .push += push;
    }

    // Returns true only when this replaces an immobile bounce. Pedestrians
    // still dispatch their normal AI collision callbacks.
    pub(super) fn receive(&mut self, a: &Object, b: &Object, frame: u32) -> bool {
        if a.ignored_obstacle_id == Some(b.id)
            || b.ignored_obstacle_id == Some(a.id)
            || a.is_ignoring_collisions_with(b.id)
            || b.is_ignoring_collisions_with(a.id)
        {
            return false;
        }
        let delta = (b.get_position() - a.get_position()).with_y(0.);
        match (Body::of(a, frame), Body::of(b, frame)) {
            (Some(Body::Flying), Some(Body::Flying)) => {
                self.split(a, b, air_separation(a, b, delta), 1.6);
                false
            }
            // A low pass may touch a ground body. Leave traction with the
            // ground controller and never move the flying body down into it.
            (Some(Body::Flying), Some(Body::Walker(_) | Body::Chassis(_))) => {
                let push = -air_separation(a, b, delta);
                self.add(a, push.with_y(push.y.max(0.)), 0.8);
                false
            }
            (Some(Body::Walker(_) | Body::Chassis(_)), Some(Body::Flying)) => {
                let push = air_separation(a, b, delta);
                self.add(b, push.with_y(push.y.max(0.)), 0.8);
                false
            }
            (Some(Body::Chassis(_)), Some(Body::Chassis(_)))
                if a.allow_collide_force && b.allow_collide_force =>
            {
                self.split(a, b, separation(a, b, delta), 0.8);
                false
            }
            (Some(Body::Walker(r)), Some(Body::Walker(s))) => {
                let overlap = r + s - delta.length();
                if overlap > 0. {
                    let axis = delta.try_normalize().unwrap_or(if a.id.0 < b.id.0 {
                        Vec3::X
                    } else {
                        -Vec3::X
                    });
                    self.add(a, -axis * (0.5 * overlap), 0.8);
                    self.add(b, axis * (0.5 * overlap), 0.8);
                }
                false
            }
            (Some(Body::Walker(r)), Some(Body::Chassis(_))) => {
                self.add(a, separate(b, -delta, r), 0.8);
                false
            }
            (Some(Body::Chassis(_)), Some(Body::Walker(r))) => {
                self.add(b, separate(a, delta, r), 0.8);
                false
            }
            (Some(Body::Walker(r)), Some(Body::FixedStone(s))) => {
                self.add(
                    a,
                    -delta.try_normalize().unwrap_or(Vec3::X) * (r + s - delta.length()).max(0.),
                    0.8,
                );
                false
            }
            (Some(Body::Chassis(_)), Some(Body::FixedStone(r))) => {
                self.add(a, -separate(a, delta, r), 0.8);
                false
            }
            (Some(Body::Chassis(v)), Some(Body::LooseStone)) => {
                let normal = delta
                    .try_normalize()
                    .unwrap_or_else(|| v.normalize_or_zero());
                // Transfer only the closing component of this tick's travel.
                let distance = (v.dot(normal) / 30.).max(0.);
                if distance > 0. {
                    self.add(b, normal * distance, 2.);
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn commit(
        self,
        world: &mut GameLogic,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        for (id, change) in self.changes {
            world.apply_contact_correction(ObjectId(id), change, effects);
        }
    }
}

impl GameLogic {
    // Use the same wall sweep and receiving terrain for all passive corrections.
    // Publish the real pose so the partition, model, and shadow move together.
    fn apply_contact_correction(
        &mut self,
        id: ObjectId,
        change: Correction,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let p = change.start;
        let correction = change.push.clamp_length_max(change.limit);
        if correction.length_squared() < 0.0001 {
            return;
        }
        let Some(o) = self.objects.get(&id) else {
            return;
        };
        let Some(body) = Body::of(o, self.frame) else {
            return;
        };
        if !std::sync::Arc::ptr_eq(&change.actor, &o.visual_draw_identity_token)
            || o.get_position() != p
        {
            return;
        }
        let grid = &self.pathfinding_system.grid;
        let (mut to, _) = self.sweep_travel(o, p + correction, Vec3::ZERO);
        let ground = if matches!(body, Body::Flying) {
            if !grid.is_valid_pos(grid.world_to_grid(to))
                || self.authored_paradrop_owns_motion(id, o)
                || self.heli_takeoff_or_landing.motion(id).is_some()
            {
                return;
            }
            let terrain = super::flight_terrain::FlightTerrainView {
                grid,
                logical: Some(self.world_services.terrain().as_ref()),
                terrain: self.terrain.as_ref(),
            };
            let surface = terrain.surface_at(to, o.ground_height);
            let layer = terrain.highest_layer(to.with_y(p.y), surface, false);
            let floor = self.physics_ground_y_with_deck(
                o,
                grid.layer_height_unclipped(to, layer, surface).max(surface),
            );
            if to.y <= floor + 0.05 {
                return;
            }
            floor
        } else {
            if let Some((stop, _)) = grid.ground_contact(o, p, to, true) {
                to = stop;
            }
            if (to - p).length_squared() < 0.0001
                || !grid.is_valid_pos(grid.world_to_grid(to))
                || grid.cell_type(grid.world_to_grid(to))
                    == generals_sim::pathfinding::PathfindCellType::Impassable
                || (o.locomotor_surfaces != 0
                    && !valid_movement_terrain_at(grid, o.locomotor_surfaces, to, o.pathfind_layer))
            {
                return;
            }
            let ground = self.raw_terrain_ground_height_at(to);
            if (ground - p.y).abs() > 1.0 {
                return;
            }
            to.y = ground;
            ground
        };
        if self.set_owned_object_position_with_effects(id, to, self.frame, effects)
            && let Some(o) = self.objects.get_mut(&id)
            && std::sync::Arc::ptr_eq(&change.actor, &o.visual_draw_identity_token)
            && o.get_position() == to
        {
            o.set_ground_height_residual(ground, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(w: &mut GameLogic, id: ObjectId, pos: Vec3) {
        let (o, partition) = w.host_object_and_partition_mut(id).unwrap();
        o.set_position_with_partition_owner(pos, 0, &mut Default::default(), partition);
    }

    fn pair() -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        world.add_player(Player::new(0, Team::USA, "Pilot", true));
        {
            let mut grid = world.world_services.shroud().lock().unwrap();
            grid.init_shroud_grid_at_origin_with_cell_size([0., 0.], 400., 400., 40.)
                .unwrap();
            world.partition_manager.configure_grid_from_shroud(&grid);
        }
        let mut spawn = |name: &str, appearance, x| {
            let mut t = ThingTemplate::new(name);
            t.add_kind_of(KindOf::Aircraft);
            t.geometry_info.authored = true;
            t.geometry_info.geom_type = crate::game_logic::HostGeometryType::Cylinder;
            t.geometry_info.major_radius = 6.;
            t.geometry_info.height = 5.;
            world.templates.insert(t.name.clone(), t);
            let id = world
                .create_object_for_player(name, 0, Vec3::new(x, 60., 100.))
                .unwrap();
            let o = world.objects.get_mut(&id).unwrap();
            o.loco_appearance = appearance;
            o.allow_collide_force = true;
            o.physics_mass = 1.;
            o.ground_height = 0.;
            id
        };
        let jet = spawn("WingProbe", LocomotorAppearance::Wings, 100.);
        let heli = spawn("HoverProbe", LocomotorAppearance::Hover, 102.);
        (world, jet, heli)
    }

    #[test]
    fn partition_separates_level_flight_by_loaded_mass_without_changing_altitude() {
        let (mut w, a, b) = pair();
        w.objects.get_mut(&b).unwrap().contained_items_mass = 2.;
        let start = [a, b].map(|id| w.objects[&id].get_position());
        w.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        let [da, db] = [a, b].map(|id| w.objects[&id].get_position());
        assert!(
            da.x < start[0].x && db.x > start[1].x,
            "{start:?} -> {da:?} {db:?}"
        );
        assert!(((start[0].x - da.x) - 3. * (db.x - start[1].x)).abs() < 0.001);
        assert_eq!([da.y, db.y], [start[0].y, start[1].y]);
    }

    #[test]
    fn flight_separation_respects_vertical_clearance_and_exclusions() {
        let (mut w, a, b) = pair();
        let mut contacts = WorldContacts::default();
        let pos = w.objects[&a].get_position();
        place(&mut w, b, pos + Vec3::Y * 6.);
        contacts.receive(&w.objects[&a], &w.objects[&b], w.frame);
        assert!(contacts.changes.is_empty());
        place(&mut w, b, pos + Vec3::Y * 4.);
        contacts.receive(&w.objects[&a], &w.objects[&b], w.frame);
        assert_eq!(contacts.changes[&a.0].push, -Vec3::Y * 0.5);
        assert_eq!(contacts.changes[&b.0].push, Vec3::Y * 0.5);
        let mut ignored = WorldContacts::default();
        w.objects.get_mut(&a).unwrap().status.no_collisions = true;
        ignored.receive(&w.objects[&a], &w.objects[&b], w.frame);
        assert!(ignored.changes.is_empty());
    }

    #[test]
    fn low_pass_clears_a_motorcycle_without_lifting_the_rider_or_overriding_landing() {
        let (mut w, a, _) = pair();
        let mut t = ThingTemplate::new("BikeProbe");
        t.add_kind_of(KindOf::Vehicle);
        let mut bike = Object::new(t, ObjectId(9999), Team::USA);
        bike.loco_appearance = LocomotorAppearance::Motorcycle;
        let mut g = *bike.geometry_info();
        g.authored = true;
        g.geom_type = crate::game_logic::HostGeometryType::Cylinder;
        g.major_radius = 3.;
        g.height = 4.;
        bike.set_geometry_shape(g);
        let pos = Vec3::new(100., 0., 100.);
        bike.set_position(pos);
        place(&mut w, a, pos + Vec3::Y * 3.5);
        let plane = w.objects.get_mut(&a).unwrap();
        let mut contacts = WorldContacts::default();
        contacts.receive(&bike, plane, w.frame);
        assert_eq!(contacts.changes.len(), 1);
        assert_eq!(contacts.changes[&a.0].push, Vec3::Y * 0.5);
        plane.jet_ai.landing_in_progress = true;
        contacts.commit(&mut w, &mut Default::default());
        assert_eq!(w.objects[&a].get_position().y, 3.5);
    }
}
