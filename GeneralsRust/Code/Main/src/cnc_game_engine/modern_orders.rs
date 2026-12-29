//! Modern single-player input. Hold future clicks here until the receiving
//! actors are free. Only real, ready commands enter the normal recorder and
//! simulation queue. No clock, input polling or AI changes in the executor.
use super::CnCGameEngine;
use crate::command_system::{CommandType, GameCommand};
use crate::game_logic::{AIState, GameLogic, GameMode, Object, ObjectId};
use glam::Vec3;
use std::collections::HashSet;
use winit::keyboard::{Key, NamedKey};

pub(super) mod continuation;

#[derive(Default)]
pub(super) struct PlannedOrders {
    entries: Vec<PlannedOrder>,
    move_feedback: Option<(Vec3, crate::platform::MonotonicInstant)>,
    pub(super) editing: bool,
    /// Last route drawn from each selected factory.
    #[cfg(feature = "game_client")]
    rallies: std::cell::RefCell<std::collections::HashMap<ObjectId, crate::game_logic::rally_route::Route>>,
}

impl PlannedOrders {
    pub(super) fn needs_tick(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Alt+Z only edits travel orders. Keep work and attacks in their original
    /// order, and leave the rest of each group's route intact.
    pub(super) fn clear_routes_for(&mut self, actors: &[ObjectId]) -> bool {
        if self.entries.is_empty() || actors.is_empty() {
            return false;
        }
        let selected: game_engine::common::fast_hash::FxHashSet<_> =
            actors.iter().copied().collect();
        let mut changed = false;
        self.entries.retain_mut(|entry| {
            if movement_order_point(&entry.command.command_type).is_none() {
                return true;
            }
            let members = &mut entry.command.selected_units;
            let before = members.len();
            members.retain(|id| !selected.contains(id));
            changed |= members.len() != before;
            !members.is_empty()
        });
        changed
    }

    /// Buildings waiting for a builder: template, place and facing.
    pub(super) fn sites(&self) -> impl Iterator<Item = (&str, Vec3, f32)> {
        self.entries.iter().filter_map(|order| match &order.command.command_type {
            CommandType::DozerConstruct { template_name, location, orientation } =>
                Some((template_name.as_str(), *location, *orientation)),
            _ => None,
        })
    }
}

struct PlannedOrder {
    command: GameCommand,
    // Freeze the point clicked. Rendering future targets must never track a
    // moving enemy through shroud.
    point: Vec3,
}

/// Alt + secondary drag lays out a line of ordinary move commands. Freeze the
/// membership and approach direction on press so units moving under the cursor
/// cannot reshuffle their slots every frame. The normal pathfinder owns arrival.
pub(super) struct FormationDrag {
    anchor: Vec3,
    selected: Vec<ObjectId>,
    movers: Vec<(ObjectId, Vec3)>,
    spacing: f32,
}

impl FormationDrag {
    pub(super) fn eligible(world: &GameLogic, id: ObjectId) -> Option<&Object> {
        let actor = world.host_object(id)?;
        (world.is_object_locally_controlled(id)
            && actor.can_move()
            && !actor.is_contained()
            && !actor.is_kind_of(crate::game_logic::KindOf::Aircraft)
            && !actor.is_kind_of(crate::game_logic::KindOf::IgnoredInGui)
            && actor.get_position().is_finite())
            .then_some(actor)
    }

    fn capture(world: &GameLogic, selected: Vec<ObjectId>, anchor: Vec3) -> Option<Self> {
        let mut spacing = 12_f32;
        let mut movers = Vec::new();
        for &id in &selected {
            if let Some(actor) = Self::eligible(world, id) {
                spacing = spacing.max(actor.display.selection_radius * 2. + 2.);
                movers.push((id, actor.get_position()));
            }
        }
        (anchor.is_finite() && spacing.is_finite() && movers.len() >= 2)
            .then_some(Self { anchor, selected, movers, spacing })
    }

    fn destinations(&self, end: Vec3, (min, max): (Vec3, Vec3)) -> Vec<(ObjectId, Vec3)> {
        let delta = Vec3::new(end.x - self.anchor.x, 0., end.z - self.anchor.z);
        let length = delta.length();
        if !end.is_finite() || !length.is_finite() || length < 1. {
            return Vec::new();
        }
        let axis = delta / length;
        let center = (self.anchor + end) * 0.5;
        let mut toward = Vec3::Y.cross(axis);
        let count = self.movers.len();
        let group = self.movers.iter().map(|(_, p)| *p).sum::<Vec3>() / count as f32;
        if (group - center).dot(toward) < 0. {
            toward = -toward;
        }
        let columns = ((length / self.spacing).floor() as usize).min(count - 1) + 1;
        // Balance short ranks instead of leaving a lone unit trailing
        // behind a full line. Reduce lateral travel on the shorter ranks.
        let ranks = count.div_ceil(columns);
        let columns = count.div_ceil(ranks);
        let step = length / columns.saturating_sub(1).max(1) as f32;
        let mut slots = self.movers.clone();
        // Units nearest the front take the first rank. Preserve left/right
        // order inside each rank to avoid crossing on the approach.
        let order = |axis: Vec3| move |a: &(ObjectId, Vec3), b: &(ObjectId, Vec3)| {
            a.1.dot(axis).total_cmp(&b.1.dot(axis)).then(a.0.0.cmp(&b.0.0))
        };
        if columns < count {
            slots.sort_unstable_by(order(toward));
        }
        let mut starts = Vec::with_capacity(count);
        let mut rest = slots.as_mut_slice();
        for rank in 0..ranks {
            let size = count / ranks + usize::from(rank < count % ranks);
            let (row, tail) = rest.split_at_mut(size);
            rest = tail;
            row.sort_unstable_by(order(axis));
            let midpoint = (row.len() - 1) as f32 * 0.5;
            for (i, (_, pos)) in row.iter_mut().enumerate() {
                starts.push(*pos);
                *pos = center
                    + axis * ((i as f32 - midpoint) * step)
                    + toward * (rank as f32 * self.spacing);
            }
        }
        // Swap crossing assignments only when the pair would actually
        // travel less. Two adjacent sweeps keep this linear after sorting.
        for _ in 0..2 {
            for i in 1..slots.len() {
                let (a, p) = slots[i - 1];
                let (b, q) = slots[i];
                let travel = |i: usize, goal: Vec3| (starts[i] - goal).with_y(0.).length();
                if travel(i - 1, q) + travel(i, p) + 0.5 < travel(i - 1, p) + travel(i, q) {
                    starts.swap(i - 1, i);
                    slots[i - 1].0 = b;
                    slots[i].0 = a;
                }
            }
        }
        // Translate the whole shape near an edge. Clamping each unit would
        // collapse an entire rank onto the same cell.
        let low = slots.iter().fold(center, |p, (_, q)| p.min(*q));
        let high = slots.iter().fold(center, |p, (_, q)| p.max(*q));
        if high.x - low.x > max.x - min.x || high.z - low.z > max.z - min.z {
            return Vec::new();
        }
        let shift = Vec3::new(
            (min.x - low.x).max(0.) + (max.x - high.x).min(0.),
            0.,
            (min.z - low.z).max(0.) + (max.z - high.z).min(0.),
        );
        for (_, point) in &mut slots {
            *point += shift;
        }
        slots
    }
}

fn movement_order_point(order: &CommandType) -> Option<Vec3> {
    use CommandType::*;
    match order {
        AddWaypoint { destination }
        | MoveTo { destination, .. }
        | AttackMoveTo { destination, .. }
        | ForceMoveTo { destination } => Some(*destination),
        _ => None,
    }
}

fn order_point(order: &CommandType, click: Vec3) -> Option<Vec3> {
    use CommandType::*;
    match order {
        DozerConstruct { location, .. } => Some(*location),
        DozerConstructLineFacing { start, .. } => Some(*start),
        Repair { .. }
        | GetRepaired { .. }
        | GetHealed { .. }
        | ResumeConstruction { .. }
        | AttackObject { .. }
        | ForceAttackObject { .. } => Some(click),
        _ => movement_order_point(order),
    }
}

fn replaces_plan(order: &CommandType) -> bool {
    use crate::command_executor::TaskEffect;
    TaskEffect::of(order) != TaskEffect::Preserve
}

fn builder_site(command: &GameCommand) -> Option<(ObjectId, &str, Vec3, f32)> {
    let [builder] = command.selected_units.as_slice() else { return None };
    match &command.command_type {
        CommandType::DozerConstruct { template_name, location, orientation } =>
            Some((*builder, template_name, *location, *orientation)),
        _ => None,
    }
}

pub(super) fn awaiting_order_completion(world: &GameLogic, id: ObjectId, append: bool) -> bool {
    world.host_object(id).is_some_and(|actor| actor.busy(append))
        || world.hacker_income().peek_pack_until(id).is_some()
}

impl PlannedOrders {
    pub(super) fn clear_for(&mut self, actors: &[ObjectId]) {
        self.entries.retain_mut(|entry| {
            entry
                .command
                .selected_units
                .retain(|id| !actors.contains(id));
            !entry.command.selected_units.is_empty()
        });
    }

    pub(super) fn points(&self, actor: ObjectId) -> impl Iterator<Item = Vec3> + '_ {
        self.entries
            .iter()
            .filter(move |entry| entry.command.selected_units.contains(&actor))
            .map(|entry| entry.point)
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn pending_buildings(&self) -> impl Iterator<Item = (&str, f32, Vec3)> {
        self.sites().map(|(name, location, facing)| (name, facing, location))
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn site_waiting_at(&self, point: Vec3) -> bool {
        self.pending_buildings().any(|(_, _, site)| {
            (site.x - point.x).abs() < 0.1 && (site.z - point.z).abs() < 0.1
        })
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn waiting_sites(&self, builder: ObjectId) -> impl Iterator<Item = Vec3> + '_ {
        self.entries
            .iter()
            .filter(move |entry| {
                entry.command.selected_units.as_slice() == [builder]
                    && matches!(
                        entry.command.command_type,
                        CommandType::DozerConstruct { .. }
                    )
            })
            .map(|entry| entry.point)
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn undo_waiting_site(&mut self, builder: ObjectId) -> bool {
        let Some(index) = self.entries.iter().rposition(|entry| {
            entry.command.selected_units.as_slice() == [builder]
                && matches!(
                    entry.command.command_type,
                    CommandType::DozerConstruct { .. }
                )
        }) else {
            return false;
        };
        self.entries.remove(index);
        true
    }

    fn admit(
        &mut self,
        world: &GameLogic,
        command: GameCommand,
        append: bool,
        click: Vec3,
    ) -> Option<GameCommand> {
        if !replaces_plan(&command.command_type) {
            return Some(command);
        }
        if append
            && let Some(point) = order_point(&command.command_type, click)
            && self.wait_for_previous(world, &command)
        {
            self.entries.push(PlannedOrder { command, point });
            return None;
        }
        if !self.entries.is_empty() && !matches!(command.command_type, CommandType::AddWaypoint { .. }) {
            let effect = crate::command_executor::TaskEffect::of(&command.command_type);
            self.clear_for(&effect.recipients(world, &command.selected_units));
        }
        Some(command)
    }

    fn wait_for_previous(&self, world: &GameLogic, command: &GameCommand) -> bool {
        let append = matches!(command.command_type, CommandType::AddWaypoint { .. });
        // Native ADD_WAYPOINT appends to a moving unit's real FollowPath.
        // Never convert a construction, repair or attack into a move.
        command.selected_units.iter().any(|&id| {
            self.points(id).next().is_some()
                || awaiting_order_completion(world, id, append)
                || world.command_queue.iter().any(|earlier| {
                    earlier.selected_units.contains(&id)
                        && replaces_plan(&earlier.command_type)
                        && !(append
                            && matches!(
                                earlier.command_type,
                                CommandType::MoveTo { .. } | CommandType::AddWaypoint { .. }
                            ))
                })
        })
    }

    // Only retarget unissued, single-builder orders. Once a site has been
    // admitted the simulation owns it and a second construct would duplicate it.
    #[cfg(any(gpui_menu_native, test))]
    fn recover_builders(
        &mut self,
        world: &GameLogic,
        mut choose: impl FnMut(&Self, &str, Vec3) -> Option<ObjectId>,
    ) -> (usize, Vec<(String, f32, Vec3)>) {
        let mut reassigned = 0;
        let mut deferred = Vec::new();
        for index in 0..self.entries.len() {
            let command = &self.entries[index].command;
            let Some((builder, template, location, orientation)) = builder_site(command) else {
                continue;
            };
            if !world.is_local_player(command.player_id)
                || (world.is_object_locally_controlled(builder)
                    && world.host_object(builder).is_some_and(|actor| actor.is_alive()))
            {
                continue;
            }
            if let Some(id) = choose(self, template, location) {
                self.entries[index].command.selected_units[0] = id;
                reassigned += 1;
            } else {
                // ready() removes the lost actor. Never pull a distant builder
                // away from another base to satisfy an abandoned order.
                deferred.push((template.to_owned(), orientation, location));
            }
        }
        (reassigned, deferred)
    }

    fn ready(&mut self, world: &GameLogic) -> Vec<GameCommand> {
        let mut ready = Vec::new();
        let mut occupied = HashSet::new();
        // Keep group destinations together. Independent selections progress
        // concurrently, even when an earlier group is still busy.
        self.entries.retain_mut(|entry| {
            let command = &mut entry.command;
            command.selected_units.retain(|&id| {
                world.is_object_locally_controlled(id)
                    && world.host_object(id).is_some_and(|actor| actor.is_alive())
            });
            if command.selected_units.is_empty() {
                return false;
            }
            let blocked = command.selected_units.iter().any(|id| {
                occupied.contains(id)
                    || awaiting_order_completion(world, *id, false)
            });
            occupied.extend(command.selected_units.iter().copied());
            if !blocked {
                ready.push(command.clone());
            }
            blocked
        });
        ready
    }
}

impl CnCGameEngine {
    fn can_draw_formation(&self) -> bool {
        self.modern_production_enabled()
            && self.pointer.use_alternate_mouse
            && !self.presentation_or_boot_in_replay_game()
            && self.lookat_input_enabled()
            && !self.game_logic.cinematic_letterbox()
            && !self.control.chat_panel.is_open()
            && !self.pointer.is_mmb_rotating
            && !self.host_is_selecting()
            && !self.host_quit_menu_blocks_world_selection()
            && !self.orders.sticky_waypoint_mode
            && !self.keyboard.meta_force_move_held
            && !self.keyboard.meta_force_attack_held
            && self.orders.pending_map_command.is_none()
            && self.orders.pending_structure_placement.is_none()
            && !self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control))
            && !self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift))
    }

    pub(super) fn begin_formation_drag(&self) -> Option<FormationDrag> {
        if !self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt))
            || !self.can_draw_formation()
            || self.host_pick_hover_object_at_cursor().is_some()
        {
            return None;
        }
        #[cfg(feature = "game_client")]
        if self.control.game_client.in_game_ui_subsystem().is_some_and(|ui| ui.is_in_attack_move_to_mode()) {
            return None;
        }
        FormationDrag::capture(
            &self.game_logic,
            self.ui_selected_ids(self.current_player_id),
            self.mouse_world_position_at_screen(self.pointer.mouse_position)?,
        )
    }

    fn live_formation_slots(&self) -> Option<Vec<(ObjectId, Vec3)>> {
        let drag = self.camera.look_at_modes.formation_drag.as_ref()?;
        let (x, y) = self.pointer.mouse_position;
        let (sx, sy) = self.pointer.rmb_scroll_anchor?;
        if !self.can_draw_formation()
            || !self.pointer.mouse_cursor_seen
            || !self.inside_tactical_view((x, y))
            || (x - sx).abs().max((y - sy).abs()) <= self.modern_setting("ModernDrag", 0) as f32
            || self.host_pixel_blocked_by_opaque_window((x, y))
            || self.ui_selected_ids(self.current_player_id) != drag.selected
        {
            return None;
        }
        let end = self.mouse_world_position_at_screen((x, y))?;
        let mut slots = drag.destinations(end, self.presentation_world_bounds());
        for (id, destination) in &mut slots {
            FormationDrag::eligible(&self.game_logic, *id)?;
            destination.y = self.sample_presentation_height_under(*destination);
        }
        (!slots.is_empty()).then_some(slots)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn formation_drag_preview(
        &self,
    ) -> Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath> {
        let Some(slots) = self.live_formation_slots() else { return Vec::new() };
        slots.into_iter().map(|(_, position)| {
            construction_outline(position, std::f32::consts::FRAC_PI_4, (3.5, 3.5, true))
        }).collect()
    }

    pub(super) fn finish_formation_drag(&mut self) -> bool {
        let Some(slots) = self.live_formation_slots() else { return false };
        let player = self.current_player_id;
        let selected = self.ui_selected_ids(player);
        let timestamp = crate::platform::wall_time_now();
        // The recorder resolves the selected group at command execution.
        // Keep each move replayable without changing the visible selection.
        let center = slots.iter().map(|(_, p)| *p).sum::<Vec3>() / slots.len() as f32;
        for (index, (id, destination)) in slots.into_iter().enumerate() {
            self.host_admit_selection_command(player, vec![id], false);
            let command = GameCommand {
                command_type: CommandType::MoveTo { destination, waypoints: Vec::new() },
                player_id: player,
                command_id: 0,
                timestamp,
                selected_units: vec![id],
                modifier_keys: Default::default(),
            };
            if index == 0 {
                self.host_admit_user_command(command);
            } else {
                self.orders.planned_orders.clear_for(&[id]);
                self.queue_ground_order(command);
            }
        }
        self.host_admit_selection_command(player, selected, false);
        self.mark_move_destination(center);
        true
    }

    pub(super) fn modern_shift_order(&self) -> bool {
        self.modern_camera_enabled()
            && self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift))
            && self.live_multiplayer.is_none()
            && matches!(
                self.game_logic.game_mode(),
                GameMode::SinglePlayer | GameMode::Skirmish
            )
    }

    /// Under construction, waiting its turn, or ordered this very moment.
    pub(super) fn builder_has_a_site(&self, builder: ObjectId) -> bool {
        self.modern_production_enabled()
            && (self.game_logic.host_object(builder).is_some_and(|o| o.dozer_task_build_target().is_some())
                || self.orders.planned_orders.points(builder).next().is_some()
                || self.game_logic.command_queue.iter().any(|order| {
                    order.selected_units.contains(&builder)
                        && matches!(order.command_type, CommandType::DozerConstruct { .. } | CommandType::DozerConstructLineFacing { .. })
                }))
    }

    pub(super) fn mark_move_destination(&mut self, mut point: Vec3) {
        if self.modern_camera_enabled() && point.is_finite() {
            point.y = point.y.max(self.game_logic.raw_terrain_ground_height_at(point));
            self.orders.planned_orders.move_feedback = Some((point, crate::platform::MonotonicInstant::now()));
        }
    }

    pub(super) fn plan_user_order(&mut self, command: GameCommand, append: bool) -> Option<GameCommand> {
        if command.player_id != self.local_player_id_for_ui() {
            return Some(command);
        }
        // Acknowledge the input once, including queued moves. Path updates and
        // delayed execution of a Shift order must never restart the animation.
        if !command.selected_units.is_empty()
            && let Some(destination) = movement_order_point(&command.command_type)
        {
            self.mark_move_destination(destination);
        }
        if replaces_plan(&command.command_type) {
            self.orders.squad_care.release(&command.selected_units);
        }
        self.orders.planned_orders.admit(
            &self.game_logic,
            command,
            append,
            self.pointer.mouse_world_position,
        )
    }

    pub(super) fn issue_ready_orders(&mut self) {
        self.tick_squad_care();
        if self.orders.planned_orders.entries.is_empty() {
            return;
        }
        if !self.modern_camera_enabled()
            || self.live_multiplayer.is_some()
            || !matches!(
                self.game_logic.game_mode(),
                GameMode::SinglePlayer | GameMode::Skirmish
            )
        {
            self.orders.planned_orders = Default::default();
            return;
        }
        if !self.host_effective_input_enabled() || !self.game_logic.command_queue.is_empty() {
            return;
        }
        #[cfg(gpui_menu_native)]
        let (reassigned, deferred) = {
            let (lo, hi) = self.presentation_world_bounds();
            let world = &self.game_logic;
            let frame = self.last_presentation_frame.as_deref();
            self.orders.planned_orders.recover_builders(
                world,
                |orders, template, site| {
                    super::quick_build::choose_builder(world, frame?, orders, template, site, hi - lo, true)
                },
            )
        };
        let ready = self.orders.planned_orders.ready(&self.game_logic);
        #[cfg(gpui_menu_native)]
        {
            for (template, facing, site) in deferred {
                self.return_build_to_plan(template, facing, site);
            }
            if reassigned > 0 {
                self.host_push_info_message("Builder lost · Construction reassigned nearby");
            }
        }
        for order in ready {
            // C++ replay messages resolve the issuing player's selection at
            // dispatch. A queued order can mature long after the human selects
            // a different squad. Preserve both lists without changing the HUD.
            let player = order.player_id;
            let current = self.ui_selected_ids(player);
            if current == order.selected_units {
                self.host_queue_command(order);
            } else {
                self.host_admit_selection_command(player, order.selected_units.clone(), false);
                self.host_queue_command(order);
                self.host_admit_selection_command(player, current, false);
            }
        }
    }
}

// Use ProductionExitUpdate's actual local X/Y floor coordinates. Factories
// often open on a side, not along local +X. Ignore a zero/vertical-only exit.
#[cfg(feature = "game_client")]
fn factory_exit_arrow(
    origin: Vec3,
    facing: f32,
    start: [f32; 3],
    rally: [f32; 3],
) -> Option<[Vec3; 4]> {
    let hull = glam::Mat4::from_rotation_y(facing);
    let point =
        |[x, y, _]: [f32; 3]| origin + Vec3::Y * 1.5 + hull.transform_vector3(Vec3::new(x, 0., y));
    let start = point(start);
    let end = point(rally);
    let direction = (end - start).try_normalize()?;
    let tip = end + direction * 12.;
    let side = direction.cross(Vec3::Y) * 5.;
    let base = tip - direction * 7.;
    Some([start, tip, base + side, base - side])
}

/// A rally marker predates the unit, so its exact path and radius are not
/// available yet. Route the preview around the producer in local X/Z space.
/// A convex rectangle needs at most two adjacent corners after the exit.
#[cfg(feature = "game_client")]
fn rally_bends(exit: glam::Vec2, goal: glam::Vec2, half: glam::Vec2) -> Vec<glam::Vec2> {
    use glam::Vec2;
    let clear = |a: Vec2, b: Vec2| {
        a.x.min(b.x) >= half.x || a.x.max(b.x) <= -half.x
            || a.y.min(b.y) >= half.y || a.y.max(b.y) <= -half.y
    };
    if clear(exit, goal) || goal.abs().cmplt(half).all() {
        return Vec::new();
    }
    // Opposite half-planes can still have a direct leg past a corner.
    let segment = goal - exit;
    let normal = segment.perp();
    if normal.dot(exit).abs() >= normal.abs().dot(half) {
        return Vec::new();
    }
    let corners = [half, Vec2::new(-half.x, half.y), -half, Vec2::new(half.x, -half.y)];
    let mut best = f32::INFINITY;
    let mut route = Vec::with_capacity(2);
    for a in corners {
        if !clear(exit, a) { continue; }
        for b in corners {
            if !clear(a, b) || !clear(b, goal) { continue; }
            let cost = exit.distance(a) + a.distance(b) + b.distance(goal);
            if cost < best {
                best = cost;
                route.clear();
                if a != exit && a != goal { route.push(a); }
                if b != a && b != goal && b != exit { route.push(b); }
            }
        }
    }
    route
}

#[cfg(feature = "game_client")]
fn factory_rally_preview(
    world: &GameLogic, actor: &Object, rally: Vec3,
    known: &mut std::collections::HashMap<ObjectId, crate::game_logic::rally_route::Route>,
) -> crate::presentation_frame::waypoint_overlay::WaypointOverlayPath {
    use crate::presentation_frame::waypoint_overlay::{WaypointOverlayPath, WaypointPathStyle};
    use glam::Vec2;
    let mut path = WaypointOverlayPath {
        origin: actor.get_position() + Vec3::Y,
        goals: Vec::with_capacity(4),
        style: WaypointPathStyle::Rally,
    };
    if let Some(exit) = actor.get_template().construction.production_exit_metadata {
        let thing = actor.thing();
        let [x, y, z] = exit.unit_create_point;
        path.origin = thing.transform_point(Vec3::new(x, z, y)) + Vec3::Y;
        let cell = generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
        let [u, v, _] = if exit.is_supply_center() {
            exit.natural_rally_point
        } else {
            exit.natural_rally_point_with_path_offset(cell)
        };
        let (major, minor, _) = world.structure_place_footprint(&actor.identity.template_name);
        let half = Vec2::new(major, minor) + Vec2::splat(cell * 0.5);
        let local = |p: Vec2| thing.transform_point(Vec3::new(p.x, 0., p.y)) + Vec3::Y;
        let door = Vec2::new(u, v);
        if door != Vec2::ZERO {
            path.goals.push(local(door));
            // The same way out that the soldiers take.
            let outside = world.factory_gate(actor);
            path.goals.extend(outside.map(|p| p + Vec3::Y));
            let flat = |p: Vec3| Vec2::new(p.x, p.z);
            let (gate, flag) = (outside.map_or(flat(local(door)), flat), flat(rally));
            let grid = &world.pathfinding_system.grid;
            if !known.get(&actor.id).is_some_and(|route| route.valid(grid, gate, flag)) {
                let wide = if actor.is_kind_of(crate::game_logic::KindOf::FSBarracks) { crate::game_logic::rally_route::SOLDIER } else { 8. };
                match crate::game_logic::rally_route::Route::find(grid, gate, flag, wide) {
                    Some(route) => { known.insert(actor.id, route); }
                    None => { known.remove(&actor.id); }
                }
            }
            if let Some(found) = known.get(&actor.id) {
                let mut route = vec![flat(path.origin), flat(local(door))];
                route.extend(outside.map(flat));
                route.extend(&found.bends);
                route.push(flag);
                path.goals = crate::game_logic::rally_route::rounded(&route)[1..].iter().map(|p| Vec3::new(p.x, rally.y + 1., p.y)).collect();
                return path;
            }
            let delta = rally - actor.get_position();
            let goal = Vec2::new(delta.dot(local(Vec2::X) - local(Vec2::ZERO)),
                delta.dot(local(Vec2::Y) - local(Vec2::ZERO)));
            path.goals.extend(rally_bends(door, goal, half).into_iter().map(local));
        }
    }
    path.goals.push(rally + Vec3::Y);
    path
}

/// A queued blueprint has no simulation object yet. Draw its authored
/// footprint with the same local +X to -Z rotation as placement legality.
#[cfg(feature = "game_client")]
fn construction_outline(
    center: Vec3,
    orientation: f32,
    (major, minor, is_box): (f32, f32, bool),
) -> crate::presentation_frame::waypoint_overlay::WaypointOverlayPath {
    use crate::presentation_frame::waypoint_overlay::{WaypointOverlayPath, WaypointPathStyle};
    let rotation = glam::Quat::from_rotation_y(orientation);
    let world = |x, z| center + rotation * Vec3::new(x, 1.5, z);
    let (origin, goals) = if is_box {
        let start = world(-major, -minor);
        (start, vec![world(major, -minor), world(major, minor), world(-major, minor), start])
    } else {
        let start = world(major, 0.);
        let mut goals = Vec::with_capacity(24);
        for i in 1..24 {
            let (sin, cos) = (std::f32::consts::TAU * i as f32 / 24.).sin_cos();
            goals.push(world(major * cos, major * sin));
        }
        goals.push(start);
        (start, goals)
    };
    WaypointOverlayPath { origin, goals, style: WaypointPathStyle::Rally }
}

#[cfg(feature = "game_client")]
impl CnCGameEngine {
    fn modern_route_cursor(&self, hovered: Option<ObjectId>) -> Option<Vec3> {
        if !self.modern_shift_order()
            || !self.pointer.use_alternate_mouse
            || self.game_logic.selection.selected_objects.is_empty()
            || self.orders.pending_map_command.is_some()
            || self.orders.pending_structure_placement.is_some()
            || self.keyboard.meta_force_move_held
            || self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control))
            || self.selection.is_dragging
            || self.pointer.is_rmb_scrolling
            || self.pointer.is_mmb_rotating
            || !self.pointer.mouse_cursor_seen
            || hovered.is_some()
            || !self.host_effective_input_enabled()
            || self.game_logic.cinematic_letterbox()
            || self.host_quit_menu_blocks_world_selection()
            || self.control.chat_panel.is_open()
        {
            return None;
        }
        if !self.inside_tactical_view(self.pointer.mouse_position)
            || self.host_pixel_blocked_by_opaque_window(self.pointer.mouse_position)
        {
            return None;
        }
        self.mouse_world_position_at_screen(self.pointer.mouse_position)
    }

    pub(super) fn modern_order_paths(
        &self,
        hovered: Option<ObjectId>,
    ) -> Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath> {
        use crate::presentation_frame::waypoint_overlay::{WaypointOverlayPath, WaypointPathStyle};
        let mut paths = self.orders.planned_orders.paths(
            &self.game_logic, hovered, self.modern_route_cursor(hovered),
        );
        // Lie on the ground instead of cutting through hills.
        for path in &mut paths {
            if path.style != WaypointPathStyle::Rally { continue; }
            let mut last = path.origin;
            let mut draped = Vec::with_capacity(path.goals.len() * 2);
            for goal in std::mem::take(&mut path.goals) {
                let steps = (last.with_y(0.).distance(goal.with_y(0.)) / 25.).ceil().clamp(1., 40.);
                draped.extend((1..=steps as usize).map(|i| {
                    let p = last.lerp(goal, i as f32 / steps);
                    p.with_y(self.sample_presentation_height_under(p.with_y(0.)) + 1.)
                }));
                last = goal;
            }
            path.goals = draped;
        }
        if let Some((origin, start)) = self.orders.planned_orders.move_feedback
            && let Some(marker) = WaypointOverlayPath::move_marker(origin, start.elapsed())
        {
            paths.push(marker);
        }
        paths.extend(self.foresight_paths());
        if let Some(preview) = self.orders.pending_structure_placement.as_ref()
            && let Some(exit) = self
                .game_logic
                .get_templates()
                .get(&preview.template)
                .and_then(|template| template.construction.production_exit_metadata)
            && let Some([start, tip, left, right]) = factory_exit_arrow(
                self.placement_origin(preview.anchor),
                preview.facing,
                exit.unit_create_point,
                exit.natural_rally_point,
            )
        {
            // Direction only. The authoritative pathfinder still chooses the
            // exact walkable cell for the produced unit after it emerges.
            paths.push(WaypointOverlayPath {
                origin: start,
                goals: vec![tip],
                style: WaypointPathStyle::Rally,
            });
            paths.push(WaypointOverlayPath {
                origin: left,
                goals: vec![tip, right],
                style: WaypointPathStyle::Rally,
            });
        }
        paths
    }
}

#[cfg(feature = "game_client")]
fn show_move_route(index: usize, count: usize) -> bool {
    const LIMIT: usize = 4;
    if count <= LIMIT {
        return true;
    }
    // Pick one member per band, rotating the offset so regular formations
    // don't always show the same column.
    let band = index * LIMIT / count;
    let start = (band * count).div_ceil(LIMIT);
    let end = ((band + 1) * count).div_ceil(LIMIT);
    index == start + band % (end - start)
}

#[cfg(feature = "game_client")]
impl PlannedOrders {
    fn paths(
        &self,
        world: &GameLogic,
        hovered: Option<ObjectId>,
        cursor: Option<Vec3>,
    ) -> Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath> {
        use crate::presentation_frame::waypoint_overlay::{
            self, WaypointOverlayPath, WaypointPathStyle,
        };
        // Preserve Pathfinder/Listening Outpost reveal rules while showing
        // selected friendly routes outside the original Alt plotting mode.
        let mut paths = waypoint_overlay::capture(world, false, hovered);
        // One tentative leg for the whole group. A separate line from every
        // soldier would bury the terrain when ordering a large formation.
        let mut preview_sum = Vec3::ZERO;
        let mut preview_count = 0usize;
        let group_size = world.selection.selected_objects.len();
        let mut rallies = self.rallies.borrow_mut();
        rallies.retain(|id, _| world.selection.selected_objects.contains(id));
        for (index, &id) in world.selection.selected_objects.iter().enumerate() {
            let Some(actor) = world.host_object(id) else {
                continue;
            };
            if !world.is_object_locally_controlled(id)
                || !actor.is_alive()
                || actor.is_kind_of(crate::game_logic::KindOf::IgnoredInGui)
            {
                continue;
            }
            if let Some(rally) = actor.rally_point_for_exit().filter(|p| p.is_finite()) {
                paths.push(factory_rally_preview(world, actor, rally, &mut rallies));
            }
            let mut goals = waypoint_overlay::active_goals(actor)
                .unwrap_or_default()
                .to_vec();
            // Ordinary moves have no FollowPath list. Start at the live
            // optimized cursor so a turn never draws back to an old cell.
            // Sample a stable spread across large selections. Explicit orders
            // stay visible and arriving units never reshuffle the other lines.
            if goals.is_empty() && show_move_route(index, group_size)
                && matches!(actor.ai_state(), AIState::Moving | AIState::AttackMoving)
                && actor.movement.target_position.is_some()
                && !actor.motion.navigation.waiting_for_path
            {
                let movement = &actor.movement;
                // The lead moves each tick and can switch back to the bend
                // when clearance is tight. Only the committed route is a plan.
                goals.extend(world.route_intercept(actor));
                goals.extend(movement.path.iter_from_raw(movement.path_cursor.current())
                    .take(waypoint_overlay::MAX_RIBBON_GOALS)
                    .map(|(_, node)| node.position));
            }
            let mut pending = self.points(id).peekable();
            let preview = cursor.is_some() && actor.can_move() && !actor.is_contained();
            if goals.is_empty() && (pending.peek().is_some() || preview) {
                let construction = actor
                    .dozer_task_build_target()
                    .filter(|&target| world.is_object_locally_controlled(target))
                    .and_then(|target| world.host_object(target))
                    .map(|building| building.get_position());
                let moving = actor.motion.navigation.waiting_for_path
                    || matches!(actor.ai_state(), AIState::Moving | AIState::AttackMoving);
                if pending.peek().is_some() || moving {
                    goals.extend(construction.or(actor.motion.navigation.requested_destination));
                } else {
                    goals.extend(construction);
                }
            }
            goals.extend(pending);
            if preview {
                preview_sum += goals.last().copied().unwrap_or_else(|| actor.get_position());
                preview_count += 1;
            }
            if !goals.is_empty() {
                paths.push(WaypointOverlayPath {
                    origin: actor.get_position(),
                    goals,
                    style: if group_size > 1 {
                        WaypointPathStyle::GroupRoute
                    } else {
                        WaypointPathStyle::ModernRoute
                    },
                });
            }
        }
        if let Some(cursor) = cursor.filter(|p| p.is_finite() && preview_count > 0) {
            let origin = preview_sum / preview_count as f32;
            if origin.distance_squared(cursor) > 1. {
                paths.push(WaypointOverlayPath {
                    origin: origin + Vec3::Y,
                    goals: vec![cursor + Vec3::Y],
                    style: WaypointPathStyle::Rally,
                });
            }
        }
        // With the modern interface a waiting building shows as a ghost.
        #[cfg(not(gpui_menu_native))]
        for order in &self.entries {
            if let CommandType::DozerConstruct {
                template_name,
                location,
                orientation,
            } = &order.command.command_type
                && order.command.selected_units.iter().any(|id| {
                    world.selection.selected_objects.contains(id)
                        && world.is_object_locally_controlled(*id)
                        && world.host_object(*id).is_some_and(|actor| actor.is_alive())
                })
            {
                paths.push(construction_outline(
                    *location, *orientation, world.structure_place_footprint(template_name),
                ));
            }
        }
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    #[cfg(feature = "game_client")]
    #[test]
    fn rally_preview_routes_behind_the_nearer_factory_side() {
        use glam::Vec2;
        let half = Vec2::new(30., 20.);
        let door = Vec2::new(0., -40.);
        for sign in [-1., 1.] {
            let goal = Vec2::new(sign * 10., 60.);
            assert_eq!(rally_bends(door, goal, half),
                [Vec2::new(sign * 30., -20.), Vec2::new(sign * 30., 20.)]);
        }
        assert!(rally_bends(door, Vec2::new(10., -80.), half).is_empty());
        assert!(rally_bends(door, Vec2::new(120., 0.), half).is_empty());
        assert_eq!(rally_bends(door, Vec2::new(40., 0.), half), [Vec2::new(30., -20.)]);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn placement_arrow_tracks_the_authored_factory_door_while_rotating() {
        let spawn = [0., -25., 0.];
        let rally = [0., -60., 0.];
        let [start, tip, _, _] = factory_exit_arrow(Vec3::ZERO, 0., spawn, rally).unwrap();
        assert_eq!(start.z, -25.);
        assert!(tip.z < -60.);
        let [_, tip, _, _] =
            factory_exit_arrow(Vec3::ZERO, std::f32::consts::FRAC_PI_2, spawn, rally).unwrap();
        assert!(tip.x < -60. && tip.z.abs() < 1e-4);
        assert_eq!(factory_exit_arrow(Vec3::ZERO, 0., spawn, spawn), None);
    }

    fn fixture() -> GameLogic {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        for id in [ObjectId(7), ObjectId(8)] {
            let mut template = ThingTemplate::new("PlannedOrdersFixture");
            template.set_health(100.);
            template.add_kind_of(KindOf::Vehicle);
            let mut actor = Object::new(template, id, Team::USA);
            actor.owner_player_id = Some(0);
            world.add_object(actor);
        }
        world
    }

    fn click(actor: u32, command_type: CommandType) -> GameCommand {
        GameCommand {
            command_type,
            player_id: 0,
            command_id: 0,
            timestamp: std::time::SystemTime::UNIX_EPOCH,
            selected_units: vec![ObjectId(actor)],
            modifier_keys: Default::default(),
        }
    }

    #[test]
    fn formation_drag_preserves_unit_order_and_rejects_a_tap_or_single_unit() {
        let mut world = fixture();
        let place = |world: &mut GameLogic, id, pos| {
            let (actor, partition) = world.host_object_and_partition_mut(ObjectId(id)).unwrap();
            actor.set_position_with_partition_owner(pos, 0, &mut Default::default(), partition);
        };
        place(&mut world, 7, Vec3::new(90., 0., 20.));
        place(&mut world, 8, Vec3::new(10., 0., 20.));
        let left = Vec3::new(20., 0., 60.);
        let right = Vec3::new(100., 0., 60.);
        let bounds = (Vec3::ZERO, Vec3::splat(150.));
        assert!(FormationDrag::capture(&world, vec![ObjectId(7)], left).is_none());
        let drag = FormationDrag::capture(&world, vec![ObjectId(7), ObjectId(8)], left).unwrap();
        assert!(drag.destinations(left, bounds).is_empty());
        assert_eq!(drag.destinations(right, bounds), [(ObjectId(8), left), (ObjectId(7), right)]);
        // The same preview must remain stable while the units cross.
        place(&mut world, 7, Vec3::ZERO);
        assert_eq!(drag.destinations(right, bounds)[1], (ObjectId(7), right));
        assert!(world.command_queue.is_empty());
        world.host_object_mut(ObjectId(7)).unwrap().owner_player_id = Some(2);
        assert!(FormationDrag::eligible(&world, ObjectId(7)).is_none());
    }

    #[test]
    fn formation_drag_offsets_rows_at_map_edges_without_piling_up() {
        let drag = FormationDrag {
            anchor: Vec3::new(12., 0., 2.),
            movers: (0..5).map(|i| (ObjectId(i), Vec3::new(12. * i as f32, 0., 0.))).collect(),
            selected: (0..5).map(ObjectId).collect(),
            spacing: 12.,
        };
        let slots = drag.destinations(Vec3::new(24., 0., 2.), (Vec3::ZERO, Vec3::splat(80.)));
        assert_eq!(slots.len(), 5);
        for (i, (_, pos)) in slots.iter().enumerate() {
            assert!(pos.z >= 0. && pos.z <= 24.);
            for (_, earlier) in &slots[..i] {
                assert!(earlier.distance(*pos) >= drag.spacing);
            }
        }
        assert_eq!(slots[4].1.x, 18.);
    }

    #[test]
    fn mixed_shift_orders_follow_the_assigned_builder_and_independent_groups() {
        let mut world = fixture();
        let builder = ObjectId(7);
        let build = CommandType::DozerConstruct {
            template_name: "Factory".into(),
            location: Vec3::X * 50.,
            orientation: 1.2,
        };
        let repair = CommandType::Repair {
            target_id: ObjectId(8),
        };
        let attack = CommandType::AttackObject {
            target_id: ObjectId(9),
        };
        let mut plan = PlannedOrders::default();
        assert!(!plan.wait_for_previous(&world, &click(7, build.clone())));
        world.command_queue.push_back(click(7, build.clone()));
        assert!(plan.wait_for_previous(&world, &click(7, repair.clone())));
        world.command_queue.clear();
        world
            .host_object_mut(builder)
            .unwrap()
            .set_dozer_task_build_target(Some(ObjectId(8)));
        for (actor, kind) in [(7, repair.clone()), (7, build.clone()), (8, attack.clone())] {
            plan.entries.push(PlannedOrder {
                command: click(actor, kind),
                point: Vec3::Z,
            });
        }
        assert_eq!(plan.ready(&world)[0].command_type, attack);
        assert!(plan.ready(&world).is_empty());
        world
            .host_object_mut(builder)
            .unwrap()
            .set_dozer_task_build_target(None);
        let ready = plan.ready(&world);
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].command_type, repair);
        assert_eq!(plan.ready(&world)[0].command_type, build);
        assert!(plan.ready(&world).is_empty());
    }

    #[test]
    fn clear_routes_preserves_work_attacks_and_other_group_members() {
        let mut plan = PlannedOrders::default();
        let build = CommandType::DozerConstruct {
            template_name: "Factory".into(),
            location: Vec3::X,
            orientation: 0.,
        };
        let repair = CommandType::Repair {
            target_id: ObjectId(9),
        };
        let attack = CommandType::AttackObject {
            target_id: ObjectId(10),
        };
        let waypoint = CommandType::AddWaypoint {
            destination: Vec3::Z,
        };
        for order in [
            build.clone(),
            waypoint.clone(),
            repair.clone(),
            CommandType::ForceMoveTo {
                destination: Vec3::Y,
            },
            attack.clone(),
        ] {
            let point = order_point(&order, Vec3::ZERO).unwrap();
            let mut command = click(7, order);
            if command.command_type == waypoint {
                command.selected_units.push(ObjectId(8));
            }
            plan.entries.push(PlannedOrder { command, point });
        }
        assert!(plan.clear_routes_for(&[ObjectId(7)]));
        assert!(!plan.clear_routes_for(&[ObjectId(7)]));
        assert_eq!(plan.points(ObjectId(8)).collect::<Vec<_>>(), [Vec3::Z]);
        let remaining: Vec<_> = plan
            .entries
            .iter()
            .filter(|entry| entry.command.selected_units.contains(&ObjectId(7)))
            .map(|entry| entry.command.command_type.clone())
            .collect();
        assert_eq!(remaining, [build, repair, attack]);
        assert_eq!(plan.entries.len(), 4);
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn modern_routes_keep_remaining_bends_when_selection_expands() {
        let mut world = fixture();
        let id = ObjectId(7);
        let unit = world.host_object_mut(id).unwrap();
        unit.set_ai_state(
            AIState::Moving,
            1,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let bend = Vec3::X * 15.;
        let end = bend + Vec3::Z * 60.;
        unit.movement.path.push(Vec3::ZERO);
        unit.movement.path.push(bend);
        unit.movement.path.push(end);
        unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
        unit.movement.target_position = Some(bend);
        world.selection.selected_objects = vec![id];
        let plan = PlannedOrders::default();
        assert_eq!(plan.paths(&world, None, None)[0].goals, [bend, end]);
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let aim = bend + Vec3::Z * 4.;
        world.host_object_mut(id).unwrap().movement.target_position = Some(aim);
        assert_eq!(plan.paths(&world, None, None)[0].goals, [bend, end]);
        world.host_object_mut(id).unwrap().movement.target_position = Some(aim + Vec3::X);
        assert_eq!(plan.paths(&world, None, None)[0].goals, [bend, end]);
        let unit = world.host_object_mut(id).unwrap();
        unit.movement.path_cursor.advance(&unit.movement.path);
        assert_eq!(plan.paths(&world, None, None)[0].goals, [end]);
        world.selection.selected_objects.push(ObjectId(8));
        assert_eq!(plan.paths(&world, None, None)[0].goals, [end]);
        let other = world.host_object_mut(ObjectId(8)).unwrap();
        other.set_ai_state(
            AIState::AttackMoving,
            1,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let flank = end + Vec3::X * 8.;
        other.movement.path.push(Vec3::ZERO);
        other.movement.path.push(flank);
        other.movement.path_cursor = other.movement.path.cursor_at_ordinal(1);
        other.movement.target_position = Some(flank);
        let routes = plan.paths(&world, None, None);
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].goals, [end]);
        assert_eq!(routes[1].goals, [flank]);
        for n in [1, 3, 4, 5, 31, 44, 64, 256] {
            assert_eq!((0..n).filter(|&i| show_move_route(i, n)).count(), n.min(4));
        }
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn planned_routes_extend_live_waypoints_and_outlive_neither_stop_nor_selection() {
        let mut world = fixture();
        let actor = ObjectId(7);
        let first = Vec3::X * 50.;
        let next = Vec3::Z * 70.;
        world
            .host_object_mut(actor)
            .unwrap()
            .unit_ai_runtime
            .start_follow_path(vec![first]);
        world.selection.selected_objects = vec![actor];
        let mut plan = PlannedOrders::default();
        let mut command = click(
            7,
            CommandType::AttackMoveTo {
                destination: next,
                max_shots: -1,
            },
        );
        command.selected_units.push(ObjectId(8));
        plan.entries.push(PlannedOrder {
            command,
            point: next,
        });
        assert_eq!(plan.paths(&world, None, None)[0].goals, [first, next]);
        let pointer = Vec3::new(60., 0., 90.);
        let paths = plan.paths(&world, None, Some(pointer));
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[1].origin, next + Vec3::Y);
        assert_eq!(paths[1].goals, [pointer + Vec3::Y]);
        assert_eq!(plan.points(actor).collect::<Vec<_>>(), [next]);
        world.selection.selected_objects.clear();
        assert!(plan.paths(&world, None, Some(pointer)).is_empty());
        plan.clear_for(&[actor]);
        world.selection.selected_objects.push(actor);
        assert_eq!(plan.paths(&world, None, None)[0].goals, [first]);
        assert_eq!(plan.ready(&world)[0].selected_units, [ObjectId(8)]);
    }

    #[cfg(gpui_menu_native)]
    #[test]
    fn planning_reassigns_only_lost_workers_and_keeps_site_order() {
        let world = fixture();
        let mut plan = PlannedOrders::default();
        for (actor, x) in [(99, 1.), (7, 2.), (99, 3.), (99, 4.)] {
            let location = Vec3::X * x;
            plan.entries.push(PlannedOrder {
                command: click(actor, CommandType::DozerConstruct {
                    template_name: "Factory".into(),
                    location,
                    orientation: 0.5,
                }),
                point: location,
            });
        }
        let result = plan.recover_builders(&world, |orders, template, site| {
            assert_eq!(template, "Factory");
            assert_ne!(site.x, 2.);
            if site.x == 3. {
                assert_eq!(orders.points(ObjectId(8)).count(), 1);
            }
            (site.x < 4.).then_some(ObjectId(8))
        });
        assert_eq!(result, (2, vec![("Factory".to_string(), 0.5, Vec3::X * 4.)]));
        let ready = plan.ready(&world);
        assert_eq!(ready.len(), 2);
        assert_eq!(ready[0].selected_units, [ObjectId(8)]);
        assert_eq!(ready[1].selected_units, [ObjectId(7)]);
        assert_eq!(plan.pending_buildings().collect::<Vec<_>>(), [("Factory", 0.5, Vec3::X * 3.)]);
    }

    #[cfg(gpui_menu_native)]
    #[test]
    fn modern_undo_waiting_site_is_scoped_to_one_builder_and_never_removes_moves() {
        let mut plan = PlannedOrders::default();
        for (id, x) in [(7, 1.), (7, 2.), (8, 3.)] {
            let location = Vec3::X * x;
            plan.entries.push(PlannedOrder {
                command: click(
                    id,
                    CommandType::DozerConstruct {
                        template_name: "Factory".into(),
                        location,
                        orientation: 0.,
                    },
                ),
                point: location,
            });
        }
        plan.entries.push(PlannedOrder {
            command: click(
                7,
                CommandType::MoveTo {
                    destination: Vec3::Z,
                    waypoints: vec![],
                },
            ),
            point: Vec3::Z,
        });
        assert!(plan.undo_waiting_site(ObjectId(7)));
        assert_eq!(plan.waiting_sites(ObjectId(7)).collect::<Vec<_>>(), [Vec3::X]);
        assert!(plan.undo_waiting_site(ObjectId(7)));
        assert!(!plan.undo_waiting_site(ObjectId(7)));
        assert_eq!(plan.points(ObjectId(7)).collect::<Vec<_>>(), [Vec3::Z]);
        assert_eq!(plan.waiting_sites(ObjectId(8)).collect::<Vec<_>>(), [Vec3::X * 3.]);
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn queued_blueprints_rotate_and_disappear_on_cancel() {
        use crate::presentation_frame::waypoint_overlay::WaypointPathStyle;
        let location = Vec3::new(40., 8., 70.);
        let facing = std::f32::consts::FRAC_PI_2;
        let outline = construction_outline(location, facing, (30., 10., true));
        assert!(outline.origin.abs_diff_eq(Vec3::new(30., 9.5, 100.), 0.001));
        assert_eq!(outline.goals.last(), Some(&outline.origin));
        let circle = construction_outline(location, facing, (16., 16., false));
        assert_eq!(circle.goals.last(), Some(&circle.origin));
        assert!(circle.goals.iter().all(|p| (p.distance(location + Vec3::Y * 1.5) - 16.).abs() < 0.001));
        let mut world = fixture();
        let mut plan = PlannedOrders::default();
        plan.entries.push(PlannedOrder {
            command: click(
                7,
                CommandType::DozerConstruct {
                    template_name: "Factory".into(),
                    location,
                    orientation: facing,
                },
            ),
            point: location,
        });
        world.selection.selected_objects = vec![ObjectId(8)];
        assert!(plan.paths(&world, None, None).is_empty());
        world.selection.selected_objects = vec![ObjectId(7)];
        let paths = plan.paths(&world, None, None);
        assert_eq!(paths[0].style, WaypointPathStyle::ModernRoute);
        assert_eq!(paths[0].goals, [location]);
        // A native ghost replaces the footprint, never the builder's route.
        assert_eq!(plan.sites().collect::<Vec<_>>(), [("Factory", location, facing)]);
        #[cfg(gpui_menu_native)]
        assert_eq!(paths.len(), 1);
        #[cfg(not(gpui_menu_native))]
        {
            assert_eq!(paths.len(), 2);
            assert_eq!(paths[1], construction_outline(
                location, facing, world.structure_place_footprint("Factory"),
            ));
        }
        plan.clear_for(&world.selection.selected_objects);
        assert!(plan.paths(&world, None, None).is_empty());
        assert!(plan.sites().next().is_none());
    }
}

fn near_segment(p: glam::Vec2, a: glam::Vec2, b: glam::Vec2) -> f32 {
    let line = b - a;
    let t = ((p - a).dot(line) / line.length_squared().max(0.001)).clamp(0., 1.);
    p.distance(a + t * line)
}

impl CnCGameEngine {
    pub(super) fn planning_gesture_enabled(&self) -> bool {
        self.modern_production_enabled()
            && !self.presentation_or_boot_in_replay_game()
            && self.orders.pending_map_command.is_none()
            && self.orders.pending_structure_placement.is_none()
            && !self.control.chat_panel.is_open()
            && !self.game_logic.cinematic_letterbox()
            && !self.host_quit_menu_blocks_world_selection()
            && self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control))
            && self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt))
    }

    fn plan_pixel(&self, position: Vec3) -> Option<glam::Vec2> {
        let cam = &self.game_logic.view.session_view.camera;
        let q = cam.projection_matrix * cam.view_matrix * position.extend(1.);
        let (x, y, w, h) = cam.viewport.pixel_rect();
        (q.w > 0. && q.z >= 0. && q.z <= q.w).then(|| {
            glam::vec2(
                x + w * 0.5 * (1. + q.x / q.w),
                y + h * 0.5 * (1. - q.y / q.w),
            )
        })
    }

    pub(super) fn finish_planning_gesture(&mut self, anchor: (f32, f32)) {
        if !self.modern_production_enabled()
            || self.presentation_or_boot_in_replay_game()
            || !self.inside_tactical_view(self.pointer.mouse_position)
            || self.host_pixel_blocked_by_opaque_window(self.pointer.mouse_position)
        {
            return;
        }
        let start = glam::Vec2::from(anchor);
        let end = glam::Vec2::from(self.pointer.mouse_position);
        let player = self.current_player_id;
        let selected = self.ui_selected_ids(player);
        let make = |id, command_type| GameCommand {
            command_type,
            player_id: player,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: vec![id],
            modifier_keys: Default::default(),
        };
        if let [id] = selected.as_slice()
            && let Some(unit) = FormationDrag::eligible(&self.game_logic, *id)
            && let Some(route) = crate::presentation_frame::waypoint_overlay::active_goals(unit)
        {
            let Some(point) = self
                .mouse_world_position_at_screen(self.pointer.mouse_position)
                .filter(|p| p.is_finite())
            else {
                return;
            };
            let Some(goals) = edit_route(unit.get_position(), route, start, end, point, |p| {
                self.plan_pixel(p)
            }) else {
                self.host_push_info_message(
                    "Drag a waypoint or a route segment. Click a waypoint to remove it.",
                );
                return;
            };
            // Reissue the remaining suffix using recordable commands. Pending
            // non-movement jobs stay on the same actor.
            if goals.is_empty() {
                self.host_queue_command(make(*id, CommandType::Stop));
            }
            for (i, destination) in goals.into_iter().enumerate() {
                self.host_queue_command(make(
                    *id,
                    if i == 0 {
                        CommandType::MoveTo {
                            destination,
                            waypoints: Vec::new(),
                        }
                    } else {
                        CommandType::AddWaypoint { destination }
                    },
                ));
            }
            return;
        }
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let mut workers = Vec::new();
        let mut targets = Vec::new();
        let mut reserved = HashSet::new();
        for c in &self.game_logic.command_queue {
            if let CommandType::Repair { target_id } = c.command_type {
                reserved.insert(target_id);
            }
        }
        for o in &frame.objects {
            if !frame.is_owned_by_local(o) {
                continue;
            }
            let Some(unit) = self.game_logic.host_object(o.id) else {
                continue;
            };
            if let Some(id) = unit.dozer_task_repair_target() {
                reserved.insert(id);
            }
            if super::selection::modern_idle_builder(frame, o)
                && unit.can_repair()
                && self.orders.planned_orders.points(o.id).next().is_none()
                && !self
                    .game_logic
                    .command_queue
                    .iter()
                    .any(|c| c.selected_units.contains(&o.id))
            {
                workers.push((0usize, o.position, o.id));
            }
            if o.is_structure
                && !o.destroyed
                && !o.construction.sold
                && !o.construction.under_construction
                && unit.active_body_ledger.health.current < unit.active_body_ledger.health.maximum
                && !unit.life.rebuild_hole.present
                && let Some(p) = self.plan_pixel(o.position)
                && p.cmpge(start.min(end) - glam::Vec2::splat(3.)).all()
                && p.cmple(start.max(end) + glam::Vec2::splat(3.)).all()
            {
                targets.push((o.id, o.position));
            }
        }
        for entry in &self.orders.planned_orders.entries {
            if let CommandType::Repair { target_id } = entry.command.command_type {
                reserved.insert(target_id);
            }
        }
        targets.sort_by_key(|(id, _)| id.0);
        let (lo, hi) = self.presentation_world_bounds();
        let mut count = 0;
        let mut outside = 0;
        for (target_id, point) in targets {
            if reserved.contains(&target_id) {
                continue;
            }
            let Some((_, (load, _, id))) = workers
                .iter_mut()
                .filter_map(|worker| {
                    let unit = self.game_logic.host_object(worker.2)?;
                    let cost = super::quick_build::local_route_cost(
                        &self.game_logic.pathfinding_system,
                        worker.1,
                        point,
                        hi - lo,
                        worker.0,
                        unit.motion.locomotor.locomotor_surfaces,
                        unit.effective_max_speed(),
                    )?;
                    Some((cost, worker))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.2.0.cmp(&b.1.2.0)))
            else {
                outside += 1;
                continue;
            };
            self.orders.planned_orders.entries.push(PlannedOrder {
                command: make(*id, CommandType::Repair { target_id }),
                point,
            });
            *load += 1;

            count += 1;
        }
        self.host_push_info_message(&if workers.is_empty() {
            "No idle repair crews".to_owned()
        } else if outside > 0 {
            format!("Repairs queued · {count}   Out of reach · {outside}")
        } else if count == 0 {
            "No damaged buildings need repair here".to_owned()
        } else {
            format!("Repairs queued · {count}")
        });
    }
}

// Project relative velocities only over the first second of a direct order.
// The pathfinder still owns each leg and the recorder sees both destinations.
fn crossing_time(
    offset: Vec3,
    relative_velocity: Vec3,
    clearance: f32,
    horizon: f32,
) -> Option<f32> {
    let speed_sq = relative_velocity.length_squared();
    if speed_sq < 1. {
        return None;
    }
    let t = -offset.dot(relative_velocity) / speed_sq;
    (t > 0.
        && t < horizon
        && (offset + relative_velocity * t).length_squared() < clearance * clearance)
        .then_some(t)
}

// Check both legs in the same time frame, including the bend itself.
// Offsets are relative to the moving unit at the instant of the order.
fn safe_traffic_detour(
    leg: Vec3,
    goal: Vec3,
    speed: f32,
    traffic: &[(Vec3, Vec3, f32)],
) -> bool {
    let duration = leg.length() / speed;
    let out = leg.normalize_or_zero() * speed;
    let back = (goal - leg).normalize_or_zero() * speed;
    let remaining = (1. - duration).min((goal - leg).length() / speed);
    traffic.iter().all(|&(offset, velocity, gap)| {
        if crossing_time(offset, velocity - out, gap, duration.min(1.)).is_some() {
            return false;
        }
        if duration > 1. {
            return true;
        }
        let at_bend = offset + velocity * duration - leg;
        at_bend.length_squared() >= gap * gap
            && crossing_time(at_bend, velocity - back, gap, remaining).is_none()
    })
}

#[test]
fn planning_detour_checks_the_bend_and_return_leg_for_secondary_traffic() {
    let leg = Vec3::new(30., 0., 20.);
    let goal = Vec3::X * 100.;
    let speed = 80.;
    let velocity = Vec3::Z * 10.;
    let at_bend = leg - velocity * (leg.length() / speed);
    assert!(!safe_traffic_detour(leg, goal, speed, &[(at_bend, velocity, 8.)]));
    let ahead = leg + (goal - leg).normalize() * 24.;
    let on_return = ahead - velocity * ((leg.length() + 24.) / speed);
    assert!(!safe_traffic_detour(leg, goal, speed, &[(on_return, velocity, 8.)]));
    let opposite = Vec3::new(30., 0., -20.);
    assert!(safe_traffic_detour(opposite, goal, speed, &[(on_return, velocity, 8.)]));
}

impl CnCGameEngine {
    fn traffic_bend(&self, id: ObjectId, destination: Vec3) -> Option<Vec3> {
        let unit = FormationDrag::eligible(&self.game_logic, id)?;
        let from = unit.get_position();
        let delta = (destination - from).with_y(0.);
        let speed = unit.effective_max_speed();
        if speed < 1. || delta.length() < 40. {
            return None;
        }
        let forward = delta.normalize_or_zero();
        let right = forward.cross(Vec3::Y);
        let mut horizon = (delta.length() / speed).min(1.);
        let mut threat = None;
        let mut traffic = Vec::new();
        for o in &self.last_presentation_frame.as_ref()?.objects {
            if o.id == id
                || !o.is_mobile
                || o.destroyed
                || o.occupants.contained_by.is_some()
                || o.drawable_hidden
                || o.orders.move_destination.is_none()
            {
                continue;
            }
            let offset = o.position - from;
            if offset.y.abs() > 12.
                || offset.dot(forward) <= 0.
                || offset.length_squared() > (speed + 140.).powi(2)
            {
                continue;
            }
            let Some(other) = FormationDrag::eligible(&self.game_logic, o.id) else {
                continue;
            };
            let velocity = other.movement.velocity.with_y(0.);
            if velocity.length_squared() < 1. {
                continue;
            }
            let clearance = (unit.display.selection_radius + other.display.selection_radius + 3.).clamp(8., 32.);
            traffic.push((offset.with_y(0.), velocity, clearance));
            if let Some(t) = crossing_time(
                offset.with_y(0.),
                velocity - forward * speed,
                clearance,
                horizon,
            ) {
                horizon = t;
                let side = if velocity.dot(right) > 0.5 { -1. } else { 1. };
                threat = Some((clearance, side));
            }
        }
        let (gap, side) = threat?;
        let along = (speed * horizon).max(gap);
        if along + gap >= delta.length() {
            return None;
        }
        let (lo, hi) = self.presentation_world_bounds();
        let clear = |a, b| {
            self.game_logic
                .pathfinding_system
                .line_passable_for_surfaces(a, b, unit.motion.locomotor.locomotor_surfaces)
        };
        // Prefer passing behind crossing traffic. If that shoulder is blocked
        // or another mover is converging there, try the opposite side before
        // falling back to the pathfinder. Never insert two detours per order.
        for sign in [side, -side] {
            let leg = forward * along + right * sign * (gap * 1.25);
            let mut bend = from + leg;
            if bend.x < lo.x || bend.z < lo.z || bend.x > hi.x || bend.z > hi.z
                || !safe_traffic_detour(leg, delta, speed, &traffic)
            {
                continue;
            }
            bend.y = self.sample_presentation_height_under(bend);
            if clear(from, bend) && clear(bend, destination) {
                return Some(bend);
            }
        }
        None
    }

    pub(super) fn queue_ground_order(&mut self, mut command: GameCommand) {
        if let CommandType::MoveTo {
            destination,
            ref waypoints,
        } = command.command_type
            && waypoints.is_empty()
            && self.modern_production_enabled()
            && !self.presentation_or_boot_in_replay_game()
            && command.player_id == self.local_player_id_for_ui()
            && let [id] = command.selected_units.as_slice()
            && let Some(bend) = self.traffic_bend(*id, destination)
        {
            let mut first = command.clone();
            first.command_type = CommandType::MoveTo {
                destination: bend,
                waypoints: Vec::new(),
            };
            self.host_queue_command(first);
            command.command_type = CommandType::AddWaypoint { destination };
        }
        self.host_queue_command(command);
    }
}

#[test]
fn planning_crossing_ignores_parallel_departing_and_late_traffic() {
    let delta = Vec3::X * 24.;
    assert_eq!(crossing_time(delta, -Vec3::X * 48., 8., 1.), Some(0.5));
    assert_eq!(crossing_time(delta, Vec3::ZERO, 8., 1.), None);
    assert_eq!(crossing_time(delta, Vec3::X * 48., 8., 1.), None);
    assert_eq!(crossing_time(delta, -Vec3::X * 10., 8., 1.), None);
    assert_eq!(
        crossing_time(delta + Vec3::Z * 10., -Vec3::X * 48., 8., 1.),
        None
    );
}

#[test]
fn planning_segment_hit_clamps_to_visible_leg() {
    use glam::Vec2;
    assert_eq!(
        near_segment(Vec2::new(8., 2.), Vec2::ZERO, Vec2::X * 10.),
        2.
    );
    assert_eq!(near_segment(Vec2::X * 20., Vec2::ZERO, Vec2::X * 10.), 10.);
    assert_eq!(near_segment(Vec2::Y, Vec2::ZERO, Vec2::ZERO), 1.);
}

#[test]
fn planning_balances_last_rank_instead_of_stranding_one_unit() {
    let drag = FormationDrag {
        anchor: Vec3::new(20., 0., 90.),
        movers: (0..5)
            .map(|i| (ObjectId(i), Vec3::new(i as f32 * 12., 0., 0.)))
            .collect(),
        selected: (0..5).map(ObjectId).collect(),
        spacing: 12.,
    };
    let slots = drag.destinations(Vec3::new(56., 0., 90.), (Vec3::ZERO, Vec3::splat(200.)));
    assert_eq!(slots.iter().filter(|(_, p)| p.z == 90.).count(), 3);
    assert_eq!(slots.iter().filter(|(_, p)| p.z == 78.).count(), 2);
}
fn edit_route(
    origin: Vec3,
    route: &[Vec3],
    start: glam::Vec2,
    end: glam::Vec2,
    point: Vec3,
    project: impl Fn(Vec3) -> Option<glam::Vec2>,
) -> Option<Vec<Vec3>> {
    let mut goals = route.to_vec();
    let mut last = project(origin);
    let mut node = None;
    let mut edge = None;
    let mut best_node = 14.;
    let mut best_edge = 10.;
    for (i, &goal) in route.iter().enumerate() {
        let pixel = project(goal);
        if let Some(p) = pixel {
            if p.distance(start) < best_node {
                best_node = p.distance(start);
                node = Some(i);
            }
            if let Some(a) = last {
                let d = near_segment(start, a, p);
                if d < best_edge {
                    best_edge = d;
                    edge = Some(i);
                }
            }
        }
        last = pixel;
    }
    if let Some(i) = node {
        if start.distance(end) <= 4. {
            goals.remove(i);
        } else {
            goals[i] = point;
        }
    } else if let Some(i) = edge {
        goals.insert(i, point);
    } else {
        return None;
    }
    Some(goals)
}

#[test]
fn planning_edit_preserves_unaffected_stops() {
    use glam::Vec2;
    let route = [Vec3::X * 50., Vec3::X * 100.];
    let edit = |x: f32, y: f32| {
        edit_route(
            Vec3::ZERO,
            &route,
            Vec2::new(x, 0.),
            Vec2::new(x, y),
            Vec3::new(x, 0., y),
            |p| Some(Vec2::new(p.x, p.z)),
        )
    };
    assert_eq!(edit(50., 0.).unwrap(), [route[1]]);
    assert_eq!(edit(50., 20.).unwrap(), [Vec3::new(50., 0., 20.), route[1]]);
    assert_eq!(
        edit(75., 30.).unwrap(),
        [route[0], Vec3::new(75., 0., 30.), route[1]]
    );
    assert!(edit(130., 0.).is_none());
}
