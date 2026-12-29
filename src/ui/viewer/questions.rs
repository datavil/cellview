//! The analyses that follow the steps, by name, with the question each answers. Those these data
//! cannot answer say what is missing. Nothing is worked out here: a question leads to the part of the
//! panel or to the plot that answers it.

use super::*;
use crate::ui::workspace::{ShowPlot, SuggestTypes};

const NO_SAMPLES: &str = "Needs a column that says which sample each cell is from";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Question {
    Markers,
    Types,
    Order,
    Active,
    Conditions,
    Shares,
    Subset,
}

impl Question {
    const ALL: [Question; 7] = [
        Question::Markers,
        Question::Types,
        Question::Order,
        Question::Active,
        Question::Conditions,
        Question::Shares,
        Question::Subset,
    ];

    /// The name of its button, its icon, what the analysis is called and what it answers.
    fn words(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Question::Markers => (
                "ask-markers",
                "markers",
                "Marker genes",
                "What sets each group apart from all other cells",
            ),
            Question::Types => (
                "ask-types",
                "embedding",
                "Cell type annotation",
                "Which cell type each group looks like, by CellTypist",
            ),
            Question::Order => (
                "ask-order",
                "order",
                "Trajectory",
                "Which cells come first, by diffusion pseudotime",
            ),
            Question::Active => (
                "ask-active",
                "active",
                "Pathways and regulators",
                "What is active in each group, by the genes they change",
            ),
            Question::Conditions => (
                "ask-conditions",
                "conditions",
                "Differential expression",
                "Which genes change between conditions, by DESeq2",
            ),
            Question::Shares => (
                "ask-shares",
                "shares",
                "Cell composition",
                "How large each group is in every sample. A plot, not a test",
            ),
            Question::Subset => (
                "ask-subset",
                "select",
                "Subset analysis",
                "What differs within some groups, with all steps run on them",
            ),
        }
    }
}

impl Viewer {
    /// What these data lack to answer it.
    fn unanswered(&self, question: Question) -> Option<&'static str> {
        const FIRST: &str = "Run the analysis first";
        let info = self.info.as_ref()?;
        // As the engine counts them, for the plots that compare samples.
        let samples = info
            .batches
            .iter()
            .filter(|c| info.kind(c) == Some(Kind::Groups) && Some(*c) != self.grouping.as_ref())
            .count();
        let ungrouped = self.grouping.is_none().then_some(FIRST);
        // What the file does not have comes first, as no analysis brings it.
        match question {
            Question::Markers => self.why_not(View::Markers),
            Question::Types if !info.has_counts && info.layer_kind != "log" => {
                Some("Needs raw counts or their logarithms, and this file has neither")
            }
            Question::Types if self.clusters().is_some() && self.clusters() == info.picked => {
                Some("The groups shown were drawn on a map. Colour by others first")
            }
            Question::Types | Question::Subset => ungrouped,
            Question::Order => ungrouped.or((!info.has_graph).then_some(FIRST)),
            Question::Active if info.networks.iter().all(|n| n.megabytes.is_none()) => {
                Some("There is no table of pathways for the genes of these data")
            }
            Question::Active => ungrouped.or((!info.can_score).then_some(FIRST)),
            Question::Conditions if !info.has_counts => {
                Some("Needs raw counts, and this file has none")
            }
            Question::Conditions if samples == 1 => {
                Some("Needs a second column, with the condition of each sample")
            }
            Question::Conditions | Question::Shares if samples == 0 => Some(NO_SAMPLES),
            Question::Conditions | Question::Shares => ungrouped,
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

    /// The way to the page, under the analyses the panel lists.
    pub(super) fn all_downstream(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .pt(px(8.))
            .flex()
            .child(
                secondary(
                    "downstream",
                    "All analyses",
                    "What else these data can answer",
                )
                .on_click(cx.listener(|this, _, _, cx| this.show_downstream(cx))),
            )
            .into_any_element()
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
