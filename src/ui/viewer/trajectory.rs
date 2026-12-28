//! The order of the cells along a trajectory, from a group the user says it starts with. The engine
//! makes a column of it, which every plot takes as it does any other.

use super::*;
use crate::data::Trajectory;

/// What was set to put the cells in order by, and how far that is.
#[derive(Default)]
pub(super) struct Ordering {
    /// The column and the group to start from, once one was chosen.
    start: Option<(String, String)>,
    working: bool,
    pub error: Option<SharedString>,
}

impl Viewer {
    /// The group chosen to start from, or that of the order there is. None is chosen for the user,
    /// as nothing in the data says at which end it begins.
    fn start(&self) -> Option<String> {
        let column = self.grouping.as_ref()?;
        if let Some((of, group)) = &self.ordering.start {
            if of == column && self.groups.iter().any(|g| g.name == *group) {
                return Some(group.clone());
            }
        }
        let made = self.info.as_ref()?.trajectory.as_ref()?;
        made.group
            .clone()
            .filter(|_| made.by.as_ref() == Some(column))
    }

    fn order_cells(&mut self, cx: &mut Context<Self>) {
        let (Some(column), Some(group)) = (self.grouping.clone(), self.start()) else {
            return;
        };
        self.ask_for_order(
            "order_cells",
            json!({ "column": column, "group": group }),
            cx,
        );
    }

    fn ask_for_order(&mut self, op: &'static str, with: Value, cx: &mut Context<Self>) {
        if self.ordering.working {
            return;
        }
        (self.ordering.working, self.ordering.error) = (true, None);
        self.ask_soon(op, with, cx, |this, value, cx| {
            this.ordering.working = false;
            let done = value.map_err(|f| f.error);
            let done = done.and_then(|v| this.set.update(cx, |set, cx| set.named(v, cx)));
            this.ordering.error = done.err().map(Into::into);
            // Known here only once `follow` has run, and the plot can wait for it.
            this.follow(cx);
            let made = this.info.as_ref().and_then(|i| i.trajectory.as_ref());
            if let Some(column) = made.map(|t| t.column.clone()) {
                if this.can_show(View::Embedding) {
                    this.show_column(column, cx);
                }
            }
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn trajectory_part(
        &self,
        info: &Arc<Info>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let made = info.trajectory.clone();
        let has_graph = info.has_graph;
        let (mark, said) = match &made {
            Some(_) => (steps::Mark::Done, "the cells are in order"),
            None => (steps::Mark::New(None), "put the cells in order"),
        };
        self.step_row(
            Part::Trajectory,
            ("part-trajectory", "Trajectory", said.into()),
            mark,
            false,
            cx,
            |this, cx| this.press_further(Part::Trajectory, cx),
            move |this, cx| {
                let small = || div().text_size(px(10.5)).text_color(theme::muted());
                let body = div().flex().flex_col().gap(px(8.));
                if !has_graph {
                    return body
                        .child(small().child(
                            "Run the analysis first. Cells are put in order by which are neighbours.",
                        ))
                        .into_any_element();
                }
                let start = this.start();
                let names: Vec<_> = this.groups.iter().map(|g| g.name.clone()).collect();
                let now = names.iter().position(|n| Some(n) == start.as_ref());
                let shown = start.as_ref().map_or("choose".into(), |s| clip(s, 18));
                let choice = setting_row(
                    "Starts with",
                    "start-name",
                    "The group the others come from, such as the stem cells. The data do not say which it is, and from another group the order is another",
                )
                .child(this.small_menu(
                    Dropdown::Start,
                    "start",
                    shown,
                    names.clone(),
                    now,
                    cx,
                    move |this, i, cx| {
                        let group = names.get(i).cloned();
                        this.ordering.start = this.grouping.clone().zip(group);
                        cx.notify();
                    },
                ));
                let actions = div().flex().flex_wrap().items_center().gap(px(8.));
                let actions = if this.ordering.working {
                    actions.child(label("Putting the cells in order…"))
                } else {
                    actions
                        .when(start.is_some(), |d| {
                            d.child(
                                secondary(
                                    "order-cells",
                                    "Put the cells in order",
                                    "Diffusion pseudotime: how far each cell is from the one in the middle of that group, by steps from neighbour to neighbour",
                                )
                                    .on_click(cx.listener(|this, _, _, cx| this.order_cells(cx))),
                            )
                        })
                        .when(made.is_some(), |d| {
                            d.child(secondary(
                                "drop-order",
                                "Remove",
                                "Take the order of the cells away",
                            ).on_click(cx.listener(
                                |this, _, _, cx| this.ask_for_order("drop_order", json!({}), cx),
                            )))
                        })
                };
                body.child(choice)
                    .child(actions)
                    .children(made.map(|made| this.order_found(&made, cx)))
                    .children(
                        this.ordering
                            .error
                            .clone()
                            .map(|why| small().text_color(theme::danger()).child(why)),
                    )
                    .into_any_element()
            },
        )
    }

    /// Where along the way each group is, and which it is most connected to of those before it.
    fn order_found(&self, made: &Trajectory, cx: &mut Context<Self>) -> gpui::Div {
        let small = || div().text_size(px(10.)).text_color(theme::muted());
        let column = made.column.clone();
        let lit = self.by.as_ref() == Some(&column);
        let hues: HashMap<_, _> = self.groups.iter().map(|g| (&g.name, g.hue())).collect();
        let rows =
            made.groups.iter().map(|group| {
                let next_to = group.after.as_ref().zip(group.link);
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(21.))
                    .text_size(px(11.))
                    .text_color(theme::text())
                    .child(
                        div()
                            .flex_none()
                            .size(px(7.))
                            .rounded_full()
                            // The colours in sight may be those of another column.
                            .when_some(hues.get(&group.name), |d, hue| d.bg(*hue)),
                    )
                    .child(div().flex_1().min_w_0().child(clip(&group.name, 18)))
                    .children(next_to.map(|(name, link)| {
                        label(format!("next to {}, {link:.2}", clip(name, 14)))
                    }))
                    .child(
                        div()
                            .w(px(28.))
                            .flex()
                            .justify_end()
                            .font_family(theme::MONO)
                            .text_size(px(10.5))
                            .child(group.at.map_or("–".into(), |at| format!("{at:.2}"))),
                    )
            });
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("pseudotime")
                    .debug_selector(|| "pseudotime".into())
                    .flex()
                    .items_center()
                    .h(px(21.))
                    .mx(px(-6.))
                    .px(px(6.))
                    .rounded(px(5.))
                    .text_size(px(11.))
                    .text_color(theme::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::sunken()))
                    .when(lit, |d| d.bg(theme::sunken()).text_color(theme::ink()))
                    .tooltip(tip("Colour the cells by their place in the order"))
                    .child(div().flex_1().child("Pseudotime"))
                    .child(label("0 to 1, middle of each group"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.show_column(column.clone(), cx)
                    })),
            )
            .children(rows)
            .when(made.apart > 0, |d| {
                d.child(small().pt(px(4.)).child(format!(
                    "{} cells have no place in it, as no path of neighbours leads to them.",
                    thousands(made.apart)
                )))
            })
            .child(small().pt(px(4.)).child(
                "“Next to” is the earlier group it is most connected to by PAGA, from 0 to 1. Every \
                 group gets a place, also one that has nothing to do with the others.",
            ))
    }
}
