//! Who fouled a surface, and the dust and poison lying on decks above it.
//! Bridges hold no water or soil, so a deck keeps only what settled there.
use super::*;

/// Whoever answers for the harm a tainted surface does. Travels with the
/// taint, so a cloud blown into another street still has an author.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    owner: u32,
    /// One past the side's index. Zero is nobody.
    side: u8,
}
impl Claim {
    pub fn new(owner: u32, side: u8) -> Self {
        Self { owner, side: side.saturating_add(1) }
    }
    pub fn get(self) -> Option<(u32, u8)> {
        (self.side > 0).then(|| (self.owner, self.side - 1))
    }
    pub(super) fn or(self, other: Self) -> Self {
        if self.side > 0 { self } else { other }
    }
    pub(super) fn bits(self) -> [u32; 2] {
        [self.owner, u32::from(self.side)]
    }
}

/// What lies on one cell of a deck.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Film {
    pub fallout: f32,
    pub gas: f32,
    pub claim: Claim,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Decks(BTreeMap<(u8, i32, i32), Film>);

impl Decks {
    const LIMIT: usize = 1024;

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn sample(&self, layer: u8, p: Vec2) -> Film {
        let (x, z) = key(p);
        self.0.get(&(layer, x, z)).copied().unwrap_or_default()
    }
    pub fn iter(&self) -> impl Iterator<Item = (u8, Vec2, Film)> + '_ {
        self.0.iter().map(|(&(layer, x, z), &film)| (layer, center((x, z)), film))
    }
    pub fn deposit(&mut self, layer: u8, p: Vec2, what: Deposit, amount: f32, claim: Claim) {
        if !p.is_finite() || !amount.is_finite() || amount <= 0. {
            return;
        }
        let (x, z) = key(p);
        let k = (layer, x, z);
        if matches!(what, Deposit::Wash) {
            self.0.remove(&k);
            return;
        }
        if !matches!(what, Deposit::Fallout | Deposit::Gas)
            || (self.0.len() >= Self::LIMIT && !self.0.contains_key(&k))
        {
            return;
        }
        let film = self.0.entry(k).or_default();
        let v = if matches!(what, Deposit::Fallout) { &mut film.fallout } else { &mut film.gas };
        *v = (*v + amount).min(4.);
        film.claim = claim.or(film.claim);
    }
    /// One 100 ms step. Dust cools as fast as it does on the ground. Vapour
    /// has no soil to soak into: it drains away, faster in the rain.
    pub fn step(&mut self, rain: f32) {
        let rain = rain.clamp(0., 1.);
        self.0.retain(|_, film| {
            film.fallout *= 0.994 - 0.01 * rain;
            film.gas *= 0.985 - 0.04 * rain;
            film.fallout + film.gas > 0.01
        });
    }
    pub(super) fn valid(&self) -> bool {
        self.0.len() <= Self::LIMIT
            && self.0.iter().all(|(&(_, x, z), f)| {
                x.unsigned_abs() <= 1_000_000
                    && z.unsigned_abs() <= 1_000_000
                    && [f.fallout, f.gas].iter().all(|v| (0. ..=4.).contains(v))
            })
    }
    pub(super) fn fingerprint(&self, put: &mut impl FnMut(u32)) {
        put(self.0.len() as u32);
        for (&(layer, x, z), f) in &self.0 {
            for v in [u32::from(layer), x as u32, z as u32, f.fallout.to_bits(), f.gas.to_bits()] {
                put(v);
            }
            f.claim.bits().into_iter().for_each(&mut *put);
        }
    }
}

/// A wide taint does not lie there all at once. It runs out from its source,
/// fast at first and slower towards its full reach. The edge of the harm, and
/// the burning line drawn there, are wherever it has got to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spread {
    pub at: Vec3,
    pub radius: f32,
    pub gas: bool,
    pub claim: Claim,
    since: u32,
    /// When its source last fed it.
    fed: u32,
}

impl Spread {
    pub const LIMIT: usize = 64;
    /// Smaller spills cover their few cells directly.
    pub const LEAST: f32 = 40.;
    /// Speed at the source, in world units per second.
    const PACE: f32 = 90.;
    /// From clean ground to the full dose of the front.
    const RAMP: f32 = 40.;

    pub fn new(at: Vec3, radius: f32, gas: bool, claim: Claim, now: u32) -> Self {
        Self { at, radius, gas, claim, since: now, fed: now }
    }
    pub fn same(&self, at: Vec3, radius: f32, gas: bool) -> bool {
        self.gas == gas && self.at.distance_squared(at) < 64. && (self.radius - radius).abs() < 1.
    }
    pub fn feed(&mut self, now: u32) {
        self.fed = now;
    }
    pub fn spent(&self, now: u32) -> bool {
        now > self.fed.saturating_add(90)
    }
    fn ticks(&self) -> f32 {
        60. * self.radius / Self::PACE
    }
    pub fn front(&self, now: u32) -> f32 {
        let left = 1. - (now.saturating_sub(self.since) as f32 / self.ticks()).min(1.);
        self.radius * (1. - left * left)
    }
    /// Still moving, or arrived only just now.
    pub fn running(&self, now: u32) -> bool {
        now.saturating_sub(self.since) as f32 <= self.ticks() + 3.
    }
    /// How much of its dose has arrived at this distance from the source.
    pub fn arrived(&self, now: u32, distance: f32) -> f32 {
        let front = self.front(now);
        if front >= self.radius { return 1.; }
        ((front - distance) / Self::RAMP).clamp(0., 1.)
    }
    /// The least that lies behind the moving front. Farther in, the source
    /// itself has seen to it already.
    pub fn floor(&self, now: u32, distance: f32) -> f32 {
        let front = self.front(now);
        if distance > front || distance < front - 1.6 * Self::RAMP { return 0.; }
        (if self.gas { 0.36 } else { 0.26 }) * ((front - distance) / Self::RAMP).min(1.)
    }
    pub(super) fn valid(&self) -> bool {
        self.at.is_finite() && (Self::LEAST..=300.).contains(&self.radius) && self.fed >= self.since
    }
    pub(super) fn fingerprint(&self, put: &mut impl FnMut(u32)) {
        for v in [self.at.x, self.at.y, self.at.z, self.radius] { put(v.to_bits()); }
        for v in [u32::from(self.gas), self.since, self.fed] { put(v); }
        self.claim.bits().into_iter().for_each(put);
    }
}

impl Cell {
    pub(super) fn foul(&self) -> f32 {
        self.gas + self.dissolved + self.fallout
    }
}
impl Ground {
    /// Whoever adds to the taint answers for it from here on.
    pub fn claim(&mut self, p: Vec2, claim: Claim) {
        if let Some(c) = self.cells.get_mut(&key(p))
            && c.foul() > 0.
        {
            c.claim = claim.or(c.claim);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poison_keeps_its_author_as_it_spreads() {
        let mut ground = Ground::default();
        let (at, by) = (Vec2::splat(8.), Claim::new(42, 0));
        ground.deposit(at, Deposit::Gas, 4.);
        ground.claim(at, by);
        for _ in 0..40 {
            ground.advance(
                0., Vec2::X * 8.,
                |_| Some(Site { bed: Bed { height: 0., water: false }, material: Material::Stone, moisture: 0. }),
                |_, _, _, _| true,
                |_, _, _, _| {},
            );
        }
        let next = ground.sample(at + Vec2::X * SPAN);
        assert!(next.gas > 0.01 && next.claim == by, "{next:?}");
        assert_eq!(by.get(), Some((42, 0)));
    }

    #[test]
    fn a_wide_taint_runs_out_smoothly_and_stops_at_its_reach() {
        let s = Spread::new(Vec3::ZERO, 200., false, Claim::default(), 100);
        assert_eq!(s.front(100), 0.);
        let mut last = 0.;
        for now in (103..=235).step_by(3) {
            let front = s.front(now);
            // No step longer than two thirds of a cell, and never backwards.
            assert!(front >= last && front - last < 10., "{now}: {last} to {front}");
            assert!(s.floor(now, front + 1.) == 0. && s.arrived(now, front + 1.) == if front < 200. { 0. } else { 1. });
            last = front;
        }
        assert!(last == 200. && !s.running(240) && s.spent(191) && !s.spent(190));
    }

    #[test]
    fn a_deck_holds_dust_until_it_cools_or_is_washed() {
        let (mut decks, at) = (Decks::default(), Vec2::splat(8.));
        decks.deposit(3, at, Deposit::Fallout, 1., Claim::new(7, 1));
        decks.deposit(4, at, Deposit::Fallout, 1., Claim::default());
        decks.deposit(4, at, Deposit::Wash, 1., Claim::default());
        assert!(decks.sample(4, at) == Film::default() && decks.sample(3, at).fallout == 1.);
        for _ in 0..1200 { decks.step(0.); }
        assert!(decks.is_empty());
    }
}
