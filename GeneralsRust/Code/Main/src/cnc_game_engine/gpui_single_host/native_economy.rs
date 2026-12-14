//! Optional Modern HUD. Read the player's score ledger for income and the
//! published production queues for controls. No second queue or refund logic.
use super::native_bar::{formatted_supplies, meter};
use super::native_commands::HudTip;
use super::*;
use crate::game_logic::ObjectId;
use crate::presentation_frame::{PresentationFrame, RenderableObject};
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use gpui::FontWeight;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Economy {
    pub(super) open: bool,
    session: Option<(u64, u32)>,
    // At most one end-of-second reading per simulation second. Spending and
    // the starting balance never affect PlayerStatistics::money_earned.
    earnings: VecDeque<(u32, u32)>,
    last_tick: u32,
    // Interleaving two factories during tactical pause must not reopen
    // stale slots at the first site before the next published logic step.
    edited_sites: Vec<ObjectId>,
}

impl Economy {
    pub(super) fn observe(
        &mut self,
        epoch: u64,
        player: u32,
        tick: u32,
        earned: u32,
    ) -> Option<u32> {
        let session = (epoch, player);
        if self.session != Some(session)
            || tick < self.last_tick
            || self
                .earnings
                .back()
                .is_some_and(|&(_, value)| earned < value)
        {
            *self = Self {
                session: Some(session),
                ..Self::default()
            };
        }
        if tick != self.last_tick {
            self.edited_sites.clear();
        }
        self.last_tick = tick;
        let second = tick / LOGICFRAMES_PER_SECOND;
        if let Some(sample) = self.earnings.back_mut()
            && sample.0 == second
        {
            sample.1 = earned;
        } else {
            self.earnings.push_back((second, earned));
        }
        while self
            .earnings
            .front()
            .is_some_and(|&(time, _)| second - time > 60)
        {
            self.earnings.pop_front();
        }
        let &(start, base) = self.earnings.front()?;
        let elapsed = second - start;
        // Let the opening deliveries settle before showing an estimate.
        (elapsed >= 15).then(|| {
            let rate = u64::from(earned - base) * 60 / u64::from(elapsed);
            rate.min(u64::from(u32::MAX)) as u32
        })
    }
}

pub(super) fn active_producer(frame: &PresentationFrame, object: &RenderableObject) -> bool {
    !object.production_queue.is_empty()
        && !object.destroyed
        && !object.sold
        && object.health_current > 0.
        && frame.is_owned_by_local(object)
}

// An index alone can identify a different item when the queue advances
// between a paint and a mouse release. Validate against the new frame first.
#[derive(Clone)]
pub(super) struct QueueSlot {
    epoch: u64,
    producer: ObjectId,
    index: usize,
    depth: usize,
    identity: u64,
    template: String,
    upgrade: bool,
}

impl QueueSlot {
    pub(super) fn read(epoch: u64, producer: &RenderableObject, index: usize) -> Self {
        let item = &producer.production_queue[index];
        Self {
            epoch,
            producer: producer.id,
            index,
            depth: producer.production_queue.len(),
            identity: item.runtime_entry_identity,
            template: item.template_name.clone(),
            upgrade: item.is_upgrade,
        }
    }

    pub(super) fn button_id(&self, origin: &str) -> SharedString {
        SharedString::from(format!(
            "{origin}/{}/{}/{}/{}/{}",
            self.epoch, self.producer.0, self.index, self.identity, self.depth
        ))
    }

    fn valid(&self, epoch: u64, frame: &PresentationFrame, selected_only: bool) -> bool {
        self.epoch == epoch
            && frame.local_is_alive
            && (!selected_only || frame.selected.first() == Some(&self.producer))
            && frame
                .objects
                .iter()
                .find(|o| o.id == self.producer)
                .is_some_and(|o| {
                    active_producer(frame, o)
                        && o.production_queue.len() == self.depth
                        && o.production_queue.get(self.index).is_some_and(|item| {
                            item.runtime_entry_identity == self.identity
                                && item.template_name == self.template
                                && item.is_upgrade == self.upgrade
                        })
                })
    }
}

enum QueueEdit {
    Repeat,
    Earlier(QueueSlot),
}

impl GeneralsGpuiHostView {
    fn edit_waiting_unit(&mut self, slot: &QueueSlot, edit: &QueueEdit) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return;
        };
        let epoch = engine.host_direct_visual_world_epoch;
        let player = frame.local_player_id;
        if slot.upgrade
            || !self.economy.open
            || !engine.native_bar_visible()
            || !engine.host_effective_input_enabled()
            || !engine.modern_production_enabled()
            || engine.presentation_or_boot_in_replay_game()
            || !slot.valid(epoch, frame, false)
            || self.economy.edited_sites.contains(&slot.producer)
        {
            return;
        }
        match edit {
            QueueEdit::Repeat => {
                engine
                    .production_loops
                    .toggle((epoch, player), slot.producer, &slot.template);
            }
            QueueEdit::Earlier(previous) => {
                if slot.index < 2
                    || previous.producer != slot.producer
                    || previous.upgrade
                    || previous.index + 1 != slot.index
                    || previous.template == slot.template
                    || !previous.valid(epoch, frame, false)
                {
                    return;
                }
                engine.host_admit_user_command(crate::command_system::GameCommand {
                    command_type: crate::command_system::CommandType::PromoteQueuedUnit {
                        index: slot.index as u32,
                        depth: slot.depth as u32,
                        earlier: previous.template.clone(),
                        later: slot.template.clone(),
                    },
                    player_id: player,
                    command_id: 0,
                    timestamp: crate::platform::wall_time_now(),
                    selected_units: vec![slot.producer],
                    modifier_keys: Default::default(),
                });
                self.economy.edited_sites.push(slot.producer);
            }
        }
        engine.play_receiving_ui_cue("GUICommandBarClick", None);
    }

    fn queue_action(
        slot: QueueSlot,
        edit: QueueEdit,
        repeating: bool,
        tips: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (id, label, title, note) = match &edit {
            QueueEdit::Repeat if repeating => (
                "repeat",
                "Repeating",
                "Stop repeating",
                "Already paid orders stay in the queue.",
            ),
            QueueEdit::Repeat => (
                "repeat",
                "Repeat",
                "Repeat this unit",
                "Keep one extra batch queued at this site. Stops when the queue drains or you cancel an order.",
            ),
            QueueEdit::Earlier(_) => (
                "earlier",
                "↑",
                "Move up one place",
                "Swap waiting orders without interrupting current work.",
            ),
        };
        let mut button = div()
            .id(slot.button_id(id))
            .flex_none()
            .h(px(26.))
            .min_w(px(26.))
            .px_1()
            .rounded_sm()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgba(if repeating { 0xffd58aff } else { 0xb5ccdeff }))
            .when(repeating, |d| d.bg(rgba(0x493b22ff)))
            .hover(|d| d.bg(rgba(0x304b65ff)))
            .child(label)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.edit_waiting_unit(&slot, &edit);
                cx.notify();
            }));
        if tips {
            let hint = HudTip::new(title.into(), note.into(), "");
            button = button.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
        }
        button.into_any_element()
    }

    // Resolve a command's aggregate count against the latest selected
    // queues. Prefer waiting copies, removing high indices first per producer.
    pub(super) fn cancel_matching(
        &mut self,
        epoch: u64,
        template: &str,
        upgrade: bool,
        batch: bool,
    ) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return;
        };
        if engine.host_direct_visual_world_epoch != epoch
            || !engine.modern_production_enabled()
            || !engine.native_bar_visible()
            || !engine.host_effective_input_enabled()
            || engine.presentation_or_boot_in_replay_game()
            || !frame.local_is_alive
        {
            return;
        }
        let player = frame.local_player_id;
        let mut slots = Vec::new();
        for id in &frame.selected {
            if self.economy.edited_sites.contains(id) {
                continue;
            }
            if let Some(producer) = engine
                .presentation_ro(*id)
                .filter(|p| active_producer(frame, p))
            {
                for (index, item) in producer.production_queue.iter().enumerate().rev() {
                    if item.template_name == template && item.is_upgrade == upgrade {
                        slots.push((*id, index));
                    }
                }
            }
        }
        prioritize_waiting(&mut slots, batch);
        let mut any = false;
        for (id, index) in slots {
            if engine.host_queue_cancel_production_at_index(player, id, index) {
                any = true;
                if !self.economy.edited_sites.contains(&id) {
                    self.economy.edited_sites.push(id);
                }
            }
        }
        if any {
            engine.play_receiving_ui_cue("GUICommandBarClick", None);
        }
    }

    pub(super) fn cancel_group(&mut self, slot: &QueueSlot, count: usize) {
        self.cancel_orders(slot, true, count.min(5));
    }

    pub(super) fn cancel_slot(&mut self, slot: &QueueSlot, selected_only: bool) {
        self.cancel_orders(slot, selected_only, 1);
    }

    fn cancel_orders(&mut self, slot: &QueueSlot, selected_only: bool, count: usize) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return;
        };
        if !engine.native_bar_visible()
            || !engine.host_effective_input_enabled()
            || engine.presentation_or_boot_in_replay_game()
            || (!selected_only && (!self.economy.open || !engine.modern_production_enabled()))
            || !slot.valid(engine.host_direct_visual_world_epoch, frame, selected_only)
            || (engine.modern_production_enabled()
                && self.economy.edited_sites.contains(&slot.producer))
        {
            return;
        }
        let player = frame.local_player_id;
        let Some(producer) = engine.presentation_ro(slot.producer) else {
            return;
        };
        let copies = producer.production_queue[..=slot.index]
            .iter()
            .rev()
            .take(count)
            .take_while(|item| {
                item.template_name == slot.template && item.is_upgrade == slot.upgrade
            })
            .count();
        let mut any = false;
        for offset in 0..copies {
            any |= engine.host_queue_cancel_production_at_index(
                player,
                slot.producer,
                slot.index - offset,
            );
        }
        if any {
            if engine.modern_production_enabled() {
                self.economy.edited_sites.push(slot.producer);
            }
            engine.play_receiving_ui_cue("GUICommandBarClick", None);
        }
    }

    pub(super) fn production_browser(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.economy.open {
            return None;
        }
        let engine = self.engine.as_ref()?;
        let frame = engine.last_presentation_frame.as_ref()?;
        if !engine.modern_production_enabled()
            || !frame.local_is_alive
            || engine.presentation_or_boot_in_replay_game()
        {
            return None;
        }
        let epoch = engine.host_direct_visual_world_epoch;
        let tips = !engine.receiving_tooltips_disabled();
        let width = f32::from(window.viewport_size().width);
        let side = engine.side_layout(window);
        let bottom = side.map_or_else(
            || engine.control_bar.native_panel_height(width) + 42.,
            |_| 14.,
        );
        let top = if engine.gpui_menu.as_ref().is_some_and(|host| host.freeze) {
            64.
        } else {
            16.
        };
        let available = f32::from(window.viewport_size().height) - bottom - top;
        if available < 92. || width < 250. {
            return None;
        }
        let panel_width = (width - 24. - side.map_or(0., |s| s.width)).min(402.);
        let left = side.map_or((width - panel_width) * 0.5, |s| {
            if s.left {
                s.width + 12.
            } else {
                s.x - panel_width - 12.
            }
        });
        let mut body = div()
            .id("production-queues")
            .flex()
            .flex_col()
            .min_h_0()
            .max_h(px(available - 44.))
            .overflow_y_scroll();
        let mut count = 0;
        let mut producers = 0;
        for producer in frame.objects.iter().filter(|o| active_producer(frame, o)) {
            let id = producer.id;
            let n = producer.production_queue.len();
            producers += 1;
            count += n;
            let mut heading = div()
                .id(("focus-producer", id.0 as usize))
                .flex_none()
                .h(px(30.))
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .bg(rgba(0x193149ff))
                .text_color(rgba(0xcce1f2ff))
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0x284966ff)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(engine.hud_template_label(&producer.template_name)),
                )
                .child(div().text_xs().text_color(rgba(0x9ac6e1ff)).child("Locate"));
            if tips {
                heading = heading.tooltip(|_, cx| {
                    cx.new(|_| {
                        HudTip::new(
                            "Locate producer".into(),
                            "Select this building and center the camera.".into(),
                            "",
                        )
                    })
                    .into()
                });
            }
            body = body.child(heading.on_click(cx.listener(move |view, _, _, cx| {
                let Some(e) = view.engine.as_mut() else {
                    return;
                };
                if e.host_direct_visual_world_epoch != epoch
                    || !e.modern_production_enabled()
                    || !e.lookat_input_enabled()
                {
                    return;
                }
                let Some(frame) = e.last_presentation_frame.as_ref() else {
                    return;
                };
                let Some(factory) = e.presentation_ro(id).filter(|o| {
                    active_producer(frame, o)
                        && o.position.is_finite()
                        && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
                }) else {
                    return;
                };
                let position = factory.position;
                e.host_set_selection(frame.local_player_id, vec![id]);
                e.modern_focus_group(position);
                view.economy.open = false;
                cx.notify();
            })));
            // Airfield parking is reserved at admission. Leave its door order
            // alone, and don't offer repeat for one-slot modded producers.
            let can_move = n > 2 && engine.game_logic.airfield_parking_capacity(id).is_none();
            let can_repeat = engine
                .game_logic
                .host_object(id)
                .is_some_and(|o| engine.game_logic.production_max_queue_entries_for_object(o) > 1);
            for (index, item) in producer.production_queue.iter().enumerate() {
                let slot = QueueSlot::read(epoch, producer, index);
                let label = engine.hud_template_label(&item.template_name);
                let progress = item.progress_ratio.clamp(0., 1.);
                let paused = producer.production_paused && index == 0;
                let status = if index != 0 {
                    "Queued".to_string()
                } else if paused {
                    "Paused".to_string()
                } else {
                    format!("{}%", (progress * 100.) as u8)
                };
                let tone = if paused {
                    0xff9b78ff
                } else if index == 0 {
                    0xffcf83ff
                } else {
                    0x9db8ceff
                };
                let mut cancel = div()
                    .id(slot.button_id("cancel-global-item"))
                    .flex_none()
                    .size(px(26.))
                    .rounded_sm()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgba(0xb5ccdeff))
                    .text_lg()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0x733932ff)).text_color(rgba(0xffdacaff)))
                    .child("×");
                if tips {
                    let hint = HudTip::new(
                        format!("Cancel {label}"),
                        if item.is_upgrade {
                            "Stop research"
                        } else {
                            "Stop production"
                        }
                        .into(),
                        "",
                    );
                    cancel = cancel.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
                }
                let earlier = (can_move && index >= 2 && !item.is_upgrade)
                    .then(|| {
                        let prior = QueueSlot::read(epoch, producer, index - 1);
                        (!prior.upgrade && prior.template != item.template_name).then(|| {
                            Self::queue_action(
                                slot.clone(),
                                QueueEdit::Earlier(prior),
                                false,
                                tips,
                                cx,
                            )
                        })
                    })
                    .flatten();
                let repeat = (can_repeat && !item.is_upgrade).then(|| {
                    let active = engine.production_loops.enabled(
                        (epoch, frame.local_player_id),
                        id,
                        &item.template_name,
                    );
                    Self::queue_action(slot.clone(), QueueEdit::Repeat, active, tips, cx)
                });
                let mut row = div()
                    .flex_none()
                    .px_2()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .h(px(if index == 0 { 39. } else { 31. }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().ml_1().min_w_0().flex_1().truncate().child(label))
                            .child(div().text_xs().text_color(rgba(tone)).child(status))
                            .children(earlier)
                            .children(repeat)
                            .child(cancel.on_click(cx.listener(move |view, _, _, cx| {
                                view.cancel_slot(&slot, false);
                                cx.notify();
                            }))),
                    );
                if index == 0 {
                    row = row.child(div().mx_1().child(meter(progress, tone)));
                }
                body = body.child(row);
            }
        }
        if count == 0 {
            body = body.child(
                div()
                    .px_3()
                    .py_4()
                    .text_color(rgba(0xabc3d8ff))
                    .child("No units or upgrades queued"),
            );
        }
        let title = div()
            .h(px(40.))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(0xffcf83ff))
                    .child("Production"),
            )
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .text_color(rgba(0xb1c9ddff))
                    .child(format!(
                        "{count} queued · {producers} {}",
                        if producers == 1 { "site" } else { "sites" }
                    )),
            )
            .child(
                div()
                    .id("close-production")
                    .size(px(26.))
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0x304b65ff)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_lg()
                    .child("×")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.economy.open = false;
                        cx.notify();
                    })),
            );
        Some(
            div()
                .absolute()
                .bottom(px(bottom))
                .left(px(left))
                .w(px(panel_width))
                .max_h(px(available))
                .occlude()
                .flex()
                .flex_col()
                .overflow_hidden()
                .bg(rgba(0x091a2bfa))
                .rounded_md()
                .border_1()
                .border_color(rgba(0x4b6a85ff))
                .text_color(rgba(0xe4f0fbff))
                .text_sm()
                .child(title)
                .child(body)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, Object, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationProductionItem;

    #[test]
    fn hud_income_uses_simulation_time_and_restarts_across_worlds() {
        let mut economy = Economy::default();
        let fps = LOGICFRAMES_PER_SECOND;
        assert_eq!(economy.observe(1, 0, 0, 5000), None);
        assert_eq!(economy.observe(1, 0, 14 * fps, 5500), None);
        assert_eq!(economy.observe(1, 0, 15 * fps, 5500), Some(2000));
        for _ in 0..100 {
            assert_eq!(economy.observe(1, 0, 15 * fps, 5500), Some(2000));
        }
        assert_eq!(economy.earnings.len(), 3);
        economy.edited_sites.extend([ObjectId(1), ObjectId(2)]);
        economy.observe(1, 0, 15 * fps, 5500);
        assert_eq!(economy.edited_sites.len(), 2);
        economy.observe(1, 0, 15 * fps + 1, 5500);
        assert!(economy.edited_sites.is_empty());
        for second in 16..=75 {
            economy.observe(1, 0, second * fps, 5800);
        }
        assert_eq!(economy.observe(1, 0, 75 * fps, 5800), Some(300));
        assert_eq!(economy.observe(1, 0, 76 * fps, 5800), Some(0));
        assert_eq!(economy.earnings.len(), 61);
        economy.open = true;
        assert_eq!(economy.observe(1, 0, 7, 5800), None);
        assert!(!economy.open);
        economy.open = true;
        assert_eq!(economy.observe(2, 0, 2000, 6000), None);
        assert!(!economy.open);
        assert_eq!(economy.observe(2, 1, 5000, 6500), None);
        assert_eq!(economy.observe(2, 1, 5500, 0), None);
    }

    #[test]
    fn hud_global_queue_rejects_captured_sold_and_replaced_entries() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("TrainingBuilding");
        template.set_health(100.);
        template.add_kind_of(KindOf::Structure);
        template.add_kind_of(KindOf::Selectable);
        let id = ObjectId(13);
        let mut producer = Object::new(template, id, Team::USA);
        producer.owner_player_id = Some(0);
        world.add_object(producer);
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        frame.local_is_alive = true;
        frame.selected.clear();
        let index = frame.objects.iter().position(|o| o.id == id).unwrap();
        frame.objects[index]
            .production_queue
            .push(PresentationProductionItem {
                runtime_entry_identity: 1,
                template_name: "TestUnit".into(),
                progress: 0.,
                total_time: 10.,
                cost_supplies: 100,
                is_upgrade: false,
                progress_ratio: 0.,
            });
        let slot = QueueSlot::read(3, &frame.objects[index], 0);
        assert!(slot.valid(3, &frame, false));
        assert!(!slot.valid(3, &frame, true));
        assert!(!slot.valid(4, &frame, false));
        frame.selected.push(id);
        assert!(slot.valid(3, &frame, true));
        frame.objects[index].owner_player_id = Some(1);
        assert!(!slot.valid(3, &frame, false));
        frame.objects[index].owner_player_id = Some(0);
        frame.objects[index].sold = true;
        assert!(!slot.valid(3, &frame, false));
        frame.objects[index].sold = false;
        frame.objects[index].production_queue[0].progress_ratio = 0.5;
        assert!(slot.valid(3, &frame, false));
        frame.objects[index].production_queue[0].runtime_entry_identity = 2;
        assert!(!slot.valid(3, &frame, false));
    }
}

fn prioritize_waiting(slots: &mut Vec<(ObjectId, usize)>, batch: bool) {
    slots.sort_by_key(|(_, index)| *index == 0);
    slots.truncate(if batch { 5 } else { 1 });
}

#[test]
fn cancel_copies_keeps_active_orders_and_descending_indices() {
    let a = ObjectId(1);
    let b = ObjectId(2);
    let mut slots = vec![(a, 4), (a, 1), (a, 0), (b, 5), (b, 3), (b, 2), (b, 0)];
    prioritize_waiting(&mut slots, true);
    assert_eq!(slots, [(a, 4), (a, 1), (b, 5), (b, 3), (b, 2)]);
    prioritize_waiting(&mut slots, false);
    assert_eq!(slots, [(a, 4)]);
}
