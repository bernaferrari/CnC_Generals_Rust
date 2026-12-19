//! Per-screen branches of `MenuView::render`.
use super::*;

type Pane = gpui::Stateful<gpui::Div>;

/// Screen flags the command frame reads; computed once per frame in `render`.
pub(super) struct CommandFrameScreen<'a> {
    pub(super) challenge: bool,
    pub(super) file_browser: bool,
    pub(super) replay_scroll: &'a Option<gpui::ScrollHandle>,
    pub(super) roster: &'a Option<RosterKeys>,
    pub(super) save_browser: bool,
    pub(super) naming_save: bool,
}

impl MenuView {
    /// Report screen: score summary content with its action footer.
    pub(super) fn render_score_screen(
        &self,
        pane: Pane,
        score: &score::ScoreSummary,
        colors: ColorTokens,
        compact: bool,
        window: &Window,
        render_row: &mut impl FnMut(usize, MenuRow<'_>) -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let mut content = Vec::new();
        let mut actions = Vec::new();
        let mut save_replay = None;
        for (index, control) in self.frame.screen.controls.iter().enumerate() {
            let element = render_row(index, MenuRow::Control(control));
            if !self.classic && matches!(control, MenuControl::Action {
                action: MenuAction::Press(name), ..
            } if name.ends_with(":ButtonSaveReplay")) {
                save_replay = Some(element);
            } else if matches!(control, MenuControl::Action { .. }) {
                actions.push(element);
            } else {
                content.push(element);
            }
        }
        let footer = div().flex().items_center().gap_3();
        if !self.classic {
            let viewport = window.viewport_size();
            let width = (viewport.width - px(if compact { 24. } else { 64. })).min(px(1120.));
            let height = viewport.height - px(32.);
            let footer = footer.p_4().flex_shrink_0().bg(rgba(0x040b10ff)).border_t_1().border_color(rgba(0x000000ff))
                .when(actions.len() > 1, |row| row.justify_between())
                .when(actions.len() <= 1, |row| row.justify_end())
                .children(actions);
            return div().relative().size_full().bg(rgb(0x07121f))
                .children(score.backdrop_art().map(|path| {
                    img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)
                }))
                .child(div().relative().size_full().bg(rgba(0x040c19aa))
                    .flex().items_center().justify_center()
                    // The console's panel around the battle report.
                    .child(pane.relative().w(width).max_h(height).gap_0().child(
                        console::panel(div().flex().flex_col().min_h(px(0.))
                            .child(score.heading(save_replay)).children(content).child(footer))
                            .w_full().max_h(height))))
                .into_any_element();
        }
        let footer = if actions.len() > 1 {
            footer.justify_between()
        } else {
            footer.justify_end()
        };
        div()
            .relative()
            .size_full()
            .bg(colors.background)
            .children(score.backdrop_art().map(|path| {
                img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Fill)
            }))
            .children(score.frame_art().map(|path| {
                img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Fill)
            }))
            .child(pane.relative().children(content).child(footer.children(actions)))
            .into_any_element()
    }

    /// Loading and legal screens: briefing body over the stage backdrop with progress bars.
    pub(super) fn render_loading_screen(
        &self,
        pane: Pane,
        backdrop: shell_style::StageBackdrop<'_>,
        colors: ColorTokens,
        compact: bool,
        render_row: &mut impl FnMut(usize, MenuRow<'_>) -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let mut body = Vec::new();
        let mut progress = Vec::new();
        for (index, row) in self.frame.screen.rows().into_iter().enumerate() {
            if matches!(&row, MenuRow::Control(MenuControl::LoadingBriefing(info))
                if info.battlefield.is_empty() && info.slots.is_empty() && info.map.image.is_none() && info.map.positions.is_empty()
                    && info.commanders.iter().all(|c| c == &LoadPersona::default())) {
                continue;
            }
            let is_progress = matches!(&row, MenuRow::Control(MenuControl::Progress { .. }));
            let el = render_row(index, row);
            if is_progress { progress.push(el); } else { body.push(el); }
        }
        let shell = matches!(self.frame.screen.layout.as_str(), "shellgameloadscreen.wnd" | "legalpage.wnd");
        let logo = self.frame.screen.shell_logo.as_deref()
            .filter(|_| matches!(backdrop, shell_style::StageBackdrop::Solid));
        let kicker = if shell {
            self.frame.screen.controls.iter().any(|control| matches!(control,
                MenuControl::LoadingBriefing(info) if !info.battlefield.is_empty()))
                .then_some("LOADING REPLAY")
        } else if self.frame.screen.layout == "multiplayerloadscreen.wnd" {
            Some("LOADING BATTLEFIELD")
        } else {
            Some("DEPLOYING MISSION")
        };
        // A hairline that glows in the middle and fades out at both edges.
        let rule = |color: u32| {
            let clear = color & 0xffff_ff00;
            div().w_full().h(px(1.)).flex()
                .child(div().flex_1().h_full().bg(gpui::linear_gradient(90.,
                    gpui::linear_color_stop(rgba(clear), 0.), gpui::linear_color_stop(rgba(color), 1.))))
                .child(div().flex_1().h_full().bg(gpui::linear_gradient(90.,
                    gpui::linear_color_stop(rgba(color), 0.), gpui::linear_color_stop(rgba(clear), 1.))))
        };
        // Briefing band across the bottom of the screen, in the console's
        // style: a glowing top rule over dark glass, the briefing in a
        // centred column and the progress bars along its foot.
        let band = div().relative().w_full().flex().flex_col()
            .child(rule(0x3fb9d6ff))
            .child(rule(0x3fb9d640))
            .child(div().w_full().flex().justify_center()
                .bg(gpui::linear_gradient(180.,
                    gpui::linear_color_stop(rgba(0x0a1822f0), 0.),
                    gpui::linear_color_stop(rgba(0x03080cfa), 1.)))
                .child(div().w(px(1040.)).max_w_full().flex().flex_col()
                    .gap(px(if compact { 10. } else { 14. }))
                    .px(px(if compact { 18. } else { 36. }))
                    .pt(px(if compact { 14. } else { 20. }))
                    .pb(px(if compact { 16. } else { 26. }))
                    .children(kicker.map(|text| div().flex().items_center().gap_3()
                        .child(div().flex_none().text_xs().font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffd68c)).child(text))
                        .child(div().flex_1().h(px(1.)).bg(rgba(0xffd68c33)))))
                    .when(!body.is_empty(), |card| card.child(
                        div().min_h(px(0.)).flex().flex_col().gap_2()
                            .overflow_y_scrollbar().id("loading-briefing").children(body)))
                    .children(progress)));
        pane.child(shell_style::stage(backdrop, &colors).bg(rgb(0x081524)).child(
            div().relative().size_full().flex().flex_col().items_center().justify_end()
                .children(logo.map(|path| {
                    div().flex_1().min_h(px(0.)).w_full().flex().items_center().justify_center()
                        .overflow_hidden().child(img(path).w(px(if compact { 300. } else { 394. }))
                            .max_w_full().h(px(142.)).max_h_full().object_fit(ObjectFit::Contain))
                }))
                .child(band)
        )).into_any_element()
    }

    /// Alert and message-box dialogs.
    pub(super) fn render_alert_screen(
        &self,
        pane: Pane,
        backdrop: shell_style::StageBackdrop<'_>,
        colors: ColorTokens,
        render_row: &mut impl FnMut(usize, MenuRow<'_>) -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let mut index = 0;
        let [body_items, dismiss, action_items] = self.frame.screen.alert_rows(self.classic)
            .map(|rows| rows.into_iter().map(|row| {
                let element = render_row(index, row);
                index += 1;
                element
            }).collect::<Vec<_>>());
        pane.child(
            shell_style::stage(backdrop, &colors).child(
                div()
                    .relative()
                    .size_full()
                    .bg(rgba(0x040912aa))
                    .flex()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .child(
                        // Confirmations use the console's panel frame.
                        console::panel(
                            div()
                                .flex()
                                .flex_col()
                                .min_h(px(0.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .p_5()
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .overflow_y_scrollbar()
                                    .id(SharedString::from(format!(
                                        "alert-body/{}",
                                        self.frame.screen.layout
                                    )))
                                    .children(body_items),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .p_3()
                                    .bg(rgba(0x040b10ff))
                                    .border_t_1()
                                    .border_color(rgba(0x000000ff))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .children(dismiss)
                                    .children((!self.classic && !action_items.is_empty()).then(|| div().flex_1()))
                                    .children(action_items),
                            ),
                        )
                        .w(px(480.))
                        .max_w_full()
                        .max_h_full(),
                    ),
            ),
        )
        .into_any_element()
    }

    /// In-game pause menu.
    pub(super) fn render_pause_screen(
        &self,
        pane: Pane,
        backdrop: shell_style::StageBackdrop<'_>,
        colors: ColorTokens,
        render_row: &mut impl FnMut(usize, MenuRow<'_>) -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let mut items = Vec::new();
        let mut rows = self.frame.screen.rows();
        let mut separated = false;
        if !self.classic {
            rows.sort_by_key(|row| match row {
                MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                    if name.ends_with(":ButtonReturn") => 0,
                MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                    if name.ends_with(":ButtonRestart") => 2,
                MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                    if name.ends_with(":ButtonExit") => 3,
                _ => 1,
            });
        }
        for (index, row) in rows.into_iter().enumerate() {
            if !self.classic && !separated && matches!(&row,
                MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                if name.ends_with(":ButtonRestart") || name.ends_with(":ButtonExit"))
            {
                separated = true;
                items.push(div().flex_shrink_0().my_1().h(px(1.)).bg(rgba(0x6287a760)).into_any_element());
            }
            items.push(render_row(index, row));
        }
        pane.child(
            shell_style::stage(backdrop, &colors).child(
                div()
                    .relative()
                    .size_full()
                    .bg(rgba(0x04091299))
                    .flex()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .child(
                        // The console's panel: gunmetal rim, teal header
                        // band with the match clock, glass body.
                        console::panel(
                            div()
                                .flex()
                                .flex_col()
                                .min_h(px(0.))
                                .child(
                                    console::header("Game paused", None)
                                        .children(self.frame.screen.elapsed_seconds.filter(|_| !self.classic).map(|seconds| {
                                            div().flex().items_center().gap_2().text_sm()
                                                .text_color(rgba(0xb9dbe8ff))
                                                .child(gpui_kit::component::Icon::default().path("icons/clock.svg").size(px(15.)))
                                                .child(SharedString::from(match_clock(seconds)))
                                        })),
                                )
                            .child(
                                    div()
                                        .flex_1()
                                        .min_h(px(0.))
                                        .p_3()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .overflow_y_scrollbar()
                                        .id(SharedString::from(format!(
                                            "pause-menu/{}",
                                            self.frame.screen.layout
                                        )))
                                        .children(items),
                                ),
                        )
                        .w(px(384.))
                        .max_w_full()
                        .max_h_full(),
                    ),
            ),
        )
        .into_any_element()
    }

    /// Structured Generals command frame for Replay, Challenge, Save/Load, and Map Select screens.
    pub(super) fn render_command_frame_screen(
        &self,
        pane: Pane,
        screen: CommandFrameScreen<'_>,
        backdrop: shell_style::StageBackdrop<'_>,
        colors: ColorTokens,
        compact: bool,
        render_row: &mut impl FnMut(usize, MenuRow<'_>) -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let CommandFrameScreen { challenge, file_browser, replay_scroll, roster, save_browser, naming_save } = screen;
        // Structured Generals command frame for Replay, Challenge, Save/Load, and Map Select screens.
        let mut header_title: Option<SharedString> = None;
        let mut content_items = Vec::new();
        let mut footer_actions = Vec::new();
        let mut back_actions = Vec::new();
        let mut file_count = 0usize;
        for (index, row) in self.frame.screen.rows().into_iter().enumerate() {
            if header_title.is_none() {
                if let MenuRow::Control(
                    MenuControl::ScreenTitle(text) | MenuControl::Label(text),
                ) = &row
                {
                    header_title = Some(SharedString::from(text.clone()));
                    continue;
                }
            }
            let is_footer_button = matches!(
                &row,
                MenuRow::Control(MenuControl::Action {
                    action: MenuAction::Press(_),
                    checkbox: false,
                    selected: None,
                    ..
                })
            );
            if matches!(&row, MenuRow::Control(MenuControl::Action { action: MenuAction::Select { .. }, .. }
                | MenuControl::ReplayRow { .. }
                | MenuControl::SaveRow { new_save: false, .. })) {
                file_count += 1;
            }
            let is_back = (file_browser || challenge) && matches!(&row,
                MenuRow::Control(MenuControl::Action { action: MenuAction::Press(name), .. })
                if name.ends_with("Back") || name.ends_with("Cancel"));
            if naming_save && matches!(&row, MenuRow::Control(MenuControl::Text(_))) {
                content_items.push(div().text_sm().font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted_foreground).child("Save name").into_any_element());
            }
            let el = render_row(index, row);
            if is_back {
                back_actions.push(el);
            } else if is_footer_button {
                footer_actions.push(el);
            } else {
                content_items.push(el);
            }
        }
        if replay_scroll.is_some() && file_count == 0 && !back_actions.is_empty() {
            footer_actions.clear();
            content_items.push(replay::empty(&colors));
        }
        let border = rgba(0x6287a7a0);
        if challenge && header_title.is_none() {
            header_title = Some("Generals’ Challenge".into());
        }
        let library = file_browser && (file_count > 0 || self.frame.screen.controls.iter()
            .any(|control| matches!(control, MenuControl::SaveRow { .. })));
        let replay = self.frame.screen.layout.contains("replay");
        let naming_replay = file_browser && self.frame.screen.layout == "popupreplay.wnd";
        if save_browser && library && header_title.as_deref().is_some_and(|t| t.eq_ignore_ascii_case("Select Game")) {
            header_title = Some(if self.frame.screen.elapsed_seconds.is_some() { "SAVE / LOAD" } else { "LOAD GAME" }.into());
        } else if naming_save && header_title.as_deref().is_some_and(|t| t.eq_ignore_ascii_case("Enter game description")) {
            header_title = Some("SAVE GAME".into());
        }
        pane.child(
            shell_style::stage(backdrop, &colors).child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .justify_center()
                    .items_center()
                    .when(file_browser || challenge, |d| d.bg(rgba(0x04091299)))
                    .px(px(24.))
                    .py(px(28.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(if file_browser && !library { 500. } else if save_browser || naming_replay { 680. } else { 820. }))
                            .when(challenge, |d| d.w(px(1020.)).h(px(if compact { 498. } else { 572. })))
                            .when(library && save_browser, |d| d.h(px((235. + 56. * file_count as f32).min(540.))))
                            .max_w_full()
                            .max_h_full()
                            .border_1()
                            .border_t_2()
                            .border_color(border)
                            .bg(rgba(0x07101ef2))
                            .shadow_lg()
                            .children(header_title.map(|title| {
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_between()
                                    .px_5()
                                    .py_3()
                                    .bg(rgba(0x0d1b31ea))
                                    .border_b_1()
                                    .border_color(border)
                                    .gap_3()
                                    .children(file_browser.then(|| gpui_kit::component::Icon::default()
                                        .path(if replay { "icons/play.svg" } else if naming_save { "icons/save.svg" } else { "icons/folder-open.svg" })
                                        .size(px(20.)).text_color(rgb(0xeac37c))))
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_xl()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(colors.foreground)
                                            .child(title),
                                    )
                                    .children(self.frame.screen.elapsed_seconds.filter(|_| naming_save).map(|seconds|
                                        div().flex().items_center().gap_2().text_sm().text_color(colors.muted_foreground)
                                            .child(gpui_kit::component::Icon::default().path("icons/clock.svg").size(px(15.)))
                                            .child(SharedString::from(match_clock(seconds)))))
                                    .children(library.then(|| div().text_sm().text_color(colors.muted_foreground)
                                        .child(SharedString::from(format!("{} {}", file_count,
                                            if file_count == 1 { "file" } else { "files" })))))
                            }))
                            .child({
                                let body = div()
                                    .when(!replay || self.classic, |d| d.flex_1())
                                    .when(replay && !self.classic, |d| d.max_h(px(398.)))
                                    .min_h(px(0.))
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .p_4()
                                    .children(content_items);
                                let id = SharedString::from(format!("menu-screen-body/{}", self.frame.screen.layout));
                                if let Some(scroll) = replay_scroll.as_ref().or_else(|| roster.as_ref().map(|r| &r.body)) {
                                    body.relative().vertical_scrollbar(scroll).id(id)
                                        .track_scroll(scroll).overflow_y_scroll().into_any_element()
                                } else {
                                    body.overflow_y_scrollbar().id(id).into_any_element()
                                }
                            })
                            .children((!footer_actions.is_empty() || !back_actions.is_empty()).then(|| {
                                div()
                                    .flex_shrink_0()
                                    .p_3()
                                    .when(replay && !self.classic, |d| d.p_4())
                                    .bg(rgba(0x0a1527eb))
                                    .border_t_1()
                                    .border_color(border)
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .children(back_actions)
                                    .children((file_browser || challenge).then(|| div().flex_1()))
                                    .children(footer_actions)
                            })),
                    ),
            ),
        )
        .into_any_element()
    }
}
