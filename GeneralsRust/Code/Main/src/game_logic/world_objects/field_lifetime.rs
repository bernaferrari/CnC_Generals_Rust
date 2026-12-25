//! Receiving field expiry, distinct C++ DeletionUpdate and LifetimeUpdate.
//! Existing field call sites retain their phase; callbacks run while installed.
use super::super::*;
use generals_sim::object::lifetime::LifetimeTimer;

#[derive(Clone, Copy)]
enum FieldLifetime {
    Fire,
    Toxin,
    Radiation,
}

impl FieldLifetime {
    fn projected_deadline(self, object: &Object) -> Option<u32> {
        match self {
            Self::Fire if object.area_effect.inferno_fire_field => object.area_effect.inferno_fire_field_expires_frame,
            Self::Toxin if object.area_effect.anthrax_toxin_field => object.area_effect.anthrax_toxin_field_expires_frame,
            Self::Radiation if object.area_effect.nuke_radiation_field => {
                object.area_effect.nuke_radiation_field_expires_frame
            }
            _ => None,
        }
    }

    fn deadline(self, object: &Object) -> Option<u32> {
        if let Some(native) = &object.native_lifecycle {
            let field = match self {
                Self::Fire => object.area_effect.inferno_fire_field,
                Self::Toxin => object.area_effect.anthrax_toxin_field,
                Self::Radiation => object.area_effect.nuke_radiation_field,
            };
            if !field {
                return None;
            }
            return native
                .states
                .iter()
                .filter_map(|state| match (self, state) {
                    (
                        Self::Fire,
                        crate::game_logic::native_lifecycle::NativeLifecycleState::Deletion {
                            die_frame,
                            active: true,
                        },
                    )
                    | (
                        Self::Toxin | Self::Radiation,
                        crate::game_logic::native_lifecycle::NativeLifecycleState::Lifetime {
                            die_frame,
                            active: true,
                        },
                    ) => Some(die_frame.frame()),
                    _ => None,
                })
                .min();
        }
        let projected = self.projected_deadline(object)?;
        match self {
            Self::Fire => Some(projected),
            // Retain the old serialized field timestamp as a projection. Only
            // the receiving LifetimeUpdate determines its active deadline.
            Self::Toxin | Self::Radiation => Some(
                object
                    .lifetime_update
                    .as_ref()
                    .map_or(projected, |lifetime| lifetime.expire_at_frame),
            ),
        }
    }

    fn consume_projection(self, object: &mut Object) {
        match self {
            Self::Fire => object.area_effect.inferno_fire_field_expires_frame = None,
            Self::Toxin => object.area_effect.anthrax_toxin_field_expires_frame = None,
            Self::Radiation => object.area_effect.nuke_radiation_field_expires_frame = None,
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
        let frame = self.frame;
        let hulk_override_frames = self.native_hulk_max_lifetime_override;
        let due: Vec<_> = self
            .objects
            .candidates(match kind {
                FieldLifetime::Fire => Self::FIRE_FIELD,
                FieldLifetime::Toxin => Self::TOXIN_FIELD,
                FieldLifetime::Radiation => Self::RADIATION_FIELD,
            })
            .filter_map(|(id, object)| {
                let deadline = kind.deadline(object).filter(|deadline| *deadline <= frame)?;
                // A native weapon update can precede LifetimeUpdate in the
                // authored module list. Its ordered lifecycle walk owns both.
                if object.native_lifecycle.as_ref().is_some_and(|runtime| {
                    runtime.definitions.iter().any(|definition| {
                        matches!(&definition.kind, crate::game_logic::native_lifecycle_definition::NativeLifecycleKind::FireWeapon(_))
                    })
                }) {
                    return None;
                }
                Some((*id, deadline))
            })
            .collect();
        for (id, deadline) in due {
            let Some(object) = self.objects.get_mut(&id) else {
                continue;
            };
            kind.consume_projection(object);
            if object.native_lifecycle.is_some() {
                self.tick_native_lifetime_timers_with_effects(id, effects)?;
                continue;
            }
            let deletion = matches!(kind, FieldLifetime::Fire);
            let admitted = if deletion {
                true
            } else {
                // Old saves can carry only the field deadline. Admit it once
                // into the same receiving module, never a second live timer.
                object
                    .lifetime_update
                    .get_or_insert(LifetimeTimer {
                        expire_at_frame: deadline,
                        active: true,
                    });
                // Consume before callbacks; a rejected kill stays asleep and
                // the later generic AI update cannot repeat or rearm it.
                object.tick_lifetime_update_with_hulk_override(frame, hulk_override_frames)
            };
            if !admitted {
                continue;
            }
            // End the Object loan before immediate onDelete/onDie callbacks.
            if deletion {
                // CPP DeletionUpdate.cpp:82: direct destruction bypasses Body.
                self.destroy_object_with_effects(id, effects)?;
            } else {
                // CPP LifetimeUpdate.cpp:70 / Object.h:206 default kill input.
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
