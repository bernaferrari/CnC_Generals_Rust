//! A flight can release or destroy payloads during the carrier's position
//! callbacks. Keep the first scan only when no carrier can change the roster.
use crate::game_logic::{GameLogic, Object, ObjectId};

pub(super) struct DeliveryPayloads<P> {
    mask: u64,
    is_payload: P,
    ids: Vec<ObjectId>,
    refresh: bool,
}

impl GameLogic {
    pub(super) fn collect_delivery_flight_objects<P: Fn(&Object) -> bool>(
        &self,
        mask: u64,
        is_transport: impl Fn(&Object) -> bool,
        is_payload: P,
    ) -> (Vec<ObjectId>, DeliveryPayloads<P>) {
        let mut transports = Vec::new();
        let mut ids = Vec::new();
        for (&id, object) in self.objects.candidates(mask) {
            if is_transport(object) && object.is_alive() {
                transports.push(id);
            } else if transports.is_empty() && is_payload(object) && object.is_alive() {
                ids.push(id);
            }
        }
        let refresh = !transports.is_empty();
        (
            transports,
            DeliveryPayloads {
                mask,
                is_payload,
                ids,
                refresh,
            },
        )
    }
}

impl<P: Fn(&Object) -> bool> DeliveryPayloads<P> {
    pub(super) fn after_release(mut self, world: &GameLogic) -> Vec<ObjectId> {
        if self.refresh {
            self.ids.clear();
            self.ids.extend(
                world
                    .objects
                    .candidates(self.mask)
                    .filter(|(_, object)| (self.is_payload)(object) && object.is_alive())
                    .map(|(&id, _)| id),
            );
        }
        self.ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_deliver_payload::{CargoDelivery, CargoPayload};
    use crate::game_logic::{SpawnedPayloadKind, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn emp_delivery_sees_new_payloads_and_skips_retired_ones_in_registration_order() {
        let mut world = GameLogic::new();
        let mask = GameLogic::BIT_EMP_FLIGHT;
        let unit = |id| {
            let mut template = ThingTemplate::new("Delivery");
            template.set_health(100.);
            Object::new(template, ObjectId(id), Team::China)
        };
        let bomb = |id| {
            let mut payload = unit(id);
            payload.release_payload(SpawnedPayloadKind::EmpPulseBomb, Vec3::ZERO, Vec3::ZERO);
            payload
        };
        let scan = |world: &GameLogic| {
            world.collect_delivery_flight_objects(
                mask,
                |o| matches!(o.cargo_payload(), Some(CargoPayload::EmpPulse { .. })),
                |o| o.effects.payload.emp_pulse_bomb,
            )
        };
        world.objects.insert(ObjectId(1), unit(1));
        assert_eq!(world.objects.active_mask() & mask, 0);
        let mut plane = unit(2);
        plane.aircraft.flights.cargo_delivery = Some(Box::new(CargoDelivery::start(
            Vec3::X * 90.,
            Vec3::X * 100.,
            Vec3::ZERO,
            Vec3::splat(500.),
            CargoPayload::EmpPulse {
                player_id: 1,
                caster_id: 1,
            },
        )));
        world.objects.insert(plane.id, plane);
        assert_eq!(world.objects.active_mask() & mask, mask);
        world.objects.insert(ObjectId(3), bomb(3));
        world.objects.insert(ObjectId(4), bomb(4));
        let (transports, payloads) = scan(&world);
        assert_eq!(transports, [ObjectId(2)]);
        world.objects.remove(&ObjectId(2));
        world.objects.remove(&ObjectId(4));
        world.objects.insert(ObjectId(5), bomb(5));
        let expected = [ObjectId(5), ObjectId(3)];
        assert_eq!(payloads.after_release(&world), expected);
        assert_eq!(world.objects.active_mask() & mask, mask);
        let (transports, payloads) = scan(&world);
        assert!(transports.is_empty());
        assert_eq!(payloads.after_release(&world), expected);
        for id in expected {
            world.objects.remove(&id);
        }
        assert_eq!(world.objects.active_mask() & mask, 0);
    }
}
