//! Enhanced sinking wrecks: a dead hull or floating wreck first rides the
//! swell, then floods, lists toward bow or stern and settles below the
//! surface while air boils up and rings widen from it.
//!
//! Render-only and owned by one render pipeline. The clock is counted in
//! logic frames from the slow death's start, or else from the first frame
//! this renderer saw the wreck doomed, so the pose is independent of the
//! display rate. A scheduled removal compresses the timeline so the settle
//! completes first. Classic never reaches this path.

use super::UnitRenderInput;
use crate::game_logic::ObjectId;
use std::collections::HashMap;

/// Forget a wreck this many logic frames after it was last drawn.
const FORGET_FRAMES: u32 = 300;

#[derive(Default)]
pub(crate) struct SinkingHulls {
    /// First doomed logic frame and the last frame each wreck was drawn.
    clocks: HashMap<ObjectId, (u32, u32)>,
    /// Air sites admitted this draw: squared camera distance, site, phase.
    rings: Vec<(f32, [[f32; 4]; 2])>,
    /// Newest logic frame drawn.
    latest: u32,
}

impl UnitRenderInput {
    /// An afloat hull that is dying or whose authored lifetime will remove it.
    pub(crate) fn is_sinking_wreck(&self) -> bool {
        self.float_enabled && (self.destroyed || self.float_sink_until.is_some())
    }
}

impl SinkingHulls {
    pub(crate) fn begin_draw(&mut self) {
        self.rings.clear();
    }

    /// Enhanced instance for an afloat hull: a sinking wreck floods and
    /// settles, any other hull rides the swell; Classic keeps `instance`.
    #[cfg(feature = "game_client")]
    pub(crate) fn instance(
        &mut self,
        u: &UnitRenderInput,
        instance: Option<glam::Mat4>,
        terrain: Option<&game_client::terrain::terrain_visual::TerrainVisualImpl>,
        ground: Option<&generals_sim::environment::EnvironmentField>,
        camera: glam::Vec3,
    ) -> Option<glam::Mat4> {
        use game_client::terrain::water_buoyancy::{kept_instance_yaw, sink_phase, HullSpan};
        let Some(terrain) = terrain.filter(|t| t.surface_detail_enabled()) else {
            return instance;
        };
        if !u.is_sinking_wreck() {
            return u.enhanced_float_instance(instance, Some(terrain), ground);
        }
        let now = u.logic_frame;
        self.latest = self.latest.max(now);
        let clock = self.clocks.entry(u.id).or_insert((now, now));
        clock.1 = now;
        let start = u.float_sink_since.unwrap_or(clock.0).min(now);
        let remaining = u.float_sink_until.map(|until| until.saturating_sub(start));
        let phase = sink_phase(now - start, remaining);
        let at = glam::Vec2::new(u.position.x, u.position.z);
        let stir = ground.filter(|g| !g.is_empty()).map_or(0.0, |g| g.sample(at).disturbance);
        let bow_first = u.id.0 % 2 == 0;
        let Some(pose) = terrain.sinking_float_pose(
            u.position,
            u.orientation,
            u.selection_radius,
            stir,
            phase.fraction,
            bow_first,
        ) else {
            return instance;
        };
        if phase.release > 0.0 {
            let hull = HullSpan::from_radius(u.selection_radius);
            let seed = (u.id.0 as f32 * 0.618_034).fract() * 17.0;
            self.rings.push((
                u.position.distance_squared(camera),
                [
                    [u.position.x, u.position.y, u.position.z, hull.half_length * 0.8],
                    [phase.flood_seconds, phase.release, seed, 0.0],
                ],
            ));
        }
        Some(pose.instance(kept_instance_yaw(instance)))
    }

    /// Admit the nearest air sites to the water shader and forget wrecks
    /// that stopped drawing long ago.
    #[cfg(feature = "game_client")]
    pub(crate) fn finish_draw(
        &mut self,
        terrain: Option<&mut game_client::terrain::terrain_visual::TerrainVisualImpl>,
    ) {
        let latest = self.latest;
        // A restored or rewound world starts its clocks again.
        self.clocks.retain(|_, (_, seen)| *seen <= latest && latest - *seen <= FORGET_FRAMES);
        self.rings.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(terrain) = terrain {
            terrain.admit_sink_rings(self.rings.iter().map(|(_, ring)| *ring));
        }
    }

    #[cfg(test)]
    pub(crate) fn tracked(&self) -> usize {
        self.clocks.len()
    }
}
