//! C++ PhysicsUpdate::checkForOverlapCollision: bounded caller phases around
//! synchronous attemptDamage. Only the continuation crosses an Object loan.
use super::super::*;

#[derive(Debug, Clone, Copy)]
pub(in crate::game_logic) enum OverlapCrushResume {
    Start,
    AfterInitialContact,
    AfterFullCrush {
        #[cfg(test)]
        crusher_xz: (f32, f32),
    },
}
impl OverlapCrushResume {
    pub(in crate::game_logic) fn has_started(self) -> bool {
        !matches!(self, Self::Start)
    }
}
#[derive(Debug, Clone, Copy)]
pub(in crate::game_logic) struct OverlapCrushDamage {
    pub victim: ObjectId,
    pub source: Option<ObjectId>,
    pub amount: f32,
    pub damage_type: crate::game_logic::combat::DamageType,
    pub death_type: crate::game_logic::host_usa_pilot::HostDeathType,
}
impl OverlapCrushDamage {
    fn new(source: ObjectId, victim: ObjectId, amount: f32) -> Self {
        Self {
            victim,
            source: Some(source),
            amount,
            damage_type: crate::game_logic::combat::DamageType::Crush,
            death_type: crate::game_logic::host_usa_pilot::HostDeathType::Crushed,
        }
    }
}
pub(in crate::game_logic) enum OverlapCrushStep {
    Complete(bool),
    Damage {
        request: OverlapCrushDamage,
        resume: OverlapCrushResume,
    },
}

impl Object {
    pub(in crate::game_logic) fn step_overlap_crush(
        &mut self,
        other: &mut Object,
        is_ally: bool,
        other_sees_self_as_ally: bool,
        resume: OverlapCrushResume,
    ) -> OverlapCrushStep {
        use crate::game_logic::host_partition_collision_physics_residual::{
            CrushTarget, PHYSICS_HUGE_DAMAGE_AMOUNT, past_crush_point,
        };
        match resume {
            OverlapCrushResume::AfterFullCrush { .. } => return OverlapCrushStep::Complete(true),
            OverlapCrushResume::Start => {
                self.ensure_crush_levels();
                other.ensure_crush_levels();
                if self.velocity_is_very_small() {
                    return OverlapCrushStep::Complete(false);
                }
                // C++ PhysicsUpdate.cpp:1431-1433 runs each direction through
                // the crusher's own canCrushOrSquish, and Object.cpp:1096-1101
                // reads the crusher's own view of the victim ("order matters").
                // Undetected defectors are asymmetric: the reverse direction
                // must use other's view of self, not reuse self's result.
                let self_crushing_other = self.can_crush_only(other, is_ally);
                let self_being_crushed = other.can_crush_only(self, other_sees_self_as_ally);
                if self_crushing_other && self_being_crushed {
                    return OverlapCrushStep::Complete(false);
                }
                if self_being_crushed {
                    return OverlapCrushStep::Complete(true); // passive overlap
                }
                if !self_crushing_other {
                    return OverlapCrushStep::Complete(false);
                }
                // add overlap
                let oid = other.id;
                let first = !self.was_previously_overlapped(oid)
                    && !self.is_currently_overlapped(oid);
                self.add_physics_overlap(oid);
                if first {
                    // 0-amount crush damage residual (DamageFX trigger only).
                    return OverlapCrushStep::Damage {
                        request: OverlapCrushDamage::new(self.id, other.id, 0.0),
                        resume: OverlapCrushResume::AfterInitialContact,
                    };
                }
            }
            OverlapCrushResume::AfterInitialContact => {}
        }
        // Every value below is read AFTER the zero-amount callback completes.
        if other.active_body_ledger.front_crushed && other.active_body_ledger.back_crushed {
            return OverlapCrushStep::Complete(true);
        }
        let us = self.get_position();
        let them = other.get_position();
        // C++ PhysicsUpdate.cpp:1488 — crush ray is unit facing, not velocity.
        let (dx_f, dz_f) = self.unit_direction_xz();
        // C++ getGeometryInfo().getMajorRadius() / 2 (PhysicsUpdate.cpp:1490).
        let geom = &(*other.geometry_info());
        let major = if geom.authored {
            geom.major_radius
        } else {
            other.display.selection_radius.max(1.0)
        };
        let offset = major / 2.0;
        let crushee_facing = other.unit_direction_xz();
        let target = {
            use crate::game_logic::host_partition_collision_physics_residual::select_crush_target_by_perp;
            select_crush_target_by_perp(
                other.active_body_ledger.front_crushed,
                other.active_body_ledger.back_crushed,
                (us.x, us.z),
                (them.x, them.z),
                (dx_f, dz_f),
                crushee_facing,
                offset,
            )
        };
        if target == CrushTarget::NoCrush {
            return OverlapCrushStep::Complete(true);
        }
        let point = match target {
            CrushTarget::FrontEndCrush => (
                them.x + crushee_facing.0 * offset,
                them.z + crushee_facing.1 * offset,
            ),
            CrushTarget::BackEndCrush => (
                them.x - crushee_facing.0 * offset,
                them.z - crushee_facing.1 * offset,
            ),
            CrushTarget::TotalCrush | CrushTarget::NoCrush => (them.x, them.z),
        };
        if past_crush_point((us.x, us.z), point, (dx_f, dz_f), offset) {
            // C++ applies HUGE crush damage only. CrushDie::onDie writes
            // FRONT/BACK/TOTAL from the previous (usually unset) flags.
            #[cfg(test)]
            let crusher_xz = (us.x, us.z);
            return OverlapCrushStep::Damage {
                request: OverlapCrushDamage::new(
                    self.id,
                    other.id,
                    PHYSICS_HUGE_DAMAGE_AMOUNT,
                ),
                resume: OverlapCrushResume::AfterFullCrush {
                    #[cfg(test)]
                    crusher_xz,
                },
            };
        }
        OverlapCrushStep::Complete(true)
    }
}

impl Object {
    #[cfg(test)]
    pub(super) fn finish_standalone_crush_damage(&mut self, resume: OverlapCrushResume) {
        let crusher_xz = match resume {
            OverlapCrushResume::AfterFullCrush { crusher_xz } => crusher_xz,
            _ => return,
        };
        if self.status.death_type != crate::game_logic::host_usa_pilot::HostDeathType::Crushed {
            return;
        }
        self.fire_crush_die_from_crusher(Some(crusher_xz));
        if let Some(declarations) = self.thing().template.modules.native_die_declarations.as_ref() {
            let slots: Vec<_> = declarations
                .iter()
                .filter(|declaration| {
                    matches!(
                        declaration.kind,
                        crate::game_logic::native_die_definition::NativeDieKind::Crush
                    ) && declaration.allows(self, self.status.death_type)
                })
                .map(|declaration| declaration.source_index)
                .collect();
            self.life.native_die_runtime.completed.extend(slots);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_standalone_crush_does_not_acknowledge_stale_death_type() {
        let mut crusher = Object::new(
            ThingTemplate::new("ReceiptCrusher"),
            ObjectId(98101),
            Team::USA,
        );
        crusher.motion.collision.crusher_level = 2;
        crusher.movement.velocity = glam::Vec3::new(5.0, 0.0, 0.0);
        crusher.set_position(glam::Vec3::new(15.0, 0.0, 0.2));
        let mut template = ThingTemplate::new("ReceiptVictim");
        template.add_kind_of(KindOf::Vehicle);
        template.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Box,
            is_small: true,
            height: 8.0,
            major_radius: 6.0,
            minor_radius: 4.0,
            authored: true,
        };
        template.modules.native_die_declarations = Some(
            crate::game_logic::native_die_definition::bind(&[
                crate::assets::ini_parser::BehaviorModuleDefinition {
                    class_name: "CrushDie".into(),
                    module_tag: Some("CrushReceipt".into()),
                    attributes: Default::default(),
                },
            ])
            .into_boxed_slice(),
        );
        let mut victim = Object::new(template, ObjectId(98102), Team::Neutral);
        victim.motion.collision.crushable_level = 1;
        victim.display.selection_radius = 10.0;
        victim.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        victim.set_indestructible(true);
        victim.status.death_type = crate::game_logic::host_usa_pilot::HostDeathType::Crushed;
        let mut events = crate::game_logic::HostHealthEvents::default();
        assert!(crusher.check_for_overlap_collision(0, &mut victim, false, &mut events));
        assert!(victim.active_body_ledger.health.current > 0.0);
        assert!(!victim.active_body_ledger.front_crushed && !victim.active_body_ledger.back_crushed);
        assert!(victim.life.native_die_runtime.completed.is_empty());
    }
}
