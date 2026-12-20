impl CnCGameEngine {
    /// C++ GameEngine.cpp:633-642 disables ShellMapOn only when MapCache lacks
    /// `m_shellMapName`. An empty boot cache must not hide a disk-resident
    /// ShellMapMD extract (hq-4yc1).
    pub(super) fn resolve_windowed_shell_map_asset(name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let exists = |name: &str| {
            #[cfg(feature = "game_client")]
            if game_client::map_util::is_map_cached_without_refresh(name) {
                return true;
            }
            crate::game_logic::find_map_file(name).is_some()
        };
        if exists(name) {
            return Some(name.to_string());
        }
        // GameData.ini uses Maps\ShellMapMD\ShellMapMD.map; the extract lives
        // under MapsZH/Maps/ShellMapMD/ShellMapMD.map. Try the leaf so a
        // disk-resident map is not treated as missing (hq-4yc1).
        let normalized = name.replace('\\', "/");
        let leaf = std::path::Path::new(&normalized)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .trim();
        if !leaf.is_empty() && exists(leaf) {
            return Some(leaf.to_string());
        }
        None
    }

    pub(super) fn startup_shell_map_asset_available(name: &str) -> bool {
        Self::resolve_windowed_shell_map_asset(name).is_some()
    }

    /// ZH MD GameData.ini `ShellMapName` used when GlobalData still has the
    /// empty Common default at windowed boot.
    pub(super) const DEFAULT_WINDOWED_SHELL_MAP: &'static str = r"Maps\ShellMapMD\ShellMapMD.map";

    /// C++ Shell::showShellMap(TRUE) starts GAME_SHELL with pending_file =
    /// ShellMapName. Windowed boot must attempt that map when the asset exists
    /// and fail-soft when it does not (hq-4yc1).
    pub(super) fn windowed_shell_map_load_decision(
        start_in_menu: bool,
        map_to_load: Option<&str>,
    ) -> bool {
        let _ = start_in_menu;
        map_to_load
            .map(|name| !name.trim().is_empty())
            .unwrap_or(false)
    }

    pub(super) fn configured_startup_shell_map() -> Option<String> {
        let global = game_engine::common::global_data::read();
        if !global.writable.shell_map_on {
            info!("configured_startup_shell_map: shell_map_on=false");
            return None;
        }
        let mut shell_map_name = global.writable.shell_map_name.clone();
        drop(global);

        if shell_map_name.trim().is_empty() {
            shell_map_name = Self::DEFAULT_WINDOWED_SHELL_MAP.to_string();
        }

        if let Some(resolved) = Self::resolve_windowed_shell_map_asset(&shell_map_name) {
            info!("configured_startup_shell_map: using {resolved}");
            let mut global = game_engine::common::global_data::write();
            if global.writable.shell_map_name.trim().is_empty() {
                global.writable.shell_map_name = shell_map_name;
            }
            return Some(resolved);
        }

        // Main GlobalData default is Generals ShellMap1. ZH GameData.ini
        // uses ShellMapMD. Remap only that stale default so a truly missing
        // override still disables shell_map_on (GameEngine.cpp:633-642).
        let zh_name = Self::DEFAULT_WINDOWED_SHELL_MAP;
        let stale_generals = shell_map_name
            .replace('\\', "/")
            .to_ascii_lowercase()
            .contains("shellmap1");
        if stale_generals {
            if let Some(resolved) = Self::resolve_windowed_shell_map_asset(zh_name) {
                let mut global = game_engine::common::global_data::write();
                global.writable.shell_map_name = zh_name.to_string();
                return Some(resolved);
            }
            if let Some(resolved) = Self::resolve_windowed_shell_map_asset("ShellMapMD") {
                let mut global = game_engine::common::global_data::write();
                global.writable.shell_map_name = zh_name.to_string();
                return Some(resolved);
            }
        }

        warn!(
            "Configured shell map '{}' was not found in map cache or on disk; starting without a shell background map",
            shell_map_name
        );
        // C++ parity (GameEngine.cpp:633-642): disable shell-map mode globally
        // when the configured shell map is missing so later UI flow sees it off.
        let mut global = game_engine::common::global_data::write();
        global.writable.shell_map_on = false;
        None
    }

    pub(super) fn current_startup_logic_frame(&self) -> u64 {
        // Use engine frame cadence for startup budgeting. Game-logic frame counters can jump
        // during long blocking startup operations, which over-ages menu startup budgets.
        self.frame_counter as u64
    }

    pub(super) fn shell_start_frame(&self) -> Option<u64> {
        // Anchor startup age to the frame where menu state became active when available.
        // Shell enqueue can happen earlier during loading and should not age out menu
        // startup budgets before first visible menu frames.
        self.menu_enter_frame.or(self.shell_ui_enqueued_frame)
    }

    pub(super) fn startup_deferred_model_load_budget(
        current_state: GameState,
        startup_frame: Option<u64>,
        current_logic_frame: u64,
    ) -> usize {
        // C++ AssetManager is async. Menu/GAME_SHELL must never flip
        // allow_sync_model_loads (budget==0) or 271 missing W3Ds beachball
        // the render thread (hq-fq1h). Non-Menu match play may sync.
        if current_state != GameState::Menu {
            return 0;
        }

        let startup_age = startup_frame
            .map(|frame| current_logic_frame.saturating_sub(frame))
            .unwrap_or(0);
        match startup_age {
            0 => 4,
            1..=2 => 8,
            3..=7 => 12,
            _ => 16,
        }
    }

    pub(super) fn maybe_trigger_deferred_caustic_warmup(&mut self) {
        let _ = self;
    }

    #[cfg(feature = "game_client")]
    pub(super) fn should_skip_world_scene_for_shell_menu(&self) -> bool {
        // C++ W3DDisplay::draw always paints the 3D scene (shell map) then UI.
        // Skipping the world after a few Menu frames left a frozen/empty terrain
        // backdrop while MainMenu buttons were still first-run hidden.
        // Loading: no 3D world. Menu and InGame: always draw.
        matches!(self.current_state, GameState::Loading)
    }

    #[cfg(not(feature = "game_client"))]
    pub(super) fn should_skip_world_scene_for_shell_menu(&self) -> bool {
        false
    }

    pub(super) fn startup_camera_defaults_for(world: &GameLogic) -> StartupCameraDefaults {
        let rules = world.session_view.camera.settings.current();
        StartupCameraDefaults {
            pitch_degrees: rules.camera_pitch,
            yaw_degrees: rules.camera_yaw,
            camera_height: rules.camera_height,
            max_camera_height: world.session_view.camera.settings.maximum(),
        }
    }

    pub(super) fn select_startup_camera_focus(
        is_shell_game: bool,
        metadata_target: Option<Vec2>,
        team_target: Option<Vec2>,
        world_center: Vec2,
    ) -> Vec2 {
        if is_shell_game {
            // C++ shell startup prefers InitialCameraPosition and only falls back to the
            // legacy W3DView seed when the waypoint is absent.
            metadata_target.unwrap_or(Vec2::new(
                87.0 * generals_sim::terrain::MAP_XY_FACTOR,
                77.0 * generals_sim::terrain::MAP_XY_FACTOR,
            ))
        } else {
            metadata_target.or(team_target).unwrap_or(world_center)
        }
    }

    /// GameLogic::startNewGame chooses a human GameSlot's start waypoint;
    /// otherwise it chooses InitialCameraPosition. A missing chosen waypoint
    /// always falls back to source coordinates (50, 50).
    pub(super) fn match_start_camera_waypoint(
        human_slot: bool,
        player_start: Option<Vec2>,
        initial_camera: Option<[f32; 3]>,
    ) -> Vec2 {
        let selected = if human_slot {
            player_start
        } else {
            initial_camera.map(Self::cpp_initial_camera_ground_focus)
        };
        selected.unwrap_or(Vec2::new(50.0, 50.0))
    }

    /// Install the new map's initial pose and discard the previous map's
    /// cached view constraints before the first native transform.
    pub(super) fn initialize_match_start_camera(
        view: &mut crate::presentation_frame::SessionView,
        is_shell_game: bool,
        current_player_id: u32,
        defaults: StartupCameraDefaults,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
        start_waypoint: Option<Vec2>,
    ) {
        view.camera.invalidate_constraints();
        (view.target, view.camera.camera_position, view.camera.camera_zoom, view.camera.native_camera) =
            Self::bootstrap_native_camera_with_start_waypoint(
                is_shell_game, current_player_id, defaults, presentation, start_waypoint,
            );
        view.camera.camera_pitch_radians = 0.0;
        view.camera.camera_yaw_radians = 0.0;
    }

    pub(super) fn bootstrap_native_camera_for_loaded_map(
        // Wave 473: presentation freeze only — no live GameLogic dual-read.
        is_shell_game: bool,
        current_player_id: u32,
        defaults: StartupCameraDefaults,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
    ) -> (Vec3, Vec3, f32, super::camera_height::CameraHeight) {
        Self::bootstrap_native_camera_with_start_waypoint(
            is_shell_game, current_player_id, defaults, presentation, None,
        )
    }

    pub(super) fn bootstrap_native_camera_with_start_waypoint(
        is_shell_game: bool,
        current_player_id: u32,
        defaults: StartupCameraDefaults,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
        start_waypoint: Option<Vec2>,
    ) -> (Vec3, Vec3, f32, super::camera_height::CameraHeight) {
        const DEFAULT_VIEW_WIDTH: f32 = 640.0;
        const DEFAULT_VIEW_HEIGHT: f32 = 480.0;
        let _ = (DEFAULT_VIEW_WIDTH, DEFAULT_VIEW_HEIGHT); // retained for C++ parity docs
        let (world_min, world_max) = if let Some(pres) = presentation {
            pres.world_env.world_bounds_vec3()
        } else {
            (Vec3::new(-500.0, 0.0, -500.0), Vec3::new(500.0, 0.0, 500.0))
        };
        let world_center = Vec3::new(
            (world_min.x + world_max.x) * 0.5,
            (world_min.y + world_max.y) * 0.5,
            (world_min.z + world_max.z) * 0.5,
        );
        // The map waypoint retains C++ coordinates: X/Y ground and Z height.
        // Script camera requests are already in the Rust X/Z-ground basis.
        // C++ GameLogic::startNewGame sends the waypoint to W3DView::lookAt,
        // which queries terrain at (pos.x, pos.y).
        let metadata_initial_camera =
            presentation.and_then(|pres| pres.world_env.initial_camera_position);
        let metadata_target = metadata_initial_camera
            .map(Self::cpp_initial_camera_ground_focus)
            .or_else(|| {
                presentation
                    .and_then(|pres| pres.camera_focus)
                    .map(|focus| Vec2::new(focus[0], focus[2]))
            });

        let clamp_focus_to_world = |focus: Vec2| {
            Vec2::new(
                focus.x.clamp(world_min.x, world_max.x),
                focus.y.clamp(world_min.z, world_max.z),
            )
        };
        let team_target = if let Some(pres) = presentation {
            // Wave 223/458: frozen local team base; no live get_player/team_base dual-read.
            pres.local_team_base_position
                .map(|pos| Vec2::new(pos.x, pos.z))
        } else {
            None
        };
        let focus_2d = clamp_focus_to_world(start_waypoint.unwrap_or_else(|| {
            Self::select_startup_camera_focus(
                is_shell_game,
                metadata_target,
                team_target,
                Vec2::new(world_center.x, world_center.z),
            )
        }));

        // Match C++ W3DView::lookAt(): unlike the old 2D View::lookAt(), the W3D path writes the
        // requested world coordinate directly into m_pos and builds the camera transform from that.
        let terrain_target = Vec3::new(focus_2d.x, 0.0, focus_2d.y);
        // Wave 473: sample heights from presentation freeze only.
        let (camera_anchor_ground_height, terrain_height_max) =
            Self::sample_startup_camera_heights(terrain_target, world_center.y, presentation);
        let mut native_camera = super::camera_height::CameraHeight::new(
            defaults.camera_height,
            defaults.pitch_degrees,
            defaults.yaw_degrees,
        );
        native_camera.initialize_map(
            camera_anchor_ground_height,
            defaults.camera_height,
            defaults.pitch_degrees,
            defaults.yaw_degrees,
        );
        // GameLogic start: initHeightForMap, default View angles, default zoom,
        // then enable adjustment. The fixed basis is never derived from the eye.
        let zoom =
            native_camera.set_zoom_to_default(terrain_height_max, defaults.max_camera_height);
        native_camera.set_adjustment_enabled(true);
        native_camera
            .set_zoom_limited(!presentation.is_some_and(|frame| frame.cinematic_letterbox));
        let (camera_position, _) = native_camera.basis().pose(terrain_target, zoom, 0.0, 0.0);
        // View::m_pos is logical ground position (lookAt forces source Z=0).
        // The ground-level render look point belongs only to basis.pose.
        let camera_target = terrain_target;
        info!(
            "Startup camera bootstrap: raw_initial={:?} requested_focus_2d={:?} target={:?} position={:?} ground_height={:.2} terrain_height_max={:.2} zoom={:.2}",
            metadata_initial_camera,
            focus_2d,
            camera_target,
            camera_position,
            camera_anchor_ground_height,
            terrain_height_max,
            zoom,
        );

        (camera_target, camera_position, zoom, native_camera)
    }

    /// Pose-only convenience for fixtures; production retains the map owner.
    pub(super) fn bootstrap_camera_for_loaded_map(
        is_shell_game: bool,
        current_player_id: u32,
        defaults: StartupCameraDefaults,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
    ) -> (Vec3, Vec3, f32) {
        let (target, eye, zoom, _) = Self::bootstrap_native_camera_for_loaded_map(
            is_shell_game,
            current_player_id,
            defaults,
            presentation,
        );
        (target, eye, zoom)
    }

    pub(super) fn cpp_initial_camera_ground_focus(position: [f32; 3]) -> Vec2 {
        Vec2::new(position[0], position[1])
    }

    pub(super) fn sample_startup_camera_heights(
        // Wave 473: presentation height grid only — no live GameLogic dual-read.
        terrain_target: Vec3,
        fallback_ground_height: f32,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
    ) -> (f32, f32) {
        // W3DView::initHeightForMap caps only the center used by the fixed
        // camera basis. getHeightAroundPos retains all five raw terrain heights.
        // BaseHeightMap owns coordinate clipping; playable bounds must not move
        // an outlying sample onto a different cell before that query.
        let sample = |x, z| {
            presentation
                .and_then(|pres| pres.world_env.sample_camera_terrain_height(x, z))
                .or(Some(fallback_ground_height))
        };
        let center = sample(terrain_target.x, terrain_target.z).unwrap_or(fallback_ground_height);
        let terrain_height_max = super::camera_height::height_around(terrain_target, sample)
            .unwrap_or(fallback_ground_height);
        (
            if center > 120.0 { 120.0 } else { center },
            terrain_height_max,
        )
    }

    pub(super) fn compute_default_camera_zoom_from_heights(
        ground_height: f32,
        terrain_height_max: f32,
        defaults: StartupCameraDefaults,
        max_height_scale: f32,
    ) -> f32 {
        let camera_offset_z = ground_height + defaults.camera_height.max(0.0);
        // Match C++ W3DView::setDefaultView()/setZoomToDefault():
        // maxHeight is a scale on GlobalData.maxCameraHeight, and angle does not participate.
        let desired_height =
            terrain_height_max + (defaults.max_camera_height * max_height_scale.max(0.0)).max(0.0);
        if camera_offset_z.abs() > f32::EPSILON {
            desired_height / camera_offset_z
        } else {
            1.0
        }
    }

    pub(super) fn compute_default_camera_zoom_for_target(
        &self,
        target: Vec3,
        max_height_scale: f32,
    ) -> f32 {
        let defaults = Self::startup_camera_defaults_for(&self.game_logic);
        let terrain_height_max = self
            .native_camera_terrain_height_around(target)
            .unwrap_or(target.y);
        // ResetCamera asks for a destination zoom, without changing the map
        // basis or desired HAG. Script max-height is a View multiplier.
        self.game_logic
            .session_view
            .camera
            .native_camera
            .default_zoom(
                terrain_height_max,
                defaults.max_camera_height * max_height_scale,
            )
    }

    pub(super) fn write_startup_debug_state(&self) {
        let _ = self;
    }
}
