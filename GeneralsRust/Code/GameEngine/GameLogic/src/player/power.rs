//! Synchronous CPP Player::onPowerBrownOutChange effects on the driving match.
use super::PlayerIndex;

/// A brownout may disable the object whose team is being changed. Its actual
/// borrowed value is passed through rather than reacquired by serialized ID.
/// Implementations must apply the radar flag before original roster visitation.
pub(crate) trait PowerBrownoutServices {
    /// The logic frame of the receiving team and object callbacks.
    fn frame(&self) -> u32;
    fn radar_services(&mut self) -> &mut dyn super::RadarEdgeServices;




}


