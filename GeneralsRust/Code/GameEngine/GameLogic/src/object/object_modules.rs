//! Split-out inherent `module accessors and install helpers` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;
use crate::object::behavior::behavior_module::PPInfo;

#[cfg(test)]
mod contain_installation_tests;

#[cfg(test)]
mod garrison_admission_tests;

#[cfg(test)]
mod physics_installation_tests;

#[cfg(test)]
mod body_installation_tests;

#[cfg(test)]
mod body_rubble_tests;

#[cfg(test)]
mod authored_armor_tests;

/// Retains the one installed module while its callback releases the Object
/// borrow. No dock state is copied or reconstructed.
#[derive(Clone)]
pub(crate) struct DockUpdateHandle {
    entry: Arc<ModuleEntry>,
}

impl DockUpdateHandle {
    pub(crate) fn with_dock<R>(
        &self,
        f: impl FnOnce(&mut dyn DockUpdateInterface) -> R,
    ) -> Option<R> {
        self.entry
            .with_module(|module| module.get_dock_update_interface().map(f))
    }
}

/// Adapt the value/ObjectID Common parking seam into the legacy GameLogic
/// parking query. The only template input consumed by the legacy interface is
/// the authored ProducedAtHelipad bit; defection is intentionally separate
/// GameLogic-owned control.
struct CommonParkingPlaceAdapter<'a> {
    behavior: &'a mut dyn game_engine::common::thing::module::ParkingPlaceBehavior,
}

impl crate::object::behavior::behavior_module::ParkingPlaceBehaviorInterface
    for CommonParkingPlaceAdapter<'_>
{
    fn should_reserve_door_when_queued(&self, thing_template: &ObjectTemplate) -> Bool {
        self.behavior
            .should_reserve_door_when_queued(thing_template.is_kind_of(KindOf::ProducedAtHelipad))
    }

    fn has_available_space_for(&self, thing_template: &ObjectTemplate) -> Bool {
        self.behavior
            .has_available_space_for(thing_template.is_kind_of(KindOf::ProducedAtHelipad))
    }

    fn has_reserved_space(&self, id: ObjectID) -> Bool {
        self.behavior.has_reserved_space(id)
    }

    fn get_space_index(&self, id: ObjectID) -> Int {
        self.behavior.get_space_index(id)
    }

    fn reserve_space(&mut self, id: ObjectID, parking_offset: Real, info: &mut PPInfo) -> Bool {
        self.behavior.reserve_space(id, parking_offset, info)
    }

    fn release_space(&mut self, id: ObjectID) {
        self.behavior.release_space(id)
    }

    fn reserve_runway(&mut self, id: ObjectID, for_landing: Bool) -> Bool {
        self.behavior.reserve_runway(id, for_landing)
    }

    fn calc_pp_info(&self, id: ObjectID, info: &mut PPInfo) {
        self.behavior.calc_pp_info(id, info)
    }

    fn release_runway(&mut self, id: ObjectID) {
        self.behavior.release_runway(id)
    }

    fn get_runway_count(&self) -> Int {
        self.behavior.get_runway_count()
    }

    fn get_runway_reservation(
        &mut self,
        runway: Int,
        reservation_type: crate::object::behavior::behavior_module::RunwayReservationType,
    ) -> ObjectID {
        self.behavior
            .get_runway_reservation(runway, reservation_type)
    }

    fn transfer_runway_reservation_to_next_in_line_for_takeoff(&mut self, id: ObjectID) {
        self.behavior
            .transfer_runway_reservation_to_next_in_line_for_takeoff(id)
    }

    fn get_approach_height(&self) -> Real {
        self.behavior.get_approach_height()
    }

    fn get_landing_deck_height_offset(&self) -> Real {
        self.behavior.get_landing_deck_height_offset()
    }

    fn set_healee(&mut self, healee: Option<ObjectID>, add: Bool) {
        self.behavior.set_healee(healee, add)
    }

    fn kill_all_parked_units(&mut self) {
        self.behavior.kill_all_parked_units()
    }

    fn calc_best_parking_assignment(
        &mut self,
        id: ObjectID,
        pos: &mut Coord3D,
        old_index: Option<&mut Int>,
        new_index: Option<&mut Int>,
    ) -> Bool {
        self.behavior
            .calc_best_parking_assignment(id, pos, old_index, new_index)
    }

    fn get_taxi_locations(&self, id: ObjectID) -> Option<&Vec<Coord3D>> {
        self.behavior.get_taxi_locations(id)
    }

    fn get_creation_locations(&self, id: ObjectID) -> Option<&Vec<Coord3D>> {
        self.behavior.get_creation_locations(id)
    }
}

impl Object {
    // Module access
    pub fn get_body_module(&self) -> Option<Arc<Mutex<dyn BodyModuleInterface>>> {
        self.body.clone()
    }

    /// Resolve an interface-handle-list index into the single module list.
    ///
    /// The per-interface lists store indices into `modules` (mirroring the C++
    /// `m_moduleList` + friend-array layout). Indices are only appended/cleared
    /// in step with `modules`; once the list is released during destruction the
    /// indices no longer resolve, so out-of-range lookups yield `None`.
    fn interface_entry(&self, index: usize) -> Option<&Arc<ModuleEntry>> {
        self.modules.get(index)
    }

    /// Iterate the module entries referenced by an interface-handle index list.
    pub(super) fn interface_entries(
        &self,
        indices: &[usize],
    ) -> impl Iterator<Item = &Arc<ModuleEntry>> {
        indices
            .iter()
            .filter_map(move |index| self.modules.get(*index))
    }

    /// Snapshot (Arc-cloned) entries for an interface-handle index list, for
    /// sites that must escape the `self` borrow (e.g. `&mut self` callbacks).
    pub(super) fn interface_entry_snapshots(&self, indices: &[usize]) -> Vec<Arc<ModuleEntry>> {
        self.interface_entries(indices).cloned().collect()
    }

    /// Compatibility alias that mirrors the original C++ Object API.
    pub fn get_body(&self) -> Option<Arc<Mutex<dyn BodyModuleInterface>>> {
        self.get_body_module()
    }

    #[allow(dead_code)]
    pub(crate) fn set_body_module(&mut self, body: Option<Arc<Mutex<dyn BodyModuleInterface>>>) {
        self.body = body;
    }

    pub fn get_contain(&self) -> Option<Arc<Mutex<dyn ContainModuleInterface>>> {
        self.contain.clone()
    }

    pub fn set_contain(&mut self, contain: Option<Arc<Mutex<dyn ContainModuleInterface>>>) {
        self.contain = contain;
    }

    /// Mark whether this object is currently transporting occupants (used by containment modules).
    pub fn set_is_transporting(&mut self, transporting: Bool) {
        self.is_transporting = transporting;
    }

    /// Whether this object currently holds occupants.
    pub fn is_transporting(&self) -> Bool {
        self.is_transporting
    }

    pub fn get_stealth(&self) -> Option<StealthUpdateHandle> {
        self.stealth.as_ref().map(|stealth| Arc::clone(&stealth.controller))
    }

    pub fn get_stealth_module(&self) -> Option<StealthUpdateHandle> {
        self.get_stealth()
    }

    pub fn is_stealthed(&self) -> bool {
        self.test_status(ObjectStatusTypes::Stealthed)
    }

    pub fn set_stealth_module(&mut self, controller: StealthUpdateHandle) {
        let disguise_identity = controller
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .disguise_identity_handle();
        self.stealth = Some(InstalledStealth {
            controller,
            disguise_identity,
        });
    }

    pub fn disguise_identity(&self) -> Option<crate::stealth_update::DisguiseIdentity> {
        self.stealth.as_ref()?.disguise_identity.read().clone()
    }

    pub fn disguised_player_index(&self) -> Option<Int> {
        self.stealth
            .as_ref()?
            .disguise_identity
            .read()
            .as_ref()
            .map(|identity| identity.player_index)
    }

    pub(crate) fn identity_to_copy_for_disguise(
        &self,
    ) -> Option<crate::stealth_update::DisguiseIdentity> {
        let player_index = self.get_controlling_player_id()? as Int;
        self.disguise_identity().or_else(|| {
            Some(crate::stealth_update::DisguiseIdentity {
                template_name: self.get_template_name().to_owned(),
                player_index,
            })
        })
    }

    pub fn get_ai_update_interface(&self) -> Option<Arc<Mutex<dyn AIUpdateInterface>>> {
        self.ai.clone()
    }

    /// Mutable access to AI update interface (note: Arc<Mutex<>> already provides interior mutability)
    pub fn get_ai_update_interface_mut(&mut self) -> Option<Arc<Mutex<dyn AIUpdateInterface>>> {
        self.ai.clone()
    }

    pub fn get_ai(&self) -> Option<Arc<Mutex<dyn AIUpdateInterface>>> {
        self.get_ai_update_interface()
    }

    pub fn set_ai_update_interface(&mut self, ai: Option<Arc<Mutex<dyn AIUpdateInterface>>>) {
        self.ai = ai;
    }

    pub fn attach_ai_update_to_module(&mut self, ai: Arc<Mutex<dyn AIUpdateInterface>>) {
        for entry in &self.modules {
            entry.with_module(|module| {
                if let Some(ai_module) = (module as &mut dyn Any)
                    .downcast_mut::<crate::object::update::ai_update_interface::AIUpdateInterfaceModule>()
                {
                    ai_module.set_runtime_ai(Arc::clone(&ai));
                } else if let Some(dozer_module) = (module as &mut dyn Any)
                    .downcast_mut::<crate::object::update::ai_update::dozer_ai_update::DozerAIUpdateModule>()
                {
                    dozer_module.set_runtime_ai(Arc::clone(&ai));
                }
            });
        }
    }

    pub(crate) fn dock_update_handle(&self) -> Option<DockUpdateHandle> {
        self.modules
            .iter()
            .find(|entry| entry.has_dock_update)
            .map(|entry| DockUpdateHandle {
                entry: Arc::clone(entry),
            })
    }

    /// Invoke a callback with the first dock update interface found.
    pub fn with_dock_update_interface<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(&mut dyn DockUpdateInterface) -> R,
    {
        let mut func = func;
        for entry in &self.modules {
            let result =
                entry.with_module(|module| module.get_dock_update_interface().map(&mut func));

            if result.is_some() {
                return result;
            }
        }
        None
    }

    /// Invoke a callback with the first railed transport dock update interface found.
    pub fn with_railed_transport_dock_update_interface<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(&mut dyn RailedTransportDockUpdateInterface) -> R,
    {
        let mut func = func;
        for entry in &self.modules {
            let result = entry.with_module(|module| {
                module
                    .get_railed_transport_dock_update_interface()
                    .map(&mut func)
            });

            if result.is_some() {
                return result;
            }
        }
        None
    }

    /// Invoke a callback with the first horde update interface found.
    pub fn with_horde_update_interface<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(&mut dyn crate::modules::HordeUpdateInterface) -> R,
    {
        let mut func = func;
        for entry in &self.modules {
            let result =
                entry.with_module(|module| module.get_horde_update_interface().map(&mut func));

            if result.is_some() {
                return result;
            }
        }
        None
    }

    pub fn with_overcharge_behavior_interface<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(
            &mut dyn crate::object::behavior::behavior_module::OverchargeBehaviorInterface,
        ) -> R,
    {
        let mut func = func;
        for entry in &self.modules {
            let result = entry
                .with_module(|module| module.get_overcharge_behavior_interface().map(&mut func));

            if result.is_some() {
                return result;
            }
        }

        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let result = {
                let Ok(mut guard) = behavior.access() else {
                    continue;
                };
                guard.get_overcharge_behavior_interface().map(&mut func)
            };
            if result.is_some() {
                return result;
            }
        }
        None
    }

    pub fn with_power_plant_update_interface<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(&mut dyn PowerPlantUpdateInterface) -> R,
    {
        let mut func = func;
        let mut found = None;
        for entry in &self.modules {
            let result = entry
                .with_module(|module| module.get_power_plant_update_interface().map(&mut func));
            if result.is_some() {
                found = result;
            }
        }

        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let result = {
                let Ok(mut guard) = behavior.access() else {
                    continue;
                };
                guard.get_power_plant_update_interface().map(&mut func)
            };
            if result.is_some() {
                found = result;
            }
        }
        found
    }

    pub fn with_radar_update_interface<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(&mut dyn game_engine::common::thing::module::RadarUpdateInterface) -> R,
    {
        let mut func = func;
        for entry in &self.modules {
            let result =
                entry.with_module(|module| module.get_radar_update_interface().map(&mut func));
            if result.is_some() {
                return result;
            }
        }
        None
    }

    /// Extend the first authored RadarUpdate on this exact owner. Drawable
    /// publication precedes deadline/active state just as in C++ extendRadar.
    pub fn extend_radar_at(&mut self, frame: UnsignedInt) {
        let Some(entry) = self
            .modules
            .iter()
            .find(|entry| {
                entry.name().as_str() == "RadarUpdate"
                    && (entry.mask().0 & ModuleInterfaceType::UPDATE.0) != 0
            })
            .cloned()
        else {
            return;
        };
        self.set_model_condition_state(ModelConditionFlags::RADAR_EXTENDING);
        entry.with_module(|module| {
            if let Some(radar) = module
                .as_any_mut()
                .downcast_mut::<crate::object::behavior::radar_update::RadarUpdateModule>(
            ) {
                radar.behavior_mut().extended_at(frame);
            }
        });
    }

    /// Invoke a callback with the first exit interface found.
    pub fn with_object_exit_interface<F, R>(&self, func: F) -> Option<R>
    where
        F: FnOnce(&mut dyn ExitInterface) -> R,
    {
        let mut exit_interface = self.get_object_exit_interface()?;
        Some(func(exit_interface.interface_mut()))
    }

    /// First module entry matching the class name with the UPDATE interface
    /// (C++ Object.cpp:2847 first-match lookup; INTENSE_DEBUG only diagnoses
    /// duplicate classes).
    fn find_update_module_entry(&self, module_name: &str) -> Option<(usize, &Arc<ModuleEntry>)> {
        let name = AsciiString::from(module_name);
        self.modules.iter().enumerate().find(|(_, entry)| {
            entry.name() == &name && (entry.mask().0 & ModuleInterfaceType::UPDATE.0) != 0
        })
    }

    /// Find an update module by name.
    /// Matches C++ Object::FindUpdateModule but routed through module entries.
    pub fn find_update_module(&self, module_name: &str) -> Option<BehaviorModuleHandle> {
        self.find_update_module_entry(module_name)
            .map(|(_, entry)| BehaviorModuleHandle::new(Arc::clone(entry)))
    }

    /// The first-match module plus the proxy registered for that exact
    /// installation, so wake scheduling resolves a single authored instance
    /// (FireSpreadUpdate.cpp:139-145 wakes `this` only).
    pub(crate) fn find_update_module_with_registration(
        &self,
        module_name: &str,
    ) -> Option<(BehaviorModuleHandle, Option<UpdateModulePtr>)> {
        let (index, entry) = self.find_update_module_entry(module_name)?;
        let registration = self
            .update_module_registrations
            .iter()
            .find(|registration| registration.module_index == Some(index))
            .map(|registration| Arc::clone(&registration.module));
        Some((BehaviorModuleHandle::new(Arc::clone(entry)), registration))
    }

    /// Exact registration whose installed entry carries this module-data
    /// handle. No class fallback or data lock: the authored handle is unique
    /// per module/tag on one object, and an ambiguous match must not wake an
    /// arbitrary sibling (UpdateModule.cpp:61 wakes `this`).
    pub(crate) fn find_update_registration_by_data(
        &self,
        data: &ModuleDataHandle,
    ) -> Option<UpdateModulePtr> {
        let mut registrations = self
            .update_module_registrations
            .iter()
            .filter(|registration| {
                registration
                    .module_index
                    .and_then(|index| self.modules.get(index))
                    .is_some_and(|entry| ModuleDataHandle::ptr_eq(entry.data(), data))
            });
        let registration = registrations.next()?;
        if registrations.next().is_some() {
            return None;
        }
        Some(Arc::clone(&registration.module))
    }

    /// Install an update module after construction (tests / internal harnesses).
    #[cfg(any(test, feature = "internal"))]
    pub fn install_update_module(
        &mut self,
        name: &str,
        module: Box<dyn Module>,
        module_data: ModuleDataHandle,
    ) {
        let entry = Arc::new(ModuleEntry::new(
            AsciiString::from(name),
            AsciiString::new(),
            ModuleInterfaceType::UPDATE,
            module_data,
            module,
        ));
        self.modules.push(Arc::clone(&entry));
        self.update_module_handles.push(self.modules.len() - 1);
        self.rebuild_behavior_list();
    }

    /// Install a module with an explicit interface mask (tests / internal harnesses).
    #[cfg(any(test, feature = "internal"))]
    pub fn install_module_for_test(
        &mut self,
        name: &str,
        module: Box<dyn Module>,
        module_data: ModuleDataHandle,
        mask: ModuleInterfaceType,
    ) {
        let entry = Arc::new(ModuleEntry::new(
            AsciiString::from(name),
            AsciiString::new(),
            mask,
            module_data,
            module,
        ));
        if (mask.0 & ModuleInterfaceType::DESTROY.0) != 0 {
            // The die list stores indices into `modules`; the entry lands at
            // the next slot.
            self.die_module_handles.push(self.modules.len());
        }
        if (mask.0 & ModuleInterfaceType::DAMAGE.0) != 0 {
            // Damage walks get_behavior_modules(); keep the entry on `modules`.
        }
        self.modules.push(entry);
        self.rebuild_behavior_list();
    }

    /// Find a legacy behavior module by name (behavior list only).
    pub fn find_update_behavior(&self, module_name: &str) -> Option<BehaviorInterfaceHandle> {
        self.behaviors
            .iter()
            .find(|module| module.matches_name(module_name))
            .cloned()
    }

    /// Find a module by its NameKeyType (matches C++ Object::findModule).
    /// This is the primary module lookup used for inter-module communication.
    ///
    /// # Arguments
    /// * `key` - The NameKeyType generated from the module class name
    ///
    /// # Returns
    /// The matching module entry if found, or None
    ///
    /// # C++ Reference
    /// Object.cpp:2847 - Object::findModule(NameKeyType key)
    pub fn find_module_by_name_key(&self, key: NameKeyType) -> Option<Arc<ModuleEntry>> {
        // Search through module entries by name key. The C++-order behavior
        // pass was a no-op here: it only matched-and-broke into this same
        // entry search (behavior handles mirror module entries via
        // `TemplateModuleBehavior`), so the per-behavior locks it took bought
        // nothing.
        for entry in &self.modules {
            if entry.module_name_key() == key {
                return Some(Arc::clone(entry));
            }
        }

        None
    }

    /// Find a module by its module tag name key.
    /// Module tags are unique identifiers assigned per-object instance.
    ///
    /// # Arguments
    /// * `tag_key` - The NameKeyType of the module tag
    ///
    /// # Returns
    /// The matching module entry if found, or None
    pub fn find_module_by_tag_key(&self, tag_key: NameKeyType) -> Option<Arc<ModuleEntry>> {
        for entry in &self.modules {
            if entry.module_tag_key() == tag_key {
                return Some(Arc::clone(entry));
            }
        }
        None
    }

    /// Find a module by name string (convenience wrapper around find_module_by_name_key).
    ///
    /// # Arguments
    /// * `module_name` - The module class name (e.g., "ToppleUpdate")
    ///
    /// # Returns
    /// The matching module entry if found, or None
    pub fn find_module_by_name(&self, module_name: &str) -> Option<Arc<ModuleEntry>> {
        let key = crate::common::name_key_generate(module_name);
        self.find_module_by_name_key(key)
    }

    pub fn with_update_behavior_downcast<T: 'static, F, R>(
        &self,
        module_name: &str,
        func: F,
    ) -> Option<R>
    where
        F: FnOnce(&mut T) -> R,
    {
        let mut behavior = self.find_update_behavior(module_name)?;
        let mut guard = behavior.access().ok()?;
        behavior_with_downcast::<T, _, _>(&mut *guard, func)
    }

    pub fn get_behavior_modules(&self) -> Vec<BehaviorInterfaceHandle> {
        self.behaviors.iter().cloned().collect()
    }

    pub(crate) fn status_damage_helper(
        &mut self,
    ) -> Option<&mut crate::object::helper::StatusDamageHelper> {
        self.status_damage_helper.as_deref_mut()
    }

    pub fn has_ctor_helpers(&self) -> bool {
        self.smc_helper.is_some()
            && self.status_damage_helper.is_some()
            && self.subdual_damage_helper.is_some()
    }

    /// C++ Object.cpp:299-384 — helpers first on `m_behaviors`, then template modules.
    pub(super) fn install_ctor_helpers(&mut self, repulsors_enabled: Option<bool>) {
        // Object.cpp:301-305 — always ObjectSMCHelper / ModuleTag_SMCHelper.
        if self.smc_helper.is_none() {
            self.smc_helper = Some(crate::object::helper::ObjectSMCHelper::new(
                crate::object::helper::ObjectSMCHelperModuleData::new(),
            ));
        }

        // Object.cpp:307-335 — InactiveBody cannot take special damage.
        let inactive_body = self
            .thing_template
            .as_ref()
            .get_behavior_module_info()
            .iter()
            .any(|entry| entry.name.as_str().eq_ignore_ascii_case("InactiveBody"));
        if !inactive_body {
            if self.status_damage_helper.is_none() {
                self.status_damage_helper =
                    Some(Box::new(crate::object::helper::StatusDamageHelper::new(
                        self.id,
                        crate::object::helper::StatusDamageHelperModuleData::new(),
                    )));
            }
            if self.subdual_damage_helper.is_none() {
                self.subdual_damage_helper =
                    Some(Box::new(crate::object::helper::SubdualDamageHelper::new(
                        self.id,
                        crate::object::helper::SubdualDamageHelperModuleData::new(),
                    )));
            }
        }

        // Object.cpp:337-347 — TheAI && enableRepulsors && KINDOF_CAN_BE_REPULSED.
        if self.repulsor_helper.is_none()
            && self.thing_template.is_kind_of(KindOf::CanBeRepulsed)
            && repulsors_enabled.unwrap_or_else(compatibility_repulsors_enabled)
        {
            self.repulsor_helper = Some(crate::object::helper::ObjectRepulsorHelper::new(
                crate::object::helper::ObjectRepulsorHelperModuleData::new(),
            ));
        }

        // Object.cpp:354-362 — shrubbery cannot defect.
        if self.defection_helper.is_none() && !self.thing_template.is_kind_of(KindOf::Shrubbery) {
            self.defection_helper = Some(crate::object::helper::ObjectDefectionHelper::new(
                crate::object::helper::ObjectDefectionHelperModuleData::new(),
            ));
        }

        // Object.cpp:364-384 — weapon helpers only if the template can have a weapon.
        if template_can_possibly_have_any_weapon(self.thing_template.as_ref()) {
            if self.ws_helper.is_none() {
                self.ws_helper = Some(Box::new(
                    crate::object::helper::ObjectWeaponStatusHelper::new(
                        crate::object::helper::ObjectWeaponStatusHelperModuleData::new(),
                        true,
                    ),
                ));
            }
            if self.firing_tracker.is_none() {
                self.firing_tracker = Some(Box::new(FiringTracker::new(self.id)));
            }
            if self.temp_weapon_bonus_helper.is_none() {
                self.temp_weapon_bonus_helper =
                    Some(Box::new(crate::object::helper::TempWeaponBonusHelper::new(
                        self.id,
                        crate::object::helper::TempWeaponBonusHelperModuleData::new(),
                    )));
            }
        }

        self.rebuild_behavior_list();
    }

    /// C++ Object.cpp:458-462 — call onObjectCreated in m_behaviors list order
    /// after helpers + template modules are all installed.
    pub(super) fn invoke_on_object_created_after_install(
        object: &Arc<RwLock<Self>>,
        mut cave_system: Option<&mut crate::system::cave_system::CaveSystem>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // C++ callbacks can resolve and mutate their owner. Snapshot only the
        // installed module handles, releasing the owner before entering them.
        let (modules, unpublished) = {
            let owner = object
                .read()
                .map_err(|_| "object lock poisoned before creation callbacks")?;
            #[cfg(test)]
            LAST_ON_CREATED_SIBLING_COUNT
                .store(owner.behaviors.len(), std::sync::atomic::Ordering::Relaxed);
            (owner.modules.clone(), !owner.ambient_lifecycle_admitted)
        };
        for entry in &modules {
            entry.with_module(|module| {
                if entry.name.as_str().eq_ignore_ascii_case("CaveContain")
                    && matches!(
                        crate::contain_module_overrides::ContainModuleDataKind::from_module_data(
                            &*module.get_module_data()
                        ),
                        Some(crate::contain_module_overrides::ContainModuleDataKind::Cave(_))
                    )
                {
                    if let (Some(system), Some(contain)) = (
                        cave_system.as_deref_mut(),
                        crate::contain_module_overrides::contain_handle_for_module(module),
                    ) {
                        let result: Result<(), String> = (|| {
                            let mut contain = contain
                                .lock()
                                .map_err(|_| "cave contain poisoned".to_string())?;
                            contain
                                .on_owner_created_with_cave(system)
                                .ok_or_else(|| "cave creation callback absent".to_string())?
                                .map_err(|error| error.to_string())
                        })();
                        if let Err(error) = result {
                            warn!("CaveContain on_owner_created failed: {}", error);
                        }
                        return;
                    }
                }
                if unpublished {
                    if let Some(contain) =
                        crate::contain_module_overrides::contain_handle_for_module(module)
                    {
                        if contain
                            .lock()
                            .expect("construction contain poisoned")
                            .owned_tunnel_creation_needed()
                            .is_some()
                        {
                            // Tunnel registration requires the receiving Player tracker.
                            // Preserve its pending creation edge for the native callback.
                            return;
                        }
                    }
                }
                module.on_object_created()
            });
        }
        Ok(())
    }

    /// `get_behavior_modules()` == C++ Object.cpp:299-384 helper order, then template modules.
    pub(super) fn rebuild_behavior_list(&mut self) {
        let mut behaviors = Vec::new();
        if self.smc_helper.is_some() {
            behaviors.push(BehaviorInterfaceHandle::helper("ObjectSMCHelper"));
        }
        if self.status_damage_helper.is_some() {
            behaviors.push(BehaviorInterfaceHandle::helper("StatusDamageHelper"));
        }
        if self.subdual_damage_helper.is_some() {
            behaviors.push(BehaviorInterfaceHandle::helper("SubdualDamageHelper"));
        }
        if self.repulsor_helper.is_some() {
            behaviors.push(BehaviorInterfaceHandle::helper("ObjectRepulsorHelper"));
        }
        if self.defection_helper.is_some() {
            behaviors.push(BehaviorInterfaceHandle::helper("ObjectDefectionHelper"));
        }
        if self.ws_helper.is_some() {
            behaviors.push(BehaviorInterfaceHandle::helper("ObjectWeaponStatusHelper"));
        }
        if self.firing_tracker.is_some() {
            behaviors.push(BehaviorInterfaceHandle::helper("FiringTracker"));
        }
        if self.temp_weapon_bonus_helper.is_some() {
            behaviors.push(BehaviorInterfaceHandle::helper("TempWeaponBonusHelper"));
        }
        for entry in &self.modules {
            behaviors.push(BehaviorInterfaceHandle::template(Arc::clone(entry)));
        }
        self.behaviors = behaviors;
    }

    /// Tags written for ctor helpers in C++ Object::xfer v9 module-list order.
    pub(crate) fn ctor_helper_xfer_tags(&self) -> Vec<&'static str> {
        let mut tags = Vec::new();
        if self.smc_helper.is_some() {
            tags.push(super::object_xfer::HELPER_TAG_SMC);
        }
        if self.status_damage_helper.is_some() {
            tags.push(super::object_xfer::HELPER_TAG_STATUS);
        }
        if self.subdual_damage_helper.is_some() {
            tags.push(super::object_xfer::HELPER_TAG_SUBDUAL);
        }
        if self.repulsor_helper.is_some() {
            tags.push(super::object_xfer::HELPER_TAG_REPULSOR);
        }
        if self.defection_helper.is_some() {
            tags.push(super::object_xfer::HELPER_TAG_DEFECTION);
        }
        if self.ws_helper.is_some() {
            tags.push(super::object_xfer::HELPER_TAG_WEAPON_STATUS);
        }
        if self.firing_tracker.is_some() {
            tags.push(super::object_xfer::HELPER_TAG_FIRING_TRACKER);
        }
        if self.temp_weapon_bonus_helper.is_some() {
            tags.push(super::object_xfer::HELPER_TAG_TEMP_WEAPON_BONUS);
        }
        tags
    }

    /// Borrow-first flammable module lookup (no outer Object Arc required).
    pub fn find_flammable_update_module(&self) -> Option<BehaviorInterfaceHandle> {
        for mut module in self.get_behavior_modules() {
            let would_ignite = {
                let Ok(module_guard) = module.try_access() else {
                    continue;
                };
                module_guard
                    .as_any()
                    .downcast_ref::<crate::object::behavior::flammable_update::FlammableUpdate>()
                    .map(|flammable| flammable.would_ignite())
                    .unwrap_or(false)
            };
            if would_ignite {
                return Some(module);
            }
        }
        None
    }

    /// C++ `PartitionFilterFlammable::allow`:
    /// the first installed `FlammableUpdate` decides whether the object can be
    /// ignited by a neighboring fire. Without an installed entry there is no
    /// C++ module to ask.
    pub(crate) fn can_ignite_from_fire_spread(&self) -> bool {
        let Some(module) = self.find_update_module("FlammableUpdate") else {
            return false;
        };
        module
            .try_with_module(|module| {
                module
                    .as_any_mut()
                    .downcast_mut::<crate::contain_module_overrides::ActiveBehaviorModule<
                        crate::object::behavior::flammable_update::FlammableUpdate,
                    >>()
                    .is_some_and(|module| module.behavior_mut().would_ignite())
            })
            .unwrap_or(false)
    }

    pub fn with_spawn_behavior_full_interface<R, F>(&self, f: F) -> Option<R>
    where
        F: FnMut(&mut dyn crate::object::behavior::spawn_behavior::SpawnBehaviorInterface) -> R,
    {
        let mut f = f;
        for entry in &self.modules {
            let result = entry.with_module(|module| {
                module_spawn_behavior_full_interface(module).map(&mut f)
            });

            if result.is_some() {
                return result;
            }
        }
        None
    }

    pub fn with_slaved_update_interface<R, F>(&self, f: F) -> Option<R>
    where
        F: FnMut(&mut dyn SlavedUpdateInterface) -> R,
    {
        let mut f = f;
        for entry in &self.modules {
            let result = entry.with_module(|module| {
                module_slaved_update_interface(module).map(&mut f)
            });

            if result.is_some() {
                return result;
            }
        }

        None
    }
    pub fn copy_module_entries(&self) -> Vec<Arc<ModuleEntry>> {
        self.modules.clone()
    }

    pub fn enslave_first_in(
        entries: &[Arc<ModuleEntry>],
        master_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        for entry in entries {
            let mut enslaved = false;
            let mut error = None;
            entry.with_module(|module| {
                if let Some(slaved) = module_slaved_update_interface(module) {
                    if let Err(err) = slaved.on_enslave(master_id) {
                        error = Some(err);
                    } else {
                        enslaved = true;
                    }
                }
            });
            if let Some(err) = error {
                return Err(err);
            }
            if enslaved {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn get_object_exit_interface(&self) -> Option<ExitInterfaceHandle> {
        for entry in &self.modules {
            let has_exit =
                entry.with_module(|module| module.get_production_exit_behavior().is_some());
            if has_exit {
                return Some(ExitInterfaceHandle::module(Arc::clone(entry)));
            }
        }

        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let has_exit = {
                let Ok(mut guard) = behavior.access() else {
                    continue;
                };
                guard.get_update_exit_interface().is_some()
            };

            if has_exit {
                return Some(ExitInterfaceHandle::behavior(behavior));
            }
        }

        if let Some(contain) = &self.contain {
            return Some(ExitInterfaceHandle::contain(Arc::clone(contain)));
        }

        None
    }

    /// C++ ContainModuleInterface::getContainExitInterface. Not the production exit.
    pub fn get_contain_exit_interface(&self) -> Option<ExitInterfaceHandle> {
        self.contain
            .as_ref()
            .map(|contain| ExitInterfaceHandle::contain(Arc::clone(contain)))
    }

    pub fn get_physics(&self) -> Option<PhysicsInterfaceHandle> {
        self.physics.clone()
    }

    pub fn set_physics(&mut self, physics: Option<impl Into<PhysicsInterfaceHandle>>) {
        self.physics = physics.map(Into::into);
    }

    /// Get mutable access to physics behavior
    /// Returns a descriptor borrowing the canonical installed physics state.
    pub fn get_physics_mut(&mut self) -> Option<PhysicsInterfaceHandle> {
        self.physics.clone()
    }

    /// Iterate over modules that advertise a given interface mask.
    #[must_use]
    pub fn modules_with_interface(
        &self,
        interface: ModuleInterfaceType,
    ) -> Vec<BehaviorModuleHandle> {
        self.modules
            .iter()
            .filter(|entry| (entry.mask().0 & interface.0) != 0)
            .map(|entry| BehaviorModuleHandle::new(Arc::clone(entry)))
            .collect()
    }

    /// Retrieve all registered behavior modules.
    pub fn behavior_modules(&self) -> Vec<BehaviorModuleHandle> {
        self.modules
            .iter()
            .cloned()
            .map(BehaviorModuleHandle::new)
            .collect()
    }

    /// Retrieve a module by its logical name.
    pub fn module_by_name(&self, name: &AsciiString) -> Option<BehaviorModuleHandle> {
        self.modules
            .iter()
            .find(|entry| entry.name() == name)
            .cloned()
            .map(BehaviorModuleHandle::new)
    }

    /// Retrieve a module by its tag identifier.
    pub fn module_by_tag(&self, tag: &AsciiString) -> Option<BehaviorModuleHandle> {
        self.modules
            .iter()
            .find(|entry| entry.tag() == tag)
            .cloned()
            .map(BehaviorModuleHandle::new)
    }

    /// Retrieve draw modules currently attached to the object.
    pub fn drawable_modules(&self) -> Vec<DrawableModuleHandle> {
        self.drawable
            .as_ref()
            .and_then(|drawable| drawable.read().ok().map(|guard| guard.modules()))
            .unwrap_or_default()
    }

    /// Retrieve draw modules that advertise the supplied interface flags.
    pub fn drawable_modules_with_interface(
        &self,
        interface: ModuleInterfaceType,
    ) -> Vec<DrawableModuleHandle> {
        self.drawable
            .as_ref()
            .and_then(|drawable| {
                drawable
                    .read()
                    .ok()
                    .map(|guard| guard.modules_with_interface(interface))
            })
            .unwrap_or_default()
    }

    /// Retrieve drawable/client-update modules that advertise the CLIENT_UPDATE interface.
    pub fn client_update_modules(&self) -> Vec<DrawableModuleHandle> {
        self.drawable_modules_with_interface(ModuleInterfaceType::CLIENT_UPDATE)
    }

    // Private helper methods
    #[cfg(test)]
    pub(crate) fn harness_module_catalog_for_test() -> ModuleFactory {
        let mut catalog = ModuleFactory::new();
        crate::object::object_lifecycle::configure_harness_module_catalog(&mut catalog)
            .expect("harness module catalog registrations");
        catalog
    }

    #[cfg(test)]
    pub(crate) fn init_modules_with_catalog_for_test(
        object: &Arc<RwLock<Self>>,
        thing_template: &dyn ThingTemplate,
        catalog: &ModuleFactory,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        object
            .write()
            .map_err(|_| "object lock poisoned before detached harness module admission")?
            .ambient_lifecycle_admitted = false;
        Self::init_modules_preparing_ai_with_lookup(
            object,
            thing_template,
            false,
            None,
            None,
            Some(catalog),
            None,
            None,
            None,
            None,
        )
    }

    #[cfg(test)]
    pub(crate) fn init_modules_with_harness_catalog_for_test(
        object: &Arc<RwLock<Self>>,
        thing_template: &dyn ThingTemplate,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let catalog = Self::harness_module_catalog_for_test();
        Self::init_modules_with_catalog_for_test(object, thing_template, &catalog)
    }

    pub(super) fn init_modules_for(
        object: &Arc<RwLock<Self>>,
        thing_template: &dyn ThingTemplate,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Self::init_modules_preparing_ai(object, thing_template, false)
    }

    pub(super) fn init_modules_preparing_ai(
        object: &Arc<RwLock<Self>>,
        thing_template: &dyn ThingTemplate,
        prepare_unit_ai: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Self::init_modules_preparing_ai_with_lookup(
            object,
            thing_template,
            prepare_unit_ai,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
    }

    pub(super) fn init_modules_preparing_ai_with_lookup(
        object: &Arc<RwLock<Self>>,
        thing_template: &dyn ThingTemplate,
        prepare_unit_ai: bool,
        lookup: Option<&mut crate::locomotor::LocomotorTemplateLookup<'_>>,
        body_definitions: Option<&Arc<crate::object::body::active_body::BodyDefinitionCatalog>>,
        module_factory: Option<&ModuleFactory>,
        cave_system: Option<crate::object::ObjectWorld>,
        module_birth_frame: Option<u32>,
        repulsors_enabled: Option<bool>,
        caves: Option<&mut crate::system::cave_system::CaveSystem>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let unpublished = !object
            .read()
            .map_err(|_| "object poisoned before module admission")?
            .ambient_lifecycle_admitted;
        // The receiving owner chooses constructors before assembly. No catalog
        // reconstruction or ambient descriptor publication can replace them here.
        if unpublished && module_factory.is_none() {
            return Err("unpublished module assembly requires its receiving catalog".into());
        }
        let thing_handle = Arc::new(ObjectThingHandle::with_world_and_birth_frame(
            object,
            cave_system.clone(),
            module_birth_frame,
        ));
        let module_handle: Arc<dyn ModuleThing> = thing_handle.clone();
        let mut modules_to_install: Vec<Arc<ModuleEntry>> = Vec::new();

        let mut install_behavior_modules = |factory: &ModuleFactory| -> Result<(), String> {
            for entry in thing_template.get_behavior_module_info().iter() {
                let module_name = entry.name.clone();
                let module_data = entry.data.clone();
                let module_data_for_entry = module_data.clone();
                let interface_mask = entry.interface_flags();

                match factory.new_module(
                    module_handle.clone(),
                    &module_name,
                    module_data,
                    ModuleType::Behavior,
                ) {
                    Ok(module) => {
                        // Object.cpp:388-403 caches the newly created body
                        // before the next authored module is constructed. Inactive
                        // construction effects also reach this exact owner here.
                        if (interface_mask.0 & ModuleInterfaceType::BODY.0) != 0 {
                            let mut owner = object
                                .write()
                                .map_err(|_| "object lock poisoned during body installation")?;
                            crate::contain_module_overrides::install_body_for_module_with_definitions(
                                module.as_ref(),
                                &mut owner,
                                body_definitions,
                            )?;
                        }
                        // C++ Object.cpp:458-462 — onObjectCreated runs only after
                        // every helper + template module is installed.
                        modules_to_install.push(Arc::new(ModuleEntry::new(
                            module_name,
                            entry.module_tag.clone(),
                            interface_mask,
                            module_data_for_entry,
                            module,
                        )));
                    }
                    Err(err) => {
                        if unpublished {
                            return Err(err);
                        }
                        let object_id = object
                            .read()
                            .ok()
                            .map(|guard| guard.id)
                            .unwrap_or(INVALID_ID);
                        warn!(
                            "Failed to instantiate behavior module '{}' for object {}: {}",
                            module_name, object_id, err
                        );
                    }
                }
            }
            Ok(())
        };

        let Some(factory) = module_factory else {
            return Err("published module assembly requires its receiving catalog".into());
        };
        install_behavior_modules(factory)?;

        {
            let mut guard = object
                .write()
                .map_err(|_| "object lock poisoned during module installation")?;

            guard.modules.extend(modules_to_install.into_iter());
            guard.body_module_handles.clear();
            guard.die_module_handles.clear();
            guard.update_module_handles.clear();
            guard.collide_module_handles.clear();
            guard.contain_module_handles.clear();
            guard.upgrade_module_handles.clear();

            // Borrow the Object directly so its module list and interface
            // lists are disjoint fields. Masks are immutable values; filling
            // the lists needs no temporary snapshot allocation.
            {
                let owner: &mut Object = &mut guard;
                for (index, entry) in owner.modules.iter().enumerate() {
                    let mask = entry.mask();
                    if (mask.0 & ModuleInterfaceType::BODY.0) != 0 {
                        owner.body_module_handles.push(index);
                    }
                    if (mask.0 & ModuleInterfaceType::DIE.0) != 0 {
                        owner.die_module_handles.push(index);
                    }
                    if (mask.0 & ModuleInterfaceType::UPDATE.0) != 0
                        && (mask.0 & ModuleInterfaceType::CONTAIN.0) == 0
                    {
                        owner.update_module_handles.push(index);
                    }
                    if (mask.0 & ModuleInterfaceType::COLLIDE.0) != 0 {
                        owner.collide_module_handles.push(index);
                    }
                    if (mask.0 & ModuleInterfaceType::CONTAIN.0) != 0 {
                        owner.contain_module_handles.push(index);
                    }
                    if (mask.0 & ModuleInterfaceType::UPGRADE.0) != 0 {
                        owner.upgrade_module_handles.push(index);
                    }
                }
            }

            // C++ Object.cpp:406–412 installs m_contain from the same authored
            // module instance before ANY onObjectCreated callback (458–462).
            // Preserve authored order even for malformed duplicate containers,
            // whose release-build C++ behavior selects the last interface.
            for position in 0..guard.contain_module_handles.len() {
                let index = guard.contain_module_handles[position];
                let handle = guard.modules[index].with_module(|module| {
                    crate::contain_module_overrides::contain_handle_for_module(module)
                });
                if let Some(handle) = handle {
                    guard.set_contain(Some(handle));
                }
            }

            // C++ Object.cpp:430–436 exposes the physics interface from the
            // same authored module before onObjectCreated. Bind the exact
            // construction owner while we already hold its Object borrow.
            for index in 0..guard.modules.len() {
                let entry = &guard.modules[index];
                if entry.name() != "PhysicsBehavior" {
                    continue;
                }
                let installed = entry.with_module(|module| {
                    let Some(module) = module
                        .as_any_mut()
                        .downcast_mut::<crate::contain_module_overrides::ActiveBehaviorModule<
                        crate::object::behavior::physics_update::PhysicsBehaviorUpdate,
                    >>() else {
                        return false;
                    };
                    module
                        .behavior_mut()
                        .bind_construction_owner(object, guard.id);
                    true
                });
                if installed {
                    // The cache retains this entry. No temporary list is needed
                    // while its Object's module list is already borrowed.
                    let physics = PhysicsInterfaceHandle::from_module(BehaviorModuleHandle::new(
                        Arc::clone(entry),
                    ));
                    guard.set_physics(Some(physics));
                }
            }

            for index in 0..guard.modules.len() {
                let entry = &guard.modules[index];
                if !entry.has_stealth {
                    continue;
                }
                let handle = entry.with_module(|module| {
                    let module = module
                        .as_any_mut()
                        .downcast_mut::<crate::stealth_update::StealthUpdateModule>()
                        .expect("typed stealth metadata");
                    module.bind_construction_owner(object, unpublished)
                });
                guard.set_stealth_module(handle);
            }

            #[cfg(feature = "allow_surrender")]
            if guard.contain.is_none() {
                for index in guard.contain_module_handles.clone() {
                    let entry = guard.modules.get(index);
                    let Some(entry) = entry else {
                        continue;
                    };
                    let contain_handle = entry.with_module(|module| {
                        module
                            .as_any()
                            .downcast_ref::<crate::object::behavior::pow_truck_behavior::POWTruckBehaviorModule>()
                            .map(|module| module.contain_handle())
                            .or_else(|| {
                                module
                                    .as_any()
                                    .downcast_ref::<crate::object::behavior::prison_behavior::PrisonBehaviorModule>()
                                    .map(|module| module.contain_handle())
                            })
                            .or_else(|| {
                                module
                                    .as_any()
                                    .downcast_ref::<crate::object::behavior::propaganda_center_behavior::PropagandaCenterBehaviorModule>()
                                    .map(|module| module.contain_handle())
                            })
                    });
                    if let Some(handle) = contain_handle {
                        guard.set_contain(Some(handle));
                        break;
                    }
                }
            }

            guard.experience_tracker = Some(Box::new(ExperienceTracker::new(guard.id)));
            // C++ Object.cpp:454-456 — starting rank from Player::getProductionVeterancyLevel.
            let production_level = {
                let template_name = guard.get_template_name().to_string();
                guard
                    .get_controlling_player()
                    .and_then(|player| {
                        player.read().ok().map(|player_guard| {
                            player_guard.get_production_veterancy_level(&template_name)
                        })
                    })
                    .unwrap_or(crate::common::types::VeterancyLevel::Regular)
            };
            // C++ ExperienceTracker.cpp:82-95 seeds XP from the owner
            // template's ExperienceRequired. Read the table off the
            // already-borrowed object (the tracker's ambient owner lookup
            // would re-lock this object while we hold its write lock).
            let required: [i32; 4] = std::array::from_fn(|level| {
                guard.get_template().get_experience_required(level)
            });
            if let Some((old_level, new_level)) = guard
                .with_experience_tracker_mut(|tracker_guard| {
                    tracker_guard
                        .set_veterancy_level_with_requirements(production_level, &required)
                        .map(|old_level| (old_level, tracker_guard.get_veterancy_level()))
                })
                .flatten()
            {
                guard.on_veterancy_level_changed(old_level, new_level, true);
            }

            // The module list, authored update indices and registration list
            // are disjoint fields. Keep the proxy's retained entry, but borrow
            // the installation walk instead of cloning a temporary snapshot.
            let owner: &mut Object = &mut guard;
            let object_id = owner.id;
            owner.update_module_registrations.clear();
            for &module_index in &owner.update_module_handles {
                let Some(entry) = owner.modules.get(module_index) else {
                    continue;
                };
                let proxy: UpdateModulePtr = Arc::new(RwLock::new(ModuleUpdateProxy::new(
                    Arc::clone(entry),
                    object_id,
                )));
                let wake_frame = entry.with_module(|module| {
                    if let Some(slow_death) = (module as &mut dyn Any).downcast_mut::<
                        crate::object::behavior::slow_death_behavior::SlowDeathBehavior,
                    >() {
                        slow_death.bind_update_proxy(proxy.clone());
                    }
                    if let Some(spy) = (module as &mut dyn Any).downcast_mut::<
                        crate::object::update::spy_vision_update::SpyVisionUpdateModule,
                    >() {
                        spy.behavior_mut().bind_update_proxy(proxy.clone());
                    }
                    initial_update_wake_frame(module)
                });
                if let Err(err) = if owner.ambient_lifecycle_admitted {
                    crate::helpers::TheGameLogic::register_update_module(
                        object_id,
                        proxy.clone(),
                        wake_frame,
                    )
                } else {
                    Ok(())
                } {
                    warn!(
                        "Failed to register update module '{}' for object {}: {}",
                        entry.name(),
                        object_id,
                        err
                    );
                }
                owner
                    .update_module_registrations
                    .push(InstalledUpdateRegistration {
                        module_index: Some(module_index),
                        module_name: entry.name().clone(),
                        module: proxy,
                    });
            }

            // Helpers first on m_behaviors, then template modules (Object.cpp:299-437).
            guard.install_ctor_helpers(repulsors_enabled);
        }

        if prepare_unit_ai {
            let object_id = object
                .read()
                .map_err(|_| "object lock poisoned before AI preparation")?
                .id;
            let ai = match lookup {
                Some(lookup) => {
                    crate::object::object_factory::factory_ai::prepare_unit_ai_with_locomotors(
                        object,
                        thing_template,
                        object_id,
                        lookup,
                    )?
                }
                None => crate::object::object_factory::factory_ai::prepare_unit_ai(
                    object,
                    thing_template,
                    object_id,
                ),
            };
            let mut owner = object
                .write()
                .map_err(|_| "object lock poisoned during AI installation")?;
            owner.set_ai_update_interface(Some(ai.clone()));
            owner.attach_ai_update_to_module(ai);
        }
        // C++ Object.cpp:424-456: m_ai and its team profile exist before any
        // behavior's creation callback; no owner guard spans those callbacks.
        object
            .read()
            .map_err(|_| "object lock poisoned before AI profile")?
            .apply_team_ai_profile();

        // C++ Object.cpp:458-471 — inter-module resolution after the full list
        // exists and before modulesReady, without recursively locking Object.
        Self::invoke_on_object_created_after_install(object, caves)?;
        object
            .write()
            .map_err(|_| "object lock poisoned after creation callbacks")?
            .modules_ready = true;

        // Apply battle plan bonuses after creation callbacks and modulesReady.
        // The write is taken only when
        // a battle plan is active, after the read guard is released.
        if let Ok(obj_guard) = object.read() {
            let player_arc = obj_guard.get_controlling_player();
            let battle_plans_active = player_arc
                .as_ref()
                .and_then(|player| player.read().ok())
                .map(|player| player.get_num_battle_plans_active() > 0)
                .unwrap_or(false);
            if battle_plans_active {
                drop(obj_guard);
                if let Some(player_arc) = player_arc {
                    if let (Ok(player_guard), Ok(mut obj_guard)) =
                        (player_arc.read(), object.write())
                    {
                        player_guard.apply_battle_plan_bonuses_for_object(&mut obj_guard);
                    }
                }
            }
        }

        Ok(())
    }

    /// Get garrison contain module data
    /// C++ Reference: Object.cpp - Garrison contain module accessor
    pub fn get_garrison_contain_module_data(
        &self,
    ) -> Result<Arc<crate::object::contain::garrison_contain::GarrisonContainModuleData>, String>
    {
        for entry in self.interface_entries(&self.contain_module_handles) {
            if let Some(ContainModuleDataKind::Garrison(data)) =
                ContainModuleDataKind::from_module_data(&*entry.module_data.read())
            {
                return Ok(Arc::new(data.clone()));
            }
        }

        Err("GarrisonContainModuleData not found".to_string())
    }

    /// Get transport contain module data
    /// C++ Reference: Object.cpp - Transport contain module accessor
    pub fn get_transport_contain_module_data(
        &self,
    ) -> Result<crate::object::contain::transport_contain::TransportContainModuleData, String> {
        for entry in self.interface_entries(&self.contain_module_handles) {
            if let Some(ContainModuleDataKind::Transport(data)) =
                ContainModuleDataKind::from_module_data(&*entry.module_data.read())
            {
                return Ok(data.clone());
            }
        }

        Err("TransportContainModuleData not found".to_string())
    }

    /// Invoke a callback with the parking place behavior module if this object has one.
    /// C++ Reference: Object.cpp - Parking place behavior accessor
    pub fn with_parking_place_behavior<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(
            &mut dyn crate::object::behavior::behavior_module::ParkingPlaceBehaviorInterface,
        ) -> R,
    {
        let mut func = func;
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            if let Ok(mut guard) = behavior.access() {
                if let Some(parking) = guard.get_parking_place_behavior_interface() {
                    return Some(func(parking));
                }
            }
        }

        for entry in &self.modules {
            let result = entry.with_module(|module| {
                module.get_parking_place_behavior().map(|behavior| {
                    let mut adapter = CommonParkingPlaceAdapter { behavior };
                    func(&mut adapter)
                })
            });
            if result.is_some() {
                return result;
            }
        }

        None
    }

    /// GameLogic-owned parked-unit defection control. This deliberately does
    /// not cross the Common module seam because it mutates objects through a
    /// concrete team owner. Template-installed module wrappers are narrowed at
    /// this single control edge.
    pub fn with_parking_place_owner_control<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(
            &mut dyn crate::object::behavior::behavior_module::ParkingPlaceOwnerControlInterface,
        ) -> R,
    {
        let mut func = func;
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            if let Ok(mut guard) = behavior.access() {
                if let Some(control) = guard.get_parking_place_owner_control_interface() {
                    return Some(func(control));
                }
            }
        }

        for entry in &self.modules {
            let result = entry.with_module(|module| {
                if let Some(module) = module
                    .as_any_mut()
                    .downcast_mut::<crate::object::behavior::parking_place_behavior::ParkingPlaceBehaviorModule>(
                ) {
                    let control: &mut dyn crate::object::behavior::behavior_module::ParkingPlaceOwnerControlInterface = module.behavior_mut();
                    return Some(func(control));
                }
                if let Some(module) = module
                    .as_any_mut()
                    .downcast_mut::<crate::object::behavior::flight_deck_behavior::FlightDeckBehaviorModule>(
                ) {
                    let control: &mut dyn crate::object::behavior::behavior_module::ParkingPlaceOwnerControlInterface = module.behavior_mut();
                    return Some(func(control));
                }
                None
            });
            if result.is_some() {
                return result;
            }
        }
        None
    }

    // ========================================================================
    // MODULE INTERFACE ACCESSORS (5 methods)
    // C++ Reference: Object.cpp getProjectileUpdateInterface, etc.
    // ========================================================================

    pub fn get_projectile_update_interface(&self) -> Option<BehaviorInterfaceHandle> {
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            if guard.get_projectile_update_interface().is_some() {
                drop(guard);
                return Some(behavior);
            }
        }
        None
    }

    pub fn get_spawn_behavior_interface_public(&self) -> Option<BehaviorInterfaceHandle> {
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            if guard.get_spawn_behavior_interface().is_some() {
                drop(guard);
                return Some(behavior);
            }
        }
        None
    }

    pub fn get_production_update_interface(&self) -> Option<BehaviorInterfaceHandle> {
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            if guard.get_production_update_interface().is_some() {
                drop(guard);
                return Some(behavior);
            }
        }
        None
    }

    pub fn get_dock_update_interface(&self) -> Option<BehaviorInterfaceHandle> {
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            if guard.get_dock_update_interface().is_some() {
                drop(guard);
                return Some(behavior);
            }
        }
        None
    }

    pub fn force_refresh_sub_object_upgrade_status(&mut self) {
        for entry in self.interface_entry_snapshots(&self.upgrade_module_handles) {
            entry.with_module(|module| {
                if let Some(sub_obj) = subobjects_upgrade_mut(module) {
                    sub_obj.refresh_for_object(self);
                }
            });
        }
    }
}

#[cfg(test)]
static LAST_ON_CREATED_SIBLING_COUNT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

impl Object {
    #[cfg(test)]
    pub(crate) fn last_on_created_sibling_count() -> usize {
        LAST_ON_CREATED_SIBLING_COUNT.load(std::sync::atomic::Ordering::Relaxed)
    }
}

fn compatibility_repulsors_enabled() -> bool {
    crate::ai::the_ai()
        .read()
        .ok()
        .map(|ai| ai.get_ai_data().enable_repulsors)
        .unwrap_or(false)
}

fn template_can_possibly_have_any_weapon(template: &dyn ThingTemplate) -> bool {
    template
        .weapon_template_sets()
        .iter()
        .any(|set| set.has_any_weapons())
}

#[cfg(test)]
mod disguise_tests {
    use super::*;

    #[test]
    fn stealth_disguise_target_copies_the_identity_of_the_exact_object() {
        use crate::common::DefaultThingTemplate;
        use crate::stealth_update::{DisguiseIdentity, StealthUpdateModule};
        use crate::team::Team;
        use game_engine::common::thing::module::ModuleDataHandle;
        use game_engine::common::thing::stealth_update_data::StealthUpdateModuleData;

        let id = 4253;
        let make_object = |template_name: &str, player_id| {
            let mut team = Team::new(template_name.into(), id);
            team.set_controlling_player_id(Some(player_id));
            Object::new_unpublished_preparing_ai(
                Arc::new(DefaultThingTemplate::new(template_name.into())),
                id,
                ObjectStatusMaskType::none(),
                Some(Arc::new(RwLock::new(team))),
                false,
                None,
                None,
            )
            .expect("staged disguise target")
        };
        let target = make_object("GLAVehicleBombTruck", 1);
        let peer = make_object("AmericaVehicleHumvee", 2);
        let expected = DisguiseIdentity {
            template_name: "ChinaVehicleTroopCrawler".into(),
            player_index: 3,
        };
        let mut module = StealthUpdateModule::new_staged(
            9,
            ModuleDataHandle::new(StealthUpdateModuleData::default()),
            id,
        );
        let controller = module.bind_construction_owner(&target, true);
        target.write().unwrap().set_stealth_module(Arc::clone(&controller));

        let mut runtime = controller.lock().unwrap();
        runtime.set_disguise(Some(expected.clone()), 12);
        // This query holds the Object borrow even while the module is busy.
        assert_eq!(
            target.read().unwrap().identity_to_copy_for_disguise(),
            Some(expected.clone())
        );
        assert_eq!(
            peer.read().unwrap().identity_to_copy_for_disguise(),
            Some(DisguiseIdentity {
                template_name: "AmericaVehicleHumvee".into(),
                player_index: 2,
            })
        );
        runtime.set_disguise(None, 13);
        // C++ disguiseAsObject(NULL) is a no-op while the disguise-in
        // transition is still pending (m_disguised is false), so the pending
        // identity remains the one another disguiser copies.
        assert_eq!(
            target.read().unwrap().identity_to_copy_for_disguise(),
            Some(expected)
        );
    }
}
