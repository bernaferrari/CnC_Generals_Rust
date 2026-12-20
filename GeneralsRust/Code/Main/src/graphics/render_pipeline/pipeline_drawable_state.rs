//! Renderer-local W3DModelDraw state and its explicit v4 snapshot boundary.
//!
//! C++ owns animation and recoil state per `W3DModelDraw` module, not per
//! mesh name.  Main therefore keeps one unified cache keyed by the frozen
//! `(ObjectId, Draw-module)` identity.  The save DTO never carries WGPU
//! handles or local animation ordinals. Resident admission or collection proves
//! the exact source identity and installed W3D asset before applying it. Native
//! camera targets restore before their first bone query.

use super::*;
use generals_presentation::drawable_state::BarrelRecoilPhase;

type ClientDrawableStateSnapshot = crate::save_load::snapshot::ClientDrawableStateSnapshot;
type ClientDrawableWorldSnapshot = crate::save_load::snapshot::ClientDrawableWorldSnapshot;
type ClientDrawableAnimationMode = crate::save_load::snapshot::ClientDrawableAnimationMode;
type ClientDrawableAnimationSnapshot = crate::save_load::snapshot::ClientDrawableAnimationSnapshot;
#[cfg(test)]
type ClientDrawableRecoilSnapshot = crate::save_load::snapshot::ClientDrawableRecoilSnapshot;

/// Borrowed admission seam used only at actual collection, not frame setup.
fn prepare_client_drawable_restore_for_collection(
    pending: &mut Option<ClientDrawableWorldSnapshot>,
    imports: &mut HashMap<(u32, u32), ClientDrawableStateSnapshot>,
    frame: &crate::presentation_frame::PresentationFrame,
) {
    let Some(snapshot) = pending.take() else {
        return;
    };

    let mut identities = HashMap::new();
    for mut unit in frame
        .unit_render_inputs()
        .into_iter()
        .chain(frame.native_resident_drawable_inputs())
    {
        if unit.receiving_draw_models.is_some() {
            unit.resolve_draw_models_for_frozen_conditions(frame.asset_owner.0.as_deref());
        }
        for draw_model in unit.draw_models.iter() {
            let key = (unit.id.0, draw_model.module_index);
            if let Some(identity) =
                frozen_visual_identity_for_draw_model(unit.template_name.as_str(), draw_model)
            {
                identities.insert(key, identity);
            }
        }
    }

    let mut seen = HashSet::new();
    for drawable in snapshot.drawables {
        let key = (drawable.object_id, drawable.draw_module_index);
        if !drawable.has_stable_source_identity()
            || !drawable.has_finite_visual_values()
            || !seen.insert(key)
        {
            continue;
        }
        let Some(identity) = identities.get(&key) else {
            continue;
        };
        if visual_identity_matches_snapshot(identity, &drawable) {
            imports.insert(key, drawable);
        }
    }
}

fn client_animation_mode(
    mode: &crate::assets::AuthoredDrawAnimationMode,
) -> Option<ClientDrawableAnimationMode> {
    match mode {
        crate::assets::AuthoredDrawAnimationMode::Manual => {
            Some(ClientDrawableAnimationMode::Manual)
        }
        crate::assets::AuthoredDrawAnimationMode::Loop => Some(ClientDrawableAnimationMode::Loop),
        crate::assets::AuthoredDrawAnimationMode::Once => Some(ClientDrawableAnimationMode::Once),
        crate::assets::AuthoredDrawAnimationMode::LoopBackwards => {
            Some(ClientDrawableAnimationMode::LoopBackwards)
        }
        crate::assets::AuthoredDrawAnimationMode::OnceBackwards => {
            Some(ClientDrawableAnimationMode::OnceBackwards)
        }
        crate::assets::AuthoredDrawAnimationMode::LoopPingPong => {
            Some(ClientDrawableAnimationMode::LoopPingPong)
        }
        crate::assets::AuthoredDrawAnimationMode::Unsupported(_) => None,
    }
}

fn authored_mode(mode: ClientDrawableAnimationMode) -> crate::assets::AuthoredDrawAnimationMode {
    use crate::assets::AuthoredDrawAnimationMode as A;
    match mode {
        ClientDrawableAnimationMode::Manual => A::Manual,
        ClientDrawableAnimationMode::Loop => A::Loop,
        ClientDrawableAnimationMode::Once => A::Once,
        ClientDrawableAnimationMode::LoopBackwards => A::LoopBackwards,
        ClientDrawableAnimationMode::OnceBackwards => A::OnceBackwards,
        ClientDrawableAnimationMode::LoopPingPong => A::LoopPingPong,
    }
}

pub(super) fn authored_animation_start_frame(
    draw: &crate::assets::AuthoredDrawModel,
    frames: u32,
) -> f32 {
    authored_animation_start_frame_for_object(draw, frames, 0)
}

pub(super) fn authored_animation_start_frame_for_object(
    draw: &crate::assets::AuthoredDrawModel,
    frames: u32,
    object_seed: u32,
) -> f32 {
    use crate::assets::AuthoredDrawAnimationMode;

    let backwards = matches!(
        draw.animation_mode,
        AuthoredDrawAnimationMode::OnceBackwards | AuthoredDrawAnimationMode::LoopBackwards
    );
    let last = frames.saturating_sub(1) as f32;
    if draw.flags & (1 << 0) != 0 {
        // C++ RANDOMIZE_START_FRAME: stagger locomotion cycles across units
        // deterministically by object ID so squads do not march in lockstep.
        if object_seed != 0 && frames > 1 {
            let phase = object_seed.wrapping_mul(2_654_435_761) % frames;
            return phase as f32;
        }
        return if backwards { last } else { 0. };
    }
    if draw.flags & (1 << 1) != 0 {
        0.
    } else if draw.flags & (1 << 2) != 0 || backwards {
        last
    } else {
        0.
    }
}

fn locomotion_start_frame(
    draw: &crate::assets::AuthoredDrawModel,
    frames: u32,
    id: u32,
    enhanced_infantry_walk: bool,
) -> f32 {
    if enhanced_infantry_walk
        && matches!(draw.animation_mode, crate::assets::AuthoredDrawAnimationMode::Loop)
        && !draw.is_transition
        && draw.flags & 7 == 0
        && frames > 1
        && id != 0
    {
        return (id.wrapping_mul(2_654_435_761) % frames) as f32;
    }
    authored_animation_start_frame_for_object(draw, frames, id)
}

/// C++ `W3DModelDraw::adjustAnimSpeedToMovementSpeed` (`W3DModelDraw.cpp:1943-1968`):
/// scale a locomotion clip's playback multiplier so stride cadence matches the
/// unit's actual ground speed instead of foot-sliding at fixed HAnim FPS.
pub(super) fn movement_synced_animation_multiplier(
    draw_model: &crate::assets::AuthoredDrawModel,
    animation_name: &str,
    num_frames: u32,
    frame_rate: f32,
    animation_object: Option<&crate::presentation_frame::RenderableObject>,
) -> Option<f32> {
    let obj = animation_object?;
    let speed_per_sec = obj.ground_stride_speed();
    movement_synced_animation_multiplier_for_speed(
        draw_model,
        animation_name,
        num_frames,
        frame_rate,
        speed_per_sec,
    )
}

pub(super) fn movement_synced_animation_multiplier_for_speed(
    draw_model: &crate::assets::AuthoredDrawModel,
    animation_name: &str,
    num_frames: u32,
    frame_rate: f32,
    speed_per_sec: f32,
) -> Option<f32> {
    if num_frames == 0 || !frame_rate.is_finite() || frame_rate <= 0.0 || !speed_per_sec.is_finite()
    {
        return None;
    }
    let distance_covered: f32 = draw_model
        .animations
        .iter()
        .find(|anim| anim.name.eq_ignore_ascii_case(animation_name))
        .and_then(|anim| anim.distance_covered_token.as_deref())
        .and_then(|token| token.trim().parse::<f32>().ok())
        .filter(|dist| dist.is_finite() && *dist > 0.0)?;
    if speed_per_sec <= 0.5 {
        return Some(0.0);
    }
    let natural_duration_sec = (num_frames as f32) / frame_rate;
    let multiplier = (natural_duration_sec * speed_per_sec / distance_covered).clamp(0.15, 3.0);
    Some(multiplier)
}

pub(super) fn deterministic_authored_animation_rate(
    draw: &crate::assets::AuthoredDrawModel,
) -> Option<f32> {
    let [low, high] = draw
        .animation_speed_range_bits
        .unwrap_or([1f32.to_bits(); 2])
        .map(f32::from_bits);
    // GameClientRandomValueReal returns hi without consuming RNG when delta <= 0.
    (low.is_finite() && high.is_finite() && high - low <= 0.).then_some(high)
}

pub(super) fn frozen_visual_identity_for_draw_model(
    source_template_name: &str,
    draw_model: &crate::assets::AuthoredDrawModel,
) -> Option<FrozenVisualDrawIdentity> {
    if source_template_name.trim().is_empty() || draw_model.model_key.trim().is_empty() {
        return None;
    }
    let animation = match draw_model.animations.as_slice() {
        [] => None,
        // C++ selects among several clips with GameClientRandomValue. Main
        // has no durable random selector, so every (object, state) picks
        // deterministically so the clip identity stays save-restorable.
        // For multi-clip locomotion states (authored with DistanceCovered,
        // e.g. GLAInfantryTunnelDefender's WKA/WKB/WKC/RNA/RNB), prefer the
        // first running clip (`_RNA`/`_RNB`/`_RUN`) over a slow aimed walk
        // (`_WKA`) so sprinting missile infantry carry their launcher naturally.
        [first, rest @ ..] => {
            let has_locomotion_distance = first.distance_covered_token.is_some()
                || rest.iter().any(|a| a.distance_covered_token.is_some());
            let selected = if has_locomotion_distance && !rest.is_empty() {
                draw_model
                    .animations
                    .iter()
                    .find(|anim| {
                        let name = anim.name.as_str();
                        ["_RNA", "_RNB", "_RUN"].iter().any(|suffix| {
                            name.len() >= suffix.len()
                                && name[name.len() - suffix.len()..]
                                    .eq_ignore_ascii_case(suffix)
                        })
                    })
                    .unwrap_or(first)
            } else {
                first
            };
            Some(FrozenVisualAnimationIdentity {
                hierarchy_animation: selected.name.clone(),
                mode: client_animation_mode(&draw_model.animation_mode)?,
            })
        }
    };
    Some(FrozenVisualDrawIdentity {
        source_template_name: source_template_name.to_string(),
        model_key: draw_model.model_key.clone(),
        selected_condition_state_index: draw_model.selected_condition_state_index,
        animation,
    })
}

pub(super) fn visual_identity_matches_snapshot(
    identity: &FrozenVisualDrawIdentity,
    snapshot: &ClientDrawableStateSnapshot,
) -> bool {
    snapshot.object_id != 0
        && identity
            .source_template_name
            .eq_ignore_ascii_case(snapshot.source_template_name.trim())
        && identity
            .model_key
            .eq_ignore_ascii_case(snapshot.model_key.trim())
        && identity.selected_condition_state_index == snapshot.selected_condition_state_index
        && match (&identity.animation, &snapshot.animation) {
            (None, None) => true,
            (None, Some(saved)) => saved.has_finite_values(),
            (Some(expected), Some(saved)) => {
                expected
                    .hierarchy_animation
                    .eq_ignore_ascii_case(saved.hierarchy_animation.trim())
                    && expected.mode == saved.mode
            }
            _ => false,
        }
}

pub(super) fn snapshot_from_visual_state(
    object_id: u32,
    draw_module_index: u32,
    state: &ObjectVisualState,
) -> Option<ClientDrawableStateSnapshot> {
    let identity = state.identity.as_ref()?;
    let animation = match (&identity.animation, &state.animation) {
        (None, None) => None,
        (None, Some(live))
            if state.retained_installed_binding().is_some()
                && live.current_frame.is_finite()
                && live.frame_rate.is_finite()
                && live.num_frames > 0 =>
        {
            Some(ClientDrawableAnimationSnapshot {
                hierarchy_animation: live.animation_identity.clone(),
                frame: live.current_frame,
                mode: client_animation_mode(&live.mode)?,
            })
        }
        (Some(expected), Some(live))
            if !state.force_bind_pose
                && live
                    .animation_identity
                    .eq_ignore_ascii_case(expected.hierarchy_animation.as_str())
                && client_animation_mode(&live.mode) == Some(expected.mode)
                && live.current_frame.is_finite()
                && live.frame_rate.is_finite()
                && live.num_frames > 0 =>
        {
            Some(ClientDrawableAnimationSnapshot {
                hierarchy_animation: expected.hierarchy_animation.clone(),
                frame: live.current_frame,
                mode: expected.mode,
            })
        }
        // A source state with an HAnim that Main has not resolved is not an
        // authored bind pose.  Omitting it from the v4 payload prevents an
        // absent cache entry from being reloaded as a clip-zero substitute.
        _ => return None,
    };
    let snapshot = ClientDrawableStateSnapshot {
        object_id,
        draw_module_index,
        source_template_name: identity.source_template_name.clone(),
        model_key: identity.model_key.clone(),
        selected_condition_state_index: identity.selected_condition_state_index,
        animation,
        last_seen_weapon_discharge_sequence: state.last_seen_weapon_discharge_sequence,
        recoil_slots: state.recoil_slots.clone(),
    };
    (snapshot.has_stable_source_identity() && snapshot.has_finite_visual_values())
        .then_some(snapshot)
}

fn recoil_layout_for_topology(
    topology: &crate::assets::W3dWeaponBarrelTopology,
) -> [Vec<ObjectWeaponRecoilState>; 3] {
    std::array::from_fn(|slot| vec![ObjectWeaponRecoilState::default(); topology.slots[slot].len()])
}

fn topology_has_visual_recoil(topology: &crate::assets::W3dWeaponBarrelTopology) -> bool {
    topology
        .slots
        .iter()
        .flatten()
        .any(|barrel| barrel.has_recoil_or_muzzle())
}

fn recoil_slots_match_topology(
    slots: &[Vec<ObjectWeaponRecoilState>; 3],
    topology: &crate::assets::W3dWeaponBarrelTopology,
) -> bool {
    slots
        .iter()
        .zip(topology.slots.iter())
        .all(|(states, barrels)| states.len() == barrels.len())
}

fn restored_recoil_slots_for_topology(
    saved: &ClientDrawableStateSnapshot,
    topology: &crate::assets::W3dWeaponBarrelTopology,
    kinematics: &crate::assets::AuthoredDrawRecoilKinematics,
) -> Option<[Vec<ObjectWeaponRecoilState>; 3]> {
    if !saved.has_finite_visual_values()
        || !saved
            .recoil_slots
            .iter()
            .zip(topology.slots.iter())
            .all(|(states, barrels)| states.len() == barrels.len())
        || (topology_has_visual_recoil(topology) && !kinematics.is_visual_usable())
    {
        return None;
    }

    for (states, barrels) in saved.recoil_slots.iter().zip(&topology.slots) {
        for (state, barrel) in states.iter().zip(barrels) {
            if !barrel.has_recoil_or_muzzle() {
                if *state != ObjectWeaponRecoilState::default() {
                    return None;
                }
                continue;
            }
            if state.shift < 0.0
                || state.recoil_rate < 0.0
                || state.shift > kinematics.max_recoil_distance()
            {
                return None;
            }
            // C++ leaves the last rate in an idle barrel. A muzzle-only
            // barrel can go idle on its first draw without moving its shift.
            if barrel.recoil_pivot_index.is_some() {
                if state.phase == BarrelRecoilPhase::Idle && state.shift != 0.0 {
                    return None;
                }
            } else if !matches!(
                state.phase,
                BarrelRecoilPhase::Idle | BarrelRecoilPhase::RecoilStart
            ) {
                return None;
            }
        }
    }
    Some(saved.recoil_slots.clone())
}

/// Consume events that cannot be safely visualized by the current frozen
/// Draw state.  C++ does not replay a prior drawable broadcast merely because
/// an asset/topology becomes available later; Main must similarly advance the
/// per-module observation watermark while deliberately retaining bind/idle.
/// Per-frame cache of weapon barrel topologies. Keys are the geometry model
/// pointer plus the shared `slots` allocation pointer; the entry clones the
/// bindings (bumping the slots `Arc`) so the keyed allocation can never be
/// freed or reused while the cache lives.
pub type FrameWeaponTopologyCache = game_engine::common::fast_hash::FxHashMap<
    (usize, usize, bool),
    (
        crate::assets::AuthoredDrawWeaponBoneBindings,
        Option<std::sync::Arc<crate::assets::W3dWeaponBarrelTopology>>,
    ),
>;

pub(crate) fn cached_frame_weapon_topology(
    cache: &mut FrameWeaponTopologyCache,
    model: &crate::assets::W3DModel,
    bindings: &crate::assets::AuthoredDrawWeaponBoneBindings,
) -> Option<std::sync::Arc<crate::assets::W3dWeaponBarrelTopology>> {
    let key = (
        model as *const crate::assets::W3DModel as usize,
        std::sync::Arc::as_ptr(&bindings.slots) as usize,
        bindings.source_fields_valid,
    );
    if let Some((_, topology)) = cache.get(&key) {
        return topology.clone();
    }
    let topology = model
        .weapon_barrel_topology_for_authored_bindings(bindings)
        .map(std::sync::Arc::new);
    cache.insert(key, (bindings.clone(), topology.clone()));
    topology
}

/// Per-frame cache of resolved draw animation bindings, keyed by geometry
/// model pointer then clip identity, so a frame's worth of objects sharing a
/// companion clip lock the asset manager at most once per distinct pair.
pub type FrameAnimationBindingCache = game_engine::common::fast_hash::FxHashMap<
    usize,
    game_engine::common::fast_hash::FxHashMap<String, crate::assets::W3dAnimationBinding>,
>;

pub(crate) fn retain_fire_starts_from_plans(
    drawable_visual_states: &mut native_draw_world::DrawableVisualStates,
    plans: &[crate::presentation_frame::FrozenWeaponVisualDispatchPlan],
) {
    retain_fire_starts_from_plan_indices(drawable_visual_states, plans, None)
}

pub(crate) fn retain_fire_starts_from_plan_indices(
    drawable_visual_states: &mut native_draw_world::DrawableVisualStates,
    plans: &[crate::presentation_frame::FrozenWeaponVisualDispatchPlan],
    plan_indices: Option<&[usize]>,
) {
    match plan_indices {
        Some(indices) => {
            retain_fire_starts_impl(drawable_visual_states, indices.iter().map(|&i| &plans[i]))
        }
        None => retain_fire_starts_impl(drawable_visual_states, plans.iter()),
    }
}

fn retain_fire_starts_impl<'a>(
    drawable_visual_states: &mut native_draw_world::DrawableVisualStates,
    iter: impl Iterator<Item = &'a crate::presentation_frame::FrozenWeaponVisualDispatchPlan>,
) {
    for plan in iter {
        if !plan.is_valid() {
            continue;
        }
        for target in &plan.targets {
            if !target.starts_recoil_or_muzzle {
                continue;
            }
            let key = (
                NativeDrawOwnerId::Actor(plan.discharge.source.0),
                target.state.draw_module_index,
            );
            let state = drawable_visual_states.entry(key).or_default();
            if plan.discharge.sequence == 0
                || plan.discharge.sequence <= state.last_seen_weapon_discharge_sequence
            {
                continue;
            }
            let slot = usize::from(plan.discharge.weapon_slot);
            let barrel = usize::from(plan.discharge.fired_barrel);
            if slot >= state.recoil_slots.len() {
                continue;
            }
            if state.recoil_slots[slot].len() <= barrel {
                state.recoil_slots[slot].resize(barrel + 1, ObjectWeaponRecoilState::default());
            }
            if let Some(recoil) = state.recoil_slots[slot].get_mut(barrel) {
                recoil.start(
                    crate::assets::AuthoredDrawRecoilKinematics::default()
                        .initial_recoil_per_logic_frame(),
                );
            }
            state.last_seen_weapon_discharge_sequence = plan.discharge.sequence;
        }
    }
}

fn discharges_from_valid_plans(
    plans: &[crate::presentation_frame::FrozenWeaponVisualDispatchPlan],
    object_id: crate::game_logic::ObjectId,
    draw_module_index: u32,
    source_template_name: &str,
    draw_model: &crate::assets::AuthoredDrawModel,
) -> (
    Vec<(u8, u8, u64)>,
    Option<crate::presentation_frame::FrozenWeaponVisualImpulse>,
) {
    discharges_from_valid_plan_indices(
        plans, object_id, draw_module_index, source_template_name, draw_model, None,
    )
}

#[allow(clippy::too_many_arguments)]
fn discharges_from_valid_plan_indices(
    plans: &[crate::presentation_frame::FrozenWeaponVisualDispatchPlan],
    object_id: crate::game_logic::ObjectId,
    draw_module_index: u32,
    source_template_name: &str,
    draw_model: &crate::assets::AuthoredDrawModel,
    plan_indices: Option<&[usize]>,
) -> (
    Vec<(u8, u8, u64)>,
    Option<crate::presentation_frame::FrozenWeaponVisualImpulse>,
) {
    match plan_indices {
        Some(indices) => discharges_impl(
            indices.iter().map(|&i| &plans[i]),
            object_id,
            draw_module_index,
            source_template_name,
            draw_model,
        ),
        None => discharges_impl(
            plans.iter(),
            object_id,
            draw_module_index,
            source_template_name,
            draw_model,
        ),
    }
}

fn discharges_impl<'a>(
    iter: impl Iterator<Item = &'a crate::presentation_frame::FrozenWeaponVisualDispatchPlan>,
    object_id: crate::game_logic::ObjectId,
    draw_module_index: u32,
    source_template_name: &str,
    draw_model: &crate::assets::AuthoredDrawModel,
) -> (
    Vec<(u8, u8, u64)>,
    Option<crate::presentation_frame::FrozenWeaponVisualImpulse>,
) {
    let mut discharges = Vec::new();
    let mut impulse = None;
    for plan in iter {
        if !plan.is_valid() || plan.discharge.source != object_id {
            continue;
        }
        let Some(target_index) = plan
            .targets
            .iter()
            .position(|target| target.state.draw_module_index == draw_module_index)
        else {
            continue;
        };
        let target = &plan.targets[target_index];
        let current = crate::presentation_frame::FrozenWeaponVisualDrawState {
            draw_module_index,
            source_template_name: source_template_name.to_string(),
            model_key: draw_model.model_key.clone(),
            selected_condition_state_index: draw_model.selected_condition_state_index,
            draw_state_revision: target.state.draw_state_revision,
        };
        let delivery = plan.delivery_for_target(
            target_index,
            &crate::presentation_frame::FrozenWeaponVisualDeliveryContext {
                world_epoch: plan.discharge.world_epoch,
                source: object_id,
                source_object_generation: plan.discharge.source_object_generation,
                current_draw_state: &current,
                will_draw_this_frame: true,
            },
        );
        match delivery {
            crate::presentation_frame::FrozenWeaponVisualDelivery::Deliver => {
                if target.starts_recoil_or_muzzle {
                    discharges.push((
                        plan.discharge.weapon_slot,
                        plan.discharge.fired_barrel,
                        plan.discharge.sequence,
                    ));
                }
                if impulse.is_none() && plan.impulse.recoil_amount != 0.0 {
                    impulse = Some(plan.impulse);
                }
            }
            crate::presentation_frame::FrozenWeaponVisualDelivery::DiscardStateMismatch => {}
            crate::presentation_frame::FrozenWeaponVisualDelivery::RetainUntilVisible
            | crate::presentation_frame::FrozenWeaponVisualDelivery::NotTargeted => {}
        }
    }
    (discharges, impulse)
}

fn discard_unvisualizable_discharges(
    visual_state: &mut ObjectVisualState,
    discharges: &[(u8, u8, u64)],
) {
    for &(_weapon_slot, _fired_barrel, sequence) in discharges {
        if sequence > visual_state.last_seen_weapon_discharge_sequence {
            visual_state.last_seen_weapon_discharge_sequence = sequence;
        }
    }
}

pub(super) fn start_weapon_barrel_recoil(
    state: &mut ObjectVisualState,
    topology: &crate::assets::W3dWeaponBarrelTopology,
    kinematics: &crate::assets::AuthoredDrawRecoilKinematics,
    slot: u8,
    barrel: u8,
) {
    if !kinematics.is_visual_usable() {
        return;
    }
    let Some(binding) = topology
        .slot(slot)
        .and_then(|barrels| barrels.get(usize::from(barrel)))
    else {
        return;
    };
    if !binding.has_recoil_or_muzzle() {
        return;
    }
    if !recoil_slots_match_topology(&state.recoil_slots, topology) {
        state.recoil_slots = recoil_layout_for_topology(topology);
    }
    let recoil = &mut state.recoil_slots[usize::from(slot)][usize::from(barrel)];
    recoil.start(kinematics.initial_recoil_per_logic_frame());
}

fn evolve_recoil_and_build_controls(
    visual_state: &mut ObjectVisualState,
    topology: &crate::assets::W3dWeaponBarrelTopology,
    kinematics: &crate::assets::AuthoredDrawRecoilKinematics,
    discharges: &[(u8, u8, u64)],
) -> Vec<crate::assets::W3dWeaponVisualControl> {
    if !recoil_slots_match_topology(&visual_state.recoil_slots, topology) {
        visual_state.recoil_slots = recoil_layout_for_topology(topology);
    }

    let usable_kinematics = kinematics.is_visual_usable();
    for &(weapon_slot, fired_barrel, sequence) in discharges {
        if sequence == 0 || sequence <= visual_state.last_seen_weapon_discharge_sequence {
            continue;
        }
        start_weapon_barrel_recoil(
            visual_state,
            topology,
            kinematics,
            weapon_slot,
            fired_barrel,
        );
        visual_state.last_seen_weapon_discharge_sequence = sequence;
    }

    let damping = kinematics.recoil_damping();
    let max_shift = kinematics.max_recoil_distance();
    let settle = kinematics.recoil_settle_per_logic_frame();
    let mut controls = Vec::new();
    for (slot_index, barrels) in topology.slots.iter().enumerate() {
        for (barrel, recoil) in barrels
            .iter()
            .zip(visual_state.recoil_slots[slot_index].iter_mut())
        {
            let muzzle_flash_visible = recoil.muzzle_visible();
            recoil.advance(
                barrel.recoil_pivot_index.is_some() && usable_kinematics,
                damping,
                max_shift,
                settle,
            );
            controls.push(crate::assets::W3dWeaponVisualControl {
                recoil_pivot_index: barrel.recoil_pivot_index,
                recoil_shift: recoil.shift,
                muzzle_flash_pivot_index: barrel.muzzle_flash_pivot_index,
                muzzle_flash_visible,
            });
        }
    }
    controls
}

fn hidden_muzzle_controls_for_topology(
    topology: Option<&crate::assets::W3dWeaponBarrelTopology>,
) -> Vec<crate::assets::W3dWeaponVisualControl> {
    let Some(topology) = topology else {
        return Vec::new();
    };
    let mut controls = Vec::new();
    for barrels in &topology.slots {
        for barrel in barrels {
            if barrel.muzzle_flash_pivot_index.is_some() {
                controls.push(crate::assets::W3dWeaponVisualControl {
                    recoil_pivot_index: None,
                    recoil_shift: 0.0,
                    muzzle_flash_pivot_index: barrel.muzzle_flash_pivot_index,
                    muzzle_flash_visible: false,
                });
            }
        }
    }
    controls
}

fn recoil_controls_for_topology(
    visual_state: &mut ObjectVisualState,
    topology: Option<&crate::assets::W3dWeaponBarrelTopology>,
    kinematics: &crate::assets::AuthoredDrawRecoilKinematics,
    discharges: &[(u8, u8, u64)],
) -> Vec<crate::assets::W3dWeaponVisualControl> {
    let Some(topology) = topology else {
        discard_unvisualizable_discharges(visual_state, discharges);
        return Vec::new();
    };
    if topology_has_visual_recoil(topology) && !kinematics.is_visual_usable() {
        // Retain the concrete slot layout only as an idle baseline.  Bad
        // parsed kinematics must not move a bone or briefly reveal a muzzle,
        // and idle muzzle-flash meshes must still stay explicitly hidden.
        visual_state.recoil_slots = recoil_layout_for_topology(topology);
        discard_unvisualizable_discharges(visual_state, discharges);
        return hidden_muzzle_controls_for_topology(Some(topology));
    }
    evolve_recoil_and_build_controls(visual_state, topology, kinematics, discharges)
}

/// C++ `setPauseAnimation(!getDrawable()->getShouldAnimate(m_animationsRequirePower))`.
fn should_animate_for_presentation(
    object: Option<&crate::presentation_frame::RenderableObject>,
    consider_power: bool,
) -> bool {
    let Some(object) = object else {
        return true;
    };
    generals_presentation::draw::DrawAnimationStatus {
        script_underpowered: object.disabled_script_underpowered,
        disabled: object.disabled,
        produced_at_helipad: object.produced_at_helipad,
        control_disabled: object.disabled_hacked
            || object.disabled_paralyzed
            || object.disabled_emp
            || object.disabled_subdued
            || object.disabled_unmanned,
        underpowered: object.disabled_underpowered,
    }
    .should_animate(consider_power)
}

impl RenderPipeline {
    /// Resolve an exact frozen Draw HAnim without collection-time archive I/O.
    /// Local data is immediately usable; an external companion must already
    /// have been loaded into AssetManager's exact identity/hierarchy cache.
    pub(super) fn cached_draw_animation_binding(
        application_assets: Option<&Mutex<crate::assets::AssetManager>>,
        model: &crate::assets::W3DModel,
        identity: &str,
    ) -> Option<crate::assets::W3dAnimationBinding> {
        if let Some(local) = model.local_animation_binding_for_draw_identity(identity) {
            return Some(local);
        }
        let asset_manager = application_assets?.lock().ok()?;
        asset_manager.cached_w3d_draw_animation_binding(model, identity)
    }

    /// Capture only exact initialized per-Draw state in deterministic order.
    ///
    /// This is deliberately available without a `GraphicsSystem`: state has
    /// already passed fresh W3D validation during collection, and SaveFile
    /// capture must not open archives or touch live GameLogic.
    pub fn capture_client_drawable_snapshot(
        &self,
        visual_world: &gamelogic::helpers::ClientVisualHandle,
    ) -> ClientDrawableWorldSnapshot {
        let mut drawables = self
            .native_draw_world
            .drawable_visual_states
            .iter()
            .filter_map(|(&(object_id, draw_module_index), state)| {
                snapshot_from_visual_state(object_id.actor_id()?, draw_module_index, state)
            })
            .collect::<Vec<_>>();
        for (id, state) in visual_world.snapshot_objectless_drawables() {
            let template = state.template_name.trim();
            if id == 0 || template.is_empty() {
                continue;
            }
            drawables.push(ClientDrawableStateSnapshot {
                object_id: 0,
                draw_module_index: id,
                source_template_name: template.to_string(),
                model_key: template.to_string(),
                selected_condition_state_index: 0,
                animation: None,
                last_seen_weapon_discharge_sequence: 0,
                recoil_slots: std::array::from_fn(|_| Vec::new()),
            });
        }
        drawables.sort_by_key(|state| (state.object_id, state.draw_module_index));
        ClientDrawableWorldSnapshot { drawables }
    }

    /// Stage a renderer-owned v4 Drawable restore after the host has
    /// successfully installed and seeded a new logical world.  Replacing the
    /// pending payload is intentional: a later successful restore supersedes
    /// an earlier one, and an empty payload explicitly clears it.
    pub fn queue_client_drawable_restore(&mut self, snapshot: ClientDrawableWorldSnapshot) {
        let mut seen = HashSet::new();
        let drawables = snapshot
            .drawables
            .into_iter()
            .filter(|saved| {
                saved.has_stable_source_identity()
                    && saved.has_finite_visual_values()
                    && seen.insert((saved.object_id, saved.draw_module_index))
            })
            .collect::<Vec<_>>();
        self.native_draw_world.pending_client_drawable_restore =
            (!drawables.is_empty()).then_some(ClientDrawableWorldSnapshot { drawables });
        self.native_draw_world
            .pending_client_drawable_imports
            .clear();
    }

    /// Convert a staged payload to source-identity candidates against one full
    /// frozen frame.  This performs no model/archive I/O; collection removes a
    /// candidate before normal loading, so a missing model cannot retry an old
    /// saved visual state indefinitely.
    pub(super) fn prepare_pending_client_drawable_restore_for_frame(
        &mut self,
        frame: &crate::presentation_frame::PresentationFrame,
    ) {
        prepare_client_drawable_restore_for_collection(
            &mut self.native_draw_world.pending_client_drawable_restore,
            &mut self.native_draw_world.pending_client_drawable_imports,
            frame,
        );
    }

    /// C++ `isAnimationComplete` (W3DModelDraw.cpp:1931-1940) returns true
    /// whenever no clip is playing, so a selected TransitionState whose
    /// animation is absent or whose HAnim binding/metadata is unresolved
    /// completes immediately instead of freezing the unit mid-transition.
    #[inline]
    fn notify_unplayable_transition_complete(
        playback_by_module: &mut HashMap<
            crate::assets::LiveDrawPlaybackKey,
            crate::assets::LiveDrawPlayback,
        >,
        completion_target: Option<&crate::assets::LiveDrawAnimationCompletionTarget>,
        draw_model: &crate::assets::AuthoredDrawModel,
    ) {
        if draw_model.is_transition {
            if let Some(target) = completion_target {
                if let Some(playback) = playback_by_module.get_mut(&target.playback_key()) {
                    playback.animation_complete = true;
                }
            }
        }
    }

    /// Advance one source-selected `W3DModelDraw` animation while owning the
    /// unified visual cache.  `pending_restore` was removed before the normal
    /// model load for this `(Object, Draw-module)`, so no unavailable asset can
    /// retain an old saved state for a later retry.
    pub(super) fn advance_authored_draw_animation(
        &mut self,
        object_id: crate::game_logic::ObjectId,
        animation_object: Option<&crate::presentation_frame::RenderableObject>,
        draw_module_index: u32,
        model: &crate::assets::W3DModel,
        source_template_name: &str,
        draw_model: &crate::assets::AuthoredDrawModel,
        completion_target: Option<&crate::assets::LiveDrawAnimationCompletionTarget>,
        pending_restore: Option<ClientDrawableStateSnapshot>,
        visual_plans: &[crate::presentation_frame::FrozenWeaponVisualDispatchPlan],
        visual_plan_indices: Option<&[usize]>,
        frame_binding_cache: &mut FrameAnimationBindingCache,
        frame_topology_cache: &mut FrameWeaponTopologyCache,
    ) -> (
        Option<crate::assets::W3dAnimationBinding>,
        f32,
        Vec<crate::assets::W3dWeaponVisualControl>,
    ) {
        let Some(identity) =
            frozen_visual_identity_for_draw_model(source_template_name, draw_model)
        else {
            Self::notify_unplayable_transition_complete(
                &mut self.native_draw_world.live_draw_playback,
                completion_target,
                draw_model,
            );
            return (None, 0.0, Vec::new());
        };
        retain_fire_starts_from_plan_indices(
            &mut self.native_draw_world.drawable_visual_states,
            visual_plans,
            visual_plan_indices,
        );
        let key = (NativeDrawOwnerId::Actor(object_id.0), draw_module_index);
        let state = self
            .native_draw_world
            .drawable_visual_states
            .entry(key)
            .or_default();
        if state.identity.as_ref() != Some(&identity) {
            let animation_paused = state.animation_paused;
            let animation_resume_mode = state.animation_resume_mode.clone();
            let first_bind = state.identity.is_none();
            let retained_recoil = first_bind.then(|| state.recoil_slots.clone());
            let retained_sequence = first_bind.then_some(state.last_seen_weapon_discharge_sequence);
            let retained_animation = if identity.animation.is_none()
                && matches!(&state.installed_draw_pose,super::installed_draw_pose::InstalledDrawObject::Ready(pose) if pose.can_reuse_for(model,draw_model))
            {
                state.animation.take()
            } else {
                None
            };
            let installed_draw_pose = std::mem::take(&mut state.installed_draw_pose);
            let native_source_template = std::mem::take(&mut state.native_source_template);
            let native_instance_scale = state.native_instance_scale;
            let native_condition_supported = state.native_condition_supported;
            let native_condition_bits = state.native_condition_bits;
            let native_pending_condition = state.native_pending_condition.take();
            let native_selected_condition = state.native_selected_condition.take();
            let native_drawable_transform = state.native_drawable_transform;
            let native_transform_revision = state.native_transform_revision;
            let native_host_identity = state.native_host_identity.clone();
            #[cfg(feature = "game_client")]
            let native_client_binding = state.native_client_binding;
            #[cfg(feature = "game_client")]
            let native_supply_draw = state.native_supply_draw;
            #[cfg(feature = "game_client")]
            let supply_bones = state.supply_bones.take();
            *state = ObjectVisualState {
                animation: retained_animation,
                installed_draw_pose,
                native_source_template,
                native_instance_scale,
                native_condition_supported,
                native_condition_bits,
                native_pending_condition,
                native_selected_condition,
                native_drawable_transform,
                native_transform_revision,
                native_host_identity,
                #[cfg(feature = "game_client")]
                native_client_binding,
                #[cfg(feature = "game_client")]
                native_supply_draw,
                #[cfg(feature = "game_client")]
                supply_bones,
                identity: Some(identity.clone()),
                animation_paused,
                animation_resume_mode,
                ..Default::default()
            };
            if let Some(recoil_slots) = retained_recoil {
                state.recoil_slots = recoil_slots;
            }
            if let Some(sequence) = retained_sequence {
                state.last_seen_weapon_discharge_sequence = sequence;
            }
        }
        let (discharges, loco_impulse) = discharges_from_valid_plan_indices(
            visual_plans,
            object_id,
            draw_module_index,
            source_template_name,
            draw_model,
            visual_plan_indices,
        );
        if let Some(impulse) = loco_impulse {
            state.loco_acceleration_pitch_rate += impulse.loco_pitch_delta();
            state.loco_acceleration_roll_rate += impulse.loco_roll_delta();
        }
        let discharges = discharges.as_slice();

        if let Some(saved) = pending_restore {
            if let Some(restored) = restore::restore_client_drawable_state(
                self.forward_pass.application_assets.as_deref(),
                state,
                &identity,
                model,
                draw_model,
                &saved,
                self.animation_sync_ms,
            ) {
                if restored.binding.is_none() {
                    Self::notify_unplayable_transition_complete(
                        &mut self.native_draw_world.live_draw_playback,
                        completion_target,
                        draw_model,
                    );
                }
                let topology = cached_frame_weapon_topology(
                        frame_topology_cache,
                        model,
                        &draw_model.weapon_bone_bindings,
                    );
                let controls = recoil_controls_for_topology(
                    state,
                    topology.as_deref(),
                    &draw_model.recoil_kinematics,
                    &discharges,
                );
                return (restored.binding, restored.frame, controls);
            }
            restore::reject_client_drawable_restore(state);
            discard_unvisualizable_discharges(state, &discharges);
            Self::notify_unplayable_transition_complete(
                &mut self.native_draw_world.live_draw_playback,
                completion_target,
                draw_model,
            );
            return (None, 0., Vec::new());
        }

        if state.force_bind_pose {
            let topology = cached_frame_weapon_topology(
                    frame_topology_cache,
                    model,
                    &draw_model.weapon_bone_bindings,
                );
            let controls = recoil_controls_for_topology(
                state,
                topology.as_deref(),
                &draw_model.recoil_kinematics,
                &discharges,
            );
            return (None, 0.0, controls);
        }
        let Some(expected) = identity.animation.as_ref() else {
            let should_animate = should_animate_for_presentation(
                animation_object,
                draw_model.animations_require_power.get(),
            );
            if let Some((binding, frame)) =
                state.advance_retained_motion_at_draw(self.animation_sync_ms, should_animate)
            {
                let topology = cached_frame_weapon_topology(
                        frame_topology_cache,
                        model,
                        &draw_model.weapon_bone_bindings,
                    );
                let controls = recoil_controls_for_topology(
                    state,
                    topology.as_deref(),
                    &draw_model.recoil_kinematics,
                    &discharges,
                );
                return (Some(binding), frame, controls);
            }
            state.animation = None;
            let topology = cached_frame_weapon_topology(
                    frame_topology_cache,
                    model,
                    &draw_model.weapon_bone_bindings,
                );
            let controls = recoil_controls_for_topology(
                state,
                topology.as_deref(),
                &draw_model.recoil_kinematics,
                &discharges,
            );
            Self::notify_unplayable_transition_complete(
                &mut self.native_draw_world.live_draw_playback,
                completion_target,
                draw_model,
            );
            return (None, 0.0, controls);
        };
        let cache_model_key = model as *const crate::assets::W3DModel as usize;
        let pre_cached_binding = frame_binding_cache
            .get(&cache_model_key)
            .and_then(|inner| inner.get(expected.hierarchy_animation.as_str()))
            .cloned();
        let binding_was_cached = pre_cached_binding.is_some();
        let animation_binding = match pre_cached_binding.or_else(|| {
            Self::cached_draw_animation_binding(
                self.forward_pass.application_assets.as_deref(),
                model,
                expected.hierarchy_animation.as_str(),
            )
        }) {
            Some(binding) => binding,
            None => {
                // On a first-ever miss (e.g. a multi-clip running variant not
                // warmed by index-0 prewarm or a newly spawned unit's DYING
                // clip), load once from the mounted archive and memoize so
                // units never pop into raw bind pose with detached bones.
                if let Some(assets) = self.forward_pass.application_assets.as_ref()
                    && let Ok(mut guard) = assets.lock()
                {
                    let canonical = crate::assets::mesh_asset_resolve::canonical_model_key(
                        &draw_model.model_key,
                    );
                    guard.try_load_w3d_companion_for_cached_geometry(
                        &canonical,
                        expected.hierarchy_animation.as_str(),
                    );
                }
                match Self::cached_draw_animation_binding(
                    self.forward_pass.application_assets.as_deref(),
                    model,
                    expected.hierarchy_animation.as_str(),
                ) {
                    Some(binding) => binding,
                    None => {
                        discard_unvisualizable_discharges(state, &discharges);
                        let topology = cached_frame_weapon_topology(
                            frame_topology_cache,
                            model,
                            &draw_model.weapon_bone_bindings,
                        );
                        Self::notify_unplayable_transition_complete(
                            &mut self.native_draw_world.live_draw_playback,
                            completion_target,
                            draw_model,
                        );
                        return (
                            None,
                            0.0,
                            hidden_muzzle_controls_for_topology(topology.as_deref()),
                        );
                    }
                }
            }
        };
        if !binding_was_cached {
            frame_binding_cache
                .entry(cache_model_key)
                .or_default()
                .insert(expected.hierarchy_animation.clone(), animation_binding.clone());
        }
        let Some((num_frames, frame_rate)) = model.animation_binding_metadata(&animation_binding)
        else {
            discard_unvisualizable_discharges(state, &discharges);
            let topology = cached_frame_weapon_topology(
                    frame_topology_cache,
                    model,
                    &draw_model.weapon_bone_bindings,
                );
            Self::notify_unplayable_transition_complete(
                &mut self.native_draw_world.live_draw_playback,
                completion_target,
                draw_model,
            );
            return (
                None,
                0.0,
                hidden_muzzle_controls_for_topology(topology.as_deref()),
            );
        };
        let animation_binding_key = animation_binding.state_key();
        let reset_animation = state.animation.as_ref().is_none_or(|animation| {
            animation.animation_binding_key.as_ref() != Some(&animation_binding_key)
                || !animation
                    .animation_identity
                    .eq_ignore_ascii_case(expected.hierarchy_animation.as_str())
                || animation.mode != draw_model.animation_mode
        });
        if reset_animation {
            let start_frame = locomotion_start_frame(
                draw_model,
                num_frames,
                object_id.0,
                animation_object.is_some_and(|o| {
                    o.stride_from_speed
                        && o.moving
                        && matches!(
                            o.object_type,
                            crate::presentation_frame::PresentationObjectType::Infantry
                        )
                }) && super::stride_fallback::is_walk_clip(&expected.hierarchy_animation),
            );
            if let super::installed_draw_pose::InstalledDrawObject::Ready(pose) =
                &mut state.installed_draw_pose
            {
                // Set_Animation changes the hierarchy even when a real state
                // and its transition use the same clip with different starts.
                pose.hierarchy_valid = false;
            }
            state.animation = Some(ObjectAnimationState {
                animation_binding_key: Some(animation_binding_key),
                animation_identity: expected.hierarchy_animation.clone(),
                current_frame: start_frame,
                frame_rate: frame_rate as f32,
                num_frames,
                mode: draw_model.animation_mode.clone(),
                last_sync_ms: self.animation_sync_ms,
                previous_frame: start_frame,
                frame_rate_multiplier: deterministic_authored_animation_rate(draw_model)
                    .unwrap_or(1.),
                direction: ObjectAnimationState::initial_direction(&draw_model.animation_mode),
                playback_mode: draw_model.animation_mode.clone(),
            });
        }
        let should_animate = should_animate_for_presentation(
            animation_object,
            draw_model.animations_require_power.get(),
        );
        // setPauseAnimation reads stored Frame, then Set_Animation resets its
        // Sync baseline; only a preceding actual bone query samples old time.
        state.install_animation_pause(!should_animate, self.animation_sync_ms);
        let animation = state
            .animation
            .as_mut()
            .expect("initialized animation state");
        if let Some(multiplier) = super::stride_fallback::walk_cadence_multiplier(
            draw_model,
            &animation.animation_identity,
            animation.num_frames,
            animation.frame_rate,
            animation_object,
        ) {
            animation.set_frame_rate_multiplier(multiplier);
        }
        match &animation.playback_mode {
            crate::assets::AuthoredDrawAnimationMode::Once
                if animation.num_frames > 0
                    && animation.current_frame
                        == (animation.num_frames.saturating_sub(1) as f32) =>
            {
                Self::notify_unplayable_transition_complete(
                    &mut self.native_draw_world.live_draw_playback,
                    completion_target,
                    draw_model,
                );
            }
            crate::assets::AuthoredDrawAnimationMode::OnceBackwards
                if animation.current_frame == 0.0 =>
            {
                Self::notify_unplayable_transition_complete(
                    &mut self.native_draw_world.live_draw_playback,
                    completion_target,
                    draw_model,
                );
            }
            _ => {}
        }
        let current_frame = animation.current_frame;
        let topology =
            cached_frame_weapon_topology(
                frame_topology_cache,
                model,
                &draw_model.weapon_bone_bindings,
            );
        let controls = recoil_controls_for_topology(
            state,
            topology.as_deref(),
            &draw_model.recoil_kinematics,
            &discharges,
        );
        (Some(animation_binding), current_frame, controls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recoil_and_muzzle_follow_original_draws_across_snapshot_restore() {
        use crate::assets::{
            AuthoredDrawRecoilKinematics, W3dWeaponBarrelBinding, W3dWeaponBarrelTopology,
        };
        use crate::save_load::snapshot::ClientDrawableRecoilPhase::{Idle, RecoilStart, Settle};

        let topology = W3dWeaponBarrelTopology {
            slots: [
                vec![
                    W3dWeaponBarrelBinding {
                        recoil_pivot_index: Some(1),
                        muzzle_flash_pivot_index: Some(2),
                        ..Default::default()
                    },
                    W3dWeaponBarrelBinding {
                        muzzle_flash_pivot_index: Some(3),
                        ..Default::default()
                    },
                ],
                Vec::new(),
                Vec::new(),
            ],
        };
        let kinematics = AuthoredDrawRecoilKinematics::default();
        let identity = FrozenVisualDrawIdentity {
            source_template_name: "TwoBarrels".into(),
            model_key: "TwoBarrels".into(),
            selected_condition_state_index: 0,
            animation: None,
        };
        let mut live = ObjectVisualState {
            identity: Some(identity.clone()),
            ..Default::default()
        };
        start_weapon_barrel_recoil(&mut live, &topology, &kinematics, 0, 0);
        start_weapon_barrel_recoil(&mut live, &topology, &kinematics, 0, 1);
        let draw = |state: &mut ObjectVisualState| {
            recoil_controls_for_topology(state, Some(&topology), &kinematics, &[])
        };

        let first = draw(&mut live);
        assert!(first[0].muzzle_flash_visible && first[1].muzzle_flash_visible);
        assert_eq!(first[0].recoil_shift, 2.0);
        assert_eq!(live.recoil_slots[0][0].phase, RecoilStart);
        assert_eq!(live.recoil_slots[0][1].phase, Idle);
        assert_eq!(live.recoil_slots[0][1].recoil_rate, 2.0);

        let saved = snapshot_from_visual_state(7, 0, &live).unwrap();
        let bytes = generals_save::codec::encode(&saved).unwrap();
        let decoded: ClientDrawableStateSnapshot =
            generals_save::codec::decode_exact(&bytes).unwrap();
        let mut restored = ObjectVisualState {
            identity: Some(identity),
            recoil_slots: restored_recoil_slots_for_topology(&decoded, &topology, &kinematics)
                .unwrap(),
            ..Default::default()
        };
        assert_eq!(restored.recoil_slots, live.recoil_slots);

        for (visible, phase, shift) in [
            (true, RecoilStart, 2.8),
            (true, Settle, 3.0),
            (false, Settle, 2.935),
        ] {
            let actual = draw(&mut live);
            assert_eq!(actual, draw(&mut restored));
            assert_eq!(restored.recoil_slots, live.recoil_slots);
            assert_eq!(actual[0].muzzle_flash_visible, visible);
            assert!(!actual[1].muzzle_flash_visible);
            assert_eq!(restored.recoil_slots[0][0].phase, phase);
            assert!((actual[0].recoil_shift - shift).abs() < 0.000_01);
        }
        // Recoil rate remains stored after the barrel settles to idle.
        for _ in 0..60 {
            draw(&mut restored);
        }
        assert_eq!(restored.recoil_slots[0][0].phase, Idle);
        assert!(restored.recoil_slots[0][0].recoil_rate > 0.0);
        let idle = snapshot_from_visual_state(7, 0, &restored).unwrap();
        assert_eq!(
            restored_recoil_slots_for_topology(&idle, &topology, &kinematics).unwrap(),
            restored.recoil_slots,
        );
    }

    #[test]
    fn receiving_scaffold_keeps_empty_state_through_forward_and_reverse_clips() {
        use crate::assets::{AuthoredDrawAnimationMode as Mode, LiveDrawPlaybackIdentity};
        use std::sync::Arc;

        let authored = r#"
Object Scaffold
 Draw = W3DModelDraw Scaffold
  DefaultConditionState
   Model = None
   TransitionKey = DOWN
  End
  ConditionState = PARTIALLY_CONSTRUCTED
   Model = Scaffold
   Animation = ScaffoldScaffold.ScaffoldScaffold
   AnimationMode = MANUAL
   Flags = START_FRAME_LAST
   TransitionKey = UP
   ParticleSysBone = Smoke01 BuildUpSmoke
  End
  TransitionState = DOWN UP
   Model = Scaffold
   Animation = ScaffoldScaffold.ScaffoldScaffold
   AnimationMode = ONCE
   AnimationSpeedFactorRange = 1.0 1.0
   Flags = START_FRAME_FIRST
  End
  TransitionState = UP DOWN
   Model = Scaffold
   Animation = ScaffoldScaffold.ScaffoldScaffold
   AnimationMode = ONCE_BACKWARDS
   AnimationSpeedFactorRange = 2.0 2.0
   Flags = START_FRAME_LAST
  End
 End
End
"#;
        let mut parser = crate::assets::IniParser::new();
        parser.parse_ini_content(authored, "scaffold.ini").unwrap();
        let definition = parser.get_definition("Scaffold").unwrap();
        let mut template = crate::game_logic::ThingTemplate::new("Scaffold");
        template.set_authored_draw_models(None, &definition.draw_modules);
        let receiving = template.receiving_draw_models().unwrap();

        let world = Arc::new(());
        let identity = LiveDrawPlaybackIdentity::new(Arc::clone(&world), Arc::new(()), 1, 7, 1);
        let key = identity.playback_key(0);
        let mut playback = std::collections::HashMap::new();
        let partially =
            1u128 << crate::game_logic::host_enum_table_residual::partially_constructed_model_bit();

        let absent = receiving
            .apply_live_draw_transition_playback(0, &identity, &mut playback)
            .unwrap();
        assert!(absent.is_empty());
        assert_eq!(playback[&key].current_index, 0);
        assert!(Arc::ptr_eq(&absent, &receiving.select(0)));
        let forward = receiving
            .apply_live_draw_transition_playback(partially, &identity, &mut playback)
            .unwrap();
        assert_eq!(forward[0].animation_mode, Mode::Once);
        assert_eq!(playback[&key].next_index, Some(1));
        assert_eq!(authored_animation_start_frame(&forward[0], 4), 0.0);

        let pending = receiving
            .apply_live_draw_transition_playback(partially, &identity, &mut playback)
            .unwrap();
        assert_eq!(
            pending, forward,
            "repeating the request must not install the destination"
        );
        playback.get_mut(&key).unwrap().animation_complete = true;
        let active = receiving
            .apply_live_draw_transition_playback(partially, &identity, &mut playback)
            .unwrap();
        assert_eq!(active[0].animation_mode, Mode::Manual);
        assert!(Arc::ptr_eq(&active, &receiving.select(partially)));
        assert_eq!(playback[&key].next_index, None);
        assert_eq!(authored_animation_start_frame(&active[0], 4), 3.0);

        let reverse = receiving
            .apply_live_draw_transition_playback(0, &identity, &mut playback)
            .unwrap();
        assert_eq!(reverse[0].animation_mode, Mode::OnceBackwards);
        assert_eq!(
            deterministic_authored_animation_rate(&reverse[0]),
            Some(2.0)
        );
        assert_eq!(playback[&key].next_index, Some(0));
        playback.get_mut(&key).unwrap().animation_complete = true;
        let retired = receiving
            .apply_live_draw_transition_playback(0, &identity, &mut playback)
            .unwrap();
        assert!(Arc::ptr_eq(&retired, &absent));
        assert_eq!(playback[&key].current_index, 0);
        assert_eq!(playback[&key].next_index, None);

        let reborn = LiveDrawPlaybackIdentity::new(world, Arc::new(()), 2, 7, 1);
        let fresh = receiving
            .apply_live_draw_transition_playback(0, &reborn, &mut playback)
            .unwrap();
        assert!(Arc::ptr_eq(&fresh, &absent));
        assert_eq!(playback[&reborn.playback_key(0)].current_index, 0);
        assert_ne!(reborn.playback_key(0), key);
    }

    #[test]
    fn movement_synced_animation_scales_with_ground_speed_and_staggers_random_start() {
        let mut draw = crate::assets::AuthoredDrawModel {
            animations: vec![crate::assets::AuthoredDrawAnimation {
                name: "UIRGrd_SKL.UIRGrd_RNA".into(),
                distance_covered_token: Some("15".into()),
                is_idle: false,
            }],
            flags: 1 << 0, // RANDOMSTART
            ..Default::default()
        };
        // Staggered start frames across distinct object IDs.
        let s1 = authored_animation_start_frame_for_object(&draw, 20, 51);
        let s2 = authored_animation_start_frame_for_object(&draw, 20, 52);
        assert_ne!(s1, s2);
        assert!((0.0..20.0).contains(&s1));
        assert!((0.0..20.0).contains(&s2));

        // Stopped unit does not moonwalk in place.
        assert_eq!(
            movement_synced_animation_multiplier_for_speed(
                &draw,
                "UIRGrd_SKL.UIRGrd_RNA",
                20,
                30.0,
                0.0,
            ),
            Some(0.0)
        );
        // Full walk speed 20 u/s with DistanceCovered = 15, natural duration = 20/30 s:
        // multiplier = (20/30) * (20/15) = 8/9 ≈ 0.8889.
        let full = movement_synced_animation_multiplier_for_speed(
            &draw,
            "UIRGrd_SKL.UIRGrd_RNA",
            20,
            30.0,
            20.0,
        )
        .unwrap();
        assert!((full - (8.0 / 9.0)).abs() < 1e-4, "got {full}");

        // Slow cornering speed 5 u/s scales down 4x cleanly.
        let slow = movement_synced_animation_multiplier_for_speed(
            &draw,
            "UIRGrd_SKL.UIRGrd_RNA",
            20,
            30.0,
            5.0,
        )
        .unwrap();
        assert!((slow - (2.0 / 9.0)).abs() < 1e-4, "got {slow}");

        // Clips without DistanceCovered leave authored multiplier untouched.
        draw.animations[0].distance_covered_token = None;
        assert_eq!(
            movement_synced_animation_multiplier_for_speed(
                &draw,
                "UIRGrd_SKL.UIRGrd_RNA",
                20,
                30.0,
                20.0,
            ),
            None
        );
    }

    #[test]
    fn locomotion_start_frame_staggers_only_enhanced_walk_loops_without_authored_phase() {
        use crate::assets::AuthoredDrawAnimationMode;

        let mut draw = crate::assets::AuthoredDrawModel {
            animation_mode: AuthoredDrawAnimationMode::Loop,
            ..Default::default()
        };
        let first = locomotion_start_frame(&draw, 20, 51, true);
        let second = locomotion_start_frame(&draw, 20, 52, true);
        assert_ne!(first, second);
        assert!((0.0..20.0).contains(&first));
        assert!((0.0..20.0).contains(&second));
        assert_eq!(
            locomotion_start_frame(&draw, 20, 51, false),
            authored_animation_start_frame_for_object(&draw, 20, 51),
            "classic keeps the authored start",
        );

        for flag in [1 << 0, 1 << 1, 1 << 2] {
            draw.flags = flag;
            assert_eq!(
                locomotion_start_frame(&draw, 20, 51, true),
                authored_animation_start_frame_for_object(&draw, 20, 51),
                "explicit authored start flag {flag} wins",
            );
        }

        draw.flags = 0;
        draw.animation_mode = AuthoredDrawAnimationMode::Once;
        assert_eq!(
            locomotion_start_frame(&draw, 20, 51, true),
            authored_animation_start_frame_for_object(&draw, 20, 51),
            "non-loop clips keep the authored start",
        );
        draw.animation_mode = AuthoredDrawAnimationMode::Loop;
        draw.is_transition = true;
        assert_eq!(
            locomotion_start_frame(&draw, 20, 51, true),
            authored_animation_start_frame_for_object(&draw, 20, 51),
            "transitions keep the authored start",
        );
    }

    #[test]
    fn client_drawable_identity_requires_exact_frozen_draw_state() {
        let identity = FrozenVisualDrawIdentity {
            source_template_name: "GLATankScorpion".into(),
            model_key: "UVLiteTank".into(),
            selected_condition_state_index: 7,
            animation: Some(FrozenVisualAnimationIdentity {
                hierarchy_animation: "UVLiteTank.UVLiteTank".into(),
                mode: ClientDrawableAnimationMode::Loop,
            }),
        };
        let mut saved = ClientDrawableStateSnapshot {
            object_id: 12,
            draw_module_index: 3,
            source_template_name: "glatankscorpion".into(),
            model_key: "uvlitetank".into(),
            selected_condition_state_index: 7,
            animation: Some(ClientDrawableAnimationSnapshot {
                hierarchy_animation: "uvlitetank.uvlitetank".into(),
                frame: 2.0,
                mode: ClientDrawableAnimationMode::Loop,
            }),
            ..Default::default()
        };
        assert!(visual_identity_matches_snapshot(&identity, &saved));
        saved.selected_condition_state_index = 8;
        assert!(!visual_identity_matches_snapshot(&identity, &saved));
    }

    #[test]
    fn client_drawable_capture_skips_unresolved_hanim_but_keeps_explicit_bind_pose() {
        let bind_state = ObjectVisualState {
            identity: Some(FrozenVisualDrawIdentity {
                source_template_name: "BindOnly".into(),
                model_key: "BindOnly".into(),
                selected_condition_state_index: 0,
                animation: None,
            }),
            ..Default::default()
        };
        assert!(
            snapshot_from_visual_state(1, 0, &bind_state)
                .expect("explicit source bind pose is durable")
                .animation
                .is_none()
        );

        let unresolved = ObjectVisualState {
            identity: Some(FrozenVisualDrawIdentity {
                source_template_name: "NeedsAnim".into(),
                model_key: "NeedsAnim".into(),
                selected_condition_state_index: 0,
                animation: Some(FrozenVisualAnimationIdentity {
                    hierarchy_animation: "NeedsAnim.Run".into(),
                    mode: ClientDrawableAnimationMode::Loop,
                }),
            }),
            ..Default::default()
        };
        assert!(snapshot_from_visual_state(1, 0, &unresolved).is_none());
    }

    #[test]
    fn culled_module_retains_recoil_start_without_a_queue() {
        let plan = crate::presentation_frame::FrozenWeaponVisualDispatchPlan {
            discharge: crate::presentation_frame::FrozenWeaponVisualDischarge {
                world_epoch: 1,
                source: crate::game_logic::ObjectId(41),
                source_object_generation: 1,
                weapon_slot: 0,
                fired_barrel: 0,
                sequence: 4,
                logic_frame: 10,
            },
            fx_route: crate::presentation_frame::FrozenWeaponVisualFxRoute::BroadcastWithoutFireFx,
            targets: vec![
                crate::presentation_frame::FrozenWeaponVisualDispatchTarget {
                    state: crate::presentation_frame::FrozenWeaponVisualDrawState {
                        draw_module_index: 2,
                        source_template_name: "CullHost".into(),
                        model_key: "CullMesh".into(),
                        selected_condition_state_index: 0,
                        draw_state_revision: 1,
                    },
                    starts_recoil_or_muzzle: true,
                    stops_after_fire_fx: false,
                },
            ],
            fire_fx_falls_back_to_drawable_position: false,
            impulse: crate::presentation_frame::FrozenWeaponVisualImpulse::default(),
        };
        assert!(plan.is_valid());
        let mut states = std::collections::BTreeMap::new();
        retain_fire_starts_from_plans(&mut states, &[plan]);
        let state = states
            .get(&(crate::assets::NativeDrawOwnerId::Actor(41), 2))
            .expect("retained visual state");
        assert_eq!(state.last_seen_weapon_discharge_sequence, 4);
        assert_eq!(
            state.recoil_slots[0][0].phase,
            crate::save_load::snapshot::ClientDrawableRecoilPhase::RecoilStart
        );
    }

    #[test]
    fn frozen_animation_uses_authored_helipad_flag_for_equal_id_worlds() {
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        use crate::game_logic::{GameLogic, Team};
        use crate::presentation_frame::PresentationFrame;

        fn world(kinds: &str) -> (GameLogic, crate::game_logic::ObjectId) {
            let mut world = GameLogic::new();
            admit_fixture_objects(
                &mut world,
                &[FixtureObject::new("AnimationProbe")
                    .kind_of(kinds)
                    .health(100.0)],
            );
            let id = world
                .create_object("AnimationProbe", Team::USA, glam::Vec3::ZERO)
                .expect("admitted vehicle");
            world
                .host_object_mut(id)
                .expect("vehicle")
                .status
                .disabled_emp = true;
            (world, id)
        }

        let (mut helipad, id) = world("VEHICLE PRODUCED_AT_HELIPAD");
        let (mut ordinary, ordinary_id) = world("VEHICLE");
        assert_eq!(id, ordinary_id);
        let helipad_frame = PresentationFrame::try_build_from_logic(&mut helipad, 0).unwrap();
        let ordinary_frame = PresentationFrame::try_build_from_logic(&mut ordinary, 0).unwrap();
        let a = helipad_frame.objects.iter().find(|object| object.id == id);
        let b = ordinary_frame.objects.iter().find(|object| object.id == id);
        assert!(a.is_some() && b.is_some());
        assert!(should_animate_for_presentation(a, true));
        assert!(!should_animate_for_presentation(b, false));

        helipad
            .host_object_mut(id)
            .unwrap()
            .status
            .disabled_underpowered = true;
        let low_power = PresentationFrame::try_build_from_logic(&mut helipad, 0).unwrap();
        let low_power = low_power.objects.iter().find(|object| object.id == id);
        assert!(!should_animate_for_presentation(low_power, true));
        assert!(should_animate_for_presentation(low_power, false));
        assert!(should_animate_for_presentation(a, true));
        assert!(should_animate_for_presentation(None, true));
    }

    #[test]
    fn effective_drawable_visibility_combines_hidden_and_stealth() {
        assert!(generals_presentation::draw::drawable_is_hidden(true, false));
        assert!(generals_presentation::draw::drawable_is_hidden(false, true));
        assert!(!generals_presentation::draw::drawable_is_hidden(
            false, false
        ));
    }
}

#[cfg(test)]
#[path = "drawable_restore_admission_tests.rs"]
mod drawable_restore_admission_tests;

#[path = "drawable_restore.rs"]
mod restore;
