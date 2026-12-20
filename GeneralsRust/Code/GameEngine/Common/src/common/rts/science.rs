//! Science/Technology System
//!
//! Manages the research and technology tree for the game,
//! including prerequisites, costs, and player progression.
//!
//! # Overview
//!
//! This module implements the science (technology) system from C&C Generals Zero Hour.
//! Sciences represent unlockable abilities, units, and upgrades that players can acquire
//! through:
//! - Intrinsic faction bonuses (e.g., SCIENCE_AMERICA, SCIENCE_CHINA, SCIENCE_GLA)
//! - Rank progression (SCIENCE_Rank1 through SCIENCE_Rank8)
//! - Purchase with Generals Points earned during gameplay
//!
//! # C++ Reference
//!
//! This is a faithful port of:
//! - `/GeneralsMD/Code/GameEngine/Include/Common/Science.h`
//! - `/GeneralsMD/Code/GameEngine/Source/Common/RTS/Science.cpp`
//!
//! # Architecture
//!
//! ## ScienceInfo
//! Represents a single science definition with:
//! - Prerequisites: Other sciences required before this can be acquired
//! - Root sciences: Ultimate base requirements (calculated at runtime)
//! - Purchase cost: Points needed to buy (0 = not purchasable)
//! - Grantable flag: Whether science can be granted vs purchased
//! - Display info: Localized name and description for UI
//!
//! ## ScienceStore
//! Global registry of all available sciences. Provides:
//! - Science lookup by name or ID
//! - Prerequisite validation
//! - Purchasable science queries (what player can buy now vs later)
//! - INI file loading
//!
//! ## Player Integration
//! The `Player` struct (in `player.rs`) tracks:
//! - Sciences owned: Set of acquired sciences
//! - Sciences disabled: Temporarily unusable sciences
//! - Sciences hidden: UI-gated sciences
//! - Purchase points: Currency for buying sciences
//!
//! # Generals Points System Integration
//!
//! **Note:** The Generals Points (experience/rank) system is NOT implemented in this module.
//! It would be implemented in a separate `experience.rs` or `generals_points.rs` module.
//!
//! ## How Generals Points Work (C++ reference)
//!
//! 1. **Earning Points**: Players earn points by:
//!    - Destroying enemy units/buildings
//!    - Completing mission objectives
//!    - Winning multiplayer matches
//!
//! 2. **Rank Progression**: Points unlock ranks:
//!    - Each rank threshold grants corresponding SCIENCE_RankN
//!    - Ranks are cumulative (Rank3 implies Rank1 and Rank2)
//!
//! 3. **Science Purchase**: Points can be spent to buy sciences:
//!    - Player must have enough unspent points
//!    - Player must have all prerequisites
//!    - Cost is deducted from available points
//!    - Purchase is permanent (no refunds)
//!
//! ## Integration Points for Future Implementation
//!
//! When implementing the Generals Points system, it should:
//!
//! ```rust,ignore
//! // Example integration (shown only as a usage sketch)
//! struct GeneralsExperience {
//!     total_points: i32,
//!     available_points: i32,  // total - spent
//!     current_rank: i32,
//! }
//!
//! impl GeneralsExperience {
//!     fn award_points(&mut self, player: &mut Player, amount: i32) {
//!         self.total_points += amount;
//!         self.available_points += amount;
//!
//!         // Check for rank-ups
//!         let new_rank = self.calculate_rank(self.total_points);
//!         if new_rank > self.current_rank {
//!             player.grant_science(get_science_for_rank(new_rank));
//!             self.current_rank = new_rank;
//!         }
//!     }
//!
//!     fn purchase_science(&mut self, player: &mut Player,
//!                        store: &ScienceStore, science: ScienceType) -> Result<()> {
//!         let cost = store.get_science_purchase_cost(science);
//!         if cost == 0 { return Err("Not purchasable"); }
//!         if self.available_points < cost { return Err("Insufficient points"); }
//!         if !store.player_has_prereqs_for_science(player, science) {
//!             return Err("Missing prerequisites");
//!         }
//!
//!         self.available_points -= cost;
//!         player.grant_science(science);
//!         Ok(())
//!     }
//! }
//! ```
//!
//! # Serialization
//!
//! **Note:** Serialization is NOT currently implemented but follows this pattern:
//!
//! The C++ implementation uses the Xfer system for save/load:
//!
//! ```cpp
//! // C++ example (not in this port yet)
//! void Player::xfer(Xfer* xfer) {
//!     xfer->xferSnapshot(m_sciences);           // Set of owned sciences
//!     xfer->xferSnapshot(m_sciencesDisabled);   // Set of disabled sciences
//!     xfer->xferSnapshot(m_sciencesHidden);     // Set of hidden sciences
//!     xfer->xferInt(&m_sciencePurchasePoints);  // Available points
//! }
//! ```
//!
//! ## Rust Serialization Strategy
//!
//! For the Rust port, we have several options:
//!
//! ### Option 1: Serde (recommended for simplicity)
//! ```rust,ignore
//! use serde::{Serialize, Deserialize};
//!
//! #[derive(Serialize, Deserialize)]
//! struct PlayerScienceState {
//!     sciences: HashSet<ScienceType>,
//!     sciences_disabled: HashSet<ScienceType>,
//!     sciences_hidden: HashSet<ScienceType>,
//!     purchase_points: i32,
//! }
//! ```
//!
//! ### Option 2: Custom Xfer Integration (C++ compatible)
//! If we need exact binary compatibility with C++ saves:
//! ```rust,ignore
//! impl XferSave for Player {
//!     fn xfer_save(&self, xfer: &mut impl XferWriter) -> Result<()> {
//!         xfer.xfer_set(&self.sciences)?;
//!         xfer.xfer_set(&self.sciences_disabled)?;
//!         xfer.xfer_set(&self.sciences_hidden)?;
//!         xfer.xfer_i32(self.science_purchase_points)?;
//!         Ok(())
//!     }
//! }
//! ```
//!
//! ### What Needs to be Serialized
//!
//! For **runtime state** (save games):
//! - Player::sciences (owned sciences)
//! - Player::sciences_disabled
//! - Player::sciences_hidden
//! - Player::science_purchase_points
//! - GeneralsExperience::total_points
//! - GeneralsExperience::available_points
//! - GeneralsExperience::current_rank
//!
//! For **configuration** (mods, scenarios):
//! - ScienceStore does NOT need save/load (loaded from INI at startup)
//! - However, mod overrides may need special handling
//!
//! # Example Usage
//!
//! ```rust
//! use game_engine::common::rts::*;
//!
//! // Initialize the global science store
//! init_science_store();
//! let mut store = get_science_store_mut().unwrap();
//!
//! // Load sciences from INI files
//! store.load_from_paths(
//!     &["Data/INI/Default/Science.ini"],
//!     &["Data/INI/Science.ini"]
//! ).expect("Failed to load sciences");
//!
//! // Create a player
//! let mut player = Player::new(0);
//! player.grant_science(
//!     store.get_science_from_internal_name("SCIENCE_AMERICA")
//! );
//!
//! // Check what sciences player can purchase
//! let (purchasable, potential) = store.get_purchasable_sciences(&player);
//! ```

mod experience;
mod ini;
mod store;
mod subsystem;
#[cfg(test)]
mod tests;

pub use generals_game_domain::primitives::{SCIENCE_INVALID, ScienceType};

/// Vector of science types.
///
/// Matches C++ `typedef std::vector<ScienceType> ScienceVec` from Science.h.
/// Used throughout the codebase for lists of sciences (prerequisites, granted, owned).
pub type ScienceVec = Vec<ScienceType>;

pub use self::experience::{
    GeneralsExperience, LEVEL_CAP, RankChangeResult, RankThreshold, RankThresholdStore,
};
pub use self::ini::parse_science_definition_block;
pub use self::store::{
    ScienceAccess, ScienceDefinition, ScienceInfo, ScienceLoadError, ScienceNameFacts,
    ScienceStore,
};
pub use self::subsystem::{
    ScienceSubsystem, get_science_store, get_science_store_mut, init_science_store,
};
