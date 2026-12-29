//! Selection and order acknowledgement, including weapon-specific voices.
use super::*;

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
    ) -> crate::game_logic::audio_dispatch_impl::UnitVoiceSlot {
        use crate::game_logic::audio_dispatch_impl::{
            AttackVoiceWeapon, UnitVoiceSlot, pick_specialty_attack_voice,
        };
        let air = target_id.is_some_and(|tid| {
            self.objects
                .get(&tid)
                .is_some_and(|t| t.is_kind_of(KindOf::Aircraft) || t.status.airborne_target)
        });
        let structure = target_id.is_some_and(|tid| {
            self.objects
                .get(&tid)
                .is_some_and(|t| t.is_kind_of(KindOf::Structure))
        });
        let default = if air {
            UnitVoiceSlot::AttackAir
        } else {
            UnitVoiceSlot::Attack
        };
        let weapons = unit_ids
            .iter()
            .filter_map(|&id| {
                let obj = self.objects.get(&id)?;
                if obj.is_kind_of(KindOf::IgnoredInGui) {
                    return None;
                }
                let slot = forced_slot.or_else(|| {
                    let ordinal = obj.armament.selected_slot().unwrap_or(obj.armament.firing.active_weapon_slot);
                    generals_sim::weapon::WeaponSlotType::from_u32(u32::from(ordinal))
                })?;
                let weapon = obj.borrow_selected_native_weapon_rule(slot as u8)?;
                Some(AttackVoiceWeapon {
                    name: weapon.name.clone(),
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
        let waypoint_units;
        let units = if waypoint_mode {
            waypoint_units = unit_ids
                .iter()
                .copied()
                .filter(|&id| {
                    self.objects
                        .get(&id)
                        .is_some_and(|object| !object.is_effectively_moving())
                })
                .collect::<Vec<_>>();
            &waypoint_units
        } else {
            unit_ids
        };
        if units.is_empty() {
            return;
        }
        use crate::game_logic::audio_dispatch_impl::{
            UnitVoiceSlot, resolve_receiving_unit_voice,
        };
        // C++ `CommandXlat.cpp:403-440` — ONE pass over the selection in
        // iteration order. Within each object the crush, salvage and
        // worker-shoes checks run sequentially, each overwriting the previous
        // candidate; the first object with any applicable upgrade owns the
        // voice and ends the scan (`skip = true`). There is no global
        // cross-selection priority between the three upgrades.
        let crush_target =
            force_move_destination.and_then(|dest| self.input_dest_drawable_at(dest));
        for &id in units {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if obj.is_kind_of(KindOf::IgnoredInGui) {
                continue;
            }
            let mut crush = false;
            if let Some(target_id) = crush_target {
                if id != target_id {
                    if let Some(target) = self.objects.get(&target_id) {
                        use game_engine::common::game_common::Relationship;
                        let ally =
                            self.object_relationship(obj, target) == Relationship::Allies;
                        crush = obj.can_crush_or_squish(target, ally);
                    }
                }
            }
            // C++ checks the authored VoiceSalvage cue before skipping.
            let salvage_valid = salvage
                && resolve_receiving_unit_voice(obj.get_template(), UnitVoiceSlot::Salvage)
                    .is_some();
            let shoes = self.worker_shoes_voice_applies(obj);
            enum InputMoveUpgrade {
                Crush,
                Salvage,
                MoveUpgraded,
            }
            let mut upgrade = None;
            if crush {
                upgrade = Some(InputMoveUpgrade::Crush);
            }
            if salvage_valid {
                upgrade = Some(InputMoveUpgrade::Salvage);
            }
            if shoes {
                upgrade = Some(InputMoveUpgrade::MoveUpgraded);
            }
            match upgrade {
                Some(InputMoveUpgrade::Crush) => {
                    self.queue_picked_unit_voice(&[id], UnitVoiceSlot::Crush);
                    return;
                }
                Some(InputMoveUpgrade::Salvage) => {
                    self.queue_picked_unit_voice(&[id], UnitVoiceSlot::Salvage);
                    return;
                }
                Some(InputMoveUpgrade::MoveUpgraded) => {
                    self.queue_worker_move_upgraded_voice(id);
                    return;
                }
                None => {}
            }
        }
        self.queue_picked_unit_voice(units, UnitVoiceSlot::Move);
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
        let voice = self.attack_voice_slot(
            unit_ids,
            (!forced).then_some(target_id),
            false,
            false,
            None,
        );
        self.queue_picked_unit_voice(unit_ids, voice);
    }

    /// Input-translation force-attack-ground feedback (`CommandXlat.cpp:460-508`).
    /// The first non-ignored object tries VoiceBombard; if that cue is invalid,
    /// the same first-object pick falls back to fixed VoiceAttack rather than
    /// scanning later objects for Bombard.
    pub fn queue_input_force_attack_ground_voice(&mut self, unit_ids: &[ObjectId]) {
        use crate::game_logic::audio_dispatch_impl::{
            UnitVoiceSlot, resolve_receiving_unit_voice,
        };
        let first = unit_ids.iter().copied().find(|&id| {
            self.objects
                .get(&id)
                .is_some_and(|object| !object.is_kind_of(KindOf::IgnoredInGui))
        });
        let bombard = first.is_some_and(|id| {
            self.objects.get(&id).is_some_and(|object| {
                resolve_receiving_unit_voice(object.get_template(), UnitVoiceSlot::Bombard)
                    .is_some()
            })
        });
        self.queue_picked_unit_voice(
            unit_ids,
            if bombard {
                UnitVoiceSlot::Bombard
            } else {
                UnitVoiceSlot::Attack
            },
        );
    }

    /// Input-translation guard feedback (`CommandXlat.cpp:630-635`).
    pub fn queue_input_guard_voice(&mut self, unit_ids: &[ObjectId]) {
        self.queue_picked_unit_voice(
            unit_ids,
            crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Guard,
        );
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
        if self.try_queue_picked_voice_move_upgraded(unit_ids) {
            return;
        }
        self.queue_picked_unit_voice(
            unit_ids,
            crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Move,
        );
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
            self.queue_worker_move_upgraded_voice(id);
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

    /// Queue one object's VoiceMoveUpgraded; authored silence stays silent
    /// while still owning the response (C++ `skip = true`).
    fn queue_worker_move_upgraded_voice(&mut self, id: ObjectId) {
        use crate::game_logic::audio_dispatch_impl::resolve_admitted_per_unit_sound;
        use crate::game_logic::host_gla_worker::WORKER_VOICE_MOVE_UPGRADED;
        let Some(obj) = self.objects.get(&id) else {
            return;
        };
        if let Some(event) =
            resolve_admitted_per_unit_sound(obj.get_template(), WORKER_VOICE_MOVE_UPGRADED)
        {
            let pos = obj.get_position();
            let template_name = obj.get_template().name.clone();
            self.queue_audio_event(
                AudioEventRequest::new(&event)
                    .with_object(id)
                    .with_position(pos)
                    .with_priority(100)
                    .with_unit_response(crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Move)
                    .with_variation_memory(&template_name, WORKER_VOICE_MOVE_UPGRADED),
            );
        }
    }

    /// C++ `pickAndPlayUnitVoiceResponse` — authored Voice.ini plus carbomb extra.
    pub fn queue_picked_unit_voice(
        &mut self,
        unit_ids: &[ObjectId],
        slot: crate::game_logic::audio_dispatch_impl::UnitVoiceSlot,
    ) {
        use crate::game_logic::audio_dispatch_impl::{
            resolve_receiving_unit_voice, resolve_terrorist_in_car_voice,
        };
        // C++ assigns skip-slot voices before testing whether the authored
        // event is valid (`getPerUnitSound` and the fixed `getVoice*` accessors
        // both yield a non-null NoSound object). The first eligible Object
        // therefore owns the slot even when it is silent; scanning must not
        // continue to a later voiced unit. Conditional weapon/salvage upgrades
        // are the only callers that still search for an authored event here.
        let first_unit_wins = first_unit_voice_slot_even_when_silent(slot);
        let mut chosen = None;
        for &id in unit_ids {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if obj.is_kind_of(KindOf::IgnoredInGui) {
                continue;
            }
            let event = resolve_receiving_unit_voice(obj.get_template(), slot);
            let template_name = obj.get_template().name.clone();
            if first_unit_wins {
                chosen = Some((event, id, obj.get_position(), obj.status.is_carbomb, template_name));
                break;
            }
            if let Some(event) = event {
                chosen = Some((Some(event), id, obj.get_position(), obj.status.is_carbomb, template_name));
                break;
            }
        }
        if let Some((event, id, pos, is_carbomb, template_name)) = chosen {
            if let Some(event) = event {
                self.queue_audio_event(
                    AudioEventRequest::new(&event)
                        .with_object(id)
                        .with_position(pos)
                        .with_unit_response(slot)
                        .with_priority(100)
                        // C++ CommandXlat.cpp:687-688 — the template-owned voice
                        // keeps the played variation index across responses.
                        .with_variation_memory(&template_name, slot.ini_key()),
                );
            }
            if is_carbomb {
                let extra = resolve_terrorist_in_car_voice(
                    &self.services.world_services.common().ini.asset_defs.read().misc_audio,
                    slot,
                );
                if let Some(extra) = extra {
                    self.queue_audio_event(
                        AudioEventRequest::new(&extra)
                            .with_object(id)
                            .with_position(pos)
                            .with_unit_response(slot)
                            .with_priority(100),
                    );
                }
            }
        }
    }
}

/// CommandXlat skip slots and fixed low-priority base voices bind their Object
/// before audio validity is known. Conditional attack/salvage upgrades are
/// excluded because their C++ guard is the weapon/damage or explicit validity
/// test, not mere membership in the selection.
fn first_unit_voice_slot_even_when_silent(
    slot: crate::game_logic::audio_dispatch_impl::UnitVoiceSlot,
) -> bool {
    use crate::game_logic::audio_dispatch_impl::UnitVoiceSlot as Slot;

    matches!(
        slot,
        Slot::Select
            | Slot::Move
            | Slot::Attack
            | Slot::AttackAir
            | Slot::Guard
            | Slot::Enter
            | Slot::EnterHostile
            | Slot::Garrison
            | Slot::GetHealed
            | Slot::Unload
            | Slot::Crush
            | Slot::Supply
            | Slot::Repair
            | Slot::BuildResponse
            | Slot::Created
            | Slot::Create
            | Slot::CombatDrop
            | Slot::HackInternet
            | Slot::PrimaryWeaponMode
            | Slot::SecondaryWeaponMode
            | Slot::TertiaryWeaponMode
            | Slot::Bombard
            | Slot::TaskComplete
    )
}
