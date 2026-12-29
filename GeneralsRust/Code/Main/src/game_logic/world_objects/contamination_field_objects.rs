//! Live field objects and damage ticks for persistent radiation and poison.
use super::super::*;
use crate::game_logic::host_contamination::{
    FieldTarget, FieldTargets, RadiationProfile, RadiationTick, RadiationZone, plan_radiation_ticks,
};
use crate::game_logic::{host_nuclear_tanks as tanks, host_nuke_cannon as cannon};

/// Contamination field object family, selecting the receiving cleanup/expiry flags.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ContaminationFieldObjectKind {
    Radiation,
    Toxin,
}

impl GameLogic {
    /// Create the live OCL field object that retail FireWeaponUpdate uses as the
    /// damage source, and bind its producer/lifetime before the first field tick.
    pub(crate) fn spawn_contamination_field_object_with_effects(
        &mut self,
        kind: ContaminationFieldObjectKind,
        template_name: &str,
        team: Team,
        position: Vec3,
        producer: ObjectId,
        expires_frame: u32,
        max_health: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        if !self.definitions.templates.contains_key(template_name) {
            let mut template = ThingTemplate::new(template_name);
            template
                .add_kind_of(KindOf::Immobile)
                .add_kind_of(KindOf::CleanupHazard)
                .add_kind_of(KindOf::Inert)
                .add_kind_of(KindOf::NoCollide)
                .set_health(max_health)
                .set_cost(0, 0);
            template
                .body
                .armor_sets
                .push(crate::game_logic::HostArmorSet {
                    conditions: 0,
                    armor: Some(crate::game_logic::armor::HAZARDOUS_MATERIAL_ARMOR.to_string()),
                    damage_fx: None,
                });
            self.definitions
                .templates
                .insert(template_name.to_string(), template);
        }

        let object_id =
            self.create_object_with_script_effects(template_name, team, position, None, effects)?;
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.note_producer(producer);
            let deadline = if let Some(native) = &object.life.native_lifecycle {
                native.first_lifetime_deadline()
            } else {
                object.life.demise.lifetime_update =
                    Some(generals_sim::object::lifetime::LifetimeTimer {
                        expire_at_frame: expires_frame,
                        active: true,
                    });
                Some(expires_frame)
            };
            let area = &mut object.effects.area_effect;
            match kind {
                ContaminationFieldObjectKind::Radiation => {
                    area.nuke_radiation_field = true;
                    area.nuke_radiation_field_expires_frame = deadline;
                }
                ContaminationFieldObjectKind::Toxin => {
                    area.anthrax_toxin_field = true;
                    area.anthrax_toxin_field_expires_frame = deadline;
                }
            }
        }
        Some(object_id)
    }
}

#[derive(Clone, Copy)]
pub(in crate::game_logic) enum RadiationField {
    Small,
    Medium,
}

impl RadiationField {
    fn profile(self) -> RadiationProfile {
        match self {
            Self::Small => tanks::SMALL_RADIATION,
            Self::Medium => cannon::MEDIUM_RADIATION,
        }
    }

    fn zones(self, world: &GameLogic) -> &[RadiationZone] {
        match self {
            Self::Small => world.weapons.bombs.nuclear_tanks.active_zones(),
            Self::Medium => world
                .weapons
                .contamination
                .nuke_cannon_registry
                .active_zones(),
        }
    }

    fn bind_pending(
        self,
        world: &mut GameLogic,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let profile = self.profile();
        let pending: Vec<_> = self
            .zones(world)
            .iter()
            .filter(|zone| zone.object_id.is_none())
            .map(|z| {
                (
                    z.id,
                    z.source_object,
                    z.source_team,
                    z.position,
                    z.expires_frame,
                )
            })
            .collect();
        for (id, producer, team, position, expiry) in pending {
            let Some(object) = world.spawn_contamination_field_object_with_effects(
                ContaminationFieldObjectKind::Radiation,
                profile.template,
                team,
                position,
                producer,
                expiry,
                profile.max_health,
                effects,
            ) else {
                continue;
            };
            match self {
                Self::Small => world
                    .weapons
                    .bombs
                    .nuclear_tanks
                    .bind_radiation_object(id, object),
                Self::Medium => world
                    .weapons
                    .contamination
                    .nuke_cannon_registry
                    .bind_radiation_object(id, object),
            };
        }
    }
}

impl GameLogic {
    pub(in crate::game_logic) fn contamination_targets(&self) -> FieldTargets {
        FieldTargets::Spheres(
            self.objects
                .registered()
                .filter(|(_, obj)| obj.is_alive() && !obj.is_significantly_above_terrain())
                .map(|(&id, obj)| {
                    let geometry = obj.geometry_info();
                    FieldTarget {
                        id,
                        center: obj.get_position() + Vec3::Y * geometry.center_height(),
                        radius: geometry.bounding_sphere_radius(),
                    }
                })
                .collect(),
        )
    }

    pub(in crate::game_logic) fn update_radiation_fields(
        &mut self,
        field: RadiationField,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if field.zones(self).is_empty() {
            return Ok(());
        }
        field.bind_pending(self, effects);
        let frame = self.timing.frame;
        let enhanced = self.rules.motion_rules.enhanced();
        let mut plans = plan_radiation_ticks(field.zones(self), frame, || {
            // Enhanced rules deposit fallout in the ground instead of damaging objects directly.
            if enhanced {
                FieldTargets::Spheres(Vec::new())
            } else {
                self.contamination_targets()
            }
        });
        if matches!(field, RadiationField::Medium) {
            plans.sort_by_key(|plan| plan.zone_id);
        }

        for plan in plans {
            self.apply_radiation_tick(field, plan, frame, enhanced, effects)?;
        }
        match field {
            RadiationField::Small => self.weapons.bombs.nuclear_tanks.prune_expired(frame),
            RadiationField::Medium => self
                .weapons
                .contamination
                .nuke_cannon_registry
                .prune_expired(frame),
        }
        Ok(())
    }

    fn apply_radiation_tick(
        &mut self,
        field: RadiationField,
        plan: RadiationTick,
        frame: u32,
        enhanced: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if enhanced {
            let profile = field.profile();
            self.surface_impact(
                plan.position,
                profile.radius,
                crate::game_logic::combat::DamageType::Radiation,
                profile.damage,
                false,
                crate::game_logic::landscape::claim(plan.source_object, plan.source_team),
            );
        }
        let mut total_damage = 0.0;
        let mut applications = 0;
        let mut destroyed = 0;
        for target in plan.victims {
            let Some(killed) = self.apply_owned_radiation_field_tick(
                target,
                plan.damage,
                plan.source_object,
                plan.source_team,
                effects,
            )?
            else {
                continue;
            };
            total_damage += plan.damage;
            applications += 1;
            destroyed += u32::from(killed);
        }
        match field {
            RadiationField::Small => self.weapons.bombs.nuclear_tanks.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            ),
            RadiationField::Medium => self
                .weapons
                .contamination
                .nuke_cannon_registry
                .record_tick_complete(plan.zone_id, total_damage, applications, destroyed, frame),
        }
        Ok(())
    }
}
