//! Splitting one group further: smaller groups are looked for among its cells, and all the
//! others stay as they are. The engine does it, and keeps the result in a column of its own.

use super::*;

/// How finely a group is split at first. At 1, as for all the cells, even alike ones fall apart.
const AT_FIRST: f64 = 0.5;
const STEP: f64 = 0.1;
const FINEST: f64 = 3.;

/// What was set to split a group by, and how far that is.
pub(super) struct Splitting {
    /// Whether the settings are shown.
    pub open: bool,
    pub working: bool,
    pub error: Option<SharedString>,
    /// What has to be known of the parts that were found.
    note: Option<SharedString>,
    finely: f64,
}

impl Default for Splitting {
    fn default() -> Self {
        Splitting {
            open: false,
            working: false,
            error: None,
            note: None,
            finely: AT_FIRST,
        }
    }
}

impl Viewer {
    /// Why none of the groups shown can be split, if that is so.
    fn why_not_split(&self) -> Option<&'static str> {
        let info = self.info.as_ref()?;
        if !info.has_graph {
            return Some(
                "Groups are split by which cells are neighbours, and these data do not say. \
                 Run the analysis first.",
            );
        }
        (info.picked.is_some() && info.picked == self.grouping)
            .then_some("Groups drawn on a map are not split. Group by the clusters to split those.")
    }

    /// The group the chosen one was split from.
    fn split_from(&self) -> Option<&String> {
        let split = self.info.as_ref()?.splits.get(self.grouping.as_ref()?)?;
        split.from.get(self.chosen.as_ref()?)
    }

    fn split(&mut self, cx: &mut Context<Self>) {
        // To a tenth, which adding tenths does not give.
        let finely = (self.splitting.finely * 10.).round() / 10.;
        self.ask_to_split("split", json!({ "resolution": finely }), cx);
    }

    fn ask_to_split(&mut self, op: &'static str, mut with: Value, cx: &mut Context<Self>) {
        let (Some(column), Some(group)) = (self.grouping.clone(), self.chosen.clone()) else {
            return;
        };
        if self.splitting.working {
            return;
        }
        (self.splitting.working, self.splitting.error) = (true, None);
        self.splitting.note = None;
        with["column"] = json!(column);
        with["group"] = json!(group);
        self.ask_soon(op, with, cx, move |this, value, cx| {
            this.splitting.working = false;
            match value {
                Ok(value) => {
                    let said = |key: &str| value[key].as_str().map(String::from);
                    let (now, chosen) = (said("column"), said("chosen"));
                    let lone = value["lone"].as_u64().filter(|n| *n > 0);
                    this.splitting.note = lone.map(|n| {
                        let what = match n {
                            1 => "1 part is a single cell, which has".to_string(),
                            n => format!("{n} parts are single cells, which have"),
                        };
                        format!(
                            "{what} few or no neighbours in the group and may belong to another."
                        )
                        .into()
                    });
                    if let Err(why) = this.set.update(cx, |set, cx| set.named(value, cx)) {
                        this.splitting.error = Some(why.into());
                    }
                    this.splitting.open = false;
                    // Another column may have been chosen meanwhile.
                    if let Some(now) = now.filter(|_| this.grouping.as_ref() == Some(&column)) {
                        // Known here only once `follow` has run, and the plot can wait for it.
                        this.follow(cx);
                        this.group_by(now.clone(), cx);
                        this.chosen = chosen;
                        this.regroup(cx);
                        if this.view == View::Embedding {
                            this.color_by(now, cx);
                        }
                    }
                }
                Err(f) => this.splitting.error = Some(f.error.into()),
            }
            cx.notify();
        });
        cx.notify();
    }

    /// The buttons for the chosen group, under the list.
    pub(super) fn split_buttons(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let Some(group) = &self.chosen else {
            return Vec::new();
        };
        let mut buttons = vec![secondary(
            "split",
            format!("Split {}…", clip(group, 16)),
            "Look for smaller groups in this one, and leave the others as they are. Click a group in the list to choose it",
        )
            .on_click(cx.listener(|this, _, _, cx| {
                this.splitting.open = !this.splitting.open;
                this.splitting.error = None;
                cx.notify();
            }))
            .into_any_element()];
        if let Some(from) = self.split_from() {
            buttons.push(
                secondary(
                    "join-again",
                    format!("Undo split of {}", clip(from, 16)),
                    "Make its parts one group again, with all they were split into",
                )
                .on_click(
                    cx.listener(|this, _, _, cx| this.ask_to_split("join_again", json!({}), cx)),
                )
                .into_any_element(),
            );
        }
        buttons
    }

    /// How finely to split it, once that was asked for.
    pub(super) fn split_settings(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let small = |text: SharedString| {
            div()
                .text_size(px(10.5))
                .text_color(theme::muted())
                .child(text)
        };
        let body = div().flex().flex_col().gap(px(6.));
        let wrong = self.splitting.error.clone();
        let wrong = wrong.map(|why| small(why).text_color(theme::danger()));
        let wrong = wrong.or(self.splitting.note.clone().map(small));
        if !self.splitting.open {
            return wrong.map(|why| body.child(why));
        }
        if let Some(why) = self.why_not_split() {
            return Some(body.child(small(why.into())));
        }
        let group = self.chosen.as_ref()?;
        let button = |up: bool| {
            let id = if up { "split-more" } else { "split-less" };
            div()
                .id(id)
                .debug_selector(move || id.into())
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .text_size(px(12.))
                .text_color(theme::muted())
                .cursor_pointer()
                .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                .tooltip(tip(if up {
                    "Finer: more and smaller groups"
                } else {
                    "Coarser: fewer and larger groups"
                }))
                .child(if up { "+" } else { "−" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    let by = if up { STEP } else { -STEP };
                    this.splitting.finely = (this.splitting.finely + by).clamp(STEP, FINEST);
                    cx.notify();
                }))
        };
        let (less, more) = (button(false), button(true));
        let number = div()
            .w(px(36.))
            .flex()
            .justify_center()
            .font_family(theme::MONO)
            .text_size(px(10.5))
            .text_color(theme::ink())
            .child(format!("{:.1}", self.splitting.finely));
        let go = if self.splitting.working {
            label("Looking for smaller groups…").into_any_element()
        } else {
            secondary(
                "split-now",
                format!("Split {}", clip(group, 24)),
                "Find the smaller groups now. It can be undone",
            )
            .on_click(cx.listener(|this, _, _, cx| this.split(cx)))
            .into_any_element()
        };
        Some(
            body.child(
                setting_row(
                    "Resolution",
                    "split-name",
                    "Leiden's, among the cells of this group and the neighbours the analysis found. Higher makes more, smaller groups",
                )
                .child(less)
                .child(number)
                .child(more),
            )
            .child(div().flex().child(go))
            .child(small(
                "Set high enough, even cells that are all alike fall into parts. Look at the \
                 markers of the parts before you trust them."
                    .into(),
            ))
            .children(wrong),
        )
    }
}
