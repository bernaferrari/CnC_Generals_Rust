//! Per-row rendering for the structured menu screens.
use super::*;

/// Screen-wide values the row renderer reads; computed once per frame in `render`.
pub(super) struct RowScope<'a> {
    pub(super) revision: u64,
    pub(super) shell_screen: bool,
    pub(super) command_rail: bool,
    pub(super) compact: bool,
    pub(super) alert_dialog: bool,
    pub(super) destructive_dialog: bool,
    pub(super) pause_menu: bool,
    pub(super) file_browser: bool,
    pub(super) replay_scroll: &'a Option<gpui::ScrollHandle>,
    pub(super) roster: &'a Option<RosterKeys>,
    pub(super) save_browser: bool,
    pub(super) loading_screen: bool,
    pub(super) load_available: bool,
    pub(super) score: Option<&'a score::ScoreSummary>,
    pub(super) score_tabs: &'a Option<(score::ReportTab, Entity<score::ReportTab>)>,
    pub(super) options: Option<&'a options_style::OptionsLayout>,
    pub(super) skirmish_screen: bool,
    pub(super) colors: ColorTokens,
    pub(super) skirmish_viewport: gpui::Size<gpui::Pixels>,
}

/// A row with one primary action and an optional right-click action.
#[derive(Clone, Copy)]
struct ActionRow<'a> {
    control: &'a MenuControl,
    event: &'a MenuAction,
    alternate: Option<&'a MenuAction>,
    text: &'a str,
    enabled: bool,
    selected: Option<bool>,
}

#[derive(Clone, Copy)]
enum ActionHover {
    Glass { lead: bool },
    Reset,
    Gold,
    Destructive,
    Primary,
    Default,
}

fn gold_button(button: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    button
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(rgb(0xffda92), 0.),
            gpui::linear_color_stop(rgb(0xdba553), 1.),
        ))
        .border_color(rgb(0xffdfa0))
        .text_color(rgb(0x101d2c))
}

impl MenuView {
    fn render_checkbox(
        revision: u64,
        index: usize,
        event: &MenuAction,
        text: &str,
        enabled: bool,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let indicator = div()
            .size(px(18.))
            .flex_shrink_0()
            .rounded(px(2.))
            .border_1()
            .border_color(rgba(if checked {
                super::console::GOLD_EDGE
            } else if enabled {
                0x000000ff
            } else {
                0x00000080
            }))
            .bg(if checked {
                rgb(0xe6bc76)
            } else {
                rgb(0x061017)
            })
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(0x1a1205))
            .when(enabled && !checked, |socket| {
                socket.group_hover("console-check", |style| {
                    style.border_color(rgba(super::console::CYAN_EDGE))
                })
            })
            .children(checked.then_some("✓"));
        let toggle = div()
            .id(event.element_id())
            .role(gpui::accesskit::Role::CheckBox)
            .aria_label(text.to_owned())
            .aria_toggled(if checked {
                gpui::accesskit::Toggled::True
            } else {
                gpui::accesskit::Toggled::False
            })
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .min_h(px(36.))
            .px_3()
            .py_2()
            .rounded(px(2.))
            .border_1()
            .border_color(rgba(0x00000000))
            .child(indicator)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(if enabled { 0xc9dde6ff } else { 0x5f7884ff }))
                    .when(enabled, |label| {
                        label.group_hover("console-check", |style| {
                            style.text_color(rgba(super::console::TEXT))
                        })
                    })
                    .child(SharedString::from(text.to_owned())),
            );
        if enabled {
            let event = event.clone();
            toggle
                .tab_index(index as isize)
                .cursor_pointer()
                .group("console-check")
                .focus(|style| style.border_color(rgba(super::console::CYAN_EDGE)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    activate(cx, revision, event.clone(), view.text_edits(cx));
                }))
                .into_any_element()
        } else {
            toggle.opacity(0.55).into_any_element()
        }
    }

    fn file_row_label(
        &self,
        scope: &RowScope<'_>,
        control: &MenuControl,
        text: &str,
        selected: bool,
    ) -> gpui_kit::Div {
        let RowScope { colors, compact, save_browser, .. } = *scope;
        let (title, detail, new_save) = match control {
            MenuControl::ReplayRow { detail, .. } => (text, detail.as_str(), false),
            MenuControl::SaveRow {
                detail, new_save, ..
            } => (text, detail.as_str(), *new_save),
            _ => {
                let (title, detail) = text.split_once(" · ").unwrap_or((text, ""));
                (title, detail, false)
            }
        };
        let replay = self.frame.screen.layout.contains("replay");
        let clock = self.frame.screen.elapsed_seconds.filter(|_| new_save);
        div()
            .flex()
            .w_full()
            .min_w(px(0.))
            .items_center()
            .gap_3()
            .child(
                gpui_kit::component::Icon::default()
                    .path(if new_save {
                        "icons/plus.svg"
                    } else if replay {
                        "icons/play.svg"
                    } else {
                        "icons/save.svg"
                    })
                    .size(px(18.))
                    .text_color(if selected {
                        rgba(0xffd489ff).into()
                    } else {
                        colors.muted_foreground
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(px(0.))
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(new_save, |label| label.text_color(rgb(0xffda94)))
                            .child(SharedString::from(title.to_owned())),
                    )
                    .children(
                        (!detail.is_empty() && (new_save || replay || compact)).then(|| {
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(SharedString::from(detail.to_owned()))
                        }),
                    ),
            )
            .children(
                matches!(control, MenuControl::ReplayRow { mismatch: true, .. }).then(|| {
                    div()
                        .flex_shrink_0()
                        .rounded_sm()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .bg(rgba(0xffbd5820))
                        .text_color(rgb(0xffd58e))
                        .child("Version mismatch")
                }),
            )
            .children(clock.map(|seconds| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(rgb(0xffda94))
                    .child(
                        gpui_kit::component::Icon::default()
                            .path("icons/clock.svg")
                            .size(px(15.)),
                    )
                    .child(SharedString::from(match_clock(seconds)))
            }))
            .children((save_browser && !new_save && !compact).then(|| {
                div()
                    .text_sm()
                    .text_color(colors.muted_foreground)
                    .child(SharedString::from(detail.to_owned()))
            }))
            .child(
                div()
                    .w(px(16.))
                    .flex_shrink_0()
                    .children((selected).then(|| {
                        gpui_kit::component::Icon::default()
                            .path("icons/check.svg")
                            .size(px(16.))
                    })),
            )
    }

    fn action_aria_label(control: &MenuControl, text: &str) -> String {
        let (detail, mismatch) = match control {
            MenuControl::ReplayRow { detail, mismatch, .. } => (detail, *mismatch),
            MenuControl::SaveRow { detail, .. } => (detail, false),
            _ => return text.to_owned(),
        };
        let mut label = text.to_owned();
        if !detail.is_empty() {
            label.push_str(", ");
            label.push_str(detail);
        }
        if mismatch {
            label.push_str(", Version mismatch");
        }
        label
    }

    // GPUI sends Enter and Space through on_click on key release. A second
    // activation on key down would submit twice or toggle a checkbox back.
    pub(super) fn render_row(
        &self,
        scope: &RowScope<'_>,
        index: usize,
        row: MenuRow<'_>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let RowScope {
            revision,
            compact,
            alert_dialog,
            roster,
            loading_screen,
            score_tabs,
            colors,
            skirmish_viewport,
            ..
        } = *scope;
        let text_fields = &self.text_fields;

        let control = match row {
            MenuRow::Control(control) => control,
            MenuRow::Lobby { headings, slots } => {
                return render_lobby(
                    &headings,
                    &slots,
                    text_fields,
                    index,
                    revision,
                    self.open_picker.as_deref(),
                    &colors,
                    skirmish_viewport.height.into(),
                    cx,
                );
            }
        };
        let (event, alternate, text, enabled, selected, checkbox) = match control {
            MenuControl::Lan(_) => return div().into_any_element(),
            MenuControl::ScreenTitle(text) => {
                return div()
                    .when(!loading_screen && !alert_dialog, |d| d.px_2().py_1())
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .text_color(colors.foreground)
                    .child(SharedString::from(text.clone()))
                    .into_any_element();
            }
            MenuControl::ReplayFile { filename, .. } => {
                return div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .bg(rgb(0x10243b))
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        gpui_kit::component::Icon::default()
                            .path("icons/play.svg")
                            .size(px(16.))
                            .text_color(rgb(0xeac37c)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(SharedString::from(filename.clone())),
                    )
                    .into_any_element();
            }
            MenuControl::MapCaption(text) => {
                return div()
                    .w_full()
                    .px_2()
                    .py_1()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xe0b86cff))
                    .text_center()
                    .truncate()
                    .child(SharedString::from(text.clone()))
                    .into_any_element();
            }
            MenuControl::Label(text) | MenuControl::LobbyHeading { text, .. } => {
                return div()
                    .when(!loading_screen && !alert_dialog, |d| d.px_2().py_1())
                    .text_sm()
                    .when(loading_screen, |d| {
                        d.text_lg().font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(alert_dialog, |d| d.text_base())
                    .text_color(colors.foreground)
                    .child(SharedString::from(text.clone()))
                    .into_any_element();
            }
            MenuControl::LoadingBriefing(briefing) => {
                return render_briefing(briefing, &colors, compact);
            }
            MenuControl::ChallengeRoster(cards) => {
                let Some(roster) = roster.as_ref() else {
                    return div().into_any_element();
                };
                return render_challenge_roster(
                    cards,
                    revision,
                    roster,
                    compact,
                    cx,
                );
            }
            MenuControl::ScoreSummary(score) => {
                return score.render(&colors, self.classic, window, score_tabs.clone());
            }
            MenuControl::BattleHonors(honors) => {
                return skirmish::render_honors(honors, skirmish_viewport.width.into());
            }
            MenuControl::CareerStats(stats) => return skirmish::render_stats(stats, &colors),
            MenuControl::MapTile {
                action,
                text,
                selected,
                enabled,
                image,
                favorite,
                ..
            } => {
                let event = action.clone();
                let tile = skirmish::map_tile(text, image.as_deref(), *selected)
                    .id(event.element_id())
                    .role(gpui::accesskit::Role::ListBoxOption)
                    .aria_label(text.clone())
                    .aria_selected(*selected);
                let tile = if *enabled {
                    tile.tab_index(index as isize)
                        .cursor_pointer()
                        .focus_visible(|s| s.border_color(rgb(0xffffff)))
                        .hover(|s| s.border_color(rgb(0xffdd9a)).bg(rgb(0x1d3449)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            activate(cx, revision, event.clone(), view.text_edits(cx));
                        }))
                        .into_any_element()
                } else {
                    tile.opacity(0.5).into_any_element()
                };
                if *enabled
                    && let (Some(starred), MenuAction::Select { index: row, .. }) =
                        (favorite, action)
                {
                    return skirmish::with_favorite(
                        tile, *row, *starred, text, index, revision, cx,
                    );
                }
                return tile;
            }
            MenuControl::MapPreview(preview) => {
                let sidebar = skirmish::sidebar_width(
                    skirmish_viewport.width.into(),
                    self.frame.screen.layout == "skirmishmapselectmenu.wnd",
                );
                return render_map_preview(preview, index, revision, &colors, sidebar, cx);
            }
            MenuControl::Credits(lines) => {
                return render_credits(
                    lines,
                    revision,
                    &colors,
                    self.frame.screen.shell_logo.as_deref(),
                );
            }
            MenuControl::Progress { label, percent } => {
                return render_progress(label, *percent, &colors);
            }
            MenuControl::Text(text) => {
                return div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .tab_group()
                    .tab_index(index as isize)
                    .tab_stop(false)
                    .children((!text.label.is_empty()).then(|| {
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.muted_foreground)
                            .child(SharedString::from(text.label.clone()))
                    }))
                    .children(text_fields.get(&text.name).cloned())
                    .into_any_element();
            }
            MenuControl::Slider(slider) => {
                return render_slider(
                    slider,
                    index,
                    revision,
                    self.dragging_slider.as_ref(),
                    &colors,
                    cx,
                );
            }
            MenuControl::Choices(choices) => {
                return render_choices(
                    choices,
                    index,
                    revision,
                    false,
                    self.open_picker.as_deref(),
                    &colors,
                    cx,
                );
            }
            MenuControl::ReplayRow {
                action,
                text,
                enabled,
                selected,
                ..
            }
            | MenuControl::SaveRow {
                action,
                text,
                enabled,
                selected,
                ..
            } => (action, &None, text, enabled, selected, false),
            MenuControl::Action {
                action,
                alternate,
                text,
                enabled,
                selected,
                checkbox,
            } => (action, alternate, text, enabled, selected, *checkbox),
        };
        if checkbox {
            return Self::render_checkbox(
                revision, index, event, text, *enabled, *selected == Some(true), cx,
            );
        }

        self.render_menu_action(
            scope,
            index,
            ActionRow {
                control,
                event,
                alternate: alternate.as_ref(),
                text,
                enabled: *enabled,
                selected: *selected,
            },
            cx,
        )
    }

    fn render_menu_action(
        &self,
        scope: &RowScope<'_>,
        index: usize,
        row: ActionRow<'_>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let RowScope {
            shell_screen,
            command_rail,
            compact,
            alert_dialog,
            destructive_dialog,
            pause_menu,
            file_browser,
            load_available,
            score,
            options,
            skirmish_screen,
            colors,
            ..
        } = *scope;
        let ActionRow {
            control,
            event,
            text,
            enabled,
            selected,
            ..
        } = row;
        let list_row = matches!(event, MenuAction::Select { .. });
        let radio_button = !list_row && selected.is_some();
        let map_filter = matches!(event, MenuAction::Press(name)
            if name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonSystemMaps")
            || name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonUserMaps")
            || name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonFavoriteMaps")
            || name.ends_with("SkirmishMapSelectMenu.wnd:RadioButtonRecentMaps"));
        let button_short_name = match event {
            MenuAction::Press(name) => name.rsplit(':').next().unwrap_or(name.as_str()),
            _ => "",
        };
        let report_button = score.is_some() && !self.classic;
        let text = if report_button && matches!(button_short_name, "ButtonContinue" | "ButtonOk") {
            score::action_label(text)
        } else {
            text
        };
        let confirm_destructive = destructive_dialog
            && matches!(button_short_name, "ButtonYes" | "ButtonOk" | "ButtonOK");
        let primary_cta = if confirm_destructive {
            false
        } else if report_button {
            button_short_name == "ButtonContinue"
                || (button_short_name == "ButtonOk"
                    && !self.frame.screen.controls.iter().any(|control| {
                        matches!(control,
                    MenuControl::Action { action: MenuAction::Press(name), enabled: true, .. }
                    if name.ends_with(":ButtonContinue"))
                    }))
        } else {
            !(load_available && button_short_name == "ButtonSave")
                && matches!(
                    button_short_name,
                    "ButtonStart"
                        | "ButtonPlay"
                        | "ButtonOK"
                        | "ButtonOk"
                        | "ButtonAccept"
                        | "ButtonAdvanceAccept"
                        | "ButtonLoad"
                        | "ButtonSave"
                        | "ButtonYes"
                        | "ButtonSaveDescConfirm"
                        | "ButtonLoadConfirm"
                        | "ButtonLoadReplay"
                )
        };
        let destructive_cta = confirm_destructive
            || matches!(
                button_short_name,
                "ButtonExit"
                    | "ButtonQuit"
                    | "ButtonDelete"
                    | "ButtonExitGame"
                    | "ButtonDeleteReplay"
                    | "ButtonDeleteConfirm"
                    | "ButtonOverwriteConfirm"
            );
        let skirmish_action = matches!(event, MenuAction::Press(name)
        if matches!(name.as_str(),
            "SkirmishGameOptionsMenu.wnd:ButtonStart"
            | "SkirmishGameOptionsMenu.wnd:ButtonBack"
            | "SkirmishGameOptionsMenu.wnd:ButtonSelectMap"
            | "SkirmishMapSelectMenu.wnd:ButtonOK"
            | "SkirmishMapSelectMenu.wnd:ButtonBack"
        ));
        // Sidebar keys beside the skirmish map share the console glass.
        let console_key = !self.classic
            && matches!(event, MenuAction::Press(name)
            if matches!(name.as_str(),
                "SkirmishGameOptionsMenu.wnd:ButtonSelectMap"
            ));
        // Secondary footer commands (Back, Cancel, Defaults) as console keys.
        let footer_key = !self.classic
            && !primary_cta
            && !list_row
            && !radio_button
            && !console_key
            && (skirmish_action
                || (options.is_some()
                    && matches!(
                        button_short_name,
                        "ButtonBack" | "ButtonCancel" | "ButtonDefaults"
                    )));
        // Clearing the career record is rare: a small text link, not a key.
        let reset_link = !self.classic
            && matches!(event, MenuAction::Press(name)
            if name == "SkirmishGameOptionsMenu.wnd:ButtonReset");
        let button_art =
            (self.classic && selected.is_none() && matches!(event, MenuAction::Press(_)))
                .then_some(self.frame.screen.button_art.as_ref())
                .flatten();

        let shell_command =
            (command_rail || (pause_menu && !self.classic)) && !radio_button && !list_row;
        let back = !self.classic
            && (button_short_name.ends_with("Back") || button_short_name.ends_with("Cancel"));
        let modern_pause = pause_menu && !self.classic;
        let lead = matches!(button_short_name, "ButtonContinue" | "ButtonReturn")
            || (button_short_name == "ButtonSinglePlayer" && !self.frame.screen.controls.iter().any(|c|
                matches!(c, MenuControl::Action { action: MenuAction::Press(name), .. } if name.ends_with(":ButtonContinue"))));
        let save_replay = report_button && button_short_name == "ButtonSaveReplay";
        let gold_action = enabled
            && !self.classic
            && primary_cta
            && (skirmish_action
                || options.is_some()
                || file_browser
                || alert_dialog
                || report_button);
        let is_on = selected == Some(true);
        let label_content = if save_replay {
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    gpui_kit::component::Icon::default()
                        .path("icons/save.svg")
                        .size(px(16.)),
                )
                .child(SharedString::from(text.to_owned()))
        } else if shell_command {
            shell_style::command_label(
                button_short_name,
                text,
                enabled,
                self.frame.screen.continue_save.as_ref(),
                self.frame
                    .screen
                    .campaign_emblems
                    .get(button_short_name)
                    .map(PathBuf::as_path),
            )
        } else if (file_browser && list_row) || matches!(control, MenuControl::ReplayRow { .. }) {
            self.file_row_label(scope, control, text, is_on)
        } else if back {
            div()
                .flex()
                .items_center()
                .gap_2()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    gpui_kit::component::Icon::default()
                        .path("icons/arrow-left.svg")
                        .size(px(18.)),
                )
                .child(SharedString::from(text.to_owned()))
        } else if radio_button && !map_filter {
            div()
                .relative()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .size(px(14.))
                        .rounded_full()
                        .border_2()
                        .border_color(if is_on { colors.primary } else { colors.border })
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(
                            is_on.then(|| div().size(px(6.)).rounded_full().bg(colors.primary)),
                        ),
                )
                .child(SharedString::from(text.to_owned()))
        } else {
            div()
                .relative()
                .when(!list_row && !map_filter, |d| {
                    d.font_weight(FontWeight::SEMIBOLD)
                })
                .child(SharedString::from(text.to_owned()))
        };

        let action = div()
            .id(event.element_id())
            .role(if list_row {
                gpui::accesskit::Role::ListBoxOption
            } else if radio_button {
                gpui::accesskit::Role::RadioButton
            } else {
                gpui::accesskit::Role::Button
            })
            .aria_label(Self::action_aria_label(control, text))
            .when_some(selected, |item, active| item.aria_selected(active))
            .flex()
            .items_center()
            .when(!list_row && !radio_button && !shell_command && !back, |d| {
                d.justify_center()
            })
            .when(back || shell_command, |d| d.justify_start().text_left())
            .px_4()
            .py_2()
            .min_h(if list_row || map_filter {
                px(34.)
            } else {
                px(40.)
            })
            .rounded_sm()
            .border_1()
            .border_color(if primary_cta {
                rgba(0x7acef5cc)
            } else if destructive_cta {
                rgba(0xc2545488)
            } else {
                rgba(0x5268d888)
            })
            .bg(if primary_cta {
                rgba(0x163457ee)
            } else {
                rgba(0x101d32e2)
            })
            .when(
                !list_row && !radio_button && (shell_screen || score.is_some() || skirmish_screen),
                |button| {
                    button
                        .rounded_none()
                        .border_t_1()
                        .border_b_1()
                        .border_color(if primary_cta {
                            rgba(0xe0b86cee).into()
                        } else {
                            colors.primary
                        })
                        .bg(if primary_cta {
                            rgba(0x173558ec)
                        } else {
                            rgba(0x101d32de)
                        })
                        .text_center()
                },
            )
            .when(radio_button && !map_filter, |button| {
                button
                    .px_3()
                    .py_1()
                    .min_h(px(32.))
                    .border_1()
                    .border_color(if is_on {
                        colors.primary
                    } else {
                        rgba(0x5268d855).into()
                    })
                    .bg(if is_on {
                        rgba(0x183254cc)
                    } else {
                        rgba(0x0b1628aa)
                    })
                    .text_sm()
            })
            .when(skirmish_action, |button| button.min_w(px(152.)))
            .when(
                (file_browser || alert_dialog || report_button) && !self.classic && !list_row,
                |button| {
                    button
                        .min_w(px(104.))
                        .min_h(px(42.))
                        .rounded_none()
                        .border_color(if destructive_cta {
                            rgba(0xc8717199)
                        } else {
                            rgba(0x6287a7aa)
                        })
                        .when(destructive_cta, |button| button.text_color(rgb(0xffb2aa)))
                },
            )
            .when(gold_action, gold_button)
            .when(skirmish_action && !self.classic && !primary_cta, |button| {
                button.bg(rgba(0x15293fe6)).border_color(rgba(0x6484a6bb))
            });
        let action = Self::style_selectable_row(action, scope, row, map_filter, list_row)
            .when(shell_command, |button| {
                // Console keys: black lip over teal glass, the lead entry in gold.
                button
                    .min_h(px(if button_short_name == "ButtonContinue" {
                        62.
                    } else if compact {
                        44.
                    } else {
                        50.
                    }))
                    .flex_shrink_0()
                    .rounded(px(2.))
                    .border_1()
                    .border_color(rgba(if lead {
                        super::console::GOLD_EDGE
                    } else {
                        0x000000e0
                    }))
                    .text_left()
                    .text_color(rgba(if lead {
                        super::console::GOLD
                    } else {
                        super::console::TEXT
                    }))
                    .bg(super::console::glass(lead))
            })
            .when(pause_menu && !self.classic, |button| {
                button
                    .rounded_none()
                    .when(lead, gold_button)
                    .when(!lead, |button| {
                        button.bg(rgba(0x13263b80)).border_color(rgba(0x6083a145))
                    })
                    .when(destructive_cta, |button| button.text_color(rgb(0xffb4a8)))
            })
            .when(save_replay, |button| {
                button
                    .px_3()
                    .py_1()
                    .min_h(px(32.))
                    .flex_shrink_0()
                    .text_color(rgb(0xd5e6f5))
                    .bg(rgb(0x162f48))
                    .border_color(rgb(0x42617a))
            })
            .when_some(button_art, |button, artwork| {
                button
                    .relative()
                    .group(menu_button::GROUP)
                    .bg(rgba(0x00000000))
                    .border_color(rgba(0x00000000))
                    .child(artwork.render(enabled))
            })
            .when(console_key, |key| {
                key.w_full()
                    .min_w(px(0.))
                    .min_h(px(34.))
                    .py_1()
                    .flex_shrink_0()
                    .text_sm()
            })
            .when(console_key || footer_key, |key| {
                key.rounded(px(2.))
                    .border_1()
                    .border_color(rgba(0x000000e0))
                    .bg(super::console::glass(false))
                    .text_color(rgba(super::console::TEXT))
            })
            .when(reset_link, |link| {
                link.w_auto()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .flex_none()
                    .px(px(2.))
                    .py_0()
                    .rounded(px(2.))
                    .border_0()
                    .bg(rgba(0x00000000))
                    .text_size(px(11.))
                    .text_color(rgba(0x7fa3b5ff))
            })
            .child(label_content);

        let hover = if shell_command && !modern_pause {
            ActionHover::Glass { lead }
        } else if footer_key || console_key {
            ActionHover::Glass { lead: false }
        } else if reset_link {
            ActionHover::Reset
        } else if gold_action || (modern_pause && lead) {
            ActionHover::Gold
        } else if destructive_cta {
            ActionHover::Destructive
        } else if primary_cta {
            ActionHover::Primary
        } else {
            ActionHover::Default
        };
        Self::bind_menu_action(action, scope, index, row, hover, button_art.is_some(), cx)
    }

    fn style_selectable_row(
        action: gpui::Stateful<gpui::Div>,
        scope: &RowScope<'_>,
        row: ActionRow<'_>,
        map_filter: bool,
        list_row: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let RowScope {
            colors,
            save_browser,
            skirmish_viewport,
            ..
        } = *scope;
        let control = row.control;
        let is_on = row.selected == Some(true);
        action
            .when(map_filter, |tab| {
                tab.px(px(if f32::from(skirmish_viewport.width) < 920. {
                    6.
                } else {
                    12.
                }))
                .py_2()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .rounded_none()
                .border_0()
                .border_b_2()
                .border_color(if is_on {
                    rgba(0x7acef5ff)
                } else {
                    rgba(0x00000000)
                })
                .bg(if is_on {
                    rgba(0x1a315266)
                } else {
                    rgba(0x00000000)
                })
                .text_color(if is_on {
                    colors.foreground
                } else {
                    colors.muted_foreground
                })
            })
            .when(list_row, |row| {
                row.w_full()
                    .px_3()
                    .py_2()
                    .rounded_none()
                    .text_sm()
                    .text_left()
                    .border_0()
                    .border_l_2()
                    .border_color(if is_on {
                        rgba(0x7acef5ff)
                    } else {
                        rgba(0x00000000)
                    })
                    .bg(if is_on {
                        rgba(0x1c384fff)
                    } else {
                        rgba(0x0b152540)
                    })
            })
            .when(matches!(control, MenuControl::ReplayRow { .. }), |row| {
                row.flex_shrink_0().min_h(px(54.))
            })
            .when(save_browser && list_row, |row| {
                let new_save = matches!(control, MenuControl::SaveRow { new_save: true, .. });
                row.flex_shrink_0()
                    .min_h(px(if new_save { 64. } else { 48. }))
                    .when(new_save, |row| {
                        row.border_1()
                            .border_l_2()
                            .border_color(rgba(0xd4ac6977))
                            .bg(if is_on {
                                rgba(0x303139ff)
                            } else {
                                rgba(0x1b2230ff)
                            })
                    })
            })
    }

    fn bind_menu_action(
        action: gpui::Stateful<gpui::Div>,
        scope: &RowScope<'_>,
        index: usize,
        row: ActionRow<'_>,
        hover: ActionHover,
        has_art: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let RowScope {
            revision,
            replay_scroll,
            colors,
            ..
        } = *scope;
        let ActionRow {
            control,
            event,
            alternate,
            enabled,
            ..
        } = row;
        if enabled {
            let glass_edge = if matches!(hover, ActionHover::Glass { lead: true }) {
                0xfff0b0ff
            } else {
                super::console::CYAN_EDGE
            };
            let event = event.clone();
            let alternate = alternate.cloned();
            let replay_row =
                replay_scroll.is_some() && matches!(control, MenuControl::ReplayRow { .. });
            action
                .tab_index(index as isize)
                .cursor_pointer()
                .when(!has_art, |button| {
                    button
                        .focus(|style| {
                            style
                                .bg(colors.accent)
                                .text_color(rgb(0xffffff))
                                .border_color(rgb(0xf5f8ff))
                        })
                        .when(matches!(hover, ActionHover::Reset), |link| {
                            link.focus(|style| style.text_color(rgba(super::console::CYAN_EDGE)))
                        })
                        .when(matches!(hover, ActionHover::Glass { .. }), |key| {
                            key.focus(move |style| style.border_color(rgba(glass_edge)))
                        })
                        .hover(move |style| match hover {
                            ActionHover::Glass { lead } => style
                                .border_color(rgba(glass_edge))
                                .bg(super::console::glass_hot(lead)),
                            ActionHover::Reset => style.text_color(rgba(0xff9a8aff)),
                            ActionHover::Gold => style
                                .bg(rgb(0xffdf9e))
                                .text_color(rgb(0x101d2c))
                                .border_color(rgb(0xffebc5)),
                            ActionHover::Destructive => {
                                style.bg(rgba(0x521d24ee)).border_color(rgba(0xe06c75ff))
                            }
                            ActionHover::Primary => style
                                .bg(rgba(0x1e4a7aee))
                                .text_color(rgb(0xffffff))
                                .border_color(rgba(0xf2cd85ff)),
                            ActionHover::Default => {
                                style.bg(colors.accent).border_color(colors.primary)
                            }
                        })
                        .active(|style| style.bg(rgba(0x1a3f66ff)).text_color(rgb(0xffffff)))
                })
                .when(has_art, |button| {
                    button
                        .focus(|style| {
                            style
                                .text_color(rgb(0xbaff0c))
                                .border_color(rgba(0xbaff0ccc))
                        })
                        .hover(|style| style.text_color(rgb(0xbaff0c)))
                        .active(|style| style.text_color(rgb(0xffffff)))
                })
                .on_mouse_up(
                    gpui::MouseButton::Right,
                    cx.listener(move |view, _, _, cx| {
                        if let Some(action) = &alternate {
                            activate(cx, revision, action.clone(), view.text_edits(cx));
                        }
                    }),
                )
                .on_click(
                    cx.listener(move |view, click: &gpui::ClickEvent, window, cx| {
                        if replay_row {
                            view.focus.focus(window, cx);
                            if (click.click_count() >= 2
                                || matches!(click, gpui::ClickEvent::Keyboard(_)))
                                && let Some(load) =
                                    replay::selected_load(&view.frame.screen.controls, Some(&event))
                            {
                                activate(cx, revision, load, Vec::new());
                                return;
                            }
                        }
                        activate(cx, revision, event.clone(), view.text_edits(cx));
                    }),
                )
                .into_any_element()
        } else {
            action
                .opacity(0.55)
                .text_color(if has_art {
                    rgb(0x6b708f).into()
                } else {
                    colors.muted_foreground
                })
                .into_any_element()
        }
    }
}
