// Test helpers for exercising the pathfinder after restoring map actors.

fn add_loaded_wall_piece(logic: &GameLogic, object_id: ObjectID) {
    let ai_store = logic
        .pathfinding_owner
        .as_ref()
        .map(|owner| Arc::clone(owner.ai()))
        .unwrap_or_else(the_ai);
    if let Ok(ai) = ai_store.read() {
        if let Some(pathfinder) = ai.pathfinder() {
            if let Ok(mut pf) = pathfinder.write() {
                pf.add_wall_piece(object_id);
            }
        }
    }
}

fn rebuild_restored_object_pathfinder(logic: &GameLogic) -> Result<(), String> {
    // Rebuild transient pathfinder registrations for the received Object fixture.
    let Some(owner) = logic.pathfinding_owner.as_ref() else {
        // The standalone compatibility object registration is still paired
        // with its legacy footprint retirement.
        if let Ok(ai) = the_ai().read()
            && let Some(pathfinder) = ai.pathfinder()
            && let Ok(mut pathfinder) = pathfinder.write()
            && let Ok(terrain) = get_terrain_logic().read()
        {
            pathfinder.rebuild_from_terrain(&terrain);
        }
        return Ok(());
    };

    let pathfinder = owner
        .ai()
        .read()
        .map_err(|_| "ai lock poisoned".to_string())?
        .pathfinder()
        .ok_or_else(|| "pathfinder unavailable".to_string())?;
    let mut pathfinder = pathfinder
        .write()
        .map_err(|_| "pathfinder lock poisoned".to_string())?;
    let terrain = owner
        .services()
        .terrain()
        .read()
        .map_err(|_| "terrain lock poisoned".to_string())?;
    pathfinder
        .rebuild_from_terrain_after_load(
            &terrain,
            logic
                .get_all_object_ids()
                .iter()
                .map(|id| &logic.objects[id]),
            |id| {
                logic
                    .find_object_by_id(id)
                    .map(|wall| {
                        let wall = wall
                            .try_read()
                            .map_err(|error| format!("loaded wall {id}: {error}"))?;
                        Ok(crate::path::pathfind_layer_classify::WallFootprint::from_object(&wall))
                    })
                    .transpose()
            },
        )
        .map_err(|error| {
            log::error!("cannot rebuild the loaded pathfinding map: {error}");
            error
        })
}
