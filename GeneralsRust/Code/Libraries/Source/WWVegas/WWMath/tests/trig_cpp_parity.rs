use math_utilities::wwmath::WWMath;
use std::hint::black_box;

fn assert_original<const N: usize>(input: f32, actual: [f32; N], expected: [u32; N]) {
    // The captured C++ reference and Rust both use the host libm for the table.
    // A different libm can round a table entry and its reciprocal differently.
    let max_ulps = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        0
    } else {
        2
    };
    for (actual, expected) in actual.into_iter().zip(expected) {
        let reference = f32::from_bits(expected);
        let actual = actual.to_bits();
        if reference == 0.0 || !reference.is_finite() {
            assert_eq!(actual, expected, "input {input}");
        } else {
            assert!(
                actual.abs_diff(expected) <= max_ulps,
                "input {input}: got {actual:08x}, expected {expected:08x}",
            );
        }
    }
}

