//! Lagrangian parcels of rising air. Units are Y-up world coordinates and
//! seconds. Only occupied air travels. No scene, wall clock or visual RNG.
use generals_game_domain::math::PortableMath as _;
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
    direction.normalize_or_zero() * (lean + intensity * phase.p_cos()).p_sin()
}

/// The same breeze as moving air. Leaves sway about a rest pose, but air has
/// to go somewhere: under the swing lies a steady stream that carries smoke,
/// embers, gas and grass fires one way across the map.
pub fn prevailing(frame: u32, direction: Vec2, lean: f32, intensity: f32, period: u32) -> Vec2 {
    direction.normalize_or_zero() * (3. * (lean.abs() + intensity.abs())).min(1.2)
        + breeze(frame, direction, lean, intensity, period)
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
    /// Suspended soot. It obscures a sightline but cannot condense as water.
    pub smoke: f32,
    pub ceiling: Option<f32>,
}

impl Parcel {
    pub fn opacity(&self) -> f32 {
        let density = self.vapor + self.smoke;
        density / (0.45 + density)
    }

    pub fn visible_vapor(&self) -> bool {
        self.vapor >= 0.015
    }

    pub fn visible_cloud(&self) -> bool {
        self.vapor + self.smoke >= 0.015
    }

    fn bin(&self) -> (i32, i32, i32, u32) {
        let p = (self.center / BIN).floor().as_ivec3();
        (p.x, p.z, p.y, self.ceiling.map_or(u32::MAX, f32::to_bits))
    }
    fn merge(&mut self, b: Self) {
        let a = self.vapor + self.heat + self.smoke;
        let incoming = b.vapor + b.heat + b.smoke;
        let t = incoming / (a + incoming);
        self.center = self.center.lerp(b.center, t);
        self.velocity = self.velocity.lerp(b.velocity, t);
        self.radius = self.radius.max(b.radius);
        self.heat += b.heat;
        self.vapor += b.vapor;
        self.smoke += b.smoke;
    }
    fn valid(&self) -> bool {
        self.center.is_finite()
            && self.velocity.is_finite()
            && self.velocity.length_squared() <= 128. * 128.
            && (1. ..=MAX_RADIUS).contains(&self.radius)
            && (0. ..=1.0e7).contains(&self.heat)
            && (0. ..=1.0e7).contains(&self.vapor)
            && (0. ..=1.0e7).contains(&self.smoke)
            && self.heat + self.vapor + self.smoke > 0.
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

// Fraction of the separation pulled into a shared updraft per logic step.
// Use the same compact support for resolved parcels and larger columns.
const ENTRAINMENT: f32 = 0.09;

fn thermal_overlap(delta: Vec3, reach: f32) -> f32 {
    if delta.length_squared() >= reach * reach {
        return 0.;
    }
    let overlap = 1. - delta.length() / reach;
    overlap * overlap
}

/// A rising volume observed between completed ticks. No second simulation
/// clock or persistent state. World coordinates are Y-up, including for wind.
#[derive(Clone, Copy, Debug)]
pub struct ThermalColumn {
    pub source: Vec3,
    pub height: f32,
    pub radius: f32,
    pub mass: f32,
    pub ticks: f32,
}

impl ThermalColumn {
    /// Project the parcel exchange over the shared lifetime of a pair.
    /// Vertical separation lets a later thermal rise under a cooling one.
    /// The same mass weights set the joint center and each source's share.
    pub fn entrain(
        self,
        others: impl Iterator<Item = Self>,
        transmission: impl Fn(Vec3, Vec3) -> f32,
    ) -> (Vec3, f32) {
        let mut mass = self.mass;
        let mut offset = Vec3::ZERO;
        for other in others {
            let delta = other.source - self.source;
            let reach = self.radius + other.radius;
            let rise = delta.y + other.height - self.height;
            let separation = delta.with_y(rise * (reach / MAX_RADIUS).max(1.));
            let overlap = thermal_overlap(separation, reach);
            let ticks = self.ticks.min(other.ticks);
            if overlap <= 0. || ticks <= 0. {
                continue;
            }
            let open = transmission(self.source, other.source).clamp(0., 1.);
            let mixed = (1. - (-ENTRAINMENT * overlap * ticks).p_exp()) * open * other.mass;
            mass += mixed;
            offset += delta.with_y(0.) * mixed;
        }
        (offset / mass.max(f32::EPSILON), mass)
    }
}

/// A match owns all parcels. Sorted bins serve as the broad phase and as a
/// canonical iteration order for save files, checksums and interpolation.
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Atmosphere {
    parcels: Vec<Parcel>,
    fronts: Vec<PressureFront>,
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

/// Conservative horizontal broad phase for wakes and pressure shells.
/// Each bit names one contributor in original summation order. Wrapping
/// distant bins may add candidates but never excludes a reachable point.
pub struct AirFootprints {
    first: FootprintPage,
    extra: Vec<FootprintPage>,
}

#[derive(Clone)]
struct FootprintPage {
    x: [u64; 64],
    z: [u64; 64],
}

impl AirFootprints {
    fn bin(x: f32) -> i32 {
        (x / 64.).floor() as i32
    }

    pub fn index<T>(items: &[T], samples: usize, bounds: impl Fn(&T) -> (Vec2, f32)) -> Option<Self> {
        if items.len() < 4 || samples < 16 {
            return None;
        }
        // Keep the common case allocation-free. A 65th aircraft must
        // not send every parcel back to scanning the entire air force.
        let empty = FootprintPage { x: [0; 64], z: [0; 64] };
        let mut result = Self {
            first: empty.clone(),
            extra: vec![empty; (items.len() - 1) / 64],
        };
        for (i, item) in items.iter().enumerate() {
            let (center, radius) = bounds(item);
            // Allow a little slack for roundoff at bin boundaries.
            let radius = radius + 0.01;
            let page = if i < 64 { &mut result.first } else { &mut result.extra[i / 64 - 1] };
            for (axis, c) in [(&mut page.x, center.x), (&mut page.z, center.y)] {
                let lo = Self::bin(c - radius);
                let hi = Self::bin(c + radius);
                // One turn of the wrapping index covers every possible bin.
                for j in lo..=hi.min(lo.saturating_add(63)) {
                    axis[j as usize & 63] |= 1 << (i % 64);
                }
            }
        }
        Some(result)
    }

    pub fn nearby<'a, T>(index: Option<&'a Self>, items: &'a [T], point: Vec3) -> impl Iterator<Item = &'a T> {
        let x = Self::bin(point.x) as usize & 63;
        let z = Self::bin(point.z) as usize & 63;
        let mut bits = 0u64;
        let mut base = 0;
        let mut rest = items.iter();
        std::iter::from_fn(move || {
            let Some(index) = index else { return rest.next() };
            while bits == 0 {
                let page = if base == 0 { &index.first } else { index.extra.get(base / 64 - 1)? };
                bits = page.x[x] & page.z[z];
                base += 64;
            }
            let i = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            items.get(base - 64 + i)
        })
    }
}

#[test]
fn air_footprints_preserve_order_and_boundaries() {
    let rows: Vec<_> = (0..193).map(|i| (Vec2::new((i-64) as f32 * 73., -64.), 72.)).collect();
    let index = AirFootprints::index(&rows, 32, |&r| r).unwrap();
    for point in [Vec3::ZERO, Vec3::new(-64., 1., -64.), Vec3::new(72., 0., -64.)] {
        let hit = |r: &&(Vec2, f32)| r.0.distance(point.xz()) <= r.1;
        let candidates = AirFootprints::nearby(Some(&index), &rows, point);
        assert!(candidates.filter(hit).eq(rows.iter().filter(hit)));
    }
    let all = vec![(Vec2::ZERO, 1.); 193];
    let index = AirFootprints::index(&all, 32, |&r| r).unwrap();
    assert_eq!(AirFootprints::nearby(Some(&index), &all, Vec3::ZERO).count(), all.len());
    assert!(AirFootprints::index(&all, 1, |_| unreachable!()).is_none());
}

/// A passing pressure disturbance, independent of the weapon's damage filter.
/// Front positions are shared by all receivers and advance on the logic clock.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PressureFront {
    pub origin: Vec3,
    pub owner: u32,
    pub core: f32,
    pub strength: f32,
    pub radius: f32,
    pub age: u16,
    pub nuclear: bool,
}

const MAX_FRONTS: usize = 64;
/// Extra push where two equal fronts travel together: half of this.
const JOINT_SHOCK: f32 = 0.7;
/// Share of a head-on collision that turns into lift.
const JOINT_LIFT: f32 = 0.45;
impl PressureFront {
    pub fn reach(self) -> f32 {
        // Only the disturbance travels beyond the core. Keep its maximum
        // lifetime and geographic cost bounded even for custom weapons.
        (self.core * 2.35 + self.strength * 0.85).min(560.)
    }
    fn valid(self) -> bool {
        self.origin.is_finite()
            && self.core > 0.
            && self.core <= 560.
            && self.strength > 0.
            && self.strength <= 55.
            && self.age < 128
            && (0. ..=self.reach() + 64.).contains(&self.radius)
    }
    fn advance(&mut self) -> bool {
        self.age += 1;
        if self.nuclear && self.radius < self.core {
            self.radius = crate::special_power_strikes::neutron_front(self.age as f32).0;
        } else {
            self.radius += if self.nuclear { crate::special_power_strikes::NEUTRON_COAST } else { 14. };
        }
        self.valid()
    }

    fn width(self) -> f32 {
        if self.nuclear { 9. } else { 14. }
    }

    /// Broad-phase users can reject the quiet interior without evaluating
    /// all the other fronts or casting a cover ray.
    pub fn contains_distance_squared(self, d2: f32) -> bool {
        d2 <= self.radius.min(self.reach()).powi(2)
            && d2 >= (self.radius - 4. * self.width()).max(0.).powi(2)
    }

    /// The pressure crest is followed by a weaker return flow. Evaluate
    /// squared distance first. Nothing outside the shell needs a cover ray.
    fn sample(self, at: Vec3) -> Vec3 {
        let delta = at - self.origin;
        let d2 = delta.length_squared();
        if !self.contains_distance_squared(d2) {
            return Vec3::ZERO;
        }
        let d = d2.sqrt();
        let reach = self.reach();
        let phase = (self.radius - d) / self.width();
        let crest = (1. - (phase - 1.).abs()).max(0.);
        let suction = (1. - (phase - 3.).abs()).max(0.);
        let envelope = (1. - (d / reach).powi(2)).max(0.);
        // Beyond the blast core the same energy spreads across a growing
        // wavefront. Speed falls as 1/r, so distant receivers still feel a gust.
        let spreading = self.core / self.core.max(d);
        let impulse = (crest - 0.32 * suction) * envelope * spreading * self.strength;
        (delta + Vec3::Y * (self.core * 0.08)).normalize_or_zero() * impulse
    }
}

/// Borrow the current fronts for a batch of surface or air queries. Keeping
/// the index with its source slice prevents sampling it after a front moves.
pub struct PressureField<'a> {
    fronts: &'a [PressureFront],
    index: Option<AirFootprints>,
}

impl<'a> PressureField<'a> {
    fn new(fronts: &'a [PressureFront], samples: usize) -> Self {
        let index = AirFootprints::index(fronts, samples, |f| {
            (f.origin.xz(), f.radius.min(f.reach()))
        });
        Self { fronts, index }
    }

    pub fn at(&self, at: Vec3, cover: impl Fn(&PressureFront) -> f32) -> Vec3 {
        let nearby = AirFootprints::nearby(self.index.as_ref(), self.fronts, at);
        Atmosphere::pressure(nearby, at, cover)
    }
}

impl Atmosphere {
    pub fn losses(&self) -> &[SurfaceLoss] {
        &self.losses
    }
    pub fn is_empty(&self) -> bool {
        self.fronts.is_empty() && self.parcels.is_empty() && self.losses.is_empty()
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

    /// Freeze the visible air for presentation. Filtering preserves bin order
    /// and never publishes a hidden source or the ground water ledger.
    pub fn visible_air(&self, visible: impl Fn(Vec3) -> bool) -> Self {
        Self {
            parcels: self.parcels.iter().copied().filter(|p| visible(p.center)).collect(),
            fronts: self.fronts.iter().copied().filter(|f| visible(f.origin)).collect(),
            losses: Vec::new(),
        }
    }

    pub fn parcels(&self) -> &[Parcel] {
        &self.parcels
    }
    pub fn valid(&self) -> bool {
        self.fronts.len() <= MAX_FRONTS
            && self.fronts.iter().all(|p| p.valid())
            && self
                .losses
                .iter()
                .all(|l| l.missing > 0. && l.missing <= 3.)
            && self
                .losses
                .windows(2)
                .all(|pair| pair[0].key() < pair[1].key())
            && self.parcels.iter().all(Parcel::valid)
            && self.parcels.windows(2).all(|p| p[0].bin() <= p[1].bin())
    }
    pub fn emit(&mut self, p: Parcel) {
        self.emit_connected(p, |_, _| true);
    }

    /// A narrow wall can split even one spatial bin into separate rooms.
    pub fn emit_connected(&mut self, p: Parcel, open: impl Fn(Vec3, Vec3) -> bool) {
        if !p.valid() {
            return;
        }
        let key = p.bin();
        let mut i = self.parcels.partition_point(|other| other.bin() < key);
        while let Some(other) = self.parcels.get_mut(i).filter(|other| other.bin() == key) {
            if other.center == p.center || open(other.center, p.center) {
                other.merge(p);
                return;
            }
            i += 1;
        }
        self.parcels.insert(i, p);
    }
    pub fn fronts(&self) -> &[PressureFront] {
        &self.fronts
    }
    pub fn release_pressure(
        &mut self,
        origin: Vec3,
        owner: u32,
        core: f32,
        strength: f32,
        nuclear: bool,
    ) {
        if !core.is_finite() || !strength.is_finite() {
            return;
        }
        let wave = PressureFront {
            origin,
            owner,
            core: core.min(560.),
            strength: strength.min(55.),
            radius: 0.,
            age: 0,
            nuclear,
        };
        if !wave.valid() {
            return;
        }
        if self.fronts.len() == MAX_FRONTS {
            // Saturate predictably under a barrage. A bullet-sized event
            // must never evict a strategic wave.
            let score = |f: &PressureFront| f.strength * (f.reach() - f.radius).max(0.);
            let weakest = self
                .fronts
                .iter()
                .enumerate()
                .min_by(|a, b| score(a.1).total_cmp(&score(b.1)))
                .filter(|(_, weak)| score(&wave) > score(weak))
                .map(|(i, _)| i);
            if let Some(i) = weakest {
                self.fronts[i] = wave;
            }
        } else {
            self.fronts.push(wave)
        }
    }

    pub fn pressure_at(&self, at: Vec3, cover: impl Fn(&PressureFront) -> f32) -> Vec3 {
        Self::pressure(self.fronts.iter(), at, cover)
    }
    pub fn pressure_field(&self, samples: usize) -> PressureField<'_> {
        PressureField::new(&self.fronts, samples)
    }

    fn pressure<'a>(fronts: impl Iterator<Item = &'a PressureFront>, at: Vec3, cover: impl Fn(&PressureFront) -> f32) -> Vec3 {
        let (mut sum, mut total, mut peak) = (Vec3::ZERO, 0_f32, 0_f32);
        for f in fronts {
            let kick = f.sample(at);
            if kick != Vec3::ZERO {
                let kick = kick * cover(f).clamp(0., 1.);
                sum += kick;
                let magnitude = kick.length();
                total += magnitude;
                peak = peak.max(magnitude);
            }
        }
        // Shocks do not just add. Where fronts meet they fuse into a taller,
        // faster stem, and what cancels head-on is squeezed upward. A lone
        // front has nothing to share and is left exactly as it was.
        let shared = total - peak;
        if shared > 0. {
            let along = sum.length();
            sum *= 1. + JOINT_SHOCK * shared / total;
            sum.y += JOINT_LIFT * (total - along).max(0.);
        }
        sum.clamp_length_max(65.)
    }

    /// Advance the shell once. Parcels and aircraft read the same signed
    /// field after superposition, even in dry air with no visible mist.
    pub fn advance_pressure(&mut self, cover: impl Fn(&PressureFront, Vec3) -> f32) {
        self.fronts.retain_mut(PressureFront::advance);
        if self.fronts.is_empty() || self.parcels.is_empty() {
            return;
        }
        let pressure = PressureField::new(&self.fronts, self.parcels.len());
        for p in &mut self.parcels {
            let kick = pressure.at(p.center, |f| cover(f, p.center));
            if kick != Vec3::ZERO {
                p.velocity = (p.velocity + kick * 0.52).clamp_length_max(85.);
            }
        }
    }

    /// Advance once per logic tick. Local air movement is sampled at each
    /// parcel, so a rotor can displace a bank of mist after its source dies.
    pub fn advance(&mut self, wind: Vec2, rain: f32, mut wake: impl FnMut(Vec3) -> Vec2) {
        self.advance_pressure(|_, _| 1.);
        self.advance_local(rain, |at| (wind, wake(at)));
    }

    /// Prevailing wind may be sheltered. Only powered wash opposes lift.
    pub fn advance_local(&mut self, rain: f32, mut flow: impl FnMut(Vec3) -> (Vec2, Vec2)) {
        self.exchange(rain, |at| flow(at), |_, _| true, |_, _| {});
    }

    /// Return part of the water leaving a cooling parcel to the actual
    /// support below it. Only the remainder disperses into ambient air.
    pub fn exchange(
        &mut self,
        rain: f32,
        mut flow: impl FnMut(Vec3) -> (Vec2, Vec2),
        open: impl Fn(Vec3, Vec3) -> bool,
        mut settle: impl FnMut(Vec3, f32),
    ) {
        let rain = rain.clamp(0., 1.);
        self.losses.retain_mut(|l| {
            // Surface mixing from below, or much slower rewetting on land.
            let mixing = if l.water { 0.65 } else { 0.025 };
            l.missing -= DT * (mixing + 0.35 * rain);
            l.missing > 0.
        });
        // Adjacent plumes entrain each other before their centers merge.
        // The sorted bins bound candidate work even inside a nuclear cloud.
        for i in 1..self.parcels.len() {
            let (earlier, rest) = self.parcels.split_at_mut(i);
            let a = &mut rest[0];
            if a.heat < 0.08 {
                continue;
            }
            for b in earlier.iter_mut().rev().take(12) {
                let delta = b.center - a.center;
                if -delta.x > MAX_RADIUS * 2. + BIN {
                    break;
                }
                let reach = a.radius + b.radius;
                if b.heat < 0.08 || a.ceiling != b.ceiling {
                    continue;
                }
                let weight = thermal_overlap(delta, reach);
                if weight == 0. || !open(a.center, b.center) {
                    continue;
                }
                let ma = a.heat + a.vapor + a.smoke;
                let mb = b.heat + b.vapor + b.smoke;
                let pull = ((b.velocity - a.velocity) * 0.06 + delta.with_y(0.) * ENTRAINMENT)
                    * weight;
                a.velocity += pull * (mb / (ma + mb));
                b.velocity -= pull * (ma / (ma + mb));
            }
        }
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
            // Sweep the actual drift. Only a blocked flight needs the finer
            // axis probes to slide along a wall or pool under an overhang.
            let step = p.velocity * DT;
            let start = p.center;
            if step.length_squared() < 1e-10 || open(start, start + step) {
                p.center += step;
            } else {
                for axis in [1, 0, 2] {
                    let mut next = p.center;
                    next[axis] += step[axis];
                    if step[axis] != 0. && open(p.center, next) {
                        p.center = next;
                    } else {
                        p.velocity[axis] = 0.;
                    }
                }
            }
            if let Some(h) = p.ceiling
                && p.center.y >= h
            {
                p.center.y = h - 0.01;
                p.velocity.y = 0.;
            }
            p.radius = (p.radius + DT * (4. + wash)).min(MAX_RADIUS);
            p.heat *= 0.973 - rain * 0.023;
            let lost = p.vapor * 0.019;
            p.vapor -= lost;
            let drops = lost * (1. - p.heat * 2.).clamp(0., 1.) * (0.55 + rain * 0.45);
            if drops >= 0.002 {
                settle(p.center, drops);
            }
            // Wash ventilates the core faster than surrounding still air.
            p.smoke *= 0.986 - rain * 0.052 - wash.min(9.) * 0.021;
            p.heat + p.vapor + p.smoke > 0.025
        });
        if self.parcels.windows(2).all(|w| w[0].bin() < w[1].bin()) {
            return;
        }
        self.parcels.sort_unstable_by_key(Parcel::bin);
        self.parcels.dedup_by(|later, earlier| {
            if later.bin() != earlier.bin() || !open(earlier.center, later.center) {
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
            if !p.visible_cloud() {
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

    /// An existing flame only needs to check cold spray.
    pub fn wets(&self, point: Vec3, clear: impl Fn(Vec3) -> bool) -> bool {
        self.fire_air::<false>(point, clear).is_none()
    }

    /// Exposed heat and vapor at a potential ignition site. None means
    /// enough cold spray reaches the site to extinguish a flame there.
    pub fn ignition_air(&self, point: Vec3, clear: impl Fn(Vec3) -> bool) -> Option<(f32, f32)> {
        self.fire_air::<true>(point, clear)
    }

    fn fire_air<const IGNITION: bool>(
        &self,
        point: Vec3,
        clear: impl Fn(Vec3) -> bool,
    ) -> Option<(f32, f32)> {
        let mut heat = 0.;
        let mut vapor = 0.;
        let mut film = 0.;
        for (p, weight) in Self::neighbors(&self.parcels, point) {
            // A hot column cannot put out the fire that generated it.
            let cold = p.heat < 0.1 * p.vapor;
            if !(cold || (IGNITION && p.heat + p.vapor > 0.)) || !clear(p.center) {
                continue;
            }
            if cold {
                film += weight * p.vapor;
                if film >= 0.18 {
                    return None;
                }
            }
            if IGNITION {
                heat += weight * p.heat;
                vapor += weight * p.vapor;
            }
        }
        Some((heat.min(2.), vapor.min(1.)))
    }

    /// Hot air and visible vapor influence nearby recipients through the same kernel.
    pub fn sample(parcels: &[Parcel], point: Vec3) -> (f32, f32) {
        let (heat, vapor, _) = Self::sample_exposed::<false>(parcels, point, |_| true);
        (heat, vapor)
    }

    pub fn sample_exposed<const DIRECTIONAL: bool>(
        parcels: &[Parcel],
        point: Vec3,
        open: impl Fn(Vec3) -> bool,
    ) -> (f32, f32, Vec2) {
        let mut heat = 0.;
        let mut vapor = 0.;
        let mut incoming = Vec2::ZERO;
        for (p, w) in Self::neighbors(parcels, point) {
            if !open(p.center) {
                continue;
            }
            heat += p.heat * w;
            vapor += p.vapor * w;
            if DIRECTIONAL && p.heat > 0. {
                incoming += (p.center - point).xz().normalize_or_zero() * (p.heat * w);
            }
        }
        (heat.min(2.), vapor.min(1.), incoming / heat.max(0.001))
    }
    /// Sample a visible subset in its original bin order. Preserve the
    /// impulse of a thin plume at its core and fade to still air at its edge.
    /// Velocities already contain wind, blast pressure and rotor wash.
    pub fn flow(
        &self,
        point: Vec3,
        transmission: impl Fn(Vec3) -> f32,
    ) -> (Vec3, f32) {
        let mut momentum = Vec3::ZERO;
        let mut mass = 0.;
        let mut vapor = 0.;
        for (p, weight) in Self::neighbors(&self.parcels, point) {
            let w = weight * transmission(p.center).clamp(0., 1.);
            momentum += p.velocity * w;
            mass += w;
            vapor += p.vapor * w;
        }
        (momentum / mass.max(1.), vapor.min(1.))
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
    pub fn gust(&self, point: Vec3, frame: u32, open: impl Fn(Vec3) -> bool) -> Vec3 {
        let mut result = Vec3::ZERO;
        for (p, w) in Self::neighbors(&self.parcels, point) {
            if !open(p.center) {
                continue;
            }
            let phase = (frame % 120) as f32 * std::f32::consts::TAU / 120.;
            let rel = (point - p.center) / p.radius;
            let roll = (phase * 9. + point.x * 0.13 + point.z * 0.17).p_sin();
            let turbulent = (p.vapor + p.smoke * 0.3 + p.heat * 0.5).min(1.);
            let shear = Vec2::new(-rel.z, rel.x) * 0.55
                + Vec2::new(roll, (phase * 7. + rel.x).p_cos()) * 0.55;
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
    fn meeting_shocks_fuse_and_throw_the_air_upward() {
        let front = |x: f32| {
            let mut air = Atmosphere::default();
            air.release_pressure(Vec3::new(x, 0., 0.), 1, 90., 30., false);
            air
        };
        let run = |sources: &[f32], at: Vec3| {
            let mut air = Atmosphere::default();
            for &x in sources {
                air.fronts.extend(front(x).fronts);
            }
            let mut best = Vec3::ZERO;
            for _ in 0..40 {
                air.advance_pressure(|_, _| 1.);
                let kick = air.pressure_at(at, |_| 1.);
                if kick.length() > best.length() { best = kick; }
            }
            best
        };
        // Beside the midpoint both waves arrive together at an angle.
        let side = Vec3::new(0., 0., 80.);
        let (one, two) = (run(&[-40.], side), run(&[-40., 40.], side));
        assert!(two.z > one.z * 2.2, "{one} {two}");
        // Between them the horizontal push cancels and the air leaps up.
        let between = run(&[-40., 40.], Vec3::ZERO);
        assert!(between.x.abs() < 0.01 && between.y > run(&[-40.], Vec3::ZERO).y * 3., "{between}");
        // Order never matters, and a single wave is untouched.
        assert!((run(&[40., -40.], side) - two).length() < 1e-3);
    }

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
            smoke: 0.,
            center: Vec3::new(x, 10., 0.),
            velocity: Vec3::ZERO,
            radius: 22.,
            heat: 1.,
            vapor: 1.,
            ceiling: None,
        }
    }

    #[test]
    fn surface_pressure_matches_all_fronts_with_local_work() {
        let mut air = Atmosphere::default();
        // Overlapping fronts exercise ordered summation, including negative
        // coordinates and the transition from crest to suction.
        for i in 0..64 {
            air.release_pressure(
                Vec3::X * ((i as f32 - 32.) * 36.),
                i,
                32.,
                24.,
                false,
            );
        }
        for _ in 0..6 {
            air.advance_pressure(|_, _| 1.);
        }
        let count = 256;
        let field = air.pressure_field(count);
        let cover = |front: &PressureFront| if front.owner % 3 == 0 { 0.4 } else { 1. };
        let mut candidates = 0;
        let mut hits = 0;
        for i in 0..count {
            let point = Vec3::new((i as f32 - 128.) * 9., 2., 11.);
            candidates += AirFootprints::nearby(field.index.as_ref(), field.fronts, point).count();
            let expected = air.pressure_at(point, cover);
            assert_eq!(field.at(point, cover), expected);
            hits += usize::from(expected != Vec3::ZERO);
        }
        assert!(hits > count / 2);
        assert!(candidates < count * air.fronts().len() / 8);
    }

    #[test]
    fn ignition_and_dousing_share_one_sheltered_air_sample() {
        let mut air = Atmosphere::default();
        let point = Vec3::Y * 10.;
        air.emit(cloud(-4.));
        air.emit(Parcel { heat: 0., ..cloud(4.) });
        air.emit(Parcel { vapor: 0., heat: 0., smoke: 1., ..cloud(16.) });

        let calls = std::cell::Cell::new(0);
        let exposed = air.ignition_air(point, |p| {
            calls.set(calls.get() + 1);
            p.x < 0.
        });
        assert_eq!(calls.get(), 2, "one ray per relevant parcel, none for soot");
        assert_eq!(exposed, Some(Atmosphere::sample(&[cloud(-4.)], point)));
        assert!(!air.wets(point, |p| p.x < 0.));
        assert!(air.wets(point, |_| true));
        assert!(air.ignition_air(point, |_| true).is_none());
    }

    #[test]
    fn smoke_slides_along_walls_and_wash_opens_a_dry_gap() {
        let mut air = Atmosphere::default();
        let mut p = cloud(0.);
        p.heat = 0.;
        p.vapor = 0.;
        p.smoke = 1.;
        p.velocity = Vec3::new(10., 0., 10.);
        air.emit(p);
        let mut still = air.clone();
        for _ in 0..15 {
            air.exchange(
                0.,
                |_| (Vec2::ONE, Vec2::X),
                |_, end| end.x <= 0.,
                |_, _| panic!("dry soot cannot rain"),
            );
            still.advance(Vec2::ONE, 0., |_| Vec2::ZERO);
        }
        let carried = &air.parcels()[0];
        assert_eq!(carried.center.x, 0.);
        assert!(carried.center.z > 0.);
        assert!(carried.smoke < still.parcels()[0].smoke * 0.1);
        assert!(!carried.visible_vapor());
    }

    #[test]
    fn a_wall_can_split_a_bin_until_it_falls() {
        let mut air = Atmosphere::default();
        let open = |a: Vec3, b: Vec3| (a.x < 8.) == (b.x < 8.);
        air.emit_connected(cloud(4.), open);
        air.emit_connected(cloud(10.), open);
        air.emit_connected(cloud(11.), open);
        air.exchange(0., |_| (Vec2::ZERO, Vec2::ZERO), open, |_, _| {});
        assert!(air.valid());
        assert_eq!(air.parcels().len(), 2);
        air.advance(Vec2::ZERO, 0., |_| Vec2::ZERO);
        assert_eq!(air.parcels().len(), 1);
    }

    #[test]
    fn two_rising_columns_entrain_across_open_space_only() {
        for blocked in [true, false] {
            let mut air = Atmosphere::default();
            air.emit(cloud(-8.));
            air.emit(cloud(8.));
            air.exchange(
                0.,
                |_| (Vec2::ZERO, Vec2::ZERO),
                |a, b| !blocked || a.x.signum() == b.x.signum(),
                |_, _| {},
            );
            let [a, b] = air.parcels() else {
                panic!("separate centers")
            };
            assert_eq!(a.velocity.x, -b.velocity.x);
            assert_eq!(a.velocity.x > 0., !blocked);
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
        assert_eq!(a.gust(Vec3::X * 80., 10, |_| true), Vec3::ZERO);
        let initial = a.parcels()[0].center;
        for _ in 0..45 {
            a.advance(Vec2::X, 0., |_| Vec2::Y * 0.4);
        }
        let p = a.parcels()[0];
        assert!(p.center.y > initial.y + 32. && p.center.z > initial.z + 12.);
        assert!(a.gust(p.center, 45, |_| true).length() > 0.1);
        assert_ne!(a.gust(p.center, 45, |_| true), a.gust(p.center, 49, |_| true));
        for _ in 0..420 {
            a.advance(Vec2::ZERO, 0., |_| Vec2::ZERO);
        }
        assert!(a.parcels().is_empty());
    }
    #[test]
    fn presentation_preserves_visible_pressure_and_flow_without_evolving_them() {
        let mut world = Atmosphere::default();
        world.emit(cloud(0.));
        world.release_pressure(Vec3::ZERO, 1, 60., 20., false);
        world.release_pressure(Vec3::X * 80., 2, 60., 20., false);
        world.advance_pressure(|_, _| 1.);
        let view = world.visible_air(|p| p.x < 40.);
        let at = Vec3::X * 2.;
        let kick = view.pressure_at(at, |_| 1.);
        assert!(kick.x > 0.);
        assert_eq!(kick, world.pressure_at(at, |_| 1.));
        assert_eq!(view.fronts().len(), 1);
        assert_eq!(view.flow(at, |_| 1.), world.flow(at, |_| 1.));
        assert_eq!(view.flow(at, |_| 0.), (Vec3::ZERO, 0.));
        world.advance_pressure(|_, _| 1.);
        assert_eq!(kick, view.pressure_at(at, |_| 1.));
        assert_ne!(kick, world.pressure_at(at, |_| 1.));
    }

    #[test]
    fn a_second_blast_pushes_existing_air_only_where_the_wave_reaches_it() {
        let mut air = Atmosphere::default();
        for x in [-24., 24., 83.] {
            air.emit(cloud(x));
        }
        air.release_pressure(Vec3::ZERO, 1, 64., 45., false);
        air.advance_pressure(|_, _| 1.);
        air.advance_pressure(|_, p| {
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
    fn doubling_distance_outside_the_core_more_than_halves_peak_wind() {
        let mut air = Atmosphere::default();
        air.release_pressure(Vec3::ZERO, 1, 28., 55., false);
        let mut peaks = [0_f32; 2];
        for _ in 0..12 {
            air.advance_pressure(|_, _| 1.);
            for (peak, distance) in peaks.iter_mut().zip([28., 56.]) {
                *peak = peak.max(air.pressure_at(Vec3::X * distance, |_| 1.).length());
            }
        }
        assert!(peaks[0] > 45.);
        assert!(peaks[1] > 0. && peaks[1] < peaks[0] * 0.5);
    }

    #[test]
    fn pressure_crosses_dry_air_then_reverses_and_dies_without_a_residue() {
        let mut air = Atmosphere::default();
        air.release_pressure(Vec3::ZERO, 1, 35., 45., false);
        let p = Vec3::new(68., 28., 0.);
        let mut positive = false;
        let mut negative = false;
        for tick in 1..=24 {
            air.advance_pressure(|_, _| 1.);
            let open = air.pressure_at(p, |_| 1.);
            if tick <= 5 {
                assert_eq!(open, Vec3::ZERO);
            }
            positive |= open.x > 0.;
            negative |= open.x < 0.;
            assert_eq!(air.pressure_at(p, |_| 0.25), open * 0.25);
            assert_eq!(air.pressure_at(Vec3::Y * 150., |_| panic!()), Vec3::ZERO);
        }
        assert!(positive && negative && air.is_empty());
    }

    #[test]
    fn colliding_fronts_cancel_side_force_and_bounded_storage_keeps_the_strongest() {
        let mut air = Atmosphere::default();
        for sign in [-1., 1.] {
            air.release_pressure(Vec3::X * sign * 28., 1, 24., 50., false);
        }
        for _ in 0..3 {
            air.advance_pressure(|_, _| 1.);
        }
        let kick = air.pressure_at(Vec3::ZERO, |_| 1.);
        assert_eq!(kick.x, 0.);
        assert!(kick.y > 0.);
        for i in 0..200 {
            air.release_pressure(Vec3::ZERO, i, 5., 1., false);
        }
        air.release_pressure(Vec3::ZERO, 99, 210., 55., true);
        assert_eq!(air.fronts().len(), MAX_FRONTS);
        assert!(air.fronts().iter().any(|f| f.nuclear));
        assert!(air.valid());
    }

    #[test]
    fn only_the_water_removed_from_cold_air_can_land_again() {
        let mut air = Atmosphere::default();
        air.emit(Parcel {
            heat: 0.,
            ..cloud(0.)
        });
        let initial = air.parcels()[0].vapor;
        let mut drops = 0.;
        air.exchange(
            0.,
            |_| (Vec2::ZERO, Vec2::ZERO),
            |_, _| true,
            |_, m| drops += m,
        );
        assert!(drops > 0. && air.parcels()[0].vapor + drops <= initial);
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
        assert_eq!(a.gust(Vec3::Y * 20., 35, |_| true), Vec3::ZERO);
        assert!(a.valid());
    }
}
