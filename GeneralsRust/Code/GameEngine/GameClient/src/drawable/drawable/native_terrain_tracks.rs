use gamelogic::object::drawable::{
    bind_native_receiving_track, native_receiving_track_binding, with_native_receiving_track,
};
use generals_presentation::draw::NativeTerrainTrackBinding;

use super::BasicDrawable;

impl BasicDrawable {
    pub(crate) fn receiving_track_bindings(&mut self) -> Vec<NativeTerrainTrackBinding> {
        self.model
            .draw_modules
            .iter_mut()
            .filter_map(|slot| native_receiving_track_binding(slot.logic_module_mut()?))
            .collect()
    }

    pub(crate) fn bind_receiving_track(
        &mut self,
        tag: &str,
        bind: impl FnMut(&str) -> Option<NativeTerrainTrackBinding>,
    ) -> Option<bool> {
        let module = self
            .model
            .draw_modules
            .iter_mut()
            .find(|module| module.snapshot_module_identifier() == Some(tag))?
            .logic_module_mut()?;
        Some(bind_native_receiving_track(module, bind))
    }

    pub(crate) fn visit_receiving_tracks(
        &mut self,
        mut visit: impl FnMut(&NativeTerrainTrackBinding, bool),
    ) {
        for slot in &mut self.model.draw_modules {
            if let Some(module) = slot.logic_module_mut() {
                let _ = with_native_receiving_track(module, |binding, obscured| {
                    visit(binding, obscured);
                });
            }
        }
    }
}
