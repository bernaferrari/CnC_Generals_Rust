//! C++ MSVC CRT `rand()` / `srand()` stream (the libc generator, distinct
//! from the GameLogic/GameClient/Audio `RandomValue` add-with-carry streams).
//!
//! C++ code such as `SnowManager::updateIniSettings` draws straight from the
//! C runtime: `rand() % boxDimensions`. State lives on the active instance's
//! `CommonServices::random.crt_hold_rand` (default seed 1 when `srand` was
//! never called), stepped as `holdrand = holdrand * 214013 + 2531011` with the
//! result in bits 16..30.

use crate::common::common_services::common_services;

/// C++ `srand(seed)`: reseed the active instance's CRT random stream.
pub fn srand(seed: u32) {
    *common_services().random.crt_hold_rand.lock() = seed;
}

/// C++ `rand()`: step the stream and return bits 16..30 (`[0, 32767]`).
pub fn rand() -> i32 {
    let services = common_services();
    let mut hold = services.random.crt_hold_rand.lock();
    *hold = hold.wrapping_mul(214013).wrapping_add(2531011);
    ((*hold >> 16) & 0x7fff) as i32
}

#[cfg(test)]
mod tests {
    #[test]
    fn msvc_crt_sequence_from_seed_one() {
        // Reference values produced by MSVC `srand(1); rand(); ...`.
        super::srand(1);
        let expected = [41, 18467, 6334, 26500];
        for value in expected {
            assert_eq!(super::rand(), value);
        }
        super::srand(1);
    }
}
