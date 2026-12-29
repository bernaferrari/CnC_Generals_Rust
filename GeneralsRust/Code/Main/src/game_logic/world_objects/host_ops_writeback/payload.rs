//! Shared release rules for scripted spawns and live delivery aircraft.
use crate::game_logic::{Object, SpawnedPayloadKind};
use glam::Vec3;

impl Object {
    /// The caller owns producer attribution and lifetime checks. Relative drop
    /// speeds and the carrier's last step are authored as distance per tick.
    pub(in crate::game_logic) fn release_payload(
        &mut self,
        kind: SpawnedPayloadKind,
        target: Vec3,
        carrier_step: Vec3,
    ) {
        use SpawnedPayloadKind::*;
        let parachuting = matches!(kind, ParadropParachute);
        let step = match kind {
            DaisyCutter { moab_template } => {
                self.effects.payload.daisy_cutter_bomb = true;
                if let Some(name) = moab_template {
                    self.identity.template_name = name;
                }
                Vec3::NEG_Y * 16.
            }
            AnthraxBomb => {
                self.effects.payload.anthrax_bomb_payload = true;
                carrier_step.with_y(-14.)
            }
            ClusterMinesBomb => {
                self.effects.payload.cluster_mines_bomb = true;
                carrier_step.with_y(-14.)
            }
            EmpPulseBomb => {
                self.effects.payload.emp_pulse_bomb = true;
                Vec3::NEG_Y * 14.
            }
            A10StrikeMissile => {
                self.effects.payload.a10_strike_missile = true;
                crate::game_logic::host_a10_strike_drop_log::a10_missile_fire_velocity(
                    self.get_position(),
                    target,
                    carrier_step,
                )
            }
            ArtilleryBarrageShell => {
                self.release_artillery_shell();
                self.set_smart_bomb_target(target);
                return;
            }
            CarpetBomb => {
                self.effects.payload.carpet_bomb_payload = true;
                Vec3::NEG_Y * 15.
            }
            LeafletContainer => {
                self.effects.payload.leaflet_container = true;
                Vec3::NEG_Y * 12.
            }
            ParadropParachute => {
                self.effects.payload.paradrop_parachute = true;
                Vec3::NEG_Y * 8.
            }
        };
        self.set_velocity_per_tick(step);
        self.set_smart_bomb_target(target);
        if parachuting {
            self.apply_eject_parachuting();
        }
    }

    pub(in crate::game_logic) fn release_artillery_shell(&mut self) {
        self.effects.payload.artillery_barrage_shell = true;
        self.set_velocity_per_tick(Vec3::NEG_Y * 18.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team, ThingTemplate};
    use generals_sim::time::LOGIC_FRAMES_PER_SECOND;

    #[test]
    fn payloads_inherit_only_the_authored_axes_and_store_speed_per_second() {
        use SpawnedPayloadKind::*;
        let carrier = Vec3::new(4., 2., -6.);
        for (kind, expected) in [
            (AnthraxBomb, carrier.with_y(-14.)),
            (ClusterMinesBomb, carrier.with_y(-14.)),
            (EmpPulseBomb, Vec3::NEG_Y * 14.),
            (ParadropParachute, Vec3::NEG_Y * 8.),
            (CarpetBomb, Vec3::NEG_Y * 15.),
            (ArtilleryBarrageShell, Vec3::NEG_Y * 18.),
            (LeafletContainer, Vec3::NEG_Y * 12.),
        ] {
            let mut o = Object::new(ThingTemplate::new("Payload"), ObjectId(1), Team::USA);
            let chute = matches!(kind, ParadropParachute);
            o.release_payload(kind, Vec3::ZERO, carrier);
            assert_eq!(o.physical_velocity(), expected * LOGIC_FRAMES_PER_SECOND);
            assert_eq!(o.velocity_per_tick(), expected);
            assert_eq!(o.effects.payload.paradrop_parachute, chute);
            assert_eq!(o.status.airborne_target, chute);
        }
    }
}
