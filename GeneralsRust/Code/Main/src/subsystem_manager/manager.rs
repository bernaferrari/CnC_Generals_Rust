use super::{
    ActionManagerSubsystem, AudioManagerSubsystem, BuildAssistantSubsystem, CDManagerSubsystem,
    FXListSubsystem, FileSystemSubsystem, GameClientSubsystem, GameLogicSubsystem,
    GameResultsQueueSubsystem, GameStateMapSubsystem, GameStateSubsystem, GlobalDataSubsystem,
    GlobalLanguageSubsystem, InputSystemSubsystem, LocomotorSubsystem, MessageStreamSubsystem,
    MetaMapSubsystem, NativeMessagePhase, ObjectCreationListSubsystem, PlayerTemplateSubsystem,
    RadarSubsystem, RankInfoStoreSubsystem, ScienceStoreSubsystem, SubsystemInterface,
    TerrainRoadsSubsystem, TerrainTypesSubsystem,
};
use crate::assets::archive::ArchiveImage;
use anyhow::{Result, anyhow};
use log::{error, info, warn};
use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant as StartupInstant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant as StartupInstant;
use ww3d_engine::FrameTiming;

#[cfg(feature = "game_client")]
pub(crate) struct ReceivingClientUpdateCursor {
    order: Vec<usize>,
    next: usize,
    messages: Vec<game_engine::common::message_stream::GameMessage>,
    stream: Option<game_engine::common::message_stream::PropagationCursor>,
}
#[cfg(feature = "game_client")]
impl ReceivingClientUpdateCursor {
    pub(crate) fn after_world_reset(mut self) -> Self {
        self.stream = self.stream.map(|cursor| cursor.after_world_reset());
        self.messages.clear();
        self
    }
}
#[cfg(feature = "game_client")]
pub(crate) enum ReceivingClientUpdateProgress {
    HostBoundary(ReceivingClientUpdateCursor),
    Complete(Vec<game_engine::common::message_stream::GameMessage>),
}

#[cfg(feature = "game_client")]
pub(crate) trait ReceivingClientPhaseDriver {
    fn menu_audio(&mut self) -> &mut dyn game_client::gui::menu_audio::MenuAudioEffects;
    fn propagate(
        &mut self,
        client: &mut game_client::core::GameClient,
        cursor: Option<game_engine::common::message_stream::PropagationCursor>,
    ) -> Result<game_engine::common::message_stream::PropagationProgress>;
    fn update_audio(
        &mut self,
        audio: &mut AudioManagerSubsystem,
        timing: Option<&FrameTiming>,
    ) -> Result<()>;
}

pub(super) trait SubsystemStorage: Send {
    fn name(&self) -> &'static str;
    fn type_id(&self) -> TypeId;
    fn interface(&self) -> &dyn SubsystemInterface;
    fn interface_mut(&mut self) -> &mut dyn SubsystemInterface;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn init(&mut self) -> Result<()>;
    fn reset(&mut self) -> Result<()>;
    fn update(&mut self, dt: f32) -> Result<()>;
    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.update(timing.delta_seconds())
    }
    fn shutdown(&mut self) -> Result<()>;
    fn post_process_load(&mut self) -> Result<()>;
}

struct TypedSubsystemStorage<T: SubsystemInterface + 'static> {
    subsystem: T,
}

impl<T: SubsystemInterface + 'static> TypedSubsystemStorage<T> {
    fn new(subsystem: T) -> Self {
        Self { subsystem }
    }
}

impl<T: SubsystemInterface + 'static> SubsystemStorage for TypedSubsystemStorage<T> {
    fn name(&self) -> &'static str {
        self.subsystem.name()
    }

    fn type_id(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn interface(&self) -> &dyn SubsystemInterface {
        &self.subsystem
    }

    fn interface_mut(&mut self) -> &mut dyn SubsystemInterface {
        &mut self.subsystem
    }

    fn as_any(&self) -> &dyn Any {
        &self.subsystem
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        &mut self.subsystem
    }

    fn init(&mut self) -> Result<()> {
        self.subsystem.init()
    }

    fn reset(&mut self) -> Result<()> {
        self.subsystem.reset()
    }

    fn update(&mut self, dt: f32) -> Result<()> {
        self.subsystem.update(dt)
    }

    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.subsystem.update_with_timing(timing)
    }

    fn shutdown(&mut self) -> Result<()> {
        self.subsystem.shutdown()
    }

    fn post_process_load(&mut self) -> Result<()> {
        self.subsystem.post_process_load()
    }
}

#[derive(Copy, Clone, Debug)]
pub struct SubsystemHandle<T> {
    index: usize,
    type_id: TypeId,
    _marker: PhantomData<T>,
}

impl<T: 'static> SubsystemHandle<T> {
    fn new(index: usize) -> Self {
        Self {
            index,
            type_id: TypeId::of::<T>(),
            _marker: PhantomData,
        }
    }

    pub fn get<'a>(&self, manager: &'a SubsystemManager) -> Option<&'a T> {
        manager
            .subsystems
            .get(self.index)
            .and_then(|slot| slot.as_any().downcast_ref::<T>())
    }

    pub fn get_mut<'a>(&self, manager: &'a mut SubsystemManager) -> Option<&'a mut T> {
        // The index is immutable for the lifetime of a handle, and `get_mut`
        // already gives this call the manager's sole mutable borrow.  The old
        // raw-pointer round trip added no capability, but weakened that
        // guarantee and made a future re-entrant caller unsafe by default.
        manager
            .subsystems
            .get_mut(self.index)
            .and_then(|slot| slot.as_any_mut().downcast_mut::<T>())
    }
}

/// Process services whose lifetime is the actual application run, not an engine.
pub(crate) struct ApplicationServices {
    message_stream: MessageStreamSubsystem,
    game_state: GameStateSubsystem,
    message_stream_initialized: bool,
    game_state_initialized: bool,
    save_load_initialized: bool,
    user_data_root: Option<std::path::PathBuf>,
}

impl ApplicationServices {
    pub(crate) fn new() -> Self {
        Self {
            message_stream: MessageStreamSubsystem::new(),
            game_state: GameStateSubsystem::new(),
            message_stream_initialized: false,
            game_state_initialized: false,
            save_load_initialized: false,
            user_data_root: None,
        }
    }

    fn owns_name(name: &str) -> bool {
        matches!(name, "MessageStream" | "GameState")
    }

    #[cfg(gpui_menu_native)]
    pub(crate) fn user_data_root(&self) -> Option<&std::path::Path> {
        self.user_data_root.as_deref()
    }

    pub(crate) fn admit_user_data_root(&mut self, root: &std::path::Path) -> Result<()> {
        match &self.user_data_root {
            Some(admitted) if admitted != root => Err(anyhow!(
                "ApplicationServices is already bound to user-data root {}; cannot rebind to {}",
                admitted.display(),
                root.display(),
            )),
            Some(_) => Ok(()),
            None => {
                self.user_data_root = Some(root.to_owned());
                Ok(())
            }
        }
    }

    fn initialize_named(&mut self, name: &str) -> Result<bool> {
        match name {
            "MessageStream" => {
                if !self.message_stream_initialized {
                    self.message_stream.init()?;
                    self.message_stream_initialized = true;
                }
            }
            "GameState" => {
                if !self.game_state_initialized {
                    self.game_state.init()?;
                    self.game_state_initialized = true;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(crate) fn initialize_save_load_system(&mut self, root: &std::path::Path) -> Result<()> {
        self.admit_user_data_root(root)?;
        if self.save_load_initialized {
            return Ok(());
        }
        // Preserve the startup cleanup order without constructing a session
        // manager that has no receiving game world.
        crate::save_load::SaveFileManager::with_save_directory(root.join("Save"))
            .init()
            .and_then(|()| {
                crate::save_load::ReplayManager::with_replay_directory(root.join("Save/Replays"))
                    .init()
            })
            .map_err(|error| anyhow!("Game state system init failed: {error}"))?;
        self.save_load_initialized = true;
        Ok(())
    }

    pub(crate) fn shutdown(&mut self) -> Result<()> {
        let mut first_error = None;
        if self.game_state_initialized {
            match self.game_state.shutdown() {
                Ok(()) => self.game_state_initialized = false,
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        if self.message_stream_initialized {
            match self.message_stream.shutdown() {
                Ok(()) => self.message_stream_initialized = false,
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for ApplicationServices {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            error!("Failed to shut down application services: {error}");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn join_scoped_boot_worker<T>(handle: std::thread::ScopedJoinHandle<'_, T>) -> T {
    match handle.join() {
        Ok(value) => value,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

/// Rebind the exact service views the main initializing thread would have seen.
/// The boot workers only produce owned values; this scoped publish exists so
/// their legacy resolver helpers observe the same instance-scoped scan cache
/// and still-empty Main archive slot as the serial path. No worker admits its
/// result into a shared subsystem catalog.
#[cfg(not(target_arch = "wasm32"))]
fn with_boot_tls_views<R>(
    common: Option<Arc<game_engine::common::common_services::CommonServices>>,
    main: Option<Arc<crate::main_services::MainServices>>,
    f: impl FnOnce() -> R,
) -> R {
    match common {
        Some(common) => game_engine::common::common_services::with_common_services(
            &common,
            || match main {
                Some(main) => crate::main_services::with_main_services(&main, f),
                None => f(),
            },
        ),
        None => match main {
            Some(main) => crate::main_services::with_main_services(&main, f),
            None => f(),
        },
    }
}

pub struct SubsystemManager {
    pub(super) subsystems: Vec<Box<dyn SubsystemStorage>>,
    indices_by_type: HashMap<TypeId, usize>,
    indices_by_name: HashMap<&'static str, usize>,
    pub(super) initialization_order: Vec<&'static str>,
    /// Per-frame update order matching C++ GameEngine::update() (GameEngine.cpp:722-756).
    /// Subsystems not listed here are updated after all ordered subsystems.
    update_order: Vec<&'static str>,
    initialized: bool,
    start_time: Option<StartupInstant>,
}

impl Default for SubsystemManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemManager {
    pub fn new() -> Self {
        // Define startup initialization order matching the C++ GameEngine::init() sequence.
        // The per-frame update order is defined separately in `update_order` to match
        // C++ GameEngine::update() (GameEngine.cpp:722-756).
        let initialization_order = vec![
            "FileSystem",              // File system must be first
            "GlobalData",              // Load core INI configuration
            "ScienceStore",            // Science/rank-linked data
            "TerrainTypes",            // Terrain bootstrap
            "TerrainRoads",            // Terrain road bootstrap
            "GlobalLanguage",          // Global language/font metadata
            "CDManager",               // Legacy CD/DVD subsystem
            "AudioManager",            // Audio subsystem
            "MessageStream",           // Message propagation
            "RankInfoStore",           // Generals rank progression
            "PlayerTemplateStore",     // Player/faction templates
            "FXListStore",             // FX list bootstrap
            "LocomotorStore",          // Movement templates
            "ObjectCreationListStore", // OCL bootstrap
            "BuildAssistant",          // Build assistant backend
            "GameClient",              // Game client (drawables, effects)
            "InputSystem",             // Input handling
            "GameLogic",               // Game logic
            "Radar",                   // Radar/minimap is initialized after gameplay systems
            "MetaMap",                 // Command map / hotkey bootstrap
            "ActionManager",           // Gameplay action validation helper
            "GameStateMap",            // Save-game map bootstrap
            "GameState",               // Save-game singleton state
            "GameResultsQueue",        // Post-game results queue stub
        ];

        let update_order = vec![
            "Radar",         // C++: TheRadar->UPDATE()
            "AudioManager",  // C++: TheAudio->UPDATE()
            "GameClient",    // C++: TheGameClient->UPDATE()
            "MessageStream", // C++: TheMessageStream->propagateMessages()
            "Network",       // C++: TheNetwork->UPDATE() (conditional on active session)
            "CDManager",     // C++: TheCDManager->UPDATE()
            "GameLogic",     // C++: TheGameLogic->UPDATE() (conditional on network frame ready)
        ];

        Self {
            subsystems: Vec::new(),
            indices_by_type: HashMap::new(),
            indices_by_name: HashMap::new(),
            initialization_order,
            update_order,
            initialized: false,
            start_time: None,
        }
    }

    /// Add a subsystem to be managed, returning a handle for typed access.
    pub fn add_subsystem<T: SubsystemInterface + 'static>(
        &mut self,
        subsystem: T,
    ) -> SubsystemHandle<T> {
        let slot = Box::new(TypedSubsystemStorage::new(subsystem));
        let name = slot.name();
        // Index by the concrete subsystem type to guarantee handle_for/get/get_mut parity.
        let type_id = TypeId::of::<T>();
        self.subsystems.push(slot);
        let index = self.subsystems.len() - 1;
        self.indices_by_name.insert(name, index);
        self.indices_by_type.insert(type_id, index);
        SubsystemHandle::new(index)
    }

    pub fn get_interface_by_name(&self, name: &'static str) -> Option<&dyn SubsystemInterface> {
        self.indices_by_name
            .get(name)
            .and_then(|&idx| self.subsystems.get(idx).map(|slot| slot.interface()))
    }

    pub fn get_interface_by_name_mut(
        &mut self,
        name: &'static str,
    ) -> Option<&mut dyn SubsystemInterface> {
        if let Some(&idx) = self.indices_by_name.get(name) {
            return self
                .subsystems
                .get_mut(idx)
                .map(|slot| slot.interface_mut());
        }
        None
    }

    /// Initialize all subsystems in the correct order
    pub fn initialize_all(&mut self) -> Result<()> {
        self.initialize_all_with_application_services(None)
    }

    fn initialize_all_with_application_services(
        &mut self,
        application_services: Option<&mut ApplicationServices>,
    ) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        let result = self.initialize_all_with_application_services_parallel(application_services);
        #[cfg(target_arch = "wasm32")]
        let result = self.initialize_all_with_application_services_serial(application_services);
        result
    }

    #[cfg(target_arch = "wasm32")]
    fn initialize_all_with_application_services_serial(
        &mut self,
        mut application_services: Option<&mut ApplicationServices>,
    ) -> Result<()> {
        info!("Starting subsystem initialization sequence");
        self.start_time = Some(StartupInstant::now());
        self.initialized = false;

        let mut initialized = HashSet::new();

        // Initialize in the predefined order
        for &target_name in &self.initialization_order {
            let start_time = StartupInstant::now();
            match self.indices_by_name.get(target_name).copied() {
                Some(index) => {
                    if target_name == "MessageStream" {
                        if let Some(services) = application_services.as_deref_mut() {
                            services.initialize_named(target_name)?;
                        }
                    }
                    let slot = self.subsystems.get_mut(index).ok_or_else(|| {
                        anyhow!(
                            "Subsystem {} index {} is out of bounds during initialization",
                            target_name,
                            index
                        )
                    })?;

                    info!("Initializing subsystem: {}", target_name);

                    if let Err(e) = slot.init() {
                        error!("Failed to initialize subsystem {}: {}", target_name, e);
                        return Err(anyhow!(
                            "Subsystem {} initialization failed: {}",
                            target_name,
                            e
                        ));
                    }

                    let duration = start_time.elapsed();
                    info!(
                        "✅ {} initialized in {:.2}ms",
                        target_name,
                        duration.as_millis()
                    );
                    initialized.insert(index);
                }
                None => {
                    if let Some(services) = application_services.as_deref_mut() {
                        if services.initialize_named(target_name)? {
                            continue;
                        }
                    } else if ApplicationServices::owns_name(target_name) {
                        // Direct engine fixtures do not own application services.
                        continue;
                    }
                    let err = anyhow!("Subsystem {} not found during initialization", target_name);
                    error!("{}", err);
                    return Err(err);
                }
            }
        }

        // Initialize any remaining subsystems not in the order list
        for (index, slot) in self.subsystems.iter_mut().enumerate() {
            if initialized.contains(&index) {
                continue;
            }
            let name = slot.name();
            info!("Initializing additional subsystem: {}", name);
            if let Err(e) = slot.init() {
                error!("Failed to initialize additional subsystem {}: {}", name, e);
                return Err(anyhow!(
                    "Additional subsystem {} initialization failed: {}",
                    name,
                    e
                ));
            }
        }

        // Post-process loading phase
        info!("Running post-process loading for all subsystems");
        for slot in &mut self.subsystems {
            let name = slot.name();
            if let Err(e) = slot.post_process_load() {
                error!("Post-process loading failed for {}: {}", name, e);
                return Err(anyhow!(
                    "Subsystem {} post-process loading failed: {}",
                    name,
                    e
                ));
            }
        }

        self.initialized = true;
        let total_time = self
            .start_time
            .map(|start| start.elapsed())
            .unwrap_or_default();
        info!(
            "✅ All subsystems initialized successfully in {:.2}ms",
            total_time.as_millis()
        );

        Ok(())
    }

    /// Native boot fan-out for the two heavyweight subsystem producers that can
    /// be shaped as owned production + ordered admission without touching their
    /// INI implementations: the Common filesystem mount plan and the audio
    /// sound-effects table. PlayerTemplate remains serial here because its
    /// parse interns through the shared NameKey namespace and its discovery /
    /// admission implementation lives in Common INI code outside this slice.
    #[cfg(not(target_arch = "wasm32"))]
    fn initialize_all_with_application_services_parallel(
        &mut self,
        mut application_services: Option<&mut ApplicationServices>,
    ) -> Result<()> {
        info!("Starting subsystem initialization sequence");
        self.start_time = Some(StartupInstant::now());
        self.initialized = false;

        let mut initialized = HashSet::new();

        std::thread::scope(|scope| -> Result<()> {
            let overlap_file_system = self
                .initialization_order
                .iter()
                .any(|name| *name == "FileSystem")
                && self.get::<FileSystemSubsystem>().is_some();
            let overlap_audio = self
                .initialization_order
                .iter()
                .any(|name| *name == "AudioManager")
                && self.get::<AudioManagerSubsystem>().is_some();
            // Probe-only managers must not manufacture test-ambient services merely
            // because the parallel path consulted them.
            let common_services = if overlap_file_system || overlap_audio {
                game_engine::common::common_services::try_common_services()
            } else {
                None
            };
            let main_services = if overlap_audio {
                crate::main_services::try_main_services()
            } else {
                None
            };

            let mut file_system_worker = None;
            if overlap_file_system
                && let Some(files) = self.get::<FileSystemSubsystem>()
                && let Some(common) = common_services.as_ref()
            {
                let application = Arc::clone(&common.application);
                let common = Arc::clone(common);
                let startup_archives = files.startup_archives.clone();
                file_system_worker = Some(scope.spawn(move || {
                    game_engine::common::common_services::with_common_services(&common, move || {
                        FileSystemSubsystem::produce_common_filesystem_plan(
                            application,
                            startup_archives,
                        )
                    })
                }));
            }

            let mut audio_worker = None;
            if overlap_audio {
                let common = common_services.clone();
                let main = main_services.clone();
                audio_worker = Some(scope.spawn(move || {
                    with_boot_tls_views(common, main, || {
                        crate::assets::SoundEffectsTable::load_default()
                    })
                }));
            }

            // Initialize in the predefined order. Joining each worker at its
            // ordered position preserves the C++ admission/error order; the
            // workers only overlap production IO with each other.
            for &target_name in &self.initialization_order {
                let start_time = StartupInstant::now();
                match self.indices_by_name.get(target_name).copied() {
                    Some(index) => {
                        if target_name == "MessageStream" {
                            if let Some(services) = application_services.as_deref_mut() {
                                if let Err(error) = services.initialize_named(target_name) {
                                    if let Some(handle) = file_system_worker.take() {
                                        let _ = handle.join();
                                    }
                                    if let Some(handle) = audio_worker.take() {
                                        let _ = handle.join();
                                    }
                                    return Err(error);
                                }
                            }
                        }
                        let Some(slot) = self.subsystems.get_mut(index) else {
                            if let Some(handle) = file_system_worker.take() {
                                let _ = handle.join();
                            }
                            if let Some(handle) = audio_worker.take() {
                                let _ = handle.join();
                            }
                            return Err(anyhow!(
                                "Subsystem {} index {} is out of bounds during initialization",
                                target_name,
                                index
                            ));
                        };

                        info!("Initializing subsystem: {}", target_name);

                        let init_result = if target_name == "FileSystem"
                            && let Some(handle) = file_system_worker.take()
                        {
                            info!("Initializing FileSystem subsystem");
                            match join_scoped_boot_worker(handle) {
                                Ok(prepared) => match slot
                                    .as_any_mut()
                                    .downcast_mut::<FileSystemSubsystem>()
                                {
                                    Some(files) => files
                                        .admit_common_filesystem_plan(prepared)
                                        .and_then(|()| {
                                            files.complete_initialization_after_common_mount()
                                        }),
                                    None => Err(anyhow!(
                                        "FileSystem subsystem type must match its name"
                                    )),
                                },
                                Err(error) => Err(error),
                            }
                        } else if target_name == "AudioManager"
                            && let Some(handle) = audio_worker.take()
                        {
                            info!("Initializing AudioManager subsystem");
                            let sound_effects_table = join_scoped_boot_worker(handle);
                            match slot.as_any_mut().downcast_mut::<AudioManagerSubsystem>() {
                                Some(audio) => {
                                    audio.init_with_sound_effects_table(sound_effects_table)
                                }
                                None => Err(anyhow!(
                                    "AudioManager subsystem type must match its name"
                                )),
                            }
                        } else {
                            slot.init()
                        };

                        if let Err(e) = init_result {
                            if let Some(handle) = file_system_worker.take() {
                                let _ = handle.join();
                            }
                            if let Some(handle) = audio_worker.take() {
                                let _ = handle.join();
                            }
                            error!("Failed to initialize subsystem {}: {}", target_name, e);
                            return Err(anyhow!(
                                "Subsystem {} initialization failed: {}",
                                target_name,
                                e
                            ));
                        }

                        let duration = start_time.elapsed();
                        info!(
                            "✅ {} initialized in {:.2}ms",
                            target_name,
                            duration.as_millis()
                        );
                        initialized.insert(index);
                    }
                    None => {
                        if let Some(services) = application_services.as_deref_mut() {
                            match services.initialize_named(target_name) {
                                Ok(true) => continue,
                                Ok(false) => {}
                                Err(error) => {
                                    if let Some(handle) = file_system_worker.take() {
                                        let _ = handle.join();
                                    }
                                    if let Some(handle) = audio_worker.take() {
                                        let _ = handle.join();
                                    }
                                    return Err(error);
                                }
                            }
                        } else if ApplicationServices::owns_name(target_name) {
                            // Direct engine fixtures do not own application services.
                            continue;
                        }
                        let err = anyhow!("Subsystem {} not found during initialization", target_name);
                        error!("{}", err);
                        if let Some(handle) = file_system_worker.take() {
                            let _ = handle.join();
                        }
                        if let Some(handle) = audio_worker.take() {
                            let _ = handle.join();
                        }
                        return Err(err);
                    }
                }
            }

            // Initialize any remaining subsystems not in the order list.
            for (index, slot) in self.subsystems.iter_mut().enumerate() {
                if initialized.contains(&index) {
                    continue;
                }
                let name = slot.name();
                info!("Initializing additional subsystem: {}", name);
                if let Err(e) = slot.init() {
                    if let Some(handle) = file_system_worker.take() {
                        let _ = handle.join();
                    }
                    if let Some(handle) = audio_worker.take() {
                        let _ = handle.join();
                    }
                    error!("Failed to initialize additional subsystem {}: {}", name, e);
                    return Err(anyhow!(
                        "Additional subsystem {} initialization failed: {}",
                        name,
                        e
                    ));
                }
            }

            // Post-process loading phase.
            info!("Running post-process loading for all subsystems");
            for slot in &mut self.subsystems {
                let name = slot.name();
                if let Err(e) = slot.post_process_load() {
                    if let Some(handle) = file_system_worker.take() {
                        let _ = handle.join();
                    }
                    if let Some(handle) = audio_worker.take() {
                        let _ = handle.join();
                    }
                    error!("Post-process loading failed for {}: {}", name, e);
                    return Err(anyhow!(
                        "Subsystem {} post-process loading failed: {}",
                        name,
                        e
                    ));
                }
            }

            self.initialized = true;
            let total_time = self
                .start_time
                .map(|start| start.elapsed())
                .unwrap_or_default();
            info!(
                "✅ All subsystems initialized successfully in {:.2}ms",
                total_time.as_millis()
            );

            Ok(())
        })
    }

    /// Reset all subsystems (for new games)
    pub fn reset_all(&mut self) -> Result<()> {
        info!("Resetting all subsystems");

        // C++ parity: reset in reverse registration order so teardown-sensitive
        // subsystems unwind in the opposite order they were brought up.
        for slot in self.subsystems.iter_mut().rev() {
            let name = slot.name();
            if let Err(e) = slot.reset() {
                error!("Failed to reset subsystem {}: {}", name, e);
                // Continue with other subsystems even if one fails
            }
        }

        info!("All subsystems reset");
        Ok(())
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn reset_all_receiving_client(
        &mut self,
        client: &mut game_client::core::GameClient,
    ) -> Result<()> {
        let stream_index = self
            .indices_by_type
            .get(&TypeId::of::<NativeMessagePhase>())
            .copied();
        for index in (0..self.subsystems.len()).rev() {
            if Some(index) == stream_index {
                client.clear_pending_client_messages();
                continue;
            }
            if let Err(error) = self.subsystems[index].reset() {
                error!(
                    "Failed to reset subsystem {}: {error}",
                    self.subsystems[index].name()
                );
            }
        }
        Ok(())
    }

    fn update_slot_receiving_audio(
        slot: &mut dyn SubsystemStorage,
        dt: f32,
        timing: Option<&FrameTiming>,
        audio_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<()> {
        if let Some(audio) = slot.as_any_mut().downcast_mut::<AudioManagerSubsystem>() {
            audio.update_receiving_audio(timing, audio_random)
        } else if let Some(timing) = timing {
            slot.update_with_timing(timing)
        } else {
            slot.update(dt)
        }
    }

    /// Update all subsystems in C++ GameEngine::update() order.
    pub fn update_all(
        &mut self,
        dt: f32,
        audio_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<()> {
        let mut updated = HashSet::new();
        for &target_name in &self.update_order {
            if let Some(&index) = self.indices_by_name.get(target_name) {
                if let Some(slot) = self.subsystems.get_mut(index) {
                    let name = slot.name();
                    if let Err(e) =
                        Self::update_slot_receiving_audio(&mut **slot, dt, None, audio_random)
                    {
                        error!("Error updating subsystem {}: {}", name, e);
                    }
                    updated.insert(index);
                }
            }
        }
        for (index, slot) in self.subsystems.iter_mut().enumerate() {
            if updated.contains(&index) {
                continue;
            }
            let name = slot.name();
            if let Err(e) = Self::update_slot_receiving_audio(&mut **slot, dt, None, audio_random) {
                error!("Error updating subsystem {}: {}", name, e);
            }
        }
        Ok(())
    }

    /// Update all subsystems with full frame timing in C++ GameEngine::update() order.
    pub fn update_all_with_timing(
        &mut self,
        timing: &FrameTiming,
        audio_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<()> {
        let mut updated = HashSet::new();
        for &target_name in &self.update_order {
            if let Some(&index) = self.indices_by_name.get(target_name) {
                if let Some(slot) = self.subsystems.get_mut(index) {
                    let name = slot.name();
                    if let Err(e) = Self::update_slot_receiving_audio(
                        &mut **slot,
                        timing.delta_seconds(),
                        Some(timing),
                        audio_random,
                    ) {
                        error!("Error updating subsystem {}: {}", name, e);
                    }
                    updated.insert(index);
                }
            }
        }
        for (index, slot) in self.subsystems.iter_mut().enumerate() {
            if updated.contains(&index) {
                continue;
            }
            let name = slot.name();
            if let Err(e) = Self::update_slot_receiving_audio(
                &mut **slot,
                timing.delta_seconds(),
                Some(timing),
                audio_random,
            ) {
                error!("Error updating subsystem {}: {}", name, e);
            }
        }
        Ok(())
    }

    /// Preserve the registered update phases while borrowing the actual native client.
    #[cfg(feature = "game_client")]
    pub(crate) fn update_all_receiving_client(
        &mut self,
        dt: f32,
        timing: Option<&FrameTiming>,
        client: &mut game_client::core::GameClient,
        menu_world: game_client::gui::campaign_launch_host_bridge::MenuWorldFacts,
        resume: Option<ReceivingClientUpdateCursor>,
        phases: &mut dyn ReceivingClientPhaseDriver,
    ) -> Result<ReceivingClientUpdateProgress> {
        let client_index = self
            .indices_by_type
            .get(&TypeId::of::<GameClientSubsystem>())
            .copied();
        let stream_index = self
            .indices_by_type
            .get(&TypeId::of::<NativeMessagePhase>())
            .copied();
        let audio_index = self
            .indices_by_type
            .get(&TypeId::of::<AudioManagerSubsystem>())
            .copied();
        let mut cursor = resume.unwrap_or_else(|| {
            let mut order = Vec::new();
            let mut admitted = HashSet::new();
            for target in &self.update_order {
                if let Some(&index) = self.indices_by_name.get(target) {
                    if admitted.insert(index) {
                        order.push(index);
                    }
                }
            }
            order.extend((0..self.subsystems.len()).filter(|index| !admitted.contains(index)));
            ReceivingClientUpdateCursor {
                order,
                next: 0,
                messages: Vec::new(),
                stream: None,
            }
        });
        while let Some(&index) = cursor.order.get(cursor.next) {
            cursor.next += 1;
            let result = if Some(index) == client_index {
                self.get_mut::<GameClientSubsystem>()
                    .ok_or_else(|| anyhow!("typed GameClient registration changed"))?
                    .update_receiving_client(timing, client, menu_world, phases.menu_audio())
            } else if Some(index) == audio_index {
                let audio = self
                    .get_mut::<AudioManagerSubsystem>()
                    .ok_or_else(|| anyhow!("typed Audio registration changed"))?;
                phases.update_audio(audio, timing)
            } else if Some(index) == stream_index {
                match phases.propagate(client, cursor.stream.take())? {
                    game_engine::common::message_stream::PropagationProgress::Complete(
                        messages,
                    ) => cursor.messages.extend(messages),
                    game_engine::common::message_stream::PropagationProgress::HostBoundary(
                        stream,
                    ) => {
                        cursor.next -= 1;
                        cursor.stream = Some(stream);
                        return Ok(ReceivingClientUpdateProgress::HostBoundary(cursor));
                    }
                }
                Ok(())
            } else {
                if let Some(timing) = timing {
                    self.subsystems[index].update_with_timing(timing)
                } else {
                    self.subsystems[index].update(dt)
                }
            };
            if let Err(error) = result {
                error!(
                    "Error updating subsystem {}: {error}",
                    self.subsystems[index].name()
                );
            }
            if Some(index) == client_index && client.has_menu_host_requests() {
                return Ok(ReceivingClientUpdateProgress::HostBoundary(cursor));
            }
        }
        Ok(ReceivingClientUpdateProgress::Complete(cursor.messages))
    }

    /// Obtain a typed handle to a subsystem, if registered.
    pub fn handle_for<T: SubsystemInterface + 'static>(&self) -> Option<SubsystemHandle<T>> {
        self.indices_by_type
            .get(&TypeId::of::<T>())
            .copied()
            .map(SubsystemHandle::new)
    }

    /// Borrow a subsystem immutably by type.
    pub fn get<T: SubsystemInterface + 'static>(&self) -> Option<&T> {
        self.indices_by_type
            .get(&TypeId::of::<T>())
            .and_then(|&index| self.subsystems.get(index))
            .and_then(|slot| slot.as_any().downcast_ref::<T>())
    }

    /// Borrow a subsystem mutably by type.
    pub fn get_mut<T: SubsystemInterface + 'static>(&mut self) -> Option<&mut T> {
        self.indices_by_type
            .get(&TypeId::of::<T>())
            .copied()
            .and_then(move |index| self.subsystems.get_mut(index))
            .and_then(|slot| slot.as_any_mut().downcast_mut::<T>())
    }

    /// Shutdown all subsystems
    pub fn shutdown_all(&mut self) -> Result<()> {
        self.shutdown_with_application_services(true)
    }

    fn shutdown_engine_owned(&mut self) -> Result<()> {
        self.shutdown_with_application_services(false)
    }

    fn shutdown_with_application_services(
        &mut self,
        include_application_services: bool,
    ) -> Result<()> {
        info!("Shutting down all owned subsystems");

        // Shutdown in reverse order. Application singleton adapters belong to
        // the run_loop ApplicationServices owner, never to an engine Drop.
        for slot in self.subsystems.iter_mut().rev() {
            let name = slot.name();
            if !include_application_services && ApplicationServices::owns_name(name) {
                continue;
            }
            info!("Shutting down subsystem: {}", name);
            if let Err(e) = slot.shutdown() {
                error!("Error shutting down subsystem {}: {}", name, e);
            }
        }

        self.subsystems.clear();
        self.indices_by_name.clear();
        self.indices_by_type.clear();
        self.start_time = None;
        self.initialized = false;
        info!("All subsystems shut down");
        Ok(())
    }

    /// Check if all subsystems are initialized
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Get initialization statistics
    pub fn get_stats(&self) -> SubsystemStats {
        SubsystemStats {
            total_subsystems: self.subsystems.len(),
            initialized: self.initialized,
            initialization_time: self.start_time.map(|start| start.elapsed()),
        }
    }

    /// Reset only the input subsystem (e.g. on WM_SETFOCUS / WM_KILLFOCUS)
    /// without broadcasting a spurious inactive focus transition.
    pub fn reset_input_system(&mut self) -> Result<()> {
        if let Some(input_system) = self.get_mut::<InputSystemSubsystem>() {
            if let Err(err) = input_system.reset() {
                warn!("Failed to reset input system during focus change: {}", err);
            }
        }
        Ok(())
    }

    /// Notify all subsystems of focus change (for graphics device reset equivalent)
    pub fn notify_focus_change(&mut self, active: bool) -> Result<()> {
        info!(
            "📡 Notifying all subsystems of focus change: {}",
            if active { "active" } else { "inactive" }
        );

        if !active {
            if let Some(input_system) = self.get_mut::<InputSystemSubsystem>() {
                if let Err(err) = input_system.reset() {
                    warn!("Failed to reset input system during focus loss: {}", err);
                }
            }
        }

        Ok(())
    }

    /// Notify audio subsystem of focus change (matches TheAudio->loseFocus/regainFocus)
    pub fn notify_audio_focus_change(
        &mut self,
        active: bool,
        audio: &gamelogic::helpers::TheAudio,
    ) -> Result<()> {
        info!(
            "🔊 Notifying audio subsystem of focus change: {}",
            if active { "gained" } else { "lost" }
        );

        // C++ WinMain.cpp:451-464 WM_ACTIVATE → TheAudio->loseFocus/regainFocus.
        if active {
            audio.regain_focus();
        } else {
            audio.lose_focus();
        }

        Ok(())
    }
}

/// Subsystem statistics
#[derive(Debug)]
pub struct SubsystemStats {
    pub total_subsystems: usize,
    pub initialized: bool,
    pub initialization_time: Option<std::time::Duration>,
}

/// Register native subsystems in C++ startup order and initialize them on the
/// owning engine instance. The manager is never published globally.
impl SubsystemManager {
    pub(crate) fn initialize_for_user_data(
        &mut self,
        user_data_root: Option<&std::path::Path>,
        application_services: &mut ApplicationServices,
        startup_archives: &[ArchiveImage],
    ) -> Result<()> {
        if let Some(root) = user_data_root {
            application_services.admit_user_data_root(root)?;
        }
        if self.subsystems.is_empty() {
            self.register_default_subsystems(user_data_root, startup_archives);
        }
        admit_global_data_user_data_root(self, user_data_root);
        if !self.is_initialized() {
            self.initialize_all_with_application_services(Some(application_services))?;
            // C++ GameEngine::init() lines 674-676: initialize these after
            // subsystem init and before the first reset/game start.
            game_engine::common::system::kind_of::init_kind_of_masks();
            game_engine::common::system::disabled_types::init_disabled_masks();
        }
        Ok(())
    }

    fn register_default_subsystems(
        &mut self,
        user_data_root: Option<&std::path::Path>,
        startup_archives: &[ArchiveImage],
    ) {
        let mut files = FileSystemSubsystem::new();
        files.startup_archives.extend_from_slice(startup_archives);
        let _ = self.add_subsystem(files);
        let _ = self.add_subsystem(GlobalDataSubsystem::with_user_data_root(user_data_root));
        let _ = self.add_subsystem(ScienceStoreSubsystem::new());
        let _ = self.add_subsystem(TerrainTypesSubsystem::new());
        let _ = self.add_subsystem(TerrainRoadsSubsystem::new());
        let _ = self.add_subsystem(GlobalLanguageSubsystem::new());
        let _ = self.add_subsystem(CDManagerSubsystem::new());
        let _ = self.add_subsystem(AudioManagerSubsystem::new());
        let _ = self.add_subsystem(NativeMessagePhase);
        let _ = self.add_subsystem(RankInfoStoreSubsystem::new());
        let _ = self.add_subsystem(PlayerTemplateSubsystem::new());
        let _ = self.add_subsystem(FXListSubsystem::new());
        let _ = self.add_subsystem(LocomotorSubsystem::new());
        let _ = self.add_subsystem(ObjectCreationListSubsystem::new());
        let _ = self.add_subsystem(BuildAssistantSubsystem::new());
        let _ = self.add_subsystem(GameClientSubsystem::new());
        let _ = self.add_subsystem(InputSystemSubsystem::new());
        let _ = self.add_subsystem(GameLogicSubsystem::new());
        let _ = self.add_subsystem(RadarSubsystem::new());
        let _ = self.add_subsystem(MetaMapSubsystem::new());
        let _ = self.add_subsystem(ActionManagerSubsystem::new());
        let _ = self.add_subsystem(GameStateMapSubsystem::new());
        let _ = self.add_subsystem(GameResultsQueueSubsystem::new());
        // GameState is owned by the application runner.
        // Network is registered lazily when multiplayer startup actually needs it.
    }
}

impl Drop for SubsystemManager {
    fn drop(&mut self) {
        if !self.subsystems.is_empty() {
            if let Err(error) = self.shutdown_engine_owned() {
                error!("Failed to shut down engine-owned subsystems: {error}");
            }
        }
    }
}

pub(super) fn admit_global_data_user_data_root(
    manager: &mut SubsystemManager,
    root: Option<&std::path::Path>,
) {
    if let Some(root) = root {
        if let Some(data) = manager.get_mut::<GlobalDataSubsystem>() {
            data.user_data_root = Some(root.to_owned());
        }
    }
}
