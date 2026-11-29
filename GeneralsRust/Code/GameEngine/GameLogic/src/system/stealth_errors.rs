//! Custom error types for the Stealth & Detection System
//!
//! Provides structured, idiomatic Rust error handling for stealth detection,
//! manager operations, and related functionality. Replaces generic `Result<T, String>`
//! with the more expressive `StealthResult<T>` type alias using `StealthError`.
//!
//! All errors implement the standard `std::error::Error` trait and can be
//! propagated using the `?` operator.
//!
//! The error types live in `generals_sim::stealth_errors`; this facade keeps
//! the gamelogic import path stable.

pub use generals_sim::stealth_errors::*;
