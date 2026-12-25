//! Transcendental math with one answer on every machine.
//!
//! `f32::sin` and friends call the platform's C library, which rounds
//! differently on macOS, Windows and Linux. Lockstep players would drift apart
//! after a few thousand frames, so simulation code calls these instead. They
//! run the same Rust code everywhere; `sqrt` and basic arithmetic are already
//! exact under IEEE 754 and need no counterpart. glam's own trigonometry is
//! switched to the same library through its `libm` feature.

pub trait PortableMath: Copy {
    fn p_sin(self) -> Self;
    fn p_cos(self) -> Self;
    fn p_sin_cos(self) -> (Self, Self);
    fn p_tan(self) -> Self;
    fn p_asin(self) -> Self;
    fn p_acos(self) -> Self;
    fn p_atan(self) -> Self;
    fn p_atan2(self, x: Self) -> Self;
    fn p_powf(self, n: Self) -> Self;
    fn p_exp(self) -> Self;
    fn p_ln(self) -> Self;
    fn p_log10(self) -> Self;
    fn p_hypot(self, other: Self) -> Self;
    fn p_cbrt(self) -> Self;
}

macro_rules! portable {
    ($t:ty, $sin:ident $cos:ident $sincos:ident $tan:ident $asin:ident $acos:ident
     $atan:ident $atan2:ident $pow:ident $exp:ident $ln:ident $log10:ident
     $hypot:ident $cbrt:ident) => {
        impl PortableMath for $t {
            #[inline] fn p_sin(self) -> Self { libm::$sin(self) }
            #[inline] fn p_cos(self) -> Self { libm::$cos(self) }
            #[inline] fn p_sin_cos(self) -> (Self, Self) { libm::$sincos(self) }
            #[inline] fn p_tan(self) -> Self { libm::$tan(self) }
            #[inline] fn p_asin(self) -> Self { libm::$asin(self) }
            #[inline] fn p_acos(self) -> Self { libm::$acos(self) }
            #[inline] fn p_atan(self) -> Self { libm::$atan(self) }
            #[inline] fn p_atan2(self, x: Self) -> Self { libm::$atan2(self, x) }
            #[inline] fn p_powf(self, n: Self) -> Self { libm::$pow(self, n) }
            #[inline] fn p_exp(self) -> Self { libm::$exp(self) }
            #[inline] fn p_ln(self) -> Self { libm::$ln(self) }
            #[inline] fn p_log10(self) -> Self { libm::$log10(self) }
            #[inline] fn p_hypot(self, other: Self) -> Self { libm::$hypot(self, other) }
            #[inline] fn p_cbrt(self) -> Self { libm::$cbrt(self) }
        }
    };
}
portable!(f32, sinf cosf sincosf tanf asinf acosf atanf atan2f powf expf logf log10f hypotf cbrtf);
portable!(f64, sin cos sincos tan asin acos atan atan2 pow exp log log10 hypot cbrt);

#[cfg(test)]
mod tests {
    use super::PortableMath;

    /// Bit patterns every platform must reproduce.
    #[test]
    fn known_bits() {
        let mut sum = 0u32;
        for i in 0..4000 {
            let x = i as f32 * 0.37 - 700.;
            let (s, c) = x.p_sin_cos();
            sum = sum
                .rotate_left(5)
                .wrapping_add(s.to_bits())
                .wrapping_add(c.to_bits() ^ s.p_atan2(c).to_bits())
                .wrapping_add(x.abs().p_powf(0.7).to_bits() ^ (s * 3.).p_exp().to_bits());
        }
        assert_eq!(sum, KNOWN);
    }
    const KNOWN: u32 = 4_234_542_024;
}
