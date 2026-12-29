//! Shoots down every building that topples or collapses, from a tank parked on
//! one side, and compares where it came down with what the player was shown.
use super::*;

pub(super) fn run(definitions: &RetailWorldDefinitions, only: Option<&str>) -> Result<String, String> {
    let mut names: Vec<String> = field(definitions)?.definitions.templates.iter()
        .filter(|(name, t)| t.is_kind_of(KindOf::Structure) && !t.is_kind_of(KindOf::Bridge)
            && t.modules.receiving_object_definition.is_some()
            && only.is_none_or(|only| name.contains(only)))
        .map(|(name, _)| name.clone()).collect();
    names.sort_unstable();
    // Enough of them to know, few enough to wait for.
    if only.is_none_or(str::is_empty) { let step = names.len().div_ceil(60).max(1); names = names.into_iter().step_by(step).collect(); }
    let (mut told, mut wrong, mut settle, mut heaps) = (0, 0, 0, Vec::new());
    for (i, name) in names.iter().enumerate() {
        let mut world = field(definitions)?;
        let (player, foe) = participants(&world)?;
        world.set_ai_active(foe, false);
        let side = [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y][i % 4];
        let mut place = |name: &str, owner, at: Vec2| {
            let mut spot = Vec3::new(at.x, 0., at.y);
            spot.y = world.terrain_ground_height_at(spot).unwrap_or_default();
            world.with_own_services_mut(|w| w.create_object_for_player_with_effects(name, owner, spot, None, &mut Default::default()))
        };
        let home = Vec2::new(1200., 1100.);
        let (Some(id), Some(gun)) = (place(name, foe, home), place(TANK, player, home + side * 130.)) else { continue };
        world.with_own_services_mut(GameLogic::update);
        let Some(shown) = world.foresee_fall(id, &[gun]) else { { settle += 1; continue } };
        if let Some(o) = world.host_object_mut(id) { o.active_body_ledger.health.current = o.active_body_ledger.health.current.min(90.); }
        let _ = world.with_own_services_mut(|w| CommandExecutor::new(w, player).execute_attack(&[gun], id));
        let (mut fell, mut last) = (None, None);
        for _ in 0..40 * HZ {
            world.with_own_services_mut(GameLogic::update);
            let Some(o) = world.host_object(id) else { break };
            if o.is_alive() { last = world.collapse_fall_direction(id).map(Vec2::from); }
            let c = &o.display.collapse;
            fell = c.structure_collapse_data.as_ref().and_then(|d| d.fall_dir).map(Vec2::from)
                .or_else(|| c.structure_topple_data.as_ref().map(|d| Vec2::new(d.dir_x, d.dir_y)));
            if fell.is_some() { break; }
        }
        // Most go down at once. What broke them last tells which way.
        let fell = fell.or(last);
        let first = world.rubble_near(home, 120.);
        for _ in 0..8 * HZ { world.with_own_services_mut(GameLogic::update); }
        let heap = world.rubble_near(home, 120.);
        heaps.push(heap);
        told += 1;
        let ahead = (shown.to - shown.from).normalize_or_zero();
        let good = fell.is_some_and(|f| f.normalize_or_zero().dot(ahead) > 0.95);
        if !good { wrong += 1; }
        if !good || only.is_some() {
            println!("{name}: shown {ahead:.2} over {:.0} by {:.0}, fell {fell:?}, heap {first:?} then {heap:?}", shown.to.distance(shown.from), shown.half);
        }
    }
    let deep = heaps.iter().map(|h| h.0).fold(0., f32::max);
    let wide = heaps.iter().map(|h| h.1).sum::<usize>() / heaps.len().max(1);
    Ok(format!("{told} buildings brought down, {wrong} not where shown, {settle} settle in place; deepest heap {deep:.1}, {wide} heaped cells each"))
}
