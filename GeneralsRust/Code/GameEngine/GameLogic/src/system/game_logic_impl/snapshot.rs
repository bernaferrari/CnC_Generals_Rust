#[cfg(test)]
struct TeamFactorySnapshotBridge {
    factory: crate::team::TeamFactoryHandle,
    players: Arc<RwLock<crate::player::PlayerList>>,
    common: Arc<game_engine::common::common_services::CommonServices>,
}

#[cfg(test)]
impl TeamFactorySnapshotBridge {
    fn new(
        factory: crate::team::TeamFactoryHandle,
        players: Arc<RwLock<crate::player::PlayerList>>,
        common: Arc<game_engine::common::common_services::CommonServices>,
    ) -> Self {
        Self {
            factory,
            players,
            common,
        }
    }
}

#[cfg(test)]
impl XferSnapshotTrait for TeamFactorySnapshotBridge {
    fn crc(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        xfer_team_factory_crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        let mut factory = self.factory.lock().map_err(|_| XferStatus::InvalidData)?;
        let mut owner_host = crate::team::TeamXferPlayerListHost::new(
            Arc::clone(&self.players),
            Arc::clone(&self.common),
        );
        xfer_team_factory_runtime_state(&mut factory, xfer, &mut owner_host)
    }

    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        let mut factory = self.factory.lock().map_err(|_| XferStatus::InvalidData)?;
        factory.restore_unique_ids_after_load();
        Ok(())
    }
}

#[cfg(test)]
struct TerrainLogicSnapshotBridge {
    logic: &'static Mutex<GameLogic>,
    terrain: Arc<RwLock<crate::terrain::TerrainLogic>>,
}

#[cfg(test)]
impl XferSnapshotTrait for TerrainLogicSnapshotBridge {
    fn crc(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        self.xfer(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        xfer_terrain_logic_runtime_state(self.logic, &self.terrain, xfer)
    }

    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        let logic = self.logic.try_lock().map_err(|_| XferStatus::InvalidData)?;
        let pathfinder = logic.pathfinding_owner.as_ref()
            .and_then(|owner| owner.ai().read().ok()?.pathfinder());
        let mut pathfinder = pathfinder.as_ref()
            .map(|pathfinder| pathfinder.try_write().map_err(|_| XferStatus::InvalidData))
            .transpose()?;
        let removed = self.terrain.write().map_err(|_| XferStatus::InvalidData)?
            .remove_orphaned_bridges(|id| logic.objects.contains_key(&id));
        if let Some(pathfinder) = pathfinder.as_deref_mut() {
            for layer in removed {
                pathfinder.change_bridge_state(layer, false);
            }
        }
        Ok(())
    }
}

/// Per-operation Core snapshot adapter with a serializer-owned campaign DTO.
pub struct CampaignGameLogicSnapshot<'a> {
    pub logic: &'a mut GameLogic,
    pub campaign: &'a mut game_engine::System::CampaignManagerXferState,
}
impl XferSnapshotTrait for CampaignGameLogicSnapshot<'_> {
    fn crc(&mut self, _xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        Ok(())
    }
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        self.logic
            .xfer_native_snapshot_with_campaign(xfer, self.campaign)
    }
    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        self.logic.load_post_process()
    }
}
