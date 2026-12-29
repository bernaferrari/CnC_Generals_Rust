//! Produce ordered module-state payloads from a live Main `Object`.

use super::Object;
use super::entity_lifecycle::{
    ActiveBodyCrush, PhysicsBehaviorResidual,
};
use crate::save_load::snapshot::object_lifecycle::ObjectLifecycleError;
use serde::{Deserialize, Serialize};

/// C++ OverlordContain::xfer portable object and active redirection phase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct OverlordAddon {
    pub helix_transport: bool,
    pub redirection_active: bool,
    pub portable_occupant: Option<crate::game_logic::ObjectId>,
}
impl OverlordAddon {
    fn from_object(object: &Object) -> Self {
        Self {
            helix_transport: object.transit.passengers.is_helix_transport,
            redirection_active: object.transit.passengers.overlord_redirection_active,
            portable_occupant: object.transit.passengers.overlord_portable_occupant,
        }
    }
    pub(crate) fn apply(self, object: &mut Object) {
        object.transit.passengers.is_helix_transport = self.helix_transport;
        object.transit.passengers.overlord_redirection_active = self.redirection_active;
        object.transit.passengers.overlord_portable_occupant = self.portable_occupant;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PathFollow {
    pub(crate) path_extra_distance: f32,
    pub(crate) is_exact_path: bool,
    pub(crate) is_attack_path: bool,
}

/// Object components restored after the ordered behavior-module states.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ObjectLifecycleComponents {
    pub active_body: Option<ActiveBodyCrush>,
    pub physics: Option<PhysicsBehaviorResidual>,
    pub railed_dock: Option<generals_sim::railed_transport::RailedDockState>,
    pub path_follow: Option<PathFollow>,
    pub overlord_addon: Option<OverlordAddon>,
}

impl ObjectLifecycleComponents {
    pub(crate) fn capture(object: &Object) -> Result<Self, ObjectLifecycleError> {
        let physics = PhysicsBehaviorResidual::from_object(object);
        if !physics.valid_for_owner(object.id) {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "physics behavior",
            });
        }
        Ok(Self {
            active_body: ActiveBodyCrush::present(object)
                .then(|| ActiveBodyCrush::from_object(object)),
            physics: Some(physics),
            railed_dock: has_railed_dock(object).then(|| object.transit.railed_dock.snapshot()),
            path_follow: (object.motion.navigation.path_extra_distance != 0.0
                || object.motion.navigation.is_exact_path
                || object.motion.navigation.is_attack_path)
                .then_some(PathFollow {
                    path_extra_distance: object.motion.navigation.path_extra_distance,
                    is_exact_path: object.motion.navigation.is_exact_path,
                    is_attack_path: object.motion.navigation.is_attack_path,
                }),
            overlord_addon: (object.transit.passengers.is_helix_transport
                || object.transit.passengers.overlord_portable_occupant.is_some()
                || object.transit.passengers.overlord_redirection_active)
                .then(|| OverlordAddon::from_object(object)),
        })
    }

    pub(crate) fn validate_for(&self, object: &Object) -> Result<(), ObjectLifecycleError> {
        if self.physics.as_ref().is_some_and(|state| !state.valid_for_owner(object.id)) {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "physics behavior",
            });
        }
        if self.railed_dock.is_some() && !has_railed_dock(object) {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "railed transport dock",
            });
        }
        Ok(())
    }

    pub(crate) fn apply(&self, object: &mut Object) {
        if let Some(body) = &self.active_body {
            body.clone().apply(object);
        }
        if let Some(physics) = &self.physics {
            physics.clone().apply(object);
        }
        if let Some(dock) = &self.railed_dock {
            object.transit.railed_dock = dock.snapshot().into();
        }
        if let Some(path) = &self.path_follow {
            object.motion.navigation.path_extra_distance = path.path_extra_distance;
            object.motion.navigation.is_exact_path = path.is_exact_path;
            object.motion.navigation.is_attack_path = path.is_attack_path;
        }
        if let Some(addon) = &self.overlord_addon {
            addon.clone().apply(object);
        }
    }
}

pub(crate) fn has_railed_dock(object: &Object) -> bool {
    object.get_template().draw.receiving_client_template.as_ref().is_some_and(|template| {
        template.behavior_modules().iter().any(|module|
            module.name.as_str().eq_ignore_ascii_case("RailedTransportDockUpdate"))
    })
}

#[path = "firing_tracker_persist.rs"]
mod firing_tracker_persist;
pub(crate) use firing_tracker_persist::FiringTrackerPersist;
