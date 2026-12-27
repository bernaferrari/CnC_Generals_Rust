//! Behavior suite extracted from `vehicles_and_lasers`.
use super::*;

/// Authored GLA rebuild content: the structures that expose a hole, the holes, and the
/// Worker the hole's RebuildHoleBehavior creates. Only INI-admitted modules can run the
/// worker/scaffold factory (a programmatic template carries no WorkerAIUpdate).
fn rebuild_hole_ini(tunnel_hole_hp: u32) -> String {
    format!(
        "Object GLATunnelNetwork\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = TunnelContain Tunnel\n End\n Behavior = RebuildHoleExposeDie Expose\n HoleName = GLAHoleTunnelNetwork\n End\nEnd\n\
Object GLAHoleTunnelNetwork\n KindOf = STRUCTURE SELECTABLE IMMOBILE REBUILD_HOLE\n Body = StructureBody Body\n MaxHealth = {tunnel_hole_hp}\n InitialHealth = {tunnel_hole_hp}\n End\n Behavior = RebuildHoleBehavior Rebuild\n WorkerObjectName = GLAInfantryWorker\n WorkerRespawnDelay = 20000\n End\nEnd\n\
Object GLABarracks\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 800\n InitialHealth = 800\n End\n Behavior = RebuildHoleExposeDie Expose\n HoleName = GLAHole\n End\nEnd\n\
Object GLAHole\n KindOf = STRUCTURE SELECTABLE IMMOBILE REBUILD_HOLE\n Body = StructureBody Body\n MaxHealth = 500\n InitialHealth = 500\n End\n Behavior = RebuildHoleBehavior Rebuild\n WorkerObjectName = GLAInfantryWorker\n WorkerRespawnDelay = 20000\n End\nEnd\n\
Object GLAInfantryWorker\n KindOf = INFANTRY SELECTABLE SALVAGER DOZER HARVESTER SCORE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = WorkerAIUpdate WorkerAI\n End\nEnd\n"
    )
}

mod airfields;
mod turret_tracking;
mod pursuit_and_weapon_choice;
mod hijacking_and_payloads;
mod rebuilding;
