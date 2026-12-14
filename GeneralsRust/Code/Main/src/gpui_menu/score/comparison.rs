//! Final counters share one linear scale per tab. A replay or old report
//! cannot supply historical samples, so the bars never imply a timeline.
use super::*;
use gpui_kit::{Entity, relative};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::gpui_menu) struct ReportTab {
    pub(super) category: Category,
    copied: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Category {
    #[default]
    Summary,
    Economy,
    Units,
    Buildings,
}

impl Category {
    fn columns(self) -> &'static [usize] {
        match self {
            Self::Summary => &[],
            Self::Economy => &[6, 7],
            Self::Units => &[0, 1, 2],
            Self::Buildings => &[3, 4, 5],
        }
    }

    fn peak(self, rows: &[ScoreRow]) -> i32 {
        rows.iter()
            .filter_map(|row| row.totals.as_ref())
            .flat_map(|values| self.columns().iter().map(move |&index| values[index]))
            .max()
            .unwrap_or(0)
            .max(0)
    }
}

fn fraction(value: i32, peak: i32) -> f32 {
    if peak <= 0 {
        return 0.;
    }
    (value as f32 / peak as f32).clamp(0., 1.)
}

// One record per participant. Use numeric counters directly so localized
// grouping, currency symbols and observer labels cannot become data.
fn table_text(report: &ScoreSummary) -> String {
    use std::fmt::Write;
    fn text(value: &str) -> String {
        let mut field = value.replace(['\t', '\n', '\r'], " ");
        if field.trim_start().starts_with(['=', '+', '-', '@', '"']) {
            field.insert(0, '\'');
        }
        field
    }
    let mut tsv = String::from(
        "Map\tSeconds\tPlayer\tUnits built\tUnits lost\tUnits destroyed\tBuildings built\tBuildings lost\tBuildings destroyed\tSupplies collected\tMoney spent",
    );
    let (map, seconds) = report
        .report
        .as_ref()
        .map(|r| (text(&r.map), r.elapsed.to_string()))
        .unwrap_or_default();
    for row in &report.rows {
        let Some(values) = row.totals else {
            continue;
        };
        write!(tsv, "\n{map}\t{seconds}\t{}", text(&row.cells[0])).unwrap();
        for value in values {
            write!(tsv, "\t{value}").unwrap();
        }
    }
    tsv
}

pub(super) fn tabs(
    report: &ScoreSummary,
    active: ReportTab,
    state: Entity<ReportTab>,
) -> impl IntoElement {
    let data = table_text(report);
    let copy_state = state.clone();
    let options = [
        (Category::Summary, "Summary"),
        (Category::Economy, "Economy"),
        (Category::Units, "Units"),
        (Category::Buildings, "Buildings"),
    ];
    div()
        .flex()
        .flex_shrink_0()
        .px_3()
        .bg(rgb(0x0a1728))
        .border_b_1()
        .border_color(rgb(0x2c435c))
        .children(options.into_iter().enumerate().map(|(i, (tab, label))| {
            let state = state.clone();
            div()
                .id(("report-tab", i))
                .cursor_pointer()
                .px_3()
                .h(px(38.))
                .flex()
                .items_center()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .border_b_2()
                .when(tab == active.category, |d| {
                    d.text_color(rgb(0xffd58a)).border_color(rgb(0xffc560))
                })
                .when(tab != active.category, |d| {
                    d.text_color(rgb(0xb4c9de))
                        .border_color(rgba(0))
                        .hover(|d| d.bg(rgb(0x162c44)).text_color(rgb(0xeaf2fa)))
                })
                .on_click(move |_, window, cx| {
                    state.update(cx, |value, cx| {
                        *value = ReportTab {
                            category: tab,
                            copied: false,
                        };
                        cx.notify();
                    });
                    window.refresh();
                })
                .child(label)
        }))
        .child(div().flex_1())
        .child(
            div()
                .id("copy-score-table")
                .cursor_pointer()
                .px_2()
                .flex()
                .items_center()
                .rounded_sm()
                .text_sm()
                .text_color(rgb(if active.copied { 0x86ddbf } else { 0xbcdff5 }))
                .hover(|d| d.bg(rgb(0x162c44)))
                .child(if active.copied {
                    "Copied"
                } else {
                    "Copy table"
                })
                .on_click(move |_, window, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(data.clone()));
                    copy_state.update(cx, |selection, cx| {
                        selection.copied = true;
                        cx.notify();
                    });
                    window.refresh();
                })
                .on_hover(move |hover, window, cx| {
                    if !*hover && state.read(cx).copied {
                        state.update(cx, |selection, cx| {
                            selection.copied = false;
                            cx.notify();
                        });
                        window.refresh();
                    }
                }),
        )
}

pub(super) fn chart(report: &ScoreSummary, tab: Category, roster: f32) -> AnyElement {
    let columns = tab.columns();
    let peak = tab.peak(&report.rows);
    let line = || {
        div()
            .flex()
            .items_center()
            .px_3()
            .gap_4()
            .min_w(px(roster + 24. + columns.len() as f32 * 142.))
            .min_h(px(48.))
            .py_2()
    };
    let name = || div().w(px(roster)).flex_shrink_0().text_sm();
    let cell = || div().min_w(px(126.)).flex_1();
    let headings = line()
        .bg(rgb(0x13223a))
        .text_color(rgb(0xc6d8e9))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(12.))
        .child(name().child(report.headings[0].clone()))
        .children(columns.iter().map(|&i| {
            let label = if i == 7 {
                "Money spent".to_owned()
            } else {
                report.headings[i + 1].clone()
            };
            cell().child(label)
        }));
    div()
        .min_h(px(0.))
        .overflow_scrollbar()
        .id(("score-comparison", columns[0]))
        .child(headings)
        .children(report.rows.iter().filter_map(|row| {
            let totals = row.totals?;
            Some(
                line()
                    .border_t_1()
                    .border_color(rgb(0x1d3047))
                    .text_color(rgb(0xeaf2fa))
                    .child(
                        name()
                            .flex()
                            .items_center()
                            .gap_2()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .w(px(4.))
                                    .h(px(24.))
                                    .bg(rgb(row.color & 0x00ff_ffff)),
                            )
                            .child(div().min_w(px(0.)).truncate().child(row.cells[0].clone())),
                    )
                    .children(columns.iter().map(|&i| {
                        let value = totals[i];
                        let fill = match i {
                            1 | 4 | 7 => 0xf69881,
                            2 | 5 => 0xffd58a,
                            _ => 0x5ed7cc,
                        };
                        let label = if tab == Category::Economy {
                            format!("${value}")
                        } else {
                            value.to_string()
                        };
                        cell()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .text_sm()
                            .child(label)
                            .child(
                                div()
                                    .w_full()
                                    .h(px(5.))
                                    .bg(rgb(0x223951))
                                    .rounded_sm()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(fraction(value, peak)))
                                            .bg(rgb(fill)),
                                    ),
                            )
                    })),
            )
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(totals: Option<[i32; 8]>) -> ScoreRow {
        ScoreRow {
            cells: Default::default(),
            totals,
            color: 0,
            icon: None,
            icon_name: None,
        }
    }

    #[test]
    fn copied_match_table_preserves_spending_and_omits_observers() {
        let mut player = row(Some([1, 2, 3, 4, 5, 6, 700, 490]));
        player.cells[0] = "=Player\tA".into();
        let report = ScoreSummary {
            report: Some(MatchReport {
                map: "Alpine\nAssault".into(),
                elapsed: 92,
                replay: true,
            }),
            rows: vec![row(None), player],
            headings: Default::default(),
            advice: None,
            artwork: Default::default(),
            backdrop_name: None,
        };
        let text = table_text(&report);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].split('\t').count(), 11);
        assert_eq!(
            lines[1],
            "Alpine Assault\t92\t'=Player A\t1\t2\t3\t4\t5\t6\t700\t490"
        );
    }

    #[test]
    fn comparison_uses_one_scale_per_category_and_ignores_observers() {
        let rows = [
            row(Some([14, 7, 21, 6, 5, 2, 1200, 3000])),
            row(None),
            row(Some([21, 20, 5, 9, 4, 12, 1850, 2400])),
        ];
        assert_eq!(Category::Economy.peak(&rows), 3000);
        assert_eq!(Category::Units.peak(&rows), 21);
        assert_eq!(Category::Buildings.peak(&rows), 12);
        assert_eq!(fraction(6, Category::Buildings.peak(&rows)), 0.5);
        assert_eq!(fraction(21, Category::Units.peak(&rows)), 1.);
    }

    #[test]
    fn empty_and_zero_totals_do_not_invent_progress() {
        assert_eq!(Category::Economy.peak(&[row(None)]), 0);
        assert_eq!(Category::Units.peak(&[row(Some([0; 8]))]), 0);
        assert_eq!(fraction(0, 0), 0.);
        assert_eq!(fraction(-1, 50), 0.);
    }
}
