//! Receiving field expiry, distinct C++ DeletionUpdate and LifetimeUpdate.
//! Existing field call sites retain their phase; callbacks run while installed.
use super::super::*;
use crate::game_logic::native_lifecycle::NativeLifecycleState;

#[derive(Clone, Copy)]
enum FieldLifetime {
    Fire,
    Toxin,
    Radiation,
}

impl FieldLifetime {
    fn is_due(self, object: &Object, frame: u32) -> bool {
        let field = match self {
            Self::Fire => object.effects.area_effect.inferno_fire_field,
            Self::Toxin => object.effects.area_effect.anthrax_toxin_field,
            Self::Radiation => object.effects.area_effect.nuke_radiation_field,
        };
        if !field {
            return false;
        }
        if let Some(native) = &object.life.native_lifecycle {
            return native.states.iter().any(|state| match (self, state) {
                (Self::Fire, NativeLifecycleState::Deletion { die_frame, active })
                | (
                    Self::Toxin | Self::Radiation,
                    NativeLifecycleState::Lifetime { die_frame, active },
                ) => *active && die_frame.frame() <= frame,
                _ => false,
            });
        }
        match self {
            Self::Fire => object
                .effects.area_effect
                .inferno_fire_field_expires_frame
                .is_some_and(|deadline| deadline <= frame),
            // A contamination field's timestamp is a projection of its timer.
            // Missing or spent timers must stay asleep.
            Self::Toxin | Self::Radiation => object.life.demise.lifetime_update.as_ref().is_some_and(|timer| {
                timer.active && timer.expire_at_frame != 0 && timer.expire_at_frame <= frame
            }),
        }
    }

    fn consume_projection(self, object: &mut Object) {
        match self {
            Self::Fire => object.effects.area_effect.inferno_fire_field_expires_frame = None,
            Self::Toxin => object.effects.area_effect.anthrax_toxin_field_expires_frame = None,
            Self::Radiation => object.effects.area_effect.nuke_radiation_field_expires_frame = None,
        }
    }
}

impl GameLogic {
    #[cfg(test)]
    pub fn update_inferno_fire_field_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_inferno_fire_field_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_inferno_fire_field_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.expire_field_lifetimes_with_effects(FieldLifetime::Fire, effects)
    }

    #[cfg(test)]
    pub fn update_anthrax_toxin_field_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_anthrax_toxin_field_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_anthrax_toxin_field_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.expire_field_lifetimes_with_effects(FieldLifetime::Toxin, effects)
    }

    #[cfg(test)]
    pub fn update_nuke_radiation_field_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_nuke_radiation_field_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_nuke_radiation_field_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.expire_field_lifetimes_with_effects(FieldLifetime::Radiation, effects)
    }

    fn expire_field_lifetimes_with_effects(
        &mut self,
        kind: FieldLifetime,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.timing.frame;
        let due: Vec<_> = self
            .objects
            .candidates(match kind {
                FieldLifetime::Fire => Self::FIRE_FIELD,
                FieldLifetime::Toxin => Self::TOXIN_FIELD,
                FieldLifetime::Radiation => Self::RADIATION_FIELD,
            })
            .filter_map(|(id, object)| {
                if !kind.is_due(object, frame) {
                    return None;
                }
                // A native weapon update can precede LifetimeUpdate in the
                // authored module list. Its ordered lifecycle walk owns both.
                if object.life.native_lifecycle.as_ref().is_some_and(|runtime| {
                    runtime.definitions.iter().any(|definition| {
                        matches!(&definition.kind, crate::game_logic::native_lifecycle_definition::NativeLifecycleKind::FireWeapon(_))
                    })
                }) {
                    return None;
                }
                Some(*id)
            })
            .collect();
        for id in due {
            let Some(object) = self.objects.get_mut(&id) else {
                continue;
            };
            kind.consume_projection(object);
            if object.life.native_lifecycle.is_some() {
                self.tick_native_lifetime_timers_with_effects(id, effects)?;
            } else if matches!(kind, FieldLifetime::Fire) {
                // Deletion bypasses Body and its death effects.
                self.destroy_object_with_effects(id, effects)?;
            } else if object
                .life.demise.lifetime_update
                .as_mut()
                .is_some_and(|timer| timer.take_expiration(frame))
            {
                // Consume before callbacks so a rejected kill cannot repeat in AI.
                self.apply_owned_kill_with_effects(
                    id,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    effects,
                )?;
            }
        }
        Ok(())
    }
}
