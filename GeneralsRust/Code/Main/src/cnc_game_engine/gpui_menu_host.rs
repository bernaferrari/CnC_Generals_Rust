//! Projects the active menu into the native GPUI renderer.
mod hud;
mod loading_video;
pub(super) mod radar;
pub(crate) mod surface;
mod restore;
mod save_browser;
mod play_options;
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
    MenuTextEdit, MenuWindow, StartPosition,
};
use game_client::gui::gadgets::{ListBoxItemData, SelectionMode};
use game_client::gui::window_manager::WindowManager;
use game_client::gui::{GameWindow, WindowLayout, WindowStatus, WindowWidget};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

struct ShellBackdrop {
    directory: tempfile::TempDir,
    capture_requested: bool,
    logo: Option<PathBuf>,
}

impl ShellBackdrop {
    fn path(&self) -> PathBuf {
        self.directory.path().join("shell.png")
    }
}

fn write_menu_artwork(
    source: &game_client::display::image::Image,
    assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
    destination: &Path,
    resolve_image: impl FnOnce(&str) -> Option<image::DynamicImage>,
) -> bool {
    let decoded;
    let page = if let Some(image) = source.get_image_data() {
        image
    } else {
        let Some(image) = resolve_image(source.get_filename())
            .or_else(|| decode_menu_page(source.get_filename(), assets)) else { return false };
        decoded = image;
        &decoded
    };
    crop_menu_artwork(source, page).is_some_and(|image| image.save(destination).is_ok())
}

fn decode_menu_page(
    filename: &str,
    assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
) -> Option<image::DynamicImage> {
    use image::ImageFormat;
    let filename = filename.replace('\\', "/");
    let stem = Path::new(&filename).file_stem()?.to_str()?;
    let mut assets = assets.lock().ok()?;
    // Localized Zero Hour textures (e.g. Zero Hour logo and lobby icons
    // in EnglishZH.big) live under Data/English/Art/Textures/ and must
    // win over base-game Art/Textures/ fallbacks.
    [
        (format!("Data/English/Art/Textures/{stem}.tga"), ImageFormat::Tga),
        (format!("Data/English/Art/Textures/{stem}.dds"), ImageFormat::Dds),
        (format!("Art/Textures/{stem}.dds"), ImageFormat::Dds),
        (format!("Art/Textures/{stem}.tga"), ImageFormat::Tga),
    ]
    .into_iter()
    .find_map(|(path, format)| {
        let bytes = assets.archive_file_system_mut().open_file_sync(&path).ok()?;
        image::load_from_memory_with_format(&bytes, format).ok()
    })
}

fn crop_menu_artwork(
    source: &game_client::display::image::Image,
    page: &image::DynamicImage,
) -> Option<image::DynamicImage> {
    use game_client::display::image::ImageStatus;
    use image::GenericImageView;
    let (width, height) = page.dimensions();
    let uv = source.get_uv();
    if !(0.0..=1.0).contains(&uv.min.x)
        || !(uv.min.x..=1.0).contains(&uv.max.x)
        || !(0.0..=1.0).contains(&uv.min.y)
        || !(uv.min.y..=1.0).contains(&uv.max.y)
    {
        return None;
    }
    let left = (uv.min.x * width as f32).round() as u32;
    let right = (uv.max.x * width as f32).round() as u32;
    let top = (uv.min.y * height as f32).round() as u32;
    let bottom = (uv.max.y * height as f32).round() as u32;
    if left >= right || top >= bottom {
        return None;
    }
    let image = page.crop_imm(left, top, right - left, bottom - top);
    let image = if source.has_status(ImageStatus::ROTATED_90_CLOCKWISE) {
        image.rotate270()
    } else {
        image
    };
    Some(image)
}

/// The original MapUtil uses a sibling TGA, including maps mounted in BIGs.
/// Preserve the virtual path from the list instead of guessing from translated labels.
fn export_map_thumbnail(
    map_path: &str,
    world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
    assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
    destination: PathBuf,
) -> Option<PathBuf> {
    map_thumbnail(map_path, world, assets)?.save(&destination).ok()?;
    Some(destination)
}

fn save_map_path(source: &str) -> Option<String> {
    let path = source.replace('\\', "/");
    let path = if !path.contains('/') {
        let stem = path.strip_suffix(".map").unwrap_or(&path);
        format!("Maps/{stem}/{stem}.map")
    } else {
        path
    };
    // Recorder headers store the map directory without the repeated filename.
    let path = match path.split_once('/') {
        Some((root, dir)) if root.eq_ignore_ascii_case("Maps") && !dir.is_empty()
            && !dir.contains(['/', '.']) => format!("{root}/{dir}/{dir}.map"),
        _ => path,
    };
    let mut parts = path.split('/');
    (parts.next()?.eq_ignore_ascii_case("Maps")
        && parts.all(|s| !matches!(s, "" | "." | ".."))
        && path.to_ascii_lowercase().ends_with(".map")).then_some(path)
}

fn map_thumbnail(
    map_path: &str,
    world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
    assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
) -> Option<image::DynamicImage> {
    let preview = PathBuf::from(map_path.replace('\\', "/")).with_extension("tga");
    let filename = preview.to_str()?;
    let bytes = assets.lock().ok()?.archive_file_system_mut().open_file_sync(filename).ok();
    let image = bytes.as_deref()
        .and_then(|data| image::load_from_memory_with_format(data, image::ImageFormat::Tga).ok())
        .or_else(|| gamelogic::system::engine_stores::with_world_services(world, || {
            game_client::display::image::load_image_from_engine_filesystem(filename).ok()
        }))?;
    // Retail maps use 128px images. Bound the exported size of custom artwork.
    let thumbnail = if image.width().max(image.height()) > 384 {
        image.thumbnail(384, 384)
    } else {
        image
    };
    Some(thumbnail)
}

fn compose_button_strip(
    prefix: &str,
    directory: &Path,
    export: &mut impl FnMut(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    use image::{RgbaImage, imageops};
    let mut middle = image::open(export(&format!("{prefix}-Middle"))?).ok()?.into_rgba8();
    let width = middle.width();
    if width == 0 {
        return None;
    }
    // The WND renderer samples each center tile separately, softening its seam.
    // Preserve the seam when GPUI draws the whole strip as a single texture.
    for y in 0..middle.height() {
        let edge = middle.get_pixel_mut(width - 1, y);
        edge[3] = (u16::from(edge[3]) * 3 / 4) as u8;
    }
    let tiles = 180_u32.div_ceil(width);
    let mut strip = RgbaImage::new(tiles * width, middle.height());
    for index in 0..tiles {
        imageops::overlay(&mut strip, &middle, i64::from(index * width), 0);
    }
    let path = directory.join(format!("{prefix}.png"));
    strip.save(&path).ok()?;
    Some(path)
}

struct MenuArtCache {
    directory: tempfile::TempDir,
    images: BTreeMap<(String, bool), Option<PathBuf>>,
    buttons: Option<ButtonArtwork>,
}

fn export_image(
    directory: &tempfile::TempDir,
    images: &mut BTreeMap<(String, bool), Option<PathBuf>>,
    client: &game_client::core::GameClient,
    world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
    assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
    user_data_root: Option<&Path>,
    name: &str,
    use_legacy_images: bool,
) -> Option<PathBuf> {
    let index = images.len();
    images
        .entry((name.to_owned(), use_legacy_images))
        .or_insert_with(|| {
            // A retried miss frees a slot in the count; never reuse a file.
            let path = (index..)
                .map(|index| directory.path().join(format!("{index}.png")))
                .find(|path| !path.exists())
                .unwrap_or_default();
            let write = |image: &game_client::display::image::Image| {
                write_menu_artwork(image, assets, &path, |filename| {
                    gamelogic::system::engine_stores::with_world_services(world, || {
                        game_client::display::image::load_image_from_engine_filesystem(filename)
                            .ok()
                    })
                })
            };
            if !use_legacy_images
                && let Some(image) = client.receiving_ui_image(name)
                && write(image)
            {
                return Some(path);
            }
            let collection = world.client_image_collection().lock().ok()
                .and_then(|slot| slot.clone());
            if let Some(collection) = collection.as_ref().and_then(|collection| {
                collection.downcast_ref::<parking_lot::RwLock<
                    game_client::display::image::ImageCollection,
                >>()
            }) && let Some(image) = collection.read().find_image_by_name(name)
                && write(image)
            {
                return Some(path);
            }
            if use_legacy_images
                && let Some(image) = client.receiving_ui_image(name)
                && write(image)
            {
                return Some(path);
            }
            // Map previews are copied into the receiving profile by MapUtil.
            if name.contains(['/', '\\', ':']) {
                return None;
            }
            let preview = user_data_root?.join("MapPreviews")
                .join(format!("{name}.tga"));
            image::open(preview).ok()?.save(&path).ok()?;
            Some(path)
        })
        .clone()
}

#[derive(Default)]
pub(super) struct GpuiMenuHost {
    window: Option<MenuWindow>,
    pub(super) classic_buttons: bool,
    pub(super) native_loading: Option<crate::gpui_menu::MenuScreen>,
    game_window_hidden: bool,
    unavailable: bool,
    shell_backdrop: Option<ShellBackdrop>,
    menu_artwork: Option<MenuArtCache>,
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
    /// True when GPUI owns the single application window and composites menus
    /// directly in-process over the live 3D `wgpu` subview (no child process).
    pub(super) in_process_mode: bool,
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
    last_response: Option<(u64, std::time::Instant, String)>,
    pub(super) requested_window_size: Option<(i32, i32)>,
    pub(super) prepared_map: Option<super::start_game::PreparedMap>,
    /// True while an in-process GPUI menu overlay is currently visible.
    in_process_overlay_active: bool,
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
            classic_buttons: crate::gpui_menu::classic_style(),
            ..Self::default()
        }
    }

    pub(super) fn new_in_process(user_data_root: Option<&Path>, hud: Option<&str>) -> Self {
        let mut host = Self::new(user_data_root);
        host.in_process_mode = true;
        host.hud_enabled = hud.map_or(!host.classic_buttons, |backend| backend == "gpui");
        host
    }

    pub fn is_open(&self) -> bool {
        self.window.is_some() || self.in_process_overlay_active
    }

    pub(super) fn renders_in_process_overlay(&self) -> bool {
        self.in_process_mode && self.in_process_overlay_active
    }

    pub(super) fn set_in_process_overlay_active(&mut self, active: bool) {
        if self.in_process_mode {
            self.in_process_overlay_active = active;
        }
    }

    pub(super) fn owns_input(&self) -> bool {
        self.window.as_ref().is_some_and(MenuWindow::is_presented)
            || self.renders_in_process_overlay()
    }

    fn add_shell_backdrop(
        &mut self,
        screen: &mut MenuScreen,
        artwork: Option<&game_client::display::image::Image>,
        world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
        assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
    ) {
        let scene = screen.uses_shell_scene() || screen.uses_skirmish_layout();
        if self.unavailable
            || screen.layout == "scorescreen.wnd"
        {
            return;
        }
        if scene && self.shell_backdrop.is_none()
            && let Ok(directory) = tempfile::Builder::new().prefix("generals-gpui-").tempdir()
        {
            let logo = artwork.and_then(|image| {
                let path = directory.path().join("logo.png");
                write_menu_artwork(image, assets, &path, |filename| {
                    gamelogic::system::engine_stores::with_world_services(world, || {
                        game_client::display::image::load_image_from_engine_filesystem(filename)
                            .ok()
                    })
                })
                .then_some(path)
            });
            self.shell_backdrop = Some(ShellBackdrop {
                directory,
                capture_requested: false,
                logo,
            });
        }
        // In single-process GPUI mode the live 3D WGPU view renders directly
        // behind GPUI's transparent layer, so we skip the static shell.png
        // screenshot while still exporting the Zero Hour logo artwork.
        if !self.in_process_mode && screen.shell_backdrop.is_none() {
            screen.shell_backdrop = self.shell_backdrop.as_ref().map(ShellBackdrop::path);
        }
        screen.shell_logo = self.shell_backdrop.as_ref().and_then(|scene| scene.logo.clone());
    }

    fn ensure_art_cache(&mut self) {
        if self.menu_artwork.is_none()
            && let Ok(directory) = tempfile::Builder::new().prefix("generals-gpui-art-").tempdir()
        {
            self.menu_artwork = Some(MenuArtCache {
                directory,
                images: BTreeMap::new(),
                buttons: None,
            });
        }
    }

    fn add_menu_artwork(
        &mut self,
        screen: &mut MenuScreen,
        client: &game_client::core::GameClient,
        world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
        assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
    ) {
        let campaigns = !self.classic_buttons && screen.controls.iter().any(|control| {
            matches!(control, MenuControl::Action { action: MenuAction::Press(name), .. }
                if campaign_side(name).is_some())
        });
        // Only export the faction insignia when their rows are visible.
        let styled_buttons = self.classic_buttons && (screen.uses_shell_scene()
            || screen.uses_skirmish_layout() || screen.layout == "scorescreen.wnd");
        if !campaigns && !styled_buttons && screen.save_mode.is_none() && !screen.uses_skirmish_layout() && !screen.controls.iter().any(|control| {
            matches!(
                control,
                MenuControl::ScoreSummary(_)
                    | MenuControl::LoadingBriefing(_)
                    | MenuControl::ChallengeRoster(_)
                    | MenuControl::MapPreview(_)
                    | MenuControl::BattleHonors(_)
            ) || matches!(
                control,
                MenuControl::Choices(choices)
                    if choices.items.iter().any(|item| item.icon_name.is_some())
            )
        }) {
            return;
        }
        self.ensure_art_cache();
        let Some(MenuArtCache { directory, images, buttons }) = &mut self.menu_artwork else { return };
        // Native setup supplies its selected catalog path directly. Share the
        // gallery cache instead of registering a temporary WND preview image.
        for control in &mut screen.controls {
            if let MenuControl::MapPreview(preview) = control
                && let Some(path) = preview.image_name.as_ref().filter(|s| s.to_ascii_lowercase().ends_with(".map"))
            {
                let dest = directory.path().join(format!("{}.png", images.len()));
                preview.image = images.entry((path.clone(), false))
                    .or_insert_with(|| export_map_thumbnail(path, world, assets, dest)).clone();
            }
        }
        if screen.layout == "skirmishmapselectmenu.wnd" && !self.classic_buttons {
            // Populate the first rows immediately, then more with each projection.
            // Cache misses as well as successes so missing custom artwork costs one lookup.
            let mut remaining = 6;
            for control in &mut screen.controls {
                let MenuControl::MapTile { map_path, image, .. } = control else { continue };
                let key = (map_path.clone(), false);
                if let Some(cached) = images.get(&key) {
                    image.clone_from(cached);
                } else if remaining > 0 {
                    remaining -= 1;
                    let path = directory.path().join(format!("{}.png", images.len()));
                    *image = export_map_thumbnail(map_path, world, assets, path);
                    images.insert(key, image.clone());
                }
            }
        }
        // Saves predating battlefield captures retain their original map preview.
        // Use only paths from the receiving game's inventory, never UI text.
        if screen.save_mode.is_some() {
            let mut remaining = 6;
            for preview in screen.current_save.iter_mut().chain(screen.controls.iter_mut().filter_map(|c| {
                if let MenuControl::SaveRow { preview, .. } = c { Some(preview) } else { None }
            })) {
                if preview.image.is_some() { continue; }
                let Some(path) = save_map_path(&preview.map_source) else { continue; };
                let key = (path.clone(), false);
                if let Some(cached) = images.get(&key) {
                    preview.image.clone_from(cached);
                } else if remaining > 0 {
                    remaining -= 1;
                    let dest = directory.path().join(format!("{}.png", images.len()));
                    preview.image = export_map_thumbnail(&path, world, assets, dest);
                    images.insert(key, preview.image.clone());
                }
            }
        }
        // The insignia can be asked for before the image collection loads.
        // Forget a miss so the next frame retries instead of keeping the
        // plain flag icon for the whole session.
        if campaigns {
            for side in ["USA", "GLA", "China"] {
                if let Some(icon) = save_browser::emblem(side)
                    && images.get(&(icon.to_owned(), false)).is_some_and(Option::is_none)
                {
                    images.remove(&(icon.to_owned(), false));
                }
            }
        }
        let mut export = |name: &str, legacy: bool| {
            export_image(directory, images, client, world, assets, self.user_data_root.as_deref(), name, legacy)
        };
        if campaigns {
            for control in &screen.controls {
                if let MenuControl::Action { action: MenuAction::Press(name), .. } = control
                    && let Some((button, side)) = campaign_side(name)
                    && let Some(icon) = save_browser::emblem(side)
                    && let Some(path) = export(icon, false)
                {
                    screen.campaign_emblems.insert(button.to_owned(), path);
                }
            }
        }
        if let Some(preview) = screen.current_save.as_mut() {
            preview.emblem = save_browser::emblem(&preview.faction).and_then(|name| export(name, false));
        }
        if styled_buttons {
            let mut export_button = |name: &str| export(name, false);
            if buttons.is_none()
                && let Some(normal) = compose_button_strip("Buttons", directory.path(), &mut export_button)
            {
                *buttons = Some(ButtonArtwork {
                    normal,
                    highlighted: compose_button_strip("Buttons-HiLite", directory.path(), &mut export_button),
                    pressed: compose_button_strip("Buttons-Pushed", directory.path(), &mut export_button),
                    disabled: compose_button_strip("Buttons-Disabled", directory.path(), &mut export_button),
                });
            }
            screen.button_art = buttons.clone();
        }
        if screen.uses_skirmish_layout() {
            screen.frame_art = export("MainMenuRuler", false);
        }
        for control in &mut screen.controls {
            match control {
                MenuControl::SaveRow { preview, .. } => {
                    preview.emblem = save_browser::emblem(&preview.faction).and_then(|name| export(name, false));
                }
                MenuControl::LoadingBriefing(briefing) => {
                    briefing.map.image = briefing.map.image_name.as_deref().and_then(|name| export(name, false));
                    for art in std::iter::once(&mut briefing.background)
                        .chain(briefing.commanders.iter_mut().map(|persona| &mut persona.portrait))
                    {
                        art.path = art.name.as_deref().and_then(|name| export(name, false));
                    }
                    if let Some(path) = &briefing.background.path {
                        screen.shell_backdrop = Some(path.clone());
                    }
                }
                MenuControl::ChallengeRoster(cards) => {
                    for card in cards {
                        card.image = card.portraits.iter().find_map(|name| export(name, false));
                    }
                }
                MenuControl::ScoreSummary(score) => score.resolve_artwork(|name| export(name, false)),
                MenuControl::BattleHonors(honors) => {
                    for honor in honors {
                        honor.image = export(&honor.image_name, true);
                    }
                }
                MenuControl::Choices(choices) => {
                    for choice in &mut choices.items {
                        choice.icon = choice.icon_name.as_deref().and_then(|name| export(name, false));
                    }
                }
                MenuControl::MapPreview(preview) if preview.image.is_none() => {
                    preview.image = preview.image_name.as_deref().and_then(|name| export(name, false));
                }
                _ => {}
            }
        }
    }

    pub(super) fn take_shell_backdrop_capture(&mut self) -> Option<PathBuf> {
        if self.in_process_mode || !self.owns_input() {
            return None;
        }
        let backdrop = self.shell_backdrop.as_mut()?;
        if std::mem::replace(&mut backdrop.capture_requested, true) {
            return None;
        }
        Some(backdrop.path())
    }

    fn poll(
        &mut self,
        window: &super::HostWindow,
        screen: &MenuScreen,
    ) -> Option<(MenuAction, Vec<MenuTextEdit>)> {
        if self.unavailable || self.in_process_mode {
            return None;
        }
        let result = (|| -> std::io::Result<_> {
            if self.window.is_none() {
                self.window = Some(MenuWindow::open()?);
            }
            let menu = self.window.as_mut().expect("menu window initialized");
            menu.publish(screen)?;
            let input = menu.receive(screen)?;
            if menu.is_presented() && !self.game_window_hidden {
                // Wayland compositors may keep this window visible. The menu
                // still owns input until its renderer closes or fails.
                window.set_visible(false);
                self.game_window_hidden = true;
            }
            Ok(input)
        })();
        match result {
            Ok(input) => input,
            Err(error) => {
                self.close(window);
                self.unavailable = true;
                log::warn!("GPUI menu returned to WND: {error}");
                None
            }
        }
    }

    pub fn show_map_loading(
        &mut self,
        window: &super::HostWindow,
        windows: &game_client::gui::window_manager::WindowManagerOwner,
        kind: game_client::gui::load_screen::LoadScreenKind,
    ) {
        if self.in_process_mode {
            return;
        }
        use game_client::gui::load_screen::descriptor_for_kind;
        let screen = windows.with_manager_ref(|manager| {
            let root = manager.find_window_by_name(descriptor_for_kind(kind).root)?;
            let layout = root.borrow().get_layout()?;
            let layout = layout.borrow();
            project_screen(&layout, None, GameState::Loading, manager, false, None)
        });
        if let Some(mut screen) = screen {
            screen.shell_backdrop = self.shell_backdrop.as_ref().map(ShellBackdrop::path);
            self.poll(window, &screen);
        }
    }

    fn close(&mut self, window: &super::HostWindow) {
        self.window = None;
        self.in_process_overlay_active = false;
        self.shell_backdrop = None;
        if std::mem::take(&mut self.game_window_hidden) {
            window.set_visible(true);
            window.focus_window();
        }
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
    pub(super) fn project_in_process_gpui_menu(&mut self) -> MenuProjection {
        // Before the synchronous map load the old lobby can still appear
        // first in the root list. Project the newly initialized layout directly.
        let deployment = self.gpui_menu.as_ref().and_then(|host| host.native_loading.clone()).or_else(|| {
            self.gpui_menu.as_ref().and_then(|host| host.prepared_map.as_ref())
            .and_then(|_| self.active_load_screen)
            .and_then(|kind| self.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
                let root = game_client::gui::load_screen::descriptor_for_kind(kind).root;
                let layout = manager.find_window_by_name(root)?.borrow().get_layout()?;
                project_screen(&layout.borrow(), None, GameState::Loading, manager, false, None)
            }))
        });
        let mut screen = match deployment.map(MenuProjection::Active).unwrap_or_else(|| active_menu(self)) {
            MenuProjection::Active(screen) => screen,
            MenuProjection::Transitioning => return MenuProjection::Transitioning,
            // The lobby is retired one tick before the resolved map exists.
            // Keep its last frame instead of exposing the cleared Metal view.
            MenuProjection::Close if self.pending_match_start.is_some()
                && self.get_state() == GameState::Loading => return MenuProjection::Transitioning,
            MenuProjection::Close => {
                if let Some(menu) = self.gpui_menu.as_mut() {
                    menu.set_in_process_overlay_active(false);
                }
                return MenuProjection::Close;
            }
        };
        self.project_save_browser(&mut screen);
        if let Some(menu) = self.gpui_menu.as_mut() {
            let logo = self.game_client.receiving_ui_image("GeneralsLogo");
            menu.add_shell_backdrop(
                &mut screen,
                logo,
                &self.game_logic.world_services,
                &self.application_assets,
            );
            menu.add_menu_artwork(
                &mut screen,
                &mut self.game_client,
                &self.game_logic.world_services,
                &self.application_assets,
            );
            let battlefield = menu.prepared_map.as_ref().map(|prepared| &prepared.map_name)
                .or_else(|| self.pending_match_start.as_ref()
                    .filter(|pending| pending.request.mode == super::GameMode::Replay)
                    .map(|pending| &pending.request.map));
            if let Some(map_name) = battlefield
                && let Some(MenuControl::LoadingBriefing(info)) = screen.controls.iter_mut()
                    .find(|control| matches!(control, MenuControl::LoadingBriefing(_)))
            {
                // The retail backdrop has baked-in empty frames at the WND
                // coordinates. Use the shell logo above the GPUI map card.
                screen.shell_backdrop = None;
                info.battlefield = gallery_map_label(&self.game_client, map_name);
                if info.map.image.is_none()
                    && let Some(path) = save_map_path(map_name)
                    && let Some(cache) = menu.menu_artwork.as_mut()
                {
                    let dest = cache.directory.path().join(format!("{}.png", cache.images.len()));
                    info.map.image = cache.images.entry((path.clone(), false)).or_insert_with(|| {
                        export_map_thumbnail(&path, &self.game_logic.world_services,
                            &self.application_assets, dest)
                    }).clone();
                }
                // ShellGameLoadScreen has no WND map rectangle for replays.
                if (info.map.width == 0 || info.map.height == 0)
                    && let Some(path) = &info.map.image
                    && let Ok((width, height)) = image::image_dimensions(path)
                {
                    info.map.width = width;
                    info.map.height = height;
                }
            }
            menu.set_in_process_overlay_active(true);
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
            .then(|| std::sync::Arc::clone(&self.game_logic.world_services));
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
            if let Some(host) = self.gpui_menu.as_mut() {
                let previous = host.pending_modern_camera;
                host.select_option(name, *index, &mut self.render_limit.pending);
                if previous != host.pending_modern_camera {
                    // Only the order checkbox is shared with the legacy settings page.
                    let right = game_client::gui::callbacks::menu_callbacks::right_click_orders(
                        self.ui_manager.options_preferences_mut(), host.pending_modern_camera,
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
                                self.render_limit.pending = super::render_limit::DEFAULT_RATE;
                                if let Some(host) = self.gpui_menu.as_mut() {
                                    reset_controls = host.in_process_mode;
                                    host.pending_modern_camera = true;
                                    host.draft = PlayOptions::default();
                                }
                            }
                            MenuButtonRoute::CancelOptions | MenuButtonRoute::OpenOptions => {
                                self.render_limit.cancel();
                                if let Some(host) = self.gpui_menu.as_mut() {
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
            let description = gallery_map_label(&self.game_client, &self.presentation_or_boot_map_name());
            let value = if description.is_empty() || description.len() > field.max_bytes {
                "Saved Game"
            } else {
                description.as_str()
            };
            self.with_receiving_menu_effects(|effects| {
                game_client::gui::game_window::set_named_menu_text(&field.name, value, effects)
            })?;
        }
        if matches!(projection, MenuProjection::Close) {
            if let Some(menu) = self.gpui_menu.as_mut() {
                menu.close(&self.window);
            }
        }
        Ok(())
    }

    pub(super) fn tick_gpui_menu(&mut self) -> Result<(), String> {
        if self.gpui_menu.is_none() {
            return Ok(());
        }
        if self.gpui_menu.as_ref().is_some_and(|menu| menu.in_process_mode) {
            return Ok(());
        }
        let mut screen = match active_menu(self) {
            MenuProjection::Active(screen) => screen,
            MenuProjection::Transitioning => return Ok(()),
            MenuProjection::Close => {
                if let Some(menu) = self.gpui_menu.as_mut() {
                    menu.close(&self.window);
                }
                return Ok(());
            }
        };
        self.project_save_browser(&mut screen);
        let input = self
            .gpui_menu
            .as_mut()
            .and_then(|menu| {
                let logo = self.game_client.receiving_ui_image("GeneralsLogo");
                menu.add_shell_backdrop(
                    &mut screen,
                    logo,
                    &self.game_logic.world_services,
                    &self.application_assets,
                );
                menu.add_menu_artwork(
                    &mut screen, &mut self.game_client, &self.game_logic.world_services,
                    &self.application_assets,
                );
                menu.poll(&self.window, &screen)
            });
        if let Some((action, edits)) = input {
            self.apply_gpui_menu_action(&screen.layout, action, edits)?;
        }
        Ok(())
    }
}

fn active_menu(engine: &CnCGameEngine) -> MenuProjection {
    let state = engine.get_state();
    if !matches!(
        state,
        GameState::Menu
            | GameState::Loading
            | GameState::InGame
            | GameState::Paused
            | GameState::Victory
            | GameState::Defeat
    ) {
        return MenuProjection::Close;
    }
    let gallery = engine.gpui_menu.as_ref().is_some_and(|host| !host.classic_buttons);
    if engine.gpui_menu.as_ref().is_some_and(|host| host.score.is_some()) {
        return engine.native_score_screen().map(MenuProjection::Active)
            .unwrap_or(MenuProjection::Transitioning);
    }
    let catalog = engine.game_client.challenge_generals();
    let result = engine
        .game_client
        .window_manager_owner_ref()
        .with_manager_ref(|manager| {
            if let Some(modal) = manager.modal_window() {
                let modal = modal.borrow();
                let Some(layout) = modal.get_layout() else {
                    return MenuProjection::Close;
                };
                return match project_screen(&layout.borrow(), Some(&modal), state, manager, gallery, Some(catalog)) {
                    Some(screen) => MenuProjection::Active(screen),
                    None => MenuProjection::Close,
                };
            }
            for root in manager.get_window_list() {
                let layout = {
                    let root = root.borrow();
                    if root.is_hidden() {
                        continue;
                    }
                    root.get_layout()
                };
                let Some(layout) = layout else {
                    continue;
                };
                let layout = layout.borrow();
                if !layout.is_hidden()
                    && layout
                        .get_filename()
                        .rsplit(['/', '\\'])
                        .nth(1)
                        .is_some_and(|dir| dir.eq_ignore_ascii_case("menus"))
                {
                    return match project_screen(&layout, None, state, manager, gallery, Some(catalog)) {
                        Some(mut screen) => {
                            if gallery && screen.layout == "skirmishgameoptionsmenu.wnd" {
                                use game_client::gui::callbacks::skirmish_game_options_menu::skirmish_capacity_warning;
                                screen.capacity_warning = skirmish_capacity_warning(
                                    engine.game_client.window_manager_owner_ref(), manager,
                                );
                            }
                            MenuProjection::Active(screen)
                        },
                        // ChallengeMenu.cpp hides GadgetParent for the first two
                        // ticks. Keep the outgoing frame until its cards are ready.
                        None if state == GameState::Menu && matches!(
                            layout.get_filename().rsplit(['/', '\\']).next()
                                .unwrap_or_default().to_ascii_lowercase().as_str(),
                            "challengemenu.wnd" | "mainmenu.wnd" | "singleplayermenu.wnd"
                        ) => MenuProjection::Transitioning,
                        None => MenuProjection::Close,
                    };
                }
            }
            // No visible menu layout right now. While still in Menu/Loading, WND
            // is transitioning between menus (e.g. MainMenu -> OptionsMenu), so
            // keep the GPUI window open instead of flashing Winit back in.
            if matches!(state, GameState::Menu | GameState::Loading) {
                MenuProjection::Transitioning
            } else {
                MenuProjection::Close
            }
        });
    // QuitFull reveals its buttons on separate frames. Wait for the
    // authored entrance before replacing the battlefield with the complete
    // pause card, so its height and keyboard targets never jump mid-click.
    if gallery && matches!(&result, MenuProjection::Active(screen)
        if matches!(screen.layout.as_str(), "quitmenu.wnd" | "quitnosave.wnd"))
        && engine.game_client.window_manager_owner_ref()
            .with_manager_ref(|manager| !manager.transitions_finished())
    {
        return MenuProjection::Transitioning;
    }
    let mut result = if matches!(result, MenuProjection::Transitioning) {
        engine.native_page().unwrap_or(result)
    } else {
        result
    };
    if let Some(screen) = engine.native_pause_screen().or_else(|| engine.native_mission_notice()) {
        result = MenuProjection::Active(screen);
    }
    if let Some(screen) = engine.native_options_screen() {
        result = MenuProjection::Active(screen);
    }
    if let MenuProjection::Active(screen) = &mut result
        && screen.layout == "challengeloadscreen.wnd"
        && let Some(pending) = &engine.pending_match_start
        && let Some(briefing) = screen.controls.iter_mut().find_map(|control| match control {
            MenuControl::LoadingBriefing(info) => Some(info),
            _ => None,
        })
    {
        let campaign = engine.game_client.campaign_manager();
        let current = campaign.get_current_campaign().filter(|c| c.is_challenge_campaign());
        if pending.request.is_challenge_session || current.is_some() {
            engine.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
                fill_challenge_briefing(
                    briefing,
                    manager,
                    catalog,
                    current.map(|c| c.name.as_str()),
                    pending.request.player_template.as_ref().map(|template| template.template_name.as_str()),
                    current.and_then(|_| campaign.get_current_mission()).map(|m| m.general_name.as_str()),
                );
            });
        }
    }
    if let MenuProjection::Active(screen) = &mut result
        && matches!(screen.layout.as_str(), "quitmenu.wnd" | "quitnosave.wnd" | "popupsaveload.wnd")
    {
        for control in &mut screen.controls {
            if let MenuControl::SaveRow { new_save: true, detail, .. } = control {
                *detail = gallery_map_label(&engine.game_client, &engine.presentation_or_boot_map_name());
            }
        }
        if gallery {
            screen.shell_backdrop = engine.save_preview_backdrop();
        }
        screen.elapsed_seconds = Some(engine.presentation_or_boot_logic_frame() / generals_sim::time::LOGIC_HZ);
    }
    if let MenuProjection::Active(screen) = &mut result
        && gallery
        && ((screen.layout == "optionsmenu.wnd" && matches!(state, GameState::InGame | GameState::Paused))
            || (matches!(screen.layout.as_str(), "messagebox.wnd" | "quitmessagebox.wnd")
                && (state == GameState::Paused || engine.game_client.quit_menu_visible())))
    {
        screen.shell_backdrop = engine.save_preview_backdrop();
    }
    if let MenuProjection::Active(screen) = &mut result
        && let Some(display) = screen.options.as_mut().and_then(|layout| {
            layout.sections.iter_mut().find(|section| section.area == OptionsArea::Display)
        })
    {
        if engine.gpui_menu.as_ref().is_some_and(|host| host.projected_window.is_some()) {
            for row in &mut display.rows {
                if matches!(screen.controls.get(row.index), Some(MenuControl::Choices(combo))
                    if combo.name == "OptionsMenu.wnd:ComboBoxResolution")
                {
                    row.caption = Some(if engine.is_windowed {
                        "Window resolution".into()
                    } else {
                        "Resolution when windowed".into()
                    });
                }
            }
        }
        let rates = super::render_limit::RATES;
        let selected = rates.iter().position(|&rate| rate == engine.render_limit.pending).unwrap_or(0);
        let items: Vec<_> = rates.iter().map(|&rate| MenuChoice {
            text: if rate == 0 { "Unlimited".into() } else { format!("{rate} FPS") },
            enabled: true,
            swatch_rgb: None,
            icon_name: None,
            icon: None,
        }).collect();
        display.rows.push(OptionsRow {
            index: screen.controls.len(),
            caption: Some("Frame rate limit".into()),
            hint: None,
            compact: false,
        });
        screen.controls.push(MenuControl::Choices(MenuChoices {
            name: RENDER_LIMIT.into(),
            current_text: items[selected].text.clone(),
            caption: None,
            selected: Some(selected),
            enabled: true,
            items,
        }));
    }
    if let MenuProjection::Active(screen) = &mut result
        && let Some(host) = engine.gpui_menu.as_ref().filter(|host| host.in_process_mode)
        && let Some(section) = screen.options.as_mut().and_then(|layout| {
            layout.sections.iter_mut().find(|section| section.area == OptionsArea::Controls)
        })
    {
        for control in &mut screen.controls {
            if let MenuControl::Action { action: MenuAction::Press(name), text, .. } = control
                && name == "OptionsMenu.wnd:CheckAlternateMouse"
            {
                *text = "Right-click orders".into();
            }
        }
        section.rows.insert(0, OptionsRow {
            index: screen.controls.len(),
            caption: Some("Control style".into()),
            hint: Some(if host.pending_modern_camera {
                "Drag to pan and zoom at the pointer. See Shortcuts for camera and group controls."
            } else {
                "Hold and drag the right mouse button to pan continuously."
            }.into()),
            compact: false,
        });
        let selected = usize::from(!host.pending_modern_camera);
        let items: Vec<_> = ["Modern", "Legacy"].into_iter().map(|text| MenuChoice {
            text: text.into(),
            enabled: true,
            swatch_rgb: None,
            icon_name: None,
            icon: None,
        }).collect();
        screen.controls.push(MenuControl::Choices(MenuChoices {
            name: CAMERA_STYLE.into(),
            current_text: items[selected].text.clone(),
            caption: None,
            selected: Some(selected),
            enabled: true,
            items,
        }));
        if let Some(options) = screen.options.as_mut() {
            host.draft.project(&mut screen.controls, &mut options.sections, host.pending_modern_camera, host.hud_enabled);
        }
        // Keep all editable controls visible together at 960 × 600.
        // The guide reads the draft, without adding synthetic WND gadgets.
        if screen.controls.iter().any(crate::gpui_menu::options_style::shows_camera_reference)
            && let Some(options) = screen.options.as_mut()
        {
            options.build_shortcuts = Some(host.draft.build_shortcuts());
            options.sections.push(OptionsSection {
                area: OptionsArea::Shortcuts,
                heading: "SHORTCUTS".into(),
                rows: Vec::new(),
            });
        }
    }
    result
}

const RENDER_LIMIT: &str = "GPUI:RenderLimit";
const CAREER_STATS: [&str; 4] = ["BestStreak", "Streak", "Wins", "Losses"];

fn projects_layout(name: &str, state: GameState, modal: bool) -> bool {
    match name {
        "mainmenu.wnd" | "singleplayermenu.wnd" | "difficultyselect.wnd"
        | "replaymenu.wnd" | "challengemenu.wnd" | "creditsmenu.wnd"
        | "skirmishgameoptionsmenu.wnd" | "saveload.wnd" | "mapselectmenu.wnd"
        | "skirmishmapselectmenu.wnd" => state == GameState::Menu,
        "optionsmenu.wnd" | "quitmenu.wnd" | "quitmessagebox.wnd" | "quitnosave.wnd"
        | "messagebox.wnd" | "popupsaveload.wnd" | "popupreplay.wnd" | "scorescreen.wnd" => true,
        // Non-pausing notices remain part of the battlefield.
        "ingamepopupmessage.wnd" => modal,
        _ => state == GameState::Loading && crate::gpui_menu::is_loading_layout(name),
    }
}

#[cfg(test)]
mod layout_inventory;

fn project_screen(
    layout: &WindowLayout,
    modal: Option<&GameWindow>,
    state: GameState,
    manager: &WindowManager,
    gallery: bool,
    catalog: Option<&game_client::gui::challenge_generals::ChallengeGenerals>,
) -> Option<MenuScreen> {
    if layout.is_hidden() {
        return None;
    }
    let name = layout.get_filename().rsplit(['/', '\\']).next()?;
    let name = name.to_ascii_lowercase();
    if !projects_layout(&name, state, modal.is_some()) {
        return None;
    }
    if name == "creditsmenu.wnd" {
        let height = manager.screen_size().1;
        let credits = if let Some(modal) = modal {
            visible_credits(modal, height)
        } else {
            layout
                .windows()
                .iter()
                .find_map(|root| visible_credits(&root.borrow(), height))
        }?;
        return Some(MenuScreen {
            layout: name,
            controls: vec![MenuControl::Credits(credits)],
            shell_backdrop: None,
            shell_logo: None,
            campaign_emblems: BTreeMap::new(),
            frame_art: None,
            button_art: None,
            elapsed_seconds: None,
            save_mode: None,
            continue_save: None,
            current_save: None,
            save_error: None,
            capacity_warning: None,
            options: None,
        });
    }
    let loading = crate::gpui_menu::is_loading_layout(&name);
    let score = if modal.is_none() && name == "scorescreen.wnd" {
        ScoreSummary::capture(manager)
    } else {
        None
    };
    let mut projection = ControlProjection {
        gallery: gallery && name == "skirmishmapselectmenu.wnd",
        briefing: loading.then(Box::default),
        score: score.is_some(),
        controls: score.into_iter().map(MenuControl::ScoreSummary).collect(),
        options: (name == "optionsmenu.wnd").then(Vec::new),
    };
    // When OptionsMenu opens WinAdvancedDisplayOptions (or SaveLoad/PopupSaveLoad opens a
    // confirmation overlay), WND only disables the background controls without hiding them.
    // Project only the active overlay sub-tree so background controls don't duplicate or bleed in.
    let active_overlay = if name == "optionsmenu.wnd" {
        manager
            .find_window_by_name("OptionsMenu.wnd:WinAdvancedDisplayOptions")
            .filter(|win| !win.borrow().is_hidden())
    } else if matches!(name.as_str(), "saveload.wnd" | "popupsaveload.wnd") {
        let prefix = if name == "popupsaveload.wnd" {
            "PopupSaveLoad.wnd"
        } else {
            "SaveLoad.wnd"
        };
        [
            "SaveDescParent",
            "OverwriteConfirmParent",
            "LoadConfirmParent",
            "DeleteConfirmParent",
        ]
        .into_iter()
        .find_map(|sub| {
            manager
                .find_window_by_name(&format!("{prefix}:{sub}"))
                .filter(|win| !win.borrow().is_hidden())
        })
    } else {
        None
    };
    if let Some(overlay) = active_overlay {
        let area = if name == "optionsmenu.wnd" {
            OptionsArea::Advanced
        } else {
            OptionsArea::Controls
        };
        collect_controls(&overlay.borrow(), true, manager, &mut projection, area)?;
    } else if let Some(modal) = modal {
        collect_controls(modal, true, manager, &mut projection, OptionsArea::Controls)?;
    } else {
        for root in layout.windows() {
            collect_controls(&root.borrow(), true, manager, &mut projection, OptionsArea::Controls)?;
        }
    }
    if name == "skirmishgameoptionsmenu.wnd" {
        let stat_text = |suffix: &str| {
            let path = format!("SkirmishGameOptionsMenu.wnd:StaticText{suffix}");
            let window = manager.find_window_by_name(&path)?;
            let text = window.borrow().get_text().to_owned();
            (!text.is_empty()).then_some(text)
        };
        let stats: Vec<_> = CAREER_STATS.into_iter().filter_map(|key| {
            Some((stat_text(key)?, stat_text(&format!("{key}Value"))?))
        }).collect();
        if !stats.is_empty() {
            projection.controls.push(MenuControl::CareerStats(stats));
        }
    }
    let options = projection.finish_options(manager);
    let mut controls = projection.controls;
    if gallery && name == "messagebox.wnd"
        && let Some((filename, destructive)) = modal
            .and_then(|win| win.get_user_data::<std::rc::Rc<game_client::gui::callbacks::message_box::WindowMessageBoxData>>())
            .and_then(|data| data.replay_file())
    {
        controls.push(MenuControl::ReplayFile {
            filename: filename.to_owned(),
            destructive,
        });
    }
    if name == "challengemenu.wnd" {
        project_challenge_roster(&mut controls, manager, catalog?);
    }
    if projection.score {
        controls.sort_by_key(|control| match control {
            MenuControl::Action { action: MenuAction::Press(name), .. } => manager
                .find_window_by_name(name)
                .map_or(i32::MAX, |window| window.borrow().get_screen_position().0),
            _ => i32::MIN,
        });
    }
    if loading {
        controls.retain(|control| {
            matches!(
                control,
                MenuControl::Label(_) | MenuControl::Progress { .. }
            )
        });
        if let Some(briefing) = projection.briefing {
            controls.insert(0, MenuControl::LoadingBriefing(briefing));
        }
    }
    let usable = controls.iter().any(|control| {
        if loading {
            matches!(control, MenuControl::Progress { .. } | MenuControl::Label(_))
                || matches!(control, MenuControl::LoadingBriefing(info)
                    if !info.slots.is_empty() || info.background.name.is_some()
                        || info.map.image_name.is_some() || !info.map.positions.is_empty())
        } else {
            matches!(control, MenuControl::Action { .. })
        }
    });
    usable.then_some(MenuScreen {
        layout: name,
        controls,
        shell_backdrop: None,
        shell_logo: None,
        campaign_emblems: BTreeMap::new(),
        frame_art: None,
        button_art: None,
        elapsed_seconds: None,
        save_mode: None,
        continue_save: None,
        current_save: None,
        save_error: None,
        capacity_warning: None,
        options,
    })
}

fn challenge_text(manager: &WindowManager, key: &str) -> String {
    if key.is_empty() {
        return String::new();
    }
    let text = manager.fetch_game_text(key);
    if !text.starts_with("MISSING:") {
        text
    } else if key.contains(':') {
        String::new()
    } else {
        key.to_owned()
    }
}

/// LoadScreen.cpp:909–913 binds the player to the campaign and opponent to
/// the mission's GeneralName. The parked frame precedes the WND movie reveal.
/// Supply missing card content without starting a movie or changing its clock.
fn fill_challenge_briefing(
    briefing: &mut crate::gpui_menu::LoadingBriefing,
    manager: &WindowManager,
    catalog: &game_client::gui::challenge_generals::ChallengeGenerals,
    campaign: Option<&str>,
    template: Option<&str>,
    opponent_key: Option<&str>,
) {
    let player = campaign.filter(|key| !key.is_empty())
        .and_then(|key| catalog.player_general_by_campaign_name(key))
        .or_else(|| template.filter(|key| !key.is_empty())
            .and_then(|key| catalog.general_by_template_name(key)));
    let opponent = opponent_key.filter(|key| !key.is_empty())
        .and_then(|key| catalog.general_by_general_name(key));
    for (card, general) in briefing.commanders.iter_mut().zip([player, opponent]) {
        let Some(general) = general else { continue };
        if card.portrait.name.is_none() {
            // Use the same cached portrait as the roster. The first loading
            // frame can stay on screen while the map loads synchronously.
            card.portrait.name = general.bio_portrait_small().filter(|s| !s.is_empty())
                .or_else(|| general.bio_portrait_large()).map(str::to_owned);
        }
        if card.name.is_empty() && card.rank.is_empty() && card.strategy.is_empty() {
            card.name = challenge_text(manager, general.bio_name());
            card.rank = challenge_text(manager, general.bio_rank());
            card.strategy = challenge_text(manager, general.bio_strategy());
        }
    }
}

const GENERAL_POSITION: &str = "ChallengeMenu.wnd:GeneralPosition";

// ChallengeMenu.cpp:537–575 previews a different general on entry and restores
// the chosen biography on leave. Let the original MOUSETRACK gadget notify
// its owner so the preview sound and state stay on the receiving game.
fn hover_challenge_general(
    manager: &mut WindowManager,
    effects: &mut game_client::gui::game_window::WindowEventEffects<'_>,
    name: &str,
    entering: bool,
) -> bool {
    use game_client::gui::WindowMessage;
    if !name.starts_with(GENERAL_POSITION) {
        return false;
    }
    let Some(window) = manager.find_window_by_name(name) else { return false };
    if window.borrow().is_hidden() || !window.borrow().is_enabled() {
        return false;
    }
    let msg = if entering { WindowMessage::MouseEntering } else { WindowMessage::MouseLeaving };
    manager.send_input_message(&window, msg, 0, 0, effects).is_handled()
}

/// ChallengeMenu.cpp assigns personas by the numeric WND suffix, not by
/// visible order. The template can hide any subset of the twelve positions.
fn project_challenge_roster(
    controls: &mut Vec<MenuControl>,
    manager: &WindowManager,
    catalog: &game_client::gui::challenge_generals::ChallengeGenerals,
) {
    let playing = controls.iter().any(|control| matches!(control,
        MenuControl::Action { action: MenuAction::Press(name), .. }
            if name == "ChallengeMenu.wnd:ButtonPlay"));
    let mut cards = Vec::new();
    controls.retain(|control| {
        let MenuControl::Action { action: MenuAction::Press(name), enabled, selected, .. } = control else {
            return true;
        };
        let Some(index) = name.strip_prefix(GENERAL_POSITION).and_then(|n| n.parse::<usize>().ok()) else {
            return true;
        };
        let Some(general) = catalog.challenge_generals().get(index) else { return true };
        // Hover changes the biography, never the selected campaign.
        cards.push((index, native_general::card(
            manager, general, index, *enabled, playing && *selected == Some(true),
        )));
        false
    });
    if !cards.is_empty() {
        cards.sort_by_key(|(index, _)| *index);
        controls.push(MenuControl::ChallengeRoster(cards.into_iter().map(|(_, card)| card).collect()));
    }
}

fn campaign_side(name: &str) -> Option<(&str, &'static str)> {
    let (layout, button) = name.split_once(':')?;
    if !matches!(layout, "MainMenu.wnd" | "SinglePlayerMenu.wnd") { return None; }
    Some((button, match button {
        "ButtonUSA" => "USA",
        "ButtonGLA" => "GLA",
        "ButtonChina" => "China",
        _ => return None,
    }))
}

fn visible_credits(window: &GameWindow, display_height: i32) -> Option<Vec<CreditLine>> {
    if window.is_hidden() {
        return None;
    }
    if let Some(lines) =
        game_client::gui::callbacks::owned_credits_menu::visible_credits(window, display_height)
    {
        return Some(
            lines
                .map(|line| CreditLine {
                    text: line.text.to_owned(),
                    second: line.second.map(str::to_owned),
                    y_thousandths: line.y_thousandths,
                    rgba: line.rgba,
                    emphasized: line.emphasized,
                })
                .collect(),
        );
    }
    window
        .children()
        .iter()
        .find_map(|child| visible_credits(&child.borrow(), display_height))
}

struct OptionPlacement {
    area: OptionsArea,
    name: String,
    position: (i32, i32),
}

struct ControlProjection {
    briefing: Option<Box<crate::gpui_menu::LoadingBriefing>>,
    gallery: bool,
    score: bool,
    controls: Vec<MenuControl>,
    options: Option<Vec<OptionPlacement>>,
}

impl ControlProjection {
    fn push(&mut self, window: &GameWindow, area: OptionsArea, control: MenuControl) {
        if let Some(placements) = self.options.as_mut() {
            placements.push(OptionPlacement {
                area,
                name: window.get_name().rsplit(':').next().unwrap_or_default().to_owned(),
                position: window.get_screen_position(),
            });
        }
        self.controls.push(control);
    }

    fn finish_options(&mut self, manager: &WindowManager) -> Option<OptionsLayout> {
        let placements = self.options.take()?;
        let title = manager.fetch_game_text("GUI:Options");
        let mut sections = BTreeMap::new();
        let mut captions = BTreeMap::new();
        let mut footer = Vec::new();
        let mut version = None;

        for (index, place) in placements.iter().enumerate() {
            if let MenuControl::Label(text) = &self.controls[index] {
                if place.name == "LabelVersion" {
                    version = (text != "Version").then(|| text.clone());
                    continue;
                }
                if text == &title || text == &manager.fetch_game_text(place.area.heading_key()) {
                    continue;
                }
                if let Some(target) = label_target(&place.name)
                    && let Some(target) = placements.iter().position(|place| place.name == target)
                {
                    captions.insert(target, text.clone());
                    continue;
                }
            }
            if place.area == OptionsArea::Footer {
                footer.push(index);
            } else {
                sections.entry(place.area).or_insert_with(Vec::new).push(index);
            }
        }

        footer.sort_by_key(|&index| match placements[index].name.as_str() {
            "ButtonBack" | "ButtonAdvanceBack" => 0,
            "ButtonDefaults" => 1,
            _ => 2,
        });
        // The offline build has no IP providers or NAT refresh callback.
        // Leave those WND controls intact for builds that implement networking.
        #[cfg(not(feature = "network"))]
        sections.remove(&OptionsArea::Network);
        let sections = sections.into_iter().map(|(area, mut indices)| {
            indices.sort_by_key(|&index| {
                let (x, y) = placements[index].position;
                (y, x)
            });
            let rows = indices.into_iter().map(|index| {
                let mut caption = captions.remove(&index);
                if let Some(text) = caption.as_ref() {
                    match &mut self.controls[index] {
                        MenuControl::Slider(slider) => {
                            slider.text.clone_from(text);
                            caption = None;
                        }
                        MenuControl::Text(field) => {
                            field.label.clone_from(text);
                            caption = None;
                        }
                        _ => {}
                    }
                }
                let compact = matches!(self.controls[index], MenuControl::Action { checkbox: true, .. });
                OptionsRow { index, caption, compact, hint: None }
            }).collect();
            OptionsSection { area, heading: manager.fetch_game_text(area.heading_key()), rows }
        }).collect();

        Some(OptionsLayout { title, sections, footer, version, build_shortcuts: None })
    }
}

fn option_area(name: &str, parent: OptionsArea) -> OptionsArea {
    match name.strip_prefix("OptionsMenu.wnd:") {
        Some("VideoParent" | "RadioLow" | "RadioMedium" | "RadioHigh") => OptionsArea::Display,
        Some("AudioParent" | "SliderSFXVolume" | "SliderMusicVolume") => OptionsArea::Audio,
        Some("ScrollParent") => OptionsArea::Controls,
        Some("NetworkParent") => OptionsArea::Network,
        Some("WinAdvancedDisplayOptions") => OptionsArea::Advanced,
        Some("ButtonAccept" | "ButtonBack" | "ButtonDefaults" | "ButtonAdvanceAccept"
            | "ButtonAdvanceBack") => OptionsArea::Footer,
        _ => parent,
    }
}

fn label_target(label: &str) -> Option<&'static str> {
    match label {
        "ResolutionLabel" => Some("ComboBoxResolution"),
        "DetailLabel" => Some("ComboBoxDetail"),
        "GammaLabel" => Some("SliderGamma"),
        "VoiceVolumeLabel" => Some("SliderVoiceVolume"),
        "MusicVolumeLabel" => Some("SliderMusicVolume"),
        "SFXVolumeLabel" => Some("SliderSFXVolume"),
        "ScrollSpeedLabel" => Some("SliderScrollSpeed"),
        "StaticTextHTTPProxy" => Some("TextEntryHTTPProxy"),
        "StaticTextFirewallPortOverride" => Some("TextEntryFirewallPortOverride"),
        "StaticTextLANIpAddresses" => Some("ComboBoxIP"),
        "StaticTextOnlineIpAddresses" => Some("ComboBoxOnlineIP"),
        "TextureResolutionLabel" | "StaticTextTextureResolution" => Some("LowResSlider"),
        "ParticleCapLabel" | "StaticTextParticleCap" => Some("ParticleCapSlider"),
        "AntiAliasingLabel" | "StaticTextAntiAliasing" => Some("ComboBoxAntiAliasing"),
        _ => None,
    }
}

// LoadScreen.cpp calls positionStartSpots and updateMapStartSpots(TRUE).
// Read the resulting buttons, preserving blank slots and concealed random
// positions. The position index is not necessarily the player number.
fn loading_map_preview(
    window: &GameWindow,
    (left, top, width, height): (i32, i32, i32, i32),
) -> MapPreview {
    if width <= 0 || height <= 0 {
        return MapPreview::default();
    }
    let positions = window.children().iter().filter_map(|child| {
        let child = child.borrow();
        let name = child.get_name();
        let suffix = name.strip_prefix("MultiplayerLoadScreen.wnd:ButtonMapStartPosition")?;
        if !matches!(suffix.as_bytes(), [b'0'..=b'7']) || child.is_hidden() {
            return None;
        }
        let (x, y) = child.get_position();
        let (w, h) = child.get_size();
        let text = child.get_text().trim();
        // A missing CSF number still encodes the assigned player, unlike
        // an intentionally empty button for an unknown or unused position.
        let text = text.strip_prefix("MISSING: 'NUMBER:")
            .and_then(|number| number.strip_suffix('\''))
            .filter(|number| matches!(number.as_bytes(), [b'1'..=b'8']))
            .unwrap_or(text);
        Some(StartPosition {
            name: name.to_owned(),
            text: text.to_owned(),
            x_thousandths: position_thousandths(x - left, w, width),
            y_thousandths: position_thousandths(y - top, h, height),
            enabled: false,
            occupied: !text.is_empty(),
        })
    }).collect();
    MapPreview { width: width as u32, height: height as u32, positions, ..Default::default() }
}

fn capture_loading_window(briefing: &mut crate::gpui_menu::LoadingBriefing, window: &GameWindow) {
    let image = || window.get_enabled_draw_data(0)?.image.map(|image| image.name)
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("NoImage"));
    let Some((layout, suffix)) = window.get_name().split_once(':') else { return };
    let text = window.get_text();
    match layout {
        "LegalPage.wnd" | "SinglePlayerLoadScreen.wnd" | "ShellGameLoadScreen.wnd" => {
            if suffix.starts_with("Parent") || suffix.is_empty() {
                if let Some(name) = image() { briefing.background.name.get_or_insert(name); }
            }
        }
        "ChallengeLoadScreen.wnd" => {
            let (side, field) = if let Some(field) = suffix.strip_suffix("Left") {
                (0, field)
            } else if let Some(field) = suffix.strip_suffix("Right") {
                (1, field)
            } else {
                return;
            };
            let persona = &mut briefing.commanders[side];
            match field {
                "Portrait" => persona.portrait.name = image(),
                "BioNameEntry" => persona.name = text.to_owned(),
                "BigNameEntry" if persona.name.is_empty() => persona.name = text.to_owned(),
                "BioBirthplaceEntry" => persona.rank = text.to_owned(),
                "BioStrategyEntry" => persona.strategy = text.to_owned(),
                _ => {}
            }
        }
        "MultiplayerLoadScreen.wnd" => match suffix {
            "ParentMultiplayerLoadScreen" => briefing.background.name = image(),
            "WinMapPreview" => {
                let (w, h) = window.get_size();
                let rect = game_client::gui::w3d_gadget_draw::load_screen_map_rect(window)
                    .unwrap_or((0, 0, w, h));
                briefing.map = loading_map_preview(window, rect);
                if window.get_status().contains(WindowStatus::IMAGE) {
                    briefing.map.image_name = image();
                }
            }
            "LocalGeneralPortrait" => briefing.commanders[0].portrait.name = image(),
            "LocalGeneralName" => briefing.commanders[0].name = text.to_owned(),
            "LocalGeneralFeatures" => briefing.commanders[0].strategy = text.to_owned(),
            _ => {
                let Some(slot) = suffix.chars().last().and_then(|ch| ch.to_digit(10))
                    .filter(|&slot| slot < 8).map(|slot| slot as u8) else { return };
                match &suffix[..suffix.len() - 1] {
                    "StaticTextPlayer" => briefing.slots.entry(slot).or_default().name = text.to_owned(),
                    "StaticTextSide" => briefing.slots.entry(slot).or_default().side = text.to_owned(),
                    "StaticTextTeam" => briefing.slots.entry(slot).or_default().team = text.to_owned(),
                    "ProgressLoad" => {
                        if let Some(WindowWidget::ProgressBar(bar)) = window.widget() {
                            briefing.slots.entry(slot).or_default().percent =
                                Some(bar.percentage().clamp(0., 100.).round() as u8);
                        }
                    }
                    _ => {}
                }
            }
        },
        _ => {}
    }
}

// ReplayMenu.cpp stores the filename separately. The listbox pads column
// zero with an integer, and columns 1–3 hold time, version and map.
fn replay_row(
    name: &str,
    item: &game_client::gui::gadgets::ListBoxItem,
    row: usize,
    enabled: bool,
    selected: bool,
) -> MenuControl {
    let detail = [3, 1, 2].into_iter().filter_map(|column| match item.column_data.get(column) {
        Some(ListBoxItemData::Text(value)) if !value.trim().is_empty() => Some(value.trim()),
        _ => None,
    }).collect::<Vec<_>>().join(" · ");
    // Use the receiving replay policy's verdict. Comparing the version
    // string alone would miss executable and INI mismatches.
    let gray = game_client::gui::shell::replay_menu::Color::gray();
    let mismatch = item.text_color.is_some_and(|c| (c.r, c.g, c.b) == (gray.r, gray.g, gray.b));
    MenuControl::ReplayRow {
        action: MenuAction::Select { name: name.into(), index: row },
        text: item.text.clone(), detail, mismatch,
        enabled: enabled && item.enabled, selected: Some(selected),
    }
}

fn collect_controls(
    window: &GameWindow,
    parent_enabled: bool,
    manager: &WindowManager,
    projection: &mut ControlProjection,
    area: OptionsArea,
) -> Option<()> {
    if window.is_hidden() || (projection.score && ScoreSummary::owns_window(window)) {
        return Some(());
    }
    let enabled = parent_enabled && window.is_enabled();
    let name = window.get_name();
    let text = window.get_text();
    if let Some(briefing) = &mut projection.briefing {
        // The loading screens place all teams, names, sides and bars in
        // separate WND groups. Assemble them by slot, not traversal order.
        capture_loading_window(briefing, window);
        if !name.starts_with("MultiplayerLoadScreen.wnd:")
            && !(name.starts_with("ChallengeLoadScreen.wnd:") && !name.ends_with(":ProgressLoad"))
            && matches!(window.widget(), Some(WindowWidget::StaticText(_) | WindowWidget::ProgressBar(_)))
        {
            // Use the ordinary localized text and progress projection below.
        } else {
            for child in window.children() {
                collect_controls(&child.borrow(), enabled, manager, projection, area)?;
            }
            return Some(());
        }
    }
    // All four live biography fields are displayed together on each card.
    // Do not stream the animated readout as new revisions while selecting.
    if name == "ChallengeMenu.wnd:GeneralsBioParent" {
        return Some(());
    }
    if name.starts_with("SkirmishGameOptionsMenu.wnd:")
        && (matches!(name, "SkirmishGameOptionsMenu.wnd:StaticTextGameSpeed"
            | "SkirmishGameOptionsMenu.wnd:StaticTextBattleHonors1")
            || window.get_text_label() == "GUI:StartingMoney")
    {
        return Some(());
    }
    if name.strip_prefix("SkirmishGameOptionsMenu.wnd:StaticText")
        .is_some_and(|suffix| CAREER_STATS.contains(&suffix.strip_suffix("Value").unwrap_or(suffix)))
    {
        return Some(());
    }
    if !text.is_empty() && matches!(
        name,
        "SkirmishGameOptionsMenu.wnd:StaticTextTitle" | "SkirmishMapSelectMenu.wnd:"
    ) {
        projection.push(window, area, MenuControl::ScreenTitle(text.to_owned()));
        return Some(());
    }
    if name == "SkirmishGameOptionsMenu.wnd:StaticTextMapPreview" {
        return Some(());
    }
    if !text.is_empty() && name == "SkirmishGameOptionsMenu.wnd:TextEntryMapDisplay" {
        projection.push(window, area, MenuControl::MapCaption(text.to_owned()));
        return Some(());
    }
    let area = if projection.options.is_some() {
        option_area(name, area)
    } else {
        area
    };
    if name.eq_ignore_ascii_case("SkirmishGameOptionsMenu.wnd:MapWindow")
        || name.eq_ignore_ascii_case("SkirmishMapSelectMenu.wnd:WinMapPreview")
    {
        let (width, height) = window.get_size();
        if width > 0 && height > 0 {
            let positions: Vec<_> = window
                .children()
                .iter()
                .filter_map(|child| {
                    let child = child.borrow();
                    let child_name = child.get_name();
                    let index = child_name
                        .strip_prefix("SkirmishGameOptionsMenu.wnd:ButtonMapStartPosition")
                        .or_else(|| child_name.strip_prefix("SkirmishMapSelectMenu.wnd:ButtonMapStartPosition"))?
                        .parse::<u8>()
                        .ok()
                        .filter(|index| *index < 8)?;
                    if child.is_hidden() {
                        return None;
                    }
                    let (x, y) = child.get_position();
                    let (button_width, button_height) = child.get_size();
                    let occupied = !child.get_text().is_empty();
                    Some(StartPosition {
                        name: child_name.to_owned(),
                        text: if occupied {
                            child.get_text().to_owned()
                        } else {
                            (index + 1).to_string()
                        },
                        x_thousandths: position_thousandths(x, button_width, width),
                        y_thousandths: position_thousandths(y, button_height, height),
                        enabled: enabled && child.is_enabled(),
                        occupied,
                    })
                })
                .collect();
            let image_name = window.get_enabled_draw_data(0).and_then(|draw| draw.image)
                .map(|image| image.name);
            if image_name.is_some() || !positions.is_empty() {
                projection.push(window, area, MenuControl::MapPreview(MapPreview {
                    image_name, image: None, width: width as u32, height: height as u32, positions,
                }));
            }
        }
        return Some(());
    }
    let slider = match window.widget() {
        Some(WindowWidget::HorizontalSlider(widget)) => Some((widget.range(), widget.value())),
        Some(WindowWidget::VerticalSlider(widget)) => Some((widget.range(), widget.value())),
        _ => None,
    };
    if let Some(((min, max), value)) = slider {
        if name.is_empty() || min > max {
            return None;
        }
        let label = if text.is_empty() {
            window.get_tooltip()
        } else {
            text
        };
        projection.push(window, area, MenuControl::Slider(MenuSlider {
            name: name.to_owned(),
            text: if name == "SkirmishGameOptionsMenu.wnd:SliderGameSpeed" {
                manager.fetch_game_text("GUI:GameSpeed")
            } else {
                label.to_owned()
            },
            enabled,
            min,
            max,
            value,
        }));
        return Some(());
    }
    let action = match window.widget() {
        Some(WindowWidget::PushButton(button)) => {
            let selected = name.starts_with(GENERAL_POSITION).then(|| button.is_checked());
            Some((button.text(), selected))
        }
        Some(WindowWidget::RadioButton(button)) => {
            Some((button.label(), Some(button.is_selected())))
        }
        Some(WindowWidget::CheckBox(button)) => Some((button.label(), Some(button.is_checked()))),
        Some(WindowWidget::StaticText(label)) => {
            let text = if text.is_empty() { label.text() } else { text };
            if !text.is_empty() && matches!(name,
                "MessageBox.wnd:StaticTextTitle" | "QuitMessageBox.wnd:StaticTextTitle")
            {
                // The WND puts the body first in sibling order.
                projection.controls.insert(0, MenuControl::ScreenTitle(text.to_owned()));
                return Some(());
            }
            if name == "SkirmishGameOptionsMenu.wnd:"
                && text == manager.fetch_game_text("GUI:StartingMoney")
            {
                return Some(());
            }

            if !text.is_empty() {
                let heading = match name.strip_prefix("SkirmishGameOptionsMenu.wnd:") {
                    Some("StaticTextPlayers") => Some(0),
                    Some("StaticTextColor") => Some(1),
                    Some("StaticTextFaction") => Some(2),
                    Some("StaticTextTeam") => Some(3),
                    _ => None,
                };
                projection.push(window, area, match heading {
                    Some(column) => MenuControl::LobbyHeading { column, text: text.to_owned() },
                    None => MenuControl::Label(text.to_owned()),
                });
            }
            None
        }
        Some(WindowWidget::ListBox(list))
            if name.eq_ignore_ascii_case("SkirmishGameOptionsMenu.wnd:ListboxInfo") =>
        {
            let mut honors = Vec::new();
            for (row, item) in list.items().iter().enumerate() {
                for (column, data) in item.column_data.iter().enumerate() {
                    if let ListBoxItemData::Image { name, .. } = data
                        && let Some(key) =
                            game_client::gui::callbacks::skirmish_game_options_menu::battle_honor_tooltip_at(
                                list, row as i32, column as i32,
                            )
                    {
                        honors.push(BattleHonor {
                            image_name: name.clone(),
                            image: None,
                            label: manager.fetch_game_text(key),
                            earned: item.column_colors.get(column).and_then(|color| *color)
                                .is_some_and(|color| color.r == 255),
                        });
                    }
                }
            }
            projection.push(window, area, MenuControl::BattleHonors(honors));
            return Some(());
        }
        Some(WindowWidget::ListBox(list)) if list.selection_mode() == SelectionMode::Single => {
            if name.is_empty() {
                return None;
            }
            for (row, item) in list.items().iter().enumerate() {
                if matches!(name, "ReplayMenu.wnd:ListboxReplayFiles" | "PopupReplay.wnd:ListboxGames") {
                    projection.push(window, area, replay_row(
                        name, item, row, enabled, list.selected_indices().contains(&row),
                    ));
                    continue;
                }
                let columns: Vec<_> = item
                    .column_data
                    .iter()
                    .filter_map(|column| match column {
                        ListBoxItemData::Text(text)
                        | ListBoxItemData::Image {
                            text: Some(text), ..
                        } if !text.trim().is_empty() => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                let text = if columns.is_empty() {
                    item.text.trim().to_owned()
                } else {
                    columns.join(" · ")
                };
                if text.is_empty() {
                    if enabled && item.enabled {
                        log::trace!("GPUI cannot project unlabeled selection {name}[{row}]");
                        return None;
                    }
                    continue;
                }
                let action = MenuAction::Select { name: name.to_owned(), index: row };
                let enabled = enabled && item.enabled;
                let selected = list.selected_indices().contains(&row);
                // PopupSaveLoad stores the description separately from columns
                // 1 and 2. Keep the authored row index, including New Save Game.
                let control = if name.ends_with(":ListboxGames")
                    && matches!(name.split(':').next(), Some("PopupSaveLoad.wnd" | "SaveLoad.wnd"))
                {
                    let label = if item.id == -1 {
                        let localized = manager.fetch_game_text("GUI:NewSaveGame");
                        // The retail list decorates its virtual row with stars.
                        // GPUI already identifies the action with a plus icon.
                        let label = localized.trim_matches(|ch: char| ch == '*' || ch.is_whitespace());
                        if label.is_empty() || label.starts_with("MISSING:") || label.eq_ignore_ascii_case("New Game") {
                            "New Save Game".to_owned()
                        } else {
                            label.to_owned()
                        }
                    } else {
                        item.text.trim().to_owned()
                    };
                    MenuControl::SaveRow {
                        action, text: label,
                        detail: columns.join(" · "),
                        new_save: item.id == -1,
                        preview: Default::default(),
                        enabled, selected: Some(selected),
                    }
                } else if projection.gallery
                    && name.eq_ignore_ascii_case("SkirmishMapSelectMenu.wnd:ListboxMap")
                    && let Some(ListBoxItemData::Text(path)) = item.data.as_ref()
                {
                    MenuControl::MapTile {
                        action, text, enabled, selected, favorite: None, map_path: path.clone(), image: None,
                    }
                } else {
                    MenuControl::Action {
                        action, alternate: None, text, enabled, selected: Some(selected), checkbox: false,
                    }
                };
                projection.push(window, area, control);
            }
            // GPUI owns scrolling. WND-only scrollbar buttons belong to this widget.
            return Some(());
        }
        Some(WindowWidget::ProgressBar(progress)) => {
            let percent = progress.percentage().clamp(0.0, 100.0).round() as u8;
            let label = if text.is_empty() {
                progress.text()
            } else {
                text
            };
            projection.push(window, area, MenuControl::Progress {
                label: label.to_owned(),
                percent,
            });
            None
        }
        Some(WindowWidget::TextEntry(entry)) if !entry.is_password() && !entry.is_multiline() => {
            if name.is_empty() {
                return None;
            }
            projection.push(window, area, MenuControl::Text(MenuText {
                name: name.to_owned(),
                label: window.get_tooltip().to_owned(),
                value: if area == OptionsArea::Network && entry.text() == "Entry" {
                    String::new()
                } else {
                    entry.text().to_owned()
                },
                placeholder: if name == "PopupReplay.wnd:TextEntryReplayName" && entry.placeholder().is_empty() {
                    "Replay name".to_owned()
                } else {
                    entry.placeholder().to_owned()
                },
                enabled,
                max_bytes: entry.max_typed_len(),
                validation: entry.validation_mode(),
            }));
            return Some(());
        }
        Some(WindowWidget::ComboBox(combo)) if !combo.is_editable() => {
            if name.is_empty() {
                return None;
            }
            let items = combo
                .items()
                .iter()
                .map(|item| MenuChoice {
                    text: item.text.clone(),
                    enabled: item.enabled,
                    swatch_rgb: item.swatch_rgb,
                    icon_name: item.icon.clone(),
                    icon: None,
                })
                .collect();
            projection.push(window, area, MenuControl::Choices(MenuChoices {
                name: name.to_owned(),
                current_text: combo.text().to_owned(),
                caption: (name == "SkirmishGameOptionsMenu.wnd:ComboBoxStartingCash")
                    .then(|| manager.fetch_game_text("GUI:StartingMoney")),
                selected: combo.selected_index(),
                enabled,
                items,
            }));
            return Some(());
        }
        None | Some(WindowWidget::User) => None,
        // A screen stays on WND until every visible interactive gadget has a GPUI control.
        unsupported => {
            log::trace!("GPUI cannot project control {name}: {unsupported:?}");
            return None;
        }
    };
    if let Some((label, selected)) = action {
        let label = if text.is_empty() { label } else { text };
        if !name.is_empty() && (!label.is_empty() || name.starts_with(GENERAL_POSITION)) {
            projection.push(window, area, MenuControl::Action {
                action: MenuAction::Press(name.to_owned()),
                alternate: window
                    .get_status()
                    .contains(WindowStatus::RIGHT_CLICK)
                    .then(|| MenuAction::RightPress(name.to_owned())),
                text: label.to_owned(),
                enabled,
                selected,
                checkbox: matches!(window.widget(), Some(WindowWidget::CheckBox(_))),
            });
        }
    }
    for child in window.children() {
        collect_controls(&child.borrow(), enabled, manager, projection, area)?;
    }
    Some(())
}

fn position_thousandths(origin: i32, button_size: i32, container_size: i32) -> u16 {
    let center = i64::from(origin) + i64::from(button_size) / 2;
    (center * 1_000 / i64::from(container_size)).clamp(0, 1_000) as u16
}

#[cfg(test)]
mod replay_tests {
    use super::*;
    use game_client::gui::{Color, gadgets::ListBoxItem};

    #[test]
    fn replay_rows_preserve_filename_selection_and_compatibility() {
        let mut item = ListBoxItem::new(0, "Match · two").with_color(Color::new(128, 128, 128, 255));
        item.column_data = vec![
            ListBoxItemData::Integer(0),
            ListBoxItemData::Text("11:05 PM".into()),
            ListBoxItemData::Text("1.04".into()),
            ListBoxItemData::Text("Lone Eagle".into()),
        ];
        for list in ["ReplayMenu.wnd:ListboxReplayFiles", "PopupReplay.wnd:ListboxGames"] {
            let row = replay_row(list, &item, 7, true, true);
            assert!(matches!(row, MenuControl::ReplayRow {
                action: MenuAction::Select { name, index: 7 }, text, detail,
                mismatch: true, selected: Some(true), enabled: true,
            } if name == list && text == "Match · two" && detail == "Lone Eagle · 11:05 PM · 1.04"));
        }
        item.column_data.clear();
        item.text_color = Some(Color::white());
        assert!(matches!(replay_row("PopupReplay.wnd:ListboxGames", &item, 0, false, false),
            MenuControl::ReplayRow { text, detail, mismatch: false, enabled: false, .. }
                if text == "Match · two" && detail.is_empty()));
    }
}

#[cfg(test)]
mod challenge_tests {
    use super::*;
    use game_client::gui::challenge_generals::ChallengeGenerals;

    #[test]
    fn load_map_reads_wnd_button_centers_and_keeps_unknown_starts_unassigned() {
        use game_client::gui::game_window::WindowEventEffects;
        use std::{cell::RefCell, rc::Rc};

        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        let mut preview = GameWindow::new();
        preview.set_name("MultiplayerLoadScreen.wnd:WinMapPreview");
        preview.set_size(200, 200, &mut effects).unwrap();
        for (slot, x, y, text, hidden) in [
            (0, 45, 70, "MISSING: 'NUMBER:3'", false),
            (1, 20, 50, "2", true),
            (7, 145, 120, "", false),
            (8, 10, 10, "9", false),
        ] {
            let mut pin = GameWindow::new();
            pin.set_name(&format!("MultiplayerLoadScreen.wnd:ButtonMapStartPosition{slot}"));
            pin.set_size(10, 10, &mut effects).unwrap();
            pin.set_position(x, y).unwrap();
            pin.instance_data_mut().text = text.into();
            if hidden {
                pin.set_status(WindowStatus::HIDDEN);
            }
            preview.add_child(Rc::new(RefCell::new(pin)));
        }
        // A 2:1 map in a square WND has 50px of letterboxing above and below.
        let map = loading_map_preview(&preview, (0, 50, 200, 100));
        assert_eq!(map.positions.len(), 2);
        assert!(map.positions.iter().all(|pin| !pin.enabled));
        let taken = map.positions.iter().find(|pin| pin.occupied).unwrap();
        assert_eq!(taken.text, "3");
        assert_eq!((taken.x_thousandths, taken.y_thousandths), (250, 250));
        let unknown = map.positions.iter().find(|pin| !pin.occupied).unwrap();
        assert!(unknown.text.is_empty());
        assert_eq!((unknown.x_thousandths, unknown.y_thousandths), (750, 750));
        assert!(loading_map_preview(&preview, (0, 0, 0, 0)).positions.is_empty());

        let mut briefing = crate::gpui_menu::LoadingBriefing::default();
        capture_loading_window(&mut briefing, &preview);
        assert_eq!(briefing.map.positions.len(), 2);
        assert_eq!((briefing.map.width, briefing.map.height), (200, 200));
    }

    #[test]
    fn load_screen_groups_players_by_authored_slot_and_keeps_challenge_sides_distinct() {
        let mut briefing = crate::gpui_menu::LoadingBriefing::default();
        let mut window = GameWindow::new();
        for (name, text) in [
            ("MultiplayerLoadScreen.wnd:StaticTextPlayer2", "Taylor"),
            ("MultiplayerLoadScreen.wnd:StaticTextSide0", "USA"),
            ("MultiplayerLoadScreen.wnd:StaticTextTeam2", "Team 1"),
            ("MultiplayerLoadScreen.wnd:StaticTextSide2", "GLA"),
            ("ChallengeLoadScreen.wnd:BioNameEntryLeft", "Left"),
            ("ChallengeLoadScreen.wnd:BioNameEntryRight", "Right"),
            ("ChallengeLoadScreen.wnd:BioStrategyEntryRight", "Strategy"),
        ] {
            window.set_name(name);
            window.instance_data_mut().text = text.into();
            capture_loading_window(&mut briefing, &window);
        }
        assert_eq!(briefing.slots.len(), 2);
        assert_eq!(briefing.slots[&2].name, "Taylor");
        assert_eq!(briefing.slots[&2].side, "GLA");
        assert_eq!(briefing.slots[&2].team, "Team 1");
        assert_eq!(briefing.slots[&2].percent, None);
        assert_eq!(briefing.commanders[0].name, "Left");
        assert_eq!(briefing.commanders[1].name, "Right");
        assert_eq!(briefing.commanders[1].strategy, "Strategy");
    }

    #[test]
    fn pending_challenge_uses_campaign_and_mission_without_overwriting_live_readout() {
        let manager = WindowManager::new();
        let mut catalog = ChallengeGenerals::new();
        let player = &mut catalog.challenge_generals_mut()[4];
        player.set_campaign("Challenge_4".into());
        player.set_player_template_name("FactionA".into());
        player.set_bio_name("Commander A".into());
        player.set_bio_portrait_large(Some("FullA".into()));
        player.set_bio_portrait_small(Some("PortraitA".into()));
        let opponent = &mut catalog.challenge_generals_mut()[1];
        opponent.set_bio_name("Commander B".into());
        opponent.set_bio_rank("Rank B".into());
        opponent.set_bio_strategy("Strategy B".into());
        opponent.set_bio_portrait_small(Some("PortraitB".into()));
        let mut briefing = crate::gpui_menu::LoadingBriefing::default();
        fill_challenge_briefing(
            &mut briefing, &manager, &catalog, Some("CHALLENGE_4"), None, Some("commander b"),
        );
        assert_eq!(briefing.commanders[0].name, "Commander A");
        assert_eq!(briefing.commanders[0].portrait.name.as_deref(), Some("PortraitA"));
        assert_eq!(briefing.commanders[1].name, "Commander B");
        assert_eq!(briefing.commanders[1].rank, "Rank B");
        assert_eq!(briefing.commanders[1].strategy, "Strategy B");
        assert_eq!(briefing.commanders[1].portrait.name.as_deref(), Some("PortraitB"));

        let mut briefing = crate::gpui_menu::LoadingBriefing::default();
        briefing.commanders[1].name = "Com".into();
        fill_challenge_briefing(
            &mut briefing, &manager, &catalog, None, Some("FactionA"), Some("Commander B"),
        );
        assert_eq!(briefing.commanders[0].name, "Commander A");
        assert_eq!(briefing.commanders[1].name, "Com");
        assert!(briefing.commanders[1].strategy.is_empty());
    }

    #[test]
    fn challenge_hover_routes_to_retail_gadget_without_changing_checked_general() {
        use game_client::gui::gadgets::PushButton;
        use game_client::gui::game_window::{GWS_MOUSE_TRACK, WindowEventEffects, WindowMessage, WindowMsgHandled};
        use std::{cell::RefCell, rc::Rc};

        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        let mut manager = WindowManager::new();
        let parent = manager.create_window_with_id(None, 0, 0, 100, 100, 1, &mut effects).unwrap();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let callback = seen.clone();
        let mut projection = ControlProjection {
            controls: vec![MenuControl::Action {
                action: MenuAction::Press("ChallengeMenu.wnd:ButtonPlay".into()),
                alternate: None,
                text: "Play".into(),
                enabled: true,
                selected: None,
                checkbox: false,
            }],
            gallery: false,
            score: false,
            briefing: None,
            options: None,
        };
        let names = [format!("{GENERAL_POSITION}0"), format!("{GENERAL_POSITION}1")];
        for (slot, name) in names.iter().enumerate() {
            let id = 20 + slot as i32;
            let button = manager.create_window_with_id(Some(&parent), 0, 0, 16, 16, id, &mut effects).unwrap();
            let mut button = button.borrow_mut();
            button.set_name(name);
            button.instance_data_mut().style |= GWS_MOUSE_TRACK;
            button.set_widget(WindowWidget::PushButton(
                PushButton::new(id as u32, 0, 0, 16, 16).as_checkbox(slot == 1),
            ));
            button.hide(false, &mut manager).unwrap();
        }
        parent.borrow_mut().set_system_callback(move |_, msg, id, _| {
            callback.borrow_mut().push((msg, id));
            WindowMsgHandled::Handled
        });
        for entering in [true, false] {
            assert!(hover_challenge_general(&mut manager, &mut effects, &names[0], entering));
        }
        assert_eq!(seen.borrow().as_slice(), &[
            (WindowMessage::GadgetMouseEntering, 20),
            (WindowMessage::GadgetMouseLeaving, 20),
        ]);
        for name in &names {
            let window = manager.find_window_by_name(name).unwrap();
            collect_controls(&window.borrow(), true, &manager, &mut projection, OptionsArea::Controls).unwrap();
        }
        // Neither persona supplies a portrait. Selection comes from the original
        // gadget independently of the image preview or its availability.
        project_challenge_roster(&mut projection.controls, &manager, &ChallengeGenerals::new());
        let [_, MenuControl::ChallengeRoster(cards)] = projection.controls.as_slice() else {
            panic!("expected play and roster");
        };
        assert_eq!(cards.len(), 2);
        assert!(!cards[0].selected);
        assert!(cards[1].selected);
    }

    #[test]
    fn roster_uses_authored_slots_even_when_earlier_buttons_are_hidden() {
        let mut catalog = ChallengeGenerals::new();
        let persona = &mut catalog.challenge_generals_mut()[10];
        persona.set_bio_name("General Ten".into());
        persona.set_bio_portrait_small(Some("PortraitTen".into()));
        persona.set_bio_strategy("Strategy Ten".into());
        let position = |slot: usize, enabled| MenuControl::Action {
            action: MenuAction::Press(format!("{GENERAL_POSITION}{slot}")),
            alternate: None,
            text: String::new(),
            enabled,
            selected: None,
            checkbox: false,
        };
        let mut controls = vec![position(10, true), position(2, false)];
        project_challenge_roster(&mut controls, &WindowManager::new(), &catalog);
        let [MenuControl::ChallengeRoster(cards)] = controls.as_slice() else {
            panic!("expected a roster");
        };
        assert_eq!(cards.len(), 2);
        assert!(!cards[0].enabled);
        assert_eq!(cards[1].name, "ChallengeMenu.wnd:GeneralPosition10");
        assert_eq!(cards[1].title, "General Ten");
        assert_eq!(cards[1].strategy, "Strategy Ten");
        assert_eq!(cards[1].portraits, ["PortraitTen"]);
    }
}
