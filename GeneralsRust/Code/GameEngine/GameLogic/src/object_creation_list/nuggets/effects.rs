use super::*;
use crate::object::drawable::{DebrisDrawAnims, apply_debris_draw};

/// C++ `TheAudio` of the engine the debris was created in.
pub(super) fn play_ocl_fade_sound(
    fade_sound_name: &str,
    debris: &Arc<RwLock<Object>>,
    source_obj: Option<&Object>,
) {
    if fade_sound_name.is_empty() {
        return;
    }
    let Some(audio) = debris
        .read()
        .ok()
        .and_then(|debris| crate::helpers::TheAudio::of_object(&debris))
    else {
        return;
    };
    let mut fade_event =
        game_engine::common::audio::AudioEventRts::with_event_name(fade_sound_name);
    if let Some(src) = source_obj {
        fade_event.set_object_id(src.get_id());
    }
    let _ = audio.add_audio_event(&fade_event);
}

/// C++ ObjectCreationList.cpp:1212-1220
pub(super) fn enable_float_update(obj: &Object) {
    if let Some(handle) = obj.find_update_module("FloatUpdate") {
        if handle
            .with_module_downcast::<crate::object::behavior::FloatUpdateModule, _, _>(|module| {
                module.behavior_mut().set_enabled(true);
            })
            .is_some()
        {
            return;
        }
    }
    let _ = obj.with_update_behavior_downcast::<crate::object::behavior::FloatUpdate, _, _>(
        "FloatUpdate",
        |float_update| {
            float_update.set_enabled(true);
        },
    );
}

/// C++ ObjectCreationList.cpp:936-951
pub(super) fn apply_debris_model_and_anims(
    nugget: &GenericObjectCreationNugget,
    ctx: &CreationContext<'_>,
    obj: &Object,
    model_name: &str,
) {
    let Some(drawable) = obj.get_drawable() else {
        return;
    };
    let Ok(mut drawable_guard) = drawable.write() else {
        return;
    };

    let color = if nugget.ok_to_change_model_color {
        obj.get_indicator_color().to_argb_u32() as i32
    } else {
        0
    };

    let fx_arc = nugget
        .fx_final
        .as_deref()
        .and_then(crate::helpers::TheFXListStore::lookup_fx_list);

    let anims = if !nugget.anim_sets.is_empty() {
        let which = ctx
            .game_logic
            .random_value(0, (nugget.anim_sets.len() - 1) as Int) as usize;
        let set = &nugget.anim_sets[which];
        Some(DebrisDrawAnims {
            initial: &set.anim_initial,
            flying: &set.anim_flying,
            final_anim: &set.anim_final,
            final_fx: fx_arc.as_ref(),
        })
    } else {
        None
    };

    apply_debris_draw(
        &mut *drawable_guard,
        model_name,
        color,
        nugget.shadow_type,
        anims,
    );
}

/// C++ ObjectCreationList.cpp:985-994
pub(super) fn notify_first_slaved_update(obj: &Object, source_id: ObjectID) {
    for mut module in obj.get_behavior_modules() {
        let Ok(mut guard) = module.access() else {
            continue;
        };
        if let Some(sdu) = guard.get_slaved_update_interface() {
            let _ = sdu.on_enslave(source_id);
            break;
        }
    }
}

/// C++ TheAI->pathfinder()->addObjectToPathfindMap(obj)
pub(super) fn add_object_to_pathfind_map(obj: &Object) {
    let id = obj.get_id();
    let pos = *obj.get_position();
    let ai_store = crate::ai::the_ai();
    let Ok(ai) = ai_store.read() else {
        return;
    };
    let Some(pathfinder) = ai.pathfinder() else {
        return;
    };
    let Ok(mut pf) = pathfinder.write() else {
        return;
    };
    pf.add_object_to_map(id, &[pos], false);
}

/// C++ ObjectCreationList.cpp:1243-1284
pub(super) fn apply_dies_on_bad_land(
    ctx: &CreationContext<'_>,
    obj: &Arc<RwLock<Object>>,
    obj_read: std::sync::RwLockReadGuard<'_, Object>,
) {
    let rider_pos = *obj_read.get_position();
    let layer = obj_read.get_layer();
    let mut water_z = 0.0;
    let mut terrain_z = 0.0;

    let flooded =
        ctx.terrain_logic
            .is_underwater(rider_pos.x, rider_pos.y, &mut water_z, &mut terrain_z)
            && rider_pos.z <= water_z + 10.0
            && layer == PathfindLayerEnum::Ground;

    let cell_type = pathfind_cell_type_at(&rider_pos, layer);
    let off_map = obj_read.is_off_map();
    drop(obj_read);

    if flooded {
        // C++: don't call kill(); specify DAMAGE_WATER + DEATH_FLOODED.
        if let Ok(mut obj_write) = obj.write() {
            let mut damage_info = crate::damage::DamageInfo {
                input: crate::damage::DamageInfoInput {
                    damage_type: crate::damage::DamageType::Water,
                    death_type: crate::damage::DeathType::Flooded,
                    source_id: INVALID_ID,
                    amount: crate::damage::HUGE_DAMAGE_AMOUNT,
                    ..Default::default()
                },
                ..Default::default()
            };
            damage_info.sync_from_input();
            let _ = obj_write.attempt_damage(&mut damage_info);
        }
    }

    use generals_sim::pathfinding::PathfindCellType;
    if off_map
        || cell_type == PathfindCellType::Cliff
        || cell_type == PathfindCellType::Water
        || cell_type == PathfindCellType::Impassable
    {
        if let Ok(mut obj_write) = obj.write() {
            obj_write.kill(None, None);
        }
    }
}

pub(super) fn pathfind_cell_type_at(
    pos: &Coord3D,
    layer: PathfindLayerEnum,
) -> generals_sim::pathfinding::PathfindCellType {
    use generals_sim::pathfinding::{PathfindCellType, PathfindLayerEnum as AStarLayer};

    // C++ ObjectCreationList.cpp:1262-1266
    //   Int cellX = REAL_TO_INT(obj->getPosition()->x / PATHFIND_CELL_SIZE);
    //   PathfindCell* cell = TheAI->pathfinder()->getCell(obj->getLayer(), cellX, cellY);
    //   PathfindCell::CellType cellType = cell ? cell->getType() : CELL_IMPASSABLE;
    // Wrapper get_cell_type_at_layer uses REAL_TO_INT (truncate toward zero).
    let astar_layer = match layer {
        PathfindLayerEnum::Invalid => AStarLayer::Invalid,
        PathfindLayerEnum::Ground => AStarLayer::Ground,
        _ => AStarLayer::Top,
    };

    let found = crate::ai::the_ai()
        .read()
        .ok()
        .and_then(|ai| ai.pathfinder())
        .and_then(|pf| {
            let pf = pf.read().ok()?;
            let layered = pf.get_cell_type_at_layer(pos, astar_layer);
            if layered.is_some() || matches!(astar_layer, AStarLayer::Ground | AStarLayer::Invalid)
            {
                return layered;
            }
            // In-bounds miss already fell through inside C++ getCell. Off-map ground is None.
            pf.get_cell_type_at_layer(pos, AStarLayer::Ground)
        });
    found.unwrap_or(PathfindCellType::Impassable)
}

/// Helper function to adjust vector by transformation matrix
/// Matches C++ adjustVector (ObjectCreationList.cpp:65-78)
pub(super) fn adjust_vector(vec: &Coord3D, mtx: &Matrix3D) -> Coord3D {
    let vectmp = Vector3::new(vec.x, vec.y, vec.z);
    // glam Mat4 uses transform_vector3() instead of rotate_vector()
    let rotated = mtx.transform_vector3(vectmp);
    Coord3D::new(rotated.x, rotated.y, rotated.z)
}
