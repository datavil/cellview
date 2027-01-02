//! The first step of the analysis: which cells to keep. The cutoffs are lines that are dragged
//! over what they cut, and the cells they would leave out are counted and drawn as they move.
//! Nothing is run for that: the engine only compares numbers it has measured once.

use super::*;

/// The size of a bar's plot, and of the picture of the cells.
const BARS_HIGH: f32 = 122.;
pub(super) const PLACES_WIDE: f32 = 372.;

/// What the cells are like, as the engine measured them.
#[derive(Debug, serde::Deserialize)]
struct Measures {
    bars: Vec<Bars>,
    /// The map the cells are drawn on. None before there is one.
    map: Option<String>,
    wide: u32,
    high: u32,
    places: Vec<u32>,
}

/// How many cells there are of each size, from nought to `top`.
#[derive(Debug, serde::Deserialize)]
struct Bars {
    name: String,
    top: f64,
    /// Whether the last bar has cells from further out too.
    over: bool,
    cells: Vec<usize>,
}

/// The cells some cutoffs would leave out.
#[derive(Debug, serde::Deserialize)]
struct Leaving {
    cells: usize,
    by: HashMap<String, usize>,
    /// Those that fail more than one.
    several: usize,
    places: Vec<u32>,
    /// Those that are not on the map.
    missing: usize,
}

type Cutoffs = [Option<f64>; 3];

fn cutoffs(p: &Params) -> Cutoffs {
    [p.min_genes, p.max_genes, p.max_mito]
}

#[derive(Default)]
pub(super) struct Choosing {
    /// Each beside what it was asked for, by which it is told whether it still holds.
    measures: Option<(u64, Arc<Measures>)>,
    leaving: Option<(u64, Cutoffs, Arc<Leaving>)>,
    /// One question at a time, so that a line that is dragged does not leave a queue of them.
    asking: bool,
    error: Option<SharedString>,
    /// The line being dragged, over which plot, and the settings with it where it is.
    drag: Option<(Knob, usize, Params)>,
    placed: [Rc<Cell<Bounds<Pixels>>>; 3],
}

impl Choosing {
    /// The data are others: what failed about the last may work, and no line is held.
    pub(super) fn forget(&mut self) {
        (self.error, self.drag) = (None, None);
    }
}

/// The lines over a plot, by the measure it is of.
fn lines(name: &str) -> &'static [Knob] {
    match name {
        "n_genes_by_counts" => &[Knob::MinGenes, Knob::MaxGenes],
        "pct_counts_mt" => &[Knob::MaxMito],
        _ => &[],
    }
}

/// The value of a cutoff whose line is so far across a plot. At the end that leaves nothing
/// out it is off.
fn value_at(knob: Knob, across: f64, top: f64) -> Option<f64> {
    let step = match knob {
        Knob::MaxMito => 0.1,
        _ if top > 1000. => 10.,
        _ => 1.,
    };
    let across = across.clamp(0., 1.);
    let value = (across * top / step).round() * step;
    let off = if knob == Knob::MinGenes {
        value <= 0.
    } else {
        across >= 0.995
    };
    (!off).then_some(value)
}

impl Viewer {
    /// The settings, with a line that is dragged where it is now.
    fn params_seen(&self) -> &Params {
        let dragged = self.choosing.drag.as_ref().map(|(_, _, params)| params);
        dragged.unwrap_or(&self.params)
    }

    /// Whether what is shown is about the data and cutoffs as they are.
    #[cfg(test)]
    pub(super) fn cells_settled(&self) -> bool {
        let now = cutoffs(self.params_seen());
        let holds = |l: &(u64, Cutoffs, _)| l.0 == self.revision && l.1 == now;
        self.choosing.error.is_some() || self.choosing.leaving.as_ref().is_some_and(holds)
    }

    /// How many cells are said to go.
    #[cfg(test)]
    pub(super) fn leaving(&self) -> Option<usize> {
        self.choosing.leaving.as_ref().map(|(_, _, l)| l.cells)
    }

    /// Asks for what the step shows, unless it is there or one question is under way.
    /// Called for every frame it is in, so the last place of a line is always answered.
    pub(super) fn keep_choosing(&mut self, cx: &mut Context<Self>) {
        if self.choosing.asking || self.choosing.error.is_some() || self.busy.is_some() {
            return;
        }
        let revision = self.revision;
        if self.choosing.measures.as_ref().map(|m| m.0) != Some(revision) {
            self.choosing.asking = true;
            return self.ask_soon("measures", json!({}), cx, move |this, value, _| {
                this.choosing.asking = false;
                match read(value) {
                    Ok(found) => this.choosing.measures = Some((revision, Arc::new(found))),
                    Err(why) => this.choosing.error = Some(why),
                }
            });
        }
        let params = self.params_seen().clone();
        let now = cutoffs(&params);
        let there = self.choosing.leaving.as_ref();
        if there.is_some_and(|l| (l.0, l.1) == (revision, now)) {
            return;
        }
        self.choosing.asking = true;
        let with = json!({ "params": params });
        self.ask_soon("lost", with, cx, move |this, value, _| {
            this.choosing.asking = false;
            match read(value) {
                Ok(found) => this.choosing.leaving = Some((revision, now, Arc::new(found))),
                Err(why) => this.choosing.error = Some(why),
            }
        });
    }

    /// Moves the line that is held, if one is.
    pub(super) fn drag_cutoff(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some((knob, plot, params)) = &mut self.choosing.drag else {
            return false;
        };
        let place = self.choosing.placed[*plot].get();
        let bars = self.choosing.measures.as_ref();
        if let Some(bars) = bars.and_then(|(_, m)| m.bars.get(*plot)) {
            let across = (to.x - place.left()) / place.size.width.max(px(1.));
            knob.set(params, value_at(*knob, across.into(), bars.top));
            cx.notify();
        }
        true
    }

    /// Lets go of the line, which is where the cutoff is set. That can be out of the window,
    /// where no move of the pointer was heard of.
    pub(super) fn drop_cutoff(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        self.drag_cutoff(at, cx);
        let Some((_, _, params)) = self.choosing.drag.take() else {
            return false;
        };
        self.set_params(params, cx);
        true
    }

    /// The step, in the place of the plot.
    pub(super) fn choose_cells(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let page = div()
            .id("cells")
            .debug_selector(|| "page-cells".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .bg(theme::page())
            .px(px(24.))
            .py(px(18.));
        let quiet = |text: SharedString| {
            div()
                .text_size(px(12.))
                .text_color(theme::muted())
                .child(text)
        };
        if let Some(why) = &self.choosing.error {
            return page
                .child(
                    trouble(why.clone())
                        .text_size(px(12.))
                        .text_color(theme::muted()),
                )
                .into_any_element();
        }
        let Some((_, measures)) = self.choosing.measures.clone() else {
            return page
                .child(quiet("Measuring the cells".into()))
                .into_any_element();
        };
        let plots = measures.bars.iter().enumerate();
        let plots: Vec<_> = plots.map(|(i, b)| self.bars(i, b, cx)).collect();
        page.child(
            div()
                .text_size(px(17.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::ink())
                .child("Filtering"),
        )
        .child(
            quiet(
                "Which cells to keep: drag a line, and what is red would be left out. Cells with few genes are often empty \
                 droplets, those with many can be two read as one, and those with much \
                 mitochondrial RNA are often dying."
                    .into(),
            )
            .mt(px(3.))
            .max_w(px(640.)),
        )
        .child(div().mt(px(14.)).flex().gap(px(12.)).children(plots))
        .child(self.leaving_part(&measures))
        .into_any_element()
    }

    /// The cells by one measure, with the cutoffs for it as lines.
    fn bars(&self, plot: usize, bars: &Bars, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, unit) = match bars.name.as_str() {
            "n_genes_by_counts" => ("Genes in a cell", ""),
            "pct_counts_mt" => ("Mitochondrial RNA", "%"),
            _ => ("Counts in a cell", ""),
        };
        let params = self.params_seen();
        let knobs = lines(&bars.name);
        let across = |knob: Knob| {
            let off = if knob == Knob::MinGenes { 0. } else { 1. };
            let at = knob.get(params).map_or(off, |v| v / bars.top);
            at.clamp(0., 1.) as f32
        };
        // What is kept is between the lines.
        let from = if knobs.contains(&Knob::MinGenes) {
            across(Knob::MinGenes)
        } else {
            0.
        };
        let most = knobs.iter().find(|k| **k != Knob::MinGenes);
        let to = most.map_or(1., |k| across(*k));
        let kept: gpui::Hsla = gpui::rgb(0x2885ef).into();
        let gone = theme::danger();
        let tallest = bars.cells.iter().copied().max().unwrap_or(0).max(1) as f32;
        let width = 1. / bars.cells.len().max(1) as f32;
        let columns = bars.cells.iter().enumerate().filter(|(_, n)| **n > 0);
        let columns = columns.flat_map(|(i, n)| {
            let (start, end) = (i as f32 * width, (i + 1) as f32 * width);
            let high = (*n as f32 / tallest * (BARS_HIGH - 18.)).max(1.5);
            let cuts = [start, from.clamp(start, end), to.clamp(start, end), end];
            // A line through a bar parts it. Lines that have passed each other keep nothing.
            let parts = if from > to {
                vec![(start, end, gone)]
            } else {
                vec![
                    (cuts[0], cuts[1], gone),
                    (cuts[1], cuts[2], kept),
                    (cuts[2], cuts[3], gone),
                ]
            };
            parts
                .into_iter()
                .filter(|(a, b, _)| b > a)
                .map(move |(a, b, color)| {
                    div()
                        .absolute()
                        .bottom_0()
                        .left(relative(a))
                        .w(relative(b - a))
                        .h(px(high))
                        .bg(color)
                })
        });
        let placed = self.choosing.placed[plot].clone();
        let handles = knobs.iter().map(|knob| {
            let (knob, at) = (*knob, across(*knob));
            let sign = if knob == Knob::MinGenes { "≥" } else { "≤" };
            let said = match knob.get(params) {
                Some(_) => format!("{sign} {}{unit}", knob.show(params)),
                None => "off".into(),
            };
            let held = matches!(&self.choosing.drag, Some((k, _, _)) if *k == knob);
            // On the side with room for it.
            let words = div()
                .absolute()
                .top(px(-3.))
                .whitespace_nowrap()
                .font_family(theme::MONO)
                .text_size(px(10.))
                .text_color(theme::ink())
                .map(|d| {
                    if at > 0.68 {
                        d.right(px(13.))
                    } else {
                        d.left(px(13.))
                    }
                })
                .child(said);
            div()
                .id(SharedString::from(format!("line-{}", knob.id())))
                .debug_selector(move || format!("line-{}", knob.id()))
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(at))
                .ml(px(-8.))
                .w(px(16.))
                .cursor_col_resize()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(7.25))
                        .w(px(1.5))
                        .bg(theme::ink()),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(BARS_HIGH / 2. - 10.))
                        .left(px(4.5))
                        .w(px(7.))
                        .h(px(20.))
                        .rounded(px(3.5))
                        .border_1()
                        .border_color(theme::ink())
                        .bg(if held { theme::ink() } else { theme::page() }),
                )
                .child(words)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.finish_editing(cx);
                        let params = this.set.read(cx).known().params.clone();
                        this.choosing.drag = Some((knob, plot, params));
                        cx.notify();
                    }),
                )
        });
        let end = |text: String| {
            div()
                .text_size(px(10.))
                .text_color(theme::muted())
                .child(text)
        };
        let over = if bars.over { " and over" } else { "" };
        div()
            .flex_1()
            .min_w_0()
            .p(px(14.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme::border())
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .child(title),
            )
            .child(
                div()
                    .relative()
                    .mt(px(12.))
                    .h(px(BARS_HIGH))
                    .border_b_1()
                    .border_color(theme::border())
                    .child(
                        canvas(move |bounds, _, _| placed.set(bounds), |_, _, _, _| ())
                            .absolute()
                            .size_full(),
                    )
                    .children(columns)
                    .children(handles),
            )
            .child(
                div()
                    .mt(px(5.))
                    .flex()
                    .justify_between()
                    .child(end(format!("0{unit}")))
                    .child(end(format!(
                        "{}{unit}{over}",
                        thousands(bars.top.round() as usize)
                    ))),
            )
    }

    /// The cells that would go: how many, why, and where they are.
    fn leaving_part(&self, measures: &Measures) -> impl IntoElement {
        let there = self.choosing.leaving.as_ref();
        let leaving = there.map(|(_, _, l)| l.clone());
        let count = leaving.as_ref().map(|l| l.cells);
        let title = match count {
            None => "Counting".to_string(),
            Some(0) => "Removes no cells".into(),
            Some(1) => "Removes 1 cell".into(),
            Some(n) => format!("Removes {} cells", thousands(n)),
        };
        let mut about = match &measures.map {
            Some(map) => format!(
                "They are red on the {}. If they fill a whole island of it, that can be a cell \
                 type and not poor quality.",
                embedding_label(map)
            ),
            None => "They are red, by their counts from left to right and their genes upwards. \
                     After the analysis they are shown on its map."
                .into(),
        };
        let missing = leaving.as_ref().map_or(0, |l| l.missing);
        if missing > 0 {
            about += &format!(
                " {} of them not on it, as the analysis left them out.",
                if missing == 1 {
                    "1 is".into()
                } else {
                    format!("{} are", thousands(missing))
                }
            );
        }
        // By the settings they were counted with, which the line may have left since.
        let [least, most, share] = there.map_or([None; 3], |(_, now, _)| *now);
        let genes = |v: f64| thousands(v as usize);
        let why = [
            (
                "min_genes",
                least.map(|v| format!("Fewer than {} genes", genes(v))),
            ),
            (
                "max_genes",
                most.map(|v| format!("More than {} genes", genes(v))),
            ),
            (
                "max_mito",
                share.map(|v| format!("More than {v}% mitochondrial")),
            ),
        ];
        let mut rows: Vec<(String, usize)> = Vec::new();
        if let Some(leaving) = &leaving {
            let counted = |name| leaving.by.get(name).copied().unwrap_or(0);
            rows.extend(
                why.into_iter()
                    .filter_map(|(k, text)| Some((text?, counted(k)))),
            );
            if leaving.several > 0 {
                rows.push(("Several reasons".into(), leaving.several));
            }
        }
        let rows = rows.into_iter().map(|(text, cells)| {
            div()
                .flex()
                .justify_between()
                .py(px(6.))
                .border_t_1()
                .border_color(theme::border())
                .text_size(px(12.))
                .child(text)
                .child(
                    div()
                        .font_family(theme::MONO)
                        .text_size(px(11.))
                        .text_color(theme::ink())
                        .child(thousands(cells)),
                )
        });
        let (wide, high) = (measures.wide, measures.high);
        let all = runs(&measures.places, &[], wide);
        let red = leaving.map(|l| l.places.clone()).unwrap_or_default();
        let (stays, goes) = (theme::faint(), theme::danger());
        let paint = move |place: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
            let unit = place.size.width / wide as f32;
            let at = |x: u32, y: u32| {
                // Counted from the bottom, as a plot is.
                place.origin + point(unit * x as f32, unit * (high - 1 - y) as f32)
            };
            for &(x, y, long, _) in &all {
                let dot = size(unit * (long as f32 + 0.6), unit * 1.6);
                window.paint_quad(gpui::fill(Bounds::new(at(x, y), dot), stays));
            }
            for &spot in &red {
                let middle = at(spot % wide, spot / wide);
                let dot = Bounds::centered_at(middle, size(px(4.5), px(4.5)));
                let dot = gpui::fill(dot, goes).corner_radii(px(2.25));
                window.paint_quad(dot);
            }
        };
        div()
            .mt(px(14.))
            .flex()
            .gap(px(22.))
            .child(
                div()
                    .flex_none()
                    .p(px(8.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(theme::border())
                    .child(
                        canvas(|_, _, _| (), paint)
                            .w(px(PLACES_WIDE))
                            .h(px(PLACES_WIDE * high as f32 / wide as f32)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pt(px(6.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::ink())
                            .child(title),
                    )
                    .child(
                        div()
                            .mt(px(3.))
                            .mb(px(12.))
                            .text_size(px(12.))
                            .text_color(theme::muted())
                            .child(about),
                    )
                    .children(rows),
            )
    }
}

/// Reads an answer, or says why there is none.
pub(super) fn read<T: serde::de::DeserializeOwned>(
    value: Result<Value, Failure>,
) -> Result<T, SharedString> {
    let value = value.map_err(|f| SharedString::from(f.error))?;
    serde_json::from_value(value)
        .map_err(|e| format!("The engine said something unexpected: {e}").into())
}

/// Places that follow each other in a row, each as one: where it starts and how long it is. A
/// map of many cells is mostly these, and is drawn in a fraction of the pieces. Those of
/// different groups, if `of` says of which they are, are not one.
pub(super) fn runs(places: &[u32], of: &[u32], wide: u32) -> Vec<(u32, u32, u32, u32)> {
    let mut out: Vec<(u32, u32, u32, u32)> = Vec::new();
    for (i, place) in places.iter().enumerate() {
        let of = of.get(i).copied().unwrap_or(0);
        let (x, y) = (place % wide, place / wide);
        match out.last_mut() {
            Some((start, row, long, last)) if (*row, *last, *start + *long) == (y, of, x) => {
                *long += 1
            }
            _ => out.push((x, y, 1, of)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_at_the_end_of_its_plot_is_off() {
        assert_eq!(value_at(Knob::MinGenes, -0.1, 3400.), None);
        assert_eq!(value_at(Knob::MinGenes, 0.1, 3400.), Some(340.));
        assert_eq!(value_at(Knob::MaxGenes, 0.5, 3400.), Some(1700.));
        assert_eq!(value_at(Knob::MaxGenes, 1.2, 3400.), None);
        // A panel of a hundred genes is cut gene by gene.
        assert_eq!(value_at(Knob::MinGenes, 0.13, 100.), Some(13.));
        assert_eq!(value_at(Knob::MaxMito, 0., 10.), Some(0.));
    }

    #[test]
    fn places_side_by_side_are_drawn_as_one() {
        // The end of a row and the start of the next are not beside each other.
        assert_eq!(
            runs(&[1, 2, 3, 7, 9, 10], &[], 10),
            [(1, 0, 3, 0), (7, 0, 1, 0), (9, 0, 1, 0), (0, 1, 1, 0)]
        );
        // Nor are those of two groups one.
        assert_eq!(
            runs(&[1, 2, 3], &[4, 4, 5], 10),
            [(1, 0, 2, 4), (3, 0, 1, 5)]
        );
    }
}
