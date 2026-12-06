//! Victory-condition evaluation surface.
//!
//! The production implementation lives in `generals_sim::victory_conditions`.
//! This module remains only as the legacy GameLogic import surface; the old
//! divergent ScoreKeeper/EliminationDetector duplicate has been retired.

pub use generals_sim::victory_conditions::*;
