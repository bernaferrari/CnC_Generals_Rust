//! Exact-world Player/Team object roster traversal.
//!
//! C++ `Player::iterateObjects` walks the Player's own team-prototype list,
//! then each prototype's `TeamInstanceList`, then each Team's member linked
//! list. The legacy Rust `Player::iterate_objects` instead asks the ambient
//! object manager for objects owned by the player, which loses all three
//! ordering levels and can resolve another world when several instances are
//! published. This provider pins those lookups to one world's player roster,
//! team factory, and object registry.
//!
//! The traversal is a roster snapshot taken before the callback begins. The
//! C++ scan callbacks ported through this provider do not mutate team
//! membership, so the snapshot preserves observable order while avoiding
//! factory/team locks across object callbacks.

use crate::common::ObjectID;
use crate::player::{PlayerIndex, PlayerList};
use crate::team::TeamFactoryHandle;
use std::sync::{Arc, RwLock};




