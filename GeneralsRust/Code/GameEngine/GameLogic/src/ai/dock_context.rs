//! Borrowed execution of the dock's owned state and queue position.
//!
//! C++ child states reach these fields through AIDockMachine*. The Rust
//! machine lends one context for the complete enter/update/transition chain.

#[derive(Debug, Default)]
pub(super) struct DockContext;

