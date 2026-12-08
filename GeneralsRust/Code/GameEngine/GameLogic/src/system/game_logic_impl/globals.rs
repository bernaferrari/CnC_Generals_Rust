fn map_collision_geometry(
    info: &crate::common::GeometryInfo,
    template_type: Option<game_engine::system::geometry::GeometryType>,
) -> CollisionGeometryInfo {
    let dx = info.bounds().max.x - info.bounds().min.x;
    let dy = info.bounds().max.y - info.bounds().min.y;
    let dz = info.bounds().max.z - info.bounds().min.z;
    let radius = (dx.max(dy) * 0.5).max(0.01);
    let height = dz.max(0.01);
    let is_small = radius < 1.0;
    match template_type {
        Some(game_engine::system::geometry::GeometryType::Sphere) => {
            CollisionGeometryInfo::new_sphere(radius, is_small)
        }
        Some(game_engine::system::geometry::GeometryType::Box) => {
            CollisionGeometryInfo::new_box(dx.max(0.01), dy.max(0.01), is_small)
                .with_z_height(height)
        }
        Some(game_engine::system::geometry::GeometryType::Cylinder) => {
            CollisionGeometryInfo::new_cylinder(radius, height, is_small)
        }
        None => {
            if height <= radius * 0.5 {
                CollisionGeometryInfo::new_sphere(radius, is_small)
            } else {
                CollisionGeometryInfo::new_cylinder(radius, height, is_small)
            }
        }
    }
}

fn build_global_weapon_bonus_set() -> WeaponBonusSet {
    game_engine::common::ini::get_global_data().map_or_else(WeaponBonusSet::new, |global_data| {
        WeaponBonusSet::from_game_data_entries(&global_data.read().weapon_bonus_entries)
    })
}

struct GameLogicEnergyLookup;

impl EnergyObjectLookup for GameLogicEnergyLookup {
    fn energy_production(&self, obj: ObjectHandle) -> i32 {
        // Wave 344: dual_world_registry_unavailable is not an early skip;
        // try OBJECT_REGISTRY then GameLogic.objects, else 0. The fallback
        // reads GameLogic's own map under a scoped borrow — no Arc clone.
        let object_id = obj.value() as ObjectID;
        if let Some(value) = OBJECT_REGISTRY.with_object(object_id, |guard| {
            guard.get_template().get_energy_production()
        }) {
            return value;
        }
        get_game_logic()
            .try_lock()
            .ok()
            .and_then(|logic| {
                logic
                    .objects
                    .get(&object_id)
                    .and_then(|entry| entry.read().ok())
                    .map(|guard| guard.get_template().get_energy_production())
            })
            .unwrap_or(0)
    }

    fn energy_bonus(&self, obj: ObjectHandle) -> i32 {
        // Wave 344: dual_world_registry_unavailable is not an early skip;
        // try OBJECT_REGISTRY then GameLogic.objects, else 0. The fallback
        // reads GameLogic's own map under a scoped borrow — no Arc clone.
        let object_id = obj.value() as ObjectID;
        if let Some(value) =
            OBJECT_REGISTRY.with_object(object_id, |guard| guard.get_template().get_energy_bonus())
        {
            return value;
        }
        get_game_logic()
            .try_lock()
            .ok()
            .and_then(|logic| {
                logic
                    .objects
                    .get(&object_id)
                    .and_then(|entry| entry.read().ok())
                    .map(|guard| guard.get_template().get_energy_bonus())
            })
            .unwrap_or(0)
    }
}

struct GameLogicEnergyOwnerCallbacks;

impl EnergyOwnerCallbacks for GameLogicEnergyOwnerCallbacks {
    fn on_power_brown_out_change(&self, player: PlayerHandle, brown_out: bool) {
        let player_id = player.value() as PlayerIndex;
        let __player_list_arc = player_list();
        if let Ok(list) = __player_list_arc.read() {
            if let Some(player_arc) = list.get_player(player_id) {
                if let Ok(mut guard) = player_arc.write() {
                    let _ = guard.on_power_brown_out_change(brown_out);
                }
            }
        }
    }
}

fn install_energy_integration() {
    let _ = set_energy_object_lookup(Arc::new(GameLogicEnergyLookup));
    let _ = set_energy_owner_callbacks(Arc::new(GameLogicEnergyOwnerCallbacks));
}

// =============================================================================
// Global Singleton Access
// =============================================================================

fn try_game_logic_mutex() -> Option<&'static Mutex<GameLogic>> {
    // Published Core preferred; Main world-services use the per-world slot.
    // No process-lifetime fallback bag.
    let mutex = if let Some(core) =
        crate::system::engine_stores::published_core_for_game_logic()
    {
        core.game_logic_mutex()
    } else if let Some(services) = crate::system::engine_stores::try_active_services() {
        services.game_logic_mutex()
    } else {
        return None;
    };
    Some(mutex)
}

fn game_logic_mutex() -> &'static Mutex<GameLogic> {
    try_game_logic_mutex().unwrap_or_else(|| {
        panic!(
            "GameLogic mutex requires with_active_stores / with_world_services (no process bag)"
        )
    })
}

/// Get the GameLogic mutex for the active Core runtime (was process OnceLock).
pub fn get_game_logic() -> &'static Mutex<GameLogic> {
    crate::system::object_data_provider::ensure_object_data_provider();
    game_logic_mutex()
}

/// Optional GameLogic mutex when no world/core is published on this thread.
pub fn try_get_game_logic() -> Option<&'static Mutex<GameLogic>> {
    crate::system::object_data_provider::ensure_object_data_provider();
    try_game_logic_mutex()
}

/// Scoped in-update frame (migration aid, shape of the logic-RNG owner and
/// the authority window): while a thread is inside `GameLogic::update`, the
/// authoritative frame is the update's own `self.frame` — resolving it by
/// locking the GAME_LOGIC singleton from WITHIN the update self-deadlocks
/// (script engine, object helpers, and evaluators all read the frame during
/// Phase 1/6b). Published at update entry, cleared on every exit path
/// including unwinding.
fn session_flags() -> std::sync::Arc<crate::system::engine_stores::WorldServices> {
    crate::system::engine_stores::active_services()
}

pub(crate) struct InUpdateFrameGuard {
    services: std::sync::Arc<crate::system::engine_stores::WorldServices>,
    previous: u32,
}

impl Drop for InUpdateFrameGuard {
    fn drop(&mut self) {
        let flags = self.services.session_flags();
        flags
            .in_update_frame_plus_one
            .store(self.previous, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(crate) fn enter_update_frame(frame: UnsignedInt) -> InUpdateFrameGuard {
    enter_update_frame_for(session_flags(), frame)
}

/// Publish the driving world's frame while its GameLogic is already borrowed.
fn enter_update_frame_for(
    services: std::sync::Arc<crate::system::engine_stores::WorldServices>,
    frame: UnsignedInt,
) -> InUpdateFrameGuard {
    let previous = services.session_flags().in_update_frame_plus_one.swap(
        frame.saturating_add(1),
        std::sync::atomic::Ordering::Relaxed,
    );
    InUpdateFrameGuard { services, previous }
}

/// Try to fetch the current simulation frame from the global GameLogic instance.
///
/// Inside an active `GameLogic::update` on the bound world, returns that update's
/// frame WITHOUT locking the singleton (the lock is held by the update
/// itself; locking again would self-deadlock).
pub fn try_current_frame() -> Result<UnsignedInt, String> {
    if let Some(services) = crate::system::engine_stores::try_active_services() {
        let plus = services
            .session_flags()
            .in_update_frame_plus_one
            .load(std::sync::atomic::Ordering::Relaxed);
        if plus != 0 {
            return Ok(plus - 1);
        }
    }
    let mutex = try_game_logic_mutex().ok_or_else(|| {
        "GameLogic mutex requires with_active_stores / with_world_services (no process bag)".to_string()
    })?;
    mutex
        .lock()
        .map(|logic| logic.get_frame())
        .map_err(|_| "GameLogic mutex poisoned".to_string())
}

/// Convenience helper that returns the current frame, defaulting to 0 if unavailable.
pub fn current_frame() -> UnsignedInt {
    try_current_frame().unwrap_or(0)
}

/// Initialize the GameLogic singleton
pub fn init_game_logic() -> Result<(), String> {
    let mut guard = game_logic_mutex()
        .lock()
        .map_err(|_| "GameLogic mutex poisoned".to_string())?;
    guard.init();
    Ok(())
}

/// Reset GameLogic state
pub fn reset_game_logic() -> Result<(), String> {
    let mut guard = game_logic_mutex()
        .lock()
        .map_err(|_| "GameLogic mutex poisoned".to_string())?;
    guard.reset();
    Ok(())
}

/// Step the GameLogic singleton
/// Update the singleton while borrowing the receiving load-screen callback for
/// this synchronous frame. No hook is stored in process-global state.
pub fn update_game_logic_with_load_screen_hooks(
    hooks: &mut dyn crate::helpers::LoadScreenHooks,
    observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
) -> Result<(), String> {
    let mut guard = game_logic_mutex()
        .lock()
        .map_err(|_| "GameLogic mutex poisoned".to_string())?;
    let frame = guard.get_frame();
    guard
        .update_with_load_screen_hooks(frame, hooks, observe_camera)
        .map_err(|error| format!("GameLogic update failed: {error}"))?;
    if guard.last_update_was_empty_noop() {
        debug!(
            "GameLogic crate tick was empty-world no-op (count={}); not a C++ GameLogic.cpp frame",
            guard.empty_world_tick_count()
        );
    }
    Ok(())
}

pub fn update_game_logic(
    observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
) -> Result<(), String> {
    let mut guard = game_logic_mutex()
        .lock()
        .map_err(|_| "GameLogic mutex poisoned".to_string())?;
    let frame = guard.get_frame();
    guard
        .update(frame, observe_camera)
        .map_err(|e| format!("GameLogic update failed: {}", e))?;
    if guard.last_update_was_empty_noop() {
        debug!(
            "GameLogic crate tick was empty-world no-op (count={}); not a C++ GameLogic.cpp frame",
            guard.empty_world_tick_count()
        );
    }
    Ok(())
}

/// Convenience helper for callers that need a mutable guard
pub fn lock_game_logic() -> Result<MutexGuard<'static, GameLogic>, String> {
    game_logic_mutex()
        .lock()
        .map_err(|_| "GameLogic mutex poisoned".to_string())
}
