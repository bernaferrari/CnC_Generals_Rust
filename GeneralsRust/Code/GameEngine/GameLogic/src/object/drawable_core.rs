//! Drawable construction, module registration, and core tint/module state.
//!
//! The implementation remains on the canonical `Drawable` type so callers
//! retain the original API while the behavior is organized by responsibility.

use super::*;

impl Drawable {

    pub(crate) fn get_drawable_id(&self) -> DrawableID {
        self.drawable_id
    }

    pub(crate) fn get_object_id(&self) -> ObjectID {
        self.object_id
    }

    /// Iterate every registered DRAW module, matching C++ `getDrawModules()` walks.
    pub(crate) fn for_each_draw_module_mut<F>(&self, mut func: F)
    where
        F: FnMut(&mut dyn DrawModule),
    {
        for entry in self.draw_entries() {
            entry.with_module(|module| with_draw_module_mut(module, &mut func));
        }
    }

    /// Set tint status bit(s) on this drawable.
    pub(crate) fn set_tint_status(&mut self, status_bits: TintStatus) {
        self.tint.status.set(status_bits);
    }

    /// C++ `Drawable::setColorTintEnvelope` — copy the full envelope curve.
    pub(crate) fn copy_color_tint_envelope_from(&mut self, other: &Drawable) {
        self.tint.color_tint_envelope = other.tint.color_tint_envelope.clone();
        self.material.color_tint = other.material.color_tint;
        self.tint.status = other.tint.status;
    }

    /// C++ overlord aircraft copies only when `getColorTintEnvelope()` is non-null.
    pub(crate) fn copy_color_tint_envelope_if_present(&mut self, other: &Drawable) {
        if other.tint.color_tint_envelope.is_some() {
            self.copy_color_tint_envelope_from(other);
        }
    }

    /// C++ `Drawable::getShouldAnimate(considerPower)`.
    pub(crate) fn get_should_animate(&self, consider_power: bool) -> bool {
        // CPP Drawable.cpp:604 uses the bound Object pointer, never an ID lookup.
        let Some(object) = self.get_object() else {
            return true;
        };
        let Ok(obj) = object.read() else {
            return true;
        };
        object_should_animate(&obj, consider_power)
    }

    pub(crate) fn get_instance_scale(&self) -> Real {
        self.pose.instance_scale
    }

    pub(crate) fn set_indicator_color(&mut self, color: Color) {
        self.tint.indicator_color = color;
        let packed = ((color.r as i32) << 16) | ((color.g as i32) << 8) | (color.b as i32);
        let facts = self.model_draw_context();
        self.for_each_draw_module_mut(|draw| {
            if let Some(interface) = draw.get_object_draw_interface_mut() {
                interface.replace_indicator_color_with_context(packed, &facts);
            }
        });
    }

    /// Clear tint status bit(s) on this drawable.
    pub(crate) fn clear_tint_status(&mut self, status_bits: TintStatus) {
        self.tint.status.clear(status_bits);
    }

    /// Test tint status bit(s).
    pub(crate) fn test_tint_status(&self, status_bits: TintStatus) -> bool {
        self.tint.status.is_set(status_bits)
    }

    // Borrow entries for synchronous visits. Only snapshot handles when the
    // caller needs them to outlive the drawable borrow, e.g. binding callbacks.
    pub(super) fn entries_with_interface(
        &self,
        interface: ModuleInterfaceType,
    ) -> impl Iterator<Item = &Arc<DrawModuleEntry>> {
        self.modules
            .iter()
            .filter(move |entry| entry.mask().0 & interface.0 != 0)
    }

    pub(super) fn draw_entries(&self) -> impl Iterator<Item = &Arc<DrawModuleEntry>> {
        self.entries_with_interface(ModuleInterfaceType::DRAW)
    }

    pub(super) fn first_draw_entry(&self) -> Option<&Arc<DrawModuleEntry>> {
        self.draw_entries().next()
    }

    /// Retrieve all registered drawable modules.
    pub(crate) fn modules(&self) -> Vec<DrawableModuleHandle> {
        self.modules
            .iter()
            .cloned()
            .map(DrawableModuleHandle::new)
            .collect()
    }
}
