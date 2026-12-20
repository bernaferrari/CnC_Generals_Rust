//! Compatibility stub for the removed non-authoritative `ai_native_world/` tree.
//!
//! Preserves the public, `pub(crate)`, and `#[cfg(test)]` signatures imported
//! outside `modules/ai_native_world*` (including `AiWorld` impl and `can_enter`
//! for `object::unmanned_enter_admission_tests`).

use super::ai_world::AiWorld;
use crate::common::{Coord3D, Int, ObjectID, PathfindLayerEnum, Relationship};
use crate::object::Object;
use crate::object::object_factory::ObjectFactory;
use crate::player::{PlayerList, PlayerType};
use std::sync::{Arc, RwLock};

const STUB_ERR: &str = "ai_native_world stub: non-authoritative runtime removed";

/// Presentation notification emitted at the original onDie observation point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeDeathNotification {
    BuildingLost { player: i32 },
    UnitLost { player: i32 },
}

/// Presentation observations of completed kill awards.
#[derive(Debug, Clone, PartialEq)]
pub enum NativeKillAwardEvent {
    RankChanged {
        player: i32,
        old_rank: i32,
        new_rank: i32,
        science_purchase_points: i32,
        local: bool,
    },
    CashBounty {
        player: i32,
        killer: ObjectID,
        amount: i32,
        position: Coord3D,
    },
}

/// Receiving presentation and timer policy for synchronous power callbacks.
pub struct NativePowerServices<'a> {
    pub radar_edges: &'a mut dyn crate::player::RadarEdgeServices,
    pub misc_audio: Option<&'a game_engine::common::ini::ini_misc_audio::MiscAudio>,
    pub special_power_uses_delay: bool,
}

/// Compatibility stub for disposal state and final deletion helper.
pub(crate) mod owned_disposal {
    use super::{AiNativeServices, STUB_ERR};
    use crate::object::object_factory::ObjectFactory;
    use crate::player::PlayerList;

    pub(crate) struct NativeDisposalState;

    impl NativeDisposalState {
        pub(crate) fn new() -> Result<Self, String> {
            Ok(Self)
        }
    }

    pub(crate) fn finish_native_destroyed_objects(
        _factory: &mut ObjectFactory,
        _players: &PlayerList,
        _services: AiNativeServices<'_>,
        _scheduler: &mut crate::system::game_logic::GameLogic,
    ) -> Result<usize, String> {
        Err(STUB_ERR.into())
    }
}

/// Driving-instance native service bundle.
pub struct AiNativeServices<'a> {
    pub weapon_store: &'a mut crate::weapon::WeaponStore,
    pub historic_damage_limit: u32,
    pub physics_rules: crate::object::behavior::physics_update::PhysicsRules,
    pub radar: &'a mut game_engine::common::system::radar::RadarSystem,
    pub power: Option<NativePowerServices<'a>>,
    pub death_notifications: &'a mut Vec<NativeDeathNotification>,
    pub rank_info: &'a crate::system::rank_info::RankInfoStore,
    pub rank_level_limit: i32,
    pub money_deposit_sound: &'a game_engine::common::audio::AudioEventRts,
    pub kill_award_events: &'a mut Vec<NativeKillAwardEvent>,
    pub groups: &'a mut Vec<Arc<RwLock<crate::ai::AiGroup>>>,
    pub(crate) disposal: Option<&'a mut owned_disposal::NativeDisposalState>,
    pub teams: &'a crate::team::TeamFactory,
    pub client_random: &'a mut game_engine::common::random_value::RandomState,
    pub idle_worker_events: &'a mut crate::helpers::IdleWorkerEvents,
    pub dirty_ui_objects: &'a mut Vec<ObjectID>,
    pub terrain: &'a crate::terrain::TerrainLogic,
    pub pathfinder: &'a mut crate::ai::Pathfinder,
    pub collision: &'a mut crate::object::collide::collision_system::CollisionSystem,
    pub shroud: &'a mut crate::system::shroud_manager::ShroudManager,
    pub spatial_objects: &'a mut crate::object_manager::ObjectManager,
    pub audio: &'a mut dyn crate::helpers::LogicAudioSink,
    pub audio_locality: &'a dyn game_engine::common::audio::AudioLocalityResolver,
    pub random: &'a mut dyn game_engine::common::common_services::LogicRandom,
    pub rules: &'a crate::ai::AiData,
    pub weapon_bonuses: &'a crate::weapon::WeaponBonusSet,
    pub changed_trigger_objects: &'a mut Vec<ObjectID>,
    pub terrain_moved_objects: &'a mut Vec<ObjectID>,
    pub frame: u32,
    pub unlook_persist_frames: u32,
    pub gravity: f32,
    pub movement_penalty: crate::locomotor::BodyDamageType,
    pub slow_death_scale: f32,
}

/// Compatibility stub for the borrowed native AI world adapter.
pub struct BorrowedAiWorld<'a> {
    factory: &'a mut ObjectFactory,
    players: &'a PlayerList,
    services: AiNativeServices<'a>,
    _update_scheduler: &'a mut crate::system::game_logic::GameLogic,
    _current_update: Option<game_engine::common::thing::update_module::UpdateModulePtr>,
}

impl<'a> BorrowedAiWorld<'a> {
    pub fn new(
        factory: &'a mut ObjectFactory,
        players: &'a PlayerList,
        services: AiNativeServices<'a>,
        update_scheduler: &'a mut crate::system::game_logic::GameLogic,
        current_update: Option<game_engine::common::thing::update_module::UpdateModulePtr>,
    ) -> Result<Self, String> {
        Self::validate_receiving_services(players, &services)?;
        Ok(Self {
            factory,
            players,
            services,
            _update_scheduler: update_scheduler,
            _current_update: current_update,
        })
    }

    fn validate_receiving_services(
        players: &PlayerList,
        services: &AiNativeServices<'_>,
    ) -> Result<(), String> {
        if !services.shroud.has_shroud_grid() {
            return Err("native AI requires its driving shroud grid".into());
        }
        for player in players.iter() {
            drop(player.read().map_err(|_| "native AI player poisoned")?);
        }
        Ok(())
    }

    fn controller(&self, object: &Object) -> Option<Arc<RwLock<crate::player::Player>>> {
        self.players
            .get_player(
                object
                    .controlling_player_id_from_pin()
                    .expect("admitted owned team")? as Int,
            )
            .cloned()
    }

    pub(crate) fn player_service_owners(&self) -> (&'a PlayerList, &'a crate::team::TeamFactory) {
        (self.players, self.services.teams)
    }

    pub fn admit_prepared_stealth(&mut self, _id: ObjectID) -> Result<(), String> {
        Err(STUB_ERR.into())
    }

    pub fn process_enter_path_queue(&mut self, _max_per_frame: usize) -> Result<usize, String> {
        Err(STUB_ERR.into())
    }

    #[cfg(test)]
    pub(crate) fn tick_owned_updates(&mut self, _frame: u32) -> Result<usize, String> {
        Err(STUB_ERR.into())
    }
}

/// Compatibility stub for the native GameLogic update entrypoint.
pub fn update_game_logic_with_native_modules(
    _factory: &mut ObjectFactory,
    players: &PlayerList,
    services: AiNativeServices<'_>,
    _scheduler: &mut crate::system::game_logic::GameLogic,
    _observe_camera: impl FnOnce() -> Option<crate::helpers::CameraTimeObservation>,
) -> Result<(), crate::system::game_logic::GameLogicError> {
    BorrowedAiWorld::validate_receiving_services(players, &services)
        .map_err(crate::system::game_logic::GameLogicError::Generic)?;
    Err(crate::system::game_logic::GameLogicError::Generic(
        STUB_ERR.into(),
    ))
}

impl AiWorld for BorrowedAiWorld<'_> {
    fn object(&self, id: ObjectID) -> Option<Arc<RwLock<Object>>> {
        self.factory.get_object(id)?.get_base_object()
    }
    fn frame(&self) -> u32 {
        self.services.frame
    }
    fn terrain_layer_height(&self, _x: f32, _y: f32, _layer: PathfindLayerEnum) -> f32 {
        unimplemented!("ai_native_world stub: terrain_layer_height")
    }
    fn goal_layer_height(&self, _x: f32, _y: f32, _layer: PathfindLayerEnum) -> f32 {
        unimplemented!("ai_native_world stub: goal_layer_height")
    }
    fn bridge_layer_interaction(
        &self,
        _object: &Object,
        _layer: PathfindLayerEnum,
    ) -> Result<bool, String> {
        Err(STUB_ERR.into())
    }
    fn adjust_destination(
        &self,
        _object: &Object,
        _locomotors: &crate::locomotor::LocomotorSet,
        _goal: &mut Coord3D,
        _ignore_obstacle_id: ObjectID,
        _aircraft_goal_only: bool,
    ) -> Result<bool, String> {
        Err(STUB_ERR.into())
    }
    fn snap_closest_goal_position(
        &self,
        _object: &Object,
        _locomotors: &crate::locomotor::LocomotorSet,
        _goal: &mut Coord3D,
        _ignore_obstacle_id: ObjectID,
        _aircraft_goal_only: bool,
    ) -> Result<(), String> {
        Err(STUB_ERR.into())
    }
    fn controller_is_human(&self, owner: &Object) -> Option<bool> {
        Some(self.controller(owner)?.read().ok()?.get_player_type() == PlayerType::Human)
    }
    fn player(&self, index: Int) -> Option<Arc<RwLock<crate::player::Player>>> {
        self.players.get_player(index).cloned()
    }
    fn can_attack(
        &self,
        _source: &Object,
        _target: &Object,
        _command_source: crate::ai::CommandSourceType,
        _mode: crate::attack::AbleToAttackType,
    ) -> Result<crate::attack::CanAttackResult, String> {
        Err(STUB_ERR.into())
    }
    fn physics_is_motive(&self, _object: &Object) -> Result<bool, String> {
        Err(STUB_ERR.into())
    }
    fn is_significantly_above_terrain(&self, _object: &Object) -> Result<bool, String> {
        Err(STUB_ERR.into())
    }
    fn relationship(
        &self,
        passenger: &Object,
        owner: &Object,
    ) -> crate::object::contain::open_contain::ObjectRelationship {
        use crate::object::contain::open_contain::ObjectRelationship as R;
        match passenger.relationship_to_with_players(owner, self.players) {
            Relationship::Allies => R::Ally,
            Relationship::Enemies => R::Enemy,
            _ => R::Neutral,
        }
    }
    fn add_audio_event(&mut self, _event: &game_engine::common::audio::AudioEventRts) -> u32 {
        0
    }
    fn remove_audio_event(&mut self, _handle: u32) {}
    fn layer_for_destination(&self, _position: &Coord3D) -> Result<PathfindLayerEnum, String> {
        Err(STUB_ERR.into())
    }
    fn set_object_position(
        &mut self,
        _object: &mut Object,
        _position: &Coord3D,
    ) -> Result<(), String> {
        Err(STUB_ERR.into())
    }
    fn weapon_bonus(
        &self,
        _source: &Object,
        _weapon: &crate::weapon::Weapon,
    ) -> Result<crate::weapon::WeaponBonus, String> {
        Err(STUB_ERR.into())
    }
    fn attack_view_blocked(
        &mut self,
        _source: &Object,
        _victim: Option<&Object>,
        _position: &Coord3D,
    ) -> Result<bool, String> {
        Err(STUB_ERR.into())
    }
    fn weapon_in_attack_range(
        &self,
        _source: &Object,
        _weapon: &crate::weapon::Weapon,
        _victim: Option<&Object>,
        _position: Option<&Coord3D>,
    ) -> Result<bool, String> {
        Err(STUB_ERR.into())
    }
    fn ai_crushes_infantry(&self) -> Result<bool, String> {
        Err(STUB_ERR.into())
    }
    fn attempt_best_fire_point(
        &mut self,
        _container: ObjectID,
        _source: ObjectID,
        _victim: Option<ObjectID>,
        _position: Option<&Coord3D>,
    ) -> Result<bool, String> {
        Err(STUB_ERR.into())
    }
    fn pre_fire_current_weapon(
        &mut self,
        _source: &mut Object,
        _victim: Option<ObjectID>,
    ) -> Result<(), String> {
        Err(STUB_ERR.into())
    }
    fn force_idle_frames(&self) -> u32 {
        0
    }
    fn idle_sleep_offset(&mut self) -> u16 {
        0
    }
    fn validate_enter_operation(
        &self,
        _passenger: &Object,
        _target: Option<ObjectID>,
        _command: crate::ai::AiCommandType,
        _command_source: crate::ai::CommandSourceType,
    ) -> Result<(), String> {
        Err(STUB_ERR.into())
    }
    fn can_enter(
        &self,
        passenger: &Object,
        target: &Object,
        source: crate::ai::CommandSourceType,
        mode: crate::action_manager::CanEnterType,
    ) -> bool {
        crate::action_manager::TheActionManager::can_enter_object_with_services(
            passenger,
            target,
            source,
            mode,
            &|id| self.object(id),
            &|source_object, target, command| {
                let Some(player) = self.controller(source_object) else {
                    return false;
                };
                let player = crate::read_or_recover(&player);
                let human = player.get_player_type() == PlayerType::Human;
                let index = player.get_player_index();
                drop(player);
                human
                    && command != crate::ai::CommandSourceType::FromScript
                    && target.get_shrouded_status_with_native_partition(
                        index,
                        &self.services.collision.partition_manager(),
                        self.players,
                    ) as u8
                        >= crate::common::ObjectShroudStatus::Fogged as u8
            },
            &|_, _| false,
            &|contain, passenger, owner, capacity| {
                contain.is_valid_container_for_with_world(passenger, owner, capacity, self)
            },
        )
    }
    fn enter(&mut self, _passenger: ObjectID, _target: ObjectID) -> Result<(), String> {
        Err(STUB_ERR.into())
    }
    fn remove_contained(
        &mut self,
        _passenger: ObjectID,
        _owner: ObjectID,
        _expose: bool,
    ) -> Result<(), String> {
        Err(STUB_ERR.into())
    }
    fn contain_exit_busy(&self, _owner: ObjectID) -> Result<bool, String> {
        Err(STUB_ERR.into())
    }
    fn validate_remove_operation(
        &self,
        _passenger: &Arc<RwLock<Object>>,
        _owner: &Arc<RwLock<Object>>,
        _expose: bool,
    ) -> Result<(), String> {
        Err(STUB_ERR.into())
    }
    fn add_to_world(&mut self, _passenger: &mut Object) {
        unimplemented!("ai_native_world stub: add_to_world")
    }
    fn clear_contained_held(&mut self, _passenger: &mut Object) {
        unimplemented!("ai_native_world stub: clear_contained_held")
    }
    fn finish_removed_partition(&mut self, _passenger: &mut Object) {
        unimplemented!("ai_native_world stub: finish_removed_partition")
    }
    fn remove_from_world(&mut self, _passenger: &mut Object) {
        unimplemented!("ai_native_world stub: remove_from_world")
    }
    fn set_contained_held(&mut self, _passenger: &mut Object) {
        unimplemented!("ai_native_world stub: set_contained_held")
    }
    fn set_transport_weapon_upgrade(&mut self, _owner: &mut Object, _enabled: bool) {
        unimplemented!("ai_native_world stub: set_transport_weapon_upgrade")
    }
    fn grant_payload_stealth(&mut self, _passenger: &mut Object) {
        unimplemented!("ai_native_world stub: grant_payload_stealth")
    }
    fn place_contained(
        &mut self,
        _passenger: &mut Object,
        _matrix: crate::common::Matrix3D,
        _enclosing: bool,
    ) {
        unimplemented!("ai_native_world stub: place_contained")
    }
    fn maintain_contained_partition(
        &mut self,
        _passenger: &mut Object,
        _container_garrisonable: bool,
    ) {
        unimplemented!("ai_native_world stub: maintain_contained_partition")
    }
    fn play_containment_sound(&mut self, _event: &game_engine::common::audio::AudioEventRts) {
        unimplemented!("ai_native_world stub: play_containment_sound")
    }
}
