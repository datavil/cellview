//! Several plots in one picture: what is in it, and the parts of the window to change it.

use super::*;

/// How many plots a grid takes, as the engine does.
const MOST: usize = 16;

/// The cells of the grid a plot takes are kept with what was changed of it.
const PLACE: [&str; 2] = ["grid_cols", "grid_rows"];

/// The t-SNE, as the engine calls it. The analysis leaves it out, as it can take long, and it is
/// made the first time it is wanted.
const TSNE: &str = "X_tsne";
const MAKES: &str = "Computed when first opened";

/// Whether each plot of a grid, or each panel of one plot, is to have the shape it has alone.
const SHAPED: &str = "keep_shape";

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
        // Only the last two are drawn.
        View::Pair if look.genes.len() > 1 => {
            Some(look.genes[look.genes.len() - 2..].join(" and "))
        }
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

/// Where a plot of a grid is, in the units of the picture.
#[derive(serde::Deserialize)]
pub(super) struct Cell {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// A way to lay a grid out: how many columns it has, and how many columns and rows each plot
/// takes. A plot goes to the first place with room for it, as in `design` of the engine.
struct Layout {
    id: &'static str,
    name: &'static str,
    columns: usize,
    cells: &'static [(usize, usize)],
}

const fn layout(
    id: &'static str,
    name: &'static str,
    columns: usize,
    cells: &'static [(usize, usize)],
) -> Layout {
    Layout {
        id,
        name,
        columns,
        cells,
    }
}

const LAYOUTS: [Layout; 8] = [
    layout("grid-1x2", "Side by side", 2, &[(1, 1); 2]),
    layout("grid-2x1", "Stacked", 1, &[(1, 1); 2]),
    layout("grid-1x3", "1 × 3", 3, &[(1, 1); 3]),
    layout("grid-2x2", "2 × 2", 2, &[(1, 1); 4]),
    layout("grid-2x3", "2 × 3", 3, &[(1, 1); 6]),
    layout("grid-3x3", "3 × 3", 3, &[(1, 1); 9]),
    layout("grid-large", "One large", 3, &[(2, 2), (1, 1), (1, 1)]),
    layout("grid-top", "Large on top", 2, &[(2, 1), (1, 1), (1, 1)]),
];

/// Where plots that take so many columns and rows each go, and how many rows that makes: to the
/// first place with room for them, row by row, as `design` in the engine has it.
fn placed(columns: usize, spans: &[(usize, usize)]) -> (Vec<(usize, usize, usize, usize)>, usize) {
    let mut taken: Vec<(usize, usize)> = Vec::new();
    let mut out = Vec::new();
    for &(wide, tall) in spans {
        let wide = wide.min(columns);
        let cells = |x: usize, y: usize| {
            (y..y + tall).flat_map(move |y| (x..x + wide).map(move |x| (x, y)))
        };
        let free = (0..)
            .flat_map(|y| (0..=columns - wide).map(move |x| (x, y)))
            .find(|&(x, y)| cells(x, y).all(|cell| !taken.contains(&cell)));
        if let Some((x, y)) = free {
            taken.extend(cells(x, y));
            out.push((x, y, wide, tall));
        }
    }
    let rows = taken.iter().map(|(_, y)| y + 1).max().unwrap_or(1);
    (out, rows)
}

fn letter(i: usize) -> String {
    char::from(b'A' + i as u8).to_string()
}

/// The plots by which the settings of the analysis are judged.
pub const JUDGED_BY: [View; 6] = [
    View::Embedding,
    View::Quality,
    View::Scatter,
    View::Highest,
    View::Variable,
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

    /// The plot shown, as it goes into a grid. One that cannot be drawn would keep the others
    /// from being, so it is said why instead.
    fn look_for_grid(&mut self, cx: &mut Context<Self>) -> Option<Look> {
        self.finish_editing(cx);
        if let Some((_, why)) = self.refused.clone().filter(|_| self.picture.is_none()) {
            self.error = Some(why);
            cx.notify();
            return None;
        }
        let mut look = self.look(cx);
        look.tune.retain(|key, _| !SIZE.contains(&key.as_str()));
        Some(look)
    }

    /// Lays the tab out as a grid. The plot shown is the first in it, or those of the grid
    /// there is keep their order, and the cells left over are empty.
    fn lay_out(&mut self, layout: &Layout, cx: &mut Context<Self>) {
        let mut plots = Vec::new();
        if self.view != View::Grid {
            let Some(look) = self.look_for_grid(cx) else {
                return;
            };
            plots.push(look);
        }
        self.fill_grid(plots, Some(layout), cx);
    }

    /// Puts every page of the map in a grid, each as a plot of its own.
    fn lay_out_pages(&mut self, cx: &mut Context<Self>) {
        let Some(look) = self.look_for_grid(cx) else {
            return;
        };
        let shown = self.by.clone();
        let mut plots = Vec::new();
        for page in self.pages.clone() {
            // What it is coloured by says which colours it takes.
            self.by = Some(page);
            let mut plot = self.look(cx);
            plot.tune = look.tune.clone();
            plot.lit = look.lit.clone().filter(|_| self.by == shown);
            plots.push(plot);
        }
        self.by = shown;
        // The same cells are to be found in the same place of each.
        let tune = self.tunes.entry(View::Grid).or_default();
        tune.insert("align".into(), json!(true));
        self.fill_grid(plots, None, cx);
    }

    /// Makes the tab a grid of these plots and those that were in it.
    fn fill_grid(&mut self, mut plots: Vec<Look>, to: Option<&Layout>, cx: &mut Context<Self>) {
        self.open = None;
        if self.busy.is_some() {
            return cx.notify();
        }
        plots.extend(self.grid.iter().filter(|l| l.view != View::Blank).cloned());
        if plots.len() > MOST {
            self.error = Some(format!("A grid takes {MOST} plots").into());
            return cx.notify();
        }
        let cells = to.map_or(&[][..], |layout| layout.cells);
        while plots.len() < cells.len() {
            plots.push(self.blank(cx));
        }
        for (i, plot) in plots.iter_mut().enumerate() {
            let (wide, tall) = cells.get(i).copied().unwrap_or((1, 1));
            for (key, size) in PLACE.into_iter().zip([wide, tall]) {
                plot.tune.remove(key);
                if size > 1 {
                    plot.tune.insert(key.into(), json!(size));
                }
            }
        }
        self.grid = plots;
        let tune = self.tunes.entry(View::Grid).or_default();
        // Without a layout there are as many columns as suit the plots.
        match to {
            Some(layout) => tune.insert("ncol".into(), json!(layout.columns)),
            None => tune.remove("ncol"),
        };
        (self.panel, self.filling) = (None, None);
        self.show(View::Grid, cx);
    }

    /// Whether the grid is laid out so now.
    fn is_laid_out(&self, layout: &Layout) -> bool {
        let columns = self.tunes.get(&View::Grid).and_then(|t| t.get("ncol"));
        self.view == View::Grid
            && self.grid.len() == layout.cells.len()
            && columns.and_then(Value::as_f64) == Some(layout.columns as f64)
            && self.grid.iter().zip(layout.cells).all(|(look, cell)| {
                let size = |key| look.tune.get(key).and_then(Value::as_f64).unwrap_or(1.);
                (size(PLACE[0]), size(PLACE[1])) == (cell.0 as f64, cell.1 as f64)
            })
    }

    /// For a photograph: two rows and columns, with one plot there and one that cannot be.
    #[cfg(debug_assertions)]
    pub(super) fn start_layout(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.lay_out(&LAYOUTS[3], cx);
        self.genes.clear();
        for view in [View::Embedding, View::Genes] {
            let look = self.look_at(view, cx);
            self.add(look, cx);
        }
    }

    /// Where the plots of the grid are in the window, none while it is being laid out anew.
    fn cells(&self, place: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
        let picture = self
            .picture
            .as_ref()
            .filter(|p| self.has_several() && p.cells.len() == self.grid.len());
        let Some(picture) = picture else {
            return Vec::new();
        };
        let scale = f32::from(place.size.width) / picture.width;
        let bounds = |c: &Cell| Bounds {
            origin: place.origin + point(px(c.x * scale), px(c.y * scale)),
            size: size(px(c.width * scale), px(c.height * scale)),
        };
        picture.cells.iter().map(bounds).collect()
    }

    /// The plot of the grid at this place in the window.
    pub(super) fn panel_at(&self, at: Point<Pixels>) -> Option<usize> {
        let cells = self.cells(self.painted.get());
        cells.iter().position(|cell| cell.contains(&at))
    }

    /// A line around the plot that is selected, and a pale one around that under the pointer.
    pub(super) fn outlines(&self, place: Bounds<Pixels>) -> Vec<impl IntoElement> {
        let chosen = self.chosen_panel();
        let cells = self.cells(place).into_iter().enumerate();
        cells
            .map(|(i, cell)| {
                let on = chosen == Some(i);
                div()
                    .absolute()
                    .left(cell.left())
                    .top(cell.top())
                    .w(cell.size.width)
                    .h(cell.size.height)
                    .rounded(px(8.))
                    .border_2()
                    .border_color(theme::ink().opacity(if on { 1. } else { 0. }))
                    .when(on, |d| d.debug_selector(|| "selected-plot".into()))
                    .when(!on, |d| d.hover(|s| s.border_color(theme::border())))
            })
            .collect()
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
                        "Add a plot here"
                    } else {
                        "Settings of this plot"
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
        let Some(mut look) = self.look_for_grid(cx) else {
            return;
        };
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

    /// The embeddings there are, and those an analysis makes, with whether each is there.
    fn maps(info: &Info) -> Vec<(String, bool)> {
        let mut maps: Vec<(String, bool)> =
            info.embeddings.iter().map(|m| (m.clone(), true)).collect();
        for name in ["X_umap", TSNE, "X_pca"] {
            if !info.embeddings.iter().any(|m| m == name) {
                maps.push((name.into(), false));
            }
        }
        maps.sort_by_key(|(name, _)| {
            let first = ["X_umap", TSNE, "X_pca"].iter().position(|m| m == name);
            first.unwrap_or(3)
        });
        maps
    }

    /// Whether a map is not there yet, and is made once it is asked for.
    fn is_to_make(info: &Info, name: &str) -> bool {
        name == TSNE && info.analysed && !info.embeddings.iter().any(|m| m == name)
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
                .px(px(5.))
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
                true => "Main axes of variation",
                false => "Similar cells close together",
            };
            let make = Self::is_to_make(info, &name);
            let why = (!there && !make).then_some("Run the analysis first");
            let says = if make { MAKES } else { says };
            button(
                format!("view-{name}"),
                map_icon(&name),
                embedding_label(&name),
                View::Embedding,
                Some(&name),
                says,
                why,
            )
            .when(there || make, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.pick(View::Embedding, Some(name.clone()), false, cx)
                }))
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

    fn has_map(&self, name: &str) -> bool {
        let info = self.info.as_ref();
        info.is_some_and(|i| i.embeddings.iter().any(|m| m == name))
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
        let info = self.info.as_ref();
        if let Some(name) = map
            .clone()
            .filter(|m| info.is_some_and(|i| Self::is_to_make(i, m)))
        {
            let then = move |this: &mut Self, cx: &mut Context<Self>| {
                // Never asked for twice, whatever came of it.
                if this.has_map(&name) {
                    this.pick(view, map, beside, cx);
                }
            };
            return self.make_tsne(then, cx);
        }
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

    /// The layouts there are, each as a small picture of its cells.
    fn layouts(&self, says: &'static str, cx: &mut Context<Self>) -> gpui::Div {
        const SIZE: (f32, f32) = (48., 36.);
        const GAP: f32 = 2.;
        let layouts = LAYOUTS.iter().map(|layout| {
            let now = self.is_laid_out(layout);
            let (placed, rows) = placed(layout.columns, layout.cells);
            let across = (SIZE.0 + GAP) / layout.columns as f32;
            let down = (SIZE.1 + GAP) / rows as f32;
            let cells = placed.into_iter().map(move |(x, y, wide, tall)| {
                div()
                    .absolute()
                    .left(px(x as f32 * across))
                    .top(px(y as f32 * down))
                    .w(px(wide as f32 * across - GAP))
                    .h(px(tall as f32 * down - GAP))
                    .rounded(px(2.))
                    .bg(theme::faint().opacity(if now { 1. } else { 0.55 }))
            });
            div()
                .id(layout.id)
                .debug_selector(|| layout.id.into())
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .w(px(69.))
                .py(px(8.))
                .rounded(px(7.))
                .text_size(px(11.))
                .text_color(theme::muted())
                .whitespace_nowrap()
                .cursor_pointer()
                .when(now, |d| d.bg(theme::sunken()).text_color(theme::ink()))
                .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                .child(div().relative().w(px(SIZE.0)).h(px(SIZE.1)).children(cells))
                .child(layout.name)
                .tooltip(tip(says))
                .on_click(cx.listener(move |this, _, _, cx| this.lay_out(layout, cx)))
        });
        div().flex().flex_wrap().gap(px(1.)).children(layouts)
    }

    /// Whether what is next to each other has another shape than alone, if anything is.
    pub(super) fn is_squeezed(&self) -> Option<bool> {
        if !self.has_several() {
            return self.picture.as_ref()?.squeezed;
        }
        // As many across as down leaves plots as they are.
        let (columns, rows) = self.columns_and_rows();
        Some(columns != rows)
    }

    /// How many columns and rows the grid has.
    fn columns_and_rows(&self) -> (usize, usize) {
        let count = |tune: &serde_json::Map<String, Value>, key| {
            let set = tune.get(key).and_then(Value::as_f64);
            set.map(|n| n.max(1.) as usize)
        };
        let spans: Vec<_> = self
            .grid
            .iter()
            .map(|look| {
                let [wide, tall] = PLACE.map(|key| count(&look.tune, key).unwrap_or(1).min(6));
                (wide, tall)
            })
            .collect();
        let cells: usize = spans.iter().map(|(wide, tall)| wide * tall).sum();
        let columns = self.tunes.get(&View::Grid).and_then(|t| count(t, "ncol"));
        // As many as suit the plots, as the engine has it.
        let columns = columns.unwrap_or((cells as f64).sqrt().ceil() as usize);
        let columns = columns.clamp(1, 12);
        (columns, placed(columns, &spans).1)
    }

    /// Whether the plots of the grid have the shape they have alone. A size that was set for the
    /// whole says otherwise.
    pub(super) fn keeps_shape(&self) -> bool {
        let tune = self.tunes.get(&self.view);
        self.own_size() == (None, None) && tune.is_some_and(|t| t.get(SHAPED) == Some(&json!(true)))
    }

    /// The largest size a picture of a grid can have in this room. Next to each other in a grid, plots are
    /// squeezed one way, so one that keeps their shape leaves some of the room the other way.
    pub(super) fn shaped(&self, room: gpui::Size<f32>) -> gpui::Size<f32> {
        if !self.has_several() || !self.keeps_shape() {
            return room;
        }
        let (columns, rows) = self.columns_and_rows();
        let most = columns.max(rows) as f32;
        size(
            (room.width * columns as f32 / most).round(),
            (room.height * rows as f32 / most).round(),
        )
    }

    /// The button that gives the plots of a grid, or the panels of one, the shape they have alone.
    pub(super) fn shape_button(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        // Any can be squeezed once the whole was given a size.
        let idle = self.is_squeezed() == Some(false) && self.own_size() == (None, None);
        let on = self.keeps_shape() && !idle;
        let color = match on {
            true => theme::on_ink(),
            false if idle => theme::faint(),
            false => theme::muted(),
        };
        let says = match idle {
            true => "The plots have them already",
            false => "Plots as wide and tall as when alone",
        };
        div()
            .id("shape")
            .debug_selector(|| "shape".into())
            .px(px(7.))
            .py(px(4.))
            .rounded(px(5.))
            .when(on, |d| d.bg(theme::ink()))
            .when(idle, |d| d.opacity(0.6))
            .when(!idle, |d| {
                d.cursor_pointer()
                    .when(!on, |d| d.hover(|s| s.bg(theme::sunken())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let tune = this.tunes.entry(this.view).or_default();
                        for key in SIZE.into_iter().chain([SHAPED]) {
                            tune.remove(key);
                        }
                        if !on {
                            tune.insert(SHAPED.into(), json!(true));
                        }
                        this.reset_zoom();
                        cx.notify();
                    }))
            })
            .tooltip(named_tip("Original proportions", says))
            .child(crate::icons::icon("shape", 16., color))
            .into_any_element()
    }

    /// The button that lays the plots out as a grid, with the layouts there are.
    pub(super) fn layout_button(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let open = self.open == Some(Dropdown::Layout);
        let list = open.then(|| {
            let several = self.view == View::Grid;
            let says = match several {
                true => "Lay the plots out like this",
                false => "This plot first, then more",
            };
            let pages = Some(self.pages.len()).filter(|n| self.view == View::Embedding && *n > 1);
            let card = menu(294.)
                .relative()
                .top_0()
                .left_0()
                .p(px(6.))
                .child(self.layouts(says, cx))
                .children(pages.map(|n| {
                    item("grid-pages", format!("All {n} pages in a grid"), false)
                        .tooltip(tip("Each page as a plot of its own"))
                        .on_click(cx.listener(|this, _, _, cx| this.lay_out_pages(cx)))
                }))
                .when(several, |d| {
                    d.child(
                        item("grid-add", "Add a plot…", false)
                            .child(keys("⌘G"))
                            .on_click(cx.listener(|this, _, _, cx| this.add_a_plot(cx))),
                    )
                });
            hang(self.closing(card, cx), true)
        });
        let color = match open {
            true => theme::on_ink(),
            false => theme::muted(),
        };
        div()
            .relative()
            .child(
                div()
                    .id("layout")
                    .debug_selector(|| "layout".into())
                    .px(px(7.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(open, |d| d.bg(theme::ink()))
                    .when(!open, |d| d.hover(|s| s.bg(theme::sunken())))
                    .when(!open, |d| {
                        d.tooltip(named_tip("Grid", "Several plots in one picture"))
                    })
                    .child(crate::icons::icon("grid", 16., color))
                    // The menu closes on a press outside it, which this is too.
                    .on_mouse_down(MouseButton::Left, swallow)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(Dropdown::Layout, cx))),
            )
            .children(list)
            .into_any_element()
    }

    /// Every plot there is, by what it is for, in the middle of the view.
    pub(super) fn gallery(&self, info: &Info, cx: &mut Context<Self>) -> gpui::AnyElement {
        let beside = self.open == Some(Dropdown::AddPlot);
        let title = match self.open {
            Some(Dropdown::ChangePlot) => "Replace this plot with",
            Some(Dropdown::AddPlot) if self.filling.is_none() && !self.is_empty() => {
                "Add next to this plot"
            }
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
                    let make = Self::is_to_make(info, &name);
                    let title = clip(&embedding_label(&name), 18);
                    entry(
                        &name.clone(),
                        icon,
                        title,
                        View::Embedding,
                        Some(name),
                        !there && !make,
                    )
                    .tooltip(tip(if make {
                        MAKES
                    } else if there {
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
            .when(self.is_empty(), |d| {
                d.child(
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
                        .child(self.layouts("Start with an empty grid", cx)),
                )
            })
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
                .tooltip(tip("Settings of this plot"))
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
                    .tooltip(tip("Settings of the whole grid"))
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
pub(super) fn map_icon(name: &str) -> &'static str {
    if name.contains("pca") {
        "pca"
    } else if name.contains("tsne") {
        "tsne"
    } else {
        "embedding"
    }
}
