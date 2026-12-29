//! Ownership of AppKit resources shared with game and render workers.

use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::{MainThreadMarker, MainThreadOnly, Message, rc::Retained};

/// A retained AppKit object with one teardown operation on the UI thread.
/// Access from worker threads is limited to moving and dropping the owner.
#[derive(Debug)]
pub struct AppKitHandle<T: Message + 'static> {
    object: Option<MainThreadBound<Retained<T>>>,
    detach: fn(&T),
}

impl<T: Message + MainThreadOnly> AppKitHandle<T> {
    pub fn new(object: Retained<T>, detach: fn(&T)) -> Self {
        let main = object.mtm();
        Self {
            object: Some(MainThreadBound::new(object, main)),
            detach,
        }
    }

    /// AppKit handles must never escape to a render or loading thread.
    pub fn get(&self) -> Option<&T> {
        let main = MainThreadMarker::new()?;
        Some(self.object.as_ref()?.get(main))
    }
}

impl<T: Message> Drop for AppKitHandle<T> {
    fn drop(&mut self) {
        let Some(owner) = self.object.take() else {
            return;
        };
        let detach = self.detach;
        // Dropping MainThreadBound directly on a worker would block it while
        // the UI thread may be joining it. Queue both detach and release.
        let release = move || owner.get_on_main(|object| detach(object));
        if MainThreadMarker::new().is_some() {
            release();
        } else {
            DispatchQueue::main().exec_async(release);
        }
    }
}
