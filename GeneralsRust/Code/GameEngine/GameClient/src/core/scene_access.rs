//! Installed scene data stays at one address from admission through teardown.
//! Animation and particle callbacks require exclusive access during a logic
//! tick. While the worker runs, presentation uses the last completed frame.
//! Only the right to run callbacks crosses threads. Neither side ever waits
//! for a scene lock or acquires one per object.
use parking_lot::{ArcMutexGuard, Mutex, MutexGuard, RawMutex};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

impl<T: std::fmt::Debug> std::fmt::Debug for SceneOwner<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.host.as_deref().fmt(f)
    }
}

pub struct SceneOwner<T> {
    installed: Arc<Mutex<T>>,
    host: Option<ArcMutexGuard<RawMutex, T>>,
}

pub struct TickAccess<T>(Arc<Mutex<T>>);

impl<T> SceneOwner<T> {
    pub fn new(value: T) -> Self {
        let installed = Arc::new(Mutex::new(value));
        Self {
            host: Some(installed.lock_arc()),
            installed,
        }
    }

    pub fn begin_tick(&mut self) -> TickAccess<T> {
        let guard = self.host.take().expect("scene already scheduled");
        TickAccess(ArcMutexGuard::into_arc(guard))
    }

    pub fn finish_tick(&mut self, access: TickAccess<T>) {
        assert!(self.host.is_none(), "scene already installed");
        assert!(
            Arc::ptr_eq(&self.installed, &access.0),
            "published a different scene"
        );
        self.host = Some(access.0.try_lock_arc().expect("published a running tick"));
    }

    pub fn available(&self) -> bool {
        self.host.is_some()
    }

    /// A failed worker can drop its callback token instead of returning it.
    /// Only the installed owner may remain when reclaiming access for teardown.
    pub(crate) fn reclaim_abandoned_tick(&mut self) {
        if self.host.is_none() && Arc::get_mut(&mut self.installed).is_some() {
            self.host = Some(self.installed.lock_arc());
        }
    }
}

impl<T> TickAccess<T> {
    pub fn borrow(&mut self) -> MutexGuard<'_, T> {
        self.0.try_lock().expect("scene callbacks cannot overlap")
    }
}

impl<T: Default> Default for SceneOwner<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T: Clone> Clone for SceneOwner<T> {
    fn clone(&self) -> Self {
        Self::new((**self).clone())
    }
}

impl<T> Deref for SceneOwner<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.host
            .as_deref()
            .expect("read the published scene during a tick")
    }
}

impl<T> DerefMut for SceneOwner<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.host
            .as_deref_mut()
            .expect("scene mutation outside the callback phase")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_can_only_reclaim_a_dropped_callback_token() {
        let mut owner = SceneOwner::new(vec![1]);
        let mut access = owner.begin_tick();
        owner.reclaim_abandoned_tick();
        assert!(!owner.available());
        access.borrow().push(2);
        drop(access);
        owner.reclaim_abandoned_tick();
        assert_eq!(*owner, [1, 2]);
        owner.reclaim_abandoned_tick();
        assert_eq!(*owner, [1, 2]);
    }

    #[test]
    #[should_panic(expected = "published a different scene")]
    fn publication_cannot_replace_another_world() {
        let mut first = SceneOwner::new(1);
        let mut second = SceneOwner::new(2);
        let _in_flight = first.begin_tick();
        first.finish_tick(second.begin_tick());
    }

    #[test]
    fn independent_worlds_keep_identity_through_catch_up_and_replacement() {
        let mut first = SceneOwner::new(vec![42]);
        let mut peer = first.clone();
        let original = &*first as *const Vec<i32>;
        let mut access = first.begin_tick();
        assert!(!first.available());
        peer.push(1);
        let result = std::thread::spawn(move || {
            for i in 2..5 {
                access.borrow().push(i);
            }
            access
        })
        .join()
        .unwrap();
        first.finish_tick(result);
        assert!(std::ptr::eq(original, &*first));
        assert_eq!(*first, [42, 2, 3, 4]);
        assert_eq!(*peer, [42, 1]);
        first = SceneOwner::new(vec![0]);
        assert_eq!(*first, [0]);
        assert_eq!(*peer, [42, 1]);
    }
}
