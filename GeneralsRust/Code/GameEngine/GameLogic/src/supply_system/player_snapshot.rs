// ============================================================================
// PLAYER SUPPLY MANAGEMENT
// ============================================================================

/// Player's supply management system
#[derive(Debug)]
pub struct PlayerSupplyManager {
    /// Player's money account
    money: Arc<RwLock<Money>>,
    /// Resource gathering manager
    resource_manager: Arc<RwLock<ResourceGatheringManager>>,
    /// Supply box value (can be modified by upgrades)
    supply_box_value: u32,
    /// Player's faction
    faction: Faction,
    /// Supply piles accessible to this player
    supply_piles: Vec<SupplyPile>,
    /// USA: Supply drop zones
    supply_drop_zones: Vec<SupplyDropZone>,
    /// China: Hacker income sources
    hacker_incomes: Vec<HackerIncome>,
    /// GLA: Black market income
    black_market: Option<BlackMarketIncome>,
}

impl PlayerSupplyManager {
    pub fn new(player_index: PlayerIndex, starting_money: u32) -> Self {
        Self::new_with_faction(player_index, starting_money, Faction::USA)
    }

    pub fn new_with_faction(
        player_index: PlayerIndex,
        starting_money: u32,
        faction: Faction,
    ) -> Self {
        Self {
            money: Arc::new(RwLock::new(Money::new(player_index, starting_money))),
            resource_manager: Arc::new(RwLock::new(ResourceGatheringManager::new())),
            supply_box_value: BASE_VALUE_PER_SUPPLY_BOX as u32,
            faction,
            supply_piles: Vec::new(),
            supply_drop_zones: Vec::new(),
            hacker_incomes: Vec::new(),
            black_market: None,
        }
    }

    pub fn get_money(&self) -> Arc<RwLock<Money>> {
        Arc::clone(&self.money)
    }

    pub fn get_resource_manager(&self) -> Arc<RwLock<ResourceGatheringManager>> {
        Arc::clone(&self.resource_manager)
    }

    pub fn get_supply_box_value(&self) -> u32 {
        self.supply_box_value
    }

    pub fn set_supply_box_value(&mut self, value: u32) {
        self.supply_box_value = value;
    }

    pub fn get_faction(&self) -> Faction {
        self.faction
    }

    // Supply pile management
    pub fn add_supply_pile(&mut self, pile: SupplyPile) {
        self.supply_piles.push(pile);
    }

    pub fn remove_supply_pile(&mut self, pile_id: ObjectID) {
        self.supply_piles.retain(|p| p.pile_id != pile_id);
    }

    pub fn get_supply_piles(&self) -> &[SupplyPile] {
        &self.supply_piles
    }

    pub fn get_supply_piles_mut(&mut self) -> &mut Vec<SupplyPile> {
        &mut self.supply_piles
    }

    // USA: Supply drop zone management
    pub fn add_supply_drop_zone(&mut self, zone: SupplyDropZone) {
        if self.faction == Faction::USA {
            self.supply_drop_zones.push(zone);
        }
    }

    pub fn request_supply_drop(&mut self, zone_id: ObjectID, current_frame: u32) -> u32 {
        if self.faction != Faction::USA {
            return 0;
        }

        for zone in &mut self.supply_drop_zones {
            if zone.zone_id == zone_id {
                return zone.request_drop(current_frame);
            }
        }
        0
    }

    // China: Hacker income management
    pub fn add_hacker(&mut self, hacker: HackerIncome) {
        if self.faction == Faction::China {
            self.hacker_incomes.push(hacker);
        }
    }

    pub fn remove_hacker(&mut self, hacker_id: ObjectID) {
        self.hacker_incomes.retain(|h| h.hacker_id != hacker_id);
    }

    pub fn update_hacker_income(&mut self, current_frame: u32) -> u32 {
        if self.faction != Faction::China {
            return 0;
        }

        let mut total_income = 0;
        for hacker in &mut self.hacker_incomes {
            total_income += hacker.update(current_frame);
        }
        total_income
    }

    // GLA: Black market management
    pub fn set_black_market(&mut self, market: BlackMarketIncome) {
        if self.faction == Faction::GLA {
            self.black_market = Some(market);
        }
    }

    pub fn update_black_market_income(&mut self, current_frame: u32) -> u32 {
        if self.faction != Faction::GLA {
            return 0;
        }

        if let Some(market) = &mut self.black_market {
            market.update(current_frame)
        } else {
            0
        }
    }

    pub fn upgrade_black_market(&mut self) {
        if let Some(market) = &mut self.black_market {
            market.upgrade();
        }
    }
}

// C++ parity: SupplyTruckAIUpdate saves its state machine, preferred dock,
// carried box count, and force-wanting latch. The force-busy latch is transient
// in the original class and is intentionally not serialized.
impl Snapshotable for SupplyTruckAIUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let xfer_io = |r: std::io::Result<()>| r.map_err(|e| e.to_string());

        let mut version: u8 = 1;
        xfer_io(xfer.xfer_version(&mut version, 1))?;

        if self.state_machine.is_none() {
            self.state_machine = Some(SupplyTruckStateMachine::new(self.object_id));
        }
        self.state_machine
            .as_mut()
            .expect("supply truck state machine initialized")
            .xfer(xfer)
            .map_err(|e| e.to_string())?;
        self.sync_state_from_machine();

        let mut preferred_dock = self.preferred_dock.unwrap_or(INVALID_ID);
        xfer_io(xfer.xfer_object_id(&mut preferred_dock))?;
        if xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load {
            self.preferred_dock = (preferred_dock != INVALID_ID).then_some(preferred_dock);
        }

        xfer_io(xfer.xfer_int(&mut self.number_boxes))?;
        xfer_io(xfer.xfer_bool(&mut self.force_wanting_state))?;

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

fn supply_truck_state_to_id(state: SupplyTruckState) -> u32 {
    match state {
        SupplyTruckState::Idle => ST_IDLE,
        SupplyTruckState::Busy => ST_BUSY,
        SupplyTruckState::Wanting => ST_WANTING,
        SupplyTruckState::Regrouping => ST_REGROUPING,
        SupplyTruckState::Docking => ST_DOCKING,
    }
}

fn supply_truck_state_from_id(state_id: u32) -> SupplyTruckState {
    match state_id {
        ST_BUSY => SupplyTruckState::Busy,
        ST_WANTING => SupplyTruckState::Wanting,
        ST_REGROUPING => SupplyTruckState::Regrouping,
        ST_DOCKING => SupplyTruckState::Docking,
        _ => SupplyTruckState::Idle,
    }
}

// C++ parity: WorkerAIUpdateModuleData and WorkerAIUpdate save/load
impl Snapshotable for WorkerAIUpdateData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let xfer_io = |r: std::io::Result<()>| r.map_err(|e| e.to_string());
        xfer_io(xfer.xfer_int(&mut self.max_boxes))?;
        xfer_io(xfer.xfer_real(&mut self.warehouse_scan_distance))?;
        xfer_io(xfer.xfer_unsigned_int(&mut self.warehouse_delay))?;
        xfer_io(xfer.xfer_unsigned_int(&mut self.center_delay))?;
        xfer_io(xfer.xfer_real(&mut self.repair_health_percent_per_second))?;
        xfer_io(xfer.xfer_real(&mut self.bored_time))?;
        xfer_io(xfer.xfer_real(&mut self.bored_range))?;
        xfer_io(xfer.xfer_unsigned_int(&mut self.upgraded_supply_boost))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl Snapshotable for WorkerAIUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let xfer_io = |r: std::io::Result<()>| r.map_err(|e| e.to_string());
        let loading = xfer.get_xfer_mode() == game_engine::common::system::XferMode::Load;

        // C++ WorkerAIUpdate.cpp:1402-1452, current version one. Rust flattens
        // the two C++ machines; the positions below keep their payload order:
        // dozer tasks/machine, current task/docks/build subtask, supply machine,
        // then the worker-machine continuation.
        let mut version: u8 = 1;
        xfer_io(xfer.xfer_version(&mut version, 1))?;

        let mut num_tasks = WORKER_DOZER_TASK_COUNT as i32;
        xfer_io(xfer.xfer_int(&mut num_tasks))?;
        if num_tasks != WORKER_DOZER_TASK_COUNT as i32 {
            return Err(format!(
                "invalid saved worker dozer task count {num_tasks}"
            ));
        }
        for entry in &mut self.dozer_tasks {
            xfer_io(xfer.xfer_object_id(&mut entry.target_id))?;
            xfer_io(xfer.xfer_unsigned_int(&mut entry.order_frame))?;
        }

        let mut machine_version: u8 = 1;
        xfer_io(xfer.xfer_version(&mut machine_version, 1))?;
        let mut has_active_task = self.dozer_task.is_some();
        xfer_io(xfer.xfer_bool(&mut has_active_task))?;
        if loading && has_active_task && self.dozer_task.is_none() {
            self.dozer_task = Some(WorkerDozerTask {
                task_type: WorkerDozerTaskType::Build,
                target_id: INVALID_ID,
                dock_point: None,
                failed_attempts: 0,
                build_total_frames: 0,
                build_max_health: 0.0,
                is_rebuild: false,
                started_construction: false,
                build_sub_task: DozerBuildSubTask::SelectBuildDockLocation,
            });
        }
        if let Some(active) = self.dozer_task.as_mut() {
            let mut task_type = match active.task_type {
                WorkerDozerTaskType::Build => 0,
                WorkerDozerTaskType::Repair => 1,
                WorkerDozerTaskType::Fortify => 2,
            };
            xfer_io(xfer.xfer_int(&mut task_type))?;
            if loading {
                active.task_type = match task_type {
                    0 => WorkerDozerTaskType::Build,
                    1 => WorkerDozerTaskType::Repair,
                    2 => WorkerDozerTaskType::Fortify,
                    _ => return Err(format!("invalid saved worker dozer task type {task_type}")),
                };
            }
            xfer_io(xfer.xfer_object_id(&mut active.target_id))?;
            let mut has_dock_point = active.dock_point.is_some();
            xfer_io(xfer.xfer_bool(&mut has_dock_point))?;
            if has_dock_point {
                let mut dock_point = active.dock_point.unwrap_or(Coord3D::ZERO);
                xfer_io(xfer.xfer_real(&mut dock_point.x))?;
                xfer_io(xfer.xfer_real(&mut dock_point.y))?;
                xfer_io(xfer.xfer_real(&mut dock_point.z))?;
                if loading {
                    active.dock_point = Some(dock_point);
                }
            } else if loading {
                active.dock_point = None;
            }
            xfer_io(xfer.xfer_unsigned_int(&mut active.failed_attempts))?;
            xfer_io(xfer.xfer_unsigned_int(&mut active.build_total_frames))?;
            xfer_io(xfer.xfer_real(&mut active.build_max_health))?;
            xfer_io(xfer.xfer_bool(&mut active.is_rebuild))?;
            xfer_io(xfer.xfer_bool(&mut active.started_construction))?;
        }
        if loading && !has_active_task {
            self.dozer_task = None;
        }

        let mut action_state = self.dozer_action_state as i32;
        xfer_io(xfer.xfer_int(&mut action_state))?;
        if loading {
            self.dozer_action_state = match action_state {
                0 => WorkerDozerActionState::PickActionPos,
                1 => WorkerDozerActionState::MoveToActionPos,
                2 => WorkerDozerActionState::DoAction,
                _ => return Err(format!("invalid saved worker action state {action_state}")),
            };
        }

        let mut current_task = self.current_task.map_or(-1, |task| task as i32);
        xfer_io(xfer.xfer_int(&mut current_task))?;
        if loading {
            self.current_task = match current_task {
                -1 => None,
                0 => Some(WorkerDozerTaskSlot::Build),
                1 => Some(WorkerDozerTaskSlot::Repair),
                2 => Some(WorkerDozerTaskSlot::Fortify),
                _ => return Err(format!("invalid saved worker current task {current_task}")),
            };
        }

        let mut dock_points = WORKER_DOCK_POINT_COUNT as i32;
        xfer_io(xfer.xfer_int(&mut dock_points))?;
        if dock_points != WORKER_DOCK_POINT_COUNT as i32 {
            return Err(format!(
                "invalid saved worker dock point count {dock_points}"
            ));
        }
        for points in &mut self.dozer_dock_points {
            for point in points {
                xfer_io(xfer.xfer_bool(&mut point.valid))?;
                xfer_io(xfer.xfer_real(&mut point.location.x))?;
                xfer_io(xfer.xfer_real(&mut point.location.y))?;
                xfer_io(xfer.xfer_real(&mut point.location.z))?;
            }
        }

        let mut build_sub_task = self
            .dozer_task
            .as_ref()
            .map_or(DozerBuildSubTask::SelectBuildDockLocation, |task| {
                task.build_sub_task
            }) as i32;
        xfer_io(xfer.xfer_int(&mut build_sub_task))?;
        if loading {
            let decoded = match build_sub_task {
                0 => DozerBuildSubTask::SelectBuildDockLocation,
                1 => DozerBuildSubTask::MovingToBuildDockLocation,
                2 => DozerBuildSubTask::DoBuildAtDock,
                _ => return Err(format!("invalid saved worker build subtask {build_sub_task}")),
            };
            if let Some(active) = self.dozer_task.as_mut() {
                active.build_sub_task = decoded;
            }
        }

        if self.state_machine.is_none() {
            self.state_machine = Some(SupplyTruckStateMachine::new(self.object_id));
        }
        self.state_machine
            .as_mut()
            .expect("worker supply state machine initialized")
            .xfer(xfer)
            .map_err(|e| e.to_string())?;
        self.sync_state_from_machine();

        let mut preferred_dock = self.preferred_dock.unwrap_or(INVALID_ID);
        xfer_io(xfer.xfer_object_id(&mut preferred_dock))?;
        if loading {
            self.preferred_dock = (preferred_dock != INVALID_ID).then_some(preferred_dock);
        }
        xfer_io(xfer.xfer_int(&mut self.number_boxes))?;
        xfer_io(xfer.xfer_bool(&mut self.force_wanting_state))?;

        // The worker machine's live choice is derived from the dozer fields
        // above in this port. Keep its versioned continuation explicit so the
        // wire shape has a place for that machine without implicit truncation.
        let mut worker_machine_version: u8 = 1;
        xfer_io(xfer.xfer_version(&mut worker_machine_version, 1))?;

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}
