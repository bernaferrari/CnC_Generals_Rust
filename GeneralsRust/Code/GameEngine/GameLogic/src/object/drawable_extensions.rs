//! Object and shared-handle adapters for accessing drawable state.
//!
//! These extension traits keep the original cross-subsystem API while
//! centralizing lock/error handling at the drawable boundary.

use super::*;

/// Operations on a shared Drawable handle with short, explicit borrows.
pub(crate) trait DrawableArcExt {
    fn get_id(&self) -> DrawableID;
    fn set_drawable_hidden(&self, hidden: bool);
    fn is_drawable_effectively_hidden(&self) -> bool;
}

impl DrawableArcExt for Arc<RwLock<Drawable>> {
    /// Get the drawable ID associated with this drawable
    fn get_id(&self) -> DrawableID {
        if let Ok(guard) = self.read() {
            guard.drawable_id
        } else {
            INVALID_ID
        }
    }

















    /// Set whether the drawable is hidden
    fn set_drawable_hidden(&self, hidden: bool) {
        if let Ok(mut guard) = self.write() {
            let _ = guard.set_drawable_hidden(hidden);
        }
    }




    /// Check if the drawable is effectively hidden (by explicit hide or stealth)
    /// Matches C++ Drawable.h line 305: isDrawableEffectivelyHidden()
    fn is_drawable_effectively_hidden(&self) -> bool {
        if let Ok(guard) = self.read() {
            guard.is_drawable_effectively_hidden()
        } else {
            false
        }
    }






}

impl Drawable {
}
