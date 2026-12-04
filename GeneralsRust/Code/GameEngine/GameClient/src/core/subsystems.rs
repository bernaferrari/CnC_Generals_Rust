//! Lightweight subsystem helpers used by the GameClient.  These implementations
//! provide enough behaviour for non-platform builds while keeping dependencies
//! minimal.

mod ingame_money;

#[cfg(test)]
mod font_library_tests;

use std::collections::{HashMap, VecDeque};
use std::convert::TryFrom;
use std::io;
use std::sync::{Arc, Mutex};
use crate::ClientInstant as Instant;

use crate::{
    display::view::{Point3, with_tactical_view, with_tactical_view_ref},
    drawable::Drawable,
    effects::particle_manager::xfer_particle_system_manager_state,
    game_text::GameText,
    helpers::{PendingCommand, PendingSpecialPower},
    message_stream::game_message::{ICoord2D, ObjectID},
    system::{
        BeaconNotification, Coord3D, SubsystemInterface,
        beacon_display::{BEACON_MATCH_THRESHOLD, BeaconMarker},
    },
    terrain::{
        TREE_RADIUS_APPROX, TerrainError, TerrainVisual, TreeModuleData, TreeSaveRecord,
        TreeSphere, W3DToppleState, W3DTreeBuffer,
    },
    video_player::{VideoPlayerHandle, VideoPlayerInterface as GlobalVideoPlayerInterface},
};
use game_engine::System::XferVersion;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::audio::{AudioInstance, AudioManager};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::{Snapshot as XferSnapshotTrait, Xfer, XferMode, XferStatus};
use game_engine::common::message_stream::CommandType;
use gamelogic::helpers::{
    TerrainTreeRegistration, TheFXList, TheGameLogic, TheScriptEngine,
};
use gamelogic::object::draw::W3DTreeDrawModuleData;
use glam::{Mat4, Vec3};

use crate::core::game_client::{InGameUI, VideoPlayerInterface};
use crate::gui::ingame_ui::MessageText;

fn xfer_bool_flag(xfer: &mut dyn Xfer, value: &mut bool) -> Result<(), XferStatus> {
    xfer.xfer_bool(value)
}

fn xfer_string_value(xfer: &mut dyn Xfer, value: &mut String) -> Result<(), XferStatus> {
    xfer.xfer_string(value)
}

fn xfer_option_coord2d(
    xfer: &mut dyn Xfer,
    value: &mut Option<ICoord2D>,
) -> Result<(), XferStatus> {
    let mut present = value.is_some();
    xfer.xfer_bool(&mut present)?;
    if present {
        let mut coord = value.clone().unwrap_or_default();
        xfer.xfer_int(&mut coord.x)?;
        xfer.xfer_int(&mut coord.y)?;
        *value = Some(coord);
    } else {
        *value = None;
    }
    Ok(())
}

fn xfer_option_string(xfer: &mut dyn Xfer, value: &mut Option<String>) -> Result<(), XferStatus> {
    let mut present = value.is_some();
    xfer.xfer_bool(&mut present)?;
    if present {
        let mut text = value.clone().unwrap_or_default();
        xfer.xfer_string(&mut text)?;
        *value = Some(text);
    } else {
        *value = None;
    }
    Ok(())
}

fn xfer_ascii_value(xfer: &mut dyn Xfer, value: &mut AsciiString) -> Result<(), XferStatus> {
    let mut as_string = value.to_string();
    xfer.xfer_string(&mut as_string)?;
    *value = AsciiString::from(as_string.as_str());
    Ok(())
}

fn xfer_w3d_tree_draw_module_data(
    xfer: &mut dyn Xfer,
    data: &mut W3DTreeDrawModuleData,
) -> Result<(), XferStatus> {
    let current_version: XferVersion = 1;
    let mut version = current_version;
    xfer.xfer_version(&mut version, current_version)?;

    xfer.xfer_unsigned_int(&mut data.module_tag_name_key)?;
    xfer_ascii_value(xfer, &mut data.model_name)?;
    xfer_ascii_value(xfer, &mut data.texture_name)?;
    xfer.xfer_unsigned_int(&mut data.frames_to_move_outward)?;
    xfer.xfer_unsigned_int(&mut data.frames_to_move_inward)?;
    xfer.xfer_real(&mut data.max_outward_movement)?;
    xfer.xfer_real(&mut data.darkening)?;

    let mut topple_fx = data.topple_fx.as_ref().map(|value| value.to_string());
    xfer_option_string(xfer, &mut topple_fx)?;
    data.topple_fx = topple_fx.map(|value| AsciiString::from(value.as_str()));

    let mut bounce_fx = data.bounce_fx.as_ref().map(|value| value.to_string());
    xfer_option_string(xfer, &mut bounce_fx)?;
    data.bounce_fx = bounce_fx.map(|value| AsciiString::from(value.as_str()));

    xfer_ascii_value(xfer, &mut data.stump_name)?;
    xfer.xfer_real(&mut data.initial_velocity_percent)?;
    xfer.xfer_real(&mut data.initial_accel_percent)?;
    xfer.xfer_real(&mut data.bounce_velocity_percent)?;
    xfer.xfer_real(&mut data.minimum_topple_speed)?;
    xfer.xfer_bool(&mut data.kill_when_toppled)?;
    xfer.xfer_bool(&mut data.do_topple)?;
    xfer.xfer_unsigned_int(&mut data.sink_frames)?;
    xfer.xfer_real(&mut data.sink_distance)?;
    xfer.xfer_bool(&mut data.do_shadow)?;

    Ok(())
}

fn xfer_terrain_tree_registration(
    xfer: &mut dyn Xfer,
    tree: &mut TerrainTreeRegistration,
) -> Result<(), XferStatus> {
    xfer.xfer_unsigned_int(&mut tree.drawable_id)?;
    xfer.xfer_real(&mut tree.location.x)?;
    xfer.xfer_real(&mut tree.location.y)?;
    xfer.xfer_real(&mut tree.location.z)?;
    xfer.xfer_real(&mut tree.scale)?;
    xfer.xfer_real(&mut tree.angle)?;
    xfer.xfer_real(&mut tree.random_scale_amount)?;
    xfer_w3d_tree_draw_module_data(xfer, &mut tree.module_data)?;
    Ok(())
}

pub(crate) fn tree_module_data_from_w3d(data: &W3DTreeDrawModuleData) -> TreeModuleData {
    TreeModuleData {
        model_name: data.model_name.to_string(),
        texture_name: data.texture_name.to_string(),
        topple_fx: data.topple_fx.as_ref().map(|value| value.to_string()),
        bounce_fx: data.bounce_fx.as_ref().map(|value| value.to_string()),
        frames_to_move_outward: data.frames_to_move_outward,
        frames_to_move_inward: data.frames_to_move_inward,
        max_outward_movement: data.max_outward_movement,
        darkening: data.darkening,
        initial_velocity_percent: data.initial_velocity_percent,
        initial_accel_percent: data.initial_accel_percent,
        bounce_velocity_percent: data.bounce_velocity_percent,
        minimum_topple_speed: data.minimum_topple_speed,
        kill_when_toppled: data.kill_when_toppled,
        do_topple: data.do_topple,
        sink_frames: data.sink_frames,
        sink_distance: data.sink_distance,
        do_shadow: data.do_shadow,
    }
}

fn default_tree_bounds() -> TreeSphere {
    TreeSphere {
        center: Vec3::ZERO,
        radius: TREE_RADIUS_APPROX,
    }
}

/// C++ `TheTerrainRenderObject->m_treeBuffer` — the W3DTreeBuffer the GPU draw reads.
fn with_live_tree_buffer(mut f: impl FnMut(&mut W3DTreeBuffer)) {
    if let Ok(mut visual) = crate::terrain::terrain_visual::get_terrain_visual() {
        if let Some(visual) = visual.as_mut() {
            f(visual.tree_buffer_mut());
        }
    }
}

fn add_tree_to_buffer(buffer: &mut W3DTreeBuffer, tree: &TerrainTreeRegistration) {
    let data = tree_module_data_from_w3d(&tree.module_data);
    if !buffer.update_tree_position(tree.drawable_id, tree.location, tree.angle) {
        buffer.add_tree(
            tree.drawable_id,
            tree.location,
            tree.scale,
            tree.angle,
            tree.random_scale_amount,
            data,
            default_tree_bounds(),
        );
    }
}

fn apply_tree_records_to_buffer(buffer: &mut W3DTreeBuffer, records: &[TreeSaveRecord]) {
    for record in records {
        if record.model_name.is_empty() {
            continue;
        }
        if !buffer.tree_types().iter().any(|tree_type| {
            tree_type
                .data
                .model_name
                .eq_ignore_ascii_case(&record.model_name)
                && tree_type
                    .data
                    .texture_name
                    .eq_ignore_ascii_case(&record.model_texture)
        }) {
            let mut data = TreeModuleData::default();
            data.model_name = record.model_name.clone();
            data.texture_name = record.model_texture.clone();
            buffer.add_tree_type(data, default_tree_bounds());
        }
    }
    buffer.load_records(records);
}

fn registration_to_tree_save_record(tree: &TerrainTreeRegistration) -> TreeSaveRecord {
    TreeSaveRecord {
        model_name: tree.module_data.model_name.to_string(),
        model_texture: tree.module_data.texture_name.to_string(),
        location: tree.location,
        scale: tree.scale,
        sin: tree.angle.sin(),
        cos: tree.angle.cos(),
        drawable_id: tree.drawable_id,
        angular_velocity: 0.0,
        angular_acceleration: 0.0,
        topple_direction: Vec3::ZERO,
        topple_state: W3DToppleState::Upright,
        angular_accumulation: 0.0,
        options: 0,
        matrix: Mat4::from_translation(tree.location),
        sink_frames_left: 0,
    }
}

fn registration_from_tree_save_record(record: &TreeSaveRecord) -> TerrainTreeRegistration {
    let mut module_data = W3DTreeDrawModuleData::new();
    module_data.model_name = AsciiString::from(record.model_name.as_str());
    module_data.texture_name = AsciiString::from(record.model_texture.as_str());
    TerrainTreeRegistration {
        drawable_id: record.drawable_id,
        location: record.location,
        scale: record.scale,
        angle: record.sin.atan2(record.cos),
        random_scale_amount: 0.0,
        module_data,
    }
}

fn xfer_vec3_value(xfer: &mut dyn Xfer, value: &mut Vec3) -> Result<(), XferStatus> {
    xfer.xfer_real(&mut value.x)?;
    xfer.xfer_real(&mut value.y)?;
    xfer.xfer_real(&mut value.z)?;
    Ok(())
}

fn xfer_matrix3d_cpp(xfer: &mut dyn Xfer, value: &mut Mat4) -> Result<(), XferStatus> {
    // C++ Xfer::xferMatrix3D (Xfer.cpp:818-843): version byte + 3x4 rows.
    let mut version: XferVersion = 1;
    xfer.xfer_version(&mut version, 1)?;
    let mut cols = value.to_cols_array();
    for row in 0..3 {
        for col in 0..4 {
            xfer.xfer_real(&mut cols[col * 4 + row])?;
        }
    }
    if xfer.get_xfer_mode() == XferMode::Load {
        cols[3] = 0.0;
        cols[7] = 0.0;
        cols[11] = 0.0;
        cols[15] = 1.0;
        *value = Mat4::from_cols_array(&cols);
    }
    Ok(())
}

fn apply_loaded_tree_records(terrain: &mut TerrainVisualStub, records: Vec<TreeSaveRecord>) {
    terrain.clear_tree_state();
    apply_tree_records_to_buffer(&mut terrain.tree_buffer, &records);
    with_live_tree_buffer(|live| apply_tree_records_to_buffer(live, &records));
    terrain.registered_trees.clear();
    for record in records {
        if !record.model_name.is_empty() {
            let registration = registration_from_tree_save_record(&record);
            terrain
                .registered_trees
                .insert(registration.drawable_id, registration);
        }
    }
}

fn xfer_terrain_tree_buffer_v3(
    terrain: &mut TerrainVisualStub,
    xfer: &mut dyn Xfer,
) -> Result<(), XferStatus> {
    let mode = xfer.get_xfer_mode();
    let mut records = if matches!(mode, XferMode::Save | XferMode::Crc) {
        terrain.tree_save_records()
    } else {
        Vec::new()
    };
    let mut adapter = crate::core::game_client::RuntimeCommonXferAdapter::new(xfer);
    crate::terrain::terrain_visual_xfer::xfer_cpp_tree_buffer(&mut adapter, &mut records)
        .map_err(|err| match err.kind() {
            io::ErrorKind::UnexpectedEof => XferStatus::Eof,
            io::ErrorKind::WriteZero => XferStatus::WriteError,
            _ => XferStatus::InvalidData,
        })?;
    if mode == XferMode::Load {
        apply_loaded_tree_records(terrain, records);
    }
    Ok(())
}

fn xfer_tree_save_record(
    xfer: &mut dyn Xfer,
    record: &mut TreeSaveRecord,
) -> Result<(), XferStatus> {
    xfer.xfer_ascii_string(&mut record.model_name)?;
    xfer.xfer_ascii_string(&mut record.model_texture)?;
    xfer_vec3_value(xfer, &mut record.location)?;
    xfer.xfer_real(&mut record.scale)?;
    xfer.xfer_real(&mut record.sin)?;
    xfer.xfer_real(&mut record.cos)?;
    xfer.xfer_unsigned_int(&mut record.drawable_id)?;
    xfer.xfer_real(&mut record.angular_velocity)?;
    xfer.xfer_real(&mut record.angular_acceleration)?;
    xfer_vec3_value(xfer, &mut record.topple_direction)?;
    let mut topple_state = record.topple_state as i32;
    xfer.xfer_int(&mut topple_state)?;
    if xfer.get_xfer_mode() == XferMode::Load {
        record.topple_state = match topple_state {
            0 => W3DToppleState::Upright,
            1 => W3DToppleState::Falling,
            2 => W3DToppleState::Fogged,
            3 => W3DToppleState::Shrouded,
            4 => W3DToppleState::Down,
            _ => return Err(XferStatus::InvalidData),
        };
    }
    xfer.xfer_real(&mut record.angular_accumulation)?;
    xfer.xfer_unsigned_int(&mut record.options)?;
    xfer_matrix3d_cpp(xfer, &mut record.matrix)?;
    xfer.xfer_unsigned_int(&mut record.sink_frames_left)?;
    Ok(())
}

fn xfer_terrain_tree_registrations_v3(
    terrain: &mut TerrainVisualStub,
    xfer: &mut dyn Xfer,
) -> Result<(), XferStatus> {
    let mut entries = if xfer.get_xfer_mode() == XferMode::Save {
        let mut trees = terrain.tree_registrations();
        trees.sort_by_key(|entry| entry.drawable_id);
        trees
    } else {
        Vec::new()
    };

    let mut tree_count = entries.len() as u32;
    xfer.xfer_unsigned_int(&mut tree_count)?;

    if xfer.get_xfer_mode() == XferMode::Load {
        entries.clear();
        entries.reserve(tree_count as usize);
        for _ in 0..tree_count {
            let mut tree = TerrainTreeRegistration {
                drawable_id: 0,
                location: Vec3::ZERO,
                scale: 1.0,
                angle: 0.0,
                random_scale_amount: 0.0,
                module_data: W3DTreeDrawModuleData::new(),
            };
            xfer_terrain_tree_registration(xfer, &mut tree)?;
            entries.push(tree);
        }
        terrain.clear_tree_state();
        for tree in entries {
            terrain.add_tree_registration(tree);
        }
    } else {
        for tree in &mut entries {
            xfer_terrain_tree_registration(xfer, tree)?;
        }
    }

    Ok(())
}

fn xfer_terrain_tree_buffer_v4(
    terrain: &mut TerrainVisualStub,
    xfer: &mut dyn Xfer,
) -> Result<(), XferStatus> {
    let mut records = if xfer.get_xfer_mode() == XferMode::Save {
        terrain.tree_save_records()
    } else {
        Vec::new()
    };
    let mut record_count = records.len() as u32;
    xfer.xfer_unsigned_int(&mut record_count)?;
    if xfer.get_xfer_mode() == XferMode::Load {
        records = Vec::with_capacity(record_count as usize);
        for _ in 0..record_count {
            let mut record = registration_to_tree_save_record(&TerrainTreeRegistration {
                drawable_id: 0,
                location: Vec3::ZERO,
                scale: 1.0,
                angle: 0.0,
                random_scale_amount: 0.0,
                module_data: W3DTreeDrawModuleData::new(),
            });
            xfer_tree_save_record(xfer, &mut record)?;
            records.push(record);
        }
    } else {
        for record in &mut records {
            xfer_tree_save_record(xfer, record)?;
        }
    }

    let mut registrations = if xfer.get_xfer_mode() == XferMode::Save {
        let mut trees = terrain.tree_registrations();
        trees.sort_by_key(|entry| entry.drawable_id);
        trees
    } else {
        Vec::new()
    };
    let mut registration_count = registrations.len() as u32;
    xfer.xfer_unsigned_int(&mut registration_count)?;
    if xfer.get_xfer_mode() == XferMode::Load {
        registrations = Vec::with_capacity(registration_count as usize);
        for _ in 0..registration_count {
            let mut tree = TerrainTreeRegistration {
                drawable_id: 0,
                location: Vec3::ZERO,
                scale: 1.0,
                angle: 0.0,
                random_scale_amount: 0.0,
                module_data: W3DTreeDrawModuleData::new(),
            };
            xfer_terrain_tree_registration(xfer, &mut tree)?;
            registrations.push(tree);
        }
        terrain.clear_tree_state();
        for tree in registrations {
            terrain.add_tree_registration(tree);
        }
        for record in &records {
            if record.model_name.is_empty() {
                continue;
            }
            if !terrain.tree_buffer.tree_types().iter().any(|tree_type| {
                tree_type
                    .data
                    .model_name
                    .eq_ignore_ascii_case(&record.model_name)
                    && tree_type
                        .data
                        .texture_name
                        .eq_ignore_ascii_case(&record.model_texture)
            }) {
                let mut data = TreeModuleData::default();
                data.model_name = record.model_name.clone();
                data.texture_name = record.model_texture.clone();
                terrain
                    .tree_buffer
                    .add_tree_type(data, default_tree_bounds());
            }
        }
        terrain.tree_buffer.load_records(&records);
        with_live_tree_buffer(|live| apply_tree_records_to_buffer(live, &records));
        terrain.registered_trees.clear();
        for record in records {
            if !record.model_name.is_empty() {
                let registration = registration_from_tree_save_record(&record);
                terrain
                    .registered_trees
                    .insert(registration.drawable_id, registration);
            }
        }
    } else {
        for tree in &mut registrations {
            xfer_terrain_tree_registration(xfer, tree)?;
        }
    }

    Ok(())
}

fn xfer_water_grid_snapshot(xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
    // C++ WaterRenderObjClass::xfer (W3DWater.cpp:3432-3480):
    // u8 v1, i32 cellsX, i32 cellsY, then meshDataSize * (f32 height, f32
    // velocity, u8 status, u8 preferredHeight). When the live water-grid
    // snapshot is unknown/unallocated, skip the payload instead of rejecting
    // the save (hq-l01n).
    let current_version: XferVersion = 1;
    let mut version = current_version;
    xfer.xfer_version(&mut version, current_version)?;
    let mut cells_x = 0i32;
    let mut cells_y = 0i32;
    xfer.xfer_int(&mut cells_x)?;
    xfer.xfer_int(&mut cells_y)?;
    if cells_x < 0 || cells_y < 0 {
        return Err(XferStatus::InvalidData);
    }
    let mesh_size = (cells_x as i64 + 1 + 2)
        .saturating_mul(cells_y as i64 + 1 + 2)
        .max(0) as usize;
    for _ in 0..mesh_size {
        let mut height = 0.0f32;
        let mut velocity = 0.0f32;
        let mut status = 0u8;
        let mut preferred = 0u8;
        xfer.xfer_real(&mut height)?;
        xfer.xfer_real(&mut velocity)?;
        xfer.xfer_unsigned_byte(&mut status)?;
        xfer.xfer_unsigned_byte(&mut preferred)?;
    }
    Ok(())
}

fn apply_logic_height_map_bytes(data: &[u8]) {
    if let Ok(mut terrain) = gamelogic::terrain::get_terrain_logic().write() {
        terrain.apply_logic_height_map_bytes(data);
    }
    if let Ok(mut visual) = crate::terrain::terrain_visual::get_terrain_visual() {
        if let Some(visual) = visual.as_mut() {
            visual.apply_logic_height_map_bytes(data);
        }
    }
}

fn logic_height_map_bytes_for_save() -> Vec<u8> {
    gamelogic::terrain::get_terrain_logic()
        .read()
        .ok()
        .map(|terrain| terrain.logic_height_map_bytes().to_vec())
        .unwrap_or_default()
}

fn xfer_terrain_visual_state(
    terrain: &mut TerrainVisualStub,
    xfer: &mut dyn Xfer,
) -> Result<(), XferStatus> {
    // C++ W3DTerrainVisual::xfer (W3DTerrainVisual.cpp:1174-1274) currentVersion = 3.
    let current_version: XferVersion = 3;
    let mut version = current_version;
    xfer.xfer_version(&mut version, current_version)?;

    // C++ TerrainVisual::xfer (TerrainVisual.cpp:95-103) currentVersion = 1.
    let mut base_version: XferVersion = 1;
    xfer.xfer_version(&mut base_version, 1)?;

    let mut water_grid_enabled = false;
    if matches!(xfer.get_xfer_mode(), XferMode::Save | XferMode::Crc) {
        if let Ok(visual) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(visual) = visual.as_ref() {
                water_grid_enabled = visual.water_grid_enabled();
            }
        }
    }
    xfer.xfer_bool(&mut water_grid_enabled)?;
    if water_grid_enabled {
        // Do not reject water-grid saves. Skip the unknown WaterRenderObjClass
        // snapshot so C++-shaped streams stay aligned.
        xfer_water_grid_snapshot(xfer)?;
    }

    if version >= 2 {
        let mut height_data = if matches!(xfer.get_xfer_mode(), XferMode::Save | XferMode::Crc) {
            logic_height_map_bytes_for_save()
        } else {
            Vec::new()
        };
        let mut height_map_len = height_data.len() as i32;
        xfer.xfer_int(&mut height_map_len)?;
        if height_map_len < 0 {
            return Err(XferStatus::InvalidData);
        }
        if xfer.get_xfer_mode() == XferMode::Load {
            height_data = vec![0u8; height_map_len as usize];
        } else if height_data.len() != height_map_len as usize {
            height_data.resize(height_map_len.max(0) as usize, 0);
        }
        if height_map_len > 0 {
            xfer.xfer_user(&mut height_data)?;
        }
        if xfer.get_xfer_mode() == XferMode::Load {
            apply_logic_height_map_bytes(&height_data);
        }
    }

    if version >= 3 {
        // C++ BaseHeightMapRenderObjClass::xfer = u8 v1 + tree + prop snapshots.
        let mut base_height_version: XferVersion = 1;
        xfer.xfer_version(&mut base_height_version, 1)?;
        xfer_terrain_tree_buffer_v3(terrain, xfer)?;
        let mut prop_version: XferVersion = 1;
        xfer.xfer_version(&mut prop_version, 1)?;
    }

    Ok(())
}

fn xfer_pending_special_power(
    xfer: &mut dyn Xfer,
    value: &mut Option<PendingSpecialPower>,
) -> Result<(), XferStatus> {
    let mut present = value.is_some();
    xfer.xfer_bool(&mut present)?;
    if present {
        let mut power = value.clone().unwrap_or(PendingSpecialPower {
            power_id: 0,
            options: 0,
            source_object_id: 0,
        });
        xfer.xfer_unsigned_int(&mut power.power_id)?;
        xfer.xfer_unsigned_int(&mut power.options)?;
        xfer.xfer_unsigned_int(&mut power.source_object_id)?;
        *value = Some(power);
    } else {
        *value = None;
    }
    Ok(())
}

fn xfer_pending_command(
    xfer: &mut dyn Xfer,
    value: &mut Option<PendingCommand>,
) -> Result<(), XferStatus> {
    let mut present = value.is_some();
    xfer.xfer_bool(&mut present)?;
    if present {
        let mut command = value.clone().unwrap_or(PendingCommand {
            command_type: CommandType::Invalid,
            options: 0,
            source_object_id: 0,
            cursor_name: String::new(),
            invalid_cursor_name: String::new(),
            radius_cursor_type: String::new(),
        });

        let mut command_type = command.command_type as u16;
        xfer.xfer_unsigned_short(&mut command_type)?;
        command.command_type = CommandType::try_from(command_type).unwrap_or(CommandType::Invalid);
        xfer.xfer_unsigned_int(&mut command.options)?;
        xfer.xfer_unsigned_int(&mut command.source_object_id)?;
        xfer.xfer_string(&mut command.cursor_name)?;
        xfer.xfer_string(&mut command.invalid_cursor_name)?;
        xfer.xfer_string(&mut command.radius_cursor_type)?;
        *value = Some(command);
    } else {
        *value = None;
    }
    Ok(())
}

/// Field-disjoint receivers for the two C++ UI chunks. These loans never
/// enter GameState's retained registry or outlive their save/load operation.
pub struct InGameUISnapshot<'a> {
    pending_place_template: &'a mut Option<String>,
    pending_place_source_object_id: &'a mut ObjectID,
    placement_start: &'a mut Option<ICoord2D>,
    placement_end: &'a mut Option<ICoord2D>,
    placement_angle: &'a mut f32,
    radius_cursor_active: &'a mut bool,
    radius_cursor_type: &'a mut String,
    attack_move_to_mode: &'a mut bool,
    force_attack_mode: &'a mut bool,
    force_move_to_mode: &'a mut bool,
    prefer_selection_mode: &'a mut bool,
    waypoint_mode: &'a mut bool,
    camera_rotating_left: &'a mut bool,
    camera_rotating_right: &'a mut bool,
    camera_zooming_in: &'a mut bool,
    camera_zooming_out: &'a mut bool,
    camera_tracking_drawable: &'a mut bool,
    prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click: &'a mut bool,
    pending_special_power: &'a mut Option<PendingSpecialPower>,
    pending_command: &'a mut Option<PendingCommand>,
}
pub struct RadarSnapshot<'a> {
    pings: &'a mut VecDeque<RadarPingEvent>,
}
impl InGameUISubsystem {
    pub fn local_player_id(&self) -> i32 {
        self.local_player_id
    }

    pub fn set_local_player_id(&mut self, player_id: i32) {
        self.local_player_id = player_id;
    }

    pub fn snapshot_parts(&mut self) -> (InGameUISnapshot<'_>, RadarSnapshot<'_>) {
        (
            InGameUISnapshot {
                pending_place_template: &mut self.pending_place_template,
                pending_place_source_object_id: &mut self.pending_place_source_object_id,
                placement_start: &mut self.placement_start,
                placement_end: &mut self.placement_end,
                placement_angle: &mut self.placement_angle,
                radius_cursor_active: &mut self.radius_cursor_active,
                radius_cursor_type: &mut self.radius_cursor_type,
                attack_move_to_mode: &mut self.attack_move_to_mode,
                force_attack_mode: &mut self.force_attack_mode,
                force_move_to_mode: &mut self.force_move_to_mode,
                prefer_selection_mode: &mut self.prefer_selection_mode,
                waypoint_mode: &mut self.waypoint_mode,
                camera_rotating_left: &mut self.camera_rotating_left,
                camera_rotating_right: &mut self.camera_rotating_right,
                camera_zooming_in: &mut self.camera_zooming_in,
                camera_zooming_out: &mut self.camera_zooming_out,
                camera_tracking_drawable: &mut self.camera_tracking_drawable,
                prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click: &mut self
                    .prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click,
                pending_special_power: &mut self.pending_special_power,
                pending_command: &mut self.pending_command,
            },
            RadarSnapshot {
                pings: &mut self.radar_pings,
            },
        )
    }
    pub fn with_borrowed_ui_snapshots<R>(
        &mut self,
        operation: impl FnOnce(&mut [game_engine::System::SaveGame::BorrowedSnapshotBlock<'_>]) -> R,
    ) -> R {
        use game_engine::System::SaveGame::BorrowedSnapshotBlock;
        let (mut ui, mut radar) = self.snapshot_parts();
        operation(&mut [
            BorrowedSnapshotBlock {
                block_name: "CHUNK_InGameUI",
                snapshot: &mut ui,
            },
            BorrowedSnapshotBlock {
                block_name: "CHUNK_Radar",
                snapshot: &mut radar,
            },
        ])
    }
}
impl XferSnapshotTrait for InGameUISnapshot<'_> {
    fn crc(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        self.xfer(xfer)
    }
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        let current_version: XferVersion = 1;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)?;

        xfer_option_string(xfer, self.pending_place_template)?;
        xfer.xfer_unsigned_int(self.pending_place_source_object_id)?;
        xfer_option_coord2d(xfer, self.placement_start)?;
        xfer_option_coord2d(xfer, self.placement_end)?;
        xfer.xfer_real(self.placement_angle)?;
        xfer_bool_flag(xfer, self.radius_cursor_active)?;
        xfer_string_value(xfer, self.radius_cursor_type)?;
        xfer_bool_flag(xfer, self.attack_move_to_mode)?;
        xfer_bool_flag(xfer, self.force_attack_mode)?;
        xfer_bool_flag(xfer, self.force_move_to_mode)?;
        xfer_bool_flag(xfer, self.prefer_selection_mode)?;
        xfer_bool_flag(xfer, self.waypoint_mode)?;
        xfer_bool_flag(xfer, self.camera_rotating_left)?;
        xfer_bool_flag(xfer, self.camera_rotating_right)?;
        xfer_bool_flag(xfer, self.camera_zooming_in)?;
        xfer_bool_flag(xfer, self.camera_zooming_out)?;
        xfer_bool_flag(xfer, self.camera_tracking_drawable)?;
        xfer_bool_flag(
            xfer,
            self.prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click,
        )?;
        xfer_pending_special_power(xfer, self.pending_special_power)?;
        xfer_pending_command(xfer, self.pending_command)?;

        if xfer.get_xfer_mode() == XferMode::Load && !*self.radius_cursor_active {
            self.radius_cursor_type.clear();
        }

        Ok(())
    }
    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        Ok(())
    }
}
fn xfer_in_game_ui_state(
    ui: &mut InGameUISubsystem,
    xfer: &mut dyn Xfer,
) -> Result<(), XferStatus> {
    ui.snapshot_parts().0.xfer(xfer)
}
fn radar_ping_kind_to_u8(kind: RadarPingKind) -> u8 {
    match kind {
        RadarPingKind::Generic => 0,
        RadarPingKind::Attack => 1,
        RadarPingKind::Ally => 2,
    }
}

fn radar_ping_kind_from_u8(value: u8) -> RadarPingKind {
    match value {
        1 => RadarPingKind::Attack,
        2 => RadarPingKind::Ally,
        _ => RadarPingKind::Generic,
    }
}

impl XferSnapshotTrait for RadarSnapshot<'_> {
    fn crc(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        self.xfer(xfer)
    }
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        let current_version: XferVersion = 1;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)?;

        let mut pings: Vec<RadarPingEvent> = if xfer.get_xfer_mode() == XferMode::Save {
            self.pings.iter().cloned().collect()
        } else {
            Vec::new()
        };

        let mut ping_count = pings.len() as u32;
        xfer.xfer_unsigned_int(&mut ping_count)?;

        if xfer.get_xfer_mode() == XferMode::Load {
            pings.clear();
            pings.reserve(ping_count as usize);
            for _ in 0..ping_count {
                let mut ping = RadarPingEvent {
                    position: Coord3D::new(0.0, 0.0, 0.0),
                    kind: RadarPingKind::Generic,
                    age_seconds: 0.0,
                };
                xfer.xfer_real(&mut ping.position.x)?;
                xfer.xfer_real(&mut ping.position.y)?;
                xfer.xfer_real(&mut ping.position.z)?;
                let mut kind_value = 0u8;
                xfer.xfer_unsigned_byte(&mut kind_value)?;
                ping.kind = radar_ping_kind_from_u8(kind_value);
                xfer.xfer_real(&mut ping.age_seconds)?;
                pings.push(ping);
            }
            *self.pings = pings.into_iter().collect();
        } else {
            for ping in &mut pings {
                xfer.xfer_real(&mut ping.position.x)?;
                xfer.xfer_real(&mut ping.position.y)?;
                xfer.xfer_real(&mut ping.position.z)?;
                let mut kind_value = radar_ping_kind_to_u8(ping.kind);
                xfer.xfer_unsigned_byte(&mut kind_value)?;
                xfer.xfer_real(&mut ping.age_seconds)?;
                ping.kind = radar_ping_kind_from_u8(kind_value);
            }
        }

        Ok(())
    }
    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        Ok(())
    }
}
fn xfer_radar_state(ui: &mut InGameUISubsystem, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
    ui.snapshot_parts().1.xfer(xfer)
}

// Immutable chunk contract, with no retained UI or process-selected receiver.
struct ReceivingUiSnapshotRequired;
impl XferSnapshotTrait for ReceivingUiSnapshotRequired {
    fn requires_operation_owner(&self) -> bool {
        true
    }
    fn crc(&mut self, _: &mut dyn Xfer) -> Result<(), XferStatus> {
        Err(XferStatus::InvalidData)
    }
    fn xfer(&mut self, _: &mut dyn Xfer) -> Result<(), XferStatus> {
        Err(XferStatus::InvalidData)
    }
    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        Err(XferStatus::InvalidData)
    }
}
pub fn register_in_game_ui_snapshot_block() {
    game_engine::System::get_game_state().add_snapshot_block(
        "CHUNK_InGameUI".into(),
        Box::new(ReceivingUiSnapshotRequired),
        game_engine::System::SnapshotType::SaveLoad,
    );
}
pub fn register_radar_snapshot_block() {
    game_engine::System::get_game_state().add_snapshot_block(
        "CHUNK_Radar".into(),
        Box::new(ReceivingUiSnapshotRequired),
        game_engine::System::SnapshotType::SaveLoad,
    );
}

fn xfer_tactical_view_state(xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
    // C++ View::xfer (View.cpp:236-256): version, angle, then look-at xyz.
    let current_version: XferVersion = 1;
    let mut version = current_version;
    xfer.xfer_version(&mut version, current_version)?;

    let mut angle = with_tactical_view_ref(|view| view.angle());
    xfer.xfer_real(&mut angle)?;

    let mut position = with_tactical_view_ref(|view| *view.position());
    xfer.xfer_real(&mut position.x)?;
    xfer.xfer_real(&mut position.y)?;
    xfer.xfer_real(&mut position.z)?;

    with_tactical_view(|view| {
        view.set_angle(angle);
        view.look_at(&Point3::new(position.x, position.y, position.z));
    });

    Ok(())
}

struct TacticalViewSnapshotBridge;

impl XferSnapshotTrait for TacticalViewSnapshotBridge {
    fn crc(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        self.xfer(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        xfer_tactical_view_state(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        Ok(())
    }
}

pub fn register_tactical_view_snapshot_block() {
    let mut state = game_engine::System::get_game_state();
    state.add_snapshot_block(
        "CHUNK_TacticalView".to_string(),
        Box::new(TacticalViewSnapshotBridge),
        game_engine::System::SnapshotType::SaveLoad,
    );
}

// Immutable contract marker. An operation must supply the receiving Client loan.
// Missing ownership is an error, never a singleton lookup or successful no-op.
struct GameClientSnapshotBridge;

impl XferSnapshotTrait for GameClientSnapshotBridge {
    fn requires_operation_owner(&self) -> bool {
        true
    }
    fn crc(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        self.xfer(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        let _ = xfer;
        Err(XferStatus::InvalidData)
    }

    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        Err(XferStatus::InvalidData)
    }
}

pub fn register_game_client_snapshot_block() {
    let mut state = game_engine::System::get_game_state();
    state.add_snapshot_block(
        "CHUNK_GameClient".to_string(),
        Box::new(GameClientSnapshotBridge),
        game_engine::System::SnapshotType::SaveLoad,
    );
}

/// Global chunk metadata carries no mutable terrain recipient. Main's native
/// archive passes its receiving height/water/scorch state through Xfer context.
struct TerrainVisualSnapshotBridge;
impl XferSnapshotTrait for TerrainVisualSnapshotBridge {
    fn requires_operation_owner(&self) -> bool {
        true
    }
    fn crc(&mut self, _xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        Err(XferStatus::InvalidData)
    }
    fn xfer(&mut self, _xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        Err(XferStatus::InvalidData)
    }
    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        Err(XferStatus::InvalidData)
    }
}
pub fn register_terrain_visual_snapshot_block() {
    let mut state = game_engine::System::get_game_state();
    state.add_snapshot_block(
        "CHUNK_TerrainVisual".to_string(),
        Box::new(TerrainVisualSnapshotBridge),
        game_engine::System::SnapshotType::SaveLoad,
    );
}

struct ParticleSystemSnapshotBridge;

impl XferSnapshotTrait for ParticleSystemSnapshotBridge {
    fn crc(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        self.xfer(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), XferStatus> {
        xfer_particle_system_manager_state(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), XferStatus> {
        Ok(())
    }
}

pub fn register_particle_system_snapshot_block() {
    let mut state = game_engine::System::get_game_state();
    state.add_snapshot_block(
        "CHUNK_ParticleSystem".to_string(),
        Box::new(ParticleSystemSnapshotBridge),
        game_engine::System::SnapshotType::SaveLoad,
    );
}

/// Thin wrapper around the existing font library module.
#[derive(Default)]
pub struct FontLibrarySubsystem {
    inner: crate::gui::font::FontLibrary,
}

impl FontLibrarySubsystem {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SubsystemInterface for FontLibrarySubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.init_mut()?;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.reset_mut()?;
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.update_mut()?;
        Ok(())
    }
}

/// Display string manager wrapper for legacy UI text.
#[derive(Default)]
pub struct DisplayStringManagerSubsystem;

impl DisplayStringManagerSubsystem {
    pub fn new() -> Self {
        Self
    }

    pub fn post_process_load(
        &mut self,
        info: &crate::draw_group_info::DrawGroupInfo,
        manager: &mut crate::gui::display_string::DisplayStringManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Prime shared display strings after the receiving core systems are up.
        for numeral in 0..=9 {
            let _ = manager.get_group_numeral_string(numeral, info);
        }
        let _ = manager.get_formation_letter_string(info);
        Ok(())
    }
}

impl SubsystemInterface for DisplayStringManagerSubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let mut manager = crate::gui::display_string::get_display_string_manager();
        manager.init()?;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let mut manager = crate::gui::display_string::get_display_string_manager();
        manager.reset()?;
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let mut manager = crate::gui::display_string::get_display_string_manager();
        manager.update()?;
        Ok(())
    }
}

/// Header template manager wrapper for unified UI font styles.
#[derive(Default)]
pub struct HeaderTemplateManagerSubsystem;

impl HeaderTemplateManagerSubsystem {
    pub fn new() -> Self {
        Self
    }
}

impl SubsystemInterface for HeaderTemplateManagerSubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        crate::gui::header_template::register_parser();
        crate::gui::header_template::HeaderTemplateManager::load_ini_unlocked()
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        crate::gui::header_template::HeaderTemplateManager::load_ini_unlocked()
    }

    /// C++ HeaderTemplateManager has no per-frame work; TheAudio is updated
    /// by its own engine's frame (GameEngine.cpp), never by this manager.
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }
}

/// Packed InGameUI PublicTimer residual for the live postDraw strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentationSuperweaponTimerResidual {
    pub name: String,
    pub countdown_text: String,
    pub ready: bool,
}

/// In-game UI subsystem bridge.
#[derive(Default)]
pub struct InGameUISubsystem {
    /// The logic world bound to this client (C++ the same GameEngine's
    /// TheInGameUI store); an unbound UI receives nothing from any world.
    logic_world: Option<std::sync::Weak<gamelogic::system::engine_stores::WorldServices>>,
    /// The owning client's text catalog (`GameClient::ensure_game_text_store`);
    /// C++ TheGameText of this instance.
    pub(crate) game_text: Option<Arc<std::sync::RwLock<GameText>>>,
    /// Local player index the translators stamp commands with (this client's
    /// `GameClient::set_local_player_id`; was a failed live-slot lookup).
    local_player_id: i32,
    /// Meta-event demo/cheat toggles (was process TLS in meta_event_impl/state).
    pub meta_demo: crate::meta_demo_state::MetaDemoState,
    /// EVA speaker (was process TLS THE_EVA + host/residual latches).
    pub eva: crate::eva::Eva,
    pub(crate) legacy_production_pause_requests: Vec<(u32, bool)>,
    pub(crate) host_control_bar_transport: Option<crate::gui::control_bar::HostControlBarTransport>,
    pub(crate) pending_control_bar_stage: Option<crate::gui::control_bar::ControlBarStage>,
    pub(crate) control_bar_events: crate::helpers::LiveControlBarEvents,
    pub(crate) control_bar_observer_look_at: Option<i32>,
    pub(crate) legacy_core_control_bar_ingress: crate::helpers::LegacyCoreControlBarIngress,
    /// C++ ControlBar m_genArrow (was process Mutex GEN_ARROW).
    pub(crate) gen_arrow: Option<crate::gui::game_window::Image>,
    pub(crate) live_hud: crate::gui::ingame_ui::LiveHud,
    pub(crate) superweapon_strip: crate::gui::ingame_ui::LiveSuperweaponStrip,
    pub(crate) status: crate::helpers::InGameUIStatusState,
    pub(crate) hints: Vec<crate::gui::HintData>,
    pub(crate) radar_acknowledgments: Vec<(Arc<()>, Vec<(usize, Arc<()>)>)>,
    pub(crate) radar_presented_keys: Vec<Arc<()>>,

    pub(crate) radar_presentation:
        Option<Arc<game_engine::common::system::radar::RadarPresentation>>,

    pub(crate) money_display_cache: Option<(i32, String)>,
    /// Wave 964: presentation selection residual (host empty dual-world).
    pub(crate) presentation_selected: Vec<crate::gui::ingame_ui::PresentationSelectedUnitResidual>,
    /// Wave 966: presentation unit catalog residual (host select-similar).
    pub(crate) presentation_unit_catalog: Vec<crate::gui::ingame_ui::PresentationUnitCatalogEntry>,
    /// Wave 968: local team residual.
    pub(crate) presentation_local_team_name: String,
    pub(crate) beacon_markers: Vec<BeaconMarker>,
    pub(crate) pending_beacon_events: VecDeque<BeaconNotification>,
    pub(crate) selection_events: VecDeque<SelectionEvent>,
    pub(crate) command_log: VecDeque<CommandLogEntry>,
    pub(crate) hud_messages: VecDeque<MessageText>,

    pub(crate) military_subtitles: VecDeque<(String, i32)>,
    /// Wave 1060: presentation floating cash/text residual.
    pub(crate) presentation_floating_texts: Vec<(String, [f32; 3], (u8, u8, u8, u8), u32, u32)>,
    /// Presentation MoneyPickUp / world Anim2D residual (template, pos, time, z-rise, fades, spawn).
    pub(crate) presentation_world_anims:
        Vec<game_engine::common::world_animation::WorldAnimationPresentation>,
    /// Presentation PublicTimer residual (name + READY/mm:ss).
    pub(crate) presentation_superweapon_timers: Vec<PresentationSuperweaponTimerResidual>,
    /// Per-receiving-client weather/time model-condition update from meta events.
    pub(crate) pending_model_condition_weather: Option<(Option<bool>, Option<bool>)>,
    /// Session model environment supplied by the Main instance driving this client.
    pub(crate) session_model_environment: Option<(i32, bool, bool, bool)>,
    /// Per-client TOD update requested by the demo meta event.
    pub(crate) pending_drawable_time_of_day: Option<game_engine::common::ini::TimeOfDay>,
    /// TOD command returned to the GameLogic owner after message processing.
    pub(crate) requested_session_time_of_day: Option<game_engine::common::ini::TimeOfDay>,
    pub(crate) tooltips_disabled_until: u32,
    pub(crate) radar_pings: VecDeque<RadarPingEvent>,
    pub(crate) pending_place_template: Option<String>,
    pub(crate) pending_place_source_object_id: ObjectID,
    pub(crate) placement_start: Option<ICoord2D>,
    pub(crate) placement_end: Option<ICoord2D>,
    pub(crate) placement_angle: f32,
    pub(crate) radius_cursor_active: bool,
    pub(crate) radius_cursor_type: String,
    pub(crate) attack_move_to_mode: bool,
    pub(crate) force_attack_mode: bool,
    pub(crate) force_move_to_mode: bool,
    pub(crate) prefer_selection_mode: bool,
    pub(crate) waypoint_mode: bool,
    pub(crate) camera_rotating_left: bool,
    pub(crate) camera_rotating_right: bool,
    pub(crate) camera_zooming_in: bool,
    pub(crate) camera_zooming_out: bool,
    pub(crate) camera_tracking_drawable: bool,
    pub(crate) prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click: bool,
    pub(crate) draw_rmb_scroll_anchor: bool,
    pub(crate) move_rmb_scroll_anchor: bool,
    pub(crate) max_select_count: i32,
    pub(crate) pending_special_power: Option<PendingSpecialPower>,
    pub(crate) pending_command: Option<PendingCommand>,
    /// C++ TheRecorder->getMode() == RECORDERMODETYPE_PLAYBACK.
    pub(crate) recorder_playback_active: bool,
    /// C++ TheLookAtTranslator->hasMouseMovedRecently().
    pub(crate) look_at_mouse_moved_recently: bool,
}

impl InGameUISubsystem {
    pub(crate) fn reset_menu_placement(&mut self) {
        self.pending_place_template = None;
        self.pending_place_source_object_id = 0;
        self.placement_start = None;
        self.placement_end = None;
        self.placement_angle = 0.0;
        self.pending_special_power = None;
    }

    pub fn tooltips_disabled_at(&self, frame: u32) -> bool {
        frame < self.tooltips_disabled_until
    }
    /// Source InGameUI::setInputEnabled edge, using the receiving logical flag.
    /// No second input-enabled authority is stored in this UI subsystem.
    pub fn apply_cinematic_input_edge(&mut self, was_enabled: bool, enabled: bool) {
        if was_enabled && !enabled {
            self.force_attack_mode = false;
            self.force_move_to_mode = false;
            self.waypoint_mode = false;
            self.prefer_selection_mode = false;
            self.camera_rotating_left = false;
            self.camera_rotating_right = false;
            self.camera_zooming_in = false;
            self.camera_zooming_out = false;
        }
    }
    pub fn clear_cinematic_selection_and_modes(&mut self) {
        self.presentation_selected.clear();
        self.attack_move_to_mode = false;
        self.waypoint_mode = false;
        self.pending_command = None;
        self.pending_special_power = None;
    }

    pub fn map_cant_build_message(message: &str) -> String {
        crate::helpers::map_cant_build_message(message)
    }

    pub fn beacon_distance_sq(a: &Coord3D, b: &Coord3D) -> f32 {
        let dx = a.x - b.x;
        let dy = a.y - b.y;
        let dz = a.z - b.z;
        dx * dx + dy * dy + dz * dz
    }

    pub fn find_beacon_index(&self, player_id: i32, position: &Coord3D) -> Option<usize> {
        let threshold_sq = BEACON_MATCH_THRESHOLD * BEACON_MATCH_THRESHOLD;
        self.beacon_markers.iter().position(|marker| {
            marker.player_id == player_id
                && Self::beacon_distance_sq(&marker.position, position) <= threshold_sq
        })
    }

    pub fn upsert_beacon(&mut self, marker: BeaconMarker) {
        if let Some(index) = self.find_beacon_index(marker.player_id, &marker.position) {
            self.beacon_markers[index] = marker;
        } else {
            self.beacon_markers.push(marker);
        }
    }

    pub fn remove_beacon(&mut self, player_id: i32, position: &Coord3D) -> bool {
        if let Some(index) = self.find_beacon_index(player_id, position) {
            self.beacon_markers.remove(index);
            true
        } else {
            false
        }
    }

    /// Snapshot the current beacon markers for HUD/radar rendering.
    pub fn snapshot_beacons(&self) -> Vec<BeaconMarker> {
        self.beacon_markers.clone()
    }

    /// Drain notifications that higher-level UI components may transform into
    /// actual HUD messages.
    pub fn drain_beacon_events(&mut self) -> Vec<BeaconNotification> {
        self.pending_beacon_events.drain(..).collect()
    }

    pub fn drain_selection_events(&mut self) -> Vec<SelectionEvent> {
        self.selection_events.drain(..).collect()
    }

    pub fn drain_command_log(&mut self) -> Vec<CommandLogEntry> {
        self.command_log.drain(..).collect()
    }

    pub fn drain_hud_messages(&mut self) -> Vec<String> {
        self.hud_messages.drain(..).map(|m| m.text).collect()
    }

    pub fn push_radar_ping(&mut self, ping: RadarPingEvent) {
        const MAX_PINGS: usize = 32;
        if self.radar_pings.len() >= MAX_PINGS {
            self.radar_pings.pop_front();
        }
        self.radar_pings.push_back(ping);
    }

    pub fn drain_radar_pings(&mut self) -> Vec<RadarPingEvent> {
        self.radar_pings.drain(..).collect()
    }

    pub fn record_selection(&mut self, upper_left: ICoord2D, lower_right: ICoord2D) {
        const MAX_SELECTION_EVENTS: usize = 32;
        if self.selection_events.len() == MAX_SELECTION_EVENTS {
            self.selection_events.pop_front();
        }
        self.selection_events.push_back(SelectionEvent {
            upper_left,
            lower_right,
        });
    }

    pub fn record_command(&mut self, entry: CommandLogEntry) {
        const MAX_COMMAND_EVENTS: usize = 64;
        if self.command_log.len() == MAX_COMMAND_EVENTS {
            self.command_log.pop_front();
        }
        self.command_log.push_back(entry);
    }

    /// C++ `InGameUI.h:622` MAX_UI_MESSAGES.
    const MAX_UI_MESSAGES: usize = 6;
    /// C++ `InGameUI.cpp:899` GameMakeColor(255, 255, 255, 255).
    const MESSAGE_COLOR1: u32 = 0xFFFF_FFFF;
    /// Retail InGameUI.ini `MessageColor2` 180,180,255 (overrides ctor gray).
    const MESSAGE_COLOR2: u32 = 0xFFB4_B4FF;
    /// C++ constructor default `m_messageDelayMS` (InGameUI.cpp:906).
    const MESSAGE_DELAY_MS: i32 = 5000;

    /// C++ `InGameUI::update` fade (InGameUI.cpp:1632-1657): after
    /// `messageTimeout` drop alpha, remove when it hits 0.
    pub fn expire_hud_messages(&mut self, current_frame: u32) {
        let timeout =
            crate::gui::ingame_ui::InGameUI::message_timeout_frames(Self::MESSAGE_DELAY_MS);
        self.hud_messages.retain_mut(|msg| {
            let age = current_frame.saturating_sub(msg.creation_frame);
            let orig_a = ((msg.original_color >> 24) & 0xFF) as u8;
            let r = ((msg.original_color >> 16) & 0xFF) as u8;
            let g = ((msg.original_color >> 8) & 0xFF) as u8;
            let b = (msg.original_color & 0xFF) as u8;
            let new_a = crate::gui::ingame_ui::InGameUI::message_alpha_at_age(orig_a, age, timeout);
            if new_a == 0 {
                false
            } else {
                msg.color =
                    ((new_a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                true
            }
        });
    }

    pub fn push_hud_message(&mut self, message: String, frame: u32) {
        self.push_hud_message_at(message, frame);
    }
    pub fn push_hud_message_at(&mut self, message: String, frame: u32) {
        self.expire_hud_messages(frame);
        // C++ newest is index 0; we keep newest at the back.
        let newest = self
            .hud_messages
            .back()
            .map(|m| m.original_color)
            .unwrap_or(0);
        let color = crate::gui::ingame_ui::InGameUI::next_message_color(
            self.hud_messages.is_empty(),
            newest,
            Self::MESSAGE_COLOR1,
            Self::MESSAGE_COLOR2,
        );
        if self.hud_messages.len() == Self::MAX_UI_MESSAGES {
            self.hud_messages.pop_front();
        }
        self.hud_messages.push_back(MessageText {
            text: message,
            color,
            original_color: color,
            creation_frame: frame,
        });
    }

    pub fn push_military_subtitle(
        &mut self,
        label: &str,
        duration_ms: i32,
        frame: u32,
        manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        crate::gui::ingame_ui::start_military_subtitle(
            &mut self.live_hud,
            label,
            duration_ms,
            frame,
            manager,
        );
        const MAX_MILITARY_SUBTITLES: usize = 8;
        if self.military_subtitles.len() == MAX_MILITARY_SUBTITLES {
            self.military_subtitles.pop_front();
        }
        self.military_subtitles
            .push_back((label.to_string(), duration_ms));
        let duration_frames = ((duration_ms.max(0) as u32).saturating_mul(30)) / 1000;
        self.disable_tooltips_until(frame.saturating_add(duration_frames));
    }

    /// Wave 1060: stamp presentation floating text residual.
    pub fn replace_floating_texts_from_presentation(
        &mut self,
        entries: &[(String, [f32; 3], (u8, u8, u8, u8), u32, u32)],
    ) {
        self.presentation_floating_texts = entries.to_vec();
    }

    pub fn presentation_floating_texts(&self) -> &[(String, [f32; 3], (u8, u8, u8, u8), u32, u32)] {
        &self.presentation_floating_texts
    }

    pub fn replace_world_anims_from_presentation(
        &mut self,
        entries: &[game_engine::common::world_animation::WorldAnimationPresentation],
    ) {
        self.presentation_world_anims = entries.to_vec();
    }

    pub fn presentation_world_anims(
        &self,
    ) -> &[game_engine::common::world_animation::WorldAnimationPresentation] {
        &self.presentation_world_anims
    }
    pub fn hud_messages(&self) -> &VecDeque<MessageText> {
        &self.hud_messages
    }

    pub fn military_subtitles(&self) -> &VecDeque<(String, i32)> {
        &self.military_subtitles
    }

    /// C++ `removeMilitarySubtitle` — drop the leftover raw-label queue.
    pub fn clear_military_subtitles(&mut self) {
        self.military_subtitles.clear();
    }

    pub fn replace_superweapon_timers_from_presentation(
        &mut self,
        timers: &[PresentationSuperweaponTimerResidual],
    ) {
        self.presentation_superweapon_timers = timers.to_vec();
    }

    pub fn presentation_superweapon_timers(&self) -> &[PresentationSuperweaponTimerResidual] {
        &self.presentation_superweapon_timers
    }

    /// Wave 964: stamp presentation selection residual.
    pub fn set_presentation_selection_residual(
        &mut self,
        units: Vec<crate::gui::ingame_ui::PresentationSelectedUnitResidual>,
    ) {
        self.presentation_selected = units;
    }

    pub fn presentation_selection_residual(
        &self,
    ) -> &[crate::gui::ingame_ui::PresentationSelectedUnitResidual] {
        &self.presentation_selected
    }

    /// Wave 966: stamp presentation unit catalog residual.
    pub fn set_presentation_unit_catalog(
        &mut self,
        units: Vec<crate::gui::ingame_ui::PresentationUnitCatalogEntry>,
    ) {
        self.presentation_unit_catalog = units;
    }

    pub fn set_presentation_local_team_name(&mut self, team_name: impl Into<String>) {
        self.presentation_local_team_name = team_name.into();
    }

    /// C++ InGameUI.cpp:2462 host-feed — leftover InGameUI setters.
    pub fn set_recorder_playback_active(&mut self, active: bool) {
        self.recorder_playback_active = active;
    }

    pub fn set_look_at_mouse_moved_recently(&mut self, moved_recently: bool) {
        self.look_at_mouse_moved_recently = moved_recently;
    }

    pub fn presentation_local_team_name(&self) -> &str {
        &self.presentation_local_team_name
    }

    pub fn presentation_unit_catalog(
        &self,
    ) -> &[crate::gui::ingame_ui::PresentationUnitCatalogEntry] {
        &self.presentation_unit_catalog
    }

    /// C++ HintSpy.cpp:26-35 — live host hover tooltip from presentation catalog.
    pub fn create_mouseover_hint(
        &mut self,
        drawable_id: Option<u32>,
        is_location_hint: bool,
        logic_frame: u32,
        client_frame: u32,
        mouse: &mut crate::input::Mouse,
        facts: &crate::gui::ingame_ui::ReceivingMouseoverFacts,
        drawable_manager: &mut crate::drawable::DrawableManager,
    ) {
        if self.tooltips_disabled_until > logic_frame {
            return;
        }
        // C++ InGameUI.cpp:2462 — playback keeps hover until the viewer moves.
        if self.recorder_playback_active && !self.look_at_mouse_moved_recently {
            return;
        }
        let catalog = self.presentation_unit_catalog.clone();
        let mut receiving = crate::message_stream::ReceivingUi::new_for_owner(
            self,
            drawable_manager,
            None,
            logic_frame,
            client_frame,
        );
        let _ = crate::gui::ingame_ui::InGameUI::apply_catalog_mouseover_tooltip(
            &catalog,
            drawable_id,
            is_location_hint,
            &mut receiving,
            mouse,
            Some(facts),
        );
    }

    pub fn disable_tooltips_until(&mut self, frame_num: u32) {
        if frame_num > self.tooltips_disabled_until {
            self.tooltips_disabled_until = frame_num;
        }
    }

    pub fn clear_tooltips_disabled(&mut self) {
        self.tooltips_disabled_until = 0;
    }

    pub fn are_tooltips_disabled(&self, logic_frame: u32) -> bool {
        logic_frame < self.tooltips_disabled_until
    }

    pub fn get_pending_place_template(&self) -> Option<String> {
        self.pending_place_template.clone()
    }

    pub fn get_pending_place_source_object_id(&self) -> ObjectID {
        self.pending_place_source_object_id
    }

    pub fn set_pending_place(
        &mut self,
        template_name: Option<String>,
        source_object_id: Option<ObjectID>,
    ) {
        self.pending_place_template = template_name;
        self.pending_place_source_object_id = source_object_id.unwrap_or(0);
        self.placement_start = None;
        self.placement_end = None;
        self.placement_angle = 0.0;
    }

    pub fn get_pending_special_power(&self) -> Option<PendingSpecialPower> {
        self.pending_special_power.clone()
    }

    pub fn set_pending_special_power_state(&mut self, pending: Option<PendingSpecialPower>) {
        self.pending_special_power = pending;
    }

    pub fn clear_pending_special_power(&mut self) {
        self.pending_special_power = None;
    }

    pub fn get_pending_command(&self) -> Option<PendingCommand> {
        self.pending_command.clone()
    }

    pub fn set_pending_command_state(&mut self, pending: Option<PendingCommand>) {
        self.pending_command = pending;
    }

    pub fn clear_pending_command_state(&mut self) {
        self.pending_command = None;
    }

    pub fn is_placement_anchored(&self) -> bool {
        self.placement_start.is_some()
    }

    pub fn set_placement_start(&mut self, start: Option<ICoord2D>) {
        self.placement_start = start.clone();
        if start.is_none() {
            self.placement_end = None;
        } else if self.placement_end.is_none() {
            self.placement_end = start;
        }
    }

    pub fn set_placement_end(&mut self, end: Option<ICoord2D>) {
        self.placement_end = end;
    }

    pub fn get_placement_points(&self) -> Option<(ICoord2D, ICoord2D)> {
        let start = self.placement_start.clone()?;
        let end = self.placement_end.clone().unwrap_or_else(|| start.clone());
        Some((start, end))
    }

    pub fn get_placement_angle(&self) -> f32 {
        self.placement_angle
    }

    pub fn set_placement_angle(&mut self, angle: f32) {
        self.placement_angle = angle;
    }

    pub fn set_radius_cursor_active_state(&mut self, radius_cursor_type: Option<String>) {
        match radius_cursor_type {
            Some(radius_cursor_type) => {
                let radius_type = radius_cursor_type.trim().to_string();
                self.radius_cursor_active =
                    !radius_type.is_empty() && !radius_type.eq_ignore_ascii_case("NONE");
                self.radius_cursor_type = radius_type;
            }
            None => {
                self.radius_cursor_active = true;
                self.radius_cursor_type.clear();
            }
        }
    }

    pub fn set_radius_cursor_none(&mut self) {
        self.radius_cursor_active = false;
        self.radius_cursor_type.clear();
    }

    pub fn display_cant_build_message(&mut self, message: &str, frame: u32) {
        let key = Self::map_cant_build_message(message);
        self.message(&key, frame);
    }

    /// Bind the owning client's catalog.
    /// Bind the logic world this client presents.
    pub fn bind_logic_world(
        &mut self,
        world: &Arc<gamelogic::system::engine_stores::WorldServices>,
    ) {
        self.logic_world = Some(Arc::downgrade(world));
    }

    /// The bound logic world, while it lives.
    pub fn logic_world(&self) -> Option<Arc<gamelogic::system::engine_stores::WorldServices>> {
        self.logic_world.as_ref().and_then(std::sync::Weak::upgrade)
    }

    /// Visibility queries for the logic world bound to this receiving UI.
    pub fn shroud_visibility(&self) -> Option<generals_sim::shroud::ShroudVisibility> {
        self.logic_world().map(|world| world.shroud_visibility())
    }

    /// Narrow shroud mutations for the logic world bound to this receiving UI.
    pub fn shroud_control(&self) -> Option<generals_sim::shroud::ShroudControl> {
        self.logic_world().map(|world| world.shroud_control())
    }

    /// C++ `TheAudio` of the engine this UI receives.
    pub fn the_audio(&self) -> Option<gamelogic::helpers::TheAudio> {
        self.logic_world().map(|world| gamelogic::helpers::TheAudio::of(&world))
    }

    /// C++ `InGameUI::militarySubtitle` typing clicks for the live HUD
    /// caption, in the engine this UI presents.
    pub(crate) fn play_live_hud_typing_sounds(&mut self) {
        let typed = crate::gui::ingame_ui::take_live_hud_typing_sounds(&mut self.live_hud);
        if typed == 0 {
            return;
        }
        let Some(audio) = self.the_audio() else {
            return;
        };
        let event = gamelogic::common::audio::AudioEventRts::new("MilitarySubtitlesTyping");
        for _ in 0..typed {
            let _ = audio.add_audio_event(&event);
        }
    }

    pub fn admit_game_text(&mut self, store: Arc<std::sync::RwLock<GameText>>) {
        self.game_text = Some(store);
    }

    /// C++ `TheGameText->fetch(key, &exists)` against the owning client's
    /// catalog; an unbound UI has no strings.
    pub fn game_text(&self, key: &str) -> (String, bool) {
        match self.game_text.as_deref() {
            Some(store) => store
                .write()
                .unwrap_or_else(|error| error.into_inner())
                .fetch_with_exists_owned(key),
            None => (format!("MISSING: '{}'", key.trim()), false),
        }
    }

    pub fn message(&mut self, text: &str, frame: u32) {
        // C++ InGameUI::message displays the already-formatted UnicodeString.
        // Fetch labels; pass through formatted HUD text so %s substitution survives.
        let (fetched, exists) = self.game_text(text);
        self.push_hud_message_at(if exists { fetched } else { text.to_string() }, frame);
    }

    pub fn free_message_resources(&mut self) {
        self.hud_messages.clear();
    }

    pub fn clear_attack_move_to_mode(&mut self) {
        self.attack_move_to_mode = false;
    }

    pub fn is_in_attack_move_to_mode(&self) -> bool {
        self.attack_move_to_mode
    }

    pub fn set_attack_move_to_mode(&mut self, enabled: bool) {
        self.attack_move_to_mode = enabled;
    }

    pub fn is_in_force_attack_mode(&self) -> bool {
        self.force_attack_mode
    }

    pub fn is_in_force_move_to_mode(&self) -> bool {
        self.force_move_to_mode
    }

    pub fn is_in_prefer_selection_mode(&self) -> bool {
        self.prefer_selection_mode
    }

    pub fn set_force_attack_mode(&mut self, enabled: bool) {
        self.force_attack_mode = enabled;
    }

    pub fn set_force_move_to_mode(&mut self, enabled: bool) {
        self.force_move_to_mode = enabled;
    }

    pub fn set_prefer_selection_mode(&mut self, enabled: bool) {
        self.prefer_selection_mode = enabled;
    }

    pub fn is_in_waypoint_mode(&self) -> bool {
        self.waypoint_mode
    }

    pub fn set_waypoint_mode(&mut self, enabled: bool) {
        self.waypoint_mode = enabled;
    }

    pub fn is_camera_rotating_left(&self) -> bool {
        self.camera_rotating_left
    }

    pub fn set_camera_rotate_left(&mut self, set: bool) {
        self.camera_rotating_left = set;
    }

    pub fn is_camera_rotating_right(&self) -> bool {
        self.camera_rotating_right
    }

    pub fn set_camera_rotate_right(&mut self, set: bool) {
        self.camera_rotating_right = set;
    }

    pub fn is_camera_zooming_in(&self) -> bool {
        self.camera_zooming_in
    }

    pub fn set_camera_zoom_in(&mut self, set: bool) {
        self.camera_zooming_in = set;
    }

    pub fn is_camera_zooming_out(&self) -> bool {
        self.camera_zooming_out
    }

    pub fn set_camera_zoom_out(&mut self, set: bool) {
        self.camera_zooming_out = set;
    }

    pub fn is_camera_tracking_drawable(&self) -> bool {
        self.camera_tracking_drawable
    }

    pub fn set_camera_tracking_drawable(&mut self, set: bool) {
        self.camera_tracking_drawable = set;
    }

    pub fn get_frame_selection_changed(&self) -> u32 {
        0
    }

    pub fn set_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(
        &mut self,
        enabled: bool,
    ) {
        self.prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click = enabled;
    }

    pub fn get_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(&self) -> bool {
        self.prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click
    }

    pub fn set_draw_rmb_scroll_anchor(&mut self, enabled: bool) {
        self.draw_rmb_scroll_anchor = enabled;
    }

    pub fn get_draw_rmb_scroll_anchor(&self) -> bool {
        self.draw_rmb_scroll_anchor
    }

    pub fn set_move_rmb_scroll_anchor(&mut self, enabled: bool) {
        self.move_rmb_scroll_anchor = enabled;
    }

    pub fn get_move_rmb_scroll_anchor(&self) -> bool {
        self.move_rmb_scroll_anchor
    }

    pub fn set_max_select_count(&mut self, max_select_count: i32) {
        self.max_select_count = max_select_count;
    }

    pub fn get_max_select_count(&self) -> i32 {
        self.max_select_count
    }

    pub fn clear_runtime_state(&mut self) {
        crate::gui::control_bar::clear_host_control_bar_requests(self);
        self.legacy_production_pause_requests.clear();

        self.pending_control_bar_stage = None;
        self.control_bar_events = Default::default();
        self.control_bar_observer_look_at = None;
        self.legacy_core_control_bar_ingress = Default::default();
        self.gen_arrow = None;
        crate::gui::ingame_ui::reset_live_hud(&mut self.live_hud);
        self.superweapon_strip = Default::default();
        self.status = Default::default();
        self.hints.clear();
        self.radar_presentation = None;
        self.radar_presented_keys.clear();
        self.radar_acknowledgments.clear();
        self.money_display_cache = None;
        self.beacon_markers.clear();
        self.pending_beacon_events.clear();
        self.selection_events.clear();
        self.command_log.clear();
        self.hud_messages.clear();
        self.military_subtitles.clear();
        self.presentation_floating_texts.clear();
        self.presentation_world_anims.clear();
        self.presentation_superweapon_timers.clear();
        self.pending_model_condition_weather = None;
        self.session_model_environment = None;
        self.pending_drawable_time_of_day = None;
        self.requested_session_time_of_day = None;
        self.radar_pings.clear();
        self.pending_place_template = None;
        self.pending_place_source_object_id = 0;
        self.placement_start = None;
        self.placement_end = None;
        self.placement_angle = 0.0;
        self.radius_cursor_active = false;
        self.radius_cursor_type.clear();
        self.attack_move_to_mode = false;
        self.force_attack_mode = false;
        self.force_move_to_mode = false;
        self.prefer_selection_mode = false;
        self.waypoint_mode = false;
        self.camera_rotating_left = false;
        self.camera_rotating_right = false;
        self.camera_zooming_in = false;
        self.camera_zooming_out = false;
        self.camera_tracking_drawable = false;
        self.prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click = false;
        self.draw_rmb_scroll_anchor = false;
        self.move_rmb_scroll_anchor = false;
        self.max_select_count = -1;
        self.pending_special_power = None;
        self.pending_command = None;
    }
}

impl InGameUISubsystem {
    /// Original post-draw UI phase borrows the receiving tree directly.
    pub fn update_receiving(
        &mut self,
        manager: &mut crate::gui::window_manager::WindowManager,
        diplomacy: &mut crate::gui::callbacks::diplomacy::DiplomacyCallbacks,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.update_money_and_power_windows(manager);
        crate::gui::callbacks::diplomacy::tick_diplomacy_animation(manager, diplomacy);
        Ok(())
    }
}

impl SubsystemInterface for InGameUISubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(settings) = game_engine::common::ini::ini_in_game_ui::get_in_game_ui_settings()
        {
            use crate::gui::font::FontDesc;
            use game_engine::common::ini::ini_language;
            let color = settings.military_caption_color;
            let mut fonts = [
                FontDesc::new(
                    &settings.military_caption_title_font,
                    settings.military_caption_title_point_size,
                    settings.military_caption_title_bold,
                ),
                FontDesc::new(
                    &settings.military_caption_font,
                    settings.military_caption_point_size,
                    settings.military_caption_bold,
                ),
            ];
            let mut resolution_adjustment = 0.7;
            if let Some(language) = ini_language::get_global_language_read() {
                resolution_adjustment = language.resolution_font_size_adjustment;
                for (font, localized) in fonts.iter_mut().zip([
                    &language.military_caption_title_font,
                    &language.military_caption_font,
                ]) {
                    if !localized.name.is_empty() && *localized != ini_language::FontDesc::default() {
                        *font = FontDesc::new(&localized.name, localized.size, localized.bold);
                    }
                }
            }
            crate::gui::ingame_ui::apply_military_caption_style(
                &mut self.live_hud,
                (
                    settings.military_caption_position.x as f32,
                    settings.military_caption_position.y as f32,
                ),
                ((color.alpha as u32) << 24)
                    | ((color.red as u32) << 16)
                    | ((color.green as u32) << 8)
                    | color.blue as u32,
                fonts,
                resolution_adjustment,
            );
        }
        self.clear_runtime_state();
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.clear_runtime_state();
        self.clear_tooltips_disabled();
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        Err("InGameUI update requires its receiving WindowManager; call update_receiving".into())
    }
}

impl InGameUI for InGameUISubsystem {
    fn disregard_drawable(
        &mut self,
        drawable: &dyn Drawable,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let object_id = drawable.get_object_id().unwrap_or(drawable.get_id().0);
        self.presentation_selected
            .retain(|entry| entry.object_id != object_id);
        self.presentation_unit_catalog
            .retain(|entry| entry.object_id != object_id);
        if self.get_moused_over_drawable_id() == object_id {
            self.set_moused_over_drawable_id(0);
        }
        Ok(())
    }

    fn handle_beacon_notification(
        &mut self,
        notification: &BeaconNotification,
        frame: u32,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.pending_beacon_events.push_back(notification.clone());

        match notification {
            BeaconNotification::Placed(marker) => {
                self.upsert_beacon(marker.clone());
                let text = marker
                    .text
                    .as_deref()
                    .map(|t| format!(" '{t}'"))
                    .unwrap_or_default();
                let msg = format!(
                    "Beacon placed by player {} at ({:.1}, {:.1}, {:.1}){}",
                    marker.player_id, marker.position.x, marker.position.y, marker.position.z, text
                );
                log::info!("{msg}");
                self.push_hud_message_at(msg, frame);
            }
            BeaconNotification::Removed {
                player_id,
                position,
            } => {
                let removed = self.remove_beacon(*player_id, position);
                let msg = if removed {
                    format!(
                        "Beacon removed for player {} near ({:.1}, {:.1}, {:.1})",
                        player_id, position.x, position.y, position.z
                    )
                } else {
                    format!(
                        "Beacon remove notification without matching marker (player {}, position {:.1},{:.1},{:.1})",
                        player_id, position.x, position.y, position.z
                    )
                };
                if removed {
                    log::info!("{msg}");
                } else {
                    log::warn!("{msg}");
                }
                self.push_hud_message_at(msg, frame);
            }
            BeaconNotification::TextUpdated {
                player_id,
                position,
                text,
            } => {
                if let Some(index) = self.find_beacon_index(*player_id, position) {
                    self.beacon_markers[index].text = Some(text.clone());
                } else {
                    log::warn!(
                        "Beacon text update without marker (player {}, position {:.1},{:.1},{:.1})",
                        player_id,
                        position.x,
                        position.y,
                        position.z
                    );
                }
                let msg = format!(
                    "Beacon text updated for player {} near ({:.1}, {:.1}, {:.1}): {}",
                    player_id, position.x, position.y, position.z, text
                );
                log::info!("{msg}");
                self.push_hud_message_at(msg, frame);
            }
        }
        Ok(())
    }
}

/// Represents a marquee selection performed by the player.
#[derive(Debug, Clone)]
pub struct SelectionEvent {
    pub upper_left: ICoord2D,
    pub lower_right: ICoord2D,
}

/// High-level command log derived from the player's UI interactions.
#[derive(Debug, Clone)]
pub enum CommandLogEntry {
    Move { position: Coord3D, queued: bool },
    ForceAttackGround { position: Coord3D },
    Attack { target_id: u32, queued: bool },
    Stop,
}

/// Simplified radar ping event forwarded to HUD/minimap layers.
#[derive(Debug, Clone)]
pub struct RadarPingEvent {
    pub position: Coord3D,
    pub kind: RadarPingKind,
    pub age_seconds: f32,
}

#[derive(Debug, Clone, Copy)]
pub enum RadarPingKind {
    Generic,
    Attack,
    Ally,
}

/// Client audio bridge. Playback is delivered through the existing Common
/// backend; diagnostic state belongs to this subsystem's client.
pub struct AudioSubsystem {
    debug_state: AudioDebugState,
    /// Application service belonging to this receiving GameClient.
    common_audio_device: Option<Arc<Mutex<AudioManager>>>,
    instance: AudioInstance,
    // A client-only reset retires these submissions without stopping other
    // producers that share the same admission scope.
    direct_handles: Vec<u32>,
}

impl AudioSubsystem {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            debug_state: AudioDebugState::new(),
            common_audio_device: None,
            instance: AudioInstance::default(),
            direct_handles: Vec::new(),
        })
    }

    pub fn bind_common_audio_device(&mut self, device: Arc<Mutex<AudioManager>>) {
        self.bind_common_audio_instance(device, AudioInstance::default());
    }

    pub(crate) fn bind_common_audio_instance(
        &mut self,
        device: Arc<Mutex<AudioManager>>,
        instance: AudioInstance,
    ) {
        self.retire_direct_audio();
        self.common_audio_device = Some(device);
        self.instance = instance;
    }

    pub(crate) fn retire_direct_audio(&mut self) {
        if self.direct_handles.is_empty() {
            return;
        }
        if let Some(device) = &self.common_audio_device {
            let mut device = device
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            self.direct_handles
                .retain(|handle| device.contains_audio_handle(*handle));
            device.retire_audio_handles(&self.direct_handles);
        }
        self.direct_handles.clear();
    }

    pub fn debug_snapshot(&self) -> AudioDebugSnapshot {
        let state = &self.debug_state;
        AudioDebugSnapshot {
            total_events: state.total_events,
            recent_events: state.recent_events.iter().cloned().collect(),
        }
    }

    fn record_event(&mut self, event: &str, position: Option<Coord3D>) {
        let state = &mut self.debug_state;
        state.total_events = state.total_events.saturating_add(1);
        let timestamp_ms = state.start_time.elapsed().as_millis() as u64;
        state.recent_events.push_back(AudioDebugRecord {
            name: event.to_string(),
            position,
            timestamp_ms,
        });
        if state.recent_events.len() > MAX_AUDIO_DEBUG_EVENTS {
            state.recent_events.pop_front();
        }
    }
}

impl SubsystemInterface for AudioSubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // Nothing to do – the manager is ready after construction.
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.retire_direct_audio();
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(device) = self.common_audio_device.as_ref() {
            let mut audio = device.lock().map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "receiving Common AudioManager lock poisoned",
                )
            })?;
            audio.update();
        }
        Ok(())
    }
}

impl Drop for AudioSubsystem {
    fn drop(&mut self) {
        self.retire_direct_audio();
    }
}

impl crate::audio::GameAudio for AudioSubsystem {
    fn play_event(
        &mut self,
        event: &str,
        position: Option<Coord3D>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.record_event(event, position.clone());
        let translated = translate_audio_event(event);
        let Some(device) = self.common_audio_device.as_ref() else {
            log::debug!("AudioSubsystem::play_event: {translated} [no receiving audio manager]");
            return Ok(());
        };
        let mut audio_event =
            game_engine::common::audio::AudioEventRts::with_event_name(translated);
        audio_event.admit_instance(&self.instance);
        if let Some(pos) = position.as_ref() {
            audio_event.set_position(&game_engine::common::audio::Coord3D {
                x: pos.x,
                y: pos.y,
                z: pos.z,
            });
        }
        let mut audio = device.lock().map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                "receiving Common AudioManager lock poisoned",
            )
        })?;
        self.direct_handles
            .retain(|handle| audio.contains_audio_handle(*handle));
        let handle = if position.is_none() {
            audio.add_audio_event_for_instance(
                &audio_event,
                &game_engine::common::audio::AudioSubmissionLocality::without_player(),
                &self.instance,
            )
        } else {
            audio.add_audio_event(&audio_event)
        };
        if (1000..0xFFFF_FFF0).contains(&handle) {
            self.direct_handles.push(handle);
        }

        Ok(())
    }
}

const MAX_AUDIO_DEBUG_EVENTS: usize = 32;

#[derive(Clone)]
pub struct AudioDebugRecord {
    pub name: String,
    pub position: Option<Coord3D>,
    pub timestamp_ms: u64,
}

pub struct AudioDebugSnapshot {
    pub total_events: u64,
    pub recent_events: Vec<AudioDebugRecord>,
}

struct AudioDebugState {
    start_time: Instant,
    total_events: u64,
    recent_events: VecDeque<AudioDebugRecord>,
}

impl AudioDebugState {
    fn new() -> Self {
        Self {
            start_time: Instant::now(),
            total_events: 0,
            recent_events: VecDeque::new(),
        }
    }
}

/// Map high-level cues into concrete EVA/UI audio event ids used by the client.
fn translate_audio_event(event: &str) -> &str {
    match event {
        "EVA_BeaconPlaced" => "UI_BeaconPlaced",
        "EVA_BeaconRemoved" => "UI_BeaconRemoved",
        "Radar_Event" => "UI_RadarEvent",
        "Radar_Attack" => "UI_RadarAttack",
        "Radar_Ally" => "UI_RadarAllyRequest",
        "Radar_BaseAttacked" => "UI_RadarAttack",
        "Radar_EnemyDetected" => "UI_RadarEvent",
        "Radar_UnitCreated" => "UI_RadarEvent",
        "Radar_UnitDestroyed" => "UI_RadarEvent",
        other => other,
    }
}

/// Terrain visual bridge that implements the legacy trait.
#[derive(Default)]
pub struct TerrainVisualStub {
    registered_trees: HashMap<u32, TerrainTreeRegistration>,
    tree_buffer: W3DTreeBuffer,
    /// Empty chunk manager for the stub TerrainVisual trait surface when no
    /// live terrain system is published. Owned per stub, not process-wide.
    empty_chunks: crate::terrain::chunk::ChunkManager,
}

impl TerrainVisualStub {
    pub fn add_tree_registration(&mut self, tree: TerrainTreeRegistration) {
        add_tree_to_buffer(&mut self.tree_buffer, &tree);
        // C++ TheTerrainRenderObject is one object; GPU reads TerrainVisualImpl.
        with_live_tree_buffer(|live| add_tree_to_buffer(live, &tree));
        self.registered_trees.insert(tree.drawable_id, tree);
    }

    pub fn remove_tree_registration(&mut self, drawable_id: u32) {
        self.registered_trees.remove(&drawable_id);
        self.tree_buffer.remove_tree(drawable_id);
        with_live_tree_buffer(|live| live.remove_tree(drawable_id));
    }

    pub fn tree_registrations(&self) -> Vec<TerrainTreeRegistration> {
        self.registered_trees.values().cloned().collect()
    }

    pub fn tree_save_records(&self) -> Vec<TreeSaveRecord> {
        let records = self.tree_buffer.save_records();
        if !records.is_empty() || self.registered_trees.is_empty() {
            return records;
        }
        let mut registrations = self.tree_registrations();
        registrations.sort_by_key(|tree| tree.drawable_id);
        registrations
            .iter()
            .map(registration_to_tree_save_record)
            .collect()
    }

    pub fn tree_buffer_mut(&mut self) -> &mut W3DTreeBuffer {
        &mut self.tree_buffer
    }

    fn clear_tree_state(&mut self) {
        self.registered_trees.clear();
        self.tree_buffer.clear_all_trees();
        with_live_tree_buffer(|live| live.clear_all_trees());
    }

    fn drain_tree_fx_events_with(&mut self, mut dispatch: impl FnMut(&str, &Vec3)) -> usize {
        let events = self.tree_buffer.take_pending_fx_events();
        let count = events.len();
        for event in events {
            dispatch(&event.fx_name, &event.position);
        }
        count
    }

    fn drain_tree_fx_events(&mut self) {
        let Some(fx) = TheFXList::get() else {
            self.tree_buffer.take_pending_fx_events();
            return;
        };
        self.drain_tree_fx_events_with(|fx_name, position| {
            fx.do_fx_at_position(fx_name, position);
        });
    }
}

impl SubsystemInterface for TerrainVisualStub {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if terrain_guard.is_none() {
                *terrain_guard = Some(crate::terrain::terrain_visual::TerrainVisualSystem::new());
            }
            if let Some(terrain) = terrain_guard.as_mut() {
                terrain.init()?;
            }
        }
        crate::terrain::terrain_visual::init_terrain_visual_hooks();
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.clear_tree_state();
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_mut() {
                terrain.reset()?;
            }
        }
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_mut() {
                terrain.update()?;
            }
        }
        self.drain_tree_fx_events();
        Ok(())
    }
}

impl TerrainVisual for TerrainVisualStub {
    fn render(&mut self, view_matrix: &Mat4, projection_matrix: &Mat4) -> Result<(), TerrainError> {
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_mut() {
                return terrain.render(view_matrix, projection_matrix);
            }
        }
        Ok(())
    }

    fn get_height_at(&self, x: f32, y: f32) -> Result<f32, TerrainError> {
        if let Ok(terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_ref() {
                return terrain.get_height_at(x, y);
            }
        }
        Ok(0.0)
    }

    fn get_normal_at(&self, x: f32, y: f32) -> Result<Vec3, TerrainError> {
        if let Ok(terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_ref() {
                return terrain.get_normal_at(x, y);
            }
        }
        Ok(Vec3::Z)
    }

    fn is_valid_position(&self, x: f32, y: f32) -> bool {
        if let Ok(terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_ref() {
                return terrain.is_valid_position(x, y);
            }
        }
        x.is_finite() && y.is_finite()
    }

    fn chunk_manager(&self) -> &crate::terrain::chunk::ChunkManager {
        &self.empty_chunks
    }

    fn chunk_draw_count(&self) -> usize {
        if let Ok(terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_ref() {
                return terrain.chunk_draw_count();
            }
        }
        0
    }

    fn oversize_terrain(&mut self, amount: i32) {
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_mut() {
                terrain.oversize_terrain(amount);
            }
        }
    }
}

/// Video player subsystem state.
pub struct VideoPlayerSubsystem {
    slot: VideoPlayerHandle,
    search_paths: crate::video_player::VideoSearchPaths,
}

impl VideoPlayerSubsystem {
    pub fn new(slot: VideoPlayerHandle, search_paths: crate::video_player::VideoSearchPaths) -> Self {
        Self { slot, search_paths }
    }
}

impl SubsystemInterface for VideoPlayerSubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let initialized = self.slot.lock().map(|guard| guard.is_some()).unwrap_or(false);
        if initialized {
            if let Ok(mut guard) = self.slot.lock() {
                if let Some(player) = guard.as_mut() {
                    player.set_search_paths(self.search_paths.clone());
                }
            }
        } else {
            let catalogs = crate::video_player::VideoIniCatalogSources::from_game_file_system();
            crate::video_player::init_video_player_slot(&self.slot, &self.search_paths, &catalogs);
        }
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut guard) = self.slot.lock() {
            if let Some(player) = guard.as_mut() { player.reset(); }
        }
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut guard) = self.slot.lock() {
            if let Some(player) = guard.as_mut() { player.update(); }
        }
        Ok(())
    }
}

impl VideoPlayerInterface for VideoPlayerSubsystem {}

pub fn create_keyboard() -> crate::input::Keyboard {
    crate::input::Keyboard::new()
}

pub fn create_mouse() -> crate::input::Mouse {
    // OS delivery and client updates borrow this receiving client's virtual device.
    crate::input::Mouse::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::message_stream::CommandType;

    #[test]
    fn terrain_visual_bridge_fallback_normal_is_z_up_like_cpp_world() {
        crate::test_support::ensure_ambient_host();
        let terrain = TerrainVisualStub::default();

        assert_eq!(terrain.get_normal_at(10.0, 20.0).unwrap(), Vec3::Z);
    }

    #[test]
    fn terrain_visual_xfer_empty_state_starts_with_cpp_w3d_layout() {
        crate::test_support::ensure_ambient_host();
        if let Ok(mut terrain) = gamelogic::terrain::get_terrain_logic().write() {
            terrain.reset();
        }
        let mut terrain = TerrainVisualStub::default();
        let path = std::env::temp_dir().join(format!(
            "terrain_visual_xfer_empty_{}_{}.bin",
            std::process::id(),
            TheGameLogic::get_frame()
        ));

        {
            let mut save = game_engine::System::XferSave::new();
            save.open(path.to_string_lossy().into_owned()).unwrap();
            xfer_terrain_visual_state(&mut terrain, &mut save).unwrap();
            save.close().unwrap();
        }

        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);

        assert_eq!(
            bytes,
            vec![
                3, // C++ W3DTerrainVisual xfer version (W3DTerrainVisual.cpp:1178)
                1, // base TerrainVisual xfer version (TerrainVisual.cpp:99)
                0, // water grid disabled
                0, 0, 0, 0, // height-map byte count
                1, // BaseHeightMapRenderObjClass xfer version
                1, // W3DTreeBuffer xfer version
                0, 0, 0, 0, // numTrees
                1, // W3DPropBuffer xfer version (empty)
            ]
        );
    }

    #[test]
    fn terrain_visual_xfer_applies_height_map_bytes_on_load() {
        crate::test_support::ensure_ambient_host();
        // C++ W3DTerrainVisual::xfer v>=2 (W3DTerrainVisual.cpp:1231-1247)
        // writes i32 len + raw logic height bytes and applies them on load
        // into the already-admitted WorldHeightMap buffer (min(len,xferLen)).
        if let Ok(mut terrain) = gamelogic::terrain::get_terrain_logic().write() {
            terrain.reset();
            let mut map = game_engine::map_data::MapData::new();
            map.width = 2;
            map.height = 2;
            map.heightmap = vec![0u8; 4];
            terrain
                .try_load_map_geometry(map)
                .expect("admit receiving height grid before Client height xfer");
        }
        let path = std::env::temp_dir().join(format!(
            "terrain_visual_xfer_heights_{}_{}.bin",
            std::process::id(),
            TheGameLogic::get_frame()
        ));
        let mut payload = vec![
            2u8, // W3DTerrainVisual v2
            1,   // base TerrainVisual v1
            0,   // water grid disabled
            4, 0, 0, 0, // height-map byte count
        ];
        payload.extend_from_slice(&[10u8, 20, 30, 40]);
        std::fs::write(&path, payload).unwrap();

        {
            let mut terrain = TerrainVisualStub::default();
            let mut load = game_engine::System::XferLoad::new();
            load.open(path.to_string_lossy().into_owned()).unwrap();
            xfer_terrain_visual_state(&mut terrain, &mut load).unwrap();
            load.close().unwrap();
        }
        let _ = std::fs::remove_file(&path);

        let terrain_owner_handle = gamelogic::terrain::get_terrain_logic();

        let logic = terrain_owner_handle.read().expect("terrain logic");
        assert_eq!(&logic.logic_height_map_bytes()[..4], &[10, 20, 30, 40]);
    }

    #[test]
    fn terrain_visual_xfer_skips_unknown_water_grid_snapshot() {
        crate::test_support::ensure_ambient_host();
        // C++ W3DTerrainVisual::xfer (W3DTerrainVisual.cpp:1196-1198) xfers
        // WaterRenderObjClass when the grid is enabled. Rust must not reject
        // the save (hq-l01n); skip the unknown snapshot instead.
        let path = std::env::temp_dir().join(format!(
            "terrain_visual_xfer_water_{}_{}.bin",
            std::process::id(),
            TheGameLogic::get_frame()
        ));
        let mut payload = vec![
            2u8, // W3DTerrainVisual v2
            1,   // base
            1,   // water grid enabled
            1,   // WaterRenderObjClass version
            0, 0, 0, 0, // cellsX
            0, 0, 0, 0, // cellsY
               // meshDataSize = (0+1+2)*(0+1+2) = 9 points
        ];
        for _ in 0..9 {
            payload.extend_from_slice(&0f32.to_le_bytes());
            payload.extend_from_slice(&0f32.to_le_bytes());
            payload.push(0); // status
            payload.push(0); // preferredHeight
        }
        payload.extend_from_slice(&[0, 0, 0, 0]); // height-map len
        std::fs::write(&path, payload).unwrap();

        {
            let mut terrain = TerrainVisualStub::default();
            let mut load = game_engine::System::XferLoad::new();
            load.open(path.to_string_lossy().into_owned()).unwrap();
            xfer_terrain_visual_state(&mut terrain, &mut load)
                .expect("enabled water-grid must not reject the stream");
            load.close().unwrap();
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn terrain_visual_xfer_loads_cpp_v2_without_tree_phase() {
        crate::test_support::ensure_ambient_host();
        let mut terrain = TerrainVisualStub::default();
        terrain.add_tree_registration(TerrainTreeRegistration {
            drawable_id: 42,
            location: Vec3::new(1.0, 2.0, 3.0),
            scale: 1.0,
            angle: 0.0,
            random_scale_amount: 0.0,
            module_data: W3DTreeDrawModuleData::new(),
        });

        let path = std::env::temp_dir().join(format!(
            "terrain_visual_xfer_v2_{}_{}.bin",
            std::process::id(),
            TheGameLogic::get_frame()
        ));
        std::fs::write(
            &path,
            [
                2, // W3DTerrainVisual xfer version before client tree/prop snapshot
                1, // base TerrainVisual xfer version
                0, // water grid disabled
                0, 0, 0, 0, // height-map byte count
            ],
        )
        .unwrap();

        {
            let mut load = game_engine::System::XferLoad::new();
            load.open(path.to_string_lossy().into_owned()).unwrap();
            xfer_terrain_visual_state(&mut terrain, &mut load).unwrap();
            load.close().unwrap();
        }
        let _ = std::fs::remove_file(&path);

        assert_eq!(terrain.tree_registrations().len(), 1);
    }

    #[test]
    fn terrain_visual_xfer_round_trips_live_tree_buffer_topple_state() {
        crate::test_support::ensure_ambient_host();
        let mut module_data = W3DTreeDrawModuleData::new();
        module_data.model_name = AsciiString::from("Oak");
        module_data.texture_name = AsciiString::from("OakLeaves");
        module_data.do_topple = true;

        let mut terrain = TerrainVisualStub::default();
        terrain.add_tree_registration(TerrainTreeRegistration {
            drawable_id: 77,
            location: Vec3::new(10.0, 20.0, 3.0),
            scale: 1.5,
            angle: 0.25,
            random_scale_amount: 0.0,
            module_data,
        });
        {
            let tree = terrain.tree_buffer_mut().tree_mut(0).unwrap();
            tree.angular_velocity = 1.25;
            tree.angular_acceleration = 0.5;
            tree.topple_direction = Vec3::Y;
            tree.topple_state = W3DToppleState::Falling;
            tree.options = 2;
            tree.matrix = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
            tree.sink_frames_left = 17;
        }

        let path = std::env::temp_dir().join(format!(
            "terrain_visual_tree_buffer_xfer_{}_{}.bin",
            std::process::id(),
            TheGameLogic::get_frame()
        ));
        {
            let mut save = game_engine::System::XferSave::new();
            save.open(path.to_string_lossy().into_owned()).unwrap();
            xfer_terrain_visual_state(&mut terrain, &mut save).unwrap();
            save.close().unwrap();
        }

        let mut loaded = TerrainVisualStub::default();
        {
            let mut load = game_engine::System::XferLoad::new();
            load.open(path.to_string_lossy().into_owned()).unwrap();
            xfer_terrain_visual_state(&mut loaded, &mut load).unwrap();
            load.close().unwrap();
        }
        let _ = std::fs::remove_file(&path);

        let records = loaded.tree_save_records();
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert_eq!(record.drawable_id, 77);
        assert_eq!(record.model_name, "Oak");
        assert_eq!(record.model_texture, "OakLeaves");
        assert_eq!(record.topple_state, W3DToppleState::Falling);
        assert_eq!(record.topple_direction, Vec3::Y);
        assert_eq!(record.angular_velocity, 1.25);
        assert_eq!(record.angular_acceleration, 0.5);
        assert_eq!(record.options, 2);
        assert_eq!(record.sink_frames_left, 17);
        assert_eq!(
            record.matrix,
            Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0))
        );
    }

    #[test]
    fn terrain_visual_update_drain_dispatches_pending_tree_fx_once() {
        crate::test_support::ensure_ambient_host();
        let mut module_data = W3DTreeDrawModuleData::new();
        module_data.model_name = AsciiString::from("Oak");
        module_data.texture_name = AsciiString::from("OakLeaves");
        module_data.do_topple = true;
        module_data.topple_fx = Some(AsciiString::from("FX_TreeTopple"));

        let mut terrain = TerrainVisualStub::default();
        terrain.add_tree_registration(TerrainTreeRegistration {
            drawable_id: 88,
            location: Vec3::new(4.0, 5.0, 6.0),
            scale: 1.0,
            angle: 0.0,
            random_scale_amount: 0.0,
            module_data,
        });
        assert!(
            terrain
                .tree_buffer_mut()
                .apply_toppling_force(88, Vec3::X, 1.0, 0)
        );

        let mut dispatched = Vec::new();
        let count = terrain.drain_tree_fx_events_with(|fx_name, position| {
            dispatched.push((fx_name.to_string(), *position));
        });

        assert_eq!(count, 1);
        assert_eq!(
            dispatched,
            vec![("FX_TreeTopple".to_string(), Vec3::new(4.0, 5.0, 6.0))]
        );
        assert_eq!(terrain.drain_tree_fx_events_with(|_, _| {}), 0);
    }

    #[test]
    fn in_game_ui_message_reads_its_owning_client_catalog() {
        let path = std::env::temp_dir()
            .join(format!("ingame_ui_owned_text_{}.str", std::process::id()));
        std::fs::write(&path, "SCIENCE:GeneralName\n\"Owned General\"\nEND\n").expect("write str");
        let mut catalog = GameText::default();
        catalog.load_map_strings(&path).expect("load str");
        let _ = std::fs::remove_file(&path);

        let mut owner = InGameUISubsystem::default();
        owner.admit_game_text(Arc::new(std::sync::RwLock::new(catalog)));
        let mut peer = InGameUISubsystem::default();
        assert_eq!(owner.game_text("SCIENCE:GeneralName"), ("Owned General".to_string(), true));
        assert_eq!(
            peer.game_text("SCIENCE:GeneralName"),
            ("MISSING: 'SCIENCE:GeneralName'".to_string(), false)
        );
        owner.message("SCIENCE:GeneralName", 0);
        peer.message("SCIENCE:GeneralName", 0);
        assert_eq!(owner.drain_hud_messages(), vec!["Owned General".to_string()]);
        assert_eq!(peer.drain_hud_messages(), vec!["SCIENCE:GeneralName".to_string()]);
    }

    #[test]
    fn in_game_ui_reset_clears_transient_state() {
        crate::test_support::ensure_ambient_host();
        let mut ui = InGameUISubsystem::default();
        ui.beacon_markers.push(BeaconMarker {
            player_id: 1,
            position: Coord3D::new(10.0, 20.0, 0.0),
            text: Some("Beacon".to_string()),
        });
        ui.pending_beacon_events
            .push_back(BeaconNotification::Removed {
                player_id: 1,
                position: Coord3D::new(10.0, 20.0, 0.0),
            });
        ui.selection_events.push_back(SelectionEvent {
            upper_left: ICoord2D::new(1, 2),
            lower_right: ICoord2D::new(3, 4),
        });
        ui.command_log.push_back(CommandLogEntry::Stop);
        ui.push_hud_message("hello".to_string(), 0);

        ui.military_subtitles
            .push_back(("SCRIPT:Caption".to_string(), 2000));
        ui.tooltips_disabled_until = 99;
        ui.radar_pings.push_back(RadarPingEvent {
            position: Coord3D::new(5.0, 6.0, 0.0),
            kind: RadarPingKind::Generic,
            age_seconds: 1.0,
        });
        ui.pending_place_template = Some("SomeBuilding".to_string());
        ui.pending_place_source_object_id = 77;
        ui.placement_start = Some(ICoord2D::new(9, 9));
        ui.placement_end = Some(ICoord2D::new(12, 12));
        ui.placement_angle = 45.0;
        ui.radius_cursor_active = true;
        ui.attack_move_to_mode = true;
        ui.force_attack_mode = true;
        ui.force_move_to_mode = true;
        ui.prefer_selection_mode = true;
        ui.prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click = true;
        ui.pending_special_power = Some(PendingSpecialPower {
            power_id: 11,
            options: 12,
            source_object_id: 13,
        });
        ui.pending_command = Some(PendingCommand {
            command_type: CommandType::Invalid,
            options: 22,
            source_object_id: 23,
            cursor_name: String::new(),
            invalid_cursor_name: String::new(),
            radius_cursor_type: String::new(),
        });

        ui.reset().unwrap();

        assert!(ui.beacon_markers.is_empty());
        assert!(ui.pending_beacon_events.is_empty());
        assert!(ui.selection_events.is_empty());
        assert!(ui.command_log.is_empty());
        assert!(ui.hud_messages.is_empty());
        assert!(ui.military_subtitles.is_empty());
        assert_eq!(ui.tooltips_disabled_until, 0);
        assert!(ui.radar_pings.is_empty());
        assert!(ui.pending_place_template.is_none());
        assert_eq!(ui.pending_place_source_object_id, 0);
        assert!(ui.placement_start.is_none());
        assert!(ui.placement_end.is_none());
        assert_eq!(ui.placement_angle, 0.0);
        assert!(!ui.radius_cursor_active);
        assert!(!ui.attack_move_to_mode);
        assert!(!ui.force_attack_mode);
        assert!(!ui.force_move_to_mode);
        assert!(!ui.prefer_selection_mode);
        assert!(!ui.prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click);
        assert!(ui.pending_special_power.is_none());
        assert!(ui.pending_command.is_none());
    }

    #[test]
    fn in_game_ui_reset_keeps_another_instances_tooltip_deadline() {
        crate::test_support::ensure_ambient_host();
        let mut first = InGameUISubsystem::default();
        let mut second = InGameUISubsystem::default();
        first.disable_tooltips_until(99);
        second.disable_tooltips_until(177);

        first.reset().unwrap();
        assert_eq!(first.tooltips_disabled_until, 0);
        assert_eq!(second.tooltips_disabled_until, 177);

        first.disable_tooltips_until(231);
        second.reset().unwrap();
        assert_eq!(first.tooltips_disabled_until, 231);
        assert_eq!(second.tooltips_disabled_until, 0);
    }

    #[test]
    fn in_game_ui_radius_cursor_type_state_transitions() {
        crate::test_support::ensure_ambient_host();
        let mut ui = InGameUISubsystem::default();

        ui.set_radius_cursor_active_state(Some("   ".to_string()));
        assert!(!ui.radius_cursor_active);
        assert_eq!(ui.radius_cursor_type, "");

        ui.set_radius_cursor_active_state(Some("NONE".to_string()));
        assert!(!ui.radius_cursor_active);
        assert_eq!(ui.radius_cursor_type, "NONE");

        ui.set_radius_cursor_active_state(Some("GUARD_AREA".to_string()));
        assert!(ui.radius_cursor_active);
        assert_eq!(ui.radius_cursor_type, "GUARD_AREA");

        ui.set_radius_cursor_none();
        assert!(!ui.radius_cursor_active);
        assert_eq!(ui.radius_cursor_type, "");
    }

    #[test]
    fn in_game_ui_military_subtitle_disables_tooltips_until_lifetime() {
        crate::test_support::ensure_ambient_host();
        let mut ui = InGameUISubsystem::default();
        let mut wm = crate::gui::window_manager::WindowManager::new();
        let current_frame = TheGameLogic::get_frame();

        ui.push_military_subtitle("SCRIPT:Briefing", 2500, current_frame, &mut wm);

        assert_eq!(ui.military_subtitles.len(), 1);
        assert_eq!(ui.tooltips_disabled_until, current_frame.saturating_add(75));
        assert!(ui.are_tooltips_disabled(current_frame));

        ui.clear_tooltips_disabled();
        assert_eq!(ui.tooltips_disabled_until, 0);
        assert!(!ui.are_tooltips_disabled(current_frame));
    }

    #[test]
    fn in_game_ui_records_military_subtitles_separately_from_hud_messages() {
        crate::test_support::ensure_ambient_host();
        let mut ui = InGameUISubsystem::default();
        let mut wm = crate::gui::window_manager::WindowManager::new();
        let frame = TheGameLogic::get_frame();
        ui.push_military_subtitle("SCRIPT:Caption", 2500, frame, &mut wm);
        assert_eq!(
            ui.military_subtitles.front(),
            Some(&("SCRIPT:Caption".to_string(), 2500))
        );
        assert!(ui.hud_messages.is_empty());
    }

    #[test]
    fn hud_messages_timestamp_white_gray_and_fade_to_zero() {
        crate::test_support::ensure_ambient_host();
        // C++ addMessageText (InGameUI.cpp:2090-2103) + update fade (1632-1657).
        let mut ui = InGameUISubsystem::default();
        let frame = TheGameLogic::get_frame();
        ui.push_hud_message("first".to_string(), 0);
        ui.push_hud_message("second".to_string(), 0);

        let msgs: Vec<_> = ui.hud_messages().iter().cloned().collect();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].text, "first");
        assert_eq!(msgs[0].original_color, 0xFFFF_FFFF);
        assert_eq!(msgs[0].creation_frame, frame);
        assert_eq!(msgs[1].text, "second");
        // Retail InGameUI.ini MessageColor2 = 180,180,255 (not ctor gray 180,180,180).
        assert_eq!(msgs[1].original_color, 0xFFB4_B4FF);
        assert_eq!(msgs[1].creation_frame, frame);

        // Age 400 at timeout 0 → alpha 0 (messages.rs message_older_than_cpp_fade_is_removed).
        ui.expire_hud_messages(frame.saturating_add(400));
        assert!(ui.hud_messages().is_empty());
    }

    #[test]
    fn game_client_reset_does_not_destroy_wnd() {
        crate::test_support::ensure_ambient_host();
        // C++ GameClient::reset (GameClient.cpp:426-457) never calls
        // TheWindowManager->reset()/winDestroyAll(). GAME_SHELL apply must
        // keep MainMenu.wnd:ButtonSinglePlayer (hq-3vo4).
        let mut client = crate::core::game_client::GameClient::new().expect("receiving client");
        let owner = client.window_manager_owner();
        owner.with_manager(|manager| {
            manager.test_reset();
            let window = manager
                .test_create_window(None, 0, 0, 80, 24)
                .expect("ButtonSinglePlayer");
            window
                .borrow_mut()
                .set_name("MainMenu.wnd:ButtonSinglePlayer");
            assert!(manager.root_window_count() > 0);
        });

        client.reset().expect("GameClient::reset");

        owner.with_manager(|manager| {
            assert!(
                manager.root_window_count() > 0,
                "GameClient reset must not wipe WND roots"
            );
            assert!(
                manager
                    .find_window_by_name("MainMenu.wnd:ButtonSinglePlayer")
                    .is_some(),
                "MainMenu.wnd:ButtonSinglePlayer must survive GameClient::reset"
            );
        });
    }

    #[test]
    fn stub_add_tree_registration_appears_in_impl_buffer() {
        crate::test_support::ensure_ambient_host();
        // C++ TheTerrainRenderObject is one object (BaseHeightMap.h:308).
        // TerrainVisualStub must forward add/remove into TerrainVisualImpl
        // W3DTreeBuffer that impl_gpu.rs record_tree_draws already reads.
        const DRAWABLE_ID: u32 = 0x00C0_FFEE;
        // get_terrain_visual requires a published Arc (live GameClient or
        // init_terrain_visual). Headless unit tests must publish first or
        // with_live_tree_buffer silently no-ops.
        crate::terrain::terrain_visual::init_terrain_visual()
            .expect("publish TerrainVisualImpl for stub forward");

        let mut module_data = W3DTreeDrawModuleData::new();
        module_data.model_name = AsciiString::from("AlpineTree");
        module_data.texture_name = AsciiString::from("AlpineTree.tga");

        let mut stub = TerrainVisualStub::default();
        stub.add_tree_registration(TerrainTreeRegistration {
            drawable_id: DRAWABLE_ID,
            location: Vec3::new(11.0, 22.0, 3.0),
            scale: 1.25,
            angle: 0.4,
            random_scale_amount: 0.0,
            module_data,
        });

        assert!(
            stub.tree_buffer_mut()
                .trees()
                .iter()
                .any(|tree| tree.drawable_id == DRAWABLE_ID),
            "stub buffer must keep the registration"
        );

        let in_impl = if let Ok(mut visual) = crate::terrain::terrain_visual::get_terrain_visual() {
            visual.as_mut().is_some_and(|live| {
                live.tree_buffer_mut()
                    .trees()
                    .iter()
                    .any(|tree| tree.drawable_id == DRAWABLE_ID)
            })
        } else {
            false
        };
        assert!(
            in_impl,
            "stub add_tree_registration must appear in TerrainVisualImpl W3DTreeBuffer"
        );

        stub.remove_tree_registration(DRAWABLE_ID);
        let removed_from_impl =
            if let Ok(mut visual) = crate::terrain::terrain_visual::get_terrain_visual() {
                visual.as_mut().is_some_and(|live| {
                    live.tree_buffer_mut()
                        .trees()
                        .iter()
                        .all(|tree| tree.drawable_id != DRAWABLE_ID || tree.location == Vec3::ZERO)
                })
            } else {
                false
            };
        assert!(
            removed_from_impl,
            "stub remove_tree_registration must clear the Impl buffer entry"
        );
    }
}

#[cfg(test)]
mod radar_presentation_tests {
    use super::*;
    use game_engine::common::system::radar::{
        Coord3D as RadarPosition, RadarEventType, RadarSystem,
    };

    #[test]
    fn radar_draw_admits_chirp_once_and_acks_only_supplied_owner() {
        crate::test_support::ensure_ambient_host();
        let mut ui = InGameUISubsystem::default();
        let mut first = RadarSystem::new();
        let mut second = RadarSystem::new();
        let position = RadarPosition::new(0.5, 0.5, 0.0);
        first.create_event(&position, RadarEventType::Information, 1.0);
        second.create_event(&position, RadarEventType::Information, 1.0);
        let frozen = Arc::new(first.presentation());
        ui.set_radar_presentation(frozen.clone());
        assert_eq!(ui.admit_radar_draw(&frozen), 1);
        assert_eq!(ui.admit_radar_draw(&frozen), 0);
        let acknowledgments = ui.take_radar_acknowledgments();
        assert_eq!(acknowledgments.len(), 1);
        for (identity, events) in acknowledgments {
            second.acknowledge_presented_events(&identity, &events);
            first.acknowledge_presented_events(&identity, &events);
        }
        assert!(first.presentation().draw_events()[0].sound_played);
        assert!(!second.presentation().draw_events()[0].sound_played);
        let other = Arc::new(second.presentation());
        ui.set_radar_presentation(other.clone());
        assert_eq!(ui.admit_radar_draw(&frozen), 0);
        assert_eq!(ui.admit_radar_draw(&other), 1);
    }

    #[test]
    fn radar_beacon_is_acknowledged_without_chirp() {
        crate::test_support::ensure_ambient_host();
        let mut ui = InGameUISubsystem::default();
        let mut radar = RadarSystem::new();
        radar.create_event(
            &RadarPosition::new(0.5, 0.5, 0.0),
            RadarEventType::BeaconPulse,
            1.0,
        );
        let frozen = Arc::new(radar.presentation());
        ui.set_radar_presentation(frozen.clone());
        assert_eq!(ui.admit_radar_draw(&frozen), 0);
        assert_eq!(ui.take_radar_acknowledgments().len(), 1);
    }
}

#[cfg(test)]
mod missing_client_snapshot_tests {
    use super::*;
    #[test]
    fn real_client_snapshot_named_dispatch_uses_loan_not_registered_peer() {
        crate::test_support::ensure_ambient_host();
        if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
            module_path!(),
            "real_client_snapshot_named_dispatch_uses_loan_not_registered_peer",
        ) {
            return;
        }
        use crate::core::game_client::GameClient;
        use game_engine::System::SaveGame::{
            AvailableGameInfo, BorrowedSnapshotBlock, GameState, SaveCode, SaveFileType,
            SaveGameInfo, SnapshotType,
        };
        fn state(path: &std::path::Path) -> GameState {
            let mut state = GameState::new(path.to_owned());
            state.add_snapshot_block(
                "CHUNK_GameClient".into(),
                Box::new(GameClientSnapshotBridge),
                SnapshotType::SaveLoad,
            );
            state
        }
        let directory = tempfile::tempdir().unwrap();
        let mut source = GameClient::new().unwrap();
        let mut peer = GameClient::new().unwrap();
        source.set_frame(37);
        peer.set_frame(91);
        let mut writer = state(directory.path());
        {
            let mut snapshot = source.snapshot();
            assert_eq!(
                writer.save_game_with_snapshots(
                    "owned.sav".into(),
                    "owned".into(),
                    SaveFileType::Normal,
                    SnapshotType::SaveLoad,
                    &mut [BorrowedSnapshotBlock {
                        block_name: "CHUNK_GameClient",
                        snapshot: &mut snapshot
                    }]
                ),
                Ok(SaveCode::Ok)
            );
        }
        let mut receiving = GameClient::new().unwrap();
        receiving.set_frame(777);
        let mut reader = state(directory.path());
        {
            let mut snapshot = receiving.snapshot();
            assert_eq!(
                reader.load_game_with_snapshots(
                    AvailableGameInfo {
                        filename: "owned.sav".into(),
                        save_game_info: SaveGameInfo::default()
                    },
                    &mut [BorrowedSnapshotBlock {
                        block_name: "CHUNK_GameClient",
                        snapshot: &mut snapshot
                    }]
                ),
                Ok(SaveCode::Ok)
            );
        }
        assert_eq!(receiving.get_frame(), 37);
        assert_eq!(source.get_frame(), 37);
        assert_eq!(peer.get_frame(), 91);
    }

    #[test]
    fn game_client_snapshot_marker_rejects_missing_receiver() {
        crate::test_support::ensure_ambient_host();
        let mut marker = GameClientSnapshotBridge;
        assert!(marker.requires_operation_owner());
        let mut writer = game_engine::System::xfer_save::XferSave::new();
        assert_eq!(marker.xfer(&mut writer), Err(XferStatus::InvalidData));
        assert_eq!(marker.crc(&mut writer), Err(XferStatus::InvalidData));
        assert_eq!(marker.load_post_process(), Err(XferStatus::InvalidData));
    }
}

#[cfg(test)]
mod client_audio_diagnostic_owner_tests {
    use super::*;
    use crate::audio::GameAudio;
    use game_engine::common::audio::{AudioEventInfo, AudioEventRts, AudioManager, SoundPlaybackHook, ST_GLOBAL};
    use std::sync::{Arc, Mutex};

    struct Receipt(Arc<Mutex<Vec<(u32, f32, Option<(f32, f32, f32)>)>>>);

    impl SoundPlaybackHook for Receipt {
        fn play(&self, event: &AudioEventRts) -> Result<(), String> {
            let position = event.get_position().map(|p| (p.x, p.y, p.z));
            self.0.lock().unwrap().push((
                event.get_playing_handle(),
                event.get_audio_event_info().unwrap().volume,
                position,
            ));
            Ok(())
        }
        fn stop(&self, _: u32) {}
        fn pause(&self, _: u32) {}
        fn resume(&self, _: u32) {}
        fn is_playing(&self, _: u32) -> bool { true }
    }

    fn receiving_audio(volume: f32, receipts: Arc<Mutex<Vec<(u32, f32, Option<(f32, f32, f32)>)>>>) -> Arc<Mutex<AudioManager>> {
        let mut manager = AudioManager::with_playback_hook(Box::new(Receipt(receipts)));
        manager.init();
        manager.register_audio_event_info(AudioEventInfo {
            audio_name: "OwnedDirectCue".into(),
            sounds: vec!["owned_sample".into()],
            type_field: ST_GLOBAL,
            volume,
            limit: 1,
            ..Default::default()
        });
        Arc::new(Mutex::new(manager))
    }

    #[test]
    fn direct_cues_use_receiving_manager_definition_and_playback() {
        crate::test_support::ensure_ambient_host();
        let receipts_a = Arc::new(Mutex::new(Vec::new()));
        let receipts_b = Arc::new(Mutex::new(Vec::new()));
        let device_a = receiving_audio(0.4, Arc::clone(&receipts_a));
        let device_b = receiving_audio(0.8, Arc::clone(&receipts_b));
        let mut a = AudioSubsystem::new().unwrap();
        let mut b = AudioSubsystem::new().unwrap();
        a.bind_common_audio_device(Arc::clone(&device_a));
        b.bind_common_audio_device(Arc::clone(&device_b));
        a.play_event("OwnedDirectCue", Some(Coord3D::new(1.0, 2.0, 3.0))).unwrap();
        assert_eq!(device_a.lock().unwrap().pending_play_request_count_for("OwnedDirectCue"), 1);
        assert_eq!(device_b.lock().unwrap().pending_play_request_count_for("OwnedDirectCue"), 0);
        b.play_event("OwnedDirectCue", Some(Coord3D::new(4.0, 5.0, 6.0))).unwrap();
        a.play_event("OwnedDirectCue", None).unwrap();
        assert_eq!(device_a.lock().unwrap().pending_play_request_count_for("OwnedDirectCue"), 1);
        device_a.lock().unwrap().process_request_list();
        device_b.lock().unwrap().process_request_list();
        let first = receipts_a.lock().unwrap();
        let second = receipts_b.lock().unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1);
        assert!(first[0].0 >= 1000 && second[0].0 >= 1000);
        assert_eq!((first[0].1, first[0].2), (0.4, Some((1.0, 2.0, 3.0))));
        assert_eq!((second[0].1, second[0].2), (0.8, Some((4.0, 5.0, 6.0))));
        assert!(device_a.lock().unwrap().is_currently_playing(first[0].0));
        assert!(device_b.lock().unwrap().is_currently_playing(second[0].0));
    }

    #[test]
    fn gui_cues_use_no_player_locality_on_their_receiving_mixer() {
        use game_engine::common::audio::{AudioEventInfo, ST_PLAYER, ST_UI};

        crate::test_support::ensure_ambient_host();
        let receipts = Arc::new(Mutex::new(Vec::new()));
        let device = receiving_audio(0.4, Arc::clone(&receipts));
        {
            let mut mixer = device.lock().unwrap();
            for (name, flags) in [("UnownedUiCue", ST_PLAYER | ST_UI), ("PlayerCue", ST_PLAYER)] {
                mixer.register_audio_event_info(AudioEventInfo {
                    audio_name: name.into(),
                    sounds: vec!["owned_sample".into()],
                    type_field: flags,
                    volume: 1.0,
                    ..Default::default()
                });
            }
        }
        let mut client = AudioSubsystem::new().unwrap();
        client.bind_common_audio_device(Arc::clone(&device));
        client.play_event("UnownedUiCue", None).unwrap();
        client.play_event("PlayerCue", None).unwrap();
        let mut mixer = device.lock().unwrap();
        assert_eq!(mixer.pending_play_request_count_for("UnownedUiCue"), 1);
        assert_eq!(mixer.pending_play_request_count_for("PlayerCue"), 0);
        mixer.process_request_list();
        assert_eq!(receipts.lock().unwrap().len(), 1);
    }

    #[test]
    fn diagnostics_construct_without_an_unused_device_and_stay_client_owned() {
        crate::test_support::ensure_ambient_host();
        let mut first = AudioSubsystem::new().unwrap();
        let peer = AudioSubsystem::new().unwrap();
        first.record_event("OwnerEvent", None);
        let recorded = first.debug_snapshot();
        assert_eq!(recorded.total_events, 1);
        assert_eq!(recorded.recent_events[0].name, "OwnerEvent");
        assert_eq!(peer.debug_snapshot().total_events, 0);
        assert!(peer.debug_snapshot().recent_events.is_empty());
    }
}

impl InGameUISubsystem {
    /// Role admission is performed by this UI's actual GameClient owner.
    pub(crate) fn admit_native_control_bar_transport(&mut self) {
        assert!(
            self.host_control_bar_transport.is_none(),
            "native UI transport admitted once"
        );
        self.host_control_bar_transport = Some(Default::default());
    }
}
