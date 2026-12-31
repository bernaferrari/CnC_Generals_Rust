//! Persistent native RenderObj data on the existing ObjectVisualState owner.
//! Camera lookup never installs current snapshots as a substitute for missing
//! constructor/condition/transform admission. Those missing producers are
//! returned explicitly until the corresponding native lifecycle is connected.
use super::*;
use crate::graphics::render_item::AdmittedSkin;
use ww3d_renderer_3d::rendering::mesh_system::RawSkinClip;

/// W3DModelDraw::setModelState keeps a pointer to the selected module row.
/// Keep the immutable selection alive across cache eviction. A module's
/// authored index may be sparse, so store its position in this selection.
#[derive(Clone, Debug)]
pub(super) struct DrawCondition {
    rows: Arc<[crate::assets::AuthoredDrawModel]>,
    position: usize,
}

impl DrawCondition {
    pub(super) fn at(rows: &Arc<[crate::assets::AuthoredDrawModel]>, position: usize) -> Self {
        debug_assert!(position < rows.len());
        Self { rows: Arc::clone(rows), position }
    }
}

impl From<crate::assets::AuthoredDrawModel> for DrawCondition {
    fn from(model: crate::assets::AuthoredDrawModel) -> Self {
        Self { rows: Arc::new([model]), position: 0 }
    }
}

impl std::ops::Deref for DrawCondition {
    type Target = crate::assets::AuthoredDrawModel;

    fn deref(&self) -> &Self::Target {
        &self.rows[self.position]
    }
}

impl PartialEq for DrawCondition {
    fn eq(&self, other: &Self) -> bool {
        (self.position == other.position && Arc::ptr_eq(&self.rows, &other.rows))
            || **self == **other
    }
}

/// Unified renderer-local state for a single `(ObjectId, Draw-module)`.
/// Animation may be absent while recoil remains meaningful: a selected Draw
/// state with no HAnim is bind pose, not an instruction to lose a real gun
/// recoil event.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ObjectVisualState {
    pub native_source_template: String,
    pub native_instance_scale: Option<f32>,
    pub native_condition_supported: bool,
    pub native_condition_bits: Option<u128>,
    pub native_pending_condition: Option<DrawCondition>,
    pub native_selected_condition: Option<DrawCondition>,
    pub native_drawable_transform: Mat4,
    pub native_transform_revision: Option<u64>,
    pub native_host_identity: Option<crate::assets::LiveDrawPlaybackIdentity>,
    /// Actual Client association allocated after the constructor observer.
    #[cfg(feature = "game_client")]
    pub native_client_binding: Option<game_client::core::PresentationDirectDrawableBindingKey>,

    pub installed_draw_pose: installed_draw_pose::InstalledDrawObject,
    #[cfg(feature = "game_client")]
    pub(super) supply_bones: Option<generals_presentation::supply_draw::SupplyBoneLatch>,
    #[cfg(feature = "game_client")]
    pub(super) native_supply_draw: bool,
    pub identity: Option<FrozenVisualDrawIdentity>,
    pub animation: Option<ObjectAnimationState>,
    pub animation_paused: bool,
    pub animation_resume_mode: Option<crate::assets::AuthoredDrawAnimationMode>,
    /// A restored `None` animation is an explicit saved bind-pose choice.
    /// Keep it distinct from an ordinary cache miss: the latter may become
    /// available after normal prewarm, while a loaded snapshot must never
    /// invent a timeline that was absent when it was saved.
    pub force_bind_pose: bool,
    /// Draw module data for a later fire callback, independent of any barrel's damped rate.
    pub(super) bound_initial_recoil: f32,
    pub last_seen_weapon_discharge_sequence: u64,
    pub recoil_slots: [Vec<ObjectWeaponRecoilState>; 3],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum InstalledDrawObject {
    #[default]
    AwaitingAdmission,
    NoRenderObject,
    Ready(InstalledDrawPose),
}

#[derive(Debug, Clone)]
pub(super) struct InstalledDrawPose {
    pub(super) model: Arc<crate::assets::W3DModel>,
    #[cfg(feature = "game_client")]
    pub(super) supply_child_visibility: Vec<crate::assets::AuthoredDrawSubobjectVisibility>,
    asset_scale: f32,
    /// The inner option caches unsupported constructor bounds as well as sizes.
    #[cfg(feature = "game_client")]
    projected_decal_size: Option<Option<glam::Vec2>>,
    pub(super) world: Mat4,
    pub(super) animation_binding: Option<crate::assets::W3dAnimationBinding>,
    pub(super) controls: Vec<(i32, Mat4)>,
    /// MAIN + ALT turret pivot names (C++ `m_turrets[0..2]` yaw/pitch NameKeys).
    pub(super) turret_names: TurretBoneNames,
    pub(super) supported_controls: bool,
    pub(super) hierarchy_valid: bool,
    pub(super) sampled_frame: f32,
    hierarchy_transforms: Arc<[[f32; 16]]>,
    contact_indices: Option<Option<[usize; 4]>>,
}

/// Each collection admits only poses actually sampled by a Draw. Immutable
/// raw frames can outlive it. Never quantize compressed animation clocks or
/// share transforms incorporating per-unit bone controls.
#[derive(Default)]
pub(super) struct FramePoses {
    samples: game_engine::common::fast_hash::FxHashMap<PoseSampleKey, SharedSample>,
    pages: game_engine::common::fast_hash::FxHashMap<PoseSampleKey, RawPage>,
    collection: u64,
}

// Even boundaries preserve nearest-even rounding at both ends. Decode a
// short window only when a visible skin actually needs it.
const PAGE_FRAMES: u32 = 8;
struct RawPage {
    // Pin both allocations while their addresses serve as keys.
    _model: Arc<crate::assets::W3DModel>,
    _binding: crate::assets::W3dAnimationBinding,
    source: Vec<Arc<[[f32; 16]]>>,
    clip: Arc<RawSkinClip>,
    last_used: u64,
}

impl RawPage {
    fn bake(
        model: &Arc<crate::assets::W3DModel>,
        binding: &crate::assets::W3dAnimationBinding,
        index: u32,
        current: &Arc<[[f32; 16]]>,
        last_used: u64,
    ) -> Option<Self> {
        let count = binding.raw_frame_count(model)?;
        if count < 2 || index >= count || !(1..=256).contains(&current.len()) {
            return None;
        }
        let first = index / PAGE_FRAMES * PAGE_FRAMES;
        let mut source = Vec::new();
        let mut palettes = Vec::new();
        for frame in first..count.min(first.saturating_add(PAGE_FRAMES)) {
            let transforms = if frame == index {
                Arc::clone(current)
            } else {
                model.source_controlled_hierarchy_transforms(Some(binding), frame as f32, 1., &[])
                    .ok()?.into()
            };
            palettes.push(Arc::new(crate::assets::W3DModel::render_skin_palette(&transforms)));
            source.push(transforms);
        }
        Some(Self {
            _model: model.clone(), _binding: binding.clone(), source,
            clip: RawSkinClip::new(palettes)?, last_used,
        })
    }
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct PoseSampleKey {
    model: usize,
    clip: usize,
    clip_kind: u8,
    sample: Option<u32>,
    scale_bits: u32,
}

struct SharedSample {
    _model: Arc<crate::assets::W3DModel>,
    _motion: Option<Arc<crate::assets::W3dAnimation>>,
    transforms: Arc<[[f32; 16]]>,
    skin: Option<AdmittedSkin>,
}

impl PoseSampleKey {
    fn page(self) -> Self {
        Self { sample: self.sample.map(|i| i / PAGE_FRAMES), ..self }
    }

    fn new(
        model: &Arc<crate::assets::W3DModel>,
        binding: Option<&crate::assets::W3dAnimationBinding>,
        frame: f32,
        scale: f32,
    ) -> Self {
        use crate::assets::W3dAnimationBinding;
        let (clip_kind, clip) = match binding {
            None => (0, 0),
            Some(W3dAnimationBinding::Local { index }) => (1, *index),
            Some(W3dAnimationBinding::Companion { animation, .. }) => {
                (2, Arc::as_ptr(animation) as usize)
            }
        };
        Self {
            model: Arc::as_ptr(model) as usize,
            clip,
            clip_kind,
            sample: binding.and_then(|clip| clip.pose_sample_key(model, frame)),
            scale_bits: scale.to_bits(),
        }
    }
}

impl FramePoses {
    pub(super) fn begin_collection(&mut self) {
        self.samples.clear();
        self.collection += 1;
        self.pages.retain(|_, page| self.collection - page.last_used <= 60);
    }

    /// A skin consumes the same unscaled, uncontrolled container HTree as
    /// the model evaluator. Convert once, only if a visible mesh asks for it.
    /// Missing samples continue through the exact per-item resolver.
    pub(super) fn skin(
        &mut self,
        model: &Arc<crate::assets::W3DModel>,
        binding: Option<&crate::assets::W3dAnimationBinding>,
        frame: f32,
    ) -> Option<AdmittedSkin> {
        let clip = binding?;
        let key = PoseSampleKey::new(model, binding, frame, 1.);
        let sample = self.samples.get_mut(&key)?;
        if let Some(skin) = &sample.skin {
            return Some(skin.clone());
        }
        let index = key.sample?;
        if !model.animation_binding_is_compatible(clip) {
            return None;
        }
        let page_key = key.page();
        // Cap speculative storage. Cold or unusual clips still use the
        // ordinary exact palette, and release their samples next collection.
        if self.pages.len() < 128 && !self.pages.contains_key(&page_key)
            && let Some(page) = RawPage::bake(model, clip, index, &sample.transforms, self.collection)
        {
            self.pages.insert(page_key, page);
        }
        if let Some(page) = self.pages.get_mut(&page_key) {
            page.last_used = self.collection;
            // HTreeClass::Anim_Update wraps a rounded end frame to zero.
            let phase = if index == 0 && frame >= 1. { 0. }
                else { frame - (index / PAGE_FRAMES * PAGE_FRAMES) as f32 };
            if let Some(raw) = page.clip.sample(phase) {
                return Some(sample.skin.insert(AdmittedSkin::Raw(raw)).clone());
            }
        }
        let matrices = crate::assets::W3DModel::render_skin_palette(&sample.transforms);
        Some(sample.skin.insert(AdmittedSkin::Pose(Arc::new(matrices))).clone())
    }

    fn sample(
        &mut self,
        pose: &mut InstalledDrawPose,
    ) -> Result<(), crate::assets::models::BonePoseUnavailable> {
        use crate::assets::W3dAnimationBinding;
        if !pose.controls.is_empty() {
            return pose.resample_hierarchy();
        }
        let key = PoseSampleKey::new(
            &pose.model, pose.animation_binding.as_ref(), pose.sampled_frame, pose.asset_scale,
        );
        use std::collections::hash_map::Entry;
        match self.samples.entry(key) {
            Entry::Occupied(hit) => pose.hierarchy_transforms = Arc::clone(&hit.get().transforms),
            Entry::Vacant(slot) => {
                if let Some(index) = key.sample
                    && let Some(page) = self.pages.get(&key.page())
                    && let Some(transforms) = page.source.get((index % PAGE_FRAMES) as usize)
                {
                    pose.hierarchy_transforms = Arc::clone(transforms);
                } else {
                    pose.resample_hierarchy()?;
                }
                let _motion = match &pose.animation_binding {
                    Some(W3dAnimationBinding::Companion { animation, .. }) => {
                        Some(Arc::clone(animation))
                    }
                    _ => None,
                };
                slot.insert(SharedSample {
                    _model: Arc::clone(&pose.model),
                    _motion,
                    transforms: Arc::clone(&pose.hierarchy_transforms),
                    skin: None,
                });
            }
        }
        Ok(())
    }
}

fn animation_bindings_match(
    a: Option<&crate::assets::W3dAnimationBinding>,
    b: Option<&crate::assets::W3dAnimationBinding>,
) -> bool {
    use crate::assets::W3dAnimationBinding;
    match (a, b) {
        (None, None) => true,
        (
            Some(W3dAnimationBinding::Local { index: a }),
            Some(W3dAnimationBinding::Local { index: b }),
        ) => a == b,
        (
            Some(W3dAnimationBinding::Companion { identity: a, .. }),
            Some(W3dAnimationBinding::Companion { identity: b, .. }),
        ) => a.eq_ignore_ascii_case(b),
        _ => false,
    }
}

fn animation_binding_matches_key(
    binding: &crate::assets::W3dAnimationBinding,
    key: &crate::assets::W3dAnimationBindingKey,
) -> bool {
    use crate::assets::{W3dAnimationBinding, W3dAnimationBindingKey};
    match (binding, key) {
        (W3dAnimationBinding::Local { index }, W3dAnimationBindingKey::Local(k)) => index == k,
        (W3dAnimationBinding::Companion { identity, .. }, W3dAnimationBindingKey::Companion(k)) => {
            identity.eq_ignore_ascii_case(k)
        }
        _ => false,
    }
}

/// C++ `ModelConditionInfo::m_turrets[0]` and `[1]` yaw/pitch bone names.
/// A cached pose is only valid for the exact MAIN+ALT bone set it was built for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TurretBoneNames {
    pub(super) yaw: Option<String>,
    pub(super) pitch: Option<String>,
    pub(super) alt_yaw: Option<String>,
    pub(super) alt_pitch: Option<String>,
}

impl TurretBoneNames {
    pub(super) fn of(turret: &crate::assets::AuthoredDrawPrimaryTurret) -> Self {
        Self {
            yaw: turret.yaw_bone.clone(),
            pitch: turret.pitch_bone.clone(),
            alt_yaw: turret.alternate_yaw_bone.clone(),
            alt_pitch: turret.alternate_pitch_bone.clone(),
        }
    }
    pub(super) fn matches(&self, turret: &crate::assets::AuthoredDrawPrimaryTurret) -> bool {
        self.yaw == turret.yaw_bone
            && self.pitch == turret.pitch_bone
            && self.alt_yaw == turret.alternate_yaw_bone
            && self.alt_pitch == turret.alternate_pitch_bone
    }
}

impl PartialEq for InstalledDrawPose {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.model, &other.model)
            && {
                #[cfg(feature = "game_client")]
                {
                    self.supply_child_visibility == other.supply_child_visibility
                }
                #[cfg(not(feature = "game_client"))]
                {
                    true
                }
            }
            && self.asset_scale == other.asset_scale
            && self.world == other.world
            && self.controls == other.controls
            && self.turret_names == other.turret_names
            && self.supported_controls == other.supported_controls
            && self.hierarchy_valid == other.hierarchy_valid
            && self.sampled_frame == other.sampled_frame
            && animation_bindings_match(
                self.animation_binding.as_ref(),
                other.animation_binding.as_ref(),
            )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NativeCameraPoseUnavailable {
    UnadmittedDrawableLifecycle,
    NoRenderObject,
    UnsupportedSourceControls,
    Bone(crate::assets::models::BonePoseUnavailable),
}

impl InstalledDrawPose {
    pub(super) fn created(
        model: Arc<crate::assets::W3DModel>,
        world: Mat4,
        draw_model: &crate::assets::AuthoredDrawModel,
        animation_binding: Option<crate::assets::W3dAnimationBinding>,
    ) -> Self {
        Self {
            model,
            #[cfg(feature = "game_client")]
            supply_child_visibility: Vec::new(),
            asset_scale: 1.0,
            #[cfg(feature = "game_client")]
            projected_decal_size: None,
            world,
            animation_binding,
            controls: Vec::new(),
            turret_names: TurretBoneNames::of(&draw_model.primary_turret),
            supported_controls: draw_model.primary_turret.turret_fields_valid(),
            hierarchy_valid: false,
            sampled_frame: 0.,
            hierarchy_transforms: Arc::default(),
            contact_indices: None,
        }
    }
    /// W3DModelDraw.cpp:2318–2360. Supply and condition-state mutations
    /// affect the same RenderObj. Retain the latest write for each exact
    /// child, in order, since a later write to an ancestor also affects it.
    #[cfg(feature = "game_client")]
    pub(super) fn write_supply_child_visibility(&mut self, name: &str, hidden: bool) {
        let Some(name) = self.model.rigid_render_child_name(name) else {
            return;
        };
        let writes = &mut self.supply_child_visibility;
        if let Some(old) = writes.iter().position(|write| write.name == name) {
            if old + 1 == writes.len() {
                writes[old].hidden = hidden;
            } else {
                let mut entry = writes.remove(old);
                entry.hidden = hidden;
                writes.push(entry);
            }
            return;
        }
        writes.push(crate::assets::AuthoredDrawSubobjectVisibility {
            name: name.to_owned(),
            hidden,
        });
    }

    #[cfg(feature = "game_client")]
    pub(super) fn apply_supply_condition_visibility(
        &mut self,
        selected: &crate::assets::AuthoredDrawModel,
    ) {
        for write in &selected.subobject_visibility {
            self.write_supply_child_visibility(&write.name, write.hidden);
        }
    }

    pub(super) fn with_asset_scale(mut self, instance_scale: Option<f32>) -> Self {
        // W3DAssetManager creates a scaled asset only outside scale_epsilon.
        self.asset_scale = instance_scale
            .filter(|scale| (scale - 1.0).abs() > 0.01)
            .unwrap_or(1.0);
        #[cfg(feature = "game_client")]
        {
            self.projected_decal_size = None;
        }
        self
    }
    #[cfg(feature = "game_client")]
    pub(super) fn constructor_projected_decal_size(&mut self) -> Option<glam::Vec2> {
        *self.projected_decal_size.get_or_insert_with(|| {
            self.model
                .constructor_projected_decal_size_xy(&self.model.name, self.asset_scale)
        })
    }
    pub(super) fn can_reuse_for(
        &self,
        model: &crate::assets::W3DModel,
        selected: &crate::assets::AuthoredDrawModel,
    ) -> bool {
        std::ptr::eq(self.model.as_ref(), model)
            && self.supported_controls
            && selected.primary_turret.turret_fields_valid()
            && self.turret_names.matches(&selected.primary_turret)
    }
    pub(super) fn install_transform(&mut self, world: Mat4) {
        self.world = world;
        // Source Set_Transform invalidates even for equal matrices.
        self.hierarchy_valid = false;
    }
    fn resample_hierarchy(&mut self) -> Result<(), crate::assets::models::BonePoseUnavailable> {
        self.hierarchy_transforms = self.model.source_controlled_hierarchy_transforms(
            self.animation_binding.as_ref(),
            self.sampled_frame,
            self.asset_scale,
            &self.controls,
        )?.into();
        Ok(())
    }
    /// Sample the displayed skeleton at the already admitted animation frame.
    /// Never advance the clip or alter the source model for a shadow pass.
    pub(super) fn infantry_contacts(&mut self, world: Mat4) -> Option<[glam::Vec3; 4]> {
        let indices = (*self
            .contact_indices
            .get_or_insert_with(|| self.model.infantry_contact_indices()))?;
        if !self.hierarchy_valid || self.hierarchy_transforms.is_empty() {
            self.resample_hierarchy().ok()?;
            self.hierarchy_valid = true;
        }
        let mut points = [glam::Vec3::ZERO; 4];
        for (point, index) in points.iter_mut().zip(indices) {
            let m = self.hierarchy_transforms.get(index)?;
            *point = world.transform_point3(glam::Vec3::new(m[12], m[14], m[13]));
            if !point.is_finite() {
                return None;
            }
        }
        Some(points)
    }

    fn install_controls(&mut self, controls: Vec<(i32, Mat4)>) {
        // Capture_Bone state persists until the render object is recreated.
        // Later Control_Bone replaces an earlier control on the same pivot.
        for (index, transform) in controls {
            if let Some(control) = self.controls.iter_mut().find(|control| control.0 == index) {
                control.1 = transform;
            } else {
                self.controls.push((index, transform));
            }
            self.hierarchy_valid = false;
        }
    }
}

impl RenderPipeline {
    /// Real render-object creation (constructor or setModelState recreation).
    /// Transform is retained old render-world, or actual Drawable world when
    /// no render object existed. Caller must install the actual binding clock
    /// in the same ObjectVisualState at this source phase.
    #[cfg(test)]
    pub(crate) fn admit_native_render_object_creation(
        &mut self,
        id: crate::game_logic::ObjectId,
        module_index: u32,
        model: Arc<crate::assets::W3DModel>,
        draw_model: &crate::assets::AuthoredDrawModel,
        world: Mat4,
        binding: Option<crate::assets::W3dAnimationBinding>,
    ) {
        let state = self
            .native_draw_world
            .drawable_visual_states
            .entry((NativeDrawOwnerId::Actor(id.0), module_index))
            .or_default();
        state.installed_draw_pose = InstalledDrawObject::Ready(
            InstalledDrawPose::created(model, world, draw_model, binding)
                .with_asset_scale(state.native_instance_scale),
        );
    }
    /// Explicit selected Model=None admission. Not the same as not having
    /// reached the constructor/condition-state producer yet.
    #[cfg(test)]
    pub(crate) fn admit_native_no_render_object(
        &mut self,
        id: crate::game_logic::ObjectId,
        module_index: u32,
    ) {
        self.native_draw_world
            .drawable_visual_states
            .entry((NativeDrawOwnerId::Actor(id.0), module_index))
            .or_default()
            .installed_draw_pose = InstalledDrawObject::NoRenderObject;
    }
    /// Real later Draw producer. This is wired before frustum rejection in
    /// collect, where the actual model, binding, world, and controls exist.
    pub(super) fn install_native_draw_pose(
        &mut self,
        id: crate::game_logic::ObjectId,
        module_index: u32,
        model: Arc<crate::assets::W3DModel>,
        draw_model: &crate::assets::AuthoredDrawModel,
        world: Mat4,
        binding: Option<crate::assets::W3dAnimationBinding>,
        controls: Option<Vec<(i32, Mat4)>>,
        controls_requested: bool,
    ) {
        let state = self
            .native_draw_world
            .drawable_visual_states
            .entry((NativeDrawOwnerId::Actor(id.0), module_index))
            .or_default();
        let needs_recreation = match &state.installed_draw_pose {
            InstalledDrawObject::Ready(pose) => {
                !Arc::ptr_eq(&pose.model, &model)
                    || !pose.turret_names.matches(&draw_model.primary_turret)
            }
            _ => true,
        };
        if needs_recreation {
            state.installed_draw_pose = InstalledDrawObject::Ready(
                state.create_installed_draw_pose(model, world, draw_model, binding),
            );
        } else {
            let InstalledDrawObject::Ready(pose) = &mut state.installed_draw_pose else {
                unreachable!()
            };
            if !animation_bindings_match(pose.animation_binding.as_ref(), binding.as_ref()) {
                pose.hierarchy_valid = false;
            }
            pose.animation_binding = binding;
        }
        let InstalledDrawObject::Ready(pose) = &mut state.installed_draw_pose else {
            unreachable!()
        };
        pose.install_transform(world);
        // No HTree/non-controlled plain mesh is valid. A malformed/unsupported
        // turret input remains explicitly unavailable for camera acceptance.
        pose.supported_controls = draw_model.primary_turret.turret_fields_valid();
        // `None` may mean a non-HTree MeshClass, where no bone exists. For a
        // real named HTree, callers must not silently drop unsupported controls.
        if controls_requested && controls.is_none() {
            pose.supported_controls = false;
        }
        if let Some(controls) = controls {
            pose.install_controls(controls);
        }
    }
    /// Current installed object, exact bone, lazy hierarchy validation.
    /// No global client/View, previous RenderItem, animation-zero, or current
    /// UnitRenderInput fallback. First-interface identity is supplied by the
    /// receiving source declaration selector, independently of visible models.
    #[cfg(test)]
    pub(crate) fn native_installed_camera_pose(
        &mut self,
        id: crate::game_logic::ObjectId,
        module_index: u32,
        bone_name: &str,
    ) -> Result<Mat4, NativeCameraPoseUnavailable> {
        self.borrow_native_installed_poses()
            .installed_camera_pose(id, module_index, bone_name)
    }
}

impl ObjectVisualState {
    pub(super) fn create_installed_draw_pose(
        &self,
        model: Arc<crate::assets::W3DModel>,
        world: Mat4,
        selected: &crate::assets::AuthoredDrawModel,
        animation: Option<crate::assets::W3dAnimationBinding>,
    ) -> InstalledDrawPose {
        let pose = InstalledDrawPose::created(model, world, selected, animation)
            .with_asset_scale(self.native_instance_scale);
        #[cfg(feature = "game_client")]
        let pose = {
            let mut pose = pose;
            if self.native_supply_draw {
                pose.apply_supply_condition_visibility(selected);
            }
            pose
        };
        pose
    }

    pub(super) fn retained_installed_binding(&self) -> Option<crate::assets::W3dAnimationBinding> {
        if self.force_bind_pose || self.identity.as_ref()?.animation.is_some() {
            return None;
        }
        let InstalledDrawObject::Ready(pose) = &self.installed_draw_pose else {
            return None;
        };
        let binding = pose.animation_binding.as_ref()?;
        let animation = self.animation.as_ref()?;
        (animation
            .animation_binding_key
            .as_ref()
            .is_some_and(|key| animation_binding_matches_key(binding, key))
            && pose.model.animation_binding_is_compatible(binding))
        .then(|| binding.clone())
    }
    pub(super) fn advance_retained_motion_at_draw(
        &mut self,
        sync_ms: u32,
        should_animate: bool,
    ) -> Option<(crate::assets::W3dAnimationBinding, f32)> {
        let binding = self.retained_installed_binding()?;
        self.install_animation_pause(!should_animate, sync_ms);
        let animation = self.animation.as_ref()?;
        // doDraw Peek/controls install does not progress the HAnim clock.
        Some((binding, animation.current_frame))
    }
    /// Source parent Render entry, after scene eligibility and before any
    /// animation-dependent child topology is frozen. Render progresses once;
    /// it invalidates HTree, whose Update then progresses again at same Sync.
    /// This is deliberately distinct from Get_Bone_Transform's validity gate.
    pub(super) fn admit_parent_render_hierarchy(
        &mut self,
        sync_ms: u32,
    ) -> Result<f32, crate::assets::models::BonePoseUnavailable> {
        self.admit_parent_with_samples(sync_ms, None)
    }

    pub(super) fn admit_parent_with_samples(
        &mut self,
        sync_ms: u32,
        samples: Option<&mut FramePoses>,
    ) -> Result<f32, crate::assets::models::BonePoseUnavailable> {
        use crate::assets::models::BonePoseUnavailable;
        let InstalledDrawObject::Ready(pose) = &mut self.installed_draw_pose else {
            return Err(BonePoseUnavailable::UnsupportedRenderObject);
        };
        // MeshClass has no Animatable3DObj HTree progression even if its file
        // also contains an unrelated hierarchy/animation.
        if pose.model.hlods.is_empty() {
            return Ok(self
                .animation
                .as_ref()
                .map_or(0., |animation| animation.current_frame));
        }
        if let Some(animation) = self.animation.as_mut() {
            if !matches!(
                animation.playback_mode,
                crate::assets::AuthoredDrawAnimationMode::Manual
            ) {
                animation.admit_sync(sync_ms);
                pose.hierarchy_valid = false;
            }
        }
        if !pose.hierarchy_valid {
            if let Some(animation) = self.animation.as_mut() {
                if !matches!(
                    animation.playback_mode,
                    crate::assets::AuthoredDrawAnimationMode::Manual
                ) {
                    animation.admit_sync(sync_ms);
                }
                pose.sampled_frame = animation.current_frame;
            } else {
                pose.sampled_frame = 0.;
            }
            match samples {
                Some(cache) => cache.sample(pose)?,
                None => pose.resample_hierarchy()?,
            }
            pose.hierarchy_valid = true;
        }
        Ok(pose.sampled_frame)
    }
    /// Direct meshes consume the admitted HTree in source units. Scaled
    /// assets bake translation into pivots and captured controls can outlive
    /// their Draw state, so those still need the independent mesh evaluator.
    pub(super) fn admitted_mesh_transforms(&self) -> Option<&[[f32; 16]]> {
        let InstalledDrawObject::Ready(pose) = &self.installed_draw_pose else {
            return None;
        };
        (pose.hierarchy_valid && pose.asset_scale == 1.0 && pose.supported_controls
            && pose.controls.is_empty() && !pose.hierarchy_transforms.is_empty())
            .then_some(pose.hierarchy_transforms.as_ref())
    }

    pub(super) fn installed_client_bone_transform(
        &mut self,
        sync_ms: u32,
        bone_name: &str,
    ) -> Result<Option<Mat4>, NativeCameraPoseUnavailable> {
        self.installed_client_bone(sync_ms, bone_name)
            .map(|bone| bone.map(|(_, local)| local))
    }

    pub(super) fn installed_client_bone(
        &mut self,
        sync_ms: u32,
        bone_name: &str,
    ) -> Result<Option<(usize, Mat4)>, NativeCameraPoseUnavailable> {
        use NativeCameraPoseUnavailable::*;
        let pose = match &mut self.installed_draw_pose {
            InstalledDrawObject::AwaitingAdmission => return Err(UnadmittedDrawableLifecycle),
            InstalledDrawObject::NoRenderObject => return Err(NoRenderObject),
            InstalledDrawObject::Ready(pose) => pose,
        };
        // Original Get_Bone_Index is before Get_Bone_Transform; unresolved names
        // write FULL source identity without advancing even an invalid tree.
        let Some(index) = pose
            .model
            .source_named_bone_index(bone_name)
            .map_err(Bone)?
        else {
            return Ok(None);
        };
        self.installed_client_bone_at_index(sync_ms, index)
            .map(|local| Some((index, local)))
    }

    pub(super) fn installed_client_bone_at_index(
        &mut self,
        sync_ms: u32,
        index: usize,
    ) -> Result<Mat4, NativeCameraPoseUnavailable> {
        use NativeCameraPoseUnavailable::*;
        let pose = match &mut self.installed_draw_pose {
            InstalledDrawObject::AwaitingAdmission => return Err(UnadmittedDrawableLifecycle),
            InstalledDrawObject::NoRenderObject => return Err(NoRenderObject),
            InstalledDrawObject::Ready(pose) => pose,
        };
        // Controls affect the transform, not the render object's bone topology.
        if !pose.supported_controls {
            return Err(UnsupportedSourceControls);
        }
        if !pose.hierarchy_valid {
            if let Some(animation) = self.animation.as_mut() {
                if !matches!(
                    animation.playback_mode,
                    crate::assets::AuthoredDrawAnimationMode::Manual
                ) {
                    animation.admit_sync(sync_ms);
                }
                pose.sampled_frame = animation.current_frame;
            } else {
                pose.sampled_frame = 0.;
            }
        }
        if !pose.hierarchy_valid || pose.hierarchy_transforms.is_empty() {
            pose.resample_hierarchy().map_err(Bone)?;
        }
        let source = crate::assets::W3DModel::checked_source_bone_transform(
            &pose.hierarchy_transforms,
            index,
        )
        .map_err(Bone)?;
        pose.hierarchy_valid = true;
        Ok(source)
    }

    pub(super) fn installed_camera_pose(
        &mut self,
        sync_ms: u32,
        bone_name: &str,
    ) -> Result<Mat4, NativeCameraPoseUnavailable> {
        let world = match &self.installed_draw_pose {
            InstalledDrawObject::AwaitingAdmission => {
                return Err(NativeCameraPoseUnavailable::UnadmittedDrawableLifecycle);
            }
            InstalledDrawObject::NoRenderObject => {
                return Err(NativeCameraPoseUnavailable::NoRenderObject);
            }
            InstalledDrawObject::Ready(pose) => pose.world,
        };
        let swap = Mat4::from_cols_array(&[
            1., 0., 0., 0., 0., 0., 1., 0., 0., 1., 0., 0., 0., 0., 0., 1.,
        ]);
        // Camera misses keep the source's FULL identity, not the object matrix.
        Ok(
            match self.installed_client_bone_transform(sync_ms, bone_name)? {
                Some(source) => world * swap * source,
                None => swap,
            },
        )
    }
}

#[cfg(test)]
#[path = "installed_draw_pose_tests.rs"]
mod tests;
