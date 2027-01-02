use generals_sim::object::stealth_update::StealthUpdateRuntime;
pub(crate) use generals_game_domain::stealth::DisguiseIdentity;
use std::sync::{Arc, Mutex, RwLock, Weak};

use crate::common::{
    Bool, ObjectID, UnsignedInt,
};
use crate::object::Object;
use game_engine::common::thing::module::ModuleDataHandle;


pub(crate) type StealthUpdateHandle = Arc<Mutex<StealthController>>;

// Readers frequently hold the Object lock. Controller updates can acquire that
// lock, so publish one identity through an independent, short-lived borrow.
pub(crate) type DisguiseIdentityHandle = Arc<parking_lot::RwLock<Option<DisguiseIdentity>>>;

/// Concrete stealth controller implementing the runtime interface.
pub(crate) struct StealthController {
    owner: Option<Weak<RwLock<Object>>>,
    native_ready: bool,
    data: ModuleDataHandle,
    object_id: ObjectID,
    runtime: StealthUpdateRuntime,
    disguise_identity: DisguiseIdentityHandle,
    disguise_reveal_pending: bool,
    disguise_transition_frames: UnsignedInt,
    disguise_halfpoint_reached: Bool,
    transitioning_to_disguise: Bool,
    disguised: Bool,
    xfer_restore_disguise: Bool,
}

impl std::fmt::Debug for StealthController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StealthController")
            .field("object_id", &self.object_id)
            .field("stealth_allowed_frame", &self.runtime.allowed_frame)
            .field("detection_expires_frame", &self.runtime.detection_expires_frame)
            .field("frames_granted", &self.runtime.frames_granted)
            .field("enabled", &self.runtime.enabled)
            .field("pulse_phase_rate", &self.runtime.pulse_phase_rate)
            .field("pulse_phase", &self.runtime.pulse_phase)
            .field("disguise_identity", &*self.disguise_identity.read())
            .field(
                "disguise_transition_frames",
                &self.disguise_transition_frames,
            )
            .field(
                "disguise_halfpoint_reached",
                &self.disguise_halfpoint_reached,
            )
            .field("transitioning_to_disguise", &self.transitioning_to_disguise)
            .field("disguised", &self.disguised)
            .field("xfer_restore_disguise", &self.xfer_restore_disguise)
            .finish()
    }
}

impl StealthController {
}

