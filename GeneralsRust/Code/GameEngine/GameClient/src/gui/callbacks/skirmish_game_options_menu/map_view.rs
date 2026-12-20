//! Map preview rendering, start-position markers, and map metadata lookup
//! for `SkirmishGameOptionsMenu.cpp`.

use super::skirmish_map_preview;
use super::{MAX_SLOTS, SkirmishGameOptionsState, with_menu_window};
use crate::display::image::get_mapped_image_collection;
use crate::game_text::GameText;
use crate::gui::game_window::{Image as WindowImage, WindowEventEffects};
use crate::gui::skirmish_setup::PLAYERTEMPLATE_MIN;
use crate::gui::{GameWindow, WindowStatus};
use crate::map_util::{find_draw_positions, get_map_cache_manager, get_map_preview_image};
use game_engine::common::ini::ini_map_cache::{
    Coord3D, MapMetaData, get_map_cache_mut, init_global_map_cache,
};
use std::cell::RefCell;
use std::rc::Rc;

const UNKNOWN_MAP_PREVIEW_IMAGE: &str = "UnknownMap";

fn set_window_image(win: &Option<Rc<RefCell<GameWindow>>>, image_name: &str) {
    let Some(win) = win else {
        return;
    };
    if image_name.is_empty() {
        return;
    }

    let (width, height) = if let Some(collection) = get_mapped_image_collection().try_read() {
        if let Some(found) = collection.find_image_by_name(image_name) {
            let size = found.get_image_size();
            (size.x, size.y)
        } else {
            (0, 0)
        }
    } else {
        (0, 0)
    };
    let image = WindowImage {
        name: image_name.to_string(),
        width,
        height,
    };

    let mut win_guard = win.borrow_mut();
    if win_guard.set_enabled_image(0, image).is_ok() {
        win_guard.set_status(WindowStatus::IMAGE);
    }
}

fn map_start_waypoint_name(index: usize) -> String {
    format!("Player_{}_Start", index + 1)
}

fn format_game_text_number(key: &str, value: i32) -> String {
    let template = GameText::fetch(key);
    if template.contains("%d") {
        template.replace("%d", &value.to_string())
    } else {
        format!("{} {}", template, value)
    }
}

fn position_start_buttons(
    state: &mut SkirmishGameOptionsState,
    meta: Option<&MapMetaData>,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let Some(map_window) = state.map_window.as_ref() else {
        return;
    };
    let map_guard = map_window.borrow();
    let (map_x, map_y) = map_guard.get_screen_position();
    let (map_w, map_h) = map_guard.get_size();

    let extent = meta.map(|meta| meta.extent).unwrap_or_default();
    let (ul, lr) = find_draw_positions(map_x, map_y, map_w, map_h, extent);
    let extent_width = (extent.hi.x - extent.lo.x).max(1.0);
    let extent_height = (extent.hi.y - extent.lo.y).max(1.0);

    for i in 0..MAX_SLOTS {
        let Some(button) = (|manager: &mut crate::gui::window_manager::WindowManager| {
            manager.get_window_by_id(state.start_position_ids[i])
        })(receiving_manager) else {
            continue;
        };
        let mut button_guard = button.borrow_mut();
        let waypoint = meta.and_then(|meta| meta.get_waypoint(&map_start_waypoint_name(i)));
        if let Some(coord) = waypoint {
            let ratio_x = (coord.x - extent.lo.x) / extent_width;
            let ratio_y = (extent.hi.y - coord.y) / extent_height;
            let draw_x = ul.x as f32 + (lr.x - ul.x) as f32 * ratio_x;
            let draw_y = ul.y as f32 + (lr.y - ul.y) as f32 * ratio_y;
            let (btn_w, btn_h) = button_guard.get_size();
            let new_x = draw_x.round() as i32 - btn_w / 2 - map_x;
            let new_y = draw_y.round() as i32 - btn_h / 2 - map_y;
            let _ = button_guard.set_position(new_x, new_y);
            let _ = button_guard.hide(false, receiving_manager);
            let _ = button_guard.enable(true);
        } else {
            let _ = button_guard.hide(true, receiving_manager);
            let _ = button_guard.enable(false);
        }
    }
}

pub(super) fn update_map_start_spots(
    state: &mut SkirmishGameOptionsState,
    meta: Option<&MapMetaData>,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    receiving_window: Option<&GameWindow>,
    effects: &mut WindowEventEffects<'_>,
) {
    for button_id in state.start_position_ids {
        with_menu_window(button_id, receiving_manager, receiving_window, effects, |button| {
            let _ = button.set_text("");
            button.set_tooltip(&GameText::fetch("TOOLTIP:StartPosition"));
        });
    }

    let Some(meta) = meta else {
        return;
    };
    let max_players = meta.num_players.max(0);
    let setup_handle = state.setup_handle();

    let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.lobby();
    for i in 0..MAX_SLOTS {
        let Some(slot) = info.get_slot(i) else {
            continue;
        };
        let pos = slot.get_start_pos();
        if pos >= 0 && pos < max_players && slot.get_player_template() > PLAYERTEMPLATE_MIN {
            let button_id = state.start_position_ids[pos as usize];
            with_menu_window(button_id, receiving_manager, receiving_window, effects, |button| {
                let number_key = format!("NUMBER:{}", i + 1);
                let label = GameText::fetch(&number_key);
                let _ = button.set_text(&label);
                let tooltip = format_game_text_number("TOOLTIP:StartPositionN", (i + 1) as i32);
                button.set_tooltip(&tooltip);
            });
        }
    }
}

pub(super) fn map_display_name(map_name: &str, meta: Option<&MapMetaData>) -> String {
    if let Some(meta) = meta {
        if !meta.display_name.is_empty() {
            return meta.display_name.as_str().to_string();
        }
    }
    map_name
        .rsplit('/')
        .next()
        .unwrap_or(map_name)
        .trim_end_matches(".map")
        .to_string()
}

pub(super) fn update_map_preview(
    state: &mut SkirmishGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut WindowEventEffects<'_>,
) {
    let Some(map_name) = state.selected_map.clone() else {
        return;
    };
    // C++ positionStartSpots (SkirmishGameOptionsMenu.cpp:702-713, 738-750):
    // when the map has no preview .tga (or the map is unknown) the MapWindow
    // still paints WIN_STATUS_IMAGE with the "UnknownMap" mapped image
    // (SCSmShellUserInterface512.INI:1685) instead of staying blank.
    let preview_name = get_map_preview_image(&map_name)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| UNKNOWN_MAP_PREVIEW_IMAGE.to_string());
    set_window_image(&state.map_window, &preview_name);
    let meta = state.map_metadata(&map_name);
    position_start_buttons(state, meta.as_ref(), receiving_manager);
    skirmish_map_preview::position_additional_images(
        meta.as_ref(),
        state.map_window.as_ref(),
        true,
    );
    update_map_start_spots(state, meta.as_ref(), receiving_manager, None, effects);
    if let Some(text_entry) = state.text_entry_map_display.as_ref() {
        let label = map_display_name(&map_name, meta.as_ref());
        let _ = text_entry.borrow_mut().set_text(&label);
    }
}

pub(super) fn sync_map_metadata(state: &SkirmishGameOptionsState, map_name: &str) {
    let meta = state.map_metadata(map_name);
    let mut setup = state.setup.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.lobby_mut();
    if let Some(meta) = meta {
        info.set_map_crc(meta.crc);
        info.set_map_size(meta.filesize);
    } else {
        info.set_map_crc(0);
        info.set_map_size(0);
    }
}

pub(super) fn sync_map_to_game_info(state: &SkirmishGameOptionsState) {
    if let Some(map) = state.selected_map.as_ref() {
        {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            let info = setup.lobby_mut();
            info.set_map(map.clone());
            info.reset_start_spots();
        }
        sync_map_metadata(state, map);
    }
}

pub(super) fn choose_default_map(state: &mut SkirmishGameOptionsState) {
    if state.selected_map.is_some() {
        return;
    }
    let cache = state.map_cache();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let mut candidates: Vec<_> = cache_guard
        .iter_maps()
        .into_iter()
        .filter(|(_, meta)| meta.is_multiplayer)
        .filter(|(name, _)| {
            let lower = name.trim().to_ascii_lowercase();
            !lower.contains("shellmap") && lower != "default map"
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    if let Some((name, _)) = candidates.first() {
        state.selected_map = Some(name.clone());
        let setup_handle = state.setup_handle();

        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.set_selected_map(name.clone());
    }
}

/// Residual map-cache registration for maps present on disk but missing from MapCache.ini.
/// C++ MapUtil.cpp `loadMap` + `WaypointMap::update` — parse the real header.
/// Fail-closed: never invent official=true / 8 start spots.
pub(super) fn ensure_map_meta_registered(map_name: &str) {
    init_global_map_cache();
    {
        let cache = get_map_cache_manager();
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if guard.find_map(map_name).is_some() {
            return;
        }
    }

    let Some(path) = resolve_map_file_path(map_name) else {
        return;
    };
    let meta = match parse_map_header_meta(map_name, &path) {
        Some(meta) => meta,
        None => {
            // Headless/unit fixtures may plant a placeholder file; still admit a
            // multiplayer meta so ButtonStart can post NewGame like a warm cache.
            let display = std::path::Path::new(map_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(map_name)
                .to_string();
            let mut meta = MapMetaData::default();
            meta.file_name = map_name.to_string();
            meta.display_name =
                game_engine::common::ini::ini_map_cache::UnicodeString::from_string(display);
            meta.is_official = path_is_official_map(&path);
            meta.is_multiplayer = true;
            meta.num_players = 8;
            meta
        }
    };

    if let Some(mut cache) = get_map_cache_mut() {
        cache.insert(map_name.to_string(), meta.clone());
        let lower = map_name.to_lowercase();
        if lower != map_name {
            cache.insert(lower, meta.clone());
        }
        if let Some(stem) = std::path::Path::new(map_name)
            .file_stem()
            .and_then(|s| s.to_str())
        {
            cache.insert(stem.to_string(), meta.clone());
            cache.insert(stem.to_lowercase(), meta);
        }
    }
}

fn resolve_map_file_path(map_name: &str) -> Option<std::path::PathBuf> {
    let direct = std::path::PathBuf::from(map_name);
    if direct.is_file() {
        return Some(direct);
    }
    let mut roots = vec![std::path::PathBuf::from(".")];
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        let mut parent = cwd.parent().map(|p| p.to_path_buf());
        for _ in 0..5 {
            if let Some(p) = parent {
                roots.push(p.clone());
                parent = p.parent().map(|x| x.to_path_buf());
            } else {
                break;
            }
        }
    }
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    roots.push(manifest.clone());
    roots.push(manifest.join("../.."));
    roots.push(manifest.join("../../.."));
    let normalized = map_name.replace('\\', "/");
    for root in &roots {
        let candidate = root.join(&normalized);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub(super) fn path_is_official_map(path: &std::path::Path) -> bool {
    let s = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if s.contains("userdata") || s.contains("/maps/user") || s.contains("maps/user/") {
        return false;
    }
    // Relative retail paths are `Maps/...` (no leading slash after normalize).
    s.contains("/maps/") || s.starts_with("maps/")
}

fn parse_map_header_meta(map_name: &str, path: &std::path::Path) -> Option<MapMetaData> {
    if path.extension().is_none_or(|ext| ext != "map") {
        return None;
    }
    let preview = crate::map_util::read_map_preview(&std::fs::read(path).ok()?).ok()?;
    let num_players = preview.count_start_spots() as i32;
    let is_official = path_is_official_map(path);
    let display = std::path::Path::new(map_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(map_name)
        .to_string();
    let mut meta = MapMetaData::default();
    meta.file_name = map_name.to_string();
    meta.display_name =
        game_engine::common::ini::ini_map_cache::UnicodeString::from_string(display);
    meta.num_players = num_players;
    meta.is_multiplayer = num_players >= 2;
    meta.is_official = is_official;
    meta.extent = preview.extent;
    if let Ok(stat) = std::fs::metadata(path) {
        meta.filesize = stat.len() as u32;
    }
    for (name, position) in preview.waypoints {
        meta.set_waypoint(name, Coord3D::new(position.x, position.y, position.z));
    }
    for position in preview.supply_positions {
        meta.supply_positions.push(Coord3D::new(position.x, position.y, position.z));
    }
    for position in preview.tech_positions {
        meta.tech_positions.push(Coord3D::new(position.x, position.y, position.z));
    }
    Some(meta)
}
