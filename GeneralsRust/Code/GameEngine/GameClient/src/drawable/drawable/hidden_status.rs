//! C++ `Drawable::updateHiddenStatus` / `setDrawableHidden`.

use super::*;

impl BasicDrawable {
    /// C++ `Drawable::updateHiddenStatus` (`Drawable.cpp:4629-4641`).
    ///
    /// Hidden = `m_hidden || m_hiddenByStealth`. When hidden, deselect this
    /// drawable (C++ `TheInGameUI->deselectDrawable`) and hide every draw
    /// module so the mesh and its shadow drop out of the scene.
    pub fn update_hidden_status(&mut self) {
        let hidden = generals_presentation::draw::drawable_is_hidden(
            self.visibility.hidden,
            self.visibility.hidden_by_stealth,
        );
        if hidden && self.visibility.selected {
            self.visibility.selected = false;
        }
        for module in &mut self.model.draw_modules {
            module.set_hidden(hidden);
        }
    }
}
