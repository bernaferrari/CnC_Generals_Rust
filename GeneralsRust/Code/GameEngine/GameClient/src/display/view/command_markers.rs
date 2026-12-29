use super::*;

pub(super) fn draw_move_hint_and_locater_models_with_owner(
    view: &View,
    ui: &crate::core::subsystems::InGameUISubsystem,
    client_frame: u32,
    manager: &mut crate::drawable::DrawableManager,
    cache: &mut HintModelCache,
) {
    let hint_name = get_global_data()
        .map(|data| {
            let name = data.read().markers.move_hint_name.clone();
            if name.is_empty() {
                "MoveHint".to_string()
            } else {
                name
            }
        })
        .unwrap_or_else(|| "MoveHint".to_string());
    let live: Vec<Point3> = ui
        .get_hints()
        .into_iter()
        .filter(|hint| {
            hint.hint_type == HintType::Move
                && client_frame.saturating_sub(hint.creation_frame) <= 40
        })
        .map(|hint| Point3::new(hint.end.x, hint.end.y, hint.end.z))
        .collect();

    while cache.move_hints.len() < live.len() {
        let pos = live[cache.move_hints.len()];
        let id = manager.create_drawable(DrawableType::Model {
            model_name: hint_name.clone(),
            position: DrawVec3::new(pos.x, pos.y, pos.z),
            scale: 1.0,
            animation_state: "ONCE".to_string(),
        });
        cache.move_hints.push(Some(id));
    }
    for (slot, id) in cache.move_hints.iter().enumerate() {
        let Some(id) = id else { continue };
        if let Some(drawable) = manager.get_drawable_mut(*id) {
            if let Some(pos) = live.get(slot) {
                drawable.set_visible(true);
                drawable.set_position(DrawVec3::new(pos.x, pos.y, pos.z));
            } else {
                drawable.set_visible(false);
            }
        }
    }

    if ui.is_placement_anchored() {
        if let Some((start, end)) = ui.get_placement_points() {
            let start_world = view
                .screen_to_terrain(&IPoint2::new(start.x, start.y))
                .unwrap_or(Point3::new(start.x as f32, start.y as f32, 0.0));
            let end_world = view
                .screen_to_terrain(&IPoint2::new(end.x, end.y))
                .unwrap_or(Point3::new(end.x as f32, end.y as f32, 0.0));
            let dx = (end.x - start.x) as f32;
            let dy = (end.y - start.y) as f32;
            let show_arrow = (dx * dx + dy * dy).sqrt() >= 5.0;
            if cache.locater_anchor.is_none() {
                cache.locater_anchor = Some(manager.create_drawable(DrawableType::Model {
                    model_name: "Locater01".to_string(),
                    position: DrawVec3::new(start_world.x, start_world.y, start_world.z),
                    scale: 1.0,
                    animation_state: "LOOP".to_string(),
                }));
            }
            if cache.locater_arrow.is_none() {
                cache.locater_arrow = Some(manager.create_drawable(DrawableType::Model {
                    model_name: "Locater02".to_string(),
                    position: DrawVec3::new(start_world.x, start_world.y, start_world.z),
                    scale: 1.0,
                    animation_state: "LOOP".to_string(),
                }));
            }
            if let Some(id) = cache
                .locater_anchor
                .and_then(|id| manager.get_drawable_mut(id))
            {
                if show_arrow {
                    id.set_visible(false);
                } else {
                    id.set_visible(true);
                    id.set_position(DrawVec3::new(start_world.x, start_world.y, start_world.z));
                }
            }
            if let Some(id) = cache
                .locater_arrow
                .and_then(|id| manager.get_drawable_mut(id))
            {
                id.set_visible(show_arrow);
                if show_arrow {
                    id.set_position(DrawVec3::new(end_world.x, end_world.y, end_world.z));
                }
            }
        }
    } else {
        for id in [cache.locater_anchor, cache.locater_arrow]
            .into_iter()
            .flatten()
        {
            if let Some(drawable) = manager.get_drawable_mut(id) {
                drawable.set_visible(false);
            }
        }
    }
}

