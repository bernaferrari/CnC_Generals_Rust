//! Enhanced trunk contacts. Both tree representations emit the angular interval
//! swept this tick. A collision can start another fall, never a recursive tick.
use super::host_topple::{HostToppleState, TOPPLE_ANGULAR_LIMIT};
use super::{GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects};
use generals_sim::material::PhysicalProfile;
use glam::Vec3;

#[cfg(feature = "game_client")]
pub(super) fn terrain_profile(crown: f32) -> PhysicalProfile {
    use generals_sim::material::{Material, Mobility, SizeClass, Support, scenery_mass};
    let radius = (0.3 * crown).max(0.5);
    let size = SizeClass::from_radius(radius);
    let material = Material::Foliage;
    PhysicalProfile {
        material,
        size,
        mobility: Mobility::Fixed,
        support: Support::Terrain,
        mass: scenery_mass(material, size),
        radius,
        height: 2. * crown,
        heat: 0.,
        velocity: [0.; 3],
        moisture: 0.,
        integrity: 1.,
    }
}

#[cfg(feature = "game_client")]
fn swap(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.z, p.y)
}

pub(super) struct Sweep {
    source: Option<ObjectId>,
    body: PhysicalProfile,
    root: Vec3,
    direction: Vec3,
    angle: f32,
    step: f32,
}

impl Sweep {
    pub(super) fn from_object(
        tree: &mut Object,
        surface: Option<&super::ground_surface::GroundSurface>,
        frame: u32,
    ) -> Option<Self> {
        // The existing saved options word travels with this fall. Rebounds
        // after the first landing must not crush the same body again.
        const LANDED: u32 = 1 << 31;
        let td = tree.topple_data.as_mut()?;
        if td.state != HostToppleState::Falling
            || td.options & LANDED != 0
            || td.angular_velocity <= 0.
        {
            return None;
        }
        let angle = td.angular_accumulation;
        let step = td.angular_velocity;
        if angle + step >= TOPPLE_ANGULAR_LIMIT - 1e-6 {
            td.options |= LANDED;
        }
        let direction = Vec3::new(td.dir_x, 0., td.dir_y);
        Some(Self {
            source: Some(tree.id),
            body: tree.physical_profile(surface, frame),
            root: tree.get_position(),
            direction,
            angle,
            step,
        })
    }

    /// Intersect the falling line with a vertical body. First contact requires
    /// both enough horizontal reach and descent below the body's top.
    fn contact(&self, at: Vec3, target: &PhysicalProfile) -> Option<(Vec3, f32)> {
        let delta = at - self.root;
        let along = delta.dot(self.direction);
        let length = self.body.height;
        if along <= 0. || along > length || length <= 0. {
            return None;
        }
        let width = target.contact_radius() + (self.body.radius * 0.25).min(1.);
        let lateral = delta.cross(self.direction).y.abs();
        if lateral >= width {
            return None;
        }
        let top = delta.y + target.height;
        if top <= 0. {
            return None;
        }
        let height = (length * length - along * along).max(0.).sqrt().min(top);
        if height < delta.y {
            return None;
        }
        let entry = along.atan2(height).min(TOPPLE_ANGULAR_LIMIT);
        if entry <= self.angle || entry > self.angle + self.step + 1e-6 {
            return None;
        }
        let arm = along.hypot(height);
        let speed = arm * self.step * generals_sim::time::LOGIC_HZ as f32;
        let centered = (1. - (lateral / width).powi(2)).sqrt();
        Some((
            self.root + self.direction * along + Vec3::Y * height,
            speed * centered,
        ))
    }

    fn impact(
        &self,
        world: &GameLogic,
        at: Vec3,
        target: &PhysicalProfile,
        id: Option<ObjectId>,
    ) -> Option<f32> {
        let (point, speed) = self.contact(at, target)?;
        if world.separated_by_floor(self.root, at)
            || !world.airflow_clear(self.root + Vec3::Y * 0.1, point, |other| {
                Some(other) != self.source && Some(other) != id
            })
        {
            return None;
        }
        let hit = self.body.strike(target, speed);
        if target.material == generals_sim::material::Material::Foliage {
            // The secondary fall loses energy at the hinge. A sapling
            // cannot knock over a mature tree simply by touching it.
            return hit.breaks.then(|| (speed * 0.012).clamp(0.16, 0.75));
        }
        Some(hit.struck_damage)
    }
}

impl GameLogic {
    pub(super) fn resolve_tree_falls(
        &mut self,
        mut falls: Vec<Sweep>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        #[cfg(feature = "game_client")]
        if let Some(terrain) = effects
            .terrain
            .as_deref_mut()
            .and_then(|t| t.track_terrain())
        {
            terrain
                .tree_buffer_mut()
                .step_falling_trees(self.frame, |tree| {
                    falls.push(Sweep {
                        source: None,
                        root: swap(tree.location),
                        body: terrain_profile(tree.bounds.radius),
                        direction: swap(tree.topple_direction).with_y(0.).normalize_or_zero(),
                        angle: tree.angular_accumulation,
                        step: tree.angular_velocity,
                    });
                });
        }
        let mut ids = Vec::new();
        for fall in falls {
            let tip = fall.root + fall.direction * fall.body.height;
            let pad = Vec3::splat(7.);
            ids.clear();
            self.partition_manager.visit_sweep_candidates(
                fall.root.min(tip) - pad,
                fall.root.max(tip) + pad,
                |raw| ids.push(ObjectId(raw)),
            );
            ids.sort_unstable_by_key(|id| id.0);
            ids.dedup();
            for &id in &ids {
                let Some(target) = self.objects.get(&id) else {
                    continue;
                };
                if Some(id) == fall.source
                    || !target.is_alive()
                    || target.status.destroyed
                    || target.contained_by.is_some()
                    || target.is_physics_held()
                {
                    continue;
                }
                let tree = target.is_kind_of(KindOf::Shrubbery);
                if tree {
                    if target
                        .topple_data
                        .as_ref()
                        .is_some_and(|t| !t.is_able_to_be_toppled())
                    {
                        continue;
                    }
                } else if !target.is_kind_of(KindOf::Infantry)
                    && !target.is_kind_of(KindOf::Vehicle)
                {
                    continue;
                }
                let body = target.physical_profile(self.ground_surface.as_ref(), self.frame);
                let Some(force) = fall.impact(self, target.get_position(), &body, Some(id)) else {
                    continue;
                };
                if tree {
                    self.topple_away_from_with_effects(id, fall.root, force, effects)?;
                } else {
                    let damage = force * target.max_health.max(target.health.maximum);
                    if damage > 0. {
                        self.apply_crushing_impact(fall.source, id, damage, effects)?;
                    }
                }
            }
            #[cfg(feature = "game_client")]
            if let Some(terrain) = effects
                .terrain
                .as_deref_mut()
                .and_then(|t| t.track_terrain())
            {
                terrain.tree_buffer_mut().apply_radial_load(
                    swap(fall.root),
                    fall.body.height + 1.,
                    |location, crown| {
                        fall.impact(self, swap(location), &terrain_profile(crown), None)
                    },
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::physical_consequences::tests::{CENTER, health, spawn, world};
    use generals_sim::world_rules::MotionRules;

    #[test]
    fn falling_trunk_hits_in_its_arc_and_passes_momentum_to_the_next_tree() {
        for rules in [MotionRules::Enhanced, MotionRules::Classic] {
            let mut w = world(rules);
            let first = spawn(&mut w, "Tree", Vec3::ZERO);
            let second = spawn(&mut w, "Tree", Vec3::X * 8.);
            let hit = spawn(&mut w, "Rifleman", Vec3::X * 6.);
            let beyond = spawn(&mut w, "Rifleman", Vec3::X * 15.);
            let missed = spawn(&mut w, "Rifleman", Vec3::new(6., 0., 4.));
            let behind = spawn(&mut w, "Rifleman", Vec3::NEG_X * 5.);
            w.update_owned_partition_with_effects(&mut Default::default())
                .unwrap();
            w.topple_away_from_with_effects(first, CENTER - Vec3::X, 0.8, &mut Default::default())
                .unwrap();
            let mut second_started = false;
            for _ in 0..60 {
                w.frame += 1;
                w.update_ai(&[first, second], 1. / 30.).unwrap();
                if !second_started
                    && let Some(td) = w.objects.get(&second).and_then(|o| o.topple_data.as_ref())
                    && td.state == HostToppleState::Falling
                {
                    assert_eq!(td.angular_accumulation, 0.);
                    assert_eq!(health(&w, beyond), 100.);
                    second_started = true;
                }
            }
            assert_eq!(second_started, rules.enhanced());
            assert_eq!(health(&w, hit) < 100., rules.enhanced());
            assert_eq!(health(&w, beyond) < 100., rules.enhanced());
            assert_eq!(health(&w, missed), 100.);
            assert_eq!(health(&w, behind), 100.);
        }
    }

    #[test]
    fn solid_cover_blocks_the_trunk_and_a_bounce_cannot_repeat_damage() {
        let mut w = world(MotionRules::Enhanced);
        let first = spawn(&mut w, "Tree", Vec3::ZERO);
        let tank = spawn(&mut w, "Tank", Vec3::X * 4.);
        spawn(&mut w, "Shelter", Vec3::X * 6.);
        let hidden = spawn(&mut w, "Rifleman", Vec3::X * 9.);
        w.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        w.topple_away_from_with_effects(first, CENTER - Vec3::X, 1., &mut Default::default())
            .unwrap();
        let mut hits = 0;
        for _ in 0..90 {
            let before = health(&w, tank);
            w.frame += 1;
            w.update_ai(&[first], 1. / 30.).unwrap();
            hits += usize::from(health(&w, tank) < before);
        }
        assert_eq!(health(&w, hidden), 100.);
        assert_eq!(hits, 1);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn optimized_fall_hits_gameplay_and_terrain_without_rendering() {
        use game_client::terrain::{TreeModuleData, TreeRegion2D, TreeSphere, W3DToppleState};
        let mut w = world(MotionRules::Enhanced);
        let target = spawn(&mut w, "Rifleman", Vec3::Z * 7.);
        w.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
        let trees = visual.tree_buffer_mut();
        trees.set_bounds(TreeRegion2D::new(glam::Vec2::ZERO, glam::Vec2::splat(500.)));
        for (id, offset) in [(1, 0.), (2, 8.)] {
            trees
                .add_tree(
                    id,
                    swap(CENTER) + Vec3::Y * offset,
                    1.,
                    0.,
                    0.,
                    TreeModuleData {
                        model_name: "Pine".into(),
                        texture_name: "PineT".into(),
                        do_topple: true,
                        ..Default::default()
                    },
                    TreeSphere {
                        center: Vec3::ZERO,
                        radius: 5.,
                    },
                )
                .unwrap();
        }
        assert!(trees.apply_toppling_force(1, Vec3::Y, 0.8, 0));
        for _ in 0..45 {
            w.frame += 1;
            w.update_ai_with_effects(
                &[],
                1. / 30.,
                &mut ScriptPresentationEffects {
                    terrain: Some(&mut visual),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        assert!(health(&w, target) < 100.);
        assert_eq!(
            visual.tree_buffer_mut().trees()[1].topple_state,
            W3DToppleState::Down
        );
    }
}
