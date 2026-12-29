//! Read one man's situation from the frame that is about to be drawn.
use super::*;
use crate::presentation_frame::{FrozenWeaponVisualDispatchPlan, PresentationFrame, RenderableObject, UnitRenderInput};

fn upright_z(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, v.y)
}

impl Soldiers {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::graphics::render_pipeline) fn follow(
        &mut self, key: (ObjectID, u32), outfit: &Outfit, unit: &UnitRenderInput,
        object: Option<&RenderableObject>, frame: Option<&PresentationFrame>,
        shots: &[&FrozenWeaponVisualDispatchPlan], tick: f64, world: Mat4,
        // Rubble lying on the ground at a point.
        rubble: &dyn Fn(f32, f32) -> f32,
        #[cfg(feature = "game_client")]
        terrain: Option<&game_client::terrain::terrain_visual::TerrainVisualImpl>,
        #[cfg(feature = "game_client")]
        relief: Option<&generals_sim::environment::relief::GroundRelief>,
    ) -> Option<(Arc<Vec<Mat4>>, u32)> {
        let root = upright_z(world.w_axis.truncate());
        let ahead = world.x_axis.truncate();
        let conditions = &unit.conditions;
        let dead = conditions.destroyed || object.is_some_and(|o| o.health_max > 0. && o.health_current <= 0.);
        let resting = unit.rests_on_ground || dead;
        let deck = unit.shadow_ground_y;
        let ground = |x: f32, y: f32| -> Option<f32> {
            if !resting {
                return Some(deck);
            }
            #[cfg(feature = "game_client")]
            if let Some(h) = terrain.and_then(|t| t.rendered_ground_height(x, y, relief)) {
                return Some(h + rubble(x, y));
            }
            frame.and_then(|f| f.world_env.sample_gameplay_terrain_height(x, y)).map(|h| h + rubble(x, y))
        };
        let below = ground(root.x, root.y).unwrap_or(root.z);
        let scale = world.y_axis.truncate().length();
        let target = object.and_then(|o| o.orders.attack_target)
            .and_then(|id| frame?.objects.by_id(id))
            .map(|o| upright_z(o.position) + Vec3::Z * if o.is_structure { 12. } else { 8. });
        use crate::game_logic::AIState;
        let act = if conditions.parachuting { Act::Parachute }
            else if conditions.is_surrendered { Act::Surrender }
            else if !conditions.moving && (conditions.using_ability || matches!(
                conditions.ai_state,
                AIState::Constructing | AIState::Repairing | AIState::SpecialAbility | AIState::Capturing
            )) { Act::Work }
            else { Act::None };
        let motion = Motion {
            generation: unit.draw_playback_identity.as_ref().map_or(0, |id| id.object_generation()),
            tick,
            root,
            yaw: ahead.z.atan2(ahead.x),
            scale,
            velocity: upright_z(unit.velocity),
            engaged: conditions.attacking || conditions.is_firing_weapon || conditions.is_aiming_weapon,
            target,
            fired: shots.iter().map(|shot| shot.discharge.sequence).max().unwrap_or(0),
            health: object.map_or(1., |o| (o.health_current / o.health_max.max(1.)).clamp(0., 1.)),
            shove: unit.local_lean,
            dead,
            ash: unit.ash,
            scatter: Vec2::new(unit.topple_dir_x, unit.topple_dir_y),
            // On his way up or down a heap he keeps his feet.
            airborne: root.z - below > 1.4 * scale && !unit.rests_on_ground,
            prone: conditions.prone,
            panic: conditions.is_panicking,
            loaded: conditions.stored_supplies > 0,
            act,
        };
        let palette = self.pose(key, outfit, &Drive { motion, ground: &ground }, world)?;
        self.retained.push(RetainedSoldier { key, outfit: *outfit, motion, deck: (!resting).then_some(deck) });
        Some((palette, (self.retained.len() - 1) as u32))
    }
}

#[cfg(feature = "game_client")]
impl super::super::RenderPipeline {
    pub(in crate::graphics::render_pipeline) fn refresh_soldiers(
        &mut self, relief: Option<&generals_sim::environment::relief::GroundRelief>,
    ) {
        use crate::graphics::render_item::AdmittedSkin;
        let Some(frame) = self.presentation_frame.as_deref() else { return };
        if self.soldiers.retained.is_empty() { return; }
        let tick = self.interpolation.shown_tick(frame.frame.0);
        let terrain = self.native_terrain.as_ref();
        let camera = self.forward_pass.temporal_camera;
        let height = self.forward_pass.renderer.engine.lock().surface_size().1 as f32;
        let before = (self.soldiers.solves, self.soldiers.allocations);
        let mut small = 0usize;
        for item in &mut self.render_items {
            let crate::graphics::render_item::PoseSource::Soldier(source) = item.pose_source else { continue };
            if item.presentation_opacity <= 0. { continue; }
            let RetainedSoldier { key, outfit, mut motion, deck } =
                self.soldiers.retained[source as usize];
            let world = item.world_matrix;
            let root = upright_z(world.w_axis.truncate());
            let yaw = world.x_axis.z.atan2(world.x_axis.x);
            if tick <= motion.tick || (!motion.dead && root == motion.root && yaw == motion.yaw
                && motion.velocity.length_squared() < 0.01) { continue; }
            // Interpolate the root on every draw. For distant walkers, solve
            // the cosmetic joints at most once per logic frame. Full collections
            // still deliver every new pose, shot, selection and death immediately.
            if !motion.engaged && !motion.dead && !motion.airborne && motion.health >= 1.
                && item.selection_flash_intensity <= 0. && tick - motion.tick < 1.
                && let Some(vp) = camera
            {
                let clip = vp * world.w_axis;
                let top = clip + vp.y_axis * (13. * motion.scale);
                if clip.w > 0. && top.w > 0.
                    && (top.y / top.w - clip.y / clip.w).abs() * height < 52.
                {
                    small += 1;
                    continue;
                }
            }
            let ground = |x, z| deck.or_else(|| {
                terrain.and_then(|t| t.rendered_ground_height(x, z, relief))
                    .or_else(|| frame.world_env.sample_gameplay_terrain_height(x, z))
                    .map(|h| h + self.ruins.thick(x, z))
            });
            motion.tick = tick;
            motion.root = root;
            motion.yaw = yaw;
            if let Some(palette) = self.soldiers.pose(key, &outfit, &Drive { motion, ground: &ground }, world) {
                self.soldiers.retained[source as usize].motion = motion;
                item.admitted_skin = Some(AdmittedSkin::Pose(palette));
            }
        }
        log::debug!(
            "Retained infantry: {} draws, {} sub-26px pose holds, {} solves, {} new palettes",
            self.soldiers.retained.len(), small,
            self.soldiers.solves - before.0, self.soldiers.allocations - before.1,
        );
    }
}
