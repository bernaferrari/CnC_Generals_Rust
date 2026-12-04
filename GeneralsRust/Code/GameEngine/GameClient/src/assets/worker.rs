//! Asset work scheduled by the receiving manager.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use event_listener::EventListener;
use futures::future::{FutureExt, RemoteHandle, select};
use futures::pin_mut;

pub(super) type WorkerHandle = RemoteHandle<std::thread::Result<()>>;

/// Initialize an owned asset service once. A failed initializer leaves it
/// available for retry, and reads of an initialized service do not lock.
pub(super) struct AssetService<T> {
    value: OnceLock<T>,
    initialization: Mutex<()>,
}

impl<T> Default for AssetService<T> {
    fn default() -> Self {
        Self {
            value: OnceLock::new(),
            initialization: Mutex::new(()),
        }
    }
}

impl<T> AssetService<T> {
    pub(super) fn get(&self) -> Option<&T> {
        self.value.get()
    }

    pub(super) fn try_initialize<E>(&self, init: impl FnOnce() -> Result<T, E>) -> Result<&T, E> {
        if let Some(value) = self.value.get() {
            return Ok(value);
        }
        let _guard = self
            .initialization
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(value) = self.value.get() {
            return Ok(value);
        }
        let value = init()?;
        Ok(self.value.get_or_init(|| value))
    }
}


#[derive(Default)]
pub(super) struct AssetWorkers {
    #[cfg(not(target_arch = "wasm32"))]
    pool: AssetService<futures::executor::ThreadPool>,
}

impl AssetWorkers {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn spawn(
        &self,
        task: impl Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<WorkerHandle> {
        #[cfg(feature = "network")]
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            // Remote fallback downloads use the networking runtime.
            let (task, handle) = AssertUnwindSafe(task).catch_unwind().remote_handle();
            runtime.spawn(task);
            return Ok(handle);
        }
        let pool = self.pool.try_initialize(|| {
            futures::executor::ThreadPoolBuilder::new()
                .name_prefix("generals-assets-")
                .pool_size(2)
                .create()
        })?;
        let (task, handle) = AssertUnwindSafe(task).catch_unwind().remote_handle();
        pool.spawn_ok(task);
        Ok(handle)
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn spawn(
        &self,
        task: impl Future<Output = ()> + 'static,
    ) -> std::io::Result<WorkerHandle> {
        let (task, handle) = AssertUnwindSafe(task).catch_unwind().remote_handle();
        wasm_bindgen_futures::spawn_local(task);
        Ok(handle)
    }
}

pub(super) async fn delay(duration: Duration) {
    #[cfg(not(target_arch = "wasm32"))]
    async_io::Timer::after(duration).await;
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::TimeoutFuture::new(duration.as_millis() as u32).await;
}

pub(super) async fn wait_until_notified_or_elapsed(notified: EventListener, duration: Duration) {
    let elapsed = delay(duration);
    pin_mut!(notified, elapsed);
    let _ = select(notified, elapsed).await;
}

#[cfg(test)]
mod tests {
    use super::AssetService;

    #[test]
    fn initialization_retries_after_error_and_keeps_the_first_success() {
        let service = AssetService::default();
        assert_eq!(service.try_initialize(|| Err("unavailable")), Err("unavailable"));
        assert_eq!(service.get(), None);
        assert_eq!(service.try_initialize(|| Ok::<_, &str>(42)), Ok(&42));
        assert_eq!(service.try_initialize(|| Ok::<_, &str>(99)), Ok(&42));
    }
}
