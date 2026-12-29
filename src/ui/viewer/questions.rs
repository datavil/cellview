//! The analyses that follow the steps, listed under them in the panel by name. Those these data cannot
//! answer are grey, and say what is missing. Nothing is worked out here: each leads to its settings
//! below it, or to the plot that answers it.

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
                Some("Needs raw counts or their logarithms")
            }
            Question::Types if self.clusters().is_some() && self.clusters() == info.picked => {
                Some("Colour by other groups first")
            }
            Question::Types | Question::Subset => ungrouped,
            Question::Order => ungrouped.or((!info.has_graph).then_some(FIRST)),
            Question::Active if info.networks.iter().all(|n| n.megabytes.is_none()) => {
                Some("No table of pathways for these genes")
            }
            Question::Active => ungrouped.or((!info.can_score).then_some(FIRST)),
            Question::Conditions if !info.has_counts => Some("Needs raw counts"),
            Question::Conditions if samples == 1 => Some("Needs a column of conditions"),
            Question::Conditions | Question::Shares if samples == 0 => {
                Some("Needs a column of samples")
            }
            Question::Conditions | Question::Shares => ungrouped,
        }
    }

    /// Whether something was made and kept. The plots are only looked at.
    fn answered(&self, question: Question) -> bool {
        let Some(info) = &self.info else {
            return false;
        };
        match question {
            Question::Types => info.names.values().any(|names| !names.is_empty()),
            Question::Subset => info.subsets.iter().any(|s| s.of == info.subset),
            Question::Order => info.trajectory.is_some(),
            Question::Active => !info.active.is_empty(),
            Question::Markers | Question::Conditions | Question::Shares => false,
        }
    }

    /// Goes to where it is answered. `at` is where the row was pressed.
    fn ask_question(
        &mut self,
        question: Question,
        at: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_editing(cx);
        let plot = |view| Box::new(ShowPlot(view));
        match question {
            Question::Markers => window.dispatch_action(plot(View::Markers), cx),
            Question::Conditions => window.dispatch_action(plot(View::Conditions), cx),
            Question::Shares => window.dispatch_action(plot(View::Shares), cx),
            Question::Types => window.dispatch_action(Box::new(SuggestTypes), cx),
            Question::Subset => self.start_subset(at, window, cx),
            Question::Order | Question::Active => {
                let Some(part) = question.part() else {
                    return;
                };
                if !self.parts.remove(&part) {
                    self.parts.insert(part);
                    // The settings can be below the end of the panel. What was found is longer than
                    // they are, and would take the row out of sight.
                    if !self.answered(question) {
                        self.side.scroll_to_bottom();
                    }
                }
                cx.notify();
            }
        }
    }

    /// Brings the list in sight.
    pub fn show_downstream(&mut self, cx: &mut Context<Self>) {
        if !theme::panel() {
            theme::set_panel(true);
            settings::change(cx, |_| {});
        }
        self.side.scroll_to_bottom();
        cx.notify();
    }

    /// The list, under the steps.
    pub(super) fn downstream(
        &self,
        info: &Arc<Info>,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let rows = Question::ALL.map(|q| self.question_row(q, info, cx));
        let title = steps::label_row("DOWNSTREAM ANALYSIS");
        std::iter::once(title).chain(rows).collect()
    }

    fn question_row(
        &self,
        question: Question,
        info: &Arc<Info>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (id, icon, name, about) = question.words();
        let missing = self.unanswered(question);
        let part = question.part().filter(|_| missing.is_none());
        let open = part.filter(|p| self.parts.contains(p));
        let ink = match missing {
            Some(_) => theme::faint(),
            None => theme::ink(),
        };
        let row = div()
            .id(id)
            .debug_selector(move || id.into())
            .mx(px(-8.))
            .px(px(8.))
            .h(px(26.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .gap(px(11.))
            .when(open.is_some(), |d| d.bg(theme::sunken()))
            .child(
                // As wide as the marks of the steps, so that the names are under theirs.
                div()
                    .flex_none()
                    .w(px(18.))
                    .flex()
                    .justify_center()
                    .child(crate::icons::icon(icon, 15., ink)),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(ink)
                    .child(name),
            )
            .when(self.answered(question), |d| {
                let done = div().debug_selector(move || format!("{id}-done"));
                let done = done.text_size(px(10.)).text_color(theme::muted());
                d.child(done.child("✓"))
            })
            .tooltip(tip(missing.unwrap_or(about)))
            .when(missing.is_none(), |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(theme::sunken()))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        this.ask_question(question, e.position().y, window, cx)
                    }))
            });
        let inside = open.map(|part| match part {
            Part::Trajectory => self.trajectory_part(info, cx),
            _ => self.active_part(info, cx),
        });
        div()
            .flex()
            .flex_col()
            .child(row)
            .children(inside.map(|d| div().pl(px(29.)).pt(px(4.)).pb(px(8.)).child(d)))
            .into_any_element()
    }

    /// The questions that cannot be answered, and why.
    #[cfg(test)]
    pub(super) fn questions_open(&self) -> Vec<(String, &'static str)> {
        let all = Question::ALL.into_iter();
        all.filter_map(|q| Some((format!("{q:?}"), self.unanswered(q)?)))
            .collect()
    }
}
