//! Selection and order acknowledgement, including weapon-specific voices.
use super::*;
use crate::game_logic::audio_dispatch_impl::{
    AttackVoiceWeapon, UnitVoiceSlot, car_voice_name, pick_specialty_attack_voice,
    resolve_admitted_per_unit_sound,
};

fn voice_request(
    event: &str,
    id: ObjectId,
    position: glam::Vec3,
    slot: UnitVoiceSlot,
) -> AudioEventRequest {
    AudioEventRequest::new(event)
        .with_object(id)
        .with_position(position)
        .with_unit_response(slot)
        .with_priority(100)
}

/// Keep the selected speaker even when its primary cue is silent. The car
/// response follows the primary submission and uses the same object and slot.
struct PickedVoice {
    id: ObjectId,
    position: Vec3,
    slot: UnitVoiceSlot,
    primary: Option<AudioEventRequest>,
    carbomb: bool,
}

impl PickedVoice {
    fn new(object: &Object, slot: UnitVoiceSlot, event: Option<&str>) -> Self {
        let id = object.id;
        let position = object.get_position();
        let primary = event.map(|name| {
            // CommandXlat.cpp:687–688 writes variation memory back to the template slot.
            voice_request(name, id, position, slot)
                .with_variation_memory(&object.get_template().name, slot.ini_key())
        });
        Self {
            id,
            position,
            slot,
            primary,
            carbomb: object.status.is_carbomb,
        }
    }

    fn resolve(object: &Object, slot: UnitVoiceSlot) -> Self {
        let event = slot.resolve(object.get_template());
        Self::new(object, slot, event.as_deref())
    }

    fn queue(self, world: &mut GameLogic) {
        if let Some(primary) = self.primary {
            world.queue_audio_event(primary);
        }
        if self.carbomb {
            let extra = {
                let assets = world.services.world_services.common().ini.asset_defs.read();
                car_voice_name(&assets.misc_audio, self.slot)
                    .map(|name| voice_request(name, self.id, self.position, self.slot))
            };
            if let Some(request) = extra {
                world.queue_audio_event(request);
            }
        }
    }
}

/// Worker shoes consume the move response even if the authored cue is absent.
fn worker_move_request(object: &Object) -> Option<AudioEventRequest> {
    use crate::game_logic::host_gla_worker::WORKER_VOICE_MOVE_UPGRADED;
    let template = object.get_template();
    let event = resolve_admitted_per_unit_sound(template, WORKER_VOICE_MOVE_UPGRADED)?;
    Some(
        voice_request(event, object.id, object.get_position(), UnitVoiceSlot::Move)
            .with_variation_memory(&template.name, WORKER_VOICE_MOVE_UPGRADED),
    )
}

impl GameLogic {
    /// C++ pickAndPlay attack branch: VoiceAttack/Air, then specialty weapon upgrade.
    /// CommandXlat observes the current weapon while translating the input,
    /// before the logic command may choose a new weapon. This pure semantic
    /// observation consumes no voice-picking RNG and publishes no event.
    pub(crate) fn attack_voice_slot(
        &self,
        unit_ids: &[ObjectId],
        target_id: Option<ObjectId>,
        specialty_weapon: bool,
        at_location: bool,
        forced_slot: Option<generals_sim::weapon::WeaponSlotType>,
    ) -> UnitVoiceSlot {
        let target = target_id.and_then(|id| self.objects.get(&id));
        let air =
            target.is_some_and(|t| t.is_kind_of(KindOf::Aircraft) || t.status.airborne_target);
        let structure = target.is_some_and(|t| t.is_kind_of(KindOf::Structure));
        let default = if air {
            UnitVoiceSlot::AttackAir
        } else {
            UnitVoiceSlot::Attack
        };
        let weapons = unit_ids.iter().filter_map(|&id| {
            let obj = self.objects.get(&id)?;
            if obj.is_kind_of(KindOf::IgnoredInGui) {
                return None;
            }
            let slot = forced_slot.or_else(|| {
                let ordinal = obj
                    .armament
                    .selected_slot()
                    .unwrap_or(obj.armament.firing.active_weapon_slot);
                generals_sim::weapon::WeaponSlotType::from_u32(u32::from(ordinal))
            })?;
            let weapon = obj.borrow_selected_native_weapon_rule(slot as u8)?;
            Some(AttackVoiceWeapon {
                name: weapon.name.as_str(),
                damage: crate::game_logic::combat::DamageType::from_store(weapon.damage_type),
                slot,
            })
        });
        pick_specialty_attack_voice(default, weapons, structure, specialty_weapon, at_location)
    }

    /// Input-translation VoiceMove/VoiceMoveUpgraded feedback.
    ///
    /// C++ `CommandTranslator::issueMoveToLocationCommand` plays this while
    /// translating the local click, before the message reaches GameLogic
    /// (`CommandXlat.cpp:841-891`). Waypoint mode suppresses units already
    /// effectively moving; force-move may upgrade to VoiceCrush from the
    /// drawable under the click; salvage and worker-shoes use the same input
    /// pickAndPlay branch (`CommandXlat.cpp:384-443`).
    pub fn queue_input_move_voice(
        &mut self,
        unit_ids: &[ObjectId],
        waypoint_mode: bool,
        force_move_destination: Option<Vec3>,
        salvage: bool,
    ) {
        use game_engine::common::game_common::Relationship;

        if unit_ids.is_empty() {
            return;
        }
        let crush_target = force_move_destination
            .and_then(|dest| self.input_dest_drawable_at(dest))
            .and_then(|id| self.objects.get(&id));
        let mut first = None;
        for id in unit_ids {
            let Some(obj) = self.objects.get(id) else {
                continue;
            };
            if obj.is_kind_of(KindOf::IgnoredInGui)
                || (waypoint_mode && obj.is_effectively_moving())
            {
                continue;
            }
            first.get_or_insert(obj);

            // CommandXlat.cpp:403-440 evaluates upgrades in this order, with
            // later checks overriding earlier ones on the same object only.
            let crush = crush_target.is_some_and(|target| {
                obj.id != target.id
                    && obj.can_crush_or_squish(
                        target,
                        self.object_relationship(obj, target) == Relationship::Allies,
                    )
            });
            let salvage_event = if salvage {
                UnitVoiceSlot::Salvage.resolve(obj.get_template())
            } else {
                None
            };
            if self.worker_shoes_voice_applies(obj) {
                if let Some(request) = worker_move_request(obj) {
                    self.queue_audio_event(request);
                }
                return;
            }
            if let Some(event) = salvage_event {
                PickedVoice::new(obj, UnitVoiceSlot::Salvage, Some(&event)).queue(self);
                return;
            }
            if crush {
                PickedVoice::resolve(obj, UnitVoiceSlot::Crush).queue(self);
                return;
            }
        }
        if let Some(obj) = first {
            PickedVoice::resolve(obj, UnitVoiceSlot::Move).queue(self);
        }
    }

    /// Input-translation object-attack feedback. `forced` intentionally has
    /// no target/air `PickAndPlayInfo`: C++ `evaluateForceAttack` calls
    /// pickAndPlay without info (`CommandXlat.cpp:1342-1345`), while ordinary
    /// attack translation supplies target metadata (`:1004-1010`).
    pub fn queue_input_attack_object_voice(
        &mut self,
        unit_ids: &[ObjectId],
        target_id: ObjectId,
        forced: bool,
    ) {
        let voice =
            self.attack_voice_slot(unit_ids, (!forced).then_some(target_id), false, false, None);
        self.queue_picked_unit_voice(unit_ids, voice);
    }

    /// CommandXlat.cpp:460–488, 1370–1374. A missing Bombard falls through
    /// to switch-weapons with no weapon info, so the first unit stays silent.
    pub fn queue_input_force_attack_ground_voice(&mut self, unit_ids: &[ObjectId]) {
        self.queue_picked_unit_voice(unit_ids, UnitVoiceSlot::Bombard);
    }

    /// Input-translation guard feedback (`CommandXlat.cpp:630-635`).
    pub fn queue_input_guard_voice(&mut self, unit_ids: &[ObjectId]) {
        self.queue_picked_unit_voice(unit_ids, UnitVoiceSlot::Guard);
    }

    fn input_dest_drawable_at(&self, dest: Vec3) -> Option<ObjectId> {
        let mut best: Option<(ObjectId, f32)> = None;
        for other in self.objects.registered_values() {
            if !other.is_alive() {
                continue;
            }
            let position = other.get_position();
            let dx = position.x - dest.x;
            let dz = position.z - dest.z;
            let dist_sq = dx * dx + dz * dz;
            let radius = if (*other.geometry_info()).authored {
                (*other.geometry_info()).bounding_circle_radius()
            } else {
                other.display.selection_radius.max(1.0)
            };
            if dist_sq <= radius * radius && best.map(|(_, d)| dist_sq < d).unwrap_or(true) {
                best = Some((other.id, dist_sq));
            }
        }
        best.map(|(id, _)| id)
    }

    /// C++ MSG_DO_MOVETO / ATTACKMOVETO / GET_REPAIRED / GET_HEALED (`CommandXlat.cpp:384-443`).
    /// Worker Shoes complete + infantry/dozer/harvester → PerUnitSound VoiceMoveUpgraded (skip).
    pub fn queue_picked_move_voice(&mut self, unit_ids: &[ObjectId]) {
        self.queue_input_move_voice(unit_ids, false, None, false);
    }

    /// C++ `CommandXlat.cpp:433-443` — first matching worker wins (`skip=true`).
    /// Missing VoiceMoveUpgraded is silent but still suppresses default VoiceMove.
    pub fn try_queue_picked_voice_move_upgraded(&mut self, unit_ids: &[ObjectId]) -> bool {
        for &id in unit_ids {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if !self.worker_shoes_voice_applies(obj) {
                continue;
            }
            if let Some(request) = worker_move_request(obj) {
                self.queue_audio_event(request);
            }
            // C++ sets `skip = true` for the upgraded worker even when the
            // per-unit cue is absent; the final null-sound check is silent and
            // suppresses the ordinary VoiceMove fallback.
            return true;
        }
        false
    }

    /// C++ `CommandXlat.cpp:433-443` — GLA worker-shoes upgrade holder:
    /// controlling player has the upgrade complete and only Workers are
    /// infantry + dozer + harvester at once.
    fn worker_shoes_voice_applies(&self, obj: &Object) -> bool {
        use crate::game_logic::host_gla_worker::{
            is_worker_for_voice_move_upgraded, worker_shoes_voice_upgrade_complete,
        };
        if obj.is_kind_of(KindOf::IgnoredInGui) {
            return false;
        }
        if !is_worker_for_voice_move_upgraded(
            obj.is_kind_of(KindOf::Infantry),
            obj.is_kind_of(KindOf::Dozer),
            obj.is_kind_of(KindOf::Harvester),
        ) {
            return false;
        }
        obj.owner_player_id
            .and_then(|pid| self.roster.players.get(&pid))
            .map(|player| worker_shoes_voice_upgrade_complete(player.completed_upgrades.iter()))
            .unwrap_or(false)
    }

    /// C++ `pickAndPlayUnitVoiceResponse` — authored Voice.ini plus carbomb extra.
    pub fn queue_picked_unit_voice(&mut self, unit_ids: &[ObjectId], slot: UnitVoiceSlot) {
        // C++ assigns skip-slot voices before testing whether the authored
        // event is valid (`getPerUnitSound` and the fixed `getVoice*` accessors
        // both yield a non-null NoSound object). The first eligible Object
        // therefore owns the slot even when it is silent; scanning must not
        // continue to a later voiced unit. Conditional weapon/salvage upgrades
        // are the only callers that still search for an authored event here.
        let first_unit_wins = slot.accepts_silence();
        for &id in unit_ids {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if obj.is_kind_of(KindOf::IgnoredInGui) {
                continue;
            }
            let voice = PickedVoice::resolve(obj, slot);
            if voice.primary.is_none() {
                if !first_unit_wins {
                    continue;
                }
                // An invalid Bombard clears the event pointer. CommandXlat.cpp:675
                // returns before the extra terrorist-in-car response in this case.
                if slot == UnitVoiceSlot::Bombard {
                    return;
                }
            }
            voice.queue(self);
            break;
        }
    }
}
