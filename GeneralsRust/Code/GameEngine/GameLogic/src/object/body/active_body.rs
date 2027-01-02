//! Ordinary health changes from ActiveBody.cpp. The receiving object supplies
//! the frame and source facts. No body operation needs an object registry.

use super::*;
use crate::object::armor::Armor;
use game_engine::common::bit_flags::create_armor_set_flags;
use generals_sim::armor::ArmorDefinitions;
pub use generals_sim::object::active_body::*;
use generals_sim::object::body::BodyDamagePolicy;
use generals_sim::object::body_damage::{
    InternalHealthChangeFacts, OrdinaryBodyDamageDecision, OrdinaryBodyDamageFacts,
    evaluate_internal_health_change, evaluate_ordinary_body_damage,
};

// Life floors differ in where they apply. Highlander clamps incoming raw
// amounts, whereas Immortal clamps every health delta after modifiers.
trait HasActiveBody: Send + Sync {
}

impl<T: HasActiveBody> BodyModuleInterface for T {




}
