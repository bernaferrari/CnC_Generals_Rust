use super::*;
use crate::game_logic::AudioEventRequest;

/// Audio event captured at tick end with all GameLogic-owned facts already
/// resolved so the main/audio thread can admit and play strictly once without
/// borrowing `GameLogic`.
#[derive(Debug, Clone)]
pub struct PreResolvedAudioEvent {
    pub event: crate::game_logic::AudioEventRequest,
    pub position_shroud_clear: Option<bool>,
    pub bound_object: Option<(std::sync::Arc<()>, glam::Vec3)>,
}

/// Ordered per-tick audio admission packet produced by the simulation thread
/// and consumed by `AudioManagerSubsystem` on the main thread.
#[derive(Debug, Clone)]
pub struct PreResolvedPresentationAudio {
    pub locality: crate::game_logic::audio_dispatch_impl::LiveAudioLocality,
    pub events: Vec<PreResolvedAudioEvent>,
}

impl PreResolvedPresentationAudio {
    pub(crate) fn retain_seek_controls(&mut self) {
        self.events.retain(|pre| pre.event.is_playback_control());
    }
}

impl PresentationFrame {
    /// Winner player id from frozen Victory event.
    pub fn victory_winner_id(&self) -> Option<u32> {
        self.events.iter().find_map(|ev| match ev {
            PresentationEvent::Victory { winner_player } => *winner_player,
            _ => None,
        })
    }

    fn object_sound(&self, id: ObjectId, name: &str) -> AudioEventRequest {
        let mut request = AudioEventRequest::new(name).with_object(id);
        request.position = self.objects.last_by_id(id).map(|object| object.position);
        request
    }

    /// Preserve the delivery phases even when the source events interleave.
    /// Voices, EVA, radar and per-shot sounds have their own playback owners.
    pub fn collect_audio_events(&self) -> Vec<AudioEventRequest> {
        use crate::game_logic::host_economy_log::HostMoneyAudio;
        use PresentationEvent::*;

        let mut out = Vec::new();
        for event in &self.events {
            out.push(match event {
                WeaponFireLoopStarted { unit, sound } => {
                    let name = if sound.is_empty() {
                        "WeaponFireLoop"
                    } else {
                        sound.as_str()
                    };
                    self.object_sound(*unit, name).looping()
                }
                WeaponFireLoopStopped { unit, sound } => {
                    // An inaudible start must never stop another unit's loop.
                    let name = if sound.is_empty() {
                        "WeaponFireLoopStop"
                    } else {
                        sound.as_str()
                    };
                    self.object_sound(*unit, name)
                        .stopping_object_loop()
                        .with_priority(200)
                }
                Victory { .. } => AudioEventRequest::new("Victory"),
                _ => continue,
            });
        }

        // Money.cpp sets the owner before applying the authored locality policy.
        for receipt in &self.audio.money_audio_receipts {
            let index = match receipt.kind {
                HostMoneyAudio::Withdraw => 0,
                HostMoneyAudio::Deposit => 1,
            };
            out.push(
                AudioEventRequest::new(&self.audio.money_audio_event_names[index])
                    .with_player_index(receipt.player_id as i32),
            );
        }
        for receipt in &self.audio.disable_audio_receipts {
            out.push(
                AudioEventRequest::new(&receipt.event_name)
                    .with_object(receipt.object)
                    .with_position(Vec3::from_array(receipt.position))
                    .with_priority(160),
            );
        }
        for event in &self.events {
            if let OwnerChanged { id, .. } = event {
                let name = if self.objects.by_id(*id).is_some_and(|o| o.is_structure) {
                    "BuildingCaptured"
                } else {
                    "UnitHijacked"
                };
                out.push(self.object_sound(*id, name).with_priority(170));
            }
        }
        self.append_particle_sounds(&mut out);
        out
    }

    fn append_particle_sounds(&self, out: &mut Vec<AudioEventRequest>) {
        use crate::game_logic::combat_particles::CombatParticleKind::*;
        for event in &self.events {
            let PresentationEvent::ParticleSystemSpawned {
                kind,
                position,
                template_name,
                ..
            } = event
            else {
                continue;
            };
            let mut play = |name: &str| {
                let mut request = AudioEventRequest::new(name).with_priority(160);
                if position.length_squared() > 0.01 {
                    request = request.with_position(*position);
                }
                out.push(request);
            };
            match kind {
                DeathExplosion => {
                    // FXList Sound nuggets play in author order, never by the list's own name.
                    if FrameAudio::is_fx_list(template_name)
                        && let Some(names) = self.audio.fx_sound_names.get(template_name)
                        && !names.is_empty()
                    {
                        for name in names {
                            play(name);
                        }
                    } else {
                        play("Explosion");
                    }
                }
                DeathBurn => play("FireBurn"),
                DeathPoison => play("PoisonDeath"),
                DeathLaser => play("LaserDeath"),
                DeathSmoke | WeaponMuzzleFlash | WeaponImpact | ProjectileExhaust
                | ParticleSysBone | BodyFire | BodySmoke | DisableFx => {}
            }
        }
    }

    /// Pre-resolve every `GameLogic`-owned fact needed to admit this frame's
    /// audio events (policy, local-player cell shroud, and live object binding)
    /// without mutating either `GameLogic` or `AudioManagerSubsystem`.
    pub fn resolve_audio_events_from_logic(
        &self,
        receiving_world: &GameLogic,
        observer_look_at: Option<i32>,
    ) -> PreResolvedPresentationAudio {
        let requests = self.collect_audio_events();
        let locality = self.receiving_audio_locality(receiving_world, observer_look_at, &requests);
        let policy = receiving_world.queued_audio_events.policy().clone();
        let local_player = locality.local_player_index;
        let events = requests
            .into_iter()
            .map(|mut event| {
                event.script_audio_policy = Some(policy.clone());
                let position_shroud_clear = event.position.map(|position| {
                    receiving_world.receiving_audio_cell_shroud_clear(local_player, position)
                });
                let bound_object =
                    receiving_world.pre_resolve_receiving_audio_binding(event.object_id, event.stop);
                PreResolvedAudioEvent {
                    event,
                    position_shroud_clear,
                    bound_object,
                }
            })
            .collect();
        PreResolvedPresentationAudio { locality, events }
    }

    /// Admit and queue a pre-resolved per-tick audio packet in exact simulation
    /// order without borrowing `GameLogic`.
    pub fn dispatch_pre_resolved_audio_events(
        audio: &mut crate::subsystem_manager::AudioManagerSubsystem,
        packet: PreResolvedPresentationAudio,
    ) -> usize {
        let n = packet.events.len();
        for pre in packet.events {
            let shroud_clear = pre.position_shroud_clear;
            let bound = pre.bound_object;
            let Some(mut event) =
                crate::game_logic::audio_dispatch_impl::admit_audio_request_with_info_lookup(
                    pre.event,
                    Some(&packet.locality),
                    &mut |_player, _position| shroud_clear.unwrap_or(false),
                    |name| audio.receiving_audio_event_info(name),
                )
            else {
                continue;
            };
            if let Some(binding) = bound {
                event.bind_receiving_object(|_| Some(binding));
            }
            if let Some(obj_id) = event.object_id {
                if let Some(pos) = event.position {
                    log::trace!(
                        "🔊 Presentation audio: {} at {:?} from object {}",
                        event.event_type,
                        pos,
                        obj_id
                    );
                } else {
                    log::trace!(
                        "🔊 Presentation audio: {} from object {}",
                        event.event_type,
                        obj_id
                    );
                }
            } else if let Some(pos) = event.position {
                log::trace!("🔊 Presentation audio: {} at {:?}", event.event_type, pos);
            } else {
                log::trace!("🔊 Presentation audio: {}", event.event_type);
            }
            audio.queue_admitted_event(event);
        }
        n
    }

    fn receiving_audio_locality(
        &self,
        logic: &GameLogic,
        observer_look_at: Option<i32>,
        requests: &[crate::game_logic::AudioEventRequest],
    ) -> crate::game_logic::audio_dispatch_impl::LiveAudioLocality {
        use crate::game_logic::audio_dispatch_impl::{LiveAudioLocality, LiveAudioPlayer};
        use game_engine::common::audio::AudioLocalityRelationship;
        // The displayed player can differ from the host player during a
        // replay. Use the same directed diplomacy as simulation audio.
        use game_engine::common::game_common::Relationship;
        let active = self.player_info(self.local.player_id).is_none_or(|p| p.is_alive);
        let mut snap = LiveAudioLocality {
            local_player_index: self.local.player_id as i32,
            local_player_active: active,
            observer_look_at,
            ..Default::default()
        };
        if requests.is_empty() {
            return snap;
        }
        let listener = observer_look_at
            .filter(|_| !active)
            .and_then(|id| u32::try_from(id).ok())
            .unwrap_or(self.local.player_id);
        for p in &self.players {
            let relationship_to_local = if p.id == listener {
                AudioLocalityRelationship::Allies
            } else {
                match logic.player_relationship(p.id, listener) {
                    Relationship::Allies => AudioLocalityRelationship::Allies,
                    Relationship::Enemies => AudioLocalityRelationship::Enemies,
                    _ => AudioLocalityRelationship::Neutral,
                }
            };
            snap.players.insert(
                p.id as i32,
                LiveAudioPlayer {
                    exists: true,
                    active: p.is_alive,
                    has_default_team: true,
                    relationship_to_local,
                },
            );
        }
        // Keep the snapshot owner even when the source retired this tick.
        for id in requests.iter().filter(|r| r.player_index.is_none()).filter_map(|r| r.object_id) {
            if let Some(owner) = self.objects.last_by_id(id).and_then(|o| o.owner_player_id) {
                snap.object_owners.insert(id.0, owner as i32);
            }
        }
        snap
    }
}
