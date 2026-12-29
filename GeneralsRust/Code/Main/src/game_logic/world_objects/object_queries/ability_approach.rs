//! Eligibility for targeted abilities is shared by command planning,
//! execution, and contact with a target that may have changed in transit.
use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, PendingSpecialAbility};

impl Object {
    /// Resolve the live weapon set. An upgrade, a rider change, or a kit
    /// swap can change which unit in a mixed selection can take the shot.
    pub(crate) fn pilot_snipe_range(&self) -> Option<f32> {
        (0..3)
            .filter(|&slot| {
                self.borrow_selected_native_weapon_rule(slot)
                    .is_some_and(|rule| {
                        rule.damage_type == generals_sim::damage::DamageType::KillPilot
                    })
            })
            .filter_map(|slot| self.armament.slot(slot).map(|weapon| weapon.range))
            .filter(|range| range.is_finite() && *range > 0.0)
            .max_by(f32::total_cmp)
    }
}

impl GameLogic {
    /// Resolve facts shared by the whole selection once, then admit each actor
    /// separately. Abilities that act on allies or neutral cars are explicit.
    pub(crate) fn approach_target(&self, ability: PendingSpecialAbility) -> Option<&Object> {
        use crate::game_logic::host_hero_abilities as hero;
        use PendingSpecialAbility::*;
        let target = self.host_object(ability.target_id())?;
        if !target.is_alive() || target.status.destroyed {
            return None;
        }
        let ground_vehicle = target.is_kind_of(KindOf::Vehicle)
            && !target.is_kind_of(KindOf::Aircraft)
            && !target.status.airborne_target;
        let valid = match ability {
            Hijack { .. } => true, // can_hijack_vehicle owns the full target check.
            Sabotage { .. } | PlantBoobyTrap { .. } => target.is_kind_of(KindOf::Structure),
            CarBomb { .. } => {
                ground_vehicle && !crate::game_logic::host_car_bomb::carbomb_target_rejected(target)
            }
            SnipeVehicle { .. } => ground_vehicle && !target.is_unmanned(),
            PlantRemoteDemoCharge { .. } | PlantTimedDemoCharge { .. } => {
                hero::charge_plant_target_ok(
                    target.is_alive(),
                    target.is_kind_of(KindOf::Bridge),
                    target.is_kind_of(KindOf::BridgeTower),
                    target.is_kind_of(KindOf::Structure),
                    ground_vehicle,
                )
            }
            StealCashHack { .. } => {
                target.is_kind_of(KindOf::Structure)
                    && !target.status.under_construction
                    && hero::is_cash_hack_target(
                        &target.identity.template_name,
                        target.is_kind_of(KindOf::SupplyCenter),
                        target.is_kind_of(KindOf::FSSupplyCenter),
                        target.is_kind_of(KindOf::FSBlackMarket),
                        target.is_kind_of(KindOf::FSSupplyDropzone),
                    )
            }
            DisableVehicleHack { .. } => ground_vehicle && !target.is_unmanned(),
            DisguiseAsVehicle { .. } => {
                crate::game_logic::host_bomb_truck_disguise::is_legal_disguise_target(
                    target.is_alive(),
                    target.is_kind_of(KindOf::Vehicle),
                    target.is_kind_of(KindOf::Aircraft) || target.status.airborne_target,
                    target.is_kind_of(KindOf::Boat),
                    target.is_kind_of(KindOf::CliffJumper),
                    target.has_authored_railroad_behavior(),
                    target.status.disguised,
                )
            }
            // Building disable and location bombs have their own movement channels.
            HackerDisableBuilding { .. } | HelixNapalmBomb { .. } => false,
        };
        valid.then_some(target)
    }

    pub(crate) fn approach_actor(&self, id: ObjectId, ability: PendingSpecialAbility) -> bool {
        use crate::game_logic::Role;
        use PendingSpecialAbility::*;
        use game_engine::common::game_common::Relationship;
        let Some(unit) = self.host_object(id) else {
            return false;
        };
        let Some(target) = self.host_object(ability.target_id()) else {
            return false;
        };
        if id == target.id || !unit.is_alive() || !unit.can_move() || unit.refuses_ai_orders() {
            return false;
        }
        match ability {
            Hijack { .. } => self.can_hijack_vehicle(id, target),
            Sabotage { .. } => self.saboteur_can_issue_against(unit, target),
            CarBomb { .. } => unit.plays(Role::Terrorist),
            StealCashHack { .. } | DisableVehicleHack { .. } => {
                unit.plays(Role::BlackLotus) && self.ability_target_is_enemy(id, target.id)
            }
            SnipeVehicle { .. } => {
                unit.pilot_snipe_range().is_some() && self.ability_target_is_enemy(id, target.id)
            }
            PlantTimedDemoCharge { .. } | PlantRemoteDemoCharge { .. } => {
                let template = &unit.thing().template;
                let charge = if matches!(ability, PlantTimedDemoCharge { .. }) {
                    template.charge_plant_ability_for_timed()
                } else {
                    template.charge_plant_ability_for_remote()
                };
                charge.is_some() && self.ability_target_is_enemy(id, target.id)
            }
            PlantBoobyTrap { .. } => {
                self.object_may_plant_booby_trap(id)
                    && match (unit.owner_player_id, target.owner_player_id) {
                        (Some(_), Some(_)) => {
                            self.object_relationship(unit, target) != Relationship::Enemies
                        }
                        _ => true,
                    }
            }
            DisguiseAsVehicle { .. } => unit.stealth_can_disguise(),
            HackerDisableBuilding { .. } | HelixNapalmBomb { .. } => false,
        }
    }

    pub(crate) fn can_approach_for_ability(
        &self,
        id: ObjectId,
        ability: PendingSpecialAbility,
    ) -> bool {
        self.approach_target(ability).is_some() && self.approach_actor(id, ability)
    }
}
