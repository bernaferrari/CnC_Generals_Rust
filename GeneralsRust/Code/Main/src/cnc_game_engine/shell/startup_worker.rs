use super::boot::BootStageTimer;
use super::object_ini_boot::ObjectSourceSnapshot;
use super::startup_definition_source::StartupSimulationRules;
use super::startup_ini_inputs as sources;
use game_engine::common::rts::science::ScienceNameFacts;
use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;

type StartupResult<T> = std::result::Result<T, String>;

fn catch_startup_failure<T>(work: impl FnOnce() -> StartupResult<T>) -> StartupResult<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).map_err(|panic| {
        let detail = panic
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string payload");
        format!("startup map load panicked: {detail}")
    })?
}

// TLS bindings do not cross threads. All parsers must see the same application
// and world even when the caller has already resumed its event loop.
struct StartupServices {
    common: Option<Arc<game_engine::common::common_services::CommonServices>>,
    world: Arc<gamelogic::system::engine_stores::WorldServices>,
    main: Option<Arc<crate::main_services::MainServices>>,
}

impl StartupServices {
    fn capture() -> Self {
        use gamelogic::system::engine_stores;
        Self {
            common: game_engine::common::common_services::try_common_services(),
            world: engine_stores::try_active_services()
                .unwrap_or_else(engine_stores::new_world_services),
            main: crate::main_services::try_main_services(),
        }
    }

    fn run<T>(&self, work: impl FnOnce() -> T) -> T {
        let _common = self
            .common
            .clone()
            .map(game_engine::common::common_services::CommonServicesScope::from_services);
        gamelogic::system::engine_stores::with_world_services(&self.world, || match &self.main {
            Some(main) => crate::main_services::with_main_services(main, work),
            None => work(),
        })
    }
}

// Native lanes borrow the frozen inputs until the scope ends, including on
// early errors. On wasm the same work runs inline at its commit point.
#[cfg(not(target_arch = "wasm32"))]
fn startup_lane<'s, T: Send + 's>(
    scope: &'s std::thread::Scope<'s, '_>,
    work: impl FnOnce() -> T + Send + 's,
) -> impl FnOnce() -> T + 's {
    let handle = scope.spawn(work);
    move || {
        handle
            .join()
            .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
    }
}

#[cfg(target_arch = "wasm32")]
fn startup_lane<'s, T: 's>(
    _: &'s std::thread::Scope<'s, '_>,
    work: impl FnOnce() -> T + 's,
) -> impl FnOnce() -> T + 's {
    work
}

struct StartupWorker {
    assets: Arc<std::sync::Mutex<crate::assets::manager::AssetManager>>,
    services: StartupServices,
    sender: mpsc::Sender<StartupLoadMessage>,
    signal: super::startup_worker_owner::StartupWorkerSignal,
}

struct StartupCatalogs {
    objects: crate::assets::ReceivingObjectContent,
    ai: game_engine::common::ini::AIData,
    command_map_sources: Vec<String>,
    ini_crc: u32,
}

impl CnCGameEngine {
    pub(super) fn spawn_startup_map_load(
        application_assets: Arc<std::sync::Mutex<crate::assets::manager::AssetManager>>,
        definitions: StartupDefinitions,
        target: StartupTarget,
        player_name: Option<String>,
        recorder_inputs: game_engine::common::recorder::RecorderOwnerInputs,
    ) -> StartupLoadState {
        let (sender, receiver) = mpsc::channel();
        let (worker_owner, worker_signal) = super::startup_worker_owner::worker_pair();

        let worker = StartupWorker {
            assets: application_assets,
            services: StartupServices::capture(),
            sender,
            signal: worker_signal,
        };
        let run = move || {
            worker.services.run(|| {
                worker.progress(0.03, "Preparing startup archive access");

                let result = catch_startup_failure(|| {
                    worker.prepare(definitions, target, player_name, recorder_inputs)
                });

                if worker
                    .sender
                    .send(StartupLoadMessage::Prepared(result))
                    .is_err()
                {
                    debug!("Startup result discarded after the engine dropped the receiver");
                }
            })
        };
        #[cfg(not(target_arch = "wasm32"))]
        thread::spawn(run);
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            run();
        });

        StartupLoadState::InProgress {
            _worker_owner: worker_owner,
            receiver,
            started_at: Instant::now(),
            last_worker_progress: 0.0,
            last_worker_phase: None,
            last_worker_logged_bucket: 0,
        }
    }
}

impl StartupWorker {
    fn progress(&self, progress: f32, phase: &str) {
        let _ = self.sender.send(StartupLoadMessage::Progress {
            progress: progress.clamp(0.0, 0.995),
            phase: phase.to_owned(),
        });
    }

    fn prepare(
        &self,
        mut definitions: StartupDefinitions,
        target: StartupTarget,
        player_name: Option<String>,
        recorder_inputs: game_engine::common::recorder::RecorderOwnerInputs,
    ) -> StartupResult<StartupPreparedLoadResult> {
        self.signal.validate()?;
        self.progress(0.14, "Startup archives ready");
        let catalogs = self.load_catalogs(&mut definitions.simulation, &definitions.objects)?;
        self.signal.validate()?;
        let timer = BootStageTimer::start("worker.game_logic_new_game");
        self.progress(0.18, "Creating game session");
        let (game_logic, command_map_sources) =
            self.create_session(definitions, catalogs, recorder_inputs)?;
        self.progress(0.22, "Priming object templates");
        let prepared = self.start_target(game_logic, target, player_name, command_map_sources)?;
        timer.finish();
        self.progress(0.24, "Startup catalogs ready");
        Ok(prepared)
    }

    fn read_ini(&self, path: &str) -> StartupResult<Option<String>> {
        if let Some(text) = CnCGameEngine::read_startup_ini_from_disk(path) {
            return Ok(Some(text));
        }
        super::startup_definition_source::read_optional_text(&self.assets, path)
    }

    fn load_catalogs(
        &self,
        rules: &mut StartupSimulationRules,
        objects: &ObjectSourceSnapshot,
    ) -> StartupResult<StartupCatalogs> {
        let timer = BootStageTimer::start("worker.input_capture");
        let language = game_engine::common::ini::ini_webpage_url::get_registry_language();
        let lang_path = format!("Data/{}/CommandMap.ini", language.as_str());
        let inputs = sources::StartupIniInputs::capture(&lang_path, |path| self.read_ini(path));
        timer.finish();
        let read = |path: &str| inputs.lookup(path).unwrap_or_else(|| self.read_ini(path));

        std::thread::scope(|scope| {
            let crc = startup_lane(scope, || startup_ini_crc(objects, &read));
            self.signal.validate()?;
            self.bootstrap_startup_stores(&read)?;
            // Multiplayer, terrain and roads were already admitted by boot.
            let sciences = self.admit_player_templates(rules, &read)?;
            let actions = self.admit_combat_catalogs(rules, &sciences, &read)?;
            self.admit_locomotors_and_upgrades(rules, &read)?;
            let ai = Self::load_ai_baseline(&sciences, &read)?;
            self.load_crates(objects)?;

            // Command parsing uses a private copy of SpecialPower and a disjoint
            // meta-map store. Only publish commands after objects and CRC succeed.
            let command_sciences = Arc::clone(&sciences);
            let command_actions = actions.clone();
            let commands = startup_lane(scope, move || {
                self.services
                    .run(|| parse_startup_commands(command_actions, &command_sciences, &read))
            });
            let command_map = startup_lane(scope, || {
                self.services
                    .run(|| parse_startup_command_map(&lang_path, &read))
            });

            self.progress(0.16, "Loading object templates");
            let timer = BootStageTimer::start("worker.object_admission");
            let mut objects = objects.admit_with_catalogs(sciences, Arc::new(actions))?;
            let total_loaded = objects.module_content().admitted_templates().count();
            info!(
                "Bootstrapped {total_loaded} receiving object templates from ordered archive sources"
            );
            timer.finish();

            self.progress(0.17, "Checking startup definitions");
            let timer = BootStageTimer::start("worker.ini_crc");
            let ini_crc = crc()?;
            super::ini_crc_boot::publish_ini_crc(ini_crc);
            info!("GameEngine init-table INI CRC: {ini_crc:08X}");
            timer.finish();

            let timer = BootStageTimer::start("worker.command_catalog_commit");
            objects.admit_action_catalog(commands()?);
            timer.finish();
            let timer = BootStageTimer::start("worker.command_map_parse");
            let command_map_sources = command_map()?;
            timer.finish();
            Ok(StartupCatalogs {
                objects,
                ai,
                command_map_sources,
                ini_crc,
            })
        })
    }

    fn load_crates(&self, objects: &ObjectSourceSnapshot) -> StartupResult<()> {
        // GameEngine.cpp:483 admits the CrateData rows from
        // these mixed files in the receiving match, after Default.
        let crate_timer = BootStageTimer::start("worker.crate_parse");
        let mut crates = game_engine::common::ini::ParsedCrateSystem::new();
        for (path, content) in objects.crate_sources() {
            crates
                .apply_mixed_source(content)
                .map_err(|error| format!("{path}: {error}"))?;
        }
        self.services
            .world
            .common()
            .ini
            .gameplay_defs
            .write()
            .crate_system = crates;
        crate_timer.finish();

        Ok(())
    }

    fn create_session(
        &self,
        definitions: StartupDefinitions,
        catalogs: StartupCatalogs,
        mut recorder_inputs: game_engine::common::recorder::RecorderOwnerInputs,
    ) -> StartupResult<(GameLogic, Vec<String>)> {
        let StartupDefinitions {
            simulation: mut simulation_rules,
            camera,
            creation_lists,
            armor,
            terrain,
            ..
        } = definitions;
        let world = &self.services.world;
        recorder_inputs.ini_crc = catalogs.ini_crc;
        let weapons = self
            .assets
            .lock()
            .map_err(|_| "Cannot admit initial weapon definitions: asset manager poisoned")?
            .weapon_definitions_snapshot();
        // Rank.ini was parsed on the startup worker's Common owner.
        // Admit its effective authored rows into the newly created
        // match; that match must not consult the worker's active TLS.
        let startup_ranks = world.common().ini.gameplay_defs.read().rank.clone();
        let mut game_logic = GameLogic::in_application(&world.common().application);
        game_logic
            .services
            .world_services
            .common()
            .ini
            .gameplay_defs
            .write()
            .rank = startup_ranks;
        game_logic.bind_application_assets(Arc::clone(&self.assets));
        simulation_rules.admit_locomotors_before_objects(&mut game_logic)?;
        let compatibility_view = catalogs
            .objects
            .module_content()
            .compatibility_template_view();
        game_logic.admit_startup_content(crate::assets::ReceivingStartupContent::from_admitted(
            catalogs.objects,
            weapons,
        ))?;
        // Remaining legacy prerequisite/build-variation readers observe only
        // an accepted detached view. Native plans move with their exact owner.
        *game_engine::common::thing::thing_factory::get_thing_factory()
            .map_err(|_| "Thing factory compatibility publication lock poisoned".to_owned())? =
            Some(compatibility_view);
        // CommandButton resolves object references through TheThingFactory.
        // Before admission that lookup would parse the retail objects again
        // and could bind buttons to a different set of template handles.
        self.progress(0.20, "Binding command buttons to object templates");
        let timer = BootStageTimer::start("worker.control_bar_bridge_refresh");
        if let Err(err) = gamelogic::control_bar::refresh_control_bar_bridge_for_world(
            world,
            Some(simulation_rules.upgrade_definitions()),
        ) {
            warn!(
                "Failed to refresh parsed ControlBar bridge; production catalog unavailable: {}",
                err
            );
        }

        timer.finish();
        game_logic.admit_terrain_definitions(terrain)?;
        game_logic.admit_armor_definitions(armor);
        recorder_inputs.seed = game_logic.timing.logic_base_seed;
        game_logic
            .timing
            .replay_pending
            .reset_recorder_owned(recorder_inputs);
        game_logic.seed_ocl_application_definitions(creation_lists);
        camera.admit(&mut game_logic)?;
        simulation_rules.admit(&mut game_logic)?;
        // Explicit engine-content admission before this session loads a map.
        game_logic.set_ai_definition_base(catalogs.ai);

        Ok((game_logic, catalogs.command_map_sources))
    }

    fn start_target(
        &self,
        mut game_logic: GameLogic,
        target: StartupTarget,
        player_name: Option<String>,
        command_map_sources: Vec<String>,
    ) -> StartupResult<StartupPreparedLoadResult> {
        let mut start_in_menu = matches!(target, StartupTarget::Menu(_));
        let replay_startup_requested = matches!(target, StartupTarget::Replay(_));
        let mut startup_messages = Vec::new();
        let mut map_to_load = match target {
            StartupTarget::Menu(shell) => shell,
            StartupTarget::Map(map) => {
                startup_messages.push(super::startup_worker_owner::initial_file_message());
                #[cfg(feature = "game_client")]
                game_logic.seed_fx_random(0);
                game_logic.set_logic_random_seed(0);

                Some(map)
            }
            StartupTarget::Replay(replay) => {
                self.progress(0.24, "Starting replay playback");
                startup_replay_map(&mut game_logic, &replay)
            }
        };
        self.signal.validate()?;
        startup_messages.extend(
            game_logic
                .timing
                .replay_pending
                .take_lifecycle_messages_owned(),
        );
        let mut startup_new_game =
            CnCGameEngine::startup_new_game_dispatch_from_messages(&startup_messages);

        if let Some(dispatch) = startup_new_game.as_mut()
            && let Some(requested) = dispatch.max_fps
        {
            dispatch.max_fps = Some(self.resolve_fps_limit(requested)?);
        }
        if replay_startup_requested && startup_new_game.is_none() {
            warn!(
                "Startup replay did not emit a queued NewGame message; falling back to menu startup"
            );
            start_in_menu = true;
            map_to_load = None;
        }

        let startup_mode = CnCGameEngine::resolve_startup_mode_from_dispatch(
            &mut start_in_menu,
            &mut map_to_load,
            startup_new_game,
            replay_startup_requested,
        );

        if replay_startup_requested && !start_in_menu && map_to_load.is_none() {
            warn!("Startup replay did not resolve a playable map; falling back to menu startup");
            start_in_menu = true;
        }

        self.signal.validate()?;
        let default_starting_cash = CnCGameEngine::start_prepared_game(
            &mut game_logic,
            startup_new_game,
            startup_mode,
            replay_startup_requested && !start_in_menu,
        )?;

        Ok(StartupPreparedLoadResult {
            default_starting_cash,
            game_logic,
            command_map_sources,
            request: StartupMapAdmissionRequest {
                map_to_load,
                player_name,
            },
            start_in_menu,
            // An initial file is distinct from a direct -map request.
            map_requested_from_cli: false,
            replay_requested: replay_startup_requested,
        })
    }

    // Dispatch.cpp applies the engine's resolved rate before prepareNewGame.
    fn resolve_fps_limit(&self, requested: i32) -> StartupResult<i32> {
        let (reply, resolved) = mpsc::sync_channel(0);
        self.sender
            .send(StartupLoadMessage::ApplyFpsLimit(
                super::fps_limiter::StartupFpsLimitRequest { requested, reply },
            ))
            .map_err(|_| "receiving engine dropped startup FPS request".to_owned())?;
        loop {
            match resolved.recv_timeout(Duration::from_millis(50)) {
                Ok(rate) => return Ok(rate),
                Err(mpsc::RecvTimeoutError::Timeout) => self.signal.validate()?,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("receiving engine did not resolve startup FPS request".to_owned());
                }
            }
        }
    }
    fn bootstrap_startup_stores(
        &self,
        read_ini: &impl Fn(&str) -> StartupResult<Option<String>>,
    ) -> StartupResult<()> {
        let bootstrap_timer = BootStageTimer::start("worker.bootstrap");
        game_engine::common::ini::initialize_ini_systems();

        self.progress(0.145, "Preloading weather settings");
        CnCGameEngine::preload_startup_weather_inis();
        self.progress(0.15, "Water and weather settings ready");

        {
            // C++ TheFunctionLexicon->init() validates the callback
            // tables at boot. No production reader keeps the lexicon,
            // so the validation runs on a startup-local instance.
            let mut lexicon = game_engine::common::system::function_lexicon::FunctionLexicon::new();
            if let Err(err) = game_engine::common::system::SubsystemInterface::init(&mut lexicon) {
                warn!(
                    "FunctionLexicon init failed during startup bootstrap: {err}. Continuing without function lexicon."
                );
            }
        }

        // These bootstrap calls are required for startup parity. Any panic in this
        // section is caught by the outer startup worker guard and treated as fatal.
        game_engine::common::ini::init_rank_info_store();
        bootstrap_timer.finish();

        // C++ parity: GameEngine.cpp:398 — load Science.ini (Default + override)
        // into the global ScienceStore via the general INI block parser.
        {
            let science_timer = BootStageTimer::start("worker.science_parse");
            for sci_path in sources::SCIENCE {
                if let Some(content) = read_ini(sci_path)? {
                    let mut ini = game_engine::common::ini::INI::new();
                    match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                        Ok(()) => info!("Loaded science definitions from {}", sci_path),
                        Err(err) => warn!("Failed parsing Science.ini '{}': {}", sci_path, err),
                    }
                }
            }
            science_timer.finish();
        }

        let rank_timer = BootStageTimer::start("worker.rank_parse");

        // C++ parity: GameEngine.cpp:427 — load Rank.ini into TheRankInfoStore.
        // No Default/ prefix variant exists for Rank.ini.
        {
            if let Some(content) = read_ini("Data/INI/Rank.ini")? {
                let mut ini = game_engine::common::ini::INI::new();
                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                    Ok(()) => {
                        // The INI loader filled this CommonServices' catalog.
                        let loader = game_engine::common::common_services::common_services();
                        let gameplay = loader.ini.gameplay_defs.read();
                        let store = &gameplay.rank;
                        if store.is_empty() {
                            warn!(
                                "Rank.ini loaded 0 rank definitions — continuing without rank data"
                            );
                        }
                    }
                    Err(err) => {
                        warn!("Failed parsing Rank.ini: {}", err);
                    }
                }
            } else {
                warn!("Rank.ini not found in archives — continuing without rank data");
            }
        }
        rank_timer.finish();

        // C++ parity: GameEngine.cpp:428 — load PlayerTemplate.ini (Default + override)
        {
            let player_template_legacy_timer =
                BootStageTimer::start("worker.player_template_legacy_parse");
            for pt_path in sources::PLAYER_TEMPLATES {
                if let Some(content) = read_ini(pt_path)? {
                    let mut ini = game_engine::common::ini::INI::new();
                    match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                        Ok(()) => info!("Loaded player template definitions from {}", pt_path),
                        Err(err) => {
                            warn!("Failed parsing PlayerTemplate.ini '{}': {}", pt_path, err)
                        }
                    }
                }
            }
            player_template_legacy_timer.finish();
        }
        Ok(())
    }
}

fn startup_replay_map(game_logic: &mut GameLogic, replay: &str) -> Option<String> {
    match game_logic.playback_replay_owned(replay.to_ascii_lowercase()) {
        Ok((true, _)) => {
            return Some(
                game_logic
                    .timing
                    .replay_pending
                    .recorder_owned()
                    .get_game_info()
                    .map
                    .clone(),
            );
        }
        Ok((false, _)) => warn!("Receiving Recorder rejected startup replay '{replay}'"),
        Err(error) => warn!("Receiving replay bootstrap failed for '{replay}': {error}"),
    }
    None
}

fn startup_ini_crc(
    objects: &ObjectSourceSnapshot,
    read: &impl Fn(&str) -> StartupResult<Option<String>>,
) -> StartupResult<u32> {
    let mut read_error = None;
    let crc = super::ini_crc_boot::calculate_game_engine_ini_crc_with_object_sources(
        |path| {
            if let Some((_, text)) = objects
                .crate_sources()
                .iter()
                .find(|(source, _)| source == path)
            {
                return Some(text.clone());
            }
            match read(path) {
                Ok(text) => text,
                Err(error) => {
                    read_error.get_or_insert(error);
                    None
                }
            }
        },
        objects.sources(),
    );

    read_error.map_or(Ok(crc), Err)
}

fn parse_startup_commands(
    mut actions: ReceivingActionDefinitions,
    sciences: &Arc<ScienceNameFacts>,
    read: &impl Fn(&str) -> StartupResult<Option<String>>,
) -> StartupResult<ReceivingActionDefinitions> {
    use game_engine::common::ini::{INI, INILoadType};
    for (name, paths, stage, science_names) in [
        (
            "CommandButton",
            sources::COMMAND_BUTTONS,
            "worker.command_button_lane_parse",
            Some(sciences),
        ),
        (
            "CommandSet",
            sources::COMMAND_SETS,
            "worker.command_set_lane_parse",
            None,
        ),
    ] {
        let timer = BootStageTimer::start(stage);
        let mut loaded = false;
        for path in paths {
            let Some(content) = read(path)? else { continue };
            actions
                .apply_source_with_load_type(&content, sciences, INILoadType::Overwrite)
                .map_err(|err| format!("Failed admitting receiving {name}.ini '{path}': {err}"))?;
            let mut ini = INI::new();
            if let Some(sciences) = science_names {
                ini.set_receiving_science_names(Arc::clone(sciences));
            }
            ini.with_inline_source(&content, |ini| ini.parse_current_file())
                .map_err(|err| format!("Failed parsing {name}.ini '{path}': {err}"))?;
            loaded = true;
            info!("Loaded {name} definitions from {path}");
        }
        timer.finish();
        if !loaded {
            return Err("Required CommandButton/CommandSet sources are missing".into());
        }
    }
    Ok(actions)
}

fn parse_startup_command_map(
    lang_path: &str,
    extract: &impl Fn(&str) -> StartupResult<Option<String>>,
) -> StartupResult<Vec<String>> {
    let map_timer = BootStageTimer::start("worker.command_map_lane_parse");
    // C++ loads "Data\{language}\CommandMap.ini" then
    // "Data\INI\CommandMap.ini" in this exact order.
    let mut command_map_sources = Vec::new();
    game_engine::common::ini::ini_command_map::init_meta_map();
    for cmd_path in sources::command_map_paths(lang_path) {
        if let Some(content) = extract(cmd_path)? {
            let mut ini = game_engine::common::ini::INI::new();
            match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                Ok(()) => info!("Loaded command map from {}", cmd_path),
                Err(err) => warn!("Failed parsing CommandMap.ini '{}': {}", cmd_path, err),
            }
            command_map_sources.push(content);
        }
    }
    map_timer.finish();
    Ok(command_map_sources)
}

impl StartupWorker {
    fn admit_player_templates(
        &self,
        simulation_rules: &mut StartupSimulationRules,
        read_ini: &impl Fn(&str) -> StartupResult<Option<String>>,
    ) -> StartupResult<Arc<ScienceNameFacts>> {
        let player_template_owned_timer = BootStageTimer::start("worker.player_template_owned");
        let science_names = self
            .assets
            .lock()
            .map_err(|_| "Cannot admit science definitions: asset manager poisoned")?
            .science_facts_snapshot()
            .ok_or(
                "Receiving Object admission requires initialized application Science definitions",
            )?;
        // C++ GameEngine.cpp:428 loads Default then retail PlayerTemplate.
        // The catalog and its name identities belong to this startup.
        let mut player_templates =
            game_engine::common::rts::player_template::PlayerTemplateStore::new_owned();
        let mut loaded_player_templates = false;
        for path in sources::PLAYER_TEMPLATES {
            if let Some(content) = read_ini(path)? {
                player_templates
                    .apply_source(&content, game_engine::common::ini::INILoadType::Overwrite)
                    .map_err(|error| {
                        format!("Cannot admit PlayerTemplate definitions from {path}: {error}")
                    })?;
                loaded_player_templates = true;
            }
        }
        if loaded_player_templates {
            simulation_rules.admit_player_template_definitions(player_templates);
        }
        player_template_owned_timer.finish();
        Ok(Arc::new(science_names))
    }

    fn admit_combat_catalogs(
        &self,
        simulation_rules: &mut StartupSimulationRules,
        science_names: &Arc<ScienceNameFacts>,
        read_ini: &impl Fn(&str) -> StartupResult<Option<String>>,
    ) -> StartupResult<ReceivingActionDefinitions> {
        let mut startup_actions = ReceivingActionDefinitions::default();

        // C++ parity: GameEngine.cpp:439 — load FXList.ini (Default + override)
        {
            let fxlist_timer = BootStageTimer::start("worker.fxlist_parse");
            for fxl_path in sources::FX_LISTS {
                if let Some(content) = read_ini(fxl_path)? {
                    #[cfg(feature = "game_client")]
                    simulation_rules
                        .admit_fx_ini_text(&content)
                        .map_err(|error| {
                            format!("Cannot admit FX definitions from {fxl_path}: {error}")
                        })?;
                    let mut ini = game_engine::common::ini::INI::new();
                    match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                        Ok(()) => info!("Loaded FX list definitions from {}", fxl_path),
                        Err(err) => warn!("Failed parsing FXList.ini '{}': {}", fxl_path, err),
                    }
                }
            }
            fxlist_timer.finish();
        }

        // C++ parity: GameEngine.cpp:440 — load Weapon.ini into TheWeaponStore.
        // No Default/ prefix variant exists for Weapon.ini.
        self.signal.validate()?;
        let weapon_timer = BootStageTimer::start("worker.weapon_parse");
        game_engine::common::ini::ini_weapon::initialize_weapon_store();
        {
            if let Some(content) = read_ini("Data/INI/Weapon.ini")? {
                let mut ini = game_engine::common::ini::INI::new();
                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                    Ok(()) => info!("Loaded weapon definitions from Data/INI/Weapon.ini"),
                    Err(err) => return Err(format!("Failed parsing Weapon.ini: {err}")),
                }
            } else {
                return Err("Required Weapon.ini source is missing".into());
            }
        }
        weapon_timer.finish();

        // C++ GameEngine.cpp:443 loads Default then retail SpecialPower.
        // Build this application's catalog before admitting Objects.
        {
            let special_power_timer = BootStageTimer::start("worker.special_power_actions");
            let mut loaded_any_special_power = false;
            for sp_path in sources::SPECIAL_POWERS {
                if let Some(content) = read_ini(sp_path)? {
                    match startup_actions.apply_source_with_load_type(
                        &content,
                        science_names,
                        game_engine::common::ini::INILoadType::Overwrite,
                    ) {
                        Ok(()) => {
                            loaded_any_special_power = true;
                        }
                        Err(err) => {
                            return Err(format!(
                                "Failed parsing special power definitions from '{sp_path}': {err}"
                            ));
                        }
                    }
                }
            }
            if !loaded_any_special_power {
                return Err("Required SpecialPower.ini definitions are missing".into());
            }
            special_power_timer.finish();
        }

        let damage_fx_timer = BootStageTimer::start("worker.damage_fx_parse");
        game_engine::common::ini::ini_damage_fx::init_global_damage_fx_store();
        game_engine::common::damage_fx::initialize_damage_fx_store();

        // C++ parity: GameEngine.cpp:444 — load DamageFX.ini into TheDamageFXStore.
        // No Default/ prefix variant exists for DamageFX.ini.
        {
            if let Some(content) = read_ini("Data/INI/DamageFX.ini")? {
                let count = simulation_rules.admit_damage_fx_ini_text(&content)?;
                if count == 0 {
                    warn!("DamageFX.ini loaded 0 session definitions");
                }
                let mut ini = game_engine::common::ini::INI::new();
                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                    Ok(()) => {
                        if let Some(store) =
                            game_engine::common::ini::ini_damage_fx::get_damage_fx_store()
                            && store.get_damage_fx_names().is_empty()
                        {
                            warn!(
                                "DamageFX.ini loaded 0 definitions — continuing without damage FX data"
                            );
                        }
                    }
                    Err(err) => {
                        warn!("Failed parsing DamageFX.ini: {}", err);
                    }
                }
            } else {
                warn!("DamageFX.ini not found in archives — continuing without damage FX data");
            }
        }
        damage_fx_timer.finish();
        Ok(startup_actions)
    }

    fn admit_locomotors_and_upgrades(
        &self,
        simulation_rules: &mut StartupSimulationRules,
        read_ini: &impl Fn(&str) -> StartupResult<Option<String>>,
    ) -> StartupResult<()> {
        game_engine::common::system::build_assistant::init_build_assistant();

        // Armor.ini was parsed into the driving application's immutable
        // receiving catalog before worker admission. Never seed a global store.

        // C++ parity: GameEngine.cpp:442 — TheLocomotorStore loads
        // Default/Locomotor.ini then Locomotor.ini from archives.
        {
            let locomotor_timer = BootStageTimer::start("worker.locomotor_parse");
            let mut loaded_any_locomotor = false;
            let mut locomotors =
                game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
            for loco_path in sources::LOCOMOTORS {
                if let Some(content) = read_ini(loco_path)? {
                    match locomotors.apply_source(&content) {
                        Ok(count) => {
                            loaded_any_locomotor |= count > 0;
                        }
                        Err(load_err) => {
                            warn!(
                                "Failed parsing locomotor templates from '{}': {}",
                                loco_path, load_err
                            );
                        }
                    }
                }
            }
            if !loaded_any_locomotor {
                warn!(
                    "Locomotor bootstrap loaded 0 templates from archives — relying on hardcoded defaults"
                );
                locomotors = crate::game_logic::locomotor_bootstrap::default_host_locomotor_store();
            } else {
                crate::game_logic::locomotor_bootstrap::seed_missing_host_locomotors(
                    &mut locomotors,
                );
            }
            simulation_rules.admit_locomotor_definitions(locomotors);
            locomotor_timer.finish();
        }

        // C++ GameEngine.cpp:468 reserves the three veterancy bits,
        // then parses Default/Upgrade.ini followed by Upgrade.ini.
        // Admit exactly the catalog loaded by this application. If
        // no archive supplied definitions, use its extracted sources
        // in the same order without reparsing an already loaded set.
        let upgrade_timer = BootStageTimer::start("worker.upgrade_admission");
        let upgrades = self
            .assets
            .lock()
            .map_err(|_| "Cannot admit upgrade definitions: asset manager poisoned")?
            .upgrade_definitions_snapshot();
        if let Some(upgrades) = upgrades {
            simulation_rules.admit_upgrade_definitions(upgrades);
        }
        let upgrade_ini_loaded = simulation_rules.upgrade_definitions().count() > 3;
        if !upgrade_ini_loaded {
            for upgrade_path in sources::UPGRADES {
                if let Some(content) = read_ini(upgrade_path)? {
                    match simulation_rules.admit_upgrade_ini_text(&content) {
                        Ok(()) => info!("Loaded upgrade definitions from {}", upgrade_path),
                        Err(err) => warn!("Failed parsing Upgrade.ini '{}': {}", upgrade_path, err),
                    }
                }
            }
        }
        upgrade_timer.finish();
        Ok(())
    }

    fn load_ai_baseline(
        science_names: &Arc<ScienceNameFacts>,
        read_ini: &impl Fn(&str) -> StartupResult<Option<String>>,
    ) -> std::result::Result<game_engine::common::ini::AIData, String> {
        // C++ parity: GameEngine.cpp:480 — AIData.ini after Upgrade, before Crate.
        let aidata_timer = BootStageTimer::start("worker.aidata_parse");
        let startup_ai_baseline = {
            let mut draft = game_engine::common::ini::ini_ai_data::AIDataStore::default();

            // Fall back to file loading only if none of the captured sources parsed.
            for from_disk in [false, true] {
                let mut loaded_any = false;
                for path in CnCGameEngine::startup_ai_data_ini_paths() {
                    let content = if from_disk {
                        None
                    } else {
                        let Some(content) = read_ini(path)? else {
                            continue;
                        };
                        Some(content)
                    };
                    let mut ini = game_engine::common::ini::INI::new();
                    ini.set_owned_ai_data_store_target(draft);
                    ini.set_receiving_science_names(Arc::clone(science_names));
                    let result = match content {
                        Some(content) => {
                            ini.with_inline_source(&content, |ini| ini.parse_current_file())
                        }
                        None => ini.load(path, game_engine::common::ini::INILoadType::Overwrite),
                    };
                    draft = ini
                        .take_owned_ai_data_store_target()
                        .ok_or_else(|| format!("AIData parser lost its draft loading {path}"))?;
                    match result {
                        Ok(()) => {
                            info!("Loaded AIData from {path}");
                            loaded_any = true;
                        }
                        Err(err) => warn!("Failed parsing AIData.ini '{path}': {err}"),
                    }
                }
                if loaded_any {
                    break;
                }
            }
            let baseline = draft.get_active().cloned().unwrap_or_default();
            info!(
                "AIData EnableRepulsors={} (C++ TAiData::m_enableRepulsors)",
                baseline.enable_repulsors
            );
            baseline
        };
        aidata_timer.finish();
        Ok(startup_ai_baseline)
    }
}

impl CnCGameEngine {
    fn start_prepared_game(
        game_logic: &mut GameLogic,
        startup_new_game: Option<StartupNewGameDispatch>,
        startup_mode: GameMode,
        use_replay_cash: bool,
    ) -> std::result::Result<u32, String> {
        let default_starting_cash = game_engine::common::global_data::read()
            .balance
            .default_starting_cash as u32;
        // playbackFile already admitted the seed. Only the recorded cash
        // is needed here, without restarting either random stream.
        let game_info_starting_cash = use_replay_cash.then(|| {
            game_logic
                .timing
                .replay_pending
                .recorder_owned()
                .get_game_info()
                .starting_cash
        });
        let (difficulty, rank, max_fps) = startup_new_game
            .map(|dispatch| {
                (
                    dispatch.difficulty_code,
                    dispatch.rank_points,
                    dispatch.max_fps.unwrap_or(30),
                )
            })
            .unwrap_or((1, 0, 30));
        if startup_mode == GameMode::Replay {
            // GameLogic.cpp selects this actual Recorder's GameInfo
            // before constructing sides; the reader stays in this candidate.
            let recorder = game_logic.timing.replay_pending.recorder_owned();
            let recorded = recorder.get_game_info();
            let original_mode = recorder.get_game_mode();
            match crate::skirmish_config::replay_admission::config_from_recorded_info(
                recorded,
                game_logic
                    .definitions
                    .player_setup
                    .player_template_definitions
                    .as_ref(),
                game_logic
                    .definitions
                    .player_setup
                    .multiplayer_definitions
                    .as_deref(),
            )? {
                Some(config) => {
                    crate::skirmish_config::apply_skirmish_config_for_mode(
                        game_logic,
                        &config,
                        GameMode::Replay,
                    )?;
                }
                None if original_mode == 0 => {
                    game_logic.start_new_game_with_recorder_payload(
                        GameMode::Replay,
                        difficulty,
                        rank,
                        max_fps,
                    )?;
                    // Closed lobby rows preserve the campaign's authored sides.
                    game_logic.clear_all_players();
                }
                None => {
                    return Err(format!(
                        "Replay original mode {original_mode} has no occupied GameInfo slots"
                    ));
                }
            }
        } else {
            game_logic.start_new_game_with_recorder_payload(
                startup_mode,
                difficulty,
                rank,
                max_fps,
            )?;
        }
        Self::admit_startup_simulation_inputs(game_logic, startup_new_game);
        game_logic.admit_new_game_starting_cash(game_info_starting_cash, default_starting_cash);
        Ok(default_starting_cash)
    }
}

#[cfg(test)]
mod startup_worker_tests {
    use super::*;

    #[test]
    fn missing_buttons_stop_before_command_sets() {
        use game_engine::common::rts::science::ScienceStore;
        let sciences = Arc::new(ScienceNameFacts::from_store(&ScienceStore::new()));
        let paths = std::cell::RefCell::new(Vec::new());
        let result =
            parse_startup_commands(ReceivingActionDefinitions::default(), &sciences, &|path| {
                paths.borrow_mut().push(path.to_owned());
                Ok(None)
            });
        assert_eq!(paths.into_inner(), sources::COMMAND_BUTTONS);
        assert_eq!(
            result.err().as_deref(),
            Some("Required CommandButton/CommandSet sources are missing")
        );
    }

    #[test]
    fn startup_command_lane_reports_captured_read_error_at_commit() {
        use game_engine::common::rts::science::ScienceStore;
        let sciences = Arc::new(ScienceNameFacts::from_store(&ScienceStore::new()));
        let inputs = sources::StartupIniInputs::capture("Data/English/CommandMap.ini", |path| {
            if path == sources::COMMAND_BUTTONS[1] {
                Err(format!("unreadable: {path}"))
            } else {
                Ok(None)
            }
        });
        let result = catch_startup_failure(|| {
            std::thread::scope(|scope| {
                let commands = startup_lane(scope, || {
                    parse_startup_commands(
                        ReceivingActionDefinitions::default(),
                        &sciences,
                        &|path| {
                            inputs
                                .lookup(path)
                                .ok_or_else(|| format!("uncaptured: {path}"))?
                        },
                    )
                });
                commands()
            })
        });
        assert_eq!(
            result.err(),
            Some("unreadable: Data/INI/CommandButton.ini".to_owned())
        );
    }
}
