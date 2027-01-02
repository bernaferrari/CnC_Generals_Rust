//! Synchronous CPP Player::onPowerBrownOutChange effects on the driving match.
use super::PlayerIndex;
use crate::object::Object;

/// A brownout may disable the object whose team is being changed. Its actual
/// borrowed value is passed through rather than reacquired by serialized ID.
/// Implementations must apply the radar flag before original roster visitation.
pub(crate) trait PowerBrownoutServices {
    /// The logic frame of the receiving team and object callbacks.
    fn frame(&self) -> u32;
    fn radar_services(&mut self) -> &mut dyn super::RadarEdgeServices;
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


