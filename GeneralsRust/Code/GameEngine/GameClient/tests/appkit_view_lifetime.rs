//! AppKit views must be created and detached on the process main thread, so this
//! runs as a `harness = false` binary whose `main` is that thread.

fn main() {
    #[cfg(target_os = "macos")]
    appkit_view_lifetime();
}

/// A worker can drop the last owner of an AppKit view.
/// The worker must return before the UI thread services the detach request.
#[cfg(target_os = "macos")]
fn appkit_view_lifetime() {
    use game_client_rust::platform::appkit::AppKitHandle;
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSView;
    use objc2_foundation::{NSDate, NSRunLoop};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let main = MainThreadMarker::new().expect("AppKit test runs on the main thread");
    let parent = NSView::new(main);
    let attach = || {
        let view = NSView::new(main);
        parent.addSubview(&view);
        AppKitHandle::new(view, NSView::removeFromSuperview)
    };

    let first = attach();
    let second = attach();
    assert_eq!(parent.subviews().count(), 2);
    drop(first);
    assert_eq!(parent.subviews().count(), 1);
    assert!(second.get().is_some());

    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        assert!(second.get().is_none());
        drop(second);
        tx.send(()).unwrap();
    });
    rx.recv_timeout(Duration::from_secs(5))
        .expect("worker blocked waiting for the AppKit thread");
    worker.join().unwrap();
    assert_eq!(parent.subviews().count(), 1);

    let deadline = Instant::now() + Duration::from_secs(5);
    while parent.subviews().count() != 0 {
        assert!(Instant::now() < deadline, "AppKit did not detach the view");
        NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01));
    }
    println!("appkit_view_lifetime: main and worker view release ok");
}
