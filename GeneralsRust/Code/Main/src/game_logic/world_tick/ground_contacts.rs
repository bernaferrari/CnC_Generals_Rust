//! Passive responses for contacts admitted by the world partition.
//! Accumulate before committing so crowded objects never move once per neighbor.
use super::super::*;
use super::movement_support::valid_movement_terrain_at;
use generals_sim::pathfinding::PathfindLayerEnum;

#[derive(Default)]
pub(super) struct GroundContacts {
    changes: std::collections::BTreeMap<u32, Correction>,
}

struct Correction {
    actor: std::sync::Arc<()>,
    start: Vec3,
    push: Vec3,
    limit: f32,
}

enum Body {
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
            || o.pathfind_layer != PathfindLayerEnum::Ground as u8
            || frame < o.ignore_collisions_until_frame
            || o.allow_invalid_position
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
        if !o.is_alive() || o.is_disabled() || o.is_parachuting() || o.is_physics_held() {
            return None;
        }
        match o.loco_appearance {
            LocomotorAppearance::LegsTwo if o.is_kind_of(KindOf::Infantry) => Some(Self::Walker(
                o.physics_collide_circle_radius().clamp(1.5, 3.0),
            )),
            LocomotorAppearance::Treads | LocomotorAppearance::WheelsFour => {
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

impl GroundContacts {
    fn add(&mut self, o: &Object, push: Vec3, limit: f32) {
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
            world.apply_ground_correction(ObjectId(id), change, effects);
        }
    }
}

impl GameLogic {
    // Use the same wall sweep and receiving terrain for all passive corrections.
    // Publish the real pose so the partition, model, and shadow move together.
    fn apply_ground_correction(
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
        if !std::sync::Arc::ptr_eq(&change.actor, &o.visual_draw_identity_token)
            || o.get_position() != p
            || Body::of(o, self.frame).is_none()
        {
            return;
        }
        let grid = &self.pathfinding_system.grid;
        let mut to = p + correction;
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
        if self.set_owned_object_position_with_effects(id, to, self.frame, effects)
            && let Some(o) = self.objects.get_mut(&id)
            && std::sync::Arc::ptr_eq(&change.actor, &o.visual_draw_identity_token)
            && o.get_position() == to
        {
            o.set_ground_height_residual(ground, true);
        }
    }
}
