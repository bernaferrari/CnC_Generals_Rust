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
