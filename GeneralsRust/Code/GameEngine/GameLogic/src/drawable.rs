//! Drawable system - GameLogic side drawable interface
//!
//! This is the GameLogic-side interface for drawable objects. The actual rendering
//! implementation is in GameClient. This trait provides the interface that GameLogic
//! objects use to interact with their visual representation.
//!
//! Reference: C++ Drawable.h and Drawable.cpp in GameClient
//!
//! Architecture:
//! - GameLogic/Object owns a reference to its Drawable (via ObjectID)
//! - GameClient/Drawable contains the actual rendering data and modules
//! - This trait bridges the two, allowing GameLogic to control visibility, state, etc.

use crate::common::*;

