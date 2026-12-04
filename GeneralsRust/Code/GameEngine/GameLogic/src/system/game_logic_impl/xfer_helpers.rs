fn xfer_sorted_string_int_map(
    xfer: &mut dyn Xfer,
    map: &mut HashMap<String, Int>,
) -> Result<(), XferStatus> {
    let mut count = if xfer.get_xfer_mode() == XferMode::Load {
        0u32
    } else {
        map.len() as u32
    };
    xfer.xfer_unsigned_int(&mut count)?;

    match xfer.get_xfer_mode() {
        XferMode::Save | XferMode::Crc => {
            let mut entries: Vec<_> = map
                .iter()
                .map(|(key, value)| (key.clone(), *value))
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            for (mut key, mut value) in entries {
                xfer.xfer_string(&mut key)?;
                xfer.xfer_int(&mut value)?;
            }
        }
        XferMode::Load => {
            map.clear();
            for _ in 0..count {
                let mut key = String::new();
                let mut value: Int = 0;
                xfer.xfer_string(&mut key)?;
                xfer.xfer_int(&mut value)?;
                map.insert(key, value);
            }
        }
        XferMode::Invalid => return Err(XferStatus::ModeUnknown),
    }

    Ok(())
}

fn xfer_control_bar_overrides(
    xfer: &mut dyn Xfer,
    map: &mut HashMap<String, Option<String>>,
) -> Result<(), XferStatus> {
    match xfer.get_xfer_mode() {
        XferMode::Save | XferMode::Crc => {
            let mut entries: Vec<_> = map
                .iter()
                .map(|(key, value)| (key.clone(), value.clone().unwrap_or_default()))
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));

            for (mut key, mut value) in entries {
                xfer.xfer_string(&mut key)?;
                xfer.xfer_string(&mut value)?;
            }

            let mut empty = String::new();
            xfer.xfer_string(&mut empty)?;
        }
        XferMode::Load => {
            map.clear();
            loop {
                let mut key = String::new();
                xfer.xfer_string(&mut key)?;
                if key.is_empty() {
                    break;
                }

                let mut value = String::new();
                xfer.xfer_string(&mut value)?;
                let value = if value.is_empty() { None } else { Some(value) };
                map.insert(key, value);
            }
        }
        XferMode::Invalid => return Err(XferStatus::ModeUnknown),
    }

    Ok(())
}

fn control_bar_override_key(command_set_name: &str, slot: i32) -> Option<String> {
    crate::control_bar::control_bar_override_key(command_set_name, slot)
}

/// Bridges GameLogic's `game_engine::Xfer` (System::Xfer) onto Common's
/// `game_engine::system::Xfer` so Object/PolygonTrigger Snapshot impls can run.
struct CommonXferBridge<'a> {
    inner: &'a mut dyn Xfer,
}

fn map_common_xfer_mode(mode: XferMode) -> game_engine::common::system::xfer::XferMode {
    use game_engine::common::system::xfer::XferMode as CommonMode;
    match mode {
        XferMode::Invalid => CommonMode::Invalid,
        XferMode::Save => CommonMode::Save,
        XferMode::Load => CommonMode::Load,
        XferMode::Crc => CommonMode::Crc,
    }
}

fn common_xfer_status(err: XferStatus) -> game_engine::common::system::xfer::XferStatus {
    use game_engine::common::system::xfer::XferStatus as C;
    match err {
        XferStatus::Invalid => C::Invalid,
        XferStatus::Ok => C::Ok,
        XferStatus::Eof => C::Eof,
        XferStatus::FileNotFound => C::FileNotFound,
        XferStatus::FileNotOpen => C::FileNotOpen,
        XferStatus::FileAlreadyOpen => C::FileAlreadyOpen,
        XferStatus::ReadError => C::ReadError,
        XferStatus::WriteError => C::WriteError,
        XferStatus::ModeUnknown => C::ModeUnknown,
        XferStatus::SkipError => C::SkipError,
        XferStatus::BeginEndMismatch => C::BeginEndMismatch,
        XferStatus::OutOfMemory => C::OutOfMemory,
        XferStatus::StringError => C::StringError,
        XferStatus::InvalidVersion => C::InvalidVersion,
        XferStatus::InvalidParameters => C::InvalidParameters,
        XferStatus::ListNotEmpty => C::ListNotEmpty,
        XferStatus::UnknownString => C::UnknownString,
        XferStatus::InvalidData => C::InvalidData,
        _ => C::ErrorUnknown,
    }
}

impl game_engine::common::system::xfer::Xfer for CommonXferBridge<'_> {
    fn get_xfer_mode(&self) -> game_engine::common::system::xfer::XferMode {
        map_common_xfer_mode(self.inner.get_xfer_mode())
    }

    fn get_identifier(&self) -> &str {
        self.inner.get_identifier()
    }

    fn set_options(&mut self, options: u32) {
        self.inner.set_options(options);
    }

    fn clear_options(&mut self, options: u32) {
        self.inner.clear_options(options);
    }

    fn get_options(&self) -> u32 {
        self.inner.get_options()
    }

    fn open(
        &mut self,
        identifier: &str,
    ) -> Result<(), game_engine::common::system::xfer::XferStatus> {
        self.inner
            .open(identifier.to_string())
            .map_err(common_xfer_status)
    }

    fn close(&mut self) -> Result<(), game_engine::common::system::xfer::XferStatus> {
        self.inner.close().map_err(common_xfer_status)
    }

    fn begin_block(
        &mut self,
    ) -> Result<
        game_engine::common::system::xfer::XferBlockSize,
        game_engine::common::system::xfer::XferStatus,
    > {
        self.inner.begin_block().map_err(common_xfer_status)
    }

    fn end_block(&mut self) -> Result<(), game_engine::common::system::xfer::XferStatus> {
        self.inner.end_block().map_err(common_xfer_status)
    }

    fn skip(
        &mut self,
        data_size: i32,
    ) -> Result<(), game_engine::common::system::xfer::XferStatus> {
        self.inner.skip(data_size).map_err(common_xfer_status)
    }

    fn xfer_snapshot(
        &mut self,
        snapshot: &mut dyn game_engine::common::system::snapshot::Snapshotable,
    ) -> Result<(), game_engine::common::system::xfer::XferStatus> {
        use game_engine::common::system::xfer::XferStatus as Status;
        // XferSave.cpp:249-263 / XferLoad.cpp:150-168 visit the same
        // snapshot; XferCRC.cpp:98-111 calls its CRC visitor instead.
        // Load post-processing belongs to the later driving-owner pass.
        match self.inner.get_xfer_mode() {
            XferMode::Save => snapshot.xfer(self).map_err(|_| Status::WriteError),
            XferMode::Load => snapshot.xfer(self).map_err(|_| Status::ReadError),
            XferMode::Crc => snapshot.crc(self).map_err(|_| Status::InvalidData),
            XferMode::Invalid => Err(Status::ModeUnknown),
        }
    }

    fn xfer_ascii_string(&mut self, ascii_string_data: &mut String) -> std::io::Result<()> {
        self.inner
            .xfer_ascii_string(ascii_string_data)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e:?}")))
    }

    fn xfer_unicode_string(&mut self, unicode_string_data: &mut String) -> std::io::Result<()> {
        self.inner
            .xfer_unicode_string(unicode_string_data)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e:?}")))
    }

    fn xfer_implementation(&mut self, data: &mut [u8]) -> std::io::Result<()> {
        self.inner
            .xfer_implementation(data)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e:?}")))
    }

    fn xfer_readonly(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.inner
            .xfer_readonly(data)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e:?}")))
    }
}

struct CoreObjectLoad<'a> {
    id: ObjectID,
    teams: Option<&'a crate::team::TeamFactoryHandle>,
}

fn xfer_object_snapshot(
    obj: &mut Object,
    xfer: &mut dyn Xfer,
    frame: UnsignedInt,
    receiving: Option<CoreObjectLoad<'_>>,
    changed_objects: &mut VecDeque<ObjectID>,
    changed_frame: &mut UnsignedInt,
) -> Result<(), XferStatus> {
    let mode = xfer.get_xfer_mode();
    let mut bridge = CommonXferBridge { inner: xfer };
    let transfer_failure = |error| {
        warn!("Core Object snapshot failed: {error}");
        match mode {
            XferMode::Load => XferStatus::ReadError,
            XferMode::Save => XferStatus::WriteError,
            XferMode::Crc => XferStatus::InvalidData,
            XferMode::Invalid => XferStatus::ModeUnknown,
        }
    };
    let (id, teams) = match receiving {
        Some(load) => (load.id, load.teams),
        None => (
            Object::xfer_identity(obj.get_id(), &mut bridge).map_err(&transfer_failure)?,
            None,
        ),
    };
    obj.xfer_with_trigger_context(&mut bridge, id, frame, teams, &mut |id| {
        // Same immediate queue/stamp semantics as GameLogic's normal adapter.
        if id != INVALID_ID {
            changed_objects.push_back(id);
            *changed_frame = frame;
        }
    })
    .map_err(transfer_failure)
}

fn xfer_polygon_snapshot(poly: &mut crate::polygon_trigger::PolygonTrigger, xfer: &mut dyn Xfer) {
    let mut bridge = CommonXferBridge { inner: xfer };
    crate::common::types::Snapshot::xfer(poly, &mut bridge);
}

fn xfer_game_logic_state_with_campaign(
    logic: &mut GameLogic,
    xfer: &mut dyn Xfer,
    campaign: &mut game_engine::System::CampaignManagerXferState,
) -> Result<(), XferStatus> {
    // C++ GameLogic::xfer currentVersion = 10 (GameLogic.cpp).
    let current_version: XferVersion = 10;
    let mut version = current_version;
    xfer.xfer_version(&mut version, current_version)?;

    xfer.xfer_unsigned_int(&mut logic.frame)?;

    // C++ explicitly does NOT xfer m_nextObjectID here (game-state block owns it).
    logic.xfer_object_toc(xfer)?;

    if xfer.get_xfer_mode() == XferMode::Load {
        logic.prepare_logic_for_object_load()?;
    }

    let mut object_count = logic.all_objects.len() as UnsignedInt;
    xfer.xfer_unsigned_int(&mut object_count)?;
    if matches!(xfer.get_xfer_mode(), XferMode::Save | XferMode::Crc) {
        let object_ids: Vec<ObjectID> = logic.all_objects.clone();
        for obj_id in object_ids {
            // Scoped map borrows — the template read and the snapshot write
            // each re-borrow the entry; no Arc handle is retained across the
            // TOC lookup and xfer calls.
            let tname = {
                let Some(entry) = logic.objects.get(&obj_id) else {
                    continue;
                };
                let obj = entry.read().map_err(|_| XferStatus::InvalidData)?;
                obj.get_template().get_name().to_string()
            };
            let Some(toc) = logic.find_toc_entry_by_name(&tname) else {
                return Err(XferStatus::InvalidData);
            };
            let mut toc_id = toc.id;
            xfer.xfer_unsigned_short(&mut toc_id)?;
            xfer.begin_block()?;
            if let Some(entry) = logic.objects.get(&obj_id) {
                let mut obj = entry.write().map_err(|_| XferStatus::InvalidData)?;
                xfer_object_snapshot(
                    &mut obj,
                    xfer,
                    logic.frame,
                    None,
                    &mut logic.objects_changed_trigger_areas,
                    &mut logic.frame_objects_changed_trigger_areas,
                )?;
            }
            xfer.end_block()?;
        }
    } else {
        xfer_game_logic_objects_load(logic, xfer, object_count)?;
    }

    xfer_campaign_manager_snapshot(xfer, campaign)?;
    xfer_cave_system_snapshot(logic, xfer)?;
    let world = logic.owning_world_services().ok_or(XferStatus::InvalidData)?;

    if version >= 2 {
        xfer.xfer_bool(&mut logic.is_scoring_enabled)?;
    }

    if version >= 3 {
        xfer_polygon_triggers(logic, xfer)?;
    }

    if version >= 5 {
        let mut rank_level_limit = logic.get_rank_level_limit();
        xfer.xfer_int(&mut rank_level_limit)?;
        logic.set_rank_level_limit(rank_level_limit);
    }

    if version >= 6 {
        let systems = &world.common().system;
        systems.build_assistant.lock().xfer_sell_list(xfer)?;
        if xfer.get_xfer_mode() == XferMode::Load {
            systems.build_assistant_ready.store(true, Ordering::SeqCst);
        }
    }

    if version >= 7 {
        xfer_buildable_overrides_sentinel(xfer, &mut logic.buildable_status_overrides)?;
    }

    if version >= 8 {
        xfer.xfer_bool(&mut logic.show_behind_building_markers)?;
        xfer.xfer_bool(&mut logic.draw_icon_ui)?;
        xfer.xfer_bool(&mut logic.show_dynamic_lod)?;
        let lifetime = &world.session_flags().hulk_max_lifetime_override;
        let mut hulk_max_lifetime = lifetime.load(Ordering::Relaxed);
        xfer.xfer_int(&mut hulk_max_lifetime)?;
        if xfer.get_xfer_mode() == XferMode::Load {
            lifetime.store(hulk_max_lifetime, Ordering::Relaxed);
        }
        xfer_control_bar_overrides(
            xfer,
            &mut logic.control_bar_overrides.write().unwrap_or_else(|e| e.into_inner()),
        )?;
    }

    if version >= 9 {
        let restart_rank = &world.session_flags().game_start_rank_points;
        let mut rank_points = restart_rank.load(Ordering::Relaxed);
        xfer.xfer_int(&mut rank_points)?;
        if xfer.get_xfer_mode() == XferMode::Load {
            restart_rank.store(rank_points, Ordering::Relaxed);
        }
    }

    if version >= 10 {
        xfer.xfer_unsigned_short(&mut logic.superweapon_restriction)?;
    } else if xfer.get_xfer_mode() == XferMode::Load {
        logic.superweapon_restriction = 0;
    }

    Ok(())
}

fn xfer_cave_system_snapshot(logic: &mut GameLogic, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
    // C++ xferSnapshot(TheCaveSystem) — CaveSystem::xfer v1. The cave system
    // is physically owned by the driving GameLogic, not resolved from a world.
    let current_version: XferVersion = 1;
    let mut version = current_version;
    xfer.xfer_version(&mut version, current_version)?;
    logic.cave_system.xfer_game_logic(xfer)
}

fn xfer_polygon_triggers(logic: &GameLogic, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
    let terrain = logic
        .pathfinding_owner
        .as_ref()
        .map(|owner| Arc::clone(owner.services().terrain()))
        .unwrap_or_else(get_terrain_logic);
    // Scoped: the write guard MUST drop before pathfinder_new_map_after_
    // polygon_load below — it re-acquires get_terrain_logic().read() and std
    // RwLock read-under-write on the same thread self-deadlocks (C++ had no
    // locks here; GameLogic.cpp:4880 runs pathfinder newMap after restore).
    let is_load = xfer.get_xfer_mode() == XferMode::Load;
    {
        let mut terrain_guard = terrain.write().map_err(|_| XferStatus::InvalidData)?;
        let list = terrain_guard.get_trigger_areas_mut();
        let sanity = list.len() as UnsignedInt;
        let mut trigger_count = sanity;
        xfer.xfer_unsigned_int(&mut trigger_count)?;
        if xfer.get_xfer_mode() == XferMode::Load && sanity != trigger_count {
            return Err(XferStatus::InvalidData);
        }
        let ids: Vec<i32> = if matches!(xfer.get_xfer_mode(), XferMode::Save | XferMode::Crc) {
            list.get_triggers().iter().map(|t| t.get_id()).collect()
        } else {
            Vec::new()
        };
        if matches!(xfer.get_xfer_mode(), XferMode::Save | XferMode::Crc) {
            for id in ids {
                let mut trigger_id = id;
                xfer.xfer_int(&mut trigger_id)?;
                if let Some(poly) = list.get_by_id_mut(id) {
                    xfer_polygon_snapshot(poly, xfer);
                }
            }
        } else {
            for _ in 0..trigger_count {
                let mut trigger_id = 0i32;
                xfer.xfer_int(&mut trigger_id)?;
                if let Some(poly) = list.get_by_id_mut(trigger_id) {
                    xfer_polygon_snapshot(poly, xfer);
                } else {
                    return Err(XferStatus::InvalidData);
                }
            }
        }
    }
    if is_load {
        pathfinder_new_map_after_polygon_load(logic)?;
    }
    Ok(())
}

fn xfer_buildable_overrides_sentinel(
    xfer: &mut dyn Xfer,
    map: &mut HashMap<String, Int>,
) -> Result<(), XferStatus> {
    // C++ v>=7: name + BuildableStatus until empty name (no count prefix).
    match xfer.get_xfer_mode() {
        XferMode::Save | XferMode::Crc => {
            let mut entries: Vec<_> = map.iter().map(|(k, v)| (k.clone(), *v)).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            for (mut name, mut status) in entries {
                xfer.xfer_ascii_string(&mut name)?;
                xfer.xfer_int(&mut status)?;
            }
            let mut empty = String::new();
            xfer.xfer_ascii_string(&mut empty)?;
        }
        XferMode::Load => {
            map.clear();
            loop {
                let mut name = String::new();
                xfer.xfer_ascii_string(&mut name)?;
                if name.is_empty() {
                    break;
                }
                let mut status: Int = 0;
                xfer.xfer_int(&mut status)?;
                map.insert(name, status);
            }
        }
        XferMode::Invalid => return Err(XferStatus::ModeUnknown),
    }
    Ok(())
}

#[cfg(test)]
mod partition_snapshot_owner_tests;

#[cfg(test)]
fn xfer_game_logic_state(logic: &mut GameLogic, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
    // Existing empty standalone byte-layout controls supply an explicit DTO.
    assert!(!logic.campaign_session_requires_recipient);
    xfer_game_logic_state_with_campaign(logic, xfer, &mut Default::default())
}
