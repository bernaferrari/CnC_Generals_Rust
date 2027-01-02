//! Live control owned separately from the state bodies it drives.
//!
//! These are the machine's authoritative fields, not a callback snapshot.
//! Keeping them disjoint lets a state borrow control during a synchronous
//! callback without reacquiring its enclosing machine.


