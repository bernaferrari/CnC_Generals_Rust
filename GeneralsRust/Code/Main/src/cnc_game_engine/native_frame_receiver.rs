//! One driving native render owner, reborrowed at the original phase boundaries.
use super::*;
use crate::graphics::render_pipeline::{
    FilterCameraMatrices, FrozenDirectDrawableSceneCandidate, FrozenDirectDrawableSceneDecision,
    NativeDrawableMeshObservation, NativeFrameRenderReceiver, native_pose_loan::NativeInstalledPoseLoan,
};
/// Ordered output of a draw. Only the host may feed it back to game logic.
#[derive(Default)]
pub(super) struct NativeFrameFeedback {
    cancel_look_at: bool,
    tree_fx: Vec<game_client::terrain::TreeFxEvent>,
}

type MapTerrain = std::sync::RwLock<gamelogic::terrain::TerrainLogic>;

/// Read both layers from one map revision. Neither camera completion nor
/// water track sampling takes a simulation lock during command encoding.
pub(super) struct DrawTerrain {
    height: generals_sim::terrain::TerrainHeightMap,
    water: generals_sim::terrain::WaterPolygons,
}

impl DrawTerrain {
    pub(super) fn capture(map: &MapTerrain) -> Self {
        let map = crate::read_or_recover(map);
        Self { height: map.height_map().clone(), water: map.regions().water_polygons() }
    }
}

/// Host view frozen when the simulation takes ownership of the scene.
#[derive(Debug, Clone)]
pub(in crate::cnc_game_engine) struct DrawViewSnapshot {
    pub camera: crate::presentation_frame::camera::SessionCamera,
    pub target: Vec3,
    pub impulse: Vec3,
    pub filter: game_client::display::view_filter::ViewFilterState,
    pub client_random: game_engine::common::random_value::RandomState,
}

impl DrawViewSnapshot {
    pub(in crate::cnc_game_engine) fn from_session_view(
        source: &crate::presentation_frame::SessionView,
    ) -> Self {
        Self {
            camera: source.camera.clone(),
            target: source.target,
            impulse: source.impulse.offset,
            filter: source.filter.clone(),
            client_random: source.client_random.clone(),
        }
    }
}

/// The renderer owns exactly the view registers it may advance. The
/// simulation retains audio, scripted motion and all event queues.
pub(super) struct DrawView {
    camera: crate::presentation_frame::camera::SessionCamera,
    target: Vec3,
    impulse: Vec3,
    filter: game_client::display::view_filter::ViewFilterState,
    client_random: game_engine::common::random_value::RandomState,
}

impl DrawView {
    pub(super) fn take(source: &mut crate::presentation_frame::SessionView) -> Self {
        Self {
            camera: std::mem::take(&mut source.camera),
            target: source.target,
            impulse: source.impulse.offset,
            filter: source.filter.clone(),
            client_random: source.client_random.clone(),
        }
    }

    pub(super) fn from_snapshot(snapshot: DrawViewSnapshot) -> Self {
        Self {
            camera: snapshot.camera,
            target: snapshot.target,
            impulse: snapshot.impulse,
            filter: snapshot.filter,
            client_random: snapshot.client_random,
        }
    }

    pub(super) fn finish(self, target: &mut crate::presentation_frame::SessionView) {
        target.camera = self.camera;
        target.target = self.target;
        target.filter = self.filter;
        target.client_random = self.client_random;
    }

    pub(super) fn into_snapshot(self) -> DrawViewSnapshot {
        DrawViewSnapshot {
            camera: self.camera,
            target: self.target,
            impulse: self.impulse,
            filter: self.filter,
            client_random: self.client_random,
        }
    }
}

pub(super) struct NativeFrameReceiver<'a> {
    pub ground: &'a generals_sim::environment::EnvironmentField,
    pub view: DrawView,
    pub terrain: DrawTerrain,
    pub shroud: Option<&'a crate::fow_rendering::PresentationFowGrid>,
    pub feedback: NativeFrameFeedback,
    pub drawables: Option<game_client::core::game_client::NativeDrawableOwner<'a>>,
    pub look_at_modes: &'a mut super::mouse::LookAtHostModes,
    pub world_bounds: (Vec3, Vec3),
    pub slave_source: Option<&'a crate::game_logic::NativeSlaveSource>,
    pub slave_binding_key: Option<game_client::core::PresentationDirectDrawableBindingKey>,
    pub host_epoch: u64,
    pub logic_frame: u32,
    pub use_shadow_decals: bool,
}
fn transfer_tree_center_refresh(
    camera: &mut crate::presentation_frame::camera::SessionCamera,
    terrain: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
) {
    if std::mem::take(&mut camera.terrain_center_refresh_pending) {
        terrain.tree_buffer_mut().do_full_update();
    }
}

impl NativeFrameRenderReceiver for NativeFrameReceiver<'_> {
    fn ground_conditions(&self) -> Option<&generals_sim::environment::EnvironmentField> {
        Some(self.ground)
    }

    fn native_draw_candidates(
        &mut self,
    ) -> std::result::Result<Vec<game_client::core::game_client::NativeDrawCandidate>, String> {
        self.drawables.as_mut().ok_or("retained frame cannot collect drawables")?
            .native_draw_candidates()
            .map_err(|error| error.to_string())
    }
    fn observe_auxiliary_drawable(
        &mut self,
        receipt: &game_client::core::game_client::NativeAuxiliaryReceipt,
    ) -> std::result::Result<
        Option<game_client::core::game_client::NativeAuxiliaryDrawObservation>,
        String,
    > {
        self.drawables.as_mut().ok_or("retained frame cannot collect auxiliaries")?
            .observe_auxiliary_drawable(receipt)
            .map_err(|error| error.to_string())
    }

    fn observe_drawable_mesh(
        &self,
        key: game_client::core::PresentationDirectDrawableBindingKey,
        input: &mut crate::presentation_frame::UnitRenderInput,
    ) -> std::result::Result<Option<NativeDrawableMeshObservation>, String> {
        let Some(drawables) = &self.drawables else { return Ok(None); };
        if key.host_epoch != self.host_epoch
            || key.object_id != input.id.0
            || drawables.binding_key(key.host_epoch, key.object_id) != Some(key)
        {
            return Ok(None);
        }
        if !input.drawable_shroud.lifetime.is_direct_host_object() {
            return Ok(Some(NativeDrawableMeshObservation::default()));
        }
        let (instance, physics) = drawables
            .native_draw_mesh_pose(key)
            .map_err(|error| error.to_string())?;
        input.physics_visual_local = physics;
        let scene_light_tint = if input.native_emp_update {
            let (scale, color) = drawables
                .observe_emp_visual(key)
                .map_err(|error| error.to_string())?;
            input.mesh_scale = scale;
            (color != [0.; 3]).then_some(crate::graphics::render_item::DrawableSceneLightTint(color))
        } else {
            None
        };
        Ok(Some(NativeDrawableMeshObservation {
            instance: Some(instance),
            scene_light_tint,
        }))
    }

    fn receive_installed_state_particles(
        &mut self,
        key: game_client::core::PresentationDirectDrawableBindingKey,
        module_tag: &str,
        state_index: u32,
        rows: Option<&[generals_presentation::draw::InstalledStateParticleRow]>,
    ) -> std::result::Result<bool, String> {
        // The actor observation above admits this birth for one uninterrupted
        // draw. The receiving particle owner rechecks the generation on write.
        self.drawables.as_mut().ok_or("retained frame cannot install particles")?.receive_installed_state_particle_rows(
            key, module_tag, state_index, rows, self.logic_frame,
        )
    }

    fn direct_scene_decisions(
        &mut self,
        candidates: &[FrozenDirectDrawableSceneCandidate],
    ) -> Vec<FrozenDirectDrawableSceneDecision> {
        let game_client_candidates = candidates.iter().copied().map(|candidate| {
            game_client::core::FrozenDirectSceneShroudCandidate {
                binding_key: game_client::core::PresentationDirectDrawableBindingKey {
                    host_epoch: candidate.host_epoch,
                    object_id: candidate.object_id.0,
                    drawable_id: game_client::core::DrawableId(candidate.drawable_id),
                    binding_generation: candidate.binding_generation,
                },
                raw_status: candidate.raw_status,
                effectively_dead: candidate.effectively_dead,
            }
        });
        // Preserve the exact scene-local outcome before WGPU. The
        // pipeline verifies the full key again, drops a hidden direct
        // Drawable before forward rendering, and retains Clear versus
        // PartialClear/Fogged pass eligibility for hq-1a1's projected
        // material route. No scalar FOW result is used here.
        let Some(drawables) = &mut self.drawables else { return Vec::new(); };
        drawables
                    .evaluate_frozen_direct_scene_shroud_candidates(
                        self.logic_frame,
                        game_client_candidates,
                    )
                    .into_iter()
                    .filter_map(|decision| {
                        let outcome = match decision.decision {
                            game_client::drawable::SceneShroudDecision::HiddenDirectDrawable => {
                                crate::graphics::render_pipeline::FrozenDirectDrawableSceneOutcome::HiddenDirectDrawable
                            }
                            game_client::drawable::SceneShroudDecision::RenderDrawable {
                                final_status,
                                pushes_projected_shroud_pass,
                            } => crate::graphics::render_pipeline::FrozenDirectDrawableSceneOutcome::RenderDrawable {
                                final_status,
                                pushes_projected_shroud_pass,
                            },
                            game_client::drawable::SceneShroudDecision::RenderGhostWithFogLight
                            | game_client::drawable::SceneShroudDecision::RenderWithoutDrawable => {
                                return None;
                            }
                        };
                        Some(
                            crate::graphics::render_pipeline::FrozenDirectDrawableSceneDecision {
                                host_epoch: decision.binding_key.host_epoch,
                                object_id: crate::game_logic::ObjectId(
                                    decision.binding_key.object_id,
                                ),
                                drawable_id: decision.binding_key.drawable_id.0,
                                binding_generation: decision.binding_key.binding_generation,
                                outcome,
                            },
                        )
                    })
                    .collect()
    }
    fn view_filter(&self) -> &game_client::display::view_filter::ViewFilterState {
        &self.view.filter
    }
    fn view_filter_mut(&mut self) -> &mut game_client::display::view_filter::ViewFilterState {
        &mut self.view.filter
    }
    fn complete_filter_camera(
        &mut self,
        point: Option<Vec3>,
        poses: &mut NativeInstalledPoseLoan<'_>,
        graphics: &mut GraphicsSystem,
    ) -> std::result::Result<FilterCameraMatrices, String> {
        let mut camera = super::camera_filter::NativeFilterCameraContext {
            look_at_modes: self.look_at_modes,
            target: &mut self.view.target,
            impulse: self.view.impulse,
            native: &mut self.view.camera,
            world_bounds: self.world_bounds,
            terrain: &self.terrain.height,
        };
        let source = self.slave_source;
        let binding = self.slave_binding_key;
        camera.finish(point, &mut || self.feedback.cancel_look_at = true, &mut |mode| {
            source.map_or(
                crate::presentation_frame::camera::build::SlaveCameraSample::MissingObject,
                |source| {
                    super::native_view_effects::sample_installed_slave(
                        poses,
                        graphics,
                        source,
                        &mode.bone_name,
                        binding,
                    )
                },
            )
        })
    }
    fn flush_water_tracks(
        &self,
        visual: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
    ) -> game_client::terrain::TerrainResult<()> {
        flush_receiving_water_tracks(&self.terrain, visual)
    }
    fn complete_tree_cpu_draw(
        &mut self,
        terrain: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
        mut poses: NativeInstalledPoseLoan<'_>,
        _graphics: &mut GraphicsSystem,
        motion: game_client::terrain::terrain_visual::TerrainVisualMotion,
    ) -> std::result::Result<Option<game_client::terrain::TreeCpuDrawReceipt>, String> {
        let mut tree_random = ReceivingTreeRandom(&mut self.view.client_random);
        poses.admit_pending_native_trees(terrain, &mut tree_random);
        transfer_tree_center_refresh(&mut self.view.camera, terrain);
        let Some(mut cursor) = terrain.begin_owned_tree_cpu_draw(
            motion,
            &mut tree_random,
        ) else {
            return Ok(None);
        };
        // Classic queues the authored upright decal before motion. Enhanced
        // projects the final pose, including all catch-up ticks in this draw.
        let posed_shadows = terrain.surface_detail_enabled();
        // Culling has admitted this view. Settle newly visible roots before
        // both decal projection and mesh upload, including on a camera cut.
        terrain.tree_buffer_mut().sync_visible_relief(posed_shadows.then_some(self.ground));
        if !posed_shadows {
            terrain.observe_projected_tree_decals(self.use_shadow_decals);
        }
        loop {
            let event = terrain
                .tree_buffer_mut()
                .try_advance_cpu_draw(&mut cursor, |tree| {
                    let status = self.shroud
                        .ok_or("native tree draw requires its published shroud grid")?
                        .prop_shroud_status(tree.location.x, tree.location.y);
                    Ok::<_, String>(match status {
                        generals_sim::object::ObjectShroudStatus::Fogged => {
                            game_client::terrain::TreeShroudStatus::Fogged
                        }
                        generals_sim::object::ObjectShroudStatus::Shrouded => {
                            game_client::terrain::TreeShroudStatus::Shrouded
                        }
                        _ => game_client::terrain::TreeShroudStatus::Clear,
                    })
                })?;
            let Some(event) = event else {
                break;
            };
            self.feedback.tree_fx.push(event);
        }
        let receipt = terrain.tree_buffer_mut().finish_cpu_draw(cursor).map_err(str::to_owned)?;
        if posed_shadows {
            terrain.observe_projected_tree_decals(self.use_shadow_decals);
        }
        Ok(Some(receipt))
    }
}

impl CnCGameEngine {
    pub(super) fn apply_native_frame_feedback(&mut self, feedback: NativeFrameFeedback) {
        if feedback.cancel_look_at {
            self.push_sim_feedback(super::tick_meta::SimFeedback::CancelLookAt);
            self.drain_sim_feedback();
        }
        if feedback.tree_fx.is_empty() {
            return;
        }
        let mut audio = super::native_audio_effects::NativeAudioService::receiving(
            &mut self.subsystem_manager,
        );
        for event in feedback.tree_fx {
            let (poses, terrain) = self.render_pipeline.borrow_native_installed_poses_and_terrain();
            let policy =
                super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
            let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
            let mut view = super::native_view_effects::NativeRendererViewEffects::new(
                poses,
                &mut self.graphics_system,
                self.game_client.borrow_native_drawable_owner(),
                self.host_direct_visual_world_epoch,
                self.current_player_id,
                policy,
                &mut retirement,
            );
            view.set_motion_rules(self.game_logic.motion_rules);
            self.game_logic
                .dispatch_fx_list_at_host_position_oriented_with_effects(
                    &event.fx_name,
                    Vec3::new(event.position.x, event.position.z, event.position.y),
                    None,
                    0.0,
                    0.0,
                    None,
                    &mut crate::game_logic::ScriptPresentationEffects {
                        pristine_bones: Some(self.application_assets.as_ref()),
                        terrain: terrain.map(|t| t as &mut dyn crate::game_logic::NativeTerrainEffects),
                        view: Some(&mut view),
                        audio: audio.as_mut().map(|audio| audio.receiver()),
                        ..Default::default()
                    },
                );
        }
    }
}

fn flush_receiving_water_tracks(
    map: &DrawTerrain,
    visual: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
) -> game_client::terrain::TerrainResult<()> {
    if visual.has_water_tracks_to_draw() {
        visual.flush_water_tracks_with_polygons(&map.water);
    } else {
        visual.flush_water_tracks();
    }
    Ok(())
}

/// Borrowed adapter to the same receiving client stream used by authored FX.
pub(super) struct ReceivingTreeRandom<'a>(
    pub(super) &'a mut game_engine::common::random_value::RandomState,
);
impl game_client::terrain::TreeRandom for ReceivingTreeRandom<'_> {
    fn int_range(&mut self, min: i32, max: i32) -> i32 {
        let width = max.wrapping_sub(min).wrapping_add(1) as u32;
        if width == 0 {
            return max;
        }
        ((self.0.next_u32() % width) as i32).wrapping_add(min)
    }
    fn real_range(&mut self, min: f32, max: f32) -> f32 {
        self.0.next_real(min, max)
    }
}

#[cfg(test)]
#[path = "native_water_height_tests.rs"]
mod native_water_height_tests;

#[cfg(test)]
mod tree_center_tests {
    use super::{ReceivingTreeRandom, transfer_tree_center_refresh};
    use crate::game_logic::{GameLogic, ScriptPresentationEffects};
    use game_client::terrain::{
        TreeModuleData, TreeSphere,
        terrain_visual::{TerrainVisualImpl, TerrainVisualMotion},
    };
    use glam::Vec3;

    fn camera_owner() -> GameLogic {
        let mut world = GameLogic::new();
        let mut map = game_engine::map_data::MapData::new();
        map.width = 64;
        map.height = 64;
        map.boundaries = vec![glam::IVec2::new(64, 64)];
        map.heightmap = vec![0; 4096];
        world
            .world_services
            .terrain()
            .write()
            .unwrap()
            .load_map_data(map);
        world.session_view.target = Vec3::new(180., 0., 200.);
        world
            .admit_player_camera_rotation(0., &mut ScriptPresentationEffects::default())
            .unwrap();
        world
    }

    fn draw_owned(terrain: &mut TerrainVisualImpl, world: &mut GameLogic) {
        let view = &mut world.session_view;
        terrain.observe_native_tree_view(&view.camera.view_matrix, &view.camera.projection_matrix);
        transfer_tree_center_refresh(&mut view.camera, terrain);
        let motion = TerrainVisualMotion {
            sky: Default::default(),
            bolt: [0.; 4],
            paused: true,
            frame: 0,
            breeze: Default::default(),
            gravity: 0.,
        };
        let cursor = terrain
            .begin_owned_tree_cpu_draw(motion, &mut ReceivingTreeRandom(&mut view.client_random))
            .unwrap();
        terrain.tree_buffer_mut().finish_cpu_draw(cursor).unwrap();
    }

    fn add_late_tree(terrain: &mut TerrainVisualImpl, world: &GameLogic, id: u32) {
        let center = world
            .session_view
            .camera
            .view_matrix
            .inverse()
            .transform_point3(Vec3::new(0., 0., -50.));
        terrain
            .tree_buffer_mut()
            .add_tree(
                id,
                Vec3::new(center.x, center.z, center.y),
                1.,
                0.,
                0.,
                TreeModuleData {
                    model_name: "CameraRefreshWitness".into(),
                    texture_name: "CameraRefreshWitness.tga".into(),
                    ..Default::default()
                },
                TreeSphere {
                    center: Vec3::ZERO,
                    radius: 1.,
                },
            )
            .unwrap();
    }

    #[test]
    fn source_camera_setter_reculls_equal_matrices_in_only_its_receiving_terrain() {
        let mut owner = camera_owner();
        let mut peer = camera_owner();
        let mut terrain = TerrainVisualImpl::new();
        let mut peer_terrain = TerrainVisualImpl::new();
        draw_owned(&mut terrain, &mut owner);
        draw_owned(&mut peer_terrain, &mut peer);
        add_late_tree(&mut terrain, &owner, 41);
        add_late_tree(&mut peer_terrain, &peer, 41);

        owner
            .commit_native_camera_with_center_refresh(&mut ScriptPresentationEffects::default(), false)
            .unwrap();
        draw_owned(&mut terrain, &mut owner);
        assert!(!terrain.tree_buffer_mut().trees()[0].visible);

        // W3DView::setHeight updates the view plane but does not call
        // updateCenter. A late registration remains hidden inside the new lens.
        let camera = &mut owner.session_view.camera;
        let old_projection = camera.projection_matrix;
        camera.set_view_height_px(camera.viewport.size().1 / 2).unwrap();
        assert_ne!(camera.projection_matrix, old_projection);
        owner
            .commit_native_camera_with_center_refresh(&mut ScriptPresentationEffects::default(), false)
            .unwrap();
        draw_owned(&mut terrain, &mut owner);
        assert!(!terrain.tree_buffer_mut().trees()[0].visible);

        let before = (
            owner.session_view.camera.view_matrix,
            owner.session_view.camera.projection_matrix,
        );
        owner
            .admit_player_camera_rotation(0., &mut ScriptPresentationEffects::default())
            .unwrap();
        assert_eq!(
            (
                owner.session_view.camera.view_matrix,
                owner.session_view.camera.projection_matrix,
            ),
            before
        );
        draw_owned(&mut terrain, &mut owner);
        assert!(terrain.tree_buffer_mut().trees()[0].visible);
        draw_owned(&mut peer_terrain, &mut peer);
        assert!(!peer_terrain.tree_buffer_mut().trees()[0].visible);

        add_late_tree(&mut terrain, &owner, 42);
        draw_owned(&mut terrain, &mut owner);
        assert!(!terrain.tree_buffer_mut().trees()[1].visible);
    }
}
