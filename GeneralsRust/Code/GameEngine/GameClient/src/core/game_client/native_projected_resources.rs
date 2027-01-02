//! Receiving client's RadiusDecal resources. Construction is inert; handles
//! remain module-owned and are invalidated when this client lifetime ends.

#[derive(Default)]
pub(crate) struct NativeProjectedDecals {
    pub(crate) manager: crate::radius_decal::ProjectedShadowManager,
}

impl Drop for NativeProjectedDecals {
    fn drop(&mut self) {
        self.manager.clear();
    }
}

/// Ownerless accessor: clients reach their own `drawables.projected_decals`
/// directly; only the test fallback (this crate's tests, or a caller crate's
/// tests via `test-ambient-services`) exists here.
pub(crate) fn with_projected_decals_mut<R>(
    f: impl FnOnce(&mut NativeProjectedDecals) -> R,
) -> Option<R> {
    #[cfg(any(test, feature = "test-ambient-services"))]
    {
        return Some(TEST_PROJECTED_DECALS.with(|slot| f(&mut slot.borrow_mut())));
    }
    #[cfg(not(any(test, feature = "test-ambient-services")))]
    {
        let _ = f;
        None
    }
}

#[cfg(any(test, feature = "test-ambient-services"))]
std::thread_local! {
    static TEST_PROJECTED_DECALS: std::cell::RefCell<NativeProjectedDecals> =
        std::cell::RefCell::new(NativeProjectedDecals::default());
}

