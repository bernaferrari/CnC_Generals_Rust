// Audio globals, resolvers, and TheAudio facade
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

use game_engine::common::audio::{
    AudioEventInfo, AudioHandle, AudioSubmissionLocality,
    game_audio::AudioViewObservation,
};

/// Minimal misc-audio descriptor providing stable handles for crate events.
#[derive(Clone)]
pub struct MiscAudioEvents {
    pub crate_heal: AudioEventRts,
    pub crate_shroud: AudioEventRts,
    pub crate_salvage: AudioEventRts,
    pub crate_free_unit: AudioEventRts,
    pub crate_money: AudioEventRts,
    pub battle_cry_sound: AudioEventRts,
    pub all_cheer_sound: AudioEventRts,
    pub money_deposit: AudioEventRts,
    pub money_withdraw: AudioEventRts,
    pub sabotage_shut_down_building: AudioEventRts,
    pub sabotage_reset_timer_building: AudioEventRts,
    pub unit_promoted: AudioEventRts,
}

impl Default for MiscAudioEvents {
    fn default() -> Self {
        Self {
            crate_heal: AudioEventRts::with_event_name("crate_heal"),
            crate_shroud: AudioEventRts::with_event_name("crate_shroud"),
            crate_salvage: AudioEventRts::with_event_name("crate_salvage"),
            crate_free_unit: AudioEventRts::with_event_name("crate_free_unit"),
            crate_money: AudioEventRts::with_event_name("crate_money"),
            battle_cry_sound: AudioEventRts::with_event_name("battle_cry_sound"),
            all_cheer_sound: AudioEventRts::with_event_name("UI_AllCheerSound"),
            money_deposit: AudioEventRts::with_event_name("money_deposit"),
            money_withdraw: AudioEventRts::with_event_name("money_withdraw"),
            sabotage_shut_down_building: AudioEventRts::with_event_name(
                "sabotage_shut_down_building",
            ),
            sabotage_reset_timer_building: AudioEventRts::with_event_name(
                "sabotage_reset_timer_building",
            ),
            unit_promoted: AudioEventRts::with_event_name("UnitPromoted"),
        }
    }
}

/// C++ `TheAudio` of one GameEngine: that engine's AudioManager (its
/// CommonServices) and the world whose Objects and Players resolve the
/// events it plays.
#[derive(Clone)]
pub struct TheAudio {
    common: Arc<game_engine::common::common_services::CommonServices>,
    world: Option<std::sync::Weak<crate::system::engine_stores::WorldServices>>,
}

impl std::fmt::Debug for TheAudio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TheAudio")
            .field("common", &Arc::as_ptr(&self.common))
            .field("bound_to_world", &self.world.is_some())
            .finish()
    }
}

/// GameLogic-owned catalog boundary for audio event definitions. Engine-shaped
/// catalog values remain contract data in wave 1; gameplay code must not name
/// the concrete Common audio manager.
pub trait LogicAudioCatalog {
    fn find_audio_event_info(&self, event_name: &str) -> Option<Arc<AudioEventInfo>>;
    fn register_audio_event_info(&mut self, info: AudioEventInfo);
}

/// GameLogic-owned playback boundary used by gameplay modules and service
/// structs. The single adapter implementation below forwards to Common's
/// concrete manager; callers only see this trait.
pub trait LogicAudioSink: LogicAudioCatalog {
    fn add_audio_event(&mut self, event: &AudioEventRts) -> AudioHandle;
    fn add_audio_event_for_player(
        &mut self,
        event: &AudioEventRts,
        owner_player_index: Int,
    ) -> AudioHandle;
    fn add_audio_event_with_locality(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
    ) -> AudioHandle;
    fn remove_audio_event(&mut self, handle: AudioHandle);
    fn is_currently_playing(&self, handle: AudioHandle) -> bool;
    fn get_audio_length_ms(&mut self, event: &AudioEventRts) -> Real;
    fn set_volume(&mut self, volume: Real, affect: EngineAudioAffect);
    fn update(&mut self);
    fn update_with_view(
        &mut self,
        observation: AudioViewObservation,
        visible: &mut dyn FnMut(&EngineCoord3D) -> bool,
    );
    fn pause_audio(&mut self, affect: EngineAudioAffect);
    fn resume_audio(&mut self, affect: EngineAudioAffect);
    fn lose_focus(&mut self);
    fn regain_focus(&mut self);
    fn set_audio_event_enabled(&mut self, event_name: String, enabled: Bool);
    fn set_audio_event_volume_override(&mut self, event_name: String, volume: Real);
    fn remove_playing_audio(&mut self, event_name: &str);
    fn remove_all_disabled_audio(&mut self);
    fn has_music_track_completed(&self, track_name: &str, number_of_times: Int) -> Bool;
}

impl LogicAudioCatalog for game_engine::common::audio::game_audio::AudioManager {
    fn find_audio_event_info(&self, event_name: &str) -> Option<Arc<AudioEventInfo>> {
        game_engine::common::audio::game_audio::AudioManager::find_audio_event_info(
            self, event_name,
        )
    }

    fn register_audio_event_info(&mut self, info: AudioEventInfo) {
        game_engine::common::audio::game_audio::AudioManager::register_audio_event_info(self, info)
    }
}

impl LogicAudioSink for game_engine::common::audio::game_audio::AudioManager {
    fn add_audio_event(&mut self, event: &AudioEventRts) -> AudioHandle {
        game_engine::common::audio::game_audio::AudioManager::add_audio_event(self, event)
    }

    fn add_audio_event_for_player(
        &mut self,
        event: &AudioEventRts,
        owner_player_index: Int,
    ) -> AudioHandle {
        game_engine::common::audio::game_audio::AudioManager::add_audio_event_for_player(
            self,
            event,
            owner_player_index,
        )
    }

    fn add_audio_event_with_locality(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
    ) -> AudioHandle {
        game_engine::common::audio::game_audio::AudioManager::add_audio_event_with_locality(
            self, event, locality,
        )
    }

    fn remove_audio_event(&mut self, handle: AudioHandle) {
        game_engine::common::audio::game_audio::AudioManager::remove_audio_event(self, handle)
    }

    fn is_currently_playing(&self, handle: AudioHandle) -> bool {
        game_engine::common::audio::game_audio::AudioManager::is_currently_playing(self, handle)
    }

    fn get_audio_length_ms(&mut self, event: &AudioEventRts) -> Real {
        game_engine::common::audio::game_audio::AudioManager::get_audio_length_ms(self, event)
    }

    fn set_volume(&mut self, volume: Real, affect: EngineAudioAffect) {
        game_engine::common::audio::game_audio::AudioManager::set_volume(self, volume, affect)
    }

    fn update(&mut self) {
        game_engine::common::audio::game_audio::AudioManager::update(self)
    }

    fn update_with_view(
        &mut self,
        observation: AudioViewObservation,
        visible: &mut dyn FnMut(&EngineCoord3D) -> bool,
    ) {
        game_engine::common::audio::game_audio::AudioManager::update_with_view(
            self,
            observation,
            visible,
        )
    }

    fn pause_audio(&mut self, affect: EngineAudioAffect) {
        game_engine::common::audio::game_audio::AudioManager::pause_audio(self, affect)
    }

    fn resume_audio(&mut self, affect: EngineAudioAffect) {
        game_engine::common::audio::game_audio::AudioManager::resume_audio(self, affect)
    }

    fn lose_focus(&mut self) {
        game_engine::common::audio::game_audio::AudioManager::lose_focus(self)
    }

    fn regain_focus(&mut self) {
        game_engine::common::audio::game_audio::AudioManager::regain_focus(self)
    }

    fn set_audio_event_enabled(&mut self, event_name: String, enabled: Bool) {
        game_engine::common::audio::game_audio::AudioManager::set_audio_event_enabled(
            self, event_name, enabled,
        )
    }

    fn set_audio_event_volume_override(&mut self, event_name: String, volume: Real) {
        game_engine::common::audio::game_audio::AudioManager::set_audio_event_volume_override(
            self, event_name, volume,
        )
    }

    fn remove_playing_audio(&mut self, event_name: &str) {
        game_engine::common::audio::game_audio::AudioManager::remove_playing_audio(self, event_name)
    }

    fn remove_all_disabled_audio(&mut self) {
        game_engine::common::audio::game_audio::AudioManager::remove_all_disabled_audio(self)
    }

    fn has_music_track_completed(&self, track_name: &str, number_of_times: Int) -> Bool {
        game_engine::common::audio::game_audio::AudioManager::has_music_track_completed(
            self,
            track_name,
            number_of_times,
        )
    }
}

/// Registered per CommonServices by the world that owns it; host objects are
/// that world's (C++ the engine's TheGameLogic), never the published one.
struct GameLogicAudioResolver {
    world: std::sync::Weak<crate::system::engine_stores::WorldServices>,
}

impl AudioEventOwnerResolver for GameLogicAudioResolver {
    fn resolve_object_position(&self, object_id: ObjectID) -> Option<EngineCoord3D> {
        let world = self.world.upgrade()?;
        if let Some(object) = world.object_registry().get_object(object_id) {
            if let Ok(guard) = object.read() {
                let position = *guard.get_position();
                return Some(EngineCoord3D {
                    x: position.x,
                    y: position.y,
                    z: position.z,
                });
            }
        }
        // Live host objects are not in leftover TheGameLogic. Host snapshot is
        // Y-up (x, y_height, z_ground); C++ AudioEventRTS is Z-up (x, y_ground, z_height).
        crate::scripting::HostScriptQuery::of(&world)
            .host_script_query_object_by_id(object_id)
            .map(|obj| EngineCoord3D {
                x: obj.x,
                y: obj.z,
                z: obj.y,
            })
    }

    fn resolve_drawable_position(&self, drawable_id: u32) -> Option<EngineCoord3D> {
        let world = self.world.upgrade()?;
        let position = world
            .client_visuals()
            .drawables
            .lock()
            .get(&drawable_id)?
            .position;
        Some(EngineCoord3D {
            x: position.x,
            y: position.y,
            z: position.z,
        })
    }

    fn resolve_object_player_index(&self, object_id: ObjectID) -> Option<Int> {
        let world = self.world.upgrade()?;
        let object = world.object_registry().get_object(object_id)?;
        let controller = object.read().ok()?.controlling_player_id_from_pin().ok()??;
        let index = Int::try_from(controller).ok()?;
        world.players().read().ok()?.get_player(index)?;
        Some(index)
    }

    fn resolve_drawable_player_index(&self, drawable_id: u32) -> Option<Int> {
        let world = self.world.upgrade()?;
        let (shroud_status_object_id, drawable) = {
            let drawables = world.client_visuals().drawables.lock();
            let state = drawables.get(&drawable_id)?;
            (state.shroud_status_object_id, state.drawable.clone())
        };

        if shroud_status_object_id != INVALID_ID {
            return self.resolve_object_player_index(shroud_status_object_id);
        }

        let drawable = drawable?;
        let object_id = drawable.read().ok()?.get_object_id();
        if object_id == INVALID_ID {
            return None;
        }

        self.resolve_object_player_index(object_id)
    }
}

impl AudioShroudResolver for GameLogicAudioResolver {
    fn is_position_visible_to_local_player(&self, position: &EngineCoord3D) -> Bool {
        let Some(world) = self.world.upgrade() else {
            return true;
        };
        let Some(local_player_index) = self.get_local_player_index() else {
            return true;
        };
        if local_player_index < 0 {
            return true;
        }

        let Ok(shroud) = world.shroud().lock() else {
            return true;
        };

        let world = Coord3D {
            x: position.x,
            y: position.y,
            z: position.z,
        };

        matches!(
            shroud.get_shroud_state(local_player_index as u32, &world),
            crate::system::shroud_manager::ShroudState::Visible
        )
    }
}

impl GameLogicAudioResolver {
    fn players<R>(&self, f: impl FnOnce(&crate::player::PlayerList) -> R) -> Option<R> {
        let world = self.world.upgrade()?;
        let players = world.players().read().ok()?;
        Some(f(&players))
    }
}

impl AudioLocalityResolver for GameLogicAudioResolver {
    fn get_local_player_index(&self) -> Option<Int> {
        self.players(|list| {
            list.get_local_player()?;
            Some(list.get_local_player_index())
        })?
    }

    fn is_player_active(&self, player_index: Int) -> Bool {
        if player_index < 0 {
            return false;
        }
        self.players(|list| {
            list.get_player(player_index)
                .and_then(|player| player.read().ok())
                .map(|guard| guard.is_player_active())
                .unwrap_or(false)
        })
        .unwrap_or(false)
    }

    fn player_exists(&self, player_index: Int) -> Bool {
        if player_index < 0 {
            return false;
        }
        self.players(|list| list.get_player(player_index).is_some())
            .unwrap_or(false)
    }

    fn has_default_team(&self, player_index: Int) -> Bool {
        if player_index < 0 {
            return false;
        }
        self.players(|list| {
            list.get_player(player_index)
                .and_then(|player| player.read().ok())
                .and_then(|guard| guard.get_default_team())
                .is_some()
        })
        .unwrap_or(false)
    }

    fn get_observer_look_at_player_index(&self) -> Option<Int> {
        let world = self.world.upgrade()?;
        let hooks = world.observer_audio_locality_hooks().lock().clone()?;
        hooks.get_observer_look_at_player_index()
    }

    fn get_relationship_to_local_team(
        &self,
        source_player_index: Int,
        local_player_index: Int,
    ) -> AudioLocalityRelationship {
        if source_player_index < 0 || local_player_index < 0 {
            return AudioLocalityRelationship::Neutral;
        }

        let Some((source_player, local_player)) = self
            .players(|list| {
                Some((
                    list.get_player(source_player_index)?.clone(),
                    list.get_player(local_player_index)?.clone(),
                ))
            })
            .flatten()
        else {
            return AudioLocalityRelationship::Neutral;
        };

        let local_team = local_player
            .read()
            .ok()
            .and_then(|guard| guard.get_default_team());
        let Some(local_team) = local_team else {
            return AudioLocalityRelationship::Neutral;
        };

        let Ok(local_team_guard) = local_team.read() else {
            return AudioLocalityRelationship::Neutral;
        };
        let Ok(source_guard) = source_player.read() else {
            return AudioLocalityRelationship::Neutral;
        };

        match source_guard.get_relationship_with_team(&local_team_guard) {
            Relationship::Allies => AudioLocalityRelationship::Allies,
            Relationship::Enemies => AudioLocalityRelationship::Enemies,
            Relationship::Neutral => AudioLocalityRelationship::Neutral,
        }
    }
}

/// The source Player is already borrowed by its driving operation. Read that
/// same value directly while resolving the other players from the supplied list.
struct BorrowedPlayerAudioLocalityResolver<'a> {
    player: &'a crate::player::Player,
    list: &'a crate::player::PlayerList,
}

impl BorrowedPlayerAudioLocalityResolver<'_> {
    fn with_player<R>(&self, index: Int, f: impl FnOnce(&crate::player::Player) -> R) -> Option<R> {
        let admitted = self.list.get_player(index)?;
        if index == self.player.get_player_index() {
            return Some(f(self.player));
        }
        let player = admitted.read().ok()?;
        Some(f(&player))
    }
}

impl AudioLocalityResolver for BorrowedPlayerAudioLocalityResolver<'_> {
    fn get_local_player_index(&self) -> Option<Int> {
        self.with_player(self.list.get_local_player_index(), |player| {
            player.get_player_index()
        })
    }

    fn is_player_active(&self, index: Int) -> Bool {
        self.with_player(index, |player| player.is_player_active())
            .unwrap_or(false)
    }

    fn player_exists(&self, index: Int) -> Bool {
        self.list.get_player(index).is_some()
    }

    fn has_default_team(&self, index: Int) -> Bool {
        self.with_player(index, |player| player.get_default_team())
            .flatten()
            .is_some()
    }

    fn get_observer_look_at_player_index(&self) -> Option<Int> {
        observer_audio_locality_hooks().and_then(|hooks| hooks.get_observer_look_at_player_index())
    }

    fn get_relationship_to_local_team(
        &self,
        source_index: Int,
        local_index: Int,
    ) -> AudioLocalityRelationship {
        let Some(local_team) = self
            .with_player(local_index, |player| player.get_default_team())
            .flatten()
        else {
            return AudioLocalityRelationship::Neutral;
        };
        let Ok(local_team) = local_team.read() else {
            return AudioLocalityRelationship::Neutral;
        };
        match self.with_player(source_index, |player| {
            player.get_relationship_with_team(&local_team)
        }) {
            Some(Relationship::Allies) => AudioLocalityRelationship::Allies,
            Some(Relationship::Enemies) => AudioLocalityRelationship::Enemies,
            _ => AudioLocalityRelationship::Neutral,
        }
    }
}

pub(crate) fn capture_player_audio_locality(
    player: &crate::player::Player,
    list: &crate::player::PlayerList,
) -> AudioSubmissionLocality {
    AudioSubmissionLocality::from_resolver(
        player.get_player_index(),
        &BorrowedPlayerAudioLocalityResolver { player, list },
    )
}

enum LogicAudioSubmission<'a> {
    Ambient(Option<Int>),
    Explicit(&'a AudioSubmissionLocality),
}

/// Resolver that provides camera/terrain view information for 3D audio positioning.
///
/// C++ equivalent: TheTacticalView and TheTerrainLogic access in AudioManager::update().
/// Uses the real terrain logic for ground height and provides tactical view data
/// from the game client when available.
impl GameLogicAudioResolver {
    fn observer_hooks(&self) -> Option<Arc<dyn crate::helpers::ObserverAudioViewHooks>> {
        let world = self.world.upgrade()?;
        world.observer_audio_view_hooks().lock().clone()
    }
}

impl AudioViewResolver for GameLogicAudioResolver {
    fn get_tactical_view_position(&self) -> EngineCoord3D {
        if let Some((x, y, z)) = self
            .observer_hooks()
            .and_then(|hooks| hooks.get_tactical_view_position())
        {
            return EngineCoord3D { x, y, z };
        }

        // C++ reads TheTacticalView->getPosition(). Fallback remains deterministic.
        EngineCoord3D {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }

    fn get_tactical_view_angle(&self) -> f32 {
        if let Some(angle) = self
            .observer_hooks()
            .and_then(|hooks| hooks.get_tactical_view_angle())
        {
            return angle;
        }

        // C++ reads TheTacticalView->getAngle(). Fallback remains deterministic.
        0.0
    }

    fn get_3d_camera_position(&self) -> EngineCoord3D {
        if let Some((x, y, z)) = self
            .observer_hooks()
            .and_then(|hooks| hooks.get_3d_camera_position())
        {
            return EngineCoord3D { x, y, z };
        }

        // C++ reads TheTacticalView->get3DCameraPosition(). Fallback remains deterministic.
        EngineCoord3D {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }

    fn get_ground_height(&self, x: f32, y: f32) -> f32 {
        // C++ reads TheTerrainLogic->getGroundHeight(x, y).
        // This uses the real terrain logic - the most important resolver method
        // for correct audio attenuation over terrain.
        self.world
            .upgrade()
            .and_then(|world| {
                world
                    .terrain()
                    .read()
                    .ok()
                    .map(|terrain| terrain.get_ground_height(x, y, None))
            })
            .unwrap_or(0.0)
    }
}

/// Register `audio`'s world as the owner/shroud/locality/view resolver of its
/// engine's AudioManager (once per CommonServices). Runs bound to that engine.
fn ensure_audio_event_resolvers_registered(audio: &TheAudio) {
    // A handle that names only the engine (no world) leaves registration to
    // the world that owns that engine.
    let Some(world) = audio.world.as_ref() else {
        return;
    };
    audio
        .common
        .system
        .game_logic_audio_resolvers_installed
        .get_or_init(|| {
            let resolver = Arc::new(GameLogicAudioResolver { world: world.clone() });
            let _ = register_audio_event_owner_resolver(resolver.clone());
            let _ = register_audio_shroud_resolver(resolver.clone());
            let _ = register_audio_locality_resolver(resolver.clone());
            let _ = register_audio_view_resolver(resolver);
            let _ = game_engine::common::system::radar::register_radar_event_feedback(Arc::new(
                WorldRadarAudioFeedback {
                    world: audio.world.clone(),
                },
            ));
        });
}

/// Ownerless radar sounds (event chirps, infiltration) play in the engine
/// whose CommonServices carries this feedback (C++ `TheAudio` of that engine).
struct WorldRadarAudioFeedback {
    world: Option<std::sync::Weak<crate::system::engine_stores::WorldServices>>,
}

impl game_engine::common::system::radar::RadarEventFeedback for WorldRadarAudioFeedback {
    fn play_radar_audio(&self, event_name: &str, player_index: i32) {
        let Some(world) = self.world.as_ref().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        if let Some(event) = crate::helpers::radar_notify_audio_event_for_world(
            &world,
            event_name,
            player_index,
        ) {
            TheAudio::of(&world).add_audio_event(&event);
        }
    }
}

/// C++ `INI::parseAudioEventRTS` stores the MiscAudio.ini token as the event name.
fn leftover_misc_event_name(
    event: &game_engine::common::ini::ini_misc_audio::AudioEventRTS,
) -> &str {
    event.playable_event_name()
}

impl TheAudio {
    /// C++ `TheAudio` of the GameEngine that owns `world`.
    pub fn of(world: &Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self {
            common: Arc::clone(world.common()),
            world: Some(Arc::downgrade(world)),
        }
    }

    /// C++ `TheAudio` of the GameEngine whose services are `world`, borrowed
    /// without its Arc (its owner resolvers are registered by the world).
    pub fn of_services(world: &crate::system::engine_stores::WorldServices) -> Self {
        Self {
            common: Arc::clone(world.common()),
            world: None,
        }
    }

    /// TheAudio of the engine that owns `object`; an Object of no world
    /// plays nowhere.
    pub fn of_object(object: &Object) -> Option<Self> {
        object.owning_world_services().map(|world| Self::of(&world))
    }

    /// Facade fallback for early catalog access that historically used the
    /// thread's published CommonServices directly. This preserves the same
    /// panic when no engine services are published; it does not invent audio.
    pub(crate) fn thread_fallback() -> Self {
        Self {
            common: game_engine::common::common_services::common_services(),
            world: None,
        }
    }

    /// Owning object's audio when it has a world, otherwise the historical
    /// thread-published catalog fallback used by direct manager access.
    pub(crate) fn for_object_or_thread(object: &Object) -> Self {
        Self::of_object(object).unwrap_or_else(Self::thread_fallback)
    }

    /// Register this world as its engine's audio owner/locality/view
    /// resolver and create its AudioManager (C++ `AudioManager::init`).
    pub fn install_resolvers(&self) {
        self.with_manager(|_| ());
    }

    /// Run `f` against this engine's AudioManager. The Common audio internals
    /// (resolvers, playback hook, INI parse) read the engine published for the
    /// call, so the call is bound to this one.
    fn with_manager<R>(
        &self,
        f: impl FnOnce(&Arc<std::sync::Mutex<game_engine::common::audio::game_audio::AudioManager>>) -> R,
    ) -> R {
        game_engine::common::common_services::with_common_services(&self.common, || {
            ensure_audio_event_resolvers_registered(self);
            let manager =
                get_global_audio_manager().unwrap_or_else(initialize_global_audio_manager);
            f(&manager)
        })
    }

    /// Run `f` against this engine's audio sink through the GameLogic-owned
    /// boundary. A poisoned manager lock produces `fallback`, preserving the
    /// facade's existing None/zero/false behavior at each caller.
    fn with_sink<R>(&self, fallback: R, f: impl FnOnce(&mut dyn LogicAudioSink) -> R) -> R {
        self.with_manager(|manager| match manager.lock() {
            Ok(mut guard) => f(&mut *guard),
            Err(_) => fallback,
        })
    }

    /// Look up an authored audio event definition through this engine's sink.
    pub fn find_audio_event_info(&self, event_name: &str) -> Option<Arc<AudioEventInfo>> {
        self.with_sink(None, |sink| sink.find_audio_event_info(event_name))
    }

    /// Register an authored audio event definition through this engine's sink.
    pub fn register_audio_event_info(&self, info: AudioEventInfo) {
        self.with_sink((), |sink| sink.register_audio_event_info(info));
    }

    /// C++ `TheAudio->getMiscAudio()`: this engine's MiscAudio as filled by
    /// its own MiscAudio.ini parse.
    /// This engine's authored MiscAudio.ini (C++ `TheAudio->getMiscAudio()`).
    pub fn misc_audio_ini(
        &self,
    ) -> parking_lot::MappedRwLockReadGuard<
        '_,
        game_engine::common::ini::ini_misc_audio::MiscAudio,
    > {
        parking_lot::RwLockReadGuard::map(self.common.ini.asset_defs.read(), |g| &g.misc_audio)
    }

    pub fn misc_audio(&self) -> MiscAudioEvents {
        let asset_defs = self.common.ini.asset_defs.read();
        let misc_audio = &asset_defs.misc_audio;
        MiscAudioEvents {
            crate_heal: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.crate_heal,
            )),
            crate_shroud: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.crate_shroud,
            )),
            crate_salvage: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.crate_salvage,
            )),
            crate_free_unit: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.crate_free_unit,
            )),
            crate_money: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.crate_money,
            )),
            battle_cry_sound: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.battle_cry_sound,
            )),
            all_cheer_sound: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.all_cheer_sound,
            )),
            money_deposit: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.money_deposit_sound,
            )),
            money_withdraw: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.money_withdraw_sound,
            )),
            sabotage_shut_down_building: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.sabotage_shut_down_building,
            )),
            sabotage_reset_timer_building: AudioEventRts::with_event_name(
                leftover_misc_event_name(&misc_audio.sabotage_reset_timer_building),
            ),
            unit_promoted: AudioEventRts::with_event_name(leftover_misc_event_name(
                &misc_audio.unit_promoted,
            )),
        }
    }

    pub fn add_audio_event(&self, event: &AudioEventRts) -> u32 {
        self.add_audio_event_with_submission(event, LogicAudioSubmission::Ambient(None))
    }

    /// The caller already owns this Object's borrow. Resolve submission
    /// locality from it instead of asking audio to reacquire the same object.
    pub(crate) fn add_audio_event_for_owner(&self, event: &AudioEventRts, owner: &Object) -> u32 {
        let player_index = owner
            .with_controlling_player(|player| player.get_player_index())
            .or_else(|| (event.player_index >= 0).then_some(event.player_index))
            .unwrap_or(-1);
        self.add_audio_event_with_submission(
            event,
            LogicAudioSubmission::Ambient(Some(player_index)),
        )
    }

    pub(crate) fn add_audio_event_with_locality(
        &self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
    ) -> u32 {
        self.add_audio_event_with_submission(event, LogicAudioSubmission::Explicit(locality))
    }

    fn add_audio_event_with_submission(
        &self,
        event: &AudioEventRts,
        submission: LogicAudioSubmission<'_>,
    ) -> u32 {
        let mut engine_event = event.clone();

        self.with_sink(0, |sink| {
            if let Some(info) = sink.find_audio_event_info(engine_event.get_event_name()) {
                engine_event.set_audio_event_info(info);
            }
            // C++ AudioManager::addAudioEvent (GameAudio.cpp:391-396) returns AHSV_Error
            // when the name is missing. Do not invent a blank SoundEffect via newAudioEventInfo.
            // generatePlayInfo does not overwrite a caller setVolume (default -1 uses INI).

            match submission {
                LogicAudioSubmission::Ambient(Some(index)) => {
                    sink.add_audio_event_for_player(&engine_event, index)
                }
                LogicAudioSubmission::Ambient(None) => sink.add_audio_event(&engine_event),
                LogicAudioSubmission::Explicit(locality) => {
                    sink.add_audio_event_with_locality(&engine_event, locality)
                }
            }
        })
    }

    pub fn add_misc_audio_event(&self, event: &AudioEventRts) -> u32 {
        self.add_audio_event(event)
    }

    pub fn remove_audio_event(&self, handle: u32) {
        if handle == 0 {
            return;
        }
        self.with_sink((), |sink| sink.remove_audio_event(handle));
    }

    pub fn is_currently_playing(&self, handle: u32) -> Bool {
        if handle == 0 {
            return false;
        }

        self.with_sink(false, |sink| sink.is_currently_playing(handle))
    }

    pub fn get_audio_length_ms(&self, event: &AudioEventRts) -> Real {
        let mut engine_event = event.clone();

        self.with_sink(0.0, |sink| {
            if let Some(info) = sink.find_audio_event_info(engine_event.get_event_name()) {
                engine_event.set_audio_event_info(info);
                sink.get_audio_length_ms(&engine_event)
            } else {
                0.0
            }
        })
    }

    pub fn set_volume(&self, volume: Real, affect: EngineAudioAffect) {
        self.with_sink((), |sink| sink.set_volume(volume, affect));
    }

    pub fn update(&self) {
        self.with_sink((), |sink| sink.update());
    }

    pub fn update_with_view(
        &self,
        observation: game_engine::common::audio::game_audio::AudioViewObservation,
        visible: &mut dyn FnMut(&game_engine::common::audio::audio_event_rts::Coord3D) -> bool,
    ) {
        self.with_sink((), |sink| sink.update_with_view(observation, visible));
    }

    pub fn pause_audio(&self, affect: EngineAudioAffect) {
        self.with_sink((), |sink| sink.pause_audio(affect));
    }

    pub fn resume_audio(&self, affect: EngineAudioAffect) {
        self.with_sink((), |sink| sink.resume_audio(affect));
    }

    /// C++ `TheAudio->loseFocus()` (`GameAudio.cpp:1071-1082`).
    pub fn lose_focus(&self) {
        self.with_sink((), |sink| sink.lose_focus());
    }

    /// C++ `TheAudio->regainFocus()` (`GameAudio.cpp:1086-1100`).
    pub fn regain_focus(&self) {
        self.with_sink((), |sink| sink.regain_focus());
    }

    pub fn set_audio_event_enabled(&self, event_name: &str, enabled: Bool) {
        self.with_sink((), |sink| {
            sink.set_audio_event_enabled(event_name.to_string(), enabled)
        });
    }

    pub fn set_audio_event_volume_override(&self, event_name: &str, volume: Real) {
        self.with_sink((), |sink| {
            sink.set_audio_event_volume_override(event_name.to_string(), volume)
        });
    }

    pub fn remove_audio_event_by_name(&self, event_name: &str) {
        self.with_sink((), |sink| sink.remove_playing_audio(event_name));
    }

    pub fn remove_disabled_events(&self) {
        self.with_sink((), |sink| sink.remove_all_disabled_audio());
    }

    /// C++ `TheAudio->hasMusicTrackCompleted(track, times)`.
    pub fn has_music_track_completed(&self, track_name: &str, number_of_times: i32) -> bool {
        self.with_sink(false, |sink| {
            sink.has_music_track_completed(track_name, number_of_times)
        })
    }
}
