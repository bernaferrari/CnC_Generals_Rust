//! Host AnthraxBomb DeliverPayload residual (GLA cargo plane + bomb).
//!
//! C++: `SUPERWEAPON_AnthraxBomb` DeliverPayload
//! Transport=`GLAJetCargoPlane`, Payload=`AnthraxBomb`,
//! DeliveryDistance **140**, DeliveryDecalRadius **200**.
//! Gamma tier: `SUPERWEAPON_AnthraxBombGamma` Payload=`AnthraxBombGamma`.
//!
//! Residual playability slice:
//! - Spawn GLAJetCargoPlane transport residual toward target
//! - Drop AnthraxBomb near DeliveryDistance
//! - Bomb falls, applies impact damage, spawns toxin field residual hook
//!
//! Fail-closed: not full GLAJetCargoPlane pathfinder / preferred-height locomotor.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::game_logic::special_power_strikes::{
    ANTHRAX_BOMB_IMPACT_DAMAGE, ANTHRAX_BOMB_IMPACT_RADIUS,
};

/// Retail DeliverPayload Transport residual.
pub const ANTHRAX_TRANSPORT: &str = "GLAJetCargoPlane";
/// Retail Payload residual.
pub const ANTHRAX_BOMB_OBJECT: &str = "AnthraxBomb";
/// Retail Gamma Payload residual.
pub const ANTHRAX_BOMB_GAMMA_OBJECT: &str = "AnthraxBombGamma";
/// Retail DeliveryDistance residual.
pub const ANTHRAX_DELIVERY_DISTANCE: f32 = 140.0;
/// Retail SUPERWEAPON_AnthraxBomb DeliveryDecalRadius residual.
pub const ANTHRAX_DELIVERY_DECAL_RADIUS: f32 = 200.0;
/// Retail DeliverPayload DropOffset residual (C++ X/Y/Z, Z-up).
pub const ANTHRAX_DROP_OFFSET: (f32, f32, f32) = (0.0, 0.0, 0.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AnthraxBombPayloadTier {
    #[default]
    Base,
    Gamma,
}

impl AnthraxBombPayloadTier {
    pub fn bomb(self) -> &'static str {
        match self {
            AnthraxBombPayloadTier::Base => ANTHRAX_BOMB_OBJECT,
            AnthraxBombPayloadTier::Gamma => ANTHRAX_BOMB_GAMMA_OBJECT,
        }
    }

    /// Leftover SUPERWEAPON_AnthraxBomb / AnthraxBombGamma payload.
    pub fn from_ocl(ocl: &str) -> Self {
        let n = ocl.to_ascii_lowercase();
        if n.contains("anthraxbombgamma") {
            AnthraxBombPayloadTier::Gamma
        } else {
            AnthraxBombPayloadTier::Base
        }
    }

    pub fn ocl(self) -> &'static str {
        use crate::game_logic::host_ocl_special_power::{ANTHRAX_BOMB_GAMMA_OCL, ANTHRAX_BOMB_OCL};
        match self {
            AnthraxBombPayloadTier::Base => ANTHRAX_BOMB_OCL,
            AnthraxBombPayloadTier::Gamma => ANTHRAX_BOMB_GAMMA_OCL,
        }
    }

    /// C++ FireOCL CreateObject for the impact puddle.
    pub fn toxin_object(self) -> &'static str {
        use crate::game_logic::special_power_strikes::{
            ANTHRAX_TOXIN_OBJECT_NAME, ANTHRAX_TOXIN_OBJECT_NAME_GAMMA,
        };
        match self {
            AnthraxBombPayloadTier::Base => ANTHRAX_TOXIN_OBJECT_NAME,
            AnthraxBombPayloadTier::Gamma => ANTHRAX_TOXIN_OBJECT_NAME_GAMMA,
        }
    }

    /// Palace `Chem_Upgrade_GLAAnthraxGamma` / `SUPERWEAPON_AnthraxBombGamma`.
    pub fn from_player_upgrade_names<'a, I>(names: I) -> Self
    where
        I: IntoIterator<Item = &'a str>,
    {
        use crate::game_logic::host_toxin_tractor::is_anthrax_gamma_upgrade_name;
        for name in names {
            if is_anthrax_gamma_upgrade_name(name) {
                return AnthraxBombPayloadTier::Gamma;
            }
            let n = name.to_ascii_lowercase();
            if n.contains("anthraxbombgamma") {
                return AnthraxBombPayloadTier::Gamma;
            }
        }
        AnthraxBombPayloadTier::Base
    }
}

/// C++ contained payload exits at the transport pose + DropOffset (host Y-up).
pub fn anthrax_payload_drop_pos(plane_pos: Vec3) -> Vec3 {
    Vec3::new(
        plane_pos.x + ANTHRAX_DROP_OFFSET.0,
        plane_pos.y + ANTHRAX_DROP_OFFSET.2,
        plane_pos.z + ANTHRAX_DROP_OFFSET.1,
    )
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostAnthraxBombFlightRegistry {
    pub transports_spawned: u32,
    pub bombs_dropped: u32,
    pub detonations: u32,
    pub toxin_fields_spawned: u32,
}

impl HostAnthraxBombFlightRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn record_transport(&mut self) {
        self.transports_spawned = self.transports_spawned.saturating_add(1);
    }

    pub fn record_drop(&mut self) {
        self.bombs_dropped = self.bombs_dropped.saturating_add(1);
    }

    pub fn record_detonation(&mut self) {
        self.detonations = self.detonations.saturating_add(1);
    }

    pub fn record_toxin_field(&mut self) {
        self.toxin_fields_spawned = self.toxin_fields_spawned.saturating_add(1);
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamma_command_center_resolves_gamma_payload() {
        use crate::game_logic::host_ocl_special_power::{
            ANTHRAX_BOMB_GAMMA_OCL, ANTHRAX_BOMB_OCL, resolve_anthrax_bomb_ocl,
        };
        assert_eq!(
            AnthraxBombPayloadTier::from_ocl(ANTHRAX_BOMB_GAMMA_OCL),
            AnthraxBombPayloadTier::Gamma
        );
        assert_eq!(
            AnthraxBombPayloadTier::from_ocl(ANTHRAX_BOMB_OCL),
            AnthraxBombPayloadTier::Base
        );
        assert_eq!(
            resolve_anthrax_bomb_ocl("Chem_GLACommandCenter", [] as [&str; 0]),
            ANTHRAX_BOMB_GAMMA_OCL
        );
    }

    #[test]
    fn delivery_band_is_full_140_not_half() {
        use crate::game_logic::host_deliver_payload::{CargoDelivery, CargoPayload};
        let launch = Vec3::new(0.0, 150.0, 0.0);
        let target = Vec3::new(200.0, 0.0, 0.0);
        for (x, drops) in [(60.0, true), (70.0, true), (59.0, false)] {
            let mut cargo = CargoDelivery::start(
                launch, target, Vec3::ZERO, Vec3::splat(500.0),
                CargoPayload::Anthrax(AnthraxBombPayloadTier::Base),
            );
            assert_eq!(cargo.advance(Vec3::new(x, 150.0, 0.0)).drop_payload, drops);
        }
        let plane = Vec3::new(60.0, 150.0, 0.0);
        let drop = anthrax_payload_drop_pos(plane);
        assert!((drop - plane).length() < 0.01);
        assert_ne!(drop.x, target.x);
    }

    #[test]
    fn gamma_tier_from_palace_upgrade_names() {
        assert_eq!(
            AnthraxBombPayloadTier::from_player_upgrade_names(["Upgrade_GLAAnthraxBeta"]),
            AnthraxBombPayloadTier::Base
        );
        assert_eq!(
            AnthraxBombPayloadTier::from_player_upgrade_names([
                "Upgrade_GLAAnthraxBeta",
                "Chem_Upgrade_GLAAnthraxGamma",
            ]),
            AnthraxBombPayloadTier::Gamma
        );
        assert_eq!(
            AnthraxBombPayloadTier::Gamma.toxin_object(),
            "PoisonFieldAnthraxGammaBomb"
        );
        assert_eq!(
            AnthraxBombPayloadTier::Base.toxin_object(),
            "PoisonFieldAnthraxBomb"
        );
        assert_eq!(
            AnthraxBombPayloadTier::from_ocl("SUPERWEAPON_AnthraxBombGamma"),
            AnthraxBombPayloadTier::Gamma
        );
        assert_eq!(
            AnthraxBombPayloadTier::Gamma.ocl(),
            "SUPERWEAPON_AnthraxBombGamma"
        );
    }
}
