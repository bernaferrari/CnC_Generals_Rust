//! Synchronous CPP Player::onPowerBrownOutChange effects on the driving match.
use super::PlayerIndex;
use crate::object::Object;

/// A brownout may disable the object whose team is being changed. Its actual
/// borrowed value is passed through rather than reacquired by serialized ID.
/// Implementations must apply the radar flag before original roster visitation.
pub trait PowerBrownoutServices {
    /// The logic frame of the receiving team and object callbacks.
    fn frame(&self) -> u32;
    fn radar_services(&mut self) -> &mut dyn super::RadarEdgeServices;
    fn validate_source(
        &self,
        source: &std::sync::Arc<std::sync::RwLock<Object>>,
    ) -> Result<(), String>;
    fn apply_brownout_from_handle(
        &mut self,
        player: PlayerIndex,
        brownout: bool,
        source: &std::sync::Arc<std::sync::RwLock<Object>>,
    ) -> Result<(), String>;
    fn validate_team(
        &self,
        team: &std::sync::Arc<std::sync::RwLock<crate::team::Team>>,
    ) -> Result<(), String>;
    fn validate_membership(&self, player: PlayerIndex, object: &Object) -> Result<(), String>;
    fn validate_borrowed_membership(
        &self,
        player: PlayerIndex,
        object: &Object,
    ) -> Result<(), String>;
    fn apply_brownout(
        &mut self,
        player: PlayerIndex,
        brownout: bool,
        borrowed_object: &mut Object,
    ) -> Result<(), String>;

    /// CPP Player::addObject/removeObject's dozer notification follows energy.
    fn membership_idle_worker(
        &mut self,
        player: PlayerIndex,
        object: &Object,
        adding: bool,
    ) -> Result<(), String>;
}

use crate::object::object_factory::ObjectFactory;
use crate::player::{PlayerList, RadarEdgeServices};
use crate::team::TeamFactory;
use game_engine::common::audio::{AudioEventRts, AudioSubmissionLocality};
use game_engine::common::ini::ini_misc_audio::MiscAudio;
use std::sync::{Arc, RwLock};

