//! The analysis shown beside the one it took the place of: which settings they differ in, and
//! which cells are in another cluster for it. The engine keeps the one before, and compares them
//! when the page is open.

use super::cells::read;
use super::clusters::{labels, map_of, quiet, Preview};
use super::*;

#[derive(Debug, serde::Deserialize)]
struct Setting {
    name: String,
    now: String,
    before: String,
}

/// Where the cells of a cluster were in the run before.
#[derive(Debug, serde::Deserialize)]
struct Came {
    name: String,
    /// The cluster it is matched with there, if there is one.
    #[serde(rename = "match")]
    matched: Option<String>,
    /// The clusters its cells were in and how many, the most first.
    from: Vec<(String, usize)>,
}

#[derive(Debug, serde::Deserialize)]
struct Compared {
    settings: Vec<Setting>,
    now: Arc<Preview>,
    before: Arc<Preview>,
    /// The cells that are in both runs, and those of them that changed cluster.
    both: usize,
    moved: usize,
    came: Vec<Came>,
}

/// What a comparison was made for: the data as they were, and the palette.
type For = (u64, String);

#[derive(Default)]
pub(super) struct Comparing {
    found: Option<(For, Result<Arc<Compared>, SharedString>)>,
    asking: bool,
}

/// How many clusters are named that the cells of one came from. The rest are counted.
const MOST_NAMED: usize = 3;

impl Viewer {
    /// Asks for the comparison unless it is there. Called for every frame the page is in.
    pub(super) fn keep_comparing(&mut self, cx: &mut Context<Self>) {
        if self.comparing.asking || self.busy.is_some() || self.compared().is_some() {
            return;
        }
        let about = (self.revision, self.painted_in.clone());
        self.comparing.asking = true;
        let with = json!({ "palette": about.1 });
        self.ask_soon("compare", with, cx, move |this, value, _| {
            this.comparing.asking = false;
            // One about other data is asked for again.
            this.comparing.found = Some((about, read(value).map(Arc::new)));
        });
    }

    fn compared(&self) -> Option<&Result<Arc<Compared>, SharedString>> {
        let found = self.comparing.found.as_ref();
        found
            .filter(|((revision, palette), _)| {
                *revision == self.revision && *palette == self.painted_in
            })
            .map(|f| &f.1)
    }

    /// How many cells changed, and the settings that differ.
    #[cfg(test)]
    pub(super) fn compared_seen(&self) -> Option<(usize, Vec<String>)> {
        self.compared().map(|found| match found {
            Ok(c) => (c.moved, c.settings.iter().map(|s| s.name.clone()).collect()),
            Err(why) => (0, vec![why.to_string()]),
        })
    }

    fn use_before(&mut self, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let then = Self::then(cx, |_, _| {});
        self.set.update(cx, |set, cx| set.use_before(cx, then));
    }

    fn drop_before(&mut self, cx: &mut Context<Self>) {
        self.reading = None;
        let then = Self::then(cx, |_, _| {});
        self.set.update(cx, |set, cx| set.drop_before(cx, then));
    }

    pub(super) fn compare_page(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let found = match self.compared() {
            None => return quiet("Comparing the two runs").into_any_element(),
            Some(Err(why)) => return quiet(why.clone()).into_any_element(),
            Some(Ok(found)) => found,
        };
        let title = |text: &str| {
            div()
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::ink())
                .child(text.to_string())
        };
        let cells = |run: &Preview| run.clusters.iter().map(|c| c.cells).sum::<usize>();
        let only = [&found.now, &found.before].map(|run| cells(run) - found.both);
        let card = |name: &'static str, run: &Arc<Preview>| {
            let said = format!(
                "{} cells, {} clusters",
                thousands(cells(run)),
                run.clusters.len()
            );
            div()
                .flex_1()
                .min_w_0()
                .max_w(px(420.))
                .p(px(10.))
                .rounded(px(9.))
                .border_1()
                .border_color(theme::border())
                .bg(theme::page())
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_baseline()
                        .gap_x(px(8.))
                        .child(title(name))
                        .child(quiet(said)),
                )
                .child(
                    // With room for the name over a small cluster at the top.
                    square()
                        .mt(px(18.))
                        .relative()
                        .w_full()
                        .child(div().absolute().inset_0().child(map_of(run)))
                        .children(labels(run)),
                )
        };
        let settings = found.settings.iter().map(|s| {
            table_row()
                .child(
                    div()
                        .w(px(170.))
                        .flex_none()
                        .text_color(theme::muted())
                        .child(s.name.clone()),
                )
                .child(div().flex_1().min_w_0().child(s.now.clone()))
                .child(div().flex_1().min_w_0().child(s.before.clone()))
        });
        let head = |first: &'static str, second: &'static str, third: &'static str| {
            div()
                .flex()
                .gap(px(10.))
                .pb(px(4.))
                .text_size(px(10.5))
                .text_color(theme::muted())
                .child(div().w(px(170.)).flex_none().child(first))
                .child(div().flex_1().min_w_0().child(second))
                .child(div().flex_1().min_w_0().child(third))
        };
        let share = found.moved as f64 / found.both.max(1) as f64 * 100.;
        let mut said = if found.both == 0 {
            "The two runs have no cell in common.".to_string()
        } else if found.moved == 0 {
            format!(
                "All {} cells that are in both runs are in the same clusters.",
                thousands(found.both)
            )
        } else {
            format!(
                "{} of the {} cells in both runs changed cluster ({share:.1}%).",
                thousands(found.moved),
                thousands(found.both)
            )
        };
        for (count, run) in only.into_iter().zip(["this run", "the run before"]) {
            match count {
                0 => {}
                1 => said += &format!(" 1 cell is only in {run}."),
                n => said += &format!(" {} cells are only in {run}.", thousands(n)),
            }
        }
        let mut about = "The numbers of clusters say nothing from one run to another, so each is \
                         matched with the one of the other run that leaves the fewest cells to change. \
                         A pair has one colour."
            .to_string();
        if found.moved > 0 {
            about += " Cells that changed are drawn in the darkest colour, over the others.";
            if theme::dark() {
                about = about.replace("darkest", "lightest");
            }
        }
        if only.iter().any(|n| *n > 0) {
            about += " Those that only one run has are faint.";
        }
        let table = found.came.iter().map(|came| self.came_row(came, found));
        div()
            .flex()
            .flex_col()
            .text_size(px(12.))
            .text_color(theme::text())
            .child(title(&said))
            .child(quiet(about).mt(px(3.)).max_w(px(720.)))
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .items_start()
                    .gap(px(14.))
                    .child(card("This run", &found.now))
                    .child(card("The run before", &found.before)),
            )
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        secondary(
                            "use-before",
                            "Go back to the run before",
                            "With the names, groups and scores it had. This run is kept in its place, so you can change your mind",
                        )
                            .on_click(cx.listener(|this, _, _, cx| this.use_before(cx))),
                    )
                    .child(
                        secondary(
                            "drop-before",
                            "Forget the run before",
                            "Frees the room it takes on the disk. The one shown stays as it is",
                        )
                            .on_click(cx.listener(|this, _, _, cx| this.drop_before(cx))),
                    ),
            )
            .child(
                div()
                    .mt(px(20.))
                    .max_w(px(854.))
                    .child(title("What was set otherwise").mb(px(8.)))
                    .child(head("Setting", "This run", "The run before"))
                    .children(settings),
            )
            .child(
                div()
                    .mt(px(20.))
                    .max_w(px(854.))
                    .child(title("Where the cells of each cluster were").mb(px(8.)))
                    .child(head("This run", "Matched with", "Its cells were in"))
                    .children(table),
            )
            .into_any_element()
    }

    /// A cluster of this run, the one it is matched with, and where its cells were.
    fn came_row(&self, came: &Came, found: &Compared) -> gpui::Div {
        let of = |run: &Preview, name: &str| {
            let cluster = run.clusters.iter().find(|c| c.name == name);
            cluster.map(|c| (c.label().to_string(), c.hue(), c.cells))
        };
        let (label, hue, cells) =
            of(&found.now, &came.name).unwrap_or((came.name.clone(), gpui::rgb(0x999999), 0));
        let was = |name: &str| of(&found.before, name).map_or(name.to_string(), |c| c.0);
        let mut parts: Vec<String> = came
            .from
            .iter()
            .take(MOST_NAMED)
            .map(|(name, n)| format!("{} ({})", clip(&was(name), 24), thousands(*n)))
            .collect();
        let known: usize = came.from.iter().map(|f| f.1).sum();
        let rest: usize = came.from.iter().skip(MOST_NAMED).map(|f| f.1).sum();
        if rest > 0 {
            parts.push(format!("others ({})", thousands(rest)));
        }
        if cells > known {
            parts.push(format!("not in that run ({})", thousands(cells - known)));
        }
        table_row()
            .child(
                div()
                    .w(px(170.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_none().size(px(9.)).rounded_full().bg(hue))
                    .child(div().text_color(theme::ink()).child(clip(&label, 16)))
                    .child(
                        div()
                            .font_family(theme::MONO)
                            .text_size(px(11.))
                            .text_color(theme::muted())
                            .child(thousands(cells)),
                    ),
            )
            .child(div().flex_1().min_w_0().child(match &came.matched {
                Some(name) => clip(&was(name), 32),
                None => "none".into(),
            }))
            .child(div().flex_1().min_w_0().child(parts.join(", ")))
    }
}

/// As high as it is wide, as the maps are.
fn square() -> gpui::Div {
    let mut square = div();
    square.style().aspect_ratio = Some(1.);
    square
}

fn table_row() -> gpui::Div {
    div()
        .flex()
        .gap(px(10.))
        .py(px(5.))
        .border_t_1()
        .border_color(theme::border())
}
