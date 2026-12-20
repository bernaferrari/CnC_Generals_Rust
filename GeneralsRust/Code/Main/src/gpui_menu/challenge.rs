//! Generals Challenge roster grid and its keyboard navigation.
use super::*;

pub(super) fn roster_columns(width: f32) -> u16 {
    if width >= 884. { 3 } else if width >= 580. { 2 } else { 1 }
}

#[derive(Clone)]
pub(super) struct RosterKeys {
    pub(super) columns: u16,
    pub(super) handles: Vec<Option<FocusHandle>>,
    pub(super) grid: gpui::ScrollHandle,
    pub(super) body: gpui::ScrollHandle,
}

pub(super) fn roster_target(key: &str, current: Option<usize>, cols: usize, len: usize, enabled: impl Fn(usize) -> bool) -> Option<usize> {
    match key {
        "home" => (0..len).find(|&i| enabled(i)),
        "end" => (0..len).rev().find(|&i| enabled(i)),
        "right" | "down" if current.is_none() => (0..len).find(|&i| enabled(i)),
        "left" | "up" if current.is_none() => (0..len).rev().find(|&i| enabled(i)),
        "left" | "up" | "right" | "down" => {
            let i = current?;
            match key {
                "left" => (i / cols * cols..i).rev().find(|&j| enabled(j)),
                "right" => (i + 1..len.min((i / cols + 1) * cols)).find(|&j| enabled(j)),
                "up" => (0..i).rev().skip(cols - 1).step_by(cols).find(|&j| enabled(j)),
                _ => (i + cols..len).step_by(cols).find(|&j| enabled(j)),
            }
        }
        _ => None,
    }
}

impl RosterKeys {
    pub(super) fn navigate(&self, key: &str, root: &FocusHandle, window: &mut Window, cx: &mut Context<MenuView>) -> bool {
        let current = self.handles.iter().position(|h| h.as_ref().is_some_and(|h| h.is_focused(window)));
        if current.is_none() && !root.is_focused(window) {
            return false;
        }
        let Some(i) = roster_target(key, current, self.columns.into(), self.handles.len(),
            |i| self.handles[i].is_some()) else { return false };
        let Some(handle) = self.handles.get(i).and_then(Option::as_ref) else {
            return false;
        };
        handle.focus(window, cx);
        if let Some(tile) = self.grid.bounds_for_item(i) {
            let bounds = self.body.bounds();
            let mut offset = self.body.offset();
            offset.y += (bounds.top() - tile.top()).max(px(0.)) + (bounds.bottom() - tile.bottom()).min(px(0.));
            self.body.set_offset(offset);
        }
        cx.notify();
        true
    }
}

pub(super) fn render_challenge_roster(
    cards: &[ChallengeCard],
    revision: u64,
    roster: &RosterKeys,
    compact: bool,
    cx: &mut Context<MenuView>,
) -> gpui::AnyElement {
    let height = if compact { 100. } else { 120. };
    div()
        .grid()
        .grid_cols(roster.columns)
        .id("challenge-grid")
        .track_scroll(&roster.grid)
        .gap_3()
        .w_full()
        .flex_shrink_0()
        .children(cards.iter().enumerate().map(|(i, card)| {
            let event = MenuAction::Press(card.name.clone());
            let details = [card.branch.as_str(), card.rank.as_str()].into_iter()
                .filter(|s| has_bio_detail(s))
                .collect::<Vec<_>>();
            let portrait = div()
                .relative()
                .h_full()
                .w(px(if compact { 78. } else { 92. }))
                .flex_shrink_0()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x102237))
                .children(card.image.as_ref().map(|path| {
                    img(path.clone()).size_full().object_fit(ObjectFit::Cover)
                }))
                .children(card.image.is_none().then(|| {
                    div().text_xl().font_weight(FontWeight::BOLD).text_color(rgb(0xb2ccdf))
                        .child(card.title.split_whitespace().filter_map(|s| s.chars().next()).take(3).collect::<String>())
                }))
                .children(card.selected.then(|| {
                    div().absolute().bottom_0().right_0().size(px(24.))
                        .flex().items_center().justify_center()
                        .bg(rgb(0xffd68c)).text_color(rgb(0x112238))
                        .child(gpui_kit::component::Icon::default().path("icons/check.svg").size(px(16.)))
                }));
            let tile = div()
                .id(event.element_id())
                .role(gpui::accesskit::Role::RadioButton)
                .aria_label([card.title.as_str(), card.strategy.as_str()].into_iter().chain(details.iter().copied()).collect::<Vec<_>>().join(", "))
                .aria_selected(card.selected)
                .min_w(px(0.))
                .h(px(height))
                .border_1()
                .border_color(if card.selected { rgb(0xf8ca7c) } else { rgb(0x35516c) })
                .bg(if card.selected { rgb(0x23364c) } else { rgb(0x0e1e31) })
                .flex()
                .items_center()
                .child(portrait)
                .child(div()
                    .flex().flex_col().flex_1().min_w(px(0.)).px_3().gap_1()
                    .child(div().truncate().text_xs().font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0xffd68c)).child(card.strategy.clone()))
                    .child(div().truncate().text_base().font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xf2f6fc)).child(card.title.clone()))
                    .children(details.into_iter().map(|text| div().truncate().text_xs()
                        .text_color(rgb(0xb1c6dd)).child(text.to_owned()))));
            if let Some(handle) = &roster.handles[i] {
                let name = card.name.clone();
                tile.track_focus(handle).tab_index(i as isize)
                    .cursor_pointer()
                    .focus_visible(|s| s.border_color(rgb(0xffffff)))
                    .hover(|s| s.border_color(rgb(0xffdc99)).bg(rgb(0x203b56)))
                    .active(|s| s.bg(rgb(0x2a465d)))
                    .on_hover(cx.listener(move |_, over: &bool, _, cx| {
                        activate(cx, revision, MenuAction::ChallengeHover {
                            name: name.clone(), entering: *over,
                        }, Vec::new());
                    }))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        activate(cx, revision, event.clone(), view.text_edits(cx));
                    }))
                    .into_any_element()
            } else {
                tile.opacity(0.5).into_any_element()
            }
        }))
        .into_any_element()
}
