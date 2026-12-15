//! One immutable sample for the scene and its reflection. Coordinates are
//! renderer Y-up until the particle boundary. See surface_flow.wgsl.
use super::TerrainVisualImpl;
use glam::Vec2;

const SAMPLE_TICKS: u32 = 6;

// Completed logic-frame samples drive water, canopy recovery and airborne drift.
#[derive(Default, Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub(super) struct WashSamples {
    pub(super) sources: [[[f32; 4]; 4]; 3],
    pub(super) weights: [f32; 4],
}

#[derive(Default, Debug, Clone)]
pub(super) struct SurfaceHistory {
    pub(super) samples: WashSamples,
    tick: Option<u32>,
}

impl TerrainVisualImpl {
    pub fn clear_surface_motion(&mut self) {
        self.surface_wakes = [[0.; 4]; 4];
        self.surface_history = SurfaceHistory::default();
    }

    /// Sample visible pressure at 5 Hz. A sample fades in from zero and
    /// spreads over the next 18 logic ticks. Repeated presents are inert.
    pub fn observe_surface_motion(&mut self, tick: u32) {
        if self.surface_detail_flags & 8 == 0 {
            self.surface_history = SurfaceHistory::default();
            return;
        }
        let history = &mut self.surface_history;
        let previous = history.tick.replace(tick);
        if previous == Some(tick) {
            return;
        }
        let samples = &mut history.samples;
        let steps = previous
            .filter(|&prev| tick > prev)
            .map(|prev| tick / SAMPLE_TICKS - prev / SAMPLE_TICKS)
            .unwrap_or(3)
            .min(3) as usize;
        if steps != 0 {
            samples.sources.rotate_right(steps);
            samples.sources[..steps].fill(Default::default());
            samples.sources[0] = self.surface_wakes;
            for source in &mut samples.sources[0] {
                if source[3] <= 0. {
                    *source = [0.; 4];
                }
            }
        }
        if samples.sources.iter().all(|s| s[0][3] == 0.) {
            samples.weights = [0.; 4];
            return;
        }
        let t = (tick % SAMPLE_TICKS) as f32 / SAMPLE_TICKS as f32;
        samples.weights = [t, 1. - 0.65 * t, 0.35 * (1. - t), t];
    }

    /// Frozen visible sources in renderer coordinates. Signed radius
    /// distinguishes downwash (+) from a moving hull or chassis (-).
    pub fn admit_surface_wakes(&mut self, sources: impl IntoIterator<Item = [f32; 4]>) {
        self.surface_wakes =
            Self::select_surface_wakes(sources.into_iter().map(|s| [s, s])).map(|s| s[0]);
    }

    // Keep tick positions and interpolated display positions paired through culling.
    pub fn select_surface_wakes(
        sources: impl IntoIterator<Item = [[f32; 4]; 2]>,
    ) -> [[[f32; 4]; 2]; 4] {
        let mut selected = [[[0.; 4]; 2]; 4];
        // Keep broad rotor disturbances ahead of narrow ground wakes.
        let mut rotors = 0;
        let mut used = 0;
        for source in sources {
            if source[0][3] > 0. {
                selected[rotors..].rotate_right(1);
                selected[rotors] = source;
                rotors += 1;
                if rotors == selected.len() {
                    break;
                }
            } else if used < selected.len() {
                selected[used] = source;
            }
            used = (used + 1).min(selected.len());
        }
        selected
    }

    pub fn present_surface_wakes(&mut self, sources: [[[f32; 4]; 2]; 4], tick: u32) {
        self.surface_wakes = sources.map(|s| s[0]);
        self.observe_surface_motion(tick);
        self.surface_wakes = sources.map(|s| s[1]);
    }

    pub fn surface_wakes(&self) -> [[f32; 4]; 4] {
        self.surface_wakes
    }
}

#[derive(Default)]
pub struct SurfaceAirflow {
    pub(crate) wind: Vec2,
    live: [[f32; 4]; 4],
    history: WashSamples,
    epoch: u32,
}

impl TerrainVisualImpl {
    pub fn has_rotor_wash(&self) -> bool {
        self.surface_wakes[0][3] > 0.
            || self
                .surface_history
                .samples
                .sources
                .iter()
                .any(|group| group[0][3] > 0.)
    }

    pub fn surface_airflow(&self, wind: Vec2) -> SurfaceAirflow {
        SurfaceAirflow {
            wind,
            live: self.surface_wakes,
            history: self.surface_history.samples,
            epoch: self.surface_history.tick.unwrap_or_default() / SAMPLE_TICKS,
        }
    }
}

impl SurfaceAirflow {
    #[cfg(test)]
    pub(crate) fn test_sources(live: [[f32; 4]; 4]) -> Self {
        Self {
            live,
            ..Default::default()
        }
    }
    // Each cohort keeps its original footprint and bearing when the aircraft
    // moves, changes order in the visible list, or leaves the view.
    pub(crate) fn dust_sources(&self) -> impl Iterator<Item = ([f32; 4], f32, u32)> + '_ {
        self.history
            .sources
            .iter()
            .enumerate()
            .rev()
            .flat_map(|(i, sources)| {
                let age = (i as f32 + self.history.weights[3]) / self.history.sources.len() as f32;
                let birth = self.epoch.wrapping_sub(i as u32);
                sources
                    .iter()
                    .copied()
                    .take_while(|s| s[3] > 0.)
                    .map(move |source| (source, age, birth))
            })
    }

    pub(crate) fn is_still(&self) -> bool {
        self.wind == Vec2::ZERO && self.live[0][3] == 0. && self.history.weights == [0.; 4]
    }

    pub(crate) fn clearance(gap: f32, radius: f32) -> f32 {
        if radius > 0. {
            (gap / 8.).clamp(0., 1.) * (1. - 0.30 * gap / radius).max(0.)
        } else if radius < 0. {
            (1. - 1.8 * gap.abs() / radius.abs()).max(0.)
        } else {
            0.
        }
    }

    pub(crate) fn velocity(&self, point: Vec2, height: f32) -> Vec2 {
        let mut flow = self.wind;
        let mut sample = |sources: &[[f32; 4]; 4], spread: f32, weight: f32| {
            for &[x, altitude, z, radius] in sources {
                if radius == 0. {
                    break;
                }
                let offset = (point - Vec2::new(x, z)) / (radius.abs() * spread);
                let envelope = 1. - offset.length_squared();
                if envelope <= 0. {
                    continue;
                }
                let response = if radius > 0. { 2.4 } else { 0.7 };
                flow += offset
                    * (response
                        * weight
                        * envelope
                        * envelope
                        * Self::clearance(altitude - height, radius));
            }
        };
        sample(&self.live, 1., 1.);
        for (i, sources) in self.history.sources.iter().enumerate() {
            let weight = self.history.weights[i];
            if weight > 0. {
                let age = (i as f32 + self.history.weights[3]) / 3.;
                sample(sources, 1. + 0.62 * age, weight * 0.38);
            }
        }
        flow.clamp_length_max(1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotor_dust_stays_at_pickup_and_clears_after_departure_or_rewind() {
        let mut map = TerrainVisualImpl::new();
        map.set_surface_detail(true, false);
        let rotor = [10., 34., 20., 30.];
        let moved = [300., 34., 20., 30.];
        let sources = |r| TerrainVisualImpl::select_surface_wakes([[r, r]]);
        map.present_surface_wakes(sources(moved), 7);
        map.clear_surface_motion();
        assert!(!map.has_rotor_wash());
        map.present_surface_wakes(sources(rotor), 7);
        let (_, age, birth) = map
            .surface_airflow(Vec2::ZERO)
            .dust_sources()
            .next()
            .unwrap();
        map.present_surface_wakes(sources(moved), 13);
        let air = map.surface_airflow(Vec2::ZERO);
        let deposits = air.dust_sources().collect::<Vec<_>>();
        assert_eq!(deposits.len(), 2);
        assert_eq!(deposits[0].0, rotor);
        assert_eq!(deposits[0].2, birth);
        assert!(deposits[0].1 > age);
        assert_eq!(deposits[1].0, moved);
        map.present_surface_wakes(Default::default(), 19);
        assert!(map.has_rotor_wash());
        map.present_surface_wakes(Default::default(), 30);
        assert!(!map.has_rotor_wash());
        map.present_surface_wakes(sources(rotor), 36);
        map.present_surface_wakes(Default::default(), 2);
        assert!(!map.has_rotor_wash());
    }

    #[test]
    fn wake_stays_at_the_departure_point_then_decays() {
        let mut map = TerrainVisualImpl::new();
        map.set_surface_detail(true, false);
        let rotor = [10., 34., 20., 30.];
        map.present_surface_wakes(TerrainVisualImpl::select_surface_wakes([[rotor, rotor]]), 6);
        let wind = Vec2::new(0., 0.05);
        let point = Vec2::new(22., 20.);
        let live = map.surface_airflow(wind);
        assert_eq!(live.velocity(point, 35.), wind);
        assert_eq!(live.velocity(point, -70.), wind);
        assert_eq!(live.velocity(point + Vec2::X * 50., 4.), wind);
        let initial = live.velocity(point, 4.);
        assert!(initial.x > 0.);
        map.present_surface_wakes(Default::default(), 12);
        let echo = map.surface_airflow(wind).velocity(point, 4.);
        assert!(echo.x > 0. && echo.x < initial.x);
        map.present_surface_wakes(Default::default(), 12);
        assert_eq!(map.surface_airflow(wind).velocity(point, 4.), echo);
        map.present_surface_wakes(Default::default(), 24);
        assert_eq!(map.surface_airflow(wind).velocity(point, 4.), wind);
        assert_eq!(live.velocity(point, 4.), initial);
    }
}
