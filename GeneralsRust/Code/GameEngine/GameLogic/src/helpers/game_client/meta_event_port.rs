// Exact-world object/player/state operations used by the GameClient
// meta-event translator. This surface deliberately does not consult the
// process-active world; callers either pass the receiving world or get an
// inert ownerless result.

/// Borrowing meta-event access surface for one receiving world.
pub struct ClientMetaEventPort<'a> {
    stores: &'a crate::system::engine_stores::WorldServices,
}

impl<'a> ClientMetaEventPort<'a> {
    pub fn new(stores: &'a crate::system::engine_stores::WorldServices) -> Self {
        Self { stores }
    }

    fn logic_mutex(&self) -> Option<&'static std::sync::Mutex<crate::system::game_logic::GameLogic>> {
        self.stores.object_registry().owning_logic()
    }

    fn with_logic<R>(&self, f: impl FnOnce(&crate::system::game_logic::GameLogic) -> R) -> Option<R> {
        let logic = self.logic_mutex()?.lock().ok()?;
        Some(f(&logic))
    }

    fn with_logic_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::system::game_logic::GameLogic) -> R,
    ) -> Option<R> {
        let mut logic = self.logic_mutex()?.lock().ok()?;
        Some(f(&mut logic))
    }

    pub fn is_multiplayer_game(&self) -> bool {
        self.with_logic(|logic| logic.is_in_multiplayer_game())
            .unwrap_or(false)
    }

    pub fn is_in_game(&self) -> bool {
        self.with_logic(|logic| logic.get_game_mode() != crate::system::game_logic::GAME_NONE)
            .unwrap_or(false)
    }

    pub fn is_replay_game(&self) -> bool {
        self.with_logic(|logic| logic.get_game_mode() == crate::system::game_logic::GAME_REPLAY)
            .unwrap_or(false)
    }

    pub fn number_sleepy_updates(&self) -> usize {
        self.with_logic(|logic| logic.get_number_sleepy_updates())
            .unwrap_or(0)
    }

    pub fn object_id_counter(&self) -> ObjectID {
        self.with_logic(|logic| logic.get_object_id_counter())
            .unwrap_or(0)
    }

    pub fn measure_object_id_lookup(&self, lookups: usize) -> (f64, ObjectID) {
        let last_id = self.object_id_counter();
        let start = std::time::Instant::now();
        for object_id in 1..lookups as ObjectID {
            std::hint::black_box(self.stores.object_registry().get_object(object_id));
        }
        (start.elapsed().as_secs_f64(), last_id)
    }

    pub fn toggle_behind_building_markers(&self) -> Option<bool> {
        self.with_logic_mut(|logic| {
            let shown = !logic.get_show_behind_building_markers();
            logic.set_show_behind_building_markers(shown);
            shown
        })
    }

    pub fn local_player_index(&self) -> i32 {
        self.stores
            .players()
            .read()
            .ok()
            .map(|players| players.get_local_player_index())
            .unwrap_or(crate::player::PLAYER_INDEX_INVALID)
    }

    pub fn local_player_index_u32(&self) -> Option<u32> {
        let index = self.local_player_index();
        (index != crate::player::PLAYER_INDEX_INVALID).then_some(index as u32)
    }

    pub fn local_player_side_name(&self) -> Option<String> {
        let players = self.stores.players().read().ok()?;
        let player_arc = players.get_local_player()?.clone();
        drop(players);
        player_arc.read().ok().map(|player| player.get_side().to_string())
    }

    pub fn set_local_player_index(&self, index: i32) -> bool {
        self.stores
            .players()
            .write()
            .map(|mut players| players.set_local_player_index(index))
            .is_ok()
    }

    pub fn player_count(&self) -> usize {
        self.stores
            .players()
            .read()
            .map(|players| players.get_player_count())
            .unwrap_or(0)
    }

    pub fn player_type_at_index(&self, index: i32) -> Option<crate::player::PlayerType> {
        let players = self.stores.players().read().ok()?;
        players
            .get_player(index)
            .and_then(|player| player.read().ok().map(|guard| guard.get_player_type()))
    }

    pub fn player_side_at_index(&self, index: i32) -> Option<String> {
        let players = self.stores.players().read().ok()?;
        players
            .get_player(index)
            .and_then(|player| player.read().ok().map(|guard| guard.get_side().to_string()))
    }

    pub fn local_player_team(&self) -> Option<std::sync::Arc<std::sync::RwLock<crate::team::Team>>> {
        let players = self.stores.players().read().ok()?;
        let player_arc = players.get_local_player()?.clone();
        drop(players);
        player_arc.read().ok()?.get_default_team()
    }

    pub fn set_player_defeated(&self, index: i32, defeated: bool) -> bool {
        let Some(player_arc) = self
            .stores
            .players()
            .read()
            .ok()
            .and_then(|players| players.get_player(index).cloned())
        else {
            return false;
        };
        player_arc
            .write()
            .map(|mut player| player.set_defeated(defeated))
            .is_ok()
    }

    pub fn set_local_player_defeated(&self, defeated: bool) -> bool {
        self.local_player_index_u32()
            .map(|index| self.set_player_defeated(index as i32, defeated))
            .unwrap_or(false)
    }

    pub fn selected_objects(&self, player_id: i32) -> Vec<ObjectID> {
        self.stores
            .selection()
            .read()
            .ok()
            .and_then(|manager| {
                manager
                    .get_player_selection_ref(player_id)
                    .map(|selection| selection.get_selected_objects())
            })
            .unwrap_or_default()
    }

    pub fn clear_selection(&self, player_id: i32) {
        if let Ok(mut manager) = self.stores.selection().write() {
            if manager.get_player_selection_ref(player_id).is_none() {
                manager.initialize_player(player_id);
            }
            if let Some(selection) = manager.get_player_selection(player_id) {
                selection.clear_selection();
            }
        }
    }

    pub fn kill_selected_objects(&self, player_id: i32) -> usize {
        let mut killed = 0usize;
        for object_id in self.selected_objects(player_id) {
            let did_kill = self
                .stores
                .object_registry()
                .with_object_mut(object_id, |object| {
                    object.kill(None, None);
                    true
                })
                .unwrap_or(false);
            if did_kill {
                killed += 1;
            }
        }
        killed
    }

    pub fn adjust_selected_veterancy(&self, player_id: i32, delta: i32) -> usize {
        let mut adjusted = 0usize;
        for object_id in self.selected_objects(player_id) {
            let did_adjust = self
                .stores
                .object_registry()
                .with_object_mut(object_id, |object| {
                    // C++ ExperienceTracker.cpp:82-95 seeds XP from the owner
                    // template's ExperienceRequired. Read the table off the
                    // already-borrowed object (the tracker's ambient owner
                    // lookup would re-lock this object while we hold its
                    // write lock).
                    let required: [i32; 4] = std::array::from_fn(|level| {
                        object.get_template().get_experience_required(level)
                    });
                    let promoted = object.with_experience_tracker_mut(|tracker| {
                        if !tracker.is_trainable() {
                            return None;
                        }
                        let old_level = tracker.get_veterancy_level();
                        let new_level = old_level.saturating_add_levels(delta);
                        tracker
                            .set_veterancy_level_with_requirements(new_level, &required)
                            .map(|_| (old_level, new_level))
                    });
                    let Some((old_level, new_level)) = promoted.flatten() else {
                        return false;
                    };
                    object.on_veterancy_level_changed(old_level, new_level, true);
                    true
                })
                .unwrap_or(false);
            if did_adjust {
                adjusted += 1;
            }
        }
        adjusted
    }

    fn object_controlled_by_player_index(object: &crate::object::Object, index: i32) -> bool {
        object
            .get_controlling_player()
            .and_then(|player| player.read().ok().map(|guard| guard.get_player_index()))
            .is_some_and(|object_index| object_index == index)
    }

    pub fn kill_enemy_objects_of_local_player(&self) -> usize {
        let Some(local_team) = self.local_player_team() else {
            return 0;
        };
        let Ok(local_team_guard) = local_team.read() else {
            return 0;
        };
        let mut killed = 0usize;
        for object_arc in self.stores.object_registry().get_all_objects() {
            let did_kill = {
                let Ok(mut object_guard) = object_arc.write() else {
                    continue;
                };
                let is_enemy = object_guard
                    .get_controlling_player()
                    .and_then(|player| {
                        player
                            .read()
                            .ok()
                            .map(|guard| guard.is_enemy_with_team(&local_team_guard))
                    })
                    .unwrap_or(false);
                if is_enemy {
                    object_guard.kill(None, None);
                    true
                } else {
                    false
                }
            };
            if did_kill {
                killed += 1;
            }
        }
        killed
    }

    pub fn adjust_selected_geometry(&self, player_id: i32, kind: i32, amount: f32) -> Vec<String> {
        let mut messages = Vec::new();
        let Some(kind) = geometry_extent_mod_type_from_meta(kind) else {
            return messages;
        };
        for object_id in self.selected_objects(player_id) {
            let Some(result) = self.stores.object_registry().with_object_mut(object_id, |object| {
                let old_geometry = object.get_geometry_info().clone();
                let mut new_geometry = old_geometry.clone();
                new_geometry.tweak_extents(kind, amount);
                object.set_geometry_info(new_geometry.clone());
                format!(
                    "Extent {} --> {}   {} {}",
                    old_geometry.get_descriptive_string(),
                    new_geometry.get_descriptive_string(),
                    geometry_extent_meta_code(kind),
                    amount
                )
            }) else {
                continue;
            };
            messages.push(result);
        }
        messages
    }

    pub fn airborne_object_candidates(&self) -> Vec<ObjectID> {
        self.stores
            .object_registry()
            .get_all_objects()
            .into_iter()
            .filter_map(|object_arc| {
                let object = object_arc.read().ok()?;
                (!object.is_kind_of(KindOf::Projectile) && object.is_above_terrain())
                    .then_some(object.get_id())
            })
            .collect()
    }

    pub fn object_is_airborne_non_projectile(&self, object_id: ObjectID) -> bool {
        self.stores
            .object_registry()
            .with_object(object_id, |object| {
                !object.is_kind_of(KindOf::Projectile) && object.is_above_terrain()
            })
            .unwrap_or(false)
    }

    pub fn player_object_count_lines(&self, include_all_objects: bool) -> Vec<String> {
        let mut lines = Vec::new();
        let player_handles: Vec<std::sync::Arc<std::sync::RwLock<crate::player::Player>>> = self
            .stores
            .players()
            .read()
            .map(|players| players.iter().cloned().collect())
            .unwrap_or_default();

        for (position, player_arc) in player_handles.iter().enumerate() {
            let Ok(player) = player_arc.read() else {
                continue;
            };
            if !player.is_playable_side() {
                continue;
            }
            let display_name = player.get_player_display_name().clone();
            drop(player);

            let mut object_count = 0usize;
            let mut object_lines = Vec::new();
            let owned_ids = {
                let Ok(player) = player_arc.read() else {
                    continue;
                };
                player.owned_object_ids_snapshot()
            };
            for object_id in owned_ids {
                let Some((dead, line)) = self.stores.object_registry().with_object(
                    object_id,
                    |object| {
                        (
                            object.is_effectively_dead(),
                            format!(
                                "Object {} ({})",
                                object.get_id(),
                                object.get_template().get_name()
                            ),
                        )
                    },
                ) else {
                    continue;
                };
                if dead {
                    continue;
                }
                object_count += 1;
                if include_all_objects || object_count <= 5 {
                    object_lines.push(line);
                }
            }

            lines.push(format!(
                "Player {position} ({display_name}) has {object_count} non-dead objects"
            ));
            if object_count > 0 && (include_all_objects || object_count <= 5) {
                lines.push("Objects are:".to_string());
                lines.extend(object_lines);
            }
        }
        lines
    }

    pub fn local_player_is_active(&self) -> bool {
        let Some(player_arc) = self
            .stores
            .players()
            .read()
            .ok()
            .and_then(|players| players.get_local_player().cloned())
        else {
            return false;
        };
        player_arc
            .read()
            .map(|player| player.is_player_active())
            .unwrap_or(false)
    }

    pub fn local_player_beacon_template_name(&self) -> Option<String> {
        let players = self.stores.players().read().ok()?;
        let player_arc = players.get_local_player()?.clone();
        drop(players);
        let player = player_arc.read().ok()?;
        player
            .get_player_template()
            .map(|template| template.beacon_name.clone())
    }

    pub fn count_local_player_objects_by_template_name(&self, template_name: &str) -> i32 {
        let Some(archetype) = crate::helpers::TheThingFactory::find_template_in(
            self.stores.common(),
            &crate::common::AsciiString::from(template_name),
        ) else {
            return 0;
        };
        let Some(player_arc) = self
            .stores
            .players()
            .read()
            .ok()
            .and_then(|players| players.get_local_player().cloned())
        else {
            return 0;
        };
        let Ok(player) = player_arc.read() else {
            return 0;
        };
        let owned_ids = player.owned_object_ids_snapshot();
        drop(player);
        owned_ids
            .iter()
            .filter(|object_id| {
                self.stores
                    .object_registry()
                    .with_object(**object_id, |object| {
                        object.get_template().is_equivalent_to(archetype.as_ref())
                    })
                    .unwrap_or(false)
            })
            .count() as i32
    }

    pub fn debug_win(&self) -> bool {
        self.stores
            .session_flags()
            .local_allied_victory
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.set_local_player_defeated(false);
        if let Ok(engine_guard) = self.stores.scripts().engine().read() {
            if let Some(engine) = engine_guard.as_ref() {
                engine.start_end_game_timer();
                return true;
            }
        }
        false
    }

    pub fn run_script(&self, script_name: &str) -> bool {
        if let Ok(engine_guard) = self.stores.scripts().engine().read() {
            if let Some(engine) = engine_guard.as_ref() {
                return engine.execute_subroutine_by_name(script_name).unwrap_or(false);
            }
        }
        false
    }

    pub fn script_freeze_time(&self) -> bool {
        if let Ok(engine_guard) = self.stores.scripts().engine().read() {
            if let Some(engine) = engine_guard.as_ref() {
                engine.do_freeze_time();
                return true;
            }
        }
        false
    }

    pub fn script_unfreeze_time(&self) -> bool {
        if let Ok(engine_guard) = self.stores.scripts().engine().read() {
            if let Some(engine) = engine_guard.as_ref() {
                engine.do_unfreeze_time();
                return true;
            }
        }
        false
    }

    pub fn script_current_track_name(&self) -> Option<String> {
        let engine_guard = self.stores.scripts().engine().read().ok()?;
        let engine = engine_guard.as_ref()?;
        Some(engine.get_current_track_name())
    }

    pub fn script_set_music_track(&self, track_name: &str) -> bool {
        let engine_guard = self.stores.scripts().engine().read().ok();
        let Some(engine_guard) = engine_guard else {
            return false;
        };
        let Some(engine) = engine_guard.as_ref() else {
            return false;
        };
        if let Some(action_handler) = engine.action_handler() {
            let _ = action_handler.music_set_track(track_name, false, false);
        }
        engine.set_current_track_name(track_name.to_string());
        true
    }

}

fn geometry_extent_mod_type_from_meta(kind: i32) -> Option<crate::common::GeometryExtentModType> {
    use crate::common::GeometryExtentModType;
    match kind {
        1 => Some(GeometryExtentModType::Type),
        2 => Some(GeometryExtentModType::Major),
        3 => Some(GeometryExtentModType::Minor),
        4 => Some(GeometryExtentModType::Height),
        _ => None,
    }
}

fn geometry_extent_meta_code(kind: crate::common::GeometryExtentModType) -> i32 {
    use crate::common::GeometryExtentModType;
    match kind {
        GeometryExtentModType::Type => 1,
        GeometryExtentModType::Major => 2,
        GeometryExtentModType::Minor => 3,
        GeometryExtentModType::Height => 4,
    }
}
