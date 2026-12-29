use super::super::*;
use crate::presentation_frame::building_life::{Stage, PLAN_OPACITY};
use super::{
    beacon_radius, drawn_scene_candidate, only_for_construction, real_w3d_name_resolved,
    selected_draw_models_for_collection, stamp_skinned_hierarchy_bind_pose,
};

/// Where and how a tree object stands, from the matrix its model would use.
#[cfg(feature = "game_client")]
fn rooted_stem(
    species: &game_client::terrain::grove::Species,
    model: &crate::assets::W3DModel,
    unit: &crate::presentation_frame::UnitRenderInput,
    world: Mat4,
) -> game_client::terrain::grove::Stem {
    use glam::Vec3Swizzles;
    use game_client::terrain::grove::Stem;
    let (low, high) = (model.bounding_box_min, model.bounding_box_max);
    let scale = world.y_axis.truncate().length();
    let up = world.y_axis.truncate().normalize_or(Vec3::Y).xzy();
    let lean = glam::Quat::from_rotation_arc(Vec3::Z, up);
    let ahead = lean.inverse() * world.x_axis.truncate().xzy();
    let reach = (high.x - low.x).max(high.z - low.z) * 0.5;
    let root = world.w_axis.truncate().xzy();
    let mut stem = Stem::new(species, root, ahead.y.atan2(ahead.x), high.y * scale, reach * scale);
    stem.lean = lean.to_array();
    stem.down = f32::from(up.z < 0.12);
    if unit.conditions.model_condition_bits >> crate::game_logic::host_enum_table_residual::aflame_model_bit() & 1 != 0 {
        stem.burning = 1.;
        stem.charred = stem.charred.max(0.55);
        stem.lost = stem.lost.max(0.25);
    }
    stem.turn_to_ash(glam::Vec2::new(unit.topple_dir_x, unit.topple_dir_y), unit.ash);
    stem
}

struct PreparedModelPose {
    animation_binding: Option<crate::assets::W3dAnimationBinding>,
    anim_frame: f32,
    weapon_controls: Vec<crate::assets::W3dWeaponVisualControl>,
    authored_subobject_visibility: Vec<crate::assets::AuthoredDrawSubobjectVisibility>,
}

#[cfg(feature = "game_client")]
struct PendingParticleModule<'a> {
    module: u32,
    tag: &'a str,
    state_index: u32,
    rows: &'a [(String, String)],
}

#[cfg(feature = "game_client")]
impl PendingParticleModule<'_> {
    fn install(
        &self,
        visual_state: &mut installed_draw_pose::ObjectVisualState,
        sync_ms: u32,
        receiver: &mut dyn NativeFrameRenderReceiver,
        binding: Option<game_client::core::PresentationDirectDrawableBindingKey>,
        mesh_scale: f32,
        world_matrix: Mat4,
        object_id: ObjectID,
    ) {
        let draw_module_index = self.module;
        use generals_presentation::draw::InstalledStateParticleRow;
        let instance_scale = Mat4::from_scale(Vec3::splat(mesh_scale));
        let axis = super::super::gameplay_to_render_axis_matrix();
        let cpp_world = axis * world_matrix * axis;
        let prepared: Result<Vec<_>, _> = self
            .rows
            .iter()
            .map(|(bone_name, template)| {
                let bone = visual_state.installed_client_bone(sync_ms, bone_name)?;
                Ok(InstalledStateParticleRow {
                    template: template.clone(),
                    bone_name: bone_name.clone(),
                    bone: bone.map(|(index, local)| (index as i32, instance_scale * local)),
                    world_bone: bone.map(|(_, local)| cpp_world * local),
                })
            })
            .collect::<Result<_, super::super::installed_draw_pose::NativeCameraPoseUnavailable>>();
        if let Err(error) = prepared
            .map_err(|error| format!("{error:?}"))
            .and_then(|rows| {
                receiver.receive_installed_state_particles(
                    binding.expect("particle rows require an admitted actor"),
                    self.tag,
                    self.state_index,
                    Some(&rows),
                )
            })
        {
            warn!(
                "Receiving installed particle pose for {object_id:?} module {draw_module_index}: {error}"
            );
        }
    }
}

fn visible_mesh_transform(
    w3d_model: &crate::assets::W3DModel,
    mesh_idx: usize,
    mesh_pose: &impl Fn(usize) -> Option<(Mat4, bool)>,
    world_is_night: bool,
    weapon_controls: &[crate::assets::W3dWeaponVisualControl],
    authored_subobject_visibility: &[crate::assets::AuthoredDrawSubobjectVisibility],
    template_name: &str,
    model_name: &str,
    warned: &mut HashSet<String>,
) -> Option<Mat4> {
    // Run all cheap visibility, LOD, headlight, and transform
    // guards BEFORE cloning materials or touching asset caches.
    let mesh = &w3d_model.meshes[mesh_idx];
    let (mesh_local_transform, animation_visible) = mesh_pose(mesh_idx)?;
    if !animation_visible {
        return None;
    }
    if !world_is_night && mesh.name.contains("HEADLIGHT") {
        return None;
    }
    if !w3d_model
        .muzzle_flash_visibility_override_for_mesh(mesh_idx, weapon_controls)
        .unwrap_or_else(|| {
            let default_muzzle_hidden = mesh.name.as_bytes().get(..8).is_some_and(|prefix| {
                prefix.eq_ignore_ascii_case(b"MUZZLEFX") || prefix.eq_ignore_ascii_case(b"BARRELFX")
            });
            !default_muzzle_hidden
                && w3d_model.mesh_visible_for_authored_subobject_directives(
                    mesh_idx,
                    authored_subobject_visibility,
                )
        })
    {
        return None;
    }
    if !transform_is_reasonable_for_mesh(mesh_local_transform) {
        let key = format!("{}::{}::{}", template_name, model_name, mesh.name);
        if warned.insert(key.clone()) {
            warn!(
                "Invalid mesh local transform for '{}': template='{}' model='{}' mesh='{}'; skipping (C++ does not identity-draw failed HLOD binds)",
                key, template_name, model_name, mesh.name
            );
        }
        return None;
    }

    Some(mesh_local_transform)
}

/// Keep the original material borrowed unless the template supplies a
/// missing texture. Negative lookups are also cached for the whole template.
fn unit_mesh_material<'a>(
    material: &'a W3DMaterial,
    template_name: &str,
    model_name: &str,
    object_id: ObjectID,
    assets: Option<&Mutex<crate::assets::AssetManager>>,
    cache: &mut HashMap<String, Option<String>>,
    missing: &mut HashSet<String>,
) -> std::borrow::Cow<'a, W3DMaterial> {
    use std::borrow::Cow;
    if material.texture_name.is_some() {
        return Cow::Borrowed(material);
    }
    let texture = if let Some(cached) = cache.get(template_name) {
        cached.as_deref()
    } else {
        let resolved = assets.and_then(|assets| {
            let assets = assets.lock().ok()?;
            let Some(definition) = assets.resolve_object_definition(template_name, None) else {
                if missing.insert(template_name.to_owned()) {
                    debug!(
                        "WW3D assets: no INI definition for '{}' (model hint: {:?})",
                        template_name,
                        Some(model_name)
                    );
                }
                return None;
            };
            let Some(texture) = definition.get_primary_texture() else {
                if missing.insert(format!("{}::texture", template_name)) {
                    debug!(
                        "WW3D assets: INI definition for '{}' defines no textures",
                        template_name
                    );
                }
                return None;
            };
            trace!(
                "WW3D material fallback: object {} ('{}') -> texture {}",
                object_id, template_name, texture
            );
            Some(texture.to_string())
        });
        cache
            .entry(template_name.to_owned())
            .or_insert(resolved)
            .as_deref()
    };
    let Some(texture) = texture else {
        return Cow::Borrowed(material);
    };
    let mut fallback = material.clone();
    fallback.texture_name = Some(texture.to_owned());
    Cow::Owned(fallback)
}

enum Candidate {
    Mesh(usize),
    #[cfg(feature = "game_client")]
    NativeActor(
        usize,
        game_client::core::PresentationDirectDrawableBindingKey,
    ),
    #[cfg(feature = "game_client")]
    Aux(game_client::core::game_client::NativeAuxiliaryReceipt),
}

#[derive(Default)]
struct CollectionCounts {
    alive_objects: usize,
    fow_filtered: usize,
    frustum_culled: usize,
    model_missing: usize,
}

/// A preview prioritizes nearby loads when its budget is limited. Ties and
/// synchronous loads use object ID, preserving input order for duplicate IDs.
fn preview_indices(
    rows: impl Iterator<Item = (ObjectID, Vec3)>,
    camera_position: Vec3,
    loading: ModelLoading,
) -> impl Iterator<Item = usize> {
    let mut indices: Vec<_> = rows
        .enumerate()
        .map(|(index, (id, position))| {
            let distance = match loading {
                ModelLoading::Synchronous => 0.0,
                ModelLoading::Deferred(_) => position.distance_squared(camera_position),
            };
            (distance, id, index)
        })
        .collect();
    indices.sort_by(|&(da, ida, _), &(db, idb, _)| {
        da.partial_cmp(&db)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| ida.cmp(&idb))
    });
    indices.into_iter().map(|(_, _, index)| index)
}

/// Native draws visit the receiving Drawable list in construction order.
/// Depth sorting happens after the callbacks have run.
fn draw_candidates(
    unit_inputs: &[crate::presentation_frame::UnitRenderInput],
    camera_position: Vec3,
    loading: ModelLoading,
    #[cfg(feature = "game_client")] native_roster: Option<Vec<game_client::core::game_client::NativeDrawCandidate>>,
    #[cfg(feature = "game_client")] mut actors: game_engine::common::fast_hash::FxHashMap<u32, usize>,
    #[cfg(feature = "game_client")] repeated_id: bool,
) -> Result<Vec<Candidate>> {
    let preview = || {
        preview_indices(
            unit_inputs.iter().map(|row| (row.id, row.position)),
            camera_position,
            loading,
        )
    };
    #[cfg(feature = "game_client")]
    if let Some(roster) = native_roster {
        // Preserve which row wins if a compatibility snapshot repeats an ID.
        if repeated_id {
            for index in preview() {
                let input = &unit_inputs[index];
                if !input.engine_bridged {
                    actors.insert(input.id.0, index);
                }
            }
        }
        let mut ordered = Vec::with_capacity(roster.len());
        for candidate in roster {
            match candidate {
                game_client::core::game_client::NativeDrawCandidate::Actor(key) => {
                    if let Some(index) = actors.remove(&key.object_id) {
                        ordered.push(Candidate::NativeActor(index, key));
                    }
                }
                game_client::core::game_client::NativeDrawCandidate::Aux(receipt) => {
                    ordered.push(Candidate::Aux(receipt))
                }
            }
        }
        if !actors.is_empty() {
            let mut orphans: Vec<_> = actors.keys().copied().collect();
            orphans.sort_unstable();
            return Err(anyhow::anyhow!(
                "native frozen actor has no canonical Drawable roster entry (objects {orphans:?})"
            ));
        }
        return Ok(ordered);
    }
    Ok(preview().map(Candidate::Mesh).collect())
}

fn unit_death_tint(unit: &crate::presentation_frame::UnitRenderInput) -> [f32; 3] {
    if unit.conditions.object_type != crate::presentation_frame::PresentationObjectType::Infantry {
        unit.status_tint
    } else if unit.death_type_name.contains("BURNED") {
        [-0.6; 3]
    } else if unit.death_type_name.contains("POISONED") {
        [-0.22, -0.02, -0.3]
    } else {
        unit.status_tint
    }
}

/// Calculated once per actor, shared by every mesh and its attachments.
struct UnitStyle {
    visibility: ObjectVisibility,
    flash: f32,
    flash_color: [f32; 4],
    death_tint: [f32; 3],
}

impl UnitStyle {
    fn apply(&self, item: &mut RenderItem, u: &crate::presentation_frame::UnitRenderInput,
             tint: [f32; 3], front: Option<(f32, u32)>) {
        item.apply_frozen_presentation_visuals(
            self.visibility, self.flash, u.team_color, u.poison_tinted, self.flash_color,
        );
        item.apply_status_tint(tint);
        item.construction_front = front;
    }
}

// Construction tracing and aggregate house colours use the unmodified opacity.
fn apply_unit_opacity(item: &mut RenderItem, u: &crate::presentation_frame::UnitRenderInput) {
    item.set_presentation_opacity(u.presentation_opacity);
    item.apply_heat_vision_second_pass(u.second_material_pass_opacity);
}

/// The model selected for this specific Draw module. It borrows the frozen
/// actor, so animation and materials cannot accidentally switch to live data.
struct UnitDraw<'a> {
    unit: &'a crate::presentation_frame::UnitRenderInput,
    draw: &'a crate::assets::AuthoredDrawModel,
    model: &'a Arc<crate::assets::W3DModel>,
    world: Mat4,
    instance: Option<Mat4>,
    ghost_scale: Option<f32>,
    visible: bool,
    tint: Option<DrawableSceneLightTint>,
    construction_front: Option<(f32, u32)>,
    site: Option<(Stage, crate::presentation_frame::building_life::Look)>,
    planned: bool,
    framed: bool,
    style: &'a UnitStyle,
}

/// Shared across all the actor's Draw modules, initialized only once a
/// loaded model actually needs animation and weapon playback.
struct DrawView<'a> {
    actor: Option<&'a crate::presentation_frame::RenderableObject>,
    frame: Option<&'a crate::presentation_frame::PresentationFrame>,
    camera: Vec3,
    delta_time: f32,
    shots: &'a [&'a crate::presentation_frame::FrozenWeaponVisualDispatchPlan],
}

/// Frame-local visibility policy. Frustum checks are per-model, while
/// shroud, fog-memory eligibility and remains belong to the whole actor.
struct ModelVisibility {
    planes: [CullingPlane; 6],
    camera: Vec3,
    sea_level: Option<f32>,
    warmed: smallvec::SmallVec<[*const crate::assets::W3DModel; 8]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModelPass {
    Main,
    Mirror,
    FogMemory,
}

#[derive(Clone, Copy)]
struct ActorVisibility {
    hidden: bool,
    remembers_ghost: bool,
    draw_offscreen: bool,
}

impl ActorVisibility {
    fn admit(
        self,
        visibility: SceneVisibility,
        counts: &mut CollectionCounts,
    ) -> Option<ModelPass> {
        let culled = !self.draw_offscreen && visibility == SceneVisibility::Culled;
        counts.frustum_culled += usize::from(culled);
        counts.fow_filtered += usize::from(self.hidden);
        if self.hidden || culled {
            return self.remembers_ghost.then_some(ModelPass::FogMemory);
        }
        if !self.draw_offscreen && visibility == SceneVisibility::MirrorOnly {
            return Some(ModelPass::Mirror);
        }
        Some(ModelPass::Main)
    }
}

impl ModelVisibility {
    fn classify(&self, center: Vec3, radius: f32) -> SceneVisibility {
        scene_visibility(&self.planes, center, radius, self.camera, self.sea_level)
    }

    /// Stage only cached, player-visible models just outside the frustum.
    /// Shared meshes in a formation spend the texture budget once.
    fn warm(
        &mut self,
        graphics: &GraphicsSystem,
        forward: &mut ForwardPass,
        name: &str,
        center: Vec3,
        radius: f32,
    ) {
        if self.warmed.len() == self.warmed.inline_size()
            || forward.pending_texture_stream.len() >= 64
            || !world_sphere_in_expanded_frustum(&self.planes, center, radius + 48., self.camera)
        {
            return;
        }
        let Some(model) = graphics.get_model(name) else {
            return;
        };
        let key = Arc::as_ptr(model);
        if self.warmed.contains(&key) {
            return;
        }
        self.warmed.push(key);
        for texture in model.texture_dependencies().take(12) {
            if ForwardPass::is_valid_texture_name(texture) {
                forward.queue_texture_stream(texture);
            }
        }
    }
}

impl RenderPipeline {
    /// Collect meshes from the frozen frame. Identity, pose, visibility and
    /// model keys belong to that snapshot. Only asset loading and client
    /// playback may consult the receiving renderer during collection.
    pub(in crate::graphics::render_pipeline) fn collect_render_items(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        camera_position: Vec3,
        loading: &mut ModelLoading,
        delta_time: f32,
        direct_scene_candidates: &mut Vec<FrozenDirectDrawableSceneCandidate>,
        #[cfg(feature = "game_client")]
        source: super::super::native_frame_receiver::NativeCollectSource<'_>,
        #[cfg(not(feature = "game_client"))] mut complete_physics_visual: Option<
            &mut dyn FnMut(
                &mut crate::presentation_frame::UnitRenderInput,
                &crate::presentation_frame::PresentationFrame,
            ) -> std::result::Result<Option<Mat4>, String>,
        >,
    ) -> Result<std::collections::HashMap<ObjectID, f32>> {
        #[cfg(feature = "game_client")]
        let mut native_receiver = match source {
            super::super::native_frame_receiver::NativeCollectSource::Native(receiver) => {
                Some(receiver)
            }
            #[cfg(test)]
            super::super::native_frame_receiver::NativeCollectSource::FrozenPreview => None,
        };
        #[cfg(feature = "game_client")]
        let native_roster = native_receiver
            .as_deref_mut()
            .map(|receiver| receiver.native_draw_candidates())
            .transpose()
            .map_err(anyhow::Error::msg)?;
        self.committed_host_ghost_draws.clear();
        // Per-Draw timing is only consumed by the debug breakdown. The
        // performance sampler times the complete pass in execute_inner.
        let trace_costs = log::log_enabled!(log::Level::Debug);
        let collect_started = trace_costs.then(Instant::now);
        self.wheels.begin_draw();
        self.soldiers.begin_draw();
        #[cfg(feature = "game_client")]
        if let Some(grove) = self.native_terrain.as_mut().and_then(|t| t.grove()) {
            grove.clear_guests();
            for (at, away, tall) in self.soldiers.scattered.drain(..) { grove.scatter_ash(at, away, tall); }
        }
        let mut frame_poses = std::mem::take(&mut self.frame_poses);
        frame_poses.begin_collection();

        // Share the installed frame with the minimap and post-collection passes.
        let presentation = self.presentation_frame.clone();
        // Consume detached restore data once against the frame actually drawn,
        // after any number of startup/load presentation handoffs.
        if let Some(frame) = presentation.as_deref() {
            self.prepare_pending_client_drawable_restore_for_frame(frame);
        }

        let shots = pipeline_drawable_state::index_fire_starts(
            &mut self.native_draw_world.drawable_visual_states,
            presentation.iter().flat_map(|frame| &frame.events).filter_map(|event| {
                match event {
                    crate::presentation_frame::PresentationEvent::WeaponDischarged {
                        visual_plan, ..
                    } => visual_plan.as_ref(),
                    _ => None,
                }
            }),
        );
        let mut frame_binding_cache = pipeline_drawable_state::FrameAnimationBindingCache::default();
        let mut frame_topology_cache = pipeline_drawable_state::FrameWeaponTopologyCache::default();
        let presentation_unit_pass = presentation.is_some();
        // Reset live-identity residual each collect; presentation path must stay at 0.
        self.debug_last_live_unit_identity_reads = 0;
        self.debug_last_presentation_live_fallback_reads = 0;
        let bypass_fow = presentation.as_ref().is_some_and(|frame| frame.fow_shell_bypass);

        let (mut unit_inputs, draw_index) = self.prepare_collection_inputs(presentation.as_ref());
        let volume_shadow_casters = draw_index.volume;
        trace!(
            "collect_render_items processing {} units (presentation_unit_pass={})",
            unit_inputs.len(),
            presentation_unit_pass
        );

        let mut counts = CollectionCounts::default();
        let view_proj = *projection_matrix * *view_matrix;
        let frustum_planes = extract_frustum_planes(&view_proj);
        #[cfg(feature = "game_client")]
        let sea_level = self
            .native_terrain
            .as_ref()
            .and_then(|terrain| terrain.visible_sea_level(view_proj));
        #[cfg(not(feature = "game_client"))]
        let sea_level = None;

        let mut visibility = ModelVisibility {
            planes: frustum_planes,
            camera: camera_position,
            sea_level,
            warmed: Default::default(),
        };
        let mut render_model_load_elapsed = Duration::ZERO;
        let mut render_item_build_elapsed = Duration::ZERO;
        // renderOneObject refreshes visibility once per Drawable, across all its meshes.
        let mut direct_scene_candidate_bindings =
            game_engine::common::fast_hash::FxHashSet::with_capacity_and_hasher(
                unit_inputs.len(),
                Default::default(),
            );

        let mut candidates = draw_candidates(
            &unit_inputs,
            camera_position,
            *loading,
            #[cfg(feature = "game_client")]
            native_roster,
            #[cfg(feature = "game_client")]
            draw_index.actors,
            #[cfg(feature = "game_client")]
            draw_index.repeated_id,
        )?;
        if let Some(presentation) = presentation.as_deref() {
            // Rally flags are client overlays with their own render inputs.
            // Only the simulation actor inputs above require roster entries.
            for marker in presentation.rally_point_marker_inputs() {
                candidates.push(Candidate::Mesh(unit_inputs.len()));
                unit_inputs.push(marker);
            }
        }
        let object_ids_elapsed = collect_started.as_ref().map_or(Duration::ZERO, |start| start.elapsed());

        self.sinking_hulls.begin_draw();
        let trace_id = if cfg!(debug_assertions) {
            std::env::var("GENERALS_TRACE_INFANTRY")
                .ok()
                .and_then(|id| id.parse::<u32>().ok())
        } else {
            None
        };
        let enhanced = presentation.as_deref().is_some_and(|f| f.poses.host_physics_visuals.enhanced);
        self.hear_sites(presentation.as_deref());
        let mut taking: Option<(ObjectID, usize, super::super::ruins::remains::Kind, usize)> = None;
        for candidate in candidates {
            if let Some(dead) = taking.take() { self.take_remains(dead, &unit_inputs); }
            #[cfg(feature = "game_client")]
            let mut actor = None;
            let index = match candidate {
                Candidate::Mesh(index) => index,
                #[cfg(feature = "game_client")]
                Candidate::NativeActor(index, key) => {
                    let identity = unit_inputs[index].draw_playback_identity.as_ref()
                        .ok_or_else(|| anyhow::anyhow!("native actor candidate has no frozen birth"))?;
                    if !native_draw_world::matches_actor_binding(
                        &self.native_draw_world.native_drawable_lifetimes, identity, key,
                    ) {
                        continue;
                    }
                    let Some(observation) = native_receiver
                        .as_deref()
                        .expect("native candidate requires native source")
                        .observe_drawable_mesh(key, &mut unit_inputs[index])
                        .map_err(anyhow::Error::msg)?
                    else { continue };
                    actor = Some((key, observation));
                    index
                }
                #[cfg(feature = "game_client")]
                Candidate::Aux(receipt) => {
                    let observed = native_receiver
                        .as_deref_mut()
                        .expect("Aux candidate requires native source")
                        .observe_auxiliary_drawable(&receipt)
                        .map_err(anyhow::Error::msg)?;
                    if let Some(observed) = observed {
                        self.collect_native_auxiliary_items(
                            graphics_system,
                            &receipt,
                            &observed,
                            &frustum_planes,
                            sea_level,
                            camera_position,
                            delta_time,
                        )?;
                    }
                    continue;
                }
            };
            let u = &mut unit_inputs[index];
            // engine_bridged already filtered in unit_render_inputs; keep guard.
            if u.engine_bridged {
                continue;
            }
            let object_id = u.id;
            use super::super::ruins::remains::Care;
            let care = if enhanced { self.remains.care(u, u.conditions.logic_frame, || self.soldiers.at_rest(object_id)) } else { Care::Living };
            match care {
                Care::Kept => continue,
                Care::Take(kind) => taking = Some((object_id, index, kind, self.render_items.len())),
                Care::Watch | Care::Living => {}
            }
            let native_ghost_scales = presentation
                .as_ref()
                .and_then(|frame| frame.scene.native_ghost_scale_sources.get(&object_id))
                .filter(|scales| u.draw_playback_identity.as_ref() == Some(&scales.identity));
            // GameClient owns the Drawable. Its instance scale is separate from asset drawScale.
            #[cfg(feature = "game_client")]
            let (
                binding,
                NativeDrawableMeshObservation {
                    instance,
                    scene_light_tint,
                },
            ) = actor
                .map(|(key, observation)| (Some(key), observation))
                .unwrap_or_default();
            #[cfg(not(feature = "game_client"))]
            let scene_light_tint = None;
            #[cfg(not(feature = "game_client"))]
            let instance = if let (Some(complete), Some(frame)) = (
                complete_physics_visual.as_deref_mut(),
                presentation.as_deref(),
            ) {
                complete(u, frame).map_err(anyhow::Error::msg)?
            } else {
                None
            };
            // Resolve transitions before reading the specialized draw payload.
            u.apply_live_draw_transition_playback(
                self.forward_pass.application_assets.as_deref(),
                &mut self.native_draw_world.live_draw_playback,
            );
            #[cfg(feature = "game_client")]
            let particle_draw_modules = match (
                native_receiver.as_deref_mut().zip(binding),
                u.receiving_draw_models.as_deref(),
                u.draw_playback_identity.as_ref(),
            ) {
                (Some((receiver, key)), Some(source), Some(identity)) => {
                    self.pending_particle_modules(source, identity, object_id, receiver, key)
                }
                _ => Vec::new(),
            };
            #[cfg(feature = "game_client")]
            let ground = native_receiver.as_deref().and_then(|r| r.ground_conditions());
            #[cfg(feature = "game_client")]
            let instance = self.sinking_hulls.instance(
                u, instance, self.native_terrain.as_ref(), ground, camera_position,
            );
            let drawable_world_matrix = u.world_matrix_with_drawable_instance(instance);
            #[cfg(feature = "game_client")]
            let drawable_world_matrix = u.relief_grounded(
                drawable_world_matrix,
                crate::presentation_frame::relief_grounding::drawn_relief(self.native_terrain.is_some(), ground),
            );
            let drawable_world_matrix = self.climb(u, drawable_world_matrix);
            #[cfg(feature = "game_client")]
            let specialized_draw = u.specialized_draw.as_deref();
            let enhanced_terrain = u.conditions.enhanced_models && self.native_terrain.is_some();
            let site = self.sites.look(object_id).filter(|_| enhanced_terrain);
            let planned = u.conditions.under_construction
                && u.conditions.enhanced_models && u.conditions.construction_percent <= 0.;
            if planned {
                // Only the owner sees the translucent plan before work starts.
                if !bypass_fow && let Some(frame) = presentation.as_deref()
                    && let Some(obj) = frame.objects.by_id(object_id)
                    && !frame.is_owned_by_local(obj)
                {
                    continue;
                }
                u.presentation_opacity *= PLAN_OPACITY;
            }
            let sold = site.is_some_and(|s| s.0 == Stage::Selling);
            let u = &*u;
            let template_name = u.template_name.as_str();
            let selection_radius = u.selection_radius;

            // A sale uses the standing building even if its current Draw state is empty.
            let mut draw_models = match sold.then(|| self.ruins.standing.get(&object_id)).flatten() {
                Some(standing) if !standing.draws.is_empty() => std::borrow::Cow::Owned(standing.draws.clone()),
                _ => selected_draw_models_for_collection(&u.draw_models, &u.model_key),
            };
            #[cfg(feature = "game_client")]
            if let Some(spec) = specialized_draw {
                if spec.is_science_hidden() {
                    continue;
                }
                if draw_models.is_empty() && spec.is_debris() {
                    draw_models = selected_draw_models_for_collection(&[], &spec.model_name);
                }
            }
            if u.conditions.is_structure && self.ruins.holds(object_id) { continue; }
            counts.alive_objects += 1;

            if draw_models.is_empty() && native_ghost_scales.is_none() {
                continue;
            }
            // Unseen landmarks still need a model for fog memory.
            let chart_only = native_ghost_scales.is_some_and(|scales| scales.chart_only);
            let fow_visibility = if bypass_fow { ObjectVisibility::FULLY_VISIBLE } else { u.fow_visibility };
            if !chart_only && !fow_visibility.should_render() {
                counts.fow_filtered += 1;
                trace!("Skipping unexplored object {object_id} for player {}", self.current_player_id);
                continue;
            }
            let style = UnitStyle {
                visibility: fow_visibility,
                flash: u.selection_flash_intensity(),
                flash_color: u.selection_flash_color_rgba(),
                death_tint: unit_death_tint(u),
            };
            let actor_visibility = ActorVisibility {
                hidden: chart_only || frozen_direct_candidate_is_scene_culled(
                    &self.presentation_direct_shroud_states,
                    self.presentation_direct_shroud_host_epoch,
                    object_id,
                    u.drawable_shroud,
                ),
                remembers_ghost: native_ghost_scales.is_some(),
                draw_offscreen: care != Care::Living,
            };
            let framed = !planned && site.is_some_and(|s| matches!(s.0, Stage::Building | Stage::Selling));
            let construction_front = self.unit_construction_front(
                u, site, framed, planned, drawable_world_matrix,
            );
            let replace_scaffolds = u.conditions.is_structure && enhanced_terrain;
            let draw_view = std::cell::OnceCell::new();
            let mut missing_unit_art = None;
            let mut expected_ghost_models = 0;
            let site_from = self.render_items.len();
            let mut ghost_render_objects = Vec::new();
            for draw_model in draw_models.iter() {
                let draw_module_index = draw_model.module_index;
                #[cfg(feature = "game_client")]
                if u.receiving_draw_models.as_ref().is_some_and(|models| {
                    models
                        .module_class_name(draw_module_index)
                        .is_some_and(|class| class.eq_ignore_ascii_case("W3DTreeDraw"))
                }) {
                    // C++ W3DTreeDraw::doDrawModule is empty. Its authored
                    // texture and exact source mesh are owned by terrain.
                    continue;
                }
                if replace_scaffolds && only_for_construction(u, draw_module_index) {
                    continue;
                }
                expected_ghost_models += 1;
                // A queued v4 visual record is a one-shot candidate. Remove
                // it before culling/model resolution so an unavailable mesh
                // cannot retain stale saved playback for a later retry.
                let pending_client_drawable_restore = self
                    .native_draw_world
                    .pending_client_drawable_imports
                    .remove(&(object_id.0, draw_module_index));
                let model_name = draw_model.model_key.as_str();
                if model_name.trim().is_empty() {
                    // An empty key cannot be an exact Draw submission.
                    counts.model_missing += 1;
                    continue;
                }
                if construction_front.is_some_and(|(ash, mode)| mode == 3 && ash > 0.85) { continue; }
                let mut draw_world_matrix = drawable_world_matrix;
                if !framed {
                    draw_model.adjust_construction_height(
                        &mut draw_world_matrix,
                        u.conditions.under_construction,
                        u.conditions.construction_percent,
                        u.max_height_above_position,
                    );
                }
                let world_matrix = gameplay_to_render_transform(draw_world_matrix);
                let world_position = world_matrix.w_axis.truncate();
                let (cull_center, cull_radius) = self.resolve_object_world_cull_sphere(
                    graphics_system,
                    model_name,
                    template_name,
                    selection_radius,
                    world_matrix,
                );
                let admission = visibility.classify(cull_center, cull_radius);
                let Some(pass) = actor_visibility.admit(admission, &mut counts) else {
                    if !actor_visibility.hidden {
                        visibility.warm(
                            graphics_system, &mut self.forward_pass, model_name,
                            cull_center, cull_radius,
                        );
                    }
                    continue;
                };
                let mirror_only = pass == ModelPass::Mirror;
                let model_load_started = trace_costs.then(Instant::now);
                let render_model_load_result = self.load_draw_model(
                    graphics_system, template_name, model_name, loading,
                );
                if let Some(start) = model_load_started { render_model_load_elapsed += start.elapsed(); }

                // Palms and reeds grow from our own fronds. The object keeps
                // deciding how they lean, burn and fall.
                #[cfg(feature = "game_client")]
                if pass == ModelPass::Main && let Some(species) = self.native_terrain().and_then(|t| t.draws_species(model_name)) {
                    if let RenderModelLoadResult::Ready(model) = &render_model_load_result {
                        let stem = rooted_stem(&species, model, u, world_matrix);
                        if let Some(grove) = self.native_terrain.as_mut().and_then(|t| t.grove()) {
                            grove.plant(object_id.0, species, stem);
                        }
                    }
                    continue;
                }

                let render_item_build_started = trace_costs.then(Instant::now);
                let debug_fallback = match render_model_load_result {
                    RenderModelLoadResult::Ready(w3d_model) => {
                        let render_item_count_before_model = self.render_items.len();
                        {
                            let view = draw_view.get_or_init(|| DrawView {
                                actor: presentation.as_deref().and_then(|frame| frame.objects.by_id(object_id)),
                                frame: presentation.as_deref(),
                                camera: camera_position,
                                delta_time,
                                shots: shots.get(&object_id).map_or(&[][..], Vec::as_slice),
                            });
                            let draw = UnitDraw {
                                unit: u, draw: draw_model, model: &w3d_model, world: world_matrix, instance,
                                ghost_scale: native_ghost_scales.map(|s| s.asset_scale),
                                visible: pass != ModelPass::FogMemory, tint: scene_light_tint, construction_front,
                                site, planned, framed, style: &style,
                            };
                            let pose = self.prepare_model_pose(
                                &draw, view, pending_client_drawable_restore,
                                &mut frame_binding_cache, &mut frame_topology_cache, trace_id,
                            );
                            if !self.submit_unit_model(
                                graphics_system, view, draw, pose, &mut frame_poses, &mut ghost_render_objects,
                                #[cfg(feature = "game_client")] &mut native_receiver,
                                #[cfg(feature = "game_client")] particle_draw_modules.iter().find(|row| row.module == draw_module_index),
                                #[cfg(feature = "game_client")] binding,
                            ) {
                                continue;
                            }
                        }

                        // Only actual source meshes and aggregates qualify, never debug cubes.
                        if self.render_items.len() > render_item_count_before_model {
                            #[cfg(feature = "game_client")]
                            self.mark_model_passes(
                                render_item_count_before_model, draw_module_index, mirror_only,
                            );
                            trace!(
                                "Object {} will render with FOW alpha={}, explored={}",
                                object_id, fow_visibility.visibility_alpha, fow_visibility.is_explored
                            );
                            if let Some(start) = render_item_build_started { render_item_build_elapsed += start.elapsed(); }
                            continue; // Skip the fallback path
                        }

                        if w3d_model.meshes.is_empty() {
                            self.debug_last_zero_mesh_models += 1;
                            counts.model_missing += 1;
                            self.sample_missing_model(template_name, model_name, "[zero-mesh Ready]");
                        }
                        // A ready model can also fail to produce a usable pose.
                        true
                    }
                    RenderModelLoadResult::SkippedByBudget => {
                        self.debug_last_model_budget_skips += 1;
                        self.sample_missing_model(template_name, model_name, "[budget]");
                        counts.model_missing += 1;
                        false
                    }
                    RenderModelLoadResult::Deferred => {
                        // AssetManager is not initialized. Leave the key retryable next frame.
                        counts.model_missing += 1;
                        false
                    }
                    RenderModelLoadResult::Failed => {
                        if u.conditions.enhanced_models && pass == ModelPass::Main
                            && real_w3d_name_resolved(model_name)
                            && !model_name.eq_ignore_ascii_case("none")
                        {
                            missing_unit_art = Some(world_position);
                        }
                        if self.debug_last_missing_model_samples.len() < 16 {
                            // Empty names have already been rejected before model resolution.
                            self.debug_last_missing_model_samples.push(format!(
                                "{template_name}:{model_name} explicit_model={model_name}"
                            ));
                        }
                        counts.model_missing += 1;
                        true
                    }
                };
                if debug_fallback && pass != ModelPass::FogMemory
                    && Self::missing_model_debug_cubes_enabled()
                    && !real_w3d_name_resolved(model_name)
                    && let Some(fallback) = graphics_system.get_model_or_fallback("__fallback_cube__")
                    && let Some(mesh) = fallback.meshes.first()
                {
                    let mut item = RenderItem::new(
                        object_id,
                        "__fallback_cube__".to_string(),
                        0,
                        world_position,
                        world_matrix,
                        &mesh.material,
                        RenderPass::ForwardOpaque,
                    );
                    item.distance = world_position.distance(camera_position);
                    style.apply(&mut item, u, style.death_tint, construction_front);
                    apply_unit_opacity(&mut item, u);
                    item.sea_mirror_only = mirror_only;
                    self.render_items.push(item);
                }
                if let Some(start) = render_item_build_started { render_item_build_elapsed += start.elapsed(); }
            }
            // A failed accessory must never put a marker over a healthy model.
            if self.render_items.len() == site_from && let Some(at) = missing_unit_art {
                self.mark_missing_unit(graphics_system, u, at, camera_position, fow_visibility);
            }
            if let Some(candidate) = drawn_scene_candidate(
                &self.render_items[site_from..],
                &self.presentation_direct_shroud_states,
                self.presentation_direct_shroud_host_epoch,
                object_id,
                u.drawable_shroud,
            ) {
                let key = (
                    candidate.host_epoch,
                    candidate.object_id.0,
                    candidate.drawable_id,
                    candidate.binding_generation,
                );
                if direct_scene_candidate_bindings.insert(key) {
                    direct_scene_candidates.push(candidate);
                }
            }
            // Called off, its walls come down again although it is gone.
            if site.is_some_and(|s| s.0 == Stage::Building) { self.sites.keep(object_id, &self.render_items[site_from..]); }
            if chart_only
                || native_ghost_scales.is_some()
                    && matches!(
                        u.drawable_shroud.raw_status,
                        crate::presentation_frame::PresentationObjectShroudStatus::Clear
                            | crate::presentation_frame::PresentationObjectShroudStatus::PartialClear
                    )
            {
                if let Some(identity) = u.draw_playback_identity.clone() {
                    // Missing/unsupported selected modules cannot leave the
                    // prior successful model cached under this actor identity.
                    if ghost_render_objects.len() != expected_ghost_models {
                        ghost_render_objects.clear();
                    }
                    self.committed_host_ghost_draws.push(
                        crate::game_logic::game_logic::world_objects::fog_ghosts::CommittedHostGhostDraw {
                            identity,
                            generation: self.frame_number,
                            render_objects: ghost_render_objects,
                        },
                    );
                }
            }
        }
        #[cfg(feature = "game_client")]
        if let Some(dead) = taking { self.take_remains(dead, &unit_inputs); }
        #[cfg(feature = "game_client")]
        self.sinking_hulls.finish_draw(self.native_terrain.as_mut());

        self.collect_sites(presentation.as_deref(), &frustum_planes, camera_position, bypass_fow);
        self.collect_ruins(graphics_system, presentation.as_deref(), &unit_inputs, &frustum_planes, camera_position, bypass_fow,
            #[cfg(feature = "game_client")]
            crate::presentation_frame::relief_grounding::drawn_relief(
                self.native_terrain.as_ref().is_some(),
                native_receiver.as_deref().and_then(|receiver| receiver.ground_conditions()),
            ),
        );
        self.unit_preparation.recycle(unit_inputs);
        if presentation_unit_pass {
            self.collect_standalone_projectiles(
                graphics_system,
                draw_index.projectiles,
                loading,
                &mut counts,
            );
        }

        self.record_collection_counts(
            counts, collect_started, object_ids_elapsed, render_model_load_elapsed, render_item_build_elapsed,
        );
        self.frame_poses = frame_poses;
        self.interpolation_apply(0);

        Ok(volume_shadow_casters)
    }

    /// Update the model's fog memory before admitting its meshes. A hidden
    /// actor may advance playback but cannot submit gameplay geometry.
    fn submit_unit_model(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        view: &DrawView<'_>,
        draw: UnitDraw<'_>,
        pose: PreparedModelPose,
        frame_poses: &mut installed_draw_pose::FramePoses,
        ghost_render_objects: &mut Vec<generals_sim::w3d_ghost::RenderObjectState>,
        #[cfg(feature = "game_client")] native_receiver: &mut Option<&mut dyn NativeFrameRenderReceiver>,
        #[cfg(feature = "game_client")] particles: Option<&PendingParticleModule<'_>>,
        #[cfg(feature = "game_client")] binding: Option<game_client::core::PresentationDirectDrawableBindingKey>,
    ) -> bool {
        let DrawView { actor: animation_object, frame: presentation, camera: camera_position, delta_time, shots: visual_plans } = *view;
        let UnitDraw {
            unit: u, draw: draw_model, model: w3d_model, world: world_matrix, instance,
            ghost_scale, visible: in_frustum, tint: scene_light_tint, construction_front,
            site, planned, framed, style,
        } = draw;
        let PreparedModelPose {
            animation_binding, anim_frame, weapon_controls, authored_subobject_visibility,
        } = pose;
        let object_id = u.id;
        let template_name = u.template_name.as_str();
        let draw_module_index = draw_model.module_index;
        let authored_primary_turret = &draw_model.primary_turret;
        let model_name = draw_model.model_key.as_str();
        let world_position = world_matrix.w_axis.truncate();
        let distance_to_camera = world_position.distance(camera_position);
        #[cfg(feature = "game_client")]
        let specialized_draw = u.specialized_draw.as_deref();
        let mesh_pose_at = |frame, admitted| {
            w3d_model.draw_mesh_pose(
                animation_binding.as_ref(),
                frame,
                authored_primary_turret,
                (u.turret_angle_deg, u.turret_pitch_deg),
                (u.alt_turret_angle_deg, u.alt_turret_pitch_deg),
                &weapon_controls,
                admitted,
            )
        };
        let pre_cull_frame = anim_frame;
        let pre_cull_mesh_pose = mesh_pose_at(pre_cull_frame, None);
        // Fog memory captures the pre-cull pose, including hidden children.
        let color = super::super::native_ghost_color(u.team_color);
        if let (Some(color), Some(scale)) = (color, ghost_scale) {
            // Geometry already owns its asset scale. Never invert a zero scale.
            let mut parent =
                u.world_matrix_without_geometry_scale_and_instance(instance);
            parent.w_axis = world_matrix.w_axis;
            let parent = gameplay_to_render_transform(parent);
            if let Some(render_object) = w3d_model
                .capture_native_ghost_with_mesh_pose(
                    parent,
                    scale,
                    color,
                    animation_binding.is_some(),
                    &pre_cull_mesh_pose,
                    &weapon_controls,
                    &authored_subobject_visibility,
                    u.conditions.world_is_night,
                )
            {
                ghost_render_objects.push(render_object);
            }
        }

        if !in_frustum {
            return false;
        }

        // Freeze the admitted hierarchy once before sampling meshes and attachments.
        let visual_state_key = (NativeDrawOwnerId::Actor(object_id.0), draw_module_index);
        let visual_state = self
            .native_draw_world
            .drawable_visual_states
            .get_mut(&visual_state_key)
            .expect("Draw installed its exact owner");
        let anim_frame = match visual_state
            .admit_parent_with_samples(self.animation_sync_ms, Some(frame_poses))
        {
            Ok(frame) => frame,
            Err(error) => {
                warn!(
                    "Invalid owned RenderObj hierarchy for object {} Draw {}: {:?}",
                    object_id, draw_module_index, error
                );
                return false;
            }
        };

        #[cfg(feature = "game_client")]
        if let Some(pending) = particles
            && let Some(receiver) = native_receiver.as_deref_mut()
        {
            pending.install(
                visual_state, self.animation_sync_ms, receiver, binding,
                u.mesh_scale, world_matrix, object_id,
            );
        }

        // HLodClass samples attachment poses after turret and recoil controls.
        let aggregate_poses = w3d_model
            .aggregate_attachment_poses_for_primary_turret_and_weapon_controls(
                animation_binding.as_ref(),
                anim_frame,
                authored_primary_turret,
                u.turret_angle_deg,
                u.turret_pitch_deg,
                (u.alt_turret_angle_deg, u.alt_turret_pitch_deg),
                &weapon_controls,
            );

        // The admitted pose belongs to this Draw, after the
        // client clock advanced. Fog used the earlier frame.
        let admitted = visual_state.admitted_mesh_transforms();
        let admitted_mesh_pose = (admitted.is_some()
            || anim_frame.to_bits() != pre_cull_frame.to_bits())
            .then(|| mesh_pose_at(anim_frame, admitted));
        let mesh_pose =
            admitted_mesh_pose.as_ref().unwrap_or(&pre_cull_mesh_pose);

        let use_field_replacements = self
            .forward_pass
            .field_models
            .use_replacements(u.conditions.enhanced_models);
        let first_part = self.render_items.len();
        let mut chassis = None;
        let outfit = use_field_replacements
            .then(|| w3d_model.meshes.iter().find_map(|mesh| self.forward_pass.field_models.outfit(mesh)))
            .flatten();
        let mut dressed = false;
        let rocket = use_field_replacements
            .then(|| crate::game_logic::rocket::Rocket::of(template_name)).flatten();
        for (mesh_idx, mesh) in w3d_model.meshes.iter().enumerate() {
            // One body per man. Retail flashes and props
            // hang on bones that this body does not have.
            if outfit.is_some() && (dressed || !super::super::soldier::kit::is_body(mesh)) {
                continue;
            }
            let Some(mesh_local_transform) = visible_mesh_transform(
                w3d_model, mesh_idx, mesh_pose, u.conditions.world_is_night, &weapon_controls,
                &authored_subobject_visibility, template_name, model_name,
                &mut self.debug_warned_bad_mesh_transforms,
            ) else { continue };

            let material = unit_mesh_material(
                &mesh.material, template_name, model_name, object_id,
                self.forward_pass.application_assets.as_deref(),
                &mut self.template_fallback_texture_cache,
                &mut self.missing_ini_objects,
            );
            let mut render_item = RenderItem::new(
                object_id,
                model_name.to_string(),
                mesh_idx,
                world_position,
                world_matrix,
                &material,
                Self::render_pass_for_material(&material),
            );
            let is_tire = wheel_motion::tire(&mesh.name);
            let mut local = mesh_local_transform;
            if is_tire
                && !crate::assets::W3DModel::mesh_declares_skin(mesh)
                && let Some(bounds) = &mesh.source_object_bounds
                && let Some((fitted, radius, half_width)) = wheel_motion::fit(local, bounds.min, bounds.max)
            {
                let rig = chassis.get_or_insert_with(|| {
                    let mut rear = local.w_axis.x;
                    let mut front = rear;
                    for (index, part) in w3d_model.meshes.iter().enumerate() {
                        if wheel_motion::tire(&part.name)
                            && let Some((pose, true)) = mesh_pose(index)
                        {
                            rear = rear.min(pose.w_axis.x);
                            front = front.max(pose.w_axis.x);
                        }
                    }
                    wheel_motion::Chassis {
                        root: self.interpolation.projected_shadow_world(object_id, world_matrix),
                        generation: u.draw_playback_identity.as_ref().map_or(0, |id| id.object_generation()),
                        rear, front, dt: delta_time,
                    }
                });
                local = self.wheels.articulate(
                    (object_id, draw_module_index, mesh_idx), rig, fitted,
                    radius, presentation.map(|frame| wheel_motion::Contact {
                        frame, half_width, item: self.render_items.len(),
                        #[cfg(feature = "game_client")]
                        terrain: self.native_terrain.as_ref(),
                        grounded: u.rests_on_ground,
                        #[cfg(feature = "game_client")]
                        relief: crate::presentation_frame::relief_grounding::drawn_relief(
                            self.native_terrain.as_ref().is_some(),
                            native_receiver.as_deref().and_then(|receiver| receiver.ground_conditions()),
                        ),
                        #[cfg(not(feature = "game_client"))]
                        relief: None,
                    }),
                );
            }
            render_item.set_mesh_local_transform(local);
            stamp_skinned_hierarchy_bind_pose(&mut render_item, mesh);
            render_item.field_skin = use_field_replacements
                && (super::super::soldier::kit::is_body(mesh)
                    || is_tire
                    || field_model::missile::supported(mesh)
                    || field_model::cargo::supported(mesh));
            render_item.distance = distance_to_camera;
            style.apply(&mut render_item, u, style.death_tint, construction_front);
            if (framed || planned) && self.sites.wants(object_id) {
                self.sites.trace(object_id, &render_item, |plot| field_model::worksite::trace(plot, w3d_model.meshes.iter().enumerate()
                    .filter(|(_, m)| !m.material.alpha_test_enabled && matches!(m.material.blend_mode, crate::assets::models::BlendMode::Opaque))
                    .filter_map(|(i, m)| {
                        let (pose, true) = mesh_pose(i)? else { return None };
                        let axis = if m.vertices_in_render_space { Mat4::IDENTITY } else { crate::graphics::render_pipeline::gameplay_to_render_axis_matrix() };
                        Some((m, world_matrix * pose * axis))
                    })));
            }
            render_item.scene_light_tint = scene_light_tint;
            apply_unit_opacity(&mut render_item, u);
            render_item.apply_house_color_livery(&mesh.name);
            render_item.animation_frame = anim_frame;
            render_item.animation_binding = animation_binding.clone();
            if let Some(outfit) = &outfit {
                let Some((palette, source)) = self.soldiers.follow(
                    (object_id, draw_module_index), outfit, u, animation_object,
                    presentation, visual_plans,
                    self.interpolation.shown_tick(u.conditions.logic_frame), self.interpolation.projected_shadow_world(object_id, world_matrix),
                    &|x, z| self.ruins.thick(x, z),
                    #[cfg(feature = "game_client")]
                    self.native_terrain.as_ref(),
                    #[cfg(feature = "game_client")]
                    crate::presentation_frame::relief_grounding::drawn_relief(
                        self.native_terrain.as_ref().is_some(),
                        native_receiver.as_deref().and_then(|receiver| receiver.ground_conditions()),
                    ),
                ) else { continue };
                render_item.pose_source = crate::graphics::render_item::PoseSource::Soldier(source);
                render_item.admitted_skin = Some(crate::graphics::render_item::AdmittedSkin::Pose(palette));
                // The pose already says where every joint is.
                render_item.set_mesh_local_transform(Mat4::IDENTITY);
                dressed = true;
            } else if matches!(render_item.bone_palette_source,
                crate::graphics::render_item::RenderItemBonePaletteSource::HierarchyBindPose)
                && render_item.capture_bone_controls.is_empty()
            {
                render_item.admitted_skin = frame_poses.skin(
                    w3d_model, animation_binding.as_ref(), anim_frame,
                );
            }
            #[cfg(feature = "game_client")]
            if let Some(uv) = specialized_draw.and_then(|spec| spec.tread_uv_for_mesh(&mesh.name)) {
                render_item.uv_offset_override = Some(glam::Vec2::new(uv[0], uv[1]));
            }

            if let Some(kind) = rocket {
                field_model::missile::fly(&mut render_item, kind);
                self.render_items.push(render_item);
                break;
            }
            if framed && let Some((_, look)) = site {
                if look.plan > 0.01 {
                    // The plan fades while the frame takes its place.
                    let mut plan = render_item.clone();
                    plan.construction_front = Some((0., 4));
                    plan.set_presentation_opacity(u.presentation_opacity * PLAN_OPACITY * look.plan);
                    self.render_items.push(plan);
                }
                // Its own yard fences and gratings are fitted last.
                if mesh.material.alpha_test_enabled || matches!(mesh.material.blend_mode, crate::assets::models::BlendMode::Alpha) {
                    if look.trim < 0.01 { continue; }
                    render_item.construction_front = None;
                    render_item.set_presentation_opacity(u.presentation_opacity * look.trim);
                }
            }
            self.render_items.push(render_item);
        }

        let mut world_matrix = world_matrix;
        if chassis.is_some() {
            world_matrix.w_axis.y +=
                self.wheels.settle(&mut self.render_items, first_part);
        }
        // Additional models inherit the selected LOD's material and world transform.
        if let Some(aggregate_poses) = aggregate_poses {
            let fallback = W3DMaterial::default();
            let (parent_material, parent_name) = w3d_model.meshes.first()
                .map_or((&fallback, ""), |mesh| (&mesh.material, mesh.name.as_str()));
            let mut aggregate_parent_item = RenderItem::new(
                object_id,
                model_name.to_string(),
                0,
                world_position,
                world_matrix,
                parent_material,
                Self::render_pass_for_material(parent_material),
            );
            aggregate_parent_item.field_skin = use_field_replacements;
            style.apply(&mut aggregate_parent_item, u, u.status_tint, construction_front);
            aggregate_parent_item.scene_light_tint = scene_light_tint;
            aggregate_parent_item.apply_house_color_livery(parent_name);
            apply_unit_opacity(&mut aggregate_parent_item, u);
            self.render_items.extend(
                super::super::hlod_aggregate_render::collect_cached_hlod_aggregate_render_items(
                    self.forward_pass.application_assets.as_deref(),
                    graphics_system,
                    &aggregate_parent_item,
                    &aggregate_poses,
                    camera_position,
                ),
            );
        }
        true
    }

    fn mark_missing_unit(
        &mut self,
        graphics: &GraphicsSystem,
        unit: &crate::presentation_frame::UnitRenderInput,
        at: Vec3,
        camera: Vec3,
        visibility: ObjectVisibility,
    ) {
        use crate::graphics::graphics_system::UNIT_BEACON;
        use crate::presentation_frame::PresentationObjectShroudStatus;
        let visible = visibility.visibility_alpha >= 1.
            && unit.drawable_shroud.raw_status == PresentationObjectShroudStatus::Clear
            && unit.presentation_opacity > 0.;
        let Some(radius) = beacon_radius(unit.conditions.object_type, unit.selection_radius, visible, unit.conditions.destroyed)
            else { return };
        let Some(mesh) = graphics.get_model(UNIT_BEACON).and_then(|model| model.meshes.first())
            else { return };
        let center = at + Vec3::Y * (radius + 0.5);
        let mut item = RenderItem::new(
            unit.id, UNIT_BEACON.into(), 0, center,
            Mat4::from_translation(center) * Mat4::from_scale(Vec3::splat(radius)),
            &mesh.material, RenderPass::ForwardOpaque,
        );
        item.distance = center.distance(camera);
        item.apply_frozen_presentation_visuals(
            visibility, unit.selection_flash_intensity(), unit.team_color,
            unit.poison_tinted, unit.selection_flash_color_rgba(),
        );
        item.apply_house_color_livery(&mesh.name);
        item.set_presentation_opacity(unit.presentation_opacity);
        self.render_items.push(item);
    }

    fn prepare_collection_inputs(
        &mut self,
        presentation: Option<&Arc<crate::presentation_frame::PresentationFrame>>,
    ) -> (
        Vec<crate::presentation_frame::UnitRenderInput>,
        crate::presentation_frame::render_worker::DrawIndex,
    ) {
        // Snapshot-owned unit inputs for the main mesh pass (empty when no frame).
        let mut unit_inputs = presentation
            .map(|frame| frame.take_unit_render_inputs())
            .unwrap_or_default();
        // Shadow admission uses the same canonical inputs as the early reads,
        // before specialized meshes and materials modify the collector's rows.
        let draw_index = presentation
            .map(|frame| frame.take_draw_index(&unit_inputs))
            .unwrap_or_default();

        self.native_draw_world
            .live_draw_playback
            .retain(|key, _| key.is_alive());

        #[cfg(feature = "game_client")]
        if let (Some(bundle), Some(frame)) = (self.frozen_specialized_draw.as_ref(), presentation) {
            bundle.apply_to_inputs(frame, &mut unit_inputs);
        }

        #[cfg(feature = "game_client")]
        if let (Some(bundle), Some(frame)) = (self.frozen_material_draw.as_ref(), presentation) {
            bundle.apply_to_inputs(
                frame,
                &self.presentation_direct_shroud_states,
                &mut unit_inputs,
            );
        }

        (unit_inputs, draw_index)
    }

    fn record_collection_counts(
        &mut self,
        counts: CollectionCounts,
        collect_started: Option<Instant>,
        object_ids_elapsed: Duration,
        render_model_load_elapsed: Duration,
        render_item_build_elapsed: Duration,
    ) {
        self.debug_last_alive_objects = counts.alive_objects;
        self.debug_last_fow_filtered = counts.fow_filtered;
        self.debug_last_frustum_culled = counts.frustum_culled;
        self.debug_last_model_missing = counts.model_missing;
        if self.frame_number <= 30 || self.frame_number.is_multiple_of(300) {
            info!(
                "Collected {} render items (alive={} fow_skip={} frustum_skip={} model_missing={}) player={}",
                self.render_items.len(),
                self.debug_last_alive_objects,
                self.debug_last_fow_filtered,
                self.debug_last_frustum_culled,
                self.debug_last_model_missing,
                self.current_player_id
            );
        }
        if let Some(collect_elapsed) = collect_started.map(|start| start.elapsed())
            && collect_elapsed >= PROFILE_STEP_LOG_THRESHOLD
        {
            debug!(
                "Render collection breakdown: total={:?} ids={:?} model_load={:?} item_build={:?} alive={} filtered={} missing={} items={}",
                collect_elapsed,
                object_ids_elapsed,
                render_model_load_elapsed,
                render_item_build_elapsed,
                self.debug_last_alive_objects,
                self.debug_last_fow_filtered,
                self.debug_last_model_missing,
                self.render_items.len()
            );
        }
    }

    /// Advance and install the authored pose once, before either fog capture or
    /// parent visibility admission. Both observations use the same child state.
    fn prepare_model_pose(
        &mut self,
        draw: &UnitDraw<'_>,
        view: &DrawView<'_>,
        pending_client_drawable_restore: Option<
            crate::save_load::snapshot::ClientDrawableStateSnapshot,
        >,
        frame_binding_cache: &mut pipeline_drawable_state::FrameAnimationBindingCache,
        frame_topology_cache: &mut pipeline_drawable_state::FrameWeaponTopologyCache,
        trace_id: Option<u32>,
    ) -> PreparedModelPose {
        let UnitDraw { unit: u, draw: draw_model, model: w3d_model, world: world_matrix, .. } = *draw;
        let object_id = u.id;
        let draw_module_index = draw_model.module_index;
        let authored_primary_turret = &draw_model.primary_turret;
        let template_name = u.template_name.as_str();
        let (animation_binding, anim_frame, weapon_controls) = self.advance_authored_draw_animation(
            object_id,
            view.actor,
            draw_module_index,
            w3d_model,
            template_name,
            draw_model,
            u.draw_animation_completion_target(draw_module_index),
            pending_client_drawable_restore,
            view.shots,
            frame_binding_cache,
            frame_topology_cache,
        );
        if trace_id.is_some_and(|id| id == 0 || id == object_id.0)
            && matches!(
                u.conditions.object_type,
                crate::presentation_frame::PresentationObjectType::Infantry
            )
            && let Some(obj) = view.actor
        {
            let animation_name = animation_binding
                .as_ref()
                .and_then(|binding| match binding {
                    crate::assets::W3dAnimationBinding::Local { index } => w3d_model
                        .animations
                        .get(*index)
                        .map(|animation| animation.name.as_str()),
                    crate::assets::W3dAnimationBinding::Companion { animation, .. } => {
                        Some(animation.name.as_str())
                    }
                });
            eprintln!(
                "[infantry] frame={} id={} module={} pos={:?} vel={:?} yaw={} target={:?} clip={:?} sample={} flags={:032x} moving={} attacking={} anim={:?}",
                u.conditions.logic_frame,
                object_id.0,
                draw_module_index,
                u.position,
                u.velocity,
                u.orientation,
                obj.orders.attack_target,
                animation_binding
                    .as_ref()
                    .map(|binding| binding.state_key()),
                anim_frame,
                u.model_condition_bits_with_combat_flags(),
                u.conditions.moving,
                u.conditions.attacking,
                animation_name,
            );
        }

        let installed_controls = w3d_model.native_draw_capture_controls(
            authored_primary_turret,
            u.turret_angle_deg,
            u.turret_pitch_deg,
            (u.alt_turret_angle_deg, u.alt_turret_pitch_deg),
            &weapon_controls,
        );
        self.install_native_draw_pose(
            object_id,
            draw_module_index,
            Arc::clone(w3d_model),
            draw_model,
            world_matrix,
            animation_binding.clone(),
            installed_controls,
            authored_primary_turret.has_any_turret_bone()
                || weapon_controls
                    .iter()
                    .any(|control| control.recoil_pivot_index.is_some()),
        );

        // Native W3DSupplyDraw carries the retained object's
        // child state across rows. Direct meshes and the fog
        // copy use the same child writes and final upgrades.
        #[cfg(feature = "game_client")]
        let installed_children = self
            .native_draw_world
            .drawable_visual_states
            .get(&(NativeDrawOwnerId::Actor(object_id.0), draw_module_index))
            .filter(|state| state.native_supply_draw)
            .filter(|state| {
                state
                    .native_host_identity
                    .as_ref()
                    .is_some_and(|identity| Some(identity) == u.draw_playback_identity.as_ref())
            })
            .filter(|state| {
                state
                    .native_selected_condition
                    .as_ref()
                    .is_some_and(|selected| {
                        selected
                            .model_key
                            .eq_ignore_ascii_case(&draw_model.model_key)
                    })
            })
            .and_then(|state| match &state.installed_draw_pose {
                installed_draw_pose::InstalledDrawObject::Ready(pose)
                    if Arc::ptr_eq(&pose.model, w3d_model)
                        && pose.turret_names.matches(&draw_model.primary_turret) =>
                {
                    Some(pose.supply_child_visibility.as_slice())
                }
                _ => None,
            });
        #[cfg(feature = "game_client")]
        let authored_subobject_visibility =
            u.authored_subobject_visibility_with_installed_children(draw_model, installed_children);
        #[cfg(not(feature = "game_client"))]
        let authored_subobject_visibility = u.authored_subobject_visibility_for_draw_model(draw_model);

        PreparedModelPose {
            animation_binding,
            anim_frame,
            weapon_controls,
            authored_subobject_visibility,
        }
    }

    #[cfg(feature = "game_client")]
    fn pending_particle_modules<'a>(
        &self,
        source: &'a crate::game_logic::thing::ReceivingDrawModels,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        object_id: ObjectID,
        receiver: &mut dyn NativeFrameRenderReceiver,
        key: game_client::core::PresentationDirectDrawableBindingKey,
    ) -> Vec<PendingParticleModule<'a>> {
        let mut pending = Vec::new();
        for (module, module_tag) in source.transition_particle_modules() {
            let Some(phase) = self
                .native_draw_world
                .live_draw_playback
                .get(&identity.playback_key(*module))
            else {
                continue;
            };
            let Some(rows) = source.state_particle_rows(*module, phase.current_index) else {
                continue;
            };
            // This stage also retires previous particles from a
            // Model=None or transition row that submits no mesh.
            match receiver.receive_installed_state_particles(
                key,
                module_tag,
                phase.current_index,
                rows.is_empty().then_some(&[]),
            ) {
                Ok(true) => pending.push(PendingParticleModule {
                    module: *module,
                    tag: module_tag,
                    state_index: phase.current_index,
                    rows,
                }),
                Ok(false) => {}
                Err(error) => {
                    warn!("Receiving Draw state particles for {object_id:?} module {module}: {error}")
                }
            }
        }
        pending
    }

    /// Only authored geometry contributes to mirrors and projected shadows.
    #[cfg(feature = "game_client")]
    fn mark_model_passes(&mut self, from: usize, module: u32, mirror_only: bool) {
        if mirror_only {
            for item in &mut self.render_items[from..] {
                item.sea_mirror_only = true;
            }
        } else {
            self.render_items[from].native_projected_shadow_module_index = Some(module);
        }
    }

    fn unit_construction_front(
        &self,
        u: &crate::presentation_frame::UnitRenderInput,
        site: Option<(Stage, crate::presentation_frame::building_life::Look)>,
        framed: bool,
        planned: bool,
        drawable_world_matrix: Mat4,
    ) -> Option<(f32, u32)> {
        let object_id = u.id;
        // Follow the existing synchronized construction fraction, even
        // while the model itself rises out of the ground.
        site.filter(|_| framed)
            .map(|s| {
                super::super::building_sites::front(
                    u.position.y,
                    u.max_height_above_position,
                    &s.1,
                    object_id,
                )
            })
            .or_else(|| {
                (u.conditions.under_construction
                    && !planned
                    && (0.0..1.0).contains(&u.conditions.construction_percent)
                    && u.max_height_above_position > 0.0)
                    .then(|| {
                        (
                            gameplay_to_render_transform(drawable_world_matrix).w_axis.y
                                + u.conditions.construction_percent * u.max_height_above_position,
                            0,
                        )
                    })
            })
            .or_else(|| {
                site.and_then(|s| s.1.gleam).map(|share| {
                    super::super::building_sites::gleam(
                        u.position.y,
                        u.max_height_above_position,
                        share,
                    )
                })
            })
            .or_else(|| {
                (u.ash > 0.
                    && u.conditions.object_type == crate::presentation_frame::PresentationObjectType::Infantry)
                    .then_some((u.ash, 3))
            })
            .or(planned.then_some((0., 4)))
            .or_else(|| u.conditions.is_structure.then(|| self.ruins.marked(u.id)).flatten())
    }

    fn load_draw_model(
        &mut self,
        graphics: &mut GraphicsSystem,
        template: &str,
        model: &str,
        loading: &mut ModelLoading,
    ) -> RenderModelLoadResult {
        Self::ensure_render_model_loaded(
            self.forward_pass.application_assets.as_deref(),
            &mut self.failed_model_resolutions,
            graphics,
            template,
            model,
            loading,
        )
    }

    fn sample_missing_model(&mut self, template_name: &str, model_name: &str, reason: &str) {
        if self.debug_last_missing_model_samples.len() < 16 {
            self.debug_last_missing_model_samples
                .push(format!("{template_name}:{model_name} {reason}"));
        }
    }

    /// Flight interpolation includes all projectiles. Only those without
    /// a Drawable owner need a standalone mesh.
    fn collect_standalone_projectiles(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        projectiles: Vec<crate::presentation_frame::ProjectileRenderInput>,
        loading: &mut ModelLoading,
        counts: &mut CollectionCounts,
    ) {
        #[cfg(feature = "game_client")]
        let enhanced_projectile_models = self.forward_pass.field_models.use_replacements(
            self.presentation_frame
                .as_ref()
                .is_some_and(|frame| frame.poses.host_physics_visuals.enhanced),
        );
        for p in projectiles {
            let model_name = p.model_key.as_str();
            if model_name.is_empty() {
                continue;
            }
            let world_matrix = gameplay_to_render_transform(p.world_matrix());
            let world_position = world_matrix.w_axis.truncate();
            let template_name = if p.projectile_object_name.is_empty() {
                model_name
            } else {
                p.projectile_object_name.as_str()
            };
            let render_model_load_result = self.load_draw_model(
                graphics_system, template_name, model_name, loading,
            );
            match render_model_load_result {
                RenderModelLoadResult::Ready(w3d_model) => {
                    if w3d_model.meshes.is_empty() {
                        counts.model_missing += 1;
                        continue;
                    }
                    for (mesh_idx, mesh) in w3d_model.meshes.iter().enumerate() {
                        let Some(mesh_local_transform) = w3d_model
                            .mesh_local_transform_for_animation(mesh_idx, 0, 0.0)
                            .filter(|transform| transform_is_reasonable_for_mesh(*transform))
                        else {
                            continue;
                        };
                        let mut render_item = RenderItem::new_presentation_projectile(
                            p.id,
                            model_name.to_string(),
                            mesh_idx,
                            world_position,
                            world_matrix,
                            &mesh.material,
                            Self::render_pass_for_material(&mesh.material),
                        );
                        #[cfg(feature = "game_client")]
                        {
                            render_item.field_skin = enhanced_projectile_models
                                && field_model::missile::supported(mesh);
                        }
                        render_item.set_mesh_local_transform(mesh_local_transform);
                        #[cfg(feature = "game_client")]
                        if enhanced_projectile_models
                            && let Some(kind) = crate::game_logic::rocket::Rocket::of(template_name)
                        {
                            field_model::missile::fly(&mut render_item, kind);
                            self.render_items.push(render_item);
                            break;
                        }
                        stamp_skinned_hierarchy_bind_pose(&mut render_item, mesh);
                        self.render_items.push(render_item);
                    }
                    counts.alive_objects += 1;
                }
                _ => {
                    counts.model_missing += 1;
                }
            }
        }
    }
}

#[test]
fn presentation_regression_preview_orders_budgeted_loads_by_proximity_then_id() {
    use crate::game_logic::ObjectId;
    let rows = [
        (ObjectId(1), Vec3::X * 10.),
        (ObjectId(3), Vec3::X * 6.),
        (ObjectId(2), Vec3::X * 4.),
        (ObjectId(2), Vec3::X * 6.),
    ];
    let order = |loading| preview_indices(rows.into_iter(), Vec3::X * 5., loading).collect::<Vec<_>>();
    assert_eq!(order(ModelLoading::Deferred(1)), [2, 3, 1, 0]);
    assert_eq!(order(ModelLoading::Deferred(0)), [2, 3, 1, 0]);
    assert_eq!(order(ModelLoading::Synchronous), [0, 2, 3, 1]);
}

#[test]
fn presentation_regression_mesh_material_only_replaces_missing_textures() {
    use std::borrow::Cow;
    let mut cache = HashMap::from([("Tank".to_owned(), Some("fallback.dds".to_owned()))]);
    let mut missing = HashSet::new();
    let mut material = W3DMaterial::default();
    let resolved = unit_mesh_material(
        &material,
        "Tank",
        "Body",
        ObjectID(5),
        None,
        &mut cache,
        &mut missing,
    );
    assert_eq!(resolved.texture_name.as_deref(), Some("fallback.dds"));
    assert!(material.texture_name.is_none());
    material.texture_name = Some("authored.dds".to_owned());
    let resolved = unit_mesh_material(
        &material,
        "Tank",
        "Body",
        ObjectID(5),
        None,
        &mut cache,
        &mut missing,
    );
    assert!(matches!(resolved, Cow::Borrowed(_)));
    assert_eq!(resolved.texture_name.as_deref(), Some("authored.dds"));
    assert!(missing.is_empty());
}

#[test]
fn presentation_regression_visibility_separates_fog_memory_from_visible_meshes() {
    use SceneVisibility::{Culled, Main, MirrorOnly};

    let mut counts = CollectionCounts::default();
    let living = ActorVisibility {
        hidden: false,
        remembers_ghost: false,
        draw_offscreen: false,
    };
    assert_eq!(living.admit(Main, &mut counts), Some(ModelPass::Main));
    assert_eq!(
        living.admit(MirrorOnly, &mut counts),
        Some(ModelPass::Mirror)
    );
    assert_eq!(living.admit(Culled, &mut counts), None);

    let ghost = ActorVisibility {
        remembers_ghost: true,
        ..living
    };
    assert_eq!(ghost.admit(Culled, &mut counts), Some(ModelPass::FogMemory));
    let hidden = ActorVisibility {
        hidden: true,
        ..ghost
    };
    for pass in [Main, MirrorOnly, Culled] {
        assert_eq!(hidden.admit(pass, &mut counts), Some(ModelPass::FogMemory));
    }
    let remains = ActorVisibility {
        draw_offscreen: true,
        ..living
    };
    assert_eq!(remains.admit(Culled, &mut counts), Some(ModelPass::Main));
    assert_eq!(counts.frustum_culled, 3);
    assert_eq!(counts.fow_filtered, 3);
}
