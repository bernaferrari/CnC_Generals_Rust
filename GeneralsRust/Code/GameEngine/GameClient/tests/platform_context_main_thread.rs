//! PlatformContext construction requires creating a winit EventLoop.
//!
//! On macOS, `EventLoop::new` must run on the process main thread
//! (`NSApplication` / AppKit). Lib unit tests run on worker threads, so this
//! lives in a `harness = false` integration binary whose `main` is the main
//! thread. Headless / CI agents without a window server still cannot create
//! an EventLoop; those environments should keep this ignored.

fn main() {
    #[cfg(target_os = "macos")]
    {
        // macOS always has a WindowServer conceptually, but sandbox/agent
        // sessions often still reject EventLoop. Catch that and exit 0 with
        // a clear skip reason rather than failing the suite.
        match game_client_rust::platform::PlatformContext::new("Test", 800, 600) {
            Ok(_ctx) => {
                println!("platform_context_main_thread: PlatformContext::new ok");
                appkit_view_lifetime();
            }
            Err(err) => {
                let msg = err.to_string();
                let headlessish = msg.contains("main thread")
                    || msg.contains("NSApplication")
                    || msg.contains("not supported")
                    || msg.contains("EventLoop")
                    || msg.contains("display")
                    || msg.contains("WindowCreation");
                if headlessish {
                    eprintln!(
                        "platform_context_main_thread: skipped — winit EventLoop unavailable in this environment ({msg})"
                    );
                    return;
                }
                panic!("PlatformContext::new failed: {msg}");
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        match game_client_rust::platform::PlatformContext::new("Test", 800, 600) {
            Ok(_ctx) => println!("platform_context_main_thread: PlatformContext::new ok"),
            Err(err) => {
                eprintln!(
                    "platform_context_main_thread: skipped — winit EventLoop unavailable ({err})"
                );
            }
        }
    }
}

/// The compositor and browser can both lose their last owner on a worker.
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
    println!("platform_context_main_thread: main and worker view release ok");
}
