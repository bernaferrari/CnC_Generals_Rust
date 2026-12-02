//! Frozen ControlBar portrait inputs from the receiving match's template catalog.

use super::{ObjectId, PresentationFrame};
use game_engine::common::{
    fast_hash::{FxHashMap, FxHashSet},
    thing::receiving_module_content::ReceivingModuleContent,
};

impl PresentationFrame {
    pub(super) fn freeze_selected_portraits(
        &self,
        content: &ReceivingModuleContent,
    ) -> FxHashMap<ObjectId, Option<String>> {
        let selected: FxHashSet<_> = self.selected.iter().copied().collect();
        self.objects
            .iter()
            .filter(|object| object.selected || selected.contains(&object.id))
            .filter(|object| {
                !object.destroyed && !object.sold && !object.unselectable && !object.masked
            })
            .filter_map(|object| {
                let actual = content.admitted_template(&object.template_name)?;
                if actual.show_portrait_when_controlled() && !self.is_owned_by_local(object) {
                    return None;
                }

                // ControlBar.cpp:2571-2601 uses the apparent template for
                // enemy disguises and suppresses their private civilian art.
                let template = if self.local_viewer_sees_enemy_disguise(object) {
                    let template =
                        content.admitted_template(object.disguise_as_template.as_deref()?)?;
                    if template.show_portrait_when_controlled() {
                        return None;
                    }
                    template
                } else {
                    actual
                };
                let name = template.selected_portrait_name().map(str::to_owned);
                Some((object.id, name))
            })
            .collect()
    }
}
