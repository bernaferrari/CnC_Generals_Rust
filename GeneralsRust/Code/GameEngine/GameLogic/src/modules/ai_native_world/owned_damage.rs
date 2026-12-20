//! Bounded actual ActiveBody hit with synchronous installed AutoHeal callbacks.
use super::*;
use crate::damage::{BodyDamageType, DamageInfo};
use crate::object::behavior::auto_heal_behavior::AutoHealBehaviorModule;
use crate::object::body::active_body::OwnedDamageObservation;
use game_engine::common::thing::module::ModuleInterfaceType;

/// Validated inputs and exact installed callbacks for one synchronous hit.
/// This plan holds handles, never Object/Body loans or copied writable state.
struct PreparedDamage {
    id: ObjectID,
    body: Arc<std::sync::Mutex<dyn crate::modules::BodyModuleInterface>>,
    auto_heals: Vec<crate::object::BehaviorModuleHandle>,
    proxies: Vec<game_engine::common::thing::update_module::UpdateModulePtr>,
    controller: Option<Arc<RwLock<crate::player::Player>>>,
    repulsable: bool,
    sounds: (
        game_engine::common::audio::AudioEventRts,
        game_engine::common::audio::AudioEventRts,
        game_engine::common::audio::AudioEventRts,
    ),
    candidate: DamageInfo,
    observations: OwnedDamageObservation,
}
impl BorrowedAiWorld<'_> {
    /// Native assembly only stages AutoHeal. Admit its actual birth deadline
    /// against this owner before allowing onDamage to awaken it.
    pub fn admit_prepared_auto_heal(&mut self, owner: &Arc<RwLock<Object>>) -> Result<(), String> {
        let (id, handles, proxies) = {
            let object = owner.try_read().map_err(|_| "AutoHeal owner unavailable")?;
            if !self
                .object(object.get_id())
                .is_some_and(|actual| Arc::ptr_eq(&actual, owner))
            {
                return Err("foreign AutoHeal owner".into());
            }
            (
                object.get_id(),
                object.behavior_modules(),
                object.named_update_registrations("AutoHealBehavior"),
            )
        };
        self
            .update_scheduler
            .validate_scheduling_owner(id, owner)?;
        let mut admitted = Vec::new();
        for handle in handles {
            let is_heal = handle
                .try_with_module(|module| -> Result<bool, String> {
                    if let Some(module) =
                        module.as_any_mut().downcast_mut::<AutoHealBehaviorModule>()
                    {
                        module.behavior().validate_owned_damage_callback()?;
                        if module.behavior().is_owned_birth_admitted() {
                            return Err("AutoHeal birth already admitted".into());
                        }
                        Ok(true)
                    } else {
                        Ok(false)
                    }
                })
                .ok_or("AutoHeal module unavailable during admission")??;
            if is_heal {
                admitted.push(handle);
            }
        }
        if admitted.len() != proxies.len() {
            return Err("AutoHeal registration identity mismatch".into());
        }
        let mut wakes = Vec::with_capacity(admitted.len());
        for handle in admitted {
            let wake = handle.with_module(|module| {
                module
                    .as_any_mut()
                    .downcast_mut::<AutoHealBehaviorModule>()
                    .expect("pre-admitted AutoHeal identity")
                    .behavior_mut()
                    .admit_owned_birth(self.services.frame, self.services.random)
                    .expect("pre-admitted AutoHeal birth")
            });
            wakes.push(wake);
        }
        self
            .update_scheduler
            .admit_scheduling_owner(id, Arc::clone(owner));
        for (proxy, wake) in proxies.into_iter().zip(wakes) {
            self
                .update_scheduler
                .register_sleepy_update_module(id, proxy, wake);
        }
        Ok(())
    }
    /// Execute an admitted ordinary hit. Unsupported callback/visual/death
    /// families fail before canonical health changes.
    pub fn attempt_damage_owned(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        damage: &mut DamageInfo,
    ) -> Result<f32, String> {
        if damage.input.damage_type == crate::damage::DamageType::KillPilot {
            return self.attempt_kill_pilot_owned(owner, damage);
        }
        // CPP HiveStructureBody::attemptDamage runs before StructureBody.
        match self.hive_redirect_owned(owner, damage)? {
            Some(HiveOwnedRedirect::Rider(rider)) => {
                return self.attempt_damage_owned(&rider, damage);
            }
            Some(HiveOwnedRedirect::Swallow) => {
                damage.sync_from_input();
                damage.output.actual_damage_dealt = 0.0;
                damage.output.actual_damage_clipped = 0.0;
                damage.output.no_effect = true;
                return Ok(0.0);
            }
            None => {}
        }
        let PreparedDamage {
            id,
            body,
            auto_heals,
            proxies,
            controller,
            repulsable,
            sounds,
            mut candidate,
            observations,
        } = self.prepare_damage_owned(owner, damage)?;
        // The dead marker is observable by onDamage, before score and onDie.
        drop(
            owner
                .try_write()
                .map_err(|_| "damage owner unavailable for commit")?,
        );
        let outcome = {
            let mut body = body.try_lock().map_err(|_| "damage body unavailable")?;
            body.begin_owned_native_damage(&mut candidate, observations)
                .map_err(|error| error.to_string())?
        };
        if outcome.transition.effectively_dead {
            crate::write_or_recover(owner)
                .set_effectively_dead_with_radar(true, self.services.radar)
                .expect("pre-admitted effectively-dead radar edge");
        }
        if !outcome.processed {
            self.finish_damage_shock(owner, &candidate)?;
            *damage = candidate;
            return Ok(damage.output.actual_damage_dealt);
        }
        // Neither the Object nor its Body is borrowed across callbacks.
        // CPP ActiveBody.cpp:573-583: setAttackedBy runs for any amount > 0,
        // before the m_currentHealth < m_prevHealth onDamage gate.
        if outcome.applied {
            if let (Some(victim), Some(source)) = (&controller, self.object(outcome.last_source)) {
                let source_controller = {
                    let source = source
                        .read()
                        .map_err(|_| "recorded damage source poisoned")?;
                    self.controller(&source)
                };
                if let Some(source_controller) = source_controller {
                    let index = source_controller
                        .read()
                        .map_err(|_| "damage source player poisoned")?
                        .get_player_index();
                    victim
                        .write()
                        .map_err(|_| "damage victim player poisoned")?
                        .set_attacked_by_at(index as Int, self.services.frame);
                }
            }
        }
        if outcome.damaged {
            for (handle, proxy) in auto_heals.into_iter().zip(proxies) {
                self
                    .update_scheduler
                    .wake_auto_heal_after_damage(
                        &handle,
                        &proxy,
                        self.current_update.as_ref(),
                        self.services.frame,
                    )
                    .expect("pre-admitted damage callback wake");
            }
            if outcome.transition.changed_state {
                let mut sound = match outcome.transition.damage_state {
                    BodyDamageType::Damaged => sounds.0,
                    BodyDamageType::ReallyDamaged => sounds.1,
                    _ => game_engine::common::audio::AudioEventRts::default(),
                };
                if !sound.get_event_name().is_empty() {
                    sound.set_object_id(id);
                    let _ = self.add_audio_event(&sound);
                }
            }
            // C++ ActiveBody.cpp:46, 626-638: YELLOW_DAMAGE_PERCENT = 0.25f.
            if outcome.previous_health / outcome.max_health > 0.25
                && outcome.current_health / outcome.max_health < 0.25
                && outcome.current_health > 0.0
                && self.services.random.next_u32() % 100 < 25
            {
                let mut fear = sounds.2;
                if !fear.get_event_name().is_empty() {
                    fear.set_object_id(id);
                    let position = *crate::read_or_recover(owner).get_position();
                    fear.set_position(&game_engine::common::system::geometry::Coord3D::new(
                        position.x,
                        position.y,
                        position.z,
                    ));
                    let _ = self.add_audio_event(&fear);
                }
            }
        }
        if outcome.damaged && outcome.current_health <= 0.0 && outcome.previous_health > 0.0 {
            self.finish_native_lethal(owner, &candidate);
        }
        if self.services.rules.enable_repulsors && repulsable {
            owner
                .write()
                .map_err(|_| "damage owner poisoned")?
                .set_status(ObjectStatusTypes::Repulsor.into(), true);
        }
        if outcome.start_second_life {
            // C++ UndeadBody.cpp:68-118: after ActiveBody::attemptDamage finishes,
            // transition body to second life and fire one SlowDeath candidate
            // using GameLogicRandomValue(1, total).
            {
                let mut body = body.try_lock().map_err(|_| "damage body unavailable")?;
                body.finish_owned_second_life(observations.is_structure)
                    .map_err(|error| error.to_string())?;
            }
            let behavior_modules = owner
                .try_read()
                .map_err(|_| "second-life owner unavailable")?
                .behavior_modules();
            let mut total_probability: i32 = 0;
            for module in &behavior_modules {
                module.with_module(|module| {
                    let _ = crate::object::body::undead_body::with_slow_death_interface(
                        module,
                        |slow_death| {
                            if slow_death.is_die_applicable(&candidate) {
                                total_probability +=
                                    slow_death.get_probability_modifier(&candidate);
                            }
                        },
                    );
                });
            }
            if total_probability > 0 {
                let mut roll = self.services.random.next_int(1, total_probability);
                for module in behavior_modules {
                    let mut selected = false;
                    let mut result: Result<(), Box<dyn std::error::Error + Send + Sync>> = Ok(());
                    module.with_module(|module| {
                        let _ = crate::object::body::undead_body::with_slow_death_interface(
                            module,
                            |slow_death| {
                                if slow_death.is_die_applicable(&candidate) {
                                    roll -= slow_death.get_probability_modifier(&candidate);
                                    if roll <= 0 {
                                        selected = true;
                                        result = slow_death.begin_slow_death(&candidate);
                                    }
                                }
                            },
                        );
                    });
                    if selected {
                        result.map_err(|error| error.to_string())?;
                        break;
                    }
                }
            }
        }
        self.finish_damage_shock(owner, &candidate)?;
        *damage = candidate;
        Ok(damage.output.actual_damage_dealt)
    }
    /// C++ ActiveBody.cpp:365-418 DAMAGE_KILLPILOT on the borrowed owner:
    /// vehicles become DISABLED_UNMANNED, deselected, idled and neutral;
    /// alreadyHandled, no modifier, no hull HP. Moving RiderChangeContain bikes are
    /// scored and killed; stationary bikes evacuate and the rider is scored/killed.
    fn attempt_kill_pilot_owned(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        damage: &mut DamageInfo,
    ) -> Result<f32, String> {
        let mut object = owner.try_write().map_err(|_| "damage owner unavailable")?;
        if !self
            .object(object.get_id())
            .is_some_and(|actual| Arc::ptr_eq(&actual, owner))
        {
            return Err("foreign damage owner".into());
        }
        if object.is_effectively_dead() {
            return Err("native damage actor family not admitted".into());
        }
        object
            .get_body_module()
            .ok_or("damage body absent")?
            .try_lock()
            .map_err(|_| "damage body unavailable")?
            .assess_owned_native_damage(damage)
            .map_err(|error| error.to_string())?;
        if object.is_kind_of(KindOf::Vehicle) {
            let rider_change = match object.get_contain() {
                Some(contain) => contain
                    .try_lock()
                    .map_err(|_| "damage contain unavailable")?
                    .is_rider_change_contain(),
                None => false,
            };
            if rider_change {
                // CPP ActiveBody.cpp:376-385 (hq-2qedt.58): a moving bike is
                // scored to the damager, then obj->kill() (sourceless kill).
                let ai = object
                    .get_ai_update_interface()
                    .ok_or("rider-change KillPilot needs AI")?;
                let moving = ai
                    .try_lock()
                    .map_err(|_| "damage ai unavailable")?
                    .is_moving();
                if !moving {
                    // CPP ActiveBody.cpp:386-418: aiEvacuateInstantly, then
                    // damager->scoreTheKill(rider) and rider->kill().
                    let contain = object.get_contain().ok_or("damage contain absent")?;
                    drop(object);
                    let riders = contain
                        .try_lock()
                        .map_err(|_| "damage contain unavailable")?
                        .get_contained_objects()
                        .to_vec();
                    for rider_id in &riders {
                        contain
                            .try_lock()
                            .map_err(|_| "damage contain unavailable")?
                            .remove_from_contain_with_world(*rider_id, false, self)?;
                    }
                    if let Some(rider) = riders.first().and_then(|id| self.object(*id)) {
                        let mut kill = Self::forced_owned_kill_damage(&rider)?;
                        self.validate_damage_owned(&rider, &kill)?;
                        self.validate_native_kill_score(&rider, damage.input.source_id)?;
                        self.score_native_kill(&rider, damage.input.source_id);
                        self.attempt_damage_owned(&rider, &mut kill)?;
                    }
                    damage.sync_from_input();
                    damage.output.actual_damage_dealt = 0.0;
                    damage.output.actual_damage_clipped = 0.0;
                    return Ok(0.0);
                }
                drop(object);
                let mut kill = Self::forced_owned_kill_damage(owner)?;
                self.validate_damage_owned(owner, &kill)?;
                self.validate_native_kill_score(owner, damage.input.source_id)?;
                self.score_native_kill(owner, damage.input.source_id);
                self.attempt_damage_owned(owner, &mut kill)?;
                crate::object::body::active_body::record_neutral_vehicle_sniped();
                damage.sync_from_input();
                damage.output.actual_damage_dealt = 0.0;
                damage.output.actual_damage_clipped = 0.0;
                return Ok(0.0);
            }
            object.set_disabled_unmanned();
            object.deselect_all();
            // CPP ActiveBody aiIdle: the AI reads its owner Object, so the
            // write guard must be released first (else RwLock self-deadlock).
            let ai = object.get_ai_update_interface();
            drop(object);
            if let Some(ai) = ai {
                ai.try_lock()
                    .map_err(|_| "damage ai unavailable")?
                    .ai_idle()
                    .map_err(|error| error.to_string())?;
            }
            let mut object = owner.try_write().map_err(|_| "damage owner unavailable")?;
            object.set_team_to_neutral();
            crate::object::body::active_body::record_neutral_vehicle_sniped();
        }
        damage.sync_from_input();
        damage.output.actual_damage_dealt = 0.0;
        damage.output.actual_damage_clipped = 0.0;
        Ok(0.0)
    }
    /// Validate all current damage/death callbacks without changing health,
    /// scheduling, presentation or the session random stream. Landing uses
    /// this before integrating, then prepares again at the original hit point.
    pub(super) fn validate_damage_owned(
        &self,
        owner: &Arc<RwLock<Object>>,
        damage: &DamageInfo,
    ) -> Result<(), String> {
        self.prepare_damage_owned(owner, damage).map(|_| ())
    }

    /// CPP HiveStructureBody.cpp attemptDamage: a propagated type goes to
    /// SpawnBehavior::getClosestSlave, else OpenContain::getClosestRider
    /// (FROM_CENTER_2D from the shooter); with none, a swallowed type is eaten.
    fn hive_redirect_owned(
        &self,
        owner: &Arc<RwLock<Object>>,
        damage: &DamageInfo,
    ) -> Result<Option<HiveOwnedRedirect>, String> {
        let flags = {
            let object = owner.try_read().map_err(|_| "damage owner unavailable")?;
            let Some(body) = object.get_body_module() else {
                return Ok(None);
            };
            let flags = body
                .try_lock()
                .map_err(|_| "damage body unavailable")?
                .hive_redirect_flags(damage.input.damage_type);
            flags
        };
        // Only a HiveStructureBody propagating this damage type consults its
        // spawn/contain modules (HiveStructureBody.cpp attemptDamage); every
        // other body must not touch unrelated module entries here.
        let Some((propagate, swallow)) = flags else {
            return Ok(None);
        };
        if !propagate {
            return Ok(None);
        }
        let (slaves, contain) = {
            let object = owner.try_read().map_err(|_| "damage owner unavailable")?;
            (
                object.with_spawn_behavior_full_interface(|spawn| spawn.slave_ids()),
                object.get_contain(),
            )
        };
        // C++ checks spawn first, then contain; a missing shooter falls through.
        let riders = match (slaves, contain) {
            (Some(slaves), _) => slaves,
            (None, Some(contain)) => contain
                .try_lock()
                .map_err(|_| "hive contain unavailable")?
                .get_contained_objects()
                .to_vec(),
            (None, None) => return Ok(None),
        };
        let Some(shooter) = self.object(damage.input.source_id) else {
            return Ok(None);
        };
        let pos = *shooter.read().map_err(|_| "hive shooter poisoned")?.get_position();
        let mut closest: Option<(f32, Arc<RwLock<Object>>)> = None;
        for id in riders {
            let Some(rider) = self.object(id) else { continue };
            let p = *rider.read().map_err(|_| "hive rider poisoned")?.get_position();
            let distance = (p.x - pos.x).powi(2) + (p.y - pos.y).powi(2);
            if closest.as_ref().is_none_or(|(best, _)| *best > distance) {
                closest = Some((distance, rider));
            }
        }
        Ok(match closest {
            Some((_, rider)) => Some(HiveOwnedRedirect::Rider(rider)),
            None if swallow => Some(HiveOwnedRedirect::Swallow),
            None => None,
        })
    }

    fn prepare_damage_owned(
        &self,
        owner: &Arc<RwLock<Object>>,
        damage: &DamageInfo,
    ) -> Result<PreparedDamage, String> {
        let (id, body, handles, proxies, is_structure, controller, repulsable, sounds) = {
            let object = owner.try_read().map_err(|_| "damage owner unavailable")?;
            if !self
                .object(object.get_id())
                .is_some_and(|actual| Arc::ptr_eq(&actual, owner))
            {
                return Err("foreign damage owner".into());
            }
            if object.is_effectively_dead()
                || object.get_drawable().is_some()
                || object.is_kind_of(KindOf::Structure)
            {
                return Err("native damage actor family not admitted".into());
            }
            object.controlling_player_id_from_pin()?;
            let controller = self.controller(&object);
            if let Some(player) = &controller {
                if player
                    .try_write()
                    .map_err(|_| "damage player unavailable")?
                    .is_logical_retaliation_mode_enabled()
                {
                    return Err("native retaliation callback not admitted".into());
                }
            }
            (
                object.get_id(),
                object.get_body_module().ok_or("damage body absent")?,
                object.behavior_modules(),
                object.named_update_registrations("AutoHealBehavior"),
                object.is_kind_of(KindOf::Structure),
                controller,
                object.is_kind_of(KindOf::CanBeRepulsed),
                (
                    object.get_template().get_sound_on_damaged(),
                    object.get_template().get_sound_on_really_damaged(),
                    object.get_template().get_voice_fear(),
                ),
            )
        };
        self.validate_damage_containment_owned(owner)?;
        self.validate_damage_shock(owner, damage)?;
        let mut auto_heals = Vec::new();
        for handle in handles {
            let admission = handle
                .try_with_module(|module| -> Result<bool, String> {
                    if let Some(module) =
                        module.as_any_mut().downcast_mut::<AutoHealBehaviorModule>()
                    {
                        module.behavior().validate_owned_damage_callback()?;
                        if !module.behavior().is_owned_birth_admitted() {
                            return Err("AutoHeal birth not admitted".into());
                        }
                        return Ok(true);
                    }
                    Ok(false)
                })
                .ok_or("damage callback module unavailable")??;
            if admission {
                auto_heals.push(handle);
            } else if handle.interface_mask().0 & ModuleInterfaceType::DAMAGE.0 != 0 {
                return Err("native damage module callback not admitted".into());
            }
        }
        if proxies.len() != auto_heals.len() {
            return Err("native damage callback registration mismatch".into());
        }
        for proxy in &proxies {
            self
                .update_scheduler
                .validate_owned_update_wake(proxy)?;
        }
        let mut candidate = damage.clone();
        let source = self.object(candidate.input.source_id);
        let incoming_preferred = match &source {
            Some(source) => {
                let source = source.try_read().map_err(|_| "damage source unavailable")?;
                source.controlling_player_id_from_pin()?;
                candidate.input.source_template = Some(source.get_template().clone());
                Some(
                    source.is_kind_of(KindOf::Vehicle)
                        || source.is_kind_of(KindOf::Infantry)
                        || source.is_faction_structure(),
                )
            }
            None => None,
        };
        let (prior_source, lethal) = {
            let mut body_guard = body.try_lock().map_err(|_| "damage body unavailable")?;
            let prior_source = body_guard
                .get_last_damage_info()
                .map(|damage| damage.input.source_id)
                .unwrap_or(crate::common::INVALID_ID);
            let lethal = body_guard
                .assess_owned_native_damage(&candidate)
                .map_err(|error| error.to_string())?;
            (prior_source, lethal)
        };
        let observations = OwnedDamageObservation {
            frame: self.services.frame,
            is_structure,
            incoming_source_preferred: incoming_preferred,
            previous_source_exists: self.object(prior_source).is_some(),
        };
        if lethal {
            self.validate_native_lethal(owner, &candidate)?;
        }
        Ok(PreparedDamage {
            id,
            body,
            auto_heals,
            proxies,
            controller,
            repulsable,
            sounds,
            candidate,
            observations,
        })
    }
}

enum HiveOwnedRedirect {
    Rider(Arc<RwLock<Object>>),
    Swallow,
}
