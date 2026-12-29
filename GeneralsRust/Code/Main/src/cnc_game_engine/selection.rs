#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

mod construction;

/// The cycle ID can differ from the selection in retail mode, where a
/// contained idle worker selects and focuses its transport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SelectionCycleTarget {
    cycle_id: ObjectId,
    selection_id: ObjectId,
    focus_position: glam::Vec3,
}

/// C++ `ALLOW_SHRUBBERY_TARGET` / `ALLOW_MINE_TARGET` (`Command.h`).
const CMD_ALLOW_SHRUBBERY_TARGET: u32 = 0x0000_0010;
const CMD_ALLOW_MINE_TARGET: u32 = 0x0000_0800;

/// Live-host analog of leftover `ContextPickProfile` mine/shrubbery/force-attack bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct HostContextPickProfile {
    include_mines: bool,
    include_shrubbery: bool,
    include_force_attackable: bool,
}

/// C++ `getPickTypesForContext` / `getPickTypesForCurrentSelection`
/// (`SelectionInfo.cpp:227-295`). Always `PICK_TYPE_SELECTABLE`; force-attack
/// adds `PICK_TYPE_FORCEATTACKABLE`. An armed GUI command owns the extra
/// mine/shrubbery bits; otherwise force-attack + a `DAMAGE_FLAME` weapon adds
/// shrubbery. Disarm no longer auto-picks mines.
pub(super) fn host_context_pick_profile(
    force_attack_mode: bool,
    armed_gui_command_options: Option<u32>,
    selection_has_flame: bool,
) -> HostContextPickProfile {
    let mut profile = HostContextPickProfile::default();
    if force_attack_mode {
        profile.include_force_attackable = true;
    }
    if let Some(options) = armed_gui_command_options {
        if options & CMD_ALLOW_MINE_TARGET != 0 {
            profile.include_mines = true;
        }
        if options & CMD_ALLOW_SHRUBBERY_TARGET != 0 {
            profile.include_shrubbery = true;
        }
    } else if force_attack_mode && selection_has_flame {
        profile.include_shrubbery = true;
    }
    profile
}

fn presentation_is_mine_pick(o: &crate::presentation_frame::RenderableObject) -> bool {
    use crate::game_logic::KindOf;
    o.explosives.has_mine
        || crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::Mine)
        || crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::DemoTrap)
}

fn presentation_is_shrubbery_pick(o: &crate::presentation_frame::RenderableObject) -> bool {
    crate::presentation_frame::PresentationFrame::object_has_kind(
        o,
        crate::game_logic::KindOf::Shrubbery,
    )
}

fn presentation_is_force_attackable_pick(o: &crate::presentation_frame::RenderableObject) -> bool {
    use crate::game_logic::KindOf;
    o.selection.is_force_attackable
        || crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::ForceAttackable)
}

fn profile_widens_presentation(
    o: &crate::presentation_frame::RenderableObject,
    profile: HostContextPickProfile,
) -> bool {
    (profile.include_mines && presentation_is_mine_pick(o))
        || (profile.include_shrubbery && presentation_is_shrubbery_pick(o))
        || (profile.include_force_attackable && presentation_is_force_attackable_pick(o))
}

fn profile_has_widened_bits(profile: HostContextPickProfile) -> bool {
    profile.include_mines || profile.include_shrubbery || profile.include_force_attackable
}

/// Nearest mine/shrubbery/force-attackable under the cursor when the pick profile widens.
#[cfg(test)]
pub(super) fn pick_widened_context_target(
    frame: &crate::presentation_frame::PresentationFrame,
    position: glam::Vec3,
    player_team: Option<crate::game_logic::Team>,
    base_selection_radius: f32,
    profile: HostContextPickProfile,
) -> Option<ObjectId> {
    if !profile_has_widened_bits(profile) {
        return None;
    }

    let mut best: Option<(ObjectId, f32)> = None;
    for o in &frame.objects {
        if o.destroyed {
            continue;
        }
        if frame.box_pick_hides_non_local(o) {
            continue;
        }
        if !profile_widens_presentation(o, profile) {
            continue;
        }

        let distance = o.position.distance(position);
        let radius = base_selection_radius.max(o.bounds.selection_radius);
        if distance > radius {
            continue;
        }
        if best.is_none_or(|(_, best_d)| distance < best_d) {
            best = Some((o.id, distance));
        }
    }
    best.map(|(id, _)| id)
}

fn pick_widened_context_target_along_ray(
    frame: &crate::presentation_frame::PresentationFrame,
    profile: HostContextPickProfile,
    hit: impl Fn(&crate::presentation_frame::RenderableObject) -> Option<f32>,
) -> Option<ObjectId> {
    if !profile_has_widened_bits(profile) {
        return None;
    }
    let mut best: Option<(ObjectId, f32)> = None;
    for o in &frame.objects {
        if o.destroyed {
            continue;
        }
        if frame.box_pick_hides_non_local(o) {
            continue;
        }
        if !profile_widens_presentation(o, profile) {
            continue;
        }

        let Some(t) = hit(o) else {
            continue;
        };
        if best.is_none_or(|(_, best_t)| t < best_t) {
            best = Some((o.id, t));
        }
    }
    best.map(|(id, _)| id)
}

fn closer_presentation_pick_along_ray(
    frame: &crate::presentation_frame::PresentationFrame,
    hit: impl Fn(&crate::presentation_frame::RenderableObject) -> Option<f32>,
    standard: Option<ObjectId>,
    extra: Option<ObjectId>,
) -> Option<ObjectId> {
    let hit_t = |id: ObjectId| frame.objects.by_id(id).and_then(&hit);
    match (standard, extra) {
        (Some(s), Some(e)) if s != e => {
            let st = hit_t(s).unwrap_or(f32::MAX);
            let et = hit_t(e).unwrap_or(f32::MAX);
            if et < st { Some(e) } else { Some(s) }
        }
        (s, e) => s.or(e),
    }
}

fn project_world_to_screen(
    view_projection: glam::Mat4,
    position: glam::Vec3,
    viewport_width: f32,
    viewport_height: f32,
) -> Option<glam::Vec2> {
    let clip = view_projection * position.extend(1.0);
    if !clip.is_finite() || clip.w <= f32::EPSILON {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if !ndc.is_finite() || !(0.0..=1.0).contains(&ndc.z) {
        return None;
    }
    let screen = glam::Vec2::new(
        (ndc.x + 1.0) * 0.5 * viewport_width,
        (1.0 - ndc.y) * 0.5 * viewport_height,
    );
    screen.is_finite().then_some(screen)
}

#[cfg(feature = "game_client")]
fn opaque_see_thru_chain(
    mut window: Option<std::rc::Rc<std::cell::RefCell<game_client::gui::GameWindow>>>,
) -> Vec<bool> {
    let mut chain = Vec::new();
    while let Some(current) = window {
        let guard = current.borrow();
        chain.push(
            guard
                .get_status()
                .contains(game_client::gui::WindowStatus::SEE_THRU),
        );
        window = guard.get_parent();
    }
    chain
}

/// Mirror `InGameUI::selectNextIdleWorker`: only exactly one currently
/// selected idle worker advances; any empty, multi, or unrelated selection
/// starts from the first worker.
fn select_next_idle_worker_target(
    targets: &[SelectionCycleTarget],
    selected: &[ObjectId],
) -> Option<SelectionCycleTarget> {
    let first = *targets.first()?;
    if selected.len() != 1 {
        return Some(first);
    }

    let selected_worker = selected[0];
    let Some(index) = targets
        .iter()
        .position(|target| target.cycle_id == selected_worker)
    else {
        return Some(first);
    };
    Some(targets[(index + 1) % targets.len()])
}

/// Start at the candidate nearest the current view. After the first jump the
/// camera has moved, so continue in stable ID order to reach every candidate
/// exactly once, even when several of them occupy the same screen position.
fn modern_cycle_target(
    targets: &[SelectionCycleTarget],
    selected: &[ObjectId],
    center: glam::Vec3,
    backwards: bool,
) -> Option<SelectionCycleTarget> {
    if let [id] = selected
        && let Some(i) = targets.iter().position(|t| t.cycle_id == *id)
    {
        let step = if backwards { targets.len() - 1 } else { 1 };
        return Some(targets[(i + step) % targets.len()]);
    }
    let distance = |t: &SelectionCycleTarget| {
        let delta = t.focus_position - center;
        delta.x * delta.x + delta.z * delta.z
    };
    targets.iter().copied().min_by(|a, b| {
        distance(a)
            .total_cmp(&distance(b))
            .then(a.cycle_id.0.cmp(&b.cycle_id.0))
    })
}

/// Inspection may select foreign actors. Neither an old selection nor a
/// recycled ID is sufficient authority for a path edit or a queue refund.
pub(super) fn can_edit_actor(
    world: &GameLogic,
    displayed: Option<&crate::presentation_frame::PresentationFrame>,
    player: u32,
    id: ObjectId,
) -> bool {
    let Some(actor) = world.host_object(id) else { return false };
    if !actor.is_alive() || actor.drawable_is_effectively_hidden() || actor.status.sold {
        return false;
    }
    if let Some(frame) = displayed {
        let Some(shown) = frame.objects.by_id(id) else { return false };
        if frame.local.player_id != player
            || !frame.is_owned_by_local(shown)
            || shown.destroyed
            || shown.construction.sold
            || shown.drawable_hidden
            || shown.visual.draw_playback_identity.as_ref()
                .is_none_or(|birth| *birth != world.live_draw_playback_identity(actor))
        {
            return false;
        }
    }
    actor.owner_player_id == Some(player)
        || (actor.owner_player_id.is_none()
            && world.unique_player_id_for_team(actor.team) == Some(player))
}

fn editable_selection(
    world: &GameLogic,
    displayed: Option<&crate::presentation_frame::PresentationFrame>,
    player: u32,
    mut ids: Vec<ObjectId>,
) -> Vec<ObjectId> {
    if world.isInReplayGame() || world.timing.replay_pending.recorder_owned().is_playback() {
        return Vec::new();
    }
    ids.retain(|&id| can_edit_actor(world, displayed, player, id));
    ids
}

/// A local effect, projectile or hidden passenger must never pull the
/// overview camera away from the force the player can actually select.
pub(super) fn modern_local_focus_target(
    frame: &crate::presentation_frame::PresentationFrame,
    object: &crate::presentation_frame::RenderableObject,
) -> bool {
    frame.is_owned_by_local(object)
        && !object.destroyed
        && !object.drawable_hidden
        && object.position.is_finite()
        && crate::unit_control::UnitControlSystem::presentation_is_selectable(object)
}

/// Shift edits the controllable roster. Looking at another player must never
/// put their units in an order. A missed add leaves the existing group alone.
/// Keep the lead unit and append newcomers in the order the player picked them.
pub(super) fn extend_local_selection(
    frame: &crate::presentation_frame::PresentationFrame,
    current: Vec<ObjectId>,
    additions: Vec<ObjectId>,
) -> Option<Vec<ObjectId>> {
    use crate::presentation_frame::PresentationFrame;

    let selectable = |id: &ObjectId| {
        frame.objects.by_id(*id).is_some_and(|o| modern_local_focus_target(frame, o))
    };
    let mobile = |id: &ObjectId| {
        frame.objects.by_id(*id).is_some_and(PresentationFrame::presentation_is_mass_selectable)
    };
    let mut incoming = additions.into_iter().filter(selectable).peekable();
    incoming.peek()?;
    let mut seen = std::collections::HashSet::new();
    let mut result: Vec<_> = current
        .iter()
        .copied()
        .filter(selectable)
        .chain(incoming)
        .filter(|id| seen.insert(*id))
        .collect();
    // A stray corner of a factory must not change the command palette for
    // an army. Multiple factories can still be grouped for rally orders.
    if result.iter().any(mobile) {
        // Keep deliberately selected construction sites with their builders
        // so Resume Construction can name both the source and target.
        let has_builder = result.iter().any(|id| {
            frame.objects.by_id(*id).is_some_and(super::ui_commands::object_is_construct_builder)
        });
        result.retain(|id| {
            mobile(id) || (has_builder && frame.objects.by_id(*id).is_some_and(|o| o.construction.under_construction))
        });
    }
    (result != current).then_some(result)
}

/// Only a selection gesture can look past a structure. Context orders,
/// placement, hover and command targeting retain their original ray hits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScreenPick {
    Standard,
    ModernSelection,
    Context,
    Hover,
}

fn prefer_mobile_over_structure(
    frame: &crate::presentation_frame::PresentationFrame,
    picked: ObjectId,
    hit: impl Fn(&crate::presentation_frame::RenderableObject) -> Option<f32>,
    blocked: impl Fn(ObjectId) -> bool,
) -> ObjectId {
    if frame.objects.matching(picked, |o| o.is_structure).is_none() {
        return picked;
    }
    frame
        .objects
        .iter()
        .filter(|o| o.is_mobile && !o.is_structure && modern_local_focus_target(frame, o))
        .filter_map(|o| {
            let t = hit(o)?;
            (t.is_finite() && t >= 0.0 && !blocked(o.id)).then_some((t, o.id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)))
        .map_or(picked, |(_, id)| id)
}

/// Modern shortcuts operate on controllable objects, even in a mirror match.
/// Only the selected category participates, so inspecting a building cannot
/// prevent a switch to builders or units.
fn modern_cycle_candidates(
    frame: &crate::presentation_frame::PresentationFrame,
    matches: impl Fn(&crate::presentation_frame::RenderableObject) -> bool,
) -> Vec<SelectionCycleTarget> {
    let mut targets: Vec<_> = frame
        .objects
        .iter()
        .filter(|o| modern_local_focus_target(frame, o) && matches(o))
        .map(|o| SelectionCycleTarget {
            cycle_id: o.id,
            selection_id: o.id,
            focus_position: o.position,
        })
        .collect();
    targets.sort_unstable_by_key(|target| target.cycle_id.0);
    targets.dedup_by_key(|target| target.cycle_id);
    targets
}

/// Combat shortcuts use the actual weapons and roles in the displayed frame.
/// An empty troop carrier becomes a combat unit when its riders can fire.
fn modern_combat_unit(unit: &crate::presentation_frame::RenderableObject) -> bool {
    use crate::presentation_frame::PresentationFrame;

    unit.is_mobile
        && (unit.weapon.present || unit.weapon.set.has_secondary_weapon || unit.weapon.armed)
        && !unit.construction.under_construction
        && !unit.disables.unmanned
        && unit.position.is_finite()
        && !PresentationFrame::is_select_all_disqualified(unit)
        && !PresentationFrame::object_has_kind(unit, KindOf::Worker)
        && !PresentationFrame::object_has_kind(unit, KindOf::Projectile)
}

/// An assigned guard or a unit waiting for its path can be standing still.
/// Both idle shortcuts must leave those orders alone.
fn modern_idle_combat_unit(unit: &crate::presentation_frame::RenderableObject) -> bool {
    modern_combat_unit(unit)
        && unit.orders.ai_state_ordinal == AIState::Idle.to_ordinal()
        && !unit.disables.disabled
        && !unit.motion.parachuting
        && !unit.motion.moving
        && !unit.weapon.attacking
        && unit.orders.move_destination.is_none()
        && unit.orders.attack_target.is_none()
        && unit.orders.guard_target.is_none()
        && unit.orders.guard_position.is_none()
}

/// Both the Modern badge and the cycle command use this predicate. Retail
/// worker cycling also admits harvesters and hackers, which cannot build.
pub(super) fn modern_idle_builder(
    frame: &crate::presentation_frame::PresentationFrame,
    worker: &crate::presentation_frame::RenderableObject,
) -> bool {
    worker.is_mobile
        && worker.occupants.contained_by.is_none()
        && !worker.drawable_hidden
        && worker.position.is_finite()
        && !worker.destroyed
        && !worker.construction.sold
        && !worker.disables.disabled
        && !worker.selection.idle_worker_removed
        && !worker.construction.is_dozer_task_pending
        && !worker.construction.under_construction
        && worker.orders.move_destination.is_none()
        && worker.orders.attack_target.is_none()
        && worker.orders.ai_state_ordinal == 0
        && frame.is_owned_by_local(worker)
        && crate::unit_control::UnitControlSystem::presentation_is_selectable(worker)
        && super::ui_commands::object_is_construct_builder(worker)
}

fn pending_orders<'a>(
    world: Option<&'a GameLogic>,
    plans: &'a super::modern_orders::PlannedOrders,
    player: u32,
) -> impl Iterator<Item = &'a crate::command_system::GameCommand> {
    world.into_iter()
        .flat_map(|world| &world.command_queue)
        .chain(plans.waiting_commands())
        .filter(move |order| order.player_id == player)
}

/// Count the live queue and unissued Shift plans once per query, instead
/// of searching every group's selection again for each builder on screen.
pub(super) fn pending_worker_jobs(
    world: Option<&GameLogic>,
    plans: &super::modern_orders::PlannedOrders,
    player: u32,
) -> game_engine::common::fast_hash::FxHashMap<ObjectId, usize> {
    use crate::command_system::CommandType::*;
    use game_engine::common::fast_hash::{FxHashMap, FxHashSet};
    let mut jobs = FxHashMap::default();
    let mut seen = FxHashSet::default();
    for order in pending_orders(world, plans, player) {
        match order.command_type {
            Stop => {
                for id in &order.selected_units {
                    jobs.remove(id);
                }
            }
            DozerConstruct { .. } | DozerConstructLine { .. } | DozerConstructLineFacing { .. }
            | Repair { .. } | ResumeConstruction { .. } | Move { .. } | MoveTo { .. }
            | AttackMoveTo { .. } | ForceMoveTo { .. } | AddWaypoint { .. } | Gather { .. }
            | Guard { .. } | Patrol | Enter { .. } | Attack { .. } | AttackObject { .. }
            | ForceAttackObject { .. } | ForceAttackGround { .. } | AttackPosition { .. }
            | GetRepaired { .. } | GetHealed { .. } | CaptureBuilding { .. } | Scatter => {
                seen.clear();
                for &id in &order.selected_units {
                    if order.selected_units.len() == 1 || seen.insert(id) {
                        *jobs.entry(id).or_insert(0) += 1;
                    }
                }
            }
            _ => {}
        }
    }
    jobs
}

/// The last published worker may have started a job or changed hands since
/// the click. A newly spawned unit can even be using the same numeric ID.
pub(super) fn available_builder(
    world: &GameLogic,
    worker: &crate::presentation_frame::RenderableObject,
) -> bool {
    world.host_object(worker.id).is_some_and(|live| {
        live.is_alive()
            && !live.status.sold
            && !live.drawable_is_effectively_hidden()
            && !live.busy(false)
            && live.ai_state() == AIState::Idle
            && world.is_object_locally_controlled(worker.id)
            && worker.visual.draw_playback_identity.as_ref()
                .is_some_and(|birth| *birth == world.live_draw_playback_identity(live))
    })
}

/// The HUD count and idle shortcut consult the same snapshot and reservations.
/// While the worker thread owns the world, only frozen data and plans are safe.
fn idle_worker_query<'a>(
    frame: &'a crate::presentation_frame::PresentationFrame,
    modern: bool,
    world: Option<&'a GameLogic>,
    orders: &'a super::modern_orders::PlannedOrders,
) -> impl Fn(&crate::presentation_frame::RenderableObject) -> Option<SelectionCycleTarget> + 'a {
    use crate::presentation_frame::PresentationFrame;
    use crate::unit_control::UnitControlSystem;

    let pending = modern
        .then(|| pending_worker_jobs(world, orders, frame.local.player_id))
        .unwrap_or_default();
    move |worker| {
        if modern {
            if !modern_idle_builder(frame, worker)
                || pending.contains_key(&worker.id)
                || world.is_some_and(|world| !available_builder(world, worker))
            {
                return None;
            }
            return Some(SelectionCycleTarget {
                cycle_id: worker.id,
                selection_id: worker.id,
                focus_position: worker.position,
            });
        }
        // Classic mode selects the transport of a contained idle worker.
        let idle = frame.is_owned_by_local(worker)
            && !worker.destroyed
            && !worker.construction.sold
            && PresentationFrame::presentation_is_worker_like(worker)
            && worker.orders.move_destination.is_none()
            && worker.orders.attack_target.is_none()
            && !worker.construction.under_construction
            && worker.orders.ai_state_ordinal == AIState::Idle.to_ordinal();
        idle.then_some(())?;
        let target = match worker.occupants.contained_by {
            Some(container_id) => frame.objects.by_id(container_id)?,
            None => worker,
        };
        (frame.is_owned_by_local(target) && UnitControlSystem::presentation_is_selectable(target))
            .then_some(SelectionCycleTarget {
                cycle_id: worker.id,
                selection_id: target.id,
                focus_position: target.position,
            })
    }
}

/// Preserve the lead unit. Older squad records can include duplicate members
/// as well as units that have since changed hands or boarded a transport.
pub(super) fn modern_group_members(
    frame: &crate::presentation_frame::PresentationFrame,
    ids: &[ObjectId],
) -> Vec<ObjectId> {
    let mut seen = game_engine::common::fast_hash::FxHashSet::default();
    ids.iter()
        .copied()
        .filter(|&id| {
            seen.insert(id)
                && frame.objects.by_id(id).is_some_and(|o| modern_local_focus_target(frame, o))
        })
        .collect()
}

/// A squad can outlive its members or be reassigned between logic ticks.
/// Traverse the digit slots once, skipping any with no selectable units.
fn next_control_group(
    world: &GameLogic,
    frame: &crate::presentation_frame::PresentationFrame,
    player_id: u32,
    current: Option<u8>,
    backwards: bool,
    modern: bool,
) -> Option<(u8, Vec<ObjectId>)> {
    const COUNT: u8 = crate::game_logic::Player::HOTKEY_SQUAD_COUNT as u8;
    let mut slot = current
        .filter(|&n| n < COUNT)
        .unwrap_or(if backwards { 0 } else { COUNT - 1 });
    let step = if backwards { COUNT - 1 } else { 1 };
    for _ in 0..COUNT {
        slot = (slot + step) % COUNT;
        let stored = world.pending_hotkey_squad(player_id, slot)?;
        if stored.is_empty() {
            continue;
        }
        let selection = if modern {
            modern_group_members(frame, &stored)
        } else {
            frame.filter_live_squad_ids(&stored, true)
        };
        if !selection.is_empty() {
            return Some((slot, selection));
        }
    }
    None
}

impl CnCGameEngine {
    pub(super) fn host_selection_has_flame_weapon(&self) -> bool {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        let selected = self.ui_selected_ids(self.current_player_id);
        selected.iter().any(|&id| {
            frame.objects.matching(id, |object| object.weapon.has_flame_weapon).is_some()
        })
    }

    /// C++ `W3DView::pickDrawable` + point `iterateDrawablesInRegion`.
    pub(super) fn host_pick_object_at_cursor(&self, command_context: bool) -> Option<ObjectId> {
        self.host_pick_object_at_screen(self.pointer.mouse_position, command_context)
    }

    pub(super) fn host_pick_object_at_screen(
        &self,
        screen: (f32, f32),
        command_context: bool,
    ) -> Option<ObjectId> {
        let mode = if command_context {
            ScreenPick::Context
        } else {
            ScreenPick::Standard
        };
        self.host_pick_object_at_screen_ex(screen, mode)
    }

    pub(super) fn host_pick_selection_at_screen(&self, screen: (f32, f32)) -> Option<ObjectId> {
        let mode = if self.modern_camera_enabled() && self.pointer.use_alternate_mouse {
            ScreenPick::ModernSelection
        } else {
            ScreenPick::Standard
        };
        self.host_pick_object_at_screen_ex(screen, mode)
    }

    /// C++ `SelectionXlat.cpp:429` mouseover hardcodes `getPickTypesForContext(true)`.
    pub(super) fn host_pick_hover_object_at_cursor(&self) -> Option<ObjectId> {
        #[cfg(gpui_menu_native)]
        if self.native_bar_visible() && !self.pointer.mouse_cursor_seen {
            return None;
        }
        self.host_pick_object_at_screen_ex(self.pointer.mouse_position, ScreenPick::Hover)
    }

    fn host_pick_object_at_screen_ex(
        &self,
        screen: (f32, f32),
        mode: ScreenPick,
    ) -> Option<ObjectId> {
        let command_context = matches!(mode, ScreenPick::Context | ScreenPick::Hover);
        if self.host_pixel_blocked_by_opaque_window(screen) {
            return None;
        }
        let has_selected_units = !self.ui_selected_ids(self.current_player_id).is_empty();
        let frozen = self.last_presentation_frame.as_ref()?;
        let frame = match self.render.render_pipeline.presentation_frame() {
            Some(pipeline) if pipeline.frame.0 > frozen.frame.0 => pipeline,
            _ => frozen,
        };
        // Lead the snapshot poses to the live logic frame so a click lands
        // where the unit is, not where the stamp left it (velocity ×
        // elapsed frames; see pick_ray::extrapolated_pick_position).
        let now_logic_frame = u32::try_from(self.game_logic.get_current_frame())
            .unwrap_or(u32::MAX)
            .max(frame.frame.0);
        let (view_w, view_h) = self.tactical_viewport_size();
        let (ray_start, ray_end) = super::mouse::unproject_mouse_ray(
            self.displayed_view_matrix(),
            self.game_logic.view.session_view.camera.projection_matrix,
            self.tactical_pointer(screen),
            view_w,
            view_h,
        )?;
        let player_team = Some(frame.local_team());
        let prioritize_enemy_targets = command_context && has_selected_units;

        let force_attack_mode = self.keyboard.meta_force_attack_held
            || self.keyboard.keys_pressed.contains(&winit::keyboard::Key::Named(
                winit::keyboard::NamedKey::Control,
            ));
        let mut profile = host_context_pick_profile(
            force_attack_mode,
            self.host_armed_gui_command_options(),
            self.host_selection_has_flame_weapon(),
        );
        if mode == ScreenPick::Hover {
            profile.include_force_attackable = true;
        }
        let ray_dir = ray_end - ray_start;
        let hit = |object: &crate::presentation_frame::RenderableObject| {
            if let Some(sprite_hit) = self
                .render.render_pipeline
                .sprite_stack_pick_hit(object.id, ray_start, ray_dir)
            {
                return sprite_hit;
            }
            let t = crate::pick_ray::object_hit_along_ray(
                object,
                frame.frame.0,
                now_logic_frame,
                ray_start,
                ray_dir,
            )?;
            if object.bounds.pick_box_half_extents.is_some() {
                return self
                    .render.render_pipeline
                    .building_pick(object.id, ray_start, ray_end, t);
            }
            Some(t)
        };
        let standard = crate::pick_ray::pick_with_hits(
            frame,
            ray_start,
            ray_dir,
            player_team,
            prioritize_enemy_targets,
            hit,
        );
        let extra = pick_widened_context_target_along_ray(frame, profile, hit);
        let picked = closer_presentation_pick_along_ray(frame, hit, standard, extra)?;
        let picked = if mode == ScreenPick::ModernSelection && !profile_has_widened_bits(profile) {
            prefer_mobile_over_structure(frame, picked, hit, |id| {
                self.host_object_id_blocked_by_opaque_hud(id)
            })
        } else {
            picked
        };
        Some(picked)
            .filter(|&id| !self.host_object_id_blocked_by_opaque_hud(id))
            .map(|id| self.remap_ignored_in_gui_pick(frame, id))
    }

    fn remap_ignored_in_gui_pick(
        &self,
        frame: &crate::presentation_frame::PresentationFrame,
        id: ObjectId,
    ) -> ObjectId {
        // C++ InGameUI.cpp:2265-2278 — IGNORED_IN_GUI remaps to slaver/nexus.
        frame.objects.by_id(id)
            .filter(|o| crate::presentation_frame::PresentationFrame::object_has_kind(o, KindOf::IgnoredInGui))
            .and_then(|o| o.production.producer_id)
            .unwrap_or(id)
    }

    pub(super) fn host_pixel_blocked_by_opaque_window(&self, screen: (f32, f32)) -> bool {
        #[cfg(gpui_menu_native)]
        if self.native_bar_visible() && !self.inside_tactical_view(screen) {
            return true;
        }
        self.host_window_chain_blocks_pick(screen)
    }

    fn host_window_chain_blocks_pick(&self, screen: (f32, f32)) -> bool {
        #[cfg(feature = "game_client")]
        {
            let x = screen.0 as i32;
            let y = screen.1 as i32;
            self.control.game_client
                .window_manager_owner()
                .with_manager_ref(|manager| {
                    crate::pick_ray::opaque_window_chain_blocks_pick(&opaque_see_thru_chain(
                        manager.get_window_under_cursor(x, y, false),
                    ))
                })
        }
        #[cfg(not(feature = "game_client"))]
        {
            false
        }
    }

    pub(super) fn host_object_id_blocked_by_opaque_hud(&self, id: ObjectId) -> bool {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        let Some(object) = frame.objects.by_id(id) else {
            return false;
        };
        let (view_w, view_h) = self.tactical_viewport_size();
        let view_projection = self.game_logic.view.session_view.camera.projection_matrix
            * self.displayed_view_matrix();
        let Some(screen) =
            project_world_to_screen(view_projection, object.position, view_w, view_h)
        else {
            return false;
        };
        // Native HUD strips are outside the render viewport. The actual
        // pointer has already passed that check, so keep a visible vehicle
        // pickable when its center has just moved beyond the view edge.
        let origin = self.tactical_viewport_origin();
        self.host_window_chain_blocks_pick((screen.x + origin.0, screen.y + origin.1))
    }

    /// Retail `ControlBar.wnd:ButtonIdleWorker` and
    /// `IdleWorker.wnd:ButtonSelectNextIdleWorker` action.  This deliberately
    /// differs from the broader hotkey worker cycle: C++ considers idle
    /// workers only and always centers the tactical view on the selected
    /// worker (or its container).
    pub(super) fn host_select_next_idle_worker_from_control_bar(&mut self) {
        self.host_cycle_idle_worker(false);
    }

    pub(super) fn idle_worker_picker<'a>(
        &'a self,
        frame: &'a crate::presentation_frame::PresentationFrame,
        modern: bool,
    ) -> impl Fn(&crate::presentation_frame::RenderableObject) -> Option<SelectionCycleTarget> + 'a {
        let world = (modern && !self.game_logic.is_simulating()).then(|| self.host_game_logic());
        idle_worker_query(frame, modern, world, &self.orders.planned_orders)
    }

    pub(super) fn host_cycle_idle_worker(&mut self, backwards: bool) {
        let modern = self.modern_production_enabled();
        let (local_player_id, targets) = {
            let Some(frame) = self.last_presentation_frame.as_ref() else {
                return;
            };
            let mut targets: Vec<_> = frame.objects.iter()
                .filter_map(self.idle_worker_picker(frame, modern)).collect();
            targets.sort_by_key(|target| target.cycle_id);
            (frame.local.player_id, targets)
        };
        let target = if modern {
            modern_cycle_target(
                &targets,
                &self.selection.selected_objects,
                self.game_logic.view.session_view.target,
                backwards,
            )
        } else {
            select_next_idle_worker_target(&targets, &self.selection.selected_objects)
        };
        let Some(target) = target else {
            if modern {
                self.host_push_info_message("No idle builders.");
            }
            return;
        };

        self.host_set_selection(local_player_id, vec![target.selection_id]);
        self.play_sound_effect(SoundType::Select);
        if modern {
            self.modern_focus_group(target.focus_position);
        } else {
            self.host_center_camera_and_request_focus(target.focus_position);
        }
    }

    fn modern_cycle_selection(
        &mut self,
        delta: i32,
        matches: impl Fn(&crate::presentation_frame::RenderableObject) -> bool,
        empty: &str,
    ) {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let targets = modern_cycle_candidates(frame, matches);
        let Some(target) = modern_cycle_target(
            &targets,
            &self.selection.selected_objects,
            self.game_logic.view.session_view.target,
            delta < 0,
        ) else {
            self.host_push_info_message(empty);
            return;
        };
        self.host_set_selection(frame.local.player_id, vec![target.selection_id]);
        self.modern_focus_group(target.focus_position);
        self.play_sound_effect(SoundType::Select);
    }

    /// Retail SELECT_NEXT/PREV_UNIT.
    pub(super) fn cycle_friendly_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(delta, |o| o.is_mobile, "No mobile units.");
        }
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let all: Vec<ObjectId> = frame
            .objects
            .iter()
            .filter(|o| {
                !o.destroyed
                    && frame.is_owned_by_local(o)
                    && o.is_mobile
                    && o.occupants.contained_by.is_none()
                    && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
            })
            .map(|o| o.id)
            .collect();
        if all.is_empty() {
            return;
        }

        let next = if let Some(current) = self.selection.selected_objects.first().copied() {
            // C++ CommandXlat.cpp:2396 — non-local inspect selection is a no-op.
            let Some(idx) = all.iter().position(|id| *id == current) else {
                return;
            };
            let n = all.len() as i32;
            let i = (idx as i32 + delta).rem_euclid(n) as usize;
            all[i]
        } else if delta >= 0 {
            all[0]
        } else {
            all[all.len() - 1]
        };

        let look = frame.objects.by_id(next).map(|o| o.position);
        self.host_set_selection(self.current_player_id, vec![next]);
        if let Some(pos) = look {
            self.host_player_look_at(pos);
        }
        self.play_sound_effect(SoundType::Select);
    }

    /// Retail SELECT_NEXT/PREV_WORKER — KINDOF_DOZER only, lookAt the chosen dozer.
    pub(super) fn cycle_friendly_worker_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| o.is_mobile && super::ui_commands::object_is_construct_builder(o),
                "No builders.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let workers: Vec<(ObjectId, glam::Vec3)> = frame
            .objects
            .iter()
            .filter(|o| {
                !o.destroyed
                    && frame.is_owned_by_local(o)
                    && o.occupants.contained_by.is_none()
                    && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
                    && crate::presentation_frame::PresentationFrame::object_has_kind(
                        o,
                        crate::game_logic::KindOf::Dozer,
                    )
                    && (delta >= 0 || o.is_mobile)
            })
            .map(|o| (o.id, o.position))
            .collect();
        if workers.is_empty() {
            return;
        }

        // Ascending ObjectId = oldest first. C++ NEXT from nothing picks oldest;
        // NEXT from current walks toward newer (+1).
        let next = if let Some(current) = self.selection.selected_objects.first().copied() {
            let Some(idx) = workers.iter().position(|(id, _)| *id == current) else {
                return;
            };
            let n = workers.len() as i32;
            let i = (idx as i32 + delta).rem_euclid(n) as usize;
            workers[i]
        } else if delta >= 0 {
            workers[0]
        } else {
            workers[workers.len() - 1]
        };

        self.host_set_selection(self.current_player_id, vec![next.0]);
        self.host_player_look_at(next.1);
        self.play_sound_effect(SoundType::Select);
    }

    /// Resume unfinished construction with Alt+E or the command bar.
    pub(super) fn resume_selected_construction(&mut self) {
        let player_id = self.current_player_id;
        let Some(frame) = self.last_presentation_frame.as_deref() else { return };
        if frame.local.player_id != player_id {
            return;
        }
        let selected = self.ui_selected_ids(player_id);
        let (target_id, builders) = if self.modern_production_enabled() {
            // Input delivery synchronizes the worker before admitting orders.
            let world = self.host_game_logic();
            let Some((site, builder)) = construction::modern(
                frame,
                &selected,
                world,
                &self.orders.planned_orders,
                world.view.session_view.target,
            ) else {
                self.host_push_info_message("No available builder or unfinished site for this selection.");
                return;
            };
            (site, vec![builder])
        } else {
            let Some(order) = construction::classic(frame, &selected) else { return };
            order
        };
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::ResumeConstruction { target_id },
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: builders,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }

    /// Keep cycling stable as damage, production and readiness change.
    fn cycle_selection_by_id(&mut self, mut ids: Vec<ObjectId>, delta: i32) {
        ids.sort_unstable_by_key(|id| id.0);
        if ids.is_empty() {
            return;
        }

        let next = if let Some(current) = self.selection.selected_objects.first().copied() {
            ids.iter()
                .position(|id| *id == current)
                .map(|idx| {
                    let n = ids.len() as i32;
                    let i = (idx as i32 + delta).rem_euclid(n) as usize;
                    ids[i]
                })
                .unwrap_or(ids[0])
        } else if delta >= 0 {
            ids[0]
        } else {
            ids[ids.len() - 1]
        };

        let cam_pos = self.last_presentation_frame.as_ref()
            .and_then(|frame| frame.objects.matching(next, |o| !o.destroyed))
            .map(|o| o.position);
        self.host_set_selection(self.current_player_id, vec![next]);
        self.play_sound_effect(SoundType::Select);
        if let Some(pos) = cam_pos {
            self.host_player_look_at(pos);
        }
    }

    pub(super) fn cycle_damaged_structure_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| {
                    o.is_structure
                        && !o.construction.under_construction
                        && o.health_max > 0.
                        && o.health_current + 1e-3 < o.health_max
                },
                "No damaged structures.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_damaged_structure_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    /// C++ `ControlBar::togglePurchaseScience` / leftover `on_generals_button`.
    /// Alt+G and empty-name PurchaseScience open the promotion screen only;
    /// purchase is the clicked science (`GameLogicDispatch` attemptToPurchaseScience).
    pub(super) fn try_purchase_next_generals_science(&mut self) {
        #[cfg(feature = "game_client")]
        {
            game_client::helpers::TheControlBar::toggle_purchase_science(
                self.control.game_client
                    .in_game_ui_subsystem_mut()
                    .expect("receiving native UI"),
            );
        }
    }

    /// Cycle idle friendly combat units (Ctrl+Alt+, / .).
    pub(super) fn cycle_idle_military_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(delta, modern_idle_combat_unit, "No idle combat units.");
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_idle_military_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    /// Selection shortcuts keep the existing selection on a miss. In modern
    /// games explain the miss instead of playing a successful selection cue.
    fn select_category(
        &mut self,
        empty: &str,
        query: impl FnOnce(&crate::presentation_frame::PresentationFrame, Team) -> Vec<ObjectId>,
    ) {
        let Some(frame) = self.last_presentation_frame.as_ref() else { return };
        if frame.local.player_id != self.current_player_id {
            return;
        }
        let ids = query(frame, frame.local_team());
        if ids.is_empty() {
            if self.modern_production_enabled() {
                self.host_push_info_message(empty);
            }
            return;
        }
        self.host_set_selection(self.current_player_id, ids);
        self.play_sound_effect(SoundType::Select);
    }

    pub(super) fn select_all_repairing_units(&mut self) {
        self.select_category("No units repairing or seeking repairs.", |frame, team| {
            frame.alive_selectable_friendly_repairing_ids(team)
        });
    }

    pub(super) fn select_all_idle_military(&mut self) {
        let modern = self.modern_production_enabled();
        self.select_category("No idle combat units.", |frame, team| {
            if modern {
                frame.alive_selectable_friendly_filtered_ids(team, modern_idle_combat_unit)
            } else {
                frame.alive_selectable_friendly_idle_military_ids(team)
            }
        });
    }

    pub(super) fn select_all_harvesters(&mut self) {
        self.select_category("No supply collectors.", |frame, team| {
            frame.alive_selectable_friendly_harvester_ids(team)
        });
    }

    pub(super) fn select_idle_harvesters(&mut self) {
        self.select_category("No idle supply collectors.", |frame, team| {
            frame.alive_selectable_friendly_idle_harvester_ids(team)
        });
    }

    /// Cycle construction panel tab (`[` / `]`).
    pub(super) fn cycle_construction_tab(&mut self, delta: i32) {
        use crate::ui::ConstructionTab;
        if !self.game_hud_mut().construction_panel.is_visible() {
            return;
        }
        let tabs = [
            ConstructionTab::Buildings,
            ConstructionTab::Infantry,
            ConstructionTab::Vehicles,
            ConstructionTab::Aircraft,
        ];
        let cur = self.game_hud_mut().construction_panel.current_tab();
        let idx = tabs.iter().position(|t| *t == cur).unwrap_or(0) as i32;
        let n = tabs.len() as i32;
        let next = (((idx + delta) % n) + n) % n;
        let tab = tabs[next as usize];
        self.game_hud_mut().construction_panel.force_tab(tab);
    }

    /// Select all friendly structures (Ctrl+Alt+S).
    pub(super) fn select_all_friendly_structures(&mut self) {
        self.select_category("No selectable structures.", |frame, team| {
            frame.alive_selectable_friendly_filtered_ids(team, |o| o.is_structure)
        });
    }

    fn editable_selected_ids(&self) -> Vec<ObjectId> {
        editable_selection(
            self.host_game_logic(),
            self.last_presentation_frame.as_deref(),
            self.current_player_id,
            self.ui_selected_ids(self.current_player_id),
        )
    }

    /// Clear movement path / waypoints on selection (Alt+Z).
    pub(super) fn clear_selected_path_waypoints(&mut self) {
        let selected = self.editable_selected_ids();
        let mut changed = std::mem::take(&mut self.orders.sticky_waypoint_mode);
        if !selected.is_empty() {
            changed |= self.orders.planned_orders.clear_routes_for(&selected);
            for id in selected {
                changed |= self.host_clear_unit_movement_path(id);
            }
        }
        if changed {
            self.play_sound_effect(SoundType::Command);
        }
    }

    /// Cycle injured mobile units (Ctrl+Alt+Up/Down).
    pub(super) fn cycle_damaged_unit_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| {
                    o.is_mobile
                        && !o.is_structure
                        && o.health_max > 0.
                        && o.health_current + 1e-3 < o.health_max
                },
                "No damaged units.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_damaged_unit_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    /// Adjust guard radius on selected units (Alt+[ / ]).
    pub(super) fn adjust_selected_guard_radius(&mut self, delta: f32) {
        for id in self.editable_selected_ids() {
            let _ = self.host_adjust_unit_guard_radius(id, delta);
        }
    }

    /// Select all friendly units currently attacking (Ctrl+Alt+T).
    pub(super) fn select_all_friendly_attacking(&mut self) {
        self.select_category("No units attacking.", |frame, team| {
            frame.alive_selectable_friendly_attacking_ids(team)
        });
    }

    /// Issue Stop to all friendly mobile units (Ctrl+Alt+S is structures).
    /// Ctrl+Shift+Period residual: stop everything friendly.

    /// Runtime-host residual: ensure at least one local mobile is selected.
    pub(super) fn ensure_host_mobile_selection(&mut self) {
        if !self.selection.selected_objects.is_empty() {
            return;
        }
        // Auto-pick first friendly mobile is opt-in only (default fail-closed).
        // Retail commands require a real selection. Vertical-slice smoke already
        // issues select_local_unit / box_select before movement commands.
        // Opt in: GENERALS_RUNTIME_HOST_AUTO_SELECT_MOBILE=1.
        let allow_auto_select = std::env::var_os("GENERALS_RUNTIME_HOST_AUTO_SELECT_MOBILE")
            .is_some_and(|v| {
                let s = v.to_string_lossy();
                !(s.is_empty()
                    || s == "0"
                    || s.eq_ignore_ascii_case("false")
                    || s.eq_ignore_ascii_case("no"))
            });
        if !allow_auto_select {
            return;
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let id = frame
            .alive_selectable_friendly_mobile_ids(team)
            .into_iter()
            .next();
        if let Some(id) = id {
            self.host_set_selection(self.current_player_id, vec![id]);
        }
    }

    /// Via `host_stop_all_friendly_units`.
    pub(super) fn stop_all_friendly_units(&mut self) {
        // Thin wrapper — residual via host helper.
        self.host_stop_all_friendly_units()
    }

    pub(super) fn host_stop_all_friendly_units(&mut self) {
        // Host residual helper.
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_friendly_stoppable_ids(team);
        if ids.is_empty() {
            return;
        }
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::Stop,
            player_id: self.current_player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: ids,
            modifier_keys: crate::command_system::ModifierKeys {
                ctrl: true,
                shift: true,
                alt: false,
            },
        });
    }

    pub(super) fn select_all_friendly_moving(&mut self) {
        self.select_category("No units moving.", |frame, team| {
            frame.alive_selectable_friendly_moving_ids(team)
        });
    }
    /// Select friendly transports currently carrying units (Ctrl+Alt+J).
    pub(super) fn select_all_occupied_transports(&mut self) {
        self.select_category("No occupied transports.", |frame, team| {
            frame.alive_selectable_friendly_occupied_transport_ids(team)
        });
    }

    /// Select structures that currently hold garrisoned units residual (Ctrl+Alt+U).
    pub(super) fn select_all_garrisoned_structures(&mut self) {
        self.select_category("No garrisoned structures.", |frame, team| {
            frame.alive_selectable_friendly_filtered_ids(team, |o| {
                o.is_structure && !o.occupants.garrisoned_units.is_empty()
            })
        });
    }

    /// Ctrl+Shift+Tab advances through control groups. Alt reverses direction.
    pub(super) fn cycle_control_group_selection(&mut self, backwards: bool) {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let Some((group_num, selection)) = next_control_group(
            &self.game_logic,
            frame,
            self.current_player_id,
            self.selection.last_control_group_select.map(|(slot, _)| slot),
            backwards,
            self.modern_camera_enabled(),
        ) else {
            return;
        };
        self.host_set_selection(self.current_player_id, selection);
        self.selection.last_control_group_select = Some((group_num, self.game_logic.get_frame()));
        self.play_sound_effect(SoundType::Select);
    }

    /// Select all friendly effectively stealthed units (Ctrl+Alt+K).
    pub(super) fn select_all_friendly_stealthed(&mut self) {
        self.select_category("No stealthed units.", |frame, team| {
            frame.alive_selectable_friendly_stealthed_ids(team)
        });
    }

    pub(super) fn select_all_friendly_veterans(&mut self) {
        self.select_category("No veteran units.", |frame, team| {
            frame.alive_selectable_friendly_veteran_ids(team)
        });
    }

    /// Select aircraft currently docked/parked (Ctrl+Alt+W).
    pub(super) fn select_all_docked_aircraft(&mut self) {
        self.select_category("No docked aircraft.", |frame, team| {
            frame.alive_selectable_friendly_docked_aircraft_ids(team)
        });
    }

    /// Cycle friendly producers with a non-empty queue (Ctrl+Alt+P).
    pub(super) fn cycle_busy_producer_selection(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| o.is_structure && !o.production.queue.is_empty(),
                "No buildings with queued production.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_busy_producer_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    /// Select all friendly units currently patrolling (Ctrl+Alt+Y).
    pub(super) fn select_all_friendly_patrolling(&mut self) {
        self.select_category("No units patrolling.", |frame, team| {
            frame.alive_selectable_friendly_patrolling_ids(team)
        });
    }

    /// Select all friendly units currently gathering (Ctrl+Alt+H).
    pub(super) fn select_all_friendly_gathering(&mut self) {
        self.select_category("No units gathering supplies.", |frame, team| {
            frame.alive_selectable_friendly_gathering_ids(team)
        });
    }

    /// Cycle structures with ready special power (Ctrl+Alt+V).
    pub(super) fn cycle_ready_special_power_structure(&mut self, delta: i32) {
        if self.modern_production_enabled() {
            return self.modern_cycle_selection(
                delta,
                |o| o.is_structure && o.special_power.ready && !o.disables.disabled && !o.construction.under_construction,
                "No structures with a ready special power.",
            );
        }
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let ids = frame.alive_selectable_friendly_ready_special_power_ids(team);
        self.cycle_selection_by_id(ids, delta);
    }

    /// Select all friendly units currently guarding (Ctrl+Alt+G).
    pub(super) fn select_all_friendly_guarding(&mut self) {
        self.select_category("No units guarding.", |frame, team| {
            frame.alive_selectable_friendly_guarding_ids(team)
        });
    }

    /// Alt+H is temporary. Keep the player's preferred level for the next
    /// toggle and offer an expanded view even from the hover-only setting.
    pub(super) fn displayed_health_bar_mode(&self) -> i32 {
        let preferred = self.modern_setting("ModernHealth", 0);
        if self.overlays.show_health_bars { preferred } else if preferred == 3 { 2 } else { 3 }
    }

    pub(super) fn toggle_health_bars_hotkey(&mut self) {
        self.overlays.show_health_bars = !self.overlays.show_health_bars;
        let mode = self.displayed_health_bar_mode();
        self.game_hud_mut().set_show_selection_health(mode != 3);
        self.host_push_info_message(match mode {
            1 => "Health bars include damaged units.",
            2 => "Health bars always visible.",
            3 => "Health bars on hover.",
            _ => "Health bars on selection and hover.",
        });
    }

    pub(super) fn select_all_friendly_combat(&mut self) {
        let modern = self.modern_production_enabled();
        self.select_category("No combat units.", |frame, team| {
            if modern {
                frame.alive_selectable_friendly_filtered_ids(team, modern_combat_unit)
            } else {
                frame.alive_selectable_friendly_combat_ids(team)
            }
        });
    }

    pub(super) fn select_all_friendly_on_screen(&mut self) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let team = frame.local_team();
        let selection = frame.filter_ids_on_screen(
            &frame.alive_selectable_friendly_ids(team),
            self.displayed_view_matrix(),
            self.game_logic.view.session_view.camera.projection_matrix,
            glam::Vec2::from(self.tactical_viewport_size()),
        );
        if selection.is_empty() {
            return;
        }
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, selection);
        self.play_sound_effect(SoundType::Select);
    }

    /// Select friendly dozers/workers currently constructing (Ctrl+Alt+B).
    pub(super) fn select_all_constructing_workers(&mut self) {
        self.select_category("No builders constructing.", |frame, team| {
            frame.alive_selectable_friendly_constructing_worker_ids(team)
        });
    }

    pub(super) fn toggle_camera_follow_selection(&mut self) {
        // Presentation freeze owns follow-active residual when installed
        // (`camera_follow_position`; no live `camera_follow_object_id` dual-read).
        // Command authority still writes `set_camera_follow_object` for host follow state.
        // Follow-active via presentation_or_boot helper.
        let follow_active = self.presentation_or_boot_camera_follow_active();
        if follow_active {
            self.host_set_camera_follow_object(None);
            return;
        }
        let id = self.ui_selection_seed_id();
        let Some(id) = id else {
            return;
        };
        self.host_set_camera_follow_object(Some(id));
    }

    /// Retail SELECT_ALL (KEY_Q).
    /// C++ `InGameUI::selectAllUnitsByType`: screen pass then map fallback
    /// (`InGameUI.cpp:4877`). CommandXlat excludes DOZER/HARVESTER/IGNORES_SELECT_ALL
    /// and 1.03-incompatible current selection.
    pub(super) fn select_all_friendly_units(&mut self) {
        self.select_all_units_by_type(false);
    }

    fn select_all_units_by_type(&mut self, aircraft_only: bool) {
        let (incompatible, current, candidates, on_screen) = {
            let Some(frame) = self.last_presentation_frame.as_ref() else {
                return;
            };
            let current = self.ui_selected_ids(self.current_player_id);
            let incompatible = current.iter().any(|id| {
                frame.objects.by_id(*id).is_none_or(|o| {
                    !modern_local_focus_target(frame, o)
                        || crate::presentation_frame::PresentationFrame::is_select_all_disqualified(o)
                        || (aircraft_only
                            && !crate::presentation_frame::PresentationFrame::object_has_kind(
                                o,
                                crate::game_logic::KindOf::Aircraft,
                            ))
                })
            });
            let candidates = frame.alive_select_all_unit_ids(frame.local_team(), aircraft_only);
            let (vw, vh) = self.tactical_viewport_size();
            let viewport = glam::Vec2::new(vw, vh);
            let on_screen = frame.filter_ids_on_screen(
                &candidates,
                self.displayed_view_matrix(),
                self.game_logic.view.session_view.camera.projection_matrix,
                viewport,
            );
            (incompatible, current, candidates, on_screen)
        };
        // C++ CommandXlat 1.03: deselect incompatible current, then add.
        let mut kept = if incompatible {
            self.host_set_selection(self.current_player_id, Vec::new());
            Vec::new()
        } else {
            current
        };
        // C++ kindOfUnitSelection skips already-selected; AcrossScreen then AcrossMap.
        let already: std::collections::HashSet<_> = kept.iter().copied().collect();
        let on_screen_new: Vec<_> = on_screen
            .into_iter()
            .filter(|id| !already.contains(id))
            .collect();
        let first_selected_is_structure = kept
            .first()
            .and_then(|id| self.game_logic.get_object(*id))
            .is_some_and(|obj| obj.is_kind_of(KindOf::Structure));
        let (added, msg) = if !on_screen_new.is_empty() {
            (on_screen_new, Some("GUI:SelectedAcrossScreen"))
        } else {
            let map_new: Vec<_> = candidates
                .into_iter()
                .filter(|id| !already.contains(id))
                .collect();
            if !map_new.is_empty() {
                (map_new, Some("GUI:SelectedAcrossMap"))
            } else if first_selected_is_structure {
                // C++ InGameUI.cpp:4821-4843: when nothing new is selected,
                // suppress GUI:SelectedAcrossMap only if the first selected
                // object is a structure; otherwise still show SelectedAcrossMap.
                (Vec::new(), None)
            } else {
                (Vec::new(), Some("GUI:SelectedAcrossMap"))
            }
        };
        kept.extend(added);
        self.host_set_selection(self.current_player_id, kept);
        if !self.selection.selected_objects.is_empty() {
            self.play_sound_effect(SoundType::Select);
        }
        if let Some(msg) = msg {
            self.host_push_localized_info_message(msg);
        }
    }

    /// Retail SELECT_ALL_AIRCRAFT (KEY_W).
    pub(super) fn select_all_friendly_aircraft(&mut self) {
        self.select_all_units_by_type(true);
    }
    /// Retail SELECT_HERO (Ctrl+H).
    /// C++ `CommandXlat.cpp:822-834` `iNeedAHero` + `:2801-2834` `MSG_META_SELECT_HERO`.
    pub(super) fn select_hero_units_hotkey(&mut self) {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        // Presentation-owned hero identity (no live GameLogic dual-scan).
        let Some((target_id, look)) = select_hero_from_frame(frame) else {
            return;
        };
        self.host_set_selection(self.current_player_id, vec![target_id]);
        self.play_sound_effect(SoundType::Select);
        let _ = self.host_center_camera_and_request_focus(look);
    }

    /// Retail SELECT_MATCHING_UNITS (KEY_E) residual — type-select from current selection.
    /// C++ `InGameUI::selectUnitsMatchingCurrentSelection` (`InGameUI.cpp:4900`):
    /// screen pass first, then map; union every locally-controlled selected
    /// template; add (`MSG_CREATE_SELECTED_GROUP_NO_SOUND`, createNewGroup=false).
    pub(super) fn select_matching_units_hotkey(&mut self) {
        let current = self.ui_selected_ids(self.current_player_id);
        let plan = {
            let Some(frame) = self.last_presentation_frame.as_ref() else {
                return;
            };
            let (vw, vh) = self.tactical_viewport_size();
            matching_units_for_frame(
                frame,
                &current,
                self.displayed_view_matrix(),
                self.game_logic.view.session_view.camera.projection_matrix,
                glam::Vec2::new(vw, vh),
            )
        };
        if !plan.added.is_empty() {
            let mut selection = current;
            selection.extend(plan.added);
            self.host_set_selection(self.current_player_id, selection);
        }
        if let Some(msg) = plan.message {
            self.host_push_localized_info_message(msg);
        }
    }
}

pub(super) fn selection_starts_with_structure(
    frame: &crate::presentation_frame::PresentationFrame,
    selected: &[ObjectId],
) -> bool {
    selected.first().and_then(|&id| frame.objects.by_id(id)).is_some_and(|obj| {
        obj.is_structure
            || crate::presentation_frame::PresentationFrame::object_has_kind(obj, KindOf::Structure)
            || obj.commands.object_type == crate::presentation_frame::PresentationObjectType::Building
    })
}

/// Each distinct, eligible template needs one map query, even when hundreds
/// of its units are selected. Car bombs can also match across templates.
fn matching_units_for_frame(
    frame: &crate::presentation_frame::PresentationFrame,
    current: &[ObjectId],
    view: Mat4,
    projection: Mat4,
    viewport: Vec2,
) -> MatchingUnitsHotkeyPlan {
    use crate::presentation_frame::PresentationFrame;

    let mut queried = HashSet::new();
    let mut seen: HashSet<_> = current.iter().copied().collect();
    let mut map_new = Vec::new();
    let mut had_local_template = false;
    for &id in current {
        let Some(unit) = frame.objects.by_id(id).filter(|unit| frame.is_owned_by_local(unit)) else {
            continue;
        };
        had_local_template = true;
        if !PresentationFrame::presentation_is_mass_selectable(unit)
            || !queried.insert((unit.template_name.as_str(), unit.explosives.is_carbomb))
        {
            continue;
        }
        // The sets are membership tests only. Keep the original selected
        // template order, then the published order within each template.
        for candidate in frame.similar_unit_ids(id, frame.local_team()) {
            if seen.insert(candidate) {
                map_new.push(candidate);
            }
        }
    }
    let screen_new = frame.filter_ids_on_screen(&map_new, view, projection, viewport);
    matching_units_hotkey_plan(
        had_local_template,
        &screen_new,
        &map_new,
        selection_starts_with_structure(frame, current),
    )
}

/// C++ `selectMatchingAcrossScreen` then `selectMatchingAcrossMap` HUD + add set.
struct MatchingUnitsHotkeyPlan {
    added: Vec<ObjectId>,
    message: Option<&'static str>,
}

fn matching_units_hotkey_plan(
    had_local_template: bool,
    screen_new: &[ObjectId],
    map_new: &[ObjectId],
    first_selected_is_structure: bool,
) -> MatchingUnitsHotkeyPlan {
    if !had_local_template {
        return MatchingUnitsHotkeyPlan {
            added: Vec::new(),
            message: Some("GUI:NothingSelected"),
        };
    }
    if !screen_new.is_empty() {
        return MatchingUnitsHotkeyPlan {
            added: screen_new.to_vec(),
            message: Some("GUI:SelectedAcrossScreen"),
        };
    }
    let message = if !map_new.is_empty() || !first_selected_is_structure {
        Some("GUI:SelectedAcrossMap")
    } else {
        None
    };
    MatchingUnitsHotkeyPlan {
        added: map_new.to_vec(),
        message,
    }
}

/// C++ `iNeedAHero` first `KINDOF_HERO`, then `getContainedBy()` + lookAt.
fn select_hero_from_frame(
    frame: &crate::presentation_frame::PresentationFrame,
) -> Option<(ObjectId, glam::Vec3)> {
    let hero = frame.objects.iter().find(|object| {
        frame.is_owned_by_local(object)
            && !object.destroyed
            && crate::presentation_frame::PresentationFrame::object_has_kind(
                object,
                crate::game_logic::KindOf::Hero,
            )
    })?;
    let target_id = hero.occupants.contained_by.unwrap_or(hero.id);
    let look = frame.objects.by_id(target_id)
        .map(|object| object.position)
        .unwrap_or(hero.position);
    Some((target_id, look))
}

#[cfg(test)]
mod idle_worker_selection_tests;
