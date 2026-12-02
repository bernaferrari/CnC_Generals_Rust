fn main() {
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32")
        || std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("unknown")
    {
        return;
    }
    assert_eq!(
        std::env::var("TARGET").as_deref(),
        Ok("wasm32-unknown-unknown"),
        "GameClient shares browser handles only on the single-threaded browser target"
    );

    // Stable rustc may omit wasm atomics from cfg even when the flag is set.
    let features = std::env::var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default();
    let flags = std::env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    assert!(
        !features.split(',').any(|feature| feature == "atomics")
            && !flags.split('\x1f').any(|flag| {
                flag.contains("--shared-memory")
                    || flag
                        .split_once("target-feature=")
                        .is_some_and(|(_, features)| features.split(',').any(|f| f == "+atomics"))
            }),
        "GameClient requires a browser WASM build without atomics or shared memory"
    );
}
