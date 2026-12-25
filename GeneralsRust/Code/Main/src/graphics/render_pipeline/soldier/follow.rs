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
    ) -> Option<Arc<Vec<Mat4>>> {
        let root = upright_z(world.w_axis.truncate());
        let ahead = world.x_axis.truncate();
        let dead = unit.destroyed || object.is_some_and(|o| o.health_max > 0. && o.health_current <= 0.);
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
        let target = object.and_then(|o| o.attack_target)
            .and_then(|id| frame?.objects.by_id(id))
            .map(|o| upright_z(o.position) + Vec3::Z * if o.is_structure { 12. } else { 8. });
        let act = if unit.parachuting { Act::Parachute }
            else if unit.is_surrendered { Act::Surrender }
            else if !unit.moving && (unit.using_ability || matches!(unit.ai_state_ordinal, 7 | 8 | 14 | 19)) { Act::Work }
            else { Act::None };
        let drive = Drive {
            generation: unit.draw_playback_identity.as_ref().map_or(0, |id| id.object_generation()),
            tick,
            root,
            yaw: ahead.z.atan2(ahead.x),
            scale,
            velocity: upright_z(unit.velocity),
            engaged: unit.attacking || unit.is_firing_weapon || unit.is_aiming_weapon,
            target,
            fired: shots.iter().map(|shot| shot.discharge.sequence).max().unwrap_or(0),
            health: object.map_or(1., |o| (o.health_current / o.health_max.max(1.)).clamp(0., 1.)),
            shove: unit.local_lean,
            dead,
            ash: unit.ash,
            scatter: Vec2::new(unit.topple_dir_x, unit.topple_dir_y),
            // On his way up or down a heap he keeps his feet.
            airborne: root.z - below > 1.4 * scale && !unit.rests_on_ground,
            prone: unit.prone,
            panic: unit.is_panicking,
            loaded: unit.stored_supplies > 0,
            act,
            ground: &ground,
        };
        self.pose(key, outfit, &drive, world)
    }
}
