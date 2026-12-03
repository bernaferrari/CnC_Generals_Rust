//! Asset work scheduled by the receiving manager.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::time::Duration;

use event_listener::EventListener;
use futures::future::{FutureExt, RemoteHandle, select};
use futures::pin_mut;

pub(super) type WorkerHandle = RemoteHandle<std::thread::Result<()>>;

#[derive(Default)]
pub(super) struct AssetWorkers {
    #[cfg(not(target_arch = "wasm32"))]
    pool: once_cell::sync::OnceCell<futures::executor::ThreadPool>,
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
        let pool = self.pool.get_or_try_init(|| {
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
