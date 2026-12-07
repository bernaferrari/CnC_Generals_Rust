use super::Object;
use crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxEvent;
#[cfg(feature = "game_client")]
use generals_presentation::fx::HostFxObjectPose;

/// Effects emitted at the original Body callback observation point. This is
/// synchronous operation data, never a stored world queue or saved mirror.
pub(in crate::game_logic) enum BodyStateFx {
    /// ActiveBody::evaluateVisualCondition, before effectivelyDead/onDamage.
    NativeVisualState(generals_sim::object::BodyDamageType),
    /// C++ ActiveBody::setAflame -> updateBodyParticleSystems, separate from
    /// TransitionDamageFX and from the next world-tick attachment sync.
    BodyParticleState,
    /// C++ tryToIgnite continuation after status, Body and model callbacks.
    FlammableIgnition {
        frame: u32,
    },
    Transition(HostTransitionDamageFxEvent),
    BoneParticleRetirement(crate::game_logic::host_bone_fx_damage::BoneParticleRetirement),
    BoneStateChange {
        old_state: generals_sim::object::BodyDamageType,
        new_state: generals_sim::object::BodyDamageType,
        frame: u32,
    },
    VoiceFear(crate::game_logic::AudioEventRequest),
    MovementStop(crate::game_logic::AudioEventRequest),
    FxListDie,
    FxListDieSlot(crate::game_logic::host_fx_list_die::HostFxListDieData),
    ArmorDamage {
        damage_type: crate::game_logic::combat::DamageType,
        actual_damage: f32,
        frame: u32,
    },
    ObjectPhase {
        name: String,
        at_object: bool,
    },
}

pub(in crate::game_logic) type BodyStateFxReceiver<'a> = dyn FnMut(
        &mut Object,
        BodyStateFx,
        Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
    ) + 'a;

impl Object {
    pub(crate) fn complete_flammable_ignition(
        object: &mut Object,
        frame: u32,
        audio: &mut crate::game_logic::SessionAudio,
        random: &game_engine::common::random_value::SessionRandom,
    ) {
        let position = object.get_position();
        let id = object.id;
        let Some(fire) = object.fire_spread.as_mut() else {
            return;
        };
        if !fire.burning_sound_name.is_empty() {
            audio.push(
                crate::game_logic::AudioEventRequest::new(&fire.burning_sound_name)
                    .with_object(id)
                    .with_position(position)
                    .with_priority(140)
                    .looping(),
            );
            fire.burning_sound_active = true;
        }
        if fire.spread_enabled {
            fire.start_fire_spreading_with_random(frame, random);
        }
    }

    /// The original fear gate executes after body callbacks. Only a qualifying
    /// live crossing consumes a chance draw, including a silent definition.
    pub(in crate::game_logic) fn voice_fear_request(
        &self,
        draw: impl FnOnce() -> i32,
    ) -> Option<crate::game_logic::AudioEventRequest> {
        use crate::game_logic::host_transition_damage_fx::voice_fear_should_play;
        if !voice_fear_should_play(
            self.previous_health,
            self.health.current,
            self.health.maximum,
            0,
        ) {
            return None;
        }
        if draw() >= 25 {
            return None;
        }
        let name = self
            .thing()
            .template
            .voice_fear
            .as_deref()
            .filter(|name| !name.is_empty())?;
        // ActiveBody sets position and controlling player, not ObjectID.
        let mut request = crate::game_logic::AudioEventRequest::new(name)
            .with_position(self.get_position())
            .with_priority(150);
        request.player_index = self.owner_player_id.map(|id| id as i32);
        Some(request)
    }

    pub(in crate::game_logic) fn standalone_body_fx(
        object: &mut Object,
        effect: BodyStateFx,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
    ) {
        match effect {
            BodyStateFx::BoneStateChange {
                new_state, frame, ..
            } => {
                if let Some(bfx) = object.bone_fx_damage.as_mut() {
                    let old = new_state;
                    bfx.on_body_damage_state_change(&object.template_name, old, new_state, frame);
                }
            }
            // Detached Object fixtures have no AudioManager owner. A caller
            // observing presentation supplies its BodyStateFxReceiver; admitted
            // objects use the receiving session operations below.
            BodyStateFx::BoneParticleRetirement(_) => {}
            BodyStateFx::FlammableIgnition { frame } => {
                if let Some(fire) = object.fire_spread.as_mut() {
                    fire.burning_sound_active = false;
                    fire.start_fire_spreading_with_draw(
                        frame,
                        gamelogic::helpers::get_game_logic_random_value,
                    );
                }
            }
            BodyStateFx::NativeVisualState(_)
            | BodyStateFx::BodyParticleState
            | BodyStateFx::VoiceFear(_)
            | BodyStateFx::MovementStop(_) => {}
            BodyStateFx::Transition(event) => {
                object.queue_transition_damage_fx_event(event)
            }
            BodyStateFx::FxListDie => object.fire_fx_list_die(),
            BodyStateFx::FxListDieSlot(mut config) => object.fire_fx_list_die_config_with_fx(
                &mut config,
                &mut |name, object, at_object| {
                    if at_object {
                        crate::game_logic::dispatch_fx_list_at_object(
                            name,
                            object.id.0,
                            source.map(|source| source.id),
                        )
                    } else {
                        crate::game_logic::dispatch_fx_list_at_pos(name, object.get_position())
                    }
                },
            ),
            BodyStateFx::ArmorDamage {
                damage_type,
                actual_damage,
                frame,
            } => {
                crate::game_logic::host_transition_damage_fx::dispatch_armor_damage_fx(
                    object,
                    damage_type,
                    actual_damage,
                    frame,
                    source,
                );
            }
            BodyStateFx::ObjectPhase { name, at_object } => {
                Self::standalone_object_fx(&name, object, at_object)
            }
        }
    }
}

// Immediate Object update effects borrow the driving session's view.
#[cfg(feature = "game_client")]
impl crate::game_logic::GameLogic {
    pub(crate) fn dispatch_object_phase_fx_with_view(
        name: &str,
        object: &crate::game_logic::Object,
        at_object: bool,
        player: Option<u32>,
        shroud: &std::sync::Mutex<generals_sim::shroud::ShroudManager>,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) {
        if at_object {
            let pose = Self::observe_host_fx_object(object, player, shroud);
            Self::dispatch_fx_list_at_object_with_view(name, object, None, view);
        } else {
            Self::dispatch_fx_list_at_position_with_view(
                name,
                object.get_position(),
                None,
                0.0,
                0.0,
                None,
                view,
            );
        }
    }
}

impl crate::game_logic::GameLogic {
    /// Complete the actual object's authored modules at this onDie point.
    pub(crate) fn fire_owned_fx_list_die(&mut self, id: crate::game_logic::ObjectId) {
        self.fire_owned_fx_list_die_with_effects(
            id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn fire_owned_fx_list_die_with_effects(
        &mut self,
        id: crate::game_logic::ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let source = self
            .objects
            .get(&id)
            .and_then(|object| object.last_damage_source);
        self.fire_owned_fx_list_die_from_source_with_effects(id, source, presentation_effects);
    }

    /// Actual DamageInfo source, including explicit NULL, is distinct from
    /// prior Body history used by the standalone/direct-admission adapter.
    pub(in crate::game_logic) fn fire_owned_fx_list_die_from_source(
        &mut self,
        id: crate::game_logic::ObjectId,
        source: Option<crate::game_logic::ObjectId>,
    ) {
        self.fire_owned_fx_list_die_from_source_with_effects(
            id,
            source,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in crate::game_logic) fn fire_owned_fx_list_die_from_source_with_effects(
        &mut self,
        id: crate::game_logic::ObjectId,
        source: Option<crate::game_logic::ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();

        #[cfg(feature = "game_client")]
        {
            let player = self.local_player_id();
            let secondary = source
                .and_then(|source| self.objects.get(&source))
                .map(|object| {
                    Self::observe_host_fx_object(object, player, self.world_services.shroud())
                });
            Self::with_object_fx_services(
                &mut self.session_view,
                self.queued_audio_events.policy().clone(),
                player,
                self.world_services.shroud(),
                presentation_effects,
                &fx_operation_environment,
                self.world_services.terrain(),
                &self.logic_random,
                |view| {
                    if let Some(object) = self.objects.get_mut(&id) {
                        object.fire_fx_list_die_with_fx(&mut |name, object, at_object| {
                            Self::dispatch_object_die_fx_with_view(
                                name,
                                object,
                                at_object,
                                secondary.as_ref(),
                                player,
                                self.world_services.shroud(),
                                view,
                            )
                        });
                    }
                },
            );
        }
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();
        #[cfg(not(feature = "game_client"))]
        {
            let viewer = self.local_player_id();
            if let Some(object) = self.objects.get_mut(&id) {
                object.fire_fx_list_die_with_fx(&mut |name, object, at_object| {
                    crate::game_logic::host_fx_list_dispatch::queue_detached_phase_fx(
                        name,
                        object,
                        at_object,
                        viewer,
                        self.world_services.shroud(),
                        &self.world_services.common().ini.fx_list,
                        &mut self.queued_audio_events,
                    )
                });
            }
        }
    }

    pub(in crate::game_logic) fn execute_body_state_fx_without_view(
        object: &mut Object,
        effect: BodyStateFx,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        audio: &mut crate::game_logic::SessionAudio,
        random: &game_engine::common::random_value::SessionRandom,
        damage_fx: &game_engine::common::ini::ini_damage_fx::DamageFXStore,
        player: Option<u32>,
        services: &gamelogic::system::engine_stores::WorldServices,
    ) {
        let mut phase_fx = |name: &str, object: &Object, at_object: bool| {
            crate::game_logic::host_fx_list_dispatch::queue_detached_phase_fx(
                name,
                object,
                at_object,
                player,
                services.shroud(),
                &services.common().ini.fx_list,
                audio,
            )
        };
        match effect {
            BodyStateFx::ArmorDamage {
                damage_type,
                actual_damage,
                frame,
            } => {
                crate::game_logic::host_transition_damage_fx::dispatch_armor_damage_fx_with_store(
                    object,
                    damage_type,
                    actual_damage,
                    frame,
                    source,
                    damage_fx,
                    &mut |object, name, _| {
                        phase_fx(name, object, true);
                    },
                );
            }
            BodyStateFx::BoneStateChange {
                new_state, frame, ..
            } => {
                if let Some(bfx) = object.bone_fx_damage.as_mut() {
                    bfx.change_body_state_with_random(new_state, frame, |lo, hi| {
                        random.next_real(lo, hi)
                    });
                }
            }
            BodyStateFx::VoiceFear(request) | BodyStateFx::MovementStop(request) => {
                audio.push(request)
            }
            BodyStateFx::FlammableIgnition { frame } => {
                Object::complete_flammable_ignition(object, frame, audio, random)
            }
            BodyStateFx::ObjectPhase { name, at_object } => {
                phase_fx(&name, object, at_object);
            }
            BodyStateFx::FxListDie => object.fire_fx_list_die_with_fx(&mut phase_fx),
            BodyStateFx::FxListDieSlot(mut config) => {
                object.fire_fx_list_die_config_with_fx(&mut config, &mut phase_fx);
            }
            BodyStateFx::Transition(event) => object.queue_transition_damage_fx_event(event),
            BodyStateFx::NativeVisualState(_)
            | BodyStateFx::BodyParticleState
            | BodyStateFx::BoneParticleRetirement(_) => {}
        }
    }

    pub(in crate::game_logic) fn execute_body_state_fx_without_view_with_particles(
        object: &mut Object,
        effect: BodyStateFx,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        audio: &mut crate::game_logic::SessionAudio,
        random: &game_engine::common::random_value::SessionRandom,
        damage_fx: &game_engine::common::ini::ini_damage_fx::DamageFXStore,
        body_particles: &mut crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate<
            '_,
        >,
    ) {
        match effect {
            BodyStateFx::NativeVisualState(state) => body_particles.update(object, state),
            BodyStateFx::BodyParticleState => {
                body_particles.update(object, object.body_damage_state)
            }
            BodyStateFx::FlammableIgnition { frame } => {
                Object::complete_flammable_ignition(object, frame, audio, random)
            }
            effect => Self::execute_body_state_fx_without_view(
                object, effect, source, audio, random, damage_fx,
                body_particles.player, body_particles.services,
            ),
        }
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn execute_body_state_fx_with_view(
        object: &mut Object,
        effect: BodyStateFx,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        secondary: Option<&HostFxObjectPose>,
        player: Option<u32>,
        shroud: &std::sync::Mutex<generals_sim::shroud::ShroudManager>,
        particles: &mut crate::game_logic::combat_particles::CombatParticleHost,
        audio: &mut crate::game_logic::SessionAudio,
        frame: u32,
        damage_fx: &game_engine::common::ini::ini_damage_fx::DamageFXStore,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) {
        match effect {
            BodyStateFx::BoneStateChange {
                new_state, frame, ..
            } => {
                if let Some(bfx) = object.bone_fx_damage.as_mut() {
                    bfx.change_body_state_with_random(new_state, frame, |lo, hi| {
                        view.logic_random.next_real(lo, hi)
                    });
                }
            }
            BodyStateFx::BoneParticleRetirement(ids) => view.retire_particles(ids),
            BodyStateFx::VoiceFear(request) | BodyStateFx::MovementStop(request) => {
                audio.push(request)
            }
            // Early native visual effects are handled by the driving receiver,
            // never by this later DamageModule/particle FX boundary.
            BodyStateFx::NativeVisualState(_) => {}
            BodyStateFx::BodyParticleState => {
                view.update_body_auto_particles(particles, object, object.body_damage_state, frame);
            }
            BodyStateFx::FlammableIgnition { frame } => {
                Object::complete_flammable_ignition(object, frame, audio, view.logic_random);
            }
            BodyStateFx::Transition(event) => {
                object.queue_transition_damage_fx_event_with_view(event, view);
            }
            BodyStateFx::ArmorDamage {
                damage_type,
                actual_damage,
                frame,
            } => {
                Self::execute_armor_damage_fx_with_view(
                    object,
                    damage_type,
                    actual_damage,
                    frame,
                    source,
                    secondary,
                    player,
                    shroud,
                    damage_fx,
                    view,
                );
            }
            BodyStateFx::FxListDie => {
                object.fire_fx_list_die_with_fx(&mut |name, object, at_object| {
                    Self::dispatch_object_die_fx_with_view(
                        name, object, at_object, secondary, player, shroud, view,
                    )
                })
            }
            BodyStateFx::FxListDieSlot(mut config) => object.fire_fx_list_die_config_with_fx(
                &mut config,
                &mut |name, object, at_object| {
                    Self::dispatch_object_die_fx_with_view(
                        name, object, at_object, secondary, player, shroud, view,
                    )
                },
            ),
            BodyStateFx::ObjectPhase { name, at_object } => {
                Self::dispatch_object_phase_fx_with_view(
                    &name, object, at_object, player, shroud, view,
                )
            }
        }
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn execute_armor_damage_fx_with_view(
        object: &mut Object,
        damage_type: crate::game_logic::combat::DamageType,
        actual_damage: f32,
        frame: u32,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        secondary: Option<&HostFxObjectPose>,
        player: Option<u32>,
        shroud: &std::sync::Mutex<generals_sim::shroud::ShroudManager>,
        damage_fx: &game_engine::common::ini::ini_damage_fx::DamageFXStore,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) {
        crate::game_logic::host_transition_damage_fx::dispatch_armor_damage_fx_with_store(
            object,
            damage_type,
            actual_damage,
            frame,
            source,
            damage_fx,
            &mut |object, name, source| {
                let primary = Self::observe_host_fx_object(object, player, shroud);
                let secondary = source.and_then(|source| {
                    if source.id == primary.id {
                        Some(&primary)
                    } else {
                        secondary.filter(|pose| pose.id == source.id)
                    }
                });
                Self::dispatch_fx_list_at_object_with_view(name, object, secondary, view);
            },
        );
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn observe_fx_list_die_secondary(
        &self,
        id: crate::game_logic::ObjectId,
    ) -> Option<HostFxObjectPose> {
        let killer = self.objects.get(&id)?.last_damage_source?;
        self.objects.get(&killer).map(|object| {
            Self::observe_host_fx_object(
                object,
                self.local_player_id(),
                self.world_services.shroud(),
            )
        })
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn dispatch_object_die_fx_with_view(
        name: &str,
        object: &Object,
        at_object: bool,
        secondary: Option<&HostFxObjectPose>,
        player: Option<u32>,
        shroud: &std::sync::Mutex<generals_sim::shroud::ShroudManager>,
        view: &mut crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_>,
    ) -> bool {
        if at_object {
            let primary = Self::observe_host_fx_object(object, player, shroud);
            // Self-damage observes this same current transform, including any
            // pose updates made during earlier Body callbacks.
            // The caller supplied the current operation's source. NULL must
            // remain NULL even when Body history retains a prior self-hit.
            let secondary = secondary.map(|pose| {
                if pose.id == object.id.0 {
                    &primary
                } else {
                    pose
                }
            });
            Self::dispatch_fx_list_at_object_with_view(name, object, secondary, view)
        } else {
            Self::dispatch_fx_list_at_position_with_view(
                name,
                object.get_position(),
                None,
                0.0,
                0.0,
                None,
                view,
            )
        }
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "fx_owner_tests.rs"]
mod owner_tests;
