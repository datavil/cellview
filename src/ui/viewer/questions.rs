//! The analyses that follow the steps, by the question each answers. Those these data cannot
//! answer say what is missing. Nothing is worked out here: a question leads to the part of the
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
}

impl Question {
    const ALL: [Question; 6] = [
        Question::Markers,
        Question::Types,
        Question::Order,
        Question::Active,
        Question::Conditions,
        Question::Shares,
    ];

    /// The name of its button, its icon, the question and how it is answered.
    fn words(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Question::Markers => (
                "ask-markers",
                "markers",
                "What sets each group apart?",
                "Marker genes: those higher in a group than in all other cells",
            ),
            Question::Types => (
                "ask-types",
                "embedding",
                "Which cell types are they?",
                "Cell types suggested for each group by CellTypist, for the tissue you choose",
            ),
            Question::Order => (
                "ask-order",
                "order",
                "Which cells come first?",
                "Trajectory: the cells in order from the group you say it starts with",
            ),
            Question::Active => (
                "ask-active",
                "active",
                "What is active in each group?",
                "Pathways or regulators, told by the genes they change",
            ),
            Question::Conditions => (
                "ask-conditions",
                "conditions",
                "Which genes change between conditions?",
                "Such as treated against untreated, by DESeq2, each sample counted once",
            ),
            Question::Shares => (
                "ask-shares",
                "shares",
                "Do the groups differ in size between samples?",
                "The share of each sample's cells that each group is. It is a plot, not a test",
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
            Question::Types => ungrouped,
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

    /// The heading over the analyses that follow the steps, with the way to the page.
    pub(super) fn further_heading(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(steps::label_row("FURTHER ANALYSIS"))
            .child(
                secondary("by-question", "By question", "Find an analysis by question").on_click(
                    cx.listener(|this, _, _, cx| {
                        this.finish_editing(cx);
                        this.open = None;
                        this.reading = Some(behind::Page::Questions);
                        cx.notify();
                    }),
                ),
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
    pub(super) fn questions(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let cards = Question::ALL.map(|q| self.question_card(q, cx));
        let mut rows = Vec::new();
        let mut cards = cards.into_iter().peekable();
        while cards.peek().is_some() {
            let row = div().flex().gap(px(14.));
            rows.push(row.children(cards.by_ref().take(3)));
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
                    .child("What do you want to know?"),
            )
            .child(
                div()
                    .mt(px(3.))
                    .text_size(px(12.))
                    .text_color(theme::muted())
                    .child(
                        "Further analyses, by the question each answers. Those these data cannot \
                         answer say what is missing.",
                    ),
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
        let (id, icon, asks, says) = question.words();
        let missing = self.unanswered(question);
        let info = self.info.as_ref();
        let (button, about) = match question {
            Question::Markers => ("Show them", "In a tab of its own"),
            Question::Types => ("Choose the tissue", "In a tab of its own"),
            Question::Order if info.is_some_and(|i| i.trajectory.is_some()) => {
                ("Show the order", "On the map")
            }
            Question::Order => ("Choose the start", "In the panel at the left"),
            Question::Active => ("Look for them", "In the panel at the left"),
            Question::Conditions => ("Compare them", "In a tab of its own"),
            Question::Shares => ("Show them", "In a tab of its own"),
        };
        let (ink, fill) = match missing {
            Some(_) => (theme::faint(), theme::paper()),
            None => (theme::ink(), theme::surface()),
        };
        div()
            .flex_1()
            .min_w_0()
            .min_h(px(200.))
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
                    .child(asks),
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
