impl CnCGameEngine {
    pub(super) fn emit_startup_load_progress(
        sender: &mpsc::Sender<StartupLoadMessage>,
        progress: f32,
        phase: &str,
    ) {
        let _ = sender.send(StartupLoadMessage::Progress {
            progress: progress.clamp(0.0, 0.995),
            phase: phase.to_string(),
        });
    }

    pub(super) fn spawn_startup_map_load(
        application_assets: Arc<std::sync::Mutex<crate::assets::manager::AssetManager>>,
        mut simulation_rules: super::startup_definition_source::StartupSimulationRules,
        receiving_object_sources: Arc<super::object_ini_boot::ObjectSourceSnapshot>,
        start_in_menu: bool,
        map_to_load: Option<String>,
        map_requested_from_cli: bool,
        map_requested_from_initial_file: bool,
        replay_to_load: Option<String>,
        replay_requested_from_cli: bool,
        player_name: Option<String>,
        camera_rule_base: game_engine::common::ini::ini_game_data::CameraContentRules,
        camera_clip_base: game_engine::common::ini::ini_game_data::CameraClipRules,
        camera_shake_base: game_engine::common::ini::ini_game_data::CameraShakeRules,
        camera_movement_base: game_engine::common::ini::ini_game_data::CameraMovementRules,
        camera_input_base: game_engine::common::ini::ini_game_data::CameraInputRules,
        ocl_application_base: Arc<generals_sim::object_creation_list::ObjectCreationListDefinitions>,
        terrain_definition_seed: Arc<game_engine::common::ini::ini_terrain::TerrainTypes>,
        armor_definition_seed: Arc<generals_sim::armor::ArmorDefinitions>,
        mut recorder_inputs: game_engine::common::recorder::RecorderOwnerInputs,
    ) -> StartupLoadState {
        let (sender, receiver) = mpsc::channel();
        let (worker_owner, worker_signal) = super::startup_worker_owner::worker_pair();
        // Re-bind Common / World / Main services on the worker. TLS does not
        // cross threads; INI registration and asset lookups panic without them.
        let worker_common = game_engine::common::common_services::try_common_services();
        let worker_world = gamelogic::system::engine_stores::try_active_services()
            .unwrap_or_else(gamelogic::system::engine_stores::new_world_services);
        let worker_main = crate::main_services::try_main_services();
        // The driving application already admitted these immutable paths before
        // Options IO. Carry that same Recorder input into the worker; later
        // match resets retain the directory and update only map/seed.
        let prepare_world = Arc::clone(&worker_world);
        let prepare = move || {
            Self::emit_startup_load_progress(&sender, 0.03, "Preparing startup archive access");
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || -> std::result::Result<StartupPreparedLoadResult, String> {
                    let worker_stop_if_abandoned = || worker_signal.validate();
                    worker_stop_if_abandoned()?;
                    let mut start_in_menu = start_in_menu;
                    let mut map_to_load = map_to_load;
                    let replay_startup_requested = replay_to_load.is_some();
                    Self::emit_startup_load_progress(&sender, 0.14, "Startup archives ready");

                    let extract_uncaptured_ini_text = |virtual_path: &str| -> std::result::Result<Option<String>, String> {
                        if let Some(text) = Self::read_startup_ini_from_disk(virtual_path) {
                            return Ok(Some(text));
                        }
                        super::startup_definition_source::read_optional_text(
                            &application_assets,
                            virtual_path,
                        )
                    };

                    // Capture every startup catalog and CRC input once. The serial
                    // chain used to extract each text lazily and then re-extract it
                    // for the init-table CRC; the immutable bundle serves both.
                    let input_capture_timer = super::boot::BootStageTimer::start("worker.input_capture");
                    let startup_input_paths = super::startup_ini_inputs::startup_ini_input_paths({
                        let language = game_engine::common::ini::ini_webpage_url::get_registry_language();
                        format!("Data/{}/CommandMap.ini", language.as_str())
                    });
                    let startup_inputs = Arc::new(
                        super::startup_ini_inputs::StartupIniInputs::capture(
                            &startup_input_paths,
                            &extract_uncaptured_ini_text,
                        ),
                    );
                    input_capture_timer.finish();

                    // The init-table CRC consumes only immutable texts: overlap it
                    // with the catalog chain and join at the original publish point.
                    // The lane keeps the crate-source preference and the exact
                    // loose-file-first then archive fallback for uncaptured paths.
                    #[cfg(not(target_arch = "wasm32"))]
                    let ini_crc_lane = {
                        let crc_inputs = Arc::clone(&startup_inputs);
                        let crc_object_sources = Arc::clone(&receiving_object_sources);
                        let crc_assets = Arc::clone(&application_assets);
                        std::thread::spawn(move || {
                            let mut read_error = None;
                            let crc = super::ini_crc_boot::calculate_game_engine_ini_crc_with_object_sources(
                                |path| {
                                    if let Some((_, text)) = crc_object_sources
                                        .crate_sources()
                                        .iter()
                                        .find(|(source, _)| source == path)
                                    {
                                        return Some(text.clone());
                                    }
                                    let extracted = if let Some(entry) = crc_inputs.lookup(path) {
                                        entry
                                    } else if let Some(text) = Self::read_startup_ini_from_disk(path) {
                                        Ok(Some(text))
                                    } else {
                                        super::startup_definition_source::read_optional_text(
                                            &crc_assets,
                                            path,
                                        )
                                    };
                                    match extracted {
                                        Ok(text) => text,
                                        Err(error) => {
                                            read_error.get_or_insert(error);
                                            None
                                        }
                                    }
                                },
                                crc_object_sources.sources(),
                            );
                            (crc, read_error)
                        })
                    };

                    let extract_ini_text_from_archives = |virtual_path: &str| -> std::result::Result<Option<String>, String> {
                        if let Some(entry) = startup_inputs.lookup(virtual_path) {
                            return entry;
                        }
                        extract_uncaptured_ini_text(virtual_path)
                    };

                    // C++ parity: force eager initialization of the lazy stores/managers that
                    // the original boot path expects to exist before game-session setup.
                    worker_stop_if_abandoned()?;
                    let bootstrap_timer = super::boot::BootStageTimer::start("worker.bootstrap");
                    game_engine::common::ini::initialize_ini_systems();

                    Self::emit_startup_load_progress(
                        &sender,
                        0.145,
                        "Preloading weather settings",
                    );
                    Self::preload_startup_weather_inis();
                    Self::emit_startup_load_progress(
                        &sender,
                        0.15,
                        "Water and weather settings ready",
                    );

                    {
                        // C++ TheFunctionLexicon->init() validates the callback
                        // tables at boot. No production reader keeps the lexicon,
                        // so the validation runs on a startup-local instance.
                        let mut lexicon =
                            game_engine::common::system::function_lexicon::FunctionLexicon::new();
                        if let Err(err) = game_engine::common::system::SubsystemInterface::init(&mut lexicon) {
                            warn!("FunctionLexicon init failed during startup bootstrap: {err}. Continuing without function lexicon.");
                        }
                    }

                    // These bootstrap calls are required for startup parity. Any panic in this
                    // section is caught by the outer startup worker guard and treated as fatal.
                    game_engine::common::ini::init_rank_info_store();
                    bootstrap_timer.finish();

                    // C++ parity: GameEngine.cpp:398 — load Science.ini (Default + override)
                    // into the global ScienceStore via the general INI block parser.
                    {
                        let science_timer = super::boot::BootStageTimer::start("worker.science_parse");
                        for sci_path in ["Data/INI/Default/Science.ini", "Data/INI/Science.ini"] {
                            if let Some(content) = extract_ini_text_from_archives(sci_path)? {
                                let mut ini = game_engine::common::ini::INI::new();
                                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                    Ok(()) => info!("Loaded science definitions from {}", sci_path),
                                    Err(err) => warn!("Failed parsing Science.ini '{}': {}", sci_path, err),
                                }
                            }
                        }
                        science_timer.finish();
                    }

                    let rank_timer = super::boot::BootStageTimer::start("worker.rank_parse");

                    // C++ parity: GameEngine.cpp:427 — load Rank.ini into TheRankInfoStore.
                    // No Default/ prefix variant exists for Rank.ini.
                    {
                        if let Some(content) = extract_ini_text_from_archives("Data/INI/Rank.ini")? {
                            let mut ini = game_engine::common::ini::INI::new();
                            match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                Ok(()) => {
                                    // The INI loader filled this CommonServices' catalog.
                                    let loader = game_engine::common::common_services::common_services();
                                    let gameplay = loader.ini.gameplay_defs.read();
                                    let store = &gameplay.rank;
                                    if store.is_empty() {
                                        warn!("Rank.ini loaded 0 rank definitions — continuing without rank data");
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
                        let player_template_legacy_timer = super::boot::BootStageTimer::start("worker.player_template_legacy_parse");
                        for pt_path in ["Data/INI/Default/PlayerTemplate.ini", "Data/INI/PlayerTemplate.ini"] {
                            if let Some(content) = extract_ini_text_from_archives(pt_path)? {
                                let mut ini = game_engine::common::ini::INI::new();
                                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                    Ok(()) => info!("Loaded player template definitions from {}", pt_path),
                                    Err(err) => warn!("Failed parsing PlayerTemplate.ini '{}': {}", pt_path, err),
                                }
                            }
                        }
                        player_template_legacy_timer.finish();
                    }

                    // Multiplayer definitions were admitted once by boot before
                    // spawning this worker. Re-parsing appends StartingMoney choices.

                    // GameEngine.cpp400 Terrain.ini application definitions were parsed
                    // once at driving application admission, before this worker.
                    // Keep this phase's owned input, without ambient publication.
                    let terrain_definitions = Arc::clone(&terrain_definition_seed);

                    // Boot admitted Roads.ini into the receiving session before
                    // this worker started; it must not republish another catalog.

                    let player_template_owned_timer = super::boot::BootStageTimer::start("worker.player_template_owned");
                    let science_names = {
                        let facts = application_assets
                            .lock()
                            .map_err(|_| "Cannot admit science definitions: asset manager poisoned")?
                            .science_facts_snapshot()
                            .ok_or("Receiving Object admission requires initialized application Science definitions")?;
                        std::sync::Arc::new(facts)
                    };
                    // C++ GameEngine.cpp:428 loads Default then retail PlayerTemplate.
                    // The catalog and its name identities belong to this startup.
                    let mut player_templates = game_engine::common::rts::player_template::PlayerTemplateStore::new_owned();
                    let mut loaded_player_templates = false;
                    for path in ["Data/INI/Default/PlayerTemplate.ini", "Data/INI/PlayerTemplate.ini"] {
                        if let Some(content) = extract_ini_text_from_archives(path)? {
                            player_templates.apply_source(&content, game_engine::common::ini::INILoadType::Overwrite)
                                .map_err(|error| format!("Cannot admit PlayerTemplate definitions from {path}: {error}"))?;
                            loaded_player_templates = true;
                        }
                    }
                    if loaded_player_templates {
                        simulation_rules.admit_player_template_definitions(player_templates);
                    }
                    player_template_owned_timer.finish();
                    let mut startup_actions =
                        game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions::default();

                    // C++ parity: GameEngine.cpp:439 — load FXList.ini (Default + override)
                    {
                        let fxlist_timer = super::boot::BootStageTimer::start("worker.fxlist_parse");
                        for fxl_path in ["Data/INI/Default/FXList.ini", "Data/INI/FXList.ini"] {
                            if let Some(content) = extract_ini_text_from_archives(fxl_path)? {
                                #[cfg(feature = "game_client")]
                                simulation_rules.admit_fx_ini_text(&content)
                                    .map_err(|error| format!("Cannot admit FX definitions from {fxl_path}: {error}"))?;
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
                    worker_stop_if_abandoned()?;
                    let weapon_timer = super::boot::BootStageTimer::start("worker.weapon_parse");
                    game_engine::common::ini::ini_weapon::initialize_weapon_store();
                    {
                        if let Some(content) = extract_ini_text_from_archives("Data/INI/Weapon.ini")? {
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
                        let special_power_timer = super::boot::BootStageTimer::start("worker.special_power_actions");
                        let mut loaded_any_special_power = false;
                        for sp_path in [
                            "Data/INI/Default/SpecialPower.ini",
                            "Data/INI/SpecialPower.ini",
                        ] {
                            if let Some(content) = extract_ini_text_from_archives(sp_path)? {
                                match startup_actions.apply_source_with_load_type(
                                    &content,
                                    &science_names,
                                    game_engine::common::ini::INILoadType::Overwrite,
                                ) {
                                    Ok(()) => {
                                        loaded_any_special_power = true;
                                    }
                                    Err(err) => {
                                        return Err(format!("Failed parsing special power definitions from '{sp_path}': {err}"));
                                    }
                                }
                            }
                        }
                        if !loaded_any_special_power {
                            return Err("Required SpecialPower.ini definitions are missing".into());
                        }
                        special_power_timer.finish();
                    }

                    let damage_fx_timer = super::boot::BootStageTimer::start("worker.damage_fx_parse");
                    game_engine::common::ini::ini_damage_fx::init_global_damage_fx_store();
                    game_engine::common::damage_fx::initialize_damage_fx_store();

                    // C++ parity: GameEngine.cpp:444 — load DamageFX.ini into TheDamageFXStore.
                    // No Default/ prefix variant exists for DamageFX.ini.
                    {
                        if let Some(content) = extract_ini_text_from_archives("Data/INI/DamageFX.ini")? {
                            let count = simulation_rules.admit_damage_fx_ini_text(&content)?;
                            if count == 0 {
                                warn!("DamageFX.ini loaded 0 session definitions");
                            }
                            let mut ini = game_engine::common::ini::INI::new();
                            match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                Ok(()) => {
                                    if let Some(store) = game_engine::common::ini::ini_damage_fx::get_damage_fx_store() {
                                        if store.get_damage_fx_names().is_empty() {
                                            warn!("DamageFX.ini loaded 0 definitions — continuing without damage FX data");
                                        }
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

                    game_engine::common::system::build_assistant::init_build_assistant();

                    // Armor.ini was parsed into the driving application's immutable
                    // receiving catalog before worker admission. Never seed a global store.

                    // C++ parity: GameEngine.cpp:442 — TheLocomotorStore loads
                    // Default/Locomotor.ini then Locomotor.ini from archives.
                    {
                        let locomotor_timer = super::boot::BootStageTimer::start("worker.locomotor_parse");
                        let mut loaded_any_locomotor = false;
                        let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
                        for loco_path in [
                            "Data/INI/Default/Locomotor.ini",
                            "Data/INI/Locomotor.ini",
                        ] {
                            if let Some(content) = extract_ini_text_from_archives(loco_path)? {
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
                            warn!("Locomotor bootstrap loaded 0 templates from archives — relying on hardcoded defaults");
                            locomotors = crate::game_logic::locomotor_bootstrap::default_host_locomotor_store();
                        } else {
                            crate::game_logic::locomotor_bootstrap::seed_missing_host_locomotors(&mut locomotors);
                        }
                        simulation_rules.admit_locomotor_definitions(locomotors);
                        locomotor_timer.finish();
                    }

                    // C++ GameEngine.cpp:468 reserves the three veterancy bits,
                    // then parses Default/Upgrade.ini followed by Upgrade.ini.
                    // Admit exactly the catalog loaded by this application. If
                    // no archive supplied definitions, use its extracted sources
                    // in the same order without reparsing an already loaded set.
                    let upgrade_timer = super::boot::BootStageTimer::start("worker.upgrade_admission");
                    let upgrades = application_assets
                        .lock()
                        .map_err(|_| "Cannot admit upgrade definitions: asset manager poisoned")?
                        .upgrade_definitions_snapshot();
                    if let Some(upgrades) = upgrades {
                        simulation_rules.admit_upgrade_definitions(upgrades);
                    }
                    let upgrade_ini_loaded = simulation_rules.upgrade_definitions().count() > 3;
                    if !upgrade_ini_loaded {
                        for upgrade_path in ["Data/INI/Default/Upgrade.ini", "Data/INI/Upgrade.ini"] {
                            if let Some(content) = extract_ini_text_from_archives(upgrade_path)? {
                                match simulation_rules.admit_upgrade_ini_text(&content) {
                                    Ok(()) => info!("Loaded upgrade definitions from {}", upgrade_path),
                                    Err(err) => warn!("Failed parsing Upgrade.ini '{}': {}", upgrade_path, err),
                                }
                            }
                        }
                    }
                    upgrade_timer.finish();

                    // C++ parity: GameEngine.cpp:480 — AIData.ini after Upgrade, before Crate.
                    let aidata_timer = super::boot::BootStageTimer::start("worker.aidata_parse");
                    let startup_ai_baseline = {
                        let mut draft = game_engine::common::ini::ini_ai_data::AIDataStore::default();
                        let mut loaded_any = false;
                        for ai_path in Self::startup_ai_data_ini_paths() {
                            if let Some(content) = extract_ini_text_from_archives(ai_path)? {
                                let mut ini = game_engine::common::ini::INI::new();
                                ini.set_owned_ai_data_store_target(draft);
                                ini.set_receiving_science_names(std::sync::Arc::clone(&science_names));
                                let result = ini.with_inline_source(&content, |ini| ini.parse_current_file());
                                draft = ini.take_owned_ai_data_store_target()
                                    .expect("startup owns its AIData draft");
                                match result {
                                    Ok(()) => {
                                        info!("Loaded AIData from {}", ai_path);
                                        loaded_any = true;
                                    }
                                    Err(err) => warn!(
                                        "Failed parsing AIData.ini '{}': {}",
                                        ai_path, err
                                    ),
                                }
                            }
                        }
                        if !loaded_any {
                            for ai_path in Self::startup_ai_data_ini_paths() {
                                let mut ini = game_engine::common::ini::INI::new();
                                ini.set_owned_ai_data_store_target(draft);
                                ini.set_receiving_science_names(std::sync::Arc::clone(&science_names));
                                let result = ini.load(ai_path, game_engine::common::ini::INILoadType::Overwrite);
                                draft = ini.take_owned_ai_data_store_target()
                                    .expect("startup owns its AIData draft");
                                match result {
                                    Ok(()) => info!("Preloaded AIData INI: {}", ai_path),
                                    Err(err) => warn!("Failed to preload AIData INI '{}': {}", ai_path, err),
                                }
                            }
                        }
                        let baseline = draft.get_active().cloned().unwrap_or_default();
                        info!("AIData EnableRepulsors={} (C++ TAiData::m_enableRepulsors)", baseline.enable_repulsors);
                        baseline
                    };
                    aidata_timer.finish();

                    // GameEngine.cpp:483 admits the CrateData rows from
                    // these mixed files in the receiving match, after Default.
                    let crate_timer = super::boot::BootStageTimer::start("worker.crate_parse");
                    let mut crates = game_engine::common::ini::ParsedCrateSystem::new();
                    for (path, content) in receiving_object_sources.crate_sources() {
                        crates.apply_mixed_source(content).map_err(|error| format!("{path}: {error}"))?;
                    }
                    prepare_world.common().ini.gameplay_defs.write().crate_system = crates;
                    crate_timer.finish();

                    // Parse each actual Object declaration once, preserving the existing
                    // Default/Object + current-directory + nested archive source order.
                    // System.ini is already in this list; no synthetic tracer replay.
                    // SpecialPower is admitted before Objects (GameEngine.cpp443),
                    // while command buttons/sets are admitted later below.
                    // The command catalog lane clones the post-SpecialPower action
                    // definitions and applies the same Default/retail CommandButton
                    // then CommandSet order the serial chain admits after Object
                    // admission. Neither the typed nor the legacy command parses
                    // allocate shared name keys nor touch Object-admission stores,
                    // so the lane safely overlaps Object admission; its catalog is
                    // only committed at the original sequence point below. The
                    // CommandMap lane writes only the disjoint meta-map store.
                    // Both lanes rebind the exact worker service owners: TLS does
                    // not cross threads, and generic INI parsing reads ambient
                    // registries. wasm32 keeps the original serial path below.
                    #[cfg(not(target_arch = "wasm32"))]
                    let command_catalog_lane = {
                        let lane_inputs = Arc::clone(&startup_inputs);
                        let lane_assets = Arc::clone(&application_assets);
                        let lane_sciences = std::sync::Arc::clone(&science_names);
                        let lane_common = game_engine::common::common_services::try_common_services();
                        let lane_world = Arc::clone(&prepare_world);
                        let lane_main = crate::main_services::try_main_services();
                        let mut lane_actions = startup_actions.clone();
                        std::thread::spawn(move || {
                            let lane_work = move || -> std::result::Result<(
                                game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions,
                                bool,
                                bool,
                            ), String> {
                                let extract = |virtual_path: &str| -> std::result::Result<Option<String>, String> {
                                    if let Some(entry) = lane_inputs.lookup(virtual_path) {
                                        return entry;
                                    }
                                    if let Some(text) = Self::read_startup_ini_from_disk(virtual_path) {
                                        return Ok(Some(text));
                                    }
                                    super::startup_definition_source::read_optional_text(
                                        &lane_assets,
                                        virtual_path,
                                    )
                                };
                                let button_timer = super::boot::BootStageTimer::start("worker.command_button_lane_parse");
                                let mut command_buttons_parsed = false;
                                for button_path in [
                                    "Data/INI/Default/CommandButton.ini",
                                    "Data/INI/CommandButton.ini",
                                ] {
                                    if let Some(content) = extract(button_path)? {
                                        if let Err(err) = lane_actions.apply_source_with_load_type(
                                            &content,
                                            &lane_sciences,
                                            game_engine::common::ini::INILoadType::Overwrite,
                                        ) {
                                            return Err(format!("Failed admitting receiving CommandButton.ini '{button_path}': {err}"));
                                        }
                                        let mut ini = game_engine::common::ini::INI::new();
                                        ini.set_receiving_science_names(std::sync::Arc::clone(&lane_sciences));
                                        match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                            Ok(()) => {
                                                command_buttons_parsed = true;
                                                info!("Loaded command button definitions from {}", button_path);
                                            }
                                            Err(err) => {
                                                return Err(format!("Failed parsing CommandButton.ini '{button_path}': {err}"));
                                            }
                                        }
                                    }
                                }
                                button_timer.finish();
                                let set_timer = super::boot::BootStageTimer::start("worker.command_set_lane_parse");
                                let mut command_sets_parsed = false;
                                if command_buttons_parsed {
                                    for set_path in ["Data/INI/Default/CommandSet.ini", "Data/INI/CommandSet.ini"] {
                                        if let Some(content) = extract(set_path)? {
                                            if let Err(err) = lane_actions.apply_source_with_load_type(
                                                &content,
                                                &lane_sciences,
                                                game_engine::common::ini::INILoadType::Overwrite,
                                            ) {
                                                return Err(format!("Failed admitting receiving CommandSet.ini '{set_path}': {err}"));
                                            }
                                            let mut ini = game_engine::common::ini::INI::new();
                                            match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                                Ok(()) => {
                                                    command_sets_parsed = true;
                                                    info!("Loaded command set definitions from {}", set_path);
                                                }
                                                Err(err) => {
                                                    return Err(format!("Failed parsing CommandSet.ini '{set_path}': {err}"));
                                                }
                                            }
                                        }
                                    }
                                }
                                set_timer.finish();
                                Ok((lane_actions, command_buttons_parsed, command_sets_parsed))
                            };
                            let _common_scope = lane_common.map(
                                game_engine::common::common_services::CommonServicesScope::from_services,
                            );
                            gamelogic::system::engine_stores::with_world_services(&lane_world, || {
                                if let Some(services) = lane_main.as_ref() {
                                    crate::main_services::with_main_services(services, lane_work)
                                } else {
                                    lane_work()
                                }
                            })
                        })
                    };

                    #[cfg(not(target_arch = "wasm32"))]
                    let command_map_lane = {
                        let lane_inputs = Arc::clone(&startup_inputs);
                        let lane_assets = Arc::clone(&application_assets);
                        let lane_common = game_engine::common::common_services::try_common_services();
                        let lane_world = Arc::clone(&prepare_world);
                        let lane_main = crate::main_services::try_main_services();
                        std::thread::spawn(move || {
                            let lane_work = move || -> std::result::Result<Vec<String>, String> {
                                let extract = |virtual_path: &str| -> std::result::Result<Option<String>, String> {
                                    if let Some(entry) = lane_inputs.lookup(virtual_path) {
                                        return entry;
                                    }
                                    if let Some(text) = Self::read_startup_ini_from_disk(virtual_path) {
                                        return Ok(Some(text));
                                    }
                                    super::startup_definition_source::read_optional_text(
                                        &lane_assets,
                                        virtual_path,
                                    )
                                };
                                let map_timer = super::boot::BootStageTimer::start("worker.command_map_lane_parse");
                                // C++ loads "Data\{language}\CommandMap.ini" then
                                // "Data\INI\CommandMap.ini" in this exact order.
                                let mut command_map_sources = Vec::new();
                                game_engine::common::ini::ini_command_map::init_meta_map();
                                let language = game_engine::common::ini::ini_webpage_url::get_registry_language();
                                let lang_path = format!("Data/{}/CommandMap.ini", language.as_str());
                                for cmd_path in &[lang_path.as_str(), "Data/INI/CommandMap.ini", "Data/INI/CommandMapDebug.ini", "Data/INI/CommandMapDemo.ini"] {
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
                            };
                            let _common_scope = lane_common.map(
                                game_engine::common::common_services::CommonServicesScope::from_services,
                            );
                            gamelogic::system::engine_stores::with_world_services(&lane_world, || {
                                if let Some(services) = lane_main.as_ref() {
                                    crate::main_services::with_main_services(services, lane_work)
                                } else {
                                    lane_work()
                                }
                            })
                        })
                    };

                    let object_admission_timer = super::boot::BootStageTimer::start("worker.object_admission");
                    let mut receiving_module_content=receiving_object_sources.admit_with_catalogs(science_names,std::sync::Arc::new(startup_actions))?;
                    let total_loaded = receiving_module_content.module_content().admitted_templates().count();
                    let compatibility_view = receiving_module_content.module_content().compatibility_template_view();
                    info!("Bootstrapped {} receiving object templates from ordered archive sources", total_loaded);
                    object_admission_timer.finish();

                    {
                        let crc_timer = super::boot::BootStageTimer::start("worker.ini_crc");
                        // The lane started right after input capture; the join
                        // preserves the original publish sequence point and fatal
                        // extraction-error propagation. wasm32 keeps the original
                        // serial computation at this point.
                        #[cfg(not(target_arch = "wasm32"))]
                        let (crc, read_error) = match ini_crc_lane.join() {
                            Ok(joined) => joined,
                            Err(payload) => std::panic::resume_unwind(payload),
                        };
                        #[cfg(target_arch = "wasm32")]
                        let (crc, read_error) = {
                            let mut read_error = None;
                            let crc = super::ini_crc_boot::calculate_game_engine_ini_crc_with_object_sources(
                                |path| {
                                    if let Some((_, text)) = receiving_object_sources
                                        .crate_sources()
                                        .iter()
                                        .find(|(source, _)| source == path)
                                    {
                                        return Some(text.clone());
                                    }
                                    match extract_ini_text_from_archives(path) {
                                        Ok(text) => text,
                                        Err(error) => {
                                            read_error.get_or_insert(error);
                                            None
                                        }
                                    }
                                },
                                receiving_object_sources.sources(),
                            );
                            (crc, read_error)
                        };
                        if let Some(error) = read_error {
                            return Err(error);
                        }
                        recorder_inputs.ini_crc = crc;
                        super::ini_crc_boot::publish_ini_crc(crc);
                        info!("GameEngine init-table INI CRC: {crc:08X}");
                        crc_timer.finish();
                    }

                    // C++ ControlBar data is a paired catalog: CommandSet entries
                    // refer to CommandButton entries, whose UNIT_BUILD `Object =`
                    // field is the authoritative producible template identity.
                    // Load it after Object INI so the GameLogic bridge can retain
                    // typed thing-template references instead of name heuristics.
                    // The lane did the parse work beside Object admission; this join
                    // is the original post-Object sequence point. Committing the
                    // lane-built catalog reproduces the exact final state of the
                    // per-source serial admissions, and lane errors surface exactly
                    // where the serial chain raised them. wasm32 keeps the serial
                    // admission path inline.
                    let command_commit_timer = super::boot::BootStageTimer::start("worker.command_catalog_commit");
                    #[cfg(not(target_arch = "wasm32"))]
                    let (command_buttons_parsed, command_sets_parsed) = {
                        let (action_catalog, buttons_parsed, sets_parsed) = match command_catalog_lane.join() {
                            Ok(joined) => joined?,
                            Err(payload) => std::panic::resume_unwind(payload),
                        };
                        receiving_module_content.admit_action_catalog(action_catalog);
                        (buttons_parsed, sets_parsed)
                    };
                    #[cfg(target_arch = "wasm32")]
                    let (command_buttons_parsed, command_sets_parsed) = {
                        let mut command_buttons_parsed = false;
                        for button_path in [
                            "Data/INI/Default/CommandButton.ini",
                            "Data/INI/CommandButton.ini",
                        ] {
                            if let Some(content) = extract_ini_text_from_archives(button_path)? {
                                if let Err(err) = receiving_module_content.admit_command_source(&content) {
                                    return Err(format!("Failed admitting receiving CommandButton.ini '{button_path}': {err}"));
                                }
                                let mut ini = game_engine::common::ini::INI::new();
                                ini.set_receiving_science_names(receiving_module_content.module_content().science_facts());
                                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                    Ok(()) => {
                                        command_buttons_parsed = true;
                                        info!("Loaded command button definitions from {}", button_path);
                                    }
                                    Err(err) => {
                                        return Err(format!("Failed parsing CommandButton.ini '{button_path}': {err}"));
                                    }
                                }
                            }
                        }
                        let mut command_sets_parsed = false;
                        if command_buttons_parsed {
                            for set_path in ["Data/INI/Default/CommandSet.ini", "Data/INI/CommandSet.ini"] {
                                if let Some(content) = extract_ini_text_from_archives(set_path)? {
                                    if let Err(err) = receiving_module_content.admit_command_source(&content) {
                                        return Err(format!("Failed admitting receiving CommandSet.ini '{set_path}': {err}"));
                                    }
                                    let mut ini = game_engine::common::ini::INI::new();
                                    match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                        Ok(()) => {
                                            command_sets_parsed = true;
                                            info!("Loaded command set definitions from {}", set_path);
                                        }
                                        Err(err) => {
                                            return Err(format!("Failed parsing CommandSet.ini '{set_path}': {err}"));
                                        }
                                    }
                                }
                            }
                        }
                        (command_buttons_parsed, command_sets_parsed)
                    };
                    command_commit_timer.finish();

                    let control_bar_bridge_timer = super::boot::BootStageTimer::start("worker.control_bar_bridge_refresh");
                    if command_buttons_parsed && command_sets_parsed {
                        // GameClient reads this bridge for the same live
                        // CommandSet buttons shown to the player; Main's
                        // production authorization reads its typed UNIT_BUILD
                        // identities through the bridge as well.
                        if let Err(err) = gamelogic::control_bar::refresh_control_bar_bridge_for_world(
                            &prepare_world,
                            Some(simulation_rules.upgrade_definitions()),
                        ) {
                            warn!(
                                "Failed to refresh parsed ControlBar bridge; production catalog unavailable: {}",
                                err
                            );
                        }
                    } else {
                        return Err("Required CommandButton/CommandSet sources are missing".into());
                    }
                    control_bar_bridge_timer.finish();

                    // C++ parity: GameEngine.cpp:500-501 — load CommandMap.ini (language-specific + fallback).
                    // C++ loads "Data\{language}\CommandMap.ini" then "Data\INI\CommandMap.ini".
                    let command_map_timer = super::boot::BootStageTimer::start("worker.command_map_parse");
                    #[cfg(not(target_arch = "wasm32"))]
                    let command_map_sources = match command_map_lane.join() {
                        Ok(joined) => joined?,
                        Err(payload) => std::panic::resume_unwind(payload),
                    };
                    #[cfg(target_arch = "wasm32")]
                    let command_map_sources = {
                        let mut command_map_sources = Vec::new();
                        game_engine::common::ini::ini_command_map::init_meta_map();
                        {
                            let language = game_engine::common::ini::ini_webpage_url::get_registry_language();
                            let lang_path = format!("Data/{}/CommandMap.ini", language.as_str());
                            for cmd_path in &[lang_path.as_str(), "Data/INI/CommandMap.ini", "Data/INI/CommandMapDebug.ini", "Data/INI/CommandMapDemo.ini"] {
                                if let Some(content) = extract_ini_text_from_archives(cmd_path)? {
                                    let mut ini = game_engine::common::ini::INI::new();
                                    match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                        Ok(()) => info!("Loaded command map from {}", cmd_path),
                                        Err(err) => warn!("Failed parsing CommandMap.ini '{}': {}", cmd_path, err),
                                    }
                                    command_map_sources.push(content);
                                }
                            }
                        }
                        command_map_sources
                    };
                    command_map_timer.finish();

                    worker_stop_if_abandoned()?;
                    let game_logic_new_game_timer = super::boot::BootStageTimer::start("worker.game_logic_new_game");
                    Self::emit_startup_load_progress(&sender, 0.18, "Creating game session");
                    let weapons = application_assets
                        .lock()
                        .map_err(|_| "Cannot admit initial weapon definitions: asset manager poisoned")?
                        .weapon_definitions_snapshot();
                    // Rank.ini was parsed on the startup worker's Common owner.
                    // Admit its effective authored rows into the newly created
                    // match; that match must not consult the worker's active TLS.
                    let startup_ranks = prepare_world.common().ini.gameplay_defs.read().rank.clone();
                    let mut game_logic = GameLogic::in_application(&prepare_world.common().application);
                    game_logic.world_services.common().ini.gameplay_defs.write().rank = startup_ranks;
                    game_logic.bind_application_assets(Arc::clone(&application_assets));
                    simulation_rules.admit_locomotors_before_objects(&mut game_logic)?;
                    game_logic.admit_startup_content(
                        crate::assets::ReceivingStartupContent::from_admitted(receiving_module_content, weapons)
                    )?;
                    // Remaining legacy prerequisite/build-variation readers observe only
                    // an accepted detached view. Native plans move with their exact owner.
                    *game_engine::common::thing::thing_factory::get_thing_factory()
                        .map_err(|_| "Thing factory compatibility publication lock poisoned".to_owned())? =
                        Some(compatibility_view);
                    game_logic.admit_terrain_definitions(terrain_definitions)?;
                    game_logic.admit_armor_definitions(Arc::clone(&armor_definition_seed));
                    recorder_inputs.seed = game_logic.logic_base_seed;
                    game_logic.replay_pending.reset_recorder_owned(recorder_inputs);
                    game_logic.seed_ocl_application_definitions(ocl_application_base);
                    game_logic.admit_camera_application_clip(camera_clip_base);
                    game_logic.admit_camera_application_movement(camera_movement_base);
                    game_logic.admit_camera_application_input(camera_input_base);
                    game_logic.admit_camera_application_shake(camera_shake_base)?;
                    game_logic.admit_camera_application_rules(camera_rule_base)?;
                    simulation_rules.admit(&mut game_logic)?;
                    // Explicit engine-content admission before this session loads a map.
                    game_logic.set_ai_definition_base(startup_ai_baseline);
                    Self::emit_startup_load_progress(&sender, 0.22, "Priming object templates");

                    // The original initial-file message and receiving Recorder messages
                    // belong to this startup request, never the live application stream.
                    let mut startup_messages = Vec::new();
                    if map_requested_from_initial_file {
                        startup_messages.push(super::startup_worker_owner::initial_file_message());
                        #[cfg(feature="game_client")]
                        game_logic.seed_fx_random(0);
                        game_logic.set_logic_random_seed(0);
                    }

                    if let Some(replay_to_load) = replay_to_load.as_ref() {
                        Self::emit_startup_load_progress(
                            &sender,
                            0.24,
                            "Starting replay playback",
                        );

                        // The actual admitted file belongs to this candidate and
                        // moves with it through StartupLoadResult, without re-open.
                        let replay_to_play = replay_to_load.to_ascii_lowercase();
                        match game_logic.playback_replay_owned(replay_to_play) {
                            Ok((true, _)) => {
                                map_to_load = Some(game_logic.replay_pending.recorder_owned().get_game_info().map.clone());
                            }
                            Ok((false, _)) => warn!("Receiving Recorder rejected startup replay '{}'", replay_to_load),
                            Err(error) => warn!("Receiving replay bootstrap failed for '{}': {}", replay_to_load, error),
                        }
                    }

                    worker_stop_if_abandoned()?;
                    startup_messages.extend(game_logic.replay_pending.take_lifecycle_messages_owned());
                    let mut startup_new_game =
                        Self::startup_new_game_dispatch_from_messages(&startup_messages);
                    if let Some(dispatch) = startup_new_game.as_mut() {
                        if let Some(requested) = dispatch.max_fps {
                            // Dispatch.cpp applies the engine rate before prepareNewGame.
                            // Ask the receiving engine to update its owned limiter at
                            // that exact point; the reply supplies the same resolved
                            // value to candidate GameLogic construction.
                            let (reply, resolved) = mpsc::sync_channel(0);
                            sender.send(StartupLoadMessage::ApplyFpsLimit(
                                super::fps_limiter::StartupFpsLimitRequest { requested, reply },
                            ))
                                .map_err(|_| "receiving engine dropped startup FPS request".to_owned())?;
                            let resolved_rate = loop {
                                match resolved.recv_timeout(Duration::from_millis(50)) {
                                    Ok(rate) => break rate,
                                    Err(mpsc::RecvTimeoutError::Timeout) => worker_stop_if_abandoned()?,
                                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                                        return Err("receiving engine did not resolve startup FPS request".to_owned());
                                    }
                                }
                            };
                            dispatch.max_fps = Some(resolved_rate);
                        }
                    }

                    if replay_startup_requested && startup_new_game.is_none() {
                        warn!(
                            "Startup replay did not emit a queued NewGame message; falling back to menu startup"
                        );
                        start_in_menu = true;
                        map_to_load = None;
                    }

                    let startup_mode = Self::resolve_startup_mode_from_dispatch(
                        &mut start_in_menu,
                        &mut map_to_load,
                        startup_new_game,
                        replay_startup_requested,
                    );

                    if replay_startup_requested && !start_in_menu && map_to_load.is_none() {
                        warn!(
                            "Startup replay did not resolve a playable map; falling back to menu startup"
                        );
                        start_in_menu = true;
                    }

                    worker_stop_if_abandoned()?;
                    let default_starting_cash = game_engine::common::global_data::read().default_starting_cash as u32;
                    let mut game_info_starting_cash = None;
                    if replay_startup_requested && !start_in_menu {
                        // The seed was admitted at playbackFile, before NewGame.
                        // Do not restart its streams after intervening work.
                        let info = game_logic.replay_pending.recorder_owned().get_game_info();
                        let replay_cash = info.starting_cash;
                        game_info_starting_cash = Some(replay_cash);
                    }
                    let (difficulty, rank, max_fps) = startup_new_game
                        .map(|dispatch| (dispatch.difficulty_code, dispatch.rank_points, dispatch.max_fps.unwrap_or(30)))
                        .unwrap_or((1, 0, 30));
                    if startup_mode == GameMode::Replay {
                        // GameLogic.cpp selects this actual Recorder's GameInfo
                        // before constructing sides; the reader stays in this candidate.
                        let recorder = game_logic.replay_pending.recorder_owned();
                        let recorded = recorder.get_game_info().clone();
                        let original_mode = recorder.get_game_mode();
                        match crate::skirmish_config::replay_admission::config_from_recorded_info(&recorded, game_logic.player_template_definitions.as_ref(), game_logic.multiplayer_definitions.as_deref())? {
                            Some(config) => {
                                crate::skirmish_config::apply_skirmish_config_for_mode(
                                    &mut game_logic, &config, GameMode::Replay,
                                )?;
                            }
                            None if original_mode == 0 => {
                                game_logic.start_new_game_with_recorder_payload(
                                    GameMode::Replay, difficulty, rank, max_fps,
                                )?;
                                // Closed lobby rows preserve the campaign's authored sides.
                                game_logic.clear_all_players();
                            }
                            None => return Err(format!(
                                "Replay original mode {original_mode} has no occupied GameInfo slots"
                            )),
                        }
                    } else {
                        game_logic.start_new_game_with_recorder_payload(startup_mode, difficulty, rank, max_fps)?;
                    }
                    Self::admit_startup_simulation_inputs(&mut game_logic, startup_new_game);
                    game_logic.admit_new_game_starting_cash(game_info_starting_cash, default_starting_cash);

                    game_logic_new_game_timer.finish();
                    Self::emit_startup_load_progress(&sender, 0.24, "Startup catalogs ready");
                    Ok(StartupPreparedLoadResult {
                        default_starting_cash,
                        game_logic,
                        command_map_sources,
                        request: StartupMapAdmissionRequest { map_to_load, player_name },
                        start_in_menu,
                        map_requested_from_cli,
                        replay_requested: replay_startup_requested,
                    })
                },
            ))
            .map_err(|panic_payload| {
                if let Some(message) = panic_payload.downcast_ref::<&str>() {
                    format!("startup map load panicked: {message}")
                } else if let Some(message) = panic_payload.downcast_ref::<String>() {
                    format!("startup map load panicked: {message}")
                } else {
                    "startup map load panicked with non-string payload".to_string()
                }
            })
            .and_then(|inner| inner);

            let _ = sender.send(StartupLoadMessage::Prepared(result));
        };
        let run = move || {
            let _common_scope = worker_common.map(
                game_engine::common::common_services::CommonServicesScope::from_services,
            );
            gamelogic::system::engine_stores::with_world_services(&worker_world, || {
                if let Some(services) = worker_main.as_ref() {
                    crate::main_services::with_main_services(services, prepare);
                } else {
                    prepare();
                }
            });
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
