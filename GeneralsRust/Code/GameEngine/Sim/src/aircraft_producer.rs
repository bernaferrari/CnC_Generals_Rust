//! JetAI's first observed producer position stays with the aircraft.

use serde::{Deserialize, Serialize};

/// C++ JetAIUpdate stores a coordinate and a HAS_PRODUCER_LOCATION flag.
/// Presence distinguishes a remembered origin from an aircraft that has yet
/// to observe its producer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AircraftProducerLocation(Option<[f32; 3]>);

impl AircraftProducerLocation {
    pub const UNKNOWN: Self = Self(None);

    pub fn remember(&mut self, position: [f32; 3]) {
        self.0.get_or_insert(position);
    }

    pub fn position(self) -> Option<[f32; 3]> {
        self.0
    }
}

impl From<Option<[f32; 3]>> for AircraftProducerLocation {
    fn from(position: Option<[f32; 3]>) -> Self {
        Self(position)
    }
}
