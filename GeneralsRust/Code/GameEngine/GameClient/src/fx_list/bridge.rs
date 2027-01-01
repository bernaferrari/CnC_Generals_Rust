use super::*;

pub(super) struct FXListManagerBridge {
    world: Option<std::sync::Weak<WorldServices>>,
    shroud_visibility: generals_sim::shroud::ShroudVisibility,
    #[cfg(test)]
    fixture_catalog: Option<Arc<RwLock<FXListStore>>>,
}

impl FXListManagerBridge {
    fn new(
        world: Option<&Arc<WorldServices>>,
        shroud_visibility: generals_sim::shroud::ShroudVisibility,
    ) -> Self {
        Self {
            world: world.map(Arc::downgrade),
            shroud_visibility,
            #[cfg(test)]
            fixture_catalog: None,
        }
    }

    #[cfg(test)]
    pub(super) fn new_fixture(
        world: Option<&Arc<WorldServices>>,
        shroud_visibility: generals_sim::shroud::ShroudVisibility,
        catalog: Arc<RwLock<FXListStore>>,
    ) -> Self {
        let mut bridge = Self::new(world, shroud_visibility);
        bridge.fixture_catalog = Some(catalog);
        bridge
    }

    fn world(&self) -> Option<Arc<WorldServices>> {
        self.world.as_ref()?.upgrade()
    }

    fn find_list(&self, world: Option<&WorldServices>, name: &str) -> Option<Arc<FXList>> {
        #[cfg(test)]
        if let Some(catalog) = &self.fixture_catalog {
            return catalog
                .read()
                .unwrap_or_else(|poison| poison.into_inner())
                .find_fx_list(name);
        }
        world.and_then(|world| find_world_fx_list(world, name))
    }

    fn find_keyed_list(&self, world: Option<&WorldServices>, key: NameKeyType) -> Option<Arc<FXList>> {
        let name = match world {
            Some(world) => NameKeyGenerator::key_to_name_on(world.common(), key),
            #[cfg(test)]
            None if self.world.is_none() => NameKeyGenerator::key_to_name(key),
            None => None,
        }?;
        self.find_list(world, &name)
    }

    pub(super) fn install(self, world: &Arc<WorldServices>) {
        let manager = Arc::new(self);
        gamelogic::helpers::register_fx_list_manager_on(world, manager.clone());
        if let Ok(mut slot) = world.common().system.fx_list_obj_runtime.write() {
            *slot = Some(manager);
        }
    }
}

pub(super) fn find_world_fx_list(world: &WorldServices, name: &str) -> Option<Arc<FXList>> {
    if name.eq_ignore_ascii_case("None") {
        return None;
    }
    // Copy the current authored list before compiling or invoking callbacks.
    // Map INI replacement is visible on the next invocation.
    let definition = world.common().ini.fx_list.read().find_fx_list(name).cloned()?;
    Some(Arc::new(FXList::from_definition(&definition)))
}

impl std::fmt::Debug for FXListManagerBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FXListManagerBridge(..)")
    }
}

impl FXListManagerInterface for FXListManagerBridge {
    fn do_fx_pos(&self, fx_list: FXListId, position: &Coord3D, matrix: Option<&glam::Mat4>) {
        self.do_fx_pos_ex(fx_list, position, matrix, 0.0, None, 0.0);
    }

    fn do_fx_pos_ex(
        &self,
        fx_list: FXListId,
        position: &Coord3D,
        matrix: Option<&glam::Mat4>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        let world = self.world();
        let Some(fx) = self.find_keyed_list(world.as_deref(), fx_list) else {
            return;
        };
        fx.do_fx_pos_with_visibility_in_world(
            Some(position),
            matrix,
            primary_speed,
            secondary,
            override_radius,
            &self.shroud_visibility,
            world.as_ref(),
        );
    }

    fn do_fx_obj(&self, fx_list: FXListId, object_id: generals_game_domain::primitives::ThingId) {
        self.do_fx_obj_with_source(fx_list, object_id, None);
    }

    fn do_fx_for_object(&self, fx_list: FXListId, object: &Object) {
        let world = self.world();
        if let Some(fx) = self.find_keyed_list(world.as_deref(), fx_list) {
            // C++ FXList::doFXObj receives the already borrowed Object pointer.
            fx.do_fx_obj_in_world(Some(object), None, world.as_ref());
        }
    }

    fn do_fx_for_host_objects(
        &self,
        fx_list: FXListId,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        if primary.is_shrouded {
            return;
        }
        let world = self.world();
        if let Some(fx) = self.find_keyed_list(world.as_deref(), fx_list) {
            fx.do_fx_obj_host_in_world(primary, secondary, world.as_ref());
        }
    }

    fn do_fx_obj_with_source(
        &self,
        fx_list: FXListId,
        object_id: generals_game_domain::primitives::ThingId,
        source_id: Option<generals_game_domain::primitives::ThingId>,
    ) {
        let world = self.world();
        if let Some(fx) = self.find_keyed_list(world.as_deref(), fx_list) {
            do_resolved_fx_obj_in_world(
                &fx,
                Some(object_id),
                source_id,
                Some(&self.shroud_visibility),
                world.as_ref(),
            );
        }
    }
}

impl game_engine::common::ini::FxListObjRuntime for FXListManagerBridge {
    fn do_fx_obj(&self, name: &str, primary_id: Option<u32>, secondary_id: Option<u32>) -> bool {
        let world = self.world();
        let Some(fx) = self.find_list(world.as_deref(), name) else {
            return false;
        };
        do_resolved_fx_obj_in_world(&fx, primary_id, secondary_id, None, world.as_ref())
    }
}

/// Register both standalone FX entrypoints on the receiving world.
pub fn register_fx_list_manager_bridge_for_world(world: &Arc<WorldServices>) {
    FXListManagerBridge::new(Some(world), world.shroud_visibility()).install(world);
}

pub fn register_fx_list_manager_bridge() {
    if let Some(world) = gamelogic::system::engine_stores::try_active_services() {
        register_fx_list_manager_bridge_for_world(&world);
    }
}

fn object_fx_port(
    world: Option<&Arc<WorldServices>>,
) -> Option<gamelogic::helpers::ClientObjectFxPort> {
    world.map(|world| {
        gamelogic::helpers::ClientVisualHandle::new(Arc::clone(world)).object_fx_port()
    })
}

fn resolve_object_for_fx(
    id: u32,
    object_port: Option<&gamelogic::helpers::ClientObjectFxPort>,
) -> Option<Arc<RwLock<Object>>> {
    if let Some(port) = object_port {
        return port.find_object_by_id(id);
    }
    // Ownerless compatibility harnesses retain the legacy published-world
    // fallback. The production FX manager bridge always carries its receiving
    // world and therefore never reaches this ambient lookup.
    gamelogic::helpers::TheGameLogic::find_object_by_id(id)
}

fn resolve_host_fx_object(
    id: u32,
    object_port: Option<&dyn generals_presentation::client_ports::ClientObjectFxPosePort>,
) -> Option<generals_presentation::fx::HostFxObjectPose> {
    if let Some(port) = object_port {
        return port.host_fx_object_pose(id);
    }
    // Ownerless compatibility harnesses retain the legacy active-world pose
    // lookup. Bound production dispatch passes the receiving world's port.
    gamelogic::helpers::host_fx_object_pose(id)
}

fn host_fx_obj_is_visible(
    object_id: u32,
    shroud_visibility: Option<&generals_sim::shroud::ShroudVisibility>,
    local_player_index: i32,
) -> bool {
    use generals_sim::object::ObjectShroudStatus;
    let Some(shroud_visibility) = shroud_visibility else {
        return true;
    };
    let player = local_player_index;
    if player < 0 {
        return false;
    }
    match shroud_visibility.host_object_status(player as u32, object_id) {
        Ok(Some(status)) => (status as u8) <= (ObjectShroudStatus::PartialClear as u8),
        Ok(None) | Err(_) => true,
    }
}

pub(super) fn do_resolved_fx_obj_in_world(
    fx: &FXList,
    primary_id: Option<u32>,
    secondary_id: Option<u32>,
    shroud_visibility: Option<&generals_sim::shroud::ShroudVisibility>,
    world: Option<&Arc<WorldServices>>,
) -> bool {
    let object_port = object_fx_port(world);
    // Preserve the legacy resolution order exactly: primary live object first,
    // secondary live object second, before either the object-form or host-pose
    // branch is chosen. When a receiving world is present both lookups are
    // pinned to that world; only ownerless harnesses use the documented
    // compatibility fallback inside resolve_object_for_fx.
    let leftover_primary =
        primary_id.and_then(|id| resolve_object_for_fx(id, object_port.as_ref()));
    let leftover_secondary =
        secondary_id.and_then(|id| resolve_object_for_fx(id, object_port.as_ref()));
    if let Some(object) = leftover_primary {
        if let Ok(guard) = object.read() {
            let source_guard = leftover_secondary
                .as_ref()
                .and_then(|source| source.read().ok());
            fx.do_fx_obj_in_world(Some(&*guard), source_guard.as_deref(), world);
        }
        return true;
    }
    if primary_id.is_none() {
        fx.do_fx_obj_in_world(None, None, world);
        return true;
    }
    let Some(primary) = primary_id.and_then(|id| {
        resolve_host_fx_object(
            id,
            object_port
                .as_ref()
                .map(|p| p as &dyn generals_presentation::client_ports::ClientObjectFxPosePort),
        )
    }) else {
        return false;
    };
    if !host_fx_obj_is_visible(
        primary.id,
        shroud_visibility,
        fx_local_player_index_in_world(world),
    ) {
        return true;
    }
    let secondary = leftover_secondary
        .as_ref()
        .and_then(|source| source.read().ok())
        .map(|guard| leftover_object_fx_pose(&guard, fx_local_player_index_in_world(world)))
        .or_else(|| {
            secondary_id.and_then(|id| {
                resolve_host_fx_object(
                    id,
                    object_port.as_ref().map(|p| {
                        p as &dyn generals_presentation::client_ports::ClientObjectFxPosePort
                    }),
                )
            })
        });
    fx.do_fx_obj_host_in_world(&primary, secondary.as_ref(), world);
    true
}

fn leftover_object_fx_pose(
    object: &Object,
    local_player_index: i32,
) -> generals_presentation::fx::HostFxObjectPose {
    use generals_sim::object::ObjectShroudStatus;
    let player = local_player_index;
    let is_shrouded = player >= 0
        && (object.get_shrouded_status(player) as u8) >= (ObjectShroudStatus::Fogged as u8);
    generals_presentation::fx::HostFxObjectPose {
        id: object.get_id(),
        position: *object.get_position(),
        transform: object.get_transform_matrix(),
        player_index: controlling_player_index(object),
        bounding_circle_radius: object.get_geometry_info().get_bounding_circle_radius(),
        is_shrouded,
    }
}

pub(super) fn fx_local_player_index() -> i32 {
    gamelogic::player::player_list()
        .read()
        .ok()
        .map(|list| list.get_local_player_index())
        .unwrap_or(-1)
}

/// Local viewer for a world-bound FX dispatch. A bound world is authoritative
/// even when its roster is empty or locked; only ownerless compatibility
/// callers use the process-active roster above.
pub(super) fn fx_local_player_index_in_world(world: Option<&Arc<WorldServices>>) -> i32 {
    world.map_or_else(fx_local_player_index, |world| {
        let port = gamelogic::helpers::ClientVisualHandle::new(Arc::clone(world)).object_fx_port();
        generals_presentation::client_ports::ClientObjectFxPosePort::local_player_index(&port)
    })
}

/// C++ `FXList::doFXPos` (FXList.cpp:784) plays only when
/// `ThePartitionManager->getShroudStatusForPlayer(localPlayer, primary) == CELLSHROUD_CLEAR`.
/// `PartitionManager.cpp:3017-3023` returns `CELLSHROUD_SHROUDED` for
/// `playerIndex < 0` or a missing cell (including an uninitialized grid).
pub(super) fn fx_pos_cell_is_clear_with_visibility(
    primary: Option<&Coord3D>,
    local_player_index: i32,
    shroud_visibility: &generals_sim::shroud::ShroudVisibility,
) -> bool {
    let Some(primary) = primary else {
        return false;
    };
    if local_player_index < 0 {
        return false;
    }
    matches!(
        shroud_visibility.cell_state(local_player_index as u32, primary),
        Ok(generals_sim::shroud::ShroudState::Visible)
    )
}

/// C++ `FXList::doFXObj` (FXList.cpp:794-797) skips when
/// `primary && getShroudedStatus(localPlayer) > OBJECTSHROUD_PARTIAL_CLEAR`.
/// Invalid local index (`< 0`) is fail-closed like PartitionManager's
/// `playerIndex < 0` → `CELLSHROUD_SHROUDED` (hq-nyjgg).
pub(super) fn fx_obj_is_visible(primary: Option<&Object>, local_player_index: i32) -> bool {
    let Some(primary) = primary else {
        return true;
    };
    use generals_sim::object::ObjectShroudStatus;
    let player = local_player_index;
    if player < 0 {
        return false;
    }
    let status = primary.get_shrouded_status(player);
    (status as u8) <= (ObjectShroudStatus::PartialClear as u8)
}

pub(super) fn controlling_player_index(primary: &Object) -> i32 {
    primary
        .get_controlling_player()
        .and_then(|player| player.read().ok().map(|guard| guard.get_player_index()))
        .unwrap_or(-1)
}

pub(super) fn play_sound_fx_event(
    sound_name: &str,
    position: Option<&Coord3D>,
    player_index: Option<i32>,
    world: Option<&Arc<WorldServices>>,
) {
    use game_engine::common::audio::game_audio::{
        get_audio_manager_in, get_global_audio_manager, initialize_global_audio_manager,
    };
    use game_engine::common::common_services::with_common_services;

    if sound_name.is_empty() {
        return;
    }
    let mut event = owned_sound::sound_fx_event(sound_name, position, player_index);
    let common = world.map(|world| world.common());
    let manager = match common {
        // INI registration during a cold manager's initialization still needs
        // Common. Sound admission and resolver callbacks use the explicit owner.
        Some(common) => get_audio_manager_in(common)
            .unwrap_or_else(|| with_common_services(common, initialize_global_audio_manager)),
        None => get_global_audio_manager().unwrap_or_else(initialize_global_audio_manager),
    };
    let Ok(mut manager) = manager.lock() else {
        return;
    };
    if let Some(info) = manager
        .find_audio_event_info(event.get_event_name())
        .or_else(|| {
            if common.is_none() {
                manager.new_audio_event_info(event.get_event_name().to_string())
            } else {
                None
            }
        })
    {
        event.set_audio_event_info(info.clone());
        event.set_volume(info.volume);
    }
    if let Some(common) = common {
        manager.add_static_fx_audio_in(&event, common);
    } else {
        manager.add_audio_event(&event);
    }
}
