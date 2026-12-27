//! What an explosion does to the air that was already there.
//!
//! Every cloud is drawn from its age alone, so each used to stand in a world
//! of its own: a warhead went off next to a burning tank and the tank's smoke
//! never moved. Here a blast acts on all gas at once, whoever made it. Its
//! hot ball takes up room, so older smoke is pushed out of the way and stays
//! there. Then the rising column drinks: air runs back in along the ground,
//! leans every other plume toward it and lifts what arrives into the cloud.
//!
//! Both are functions of two ages, the blast's and the smoke's. Nothing is
//! stored, so skipped or repeated frames agree and nothing can flicker.
use super::gas_volume::{GasBody, smooth};
use glam::Vec3;

/// One explosion as the air feels it, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Blow {
    pub at: Vec3,
    /// Seconds since it went off.
    pub age: f32,
    /// Radius of the room its gas makes for itself.
    pub room: f32,
    /// How fast the front runs, in units a second.
    pub speed: f32,
    /// 0 for a shell. 1 for a column that draws in everything near its foot.
    pub draw: f32,
    /// Where that column ends.
    pub head: Vec3,
}

/// Smoke this much older than a blast was there to be hit by it.
const BEFORE: f32 = 0.22;

impl Blow {
    /// Where air that rested at `p` is now, how much it was stretched, and
    /// the share that has gone up the column. `age` is that of the smoke.
    fn carry(&self, p: Vec3, age: f32, firm: f32) -> (Vec3, f32, f32) {
        let was_there = smooth(0.02, BEFORE, age - self.age);
        let mut at = p;
        let mut stretch = 1.;
        if was_there > 0. {
            let from = p - self.at;
            let r = from.length().max(0.5);
            let since = self.age - r / self.speed;
            if since > 0. {
                // Air does not shrink: what the ball displaces has to go
                // somewhere, so near smoke moves far and far smoke barely.
                let room = self.room * was_there * (1. - firm) * (1. - (-since / 0.30).exp());
                let out = (r.powi(3) + room.powi(3)).cbrt();
                stretch = out / r;
                // It lifts as it is shoved, and not before.
                let way = (from / r + Vec3::Z * (0.10 * ((stretch - 1.) * 5.).min(1.))).normalize_or(Vec3::Z);
                at = self.at + way * out;
                at.z = at.z.max(p.z.min(self.at.z + 0.2 * out));
            }
        }
        let mut taken = 0.;
        if self.draw > 0. && self.age > 0.9 {
            let flat = (at - self.at).truncate();
            let d = flat.length().max(0.5);
            let reach = 3.4 * self.room;
            // Only as long as both the smoke and the updraft have existed.
            let time = age.min(self.age - 0.9);
            let pull = self.draw * 0.30 * self.room * (1. - smooth(5., 13., self.age))
                * smooth(0.10, 0.45, d / reach) * (1. - smooth(0.45, 1., d / reach));
            // Smoke above the inflow is not dragged along the ground.
            let low = 1. - smooth(0.25, 0.7, (at.z - self.at.z) / (self.head.z - self.at.z).max(1.));
            let inward = (pull * low * time).min(0.8 * d);
            at -= (flat / d * inward).extend(0.);
            // What reaches the foot goes up with everything else.
            taken = self.draw * low * smooth(0.5, 0.95, inward / d) * was_there;
            at.z += taken * 0.55 * (self.head.z - self.at.z);
        }
        (at, stretch, taken)
    }

    fn push(&self, body: &mut GasBody) {
        if body.age <= 0.03 { return; }
        let center = Vec3::from(body.center);
        if (center - self.at).truncate().length_squared() > (4. * self.room + 60.).powi(2) { return; }
        // A shell in the middle of a great fireball stirs it and does not
        // blow a hole in it: that gas is as hot, and there is more of it.
        let firm = (body.heat * 1.6).max(smooth(0.45, 1.3, body.radius / self.room)).min(1.);
        let (at, stretch, taken) = self.carry(center, body.age, firm);
        if at.distance_squared(center) < 0.02 { return; }
        if body.axis[3] > 0. {
            // The ends move, not the middle, so a trail stays in one piece.
            let arm = Vec3::from_slice(&body.axis) * body.axis[3];
            let a = self.carry(center - arm, body.age, firm).0;
            let b = self.carry(center + arm, body.age, firm).0;
            let bent = GasBody::tube(a, b, body.radius);
            body.center = bent.center;
            body.axis = bent.axis;
        } else {
            body.center = at.to_array();
        }
        // Sheared smoke is wider, thinner and torn.
        let grown = stretch.powf(0.40).min(1.7);
        body.radius *= grown;
        body.height *= grown.sqrt();
        body.density *= (1. - 0.8 * taken) / (grown * stretch.min(4.).sqrt());
        body.torn = body.torn.max((body.torn + 0.45 * (1. - 1. / stretch)).min(0.92));
        // A flame is put out by the blast that blows it away.
        body.heat *= 1. / stretch.min(4.);
    }
}

/// Let every blast act on the gas of all others, oldest blast first.
pub(super) fn blow(bodies: &mut [GasBody], blows: &mut Vec<Blow>) {
    blows.retain(|b| b.at.is_finite() && b.room > 0. && b.age >= 0.);
    blows.sort_by(|a, b| b.age.total_cmp(&a.age));
    for blow in blows.iter() {
        for body in bodies.iter_mut() { blow.push(body); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nuke(age: f32) -> Blow {
        Blow { at: Vec3::ZERO, age, room: 90., speed: 260., draw: 1., head: Vec3::Z * 200. }
    }
    fn puff(x: f32, age: f32) -> GasBody {
        GasBody { density: 0.2, age, ..GasBody::ball(Vec3::new(x, 0., 20.), 12., 12.) }
    }
    fn after(blow: Blow, mut body: GasBody) -> GasBody {
        super::blow(std::slice::from_mut(&mut body), &mut vec![blow]);
        body
    }

    #[test]
    fn a_shell_does_not_hollow_out_a_great_fireball() {
        let shell = Blow { room: 20., draw: 0., ..nuke(0.8) };
        let ball = |radius, heat| GasBody { density: 0.2, age: 2., heat, ..GasBody::ball(Vec3::new(6., 0., 20.), radius, radius) };
        for body in [ball(40., 0.), ball(10., 0.9)] {
            assert!(Vec3::from(after(shell, body).center).distance(Vec3::from(body.center)) < 3.);
        }
        assert!(Vec3::from(after(shell, ball(5., 0.)).center).distance(Vec3::new(6., 0., 20.)) > 3.);
    }

    #[test]
    fn old_smoke_is_thrown_out_and_new_smoke_is_not() {
        let hit = after(nuke(0.8), puff(60., 3.));
        assert!(hit.center[0] > 78., "{}", hit.center[0]);
        assert!(hit.density < 0.2 && hit.torn > 0.);
        assert_eq!(after(nuke(0.8), puff(60., 0.5)), puff(60., 0.5), "born after the blast");
        assert_eq!(after(nuke(0.1), puff(60., 3.)), puff(60., 3.), "the front is not here yet");
        let far = after(nuke(0.8), puff(150., 3.)).center[0] - 150.;
        assert!(far > 0. && far < 0.3 * (hit.center[0] - 60.));
    }

    #[test]
    fn the_column_drinks_the_smoke_around_it() {
        let lean = 140. - after(nuke(4.), puff(140., 2.)).center[0];
        assert!(lean > 8., "a fresh plume bends in: {lean}");
        let early = after(nuke(1.), puff(100., 6.)).center[0];
        let late = after(nuke(6.), puff(100., 11.)).center[0];
        assert!(late < early, "what was thrown out comes back: {early} then {late}");
    }

    #[test]
    fn smoke_never_jumps_and_trails_never_tear() {
        for x in [5., 30., 80., 160., 260.] {
            let mut last: Option<Vec3> = None;
            for step in 0..1500 {
                let age = step as f32 / 120.;
                let now = Vec3::from(after(nuke(age), puff(x, age + 2.)).center);
                if let Some(was) = last { assert!(now.distance(was) < 6., "{x} at {age}: {was} to {now}"); }
                last = Some(now);
            }
        }
        let mut two = [GasBody { age: 4., ..GasBody::tube(Vec3::X * 40., Vec3::X * 60., 3.) },
            GasBody { age: 4., ..GasBody::tube(Vec3::X * 60., Vec3::X * 60. + Vec3::Y * 20., 3.) }];
        super::blow(&mut two, &mut vec![nuke(1.)]);
        let end = |b: &GasBody, way: f32| Vec3::from(b.center) + Vec3::from_slice(&b.axis) * (b.axis[3] * way);
        assert!(end(&two[0], 1.).distance(end(&two[1], -1.)) < 0.01);
    }
}
