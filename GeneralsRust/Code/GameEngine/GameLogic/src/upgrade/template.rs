//! Upgrade Template — GameLogic view of the canonical C++ `UpgradeTemplate`.
//!
//! The definition type lives in Common (`game_engine::common::system::upgrade`,
//! C++ Common/System/Upgrade.cpp). Only the `Player`-dependent members
//! (`calcTimeToBuild`, `calcCostToBuild`) live here, next to GameLogic's
//! `Player`.
//!
//! Original C++ Author: Colin Day, March 2002


pub(crate) use game_engine::common::system::upgrade::UpgradeTemplate;

