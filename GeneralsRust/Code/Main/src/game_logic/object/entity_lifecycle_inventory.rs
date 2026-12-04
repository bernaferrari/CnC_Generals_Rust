//! Produce ordered module-state payloads from a live Main `Object`.

use super::Object;
use super::entity_lifecycle_residuals::{
    ActiveBodyCrushResidual, PhysicsBehaviorResidual,
};
use crate::save_load::snapshot::lifecycle_envelope::EntityLifecycleCodecError;
use serde::{Deserialize, Serialize};

/// C++ OverlordContain::xfer portable object and active redirection phase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct OverlordAddonResidual {
    pub helix_transport: bool,
    pub redirection_active: bool,
    pub portable_occupant: Option<crate::game_logic::ObjectId>,
}
impl OverlordAddonResidual {
    fn from_object(object: &Object) -> Self {
        Self {
            helix_transport: object.is_helix_transport,
            redirection_active: object.overlord_redirection_active,
            portable_occupant: object.overlord_portable_occupant,
        }
    }
    pub(crate) fn apply(self, object: &mut Object) {
        object.is_helix_transport = self.helix_transport;
        object.overlord_redirection_active = self.redirection_active;
        object.overlord_portable_occupant = self.portable_occupant;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PathFollowResidual {
    pub(crate) path_extra_distance: f32,
    pub(crate) is_exact_path: bool,
    pub(crate) is_attack_path: bool,
}

/// Object components restored after the ordered behavior-module states.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ObjectLifecycleComponents {
    pub active_body: Option<ActiveBodyCrushResidual>,
    pub physics: Option<PhysicsBehaviorResidual>,
    pub railed_dock: Option<crate::game_logic::host_railed_transport::RailedDockState>,
    pub path_follow: Option<PathFollowResidual>,
    pub overlord_addon: Option<OverlordAddonResidual>,
}

impl ObjectLifecycleComponents {
    pub(crate) fn capture(object: &Object) -> Result<Self, EntityLifecycleCodecError> {
        let physics = PhysicsBehaviorResidual::from_object(object);
        if !physics.valid_for_owner(object.id) {
            return Err(EntityLifecycleCodecError::InvalidOwnerComponent {
                component: "physics behavior",
            });
        }
        Ok(Self {
            active_body: ActiveBodyCrushResidual::present(object)
                .then(|| ActiveBodyCrushResidual::from_object(object)),
            physics: Some(physics),
            railed_dock: has_railed_dock(object).then(|| object.railed_dock.snapshot()),
            path_follow: (object.path_extra_distance != 0.0
                || object.is_exact_path
                || object.is_attack_path)
                .then_some(PathFollowResidual {
                    path_extra_distance: object.path_extra_distance,
                    is_exact_path: object.is_exact_path,
                    is_attack_path: object.is_attack_path,
                }),
            overlord_addon: (object.is_helix_transport
                || object.overlord_portable_occupant.is_some()
                || object.overlord_redirection_active)
                .then(|| OverlordAddonResidual::from_object(object)),
        })
    }

    pub(crate) fn validate_for(&self, object: &Object) -> Result<(), EntityLifecycleCodecError> {
        if self.physics.as_ref().is_some_and(|state| !state.valid_for_owner(object.id)) {
            return Err(EntityLifecycleCodecError::InvalidOwnerComponent {
                component: "physics behavior",
            });
        }
        if self.railed_dock.is_some() && !has_railed_dock(object) {
            return Err(EntityLifecycleCodecError::InvalidOwnerComponent {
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
            object.railed_dock = dock.snapshot();
        }
        if let Some(path) = &self.path_follow {
            object.path_extra_distance = path.path_extra_distance;
            object.is_exact_path = path.is_exact_path;
            object.is_attack_path = path.is_attack_path;
        }
        if let Some(addon) = &self.overlord_addon {
            addon.clone().apply(object);
        }
    }
}

pub(crate) fn has_railed_dock(object: &Object) -> bool {
    object.get_template().receiving_client_template.as_ref().is_some_and(|template| {
        template.behavior_modules().iter().any(|module|
            module.name.as_str().eq_ignore_ascii_case("RailedTransportDockUpdate"))
    })
}

#[path = "firing_tracker_persist.rs"]
mod firing_tracker_persist;
pub(crate) use firing_tracker_persist::FiringTrackerPersist;
