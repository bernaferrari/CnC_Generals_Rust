//! Formation movement. Infantry-only cells share a local pressure field.
//! Mixed cells and vehicle ranks use individual neighbor checks.
use super::*;

#[derive(Default)]
pub(super) struct InfantryFlow {
    bins: FxHashMap<(i32, i32, u8), FootBin>,
    mixed: game_engine::common::fast_hash::FxHashSet<(i32, i32)>,
}

#[derive(Default)]
struct FootBin {
    center: Vec2,
    velocity: Vec2,
    count: u32,
}

fn foot_cell(p: Vec2) -> (i32, i32) {
    let grid = (p / 10.).floor();
    (grid.x as i32, grid.y as i32)
}

impl InfantryFlow {
    pub(super) fn survey(bodies: &[Body]) -> Self {
        let mut flow = Self::default();
        if bodies.len() >= generals_sim::object::group_movement::MASS_ORDER {
            for b in bodies {
                if b.is_walker {
                    let (x, z) = foot_cell(b.at);
                    let bin = flow.bins.entry((x, z, b.layer)).or_default();
                    bin.center += b.at;
                    bin.velocity += b.velocity;
                    bin.count += 1;
                } else {
                    // A vehicle can affect men in adjacent bins too.
                    let reach = b.radius + b.disc_offset + 18.;
                    if !reach.is_finite() || reach > 3. * CELL {
                        // Unusual geometry keeps exact steering for the pass.
                        return Self::default();
                    }
                    let (x0, z0) = cell(b.at - reach);
                    let (x1, z1) = cell(b.at + reach);
                    for z in z0..=z1 {
                        for x in x0..=x1 {
                            flow.mixed.insert((x, z));
                        }
                    }
                }
            }
        }

        flow
    }

    pub(super) fn covers(&self, at: Vec2) -> bool {
        !self.bins.is_empty() && !self.mixed.contains(&cell(at))
    }
    pub(super) fn course(&self, me: &Body, forward: Vec2) -> Option<Vec2> {
        if !self.covers(me.at) {
            return None;
        }
        let (x, z) = foot_cell(me.at);
        let mut pressure = Vec2::ZERO;
        let mut opposing = 0_f32;
        let side = forward.perp();
        for j in z.saturating_sub(1)..=z.saturating_add(1) {
            for i in x.saturating_sub(1)..=x.saturating_add(1) {
                let Some(bin) = self.bins.get(&(i, j, me.layer)) else {
                    continue;
                };
                let own = i == x && j == z;
                let n = (bin.count - u32::from(own)) as f32;
                if n == 0. {
                    continue;
                }
                let offset = (bin.center - me.at * bin.count as f32) / n;
                let d2 = offset.length_squared();
                if d2 >= 144. {
                    continue;
                }
                let weight = (1. - d2 / 144.) * n.min(4.);
                pressure -= offset * weight;
                if offset.dot(forward) > 0.
                    && (bin.velocity - if own { me.velocity } else { Vec2::ZERO }).dot(forward)
                        < -n * 2.
                {
                    opposing = opposing.max(weight);
                }
            }
        }
        // Opposing streams both step to their own left. Keep a continuous
        // forward component so a column cannot be pinned by its rear ranks.
        let drift = (pressure.dot(side) * 0.024 + opposing * 0.17).clamp(-0.58, 0.58);
        let pace = (1. + pressure.dot(forward) * 0.014).clamp(0.65, 1.);
        Some((forward * pace + side * drift).clamp_length_max(1.))
    }
}
impl Crowd {
    /// The steering radius stays local even at high speed. Neighbours
    /// pushing in the same direction only need elbow room. Crossing streams
    /// choose a consistent passing side before their noses meet.
    pub(in super::super) fn rank_course(&self, o: &Object, direction: Vec3) -> Option<Vec3> {
        let me = self.body(o.id)?;
        if self.guided(o.id) {
            return None;
        }
        let forward = direction.xz();
        if me.is_walker
            && let Some(v) = self.infantry.course(me, forward)
        {
            return Some(Vec3::new(v.x, 0., v.y));
        }
        let side = forward.perp();
        let mut push = Vec2::ZERO;
        let mut bend = 0_f32;
        let mut throttle = 1_f32;
        // Fast columns need to pick a passing side before meeting nose
        // to nose. Keep the shorter lookahead for parallel traffic.
        let reach = me.radius + me.disc_offset + self.widest + if me.is_walker { 12. } else { 48. };
        for (_, b) in self.rank_near(me, reach) {
            if b.id == me.id || b.layer != me.layer || (!me.is_walker && b.is_walker) {
                continue;
            }
            let offset = b.at - me.at;
            let dist2 = offset.length_squared();
            if dist2 >= reach * reach || dist2 < 1.0e-6 {
                continue;
            }
            let gap = dist2.sqrt();
            let normal = offset / gap;
            let ahead = offset.dot(forward);
            let room = me.radius
                + b.radius
                + me.disc_offset * normal.dot(me.axis).abs()
                + b.disc_offset * normal.dot(b.axis).abs()
                + if me.is_walker { 1. } else { 4. };
            if gap < room {
                push -= normal * ((room - gap) / room);
            }
            let along = b.velocity.dot(forward);
            let opposing = along < -2.;
            let horizon = if opposing && !me.is_walker { 48. } else { 24. };
            if ahead < 0. || ahead > room + horizon {
                continue;
            }
            let lateral = offset.dot(side);
            let across = me.radius + b.radius + b.disc_offset * b.axis.dot(side).abs() + 2.;
            if lateral.abs() > across {
                continue;
            }
            if !me.is_walker && b.moving && lateral.abs() < across * 0.82 && ahead < room + 12. {
                let closing = ((room + 12. - ahead) / 14.).clamp(0., 1.);
                let leader = (along / o.march_speed(generals_sim::world_rules::MotionRules::Enhanced).max(1.)).clamp(0.35, 1.);
                throttle = throttle.min(1. - closing * (1. - leader));
            }
            if !opposing && b.moving && along > 0.6 * me.velocity.length() {
                continue;
            }
            let weight = (1. - lateral.abs() / across) * (1. - ahead / (room + horizon));
            let turn = if (opposing && lateral < across * 0.4) || lateral <= 0. {
                weight
            } else {
                -weight
            };
            if turn.abs() > bend.abs() {
                bend = turn;
            }
        }
        // A pressure gradient should separate lanes, never reverse the
        // whole rank just because another column is thicker.
        let offset = (push * 2.4).clamp_length_max(0.85);
        // In a packed crossing, summing all the braking suggestions
        // can erase the entire stride before the contact pass even runs.
        // Use the most restrictive leader for speed and reserve the
        // pressure field primarily for choosing a lane.
        let advance = (throttle + 0.45 * offset.dot(forward)).max(0.55);
        let drift = (1.45 * bend + offset.dot(side)).clamp(-0.88, 0.88);
        let velocity = (forward * advance + side * drift).clamp_length_max(1.);
        Some(Vec3::new(velocity.x, 0., velocity.y))
    }
}
