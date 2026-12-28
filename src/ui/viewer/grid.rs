//! Several plots in one picture: what is in it, and the parts of the window to change it.

use super::*;

/// How many plots a grid takes, as the engine does.
const MOST: usize = 16;

/// The cells of the grid a plot takes are kept with what was changed of it.
const PLACE: [&str; 2] = ["grid_cols", "grid_rows"];

/// Among what was changed of a plot, the size it was given. In a grid it has none.
const SIZE: [&str; 2] = ["plot_width", "plot_height"];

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
        View::Conditions => look.chosen.clone(),
        _ => None,
    };
    match of {
        Some(of) => format!("{what} · {of}"),
        None => what,
    }
}

/// An empty cell of a grid: which of its plots it is for, and where, in the units of the
/// picture. `why` is what keeps its plot from being drawn, if it has one.
#[derive(serde::Deserialize)]
pub(super) struct Empty {
    panel: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    why: Option<String>,
}

/// The grids to start from: rows, and columns.
const LAYOUTS: [(usize, usize); 5] = [(1, 2), (2, 1), (2, 2), (2, 3), (3, 3)];

fn letter(i: usize) -> String {
    char::from(b'A' + i as u8).to_string()
}

/// The plots by which the settings of the analysis are judged.
pub const JUDGED_BY: [View; 5] = [
    View::Embedding,
    View::Quality,
    View::Scatter,
    View::Highest,
    View::Elbow,
];

impl Viewer {
    /// The plot of the grid that the panel at the right is about.
    pub(super) fn chosen_panel(&self) -> Option<usize> {
        (self.view == View::Grid)
            .then_some(self.panel)
            .flatten()
            .filter(|i| *i < self.grid.len())
    }

    /// The grid as the engine is asked for it. Colours are those chosen now, so a group has
    /// the same in every plot that was not given its own.
    pub(super) fn grid_specs(&self, cx: &App) -> Vec<Value> {
        let s = cx.global::<Settings>();
        self.grid
            .iter()
            .map(|look| {
                let mut look = look.clone();
                let own = (look.own_palette.clone(), look.own_ramp.clone());
                look.palette = look.palette.map(|_| own.0.unwrap_or(s.palette.clone()));
                look.ramp = look.ramp.map(|_| own.1.unwrap_or(s.ramp.clone()));
                look.spec(0, 0, 1.)
            })
            .collect()
    }

    /// Adds a plot to the grid, as it is now: to an empty cell if there is any, that being
    /// filled first. Says where it went.
    fn add(&mut self, mut look: Look, cx: &mut Context<Self>) -> Option<usize> {
        cx.notify();
        let empty = |i: &usize| self.grid.get(*i).is_some_and(|l| l.view == View::Blank);
        let cell = self
            .filling
            .take()
            .filter(empty)
            .or_else(|| self.grid.iter().position(|l| l.view == View::Blank));
        if let Some(i) = cell {
            for key in PLACE {
                if let Some(cells) = self.grid[i].tune.get(key) {
                    look.tune.insert(key.into(), cells.clone());
                }
            }
            self.grid[i] = look;
            return Some(i);
        }
        if self.grid.len() == MOST {
            self.error = Some(format!("A grid takes {MOST} plots").into());
            return None;
        }
        self.grid.push(look);
        Some(self.grid.len() - 1)
    }

    /// A cell of a grid with no plot in it.
    fn blank(&self, cx: &App) -> Look {
        let mut blank = self.look_at(View::Blank, cx);
        (blank.palette, blank.ramp) = (None, None);
        blank.tune.clear();
        blank
    }

    /// Makes the tab a grid with nothing in its cells yet.
    fn start_grid(&mut self, rows: usize, columns: usize, cx: &mut Context<Self>) {
        self.grid = vec![self.blank(cx); rows * columns];
        self.panel = None;
        let tune = self.tunes.entry(View::Grid).or_default();
        tune.insert("ncol".into(), json!(columns));
        cx.notify();
    }

    /// For a photograph: two rows and columns, with one plot there and one that cannot be.
    #[cfg(debug_assertions)]
    pub(super) fn start_layout(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.start_grid(2, 2, cx);
        self.genes.clear();
        for view in [View::Embedding, View::Genes] {
            let look = self.look_at(view, cx);
            self.add(look, cx);
        }
    }

    /// The empty cells of the grid, each with what fills it, or why its plot is not there.
    pub(super) fn empty_cells(
        &self,
        place: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let Some(picture) = self.picture.as_ref().filter(|_| self.has_several()) else {
            return Vec::new();
        };
        let scale = f32::from(place.size.width) / picture.width;
        let cells = picture.blanks.iter().filter(|c| c.panel < self.grid.len());
        cells
            .map(|cell| {
                const AIR: f32 = 6.;
                let i = cell.panel;
                let blank = self.grid[i].view == View::Blank;
                let (first, then) = match &cell.why {
                    Some(why) if !blank => (look_name(&self.grid[i]), Some(why.clone())),
                    // One that was just filled, and is being drawn.
                    _ if !blank => (look_name(&self.grid[i]), None),
                    _ => ("+ Add a plot".to_string(), None),
                };
                div()
                    .id(("cell", i))
                    .debug_selector(move || format!("cell-{i}"))
                    .absolute()
                    .left(place.left() + px(cell.x * scale + AIR))
                    .top(place.top() + px(cell.y * scale + AIR))
                    .w(px((cell.width * scale - 2. * AIR).max(0.)))
                    .h(px((cell.height * scale - 2. * AIR).max(0.)))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(4.))
                    .p(px(10.))
                    .rounded(px(10.))
                    .bg(theme::sunken().opacity(0.6))
                    .text_size(px(12.5))
                    .text_color(theme::muted())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                    .tooltip(tip(if blank {
                        "Choose the plot for this place"
                    } else {
                        "Change the settings of this plot"
                    }))
                    .child(first)
                    .children(then.map(|why| {
                        div()
                            .max_w(px(300.))
                            .text_size(px(10.5))
                            .text_color(theme::muted())
                            .text_center()
                            .child(why)
                    }))
                    .on_mouse_down(MouseButton::Left, swallow)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.finish_editing(cx);
                        this.panel = Some(i);
                        if blank {
                            this.fill(i, cx);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// Asks which plot an empty cell is to have.
    fn fill(&mut self, i: usize, cx: &mut Context<Self>) {
        self.filling = Some(i);
        self.open = Some(Dropdown::AddPlot);
        cx.notify();
    }

    /// Puts the plot shown into the grid, or back to where it was taken from.
    pub fn put_in_grid(&mut self, cx: &mut Context<Self>) {
        if self.analysing || self.view == View::Grid || !self.can_show(self.view) {
            return;
        }
        self.finish_editing(cx);
        // One that cannot be drawn would keep the others from being.
        if let Some((_, why)) = self.refused.clone().filter(|_| self.picture.is_none()) {
            self.error = Some(why);
            return cx.notify();
        }
        let mut look = self.look(cx);
        look.tune.retain(|key, _| !SIZE.contains(&key.as_str()));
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
            None => {
                self.filling = None;
                self.add(look, cx);
            }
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

    /// Takes a plot out, which leaves its cell empty for another, or an empty cell away.
    fn remove_panel(&mut self, i: usize, cx: &mut Context<Self>) {
        self.editing = None;
        if self.grid[i].view != View::Blank {
            let mut blank = self.blank(cx);
            for key in PLACE {
                if let Some(cells) = self.grid[i].tune.get(key) {
                    blank.tune.insert(key.into(), cells.clone());
                }
            }
            self.grid[i] = blank;
            self.taken = None;
            return cx.notify();
        }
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
        if let Some(i) = self.chosen_panel() {
            let look = &self.grid[i];
            return (look.palette.is_some(), look.ramp.is_some());
        }
        self.grid.iter().fold((false, false), |has, look| {
            (
                has.0 || look.palette.is_some(),
                has.1 || look.ramp.is_some(),
            )
        })
    }

    /// The plot of the grid whose colours are chosen by themselves: the one the panel is about,
    /// or the one that was taken out.
    pub(super) fn colored_alone(&self) -> Option<usize> {
        let taken = self.taken.filter(|i| {
            let look = self.grid.get(*i);
            look.is_some_and(|look| look.view == self.view)
        });
        self.chosen_panel().or(taken)
    }

    /// The letter ggrust gives a plot. An empty cell has none.
    pub(super) fn letter_of(&self, i: usize) -> String {
        let before = self.grid[..i].iter().filter(|l| l.view != View::Blank);
        letter(before.count())
    }

    /// The colours of groups, or else of numbers, as they are chosen now. The second is whether
    /// they are those of one plot alone.
    pub(super) fn colors_now(&self, of_groups: bool, cx: &App) -> (String, bool) {
        let s = cx.global::<Settings>();
        let own = self.colored_alone().map(|i| &self.grid[i]);
        let (own, all) = if of_groups {
            (own.and_then(|l| l.own_palette.as_ref()), &s.palette)
        } else {
            (own.and_then(|l| l.own_ramp.as_ref()), &s.ramp)
        };
        (own.unwrap_or(all).clone(), own.is_some())
    }

    /// Colours the plot the panel is about, or else every plot. None gives one back the
    /// colours of the others.
    pub(super) fn choose_colors(
        &mut self,
        of_groups: bool,
        key: Option<String>,
        cx: &mut Context<Self>,
    ) {
        fn own(look: &mut Look, of_groups: bool) -> &mut Option<String> {
            if of_groups {
                &mut look.own_palette
            } else {
                &mut look.own_ramp
            }
        }
        if let Some(i) = self.colored_alone() {
            *own(&mut self.grid[i], of_groups) = key;
        } else if let Some(key) = key {
            if self.view == View::Grid {
                for look in &mut self.grid {
                    *own(look, of_groups) = None;
                }
            }
            settings::change(cx, |s| {
                *(if of_groups {
                    &mut s.palette
                } else {
                    &mut s.ramp
                }) = key
            });
        }
        cx.notify();
    }

    // -- the plots of the analysis ---------------------------------------------------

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

    /// The plots the settings of the analysis are judged by, as pictures in the bar under the
    /// view, in the order the steps are taken.
    pub(super) fn plot_icons(&self, info: &Info, cx: &mut Context<Self>) -> gpui::AnyElement {
        let button = |id: String,
                      icon,
                      name: String,
                      view,
                      embedding: Option<&str>,
                      says,
                      out: Option<_>| {
            let shown = self.page().is_none()
                && self.view == view
                && (view != View::Embedding || self.embedding.as_deref() == embedding);
            let color = match out {
                Some(_) => theme::faint(),
                None if shown => theme::on_ink(),
                None => theme::muted(),
            };
            div()
                .id(SharedString::from(id.clone()))
                .debug_selector(move || id)
                .px(px(7.))
                .py(px(4.))
                .rounded(px(5.))
                .when(shown, |d| d.bg(theme::ink()))
                .when(!shown && out.is_none(), |d| {
                    d.cursor_pointer().hover(|s| s.bg(theme::sunken()))
                })
                .when(out.is_some(), |d| d.opacity(0.6))
                .tooltip(named_tip(name, out.unwrap_or(says)))
                .child(crate::icons::icon(icon, 16., color))
        };
        let views = JUDGED_BY.into_iter().filter(|v| *v != View::Embedding);
        let plots: Vec<_> = views
            .map(|view| {
                let (id, name) = (format!("view-{}", view.key()), view.label().to_string());
                button(
                    id,
                    view.key(),
                    name,
                    view,
                    None,
                    view.tip(),
                    self.why_not(view),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.show(view, cx)))
                .into_any_element()
            })
            .collect();
        let mut maps = Self::maps(info);
        maps.sort_by_key(|(name, _)| !name.contains("pca"));
        let maps = maps.into_iter().map(|(name, there)| {
            let says = match name.contains("pca") {
                true => "The cells along the components they differ most in",
                false => "Every cell, near those like it",
            };
            let why = (!there).then_some("Run the analysis first");
            button(
                format!("view-{name}"),
                map_icon(&name),
                embedding_label(&name),
                View::Embedding,
                Some(&name),
                says,
                why,
            )
            .when(there, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| this.show_embedding(name.clone(), cx)))
            })
            .into_any_element()
        });
        div()
            .debug_selector(|| "plots".into())
            .flex()
            .flex_wrap()
            .gap(px(1.))
            .children(plots)
            .children(maps)
            .into_any_element()
    }

    /// Whether the tab has no plot yet.
    pub fn is_empty(&self) -> bool {
        self.view == View::Grid && self.grid.is_empty()
    }

    /// Whether the tab has a grid with plots in it.
    pub fn has_several(&self) -> bool {
        self.view == View::Grid && !self.grid.is_empty()
    }

    /// Takes a plot from the list: in place of the one shown, or `beside` what is there.
    fn pick(&mut self, view: View, map: Option<String>, beside: bool, cx: &mut Context<Self>) {
        self.open = None;
        // One that cannot be drawn says why when it is tried.
        if !beside || self.is_empty() || !self.can_show(view) {
            self.filling = None;
            return match map {
                Some(name) => self.show_embedding(name, cx),
                None => self.show(view, cx),
            };
        }
        let mut look = self.look_at(view, cx);
        look.embedding = map.or(look.embedding);
        look.tune.retain(|key, _| !SIZE.contains(&key.as_str()));
        if self.view != View::Grid {
            let before = self.grid.len();
            self.put_in_grid(cx);
            // The one shown cannot be drawn, and it was said why.
            if self.grid.len() == before {
                return;
            }
            self.show(View::Grid, cx);
        }
        // The panel is about it now, and so is a gene that is chosen next.
        self.panel = self.add(look, cx).or(self.panel);
    }

    /// The grids a tab can start from, each as a small picture of its cells.
    fn layouts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let layouts = LAYOUTS.map(|(rows, columns)| {
            let cell = || {
                div()
                    .flex_1()
                    .rounded(px(2.))
                    .bg(theme::faint().opacity(0.55))
            };
            let row = || {
                div()
                    .flex()
                    .flex_1()
                    .gap(px(2.))
                    .children((0..columns).map(|_| cell()))
            };
            let id = format!("grid-{rows}x{columns}");
            div()
                .id(SharedString::from(id.clone()))
                .debug_selector(move || id)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .p(px(8.))
                .rounded(px(7.))
                .text_size(px(11.))
                .text_color(theme::muted())
                .cursor_pointer()
                .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                .child(
                    div()
                        .w(px(48.))
                        .h(px(36.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children((0..rows).map(|_| row())),
                )
                .child(format!("{rows} × {columns}"))
                .tooltip(tip(
                    "Start with these empty cells, and choose a plot for each",
                ))
                .on_click(cx.listener(move |this, _, _, cx| this.start_grid(rows, columns, cx)))
        });
        div()
            .mt(px(18.))
            .pt(px(14.))
            .border_t_1()
            .border_color(theme::border())
            .child(
                div()
                    .px(px(8.))
                    .pb(px(6.))
                    .text_size(px(11.5))
                    .text_color(theme::muted())
                    .child("Or start with an empty grid"),
            )
            .child(div().flex().gap(px(6.)).children(layouts))
    }

    /// Every plot there is, by what it is for, in the middle of the view.
    pub(super) fn gallery(&self, info: &Info, cx: &mut Context<Self>) -> gpui::AnyElement {
        let beside = self.open == Some(Dropdown::AddPlot);
        let title = match self.open {
            Some(Dropdown::ChangePlot) => "Change the plot",
            _ => "Add a plot",
        };
        let entry = |key: &str, icon, name: String, view: View, map: Option<String>, out| {
            let id = format!("view-{key}");
            let color = if out { theme::faint() } else { theme::text() };
            div()
                .id(SharedString::from(id.clone()))
                .debug_selector(move || id)
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .py(px(5.5))
                .rounded(px(7.))
                .text_size(px(13.))
                .text_color(color)
                .whitespace_nowrap()
                .child(crate::icons::icon(icon, 18., color))
                .child(name)
                .when(out, |d| d.opacity(0.6))
                .when(!out, |d| {
                    d.cursor_pointer().hover(|s| s.bg(theme::sunken()))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !out || map.is_none() {
                        this.pick(view, map.clone(), beside, cx)
                    }
                }))
        };
        let kinds: Vec<_> = KINDS
            .iter()
            .enumerate()
            .map(|(kind, (title, views))| {
                let maps = if kind == 0 {
                    Self::maps(info)
                } else {
                    Vec::new()
                };
                let maps = maps.into_iter().map(|(name, there)| {
                    let icon = map_icon(&name);
                    let title = clip(&embedding_label(&name), 18);
                    entry(
                        &name.clone(),
                        icon,
                        title,
                        View::Embedding,
                        Some(name),
                        !there,
                    )
                    .tooltip(tip(if there {
                        View::Embedding.tip()
                    } else {
                        "Run the analysis first"
                    }))
                });
                let plots = views.iter().map(|&view| {
                    let why = self.why_not(view);
                    let name = view.label().to_string();
                    entry(view.key(), view.key(), name, view, None, why.is_some())
                        .tooltip(tip(why.unwrap_or(view.tip())))
                });
                div()
                    .w(px(188.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(8.))
                            .pb(px(5.))
                            .text_size(px(11.5))
                            .text_color(theme::muted())
                            .child(*title),
                    )
                    .children(maps.chain(plots))
            })
            .collect();
        let card = div()
            .id("gallery")
            .debug_selector(|| "gallery".into())
            .max_w(px(606.))
            .max_h_full()
            .overflow_y_scroll()
            .p(px(20.))
            .rounded(px(14.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .when(self.open.is_some(), |d| d.shadow_lg())
            .occlude()
            .on_mouse_down(MouseButton::Left, swallow)
            .child(
                div()
                    .px(px(8.))
                    .pb(px(16.))
                    .text_size(px(17.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .child(title),
            )
            .child(div().flex().flex_wrap().gap_y(px(18.)).children(kinds))
            .when(self.is_empty(), |d| d.child(self.layouts(cx)))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if matches!(this.open, Some(Dropdown::AddPlot | Dropdown::ChangePlot)) {
                    this.shut = this.open.take();
                    cx.notify();
                }
            }));
        div()
            .absolute()
            .inset_0()
            .p(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .child(card)
            .into_any_element()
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
        // ggrust gives letters to the plots there are, and none to an empty cell.
        let rows = self.grid.iter().enumerate().map(|(i, look)| {
            let letter = if look.view == View::Blank {
                "·".to_string()
            } else {
                self.letter_of(i)
            };
            let takes = if look.view == View::Blank {
                "Take the empty cell away"
            } else {
                "Take it out, and leave its cell empty"
            };
            let buttons = [
                (format!("up-{i}"), "↑", "Move it one place earlier"),
                (format!("down-{i}"), "↓", "Move it one place later"),
                (format!("remove-{i}"), "×", takes),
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
                        .child(letter),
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
                .tooltip(tip("Change the settings of this plot alone"))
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
                    .tooltip(tip(
                        "Change what all the plots share, and how they are laid out",
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.finish_editing(cx);
                        this.open = None;
                        this.panel = None;
                        cx.notify();
                    })),
            )
            .children(rows)
            .when_some(chosen, |d, i| {
                let blank = self.grid[i].view == View::Blank;
                let (name, about) = if blank {
                    ("Add a plot", "To this cell")
                } else {
                    (
                        "Change what it shows",
                        "Opens it by itself, to be put back when done",
                    )
                };
                d.child(
                    div().flex().pt(px(6.)).child(
                        secondary("change-panel", name, about)
                            .text_size(px(11.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.finish_editing(cx);
                                if blank {
                                    this.fill(i, cx)
                                } else {
                                    this.take_out(i, cx)
                                }
                            })),
                    ),
                )
            })
            .into_any_element()
    }
}

/// The picture of a map of the cells, by its name.
fn map_icon(name: &str) -> &'static str {
    if name.contains("pca") {
        "pca"
    } else {
        "embedding"
    }
}
