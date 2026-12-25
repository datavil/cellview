//! Several plots in one picture: what is in it, and the parts of the window to change it.

use super::*;

/// How many plots a grid takes, as the engine does.
const MOST: usize = 16;

/// The cells of the grid a plot takes are kept with what was changed of it.
const PLACE: [&str; 2] = ["grid_cols", "grid_rows"];

/// The name of a plot, with what it is a plot of.
pub(super) fn look_name(look: &Look) -> String {
    let what = match (look.view, &look.embedding) {
        (View::Embedding, Some(name)) => embedding_label(name),
        (view, _) => view.label().to_string(),
    };
    let of = match look.view {
        View::Embedding => look.by.clone(),
        view if view.takes_genes() && !look.genes.is_empty() => Some(look.genes.join(", ")),
        view if view.is_spread() => look.by.clone(),
        View::Volcano => match (&look.chosen, &look.against) {
            (Some(one), Some(other)) => Some(format!("{one} against {other}")),
            _ => look.chosen.clone(),
        },
        _ => None,
    };
    match of {
        Some(of) => format!("{what} · {of}"),
        None => what,
    }
}

fn letter(i: usize) -> String {
    char::from(b'A' + i as u8).to_string()
}

impl Viewer {
    /// The plot of the grid that the panel at the right is about.
    pub(super) fn chosen_panel(&self) -> Option<usize> {
        (self.view == View::Grid)
            .then_some(self.panel)
            .flatten()
            .filter(|i| *i < self.grid.len())
    }

    /// The grid as the engine is asked for it. Colours are those chosen now, so a group has
    /// the same in every plot.
    pub(super) fn grid_specs(&self, cx: &App) -> Vec<Value> {
        let s = cx.global::<Settings>();
        self.grid
            .iter()
            .map(|look| {
                let mut look = look.clone();
                look.palette = look.palette.map(|_| s.palette.clone());
                look.ramp = look.ramp.map(|_| s.ramp.clone());
                look.spec(0, 0, 1.)
            })
            .collect()
    }

    /// Adds a plot to the grid, as it is now.
    fn add(&mut self, look: Look, cx: &mut Context<Self>) {
        if self.grid.len() == MOST {
            self.error = Some(format!("A grid takes {MOST} plots").into());
        } else {
            self.grid.push(look);
        }
        cx.notify();
    }

    /// Puts the plot shown into the grid, or back to where it was taken from.
    pub fn put_in_grid(&mut self, cx: &mut Context<Self>) {
        if self.view == View::Grid || !self.can_show(self.view) {
            return;
        }
        self.finish_editing(cx);
        // One that cannot be drawn would keep the others from being.
        if let Some((_, why)) = self.refused.clone().filter(|_| self.picture.is_none()) {
            self.error = Some(why);
            return cx.notify();
        }
        let mut look = self.look(cx);
        match self.taken.take().filter(|i| *i < self.grid.len()) {
            Some(i) => {
                for key in PLACE {
                    if let Some(cells) = self.grid[i].tune.get(key) {
                        look.tune.insert(key.into(), cells.clone());
                    }
                }
                self.grid[i] = look;
                self.show(View::Grid, cx);
                self.panel = Some(i);
            }
            None => self.add(look, cx),
        }
    }

    /// Shows a plot of the grid by itself, to change what it is a plot of.
    fn take_out(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(mut look) = self.grid.get(i).cloned() else {
            return;
        };
        for key in PLACE {
            look.tune.remove(key);
        }
        self.show(look.view, cx);
        if self.view != look.view {
            return;
        }
        self.taken = Some(i);
        self.embedding = look.embedding;
        self.by = look.by;
        self.genes = look.genes;
        self.lit = look.lit;
        if look.tune.is_empty() {
            self.tunes.remove(&look.view);
        } else {
            self.tunes.insert(look.view, look.tune);
        }
        if let Some(group) = look.group {
            self.group_by(group, cx);
        }
        self.chosen = look.chosen;
        self.against = look.against;
        settings::change(cx, |s| (s.labels, s.arrows) = (look.labels, look.arrows));
        cx.notify();
    }

    fn move_panel(&mut self, i: usize, up: bool, cx: &mut Context<Self>) {
        let to = if up { i.wrapping_sub(1) } else { i + 1 };
        if to < self.grid.len() {
            self.editing = None;
            self.grid.swap(i, to);
            self.panel = self.panel.map(|p| match p {
                p if p == i => to,
                p if p == to => i,
                p => p,
            });
            cx.notify();
        }
    }

    fn remove_panel(&mut self, i: usize, cx: &mut Context<Self>) {
        self.editing = None;
        self.grid.remove(i);
        self.taken = None;
        self.panel = match self.panel {
            Some(p) if p == i => None,
            Some(p) if p > i => Some(p - 1),
            p => p,
        };
        cx.notify();
    }

    /// Gives a gene to the chosen plot of the grid, and says whether it takes any.
    pub(super) fn gene_for_panel(&mut self, gene: &str) -> bool {
        let Some(look) = self.chosen_panel().map(|i| &mut self.grid[i]) else {
            return false;
        };
        let gene = gene.to_string();
        match look.view {
            View::Embedding => {
                look.by = Some(gene);
                look.lit = None;
                // Numbers have colours of their own.
                (look.palette, look.ramp) = (None, Some(String::new()));
            }
            view if view.is_spread() => (look.genes, look.by) = (vec![gene], None),
            view if view.takes_genes() => {
                if !look.genes.contains(&gene) {
                    look.genes.push(gene);
                }
            }
            _ => return false,
        }
        true
    }

    /// The colours there are to choose of the plot shown, or of any in the grid.
    pub(super) fn colors(&self) -> (bool, bool) {
        if self.view != View::Grid {
            return self.view.colors(self.by_kind());
        }
        self.grid.iter().fold((false, false), |has, look| {
            (
                has.0 || look.palette.is_some(),
                has.1 || look.ramp.is_some(),
            )
        })
    }

    // -- over the view ---------------------------------------------------------------

    /// The tabs over the view: the kinds of plots, and under them the plots of the kind.
    /// Those drawn of these data before are bold, and the rest are pale.
    pub(super) fn shelves(&self, info: &Info, cx: &mut Context<Self>) -> impl IntoElement {
        let kinds = KINDS.iter().map(|(title, _)| title.to_string());
        let grid = match self.grid.len() {
            0 => "Grid".to_string(),
            n => format!("Grid · {n}"),
        };
        let tabs = kinds.chain([grid]).enumerate().map(|(i, title)| {
            let on = i == self.shelf;
            div()
                .id(("shelf", i))
                .debug_selector(move || format!("shelf-{i}"))
                .flex_none()
                .h_full()
                .px(px(9.))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .text_size(px(11.5))
                .cursor_pointer()
                .border_b_2()
                .when(on, |d| {
                    d.border_color(theme::ink())
                        .text_color(theme::ink())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                })
                .when(!on, |d| {
                    d.border_color(gpui::transparent_black())
                        .text_color(theme::muted())
                        .hover(|s| s.text_color(theme::ink()))
                })
                .child(title)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.finish_editing(cx);
                    this.open_shelf(i, cx);
                }))
        });
        let tabs: Vec<_> = tabs.collect();
        let plots = if self.shelf == KINDS.len() {
            vec![self.add_menu(info, cx)]
        } else {
            self.shelf_plots(info, cx)
        };
        div()
            .flex_none()
            .w_full()
            .h(px(SHELVES))
            .flex()
            .flex_col()
            .bg(theme::surface())
            .border_b_1()
            .border_color(theme::border())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.open = None;
                    this.listing = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("shelves")
                    .flex()
                    .flex_none()
                    .h(px(30.))
                    .px(px(8.))
                    .overflow_x_scroll()
                    .children(tabs),
            )
            .child(
                div()
                    .id("plots")
                    .debug_selector(|| "plots".into())
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(2.))
                    .px(px(9.))
                    .border_t_1()
                    .border_color(theme::border())
                    .overflow_x_scroll()
                    .children(plots),
            )
    }

    /// Opens a kind of plots with one of them shown: the last one of the kind, or else the
    /// first that can be drawn as things are.
    fn open_shelf(&mut self, i: usize, cx: &mut Context<Self>) {
        self.open = None;
        if i != self.view.shelf() {
            let views: Vec<View> = match KINDS.get(i) {
                None => vec![View::Grid],
                Some((_, views)) if i == 0 => {
                    [View::Embedding].iter().chain(*views).copied().collect()
                }
                Some((_, views)) => views.to_vec(),
            };
            let last = self.last.get(&i).copied().filter(|v| self.can_show(*v));
            let first = || views.iter().copied().find(|v| self.can_add(*v));
            // Where none can be, trying says why.
            self.show(last.or_else(first).unwrap_or(views[0]), cx);
        }
        self.shelf = i;
        cx.notify();
    }

    /// The embeddings there are, and the two an analysis makes, with whether each is there.
    fn maps(info: &Info) -> Vec<(String, bool)> {
        let mut maps: Vec<(String, bool)> =
            info.embeddings.iter().map(|m| (m.clone(), true)).collect();
        for name in ["X_umap", "X_pca"] {
            if !info.embeddings.iter().any(|m| m == name) {
                maps.push((name.into(), false));
            }
        }
        maps
    }

    fn shelf_plots(&self, info: &Info, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let row = |id: String, name: String, view, embedding: Option<&str>, out| {
            let shown = self.view == view
                && (view != View::Embedding || self.embedding.as_deref() == embedding);
            let standing = match out {
                Some(_) => Standing::Out,
                None if shown => Standing::Shown,
                None if self.drawn.contains(&drawn_key(view, embedding)) => Standing::Drawn,
                None => Standing::New,
            };
            plot_row(SharedString::from(id.clone()), name, standing)
                .debug_selector(move || id)
                .tooltip(tip(out.unwrap_or(view.tip())))
        };
        let mut out: Vec<gpui::AnyElement> = Vec::new();
        if self.shelf == 0 {
            for (name, there) in Self::maps(info) {
                let why = (!there).then_some("Run the analysis first");
                let title = clip(&embedding_label(&name), 22);
                out.push(
                    row(
                        format!("view-{name}"),
                        title,
                        View::Embedding,
                        Some(&name),
                        why,
                    )
                    .when(there, |d| {
                        d.on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.show_embedding(name.clone(), cx)
                            }),
                        )
                    })
                    .into_any_element(),
                );
            }
        }
        out.extend(KINDS[self.shelf].1.iter().map(|&view| {
            let (id, name) = (format!("view-{}", view.key()), view.label().to_string());
            row(id, name, view, None, self.why_not(view))
                .on_click(cx.listener(move |this, _, _, cx| this.show(view, cx)))
                .into_any_element()
        }));
        out
    }

    /// The button that adds a plot to the grid, with every plot there is under it.
    fn add_menu(&self, info: &Info, cx: &mut Context<Self>) -> gpui::AnyElement {
        let open = self.open == Some(Dropdown::AddPlot);
        let list = open.then(|| {
            let mut items: Vec<gpui::AnyElement> = Vec::new();
            for (kind, (title, views)) in KINDS.iter().enumerate() {
                items.push(heading(&title.to_uppercase()).into_any_element());
                if kind == 0 {
                    for (name, _) in Self::maps(info).into_iter().filter(|m| m.1) {
                        let id = SharedString::from(format!("add-{name}"));
                        items.push(
                            item(id, clip(&embedding_label(&name), 24), false)
                                .flex_none()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open = None;
                                    let mut look = this.look_at(View::Embedding, cx);
                                    look.embedding = Some(name.clone());
                                    this.add(look, cx)
                                }))
                                .into_any_element(),
                        );
                    }
                }
                for &view in views.iter().filter(|v| self.can_add(**v)) {
                    let id = SharedString::from(format!("add-{}", view.key()));
                    items.push(
                        item(id, view.label(), false)
                            .flex_none()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open = None;
                                let look = this.look_at(view, cx);
                                this.add(look, cx)
                            }))
                            .into_any_element(),
                    );
                }
            }
            let card = menu(230.).relative().top_0().left_0().child(
                div()
                    .id("menu-items")
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .max_h(px(440.))
                    .overflow_y_scroll()
                    .children(items),
            );
            self.closing(card, cx)
        });
        let hint = match self.grid.len() {
            0 => "or press “Add to grid” under any plot",
            _ => "choose one in the panel at the right to change it",
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .relative()
                    .child(
                        secondary("add-plot", "+ Add a plot ▾")
                            .py(px(2.))
                            .on_mouse_down(MouseButton::Left, swallow)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.toggle(Dropdown::AddPlot, cx)),
                            ),
                    )
                    .children(list.map(|list| hang(list, false))),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(theme::faint())
                    .whitespace_nowrap()
                    .child(hint),
            )
            .into_any_element()
    }

    /// Whether a plot can be drawn of the genes and values chosen now.
    fn can_add(&self, view: View) -> bool {
        self.can_show(view)
            && match view {
                View::Genes => !self.genes.is_empty(),
                View::Blend => self.genes.len() > 1,
                view if view.is_spread() => {
                    !self.genes.is_empty() || self.by_kind() == Some(Kind::Numbers)
                }
                _ => true,
            }
    }

    // -- at the right ----------------------------------------------------------------

    /// What is in the grid, to choose what the rest of the panel is about.
    pub(super) fn grid_list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let chosen = self.chosen_panel();
        let line = |on: bool| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .h(px(25.))
                .px(px(7.))
                .rounded(px(5.))
                .text_size(px(11.5))
                .cursor_pointer()
                .when(on, |d| d.bg(theme::ink()).text_color(theme::on_ink()))
                .when(!on, |d| {
                    d.text_color(theme::text()).hover(|s| s.bg(theme::sunken()))
                })
        };
        let small = |id: String, sign: &'static str, hint: &'static str| {
            let selector = id.clone();
            div()
                .id(SharedString::from(id))
                .debug_selector(move || selector)
                .px(px(4.))
                .rounded(px(3.))
                .opacity(0.6)
                .hover(|s| s.opacity(1.))
                .tooltip(tip(hint))
                .child(sign)
        };
        let rows = self.grid.iter().enumerate().map(|(i, look)| {
            let buttons = [
                (format!("up-{i}"), "↑", "Earlier"),
                (format!("down-{i}"), "↓", "Later"),
                (format!("remove-{i}"), "×", "Take it out of the grid"),
            ];
            let buttons = buttons
                .into_iter()
                .enumerate()
                .map(|(what, (id, sign, hint))| {
                    small(id, sign, hint).on_click(cx.listener(move |this, _, _, cx| {
                        // The line under it would be chosen too.
                        cx.stop_propagation();
                        match what {
                            0 => this.move_panel(i, true, cx),
                            1 => this.move_panel(i, false, cx),
                            _ => this.remove_panel(i, cx),
                        }
                    }))
                });
            line(chosen == Some(i))
                .id(("panel", i))
                .debug_selector(move || format!("panel-{i}"))
                .child(
                    div()
                        .flex_none()
                        .w(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(letter(i)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(clip(&look_name(look), 26)),
                )
                .children(buttons)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.finish_editing(cx);
                    this.open = None;
                    this.panel = Some(i);
                    cx.notify();
                }))
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(
                line(chosen.is_none())
                    .id("whole-grid")
                    .debug_selector(|| "whole-grid".into())
                    .child("The whole grid")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.finish_editing(cx);
                        this.open = None;
                        this.panel = None;
                        cx.notify();
                    })),
            )
            .children(rows)
            .when_some(chosen, |d, i| {
                d.child(
                    div().flex().pt(px(6.)).child(
                        secondary("change-panel", "Change what it shows")
                            .text_size(px(11.))
                            .tooltip(tip("Opens it by itself, to be put back when done"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.finish_editing(cx);
                                this.take_out(i, cx)
                            })),
                    ),
                )
            })
            .into_any_element()
    }
}
