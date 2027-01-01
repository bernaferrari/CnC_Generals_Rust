use std::env;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let target_os =
        env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS must be set by Cargo");
    let target_arch =
        env::var("CARGO_CFG_TARGET_ARCH").expect("CARGO_CFG_TARGET_ARCH must be set by Cargo");

    println!("cargo:rustc-env=TARGET_OS={}", target_os);
    println!("cargo:rustc-env=TARGET_ARCH={}", target_arch);

    println!("cargo:rustc-check-cfg=cfg(gpui_menu_native)");
    if matches!(target_os.as_str(), "linux" | "macos" | "windows")
        && env::var_os("CARGO_FEATURE_GAME_CLIENT").is_some()
    {
        println!("cargo:rustc-cfg=gpui_menu_native");
    }

    // Platform-specific configurations
    match target_os.as_str() {
        "windows" => configure_windows(),
        "macos" => configure_macos(),
        "linux" => configure_linux(),
        _ => eprintln!("Warning: Unsupported target OS: {}", target_os),
    }

    // Architecture-specific optimizations
    match target_arch.as_str() {
        "x86_64" => {
            println!("cargo:rustc-env=TARGET_ARCH_FEATURES=sse2,sse3,sse4.1,sse4.2");
        }
        "aarch64" => {
            println!("cargo:rustc-env=TARGET_ARCH_FEATURES=neon");
        }
        _ => {}
    }
}

fn configure_windows() {
    if cfg!(feature = "renderer") {
        println!("cargo:rerun-if-changed=assets/icons/generals.ico");
        println!("cargo:rerun-if-changed=assets/icons/generals.rc");
        #[cfg(windows)]
        embed_resource::compile_for("assets/icons/generals.rc", &["generals"], embed_resource::NONE)
            .manifest_required()
            .expect("embed Generals application icon");

        // Keep the console entry point for command-line match hosts.
        println!("cargo:rustc-link-arg-bin=generals=/SUBSYSTEM:WINDOWS");
        println!("cargo:rustc-link-arg-bin=generals=/ENTRY:mainCRTStartup");
    }
    println!("cargo:rustc-link-lib=user32");
    println!("cargo:rustc-link-lib=gdi32");
    println!("cargo:rustc-link-lib=shell32");
    println!("cargo:rustc-link-lib=ole32");
    println!("cargo:rustc-link-lib=winmm");

    // Windows-specific defines
    println!("cargo:rustc-cfg=platform=\"windows\"");
}

fn configure_macos() {
    println!("cargo:rustc-link-lib=framework=Cocoa");
    println!("cargo:rustc-link-lib=framework=IOKit");
    println!("cargo:rustc-link-lib=framework=CoreFoundation");
    println!("cargo:rustc-link-lib=framework=CoreGraphics");
    if cfg!(feature = "renderer") {
        println!("cargo:rustc-link-lib=framework=Metal");
        println!("cargo:rustc-link-lib=framework=QuartzCore");
    }
    if cfg!(feature = "game_client") {
        println!("cargo:rustc-link-lib=framework=AudioToolbox");
        println!("cargo:rustc-link-lib=framework=CoreAudio");
    }

    // macOS-specific defines
    println!("cargo:rustc-cfg=platform=\"macos\"");
}

fn configure_linux() {
    if cfg!(feature = "renderer") {
        println!("cargo:rustc-link-lib=X11");
        println!("cargo:rustc-link-lib=Xi");
        println!("cargo:rustc-link-lib=Xrandr");
    }
    if cfg!(feature = "game_client") {
        println!("cargo:rustc-link-lib=asound");
    }

    // Linux-specific defines
    println!("cargo:rustc-cfg=platform=\"linux\"");
}
