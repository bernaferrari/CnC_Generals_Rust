use super::effects::{
    add_object_to_pathfind_map, adjust_vector, apply_debris_model_and_anims,
    apply_dies_on_bad_land, enable_float_update, notify_first_slaved_update, play_ocl_fade_sound,
};
use super::*;
use crate::helpers::{
    FPF_USE_HIGHEST_LAYER, FindPositionOptions, TheGameLogic, ThePartitionManager,
};
use crate::modules::{
    BodyModuleInterfaceExt, ContainModuleInterfaceExt, PhysicsBehavior, PhysicsBehaviorExt,
};
use crate::object::drawable::DrawableArcExt;
use std::f32::consts::PI;

/// The original source stays available throughout each nugget. A mounted
/// death callback can also lend the parent for the exact prior-head backlink.
enum CreationSource<'a> {
    Shared(&'a Object),
    Borrowed(&'a mut Object),
}

impl std::ops::Deref for CreationSource<'_> {
    type Target = Object;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Shared(object) => object,
            Self::Borrowed(object) => object,
        }
    }
}

fn spawn_with_source(
    ctx: &CreationContext<'_>,
    source: &mut Option<CreationSource<'_>>,
    template: Arc<dyn ThingTemplate>,
    team: &Arc<RwLock<Team>>,
) -> Result<Arc<RwLock<Object>>, GameError> {
    match source {
        Some(CreationSource::Borrowed(owner)) => {
            ctx.thing_factory.new_object_with_borrowed_head(template, team, owner)
        }
        _ => ctx.thing_factory.new_object(template, team),
    }
}

trait LegacyGenericObjectCreation {
    fn really_create(
        &self,
        ctx: &CreationContext<'_>,
        pos: &Coord3D,
        mtx: Option<&Matrix3D>,
        orientation: Real,
        source_obj: Option<CreationSource<'_>>,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult;
    fn apply_properties_to_object(
        &self,
        ctx: &CreationContext<'_>,
        obj: &Arc<RwLock<Object>>,
        model_name: &str,
        pos: &Coord3D,
        mtx: Option<&Matrix3D>,
        orientation: Real,
        source_obj: Option<&Object>,
        lifetime_frames: UnsignedInt,
    );
    fn apply_fade_to_object(&self, debris: &Arc<RwLock<Object>>, source_obj: Option<&Object>);
    fn create_from_object(
        &self,
        ctx: &CreationContext<'_>,
        primary: CreationSource<'_>,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult;
}

impl LegacyGenericObjectCreation for GenericObjectCreationNugget {
    /// Create the object and apply all configured properties
    /// Matches C++ GenericObjectCreationNugget::reallyCreate (ObjectCreationList.cpp:1291-1408)
    fn really_create(
        &self,
        ctx: &CreationContext<'_>,
        pos: &Coord3D,
        mtx: Option<&Matrix3D>,
        orientation: Real,
        mut source_obj: Option<CreationSource<'_>>,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        if self.names.is_empty() {
            return None;
        }

        // C++ ObjectCreationList.cpp:1298-1299:
        // if (m_requiresLivePlayer && (!sourceObj || !sourceObj->getControllingPlayer()
        //     || !sourceObj->getControllingPlayer()->isPlayerActive())) return NULL;
        if self.requires_live_player {
            let Some(obj) = source_obj.as_deref() else {
                return None;
            };
            let Some(player_id) = obj.get_controlling_player_id() else {
                return None;
            };
            let active = crate::player::with_player(player_id as i32, |player_guard| {
                player_guard.is_player_active()
            })
            .unwrap_or(false);
            if !active {
                return None;
            }
        }

        let __player_list_arc = crate::player::ThePlayerList();
        let mut debris_owner = __player_list_arc.read().ok().and_then(|list| {
            list.get_neutral_player().and_then(|neutral| {
                neutral
                    .read()
                    .ok()
                    .and_then(|neutral_guard| neutral_guard.get_default_team_id())
            })
        });

        if let Some(obj) = source_obj.as_deref() {
            if let Some(player_id) = obj.get_controlling_player_id() {
                if let Some(team_id) =
                    crate::player::with_player(player_id as i32, |player_guard| {
                        player_guard.get_default_team_id()
                    })
                    .flatten()
                {
                    debris_owner = Some(team_id);
                }
            }
        }

        let mut container: Option<Arc<RwLock<Object>>> = None;
        if !self.put_in_container.is_empty() {
            if let Some(container_tmpl) = ctx.thing_factory.find_template(&self.put_in_container) {
                if let Some(team_id) = debris_owner {
                    let published_team_factory = crate::team::get_team_factory();
                    let team = published_team_factory
                        .lock()
                        .ok()
                        .and_then(|factory| factory.instances().find_by_id(team_id));
                    if let Some(obj) = team.and_then(|team| {
                        spawn_with_source(ctx, &mut source_obj, container_tmpl, &team).ok()
                    }) {
                        if let Some(src) = source_obj.as_deref() {
                            if let Ok(mut obj_guard) = obj.write() {
                                obj_guard.set_producer(Some(src));
                            }
                        }
                        container = Some(obj);
                    }
                }
            }
        }

        let mut first_object: Option<Arc<RwLock<Object>>> = None;

        // Create each debris/object
        for _nn in 0..self.debris_to_generate {
            // Pick random name
            let pick = ctx
                .game_logic
                .random_value(0, (self.names.len() - 1) as Int) as usize;
            let name = &self.names[pick];

            // Find template
            let tmpl = if self.name_are_objects {
                ctx.thing_factory.find_template(name)
            } else {
                // C++ ObjectCreationList.cpp:1334-1339 — skip generic debris when LOD asks.
                if crate::helpers::TheGameLODManager::is_debris_skipped() {
                    continue;
                }
                ctx.thing_factory.find_template("GenericDebris")
            };

            let Some(tmpl) = tmpl else {
                continue;
            };

            // Create object
            let Some(team_id) = debris_owner else {
                continue;
            };

            let published_team_factory = crate::team::get_team_factory();
            let team = published_team_factory
                .lock()
                .ok()
                .and_then(|factory| factory.instances().find_by_id(team_id));
            let Some(debris) =
                team.and_then(|team| spawn_with_source(ctx, &mut source_obj, tmpl, &team).ok())
            else {
                continue;
            };

            if first_object.is_none() {
                first_object = Some(Arc::clone(&debris));
            }

            // Set producer
            if let Some(src) = source_obj.as_deref() {
                if let Ok(mut debris_guard) = debris.write() {
                    debris_guard.set_producer(Some(src));
                }
            }

            // C++ ObjectCreationList.cpp:1356-1361
            // preserveLayer copies the source pathfind layer when not stuffing into a container.
            if self.preserve_layer && source_obj.is_some() && container.is_none() {
                if let Some(src) = source_obj.as_deref() {
                    let layer = src.get_layer();
                    if layer != PathfindLayerEnum::Ground {
                        if let Ok(mut debris_guard) = debris.write() {
                            debris_guard.set_layer(layer);
                        }
                    }
                }
            }

            // C++ ObjectCreationList.cpp:1363-1364 — stuff into container *before* doStuffToObj.
            if let Some(ref cont) = container {
                if let Ok(cont_guard) = cont.read() {
                    if let Some(contain_module) = cont_guard.get_contain() {
                        if let Ok(debris_guard) = debris.read() {
                            if contain_module.is_valid_container_for(&*debris_guard, true) {
                                contain_module.add_to_contain(&*debris_guard);
                            }
                        }
                    }
                }
            }

            let mut spawn_pos = *pos;
            if self.spread_formation {
                if let Some(partition) = ThePartitionManager::get() {
                    let mut options = FindPositionOptions::default();
                    options.min_radius = ctx.game_logic.random_value_real(
                        self.min_distance_a_formation,
                        self.min_distance_b_formation,
                    );
                    options.max_radius = self.max_distance_formation;
                    options.flags = FPF_USE_HIGHEST_LAYER;

                    let mut result_pos = spawn_pos;
                    if partition.find_position_around_with_options(pos, &options, &mut result_pos) {
                        spawn_pos = result_pos;
                    }
                }
            }

            // Apply all object properties (pass RwLock, will lock inside)
            self.apply_properties_to_object(
                ctx,
                &debris,
                name,
                &spawn_pos,
                mtx,
                orientation,
                source_obj.as_deref(),
                lifetime_frames,
            );

            // C++ ObjectCreationList.cpp:1387-1401 — fade after doStuffToObj.
            self.apply_fade_to_object(&debris, source_obj.as_deref());
        }

        // C++ ObjectCreationList.cpp:1404-1405 — doStuffToObj on the container last.
        if let Some(ref cont) = container {
            self.apply_properties_to_object(
                ctx,
                cont,
                "",
                pos,
                mtx,
                orientation,
                source_obj.as_deref(),
                lifetime_frames,
            );
        }

        // Return container if created, otherwise first object
        container.or(first_object)
    }

    /// Apply all properties to a created object
    /// Combines logic from C++ doStuffToObj (ObjectCreationList.cpp:907-1289)
    fn apply_properties_to_object(
        &self,
        ctx: &CreationContext<'_>,
        obj: &Arc<RwLock<Object>>,
        model_name: &str,
        pos: &Coord3D,
        mtx: Option<&Matrix3D>,
        mut orientation: Real,
        source_obj: Option<&Object>,
        lifetime_frames: UnsignedInt,
    ) {
        // C++ ObjectCreationList.cpp:918-934 — explicit lifetime override wins;
        // the authored range applies only when max > 0. Routed through the
        // world scheduler before the object read guard is acquired.
        if lifetime_frames != 0 {
            ctx.game_logic
                .set_object_lifetime(obj, lifetime_frames, lifetime_frames);
        } else if self.max_frames > 0 {
            ctx.game_logic
                .set_object_lifetime(obj, self.min_frames, self.max_frames);
        }

        // Lock the object for reading (most operations are reads)
        let mut obj_read = match obj.read() {
            Ok(guard) => guard,
            Err(_) => return, // Failed to lock, skip this object
        };

        // C++ ObjectCreationList.cpp:936-951 — debris model/anim walk when !m_nameAreObjects.
        if !self.name_are_objects {
            apply_debris_model_and_anims(self, ctx, &*obj_read, model_name);
        }

        // Apply offset
        let mut offset = self.offset;
        if let Some(matrix) = mtx {
            offset = adjust_vector(&offset, matrix);
        }

        let mut chunk_pos = Coord3D::new(pos.x + offset.x, pos.y + offset.y, pos.z + offset.z);

        // C++ ObjectCreationList.cpp:962-970 — attach named particle system.
        // Fail-closed via helpers::attach_particle_system_to_object (no panic).
        if !self.particle_sys_name.is_empty() {
            let _ = crate::helpers::attach_particle_system_to_object(
                &self.particle_sys_name,
                obj_read.get_id(),
            );
        }

        // C++ ObjectCreationList.cpp:972-977
        if self.ignore_primary_obstacle {
            if let (Some(src), Some(physics)) = (source_obj, obj_read.get_physics()) {
                physics.set_ignore_collisions_with(src.get_id());
            }
        }

        // Set initial health
        // Matches C++ lines 980-983
        if let Some(body) = obj_read.get_body_module() {
            let health_percent = ctx
                .game_logic
                .random_value_real(self.min_health, self.max_health);
            body.set_initial_health(health_percent * 100.0);
        }

        // C++ ObjectCreationList.cpp:985-994 — first SlavedUpdateInterface::onEnslave.
        if let Some(src) = source_obj {
            notify_first_slaved_update(&*obj_read, src.get_id());
        }

        // Inherit veterancy
        // Matches C++ lines 996-1006
        if self.inherit_veterancy {
            if let Some(src) = source_obj {
                drop(obj_read);
                if let Ok(mut obj_write) = obj.write() {
                    // C++ ExperienceTracker.cpp:82-95 seeds XP from the owner
                    // template's ExperienceRequired. Read the table off the
                    // already-borrowed object (the tracker's ambient owner
                    // lookup would re-lock this object while we hold its
                    // write lock).
                    let required: [i32; 4] = std::array::from_fn(|level| {
                        obj_write.get_template().get_experience_required(level)
                    });
                    let inherited = obj_write.with_experience_tracker_mut(|tracker_guard| {
                        if tracker_guard.is_trainable() {
                            let level = src.get_veterancy_level();
                            tracker_guard.set_veterancy_level_with_requirements(level, &required);
                            true
                        } else {
                            false
                        }
                    });
                    if inherited == Some(true) {
                        // C++ passes the already-borrowed destination to ScriptEngine.
                        let _ = crate::scripting::engine::transfer_object_name_to_object(
                            src.get_name(),
                            &mut obj_write,
                        );
                    }
                }
                match obj.read() {
                    Ok(guard) => obj_read = guard,
                    Err(_) => return,
                }
            }
        }

        // Set invulnerable time
        // Matches C++ lines 1008-1011
        let obj_read = if self.invulnerable_time > 0 {
            drop(obj_read);
            if let Ok(mut obj_write) = obj.write() {
                obj_write.go_invulnerable(self.invulnerable_time);
            }
            match obj.read() {
                Ok(guard) => guard,
                Err(_) => return,
            }
        } else {
            obj_read
        };

        // Process disposition flags
        // Matches C++ lines 1013-1220

        // INHERIT_VELOCITY
        if self.disposition.has(DebrisDisposition::INHERIT_VELOCITY) {
            if let Some(src) = source_obj {
                if let (Some(src_physics), Some(obj_physics)) =
                    (src.get_physics(), obj_read.get_physics())
                {
                    let velocity = src_physics.get_velocity();
                    obj_physics.apply_force(&velocity);
                }
            }
        }

        // Process disposition flags that require mutations
        // We need to drop the read lock before each write operation
        let needs_relock = self.disposition.has(DebrisDisposition::LIKE_EXISTING)
            || self.disposition.has(DebrisDisposition::ON_GROUND_ALIGNED)
            || self.disposition.has(DebrisDisposition::SEND_IT_OUT)
            || self.disposition.has(
                DebrisDisposition::SEND_IT_FLYING
                    | DebrisDisposition::SEND_IT_UP
                    | DebrisDisposition::RANDOM_FORCE,
            );

        if needs_relock {
            drop(obj_read);
        }

        // LIKE_EXISTING - set orientation and position to match source
        // C++ ObjectCreationList.cpp:1023-1057
        if self.disposition.has(DebrisDisposition::LIKE_EXISTING) {
            if let Ok(mut obj_write) = obj.write() {
                if let Some(matrix) = mtx {
                    obj_write.set_transform_matrix(matrix);
                } else {
                    let _ = obj_write.set_orientation(orientation);
                }
                let _ = obj_write.set_position(&chunk_pos);
                if let Some(src) = source_obj {
                    if src.is_above_terrain() {
                        if let Some(physics) = obj_write.get_physics() {
                            physics.set_allow_to_fall(true);
                        }
                    }
                }
                if obj_write.is_kind_of(KindOf::Structure) {
                    ctx.terrain_logic.flatten_terrain(&*obj_write);
                    let mut adjusted_pos = *obj_write.get_position();
                    // C++ uses the original `pos` xy for ground height, not chunkPos.
                    adjusted_pos.z = ctx.terrain_logic.get_ground_height(pos.x, pos.y);
                    let _ = obj_write.set_position(&adjusted_pos);
                    add_object_to_pathfind_map(&*obj_write);
                }
            }
        }

        // ON_GROUND_ALIGNED - place on ground with random orientation
        // C++ ObjectCreationList.cpp:1061-1072
        if self.disposition.has(DebrisDisposition::ON_GROUND_ALIGNED) {
            if let Ok(mut obj_write) = obj.write() {
                chunk_pos.z = 99999.0;
                let layer = ctx
                    .terrain_logic
                    .get_highest_layer_for_destination(&chunk_pos);
                let random_orient = ctx.game_logic.random_value_real(0.0, 2.0 * PI);
                let _ = obj_write.set_orientation(random_orient);
                chunk_pos.z = ctx
                    .terrain_logic
                    .get_layer_height(chunk_pos.x, chunk_pos.y, layer);
                // C++ 1068-1069: slightly above bridges / non-ground layers.
                if layer != PathfindLayerEnum::Ground {
                    chunk_pos.z += 1.0;
                }
                obj_write.set_layer(layer);
                let _ = obj_write.set_position(&chunk_pos);
            }
        }

        // SEND_IT_OUT - push debris outward horizontally
        if self.disposition.has(DebrisDisposition::SEND_IT_OUT) {
            if let Ok(mut obj_write) = obj.write() {
                let random_orient = ctx.game_logic.random_value_real(0.0, 2.0 * PI);
                let _ = obj_write.set_orientation(random_orient);
                chunk_pos.z = ctx
                    .terrain_logic
                    .get_ground_height(chunk_pos.x, chunk_pos.y);
                let _ = obj_write.set_position(&chunk_pos);
            }
        }

        // SEND_IT_FLYING | SEND_IT_UP | RANDOM_FORCE
        if self.disposition.has(
            DebrisDisposition::SEND_IT_FLYING
                | DebrisDisposition::SEND_IT_UP
                | DebrisDisposition::RANDOM_FORCE,
        ) {
            if let Ok(mut obj_write) = obj.write() {
                if let Some(matrix) = mtx {
                    obj_write.set_transform_matrix(matrix);
                }
                let _ = obj_write.set_position(&chunk_pos);
            }
        }

        // Re-acquire read lock for physics operations
        let mut obj_read = if needs_relock {
            match obj.read() {
                Ok(guard) => guard,
                Err(_) => return,
            }
        } else {
            // Already have obj_read from earlier
            match obj.read() {
                Ok(guard) => guard,
                Err(_) => return,
            }
        };

        // Apply physics forces
        if self.disposition.has(DebrisDisposition::SEND_IT_OUT) {
            if let Some(physics) = obj_read.get_physics() {
                if !self.name_are_objects {
                    physics.set_mass(self.mass);
                }
                physics.set_extra_friction(self.extra_friction);

                let horiz_force = 4.0 * self.disposition_intensity;
                let force = Coord3D::new(
                    ctx.game_logic.random_value_real(-horiz_force, horiz_force),
                    ctx.game_logic.random_value_real(-horiz_force, horiz_force),
                    0.0,
                );
                physics.apply_force(&force);

                if self.orient_in_force_direction {
                    orientation = force.y.atan2(force.x);
                }
            }
        }

        if self.disposition.has(
            DebrisDisposition::SEND_IT_FLYING
                | DebrisDisposition::SEND_IT_UP
                | DebrisDisposition::RANDOM_FORCE,
        ) {
            if let Some(physics) = obj_read.get_physics() {
                drop(obj_read);
                if !self.name_are_objects {
                    physics.set_mass(self.mass);
                }

                physics.set_extra_bounciness(self.extra_bounciness);
                physics.set_extra_friction(self.extra_friction);
                physics.set_allow_bouncing(true);
                physics.set_bounce_sound(Some(
                    game_engine::common::audio::AudioEventRts::with_event_name(
                        &self.bounce_sound,
                    ),
                ));

                let (force, [yaw, roll, pitch]) =
                    self.draw_flight(|lo, hi| ctx.game_logic.random_value_real(lo, hi));

                physics.apply_force(&force);

                if self.orient_in_force_direction {
                    orientation = force.y.atan2(force.x);
                }

                physics.set_angles(orientation, 0.0, 0.0);
                physics.set_yaw_rate(yaw);
                physics.set_roll_rate(roll);
                physics.set_pitch_rate(pitch);
                obj_read = match obj.read() {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
            }
        }

        // WHIRLING
        if self.disposition.has(DebrisDisposition::WHIRLING) {
            if let Some(physics) = obj_read.get_physics() {
                let yaw = ctx
                    .game_logic
                    .random_value_real(-self.disposition_intensity, self.disposition_intensity);
                let roll = ctx
                    .game_logic
                    .random_value_real(-self.disposition_intensity, self.disposition_intensity);
                let pitch = ctx
                    .game_logic
                    .random_value_real(-self.disposition_intensity, self.disposition_intensity);

                physics.set_yaw_rate(yaw);
                physics.set_roll_rate(roll);
                physics.set_pitch_rate(pitch);
            }
        }

        // FLOATING — C++ ObjectCreationList.cpp:1212-1220
        if self.disposition.has(DebrisDisposition::FLOATING) {
            enable_float_update(&*obj_read);
        }

        // Contain inside source
        // Matches C++ ObjectCreationList.cpp:1222-1238
        // C++ stillborns the new object whenever contain fails (no module, invalid
        // capacity, or null source). Fail-closed on try_lock / add_to_contain miss.
        if self.contain_inside_source_object {
            let contained_ok = source_obj
                .and_then(|src| src.get_contain().map(|contain| (src, contain)))
                .and_then(|(src, contain)| {
                    let mut contain_guard = contain.try_lock().ok()?;
                    if !contain_guard.is_valid_container_for(&*obj_read, true) {
                        return None;
                    }
                    contain_guard.add_to_contain(&*obj_read).ok()?;
                    // Need to hide if they are hidden.
                    // Matches C++ ObjectCreationList.cpp:1230-1232
                    if let Some(src_draw) = src.get_drawable() {
                        if let Some(obj_draw) = obj_read.get_drawable() {
                            if src_draw.is_drawable_effectively_hidden() {
                                obj_draw.set_drawable_hidden(true);
                            }
                        }
                    }
                    Some(())
                })
                .is_some();
            if !contained_ok {
                // DEBUG_ASSERTCRASH + TheGameLogic->destroyObject(obj)
                let object_id = obj_read.id();
                drop(obj_read);
                let _ = TheGameLogic::destroy_object_by_id(object_id);
                return;
            }
        }

        // Dies on bad land (water, cliffs, impassable)
        // Matches C++ ObjectCreationList.cpp lines 1243-1284
        if self.dies_on_bad_land {
            apply_dies_on_bad_land(ctx, obj, obj_read);
            return;
        }

        // Drop the read lock at the end
        drop(obj_read);
    }

    /// ObjectCreationList.cpp:1387-1401
    fn apply_fade_to_object(&self, debris: &Arc<RwLock<Object>>, source_obj: Option<&Object>) {
        if self.fade_in {
            play_ocl_fade_sound(&self.fade_sound_name, debris, source_obj);
            if let Ok(debris_guard) = debris.read() {
                if let Some(drawable) = debris_guard.get_drawable() {
                    drawable.fade_in(self.fade_frames);
                }
            }
        }
        if self.fade_out {
            play_ocl_fade_sound(&self.fade_sound_name, debris, source_obj);
            if let Ok(debris_guard) = debris.read() {
                if let Some(drawable) = debris_guard.get_drawable() {
                    drawable.fade_out(self.fade_frames);
                }
            }
        }
    }

    fn create_from_object(
        &self,
        ctx: &CreationContext<'_>,
        primary: CreationSource<'_>,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        if self.skip_if_significantly_airborne && primary.is_significantly_above_terrain() {
            return None;
        }
        let pos = *primary.get_position();
        let transform = primary.get_transform_matrix();
        let orientation = primary.get_orientation();
        self.really_create(
            ctx,
            &pos,
            Some(&transform),
            orientation,
            Some(primary),
            lifetime_frames,
        )
    }
}

impl ObjectCreationNugget for GenericObjectCreationNugget {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn create_with_angle(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        _secondary: &Coord3D,
        angle: Real,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        // Skip if significantly airborne
        if self.skip_if_significantly_airborne {
            if let Some(obj) = primary_obj {
                if obj.is_significantly_above_terrain() {
                    return None;
                }
            }
        }

        let orientation = if angle == INVALID_ANGLE { 0.0 } else { angle };
        self.really_create(
            ctx,
            primary,
            None,
            orientation,
            primary_obj.map(CreationSource::Shared),
            lifetime_frames,
        )
    }

    fn create_with_objects(
        &self,
        ctx: &CreationContext<'_>,
        primary: &Object,
        _secondary: Option<&Object>,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        self.create_from_object(ctx, CreationSource::Shared(primary), lifetime_frames)
    }

    fn create_with_borrowed_primary(
        &self,
        ctx: &CreationContext<'_>,
        primary: &mut Object,
        _secondary_id: ObjectID,
    ) -> CreationResult {
        self.create_from_object(ctx, CreationSource::Borrowed(primary), 0)
    }
}
