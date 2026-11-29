//! Formation system for group unit movement
//!
//! This module implements formation offset calculations for group movement,
//! matching the C++ implementation in AIGroup.cpp.
//!
//! Author: Converted from C++ original by Michael S. Booth
//!
//! The formation math lives in `generals_sim::formations`; this facade keeps
//! the gamelogic import path stable.

pub use generals_sim::formations::*;
