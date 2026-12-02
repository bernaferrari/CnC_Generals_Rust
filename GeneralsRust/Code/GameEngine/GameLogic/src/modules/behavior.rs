// BehaviorModule and related control interfaces
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

// Module interface traits matching C++ interfaces

/// Production queue operations shared by the exact C++ production-update
/// implementations. This is a behavior-owned interface query, not a central
/// concrete-module union.
pub trait ProductionQueueBehavior: Send + Sync {
    fn request_unique_unit_id(&mut self) -> Option<u32>;
    fn queue_unit(
        &mut self,
        template_name: String,
        build_cost: i32,
        build_time: u32,
        player_id: ObjectID,
    ) -> bool;
    fn queue_unit_with_production_id(
        &mut self,
        template_name: String,
        build_cost: i32,
        build_time: u32,
        player_id: ObjectID,
        production_id: u32,
    ) -> bool;
    fn queue_upgrade(
        &mut self,
        upgrade_name: String,
        build_cost: i32,
        build_time: u32,
        player_id: ObjectID,
    ) -> bool;
    fn cancel_upgrade(&mut self, upgrade_name: &str) -> bool;
    fn cancel_unit_by_template_name(&mut self, template_name: &str) -> bool;
    fn cancel_unit_by_production_id(&mut self, production_id: u32) -> bool;
    fn apply_production_enabled(&mut self, enabled: bool) -> bool;
}

/// Rally-point behavior owned by the exact production-exit implementations.
/// FlightDeck additionally exposes its command target explicitly.
pub trait ProductionRallyBehavior: Send + Sync {
    fn set_production_rally_point(&mut self, pos: &Coord3D);
    fn as_flight_deck_behavior(
        &mut self,
    ) -> Option<&mut crate::object::behavior::flight_deck_behavior::FlightDeckBehavior> {
        None
    }
}

/// Base interface for all behavior modules (matching C++ BehaviorModuleInterface)
pub trait BehaviorModuleInterface: Send + Sync + AsAny + Any + 'static {
    /// Update the behavior module
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    /// Get the module name/type
    fn get_module_name(&self) -> &str {
        std::any::type_name::<Self>()
    }
    /// Get the module name key (used for module lookups by name)
    fn get_module_name_key(&self) -> NameKeyType {
        0
    }
    /// Optional typed query used by callers that need disguise-owner context.
    fn get_disguised_player_index(&self) -> Option<Int> {
        None
    }
    /// Enable/disable slow-death or similar behavior toggles (default no-op).
    fn set_sd_enabled(&mut self, enabled: bool) {
        let _ = enabled;
    }
    fn get_deletion_lifetime_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::DeletionLifetimeInterface> {
        None
    }
    fn get_bone_fx_control_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::BoneFxControlInterface> {
        None
    }
    fn get_prone_control_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::ProneControlInterface> {
        None
    }
    fn get_sticky_bomb_control_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::StickyBombControlInterface> {
        None
    }
    fn get_hijacker_control_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::HijackerControlInterface> {
        None
    }
    fn get_spy_vision_control_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::SpyVisionControlInterface> {
        None
    }
    fn get_topple_control_interface(&mut self) -> Option<&mut dyn ToppleControlInterface> {
        None
    }
    /// Get interface mask (indicating which interfaces this module supports)
    fn get_interface_mask() -> u32
    where
        Self: Sized,
    {
        0
    }
    /// Called when the object is created
    fn on_object_created(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let _ = self.get_module_name_key();
        Ok(())
    }
    /// Called when the object dies
    fn on_die(
        &mut self,
        _damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    /// Called when the object becomes disabled or re-enabled.
    fn on_disabled_edge(&mut self, now_disabled: bool) {
        let _ = now_disabled;
    }
    /// Called when the object is captured by a new owner.
    fn on_capture(
        &mut self,
        _old_owner: Option<&Arc<RwLock<Player>>>,
        _new_owner: Option<&Arc<RwLock<Player>>>,
    ) {
    }
    /// Core module interface hooks
    fn get_body(&mut self) -> Option<&mut dyn BodyModuleInterface> {
        None
    }
    fn get_collide(&mut self) -> Option<&mut dyn CollideModuleInterface> {
        None
    }
    fn get_contain(&mut self) -> Option<&mut dyn ContainModuleInterface> {
        None
    }
    fn get_create(&mut self) -> Option<&mut dyn CreateModuleInterface> {
        None
    }
    fn get_damage(&mut self) -> Option<&mut dyn DamageModuleInterface> {
        None
    }
    fn get_destroy(&mut self) -> Option<&mut dyn DestroyModuleInterface> {
        None
    }
    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        None
    }
    fn get_special_power(&mut self) -> Option<&mut dyn SpecialPowerModuleInterface> {
        None
    }
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        None
    }
    /// Explicit sleepy-update opt-in for behaviors hosted by the generic
    /// `ActiveBehaviorModule<T>` wrapper.
    ///
    /// C++ picks update dispatch by class inheritance (only classes deriving
    /// `UpdateModule` respond to the cast), which has no Rust equivalent for a
    /// generic container: overriding the container for all `T` would silently
    /// enrol every instantiation. Each instantiation opts in here instead, so
    /// the sleepy-update dispatch set stays identical to the previous
    /// type-test table.
    fn get_sleepy_update_interface(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        None
    }

    /// C++ `DynamicInterfaceCast`-style typed accessor for the production
    /// queue family. Only the exact production-update implementations opt in;
    /// there is no central concrete-module union or legacy fallback variant.
    fn as_production_queue_kind(&mut self) -> Option<&mut dyn ProductionQueueBehavior> {
        None
    }

    /// Same query for the production exit / rally-point family
    /// (`QueueProductionExitBehavior`, `DefaultProductionExitBehavior`,
    /// `SupplyCenterProductionExitBehavior`, `ParkingPlaceBehavior`,
    /// `FlightDeckBehavior`).
    fn as_production_rally_kind(&mut self) -> Option<&mut dyn ProductionRallyBehavior> {
        None
    }

    /// Initial wake frame for behaviors hosted by the generic
    /// `ActiveBehaviorModule<T>` wrapper. Opt-in for the same reason as
    /// `get_sleepy_update_interface`: only instantiations listed by the
    /// previous `initial_update_wake_frame` type-test chain participate.
    fn behavior_initial_wake_frame(&mut self) -> Option<u32> {
        None
    }
    fn get_upgrade(&mut self) -> Option<&mut dyn UpgradeModuleInterface> {
        None
    }

    /// Specialized behavior interfaces
    fn get_parking_place_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn ParkingPlaceBehaviorInterface> {
        None
    }
    fn get_rebuild_hole_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn RebuildHoleBehaviorInterface> {
        None
    }
    fn get_bridge_behavior_interface(&mut self) -> Option<&mut dyn BridgeBehaviorInterface> {
        None
    }
    fn get_bridge_tower_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn BridgeTowerBehaviorInterface> {
        None
    }
    fn get_bridge_scaffold_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn BridgeScaffoldBehaviorInterface> {
        None
    }
    fn get_overcharge_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn OverchargeBehaviorInterface> {
        None
    }
    fn get_transport_passenger_interface(
        &mut self,
    ) -> Option<&mut dyn TransportPassengerInterface> {
        None
    }
    fn get_cave_interface(&mut self) -> Option<&mut dyn CaveInterface> {
        None
    }
    fn get_land_mine_interface(&mut self) -> Option<&mut dyn LandMineInterface> {
        None
    }
    fn get_eject_pilot_die_interface(&mut self) -> Option<&mut dyn DieModuleInterface> {
        None
    }
    fn get_countermeasures_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn CountermeasuresBehaviorInterface> {
        None
    }
    fn get_countermeasures_behavior_interface_const(
        &self,
    ) -> Option<&dyn CountermeasuresBehaviorInterface> {
        None
    }

    /// Update behavior interfaces
    fn get_projectile_update_interface(&mut self) -> Option<&mut dyn ProjectileUpdateInterface> {
        None
    }
    fn get_ai_update_interface(&mut self) -> Option<&mut dyn AIUpdateInterface> {
        None
    }
    fn get_update_exit_interface(&mut self) -> Option<&mut dyn ExitInterface> {
        None
    }
    fn get_dock_update_interface(&mut self) -> Option<&mut dyn DockUpdateInterface> {
        None
    }
    fn get_railed_transport_dock_update_interface(
        &mut self,
    ) -> Option<&mut dyn RailedTransportDockUpdateInterface> {
        None
    }
    fn get_slow_death_behavior_interface(&mut self) -> Option<&mut dyn SlowDeathBehaviorInterface> {
        None
    }
    fn get_special_power_update_interface(
        &mut self,
    ) -> Option<&mut dyn SpecialPowerUpdateInterface> {
        None
    }
    fn get_special_power_module_interface(
        &mut self,
    ) -> Option<&mut dyn SpecialPowerModuleInterface> {
        None
    }
    fn get_special_power_module_interface_const(&self) -> Option<&dyn SpecialPowerModuleInterface> {
        None
    }
    fn get_ocl_update_interface(&mut self) -> Option<&mut dyn OCLUpdateInterface> {
        None
    }
    fn get_spy_vision_update(&mut self) -> Option<&mut dyn SpyVisionUpdate> {
        None
    }
    fn get_slaved_update_interface(&mut self) -> Option<&mut dyn SlavedUpdateInterface> {
        None
    }
    fn get_production_update_interface(&mut self) -> Option<&mut dyn ProductionUpdateInterface> {
        None
    }
    fn get_horde_update_interface(&mut self) -> Option<&mut dyn HordeUpdateInterface> {
        None
    }
    fn get_power_plant_update_interface(&mut self) -> Option<&mut dyn PowerPlantUpdateInterface> {
        None
    }
    fn get_spawn_behavior_interface(&mut self) -> Option<&mut dyn SpawnBehaviorInterface> {
        None
    }

    fn get_spawn_behavior_full_interface(
        &mut self,
    ) -> Option<&mut dyn crate::object::behavior::spawn_behavior::SpawnBehaviorInterface> {
        None
    }
    fn get_assisted_targeting_update_interface(
        &mut self,
    ) -> Option<&mut dyn AssistedTargetingUpdateInterface> {
        None
    }
    fn get_cleanup_hazard_update_interface(
        &mut self,
    ) -> Option<&mut dyn CleanupHazardUpdateInterface> {
        None
    }
    fn get_radius_decal_update_interface(&mut self) -> Option<&mut dyn RadiusDecalUpdateInterface> {
        None
    }
    fn get_projectile_stream_update_interface(
        &mut self,
    ) -> Option<&mut dyn ProjectileStreamUpdateInterface> {
        None
    }
    fn get_laser_behavior_control_interface(
        &mut self,
    ) -> Option<&mut dyn LaserBehaviorControlInterface> {
        None
    }
}

/// Interface for AssistedTargetingUpdate (matching C++ logic)
pub trait AssistedTargetingUpdateInterface {
    fn is_free_to_assist(&self) -> bool;
    fn assist_attack(&mut self, requesting_object_id: ObjectID, victim_object_id: ObjectID);
}

impl fmt::Debug for dyn BodyModuleInterface + Send + Sync {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BodyModuleInterface")
    }
}

/// Base trait for behavior modules (matching C++ BehaviorModule)
pub trait BehaviorModule: BehaviorModuleInterface + std::fmt::Debug {
    /// Initialize the behavior
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    /// Called when the object is destroyed
    fn on_destroy(&mut self);
}

pub trait ToppleControlInterface {
    fn is_able_to_be_toppled(&self) -> bool;
    fn apply_toppling_force(
        &mut self,
        topple_direction: &Coord3D,
        topple_speed: Real,
        options: u32,
    );
    fn apply_toppling_force_with_object(
        &mut self,
        obj: &mut crate::object::Object,
        object_arc: &Arc<RwLock<crate::object::Object>>,
        topple_direction: &Coord3D,
        topple_speed: Real,
        options: u32,
    );
}

/// Interface exposed by behaviors that manage timed object-creation lists.
pub trait OCLUpdateInterface: Send + Sync {
    fn reset_timer(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn get_remaining_frames(&self) -> Option<UnsignedInt> {
        None
    }

    fn get_countdown_percent(&self) -> Option<f32> {
        None
    }
}
