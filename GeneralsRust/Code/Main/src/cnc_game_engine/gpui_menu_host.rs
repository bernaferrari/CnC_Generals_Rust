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
pub(in crate::cnc_game_engine) const GRID_KEYS: &[u8; 14] = b"qawsedrftgyhuj";
use play_options::PlayOptions;
use super::{CnCGameEngine, GameState};
use self::save_browser::gallery_map_label;
use crate::gpui_menu::options_style::{CAMERA_STYLE, OptionsArea, OptionsLayout, OptionsRow, OptionsSection};
use crate::gpui_menu::{score::ScoreSummary, skirmish::BattleHonor};
use crate::gpui_menu::{
    ChallengeCard, CreditLine, MapPreview, MenuAction, MenuChoice, MenuChoices, MenuControl, MenuScreen, MenuSlider, MenuText,
    MenuImage, MenuTextEdit, StartPosition,
};
use game_client::gui::ui_state::UiState;
use std::path::{Path, PathBuf};
use active_menu::active_menu;
use artwork::{
    MenuArtCache, crop_menu_artwork, decode_menu_page, map_thumbnail, save_map_path,
};

#[derive(Default)]
pub(super) struct GpuiMenuHost {
    pub(super) native_loading: Option<crate::gpui_menu::MenuScreen>,
    menu_artwork: MenuArtCache,
    pub(super) user_data_root: Option<PathBuf>,
    browser: save_browser::SaveBrowser,
    pub(super) restore: Option<restore::Restore>,
    pub(super) loading_video: loading_video::LoadingVideo,
    pub(crate) hud: hud::Hud,
    pub(crate) surface: surface::Surface,
    hud_art: hud::HudArt,
    damage: Option<hud::damage::Alert>,
    pub(super) alert_history: hud::damage::AlertHistory,
    pub(super) portrait_page: usize,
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

    pub(super) fn new(user_data_root: Option<&Path>) -> Self {
        Self {
            user_data_root: user_data_root.map(Path::to_path_buf),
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
    /// No page is ready yet. Keep showing the last one, so the battlefield
    /// does not flash through between two menus.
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
        // The loading screen replaces the lobby before the synchronous map load.
        let deployment = self
            .application
            .gpui_menu
            .as_ref()
            .and_then(|host| host.native_loading.clone());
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
                // The retail backdrop has baked-in empty frames. Use the shell logo above the GPUI map card.
                screen.shell_backdrop = None;
                info.battlefield = gallery_map_label(&self.control.game_client, map_name);
                if info.map.image.is_none()
                    && let Some(path) = save_map_path(map_name)
                {
                    info.map.image = menu.menu_artwork.map_thumbnail(&path,
                        &self.game_logic.services.world_services,
                        &self.application.application_assets);
                }
                // ShellGameLoadScreen has no map preview for replays.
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

    /// Every page handles its own actions. The first owner that recognizes
    /// one consumes it.
    pub(super) fn apply_gpui_menu_action(
        &mut self,
        layout: &str,
        action: &MenuAction,
        edits: &[MenuTextEdit],
    ) -> Result<(), String> {
        self.host.interactive_playability.note_menu_click(!self.host.headless);
        let _handled = self.handle_native_options(layout, action)?
            || self.handle_native_score(layout, action, edits)?
            || self.handle_native_skirmish(layout, action, edits)?
            || self.handle_native_replay(layout, action, edits)?
            || self.handle_save_action(layout, action, edits)?
            || self.handle_native_pause(layout, action)?
            || self.handle_native_action(layout, action)?;
        Ok(())
    }
}
