////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Shared recovery for standard-library locks whose callers accept the
//! protected value after a panic. Poisoning stays visible to other callers.

use std::sync::{
    LockResult, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
};

#[inline]
pub fn unwrap_lock_result<T>(result: LockResult<T>) -> T {
    result.unwrap_or_else(PoisonError::into_inner)
}

#[inline]
pub fn lock_or_recover<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    unwrap_lock_result(mutex.lock())
}

#[inline]
pub fn read_or_recover<T: ?Sized>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    unwrap_lock_result(lock.read())
}

#[inline]
pub fn write_or_recover<T: ?Sized>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    unwrap_lock_result(lock.write())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_keeps_the_protected_values_and_poison_flags() {
        let mutex = Mutex::new(0);
        let shared = RwLock::new(0);
        let panic = std::panic::catch_unwind(|| {
            let mut value = lock_or_recover(&mutex);
            let mut writer = write_or_recover(&shared);
            *value = 3;
            *writer = 7;
            panic!("poison both locks while holding their guards");
        });
        assert!(panic.is_err());
        assert_eq!(*lock_or_recover(&mutex), 3);
        assert_eq!(*read_or_recover(&shared), 7);
        *write_or_recover(&shared) += 1;
        assert_eq!(*read_or_recover(&shared), 8);
        assert!(mutex.is_poisoned());
        assert!(shared.is_poisoned());
    }
}
