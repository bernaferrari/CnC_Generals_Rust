//! Menu artwork and map thumbnails, decoded from the game archives.
use super::*;

fn menu_artwork(
    source: &game_client::display::image::Image,
    assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
    resolve_image: impl FnOnce(&str) -> Option<image::DynamicImage>,
) -> Option<image::DynamicImage> {
    let decoded;
    let page = if let Some(image) = source.get_image_data() {
        image
    } else {
        decoded = resolve_image(source.get_filename())
            .or_else(|| decode_menu_page(source.get_filename(), assets))?;
        &decoded
    };
    crop_menu_artwork(source, page)
}

pub(super) fn decode_menu_page(
    filename: &str,
    assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
) -> Option<image::DynamicImage> {
    let filename = filename.replace('\\', "/");
    let stem = Path::new(&filename).file_stem()?.to_str()?;
    let mut assets = assets.lock().ok()?;
    assets.menu_texture_paths(stem).into_iter().find_map(|(path, format)| {
        let bytes = assets.archive_file_system_mut().open_file_sync(&path).ok()?;
        image::load_from_memory_with_format(&bytes, format).ok()
    })
}

pub(super) fn crop_menu_artwork(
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

pub(super) fn save_map_path(source: &str) -> Option<String> {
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

/// The original MapUtil uses a sibling TGA, including maps mounted in BIGs.
/// Preserve the virtual path from the list instead of guessing from translated labels.
pub(super) fn map_thumbnail(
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
    artwork: impl FnOnce(&str) -> Option<image::DynamicImage>,
) -> Option<MenuImage> {
    use image::{RgbaImage, imageops};
    let mut middle = artwork(&format!("{prefix}-Middle"))?.into_rgba8();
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
    Some(menu_image(strip.into()))
}

fn menu_image(image: image::DynamicImage) -> MenuImage {
    MenuImage::Pixels(hud::gpui_image(image))
}

/// Artwork already decoded for this window. Misses are kept too, so missing
/// custom artwork costs one lookup.
#[derive(Default)]
pub(super) struct MenuArtCache {
    images: BTreeMap<(String, bool), Option<MenuImage>>,
    buttons: Option<ButtonArtwork>,
}

impl MenuArtCache {
    pub(super) fn map_thumbnail(
        &mut self,
        map_path: &str,
        world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
        assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
    ) -> Option<MenuImage> {
        self.images
            .entry((map_path.to_owned(), false))
            .or_insert_with(|| map_thumbnail(map_path, world, assets).map(menu_image))
            .clone()
    }

    fn cached_map(&self, map_path: &str) -> Option<&Option<MenuImage>> {
        self.images.get(&(map_path.to_owned(), false))
    }

    /// Mapped images can be asked for before their collection loads. Forget a
    /// miss so the next frame retries it.
    fn retry_missing(&mut self, name: &str) {
        let key = (name.to_owned(), false);
        if self.images.get(&key).is_some_and(Option::is_none) {
            self.images.remove(&key);
        }
    }
}

fn find_artwork(
    client: &game_client::core::GameClient,
    world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
    assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
    user_data_root: Option<&Path>,
    name: &str,
    use_legacy_images: bool,
) -> Option<image::DynamicImage> {
    let load = |image: &game_client::display::image::Image| {
        menu_artwork(image, assets, |filename| {
            gamelogic::system::engine_stores::with_world_services(world, || {
                game_client::display::image::load_image_from_engine_filesystem(filename).ok()
            })
        })
    };
    let receiving = || client.receiving_ui_image(name).and_then(load);
    if !use_legacy_images && let Some(image) = receiving() {
        return Some(image);
    }
    let collection = world.client_image_collection().lock().ok()
        .and_then(|slot| slot.clone());
    if let Some(collection) = collection.as_ref().and_then(|collection| {
        collection.downcast_ref::<parking_lot::RwLock<
            game_client::display::image::ImageCollection,
        >>()
    }) && let Some(image) = collection.read().find_image_by_name(name).and_then(load)
    {
        return Some(image);
    }
    if use_legacy_images && let Some(image) = receiving() {
        return Some(image);
    }
    // Map previews are copied into the receiving profile by MapUtil.
    if name.contains(['/', '\\', ':']) {
        return None;
    }
    image::open(user_data_root?.join("MapPreviews").join(format!("{name}.tga"))).ok()
}

impl GpuiMenuHost {
    pub(super) fn add_menu_artwork(
        &mut self,
        screen: &mut MenuScreen,
        client: &game_client::core::GameClient,
        world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
        assets: &std::sync::Mutex<crate::assets::manager::AssetManager>,
    ) {
        let root = self.user_data_root.as_deref();
        let cache = &mut self.menu_artwork;
        let find = |name: &str, legacy| find_artwork(client, world, assets, root, name, legacy);
        if screen.layout != "scorescreen.wnd" {
            if screen.uses_shell_scene() || screen.uses_skirmish_layout() {
                cache.retry_missing("GeneralsLogo");
            }
            screen.shell_logo = cache.images.entry(("GeneralsLogo".to_owned(), false))
                .or_insert_with(|| find("GeneralsLogo", false).map(menu_image)).clone();
        }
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
        // Native setup supplies its selected catalog path directly. Share the
        // gallery cache instead of registering a temporary WND preview image.
        for control in &mut screen.controls {
            if let MenuControl::MapPreview(preview) = control
                && let Some(path) = preview.image_name.as_ref().filter(|s| s.to_ascii_lowercase().ends_with(".map"))
            {
                preview.image = cache.map_thumbnail(path, world, assets);
            }
        }
        if screen.layout == "skirmishmapselectmenu.wnd" && !self.classic_buttons {
            // Populate the first rows immediately, then more with each projection.
            let mut remaining = 6;
            for control in &mut screen.controls {
                let MenuControl::MapTile { map_path, image, .. } = control else { continue };
                if let Some(cached) = cache.cached_map(map_path) {
                    image.clone_from(cached);
                } else if remaining > 0 {
                    remaining -= 1;
                    *image = cache.map_thumbnail(map_path, world, assets);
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
                if let Some(cached) = cache.cached_map(&path) {
                    preview.image.clone_from(cached);
                } else if remaining > 0 {
                    remaining -= 1;
                    preview.image = cache.map_thumbnail(&path, world, assets);
                }
            }
        }
        if campaigns {
            for icon in ["USA", "GLA", "China"].into_iter().filter_map(save_browser::emblem) {
                cache.retry_missing(icon);
            }
        }
        let MenuArtCache { images, buttons } = cache;
        let mut export = |name: &str, legacy: bool| {
            images.entry((name.to_owned(), legacy))
                .or_insert_with(|| find(name, legacy).map(menu_image)).clone()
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
            let strip = |prefix| compose_button_strip(prefix, |name| find(name, false));
            if buttons.is_none()
                && let Some(normal) = strip("Buttons")
            {
                *buttons = Some(ButtonArtwork {
                    normal,
                    highlighted: strip("Buttons-HiLite"),
                    pressed: strip("Buttons-Pushed"),
                    disabled: strip("Buttons-Disabled"),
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
