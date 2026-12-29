//! Optional movement traces and overhead drawings from recorded poses.

use super::*;

pub(super) struct Diagnostics {
    tail: bool,
    watch: Option<u32>,
}

impl Diagnostics {
    pub(super) fn from_env() -> Self {
        Self {
            tail: std::env::var("LAB_TAIL").is_ok(),
            watch: std::env::var("LAB_WATCH").ok().and_then(|v| v.parse().ok()),
        }
    }

    pub(super) fn order(&self, world: &GameLogic, group: &[ObjectId]) {
        if !self.tail {
            return;
        }
        for &id in group {
            let Some(unit) = world.host_object(id) else {
                continue;
            };
            if unit.ai_state() != AIState::Moving
                || unit.movement.path.is_empty()
                || unit
                    .motion.navigation.requested_destination
                    .is_some_and(|p| p.distance(unit.get_position()) < 20.)
            {
                eprintln!(
                    "did not leave: {id:?} {:?} goal {:?} path {} waiting {} queue {} stuck {}",
                    unit.ai_state(),
                    unit.motion.navigation.requested_destination,
                    unit.movement.path.len(),
                    unit.motion.navigation.waiting_for_path,
                    unit.motion.navigation.queue_for_path_frame,
                    unit.motion.blocking.is_blocked_and_stuck
                );
            }
        }
    }

    /// Compare against the previous pose before the caller records this tick.
    pub(super) fn sample(
        &self,
        world: &GameLogic,
        actor: &Actor,
        unit: &crate::game_logic::Object,
        tick: u32,
    ) {
        if self.watch == Some(actor.id.0) {
            if tick.is_multiple_of(HZ as u32)
                && let Some(to) = unit.movement.current_path_position()
            {
                let grid = &world.pathfinding_system.grid;
                let from = unit.get_position();
                let route = unit
                    .movement
                    .path
                    .iter_from_raw(unit.movement.path_cursor.current())
                    .take(3)
                    .map(|(_, n)| n.position.xz().round())
                    .collect::<Vec<_>>();
                let hits = grid.ground_contact(unit, from, to).map(|(p, _)| p.xz());
                eprintln!(
                    "lane {tick} held {} layer {} ground {:?} contact {hits:?} route {route:?}",
                    unit.motion.blocking.standstill.1,
                    unit.motion.pathfind_layer,
                    grid.cell_type(grid.world_to_grid(from))
                );
            }
            eprintln!(
                "watch {tick} at {:.0?} turn {:.0} speed {:.1} goal {:?} next {:?} of {} away {} {:?} stuck {} blocked {} waiting {} attack-path {}",
                unit.get_position().xz(),
                unit.get_orientation().to_degrees(),
                unit.physical_velocity().xz().length(),
                unit.motion.navigation.requested_destination.map(|p| p.xz().round()),
                unit.movement.target_position.map(|p| p.xz().round()),
                unit.movement.path.len(),
                unit.motion.movement_yield.is_moving_away(),
                unit.ai_state(),
                unit.motion.blocking.is_blocked_and_stuck,
                unit.motion.blocking.num_frames_blocked,
                unit.motion.navigation.waiting_for_path,
                unit.motion.navigation.is_attack_path
            );
        }
        if self.tail
            && actor
                .track
                .last()
                .is_some_and(|t| t.2 != (unit.ai_state() == AIState::Moving))
        {
            eprintln!(
                "{tick} {:?} {:?} at {} goal {:?} path {} away {} waiting {} queue {} source {:?}",
                actor.id,
                unit.ai_state(),
                unit.get_position().xz(),
                unit.motion.navigation.requested_destination.map(|p| p.xz()),
                unit.movement.path.len(),
                unit.motion.movement_yield.is_moving_away(),
                unit.motion.navigation.waiting_for_path,
                unit.motion.navigation.queue_for_path_frame,
                unit.orders.last_command_source
            );
        }
    }

    pub(super) fn finish(
        &self,
        world: &GameLogic,
        scene: &Scene,
        actors: &[Actor],
        goals: &FormationGoals,
        picture: Option<&str>,
    ) -> Result<(), String> {
        if self.tail {
            print_tail(world, scene, actors, goals);
        }
        if let Some(path) = picture {
            let grid = &world.pathfinding_system.grid;
            let blocked = |p: Vec2| {
                !grid.cell_passable_for(
                    grid.world_to_grid(Vec3::new(p.x, 0., p.y)),
                    generals_sim::pathfinding::SURFACE_GROUND,
                    false,
                )
            };
            let posts: Vec<_> = actors
                .iter()
                .filter_map(|a| Some((a.goal?, a.man)))
                .collect();
            draw(scene, actors, blocked, &posts)?
                .save(path)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

fn print_tail(world: &GameLogic, scene: &Scene, actors: &[Actor], goals: &FormationGoals) {
    for (squad, s) in scene.squads.iter().enumerate() {
        let mut count = 0;
        let mut turned = 0.;
        let mut way = 0.;
        for actor in actors.iter().filter(|a| a.squad == squad) {
            let (Some(first), Some(last)) = (actor.track.first(), actor.track.last()) else {
                continue;
            };
            turned += actor.turn_radians().to_degrees();
            way += actor.path_length(0, actor.track.len()) / first.0.distance(last.0).max(10.);
            count += 1;
        }
        if count > 0 {
            eprintln!(
                "squad {squad} {}: turned {:.0} way {:.2}",
                s.0,
                turned / count as f32,
                way / count as f32
            );
        }
    }
    for actor in actors {
        let (Some(&(rest, ..)), Some(unit)) = (actor.track.last(), world.host_object(actor.id))
        else {
            continue;
        };
        let last = actor
            .track
            .iter()
            .rposition(|t| t.0.distance(rest) > 2.)
            .unwrap_or(0);
        let off = goals.distance(actor);
        eprintln!(
            "{:?} squad {} settled {last} off {off:.0} at {rest:.0} state {:?} goal {:?} away {}",
            actor.id,
            actor.squad,
            unit.ai_state(),
            unit.motion.navigation.requested_destination,
            unit.motion.movement_yield.is_moving_away()
        );
    }
}

/// Six moments from above, with the way everyone came.
fn draw(
    scene: &Scene,
    actors: &[Actor],
    blocked: impl Fn(Vec2) -> bool,
    goals: &[(Vec2, bool)],
) -> Result<image::RgbImage, String> {
    const SIDE: usize = 640;
    // A casualty can disappear before the first order. Keep its trail but
    // sample the survivors through their last tick.
    let ticks = actors.iter().map(|a| a.track.len()).max().unwrap_or(0);
    if ticks == 0 {
        return Err(format!("{}: no recorded positions to draw", scene.name));
    }
    let first = scene.orders.first().map_or(0, |o| o.0 as usize).min(ticks);
    let all = || actors.iter().flat_map(|a| a.track.iter().map(|t| t.0));
    let (lo, hi) = (
        all().fold(Vec2::INFINITY, Vec2::min) - 20.,
        all().fold(Vec2::NEG_INFINITY, Vec2::max) + 20.,
    );
    let scale = SIDE as f32 / (hi - lo).max_element();
    let mut image =
        image::RgbImage::from_pixel(3 * SIDE as u32, 2 * SIDE as u32, image::Rgb([34, 40, 34]));
    for (shot, fraction) in [2, 3, 5, 7, 10, 15].into_iter().enumerate() {
        let t = (first + (ticks - first) * fraction / 15).saturating_sub(1);
        let origin = Vec2::new((shot % 3 * SIDE) as f32, (shot / 3 * SIDE) as f32);
        let mut dot = |p: Vec2, color: [u8; 3]| {
            let p = (p - lo) * scale;
            if p.min_element() < 0. || p.max_element() >= SIDE as f32 - 1. {
                return;
            }
            let p = origin + p;
            image.put_pixel(p.x as u32, p.y as u32, image::Rgb(color));
        };
        for i in 0..SIDE * SIDE {
            let p = lo + Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) / scale;
            if blocked(p) {
                dot(p, [70, 40, 60]);
            }
        }
        for a in actors {
            for pose in a.track.iter().take(t + 1) {
                dot(pose.0, [62, 74, 60]);
            }
        }
        for a in actors {
            let Some(&(at, turn, moving)) = a.track.get(t) else {
                continue;
            };
            let x = Vec2::new(turn.cos(), -turn.sin());
            let hue = [[235, 120, 90], [100, 170, 240], [240, 210, 90]][a.squad % 3];
            let hue = if moving {
                hue
            } else {
                hue.map(|c| (c as f32 * 0.6) as u8)
            };
            let step = 0.8 / scale;
            let (nx, ny) = (
                (a.half.x / step).ceil() as i32,
                (a.half.y / step).ceil() as i32,
            );
            for i in -nx..=nx {
                for j in -ny..=ny {
                    let edge = i.abs() == nx || j.abs() == ny;
                    let nose = i > nx / 2 && j == 0;
                    dot(
                        at + x * i as f32 * step + x.perp() * j as f32 * step,
                        if edge || nose { [20, 20, 20] } else { hue },
                    );
                }
            }
        }
        for &(g, man) in goals {
            for i in 0..9 {
                dot(
                    g + Vec2::new((i % 3) as f32, (i / 3) as f32) / scale,
                    if man { [90, 255, 120] } else { [255, 255, 255] },
                );
            }
        }
    }
    Ok(image)
}

#[test]
fn early_casualties_do_not_cut_off_the_survivors_last_pose() {
    let actor = |id, ticks| Actor {
        id: ObjectId(id),
        man: true,
        half: Vec2::splat(2.5),
        squad: id as usize,
        goal: None,
        track: vec![(Vec2::ZERO, 0., false); ticks],
    };
    let mut actors = [actor(0, HZ * 2), actor(1, 1), actor(2, 0)];
    actors[0].track.last_mut().unwrap().2 = true;
    let scene = &SCENES[0];
    let image = draw(scene, &actors, |_| false, &[]).unwrap();
    // The only unit left at the center of the final panel is moving.
    let side = image.height() / 2;
    assert_eq!(
        image.get_pixel(5 * side / 2, 3 * side / 2).0,
        [235, 120, 90]
    );
    assert!(draw(scene, &actors[2..], |_| false, &[]).is_err());
}
