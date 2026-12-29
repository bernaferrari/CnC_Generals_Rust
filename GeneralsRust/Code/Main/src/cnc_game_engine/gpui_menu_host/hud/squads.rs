//! Compact, instance-owned shortcuts for the existing selection commands.
use super::*;
use crate::game_logic::{ObjectId, Player};
use crate::presentation_frame::{PresentationFrame, RenderableObject};
use winit::keyboard::{Key, NamedKey};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Group(u8),
    Portrait(ObjectId),
    Next(usize),
}

#[derive(PartialEq)]
struct Cell {
    bounds: Rect,
    action: Action,
    image: Option<Artwork>,
    label: String,
    health: u8,
    selected: bool,
    hovered: bool,
}

#[derive(Default, PartialEq)]
pub(super) struct Squads {
    cells: Vec<Cell>,
}

fn contains(b: &Rect, x: i32, y: i32) -> bool {
    (b.0..b.0 + b.2).contains(&x) && (b.1..b.1 + b.3).contains(&y)
}

fn group_bounds(cash: &Rect, width: i32, index: i32, count: i32) -> Rect {
    // Keep all ten groups in the central half of the playfield, clear of radar
    // and shortcuts. Work in logical WND coordinates for both paint and input.
    let step = (width / 20).clamp(24, 62);
    let height = (step * 2 / 3).clamp(23, 36);
    let left = (cash.0 + cash.2 / 2 - step * count / 2).clamp(0, (width - step * count).max(0));
    Rect(left + index * step, cash.1 - height - 6, step - 3, height)
}

fn portrait_bounds(b: &Rect, index: usize, count: usize) -> Rect {
    let (cols, rows) = match count {
        0..=2 => (2, 1),
        3..=4 => (2, 2),
        5..=6 => (3, 2),
        7..=9 => (3, 3),
        _ => (4, 3),
    };
    let x = index as i32 % cols;
    let y = index as i32 / cols;
    let left = x * b.2 / cols;
    let top = y * b.3 / rows;
    Rect(
        b.0 + left,
        b.1 + top,
        (x + 1) * b.2 / cols - left,
        (y + 1) * b.3 / rows - top,
    )
}

fn percent_health(unit: &RenderableObject) -> u8 {
    (100. * unit.health_current / unit.health_max.max(1.))
        .round()
        .clamp(0., 100.) as u8
}

fn owned(frame: &PresentationFrame, id: ObjectId) -> Option<&RenderableObject> {
    let unit = &frame.objects[frame.objects.binary_search_by_key(&id.0, |u| u.id.0).ok()?];
    (!unit.destroyed && !unit.construction.sold && unit.health_current > 0. && frame.is_owned_by_local(unit))
        .then_some(unit)
}

fn filter_selection<'a>(
    ids: &[ObjectId],
    clicked: ObjectId,
    by_type: bool,
    remove: bool,
    template: impl Fn(ObjectId) -> Option<&'a str>,
) -> Option<Vec<ObjectId>> {
    if !ids.contains(&clicked) {
        return None;
    }
    let kind = template(clicked)?;
    Some(
        ids.iter()
            .copied()
            .filter(|&id| {
                template(id).is_some_and(|name| {
                    let matched = if by_type {
                        kind.eq_ignore_ascii_case(name)
                    } else {
                        id == clicked
                    };
                    matched != remove
                })
            })
            .collect(),
    )
}

impl Squads {
    pub(super) fn groups(
        &mut self,
        frame: &PresentationFrame,
        player: &Player,
        cash: &Rect,
        width: i32,
    ) {
        let mut live = Vec::new();
        for slot in (1..=9).chain([0]) {
            let Some(ids) = player.hotkey_squad(slot) else {
                continue;
            };
            let mut count = 0;
            let mut health = 0;
            let mut selected = true;
            for &id in ids {
                if let Some(unit) = owned(frame, id) {
                    count += 1;
                    health += u32::from(percent_health(unit));
                    selected &= unit.selected;
                }
            }
            if count != 0 {
                live.push((slot, count, (health / count) as u8, selected));
            }
        }
        for (n, &(slot, count, health, selected)) in live.iter().enumerate() {
            self.cells.push(Cell {
                bounds: group_bounds(cash, width, n as i32, live.len() as i32),
                action: Action::Group(slot),
                image: None,
                label: count.to_string(),
                health,
                selected,
                hovered: false,
            });
        }
    }

    pub(super) fn portraits(
        &mut self,
        frame: &PresentationFrame,
        bounds: &Rect,
        page: usize,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) {
        let ids = &frame.selected;
        if ids.len() < 2 || ids.iter().any(|&id| owned(frame, id).is_none()) {
            return;
        }
        let pages = if ids.len() > 12 {
            ids.len().div_ceil(11)
        } else {
            1
        };
        let page = page % pages;
        let count = if pages > 1 { 11 } else { 12 };
        for (i, &id) in ids.iter().skip(page * count).take(count).enumerate() {
            let Some(unit) = owned(frame, id) else {
                continue;
            };
            let image = frame
                .commands.selected_portraits
                .get(&id)
                .and_then(Option::as_deref)
                .and_then(&mut *resolve);
            self.cells.push(Cell {
                bounds: portrait_bounds(bounds, i, ids.len()),
                action: Action::Portrait(id),
                image,
                label: (page * count + i + 1).to_string(),
                health: percent_health(unit),
                selected: false,
                hovered: false,
            });
        }
        if pages > 1 {
            self.cells.push(Cell {
                bounds: portrait_bounds(bounds, 11, ids.len()),
                action: Action::Next((page + 1) % pages),
                image: None,
                label: format!("{}/{}", page + 1, pages),
                health: 100,
                selected: false,
                hovered: false,
            });
        }
    }

    pub(super) fn hover(&mut self, point: (f32, f32)) {
        for cell in &mut self.cells {
            cell.hovered = contains(&cell.bounds, point.0 as i32, point.1 as i32);
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<Action> {
        self.cells
            .iter()
            .find(|c| contains(&c.bounds, x, y))
            .map(|c| c.action)
    }

    pub(super) fn has_portraits(&self) -> bool {
        self.cells
            .iter()
            .any(|c| matches!(c.action, Action::Portrait(_)))
    }

    pub(super) fn paint(&self, mut layer: Div, sx: f32, sy: f32, groups: bool) -> Div {
        for cell in &self.cells {
            if matches!(cell.action, Action::Group(_)) != groups {
                continue;
            }
            let width = cell.bounds.2 as f32 * sx;
            let height = cell.bounds.3 as f32 * sy;
            let font = (width * 0.27).min(height * 0.5).clamp(9., 15.);
            let edge = if cell.hovered {
                0xffce80
            } else if cell.selected {
                0x83dbe8
            } else {
                0x3e6170
            };
            let mut el = cell
                .bounds
                .layer(sx, sy)
                .overflow_hidden()
                .border_1()
                .border_color(rgb(edge))
                .bg(rgba(if cell.selected {
                    0x164456f5
                } else {
                    0x061421ef
                }))
                .flex()
                .items_center()
                .justify_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(font))
                .line_height(px(font + 1.))
                .text_color(rgb(0xeaf6fc));
            if let Action::Group(slot) = cell.action {
                el = el
                    .gap(px(4.))
                    .child(div().text_color(rgb(0xffce80)).child(slot.to_string()))
                    .child(cell.label.clone());
            } else if let Some(art) = &cell.image {
                el = el.child(img(art.clone()).size_full().object_fit(ObjectFit::Cover));
            } else {
                el = el.child(cell.label.clone());
            }
            if !matches!(cell.action, Action::Next(_)) {
                let color = match cell.health {
                    0..=30 => 0xff715b,
                    31..=65 => 0xf1b960,
                    _ => 0x68d5b0,
                };
                el = el.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .w(relative(cell.health as f32 / 100.))
                        .h(px(2.))
                        .bg(rgb(color)),
                );
            }
            layer = layer.child(el);
        }
        layer
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn select_hud_portrait(&mut self, id: ObjectId, by_type: bool, remove: bool) {
        let ids = self.ui_selected_ids(self.current_player_id);
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        if let Some(selection) = filter_selection(&ids, id, by_type, remove, |id| {
            owned(frame, id).map(|unit| unit.template_name.as_str())
        }) {
            self.host_set_selection(self.current_player_id, selection);
        }
    }

    pub(in crate::cnc_game_engine) fn squad_hud_press(
        &mut self,
        x: i32,
        y: i32,
        pressed: bool,
    ) -> bool {
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return false;
        };
        if !pressed {
            return std::mem::take(&mut host.squad_pressed);
        }
        host.squad_pressed = false;
        if !host.hud_enabled
            || !host.modern_camera
            || host.classic_buttons
            || self.transition.current_state != GameState::InGame
        {
            return false;
        }
        let Some(action) = host.hud.squads.hit(x, y) else {
            return false;
        };
        if !self.lookat_input_enabled() || !self.modern_production_enabled() {
            return false;
        }
        let available = self
            .control.game_client
            .window_manager_owner_ref()
            .with_manager_ref(|manager| {
                if !super::super::hud_input_available(manager) {
                    return false;
                }
                manager
                    .get_window_under_cursor(x, y, false)
                    .is_none_or(|win| {
                        let win = win.borrow();
                        let name = win.get_name();
                        matches!(
                            name,
                            "ControlBar.wnd:WinUnitSelected"
                                | "ControlBar.wnd:CameoWindow"
                                | "ControlBar.wnd:RightHUD"
                                | "ControlBar.wnd:ControlBarParent"
                        ) || name.starts_with("ControlBar.wnd:UnitUpgrade")
                            || win.get_status().contains(WindowStatus::SEE_THRU)
                    })
            });
        if !available {
            return false;
        }
        if let Some(host) = self.application.gpui_menu.as_mut() {
            host.squad_pressed = true;
        }
        match action {
            Action::Group(slot) => self.handle_control_group_hotkey(slot),
            Action::Next(page) => {
                if let Some(host) = self.application.gpui_menu.as_mut() {
                    host.portrait_page = page;
                }
            }
            Action::Portrait(id) => {
                let by_type = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control));
                let remove = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift));
                self.select_hud_portrait(id, by_type, remove);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_click_modifiers_filter_the_live_selection_without_reordering_it() {
        let [a, b, c, stale] = [7, 8, 9, 10].map(ObjectId);
        let select = |id, by_type, remove| {
            filter_selection(&[a, b, c], id, by_type, remove, |id| {
                Some(if id == b { "Dozer" } else { "Ranger" })
            })
        };
        assert_eq!(select(c, false, false), Some(vec![c]));
        assert_eq!(select(c, false, true), Some(vec![a, b]));
        assert_eq!(select(c, true, false), Some(vec![a, c]));
        assert_eq!(select(c, true, true), Some(vec![b]));
        assert_eq!(select(stale, false, false), None);
    }

    #[test]
    fn squads_match_live_ownership_and_paginate_inside_the_retail_grid() {
        use crate::game_logic::{GameLogic, KindOf, Object, Team, ThingTemplate};
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("PortraitFixture");
        template.set_health(100.);
        template.add_kind_of(KindOf::Infantry);
        template.add_kind_of(KindOf::Selectable);
        let ids: Vec<_> = (1..=13).map(ObjectId).collect();
        for &id in &ids {
            let mut unit = Object::new(template.clone(), id, Team::USA);
            unit.owner_player_id = Some(0);
            world.add_object(unit);
        }
        world.process_player_create_team(0, 3, &ids[0..2]);
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        frame.selected = ids.clone();
        let grid = Rect(621, 483, 141, 109);
        let mut hud = Squads::default();
        hud.groups(
            &frame,
            world.get_player(0).unwrap(),
            &Rect(350, 455, 100, 20),
            800,
        );
        assert_eq!(hud.hit(400, 430), Some(Action::Group(3)));
        assert_eq!(hud.hit(400, 455), None);
        hud.portraits(&frame, &grid, 0, &mut |_| None);
        assert_eq!(hud.hit(621, 483), Some(Action::Portrait(ids[0])));
        assert_eq!(hud.hit(761, 591), Some(Action::Next(1)));
        assert_eq!(hud.hit(762, 591), None);
        let mut page = Squads::default();
        page.portraits(&frame, &grid, 1, &mut |_| None);
        assert_eq!(page.hit(621, 483), Some(Action::Portrait(ids[11])));
        assert_eq!(page.hit(761, 591), Some(Action::Next(0)));
        frame.objects[0].owner_player_id = Some(1);
        let mut mixed = Squads::default();
        mixed.portraits(&frame, &grid, 0, &mut |_| None);
        assert!(!mixed.has_portraits());
    }
}
