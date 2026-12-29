//! Later gun-projectile flight (MissileAIUpdate / DumbProjectile).
//!
//! C++ Object::xfer records these through behavior snapshots.

use super::Object;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct LaterProjectileFlight {
    pub helix_napalm_bomb_projectile: bool,
    pub aurora_bomb_projectile: bool,
    pub aurora_bomb_aim: Option<[f32; 3]>,
    pub aurora_bomb_mission_id: Option<u32>,
}

impl LaterProjectileFlight {
    pub(crate) fn present(object: &Object) -> bool {
        object.effects.payload.helix_napalm_bomb_projectile
            || object.effects.payload.aurora_bomb_projectile
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            helix_napalm_bomb_projectile: object.effects.payload.helix_napalm_bomb_projectile,
            aurora_bomb_projectile: object.effects.payload.aurora_bomb_projectile,
            aurora_bomb_aim: object.effects.payload.aurora_bomb_aim,
            aurora_bomb_mission_id: object.effects.payload.aurora_bomb_mission_id,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.effects.payload.helix_napalm_bomb_projectile = self.helix_napalm_bomb_projectile;
        object.effects.payload.aurora_bomb_projectile = self.aurora_bomb_projectile;
        object.effects.payload.aurora_bomb_aim = self.aurora_bomb_aim;
        object.effects.payload.aurora_bomb_mission_id = self.aurora_bomb_mission_id;
    }
}
