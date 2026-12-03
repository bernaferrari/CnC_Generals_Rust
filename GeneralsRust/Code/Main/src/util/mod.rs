pub mod profiler;

pub(crate) async fn sleep(duration: std::time::Duration) {
    #[cfg(not(target_arch = "wasm32"))]
    async_io::Timer::after(duration).await;
    #[cfg(target_arch = "wasm32")]
    {
        // Engine trait futures are Send. Keep the browser-only timer on
        // this thread and await only its completion signal.
        let (finished, waiting) = futures::channel::oneshot::channel();
        gloo_timers::callback::Timeout::new(duration.as_millis() as u32, move || {
            let _ = finished.send(());
        })
        .forget();
        let _ = waiting.await;
    }
}
