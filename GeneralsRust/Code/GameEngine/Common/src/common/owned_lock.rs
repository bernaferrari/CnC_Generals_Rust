//! Owning lock guards for per-instance stores held behind `Arc`.
//!
//! The guards keep the `Arc` alive for as long as the guard exists, so the
//! free-function accessors (`get_xxx()`) can hand them out without borrowing
//! from a temporary `Arc` clone.

use parking_lot::{ArcMutexGuard, ArcRwLockReadGuard, ArcRwLockWriteGuard, RawMutex, RawRwLock};

pub type OwnedReadGuard<T> = ArcRwLockReadGuard<RawRwLock, T>;
pub type OwnedWriteGuard<T> = ArcRwLockWriteGuard<RawRwLock, T>;
pub type OwnedMutexGuard<T> = ArcMutexGuard<RawMutex, T>;

/// Owning read guard projected onto a field inside a grouped `Arc<parking_lot::RwLock<G>>`.
pub struct ProjectedReadGuard<G, T> {
    guard: OwnedReadGuard<G>,
    project: fn(&G) -> &T,
}

impl<G, T> ProjectedReadGuard<G, T> {
    #[inline]
    pub fn new(guard: OwnedReadGuard<G>, project: fn(&G) -> &T) -> Self {
        Self { guard, project }
    }
}

impl<G, T> std::ops::Deref for ProjectedReadGuard<G, T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        (self.project)(&self.guard)
    }
}

/// Owning write guard projected onto a field inside a grouped `Arc<parking_lot::RwLock<G>>`.
pub struct ProjectedWriteGuard<G, T> {
    guard: OwnedWriteGuard<G>,
    project_ref: fn(&G) -> &T,
    project_mut: fn(&mut G) -> &mut T,
}

impl<G, T> ProjectedWriteGuard<G, T> {
    #[inline]
    pub fn new(
        guard: OwnedWriteGuard<G>,
        project_ref: fn(&G) -> &T,
        project_mut: fn(&mut G) -> &mut T,
    ) -> Self {
        Self {
            guard,
            project_ref,
            project_mut,
        }
    }
}

impl<G, T> std::ops::Deref for ProjectedWriteGuard<G, T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        (self.project_ref)(&self.guard)
    }
}

impl<G, T> std::ops::DerefMut for ProjectedWriteGuard<G, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        (self.project_mut)(&mut self.guard)
    }
}

/// Lock-free field projection handle into a grouped `Arc<parking_lot::RwLock<G>>`.
///
/// Holds no lock of its own; `.read()` / `.write()` / `.read_arc()` / `.write_arc()`
/// acquire the owning group lock and project onto field `T`.
pub struct ProjectedRwLock<G, T> {
    group: std::sync::Arc<parking_lot::RwLock<G>>,
    project_ref: fn(&G) -> &T,
    project_mut: fn(&mut G) -> &mut T,
}

impl<G, T> Clone for ProjectedRwLock<G, T> {
    fn clone(&self) -> Self {
        Self {
            group: std::sync::Arc::clone(&self.group),
            project_ref: self.project_ref,
            project_mut: self.project_mut,
        }
    }
}

impl<G, T> ProjectedRwLock<G, T> {
    #[inline]
    pub fn new(
        group: std::sync::Arc<parking_lot::RwLock<G>>,
        project_ref: fn(&G) -> &T,
        project_mut: fn(&mut G) -> &mut T,
    ) -> Self {
        Self {
            group,
            project_ref,
            project_mut,
        }
    }

    #[inline]
    pub fn same_group(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.group, &other.group)
    }

    #[inline]
    pub fn read(&self) -> parking_lot::MappedRwLockReadGuard<'_, T> {
        parking_lot::RwLockReadGuard::map(self.group.read(), self.project_ref)
    }

    #[inline]
    pub fn write(&self) -> parking_lot::MappedRwLockWriteGuard<'_, T> {
        parking_lot::RwLockWriteGuard::map(self.group.write(), self.project_mut)
    }

    #[inline]
    pub fn try_read(&self) -> Option<parking_lot::MappedRwLockReadGuard<'_, T>> {
        self.group
            .try_read()
            .map(|guard| parking_lot::RwLockReadGuard::map(guard, self.project_ref))
    }

    #[inline]
    pub fn try_write(&self) -> Option<parking_lot::MappedRwLockWriteGuard<'_, T>> {
        self.group
            .try_write()
            .map(|guard| parking_lot::RwLockWriteGuard::map(guard, self.project_mut))
    }

    #[inline]
    pub fn read_arc(&self) -> ProjectedReadGuard<G, T> {
        ProjectedReadGuard::new(self.group.read_arc(), self.project_ref)
    }

    #[inline]
    pub fn write_arc(&self) -> ProjectedWriteGuard<G, T> {
        ProjectedWriteGuard::new(self.group.write_arc(), self.project_ref, self.project_mut)
    }

    #[inline]
    pub fn try_read_arc(&self) -> Option<ProjectedReadGuard<G, T>> {
        self.group
            .try_read_arc()
            .map(|guard| ProjectedReadGuard::new(guard, self.project_ref))
    }
}
