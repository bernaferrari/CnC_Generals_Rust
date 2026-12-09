fn project_model_data(data: &dyn ModuleData) -> &W3DModelDrawModuleData {
    let any = data as &dyn Any;
    macro_rules! project {
        ($ty:ty, $($field:ident).+) => {
            if let Some(data) = any.downcast_ref::<$ty>() {
                return &data.$($field).+;
            }
        };
    }
    if let Some(data) = any.downcast_ref::<W3DModelDrawModuleData>() {
        return data;
    }
    project!(super::W3DDependencyModelDrawModuleData, base);
    project!(super::W3DScienceModelDrawModuleData, base);
    project!(super::W3DSupplyDrawModuleData, base);
    project!(super::W3DOverlordAircraftDrawModuleData, base);
    project!(super::W3DTankDrawModuleData, base);
    project!(super::W3DTruckDrawModuleData, base);
    project!(super::W3DOverlordTankDrawModuleData, base.base);
    project!(super::W3DOverlordTruckDrawModuleData, base.base);
    project!(super::W3DPoliceCarDrawModuleData, base.base);
    project!(super::W3DTankTruckDrawModuleData, base.base);
    panic!("W3DModelDraw received incompatible module data")
}

fn project_model_data_mut(data: &mut dyn ModuleData) -> &mut W3DModelDrawModuleData {
    let any = data as &mut dyn Any;
    macro_rules! project {
        ($ty:ty, $($field:ident).+) => {
            if any.is::<$ty>() {
                return &mut any.downcast_mut::<$ty>().unwrap().$($field).+;
            }
        };
    }
    if any.is::<W3DModelDrawModuleData>() {
        return any.downcast_mut::<W3DModelDrawModuleData>().unwrap();
    }
    project!(super::W3DDependencyModelDrawModuleData, base);
    project!(super::W3DScienceModelDrawModuleData, base);
    project!(super::W3DSupplyDrawModuleData, base);
    project!(super::W3DOverlordAircraftDrawModuleData, base);
    project!(super::W3DTankDrawModuleData, base);
    project!(super::W3DTruckDrawModuleData, base);
    project!(super::W3DOverlordTankDrawModuleData, base.base);
    project!(super::W3DOverlordTruckDrawModuleData, base.base);
    project!(super::W3DPoliceCarDrawModuleData, base.base);
    project!(super::W3DTankTruckDrawModuleData, base.base);
    panic!("W3DModelDraw received incompatible module data")
}

use crate::object::draw::client_visual::NativeTerrainTrackBinding;

enum ModelTerrainTrack {
    Standalone(u32),
    Receiving(NativeTerrainTrackBinding),
}

/// W3DModelDraw module instance
///
/// Reference: W3DModelDraw in W3DModelDraw.h
#[allow(dead_code)]
pub struct W3DModelDraw {
    /// Module data
    data: ModuleDataHandle,

    /// Current model condition state
    cur_state: Option<ActiveModelState>,

    /// Next state to transition to
    next_state: Option<usize>,

    /// Animation loop duration for next state
    next_state_anim_loop_duration: u32,
    /// Current hex color
    hex_color: i32,

    /// Index of currently playing animation in current state
    which_anim_in_cur_state: i32,

    /// Weapon recoil info per slot
    weapon_recoil_info: Vec<Vec<WeaponRecoilInfo>>,

    /// Whether bone particle systems need recalculation
    need_recalc_bone_particle_systems: bool,
    /// Rust recoverable boundary for a C++ fatal state-emitter admission.
    /// Successful prefix remains owned until normal teardown; repeating the
    /// failed state cannot allocate or consume random inputs a second time.
    native_state_particle_failure: Option<String>,
    /// Exact source row already prepared from the receiving animated RenderObj.
    installed_state_particle_row: Option<u32>,

    /// Whether fully obscured by shroud
    fully_obscured_by_shroud: bool,
    /// Explicit hidden state propagated by Drawable::update_hidden_status.
    hidden: bool,

    /// Whether shadows are enabled
    shadow_enabled: bool,

    /// Whether headlights are hidden
    hide_headlights: bool,

    /// Whether animation is paused
    pause_animation: bool,

    /// HLOD-mirror animation mode saved before a pause (C++ m_animationMode).
    animation_mode: AnimMode,

    /// HLOD-mirror animation mode currently in force. Scrubbing
    /// (setAnimationFrame) and pausing switch this to MANUAL, exactly like
    /// C++ Set_Animation on the render object.
    current_anim_mode: AnimMode,

    /// Current animation frame index tracked by the logic-side draw runtime.
    current_anim_frame: i32,

    /// Current animation frame count used for completion checks.
    current_anim_num_frames: i32,

    /// Current animation completion state.
    current_anim_complete: bool,

    /// Cached animation speed factor selected at animation start.
    current_anim_speed_factor: Real,
    /// Fractional leftover from AnimationSpeedFactor / duration multiplier ticks.
    anim_frame_accumulator: Real,
    /// +1 forward / -1 reverse for `ANIM_MODE_LOOP_PINGPONG`.
    anim_direction: i32,

    /// Deferred MODELCONDITION_CARRYING intent (C++ writes this on the Drawable).
    pending_carrying: Option<bool>,

    /// True after allocateShadows created a projected template shadow.
    shadow_allocated: bool,

    /// Sub-objects to hide/show
    sub_object_vec: Vec<HideShowSubObjInfo>,
    /// Projectile clip hides for this call only. Not part of `m_subObjectVec`.
    projectile_clip_hides: [Vec<HideShowSubObjInfo>; WEAPONSLOT_COUNT],
    /// Muzzle-flash visibility for this frame. Not saved in `m_subObjectVec`.
    muzzle_flash_hides: Vec<HideShowSubObjInfo>,
    unsaved_subobject_hides: Vec<HideShowSubObjInfo>,

    /// Whether sub-object visibility needs to be pushed to renderer.
    sub_objects_dirty: bool,

    /// Current terrain decal type for this draw module.
    terrain_decal: TerrainDecalType,
    /// Bound terrain-track handle from `TheTerrainTracksRenderObjClassSystem`.
    track_handle: Option<ModelTerrainTrack>,

    /// Particle systems currently active for state bone attachments.
    particle_systems: Vec<ParticleSysTracker>,

    /// Animation override state
    animation_override: AnimationOverride,

    /// Last model conditions (for detecting state changes)
    last_model_conditions: ModelConditionFlags,

    /// First pristine attach-bone result. None means not queried yet.
    attach_offset_cache: std::sync::Mutex<Option<Coord3D>>,
    /// Owning object ID (used for turret aiming).
    owner_id: Option<ObjectID>,
    /// The driving Drawable's admitted visual world. This replaces the
    /// C++ module's indirect `m_drawable` client-system reach with a narrower
    /// weak presentation-owner link; constructors leave it empty and inert.
    visual_owner: Option<DrawableVisualOwner>,
}

impl W3DModelDraw {
    pub fn new(data: W3DModelDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }

    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        let weapon_recoil_info = vec![Vec::new(); WEAPONSLOT_COUNT];

        Self {
            data,
            cur_state: None,
            next_state: None,
            next_state_anim_loop_duration: NO_NEXT_DURATION,
            hex_color: 0,
            which_anim_in_cur_state: -1,
            weapon_recoil_info,
            need_recalc_bone_particle_systems: false,
            native_state_particle_failure: None,
            installed_state_particle_row: None,
            fully_obscured_by_shroud: false,
            hidden: false,
            shadow_enabled: true,
            hide_headlights: false,
            pause_animation: false,
            animation_mode: AnimMode::Loop,
            current_anim_mode: AnimMode::Manual,
            current_anim_frame: 0,
            current_anim_num_frames: DEFAULT_ANIMATION_FRAMES,
            current_anim_complete: true,
            current_anim_speed_factor: 1.0,
            anim_frame_accumulator: 0.0,
            anim_direction: 1,
            pending_carrying: None,
            shadow_allocated: false,

            sub_object_vec: Vec::new(),
            projectile_clip_hides: std::array::from_fn(|_| Vec::new()),
            muzzle_flash_hides: Vec::new(),
            unsaved_subobject_hides: Vec::new(),
            sub_objects_dirty: false,
            terrain_decal: TerrainDecalType::None,
            track_handle: None,
            particle_systems: Vec::new(),
            animation_override: AnimationOverride::new(),
            last_model_conditions: ModelConditionFlags::empty(),
            attach_offset_cache: std::sync::Mutex::new(None),
            owner_id: None,
            visual_owner: None,
        }
    }

    fn model_data(&self) -> parking_lot::MappedRwLockReadGuard<'_, W3DModelDrawModuleData> {
        game_engine::common::thing::module::ModuleDataGuard::map(self.data.read(), |data| {
            project_model_data(data)
        })
    }

    fn model_data_mut(&self) -> parking_lot::MappedRwLockWriteGuard<'_, W3DModelDrawModuleData> {
        parking_lot::MappedRwLockWriteGuard::map(self.data.write(), |data| {
            project_model_data_mut(data)
        })
    }

    fn rebuild_weapon_recoil_info(&mut self, state_ref: Option<ActiveModelState>) {
        let mut target_counts = [0usize; WEAPONSLOT_COUNT];
        if let Some(state_ref) = state_ref {
            if let Some(state) = self.resolve_state(state_ref) {
                for (slot, count) in target_counts.iter_mut().enumerate() {
                    *count = state.weapon_barrels[slot].len();
                }
            }
        }

        for (slot, target_count) in target_counts.iter().copied().enumerate() {
            if let Some(recoils) = self.weapon_recoil_info.get_mut(slot) {
                recoils.resize(target_count, WeaponRecoilInfo::default());
                for recoil in recoils.iter_mut() {
                    *recoil = WeaponRecoilInfo::default();
                }
            }
        }
    }

    pub fn has_any_turrets(&self) -> bool {
        self.model_data()
            .condition_states
            .iter()
            .any(|state| !state.turrets.is_empty())
    }

    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.owner_id = Some(owner_id);
        self.seed_hex_color_from_owner();
        self.apply_receives_dynamic_lights();
    }

    fn on_bound_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        drawable: &ModelDrawContext,
    ) {
        self.owner_id = Some(binding.owner_id);
        self.visual_owner = binding.visual_owner.clone();
        self.hex_color = packed_indicator_hex(binding.indicator_color);
        self.apply_receives_dynamic_lights();
        // Preserve the existing bind-owner then bound-callback sequencing.
        // Both stores use the same driving owner, with no ID lookup.
        self.hex_color = packed_indicator_hex(binding.indicator_color);
        self.apply_receives_dynamic_lights();
        let default_state = self.model_data().default_state;
        if default_state >= 0 {
            self.set_model_state_for_drawable(default_state as usize, Some(drawable));
        } else if let Some(state_index) = self.find_best_state_index(&ModelConditionFlags::empty())
        {
            self.set_model_state_for_drawable(state_index, Some(drawable));
        }
    }

    pub fn owner_id(&self) -> Option<ObjectID> {
        self.owner_id
    }

    fn seed_hex_color_from_owner(&mut self) {
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
            return;
        };
        let Ok(obj) = object.read() else {
            return;
        };
        let night = TheGlobalData::get()
            .map(|data| data.get_time_of_day() == crate::common::audio::TimeOfDay::Night)
            .unwrap_or(false);
        let color = if night {
            obj.get_night_indicator_color()
        } else {
            obj.get_indicator_color()
        };
        self.hex_color = packed_indicator_hex(color);
    }

    fn apply_receives_dynamic_lights(&self) {
        if self.model_data().receives_dynamic_lights {
            return;
        }
        let Some(owner_id) = self.owner_id else {
            return;
        };
        if let Some(visual_hooks) = self.visual_hook_port() {
            visual_hooks.set_receives_dynamic_lights(owner_id, false);
        }
    }

    /// C++ `W3DModelDraw::replaceIndicatorColor`.
    pub fn replace_indicator_color(&mut self, color: i32) {
        self.replace_indicator_color_for_drawable(color, None);
    }

    fn replace_indicator_color_for_drawable(
        &mut self,
        color: i32,
        drawable: Option<&ModelDrawContext>,
    ) {
        if !self.model_data().ok_to_change_model_color {
            return;
        }
        // C++ returns before the store when getRenderObject() is null.
        if self.cur_state.is_none() {
            return;
        }
        let new_color = if color == 0 {
            0
        } else {
            color | 0xFF00_0000u32 as i32
        };
        if new_color == self.hex_color {
            return;
        }
        self.hex_color = new_color;
        let Some(cur) = self.cur_state else {
            return;
        };
        // C++ nulls m_curState then setModelState(tmp) so house-color textures rebuild.
        self.cur_state = None;
        self.next_state = None;
        self.next_state_anim_loop_duration = NO_NEXT_DURATION;
        match cur {
            ActiveModelState::Condition(index) => {
                self.set_model_state_for_drawable(index, drawable)
            }
            ActiveModelState::Transition(index) => {
                let dest = {
                    let data = self.model_data();
                    data.transition_states.get(index).and_then(|state| {
                        data.condition_states.iter().position(|candidate| {
                            candidate.transition_key == state.transition_to_key
                        })
                    })
                };
                if let Some(dest) = dest {
                    self.set_model_state_for_drawable(dest, drawable);
                }
            }
        }
    }

    fn replace_model_conditions_for_drawable(
        &mut self,
        condition: &ModelConditionFlags,
        drawable: Option<&ModelDrawContext>,
    ) {
        let condition = self.apply_pending_carrying(*condition);
        self.last_model_conditions = condition;
        self.hide_headlights = !condition.contains(ModelConditionFlags::NIGHT);
        if let Some(state_index) = self.find_best_state_index(&condition) {
            self.set_model_state_for_drawable(state_index, drawable);
        }
        self.hide_all_headlights();
    }

    pub fn hex_color(&self) -> i32 {
        self.hex_color
    }

    pub fn fully_obscured_by_shroud(&self) -> bool {
        self.fully_obscured_by_shroud
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn last_model_conditions(&self) -> ModelConditionFlags {
        self.last_model_conditions
    }

    /// C++ `isAnimationComplete` / `W3DModelDraw` cur-anim finished.
    /// animobj.cpp Is_Animation_Complete reports completion only for
    /// ONCE / ONCE_BACKWARDS; MANUAL (paused or scrubbed) and the looping
    /// modes never complete, so no next-state or idle restart runs.
    pub fn current_animation_complete(&self) -> bool {
        if self.which_anim_in_cur_state < 0 {
            // No live clip: matches C++ isAnimationComplete(NULL) == true.
            return self.current_anim_complete;
        }
        match self.current_anim_mode {
            AnimMode::Once | AnimMode::OnceBackwards => self.current_anim_complete,
            _ => false,
        }
    }

    /// Visual hooks for this module's owning Drawable world. Only legacy
    /// ownerless harness modules may use the documented active-service
    /// compatibility fallback; a bound-but-expired owner never does.
    fn visual_hook_port(&self) -> Option<crate::helpers::ClientVisualHookPort> {
        if let Some(owner) = self.visual_owner.as_ref() {
            return owner.visual_hook_port();
        }
        crate::system::engine_stores::try_active_services()
            .map(|services| crate::helpers::ClientVisualHandle::new(services).visual_hook_port())
    }

    /// HLOD live-child port for this module's owning Drawable world. Only
    /// legacy ownerless harness modules may use the documented active-service
    /// compatibility fallback; a bound-but-expired owner never does.
    fn hlod_live_child_port(&self) -> Option<crate::helpers::ClientHlodLiveChildPort> {
        if let Some(owner) = self.visual_owner.as_ref() {
            return owner.hlod_live_child_port();
        }
        crate::system::engine_stores::try_active_services()
            .map(|services| crate::helpers::ClientVisualHandle::new(services).hlod_live_child_port())
    }

    pub(crate) fn peek_hlod_live_child_states_for_owner(
        &self,
        object_id: ObjectID,
    ) -> Option<Vec<HlodLiveChildState>> {
        self.hlod_live_child_port()?.peek(object_id)
    }

    fn capture_and_publish_hlod_live_child_states(&self, request: &HlodLiveChildCaptureRequest<'_>) {
        let Some(port) = self.hlod_live_child_port() else {
            return;
        };
        if let Some(states) = port.try_capture(request) {
            port.publish(request.object_id, states);
        }
    }

    fn with_owner_drawable<R>(
        &self,
        func: impl FnOnce(&crate::object::drawable::Drawable) -> R,
    ) -> Option<R> {
        let owner_id = self.owner_id?;
        let object = TheGameLogic::find_object_by_id(owner_id)?;
        let drawable = {
            let obj_guard = object.read().ok()?;
            obj_guard.get_drawable()?
        };
        let drawable_guard = drawable.read().ok()?;
        Some(func(&drawable_guard))
    }

    fn resolve_state(&self, state_ref: ActiveModelState) -> Option<parking_lot::MappedRwLockReadGuard<'_, ModelConditionInfo>> {
        parking_lot::MappedRwLockReadGuard::try_map(self.model_data(), |data| match state_ref {
            ActiveModelState::Condition(index) => data.condition_states.get(index),
            ActiveModelState::Transition(index) => data.transition_states.get(index),
        }).ok()
    }

    fn resolve_state_mut(&self, state_ref: ActiveModelState) -> Option<parking_lot::MappedRwLockWriteGuard<'_, ModelConditionInfo>> {
        parking_lot::MappedRwLockWriteGuard::try_map(self.model_data_mut(), |data| match state_ref {
            ActiveModelState::Condition(index) => data.condition_states.get_mut(index),
            ActiveModelState::Transition(index) => data.transition_states.get_mut(index),
        }).ok()
    }

    pub fn has_render_model(&self) -> bool {
        self.current_state()
            .is_some_and(|state| !state.model_name.as_str().is_empty())
    }
    pub fn anim_frame_count(&self) -> i32 {
        self.current_anim_num_frames
    }
    pub fn has_bound_animation(&self) -> bool {
        self.which_anim_in_cur_state >= 0
    }
    fn current_state(&self) -> Option<parking_lot::MappedRwLockReadGuard<'_, ModelConditionInfo>> {
        self.cur_state
            .and_then(|state_ref| self.resolve_state(state_ref))
    }
    pub(crate) fn fx_bone_name_for_shot(
        &self,
        weapon_slot: usize,
        barrel_index: i32,
    ) -> Option<String> {
        let state = self.current_state()?;
        let prefix = state.weapon_fire_fx_bone.get(weapon_slot)?;
        if prefix.is_empty() {
            return None;
        }
        let barrels = state.weapon_barrels.get(weapon_slot)?;
        if barrels.is_empty() {
            return None;
        }
        let mut selected = barrel_index;
        if selected < 0 || selected as usize >= barrels.len() {
            selected = 0;
        }
        Some(format!("{prefix}{:02}", selected as usize + 1))
    }

    fn is_current_transition_state(&self) -> bool {
        matches!(self.cur_state, Some(ActiveModelState::Transition(_)))
    }

    fn find_best_state_index(&self, conditions: &ModelConditionFlags) -> Option<usize> {
        let data = self.model_data();
        let best_info = data.find_best_info(conditions)?;
        data
            .condition_states
            .iter()
            .position(|state| std::ptr::eq(state, best_info))
    }

    fn find_transition_state_index(
        &self,
        from_key: NameKeyType,
        to_key: NameKeyType,
    ) -> Option<usize> {
        self.model_data().transition_states.iter().position(|state| {
            state.transition_from_key == from_key && state.transition_to_key == to_key
        })
    }

    fn get_current_anim_fraction(&self) -> Real {
        let Some(state) = self.current_state() else {
            return -1.0;
        };
        if state.model_name.as_str().is_empty() {
            return -1.0;
        }
        if !is_any_maintain_frame_flag_set(state.flags) {
            return -1.0;
        }
        if self.current_anim_num_frames <= 1 {
            return 0.0;
        }
        let denom = (self.current_anim_num_frames - 1) as Real;
        let frame = self
            .current_anim_frame
            .clamp(0, self.current_anim_num_frames - 1) as Real;
        (frame / denom).clamp(0.0, 1.0)
    }

    fn animation_total_frames(&self, state: &ModelConditionInfo) -> i32 {
        // Native clip length only: the real HAnimClass::Get_Num_Frames()
        // (C++ W3DModelDraw.cpp:2163,2176,2186). Duration overrides become a
        // playback multiplier (C++ Set_Animation_Frame_Rate_Multiplier), not
        // a rewritten frame count.
        if self.which_anim_in_cur_state >= 0
            && (self.which_anim_in_cur_state as usize) < state.animations.len()
        {
            let anim = &state.animations[self.which_anim_in_cur_state as usize];
            if anim.num_frames > 0 {
                return anim.num_frames;
            }
            if anim.natural_duration_ms > 0.0 {
                let frames = (anim.natural_duration_ms / MSEC_PER_LOGICFRAME_REAL).round() as i32;
                return frames.max(1);
            }
        }
        DEFAULT_ANIMATION_FRAMES
    }

    fn ensure_animation_duration_loaded(&mut self, state_ref: ActiveModelState, anim_index: usize) {
        let Some(state) = self.resolve_state(state_ref) else {
            return;
        };
        let Some(anim) = state.animations.get(anim_index) else {
            return;
        };
        if (anim.natural_duration_ms > 0.0 && anim.num_frames > 0) || anim.name.is_empty() {
            return;
        }

        let Some(client) = TheGameClient::get() else {
            return;
        };
        let Some(metadata) = client.get_animation_metadata(anim.name.as_str()) else {
            return;
        };
        if metadata.duration_ms <= 0.0 {
            return;
        }
        drop(state);

        if let Some(mut state) = self.resolve_state_mut(state_ref) {
            if let Some(anim) = state.animations.get_mut(anim_index) {
                if anim.natural_duration_ms <= 0.0 {
                    anim.natural_duration_ms = metadata.duration_ms;
                }
                if anim.num_frames <= 0 {
                    anim.num_frames = metadata.num_frames;
                }
            }
        }
    }

    fn owner_drawable_handles(
        &self,
    ) -> Option<(
        ObjectID,
        std::sync::Arc<rhai::Locked<crate::object::Object>>,
        std::sync::Arc<rhai::Locked<crate::object::drawable::Drawable>>,
    )> {
        let Some(owner_id) = self.owner_id else {
            return None;
        };
        let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
            return None;
        };
        let Ok(obj_guard) = object.read() else {
            return None;
        };
        let Some(drawable) = obj_guard.get_drawable() else {
            return None;
        };
        drop(obj_guard);
        Some((owner_id, object, drawable))
    }

    pub(crate) fn take_terrain_track_for_deletion(&mut self) -> Option<u32> {
        if let Some(ModelTerrainTrack::Standalone(handle)) = self.track_handle {
            self.track_handle = None;
            return Some(handle);
        }
        None
    }

    pub fn bind_receiving_terrain_track(
        &mut self,
        bind: impl FnOnce(&str) -> Option<NativeTerrainTrackBinding>,
    ) -> bool {
        if self.track_handle.is_some() {
            return false;
        }
        let binding = {
            let data = self.model_data();
            if data.track_file.is_empty() {
                return false;
            }
            bind(data.track_file.as_str())
        };
        let Some(binding) = binding else {
            return false;
        };
        self.track_handle = Some(ModelTerrainTrack::Receiving(binding));
        true
    }

    pub fn receiving_terrain_track(&self) -> Option<&NativeTerrainTrackBinding> {
        match &self.track_handle {
            Some(ModelTerrainTrack::Receiving(binding)) => Some(binding),
            _ => None,
        }
    }

    pub fn track_obscured_by_shroud(&self) -> bool {
        self.fully_obscured_by_shroud
    }

    pub(crate) fn finish_template_shadow_deletion(&mut self) {
        self.shadow_allocated = false;
    }

    fn matrix_translation(matrix: &Matrix3D) -> Coord3D {
        let (_, _, translation) = matrix.to_scale_rotation_translation();
        translation
    }

    fn matrix_z_rotation(matrix: &Matrix3D) -> Real {
        let cols = matrix.to_cols_array();
        cols[1].atan2(cols[0])
    }

    /// C++ `Get_Bone_Index` / `Get_Bone_Transform` then `preMul(inverse)`
    /// (W3DModelDraw.cpp:3590-3596). Uses the registered W3D HTree hook
    /// (current anim frame) and the validated pristine cache — never the
    /// empty GameLogic skeleton.
    fn lookup_current_client_bone(
        &self,
        model: &str,
        scale: Real,
        frame: i32,
        bone_name: &str,
    ) -> Option<Matrix3D> {
        if bone_name.is_empty() {
            return None;
        }
        let bind = if !model.is_empty() {
            let visual_hooks = self.visual_hook_port();
            let lookup = |bone: &str| {
                visual_hooks
                    .as_ref()
                    .and_then(|hooks| hooks.lookup_pristine_bone(model, scale, frame, bone))
            };
            lookup(bone_name)
                .or_else(|| {
                    let lower = bone_name.to_ascii_lowercase();
                    (lower != bone_name).then(|| lookup(&lower)).flatten()
                })
                .map(|(_, mtx)| mtx)
        } else {
            None
        };
        let bind = bind.or_else(|| {
            self.current_state().and_then(|state| {
                state
                    .find_pristine_bone_by_name(bone_name)
                    .map(|(_, info)| info.transform)
                    .or_else(|| {
                        let lower = bone_name.to_ascii_lowercase();
                        (lower != bone_name)
                            .then(|| {
                                state
                                    .find_pristine_bone_by_name(&lower)
                                    .map(|(_, info)| info.transform)
                            })
                            .flatten()
                    })
            })
        })?;
        Some(self.captured_bone_or_bind(bone_name, bind))
    }

    /// C++ `PivotClass::Capture_Update` post-multiplies the control onto the
    /// posed bone. Turret and recoil controls are local.
    fn captured_bone_or_bind(&self, bone_name: &str, bind: Matrix3D) -> Matrix3D {
        let Some(index) = self.current_state().and_then(|state| {
            state
                .find_pristine_bone_by_name(bone_name)
                .or_else(|| {
                    let lower = bone_name.to_ascii_lowercase();
                    state.find_pristine_bone_by_name(&lower)
                })
                .map(|(_, info)| info.bone_index)
        }) else {
            return bind;
        };
        if index == 0 {
            return bind;
        }
        self.collect_bone_overrides()
            .into_iter()
            .find(|entry| entry.bone_index == index)
            .map(|entry| bind * entry.transform)
            .unwrap_or(bind)
    }

    /// C++ `Matrix3D::Translate_Z` — post-multiply a local-Z translation.
    fn translate_z(mtx: &mut Matrix3D, z: Real) {
        *mtx *= Matrix3D::from_translation(Coord3D::new(0.0, 0.0, z));
    }

    /// C++ `W3DModelDraw.cpp:2005-2009`.
    /// `getConstructionPercent() >= 0` then `Translate_Z(-height + height * pct / 100)`.
    /// Completed objects use `CONSTRUCTION_COMPLETE = -1` and are not sunk.
    fn construction_percent_z_delta(pct: Real, height: Real) -> Option<Real> {
        if pct < 0.0 {
            None
        } else {
            Some(-height + height * pct / 100.0)
        }
    }

    /// C++ `CACHE_ATTACH_BONE` path (`W3DModelDraw.cpp:1974-1981`):
    /// `Rotate_Vector(offset)` then `Adjust_*_Translation`.
    fn apply_attach_to_drawable_bone_offset(mtx: &mut Matrix3D, offset: Coord3D) {
        let rotated = mtx.transform_vector3(offset);
        mtx.w_axis.x += rotated.x;
        mtx.w_axis.y += rotated.y;
        mtx.w_axis.z += rotated.z;
    }

    /// C++ `W3DModelDrawModuleData::getAttachToDrawableBoneOffset`.
    /// Empty name → no offset. Otherwise always an offset (zero if the bone is missing).
    fn attach_to_drawable_bone_offset(&self) -> Option<Coord3D> {
        self.attach_to_drawable_bone_offset_for_owner(None)
    }

    fn attach_to_drawable_bone_offset_for_owner(
        &self,
        driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
    ) -> Option<Coord3D> {
        let (bone_name, fallback_offset) = {
            let data = self.model_data();
            (data.attach_to_drawable_bone.clone(), data.attach_to_drawable_bone_offset)
        };
        if bone_name.is_empty() {
            return None;
        }
        if let Ok(guard) = self.attach_offset_cache.lock() {
            if let Some(cached) = *guard {
                return Some(cached);
            }
        }

        let queried = if let Some(driver) = driver {
            Some(
                driver
                    .get_pristine_bone_positions(
                        self,
                        bone_name.as_str(),
                        0,
                        1,
                    )
                    .into_iter()
                    .next(),
            )
        } else {
            self.with_owner_drawable(|drawable| {
                drawable
                    .get_pristine_bone_positions(bone_name.as_str(), 0, 1)
                    .into_iter()
                    .next()
            })
        };
        if let Some(pos) = queried {
            let offset = pos.unwrap_or(Coord3D::origin());
            if let Ok(mut guard) = self.attach_offset_cache.lock() {
                *guard = Some(offset);
            }
            return Some(offset);
        }

        Some(fallback_offset)
    }

    fn client_bone_world_transform(
        &self,
        bone_name: &AsciiString,
        transform: &mut Matrix3D,
        driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
    ) -> bool {
        // C++ returns false on a null render object and does not write.
        let Some(state) = self.current_state() else {
            return false;
        };
        if state.model_name.as_str().is_empty() {
            return false;
        }
        let bone_index = state
            .find_pristine_bone_by_name(bone_name.as_str())
            .map(|(_, bone)| bone.bone_index)
            .unwrap_or(0);
        drop(state);
        if bone_index == 0 {
            *transform = Matrix3D::IDENTITY;
            return false;
        }
        let Some(world_bone) = driver
            .map(|owner| owner.get_bone_transform(bone_name.as_str()))
            .or_else(|| {
                self.with_owner_drawable(|drawable| drawable.get_bone_transform(bone_name.as_str()))
            })
        else {
            *transform = Matrix3D::IDENTITY;
            return false;
        };

        if let Some(world_bone) = world_bone {
            *transform = world_bone;
            true
        } else {
            *transform = Matrix3D::IDENTITY;
            false
        }
    }

    fn adjust_anim_speed_to_movement_speed(&mut self) {
        let Some(state) = self.current_state() else {
            return;
        };
        if self.which_anim_in_cur_state < 0 {
            return;
        }
        let anim_index = self.which_anim_in_cur_state as usize;
        let Some(anim) = state.animations.get(anim_index) else {
            return;
        };
        let distance_covered = anim.distance_covered;
        drop(state);
        if distance_covered <= 0.0 {
            return;
        }

        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
            return;
        };
        let Ok(obj_guard) = object.read() else {
            return;
        };
        let Some(physics) = obj_guard.get_physics() else {
            return;
        };
        let Ok(physics_guard) = physics.access() else {
            return;
        };
        let speed = physics_guard.get_velocity().length();
        if speed <= 0.0 {
            return;
        }

        // C++ parity: distance-covered animations scale loop duration to unit speed.
        let desired_duration_ms = distance_covered / speed * MSEC_PER_LOGICFRAME_REAL;
        self.set_cur_anim_duration_in_msec(desired_duration_ms);
    }

    /// Show or hide a named sub-object.
    pub fn show_sub_object(&mut self, name: &str, show: bool) {
        let normalized_name = name.to_ascii_lowercase();
        if normalized_name.is_empty() {
            return;
        }
        let hide = !show;
        let mut found = false;
        for entry in &mut self.sub_object_vec {
            if entry
                .sub_obj_name
                .as_str()
                .eq_ignore_ascii_case(&normalized_name)
            {
                entry.hide = hide;
                found = true;
            }
        }
        if !found {
            self.sub_object_vec.push(HideShowSubObjInfo {
                sub_obj_name: AsciiString::from(normalized_name.as_str()),
                hide,
            });
        }
        self.sub_objects_dirty = true;
    }

    fn normalize_sub_object_entries(&mut self) {
        let mut normalized: Vec<HideShowSubObjInfo> = Vec::new();

        for entry in self.sub_object_vec.drain(..) {
            let key = entry.sub_obj_name.as_str().to_ascii_lowercase();
            if key.is_empty() {
                continue;
            }

            if let Some(existing) = normalized
                .iter_mut()
                .find(|existing| existing.sub_obj_name.as_str().eq_ignore_ascii_case(&key))
            {
                // Last writer wins, matching repeated show/hide call behavior.
                existing.hide = entry.hide;
            } else {
                normalized.push(HideShowSubObjInfo {
                    sub_obj_name: AsciiString::from(key.as_str()),
                    hide: entry.hide,
                });
            }
        }

        self.sub_object_vec = normalized;
    }

    /// Apply pending sub-object visibility updates.
    pub fn update_sub_objects(&mut self) {
        self.normalize_sub_object_entries();
        self.sub_objects_dirty = false;
    }

    fn set_pause_animation(&mut self, pause: bool) {
        if self.pause_animation == pause {
            return;
        }
        self.pause_animation = pause;
        // C++ setPauseAnimation switches the HLOD to ANIM_MODE_MANUAL while
        // paused and restores the saved mode on resume, but only when a clip
        // is actually playing (Peek_Animation_And_Info non-null).
        if self.which_anim_in_cur_state < 0 {
            return;
        }
        if pause {
            self.animation_mode = self.current_anim_mode;
            self.current_anim_mode = AnimMode::Manual;
        } else {
            self.current_anim_mode = self.animation_mode;
        }
    }

    fn hide_all_headlights(&mut self) {
        if let Some(visual_hooks) = self.visual_hook_port() {
            let mut names = |model: &str| visual_hooks.lookup_sub_object_names(model);
            self.hide_all_headlights_with(&mut names);
        } else {
            self.hide_all_headlights_with(&mut |_| Vec::new());
        }
    }

    fn hide_all_headlights_with(&mut self, names: &mut dyn FnMut(&str) -> Vec<String>) {
        // C++ scans every render sub-object for HEADLIGHT and Set_Hidden.
        // Those names are not pushed into m_subObjectVec, so they are not saved.
        let hide = self.hide_headlights;
        self.unsaved_subobject_hides
            .retain(|entry| !entry.sub_obj_name.as_str().contains("HEADLIGHT"));
        let model = self
            .current_state()
            .map(|state| state.model_name.as_str().to_string())
            .unwrap_or_default();
        if hide && !model.is_empty() {
            for name in names(&model) {
                if name.contains("HEADLIGHT") {
                    self.unsaved_subobject_hides.push(HideShowSubObjInfo {
                        sub_obj_name: AsciiString::from(name.as_str()),
                        hide: true,
                    });
                }
            }
        }
        for entry in &mut self.sub_object_vec {
            if entry.sub_obj_name.as_str().contains("HEADLIGHT") {
                entry.hide = hide;
            }
        }
        self.sub_objects_dirty = true;
    }

    fn adjust_transform_mtx(&self, transform_mtx: &Matrix3D) -> Matrix3D {
        self.adjust_transform_mtx_for_owner(transform_mtx, None)
    }

    fn adjust_transform_mtx_for_owner(
        &self,
        transform_mtx: &Matrix3D,
        driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
    ) -> Matrix3D {
        let mut mtx = *transform_mtx;

        // C++ W3DModelDraw.cpp:1974-1982 (CACHE_ATTACH_BONE is defined).
        if let Some(offset) = self.attach_to_drawable_bone_offset_for_owner(driver) {
            Self::apply_attach_to_drawable_bone_offset(&mut mtx, offset);
        }

        // C++ W3DModelDraw.cpp:2000-2012 — construction-percent height sink.
        let adjust_height = self
            .current_state()
            .map(|state| test_flag_bit(state.flags, ACBIT_ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT))
            .unwrap_or(false);
        if adjust_height {
            if let Some(owner_id) = self.owner_id {
                let _ = crate::object::registry::OBJECT_REGISTRY.with_object(owner_id, |obj| {
                    let pct = obj.get_construction_percent() as Real;
                    let height = obj.get_geometry_info().get_max_height_above_position();
                    if let Some(dz) = Self::construction_percent_z_delta(pct, height) {
                        Self::translate_z(&mut mtx, dz);
                    }
                });
            }
        }
        mtx
    }

    fn bind_terrain_track_if_needed(&mut self) {
        if self.track_handle.is_some() {
            return;
        }
        if self.model_data().track_file.is_empty() {
            return;
        }
        if !game_engine::common::global_data::read().make_track_marks {
            return;
        }
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        let handle = visual_hooks.bind_terrain_track(
            owner_id,
            MAP_XY_FACTOR,
            self.model_data().track_file.as_str(),
        );
        self.track_handle = handle.map(ModelTerrainTrack::Standalone);
    }

    fn update_terrain_track(&mut self) {
        let Some(ModelTerrainTrack::Standalone(handle)) = self.track_handle else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
            return;
        };
        let Ok(obj) = object.read() else {
            return;
        };
        let pos = self
            .with_owner_drawable(|drawable| drawable.get_position())
            .unwrap_or_else(|| *obj.get_position());
        let now = TheGameLogic::get_frame();
        if self.fully_obscured_by_shroud || obj.test_status(ObjectStatusTypes::Stealthed) {
            visual_hooks.add_terrain_track_cap(handle, pos.x, pos.y, now);
        } else {
            if obj.is_significantly_above_terrain() {
                visual_hooks.set_terrain_track_airborne(handle);
            }
            visual_hooks.add_terrain_track_edge(handle, pos.x, pos.y, now);
        }
    }

    fn cap_terrain_track(&mut self) {
        let Some(ModelTerrainTrack::Standalone(handle)) = self.track_handle else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        let pos = if let Some(pos) = self.with_owner_drawable(|drawable| drawable.get_position()) {
            pos
        } else if let Some(owner_id) = self.owner_id {
            let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
                return;
            };
            let Ok(obj) = object.read() else {
                return;
            };
            *obj.get_position()
        } else {
            return;
        };
        visual_hooks.add_terrain_track_cap(handle, pos.x, pos.y, TheGameLogic::get_frame());
    }

    fn unbind_terrain_track(&mut self) {
        if let Some(handle) = self.take_terrain_track_for_deletion() {
            if let Some(visual_hooks) = self.visual_hook_port() {
                visual_hooks.unbind_terrain_track(handle);
            }
        }
    }

    /// Preserve requested draw state even when there is no visual client/resource.
    pub(crate) fn set_terrain_decal_type_for_object(
        &mut self,
        decal_type: TerrainDecalType,
        owner: &crate::object::Object,
    ) {
        if let Some(id) = self.owner_id {
            assert_eq!(id, owner.get_id(), "terrain-decal model owner mismatch");
        }
        self.terrain_decal = decal_type;
    }

    /// Missing attach-cache query needed by the driving Drawable, outside this entry guard.
    pub(crate) fn terrain_decal_attachment_query(&self) -> Option<AsciiString> {
        if self.model_data().attach_to_drawable_bone.is_empty()
            || self
                .attach_offset_cache
                .lock()
                .expect("attach-offset cache poisoned")
                .is_some()
        {
            return None;
        }
        Some(self.model_data().attach_to_drawable_bone.clone())
    }

    /// C++ setTerrainDecal/adjustTransformMtx using the actual borrowed owner.
    /// Does not discover or lock the owner/Drawable and does not invoke the visual client.
    pub(crate) fn prepare_terrain_decal_for_object(
        &mut self,
        decal_type: TerrainDecalType,
        owner: &crate::object::Object,
        drawable_transform: &Matrix3D,
        queried_offset: Option<Coord3D>,
    ) -> Option<TerrainDecalDesc> {
        self.set_terrain_decal_type_for_object(decal_type, owner);
        if decal_type == TerrainDecalType::None {
            return None;
        }
        let mut transform = *drawable_transform;
        let (has_attach_bone, fallback_offset) = {
            let data = self.model_data();
            (!data.attach_to_drawable_bone.is_empty(), data.attach_to_drawable_bone_offset)
        };
        if has_attach_bone {
            let mut cache = self
                .attach_offset_cache
                .lock()
                .expect("attach-offset cache poisoned");
            if cache.is_none() {
                *cache = queried_offset;
            }
            let offset = cache.unwrap_or(fallback_offset);
            Self::apply_attach_to_drawable_bone_offset(&mut transform, offset);
        }
        let adjust_height = self
            .current_state()
            .map(|state| test_flag_bit(state.flags, ACBIT_ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT))
            .unwrap_or(false);
        if adjust_height {
            if let Some(dz) = Self::construction_percent_z_delta(
                owner.get_construction_percent() as Real,
                owner.get_geometry_info().get_max_height_above_position(),
            ) {
                Self::translate_z(&mut transform, dz);
            }
        }
        let template = owner.get_template();
        let texture = if decal_type == TerrainDecalType::ShadowTexture {
            template.get_shadow_texture_name().to_owned()
        } else {
            terrain_decal_texture_name(decal_type).to_owned()
        };
        let shadow_type = crate::common::types::SHADOW_ALPHA_DECAL;
        let (size_x, size_y) = self.resolve_projected_decal_size(
            shadow_type,
            template.get_shadow_size_x(),
            template.get_shadow_size_y(),
            owner.get_geometry_info(),
        );
        let position = Coord3D::new(transform.w_axis.x, transform.w_axis.y, transform.w_axis.z);
        let layer_height = self.visual_hook_port().and_then(|hooks| {
            hooks.projected_decal_layer_height(position.x, position.y, owner.get_layer())
        });
        Some(TerrainDecalDesc {
            object_id: owner.get_id(),
            texture_name: texture,
            size_x,
            size_y,
            offset_x: template.get_shadow_offset_x(),
            offset_y: template.get_shadow_offset_y(),
            opacity: 1.0,
            position,
            angle: Self::matrix_z_rotation(&transform),
            hidden: self.hidden,
            shrouded: self.fully_obscured_by_shroud,
            shadow_enabled: self.shadow_enabled,
            is_unit_blob: false,
            shadow_type,
            layer_height,
        })
    }

    fn apply_terrain_decal(&mut self, decal_type: TerrainDecalType) {
        self.terrain_decal = decal_type;
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        if decal_type == TerrainDecalType::None {
            visual_hooks.release_terrain_decal(owner_id);
            return;
        }

        let mut texture = terrain_decal_texture_name(decal_type).to_string();
        // C++ setTerrainDecal always uses ThingTemplate shadow size (falling back
        // to the render object's bounding box when zero). setTerrainDecalSize
        // only calls setSize on a live decal and stores nothing, so a later
        // setTerrainDecal after release must not replay that override.
        let mut size = (0.0, 0.0);
        let mut offset = (0.0, 0.0);
        let mut position = Coord3D::new(0.0, 0.0, 0.0);
        let mut angle = 0.0;
        let mut shadow_type = crate::common::types::SHADOW_ALPHA_DECAL;
        let mut layer = crate::common::PathfindLayerEnum::Ground;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(owner_id, |obj| {
            if let Some(drawable_mtx) =
                self.with_owner_drawable(|drawable| drawable.get_transform_matrix())
            {
                let adjusted = self.adjust_transform_mtx(&drawable_mtx);
                position = Coord3D::new(adjusted.w_axis.x, adjusted.w_axis.y, adjusted.w_axis.z);
                angle = Self::matrix_z_rotation(&adjusted);
            } else {
                position = *obj.get_position();
                angle = obj.get_orientation();
            }
            let tmpl = obj.get_template().as_ref();
            if decal_type == TerrainDecalType::ShadowTexture || texture.is_empty() {
                texture = leftover_default_shadow_texture(
                    tmpl.get_template_geometry_type(),
                    tmpl.get_shadow_texture_name(),
                );
            }
            if decal_type == TerrainDecalType::ShadowTexture {
                shadow_type = tmpl.get_shadow_type_bits();
            }
            size = self.resolve_projected_decal_size(
                shadow_type,
                tmpl.get_shadow_size_x(),
                tmpl.get_shadow_size_y(),
                obj.get_geometry_info(),
            );
            offset = (tmpl.get_shadow_offset_x(), tmpl.get_shadow_offset_y());
            layer = obj.get_layer();
        });
        let layer_height = visual_hooks.projected_decal_layer_height(position.x, position.y, layer);

        visual_hooks.set_terrain_decal(&TerrainDecalDesc {
            object_id: owner_id,
            texture_name: texture,
            size_x: size.0,
            size_y: size.1,
            opacity: 1.0,
            position,
            angle,
            offset_x: offset.0,
            offset_y: offset.1,
            hidden: self.hidden,
            shrouded: self.fully_obscured_by_shroud,
            shadow_enabled: !self.hidden && self.shadow_enabled,
            is_unit_blob: decal_type == TerrainDecalType::ShadowTexture,
            shadow_type,
            layer_height,
        });
    }

    fn sync_terrain_decal_pose(&self) {
        if self.terrain_decal == TerrainDecalType::None && !self.shadow_allocated {
            return;
        }
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
            return;
        };
        let Ok(obj) = object.read() else {
            return;
        };
        let (position, angle) = if let Some(drawable_mtx) =
            self.with_owner_drawable(|drawable| drawable.get_transform_matrix())
        {
            let adjusted = self.adjust_transform_mtx(&drawable_mtx);
            (
                Coord3D::new(adjusted.w_axis.x, adjusted.w_axis.y, adjusted.w_axis.z),
                Self::matrix_z_rotation(&adjusted),
            )
        } else {
            (*obj.get_position(), obj.get_orientation())
        };
        let layer_height =
            visual_hooks.projected_decal_layer_height(position.x, position.y, obj.get_layer());
        visual_hooks.set_terrain_decal_pose(owner_id, position, angle);
        visual_hooks.set_terrain_decal_layer_height(owner_id, layer_height);
    }

    /// C++ hidden render objects use the logic pose; visible objects use the
    /// live bone transform. Neither branch may acquire the shooter's guard.
    fn weapon_fire_fx_pose(
        &self,
        source_pose: Option<&WeaponFireFxSource>,
        live_bone: Option<&Matrix3D>,
        weapon_slot: usize,
        selected_barrel: usize,
        fx_bone: i32,
    ) -> Option<(Coord3D, Matrix3D)> {
        if fx_bone == 0 {
            return None;
        }
        if self.hidden {
            if let Some(source) = source_pose {
                return Some((source.position, source.transform));
            }
        }
        if let Some(world) = live_bone {
            return Some((Self::matrix_translation(world), *world));
        }
        if self.hidden {
            return None;
        }
        // Retain the port's pristine-bone fallback until a live model supplies
        // its animated bone. This is not evidence of C++ render-object parity.
        let state = self.current_state()?;
        let prefix = state.weapon_fire_fx_bone[weapon_slot].as_str();
        if prefix.is_empty() {
            return None;
        }
        let source = source_pose?;
        let name = format!("{prefix}{:02}", selected_barrel + 1);
        let key = NameKeyGenerator::name_to_key(&name);
        let local = state.pristine_bones.get(&key)?;
        let world = source.transform * local.transform;
        Some((Self::matrix_translation(&world), world))
    }

    fn owner_weapon_fx_params(&self, weapon_slot: usize) -> (Real, Real) {
        let Some(owner_id) = self.owner_id else {
            return (0.0, 0.0);
        };
        let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
            return (0.0, 0.0);
        };
        let Ok(obj) = object.read() else {
            return (0.0, 0.0);
        };
        let slot = match weapon_slot {
            0 => WeaponSlotType::Primary,
            1 => WeaponSlotType::Secondary,
            _ => WeaponSlotType::Tertiary,
        };
        let Some(weapon) = obj.get_weapon_in_slot(slot.into()) else {
            return (0.0, 0.0);
        };
        let template = weapon.get_template();
        (template.weapon_speed, template.primary_damage_radius)
    }

    fn fire_owner_weapon_fx(
        &self,
        fx: Option<&crate::effects::FXList>,
        pos: &Coord3D,
        mtx: Option<&Matrix3D>,
        victim_pos: Option<&Coord3D>,
        weapon_speed: Real,
        damage_radius: Real,
    ) -> bool {
        let Some(fx) = fx else {
            return false;
        };
        let _ = fx.do_fx_pos(pos, mtx, weapon_speed, victim_pos, damage_radius);
        true
    }

    fn owner_should_animate(&self) -> bool {
        let animations_require_power = self.model_data().animations_require_power;
        if let Some(should) = self.with_owner_drawable(|drawable| {
            drawable.get_should_animate(animations_require_power)
        }) {
            return should;
        }
        let Some(owner_id) = self.owner_id else {
            return true;
        };
        let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
            return true;
        };
        let Ok(obj) = object.read() else {
            return true;
        };
        object_should_animate(&obj, animations_require_power)
    }
}

/// C++ `replaceIndicatorColor`: zero stays zero, else OR opaque alpha.
fn packed_indicator_hex(color: crate::common::Color) -> i32 {
    let packed = ((color.r as u32) << 16) | ((color.g as u32) << 8) | (color.b as u32);
    if packed == 0 {
        0
    } else {
        (packed | 0xFF00_0000) as i32
    }
}
