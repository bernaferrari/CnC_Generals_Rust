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
            self.hidden,
            self.hidden_by_stealth,
        );
        if hidden && self.selected {
            self.selected = false;
        }
        for module in &mut self.draw_modules {
            module.set_hidden(hidden);
        }
    }
}
