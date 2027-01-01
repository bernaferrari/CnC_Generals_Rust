//! Drive the desktop host on a GPUI test window. Only the world renders to
//! WGPU. There is no OS window, swapchain, or portable compositor readback.
use super::*;

pub(super) fn run(
    width: u32,
    height: u32,
    args: Arc<CommandLineArgs>,
    images: Vec<crate::assets::archive::ArchiveImage>,
    main_services: crate::main_services::MainServicesScope,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        std::env::var_os("GENERALS_PROBE_DIRECT_MAP").is_some(),
        "virtual host requires a direct map"
    );
    let mut app = gpui_virtual::HeadlessAppContext::with_asset_source(
        gpui::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::AllAssets),
    );
    let rx = app.update(configure_app);
    let mut root = None;
    let handle = app.open_window(size(px(width as f32), px(height as f32)), |window, cx| {
        let view = cx.new(|cx| {
            GeneralsGpuiHostView::new(window, true, cx, args, images, rx, main_services)
                .unwrap_or_else(|err| GeneralsGpuiHostView::boot_error(cx, width, height, err))
        });
        root = Some(view.clone());
        cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
    })?;
    let view = root.ok_or_else(|| anyhow::anyhow!("GPUI did not build the virtual host"))?;
    let mut last = Instant::now();
    loop {
        let started = Instant::now();
        // Only GPUI callbacks use the test dispatcher. Simulation, render
        // deadlines and benchmark counters all use the real host clock.
        app.advance_clock(started - last);
        last = started;
        app.run_until_parked();
        let deadline = app.update_window(handle.into(), |_, window, cx| {
            window.simulate_next_frame(cx);
            let delay = view.update(cx, |view, cx| view.tick_host(started, window, cx));
            let deadline = delay.map(|wait| Instant::now() + wait);
            if delay.is_some() {
                window.draw(cx).clear(cx);
            }
            deadline
        })?;
        let Some(deadline) = deadline else {
            return app.update(|cx| {
                let error = view.read(cx).init_error.clone();
                view.update(cx, |view, _| view.shutdown());
                error.map_or(Ok(()), |err| Err(anyhow::anyhow!(err)))
            });
        };
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
    }
}
