//! What the dead leave behind. A body, a hull or a torn off part that has come
//! to rest is taken over from the rules as it lies: its last pose is kept, no
//! joint is solved again and no rule visits it. Blasts, tracks, rotors and
//! builders can move it until it weathers away on the display clock.
use super::contact::{over, Block};
use super::{Blow, Mover, Rotor, Wave, WAVE_REACH};
use crate::fow_rendering::{ObjectVisibility, PresentationFowGrid};
use crate::game_logic::ObjectId;
use crate::graphics::render_item::{PoseSource, RenderItem};
use crate::presentation_frame::{PresentationObjectType, UnitRenderInput};
use game_engine::common::fast_hash::FxHashMap;
use generals_sim::body::{blast_speed, loose::{Ground, Loose}};
use glam::{Mat4, Quat, Vec2, Vec3, Vec3Swizzles};

const GRAVITY: f32 = 64.;
/// Ticks a dead thing has to lie still before it is taken over.
const SETTLED: u32 = 24;
/// Blast that leaves nothing of a man near its heart.
const VAPORIZES: f32 = 1500.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Kind { Body, Hull, Scrap }

impl Kind {
    fn of(u: &UnitRenderInput) -> Option<Self> {
        if u.is_structure || u.contained_by.is_some() || u.cell_is_underwater || u.float_enabled || u.ash > 0. { return None; }
        if u.object_type == PresentationObjectType::Infantry {
            return (u.destroyed && !u.airborne_target && !u.parachuting).then_some(Self::Body);
        }
        if u.is_wreck() { return Some(Self::Hull); }
        #[cfg(feature = "game_client")]
        if u.specialized_draw.as_deref().is_some_and(|s| s.is_debris()) { return Some(Self::Scrap); }
        None
    }

    fn mass(self) -> f32 { match self { Self::Body => 5., Self::Hull => 50., Self::Scrap => 9. } }

    /// Keep a wreck readable longer than a chip of metal. Start the clock
    /// at rest, so even a long flight gets a visible landing.
    fn erosion(self, age: f32) -> f32 {
        let (hold, fade) = match self {
            Self::Scrap => (2., 1.5),
            Self::Body => (3., 2.),
            Self::Hull => (6., 3.),
        };
        ((age - hold) / fade).clamp(0., 1.)
    }

    /// How many may lie about.
    fn room(self) -> usize { match self { Self::Body => 180, Self::Hull => 56, Self::Scrap => 90 } }
}

/// What the collector does with a unit this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Care {
    /// Nothing to do with the dead.
    Living,
    /// Draw it even off screen, so that it is found lying when seen again.
    Watch,
    /// Draw it once more and hand over what was drawn.
    Take(Kind),
    /// Drawn from here.
    Kept,
}

#[derive(Clone, Copy)]
struct Watched { pose: Mat4, since: u32, seen: u32 }

#[derive(Clone, Copy)]
struct Pose { at: Vec3, turn: Quat }

struct Relic {
    id: ObjectId,
    kind: Kind,
    items: Vec<RenderItem>,
    /// As the rules had it when it was taken over. Gone once they let go of it.
    bound: Option<Mat4>,
    taken_at: u32,
    taken: Pose,
    was: Pose,
    now: Pose,
    body: Loose,
    felt: u32,
    swept: Vec<u32>,
    /// Share that has turned to ash, once it is burning.
    ash: Option<f32>,
    /// Keep the original dissolve pattern if the flash hits mid-fade.
    erosion_at_flash: f32,
    /// Depth it has sunk to, when even the field in view is too crowded.
    sunk: f32,
    shown: bool,
}

#[derive(Default)]
pub(in super::super) struct Remains {
    watched: FxHashMap<ObjectId, Watched>,
    relics: Vec<Relic>,
    /// Already gone from view while the simulation still owns them.
    gone: Vec<ObjectId>,
    tick: u32,
}

/// Everything that can move a relic during one draw.
pub(super) struct Forces<'a> {
    pub waves: &'a [Wave],
    pub blows: &'a [Blow],
    pub movers: &'a [Mover],
    pub blocks: &'a [Block],
    pub rotors: &'a [Rotor],
    pub sites: &'a [(Vec3, f32)],
}

fn lies(a: &Mat4, b: &Mat4) -> bool {
    a.w_axis.distance_squared(b.w_axis) < 0.01 && a.x_axis.distance_squared(b.x_axis) < 1e-4 && a.y_axis.distance_squared(b.y_axis) < 1e-4
}

impl Remains {
    pub(super) fn idle(&self) -> bool { self.relics.is_empty() }

    /// How high a man has to step where he is, with a slope up to every edge.
    pub(super) fn slope(&self, p: Vec3) -> f32 {
        self.relics.iter().filter(|r| r.kind != Kind::Body && r.bound.is_none() && r.ash.is_none()).filter_map(|r| {
            let half = r.body.half;
            let away = p.xz() - r.now.at.xz();
            let far = away.length();
            if far > half.length() + 6. { return None; }
            let middle = r.now.at + r.now.turn * (Vec3::Y * half.y);
            // The first point towards its middle that it covers.
            (0..6).find_map(|i| {
                let back = i as f32 * 1.2;
                let q = p.xz() - away.normalize_or_zero() * back.min(far);
                over(middle, r.now.turn, half, q.x, q.y)
                    .map(|h| (h - p.y - 1.6 * back) * (1. - r.erosion(f64::from(self.tick))))
            })
        }).fold(0., f32::max).min(14.)
    }

    pub(in super::super) fn care(&mut self, u: &UnitRenderInput, now: u32, at_rest: impl FnOnce() -> bool) -> Care {
        if let Some(i) = self.gone.iter().position(|&id| id == u.id) {
            if Kind::of(u).is_some() { return Care::Kept; }
            self.gone.swap_remove(i);
        }
        let held = self.relics.iter().position(|r| r.id == u.id && r.bound.is_some());
        let Some(kind) = Kind::of(u) else {
            // Burnt to ash, picked up or washed away. The rules have it back.
            if let Some(i) = held { self.relics.remove(i); }
            return Care::Living;
        };
        let pose = u.world_matrix_with_drawable_instance(None);
        if let Some(i) = held {
            if self.relics[i].bound.is_some_and(|b| lies(&b, &pose)) { return Care::Kept; }
            self.relics.remove(i);
        }
        let watched = self.watched.entry(u.id).or_insert(Watched { pose, since: now, seen: now });
        if !lies(&watched.pose, &pose) || now < watched.since { (watched.pose, watched.since) = (pose, now); }
        watched.seen = now;
        if now.wrapping_sub(watched.since) < SETTLED || !at_rest() { Care::Watch } else { Care::Take(kind) }
    }

    pub(in super::super) fn take(&mut self, u: &UnitRenderInput, kind: Kind, middle: Option<Vec3>, mut items: Vec<RenderItem>, now: u32) {
        if items.is_empty() { return; }
        let pose = u.world_matrix_with_drawable_instance(None);
        let turn = super::super::gameplay_to_render_transform(pose).to_scale_rotation_translation().1;
        let size = u.selection_radius.clamp(3., 26.);
        let (half, turn) = match kind {
            // Arms and legs spread out in all directions.
            Kind::Body => (Vec3::new(4.2, 0.9, 3.4), Quat::IDENTITY),
            Kind::Hull => (Vec3::new(0.92, 0.32, 0.56) * size, turn),
            Kind::Scrap => (Vec3::new(1., 0.36, 0.7) * (0.45 * size).clamp(1., 6.), turn),
        };
        let taken = Pose { at: middle.unwrap_or(items[0].world_position), turn };
        for item in &mut items {
            item.sea_mirror_only = false;
            (item.interpolation_source, item.rigid_motion) = (None, None);
            item.selection_flash_intensity = 0.;
        }
        self.watched.remove(&u.id);
        let mut body = Loose::new(half);
        // It already lies where it fell.
        body.rest();
        self.relics.push(Relic {
            id: u.id, kind, items, bound: Some(pose), taken_at: now, taken, was: taken, now: taken, body, felt: now, swept: Vec::new(), ash: None, erosion_at_flash: 0., sunk: 0., shown: true,
        });
    }

    /// A tick of the shared body physics for whatever is awake.
    fn step(&mut self, f: &Forces<'_>, ground: &dyn Fn(f32, f32) -> Option<f32>) {
        for r in &mut self.relics {
            r.was = r.now;
            if r.sunk > 0. { r.sunk += 0.04; }
            if let Some(ash) = &mut r.ash { *ash += 1. / 26.; }
            // The rules still move a hull they hold.
            let held = r.bound.is_some() && r.kind != Kind::Body;
            if !held {
                r.stir(f, self.tick.saturating_sub(1));
                if !r.body.asleep() {
                    let base = r.now.at.y;
                    r.body.step(&mut r.now.at, &mut r.now.turn, GRAVITY, |p| Ground {
                        height: ground(p.x, p.y).unwrap_or(base), grip: if r.kind == Kind::Body { 0.9 } else { 0.55 }, spring: 0.12, water: None,
                    });
                    // Walls and hulls stop it. It keeps what it had along them.
                    let up = Vec3::Y * r.body.half.y;
                    let mut middle = r.now.at + up;
                    let before = r.body.velocity;
                    for block in f.blocks.iter().filter(|b| b.id != r.id) { block.stop(&mut middle, &mut r.body.velocity, r.now.turn, r.body.half); }
                    r.now.at = middle - up;
                    if r.body.velocity.distance_squared(before) > 100. { r.body.push(Vec3::ZERO, Vec3::ZERO); }
                    if !r.now.at.is_finite() || !r.now.turn.is_finite() { (r.now, r.ash) = (r.was, Some(1.)); }
                }
            }
        }
        // Hulls and large scrap do not lie inside each other.
        if self.relics.iter().all(|r| r.kind == Kind::Body || r.body.asleep()) { return; }
        for i in 1..self.relics.len() {
            let (before, rest) = self.relics.split_at_mut(i);
            let b = &mut rest[0];
            if b.kind == Kind::Body { continue; }
            for a in before.iter_mut().filter(|a| a.kind != Kind::Body) {
                if a.body.asleep() && b.body.asleep() { continue; }
                let gap = (b.now.at - a.now.at).with_y(0.);
                let lack = 0.62 * (a.body.half.x + b.body.half.x) - gap.length();
                if lack <= 0. || (b.now.at.y - a.now.at.y).abs() > a.body.half.y + b.body.half.y { continue; }
                let out = gap.normalize_or(Vec3::X) * (lack * 3.).min(12.);
                let share = a.kind.mass() / (a.kind.mass() + b.kind.mass());
                if a.bound.is_none() { a.body.push(-out * (1. - share), Vec3::ZERO); }
                if b.bound.is_none() { b.body.push(out * share, Vec3::ZERO); }
            }
        }
    }

    pub(super) fn advance(&mut self, tick: f64, now: u32, f: &Forces<'_>, ground: &dyn Fn(f32, f32) -> Option<f32>) {
        if self.tick == 0 || now.saturating_sub(self.tick) > 90 || self.tick.saturating_sub(now) > 2 { self.tick = now; }
        while f64::from(self.tick) < tick {
            self.tick += 1;
            self.step(f, ground);
        }
    }

    // Full collection alone adds or retires bodies. Intervening draws can
    // sample the same immutable source meshes directly by index.
    pub(super) fn refresh(&self, tick: f64, items: &mut [RenderItem]) {
        let share = (tick - f64::from(self.tick) + 1.).clamp(0., 1.) as f32;
        for item in items {
            let PoseSource::Remains { body, mesh } = item.pose_source else { continue };
            self.relics[body as usize].pose(mesh as usize, share, tick, item);
        }
    }

    pub(super) fn draw(
        &mut self, tick: f64, now: u32, f: &Forces<'_>, alive: impl Fn(ObjectId) -> bool, fog: Option<&PresentationFowGrid>,
        ground: &dyn Fn(f32, f32) -> Option<f32>, scattered: &mut Vec<(Vec3, Vec2, f32)>, in_view: impl Fn(Vec3) -> bool, mut show: impl FnMut(RenderItem),
    ) {
        self.prune(now, &alive);
        for r in &mut self.relics { if r.bound.is_some() && !alive(r.id) { r.bound = None; } }
        self.advance(tick, now, f, ground);
        self.crowd();
        let gone = &mut self.gone;
        let share = (tick - f64::from(self.tick) + 1.).clamp(0., 1.) as f32;
        let mut kept = 0;
        self.relics.retain_mut(|r| {
            let at = r.was.at.lerp(r.now.at, share);
            if r.ash.is_some_and(|a| a > 0.85) {
                let away = f.blows.iter().map(|b| (at - b.at).xz()).min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
                scattered.push((at.xzy(), away.unwrap_or(Vec2::X).normalize_or(Vec2::X), 4.));
                if r.bound.is_some() { gone.push(r.id); }
                return false;
            }
            if r.erosion(tick) >= 1. {
                if r.bound.is_some() { gone.push(r.id); }
                return false;
            }
            let state = fog.map_or(PresentationFowGrid::CELL_VISIBLE, |g| g.state_at_world_xy(at.x, at.z));
            r.shown = state != PresentationFowGrid::CELL_HIDDEN && in_view(at);
            if r.sunk > 5. { return false; }
            let body = kept;
            kept += 1;
            if !r.shown { return true; }
            for (mesh, source) in r.items.iter().enumerate() {
                let mut item = source.clone();
                item.pose_source = PoseSource::Remains { body, mesh: mesh as u32 };
                r.pose(mesh, share, tick, &mut item);
                item.fow_visibility = if state == PresentationFowGrid::CELL_VISIBLE { ObjectVisibility::VISIBLE } else { ObjectVisibility::FOGGED };
                show(item);
            }
            true
        });
    }

    pub(super) fn prune(&mut self, now: u32, alive: impl Fn(ObjectId) -> bool) {
        self.watched.retain(|_, w| now.wrapping_sub(w.seen) <= 30);
        self.gone.retain(|id| alive(*id));
    }

    /// Past the limit the oldest goes, out of sight if there is one.
    fn crowd(&mut self) {
        for kind in [Kind::Body, Kind::Hull, Kind::Scrap] {
            let mut count = self.relics.iter().filter(|r| r.kind == kind).count();
            while count > kind.room() {
                let Some(i) = self.relics.iter().position(|r| r.kind == kind && !r.shown && r.bound.is_none()) else { break };
                self.relics.remove(i);
                count -= 1;
            }
            // Twice as many as that, all in one view: the earth takes a few.
            let sinking = self.relics.iter().filter(|r| r.kind == kind && r.sunk > 0.).count();
            for r in self.relics.iter_mut().filter(|r| r.kind == kind && r.sunk == 0. && r.bound.is_none()).take((count - sinking).saturating_sub(2 * kind.room())) { r.sunk = 0.02; }
        }
    }
}

impl Relic {
    fn erosion(&self, tick: f64) -> f32 {
        let age = (tick - f64::from(self.taken_at)) / f64::from(generals_sim::time::LOGIC_HZ);
        self.kind.erosion(age as f32)
    }

    fn pose(&self, mesh: usize, share: f32, tick: f64, item: &mut RenderItem) {
        let at = self.was.at.lerp(self.now.at, share);
        let turn = self.was.turn.slerp(self.now.turn, share);
        let source = self.items[mesh].world_matrix;
        let world = if self.sunk == 0. && at == self.taken.at && turn == self.taken.turn {
            source
        } else {
            Mat4::from_translation(at - Vec3::Y * self.sunk)
                * Mat4::from_quat(turn * self.taken.turn.inverse())
                * Mat4::from_translation(-self.taken.at) * source
        };
        if world != item.world_matrix { item.set_world_matrix(world); }
        if let Some(ash) = self.ash.filter(|_| self.erosion_at_flash == 0.) {
            item.construction_front = Some((ash, 3));
        } else {
            // Finish the same patches faster. Switching back to fresh ash
            // would bring back missing triangles and their stencil shadow.
            let start = self.erosion_at_flash;
            let burned = start + (1. - start) * (self.ash.unwrap_or(0.) / 0.85).min(1.);
            let fade = self.erosion(tick).max(burned);
            if fade > 0. { item.construction_front = Some((fade, 5)); }
        }
    }

    fn ignite(&mut self, since: u32) {
        if self.ash.is_none() {
            self.erosion_at_flash = self.erosion(f64::from(since));
            self.ash = Some(0.01);
        }
    }

    fn throw(&mut self, away: Vec3, speed: f32) {
        self.body.blast(self.id.0, away, speed);
    }

    fn stir(&mut self, f: &Forces<'_>, since: u32) {
        let at = self.now.at;
        for w in f.waves {
            let away = at - w.at;
            let far = away.length();
            if !w.arrives(at, 60., f64::from(since.max(self.felt)), &mut self.swept) { continue; }
            // Men are gone where the flash reached, metal only at its heart.
            if far < match self.kind { Kind::Body => 130., Kind::Scrap => 90., Kind::Hull => 62. } { self.ignite(since); }
            else { self.throw(away, blast_speed(700. * (1. - far / WAVE_REACH), self.kind.mass())); }
        }
        let felt = self.felt;
        for blow in f.blows.iter().filter(|b| b.tick > felt) {
            self.felt = self.felt.max(blow.tick);
            let away = at - blow.at;
            let near = 1. - away.length() / (1.25 * blow.reach.max(4.));
            if near <= 0. { continue; }
            if self.kind == Kind::Body && blow.damage * near > VAPORIZES * 0.4 && blow.damage > VAPORIZES && self.ash.is_none() {
                self.ignite(since);
                continue;
            }
            let speed = blast_speed(blow.damage * near, self.kind.mass()) * if self.kind == Kind::Body { 0.75 } else { 1. };
            if speed < 7. { continue; }
            self.throw(away, speed);
        }
        // Tracks go over a man. Metal they push along or knock aside.
        if self.kind != Kind::Body {
            for m in f.movers {
                let away = (at - m.at).with_y(0.);
                if away.length() > 0.75 * m.radius + 0.6 * self.body.half.x || (at.y - m.at.y).abs() > 14. { continue; }
                let push = m.velocity.with_y(0.);
                if away.dot(push) <= 0. { continue; }
                let give = if self.kind == Kind::Hull { 0.75 } else { 1.05 };
                let want = push * give + away.normalize_or_zero() * (0.3 * push.length());
                let lack = want - self.body.velocity.with_y(0.);
                if lack.dot(want) > 0. { self.body.push(lack * 0.6 + Vec3::Y * if self.kind == Kind::Scrap { 1.5 } else { 0.3 }, -away.normalize_or_zero() * 0.4 * self.body.half.x); }
            }
        }
        if self.kind == Kind::Scrap {
            for r in f.rotors {
                let (out, press) = r.at(at);
                let want = out * 17.;
                if press > 0.08 && self.body.velocity.dot(want) < want.length_squared() * 0.8 {
                    self.body.push(want * 0.35 + Vec3::Y * (1.8 * press), Vec3::Y * self.body.half.y);
                }
            }
        }
        // Builders push it off their ground.
        for &(site, radius) in f.sites {
            let away = (at - site).with_y(0.);
            if away.length() < radius + 0.6 * self.body.half.x && self.body.velocity.length() < 9. {
                self.body.push(away.normalize_or(Vec3::X) * 12. + Vec3::Y * 2., Vec3::ZERO);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relic(kind: Kind) -> Relic {
        let pose = Pose { at: Vec3::new(10., 0., 0.), turn: Quat::IDENTITY };
        let mut body = Loose::new(Vec3::new(3., 1., 2.));
        body.rest();
        Relic { id: ObjectId(4), kind, items: Vec::new(), bound: None, taken_at: 0, taken: pose, was: pose, now: pose, body, felt: 0, swept: Vec::new(), ash: None, erosion_at_flash: 0., sunk: 0., shown: true }
    }

    fn run(kind: Kind, f: &Forces<'_>, ticks: u32) -> Relic {
        let mut all = Remains { relics: vec![relic(kind)], ..Default::default() };
        for _ in 0..ticks { all.step(f, &|_, _| Some(0.)); }
        all.relics.remove(0)
    }

    const NONE: Forces<'static> = Forces { waves: &[], blows: &[], movers: &[], blocks: &[], rotors: &[], sites: &[] };

    #[test]
    fn old_bodies_scrap_and_hulls_clear_without_a_blast_or_camera_visit() {
        let mut remains = Remains::default();
        for (i, kind) in [Kind::Body, Kind::Scrap, Kind::Hull].into_iter().enumerate() {
            let mut r = relic(kind);
            r.id = ObjectId(i as u32 + 1);
            r.bound = Some(Mat4::IDENTITY);
            remains.relics.push(r);
        }
        let mut scattered = Vec::new();
        for tick in [5, 45, 360] {
            remains.draw(tick as f64, tick, &NONE, |id| id == ObjectId(1), None,
                &|_, _| Some(0.), &mut scattered, |_| false, |_| unreachable!());
            if tick == 45 { assert_eq!(remains.relics.len(), 3); }
        }
        assert!(remains.idle(), "retired models must stop drawing and colliding");
        assert_eq!(remains.gone, [ObjectId(1)], "a body still in the world must not reappear");
        assert!(scattered.is_empty(), "normal decay should not trigger a second explosion");
        remains.draw(361., 361, &NONE, |_| false, None, &|_, _| Some(0.),
            &mut scattered, |_| true, |_| unreachable!());
        assert!(remains.gone.is_empty());
    }

    #[test]
    fn retained_scrap_keeps_mesh_offsets_after_sort_and_retirement() {
        let mut scrap = relic(Kind::Scrap);
        for i in 0..2 {
            let at = scrap.taken.at + Vec3::Z * i as f32;
            scrap.items.push(RenderItem::new(
                scrap.id, "scrap".into(), i, at, Mat4::from_translation(at),
                &Default::default(), super::super::super::RenderPass::ForwardOpaque,
            ));
        }
        scrap.now.at += Vec3::X * 4.;
        let mut gone = relic(Kind::Body);
        gone.ash = Some(1.);
        let mut remains = Remains { tick: 10, relics: vec![gone, scrap], ..Default::default() };
        let mut items = Vec::new();
        remains.draw(9., 10, &NONE, |_| false, None, &|_, _| Some(0.), &mut Vec::new(),
            |_| true, |item| items.push(item));
        assert_eq!(items.len(), 2);
        items.reverse();
        for n in 1..=4 {
            for _ in 0..2 {
                remains.refresh(9. + n as f64 / 4., &mut items);
                assert_eq!(items[1].world_position, Vec3::X * (10. + n as f32));
                assert_eq!(items[0].world_position, items[1].world_position + Vec3::Z);
            }
        }
    }

    #[test]
    fn a_flash_cannot_restore_a_fading_hull_or_its_shadow() {
        let mut hull = relic(Kind::Hull);
        let at = hull.taken.at;
        let mut item = RenderItem::new(
            hull.id, "hull".into(), 0, at, Mat4::from_translation(at),
            &Default::default(), super::super::super::RenderPass::ForwardOpaque,
        );
        item.casts_volume_shadow = true;
        hull.items.push(item.clone());
        let tick = 8 * generals_sim::time::LOGIC_HZ;
        hull.pose(0, 1., f64::from(tick), &mut item);
        let (before, mode) = item.construction_front.unwrap();
        assert_eq!(mode, 5);
        assert!(!super::super::casts_volume_shadow(&item));
        let waves = [Wave { launched: tick, at, id: 8, front: 10. }];
        hull.stir(&Forces { waves: &waves, ..NONE }, tick);
        assert!(hull.ash.is_some());
        hull.pose(0, 1., f64::from(tick), &mut item);
        let (after, mode) = item.construction_front.unwrap();
        assert_eq!(mode, 5);
        assert!(after > before);
        assert!(!super::super::casts_volume_shadow(&item));
    }

    #[test]
    fn overlapping_fronts_push_once_each_even_on_repeated_draws() {
        let mut hull = relic(Kind::Hull);
        let waves = [0, 1, 2].map(|id| Wave { id, launched: 0, at: Vec3::new(10., 0., 120.), front: 130. });
        let forces = Forces { waves: &waves, ..NONE };
        hull.stir(&forces, 0);
        assert_eq!(hull.swept, [0, 1, 2]);
        let first = hull.body.velocity;
        assert!(first.z < 0.);
        hull.stir(&forces, 0);
        assert_eq!(hull.body.velocity, first);
        let mut scrap = relic(Kind::Scrap);
        let mut tank = relic(Kind::Hull);
        tank.body.half = Vec3::new(12., 3., 7.);
        tank.throw(Vec3::X, 40.);
        scrap.throw(Vec3::X, 40.);
        assert!(tank.body.velocity.y < scrap.body.velocity.y);
        assert!(tank.body.velocity.x > 2. * tank.body.velocity.y);
    }

    #[test]
    fn the_dead_lie_where_they_are_until_something_moves_them() {
        for kind in [Kind::Body, Kind::Hull, Kind::Scrap] {
            let r = run(kind, &NONE, 300);
            assert!(r.now.at == r.taken.at && r.body.asleep());
            let blow = [Blow { at: Vec3::ZERO, tick: 5, damage: 400., reach: 40. }];
            let r = run(kind, &Forces { blows: &blow, ..NONE }, 400);
            assert!(r.now.at.x > 13. && r.body.asleep(), "{kind:?} {:?}", r.now.at);
        }
    }

    #[test]
    fn a_low_rotor_sweeps_scrap_away_but_not_a_hull() {
        let rotors = [Rotor::Disc { at: Vec3::new(0., 14., 0.), radius: 34. }];
        assert!(run(Kind::Scrap, &Forces { rotors: &rotors, ..NONE }, 200).now.at.x > 14.);
        assert_eq!(run(Kind::Hull, &Forces { rotors: &rotors, ..NONE }, 200).now.at.x, 10.);
        let high = [Rotor::Disc { at: Vec3::new(0., 160., 0.), radius: 34. }];
        assert_eq!(run(Kind::Scrap, &Forces { rotors: &high, ..NONE }, 200).now.at.x, 10.);
    }

    #[test]
    fn a_site_is_cleared_and_a_flash_leaves_no_body() {
        let sites = [(Vec3::ZERO, 30.)];
        assert!(run(Kind::Hull, &Forces { sites: &sites, ..NONE }, 300).now.at.length() > 28.);
        let blow = [Blow { at: Vec3::ZERO, tick: 5, damage: 3000., reach: 80. }];
        let wave = [Wave { launched: 0, at: Vec3::new(10., 0., 40.), id: 3, front: 60. }];
        for kind in [Kind::Body, Kind::Hull] { assert!(run(kind, &Forces { waves: &wave, ..NONE }, 40).ash.is_some_and(|a| a > 0.85)); }
        let far = [Wave { launched: 0, at: Vec3::new(10., 0., 160.), id: 3, front: 200. }];
        assert!(run(Kind::Body, &Forces { waves: &far, ..NONE }, 200).now.at.z < -3.);
        assert!(run(Kind::Body, &Forces { blows: &blow, ..NONE }, 40).ash.is_some_and(|a| a > 0.85));
    }
}
