//! C++ AIPathfind.cpp:9278-9429 — attack LOS against this Pathfinder's cells.

use super::*;
use generals_sim::pathfinding::{GridCoord, PathfindLayerEnum};

impl Pathfinder {
    /// The caller supplies its AI rule and the actual terrain/weapon LOS query.
    /// Terrain is queried only at the original C++ point, before cell traversal.
    pub(crate) fn is_attack_view_blocked_with_observations(
        &self,
        attacker: &Object,
        attacker_pos: &Coord3D,
        victim: Option<&Object>,
        victim_pos: &Coord3D,
        attack_uses_los: bool,
        clear_terrain: &mut dyn FnMut() -> Result<bool, String>,
    ) -> Result<bool, String> {
        resolve_attack_view(
            attack_uses_los,
            attacker.is_kind_of(KindOf::AttackNeedsLineOfSight),
            attacker.is_kind_of(KindOf::Immobile),
            attacker.get_current_weapon().is_some(),
            clear_terrain,
            || {
                let trace = AttackViewTrace {
                    attacker: attacker.get_id(),
                    attacker_layer: PathfindLayerEnum::from_u32(attacker.get_layer() as u32),
                    attacker_container: attacker.get_contained_by().unwrap_or(INVALID_ID),
                    attacker_slaver: Self::object_slaver_id(attacker),
                    victim: victim.map_or(INVALID_ID, Object::get_id),
                    victim_layer: victim.map_or(PathfindLayerEnum::Ground, |victim| {
                        PathfindLayerEnum::from_u32(victim.get_layer() as u32)
                    }),
                    victim_slaver: victim.map_or(INVALID_ID, Self::object_slaver_id),
                };
                self.trace_attack_view(&trace, attacker_pos, victim_pos)
            },
        )
    }

    fn trace_attack_view(
        &self,
        trace: &AttackViewTrace,
        attacker_pos: &Coord3D,
        victim_pos: &Coord3D,
    ) -> bool {
        // C++ captures the victim cell before substituting an elevated attacker
        // layer for a ground victim. Keep the two cell observations distinct.
        let victim_cell_obstacle = self
            .inner
            .pathfinder
            .obstacle_observation_at(GridCoord::from_world(victim_pos), trace.victim_layer)
            .and_then(|(_, obstacle, _)| obstacle);
        let mut layer = trace.victim_layer;
        let mut skip_count = 0;
        if trace.attacker_layer != PathfindLayerEnum::Ground {
            skip_count = 3;
            if layer == PathfindLayerEnum::Ground {
                layer = trace.attacker_layer;
            }
        }

        self.inner.iterate_cells_along_line_world(
            attacker_pos,
            victim_pos,
            layer,
            |_from, to, _x, _y| {
                if skip_count > 0 {
                    skip_count -= 1;
                    return 0;
                }
                let Some((cell_type, obstacle, transparent)) =
                    self.inner.pathfinder.obstacle_observation_at(to, layer)
                else {
                    return 0;
                };
                if cell_type != PathfindCellType::Obstacle {
                    return 0;
                }
                // PathfindCell::isObstaclePresent never matches INVALID_ID.
                let present = |id| id != INVALID_ID && obstacle == Some(id);
                if present(trace.attacker)
                    || present(trace.victim)
                    || present(trace.victim_slaver)
                    || present(trace.attacker_container)
                    || present(trace.attacker_slaver)
                    || transparent
                    || victim_cell_obstacle.is_some_and(present)
                {
                    return 0;
                }
                // The original TODO does not ignore the victim's container.
                1
            },
        ) != 0
    }
}

// Preserve the original short-circuit order without eager native terrain work.
fn resolve_attack_view(
    uses_los: bool,
    needs_los: bool,
    immobile: bool,
    has_weapon: bool,
    clear_terrain: &mut dyn FnMut() -> Result<bool, String>,
    trace: impl FnOnce() -> bool,
) -> Result<bool, String> {
    if !uses_los || !needs_los {
        return Ok(false);
    }
    if !immobile && has_weapon && !clear_terrain()? {
        return Ok(true);
    }
    Ok(trace())
}

struct AttackViewTrace {
    attacker: ObjectID,
    attacker_layer: PathfindLayerEnum,
    attacker_container: ObjectID,
    attacker_slaver: ObjectID,
    victim: ObjectID,
    victim_layer: PathfindLayerEnum,
    victim_slaver: ObjectID,
}
