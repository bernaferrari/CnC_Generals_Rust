//! UnitAIUpdate struct, construction, turrets, and rappel state.

#![allow(unused_imports)]

use super::UnitAiStateRuntime;
use super::ai_data::UnitAiData;
use super::ai_helpers::*;
use super::identity::Unit;
use super::imports::*;
use super::registry::{dual_world_registry_unavailable, get_unit_arc};
use super::types::*;
use crate::object::update::ai_update_interface::AIUpdateModuleData;

/// Specialized runtimes selected from one Object's authored modules.
/// They are prepared together before the runtime is published to callbacks.
pub(crate) struct UnitAiComponents {
    pub(crate) supply_truck_ai: Option<SupplyTruckAIUpdate>,
    pub(crate) chinook_ai: Option<ChinookAIUpdate>,
    pub(crate) jet_ai: Option<JetAIUpdate>,
    pub(crate) worker_ai: Option<WorkerAIUpdate>,
    pub(crate) dozer_ai: Option<DozerAIUpdate>,
    #[cfg(feature = "allow_surrender")]
    pub(crate) pow_truck_ai: Option<POWTruckAIUpdate>,
    pub(crate) railed_transport_ai: Option<RailedTransportAIUpdate>,
    pub(crate) hack_internet_ai: Option<HackInternetAIUpdate>,
    pub(crate) assault_transport_ai: Option<AssaultTransportAIUpdate>,
    pub(crate) deliver_payload_ai: Option<DeliverPayloadAIUpdate>,
    pub(crate) transport_ai: Option<TransportAIUpdate>,
    pub(crate) deploy_style_ai: Option<DeployStyleAIUpdate>,
    pub(crate) wander_ai: Option<WanderAIUpdate>,
}

/// Basic AI update interface that bridges AI commands to unit orders.
pub struct UnitAIUpdate {
    /// Parent FSM remains separate so a driver can borrow it alongside runtime data.
    pub(super) ai_state_machine: Option<AIStateMachine>,
    /// Simulation data/controllers that do not own parent-FSM control.
    pub(super) runtime: UnitAiRuntime,
}

/// The exact non-parent state owned by one AIUpdate instance.
///
/// Field declaration order here is Rust ownership only; `UnitAIUpdate::xfer` keeps
/// its explicit historical serialization order. Identity stays with this runtime.
pub(super) struct UnitAiRuntime {
    pub(super) unit_id: ObjectID,
    pub(super) owner: Option<Weak<RwLock<Object>>>,
    pub(super) ambient_lifecycle_admitted: bool,
    pub(super) current_victim_id: ObjectID,
    pub(super) crate_created: ObjectID,
    pub(super) components: UnitAiComponents,
    pub(super) dock_machine: Option<AIDockMachine>,
    pub(super) data: UnitAiData,
    /// Fixture AIs built without an owning Object name their engine's
    /// `TheLocomotorStore` explicitly (C++ AIUpdate always has getObject()).
    #[cfg(test)]
    pub(super) fixture_locomotors: Option<Arc<crate::locomotor::LocomotorStore>>,
}

impl std::fmt::Debug for UnitAIUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnitAIUpdate")
            .field(
                "can_path_through_units",
                &self.runtime.data.can_path_through_units,
            )
            .field("allow_chase", &self.runtime.data.allow_chase)
            .field(
                "last_command_source",
                &self.runtime.data.last_command_source,
            )
            .field("current_command", &self.runtime.data.current_command)
            .field("pending_command", &self.runtime.data.pending_command)
            .field("ai_dead", &self.runtime.data.ai_dead)
            .finish()
    }
}

impl UnitAIUpdate {
    pub fn new(
        unit_id: ObjectID,
        supply_truck_ai: Option<SupplyTruckAIUpdate>,
        chinook_ai: Option<ChinookAIUpdate>,
        jet_ai: Option<JetAIUpdate>,
        worker_ai: Option<WorkerAIUpdate>,
        dozer_ai: Option<DozerAIUpdate>,
        #[cfg(feature = "allow_surrender")] pow_truck_ai: Option<POWTruckAIUpdate>,
        railed_transport_ai: Option<RailedTransportAIUpdate>,
        hack_internet_ai: Option<HackInternetAIUpdate>,
        assault_transport_ai: Option<AssaultTransportAIUpdate>,
        deliver_payload_ai: Option<DeliverPayloadAIUpdate>,
        transport_ai: Option<TransportAIUpdate>,
        deploy_style_ai: Option<DeployStyleAIUpdate>,
        wander_ai: Option<WanderAIUpdate>,
    ) -> Self {
        let owner = get_unit_arc(unit_id).and_then(|unit| {
            unit.read()
                .ok()
                .map(|unit| Arc::downgrade(&unit.base_arc()))
        });
        Self::from_components(
            unit_id,
            owner,
            UnitAiComponents {
                supply_truck_ai,
                chinook_ai,
                jet_ai,
                worker_ai,
                dozer_ai,
                #[cfg(feature = "allow_surrender")]
                pow_truck_ai,
                railed_transport_ai,
                hack_internet_ai,
                assault_transport_ai,
                deliver_payload_ai,
                transport_ai,
                deploy_style_ai,
                wander_ai,
            },
        )
    }

    /// The factory already has the exact Object. No legacy registry selects it.
    pub(crate) fn new_for_object(
        unit_id: ObjectID,
        owner: &Arc<RwLock<Object>>,
        components: UnitAiComponents,
    ) -> Self {
        Self::from_components(unit_id, Some(Arc::downgrade(owner)), components)
    }

    fn from_components(
        unit_id: ObjectID,
        owner: Option<Weak<RwLock<Object>>>,
        components: UnitAiComponents,
    ) -> Self {
        let ai_state_machine = owner
            .as_ref()
            .map(|owner| AIStateMachine::new(owner.clone(), "AIStateMachine"));

        let ambient_lifecycle_admitted = owner
            .as_ref()
            .and_then(Weak::upgrade)
            .and_then(|owner| {
                owner
                    .read()
                    .ok()
                    .map(|owner| owner.ambient_lifecycle_admitted)
            })
            .unwrap_or(true);
        Self {
            ai_state_machine,
            runtime: UnitAiRuntime {
                unit_id,
                owner,
                ambient_lifecycle_admitted,
                current_victim_id: INVALID_ID,
                crate_created: crate::common::INVALID_ID,
                components,
                dock_machine: None,
                data: UnitAiData::default(),
                #[cfg(test)]
                fixture_locomotors: None,
            },
        }
    }
    /// C++ AIUpdateInterface::onObjectCreated creates the machine and enters
    /// its default state (AIUpdate.cpp:605-612). Construction already created
    /// the machine because Rust cannot dispatch the virtual factory from the
    /// base constructor; this callback performs the observable initialization.
    pub(crate) fn on_object_created(&mut self) {
        let Some(machine) = self.ai_state_machine.as_mut() else {
            return;
        };
        let mut runtime = super::UnitAiStateRuntime::new(&mut self.runtime, true);
        let _ = machine
            .base
            .init_default_state_with_ai_and_owner(&mut runtime, &mut ());
    }

    /// Enter a state through the owned machine and a disjoint runtime loan.
    pub(super) fn enter_ai_state(&mut self, state_id: u32) {
        let Some(machine) = self.ai_state_machine.as_mut() else {
            return;
        };
        let mut runtime = super::UnitAiStateRuntime::new(&mut self.runtime, true);
        let _ = machine.driver().set_state_with_ai(state_id, &mut runtime);
    }
    pub(super) fn push_guard_target_type(&mut self, target_type: GuardTargetType) {
        self.runtime.data.push_guard_target_type(target_type)
    }
    pub(super) fn clear_guard_target_type(&mut self) {
        self.runtime.clear_guard_target_type()
    }
    pub(super) fn friend_get_turret_sync(&self) -> TurretType {
        self.runtime.friend_get_turret_sync()
    }
    pub(super) fn friend_set_turret_sync(&mut self, turret: TurretType) {
        self.runtime.friend_set_turret_sync(turret)
    }
    pub(super) fn owner_object_id(&self) -> Option<ObjectID> {
        self.runtime.owner_object_id()
    }
    pub(super) fn wake_up_now(&self) {
        self.runtime.wake_up_now()
    }
    pub(super) fn xfer_locomotor_set_state(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.runtime.xfer_locomotor_set_state(xfer)
    }
    pub fn apply_ai_update_module_data(
        &mut self,
        data: &crate::object::update::AIUpdateModuleData,
    ) {
        self.apply_module_data(data, true);
    }

    pub(crate) fn apply_factory_ai_update_module_data(&mut self, data: &AIUpdateModuleData) {
        self.apply_module_data(data, false);
    }

    pub(crate) fn apply_factory_ai_update_module_data_with_locomotors(
        &mut self,
        data: &AIUpdateModuleData,
        lookup: &mut crate::locomotor::LocomotorTemplateLookup<'_>,
    ) -> Result<(), String> {
        self.apply_module_data_with_locomotors(data, false, Some(lookup))
    }
    fn apply_module_data(&mut self, data: &AIUpdateModuleData, legacy_unit: bool) {
        self.apply_module_data_with_locomotors(data, legacy_unit, None)
            .expect("legacy AI data application has no fallible definition admission");
    }
    fn apply_module_data_with_locomotors(
        &mut self,
        data: &AIUpdateModuleData,
        legacy_unit: bool,
        lookup: Option<&mut crate::locomotor::LocomotorTemplateLookup<'_>>,
    ) -> Result<(), String> {
        if lookup.is_some()
            && (data.turret_primary().is_some() || data.turret_secondary().is_some())
        {
            return Err("receiving constructor does not admit turret birth callbacks".into());
        }
        self.runtime.data.surrender_duration_frames = data.surrender_duration_frames();
        self.runtime.data.auto_acquire_enemies_when_idle = data.auto_acquire_enemies_when_idle();
        self.runtime.data.mood_attack_check_rate_frames = data.mood_attack_check_rate();
        self.runtime.data.forbid_player_commands = data.forbid_player_commands();
        self.runtime.data.turrets_linked = data.turrets_linked();
        self.runtime.data.turret_primary_data = data.turret_primary().cloned();
        self.runtime.data.turret_secondary_data = data.turret_secondary().cloned();
        self.runtime.data.locomotor_sets = data.locomotor_sets().clone();

        if legacy_unit {
            if let Some(unit) = get_unit_arc(self.runtime.unit_id) {
                if let Ok(mut guard) = unit.write() {
                    let allow = (self.runtime.data.auto_acquire_enemies_when_idle
                        & crate::object::update::AUTO_ACQUIRE_IDLE)
                        != 0;
                    let deny = (self.runtime.data.auto_acquire_enemies_when_idle
                        & crate::object::update::AUTO_ACQUIRE_IDLE_NO)
                        != 0;
                    guard.auto_acquire_enemies = allow && !deny;
                    guard.auto_acquire_while_stealthed =
                        (self.runtime.data.auto_acquire_enemies_when_idle
                            & crate::object::update::AUTO_ACQUIRE_IDLE_STEALTHED)
                            != 0;
                    guard.auto_acquire_not_while_attacking =
                        (self.runtime.data.auto_acquire_enemies_when_idle
                            & crate::object::update::AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING)
                            != 0;
                    guard.auto_acquire_attack_buildings =
                        (self.runtime.data.auto_acquire_enemies_when_idle
                            & crate::object::update::AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS)
                            != 0;
                    guard.mood_attack_check_rate_frames = data.mood_attack_check_rate();
                }
            }
        }
        if let Some(mut jet_ai) = self.runtime.components.jet_ai.take() {
            let mut runtime = UnitAiStateRuntime::new(&mut self.runtime, true);
            jet_ai.on_object_created(&mut runtime);
            self.runtime.components.jet_ai = Some(jet_ai);
        }

        if self.runtime.data.turret_primary_data.is_some() {
            let _ = self.ensure_turret_machine(TurretType::Primary);
        }
        if self.runtime.data.turret_secondary_data.is_some() {
            let _ = self.ensure_turret_machine(TurretType::Secondary);
        }

        if let Some(lookup) = lookup {
            self.runtime
                .choose_locomotor_set_with_lookup(LocomotorSetType::Normal, Some(lookup))
                .map_err(|e| e.to_string())?;
        } else {
            let _ = self.choose_locomotor_set(LocomotorSetType::Normal);
        }
        Ok(())
    }
    pub(super) fn ensure_turret_machine(
        &mut self,
        turret: TurretType,
    ) -> Option<&mut TurretStateMachine> {
        self.runtime.ensure_turret_machine(turret)
    }
    /// C++ `UnitAI::UnitAI` turret build (AIUpdate.cpp): create the `TurretAI`,
    /// apply `TurretAIData`, then construct `TurretStateMachine`, which defines
    /// the states and enters IDLE (TurretAI.cpp:248-298). The turret bundle is
    /// owned outright — no shared handle.
    /// C++ `UnitAI::UnitAI` turret build (AIUpdate.cpp): create the `TurretAI`,
    /// apply `TurretAIData`, then construct `TurretStateMachine`, which defines
    /// the states and enters IDLE (TurretAI.cpp:248-298). The turret bundle is
    /// owned outright — no shared handle.
    pub(super) fn build_turret_machine(&self, turret: TurretType) -> Option<TurretStateMachine> {
        self.runtime.build_turret_machine(turret)
    }
    pub(super) fn xfer_turret_ai(
        machine: &mut TurretStateMachine,
        xfer: &mut dyn Xfer,
    ) -> Result<(), String> {
        machine.turret_mut().xfer(xfer)
    }
    /// Resolve the construction-bound owner retained by the Unit or factory.
    pub(super) fn rappel_owner(&self) -> Option<Arc<RwLock<Object>>> {
        self.runtime.rappel_owner()
    }

    pub(super) fn start_rappel_state(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        target_id: Option<ObjectID>,
    ) -> Result<(), String> {
        self.runtime.start_rappel_state(owner, target_id)
    }

    pub(super) fn finish_rappel_state(&mut self) {
        self.runtime.finish_rappel_state()
    }
    pub(super) fn update_rappel_state(&mut self) {
        let Some(mut state) = self.runtime.data.rappel_state.take() else {
            return;
        };
        let Some(owner) = self.rappel_owner() else {
            self.finish_rappel_state();
            return;
        };
        let facts = owner.read().ok().map(|obj| {
            (
                obj.is_effectively_dead(),
                *obj.get_position(),
                obj.get_layer(),
                obj.get_physics(),
            )
        });
        let Some((false, pos, layer, physics)) = facts else {
            self.finish_rappel_state();
            return;
        };
        let Some(terrain) = TheTerrainLogic::get() else {
            self.finish_rappel_state();
            return;
        };

        // C++ AIStates.cpp:527-541: validate the target, then scrub velocities.
        // Neither target lookup nor physics callback retains an owner guard.
        if state.target_is_bldg {
            let gone = state
                .target_id
                .and_then(|id| {
                    OBJECT_REGISTRY.with_object(id, |target| target.is_effectively_dead())
                })
                .unwrap_or(true);
            if gone {
                state.target_is_bldg = false;
                state.dest_z = terrain.get_ground_height(pos.x, pos.y, None);
            }
        }
        if let Some(physics) = physics {
            physics.scrub_velocity_2d(0.0);
            physics.scrub_velocity_z(state.rappel_rate);
        }
        if !state.target_is_bldg {
            state.dest_z = terrain.get_layer_height(pos.x, pos.y, layer);
        }
        if pos.z > state.dest_z {
            self.runtime.data.rappel_state = Some(state);
            return;
        }

        let mut landing = pos;
        landing.z = state.dest_z;
        if let Ok(mut obj) = owner.write() {
            if let Err(err) = obj.set_position(&landing) {
                log::debug!(
                    "Unit::update_rappel_state landing failed for {}: {}",
                    self.runtime.unit_id,
                    err
                );
            }
        }
        if state.target_is_bldg {
            if let Some(target_id) = state.target_id {
                // C++ AIStates.cpp:562-584: score/kill callbacks can read and
                // mutate the rappeller; no caller-held owner guard spans them.
                let max_to_kill = 2;
                let killed =
                    kill_enemies_in_container(self.runtime.unit_id, target_id, max_to_kill);
                if killed > 0 {
                    let name = owner
                        .read()
                        .ok()
                        .map(|obj| obj.get_template_name().to_string());
                    if let Some(name) = name {
                        play_combat_drop_kill_fx(&name, target_id);
                    }
                }
                if killed == max_to_kill {
                    if let Ok(mut obj) = owner.write() {
                        obj.kill(None, None);
                    }
                } else {
                    let target = OBJECT_REGISTRY.with_object(target_id, |target| {
                        (
                            target.get_contain(),
                            target.get_orientation(),
                            target.get_geometry_info().get_bounding_circle_radius(),
                            *target.get_position(),
                        )
                    });
                    if let Some((contain, exit_angle, target_radius, target_pos)) = target {
                        let valid = contain.as_ref().is_some_and(|contain| {
                            owner
                                .read()
                                .ok()
                                .is_some_and(|obj| contain.is_valid_container_for(&obj, true))
                        });
                        if valid {
                            // Installed Open/Transport/Garrison addToContain
                            // delegates to this same ID operation. End the
                            // validation borrow before immediate enter effects.
                            if let Some(contain) = contain {
                                if let Ok(mut contain) = contain.lock() {
                                    if let Err(err) = contain.contain_object(self.runtime.unit_id) {
                                        log::debug!(
                                            "Rappel containment failed for {}: {}",
                                            self.runtime.unit_id,
                                            err
                                        );
                                    }
                                }
                            }
                        } else {
                            // C++ also scatters when the building has no contain.
                            let radius = owner
                                .read()
                                .ok()
                                .map(|obj| obj.get_geometry_info().get_bounding_circle_radius())
                                .unwrap_or(0.0);
                            let offset = radius.min(target_radius);
                            let angle = get_game_logic_random_value_real(PI, 2.0 * PI);
                            let mut start = target_pos;
                            start.x += offset * angle.cos();
                            start.y += offset * angle.sin();
                            start.z = terrain.get_ground_height(start.x, start.y, None);
                            if let Ok(mut obj) = owner.write() {
                                if let Err(err) = obj.set_position(&start) {
                                    log::debug!(
                                        "Rappel scatter position failed for {}: {}",
                                        self.runtime.unit_id,
                                        err
                                    );
                                }
                                if let Err(err) = obj.set_orientation(exit_angle) {
                                    log::debug!(
                                        "Rappel scatter orientation failed for {}: {}",
                                        self.runtime.unit_id,
                                        err
                                    );
                                }
                            }
                            let mut options = FindPositionOptions::default();
                            options.start_angle = Some(1.5 * PI);
                            options.max_radius = 200.0;
                            let mut end = Coord3D::ZERO;
                            let found = ThePartitionManager::get()
                                .map(|partition| {
                                    partition.find_position_around_with_options(
                                        &start, &options, &mut end,
                                    )
                                })
                                .unwrap_or(false);
                            if found {
                                // Invoke this executing AI directly; cloning its
                                // cached mutex would reenter/skip this command.
                                let mut command = crate::ai::AiCommandParams::new(
                                    crate::ai::AiCommandType::FollowPath,
                                    CommandSourceType::FromAi,
                                );
                                command.coords.push(end);
                                command.obj = state.target_id;
                                if let Err(err) = self.execute_command(&command) {
                                    log::warn!(
                                        "Rappel exit path requires its driving Unit for {}: {}",
                                        self.runtime.unit_id,
                                        err
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        self.finish_rappel_state();
    }
}

/// C++ `obj->getTemplate()->getPerUnitFX("CombatDropKillFX")` then `FXList::doFXObj(fx, bldg, NULL)`.
pub(super) fn play_combat_drop_kill_fx(template_name: &str, building_id: ObjectID) {
    let Some(guard) = game_engine::common::thing::thing_factory::try_get_thing_factory() else {
        return;
    };
    let Some(factory) = guard.as_ref() else {
        return;
    };
    let Some(tmpl) = factory.find_effective_template(template_name) else {
        return;
    };
    let key = "CombatDropKillFX".to_string();
    let Some(fx) = tmpl.get_per_unit_fx(&key) else {
        return;
    };
    if let Some(store_fx) = TheFXListStore::lookup_fx_list(fx.name.as_str()) {
        if let Err(err) = store_fx.do_fx_obj_ids(building_id, None, None) {
            log::debug!(
                "Unit::update_rappel_state CombatDropKillFX failed for target {}: {}",
                building_id,
                err
            );
        }
    } else {
        fx.do_fx_obj(Some(building_id), None);
    }
}
