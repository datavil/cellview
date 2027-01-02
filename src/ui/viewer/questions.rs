//! The analyses that follow the steps, by name, with the question each answers. Those these data
//! cannot answer say what is missing. Nothing is worked out here: a question leads to its settings in
//! the panel or to the plot that answers it. None is in the panel before it is asked.

use super::*;
use crate::ui::workspace::{ShowPlot, SuggestTypes};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Question {
    Markers,
    Types,
    Conditions,
    Shares,
    Subset,
    Order,
    Active,
}

impl Question {
    /// In the order they are most often asked.
    const ALL: [Question; 7] = [
        Question::Markers,
        Question::Types,
        Question::Conditions,
        Question::Shares,
        Question::Subset,
        Question::Order,
        Question::Active,
    ];

    /// The name of its row, its icon, what the analysis is called and what it answers.
    fn words(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Question::Markers => (
                "ask-markers",
                "markers",
                "Marker genes",
                "What sets each group apart",
            ),
            Question::Types => (
                "ask-types",
                "embedding",
                "Cell type annotation",
                "Which cell type each group looks like",
            ),
            Question::Conditions => (
                "ask-conditions",
                "conditions",
                "Differential expression",
                "Genes that change between conditions",
            ),
            Question::Shares => (
                "ask-shares",
                "shares",
                "Cell composition",
                "Size of each group in every sample",
            ),
            Question::Subset => (
                "ask-subset",
                "select",
                "Subset analysis",
                "All steps again on some groups",
            ),
            Question::Order => (
                "ask-order",
                "order",
                "Trajectory",
                "Order the cells by pseudotime",
            ),
            Question::Active => (
                "ask-active",
                "active",
                "Pathways and regulators",
                "What is active in each group",
            ),
        }
    }

    /// The part of the panel with its settings, if it has any.
    fn part(self) -> Option<Part> {
        match self {
            Question::Order => Some(Part::Trajectory),
            Question::Active => Some(Part::Active),
            _ => None,
        }
    }
}

impl Viewer {
    /// What these data lack to answer it.
    fn unanswered(&self, question: Question) -> Option<&'static str> {
        const FIRST: &str = "Run the analysis first";
        let info = self.info.as_ref()?;
        let ungrouped = self.grouping.is_none().then_some(FIRST);
        // What the file does not have comes first, as no analysis brings it.
        match question {
            Question::Markers => self.why_not(View::Markers),
            Question::Types if !info.has_counts && info.layer_kind != "log" => {
                Some("Needs raw counts or their logarithms")
            }
            Question::Types if info.spots => Some(SPOTS),
            Question::Types if self.clusters().is_some() && self.clusters() == info.picked => {
                Some("Colour by other groups first")
            }
            Question::Types | Question::Subset => ungrouped,
            Question::Order => ungrouped.or((!info.has_graph).then_some(FIRST)),
            Question::Active if info.networks.iter().all(|n| n.megabytes.is_none()) => {
                Some("No table of pathways for these genes")
            }
            Question::Active => ungrouped.or((!info.can_score).then_some(FIRST)),
            Question::Conditions => self.why_not(View::Conditions),
            Question::Shares => self.why_not(View::Shares),
        }
    }

    /// Goes to where it is answered.
    fn ask_question(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let plot = |view| Box::new(ShowPlot(view));
        match question {
            Question::Markers => window.dispatch_action(plot(View::Markers), cx),
            Question::Conditions => window.dispatch_action(plot(View::Conditions), cx),
            Question::Shares => window.dispatch_action(plot(View::Shares), cx),
            Question::Types => window.dispatch_action(Box::new(SuggestTypes), cx),
            Question::Order => {
                let info = self.info.as_ref();
                let made = info.and_then(|i| i.trajectory.as_ref());
                let column = made.map(|t| t.column.clone());
                self.open_further(Part::Trajectory, cx);
                if let Some(column) = column.filter(|_| self.can_show(View::Embedding)) {
                    self.show_column(column, cx);
                }
            }
            Question::Active => self.open_further(Part::Active, cx),
            Question::Subset => self.start_subset(px(300.), window, cx),
        }
    }

    /// Opens an analysis alone in the panel, in sight, with the map beside it.
    fn open_further(&mut self, part: Part, cx: &mut Context<Self>) {
        self.open_step(None);
        self.parts
            .retain(|p| !matches!(p, Part::Trajectory | Part::Active));
        self.parts.insert(part);
        if !theme::panel() {
            theme::set_panel(true);
            settings::change(cx, |_| {});
        }
        // They are the last of the panel.
        self.side.scroll_to_bottom();
        if self.can_show(View::Embedding) {
            self.show_embedding(self.map_to_judge(), cx);
        } else {
            self.reading = None;
        }
        cx.notify();
    }

    /// Under the steps, the way to the page, and the settings of the analysis that was chosen there.
    pub(super) fn downstream(
        &self,
        info: &Arc<Info>,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let here = self.page() == Some(behind::Page::Questions);
        let way = div()
            .id("downstream")
            .debug_selector(|| "downstream".into())
            .mx(px(-8.))
            .px(px(8.))
            .h(px(30.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .cursor_pointer()
            .when(here, |d| d.bg(theme::sunken()))
            .hover(|s| s.bg(theme::sunken()))
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(theme::ink())
            .tooltip(tip("What can follow the clusters"))
            .on_click(cx.listener(|this, _, _, cx| this.show_downstream(cx)))
            .gap(px(11.))
            .child(
                // As wide as the marks of the steps, so that the name is under theirs.
                div()
                    .flex_none()
                    .w(px(18.))
                    .flex()
                    .justify_center()
                    .child(crate::icons::icon("active", 15., theme::ink())),
            )
            .child("Downstream analysis");
        let mut out = vec![div()
            .mt(px(4.))
            .pt(px(8.))
            .border_t_1()
            .border_color(theme::border())
            .child(way)
            .into_any_element()];
        for question in Question::ALL {
            let part = question.part().filter(|p| self.parts.contains(p));
            let Some(part) = part.filter(|_| self.unanswered(question).is_none()) else {
                continue;
            };
            let (_, icon, name, _) = question.words();
            let inside = match part {
                Part::Trajectory => self.trajectory_part(info, cx),
                _ => self.active_part(info, cx),
            };
            out.push(
                div()
                    .pt(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(crate::icons::icon(icon, 15., theme::ink()))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(12.))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme::ink())
                                    .child(name),
                            )
                            .child(
                                div()
                                    .id("close-analysis")
                                    .debug_selector(|| "close-analysis".into())
                                    .px(px(4.))
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .text_color(theme::muted())
                                    .hover(|s| s.text_color(theme::ink()))
                                    .tooltip(tip("Close"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.parts.remove(&part);
                                        cx.notify();
                                    }))
                                    .child("×"),
                            ),
                    )
                    .child(inside)
                    .into_any_element(),
            );
        }
        out
    }

    /// Opens the page.
    pub fn show_downstream(&mut self, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        self.open = None;
        self.reading = Some(behind::Page::Questions);
        cx.notify();
    }

    /// The page, in the place of the plot.
    pub(super) fn questions(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let cards = Question::ALL.map(|q| self.question_card(q, cx));
        // Four in a row show all without scrolling, where their buttons have room.
        let wide = self.stage_size(window).width >= px(770.);
        let across = if wide { 4 } else { 3 };
        let mut rows = Vec::new();
        let mut cards = cards.into_iter().peekable();
        while cards.peek().is_some() {
            let row = div().flex().gap(px(14.));
            let some: Vec<_> = cards.by_ref().take(across).collect();
            // The last row can have fewer, which are no wider for it.
            let empty = across - some.len();
            let empty = (0..empty).map(|_| div().flex_1().px(px(15.)));
            rows.push(row.children(some).children(empty));
        }
        div()
            .id("questions")
            .debug_selector(|| "page-questions".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .bg(theme::page())
            .px(px(24.))
            .py(px(18.))
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .child("Downstream analysis"),
            )
            .child(
                div()
                    .mt(px(3.))
                    .text_size(px(12.))
                    .text_color(theme::muted())
                    .child("What can follow the clusters, and what these data lack for the rest"),
            )
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .children(rows),
            )
            .into_any_element()
    }

    fn question_card(&self, question: Question, cx: &mut Context<Self>) -> gpui::Div {
        let (id, icon, name, says) = question.words();
        let missing = self.unanswered(question);
        let info = self.info.as_ref();
        let (button, about) = match question {
            Question::Markers => ("Show markers", "In a tab of its own"),
            Question::Types => ("Choose tissue", "In a tab of its own"),
            Question::Order if info.is_some_and(|i| i.trajectory.is_some()) => {
                ("Show pseudotime", "On the map")
            }
            Question::Order => ("Choose root group", "In the panel at the left"),
            Question::Active => ("Compute activity", "In the panel at the left"),
            Question::Conditions => ("Compare conditions", "In a tab of its own"),
            Question::Shares => ("Show shares", "In a tab of its own"),
            Question::Subset => ("Choose groups", "All steps on some groups only"),
        };
        let (ink, fill) = match missing {
            Some(_) => (theme::faint(), theme::paper()),
            None => (theme::ink(), theme::surface()),
        };
        div()
            .debug_selector(move || format!("{id}-card"))
            .flex_1()
            .min_w_0()
            .min_h(px(190.))
            .flex()
            .flex_col()
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme::border())
            .bg(fill)
            .child(crate::icons::icon(icon, 34., ink))
            .child(
                div()
                    .mt(px(12.))
                    .text_size(px(13.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .child(name),
            )
            .child(
                div()
                    .mt(px(3.))
                    .mb(px(12.))
                    .text_size(px(11.5))
                    .text_color(theme::muted())
                    .child(says),
            )
            .child(div().flex_1())
            .child(match missing {
                Some(why) => div()
                    .text_size(px(11.5))
                    .text_color(theme::code_number())
                    .child(why),
                None => {
                    div()
                        .flex()
                        .child(secondary(id, button, about).on_click(cx.listener(
                            move |this, _, window, cx| this.ask_question(question, window, cx),
                        )))
                }
            })
    }

    /// The questions that cannot be answered, and why.
    #[cfg(test)]
    pub(super) fn questions_open(&self) -> Vec<(String, &'static str)> {
        let all = Question::ALL.into_iter();
        all.filter_map(|q| Some((format!("{q:?}"), self.unanswered(q)?)))
            .collect()
    }
}
