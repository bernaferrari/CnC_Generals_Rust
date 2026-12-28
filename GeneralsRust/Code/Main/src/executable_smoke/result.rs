use enumflags2::{BitFlags, bitflags};

/// A positive command reply is sticky for the duration of a run. Gameplay
/// and physical-input gates have their own, stricter success criteria.
#[bitflags]
#[repr(u64)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum SmokeCommand {
    Construct,
    Train,
    Save,
    Load,
    Stop,
    Sell,
    Upgrade,
    Guard,
    AttackMove,
    Scatter,
    Patrol,
    Deploy,
    Cheer,
    Formation,
    Capture,
    ReturnSupplies,
    Evacuate,
    Repair,
    ReturnToBase,
    Attitude,
    Rally,
    SwitchWeapons,
    ViewCc,
    ClearMines,
    Beacon,
    Hack,
    Cleanup,
    CombatDrop,
    Overcharge,
    SpecialPower,
    RemoveBeacon,
    Demo,
    ViewRadar,
    ForceAttack,
    ForceAttackObject,
    SelectAll,
    ControlGroup,
    Waypoint,
    BoxSelect,
    SelectSimilar,
    SelectOnScreen,
    SelectStructures,
    SelectAircraft,
    SelectIdle,
    CameraReset,
    CameraZoom,
    Pause,
    CancelProduction,
    Diplomacy,
    AutoAttack,
    Options,
    RequestCapture,
}

#[derive(Debug, Clone)]
pub struct ExecutableSmokeResult {
    pub status: String,
    pub detail: String,
    /// True only via `retail_windowed_playable_claim` (all five flags).
    /// Headless host smoke never sets `window_visible` / `wnd_widget_tree_nav`.
    /// Residual-pack honesty must not OR into this flag (`host_wave_inflation`).
    pub playable_claim: bool,
    /// Honest headless vertical slice: shell WND + skirmish latch chain
    /// (map/slots/rules/start) + InGame + select/move + construct + train +
    /// presentation-owned frame with non-zero stable render items
    /// (no live GameLogic dual-read). Still not full retail WND playable_claim.
    pub host_vertical_slice_ok: bool,
    /// Limited: process reached InGame (or Menu+start attempted) and exited 0.
    pub executable_host_ok: bool,
    pub process_started: bool,
    pub reached_menu: bool,
    /// Retail shell WND: shell active with MainMenu/Skirmish layout on stack.
    pub shell_wnd_ok: bool,
    pub reached_ingame: bool,
    /// Runtime-host select+move command accepted (not WND click; still not full playable_claim).
    pub gameplay_cmd_ok: bool,
    /// Successful host commands never count as physical input.
    pub accepted: BitFlags<SmokeCommand>,
    /// Physical ControlBar/UI interaction both began construction and queued a
    /// unit in the same windowed session. This is deliberately separate from
    /// the runtime-host construction and training diagnostics. A
    /// control-file command must never satisfy the manual acceptance gate.
    ///
    /// The windowed status protocol does not publish this evidence yet, so it
    /// remains fail-closed until the live input path emits
    /// `physical_build_and_produce=true`.
    pub physical_build_and_produce: bool,
    /// Host attack applied observable HP damage (combat residual).
    pub combat_damage_ok: bool,
    /// Physical UI/world input observed a completed gather/return-resources
    /// workflow. This cannot be inferred from
    /// a runtime-host command result.
    pub physical_gather_resources: bool,
    /// Physical PopupSaveLoad UI input completed a save, load, and continued
    /// in the same windowed session. As with the other physical-input gates,
    /// this is not set by runtime-host automation.
    pub physical_save_load_continue: bool,
    /// InGame status reported presentation_frame_ok=true at least once.
    pub presentation_frame_ok: bool,
    /// No live GameLogic dual-reads while presentation owned collect (status residual).
    pub presentation_live_fallback_ok: bool,
    /// Peak roster size of an InGame frame shared by the engine and renderer.
    pub max_shared_presentation_objects: u32,
    /// Host published a usable live frame.png (GPU/screenshot residual).
    pub live_frame_ok: bool,
    /// The visible in-game capture passed the PNG and scene checks for this run.
    pub present_capture_ok: bool,
    /// Host published a visible (non-headless) OS window.
    pub window_visible: bool,
    /// Host published a hit-verified WND widget-tree LeftDown/Up click.
    pub wnd_widget_tree_nav: bool,
    /// Physical winit command after a physical WND menu→match transition.
    /// Never set by runtime-host control-file commands.
    pub interactive_gameplay: bool,
    /// Comma-separated names of the five retail sit-through flags that are still
    /// false (`window_visible`, `wnd_widget_tree_nav`, `live_frame_ok`, `ingame`,
    /// `gameplay`). Empty only when `playable_claim` is true.
    pub retail_sit_through_missing: String,
    /// Peak InGame unit mesh render_item_count from host status (world draw residual).
    pub max_render_item_count: u32,
    /// Peak InGame presentation-alive object count.
    pub max_render_alive_objects: u32,
    /// True when InGame observed stable non-zero render items (not a one-frame flash).
    pub render_items_stable_ok: bool,
    /// Runtime-host opened Skirmish UI screen before start_game.
    pub skirmish_menu_ok: bool,
    /// Runtime-host exercised SkirmishMenu Start button click path (not WND widget tree).
    pub skirmish_start_click_ok: bool,
    /// click_skirmish_start used retail WND ButtonStart path (ok_wnd / wnd_pending).
    pub skirmish_start_wnd_ok: bool,
    /// open_skirmish_menu used retail MainMenu.wnd:ButtonSkirmish GBM_SELECTED residual.
    pub main_menu_skirmish_wnd_ok: bool,
    /// The headless menu path acknowledged the action through its latch.
    pub main_menu_skirmish_latched: bool,
    /// click_skirmish_start used retail map-select overlay OK residual before Start.
    pub skirmish_map_select_wnd_ok: bool,
    /// click_skirmish_start applied human+AI slot residual before Start.
    pub skirmish_slot_config_wnd_ok: bool,
    /// click_skirmish_start applied cash/SW/speed rules residual before Start.
    pub skirmish_rules_wnd_ok: bool,
    pub frames_observed: u32,
    pub map_seen: String,
    pub exit_code: Option<i32>,
    pub new_game_path: bool,
    /// True when this result came from [`ExecutableSmokeLaunch::Windowed`].
    /// Headless host smoke stays false so `playable_claim` cannot go true.
    pub windowed_launch: bool,
}

impl ExecutableSmokeResult {
    /// Shell / empty / "-" maps cannot satisfy `reached_ingame`.
    pub fn map_is_shell_for_claim(map: &str) -> bool {
        let m = map.trim().to_ascii_lowercase();
        m.is_empty() || m == "-" || m.contains("shellmap")
    }

    /// `reached_ingame` from the live status snapshot: InGame/Paused and a
    /// non-shell map. Empty / `-` / shellmap stay false.
    pub fn reached_ingame_from_live_map(state: &str, map: &str) -> bool {
        matches!(state, "InGame" | "Paused") && !Self::map_is_shell_for_claim(map)
    }

    /// `window_visible` from the shipped winit query. Headless is always false.
    /// `None` (platform cannot query) is visible only when not headless.
    pub fn window_visible_from_winit_query(headless: bool, is_visible: Option<bool>) -> bool {
        !headless && is_visible.unwrap_or(!headless)
    }

    /// `live_frame_ok` from a promoted capture PNG **or** a windowed wgpu
    /// surface present. Headless never calls the present latch.
    pub fn live_frame_ok_from_windowed_present(
        capture_promoted: bool,
        windowed_surface_presented: bool,
    ) -> bool {
        capture_promoted || windowed_surface_presented
    }

    /// Named gadgets that count as MainMenu → Skirmish (not Parent/Ruler/Options).
    pub fn wnd_nav_gadget_is_skirmish_path(name: &str) -> bool {
        let n = name.to_ascii_lowercase();
        n.contains("buttonskirmish")
            || n.contains("buttonstart")
            || n.contains("skirmishgameoptions")
    }

    /// Honest retail `playable_claim`: all five must be true. Headless host smoke
    /// never passes `window_visible` / `wnd_widget_tree_nav`.
    pub fn retail_windowed_playable_claim(
        window_visible: bool,
        wnd_widget_tree_nav: bool,
        gpu_present: bool,
        ingame: bool,
        gameplay: bool,
    ) -> bool {
        window_visible && wnd_widget_tree_nav && gpu_present && ingame && gameplay
    }

    /// Headless smoke must keep `playable_claim == false`. Windowed smoke may
    /// publish true **only** when all five retail flags are true.
    ///
    /// The fifth flag is `interactive_gameplay` (RMB order latch via
    /// `handle_mouse_button_input` / status `gameplay=`), **not** host
    /// `gameplay_cmd_ok` (select/move/construct residual).
    ///
    /// This is the gate policy used by `executable_smoke_gate`: a finished
    /// windowed sit-through is allowed to claim playable; a headless host
    /// result never is.
    pub fn playable_claim_gate_ok(&self) -> Result<(), &'static str> {
        if !self.playable_claim {
            return Ok(());
        }
        if self.windowed_launch {
            if Self::retail_windowed_playable_claim(
                self.window_visible,
                self.wnd_widget_tree_nav,
                self.live_frame_ok,
                self.reached_ingame,
                self.interactive_gameplay,
            ) {
                return Ok(());
            }
            return Err(
                "windowed playable_claim=true is only legal when all five retail flags are true",
            );
        }
        Err("headless playable_claim must stay false")
    }

    /// Comma-separated list of the five retail sit-through flags that are false.
    /// Empty iff `retail_windowed_playable_claim` would be true.
    pub fn retail_sit_through_missing_flags(
        window_visible: bool,
        wnd_widget_tree_nav: bool,
        live_frame_ok: bool,
        ingame: bool,
        gameplay: bool,
    ) -> String {
        let mut missing = Vec::new();
        if !window_visible {
            missing.push("window_visible");
        }
        if !wnd_widget_tree_nav {
            missing.push("wnd_widget_tree_nav");
        }
        if !live_frame_ok {
            missing.push("live_frame_ok");
        }
        if !ingame {
            missing.push("ingame");
        }
        if !gameplay {
            missing.push("gameplay");
        }
        missing.join(",")
    }

    /// Latch `host_vertical_slice_ok` from presentation boundary + WND/cmd.
    ///
    /// InGame requires a presentation-owned frame with zero live GameLogic dual-reads.
    /// Soft when the display never reached InGame (assets/GPU unavailable).
    /// `playable_claim` follows the five-flag retail formula (false in headless).
    /// Fifth retail flag is `interactive_gameplay` only — never host `gameplay_cmd_ok`.
    pub fn apply_host_vertical_slice_gate(&mut self) {
        // Headless latch peels / GenericTracer INI do not flip this claim.
        // Windowed interactive can prove it only when all five residuals are true.
        // Fifth flag: physical/inject RMB order latch, not host select/move residual.
        self.retail_sit_through_missing = Self::retail_sit_through_missing_flags(
            self.window_visible,
            self.wnd_widget_tree_nav,
            self.live_frame_ok,
            self.reached_ingame,
            self.interactive_gameplay,
        );
        self.playable_claim = Self::retail_windowed_playable_claim(
            self.window_visible,
            self.wnd_widget_tree_nav,
            self.live_frame_ok,
            self.reached_ingame,
            self.interactive_gameplay,
        );
        let map_is_shell = Self::map_is_shell_for_claim(&self.map_seen);
        let skirmish_map_boundary_ok = !self.reached_ingame || !map_is_shell;
        let render_mesh_boundary_ok = !self.reached_ingame
            || (self.max_render_alive_objects > 0
                && self.max_render_item_count > 0
                && self.render_items_stable_ok
                && self.presentation_live_fallback_ok);
        let presentation_boundary_ok = !self.reached_ingame
            || (self.presentation_frame_ok
                && self.presentation_live_fallback_ok
                && self.max_shared_presentation_objects > 0);
        self.host_vertical_slice_ok = self.shell_wnd_ok
            && (self.main_menu_skirmish_wnd_ok
                || (!self.windowed_launch && self.main_menu_skirmish_latched))
            && self.skirmish_map_select_wnd_ok
            && self.skirmish_slot_config_wnd_ok
            && self.skirmish_rules_wnd_ok
            && self.skirmish_start_wnd_ok
            && self.reached_ingame
            && self.gameplay_cmd_ok
            && self.accepted.contains(SmokeCommand::Construct)
            && self.accepted.contains(SmokeCommand::Train)
            && self.executable_host_ok
            && presentation_boundary_ok
            && render_mesh_boundary_ok
            && skirmish_map_boundary_ok;
    }
}

impl Default for ExecutableSmokeResult {
    fn default() -> Self {
        Self {
            status: "not_run".into(),
            detail: String::new(),
            playable_claim: false,
            host_vertical_slice_ok: false,
            executable_host_ok: false,
            process_started: false,
            reached_menu: false,
            shell_wnd_ok: false,
            reached_ingame: false,
            gameplay_cmd_ok: false,
            accepted: BitFlags::empty(),
            physical_build_and_produce: false,
            combat_damage_ok: false,
            physical_gather_resources: false,
            physical_save_load_continue: false,
            presentation_frame_ok: false,
            presentation_live_fallback_ok: false,
            max_shared_presentation_objects: 0,
            live_frame_ok: false,
            present_capture_ok: false,
            window_visible: false,
            wnd_widget_tree_nav: false,
            interactive_gameplay: false,
            retail_sit_through_missing: Self::retail_sit_through_missing_flags(
                false, false, false, false, false,
            ),
            max_render_item_count: 0,
            max_render_alive_objects: 0,
            render_items_stable_ok: false,
            skirmish_menu_ok: false,
            skirmish_start_click_ok: false,
            skirmish_start_wnd_ok: false,
            main_menu_skirmish_wnd_ok: false,
            main_menu_skirmish_latched: false,
            skirmish_map_select_wnd_ok: false,
            skirmish_slot_config_wnd_ok: false,
            skirmish_rules_wnd_ok: false,
            frames_observed: 0,
            map_seen: "-".into(),
            exit_code: None,
            new_game_path: false,
            windowed_launch: false,
        }
    }
}
