//! What is behind the plots of the analysis: the code its settings write, also as a notebook, how Cytoplex would
//! run it, what the data are made of, what was done in words for a paper, and the run before. Each is read in a window of its own over the stage.
//! The steps that choose the cells and the clusters are pages too, drawn by `cells` and `clusters`.
//! They are opened from the panel, as the questions of `questions` are, and not from the menu of the others.

use super::*;
use crate::data::Part;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Page {
    Cells,
    Clusters,
    Questions,
    Code,
    Notebook,
    Plan,
    Data,
    Methods,
    Compare,
}

impl Page {
    const ALL: [Page; 9] = [
        Page::Cells,
        Page::Clusters,
        Page::Questions,
        Page::Code,
        Page::Notebook,
        Page::Plan,
        Page::Data,
        Page::Methods,
        Page::Compare,
    ];

    /// Whether the way to it is in the panel, and is not what is behind the analysis.
    pub(super) fn is_in_panel(self) -> bool {
        matches!(self, Page::Cells | Page::Clusters | Page::Questions)
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Page::Cells => "cells",
            Page::Clusters => "clusters",
            Page::Questions => "questions",
            Page::Code => "code",
            Page::Notebook => "notebook",
            Page::Plan => "plan",
            Page::Data => "data",
            Page::Methods => "methods",
            Page::Compare => "compare",
        }
    }

    pub(super) fn from_key(key: &str) -> Option<Page> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }

    fn label(self) -> &'static str {
        match self {
            Page::Cells => "Filtering",
            Page::Clusters => "Clustering",
            Page::Questions => "Downstream analysis",
            Page::Code => "Code",
            Page::Notebook => "Notebook",
            Page::Plan => "Plan",
            Page::Data => "Data",
            Page::Methods => "Methods",
            Page::Compare => "Compare",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Page::Cells => "Which cells to keep",
            Page::Clusters => "How finely to split the cells",
            Page::Questions => "What can follow the clusters",
            Page::Code => "What the settings run, in Python",
            Page::Notebook => "The same code, a cell for each step",
            Page::Plan => "How Cytoplex would run it, first to last",
            Page::Data => "What the data are made of now",
            Page::Methods => "Methods section for a paper",
            Page::Compare => "This run beside the previous one",
        }
    }
}

/// So many bytes, as people say it.
pub(super) fn bytes(n: f64) -> String {
    match n {
        n if n >= 1e9 => format!("{:.1} GB", n / 1e9),
        n if n >= 1e6 => format!("{:.0} MB", n / 1e6),
        n => format!("{:.0} kB", n / 1e3),
    }
}

impl Viewer {
    /// Whether there is anything to read there.
    pub(super) fn has_page(&self, page: Page) -> bool {
        match page {
            Page::Cells => self.info.as_ref().is_some_and(|i| i.has_counts),
            // Its clusters are found on the graph of the analysis and drawn on its map.
            Page::Clusters => self
                .info
                .as_ref()
                .is_some_and(|i| i.analysed && i.has_graph && !i.embeddings.is_empty()),
            Page::Questions => self.info.is_some(),
            Page::Code => self.code.is_some(),
            Page::Notebook => !self.notebook.is_empty(),
            Page::Plan => self.plan.is_some(),
            Page::Data => self.sketch.is_some(),
            Page::Methods => self.info.as_ref().is_some_and(|i| i.analysed),
            Page::Compare => self.info.as_ref().is_some_and(|i| i.can_compare),
        }
    }

    /// What is read in the place of the plot, if anything is.
    pub(super) fn page(&self) -> Option<Page> {
        self.reading
            .filter(|page| self.analysing && self.busy.is_none() && self.has_page(*page))
    }

    /// The menu of what is behind the steps, and the one read now.
    pub(super) fn report(&self, fit: bar::Fit, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let there = |page: &Page| !page.is_in_panel() && self.has_page(*page);
        let pages: Vec<_> = Page::ALL.into_iter().filter(there).collect();
        if pages.is_empty() {
            return None;
        }
        let name = match self.page().filter(there) {
            Some(page) if fit == bar::Fit::Whole => format!("Report: {} ▾", page.label()),
            _ => "Report ▾".into(),
        };
        let says = "Code, methods and more";
        Some(
            self.pill_with_menu(Dropdown::Report, "report", name, says, cx, |this, cx| {
                let line = |page: Page| {
                    let id = SharedString::from(format!("view-{}", page.key()));
                    item(id, page.label(), this.page() == Some(page))
                        .child(label(page.about()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.finish_editing(cx);
                            this.open = None;
                            this.reading = Some(page);
                            cx.notify();
                        }))
                        .into_any_element()
                };
                pages.into_iter().map(line).collect()
            }),
        )
    }

    /// The bar under a page, which leads back to the plots and on to the other pages.
    pub(super) fn bar_under(
        &self,
        page: Page,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let info = self.info.clone()?;
        let fit = self.fit(window, cx);
        let mut pills = vec![self.plots(&info, fit, cx)];
        pills.extend(self.report(fit, cx));
        let behind = if page.is_in_panel() {
            theme::page()
        } else {
            theme::bar()
        };
        let bar = div().flex_none().flex().bg(behind);
        Some(bar.px(px(16.)).pb(px(10.)).pt(px(4.)).child(group(pills)))
    }

    pub(super) fn behind(
        &self,
        page: Page,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let copy = |id, name, text: &str| {
            let text = text.to_string();
            secondary(id, name, "Copy to the clipboard").on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
            })
        };
        let (inside, action) = match page {
            Page::Cells => return self.choose_cells(cx),
            Page::Clusters => return self.choose_clusters(cx),
            Page::Questions => return self.questions(window, cx),
            Page::Code => {
                let code = self.code.as_deref().unwrap_or_default();
                (
                    crate::ui::code::block("code", code, 12.5, true)
                        .flex_none()
                        .into_any_element(),
                    Some(copy("copy-code", "Copy the code", code)),
                )
            }
            Page::Notebook => (notebook_page(&self.notebook).into_any_element(), None),
            Page::Plan => {
                let plan = self.plan.as_deref();
                let text = plan.map_or("", |p| &p.text);
                (
                    div().children(plan.map(plan_page)).into_any_element(),
                    (!text.is_empty()).then(|| copy("copy-plan", "Copy the plan", text)),
                )
            }
            Page::Data => (
                div()
                    .children(self.sketch.as_deref().map(data_page))
                    .into_any_element(),
                None,
            ),
            Page::Methods => {
                let (inside, text) = self.methods_page();
                let copy = text.map(|text| copy("copy-methods", "Copy the text", &text));
                (inside, copy)
            }
            Page::Compare => (self.compare_page(cx), None),
        };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(44.))
            .px(px(18.))
            .bg(theme::sunken())
            .rounded_t(px(11.))
            .border_b_1()
            .border_color(theme::border())
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .child(page.label()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(theme::muted())
                    .child(page.about()),
            )
            .children(action);
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .bg(theme::bar())
            .p(px(22.))
            .pb(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(theme::border())
                    .bg(theme::paper())
                    .shadow_lg()
                    .child(bar)
                    .child(
                        div()
                            .id(page.key())
                            .debug_selector(move || format!("page-{}", page.key()))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(20.))
                            .child(inside),
                    ),
            )
            .into_any_element()
    }
}

/// The steps as Jupyter shows cells: the name of each over its code, and beside that the place of
/// its number, empty as long as it was not run there.
fn notebook_page(cells: &[NotebookCell]) -> gpui::Div {
    const SIZE: f32 = 12.;
    const ASIDE: f32 = 46.;
    let cells = cells.iter().enumerate().map(|(i, cell)| {
        let number = div()
            .flex_none()
            .w(px(ASIDE))
            .pt(px(10.))
            .font_family(theme::MONO)
            .text_size(px(11.))
            .line_height(px(SIZE * 1.65))
            .text_color(theme::faint())
            .child("[ ]:");
        let code = div()
            .flex_1()
            .min_w_0()
            .px(px(12.))
            .py(px(9.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme::border())
            .bg(theme::sunken())
            .child(crate::ui::code::block("cell-code", &cell.code, SIZE, false));
        div()
            .id(("cell", i))
            .debug_selector(move || format!("cell-{i}"))
            .flex()
            .flex_col()
            .gap(px(7.))
            .child(
                div()
                    .pl(px(ASIDE))
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .child(cell.name.clone()),
            )
            .child(div().flex().child(number).child(code))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .max_w(px(860.))
        .children(cells)
}

/// The stages of a plan from the first to the last, each in a box with the steps that run
/// together in it.
fn plan_page(plan: &Plan) -> gpui::Div {
    let page = div()
        .flex()
        .flex_col()
        .max_w(px(760.))
        .text_size(px(12.))
        .text_color(theme::muted());
    if let Some(why) = &plan.why {
        return page.child(why.clone());
    }
    let last = plan.stages.len().saturating_sub(1);
    let stages = plan.stages.iter().enumerate().map(|(i, stage)| {
        let steps = stage.steps.iter().map(|step| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::ink())
                        .child(step.name.clone()),
                )
                .child(
                    div()
                        .font_family(theme::MONO)
                        .text_size(px(10.5))
                        .child(step.what.clone()),
                )
                .children(step.note.clone())
        });
        let together = (stage.steps.len() > 1).then_some("together, ");
        // A line from each to the next, through the middle of the numbers.
        let rail = div()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .w(px(22.))
            .child(
                div()
                    .size(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(theme::code_call().opacity(0.14))
                    .text_size(px(10.5))
                    .text_color(theme::code_call())
                    .child((i + 1).to_string()),
            )
            .when(i < last, |d| {
                d.child(div().flex_1().w(px(1.)).bg(theme::border()))
            });
        div().flex().gap(px(12.)).child(rail).child(
            div()
                .flex_1()
                .min_w_0()
                .mb(px(8.))
                .flex()
                .items_start()
                .gap(px(16.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(8.))
                .bg(theme::sunken())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .children(steps),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(250.))
                        .text_right()
                        .text_size(px(11.))
                        .child(format!("{}{}", together.unwrap_or(""), stage.how)),
                ),
        )
    });
    page.child(div().pb(px(14.)).child(format!(
        "About {} to read, and at most about {} of memory. Estimated before it runs.",
        bytes(plan.reads),
        bytes(plan.memory)
    )))
    .children(stages)
}

/// The data as boxes: what has a row for each cell is as tall as the table of values, and
/// beside it; what has one for each gene is as wide, and over it.
fn data_page(sketch: &Sketch) -> gpui::Div {
    let count = |n: Option<usize>, of: &str| match n {
        Some(n) => format!("{} {of}", thousands(n)),
        None => of.to_string(),
    };
    let part = |part: &Part| {
        div()
            .min_w_0()
            .child(
                div()
                    .font_family(theme::MONO)
                    .text_size(px(11.))
                    .text_color(theme::text())
                    .child(part.name.clone()),
            )
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(theme::muted())
                    .child(part.says.clone()),
            )
    };
    let named = |name: &str, color: gpui::Hsla| {
        div()
            .flex_none()
            .text_size(px(11.5))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(color)
            .child(name.to_string())
    };
    let boxed = |color: gpui::Hsla| {
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(9.))
            .p(px(12.))
            .rounded(px(8.))
            .bg(color.opacity(0.10))
    };
    let column = |name: &str, color, parts: &[Part]| {
        (!parts.is_empty()).then(|| {
            boxed(color)
                .flex_1()
                .child(named(name, color))
                .children(parts.iter().map(|p| part(p).w_full()))
        })
    };
    const VALUES: f32 = 1.5;
    let wide = |d: gpui::Div| {
        let mut d = d.flex_1();
        d.style().flex_grow = Some(VALUES);
        d
    };
    let columns = [&sketch.of_cells, &sketch.maps, &sketch.graphs];
    let beside = columns.iter().filter(|c| !c.is_empty()).count();
    let genes = wide(boxed(theme::code_argument()))
        .child(named("About each gene", theme::code_argument()))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(16.))
                .gap_y(px(8.))
                .children(sketch.of_genes.iter().map(part)),
        );
    // One sheet on another, the one in use in front.
    let sheets = sketch.layers.iter().enumerate().map(|(i, layer)| {
        div()
            .min_w_0()
            .ml(px(8. * i as f32))
            .p(px(10.))
            .rounded(px(6.))
            .bg(theme::code_call().opacity(if i == 0 { 0.20 } else { 0.10 }))
            .child(part(layer).w_full())
    });
    let values = wide(boxed(theme::code_call()))
        .min_h(px(260.))
        .child(named("Values", theme::code_call()))
        .children(sheets)
        .child(div().flex_1())
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme::muted())
                .child(format!(
                    "{} down, {} across",
                    count(sketch.cells, "cells"),
                    count(sketch.genes, "genes")
                )),
        );
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .gap(px(10.))
                .child(genes)
                // As much room as the boxes under it take.
                .children((0..beside).map(|i| {
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .px(px(12.))
                        .when(i == 0, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .left(px(12.))
                                    .bottom(px(6.))
                                    .w(px(250.))
                                    .text_size(px(11.))
                                    .text_color(theme::muted())
                                    .child(
                                        "Below, each box has a row for every cell. The one at \
                                         the left has a column for every gene.",
                                    ),
                            )
                        })
                })),
        )
        .child(
            div()
                .flex()
                .gap(px(10.))
                .child(values)
                .children(column(
                    "About each cell",
                    theme::code_text(),
                    &sketch.of_cells,
                ))
                .children(column("Maps", theme::code_number(), &sketch.maps))
                .children(column(
                    "Between cells",
                    theme::code_keyword(),
                    &sketch.graphs,
                )),
        )
}
