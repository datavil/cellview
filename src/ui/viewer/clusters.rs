//! The step that says how finely to split the cells: the map at several resolutions side by side,
//! and whether the clusters in use are found again with other settings. The maps are asked for
//! when the step is open, one at a time, and the clusters are only looked for again when told to.

use super::cells::{read, runs, PLACES_WIDE};
use super::*;

/// The resolutions shown beside the one in use, which takes the place of the nearest.
const RESOLUTIONS: [f64; 5] = [0.4, 0.7, 1.0, 1.4, 2.0];

/// The share of a cluster that is the same with other settings, from which on it is called firm,
/// or mostly there. Below the last it is loose.
const FIRM: f64 = 0.85;
const MOSTLY: f64 = 0.6;

/// The clusters at a resolution, as the engine found them.
#[derive(Debug, serde::Deserialize)]
pub(super) struct Preview {
    wide: u32,
    high: u32,
    places: Vec<u32>,
    /// Which of the clusters is at each of those places. Of two runs that are compared, one past
    /// the last is a cell that changed, and two past it one that the other run has not.
    of: Vec<u32>,
    pub(super) clusters: Vec<Cluster>,
}

#[derive(Debug, serde::Deserialize)]
pub(super) struct Cluster {
    pub(super) name: String,
    /// The name it was given, if it is one of those in use.
    called: Option<String>,
    pub(super) cells: usize,
    color: String,
    /// Its middle on the map.
    at: Option<(f32, f32)>,
}

impl Cluster {
    pub(super) fn hue(&self) -> gpui::Rgba {
        gpui::Rgba::try_from(self.color.as_str()).unwrap_or(gpui::rgb(0x999999))
    }

    pub(super) fn label(&self) -> &str {
        self.called.as_deref().unwrap_or(&self.name)
    }
}

/// What came of looking for the clusters in use with one setting changed.
#[derive(Debug, serde::Deserialize)]
struct Again {
    /// How many settings are tried in all.
    of: usize,
    /// The setting, such as "30 neighbours".
    name: String,
    /// How much of each cluster is the same there. Empty where none could be found.
    kept: HashMap<String, f64>,
    /// Those that are one there.
    joined: Vec<Vec<String>>,
}

/// What a preview was made for: the data as they were, and the palette.
type For = (u64, String);

#[derive(Default)]
pub(super) struct Clustering {
    /// By resolution. One made for data before stays until there is another.
    shown: Vec<(f64, For, Arc<Preview>)>,
    /// One question at a time, so that nothing else waits long.
    asking: bool,
    error: Option<SharedString>,
    /// The one shown large, unless it is the one in use.
    chosen: Option<f64>,
    /// The clusters are found at another resolution, and the step stays open after it.
    pub(super) staying: bool,
    /// What was found with other settings, once it was asked for, and about which data.
    again: Option<(u64, Vec<Again>)>,
}

impl Clustering {
    /// The data are others. Only a step that stays shows its maps until there are new ones.
    pub(super) fn forget(&mut self) {
        let shown = if self.staying {
            std::mem::take(&mut self.shown)
        } else {
            Vec::new()
        };
        *self = Clustering {
            shown,
            // The answer to what was asked is still to come.
            asking: self.asking,
            ..Default::default()
        };
    }

    fn at(&self, resolution: f64) -> Option<&Arc<Preview>> {
        let mut shown = self.shown.iter();
        shown.find(|s| s.0 == resolution).map(|s| &s.2)
    }
}

/// The resolutions to show, from coarse to fine, with the one in use among them.
fn resolutions(now: f64) -> [f64; 5] {
    let mut all = RESOLUTIONS;
    let nearest = all
        .iter_mut()
        .min_by(|a, b| (**a - now).abs().total_cmp(&(**b - now).abs()));
    if let Some(nearest) = nearest {
        *nearest = now;
    }
    all
}

/// How much of a cluster was the same: in the middle of all that was tried, and at the worst.
fn firmness(name: &str, again: &[Again]) -> Option<(f64, f64)> {
    let mut kept: Vec<f64> = again
        .iter()
        .filter_map(|a| a.kept.get(name).copied())
        .collect();
    kept.sort_by(f64::total_cmp);
    let worst = *kept.first()?;
    let half = kept.len() / 2;
    let middle = if kept.len() % 2 == 1 {
        kept[half]
    } else {
        (kept[half - 1] + kept[half]) / 2.
    };
    Some((middle, worst))
}

/// Names as they are said in a sentence, with "and" or "or" before the last.
fn listed(names: &[String], word: &str) -> String {
    match names {
        [rest @ .., last] if !rest.is_empty() => format!("{} {word} {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

impl Viewer {
    /// The resolution of the clusters there are. The one in the panel may be changed already.
    fn resolution_in_use(&self) -> f64 {
        let info = self.info.as_ref();
        info.map_or(1., |i| i.params.resolution)
    }

    /// The resolution whose clusters are shown large.
    fn resolution_seen(&self) -> f64 {
        let used = self.resolution_in_use();
        let chosen = self.clustering.chosen;
        chosen
            .filter(|r| resolutions(used).contains(r))
            .unwrap_or(used)
    }

    /// Whether everything the step was asked for is there.
    #[cfg(test)]
    pub(super) fn clusters_settled(&self) -> bool {
        let now = (self.revision, self.painted_in.clone());
        let all = resolutions(self.resolution_in_use());
        let made = |r: &f64| {
            self.clustering
                .shown
                .iter()
                .any(|s| s.0 == *r && s.1 == now)
        };
        let again = self.clustering.again.as_ref();
        let again = again.is_none_or(|(_, a)| a.first().is_some_and(|f| a.len() >= f.of));
        self.busy.is_none() && (self.clustering.error.is_some() || all.iter().all(made) && again)
    }

    /// How many clusters each map has, and how firm those in use were found to be.
    #[cfg(test)]
    pub(super) fn clusters_seen(&self) -> (Vec<usize>, Vec<f64>) {
        let all = resolutions(self.resolution_in_use());
        let maps = all.iter().filter_map(|r| self.clustering.at(*r));
        let again = self.clustering.again.as_ref();
        let used = self.clustering.at(self.resolution_in_use());
        let firm = again.zip(used).map(|((_, again), used)| {
            let of = used.clusters.iter();
            of.filter_map(|c| firmness(&c.name, again).map(|f| f.0))
                .collect()
        });
        (
            maps.map(|m| m.clusters.len()).collect(),
            firm.unwrap_or_default(),
        )
    }

    /// Asks for what the step shows, unless it is there or one question is under way. Called for
    /// every frame it is in, so nothing is looked for once it is left.
    pub(super) fn keep_clustering(&mut self, cx: &mut Context<Self>) {
        if self.clustering.asking || self.clustering.error.is_some() || self.busy.is_some() {
            return;
        }
        let now = (self.revision, self.painted_in.clone());
        let used = self.resolution_in_use();
        let all = resolutions(used);
        self.clustering.shown.retain(|s| all.contains(&s.0));
        let made = |r: &f64| {
            self.clustering
                .shown
                .iter()
                .any(|s| s.0 == *r && s.1 == now)
        };
        // The one in use first, as it is shown large.
        let next = std::iter::once(used).chain(all).find(|r| !made(r));
        if let Some(resolution) = next {
            self.clustering.asking = true;
            let with = json!({ "resolution": resolution, "palette": now.1 });
            return self.ask_soon("preview", with, cx, move |this, value, _| {
                this.clustering.asking = false;
                if this.revision != now.0 {
                    return;
                }
                match read(value) {
                    Ok(found) => {
                        this.clustering.shown.retain(|s| s.0 != resolution);
                        let found = (resolution, now, Arc::new(found));
                        this.clustering.shown.push(found);
                    }
                    Err(why) => this.clustering.error = Some(why),
                }
            });
        }
        let Some((revision, again)) = &self.clustering.again else {
            return;
        };
        let (revision, which) = (*revision, again.len());
        if again.first().is_some_and(|a| which >= a.of) {
            return;
        }
        self.clustering.asking = true;
        let with = json!({ "which": which });
        self.ask_soon("find_again", with, cx, move |this, value, _| {
            this.clustering.asking = false;
            let there = this.clustering.again.as_mut();
            let Some((_, again)) = there.filter(|a| a.0 == revision) else {
                return;
            };
            match read(value) {
                Ok(found) => again.push(found),
                Err(why) => this.clustering.error = Some(why),
            }
        });
    }

    /// Starts looking for the clusters in use with other settings, which `keep_clustering` does.
    pub(super) fn find_again(&mut self, cx: &mut Context<Self>) {
        self.clustering.again = Some((self.revision, Vec::new()));
        cx.notify();
    }

    /// Finds the clusters at the resolution shown large, to use them, and stays to say so.
    fn use_clusters(&mut self, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let resolution = self.resolution_seen();
        let params = Params {
            resolution,
            ..self.set.read(cx).known().params.clone()
        };
        self.set_params(params, cx);
        self.clustering.staying = true;
        self.cluster(cx);
    }

    /// The step, in the place of the plot.
    pub(super) fn choose_clusters(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let page = div()
            .id("clusters")
            .debug_selector(|| "page-clusters".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .bg(theme::page())
            .px(px(24.))
            .py(px(18.));
        if let Some(why) = &self.clustering.error {
            return page
                .child(
                    trouble(why.clone())
                        .text_size(px(12.))
                        .text_color(theme::muted()),
                )
                .into_any_element();
        }
        let used = self.resolution_in_use();
        let seen = self.resolution_seen();
        let tiles = resolutions(used).map(|r| self.tile(r, r == seen, r == used, cx));
        page.child(
            div()
                .text_size(px(17.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::ink())
                .child("Clustering"),
        )
        .child(
            quiet(
                "How finely to split the cells: each is the same map at another resolution. Press one to see it large. Nothing \
                 is changed until you use it.",
            )
            .mt(px(3.)),
        )
        .child(div().mt(px(14.)).flex().gap(px(10.)).children(tiles))
        .children(self.clustering.at(seen).map(|shown| {
            div()
                .mt(px(14.))
                .flex()
                .items_start()
                .gap(px(22.))
                .child(
                    div()
                        .flex_none()
                        .p(px(8.))
                        .rounded(px(9.))
                        .border_1()
                        .border_color(theme::border())
                        .child(
                            div()
                                .relative()
                                .w(px(PLACES_WIDE))
                                .h(px(PLACES_WIDE * shown.high as f32 / shown.wide as f32))
                                .child(map_of(shown))
                                .children(labels(shown)),
                        ),
                )
                .child(self.beside(shown, seen, seen == used, cx))
        }))
        .into_any_element()
    }

    /// A small map, to press.
    fn tile(&self, at: f64, seen: bool, used: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.clustering.at(at);
        let said = match shown.map(|s| s.clusters.len()) {
            None => "Looking".to_string(),
            Some(1) => "1 cluster".into(),
            Some(n) => format!("{n} clusters"),
        };
        let id = SharedString::from(format!("resolution-{}", shown_as(at)));
        let edge = if seen { theme::ink() } else { theme::border() };
        div()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .flex_1()
            .min_w_0()
            .p(px(8.))
            .rounded(px(9.))
            .border_1()
            .border_color(edge)
            .cursor_pointer()
            .when(!seen, |d| d.hover(|s| s.bg(theme::sunken())))
            .child(
                div()
                    .w_full()
                    .h(px(100.))
                    .flex()
                    .justify_center()
                    .children(shown.map(|s| {
                        div()
                            .h_full()
                            .w(px(100. * s.wide as f32 / s.high as f32))
                            .child(map_of(s))
                    })),
            )
            .child(
                div()
                    .mt(px(6.))
                    .flex()
                    .justify_between()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(5.))
                            .text_size(px(10.5))
                            .text_color(theme::muted())
                            .whitespace_nowrap()
                            .child(
                                div()
                                    .font_family(theme::MONO)
                                    .text_size(px(11.))
                                    .text_color(theme::ink())
                                    .child(shown_as(at)),
                            )
                            .children(used.then_some("in use")),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(theme::muted())
                            .whitespace_nowrap()
                            .child(said),
                    ),
            )
            .tooltip(tip("Preview this resolution"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.clustering.chosen = Some(at);
                cx.notify();
            }))
    }

    /// What is said of the clusters shown large, and what can be done with them.
    fn beside(
        &self,
        shown: &Preview,
        at: f64,
        used: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = |text: String| {
            div()
                .text_size(px(14.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::ink())
                .child(text)
        };
        let part = div().flex_1().min_w_0().pt(px(6.));
        let again = self.clustering.again.as_ref();
        let again: &[Again] = again.map_or(&[], |(_, a)| a);
        let named = shown.clusters.iter().any(|c| c.called.is_some());
        let list = |again: &[Again]| {
            let rows = shown
                .clusters
                .iter()
                .map(|c| row(c, named, firmness(&c.name, again)));
            div().mt(px(12.)).children(rows.collect::<Vec<_>>())
        };
        if !used {
            let info = self.info.as_ref();
            let named = info
                .and_then(|i| i.names.get("leiden"))
                .is_some_and(|names| !names.is_empty());
            let mut about = "The map and the rest of the analysis stay as they are. ".to_string();
            about += if named {
                "The names you gave the clusters are dropped, as these are others."
            } else {
                "A colour is that of the cluster in use with which it shares the most cells."
            };
            return part
                .child(title(format!(
                    "{} clusters at resolution {}",
                    shown.clusters.len(),
                    shown_as(at)
                )))
                .child(quiet(about).mt(px(3.)).mb(px(10.)))
                .child(
                    div().flex().child(
                        primary(
                            "use-clusters",
                            "Use these clusters",
                            "Replace the current clusters",
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.use_clusters(cx))),
                    ),
                )
                .child(list(&[]));
        }
        let asked = self.clustering.again.is_some();
        let all = again.first().map_or(0, |a| a.of);
        let done = asked && all > 0 && again.len() >= all;
        let tried = again.iter().filter(|a| !a.kept.is_empty()).count();
        let about: String = if done && tried == 0 {
            "With none of the other settings could clusters be found, as the cells are too few."
                .into()
        } else if done {
            format!(
                "Looked for {tried} times more, each with one setting changed. The bar is how much \
                 of a cluster stayed the same, the red line how much at the worst."
            )
        } else if asked {
            match all {
                0 => "Looking for them with other settings.".into(),
                _ => format!(
                    "Looking for them with other settings, {} of {all}.",
                    again.len()
                ),
            }
        } else {
            "Looks for these clusters again with fewer and more variable genes, components and \
             neighbours, and at resolutions nearby. Your analysis stays as it is."
                .into()
        };
        part.child(title("Cluster stability".into()))
            .child(quiet(about).mt(px(3.)))
            .when(!asked, |d| {
                d.child(
                    div().mt(px(10.)).flex().child(
                        secondary(
                            "find-again",
                            "Check stability",
                            "Cluster again with other settings",
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.find_again(cx))),
                    ),
                )
            })
            .child(list(if done { again } else { &[] }))
            .when(done && tried > 0, |d| d.child(verdict(shown, again)))
    }
}

/// A resolution as it is written everywhere, with a decimal.
fn shown_as(resolution: f64) -> String {
    format!("{resolution:?}")
}

pub(super) fn quiet(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(12.))
        .text_color(theme::muted())
        .child(text.into())
}

/// The cells in the colours of their clusters, as large as there is room.
pub(super) fn map_of(shown: &Arc<Preview>) -> impl IntoElement {
    let shown = shown.clone();
    let others = [theme::ink(), theme::border()].map(gpui::Rgba::from);
    let paint = move |place: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let unit = place.size.width / shown.wide as f32;
        // Few cells are drawn larger, or they would hardly be seen.
        let dot = if shown.places.len() < 6000 { 2.4 } else { 1.5 };
        let mut hues: Vec<gpui::Rgba> = shown.clusters.iter().map(Cluster::hue).collect();
        hues.extend(others);
        for (x, y, long, of) in runs(&shown.places, &shown.of, shown.wide) {
            let Some(hue) = hues.get(of as usize) else {
                continue;
            };
            // Counted from the bottom, as a plot is.
            let at = point(unit * x as f32, unit * (shown.high - 1 - y) as f32);
            let dot = size(unit * (long as f32 - 1. + dot), unit * dot);
            window.paint_quad(gpui::fill(Bounds::new(place.origin + at, dot), *hue));
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}

/// The names of the clusters, in the middle of each.
pub(super) fn labels(shown: &Preview) -> Vec<gpui::Div> {
    let mut spots = vec![0; shown.clusters.len()];
    for of in &shown.of {
        if let Some(n) = spots.get_mut(*of as usize) {
            *n += 1;
        }
    }
    let clusters = shown.clusters.iter().zip(spots);
    let there = clusters.filter_map(|(c, spots)| Some((c, spots, c.at?)));
    there
        .map(|(cluster, spots, (x, y))| {
            // A box of no size there, whose middle is what is written.
            div()
                .absolute()
                .left(relative(x / shown.wide as f32))
                .top(relative(1. - (y + 1.) / shown.high as f32))
                .w(px(0.))
                .h(px(0.))
                // Over the middle of a small one it would hide it.
                .when(spots < 40, |d| d.mt(px(-14.)))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex_none()
                        .px(px(5.))
                        .rounded(px(8.))
                        .bg(theme::page().opacity(0.86))
                        .whitespace_nowrap()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::ink())
                        .child(clip(cluster.label(), 16)),
                )
        })
        .collect()
}

/// A cluster, its cells, and how much of it was found again if that is known. All rows leave the
/// same room for names, so their bars can be compared.
fn row(cluster: &Cluster, named: bool, firm: Option<(f64, f64)>) -> impl IntoElement {
    let bar = firm.map(|(middle, worst)| {
        let (word, color) = match middle {
            m if m >= FIRM => ("firm", theme::ink()),
            m if m >= MOSTLY => ("mostly", theme::ink()),
            _ => ("loose", theme::danger()),
        };
        let bar = div()
            .relative()
            .flex_1()
            .h(px(5.))
            .rounded(px(2.5))
            .bg(theme::sunken())
            .child(
                div()
                    .h_full()
                    .w(relative(middle as f32))
                    .rounded(px(2.5))
                    .bg(color),
            )
            .child(
                div()
                    .absolute()
                    .top(px(-3.))
                    .left(relative(worst as f32))
                    .ml(px(-1.))
                    .w(px(2.))
                    .h(px(11.))
                    .bg(theme::danger()),
            );
        div()
            .flex_1()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(bar)
            .child(
                div()
                    .w(px(40.))
                    .text_size(px(11.))
                    .text_color(if word == "loose" {
                        color
                    } else {
                        theme::muted()
                    })
                    .child(word),
            )
    });
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .py(px(4.5))
        .border_t_1()
        .border_color(theme::border())
        .child(
            div()
                .flex_none()
                .size(px(9.))
                .rounded_full()
                .bg(cluster.hue()),
        )
        .child(
            div()
                .when_else(
                    bar.is_some(),
                    |d| d.w(px(if named { 110. } else { 24. })),
                    |d| d.flex_1(),
                )
                .text_size(px(12.))
                .text_color(theme::ink())
                .whitespace_nowrap()
                .child(clip(cluster.label(), 17)),
        )
        .child(
            div()
                .w(px(46.))
                .flex()
                .justify_end()
                .font_family(theme::MONO)
                .text_size(px(11.))
                .text_color(theme::muted())
                .child(thousands(cluster.cells)),
        )
        .children(bar)
}

/// What to make of it: which clusters are one with other settings, and what is not said by it.
fn verdict(shown: &Preview, again: &[Again]) -> impl IntoElement {
    let called = |name: &String| {
        let cluster = shown.clusters.iter().find(|c| c.name == *name);
        cluster.map_or(name.clone(), |c| c.label().to_string())
    };
    // Those that are one, each with the settings that made them so.
    let mut joined: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    for tried in again {
        for names in &tried.joined {
            let names: Vec<String> = names.iter().map(called).collect();
            match joined.iter_mut().find(|j| j.0 == names) {
                Some((_, with)) => with.push(tried.name.clone()),
                None => joined.push((names, vec![tried.name.clone()])),
            }
        }
    }
    // The most often first. More than a few say no more.
    joined.sort_by_key(|j| std::cmp::Reverse(j.1.len()));
    let lines = joined.into_iter().take(3).map(|(names, with)| {
        format!(
            "{} are one with {}.",
            listed(&names, "and"),
            listed(&with, "or")
        )
    });
    let last = "Look at the markers of such clusters, and of loose ones, before you name them. A \
                firm cluster is found either way, which does not say that it is a cell type.";
    div()
        .mt(px(12.))
        .p(px(10.))
        .rounded(px(7.))
        .bg(theme::sunken())
        .flex()
        .flex_col()
        .gap(px(4.))
        .text_size(px(11.5))
        .text_color(theme::text())
        .children(lines.chain(std::iter::once(last.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_resolution_in_use_is_among_those_shown() {
        assert_eq!(resolutions(1.), RESOLUTIONS);
        assert_eq!(resolutions(0.8), [0.4, 0.8, 1.0, 1.4, 2.0]);
        assert_eq!(resolutions(3.), [0.4, 0.7, 1.0, 1.4, 3.0]);
        assert_eq!(resolutions(0.1), [0.1, 0.7, 1.0, 1.4, 2.0]);
    }

    #[test]
    fn a_cluster_is_as_firm_as_in_the_middle_of_what_was_tried() {
        let tried = |kept: Option<f64>| Again {
            of: 4,
            name: "30 neighbours".into(),
            kept: kept.map(|k| ("0".to_string(), k)).into_iter().collect(),
            joined: Vec::new(),
        };
        // One with which none could be found says nothing of it.
        let again = [
            tried(Some(0.9)),
            tried(None),
            tried(Some(0.2)),
            tried(Some(0.8)),
        ];
        assert_eq!(firmness("0", &again), Some((0.8, 0.2)));
        assert_eq!(firmness("0", &again[..3]), Some((0.55, 0.2)));
        assert_eq!(firmness("1", &again), None);
    }

    #[test]
    fn names_are_listed_as_they_are_said() {
        let names = ["0", "1", "4"].map(String::from);
        assert_eq!(listed(&names, "and"), "0, 1 and 4");
        assert_eq!(listed(&names[..2], "or"), "0 or 1");
        assert_eq!(listed(&names[..1], "and"), "0");
    }
}
