//! Death lets go of the joints: fourteen points, the bones between them, and
//! the real ground. The body keeps the speed it had, takes the blow that
//! killed it, folds, and comes to rest on whatever slope is under it.
use super::*;

const HIP_L: usize = 0;
const HIP_R: usize = 1;
const ARM_L: usize = 2;
const ARM_R: usize = 3;
const HEAD: usize = 4;
const ELBOW_L: usize = 5;
const HAND_L: usize = 6;
const ELBOW_R: usize = 7;
const HAND_R: usize = 8;
const KNEE_L: usize = 9;
const FOOT_L: usize = 10;
const KNEE_R: usize = 11;
const FOOT_R: usize = 12;
const STOCK: usize = 13;
const MUZZLE: usize = 14;
const POINTS: usize = 15;
/// Clearance of each point: half the thickness of the limb around it.
const ROUND: [f32; POINTS] = [0.95, 0.95, 0.85, 0.85, 0.95, 0.5, 0.35, 0.5, 0.35, 0.6, 0.62, 0.6, 0.62, 0.3, 0.3];
const STEP: f32 = 1. / 60.;
const GRAVITY: f32 = 72.;

pub(super) struct Fall {
    at: [Vec3A; POINTS],
    was: [Vec3A; POINTS],
    bones: Vec<(u8, u8, f32)>,
    age: f32,
    owed: f32,
    pub(super) still: f32,
    scale: f32,
    floor: f32,
    /// Seconds the legs keep holding some weight.
    nerve: f32,
}

impl Fall {
    pub(super) fn new(frames: &Frames, drive: &Drive<'_>, stride: Vec3, shove: Vec3, id: u32, hold: Hold) -> Self {
        let s = drive.scale;
        let end = |i: usize, long: f32| frames[i].0 + frames[i].1.x_axis * long * s;
        let mut p = [Vec3::ZERO; POINTS];
        p[HIP_L] = frames[9].0;
        p[HIP_R] = frames[12].0;
        p[ARM_L] = frames[3].0;
        p[ARM_R] = frames[6].0;
        p[HEAD] = end(2, 1.);
        p[ELBOW_L] = frames[4].0;
        p[HAND_L] = frames[5].0;
        p[ELBOW_R] = frames[7].0;
        p[HAND_R] = frames[8].0;
        p[KNEE_L] = frames[10].0;
        p[FOOT_L] = frames[11].0;
        p[KNEE_R] = frames[13].0;
        p[FOOT_R] = frames[14].0;
        p[STOCK] = end(15, -1.8);
        p[MUZZLE] = end(15, 5.);
        let mut bones = Vec::with_capacity(20);
        let mut tie = |a: usize, b: usize, long: f32| bones.push((a as u8, b as u8, long * s));
        let torso = SPINE + YOKE;
        for (a, b, long) in [
            (HIP_L, HIP_R, HIP * 2.), (ARM_L, ARM_R, SHOULDER * 2.),
            (HIP_L, ARM_L, torso.hypot(SHOULDER - HIP)), (HIP_R, ARM_R, torso.hypot(SHOULDER - HIP)),
            (HIP_L, ARM_R, torso.hypot(SHOULDER + HIP)), (HIP_R, ARM_L, torso.hypot(SHOULDER + HIP)),
            (HEAD, ARM_L, 1.9f32.hypot(SHOULDER)), (HEAD, ARM_R, 1.9f32.hypot(SHOULDER)),
            (ARM_L, ELBOW_L, UPPER), (ELBOW_L, HAND_L, FOREARM), (ARM_R, ELBOW_R, UPPER), (ELBOW_R, HAND_R, FOREARM),
            (HIP_L, KNEE_L, THIGH), (KNEE_L, FOOT_L, SHIN), (HIP_R, KNEE_R, THIGH), (KNEE_R, FOOT_R, SHIN),
            (STOCK, MUZZLE, 6.8),
        ] {
            tie(a, b, long);
        }
        // Speed at the moment of death, then the blow. A bullet turns the
        // shoulders and buckles the knees. It does not throw a man backwards.
        let face = Quat::from_rotation_z(drive.yaw);
        let base = if drive.airborne || drive.velocity.length() > 30. { drive.velocity } else { face * stride };
        let r = |salt: u32| noise(id, 40 + salt) - 0.5;
        let away = shove.try_normalize().unwrap_or_else(|| face * Vec3::new(-1., r(0), 0.).normalize());
        // Some crumple on the spot, some fold forward, some are knocked down.
        let force = mix(-5., 17., noise(id, 31));
        let turn = r(1) * 13.;
        let mut was = p;
        for (i, old) in was.iter_mut().enumerate() {
            let high = match i {
                HEAD => 1.15,
                ARM_L | ARM_R => 1.,
                ELBOW_L..=HAND_R => 0.8,
                HIP_L | HIP_R => 0.35,
                KNEE_L | KNEE_R => 0.1,
                _ => 0.,
            };
            let spin = match i {
                ARM_L | ELBOW_L | HAND_L => 1.,
                ARM_R | ELBOW_R | HAND_R => -1.,
                _ => 0.,
            };
            let loose = Vec3::new(r(i as u32 + 2), r(i as u32 + 20), 0.) * 5.;
            let v = base + (away * force * high + face * Vec3::X * turn * spin + loose * high) * s;
            *old = p[i] - v * STEP;
        }
        if hold == Hold::Empty {
            p[STOCK] = p[HAND_R];
        }
        Self {
            at: p.map(Vec3A::from),
            was: was.map(Vec3A::from),
            bones,
            age: 0.,
            owed: 0.,
            still: 0.,
            scale: s,
            floor: f32::NEG_INFINITY,
            nerve: 0.14 + 0.4 * noise(id, 33),
        }
    }

    pub(super) fn advance(&mut self, dt: f32, moved: Vec3, drive: &Drive<'_>, frames: &mut Frames) {
        // A blast in the simulation carries the body along, asleep or not.
        if moved.length_squared() > 4e-4 {
            self.still = 0.;
        }
        // Digging a crater under a body drops it in.
        let mid = (self.at[HIP_L] + self.at[HIP_R]) * 0.5;
        if let Some(h) = (drive.ground)(mid.x, mid.y) {
            if (h - self.floor).abs() > 0.15 * self.scale {
                self.still = 0.;
                self.floor = h;
            }
        }
        if self.still < 0.5 {
            self.owed = (self.owed + dt).min(4.);
            let carried = if dt > 0. && dt < 1. { Vec3A::from(moved / dt) } else { Vec3A::ZERO };
            while self.owed >= STEP {
                self.owed -= STEP;
                self.step(drive, carried);
                if self.still >= 0.5 { self.owed = 0.; }
            }
        }
        self.read(frames, dt > 0.);
    }

    fn step(&mut self, drive: &Drive<'_>, carried: Vec3A) {
        self.age += STEP;
        let s = self.scale;
        let mean = self.at.iter().zip(&self.was).take(13).map(|(a, b)| *a - *b).sum::<Vec3A>() / (13. * STEP);
        // Follow the flight the simulation computed for this body.
        let pull = if drive.airborne || carried.length() > 25. { (carried - mean) * 0.3 * STEP } else { Vec3A::ZERO };
        for (p, old) in self.at.iter_mut().zip(&mut self.was) {
            let v = (*p - *old) * 0.992 + pull;
            *old = *p;
            *p += v - Vec3A::Z * (GRAVITY * s * STEP * STEP);
        }
        // The rifle stays in the hand for a moment, then drops.
        let grip = self.age < 0.18;
        let legs = ((self.nerve - self.age) / self.nerve).clamp(0., 1.);
        for _ in 0..5 {
            for i in 0..self.bones.len() {
                let (a, b, long) = self.bones[i];
                self.tie(a as usize, b as usize, long, 1.);
            }
            // Joints fold one way and only so far.
            for (a, b, least) in [
                (HEAD, HIP_L, 4.2), (HEAD, HIP_R, 4.2), (KNEE_L, KNEE_R, 1.), (FOOT_L, FOOT_R, 1.1),
                (HIP_L, FOOT_L, mix(4.7, 6.5, legs)), (HIP_R, FOOT_R, mix(4.7, 6.5, legs)),
                (ARM_L, KNEE_L, 2.6), (ARM_R, KNEE_R, 2.6), (ARM_L, HAND_L, 1.5), (ARM_R, HAND_R, 1.5),
                (HAND_L, HIP_L, 1.2), (HAND_R, HIP_R, 1.2),
            ] {
                self.apart(a, b, least * s);
            }
            let ahead = self.forward();
            for (hip, knee, foot, way) in [(HIP_L, KNEE_L, FOOT_L, 1.), (HIP_R, KNEE_R, FOOT_R, 1.),
                (ARM_L, ELBOW_L, HAND_L, -0.7), (ARM_R, ELBOW_R, HAND_R, -0.7)] {
                let bent = (self.at[knee] - (self.at[hip] + self.at[foot]) * 0.5).dot(ahead * way);
                if bent < 0.12 * s {
                    let fix = ahead * way * ((0.12 * s - bent) * 0.35);
                    self.at[knee] += fix;
                    self.at[hip] -= fix * 0.25;
                    self.at[foot] -= fix * 0.25;
                }
            }
            if grip {
                let d = self.at[HAND_R] - self.at[STOCK].lerp(self.at[MUZZLE], 0.28);
                self.at[STOCK] += d;
                self.at[MUZZLE] += d;
            }
            for i in 0..POINTS {
                let p = self.at[i];
                let Some(h) = (drive.ground)(p.x, p.y) else { continue };
                let deep = h + ROUND[i] * s - p.z;
                if deep > 0. {
                    self.at[i].z += deep;
                    // Cloth on dirt: grip in proportion to the weight on it.
                    let mut slide = self.at[i] - self.was[i];
                    slide.z = 0.;
                    let long = slide.length();
                    if long > 1e-6 {
                        self.at[i] -= slide * ((deep * 0.55 + 0.012 * s) / long).min(1.);
                    }
                    // No bounce.
                    self.was[i].z = self.was[i].z.max(self.at[i].z - 0.02 * s);
                }
            }
        }
        // Nobody rests bent double. The feet slide out until the hips are down.
        let hips = (self.at[HIP_L] + self.at[HIP_R]) * 0.5;
        let high = (drive.ground)(hips.x, hips.y).map_or(0., |h| (hips.z - h) / s - 1.5);
        let propped = high > 0.25 && self.age > 0.35 && !drive.airborne;
        if propped {
            let flat = |v: Vec3A| Vec3A::new(v.x, v.y, 0.).try_normalize();
            let feet = (self.at[FOOT_L] + self.at[FOOT_R]) * 0.5;
            let way = flat(feet - self.at[HEAD]).or_else(|| flat(self.forward())).unwrap_or(Vec3A::X);
            let push = way * (0.11 * high.min(3.) * s);
            for i in [FOOT_L, FOOT_R, KNEE_L, KNEE_R] {
                self.at[i] += push;
                self.was[i] += push * 0.6;
            }
        }
        let fastest = self.at.iter().zip(&self.was).map(|(a, b)| a.distance_squared(*b)).fold(0., f32::max);
        if fastest.sqrt() < 0.022 * s && self.age > 0.6 && (!propped || self.age > 4.) { self.still += STEP; } else { self.still = 0.; }
        if self.age > 6. && fastest.sqrt() < 0.06 * s { self.still = 1.; }
    }

    fn tie(&mut self, a: usize, b: usize, long: f32, hard: f32) {
        let d = self.at[b] - self.at[a];
        let now = d.length().max(1e-4);
        let fix = d * ((now - long) / now * 0.5 * hard);
        self.at[a] += fix;
        self.at[b] -= fix;
    }

    fn apart(&mut self, a: usize, b: usize, least: f32) {
        if self.at[a].distance_squared(self.at[b]) < least * least {
            self.tie(a, b, least, 0.6);
        }
    }

    fn forward(&self) -> Vec3A {
        let left = self.at[ARM_L] - self.at[ARM_R] + (self.at[HIP_L] - self.at[HIP_R]);
        let up = self.at[ARM_L] + self.at[ARM_R] - self.at[HIP_L] - self.at[HIP_R];
        left.cross(up).normalize_or_zero()
    }

    /// Joint frames from the points, in the same convention as a living man.
    fn read(&self, frames: &mut Frames, advance_rifle: bool) {
        let s = self.scale;
        let at = |i: usize| Vec3::from(self.at[i]);
        let ahead = Vec3::from(self.forward());
        let (hips, yoke) = ((at(HIP_L) + at(HIP_R)) * 0.5, (at(ARM_L) + at(ARM_R)) * 0.5);
        let up = (yoke - hips).normalize_or(Vec3::Z);
        let spine = |left: Vec3| {
            let x = left.cross(up).normalize_or(ahead);
            Mat3::from_cols(up, x, up.cross(x))
        };
        let pelvis = spine(at(HIP_L) - at(HIP_R));
        frames[0] = (hips, Mat3::from_cols(pelvis.y_axis, pelvis.z_axis, pelvis.x_axis));
        let chest = spine(at(ARM_L) - at(ARM_R));
        frames[1] = (yoke - up * YOKE * s, chest);
        let neck = yoke + up * (NECK - YOKE) * s;
        frames[2] = (neck, aligned(at(HEAD) - neck + up * 0.3 * s, ahead));
        for (first, a, b, c, face) in [(3, ARM_L, ELBOW_L, HAND_L, -ahead), (6, ARM_R, ELBOW_R, HAND_R, -ahead),
            (9, HIP_L, KNEE_L, FOOT_L, ahead), (12, HIP_R, KNEE_R, FOOT_R, ahead)] {
            frames[first] = (at(a), aligned(at(b) - at(a), face));
            frames[first + 1] = (at(b), aligned(at(c) - at(b), face));
            let last = &mut frames[first + 2];
            *last = if first < 9 {
                (at(c), aligned(at(c) - at(b), face))
            } else {
                // Toes point away from the shin and never into the ground.
                let shin = (at(c) - at(b)).normalize_or(Vec3::NEG_Z);
                let mut toe = (ahead - shin * shin.dot(ahead)).normalize_or(ahead) + shin * 0.35;
                if at(c).z < self.floor + 1.6 * s { toe.z = toe.z.max(-0.02); }
                let toe = toe.normalize_or(ahead);
                (at(c), { let x = (shin - toe * toe.dot(shin)).normalize_or(Vec3::NEG_Z); Mat3::from_cols(x, toe, x.cross(toe)) })
            };
        }
        // Unlike the joints above, the rifle blends from its previous pose.
        // A redraw at the same tick must not roll it farther onto its side.
        if !advance_rifle { return; }
        let bore = (at(MUZZLE) - at(STOCK)).normalize_or(Vec3::X);
        // A dropped rifle lies on its side.
        let down = if self.age < 0.18 { frames[15].1.y_axis } else { frames[15].1.y_axis.lerp(bore.cross(Vec3::Z), 0.2) };
        frames[15] = (at(STOCK) + bore * 1.8 * s, aligned(bore, down));
    }
}
