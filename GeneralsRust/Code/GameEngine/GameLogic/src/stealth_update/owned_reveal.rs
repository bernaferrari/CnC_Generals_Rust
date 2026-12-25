//! StealthUpdate.cpp:846–912 on the exact installed owner. Construction stages
//! state; explicit admission supplies its birth clock and cosmetic stream.
use super::*;

impl StealthUpdateModule {
    pub(crate) fn new_staged(
        key: NameKeyType,
        data: ModuleDataHandle,
        id: ObjectID,
    ) -> Self {
        Self {
            module_name_key: key,
            controller: Arc::new(Mutex::new(StealthController::new_at(
                data.clone(),
                id,
                0,
                0.0,
                false,
            ))),
            data: ModuleDataView::new(data, |data| {
                data.as_any().downcast_ref::<StealthUpdateModuleData>().expect("incorrect StealthUpdate module data")
            }),
            object_id: id,
            next_call_frame_and_phase: 0,
        }
    }
    pub(crate) fn bind_construction_owner(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        unpublished: bool,
    ) -> StealthUpdateHandle {
        let mut controller = self
            .controller
            .lock()
            .expect("new stealth controller poisoned");
        controller.owner = Some(Arc::downgrade(owner));
        if !unpublished && !controller.native_ready {
            let frame = TheGameLogic::get_frame();
            controller.initialize_at(frame, crate::system::engine_stores::active_services().client_random_value_real(0.0, PI));
            self.next_call_frame_and_phase = if self.data.read().tuning.granted_by_special_power {
                crate::modules::UpdateSleepTime::Forever.to_u32()
            } else {
                frame.wrapping_add(1)
            };
        }
        Arc::clone(&self.controller)
    }
}
impl StealthController {
    fn initialize_at(&mut self, frame: u32, pulse: f32) {
        self.runtime.allowed_frame = frame.wrapping_add(self.data.read().tuning.stealth_delay_frames);
        self.runtime.pulse_phase = pulse;
        self.native_ready = true;
    }
}
