//! Two mixed armies meet on open ground. Movement alone flatters the engine:
//! turrets, shells, wrecks, fires and death cost most when everybody fights.
use super::*;

const SECONDS: usize = 40;
/// Which unit, and how many out of every ten.
const ATTACKERS: &[(&str, usize)] = &[(TANK, 4), (CAR, 2), (MAN, 4)];
const DEFENDERS: &[(&str, usize)] =
    &[("GLATankScorpion", 4), ("GLAVehicleQuadCannon", 2), ("GLAInfantryRebel", 4)];

pub(super) fn run(definitions: &RetailWorldDefinitions, each: usize) -> Result<String, String> {
    let mut world = field(definitions)?;
    let (player, foe) = participants(&world)?;
    let (west, east) = (Vec2::new(850., 1100.), Vec2::new(1550., 1100.));
    let mut armies = Vec::new();
    for (owner, roster, at) in [(player, ATTACKERS, west), (foe, DEFENDERS, east)] {
        let mut ids = Vec::new();
        for i in 0..each {
            let mut slot = i % 10;
            let name = roster.iter().find(|(_, n)| slot < *n || { slot -= n; false }).expect("ten slots").0;
            let spot = at + Vec2::from_angle(i as f32 * 2.4) * 14. * (i as f32).sqrt();
            let mut spot = Vec3::new(spot.x, 0., spot.y);
            spot.y = world.terrain_ground_height_at(spot).unwrap_or_default();
            let id = world.with_own_services_mut(|w| {
                w.create_object_for_player_with_effects(name, owner, spot, None, &mut Default::default())
            });
            ids.push(id.ok_or_else(|| format!("no {name}"))?);
        }
        armies.push((owner, ids));
    }
    for (index, to) in [(0, east), (1, west)] {
        let (owner, ids) = &armies[index];
        let mut to = Vec3::new(to.x, 0., to.y);
        to.y = world.terrain_ground_height_at(to).unwrap_or_default();
        world.with_own_services_mut(|w| CommandExecutor::new(w, *owner).execute_attack_move(ids, to, -1))
            .map_err(|e| format!("{e:?}"))?;
    }
    let mut ticks = Vec::with_capacity(SECONDS * HZ);
    for _ in 0..SECONDS * HZ {
        let start = Instant::now();
        world.with_own_services_mut(GameLogic::update);
        ticks.push(start.elapsed().as_secs_f64() * 1000.);
    }
    let left: Vec<_> = armies.iter()
        .map(|(_, ids)| ids.iter().filter(|&&id| world.host_object(id).is_some_and(|o| o.is_alive())).count())
        .collect();
    let mean = ticks.iter().sum::<f64>() / ticks.len() as f64;
    ticks.sort_unstable_by(f64::total_cmp);
    Ok(format!("battle {each} against {each}: {left:?} left | tick {mean:.2} ms, p95 {:.2}, worst {:.1}",
        ticks[ticks.len() * 95 / 100], ticks[ticks.len() - 1]))
}
