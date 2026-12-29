//! Shared live-object construction for residual radiation/poison contamination fields.
use super::super::*;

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
            template.body.armor_sets.push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some(crate::game_logic::armor::HAZARDOUS_MATERIAL_ARMOR.to_string()),
                damage_fx: None,
            });
            self.definitions.templates.insert(template_name.to_string(), template);
        }

        let object_id = self.create_object_with_script_effects(
            template_name,
            team,
            position,
            None,
            effects,
        )?;
        if let Some(object) = self.objects.get_mut(&object_id) {
            match kind {
                ContaminationFieldObjectKind::Radiation => {
                    object.effects.area_effect.nuke_radiation_field = true;
                    object.effects.area_effect.nuke_radiation_field_expires_frame = Some(expires_frame);
                }
                ContaminationFieldObjectKind::Toxin => {
                    object.effects.area_effect.anthrax_toxin_field = true;
                    object.effects.area_effect.anthrax_toxin_field_expires_frame = Some(expires_frame);
                }
            }
            object.note_producer(producer);
            if let Some(native) = &object.life.native_lifecycle {
                let deadline = native.first_lifetime_deadline();
                match kind {
                    ContaminationFieldObjectKind::Radiation => {
                        object.effects.area_effect.nuke_radiation_field_expires_frame = deadline;
                    }
                    ContaminationFieldObjectKind::Toxin => {
                        object.effects.area_effect.anthrax_toxin_field_expires_frame = deadline;
                    }
                }
            } else {
                object.life.demise.lifetime_update = Some(generals_sim::object::lifetime::LifetimeTimer {
                    expire_at_frame: expires_frame,
                    active: true,
                });
            }
        }
        Some(object_id)
    }
}
