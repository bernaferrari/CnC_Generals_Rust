//! Projects the active menu into the native GPUI renderer.
mod hud;
mod loading_video;
pub(super) mod radar;
pub(crate) mod surface;
mod restore;
mod save_browser;
pub(super) mod play_options;
mod native_general;
mod native_options;
mod native_pause;
mod native_replay;
mod native_score;
mod native_skirmish;
pub(super) mod native_shell;
mod navigation;
mod lan;
#[cfg(feature = "network")]
mod direct;
mod startup;
mod active_menu;
mod artwork;
mod challenge;
use active_menu::RENDER_LIMIT;
use challenge::challenge_text;
mod controls;
mod screen_projection;
pub(in crate::cnc_game_engine) const GRID_KEYS: &[u8; 14] = b"qawsedrftgyhuj";
pub(in crate::cnc_game_engine) fn hud_input_available(manager: &WindowManager) -> bool {
    manager.modal_window().is_none() && manager.get_capture().is_none()
        && manager.get_grab_window().is_none()
}
pub(in crate::cnc_game_engine) fn grid_button_available(win: &GameWindow) -> bool {
    use game_client::gui::game_window::WindowState;
    win.is_enabled() && !win.is_hidden()
        && !win.get_status().intersects(WindowStatus::NO_INPUT | WindowStatus::NOT_READY)
        && !win.instance_data().state.contains(WindowState::DISABLED)
}
use play_options::PlayOptions;
use super::{CnCGameEngine, GameState};
use self::save_browser::gallery_map_label;
use crate::gpui_menu::options_style::{CAMERA_STYLE, OptionsArea, OptionsLayout, OptionsRow, OptionsSection};
use crate::gpui_menu::{menu_button::ButtonArtwork, score::ScoreSummary, skirmish::BattleHonor};
use crate::gpui_menu::{
    ChallengeCard, CreditLine, MapPreview, MenuAction, MenuChoice, MenuChoices, MenuControl, MenuScreen, MenuSlider, MenuText,
    MenuImage, MenuTextEdit, StartPosition,
};
use game_client::gui::gadgets::{ListBoxItemData, SelectionMode};
use game_client::gui::window_manager::WindowManager;
use game_client::gui::{GameWindow, WindowLayout, WindowStatus, WindowWidget};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use active_menu::active_menu;
use artwork::{
    MenuArtCache, crop_menu_artwork, decode_menu_page, map_thumbnail, save_map_path,
};
use challenge::{
    GENERAL_POSITION, fill_challenge_briefing, hover_challenge_general, project_challenge_roster,
};
use controls::{ControlProjection, collect_controls};
#[cfg(test)]
use controls::{capture_loading_window, loading_map_preview};
use screen_projection::{CAREER_STATS, project_screen, projects_layout};

#[derive(Default)]
pub(super) struct GpuiMenuHost {
    pub(super) classic_buttons: bool,
    pub(super) native_loading: Option<crate::gpui_menu::MenuScreen>,
    menu_artwork: MenuArtCache,
    pub(super) user_data_root: Option<PathBuf>,
    browser: save_browser::SaveBrowser,
    pub(super) restore: Option<restore::Restore>,
    pub(super) loading_video: loading_video::LoadingVideo,
    pub(crate) hud: hud::Hud,
    pub(crate) surface: surface::Surface,
    pub(super) hud_enabled: bool,
    hud_art: hud::HudArt,
    hud_scratch: hud::Hud,
    damage: Option<hud::damage::Alert>,
    pub(super) alert_history: hud::damage::AlertHistory,
    pub(super) portrait_page: usize,
    squad_pressed: bool,
    roster_layout: Option<hud::RosterLayout>,
    pub(super) projected_window: Option<game_client::gui::callbacks::ProjectedWindowSize>,
    pub(super) modern_camera: bool,
    pub(super) pending_modern_camera: bool,
    pub(super) tips_seen: u8,
    pub(super) freeze: bool,
    pub(super) fork_prompt: bool,
    pub(super) observer_roster: Option<game_client::gui::control_bar::control_bar_observer::NativeObserverRoster>,
    pub(super) transport_error: Option<String>,
    pub(super) replay_timeline: super::gpui_single_host::transport::ReplayTimeline,
    pub(super) session_epoch: Option<u64>,
    navigation: navigation::Navigation,
    replay_browser: Option<native_replay::Browser>,
    native_options: Option<native_options::Draft>,
    pause_prompt: Option<native_pause::Prompt>,
    skirmish: Option<native_skirmish::Setup>,
    score: Option<native_score::Report>,
    lan: lan::LanLobby,
    #[cfg(feature = "network")]
    pending_lan_error: Option<String>,
    #[cfg(feature = "network")]
    pub(super) deployment: Option<(crate::gpui_menu::lan::LanMap, Vec<(u8, String)>)>,
    play: PlayOptions,
    draft: PlayOptions,
    last_response: Option<(u64, crate::platform::MonotonicInstant, String)>,
    pub(super) requested_window_size: Option<(i32, i32)>,
    pub(super) prepared_map: Option<super::start_game::PreparedMap>,
    /// A menu is on screen and takes input.
    open: bool,
}

impl GpuiMenuHost {
    pub(super) fn read_play_options(&mut self, prefs: &game_engine::common::user_preferences::UserPreferences) {
        self.play = PlayOptions::read(prefs);
        self.draft = self.play.clone();
    }

    pub(super) fn play_value(&self, key: &str) -> i32 {
        self.play.value(key)
    }

    pub(super) fn mapped_letter(&self, key: &str) -> Option<&'static str> {
        self.play.mapped(key)
    }

    pub(super) fn screenshot_directory(&self) -> Option<PathBuf> {
        self.user_data_root.as_ref().map(|root| root.join("Screenshots"))
    }

    pub(super) fn new(user_data_root: Option<&Path>, hud: Option<&str>) -> Self {
        let classic_buttons = crate::gpui_menu::classic_style();
        Self {
            user_data_root: user_data_root.map(Path::to_path_buf),
            classic_buttons,
            hud_enabled: hud.map_or(!classic_buttons, |backend| backend == "gpui"),
            ..Self::default()
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn set_open(&mut self, open: bool) {
        self.open = open;
    }

    fn close(&mut self) {
        self.open = false;
    }
}

pub(super) enum MenuProjection {
    Active(MenuScreen),
    /// WND is mid-transition between shell menus (e.g. MainMenu -> OptionsMenu).
    /// Keep the GPUI window alive so the Winit window does not flash forward and back.
    Transitioning,
    Close,
}

impl CnCGameEngine {
    /// Project the current offline/pause menu directly for the in-process GPUI
    /// host without spawning a child process or capturing static screenshots.
    pub(super) fn project_gpui_menu(&mut self) -> MenuProjection {
        // The host projects menus at completed simulation boundaries. Keep
        // the existing overlay while the next tick is using world services.
        if self.game_logic.is_simulating() {
            return MenuProjection::Transitioning;
        }
        // Before the synchronous map load the old lobby can still appear
        // first in the root list. Project the newly initialized layout directly.
        let deployment = self
            .application
            .gpui_menu
            .as_ref()
            .and_then(|host| host.native_loading.clone())
            .or_else(|| {
                self.application
                    .gpui_menu
                    .as_ref()
                    .and_then(|host| host.prepared_map.as_ref())
                    .and(self.startup.active_load_screen)
                    .and_then(|kind| {
                        self.control
                            .game_client
                            .window_manager_owner_ref()
                            .with_manager_ref(|manager| {
                                let root =
                                    game_client::gui::load_screen::descriptor_for_kind(kind).root;
                                let layout =
                                    manager.find_window_by_name(root)?.borrow().get_layout()?;
                                project_screen(
                                    &layout.borrow(),
                                    None,
                                    GameState::Loading,
                                    manager,
                                    false,
                                    None,
                                )
                            })
                    })
            });
        let mut screen = match deployment
            .map(MenuProjection::Active)
            .unwrap_or_else(|| active_menu(self))
        {
            MenuProjection::Active(screen) => screen,
            MenuProjection::Transitioning => return MenuProjection::Transitioning,
            // The lobby is retired one tick before the resolved map exists.
            // Keep its last frame instead of exposing the cleared Metal view.
            MenuProjection::Close if self.transition.pending_match_start.is_some()
                && self.get_state() == GameState::Loading => return MenuProjection::Transitioning,
            MenuProjection::Close => {
                if let Some(menu) = self.application.gpui_menu.as_mut() {
                    menu.set_open(false);
                }
                return MenuProjection::Close;
            }
        };
        self.project_save_browser(&mut screen);
        if let Some(menu) = self.application.gpui_menu.as_mut() {
            menu.add_menu_artwork(
                &mut screen,
                &self.control.game_client,
                &self.game_logic.services.world_services,
                &self.application.application_assets,
            );
            let battlefield = menu.prepared_map.as_ref().map(|prepared| &prepared.map_name)
                .or_else(|| self.transition.pending_match_start.as_ref()
                    .filter(|pending| pending.request.mode == super::GameMode::Replay)
                    .map(|pending| &pending.request.map));
            if let Some(map_name) = battlefield
                && let Some(MenuControl::LoadingBriefing(info)) = screen.controls.iter_mut()
                    .find(|control| matches!(control, MenuControl::LoadingBriefing(_)))
            {
                // The retail backdrop has baked-in empty frames at the WND
                // coordinates. Use the shell logo above the GPUI map card.
                screen.shell_backdrop = None;
                info.battlefield = gallery_map_label(&self.control.game_client, map_name);
                if info.map.image.is_none()
                    && let Some(path) = save_map_path(map_name)
                {
                    info.map.image = menu.menu_artwork.map_thumbnail(&path,
                        &self.game_logic.services.world_services,
                        &self.application.application_assets);
                }
                // ShellGameLoadScreen has no WND map rectangle for replays.
                if (info.map.width == 0 || info.map.height == 0)
                    && let Some((width, height)) = info.map.image.as_ref().and_then(MenuImage::dimensions)
                {
                    info.map.width = width;
                    info.map.height = height;
                }
            }
            menu.set_open(true);
        }
        MenuProjection::Active(screen)
    }

    fn sync_order_button_draft(&mut self, right: bool) -> Result<(), String> {
        self.with_receiving_menu_effects(|effects| {
            game_client::gui::callbacks::menu_callbacks::set_order_button_draft(right, effects)
        })
    }

    pub(super) fn apply_gpui_menu_action(
        &mut self,
        layout: &str,
        mut action: MenuAction,
        edits: Vec<MenuTextEdit>,
    ) -> Result<(), String> {
        if self.handle_native_options(layout, &action)? {
            return Ok(());
        }
        if self.handle_native_score(layout, &action, &edits)? {
            return Ok(());
        }
        if self.handle_native_skirmish(layout, &action, &edits)? {
            return Ok(());
        }
        if self.handle_native_replay(layout, &action, &edits)? {
            return Ok(());
        }
        if self.handle_save_action(layout, &mut action, &edits)? {
            return Ok(());
        }
        if self.handle_native_pause(layout, &action)? {
            return Ok(());
        }
        if self.handle_native_action(layout, &action)? {
            return Ok(());
        }
        // Shell layouts survive world changes. Reinitializing a returning
        // layout (e.g. ScoreScreen -> Skirmish) must use the same name keys
        // as the shell tick that created its controls. Only live match
        // overlays need the simulation services for their callbacks.
        let services = (self.get_state() != GameState::Menu)
            .then(|| std::sync::Arc::clone(&self.game_logic.services.world_services));
        let commit_edits = |effects: &mut game_client::gui::game_window::WindowEventEffects<'_>| {
            edits.iter().all(|edit| {
                game_client::gui::game_window::set_named_menu_text(&edit.name, &edit.value, effects)
            })
        };
        // A GPUI-only choice cannot navigate. Avoid borrowing the legacy
        // input stack and rebuilding the entire screen for a draft change.
        if let MenuAction::Select { name, index } = &action
            && name.starts_with("GPUI:")
        {
            if layout != "optionsmenu.wnd" {
                return Ok(());
            }
            if !edits.is_empty() {
                let mut save_edits = || self.with_receiving_menu_effects(commit_edits);
                let committed = match services {
                    Some(services) => gamelogic::system::engine_stores::with_world_services(&services, save_edits),
                    None => save_edits(),
                }?;
                if !committed {
                    return Ok(());
                }
            }
            if let Some(host) = self.application.gpui_menu.as_mut() {
                let previous = host.pending_modern_camera;
                host.select_option(name, *index, &mut self.clock.render_limit.pending);
                if previous != host.pending_modern_camera {
                    // Only the order checkbox is shared with the legacy settings page.
                    let right = game_client::gui::callbacks::menu_callbacks::right_click_orders(
                        self.control.ui_manager.options_preferences_mut(), host.pending_modern_camera,
                    );
                    self.sync_order_button_draft(right)?;
                }
            }
            return Ok(());
        }
        let opening_save = matches!(layout, "saveload.wnd" | "popupsaveload.wnd")
            && matches!(&action, MenuAction::Press(name) if name.ends_with(":ButtonSave"));
        use game_client::gui::game_window::{MenuButtonRoute, menu_button_route};
        let mut reset_controls = false;
        let dispatch = || {
            let mut owner_action = None;
            let handled = self.with_receiving_menu_effects(|effects| {
                if !commit_edits(effects) {
                    return false;
                }
                match action {
                    MenuAction::Lan(_) => false,
                    MenuAction::DismissCredits => {
                        game_client::gui::callbacks::owned_credits_menu::dismiss_credits(effects)
                    }
                    MenuAction::Press(name) => {
                        if layout == "mainmenu.wnd" {
                            game_client::gui::reveal_main_menu_first_input_like_cpp(effects);
                        }
                        // Release the edits' manager borrow before native dispatch.
                        let route = menu_button_route(&name, effects);
                        if route != MenuButtonRoute::Gadget {
                            owner_action = Some((name, route));
                            return true;
                        }
                        game_client::gui::game_window::activate_named_menu_button(&name, effects)
                    }
                    MenuAction::ChallengeHover { name, entering } => {
                        layout == "challengemenu.wnd" && effects.with_manager(|manager, effects| {
                            hover_challenge_general(manager, effects, &name, entering)
                        })
                    }
                    MenuAction::RightPress(name) => {
                        game_client::gui::game_window::right_click_named_menu_button(&name, effects)
                    }
                    MenuAction::EditText => true,
                    MenuAction::RenameSave { .. } => false,
                    MenuAction::SubmitText(name) => {
                        game_client::gui::game_window::submit_named_menu_text(&name, effects)
                    }
                    MenuAction::SetSlider { name, value } => {
                        game_client::gui::game_window::set_named_menu_slider(&name, value, effects)
                    }
                    MenuAction::Select { name, index } => {
                        game_client::gui::game_window::select_named_menu_item(&name, index, effects)
                    }
                }
            })?;
            match owner_action {
                Some((name, route)) => {
                    let used = self.activate_gpui_owner_button(&name)?;
                    if used {
                        match route {
                            MenuButtonRoute::AcceptOptions => self.accept_gameplay_options()?,
                            MenuButtonRoute::ResetOptions => {
                                self.clock.render_limit.pending = super::render_limit::DEFAULT_RATE;
                                if let Some(host) = self.application.gpui_menu.as_mut() {
                                    reset_controls = true;
                                    host.pending_modern_camera = true;
                                    host.draft = PlayOptions::default();
                                }
                            }
                            MenuButtonRoute::CancelOptions | MenuButtonRoute::OpenOptions => {
                                self.clock.render_limit.cancel();
                                if let Some(host) = self.application.gpui_menu.as_mut() {
                                    host.pending_modern_camera = host.modern_camera;
                                    host.draft = host.play.clone();
                                }
                            }
                            _ => {}
                        }
                    }
                    Ok::<bool, String>(used)
                }
                None => Ok(handled),
            }
        };
        match services {
            Some(services) => gamelogic::system::engine_stores::with_world_services(&services, dispatch),
            None => dispatch(),
        }?;
        if reset_controls {
            self.sync_order_button_draft(true)?;
        }
        let projection = active_menu(self);
        // The WND callback can leave its design-time "Entry" value when
        // no campaign manager is attached. Seed the actual edit gadget once
        // on opening so accepting without typing saves the displayed name.
        if opening_save && let MenuProjection::Active(screen) = &projection
            && let Some(field) = screen.controls.iter().find_map(|control| match control {
                MenuControl::Text(field) if field.name.ends_with(":EntryDesc")
                    && field.value == "Entry" => Some(field),
                _ => None,
            })
        {
            let description = gallery_map_label(&self.control.game_client, &self.presentation_or_boot_map_name());
            let value = if description.is_empty() || description.len() > field.max_bytes {
                "Saved Game"
            } else {
                description.as_str()
            };
            self.with_receiving_menu_effects(|effects| {
                game_client::gui::game_window::set_named_menu_text(&field.name, value, effects)
            })?;
        }
        if matches!(projection, MenuProjection::Close)
            && let Some(menu) = self.application.gpui_menu.as_mut()
        {
            menu.close();
        }
        Ok(())
    }

}

#[cfg(test)]
mod layout_inventory;
