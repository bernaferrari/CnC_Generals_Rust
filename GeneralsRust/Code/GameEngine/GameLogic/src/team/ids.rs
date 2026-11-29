// Team IDs, attitude, pending scripts, CreateUnitsInfo, relations
//
// Split from `team.rs` for module-size parity.
// Observable behavior is unchanged.

#[derive(Debug, Clone)]
pub(crate) struct PendingTeamScriptEvent {
    team_id: TeamID,
    script_name: String,
}

#[derive(Debug, Clone)]
struct PendingTeamGenericScriptEval {
    team: Arc<RwLock<Team>>,
    prototype: Arc<TeamPrototype>,
    team_name: String,
    script_name: String,
    script_index: usize,
    current_player_name: Option<String>,
}

fn queue_team_script_event(
    world: &crate::system::engine_stores::WorldServices,
    team_id: TeamID,
    script_name: &str,
) {
    if team_id == TEAM_ID_INVALID || script_name.is_empty() {
        return;
    }
    if let Ok(mut pending) = world.pending_team_script_events().lock() {
        pending.push(PendingTeamScriptEvent {
            team_id,
            script_name: script_name.to_owned(),
        });
    }
}

#[cfg(test)]
fn drain_pending_team_script_events() -> Vec<PendingTeamScriptEvent> {
    take_team_script_events(&crate::system::engine_stores::active_services())
}

fn take_team_script_events(
    world: &crate::system::engine_stores::WorldServices,
) -> Vec<PendingTeamScriptEvent> {
    world.pending_team_script_events().lock()
        .map(|mut pending| std::mem::take(&mut *pending))
        .unwrap_or_default()
}

/// The end-of-frame adapter can deliver only when this world's slot is free.
pub(crate) fn flush_pending_team_script_events(
    world: &Arc<crate::system::engine_stores::WorldServices>,
    frame: u32,
) {
    let Ok(engine) = world.scripts().engine().try_write() else {
        return;
    };
    if let Some(engine) = engine.as_ref() {
        dispatch_pending_team_script_events(world, engine, frame);
    }
}

/// The script-phase adapter already has its interpreter, even during a slot loan.
pub(crate) fn dispatch_pending_team_script_events(
    world: &Arc<crate::system::engine_stores::WorldServices>,
    engine: &crate::scripting::engine::ScriptEngine,
    frame: u32,
) {
    // Detached save candidates hold callbacks until admission.
    if crate::runtime_world_transaction::world_runtime_staging_active_in(world) {
        return;
    }
    let pending = take_team_script_events(world);
    if pending.is_empty() {
        return;
    }
    crate::system::engine_stores::with_world_services(world, || {
        for event in pending {
            engine.run_standalone_team_script_at_frame(&event.script_name, Some(event.team_id), frame);
        }
    });
}

/// Wave 256: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}
