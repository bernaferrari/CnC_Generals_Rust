// C++ UpdateModule.h: UPDATE_SLEEP_FOREVER = 0x3fffffff (clamped so offsets cannot overflow).
const UPDATE_SLEEP_FOREVER_FRAMES: UnsignedInt = 0x3fff_ffff;

// Temporary legacy publication must restore an outer synchronous update.
// New scheduling callbacks use their explicit context instead of this slot.
// Slot lives on the bound WorldServices instance (was process TLS).
struct CurUpdateModuleGuard {
    services: Arc<crate::system::engine_stores::WorldServices>,
    previous: Option<UpdateModulePtr>,
}

impl Drop for CurUpdateModuleGuard {
    fn drop(&mut self) {
        let mut slot = self
            .services
            .cur_update_module()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *slot = self.previous.take();
    }
}

fn enter_cur_update_module(module: &UpdateModulePtr) -> CurUpdateModuleGuard {
    let services = crate::system::engine_stores::active_services();
    let previous = {
        let mut slot = services
            .cur_update_module()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        slot.replace(Arc::clone(module))
    };
    CurUpdateModuleGuard { services, previous }
}

pub(crate) fn is_cur_update_module(module: &UpdateModulePtr) -> bool {
    let services = crate::system::engine_stores::active_services();
    let slot = services
        .cur_update_module()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    slot.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, module))
}

/// C++ GameLogic.cpp:3678 / 3718 — `!dis.any() || dis.anyIntersectionWith(...)`.
fn disabled_module_should_process(
    object_disabled: DisabledMaskType,
    module_disabled_types: DisabledMaskType,
) -> bool {
    !object_disabled.any() || object_disabled.intersects(module_disabled_types)
}

/// Borrow only scheduling state, not the mutable match or an ambient singleton.
/// The driving world's logic stream for FireSpread draws. An unbound context
/// (manually constructed fixture without `WorldServices`) yields `hi` like
/// `fire_spread_random_int`, never the ambient route.
struct FireSpreadRandom<'w>(Option<&'w crate::system::engine_stores::WorldServices>);

impl game_engine::common::common_services::LogicRandom for FireSpreadRandom<'_> {
    fn next_u32(&mut self) -> u32 {
        use game_engine::common::common_services::ReceivingLogicRandom;
        self.0.map_or(0, |owner| {
            ReceivingLogicRandom::new(owner.common()).next_u32()
        })
    }

    fn next_int(&mut self, lo: i32, hi: i32) -> i32 {
        use game_engine::common::common_services::ReceivingLogicRandom;
        self.0.map_or(hi, |owner| {
            ReceivingLogicRandom::new(owner.common()).next_int(lo, hi)
        })
    }

    fn next_real(&mut self, lo: f32, hi: f32) -> f32 {
        use game_engine::common::common_services::ReceivingLogicRandom;
        self.0.map_or(hi, |owner| {
            ReceivingLogicRandom::new(owner.common()).next_real(lo, hi)
        })
    }
}

struct UpdateExecutionContext<'a> {
    queue: &'a mut SleepyUpdateQueue,
    normal: &'a mut Vec<NormalUpdateEntry>,
    lookup: &'a mut HashMap<ObjectID, Vec<ModuleIdentity>>,
    current: &'a UpdateModulePtr,
    now: UnsignedInt,
    loading_map: bool,
    upgrade_observation:
        Option<game_engine::common::thing::update_module::UpgradeProductionObservation>,
    objects: &'a HashMap<ObjectID, Arc<RwLock<Object>>>,
    owner_id: ObjectID,
    partition: &'a RwLock<PartitionManager>,
    world: Option<&'a crate::system::engine_stores::WorldServices>,
    normal_cursor: Option<&'a mut usize>,
    minefield_drain: Option<f32>,
    destroy_owner: bool,
    minefield: Option<MinefieldWindow<'a>>,
}

/// C++ GameLogic.cpp:2971–2982 deadline filter: the already-awake ASAP entry
/// and the identical-clock entry are left untouched. Returns the clamped wake
/// only when the heap entry must actually change.
fn changed_registered_wake(
    queue: &SleepyUpdateQueue,
    module: &UpdateModulePtr,
    now: UnsignedInt,
    wake: UnsignedInt,
) -> Option<UnsignedInt> {
    let wake = wake.min(UPDATE_SLEEP_FOREVER_FRAMES);
    let entry = queue.entry_for(module)?;
    if entry.wake_frame == wake
        || (now > 0 && entry.wake_frame == now && wake == now.saturating_add(1))
    {
        return None;
    }
    Some(wake)
}

fn awaken_registered_update(
    queue: &mut SleepyUpdateQueue,
    module: &UpdateModulePtr,
    now: UnsignedInt,
    wake: UnsignedInt,
) {
    let Some(wake) = changed_registered_wake(queue, module, now, wake) else {
        return;
    };
    let mut update = module.write().ok();
    let phase = update.as_ref().map(|update| update.get_update_phase());
    queue.reschedule(module, wake, phase);
    if let (Some(update), Some(phase)) = (&mut update, phase) {
        update.record_scheduled_wake(wake, phase);
    }
}

impl UpdateScheduleContext for UpdateExecutionContext<'_> {
    fn loading_map(&self) -> Option<bool> {
        Some(self.loading_map)
    }

    fn stage_minefield_drain(&mut self, amount: f32) -> bool {
        debug_assert!(self.minefield_drain.is_none());
        self.minefield_drain = Some(amount);
        true
    }

    fn stage_owner_destruction(&mut self) {
        self.destroy_owner = true;
    }

    fn owned_minefield_services(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::OwnedMinefieldServices> {
        self.minefield
            .as_mut()
            .map(|window| window as &mut dyn game_engine::common::thing::update_module::OwnedMinefieldServices)
    }

    fn upgrade_production_observation(
        &self,
    ) -> Option<game_engine::common::thing::update_module::UpgradeProductionObservation> {
        self.upgrade_observation
    }

    fn change_owner_model_conditions(&mut self, clear: u128, set: u128) -> bool {
        let Some(owner) = self.objects.get(&self.owner_id) else {
            return false;
        };
        owner
            .write()
            .expect("production model owner poisoned")
            .clear_and_set_model_condition_flags(
                crate::common::ModelConditionFlags::from_bits_retain(clear),
                crate::common::ModelConditionFlags::from_bits_retain(set),
            );
        true
    }

    fn complete_radar_extension(&mut self) -> bool {
        let Some(owner) = self.objects.get(&self.owner_id) else {
            return false;
        };
        let mut owner = owner.write().expect("RadarUpdate owner poisoned");
        let _ = owner.clear_and_set_model_condition_flags(
            crate::common::ModelConditionFlags::RADAR_EXTENDING,
            crate::common::ModelConditionFlags::RADAR_UPGRADED,
        );
        true
    }

    fn ignite_fire_spread_target(&mut self, object_id: u32) {
        if let Some(owner) = self.objects.get(&object_id).cloned() {
            let mut random = FireSpreadRandom(self.world);
            if let Err(error) = crate::object::behavior::flammable_update::ignite_fire_spread_target(
                &owner,
                &mut random,
                self,
            ) {
                log::debug!("Fire-spread ignition unavailable: {error}");
            }
        }
    }

    fn fire_spread_source_is_aflame(&self, owner_id: u32) -> bool {
        if owner_id != self.owner_id {
            return false;
        }
        self.objects
            .get(&owner_id)
            .and_then(|object| object.read().ok())
            .is_some_and(|object| {
                object
                    .get_status_bits()
                    .contains(crate::common::ObjectStatusMaskType::AFLAME)
            })
    }

    fn closest_fire_spread_target(&self, owner_id: u32, range: f32) -> Option<u32> {
        if owner_id != self.owner_id {
            return None;
        }
        let source_position = *self.objects.get(&owner_id)?.read().ok()?.get_position();
        let partition = self.partition.read().ok()?;
        partition.closest_ordered_candidate(&source_position, range, |id, best_distance| {
            if id == owner_id {
                return None;
            }
            let object = self.objects.get(&id)?.read().ok()?;
            if object.is_destroyed() {
                return None;
            }
            // C++ runs the distance proc before the flammable filter: a
            // candidate failing the strict radius never reaches the module.
            let position = object.get_position();
            let dx = position.x - source_position.x;
            let dy = position.y - source_position.y;
            let dz = position.z - source_position.z;
            let distance = dx * dx + dy * dy + dz * dz;
            (distance < best_distance && object.can_ignite_from_fire_spread())
                .then_some(distance)
        })
    }

    fn create_fire_spread_embers(&mut self, owner_id: u32, ocl: &str) {
        // C++ FireSpreadUpdate.cpp:101 ObjectCreationList::create(d->m_oclEmbers,
        // getObject(), NULL): the burning object is the primary, no secondary.
        // Creation runs while this object's lock is held nowhere else, but the
        // object factory internally borrows the owning GameLogic, so the
        // borrowed-primary path (same as CreateObjectDie) is required.
        if owner_id != self.owner_id {
            return;
        }
        let Some(ocl) = crate::helpers::TheObjectCreationListStore::find_object_creation_list(ocl) else {
            return;
        };
        let Some(owner) = self.objects.get(&owner_id).cloned() else {
            return;
        };
        let Ok(mut owner) = owner.write() else {
            log::debug!("FireSpread owner {owner_id}: ember owner lock unavailable");
            return;
        };
        let ctx = crate::object_creation_list::live_creation_context();
        let _ = ocl.create_with_borrowed_primary(&ctx, &mut owner, crate::common::INVALID_ID);
    }

    fn fire_spread_random_int(&mut self, lo: i32, hi: i32) -> i32 {
        use game_engine::common::common_services::LogicRandom;
        FireSpreadRandom(self.world).next_int(lo, hi)
    }

    fn frame(&self) -> u32 {
        self.now
    }

    fn awaken(&mut self, module: &UpdateModulePtr, wake_frame: u32) {
        // C++ GameLogic.cpp:2965–2969: this update's returned sleep wins.
        if !Arc::ptr_eq(self.current, module) {
            awaken_registered_update(self.queue, module, self.now, wake_frame);
        }
    }

    fn unregister(&mut self, module: &UpdateModulePtr) {
        // Removal is visible before the next callback. Keep the normal-list
        // cursor on the next surviving entry, including self/earlier removal.
        if let Some(cursor) = &mut self.normal_cursor {
            if let Some(index) = self
                .normal
                .iter()
                .position(|entry| Arc::ptr_eq(&entry.module, module))
            {
                if index < **cursor {
                    **cursor -= 1;
                }
            }
        }
        unregister_registered_update(self.queue, self.normal, self.lookup, module);
    }
}

// Registration metadata belongs to the canonical list/heap entry. Remove only
// its owner's keys; admitting a new module must not scan every match object.
fn remove_registration_identity(
    lookup: &mut HashMap<ObjectID, Vec<ModuleIdentity>>,
    owner: ObjectID,
    identity: ModuleIdentity,
) {
    if let Some(modules) = lookup.get_mut(&owner) {
        modules.retain(|entry| *entry != identity);
        if modules.is_empty() {
            lookup.remove(&owner);
        }
    }
}

fn unregister_registered_update(
    queue: &mut SleepyUpdateQueue,
    normal: &mut Vec<NormalUpdateEntry>,
    lookup: &mut HashMap<ObjectID, Vec<ModuleIdentity>>,
    module: &UpdateModulePtr,
) {
    let sleepy_owner = queue.erase(module).map(|entry| entry.object_id);
    let normal_owner = normal
        .iter()
        .find(|entry| Arc::ptr_eq(&entry.module, module))
        .map(|entry| entry.object_id);
    if normal_owner.is_some() {
        normal.retain(|entry| !Arc::ptr_eq(&entry.module, module));
    }
    let identity = ModuleIdentity::of(module);
    for owner in [sleepy_owner, normal_owner].into_iter().flatten() {
        remove_registration_identity(lookup, owner, identity);
    }
}

fn insert_sleepy_registration(
    queue: &mut SleepyUpdateQueue,
    lookup: &mut HashMap<ObjectID, Vec<ModuleIdentity>>,
    object_id: ObjectID,
    module: UpdateModulePtr,
    wake: UnsignedInt,
) {
    lookup
        .entry(object_id)
        .or_default()
        .push(ModuleIdentity::of(&module));
    let phase = {
        let mut update = module.write().expect("scheduled module poisoned");
        let phase = update.get_update_phase();
        update.record_scheduled_wake(wake, phase);
        phase
    };
    queue.push(SleepyUpdateEntry {
        wake_frame: wake,
        phase,
        module,
        object_id,
    });
}

fn awaken_collision_physics(
    queue: &mut SleepyUpdateQueue,
    normal: &mut Vec<NormalUpdateEntry>,
    lookup: &mut HashMap<ObjectID, Vec<ModuleIdentity>>,
    object_id: ObjectID,
    module: &UpdateModulePtr,
    frame: UnsignedInt,
) {
    // PhysicsUpdate.cpp:333. This contact runs after the current update heap
    // has finished. Awake modules already due in this frame keep their wake.
    let wake = frame.saturating_add(1).min(UPDATE_SLEEP_FOREVER_FRAMES);
    if queue.entry_for(module).is_some() {
        awaken_registered_update(queue, module, frame, wake);
    } else if normal
        .iter()
        .any(|entry| entry.object_id == object_id && Arc::ptr_eq(&entry.module, module))
    {
        // Legacy births may have placed the zero-wake grant on the normal list.
        unregister_registered_update(queue, normal, lookup, module);
        insert_sleepy_registration(queue, lookup, object_id, Arc::clone(module), wake);
    }
}

/// Native callbacks borrow the driving scheduler only at their original
/// frame positions; they never select a separate match to run a phase.
pub(crate) trait NativeFrameDriver {
    fn update_module(
        &mut self,
        scheduler: &mut GameLogic,
        ready: &NativeScheduledUpdate,
    ) -> Result<Option<UpdateSleepTime>, String>;

    fn update_ai_phase(&mut self, scheduler: &mut GameLogic) -> Result<(), String>;
}

pub(crate) struct NativeScheduledUpdate {
    pub(crate) object_id: ObjectID,
    pub(crate) module: UpdateModulePtr,
    pub(crate) phase: SleepyUpdatePhase,
    pub(crate) should_process: bool,
}

/// Apply the callback's returned sleep through the already-loaned module
/// runtime (C++ UpdateModule.cpp:61 writes the wake directly). Skips a
/// callback that unregistered itself; never resurrects it.
fn finish_borrowed_scheduled_sleep(
    queue: &mut SleepyUpdateQueue,
    module: &UpdateModulePtr,
    update: &mut dyn UpdateModuleInterface,
    current_frame: UnsignedInt,
    sleep: UpdateSleepTime,
) {
    if queue.index_of(module).is_none() {
        return;
    }
    let next_wake = match sleep {
        UpdateSleepTime::Forever => UPDATE_SLEEP_FOREVER_FRAMES,
        UpdateSleepTime::None => current_frame
            .saturating_add(1)
            .min(UPDATE_SLEEP_FOREVER_FRAMES),
        UpdateSleepTime::Frames(frames) => current_frame
            .saturating_add(frames.max(1))
            .min(UPDATE_SLEEP_FOREVER_FRAMES),
    };
    let phase = update.get_update_phase();
    queue.reschedule(module, next_wake, Some(phase));
    update.record_scheduled_wake(next_wake, phase);
}

impl GameLogic {
    fn due_sleepy_candidate(
        &self,
        current_frame: UnsignedInt,
    ) -> Option<(ObjectID, UpdateModulePtr)> {
        let entry = self.sleepy_updates.peek()?;
        if entry.wake_frame == UPDATE_SLEEP_FOREVER_FRAMES || entry.wake_frame > current_frame {
            return None;
        }
        Some((entry.object_id, Arc::clone(&entry.module)))
    }

    /// Keep the actual heap registration alive through a synchronous callback.
    /// The returned owned identity holds no borrow of this scheduler or world.
    pub(crate) fn next_owned_scheduled_update(
        &mut self,
        current_frame: UnsignedInt,
    ) -> Result<Option<NativeScheduledUpdate>, String> {
        while let Some((object_id, module)) = self.due_sleepy_candidate(current_frame) {
            let Some(owner) = self.objects.get(&object_id) else {
                self.unregister_update_module(object_id, module);
                continue;
            };
            let flags = owner
                .try_read()
                .map_err(|_| "scheduled owner unavailable")?
                .get_disabled_flags();
            let update = module
                .try_read()
                .map_err(|_| "scheduled module already borrowed")?;
            let phase = update.get_update_phase();
            let should_process =
                disabled_module_should_process(flags, update.get_disabled_types_to_process());
            drop(update);
            return Ok(Some(NativeScheduledUpdate {
                object_id,
                module,
                phase,
                should_process,
            }));
        }
        Ok(None)
    }

    pub(crate) fn finish_owned_scheduled_update(
        &mut self,
        current_frame: UnsignedInt,
        update: NativeScheduledUpdate,
        sleep: UpdateSleepTime,
    ) {
        self.finish_scheduled_sleep(&update.module, current_frame, sleep);
    }

    fn finish_scheduled_sleep(
        &mut self,
        module: &UpdateModulePtr,
        current_frame: UnsignedInt,
        sleep: UpdateSleepTime,
    ) {
        // A synchronous callback may unregister itself. Never resurrect it.
        if self.sleepy_updates.index_of(module).is_none() {
            return;
        }
        let mut update = module.write().expect("scheduled module poisoned");
        finish_borrowed_scheduled_sleep(
            &mut self.sleepy_updates,
            module,
            &mut *update,
            current_frame,
            sleep,
        );
    }

    #[cfg(test)]
    fn process_sleepy_updates(&mut self, current_frame: UnsignedInt) {
        self.process_sleepy_updates_with_upgrade_services(current_frame, None, None, None)
            .expect("a legacy-only scheduler cannot fail native dispatch");
    }

    fn process_sleepy_updates_with_upgrade_services(
        &mut self,
        current_frame: UnsignedInt,
        mut services: Option<&mut dyn UpgradeCompletionServices>,
        mut minefield: Option<&mut dyn MinefieldPlacementServices>,
        mut native: Option<&mut dyn NativeFrameDriver>,
    ) -> Result<(), GameLogicError> {
        let loading_map = self.is_loading_map();
        let world = self.owning_world_services();
        let mut minefield_effects = Vec::new();
        // C++ GameLogic.cpp:3698–3736 keeps a module registered during update,
        // then rebalances it immediately before executing the next callback.
        loop {
            let (object_id, module, object_disabled) = if let Some(driver) = native.as_deref_mut() {
                let Some(ready) = self
                    .next_owned_scheduled_update(current_frame)
                    .map_err(GameLogicError::Generic)?
                else {
                    break;
                };
                let sleep = if ready.should_process {
                    driver.update_module(self, &ready).map_err(GameLogicError::Generic)?
                } else {
                    Some(UpdateSleepTime::None)
                };
                if let Some(sleep) = sleep {
                    self.finish_owned_scheduled_update(current_frame, ready, sleep);
                    continue;
                }
                // The due registration already passed the disabled check.
                (ready.object_id, ready.module, None)
            } else {
                let Some((object_id, module)) = self.due_sleepy_candidate(current_frame) else {
                    break;
                };
                let Some(owner) = self.objects.get(&object_id) else {
                    self.unregister_update_module(object_id, module);
                    continue;
                };
                let mask = owner.read().ok().map(|object| object.get_disabled_flags());
                (object_id, module, mask)
            };
            let upgrade_observation = services.as_ref().and_then(|services| {
                self.objects.get(&object_id).map(|owner| {
                    services.observation(
                        &owner.read().expect("production owner poisoned"),
                        self.frame,
                    )
                })
            });
            let mut update = module.write().expect("scheduled module poisoned");
            let should_process = object_disabled.is_none_or(|mask| {
                disabled_module_should_process(mask, update.get_disabled_types_to_process())
            });
            let mut completed_upgrade = None;
            let mut minefield_drain = None;
            let mut destroy_owner = false;
            let sleep = if should_process {
                // Legacy callers still use this bridge; explicit scheduling
                // callbacks below do not discover it or lock GameLogic again.
                let _cur = (services.is_none() && minefield.is_none()).then(|| enter_cur_update_module(&module));
                let mut context = UpdateExecutionContext {
                    queue: &mut self.sleepy_updates,
                    normal: &mut self.normal_updates,
                    lookup: &mut self.module_lookup,
                    current: &module,
                    now: current_frame,
                    loading_map,
                    upgrade_observation,
                    objects: &self.objects,
                    owner_id: object_id,
                    partition: self.partition.as_ref(),
                    world: world.as_deref(),
                    normal_cursor: None,
                    minefield_drain: None,
                    destroy_owner: false,
                    minefield: minefield.as_mut().map(|services| MinefieldWindow {
                        services: &mut **services,
                        objects: &self.objects,
                        object_ids: &mut self.object_ids,
                        effects: &mut minefield_effects,
                        born: Vec::new(),
                    }),
                };
                let result = update.update_scheduled(&mut context);
                if result.is_ok() {
                    minefield_drain = context.minefield_drain;
                    destroy_owner = context.destroy_owner;
                }
                completed_upgrade = update.take_completed_upgrade();
                match result {
                    Ok(sleep) => sleep,
                    Err(error) => {
                        warn!(
                            "Sleepy update module for object {} failed: {}",
                            object_id, error
                        );
                        UpdateSleepTime::None
                    }
                }
            } else {
                UpdateSleepTime::None
            };
            if !destroy_owner
                && minefield_drain.is_none()
                && minefield_effects.is_empty()
                && (completed_upgrade.is_none() || services.is_none())
            {
                finish_borrowed_scheduled_sleep(
                    &mut self.sleepy_updates,
                    &module,
                    &mut *update,
                    current_frame,
                    sleep,
                );
                continue;
            }
            // These effects can reach the same module again. Keep the old
            // wake visible until they finish.
            drop(update);
            if destroy_owner {
                self.destroy_object(object_id);
            }
            if let Some(amount) = minefield_drain {
                self.apply_scheduled_minefield_drain(object_id, &module, amount);
            }
            if let Some(services) = minefield.as_mut() {
                self.apply_minefield_effects(&mut minefield_effects, &mut **services);
            }
            if let (Some(name), Some(services)) = (completed_upgrade, services.as_mut()) {
                self.finish_scheduled_upgrade(&module, object_id, &name, &mut **services);
            }
            self.finish_scheduled_sleep(&module, current_frame, sleep);
        }
        Ok(())
    }

    pub(crate) fn validate_owned_update_wake(
        &self,
        module: &UpdateModulePtr,
    ) -> Result<(), String> {
        if self.sleepy_updates.entry_for(module).is_none() {
            return Err("update proxy belongs to another scheduler or is unregistered".into());
        }
        Ok(())
    }

    /// CPP AIUpdate.cpp936: only shorten an admitted owner's schedule,
    /// and never change the currently executing update's returned sleep.
    pub(crate) fn shorten_owned_update_wake(
        &mut self,
        module: &UpdateModulePtr,
        current: Option<&UpdateModulePtr>,
        now: UnsignedInt,
        wake: UnsignedInt,
    ) -> Result<(), String> {
        let entry = self
            .sleepy_updates
            .entry_for(module)
            .ok_or("update proxy belongs to another scheduler or is unregistered")?;
        // UpdateModule::getWakeFrame returns a delay, or UPDATE_SLEEP_NONE
        // (one) for an already-due entry. Comparing wrapped absolute deadlines
        // here would incorrectly wake a due module near unsigned rollover.
        let delay = wake.wrapping_sub(now);
        let existing_delay = if entry.wake_frame > now {
            entry.wake_frame - now
        } else {
            1
        };
        if delay >= 1 && existing_delay > delay {
            self.awaken_update_module_with_current(module, current, now, wake)?;
        }
        Ok(())
    }

    pub(crate) fn awaken_update_module_with_current(
        &mut self,
        module: &UpdateModulePtr,
        current: Option<&UpdateModulePtr>,
        now: UnsignedInt,
        wake: UnsignedInt,
    ) -> Result<(), String> {
        self.validate_owned_update_wake(module)?;
        if current.is_some_and(|cur| Arc::ptr_eq(cur, module)) {
            return Ok(());
        }
        awaken_registered_update(&mut self.sleepy_updates, module, now, wake);
        Ok(())
    }

    /// Wake a registered module through `update`, the already-loaned runtime
    /// for this proxy. The caller holds the module borrow, so this method
    /// never opens the proxy/entry lock (C++ UpdateModule.cpp:61 writes the
    /// wake directly); the compat caller excludes the current callback before
    /// acquiring this scheduler (GameLogic.cpp:2965–3004).
    pub(crate) fn awaken_borrowed_update(
        &mut self,
        module: &UpdateModulePtr,
        now: UnsignedInt,
        wake: UnsignedInt,
        update: &mut dyn UpdateModuleInterface,
    ) -> Result<(), String> {
        self.validate_owned_update_wake(module)?;
        if let Some(wake) = changed_registered_wake(&self.sleepy_updates, module, now, wake) {
            let phase = update.get_update_phase();
            update.record_scheduled_wake(wake, phase);
            self.sleepy_updates.reschedule(module, wake, Some(phase));
        }
        Ok(())
    }

    /// Apply an OCL override to the newborn object's first installed LifetimeUpdate.
    pub(crate) fn set_ocl_lifetime_range(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        min: u32,
        max: u32,
        random: &mut dyn game_engine::common::common_services::LogicRandom,
    ) -> Result<(), String> {
        use crate::object::behavior::lifetime_update::LifetimeUpdateModule;
        let (entry, proxy) = {
            let object = owner.read().map_err(|_| "LifetimeUpdate owner poisoned")?;
            let id = object.get_id();
            if !self
                .objects
                .get(&id)
                .is_some_and(|actual| Arc::ptr_eq(actual, owner))
            {
                return Err("LifetimeUpdate object does not belong to this scheduler".into());
            }
            let Some((entry, proxy)) =
                object.find_update_module_with_registration("LifetimeUpdate")
            else {
                return Ok(());
            };
            let proxy = proxy.ok_or("LifetimeUpdate registration missing")?;
            (entry, proxy)
        };
        self.validate_owned_update_wake(&proxy)?;
        let now = self.frame;
        entry
            .with_module_downcast::<LifetimeUpdateModule, _, _>(|module| {
                let update = module.behavior_mut();
                let wake = update.set_lifetime_range_at(now, min, max, |lo, hi| {
                    random.next_int(lo, hi)
                });
                if let Some(wake) = changed_registered_wake(&self.sleepy_updates, &proxy, now, wake)
                {
                    let phase = update.get_update_phase();
                    self.sleepy_updates.reschedule(&proxy, wake, Some(phase));
                    update.record_scheduled_wake(wake, phase);
                }
            })
            .ok_or_else(|| "LifetimeUpdate registration has the wrong module".into())
    }

    /// Deliver one installed AutoHeal onDamage wake through its own entry
    /// borrow: the proxy lock is never reopened (C++ UpdateModule.cpp:61
    /// writes the wake directly). `on_damage_at_owned` still runs when `proxy`
    /// is the current update — GameLogic.cpp:2965–2969 only ignores its wake.
    pub(crate) fn wake_auto_heal_after_damage(
        &mut self,
        entry: &crate::object::BehaviorModuleHandle,
        proxy: &UpdateModulePtr,
        current: Option<&UpdateModulePtr>,
        now: u32,
    ) -> Result<(), String> {
        use crate::object::behavior::auto_heal_behavior::AutoHealBehaviorModule;
        self.validate_owned_update_wake(proxy)?;
        entry
            .with_module_downcast::<AutoHealBehaviorModule, _, _>(|module| {
                let behavior = module.behavior_mut();
                let Some(wake) = behavior.on_damage_at_owned(now) else {
                    return;
                };
                if current.is_some_and(|current| Arc::ptr_eq(current, proxy)) {
                    return;
                }
                let Some(wake) =
                    changed_registered_wake(&self.sleepy_updates, proxy, now, wake)
                else {
                    return;
                };
                // The proxy phase was captured from this installed update and
                // does not change. Queue first, then stamp the installed
                // entry, matching the existing awaken sequence.
                let phase = behavior.get_update_phase();
                self.sleepy_updates.reschedule(proxy, wake, Some(phase));
                game_engine::common::thing::module::Module::record_scheduled_wake(
                    module, wake, phase,
                );
            })
            .ok_or_else(|| "AutoHeal registration has the wrong installed module".into())
    }

    /// Deliver the installed AutoHeal onDamage wake for this actual mine.
    /// The firing operation has released the Actor and Body before lending us
    /// the scheduler. AutoHealBehavior.cpp:136–155 changes the existing registration.
    pub(crate) fn wake_auto_heal_after_disarm(&mut self, owner: &Arc<RwLock<Object>>) {
        let registrations = {
            let Ok(actor) = owner.read() else {
                return;
            };
            if !self
                .objects
                .get(&actor.get_id())
                .is_some_and(|actual| Arc::ptr_eq(actual, owner))
            {
                return;
            }
            actor.auto_heal_update_registrations().collect::<Vec<_>>()
        };
        for (entry, proxy) in registrations {
            let _ = self.wake_auto_heal_after_damage(&entry, &proxy, None, self.frame);
        }
    }

    pub fn friend_awaken_update_module(
        &mut self,
        module: &UpdateModulePtr,
        when_to_wake_up: UnsignedInt,
    ) {
        if when_to_wake_up < self.frame {
            warn!(
                "setWakeFrame frame {} is in the past (now={})",
                when_to_wake_up, self.frame
            );
        }
        if !is_cur_update_module(module) {
            awaken_registered_update(
                &mut self.sleepy_updates,
                module,
                self.frame,
                when_to_wake_up,
            );
        }
    }

    /// C++ GameLogic.cpp:2881: parent first, then child, with strict priorities.
    pub fn rebalance_sleepy_update(&mut self, index: usize) {
        self.sleepy_updates.rebalance(index);
    }

    pub fn rebalance_parent_sleepy_update(&mut self, index: usize) -> usize {
        self.sleepy_updates.rebalance_parent(index)
    }

    pub fn rebalance_child_sleepy_update(&mut self, index: usize) -> usize {
        self.sleepy_updates.rebalance_child(index)
    }

    pub fn validate_sleepy_update(&self) {
        self.sleepy_updates.validate();
    }

    /// Process normal (every-frame) update modules
    fn process_normal_updates(&mut self) {
        self.process_normal_updates_with_upgrade_services(None, None);
    }

    fn process_normal_updates_with_upgrade_services(
        &mut self,
        mut services: Option<&mut dyn UpgradeCompletionServices>,
        mut minefield: Option<&mut dyn MinefieldPlacementServices>,
    ) {
        let loading_map = self.is_loading_map();
        let world = self.owning_world_services();
        let mut minefield_effects = Vec::new();
        let phases = [
            SleepyUpdatePhase::Initial,
            SleepyUpdatePhase::Physics,
            SleepyUpdatePhase::Normal,
            SleepyUpdatePhase::Final,
        ];

        for phase in phases {
            let mut cursor = 0;
            while cursor < self.normal_updates.len() {
                let entry = &self.normal_updates[cursor];
                cursor += 1;
                if entry.phase != phase {
                    continue;
                }
                let module_disabled_mask = entry
                    .module
                    .read()
                    .map(|module| module.get_disabled_types_to_process())
                    .unwrap_or_else(|_| DisabledMaskType::empty());

                // Scoped map borrow for the disabled-flag check — no Arc
                // handle clone per entry per phase. A missing object still
                // skips the module; a poisoned lock still reads as "not
                // disabled".
                let object_disabled = match self.objects.get(&entry.object_id) {
                    Some(obj_ref) => obj_ref.read().ok().map(|obj| obj.get_disabled_flags()),
                    None => continue,
                };
                let should_process = match object_disabled {
                    Some(mask) => disabled_module_should_process(mask, module_disabled_mask),
                    None => true,
                };
                if !should_process {
                    continue;
                }

                let object_id = entry.object_id;
                let handle = Arc::clone(&entry.module);
                let upgrade_observation = services.as_ref().and_then(|services| {
                    self.objects.get(&object_id).map(|owner| {
                        services.observation(
                            &owner.read().expect("production owner poisoned"),
                            self.frame,
                        )
                    })
                });
                let mut completed_upgrade = None;
                let mut minefield_drain = None;
                let mut destroy_owner = false;
                let _cur = (services.is_none() && minefield.is_none()).then(|| enter_cur_update_module(&handle));
                if let Ok(mut module) = handle.write() {
                    let mut context = UpdateExecutionContext {
                        queue: &mut self.sleepy_updates,
                        normal: &mut self.normal_updates,
                        lookup: &mut self.module_lookup,
                        current: &handle,
                        now: self.frame,
                        loading_map,
                        upgrade_observation,
                        objects: &self.objects,
                        owner_id: object_id,
                        partition: self.partition.as_ref(),
                        world: world.as_deref(),
                        normal_cursor: Some(&mut cursor),
                        minefield_drain: None,
                        destroy_owner: false,
                        minefield: minefield.as_mut().map(|services| MinefieldWindow {
                            services: &mut **services,
                            objects: &self.objects,
                            object_ids: &mut self.object_ids,
                            effects: &mut minefield_effects,
                            born: Vec::new(),
                        }),
                    };
                    let result = module.update_scheduled(&mut context);
                    if result.is_ok() {
                        minefield_drain = context.minefield_drain;
                        destroy_owner = context.destroy_owner;
                    }
                    completed_upgrade = module.take_completed_upgrade();
                    match result {
                        Ok(UpdateSleepTime::None) => {}
                        Ok(other) => {
                            warn!(
                                "Normal update module for object {} returned sleep {:?}",
                                object_id, other
                            );
                        }
                        Err(e) => {
                            warn!(
                                "Normal update module for object {} failed: {}",
                                object_id, e
                            );
                        }
                    }
                }
                if destroy_owner {
                    self.destroy_object(object_id);
                }
                if let Some(amount) = minefield_drain {
                    self.apply_scheduled_minefield_drain(object_id, &handle, amount);
                }
                if let Some(services) = minefield.as_mut() {
                    self.apply_minefield_effects(&mut minefield_effects, &mut **services);
                }
                if let (Some(name), Some(services)) = (completed_upgrade, services.as_mut()) {
                    self.finish_scheduled_upgrade(&handle, object_id, &name, &mut **services);
                }
            }
        }
    }

    /// Finish the current callback before the next heap entry. A lethal drain
    /// may visit the same installed Minefield as part of Object::onDie.
    fn apply_scheduled_minefield_drain(
        &mut self,
        object_id: ObjectID,
        current: &UpdateModulePtr,
        amount: f32,
    ) {
        let Some(owner) = self.objects.get(&object_id).cloned() else {
            return;
        };
        let Ok(mut owner) = owner.write() else {
            return;
        };
        let mut destroy = |owner: &mut Object| self.destroy_object_with_borrowed_owner(owner);
        if let Err(error) = owner.attempt_minefield_drain(amount, current, &mut destroy) {
            warn!("Scheduled minefield drain for object {object_id} failed: {error}");
        }
    }

    fn finish_scheduled_upgrade(
        &mut self,
        handle: &UpdateModulePtr,
        object_id: ObjectID,
        name: &str,
        services: &mut dyn UpgradeCompletionServices,
    ) {
        // No update-proxy or installed-entry guard is alive across effects.
        let Some(owner) = self.objects.get(&object_id).cloned() else {
            return;
        };
        services.complete(self, object_id, name);
        if !self
            .objects
            .get(&object_id)
            .is_some_and(|current| Arc::ptr_eq(current, &owner))
        {
            return;
        }
        let registered = self
            .module_lookup
            .get(&object_id)
            .is_some_and(|modules| modules.contains(&ModuleIdentity::of(handle)));
        if !registered || !self.objects.contains_key(&object_id) {
            return;
        }
        let mut update = handle.write().expect("production continuation poisoned");
        let loading_map = self.is_loading_map();
        let world = self.owning_world_services();
        let mut context = UpdateExecutionContext {
            queue: &mut self.sleepy_updates,
            normal: &mut self.normal_updates,
            lookup: &mut self.module_lookup,
            current: handle,
            now: self.frame,
            loading_map,
            upgrade_observation: None,
            objects: &self.objects,
            owner_id: object_id,
            partition: self.partition.as_ref(),
            world: world.as_deref(),
            normal_cursor: None,
            minefield_drain: None,
            destroy_owner: false,
            minefield: None,
        };
        update.resume_completed_upgrade(&mut context);
    }

    pub fn get_number_sleepy_updates(&self) -> usize {
        self.sleepy_updates.len()
    }

    // =========================================================================
    // Update Module Registration
    // =========================================================================

    /// The supplied scheduler observes the canonical factory object, without
    /// publishing it to the compatibility registry or replaying creation.
    pub(crate) fn validate_scheduling_owner(
        &self,
        id: ObjectID,
        owner: &Arc<RwLock<Object>>,
    ) -> Result<(), String> {
        if self
            .objects
            .get(&id)
            .is_some_and(|existing| !Arc::ptr_eq(existing, owner))
        {
            return Err("scheduling owner belongs to another factory".into());
        }
        Ok(())
    }
    pub(crate) fn admit_scheduling_owner(&mut self, id: ObjectID, owner: Arc<RwLock<Object>>) {
        self.validate_scheduling_owner(id, &owner)
            .expect("scheduling identity must be pre-admitted");
        self.observe_object_id(id);
        self.objects.entry(id).or_insert(owner);
    }

    /// Register a normal (every-frame) update module
    pub fn register_normal_update_module(&mut self, object_id: ObjectID, module: UpdateModulePtr) {
        // Class phase is immutable; capture it once at registration so the
        // per-phase sweep does not re-lock each entry for every phase.
        let phase = module
            .read()
            .map(|update| update.get_update_phase())
            .unwrap_or(SleepyUpdatePhase::Normal);
        // Move one registration between categories/owners, never duplicate it.
        self.unregister_update_module(object_id, Arc::clone(&module));
        self.module_lookup
            .entry(object_id)
            .or_default()
            .push(ModuleIdentity::of(&module));

        self.normal_updates
            .push(NormalUpdateEntry {
                object_id,
                phase,
                module,
            });
    }

    /// Register a sleepy (delayed) update module
    pub fn register_sleepy_update_module(
        &mut self,
        object_id: ObjectID,
        module: UpdateModulePtr,
        wake_frame: UnsignedInt,
    ) {
        // Move one registration between categories/owners, never duplicate it.
        self.unregister_update_module(object_id, Arc::clone(&module));
        // C++ GameLogic.cpp:3872-3899 — wake 0 (ctor never called setWakeFrame) becomes
        // the current frame, or 1 when the world is still on frame 0, so the module
        // can tick in the same frame it was registered.
        let wake = if wake_frame == 0 {
            self.frame.max(1)
        } else {
            wake_frame.min(UPDATE_SLEEP_FOREVER_FRAMES)
        };

        insert_sleepy_registration(
            &mut self.sleepy_updates,
            &mut self.module_lookup,
            object_id,
            module,
            wake,
        );
    }
    /// True when an AI update is already on the normal list or due at `now + 1` or sooner.
    pub fn ai_update_already_due(&self, object_id: ObjectID, now: UnsignedInt) -> bool {
        let due = now.saturating_add(1);
        for entry in &self.normal_updates {
            if entry.object_id != object_id {
                continue;
            }
            let is_ai = entry
                .module
                .read()
                .ok()
                .map(|proxy| proxy.module_name().contains("AIUpdate"))
                .unwrap_or(false);
            if is_ai {
                return true;
            }
        }
        for entry in self.sleepy_updates.iter() {
            if entry.object_id != object_id || entry.wake_frame > due {
                continue;
            }
            let is_ai = entry
                .module
                .read()
                .ok()
                .map(|proxy| proxy.module_name().contains("AIUpdate"))
                .unwrap_or(false);
            if is_ai {
                return true;
            }
        }
        false
    }

    /// Unregister an update module
    pub fn unregister_update_module(&mut self, _object_id: ObjectID, module: UpdateModulePtr) {
        unregister_registered_update(
            &mut self.sleepy_updates,
            &mut self.normal_updates,
            &mut self.module_lookup,
            &module,
        );
    }

    /// Remove all update modules for an object
    fn remove_updates_for_object(&mut self, object_id: ObjectID) {
        if let Some(entries) = self.module_lookup.remove(&object_id) {
            for module in entries {
                self.sleepy_updates.erase_identity(module);
            }
        }
        self.normal_updates
            .retain(|entry| entry.object_id != object_id);
    }

    /// GameLogic.cpp:5013–5069 rebuilds the heap in Object and module order,
    /// using the module clock restored by UpdateModule::xfer. Only zero from
    /// an older save is replaced by the current frame.
    fn rebuild_sleepy_updates_after_load(&mut self) {
        self.sleepy_updates.clear();
        self.normal_updates.clear();
        self.module_lookup.clear();

        let now = self.frame.clamp(1, UPDATE_SLEEP_FOREVER_FRAMES);
        let mut registrations = Vec::new();
        for object_id in self.all_objects.iter().copied() {
            let Some(object) = self
                .objects
                .get(&object_id)
                .and_then(|object| object.read().ok())
            else {
                continue;
            };
            registrations.extend(object.update_registrations_with_wakes());
            drop(object);
            for (module, saved_wake) in registrations.drain(..) {
                let wake = if saved_wake == 0 {
                    now
                } else {
                    saved_wake.min(UPDATE_SLEEP_FOREVER_FRAMES)
                };
                let phase = if wake == saved_wake {
                    module
                        .read()
                        .expect("scheduled module poisoned")
                        .get_update_phase()
                } else {
                    let mut update = module.write().expect("scheduled module poisoned");
                    let phase = update.get_update_phase();
                    update.record_scheduled_wake(wake, phase);
                    phase
                };
                self.module_lookup
                    .entry(object_id)
                    .or_default()
                    .push(ModuleIdentity::of(&module));
                self.sleepy_updates
                    .append_unbalanced_for_restore(SleepyUpdateEntry {
                        wake_frame: wake,
                        phase,
                        module,
                        object_id,
                    });
            }
        }
        self.remake_sleepy_update();
    }

    /// PARITY_NOTE: GameLogic::pushSleepyUpdate(UpdateModulePtr) C++ line 2907.
    /// Adds a module to the sleepy heap. Wake 0 is current frame (min 1).
    pub fn push_sleepy_update(&mut self, object_id: ObjectID, module: UpdateModulePtr) {
        // C++ pushSleepyUpdate uses the module's next-call frame; wake 0 is "now".
        let wake_frame = self.frame.max(1);
        self.register_sleepy_update_module(object_id, module, wake_frame);
    }

    /// PARITY_NOTE: GameLogic::popSleepyUpdate() C++ line 2930.
    pub fn pop_sleepy_update(&mut self) -> Option<SleepyUpdateEntry> {
        let entry = self.sleepy_updates.pop()?;
        remove_registration_identity(
            &mut self.module_lookup,
            entry.object_id,
            ModuleIdentity::of(&entry.module),
        );
        Some(entry)
    }

    /// PARITY_NOTE: GameLogic::peekSleepyUpdate() C++ line 2920.
    pub fn peek_sleepy_update(&self) -> Option<&SleepyUpdateEntry> {
        self.sleepy_updates.peek()
    }

    /// PARITY_NOTE: GameLogic::eraseSleepyUpdate(Int i) C++ line 2737.
    pub fn erase_sleepy_update(&mut self, target_module: &UpdateModulePtr) {
        if let Some(entry) = self.sleepy_updates.erase(target_module) {
            remove_registration_identity(
                &mut self.module_lookup,
                entry.object_id,
                ModuleIdentity::of(target_module),
            );
        }
    }

    /// C++ GameLogic.cpp:2890: bottom-up child rebalancing, including equal ties.
    pub fn remake_sleepy_update(&mut self) {
        self.sleepy_updates.remake();
    }

    pub fn sleepy_update_count(&self) -> usize {
        self.sleepy_updates.len()
    }

    fn refresh_global_weapon_bonuses(&mut self) {
        self.global_weapon_bonus_set = build_global_weapon_bonus_set();
    }
}

#[cfg(test)]
impl GameLogic {
    pub(crate) fn sleepy_entry_for(
        &self,
        module: &UpdateModulePtr,
    ) -> Option<(ObjectID, UnsignedInt)> {
        self.sleepy_updates
            .iter()
            .find(|entry| Arc::ptr_eq(&entry.module, module))
            .map(|entry| (entry.object_id, entry.wake_frame))
    }
}

#[cfg(test)]
mod sleepy_parity_tests {
    use super::*;
    use crate::common::DisabledType;
    use crate::modules::UpdateModuleInterface;
    use crate::object::Object;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct CountingUpdate {
        count: Arc<AtomicU32>,
        disabled: DisabledMaskType,
        sleep: UpdateSleepTime,
    }

    impl UpdateModuleInterface for CountingUpdate {
        fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
            self.count.fetch_add(1, Ordering::SeqCst);
            Ok(self.sleep)
        }

        fn get_disabled_types_to_process(&self) -> DisabledMaskType {
            self.disabled
        }
    }

    pub(super) fn counting_ptr(
        disabled: DisabledMaskType,
        sleep: UpdateSleepTime,
    ) -> (UpdateModulePtr, Arc<AtomicU32>) {
        let count = Arc::new(AtomicU32::new(0));
        let module: UpdateModulePtr = Arc::new(RwLock::new(CountingUpdate {
            count: Arc::clone(&count),
            disabled,
            sleep,
        }));
        (module, count)
    }

    fn insert_test_object(logic: &mut GameLogic, id: ObjectID) {
        let object = Arc::new(RwLock::new(Object::new_test(id, 100.0)));
        logic.objects.insert(id, object);
    }

    #[test]
    fn native_callback_can_retire_its_due_proxy_before_legacy_dispatch() {
        struct Driver {
            native: UpdateModulePtr,
            selected: bool,
        }

        impl NativeFrameDriver for Driver {
            fn update_module(
                &mut self,
                scheduler: &mut GameLogic,
                ready: &NativeScheduledUpdate,
            ) -> Result<Option<UpdateSleepTime>, String> {
                if Arc::ptr_eq(&ready.module, &self.native) {
                    // Native callbacks may reenter the registration. The
                    // dispatch loans never write-lock this proxy around them.
                    assert!(ready.module.try_write().is_ok());
                    scheduler.unregister_update_module(ready.object_id, Arc::clone(&ready.module));
                    self.selected = true;
                    return Ok(Some(UpdateSleepTime::Frames(7)));
                }
                assert!(self.selected);
                Ok(None)
            }

            fn update_ai_phase(&mut self, _: &mut GameLogic) -> Result<(), String> {
                unreachable!("this exercises only the scheduled module phase")
            }
        }

        let mut logic = GameLogic::new();
        logic.frame = 1;
        insert_test_object(&mut logic, 1);
        insert_test_object(&mut logic, 2);
        let (native, native_legacy_calls) =
            counting_ptr(DisabledMaskType::none(), UpdateSleepTime::None);
        let (legacy, legacy_calls) =
            counting_ptr(DisabledMaskType::none(), UpdateSleepTime::Frames(7));
        logic.register_sleepy_update_module(1, Arc::clone(&native), 1);
        logic.register_sleepy_update_module(2, Arc::clone(&legacy), 2);
        let mut driver = Driver { native, selected: false };

        logic
            .process_sleepy_updates_with_upgrade_services(2, None, None, Some(&mut driver))
            .unwrap();

        assert_eq!(native_legacy_calls.load(Ordering::SeqCst), 0);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
        assert_eq!(logic.sleepy_entry_for(&driver.native), None);
        assert_eq!(logic.sleepy_entry_for(&legacy), Some((2, 9)));
    }

    #[test]
    fn actual_scheduler_updates_saved_clock_after_registration_awaken_and_sleep() {
        struct SavedClockUpdate {
            raw: Arc<AtomicU32>,
        }
        impl UpdateModuleInterface for SavedClockUpdate {
            fn record_scheduled_wake(&mut self, frame: u32, phase: SleepyUpdatePhase) {
                self.raw
                    .store((frame << 2) | phase as u32, Ordering::Relaxed);
            }
            fn get_update_phase(&self) -> SleepyUpdatePhase {
                SleepyUpdatePhase::Initial
            }
            fn update(
                &mut self,
            ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
                Ok(UpdateSleepTime::Frames(7))
            }
        }
        let mut factory = crate::object::object_factory::ObjectFactory::new();
        let mut logic = GameLogic::new();
        let id = factory
            .prepare_object(
                &mut logic,
                Arc::new(crate::common::DefaultThingTemplate::new(
                    "SavedClockOwner".into(),
                )),
                crate::common::Coord3D::new(0.0, 0.0, 0.0),
                None,
                crate::object::object_factory::ObjectCreationFlags::NO_AI,
            )
            .unwrap();
        let owner = factory.get_object(id).unwrap().get_base_object().unwrap();
        logic.admit_scheduling_owner(id, owner);
        let raw = Arc::new(AtomicU32::new(0));
        let module: UpdateModulePtr = Arc::new(RwLock::new(SavedClockUpdate {
            raw: Arc::clone(&raw),
        }));
        logic.frame = 17;
        logic.register_sleepy_update_module(id, Arc::clone(&module), 23);
        assert_eq!(raw.load(Ordering::Relaxed), 23 << 2);
        logic.friend_awaken_update_module(&module, 19);
        assert_eq!(raw.load(Ordering::Relaxed), 19 << 2);
        logic.process_sleepy_updates(18);
        assert_eq!(raw.load(Ordering::Relaxed), 19 << 2);
        logic.process_sleepy_updates(19);
        assert_eq!(raw.load(Ordering::Relaxed), 26 << 2);
        assert_eq!(logic.sleepy_entry_for(&module), Some((id, 26)));
    }

    #[test]
    fn friend_awaken_ignores_call_from_inside_current_module_update() {
        // C++ GameLogic.cpp:2965-2969 — setWakeFrame from inside update() is ignored.
        let mut logic = GameLogic::new();
        logic.frame = 4;
        let (module, _ticks) = counting_ptr(DisabledMaskType::empty(), UpdateSleepTime::None);
        logic.register_sleepy_update_module(11, Arc::clone(&module), 10);

        let _guard = enter_cur_update_module(&module);
        logic.friend_awaken_update_module(&module, 4);
        drop(_guard);

        let (object_id, wake) = logic
            .sleepy_entry_for(&module)
            .expect("module stays on heap");
        assert_eq!(object_id, 11);
        assert_eq!(
            wake, 10,
            "inside-update awaken must not rewrite the wake frame"
        );
    }

    #[test]
    fn friend_awaken_keeps_already_awake_now_when_asked_now_plus_one() {
        // C++ GameLogic.cpp:2974-2982 — already awake at `now`; UPDATE_SLEEP_NONE
        // (now+1) must not defer this frame.
        let mut logic = GameLogic::new();
        logic.frame = 5;
        let (module, _ticks) = counting_ptr(DisabledMaskType::empty(), UpdateSleepTime::None);
        logic.register_sleepy_update_module(22, Arc::clone(&module), 5);

        logic.friend_awaken_update_module(&module, 6);

        let (object_id, wake) = logic
            .sleepy_entry_for(&module)
            .expect("module stays on heap");
        assert_eq!(object_id, 22);
        assert_eq!(wake, 5);
        assert_eq!(logic.sleepy_update_count(), 1, "must not duplicate-push");
    }

    #[test]
    fn friend_awaken_same_frame_is_idempotent_and_keeps_object_id() {
        // C++ GameLogic.cpp:2971-2972 — already scheduled for this frame.
        // Pre-fix used entries.first() after retain, stealing another object's id.
        let mut logic = GameLogic::new();
        logic.frame = 3;
        let (first, _first_ticks) = counting_ptr(DisabledMaskType::empty(), UpdateSleepTime::None);
        let (second, _second_ticks) =
            counting_ptr(DisabledMaskType::empty(), UpdateSleepTime::None);
        logic.register_sleepy_update_module(100, Arc::clone(&first), 20);
        logic.register_sleepy_update_module(200, Arc::clone(&second), 30);

        logic.friend_awaken_update_module(&first, 20);
        logic.friend_awaken_update_module(&first, 8);

        assert_eq!(logic.sleepy_update_count(), 2, "no duplicate heap push");
        let (object_id, wake) = logic
            .sleepy_entry_for(&first)
            .expect("first module remains");
        assert_eq!(object_id, 100, "awaken must keep the owning object_id");
        assert_eq!(wake, 8);
        let (other_id, other_wake) = logic
            .sleepy_entry_for(&second)
            .expect("second module remains");
        assert_eq!(other_id, 200);
        assert_eq!(other_wake, 30);
    }

    #[test]
    fn friend_awaken_clamps_past_forever_and_keeps_module_in_heap() {
        // C++ UpdateModule.h friend_setNextCallFrame clamps to UPDATE_SLEEP_FOREVER.
        let mut logic = GameLogic::new();
        logic.frame = 2;
        let (module, _ticks) = counting_ptr(DisabledMaskType::empty(), UpdateSleepTime::Forever);
        logic.register_sleepy_update_module(33, Arc::clone(&module), 9);
        logic.friend_awaken_update_module(&module, u32::MAX);
        let (_, wake) = logic.sleepy_entry_for(&module).expect("kept in heap");
        assert_eq!(wake, UPDATE_SLEEP_FOREVER_FRAMES);
    }

    #[test]
    fn disabled_gate_uses_any_intersection_not_subset() {
        // C++ GameLogic.cpp:3718-3720 — process if !dis.any() || any intersection.
        // Object EMP|HELD, module HELD: C++ runs; old Rust subset skipped EMP leftover.
        let mut logic = GameLogic::new();
        logic.frame = 4;
        insert_test_object(&mut logic, 44);
        {
            let mut guard = logic
                .objects
                .get(&44)
                .expect("test object inserted")
                .write()
                .expect("object lock");
            guard.set_disabled(DisabledType::DisabledEmp);
            guard.set_disabled(DisabledType::Held);
        }

        let (intersection, intersection_ticks) =
            counting_ptr(DisabledMaskType::HELD, UpdateSleepTime::Forever);
        logic.register_sleepy_update_module(44, Arc::clone(&intersection), 4);
        logic.process_sleepy_updates(4);
        assert_eq!(
            intersection_ticks.load(Ordering::SeqCst),
            1,
            "any intersection with disabledTypesToProcess must run the module"
        );

        let (no_overlap, no_overlap_ticks) = counting_ptr(
            DisabledMaskType::DISABLED_UNDERPOWERED,
            UpdateSleepTime::Forever,
        );
        logic.register_sleepy_update_module(44, Arc::clone(&no_overlap), 4);
        logic.process_sleepy_updates(4);
        assert_eq!(
            no_overlap_ticks.load(Ordering::SeqCst),
            0,
            "no intersection must skip the module"
        );

        insert_test_object(&mut logic, 45);
        let (always, always_ticks) =
            counting_ptr(DisabledMaskType::empty(), UpdateSleepTime::Forever);
        logic.register_sleepy_update_module(45, Arc::clone(&always), 4);
        logic.process_sleepy_updates(4);
        assert_eq!(
            always_ticks.load(Ordering::SeqCst),
            1,
            "undisabled objects always process"
        );
    }

    #[test]
    fn register_wake_zero_is_now_and_ticks_same_frame() {
        // C++ GameLogic.cpp:3872-3899 — wake 0 → now (min 1), can tick this frame.
        let mut logic = GameLogic::new();
        logic.frame = 7;
        insert_test_object(&mut logic, 55);
        let (module, ticks) = counting_ptr(DisabledMaskType::empty(), UpdateSleepTime::Forever);
        logic.register_sleepy_update_module(55, Arc::clone(&module), 0);

        let (_, wake) = logic.sleepy_entry_for(&module).expect("registered");
        assert_eq!(wake, 7, "wake 0 must become current frame, not now+1");

        logic.process_sleepy_updates(7);
        assert_eq!(
            ticks.load(Ordering::SeqCst),
            1,
            "new object module must be eligible on the registration frame"
        );
    }

    #[test]
    fn register_wake_zero_on_frame_zero_becomes_one() {
        let mut logic = GameLogic::new();
        assert_eq!(logic.frame, 0);
        let (module, _ticks) = counting_ptr(DisabledMaskType::empty(), UpdateSleepTime::None);
        logic.register_sleepy_update_module(66, Arc::clone(&module), 0);
        let (_, wake) = logic.sleepy_entry_for(&module).expect("registered");
        assert_eq!(wake, 1);
    }
}

#[cfg(test)]
mod sleepy_context_tests;

#[cfg(test)]
mod sleepy_forever_tests;
