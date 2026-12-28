//! Which pathways and regulators are active in a group, told by the genes they change. The engine
//! compares the groups, and makes a column of one that is pressed, which every plot takes.

use super::*;
use crate::data::Activity;

/// What was found in each group.
type Found = HashMap<String, Vec<Activity>>;

/// What is looked for, and how far that is.
#[derive(Default)]
pub(super) struct Looking {
    /// Its place among the networks of the data.
    which: usize,
    /// The group it is listed for, if another than the one chosen among the groups.
    group: Option<String>,
    state: State,
    /// Why one of them could not be shown.
    error: Option<SharedString>,
}

#[derive(Default)]
enum State {
    #[default]
    No,
    /// The genes are not here, and may be downloaded or not.
    Asking,
    Working,
    Found {
        /// The groups that were compared, to know when others are shown.
        of: Vec<(String, usize)>,
        groups: Found,
        says: String,
    },
    Failed(SharedString),
}

impl Looking {
    /// What was found does not fit the data any more.
    pub fn forget(&mut self) {
        self.state = State::No;
    }

    #[cfg(test)]
    pub fn seen(&self, chosen: Option<&String>) -> (&'static str, Vec<String>) {
        match &self.state {
            State::No => ("no", Vec::new()),
            State::Asking => ("asking", Vec::new()),
            State::Working => ("working", Vec::new()),
            State::Failed(_) => ("failed", Vec::new()),
            State::Found { groups, .. } => {
                let listed = self.group.as_ref().or(chosen).and_then(|g| groups.get(g));
                let names = listed.into_iter().flatten().map(|a| a.name.clone());
                ("found", names.collect())
            }
        }
    }
}

impl Viewer {
    fn sizes(&self) -> Vec<(String, usize)> {
        let sizes = self.groups.iter().map(|g| (g.name.clone(), g.cells));
        sizes.collect()
    }

    fn active_group(&self) -> Option<String> {
        let there = |name: &String| self.groups.iter().any(|g| g.name == *name);
        let own = self.activity.group.clone().filter(there);
        own.or_else(|| self.chosen.clone().filter(there))
    }

    pub(super) fn find_active(&mut self, fetch: bool, cx: &mut Context<Self>) {
        let info = self.info.clone();
        let network = info
            .as_ref()
            .and_then(|i| i.networks.get(self.activity.which));
        let (Some(network), Some(column)) = (network, self.grouping.clone()) else {
            return;
        };
        if matches!(self.activity.state, State::Working) {
            return;
        }
        (self.activity.state, self.activity.error) = (State::Working, None);
        let of = self.sizes();
        let with = json!({ "key": network.key, "column": column, "fetch": fetch });
        self.ask_soon("find_active", with, cx, move |this, value, _| {
            // Another kind may have been chosen meanwhile, or the clusters found anew.
            if !matches!(this.activity.state, State::Working) {
                return;
            }
            this.activity.state = match value {
                Ok(v) if v["missing"] == true => State::Asking,
                Ok(mut v) => match serde_json::from_value(v["groups"].take()) {
                    Ok(groups) => State::Found {
                        of,
                        groups,
                        says: format!(
                            "{} of the {} genes it goes by are here",
                            v["found"], v["of"]
                        ),
                    },
                    Err(e) => {
                        State::Failed(format!("The engine said something unexpected: {e}").into())
                    }
                },
                Err(f) => State::Failed(f.error.into()),
            };
        });
        cx.notify();
    }

    fn change_active(
        &mut self,
        op: &'static str,
        key: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.activity.error = None;
        let with = json!({ "key": key, "name": name });
        self.ask_soon(op, with, cx, |this, value, cx| {
            let shown = value.as_ref().ok().and_then(|v| v["shown"].as_str());
            let shown = shown.map(String::from);
            let done = value.map_err(|f| f.error);
            let done = done.and_then(|v| this.set.update(cx, |set, cx| set.named(v, cx)));
            this.activity.error = done.err().map(Into::into);
            if let Some(column) = shown {
                // Known here only once `follow` has run, and the plot can wait for it.
                this.follow(cx);
                if this.can_show(View::Embedding) {
                    this.show_column(column, cx);
                }
            }
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn active_part(&self, info: &Arc<Info>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (mark, said) = match info.active.len() {
            0 => (
                steps::Mark::New(None),
                "what is active in each group".into(),
            ),
            n => (steps::Mark::Done, format!("{n} shown")),
        };
        let info = info.clone();
        self.step_row(
            Part::Active,
            ("part-active", "Pathways and regulators", said.into()),
            mark,
            false,
            cx,
            |this, cx| this.press_further(Part::Active, cx),
            move |this, cx| {
                let small = || div().text_size(px(10.5)).text_color(theme::muted());
                let body = div().flex().flex_col().gap(px(8.));
                if !info.can_score {
                    return body
                        .child(small().child(
                            "Run the analysis first. Activity is told from its log-normalised values.",
                        ))
                        .into_any_element();
                }
                let names: Vec<_> = info.networks.iter().map(|n| n.name.clone()).collect();
                let which = this.activity.which;
                let kind = setting_row(
                    "Look for",
                    "network-name",
                    "Pathways by the genes that change when they are at work, or transcription factors by the genes they turn on and off",
                )
                .child(this.small_menu(
                    Dropdown::Network,
                    "network",
                    names.get(which).cloned().unwrap_or_default(),
                    names,
                    Some(which),
                    cx,
                    |this, i, cx| {
                        if this.activity.which != i {
                            this.activity.which = i;
                            this.activity.forget();
                        }
                        cx.notify();
                    },
                ));
                let network = info.networks.get(which);
                body.child(kind)
                    .children(network.map(|n| this.active_found(n, &info, cx)))
                    .children(this.active_columns(&info, cx))
                    .children(
                        this.activity
                            .error
                            .clone()
                            .map(|why| small().text_color(theme::danger()).child(why)),
                    )
                    .into_any_element()
            },
        )
    }

    /// The button to look, what has to be asked first, or what was found in a group.
    fn active_found(
        &self,
        network: &crate::data::Network,
        info: &Info,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let small = || div().text_size(px(10.5)).text_color(theme::muted());
        let row = || div().flex().flex_wrap().items_center().gap(px(6.));
        let find = |cx: &mut Context<Self>| {
            row().child(
                secondary(
                    "find-active",
                    "Find what is active",
                    "Tell from the genes it moves how active each is in a group, against the other cells",
                )
                    .on_click(cx.listener(|this, _, _, cx| this.find_active(false, cx))),
            )
        };
        let body = div().flex().flex_col().gap(px(8.));
        let Some(megabytes) = network.megabytes else {
            return body.child(small().child(format!(
                "There is no table of {} for the genes of these data.",
                network.name.to_lowercase()
            )));
        };
        if self.grouping.is_none() {
            return body.child(small().child("Groups are compared, and these data have none yet."));
        }
        match &self.activity.state {
            State::Working => body.child(label("Comparing the groups…")),
            State::Asking => body
                .child(small().child(format!(
                    "This takes {}, a download of {megabytes} MB. Your data stay on this computer.",
                    network.of
                )))
                .child(
                    row()
                        .child(
                            secondary(
                                "get-genes",
                                "Download it",
                                "Download the table once, and look for what is active",
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.find_active(true, cx))),
                        )
                        .child(
                            secondary("no-genes", "Not now", "Go on without the table").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.activity.forget();
                                    cx.notify();
                                }),
                            ),
                        ),
                ),
            State::Failed(why) => body
                .child(find(cx))
                .child(small().text_color(theme::danger()).child(why.clone())),
            State::Found { of, groups, says } if *of == self.sizes() => {
                let group = self.active_group();
                let names: Vec<_> = of.iter().map(|(name, _)| name.clone()).collect();
                let now = names.iter().position(|n| Some(n) == group.as_ref());
                let shown = group.as_ref().map_or("choose".into(), |g| clip(g, 18));
                let listed = group.as_ref().and_then(|g| groups.get(g));
                let regulators = network.key == "collectri";
                let rows = listed.into_iter().flatten().enumerate();
                let rows: Vec<_> = rows
                    .map(|(i, a)| self.active_row(i, &network.key, a, regulators, info, cx))
                    .collect();
                body.child(
                    setting_row(
                        "More active in",
                        "active-in-name",
                        "The number says by how many standard deviations of all cells the group is above the others. It is no test: look at the map before you trust it",
                    )
                    .child(self.small_menu(
                        Dropdown::ActiveIn,
                        "active-in",
                        shown,
                        names.clone(),
                        now,
                        cx,
                        move |this, i, cx| {
                            this.activity.group = names.get(i).cloned();
                            cx.notify();
                        },
                    )),
                )
                .child(div().flex().flex_col().children(rows))
                .when(regulators, |d| {
                    d.child(small().child(
                        "Regulators share genes, so some are listed for the work of another. One \
                         whose own gene is not in the cells is likely such a one, though little of \
                         a regulator can be enough.",
                    ))
                })
                .child(small().child(format!("{says}.")))
            }
            _ => body.child(find(cx)),
        }
    }

    /// One that is active: press it to colour the cells by it.
    fn active_row(
        &self,
        i: usize,
        key: &str,
        activity: &Activity,
        regulator: bool,
        info: &Info,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let made = info
            .active
            .iter()
            .find(|a| a.key == key && a.name == activity.name);
        let column = made.and_then(|a| a.column.clone());
        let lit = column.is_some() && self.by == column;
        let says = regulator.then(|| match activity.seen {
            Some(share) => format!("gene in {:.0}%", share * 100.),
            None => "gene not found".into(),
        });
        let (key, name) = (key.to_string(), activity.name.clone());
        div()
            .id(("active", i))
            .debug_selector(move || format!("active-{i}"))
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(21.))
            .mx(px(-6.))
            .px(px(6.))
            .rounded(px(5.))
            .text_size(px(11.))
            .text_color(theme::text())
            .cursor_pointer()
            .hover(|s| s.bg(theme::sunken()))
            .when(lit, |d| d.bg(theme::sunken()).text_color(theme::ink()))
            .child(div().flex_1().min_w_0().child(clip(&activity.name, 24)))
            .children(says.map(label))
            .child(
                div()
                    .w(px(36.))
                    .flex()
                    .justify_end()
                    .font_family(theme::MONO)
                    .text_size(px(10.5))
                    .child(format!("{:+.1}", activity.by)),
            )
            .tooltip(tip("Colour the cells by how active it is in each"))
            .on_click(cx.listener(move |this, _, _, cx| match &column {
                Some(column) => this.show_column(column.clone(), cx),
                None => this.change_active("show_active", key.clone(), name.clone(), cx),
            }))
    }

    /// Those that are columns now, each with a × that takes it away.
    fn active_columns(&self, info: &Info, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if info.active.is_empty() {
            return None;
        }
        let rows = info.active.iter().enumerate().map(|(i, active)| {
            let (key, name) = (active.key.clone(), active.name.clone());
            let column = active.column.clone();
            let lit = column.is_some() && self.by == column;
            let row = div()
                .id(("active-column", i))
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(21.))
                .mx(px(-6.))
                .px(px(6.))
                .rounded(px(5.))
                .text_size(px(11.))
                .text_color(theme::text())
                .when(lit, |d| d.bg(theme::sunken()).text_color(theme::ink()))
                .when_some(column, |d, column| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(theme::sunken()))
                        .tooltip(tip("Colour the cells by it"))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.show_column(column.clone(), cx)),
                        )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(clip(&format!("{}_{}", active.key, active.name), 30)),
                )
                .when(active.why.is_some(), |d| d.child(label("not now")))
                .child(
                    div()
                        .id(("drop-active", i))
                        .debug_selector(move || format!("drop-active-{i}"))
                        .px(px(3.))
                        .text_color(theme::faint())
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme::ink()))
                        .child("×")
                        .tooltip(tip("Take this column away"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.change_active("drop_active", key.clone(), name.clone(), cx)
                        })),
                );
            div().child(row).children(active.why.clone().map(|why| {
                div()
                    .pb(px(4.))
                    .text_size(px(10.))
                    .text_color(theme::muted())
                    .child(why)
            }))
        });
        let rows: Vec<_> = rows.collect();
        Some(
            div()
                .flex()
                .flex_col()
                .child(label("Columns for the plots"))
                .children(rows),
        )
    }
}
