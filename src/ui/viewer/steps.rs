//! The steps of the analysis, listed in the panel in the order they are run. Each says how it
//! stands, and opens to its settings and to what they are judged by over the view.

use super::behind::{bytes, Page};
use super::*;
use crate::data::duration;

/// The steps in their order, as parts of the panel.
const STEPS: [Part; 6] = [
    Part::Filtering,
    Part::Doublets,
    Part::Features,
    Part::Components,
    Part::Neighbours,
    Part::Clustering,
];

/// How a step stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mark {
    /// Not run yet. The steps have their number.
    New(Option<usize>),
    /// Not asked for, so it is passed over.
    Off,
    Done,
    /// Its own settings are others than those it was run with.
    Changed,
    /// One before it is changed, so it will be run again with it.
    Again,
}

/// How each of `STEPS` stands, by what is set and what the analysis shown was run with.
fn marks(now: &Params, run: Option<&Params>) -> [Mark; 6] {
    let off = |i: usize| STEPS[i] == Part::Doublets && now.doublets.is_none();
    let Some(run) = run else {
        return std::array::from_fn(|i| if off(i) { Mark::Off } else { Mark::New(None) });
    };
    let cutoffs = |p: &Params| (p.min_genes, p.max_genes, p.max_mito, p.min_cells);
    let doublets = |p: &Params| {
        // How they are looked for says nothing while they are not.
        let how = (p.remove_doublets, p.doublet_batch.clone());
        p.doublets.map(|share| (share, how))
    };
    let neighbours = |p: &Params| (p.n_neighbors, p.metric.clone(), p.min_dist);
    let changed = [
        cutoffs(now) != cutoffs(run),
        doublets(now) != doublets(run),
        (now.n_top_genes, &now.flavor) != (run.n_top_genes, &run.flavor),
        (now.n_components, &now.batch) != (run.n_components, &run.batch),
        neighbours(now) != neighbours(run),
        now.resolution != run.resolution,
    ];
    let first = changed.iter().position(|c| *c).unwrap_or(changed.len());
    std::array::from_fn(|i| match changed[i] {
        true => Mark::Changed,
        false if off(i) => Mark::Off,
        false if i > first => Mark::Again,
        false => Mark::Done,
    })
}

impl Viewer {
    /// The step that is open, if one is.
    pub(super) fn step_open(&self) -> Option<Part> {
        STEPS.into_iter().find(|s| self.parts.contains(s))
    }

    /// Opens a step alone. `None` closes the one that is open.
    pub(super) fn open_step(&mut self, step: Option<Part>) {
        self.parts.retain(|p| !STEPS.contains(p));
        self.parts.extend(step);
    }

    /// The step to begin with: the first there is, as long as nothing was run, here or before.
    pub(super) fn first_step(info: &Info) -> Option<Part> {
        let first = if info.has_counts {
            Part::Filtering
        } else {
            Part::Features
        };
        (!info.analysed && info.processed.is_empty()).then_some(first)
    }

    /// What the settings of a step are judged by: a page of its own, or else a plot.
    fn judged_by(&self, step: Part) -> (Option<Page>, View) {
        match step {
            Part::Filtering => (Some(Page::Cells), View::Quality),
            Part::Doublets => (None, View::Scatter),
            Part::Features if self.can_show(View::Variable) => (None, View::Variable),
            // None are chosen yet, and these are what there is to see of the genes.
            Part::Features => (None, View::Highest),
            Part::Components => (None, View::Elbow),
            Part::Clustering => (Some(Page::Clusters), View::Embedding),
            _ => (None, View::Embedding),
        }
    }

    /// Opens a step and shows what it is judged by, or closes it if that is in sight already.
    fn press_step(&mut self, step: Part, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let (page, view) = self.judged_by(step);
        let open = self.step_open() == Some(step);
        if let Some(page) = page.filter(|p| self.has_page(*p)) {
            if open && self.page() == Some(page) {
                self.open_step(None);
            } else {
                self.open_step(Some(step));
                self.open = None;
                self.reading = Some(page);
            }
            return cx.notify();
        }
        // What cannot be drawn yet leaves in sight what was there.
        let can = page.is_none() && self.can_show(view);
        if open && (!can || self.page().is_none() && self.view == view) {
            self.open_step(None);
        } else {
            self.open_step(Some(step));
            if can && view == View::Embedding {
                self.show_embedding(self.map_to_judge(), cx);
            } else if can {
                self.show(view, cx);
            }
        }
        cx.notify();
    }

    /// The map the analysis makes, or the one the file has.
    pub(super) fn map_to_judge(&self) -> String {
        let maps = self.info.as_ref().map(|i| &i.embeddings[..]);
        let maps = maps.unwrap_or_default();
        let made = maps.iter().find(|m| *m == "X_umap");
        made.or(maps.first()).cloned().unwrap_or_default()
    }

    /// Whether the data are processed already and nothing was asked of the steps, so that these
    /// are not listed as if they were still to do.
    fn is_processed(&self, info: &Info) -> bool {
        let touched = info.analysed || info.can_bring_back || self.params != info.params;
        !info.processed.is_empty() && !touched && !self.reprocessing
    }

    /// What the file has of an analysis, in the place of the steps, and the way to them.
    fn processed_part(&self, info: &Info, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .debug_selector(|| "processed".into())
            .flex()
            .gap(px(11.))
            .pt(px(4.))
            .child(circle(Mark::Done))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme::ink())
                            .child("Already processed"),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .line_height(px(14.))
                            .text_color(theme::muted())
                            .child(info.processed.join(" · ")),
                    )
                    .child(div().pt(px(8.)).flex().child(
                        secondary("process-again", "Process again…", "Show the steps").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.reprocessing = true;
                                cx.notify();
                            }),
                        ),
                    )),
            )
            .into_any_element()
    }

    /// The steps, and what runs them.
    pub(super) fn steps(&self, info: &Arc<Info>, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        if self.is_processed(info) {
            return vec![self.processed_part(info, cx)];
        }
        let marks = marks(&self.params, info.analysed.then_some(&info.params));
        let there: Vec<_> = STEPS
            .into_iter()
            .zip(marks)
            // Without raw counts there are no cutoffs, nor doublets to be found.
            .filter(|(s, _)| info.has_counts || !matches!(s, Part::Filtering | Part::Doublets))
            .collect();
        let last = there.len().saturating_sub(1);
        let mut out = vec![label_row("STEPS")];
        for (i, (step, mark)) in there.into_iter().enumerate() {
            let mark = match mark {
                Mark::New(_) => Mark::New(Some(i + 1)),
                other => other,
            };
            let (id, name) = match step {
                Part::Filtering => ("step-filtering", "Filtering"),
                Part::Doublets => ("step-doublets", "Doublet detection"),
                Part::Features => ("step-features", "Feature selection"),
                Part::Components => ("step-components", "Dimensionality reduction"),
                Part::Neighbours => ("step-neighbours", "Neighbours and UMAP"),
                _ => ("step-clustering", "Clustering"),
            };
            let said = self.step_said(step, mark, info);
            let inside = info.clone();
            out.push(self.step_row(
                step,
                (id, name, said.into()),
                mark,
                i < last,
                cx,
                move |this, cx| this.press_step(step, cx),
                move |this, cx| this.step_settings(step, &inside, cx),
            ));
        }
        out.push(self.run_part(info, cx));
        out.extend(info.cost.as_ref().map(|cost| {
            let memory = cost.memory.map(|n| format!(" · {} peak memory", bytes(n)));
            div()
                .id("cost")
                .debug_selector(|| "cost".into())
                .pt(px(8.))
                .text_size(px(11.))
                .text_color(theme::muted())
                .tooltip(tip("The last run of all the steps"))
                .child(duration(cost.seconds) + &memory.unwrap_or_default())
                .into_any_element()
        }));
        out
    }

    /// How a step is set, or what came of it where that is known.
    fn step_said(&self, step: Part, mark: Mark, info: &Info) -> String {
        let p = &self.params;
        let done = mark == Mark::Done;
        let read = info.cells_read;
        match step {
            Part::Filtering => {
                let end = if done { "kept" } else { "would stay" };
                match self.passing {
                    None => "counting the cells".into(),
                    Some(n) if n == read => format!("all {} cells {end}", thousands(n)),
                    Some(n) => format!("{} of {} cells {end}", thousands(n), thousands(read)),
                }
            }
            Part::Doublets => match (p.doublets, info.doublets.filter(|_| done)) {
                (None, _) => "skipped".into(),
                (Some(_), Some(n)) => {
                    let what = if p.remove_doublets {
                        "removed"
                    } else {
                        "marked"
                    };
                    format!("{} found and {what}", thousands(n))
                }
                (Some(share), None) => format!("{share}% expected"),
            },
            Part::Features => format!("{} most variable genes", thousands(p.n_top_genes as usize)),
            Part::Components => {
                let many = format!("PCA, {} components", p.n_components);
                match &p.batch {
                    Some(batch) => format!("{many}, corrected for {}", clip(batch, 12)),
                    None => many,
                }
            }
            Part::Neighbours => format!("{} neighbours", p.n_neighbors),
            _ => {
                let found = info.columns.iter().find(|c| c.name == "leiden");
                let found = found.and_then(|c| c.groups).filter(|_| done);
                let at = format!("resolution {:?}", p.resolution);
                match found {
                    Some(1) => format!("1 cluster at {at}"),
                    Some(n) => format!("{n} clusters at {at}"),
                    None => format!("Leiden, {at}"),
                }
            }
        }
    }

    fn step_settings(
        &self,
        step: Part,
        info: &Arc<Info>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let body = div().flex().flex_col();
        match step {
            Part::Filtering => body
                .children(Knob::CUTOFFS.map(|k| self.knob_row(k, cx)))
                .children(self.suggestion(cx)),
            Part::Doublets => body
                .child(self.knob_row(Knob::Doublets, cx))
                .when(self.params.doublets.is_some(), |d| {
                    d.child(self.doublet_part(info, cx))
                }),
            Part::Features => {
                let flavors = &FLAVORS[..if info.has_counts { 3 } else { 2 }];
                body.child(self.knob_row(Knob::TopGenes, cx)).child(
                    setting_row("Method", "flavor-name", "How variable genes are picked").child(
                        self.named_choices(
                            Dropdown::Flavor,
                            "flavor",
                            flavors,
                            |p| &mut p.flavor,
                            cx,
                        ),
                    ),
                )
            }
            Part::Components => body.child(self.knob_row(Knob::Components, cx)).when(
                !info.batches.is_empty(),
                |d| {
                    d.child(
                        setting_row(
                            "Correct for batch",
                            "batch-name",
                            "Align samples with Harmony",
                        )
                        .child(self.batch_choices(
                            Dropdown::Batch,
                            "batch",
                            "off",
                            info,
                            |p| &mut p.batch,
                            cx,
                        )),
                    )
                },
            ),
            Part::Neighbours => body
                .child(self.knob_row(Knob::Neighbors, cx))
                .child(
                    setting_row("Distance", "metric-name", "Distance between two cells").child(
                        self.named_choices(
                            Dropdown::Metric,
                            "metric",
                            &METRICS,
                            |p| &mut p.metric,
                            cx,
                        ),
                    ),
                )
                .child(self.knob_row(Knob::MinDist, cx)),
            _ => body.child(self.knob_row(Knob::Resolution, cx)),
        }
        .into_any_element()
    }

    /// The cutoffs that follow from the data, unless they are set.
    fn suggestion(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let s = self.suggested.as_ref()?;
        let used = |of: Option<f64>, now: Option<f64>| of.is_none() || of == now;
        if used(s.max_genes, self.params.max_genes) && used(s.max_mito, self.params.max_mito) {
            return None;
        }
        let mut words = Vec::new();
        if let Some(genes) = s.max_genes {
            words.push(format!("≤ {} genes", thousands(genes as usize)));
        }
        if let Some(mito) = s.max_mito {
            words.push(format!("≤ {mito}% mito"));
        }
        let text = format!("Suggested: {}", words.join(", "));
        Some(
            div().pt(px(6.)).flex().child(
                secondary("use-suggested", text, "5 and 3 deviations from the median")
                    .on_click(cx.listener(|this, _, _, cx| this.use_suggested(cx))),
            ),
        )
    }

    /// The buttons under the steps, for all of them.
    fn run_part(&self, info: &Info, cx: &mut Context<Self>) -> gpui::AnyElement {
        let analysed = info.analysed;
        let changed = self.params != info.params;
        // Whether only the resolution differs from the analysis shown.
        let mut same = self.params.clone();
        same.resolution = info.params.resolution;
        let only_clusters = analysed && same == info.params;
        let least = Some(info.least_genes);
        let usual = Params {
            min_genes: least,
            ..Params::default()
        };
        div()
            .pt(px(8.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(if analysed && !changed {
                // A button here would ask for what was done already. The menu can still run it.
                div()
                    .id("analysed")
                    .debug_selector(|| "analysed".into())
                    .py(px(5.))
                    .pr(px(4.))
                    .text_size(px(11.5))
                    .text_color(theme::muted())
                    .tooltip(tip("Nothing changed since the last run"))
                    .child("✓ Analysis done")
            } else if only_clusters {
                primary("cluster", "Update clusters", "Run the clustering only")
                    .on_click(cx.listener(|this, _, _, cx| this.cluster(cx)))
            } else {
                let text = if analysed {
                    "Run again"
                } else {
                    "Run the analysis"
                };
                primary("analyse", text, "Run all the steps")
                    .on_click(cx.listener(|this, _, _, cx| this.analyse(cx)))
            })
            .when(analysed, |d| {
                d.child(
                    secondary("forget", "Undo analysis", "Back to the data as opened")
                        .on_click(cx.listener(|this, _, _, cx| this.forget(cx))),
                )
            })
            .when(info.can_bring_back, |d| {
                d.child(
                    secondary(
                        "bring-back",
                        "Redo analysis",
                        "Bring it back, without running it",
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.bring_back(cx))),
                )
            })
            .when(self.params != usual, |d| {
                d.child(secondary("defaults", "Reset", "Reset all steps").on_click(
                    cx.listener(move |this, _, _, cx| this.set_params(usual.clone(), cx)),
                ))
            })
            .into_any_element()
    }

    /// A step: how it stands, its name, what is said of it,
    /// and while it is open what is `inside`. A line leads on to the one after it, if there is.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step_row(
        &self,
        part: Part,
        (id, name, said): (&'static str, &'static str, SharedString),
        mark: Mark,
        leads_on: bool,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        inside: impl FnOnce(&Self, &mut Context<Self>) -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let open = self.parts.contains(&part);
        div()
            .relative()
            .flex()
            .flex_col()
            .when(leads_on, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(8.5))
                        .top(px(26.))
                        .bottom(px(-4.))
                        .w(px(1.))
                        .bg(theme::border()),
                )
            })
            .child(
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .relative()
                    .mx(px(-8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(7.))
                    .flex()
                    .gap(px(11.))
                    .cursor_pointer()
                    .when(open, |d| d.bg(theme::sunken()))
                    .when(!open, |d| d.hover(|s| s.bg(theme::sunken())))
                    .child(circle(mark))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme::ink())
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .line_height(px(14.))
                                    .text_color(theme::muted())
                                    .child(said),
                            ),
                    )
                    .tooltip(tip(if open {
                        "Hide settings"
                    } else {
                        "Show settings"
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| press(this, cx))),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .pl(px(29.))
                        .pt(px(4.))
                        .pb(px(8.))
                        .child(inside(self, cx)),
                )
            })
            .into_any_element()
    }
}

/// The small heading over a list of steps.
fn label_row(text: &str) -> gpui::AnyElement {
    div()
        .pt(px(4.))
        .pb(px(5.))
        .child(label(spaced(text)))
        .into_any_element()
}

/// How a step stands, as a circle on the line that joins them.
fn circle(mark: Mark) -> impl IntoElement {
    let changed = theme::code_number();
    let (sign, edge, fill, color) = match mark {
        Mark::New(Some(n)) => (n.to_string(), theme::faint(), None, theme::muted()),
        Mark::New(None) => ("+".into(), theme::faint(), None, theme::muted()),
        Mark::Off => ("−".into(), theme::border(), None, theme::faint()),
        Mark::Done => (
            "✓".into(),
            theme::ink(),
            Some(theme::ink()),
            theme::on_ink(),
        ),
        Mark::Changed => ("●".into(), changed, Some(changed), theme::on_ink()),
        Mark::Again => ("↻".into(), changed, None, changed),
    };
    let about = match mark {
        Mark::New(_) => "Not run yet",
        Mark::Off => "Skipped",
        Mark::Done => "Done",
        Mark::Changed => "Changed since the last run",
        Mark::Again => "Needs to run again",
    };
    div()
        .id("mark")
        .flex_none()
        .mt(px(6.))
        .size(px(18.))
        .rounded_full()
        .border_1()
        .border_color(edge)
        // The line is behind it.
        .bg(fill.unwrap_or(theme::surface()))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.))
        .line_height(px(10.))
        .text_color(color)
        .tooltip(tip(about))
        .child(sign)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_step_has_those_after_it_run_again() {
        use Mark::{Again, Changed, Done, New, Off};
        let run = Params::default();
        assert_eq!(marks(&run, None)[..2], [New(None), Off]);
        assert_eq!(marks(&run, Some(&run)), [Done, Off, Done, Done, Done, Done]);

        let mut now = run.clone();
        now.resolution = 2.;
        assert_eq!(
            marks(&now, Some(&run)),
            [Done, Off, Done, Done, Done, Changed]
        );
        now.batch = Some("donor".into());
        assert_eq!(
            marks(&now, Some(&run)),
            [Done, Off, Done, Changed, Again, Changed]
        );
        now.max_mito = Some(5.);
        assert_eq!(marks(&now, Some(&run))[..3], [Changed, Off, Again]);

        // That doublets are no longer looked for is a change too, and how is none without them.
        let mut looked = run.clone();
        looked.doublets = Some(5.);
        assert_eq!(marks(&run, Some(&looked))[1], Changed);
        let mut how = run.clone();
        how.remove_doublets = true;
        assert_eq!(marks(&how, Some(&run)), marks(&run, Some(&run)));
    }
}
