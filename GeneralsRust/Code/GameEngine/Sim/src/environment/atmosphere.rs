//! Lagrangian parcels of rising air. Units are Y-up world coordinates and
//! seconds. Only occupied air travels. No scene, wall clock or visual RNG.
use glam::{Vec2, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};

const DT: f32 = crate::time::LOGIC_FRAME_TIMESTEP;
pub const BREEZE_SPEED: f32 = 12.;
const BIN: f32 = super::CELL;
const MAX_RADIUS: f32 = 48.;

/// Script breeze shared with tree motion, airborne material and flames.
pub fn breeze(frame: u32, direction: Vec2, lean: f32, intensity: f32, period: u32) -> Vec2 {
    let period = period.max(1);
    let phase = (frame % period) as f32 * std::f32::consts::TAU / period as f32;
    direction.normalize_or_zero() * (lean + intensity * phase.cos()).sin()
}

/// Excess heat supplies lift. Moisture takes longer to disperse than heat.
/// Repeated emissions into the same volume share velocity and temperature.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Parcel {
    pub center: Vec3,
    pub velocity: Vec3,
    pub radius: f32,
    pub heat: f32,
    pub vapor: f32,
    pub ceiling: Option<f32>,
}

impl Parcel {
    pub fn opacity(&self) -> f32 {
        self.vapor / (0.45 + self.vapor)
    }

    pub fn visible_vapor(&self) -> bool {
        self.vapor >= 0.015
    }

    fn bin(&self) -> (i32, i32, i32, u32) {
        let p = (self.center / BIN).floor().as_ivec3();
        (p.x, p.z, p.y, self.ceiling.map_or(u32::MAX, f32::to_bits))
    }
    fn merge(&mut self, b: Self) {
        let a = self.vapor + self.heat;
        let t = (b.vapor + b.heat) / (a + b.vapor + b.heat);
        self.center = self.center.lerp(b.center, t);
        self.velocity = self.velocity.lerp(b.velocity, t);
        self.radius = self.radius.max(b.radius);
        self.heat += b.heat;
        self.vapor += b.vapor;
    }
    fn valid(&self) -> bool {
        self.center.is_finite()
            && self.velocity.is_finite()
            && self.velocity.length_squared() <= 128. * 128.
            && (1. ..=MAX_RADIUS).contains(&self.radius)
            && (0. ..=1.0e7).contains(&self.heat)
            && (0. ..=1.0e7).contains(&self.vapor)
            && self.heat + self.vapor > 0.
            && self
                .ceiling
                .is_none_or(|h| h.is_finite() && h >= self.center.y)
    }
    /// Normalized kernel shared by physics and particle presentation.
    pub fn influence(&self, p: Vec3) -> f32 {
        if self.ceiling.is_some_and(|h| p.y >= h) {
            return 0.;
        }
        let offset = (p - self.center) / self.radius;
        let d = offset.length_squared();
        let t = (1. - d).max(0.);
        t * t
    }
}

/// A match owns all parcels. Sorted bins serve as the broad phase and as a
/// canonical iteration order for save files, checksums and interpolation.
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Atmosphere {
    parcels: Vec<Parcel>,
    // Only the thin, heated surface layer exchanges moisture with the air.
    // The underlying river remains the map's authored reservoir.
    losses: Vec<SurfaceLoss>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurfaceLoss {
    pub x: i32,
    pub z: i32,
    pub level: i32,
    pub missing: f32,
    pub water: bool,
}

impl SurfaceLoss {
    fn key(&self) -> (i32, i32, i32, bool) {
        (self.x, self.z, self.level, self.water)
    }
}

impl Atmosphere {
    pub fn losses(&self) -> &[SurfaceLoss] {
        &self.losses
    }
    pub fn is_empty(&self) -> bool {
        self.parcels.is_empty() && self.losses.is_empty()
    }

    /// Return only what was actually transferred. A sustained heat source
    /// cannot boil the same shallow film twice. Both rates use game units.
    pub fn evaporate(&mut self, at: Vec3, water: bool, available: f32, heat: f32) -> f32 {
        self.draw_water(at, water, available, heat * 0.65)
    }

    /// Spray and evaporation spend the same local surface water.
    pub fn draw_water(&mut self, at: Vec3, water: bool, available: f32, demand: f32) -> f32 {
        if !at.is_finite()
            || !available.is_finite()
            || !demand.is_finite()
            || available <= 0.
            || demand <= 0.
        {
            return 0.;
        }
        let key = (
            (at.x / BIN).floor() as i32,
            (at.z / BIN).floor() as i32,
            at.y.floor() as i32,
            water,
        );
        let i = match self.losses.binary_search_by_key(&key, SurfaceLoss::key) {
            Ok(i) => i,
            Err(i) => {
                self.losses.insert(
                    i,
                    SurfaceLoss {
                        x: key.0,
                        z: key.1,
                        level: key.2,
                        water,
                        missing: 0.,
                    },
                );
                i
            }
        };
        let loss = &mut self.losses[i];
        let transfer = (available.min(3.) - loss.missing).max(0.).min(demand);
        loss.missing += transfer;
        transfer
    }

    pub fn parcels(&self) -> &[Parcel] {
        &self.parcels
    }
    pub fn valid(&self) -> bool {
        self.losses
            .iter()
            .all(|l| l.missing > 0. && l.missing <= 3.)
            && self
                .losses
                .windows(2)
                .all(|pair| pair[0].key() < pair[1].key())
            && self.parcels.iter().all(Parcel::valid)
            && self.parcels.windows(2).all(|p| p[0].bin() < p[1].bin())
    }
    pub fn emit(&mut self, p: Parcel) {
        if !p.valid() {
            return;
        }
        let key = p.bin();
        match self.parcels.binary_search_by_key(&key, Parcel::bin) {
            Ok(i) => self.parcels[i].merge(p),
            Err(i) => {
                self.parcels.insert(i, p);
            }
        }
    }
    /// Apply momentum to material that was already in the air. Only call the
    /// geometry query for cells inside the swept shell. No new mass is emitted.
    pub fn push(
        &mut self,
        origin: Vec3,
        reach: f32,
        band: std::ops::Range<f32>,
        speed: f32,
        exposure: impl Fn(Vec3) -> f32,
    ) {
        let range = band.start.powi(2)..band.end.min(reach).powi(2);
        for p in &mut self.parcels {
            let delta = p.center - origin;
            let d2 = delta.length_squared();
            if !range.contains(&d2) {
                continue;
            }
            let kick = speed * (1. - d2 / (reach * reach)) * exposure(p.center);
            let direction = (delta + Vec3::Y * (reach * 0.08)).normalize_or_zero();
            p.velocity = (p.velocity + direction * kick).clamp_length_max(85.);
        }
    }

    /// Advance once per logic tick. Local air movement is sampled at each
    /// parcel, so a rotor can displace a bank of mist after its source dies.
    pub fn advance(&mut self, wind: Vec2, rain: f32, mut wake: impl FnMut(Vec3) -> Vec2) {
        self.advance_local(rain, |at| (wind, wake(at)));
    }

    /// Prevailing wind may be sheltered. Only powered wash opposes lift.
    pub fn advance_local(&mut self, rain: f32, mut flow: impl FnMut(Vec3) -> (Vec2, Vec2)) {
        let rain = rain.clamp(0., 1.);
        self.losses.retain_mut(|l| {
            // Surface mixing from below, or much slower rewetting on land.
            let mixing = if l.water { 0.65 } else { 0.025 };
            l.missing -= DT * (mixing + 0.35 * rain);
            l.missing > 0.
        });
        self.parcels.retain_mut(|p| {
            let (wind, gust) = flow(p.center);
            let drift = wind + gust * 38.;
            let buoyancy = (p.heat * 2.5 + p.vapor * 0.5).min(1.);
            let wash = gust.length() * 9.;
            // Cold spray hugs the surface. The wash spreads it sideways.
            let lift = if p.heat == 0. {
                0.
            } else {
                (buoyancy * 37. - wash).max(0.)
            };
            p.velocity = p.velocity.lerp(Vec3::new(drift.x, lift, drift.y), 0.12);
            p.center += p.velocity * DT;
            if let Some(h) = p.ceiling
                && p.center.y >= h
            {
                p.center.y = h - 0.01;
                p.velocity.y = 0.;
            }
            p.radius = (p.radius + DT * (4. + wash)).min(MAX_RADIUS);
            p.heat *= 0.973 - rain * 0.023;
            p.vapor *= 0.981;
            p.heat + p.vapor > 0.025
        });
        if self.parcels.windows(2).all(|w| w[0].bin() < w[1].bin()) {
            return;
        }
        self.parcels.sort_unstable_by_key(Parcel::bin);
        self.parcels.dedup_by(|later, earlier| {
            if later.bin() != earlier.bin() {
                return false;
            }
            earlier.merge(*later);
            true
        });
    }
    /// Integrate the same compact density kernel along a finite sightline.
    /// Thin wisps add up. A grazing shot clears the edge, and a high shot
    /// clears the top. In close combat the crew can still see its target.
    pub fn screens(&self, from: Vec3, to: Vec3) -> bool {
        if self.parcels.is_empty() {
            return false;
        }
        let delta = to - from;
        let length = delta.length();
        if length < 18. || !length.is_finite() {
            return false;
        }
        let direction = delta / length;
        let start = ((from.x.min(to.x) - MAX_RADIUS) / BIN).floor() as i32;
        let end = from.x.max(to.x) + MAX_RADIUS + BIN;
        let i = self.parcels.partition_point(|p| p.bin().0 < start);
        let mut depth = 0.;
        for p in &self.parcels[i..] {
            if p.center.x > end {
                break;
            }
            if !p.visible_vapor() {
                continue;
            }
            let offset = p.center - from;
            let along = offset.dot(direction);
            if along < -p.radius || along > length + p.radius {
                continue;
            }
            let perpendicular = offset - direction * along;
            let k = 1. - perpendicular.length_squared() / (p.radius * p.radius);
            if k <= 0. {
                continue;
            }
            let mut lo = 0_f32;
            let mut hi = length;
            if let Some(h) = p.ceiling {
                if direction.y > 0. {
                    hi = hi.min((h - from.y) / direction.y);
                } else if direction.y < 0. {
                    lo = lo.max((h - from.y) / direction.y);
                } else if from.y >= h {
                    continue;
                }
            }
            let span = k.sqrt();
            let a = ((lo - along) / p.radius).max(-span);
            let b = ((hi - along) / p.radius).min(span);
            if b <= a {
                continue;
            }
            // Integral of (k - t²)². Use the optical saturation used by
            // the steam billboard so stacked sources have bounded contrast.
            let integral = |t: f32| t * (k * k + t * t * (t * t / 5. - 2. * k / 3.));
            depth += (integral(b) - integral(a)) * p.radius * p.opacity();
            if depth >= 6.5 {
                return true;
            }
        }
        false
    }

    /// Only cool, dense droplets can douse a burning body. A rising hot
    /// column cannot put out the very fire that generated it.
    pub fn wets(&self, point: Vec3, clear: impl Fn(Vec3) -> bool) -> bool {
        let mut film = 0.;
        for (p, weight) in Self::neighbors(&self.parcels, point) {
            if p.vapor > 0. && p.heat < 0.1 * p.vapor && clear(p.center) {
                film += weight * p.vapor;
                if film >= 0.18 {
                    return true;
                }
            }
        }
        false
    }

    /// Hot air and visible vapor influence nearby recipients through the same kernel.
    pub fn sample(parcels: &[Parcel], point: Vec3) -> (f32, f32) {
        let mut heat = 0.;
        let mut vapor = 0.;
        for (p, w) in Self::neighbors(parcels, point) {
            heat += p.heat * w;
            vapor += p.vapor * w;
        }
        (heat.min(2.), vapor.min(1.))
    }
    fn neighbors(parcels: &[Parcel], point: Vec3) -> impl Iterator<Item = (&Parcel, f32)> {
        let start =
            parcels.partition_point(|p| p.bin().0 < ((point.x - MAX_RADIUS) / BIN).floor() as i32);
        parcels[start..]
            .iter()
            .take_while(move |p| p.center.x <= point.x + MAX_RADIUS + BIN)
            .filter_map(move |p| {
                let w = p.influence(point);
                (w > 0.).then_some((p, w))
            })
    }
    /// A smooth updraft in the core and alternating shear at the margins.
    /// Sampled as an acceleration in the host's per-tick velocity convention.
    pub fn gust(&self, point: Vec3, frame: u32) -> Vec3 {
        let mut result = Vec3::ZERO;
        for (p, w) in Self::neighbors(&self.parcels, point) {
            let phase = (frame % 120) as f32 * std::f32::consts::TAU / 120.;
            let rel = (point - p.center) / p.radius;
            let roll = (phase * 9. + point.x * 0.13 + point.z * 0.17).sin();
            let turbulent = (p.vapor + p.heat * 0.5).min(1.);
            let shear = Vec2::new(-rel.z, rel.x) * 0.55
                + Vec2::new(roll, (phase * 7. + rel.x).cos()) * 0.55;
            let lateral = shear * turbulent + p.velocity.xz() * 0.009;
            result += Vec3::new(
                lateral.x,
                p.heat.min(1.) * 0.65 + roll * turbulent,
                lateral.y,
            ) * w;
        }
        result.clamp_length_max(1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn heat_spends_available_water_once_and_the_surface_recovers() {
        let mut air = Atmosphere::default();
        assert_eq!(air.evaporate(Vec3::ZERO, true, 0.25, 2.), 0.25);
        assert_eq!(air.evaporate(Vec3::ZERO, true, 0.25, 2.), 0.);
        assert_eq!(air.evaporate(Vec3::Y * 8., false, 0.1, 1.), 0.1);
        for _ in 0..180 {
            air.advance(Vec2::ZERO, 0., |_| Vec2::ZERO);
        }
        assert!(air.is_empty());
        assert_eq!(air.evaporate(Vec3::ZERO, true, 0.25, 2.), 0.25);
    }

    fn cloud(x: f32) -> Parcel {
        Parcel {
            center: Vec3::new(x, 10., 0.),
            velocity: Vec3::ZERO,
            radius: 22.,
            heat: 1.,
            vapor: 1.,
            ceiling: None,
        }
    }
    #[test]
    fn sight_uses_the_crossed_volume_in_both_directions_and_clips_to_the_deck() {
        let mut air = Atmosphere::default();
        let a = Vec3::new(-60., 10., 0.);
        let b = Vec3::new(60., 10., 0.);
        air.emit(Parcel {
            ceiling: Some(12.),
            ..cloud(0.)
        });
        assert!(air.screens(a, b) && air.screens(b, a));
        for offset in [Vec3::Y * 4., Vec3::Z * 21.] {
            assert!(!air.screens(a + offset, b + offset));
        }
        assert!(!air.screens(a, a * 0.6));
        assert!(!air.screens(Vec3::Y * 10., Vec3::new(8., 10., 0.)));
        assert!(!air.wets(Vec3::Y * 10., |_| true));
        let mut mist = Atmosphere::default();
        for x in [-16., 16.] {
            assert!(!mist.screens(a, b));
            mist.emit(Parcel {
                vapor: 0.1,
                heat: 0.,
                ..cloud(x)
            });
        }
        assert!(mist.screens(a, b));
    }

    #[test]
    fn nearby_sources_share_motion_and_distant_air_is_quiet() {
        let mut a = Atmosphere::default();
        for x in [1., 4., 7., 160.] {
            a.emit(cloud(x));
        }
        assert_eq!(a.parcels().len(), 2);
        assert_eq!(a.parcels()[0].vapor, 3.);
        assert_eq!(a.gust(Vec3::X * 80., 10), Vec3::ZERO);
        let initial = a.parcels()[0].center;
        for _ in 0..45 {
            a.advance(Vec2::X, 0., |_| Vec2::Y * 0.4);
        }
        let p = a.parcels()[0];
        assert!(p.center.y > initial.y + 32. && p.center.z > initial.z + 12.);
        assert!(a.gust(p.center, 45).length() > 0.1);
        assert_ne!(a.gust(p.center, 45), a.gust(p.center, 49));
        for _ in 0..420 {
            a.advance(Vec2::ZERO, 0., |_| Vec2::ZERO);
        }
        assert!(a.parcels().is_empty());
    }
    #[test]
    fn a_second_blast_pushes_existing_air_only_where_the_wave_reaches_it() {
        let mut air = Atmosphere::default();
        for x in [-22., 24., 83.] {
            air.emit(cloud(x));
        }
        air.push(Vec3::ZERO, 64., 0.0..64., 45., |p| {
            assert!(p.x.abs() < 64.);
            if p.x < 0. { 0.1 } else { 1. }
        });
        let [shielded, open, distant] = air.parcels() else {
            panic!()
        };
        assert!(shielded.velocity.x < 0. && open.velocity.x > -8. * shielded.velocity.x);
        assert_eq!(distant.velocity, Vec3::ZERO);
        assert!(air.parcels().iter().all(|p| p.vapor == 1.));
    }
    #[test]
    fn a_deck_caps_the_updraft_and_does_not_receive_its_motion() {
        let mut a = Atmosphere::default();
        a.emit(Parcel {
            ceiling: Some(18.),
            ..cloud(0.)
        });
        for _ in 0..35 {
            a.advance(Vec2::ZERO, 0., |_| Vec2::ZERO);
        }
        assert!(a.parcels()[0].center.y < 18.);
        assert_eq!(a.gust(Vec3::Y * 20., 35), Vec3::ZERO);
        assert!(a.valid());
    }
}
