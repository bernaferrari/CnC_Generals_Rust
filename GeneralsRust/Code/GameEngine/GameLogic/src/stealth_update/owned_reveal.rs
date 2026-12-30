//! StealthUpdate.cpp:846–912 on the exact installed owner. Construction stages
//! state; explicit admission supplies its birth clock and cosmetic stream.
use super::*;

impl StealthUpdateModule {
    pub(crate) fn new_staged(
        key: NameKeyType,
        data: ModuleDataHandle,
        id: ObjectID,
    ) -> Result<Self, String> {
        let controller = {
            let definition = data
                .read()
                .into_downcast::<StealthUpdateModuleData>()
                .ok_or("StealthUpdate requires its authored module data")?;
            StealthController::staged(data.clone(), id, &definition)
        };
        Ok(Self {
            module_name_key: key,
            controller: Arc::new(Mutex::new(controller)),
            data,
            object_id: id,
            next_call_frame_and_phase: 0,
        })
    }

    pub(crate) fn bind_construction_owner(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        unpublished: bool,
    ) -> Result<StealthUpdateHandle, String> {
        self.activate(Some(owner), unpublished)?;
        Ok(Arc::clone(&self.controller))
    }

    pub(super) fn activate(
        &mut self,
        owner: Option<&Arc<RwLock<Object>>>,
        unpublished: bool,
    ) -> Result<(), String> {
        let mut controller = self
            .controller
            .lock()
            .map_err(|_| "new stealth controller poisoned")?;
        controller.owner = owner.map(Arc::downgrade);
        if unpublished || controller.native_ready {
            return Ok(());
        }
        let (delay, granted) = {
            let definition = controller
                .definition()
                .ok_or("invalid StealthUpdate definition")?;
            (
                definition.tuning.stealth_delay_frames,
                definition.tuning.granted_by_special_power,
            )
        };
        let frame = TheGameLogic::get_frame();
        // Legacy direct construction saturates. Native frame counters wrap.
        let after = |frames| {
            if owner.is_some() {
                frame.wrapping_add(frames)
            } else {
                frame.saturating_add(frames)
            }
        };
        controller.runtime.allowed_frame = after(delay);
        controller.runtime.pulse_phase =
            crate::system::engine_stores::active_services().client_random_value_real(0.0, PI);
        controller.native_ready = true;
        self.next_call_frame_and_phase = if granted {
            crate::modules::UpdateSleepTime::Forever.to_u32()
        } else {
            after(1)
        };
        Ok(())
    }
}
