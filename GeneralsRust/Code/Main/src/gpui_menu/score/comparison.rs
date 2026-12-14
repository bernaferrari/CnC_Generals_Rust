//! Final counters share one linear scale per tab. A replay or old report
//! cannot supply historical samples, so the bars never imply a timeline.
use super::*;
use gpui_kit::{Entity, relative};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::gpui_menu) enum ReportTab {
    #[default]
    Summary,
    Economy,
    Units,
    Buildings,
}

impl ReportTab {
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

pub(super) fn tabs(active: ReportTab, state: Entity<ReportTab>) -> impl IntoElement {
    let options = [
        (ReportTab::Summary, "Summary"),
        (ReportTab::Economy, "Economy"),
        (ReportTab::Units, "Units"),
        (ReportTab::Buildings, "Buildings"),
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
                .when(tab == active, |d| {
                    d.text_color(rgb(0xffd58a)).border_color(rgb(0xffc560))
                })
                .when(tab != active, |d| {
                    d.text_color(rgb(0xb4c9de))
                        .border_color(rgba(0))
                        .hover(|d| d.bg(rgb(0x162c44)).text_color(rgb(0xeaf2fa)))
                })
                .on_click(move |_, window, cx| {
                    state.update(cx, |value, cx| {
                        *value = tab;
                        cx.notify();
                    });
                    window.refresh();
                })
                .child(label)
        }))
}

pub(super) fn chart(report: &ScoreSummary, tab: ReportTab, roster: f32) -> AnyElement {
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
                        let label = if tab == ReportTab::Economy {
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
    fn comparison_uses_one_scale_per_category_and_ignores_observers() {
        let rows = [
            row(Some([14, 7, 21, 6, 5, 2, 1200, 3000])),
            row(None),
            row(Some([21, 20, 5, 9, 4, 12, 1850, 2400])),
        ];
        assert_eq!(ReportTab::Economy.peak(&rows), 3000);
        assert_eq!(ReportTab::Units.peak(&rows), 21);
        assert_eq!(ReportTab::Buildings.peak(&rows), 12);
        assert_eq!(fraction(6, ReportTab::Buildings.peak(&rows)), 0.5);
        assert_eq!(fraction(21, ReportTab::Units.peak(&rows)), 1.);
    }

    #[test]
    fn empty_and_zero_totals_do_not_invent_progress() {
        assert_eq!(ReportTab::Economy.peak(&[row(None)]), 0);
        assert_eq!(ReportTab::Units.peak(&[row(Some([0; 8]))]), 0);
        assert_eq!(fraction(0, 0), 0.);
        assert_eq!(fraction(-1, 50), 0.);
    }
}
