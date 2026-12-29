//! Completed ticks leave world-space deposits. Projection and interpolation
//! only affect the current view. Renderer coordinates are Y-up.
use super::{
    SurfaceView, TerrainVisualImpl,
    flow_grid::{FlowGrid, Sources, WindShelter},
};
use glam::Vec2;
use generals_sim::airflow::{self, WingWake};

const SAMPLE_TICKS: u32 = 6;

#[derive(Default, Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub(super) struct WashSamples {
    pub(super) sources: [Sources; 3],
    pub(super) weights: [f32; 4],
    pub(super) grid: FlowGrid,
    shelter: WindShelter,
    pub(super) cover: super::flow_grid::SurfaceCover,
}

impl WashSamples {
    pub(super) fn reindex(&mut self, live: &Sources) {
        self.cover = Default::default();
        self.grid = FlowGrid::default();
        self.grid.index(0, live, 1.);
        for (i, sources) in self.sources.iter().enumerate() {
            let age = (i as f32 + self.weights[3]) / 3.;
            self.grid.index(i + 1, sources, 1. + 0.62 * age);
        }
    }
}

#[derive(Default, Debug, Clone)]
pub(super) struct SurfaceHistory {
    pub(super) samples: WashSamples,
    displayed_epoch: u32,
    tick: u32,
    #[cfg(test)]
    fixture: SurfaceDeposits,
}

/// World-space wakes shared by consecutive immutable snapshots. The fourth
/// cohort survives until interpolation crosses the 5 Hz sample boundary.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct SurfaceDeposits {
    cohorts: [Option<std::sync::Arc<Vec<[f32; 4]>>>; 4],
    consecutive: bool,
    tick: Option<u32>,
}

impl SurfaceDeposits {
    /// Return storage only when entering a new sample interval. Even when
    /// no draw observes this tick, the next snapshot inherits its deposits.
    pub fn advance(&mut self, tick: u32) -> Option<&mut Vec<[f32; 4]>> {
        let previous = self.tick.replace(tick);
        if previous == Some(tick) {
            return None;
        }
        self.consecutive = previous.is_some_and(|prev| prev.checked_add(1) == Some(tick));
        let capacity = self.cohorts.len();
        let steps = previous
            .filter(|&prev| tick > prev)
            .map(|prev| tick / SAMPLE_TICKS - prev / SAMPLE_TICKS)
            .map_or(capacity, |n| (n as usize).min(capacity));
        if steps == 0 {
            return None;
        }
        self.cohorts.rotate_right(steps);
        self.cohorts[..steps].fill(None);
        Some(std::sync::Arc::make_mut(self.cohorts[0].insert(Default::default())))
    }
}

impl TerrainVisualImpl {
    pub fn clear_surface_motion(&mut self) {
        self.water_fx.surface_wakes = Sources::default();
        self.water_fx.surface_history = SurfaceHistory::default();
    }

    pub fn present_surface_wakes(
        &mut self, view: SurfaceView, live: Sources, alpha: Option<f32>, deposits: &SurfaceDeposits,
    ) {
        let history = &mut self.water_fx.surface_history;
        let tick = deposits.tick.unwrap_or_default();
        history.tick = tick;
        let lag = alpha
            .filter(|a| deposits.consecutive && a.is_finite())
            .map_or(0., |a| 1. - a.clamp(0., 1.));
        // Keep absolute clocks integral. Conversion to float at large
        // simulation ticks would otherwise lose the sub-frame fraction.
        let phase = (tick % SAMPLE_TICKS) as f32 - lag;
        let skip = usize::from(phase < 0.);
        history.displayed_epoch = tick / SAMPLE_TICKS - skip as u32;
        let t = (phase + skip as f32 * SAMPLE_TICKS as f32) / SAMPLE_TICKS as f32;
        let samples = &mut history.samples;
        self.water_fx.surface_wakes = live;
        for (out, cohort) in samples.sources.iter_mut().zip(&deposits.cohorts[skip..]) {
            *out = view.select(cohort.iter().flat_map(|v| v.iter().copied()));
        }
        samples.weights = if samples.sources.iter().all(|s| s[0][3] == 0.) {
            [0.; 4]
        } else {
            [t, 1. - 0.65 * t, 0.35 * (1. - t), t]
        };
        samples.reindex(&live);
    }
}

#[cfg(test)]
impl TerrainVisualImpl {
    fn observe_surface_motion(&mut self, tick: u32, sources: impl IntoIterator<Item = [f32; 4]>) {
        if let Some(sample) = self.water_fx.surface_history.fixture.advance(tick) {
            sample.extend(sources.into_iter().filter(|s| s[3] != 0.));
        }
    }

    fn project_fixture(&mut self, view: SurfaceView, live: Sources, alpha: Option<f32>) {
        let deposits = self.water_fx.surface_history.fixture.clone();
        self.present_surface_wakes(view, live, alpha, &deposits);
    }

    pub(crate) fn admit_surface_wakes<const N: usize>(
        &mut self,
        sources: [[[f32; 4]; 2]; N],
        tick: u32,
    ) {
        let view = SurfaceView::new(glam::Mat4::from_scale(glam::Vec3::splat(0.0001)));
        self.observe_surface_motion(tick, sources.map(|s| s[0]));
        self.project_fixture(view, view.select(sources.map(|s| s[1])), None);
    }
}

#[derive(Default)]
pub struct SurfaceAirflow {
    pub(crate) wind: Vec2,
    wings: Vec<WingWake>,
    wing_cells: Vec<FlowGrid>,
    live: Sources,
    history: WashSamples,
    epoch: u32,
}

impl TerrainVisualImpl {
    pub fn has_rotor_wash(&self) -> bool {
        self.water_fx.surface_wakes[0][3] > 0.
            || self
                .water_fx.surface_history
                .samples
                .sources
                .iter()
                .any(|group| group[0][3] > 0.)
    }

    pub fn set_surface_cover(
        &mut self, view: SurfaceView,
        wings: impl Iterator<Item = WingWake>,
        buildings: impl Iterator<Item = airflow::AirObstacle>,
    ) {
        let tick = self.water_fx.surface_history.tick;
        self.set_foundations(tick, buildings);
        self.project_surface_cover(view, wings);
    }

    /// Between publications the tree buffer is on loan to the worker. Keep
    /// projecting the last admitted walls onto the interpolated wake grid.
    pub fn project_surface_cover(&mut self, view: SurfaceView, wings: impl Iterator<Item = WingWake>) {
        let samples = &mut self.water_fx.surface_history.samples;
        samples.cover = super::flow_grid::SurfaceCover::collect(
            view, &self.water_fx.surface_wakes, &samples.sources, wings, self.overlays.ground_memory_gpu.walls.iter().copied(),
        );
    }

    /// Static contact survives reduced motion and does not depend on active wakes.
    pub fn set_foundations(&mut self, tick: u32, buildings: impl Iterator<Item = airflow::AirObstacle>) {
        let state = &mut self.overlays.ground_memory_gpu;
        let epoch = (tick / SAMPLE_TICKS, self.vegetation.tree_buffer.trees().len());
        if state.wall_epoch == Some(epoch) {
            let (min, max) = buildings.size_hint();
            if min <= state.walls.len() && max.is_none_or(|n| n >= state.walls.len()) { return; }
        }
        state.incoming.clear();
        state.incoming.extend(buildings);
        let changed = state.incoming != state.walls;
        if changed {
            std::mem::swap(&mut state.walls, &mut state.incoming);
        }
        if changed || state.wall_epoch.map(|e| e.1) != Some(epoch.1) {
            self.vegetation.tree_buffer.fit_crowns(&state.walls);
        }
        state.wall_epoch = Some(epoch);
        if changed && let (Some(device), Some(layout)) = (self.gpu.device.clone(), state.layout.clone()) {
            self.bind_foundations(&device, &layout);
        }
    }

    pub fn needs_wind_shelter(&self) -> bool {
        self.has_rotor_wash() || self.water_fx.surface_history.samples.cover.has_wings()
    }

    /// Current intact spans screen both live and lingering downwash.
    pub fn set_wind_shelter(&mut self, spans: impl IntoIterator<Item = [glam::Vec3; 4]>) {
        self.water_fx.surface_history.samples.shelter = WindShelter::collect(spans);
    }

    pub fn surface_airflow(&self, wind: Vec2) -> SurfaceAirflow {
        SurfaceAirflow {
            wind,
            wings: Vec::new(),
            wing_cells: Vec::new(),
            live: self.water_fx.surface_wakes,
            history: self.water_fx.surface_history.samples,
            epoch: self.water_fx.surface_history.displayed_epoch,
        }
    }
}

/// Lateral transport and downward mixing are independent. Opposing winds
/// can cancel out while the air under the rotors is still moving down.
pub(crate) struct AirSample {
    pub(crate) lateral: Vec2,
    pub(crate) downwash: f32,
}

impl SurfaceAirflow {
    pub fn with_wings(mut self, wings: impl Iterator<Item = WingWake>) -> Self {
        // Four 32-bit masks per grid. Keep additional groups in source
        // order so a crowded sky never evicts a nearby wake.
        for wing in wings {
            let slot = self.wings.len() % 128;
            if slot == 0 {
                self.wing_cells.push(FlowGrid::default());
            }
            self.wing_cells[self.wings.len() / 128].index_wake(slot, wing);
            self.wings.push(wing);
        }
        self
    }

    #[cfg(test)]
    pub(crate) fn test_sources(live: [[f32; 4]; 4]) -> Self {
        let mut out = Self::default();
        out.live[..4].copy_from_slice(&live);
        out.history.reindex(&out.live);
        out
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

    /// Rotors as they are now, Z up, with the reach of their wash.
    pub(crate) fn rotors(&self) -> impl Iterator<Item = (glam::Vec3, f32)> + '_ {
        self.live.iter().filter(|s| s[3] > 0.).map(|&[x, altitude, y, radius]| (glam::Vec3::new(x, y, altitude), radius))
    }

    pub(crate) fn is_still(&self) -> bool {
        self.wings.is_empty() && self.wind == Vec2::ZERO && self.live[0][3] == 0. && self.history.weights == [0.; 4]
    }

    pub(crate) fn clearance(gap: f32, radius: f32) -> f32 {
        if radius > 0. {
            airflow::rotor_clearance(gap, radius)
        } else if radius < 0. {
            (1. - 1.8 * gap.abs() / radius.abs()).max(0.)
        } else {
            0.
        }
    }

    #[cfg(test)]
    fn velocity(&self, point: Vec2, height: f32) -> Vec2 {
        self.sample(point, height).lateral
    }

    #[cfg(test)]
    fn sample(&self, point: Vec2, height: f32) -> AirSample {
        self.sample_exposed(point, height, |_| true)
    }

    pub(crate) fn sample_exposed(
        &self, point: Vec2, height: f32, exposed: impl Fn(glam::Vec3) -> bool,
    ) -> AirSample {
        let mut downwash = 0.;
        let mut flow = self.wind;
        let masks = self.history.grid.candidates(point);
        if masks == [0; 4] && self.wings.is_empty() {
            return AirSample { lateral: flow.clamp_length_max(1.), downwash };
        }
        let ceiling = self.history.shelter.ceiling(point, height);
        for (grid, group) in self.wing_cells.iter().zip(self.wings.chunks(128)) {
            for (offset, mut mask) in grid.candidates(point).into_iter().enumerate() {
                while mask != 0 {
                    let wing = group[offset * 32 + mask.trailing_zeros() as usize];
                    mask &= mask - 1;
                    if wing.origin.y < ceiling {
                        let delta = wing.sample(glam::Vec3::new(point.x, height, point.y));
                        if delta != Vec2::ZERO && exposed(wing.origin) {
                            flow += delta;
                        }
                    }
                }
            }
        }
        let mut sample = |sources: &Sources, mut mask: u32, spread: f32, weight: f32| {
            while mask != 0 {
                let [x, altitude, z, radius] = sources[mask.trailing_zeros() as usize];
                mask &= mask - 1;
                let offset = (point - Vec2::new(x, z)) / (radius.abs() * spread);
                let envelope = 1. - offset.length_squared();
                if envelope <= 0. || (radius > 0. && altitude >= ceiling) {
                    continue;
                }
                if radius > 0. {
                    let (outward, pressure) = airflow::rotor(offset, altitude - height, radius);
                    if pressure <= 0. || !exposed(glam::Vec3::new(x, altitude, z)) {
                        continue;
                    }
                    downwash += weight * pressure;
                    flow += weight * outward;
                } else {
                    let strength = Self::clearance(altitude - height, radius);
                    if strength > 0. && exposed(glam::Vec3::new(x, altitude, z)) {
                        flow += offset * (0.7 * weight * envelope * envelope * strength);
                    }
                }
            }
        };
        sample(&self.live, masks[0], 1., 1.);
        for (i, sources) in self.history.sources.iter().enumerate() {
            let weight = self.history.weights[i];
            if weight > 0. {
                let age = (i as f32 + self.history.weights[3]) / 3.;
                sample(sources, masks[i + 1], 1. + 0.62 * age, weight * 0.38);
            }
        }
        AirSample { lateral: flow.clamp_length_max(1.), downwash: downwash.min(1.) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wing_grid_keeps_late_sources_and_respects_intact_decks() {
        use glam::Vec3;
        let wake = WingWake::new(Vec3::new(15., 22., 0.), Vec3::X * 80., 15.).unwrap();
        let far = WingWake::new(Vec3::splat(512.), Vec3::X * 80., 15.).unwrap();
        let mut air = SurfaceAirflow::default()
            .with_wings(std::iter::repeat_n(far, 129).chain([wake]));
        let p = Vec2::new(-7., 0.);
        let expected = wake.sample(Vec3::new(p.x, 5., p.y));
        assert!(expected.x > 0.);
        assert_eq!(air.velocity(p, 5.), expected);
        air.history.shelter = WindShelter::collect([[
            Vec3::new(-20., -20., 12.), Vec3::new(20., -20., 12.),
            Vec3::new(20., 20., 12.), Vec3::new(-20., 20., 12.),
        ]]);
        assert_eq!(air.velocity(p, 5.), Vec2::ZERO);
        assert!(air.velocity(p, 14.).x > 0.);
    }

    #[test]
    fn sloped_shelter_separates_rotors_without_erasing_ambient_wind() {
        use glam::Vec3;
        let mut air = SurfaceAirflow::test_sources([
            [0., 30., 0., 40.], [0., 12., 0., 40.], [0.; 4], [0.; 4],
        ]);
        air.wind = Vec2::Y * 0.25;
        let blocked = air.sample_exposed(Vec2::ZERO, 4., |_| false);
        assert_eq!(blocked.downwash, 0.);
        assert_eq!(blocked.lateral, air.wind);
        let deck = [
            Vec3::new(-20., -20., 10.), Vec3::new(20., -20., 10.),
            Vec3::new(20., 20., 30.), Vec3::new(-20., 20., 30.),
        ];
        let p = Vec2::new(5., 0.);
        let open = air.velocity(p, 0.);
        air.history.shelter = WindShelter::collect([deck]);
        assert_eq!(air.sample(Vec2::ZERO, 14.).downwash, 0.);
        assert!(air.sample(Vec2::ZERO, 21.).downwash > 0.);
        let screened = air.velocity(p, 0.);
        assert!(screened.x > 0. && screened.x < open.x);
        assert_eq!(screened.y, air.wind.y);
        assert_eq!(air.velocity(Vec2::new(5., -18.), 0.), air.wind);
        assert!(air.velocity(p, 21.).x > 0.);
        assert!(air.velocity(Vec2::new(21., 0.), 0.).x > 0.);
        assert_eq!(air.history.shelter.ceiling(p + Vec2::splat(512.), 0.), f32::MAX);
        let mut reversed = deck;
        reversed.reverse();
        air.history.shelter = WindShelter::collect([reversed; 32]);
        assert_eq!(air.velocity(p, 0.), screened);
        air.wind = Vec2::Y * 2.;
        assert_eq!(air.velocity(Vec2::splat(200.), 0.), Vec2::Y);
    }

    #[test]
    fn a_pan_recovers_offscreen_history_even_after_the_view_budget_is_full() {
        let mut map = TerrainVisualImpl::new();
        map.hold_still(false);
        let view = |x: f32| {
            SurfaceView::new(
                glam::Mat4::from_scale(glam::Vec3::splat(0.01))
                    * glam::Mat4::from_translation(glam::Vec3::new(-x, 0., 0.)),
            )
        };
        let local = view(0.);
        let remote = view(1000.);
        let distant = [1000., 34., 0., 30.];
        let crowd = (0..40).map(|x| [x as f32, 34., 0., 30.]);
        map.observe_surface_motion(6, crowd.chain([distant]));
        map.project_fixture(local, Sources::default(), None);
        assert_eq!(map.surface_airflow(Vec2::ZERO).dust_sources().count(), 32);
        // No draw for the next six ticks. The aircraft has left by tick 12.
        map.observe_surface_motion(12, []);
        map.project_fixture(remote, Sources::default(), None);
        let flow = map.surface_airflow(Vec2::ZERO);
        assert_eq!(flow.dust_sources().count(), 1);
        assert_eq!(flow.dust_sources().next().unwrap().0, distant);
        let p = Vec2::new(1010., 0.);
        assert!(flow.velocity(p, 0.).x > 0.);
        map.project_fixture(local, Sources::default(), None);
        assert_eq!(map.surface_airflow(Vec2::ZERO).velocity(p, 0.), Vec2::ZERO);
        map.observe_surface_motion(12, [distant]);
        map.project_fixture(remote, Sources::default(), None);
        assert_eq!(
            map.surface_airflow(Vec2::ZERO).velocity(p, 0.),
            flow.velocity(p, 0.)
        );
        map.observe_surface_motion(24, []);
        map.project_fixture(remote, Sources::default(), None);
        assert!(!map.has_rotor_wash());
    }

    #[test]
    fn rotor_dust_stays_at_pickup_and_clears_after_departure_or_rewind() {
        let mut map = TerrainVisualImpl::new();
        map.hold_still(false);
        let rotor = [10., 34., 20., 30.];
        let moved = [300., 34., 20., 30.];
        let sources = |r| [[r, r]];
        map.admit_surface_wakes(sources(moved), 7);
        map.clear_surface_motion();
        assert!(!map.has_rotor_wash());
        map.admit_surface_wakes(sources(rotor), 7);
        let (_, age, birth) = map
            .surface_airflow(Vec2::ZERO)
            .dust_sources()
            .next()
            .unwrap();
        map.admit_surface_wakes(sources(moved), 13);
        let air = map.surface_airflow(Vec2::ZERO);
        let deposits = air.dust_sources().collect::<Vec<_>>();
        assert_eq!(deposits.len(), 2);
        assert_eq!(deposits[0].0, rotor);
        assert_eq!(deposits[0].2, birth);
        assert!(deposits[0].1 > age);
        assert_eq!(deposits[1].0, moved);
        map.admit_surface_wakes([], 19);
        assert!(map.has_rotor_wash());
        map.admit_surface_wakes([], 30);
        assert!(!map.has_rotor_wash());
        map.admit_surface_wakes(sources(rotor), 36);
        map.admit_surface_wakes([], 2);
        assert!(!map.has_rotor_wash());
    }

    #[test]
    fn wake_stays_at_the_departure_point_then_decays() {
        let mut map = TerrainVisualImpl::new();
        map.hold_still(false);
        let rotor = [10., 34., 20., 30.];
        map.admit_surface_wakes([[rotor, rotor]], 6);
        let wind = Vec2::new(0., 0.05);
        let point = Vec2::new(22., 20.);
        let live = map.surface_airflow(wind);
        assert_eq!(live.velocity(point, 35.), wind);
        assert_eq!(live.velocity(point, -150.), wind);
        assert_eq!(live.velocity(point + Vec2::X * 50., 4.), wind);
        let initial = live.velocity(point, 4.);
        assert!(initial.x > 0.);
        map.admit_surface_wakes([], 12);
        let center = Vec2::new(10., 20.);
        let residual = map.surface_airflow(wind).sample(center, 4.).downwash;
        assert!(residual > 0. && residual < live.sample(center, 4.).downwash);
        let echo = map.surface_airflow(wind).velocity(point, 4.);
        assert!(echo.x > 0. && echo.x < initial.x);
        map.admit_surface_wakes([], 12);
        assert_eq!(map.surface_airflow(wind).velocity(point, 4.), echo);
        map.admit_surface_wakes([], 24);
        assert_eq!(map.surface_airflow(wind).velocity(point, 4.), wind);
        assert_eq!(live.velocity(point, 4.), initial);
        assert_eq!(map.surface_airflow(wind).sample(center, 4.).downwash, 0.);
    }

    #[test]
    fn display_phase_advances_wash_smoothly_through_the_retiring_tick() {
        let mut map = TerrainVisualImpl::new();
        map.hold_still(false);
        let view = SurfaceView::new(glam::Mat4::IDENTITY);
        let rotor = [0., 24., 0., 40.];
        // At this tick a float frame counter cannot represent quarter frames.
        let start = 18_000_000;
        map.observe_surface_motion(start, [rotor]);
        for tick in start + 1..=start + 18 {
            map.observe_surface_motion(tick, []);
            for alpha in [0., 0.25, 0.5, 0.75] {
                map.project_fixture(view, Sources::default(), Some(alpha));
                let air = map.surface_airflow(Vec2::ZERO);
                let (source, age, birth) = air.dust_sources().next().unwrap();
                assert_eq!(birth, start / SAMPLE_TICKS);
                assert_eq!(source, rotor);
                let expected = ((tick - start - 1) as f32 + alpha) / 18.;
                assert!((age - expected).abs() < 1e-6);
            }
        }
        map.project_fixture(view, Sources::default(), None);
        assert!(!map.has_rotor_wash());
        // Seeking back cannot interpolate across timelines.
        map.observe_surface_motion(start, [rotor]);
        map.project_fixture(view, Sources::default(), Some(0.25));
        assert_eq!(
            map.surface_airflow(Vec2::ZERO)
                .dust_sources()
                .next()
                .unwrap()
                .1,
            0.
        );
    }
}
