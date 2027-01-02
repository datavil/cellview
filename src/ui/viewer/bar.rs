//! What is around the plot: the bar under it, and in the analysis a strip of icons at each side of it.
//!
//! The bar is about the plot shown, and stays on one row: where it has too little room it leaves out what
//! is chosen, which the menus have. The strips have the plots the analysis is judged by, at the left, and
//! the pages about the analysis, at the right. Each has a column of its own, so it covers nothing.

use super::behind::Page;
use super::grid::{map_icon, JUDGED_BY, LIES, MAKES};
use super::*;

/// How much of itself the bar has room for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Fit {
    Whole,
    /// Without what is chosen.
    Names,
}

/// How wide the column of a strip is.
pub(super) const STRIP: f32 = 46.;

/// A pill with a menu: what it is for, and what is chosen.
pub(super) struct Words {
    pub which: Dropdown,
    pub what: String,
    now: Option<String>,
}

impl Words {
    pub(super) fn full(&self) -> String {
        match &self.now {
            Some(now) => format!("{}: {now}", self.what),
            None => self.what.clone(),
        }
    }
}

/// A plot of the analysis.
struct Plot {
    view: View,
    map: Option<String>,
    icon: &'static str,
    name: String,
    says: &'static str,
    /// Why it is not to be had.
    why: Option<&'static str>,
    /// Whether it is made only once it is opened.
    to_make: bool,
}

impl Plot {
    fn id(&self) -> String {
        match &self.map {
            Some(map) => format!("view-{map}"),
            None => format!("view-{}", self.view.key()),
        }
    }
}

/// As wide as a pill with this in it is.
fn pill_width(text: &str, cx: &App) -> f32 {
    let system = cx.text_system();
    let font = system.resolve_font(&gpui::font(theme::SANS));
    let of = |c| system.advance(font, px(11.), c).map(|s| f32::from(s.width));
    // Its sides, and the gap to the next.
    22. + text.chars().map(|c| of(c).unwrap_or(11.)).sum::<f32>()
}

impl Viewer {
    /// The pills for the plot shown that have a menu.
    pub(super) fn bar_words(&self, cx: &App) -> Vec<Words> {
        let mut out = Vec::new();
        let mut add = |which, what: &str, now: Option<String>| {
            let what = what.to_string();
            out.push(Words { which, what, now });
        };
        if self.view == View::Embedding {
            add(Dropdown::By, "Colour", Some(self.colored_by()));
        }
        if self.view.takes_group() {
            let now = self.grouping.as_deref().unwrap_or_default();
            add(Dropdown::GroupBy, "Groups", Some(clip(now, 24)));
        }
        if matches!(self.view, View::Volcano | View::Conditions) {
            let what = if self.view == View::Volcano {
                "Compare"
            } else {
                "Cells of"
            };
            let now = self.chosen.as_deref().unwrap_or_default();
            add(Dropdown::Chosen, what, Some(clip(now, 20)));
        }
        if self.view == View::Volcano && self.groups.len() > 1 {
            let now = self.against.as_deref().unwrap_or("the rest");
            add(Dropdown::Against, "Against", Some(clip(now, 20)));
        }
        let (groups, numbers) = self.colors();
        if groups || numbers {
            let what = match self.chosen_panel() {
                Some(i) => format!("Palette of {}", self.letter_of(i)),
                None => "Palette".into(),
            };
            let now = (groups != numbers).then(|| self.palette_name(groups, cx));
            add(Dropdown::Palette, &what, now.flatten());
        }
        out
    }

    fn colored_by(&self) -> String {
        self.by.as_ref().map_or("nothing".into(), |by| clip(by, 24))
    }

    fn palette_name(&self, groups: bool, cx: &App) -> Option<String> {
        let palettes = &self.info.as_ref()?.palettes;
        let list = if groups {
            &palettes.groups
        } else {
            &palettes.numbers
        };
        let (key, _) = self.colors_now(groups, cx);
        let found = list.iter().find(|p| p.key == key)?;
        Some(found.name.clone())
    }

    /// How much of the bar there is room for. In the analysis that is the same for all of its plots,
    /// so that nothing moves from one to the next.
    pub(super) fn fit(&self, window: &Window, cx: &App) -> Fit {
        // A page puts the panel at the right away for a while, and the bar stays as it was.
        let list = if theme::sidebar() { SIDEBAR } else { 0. };
        let whole = f32::from(window.viewport_size().width);
        let stage = whole - self.aside() - list - 2. * self.strip();
        // What is left of it beside the bar, and in the bar beside the pills.
        let room = stage - 32. - 8.;
        let width = |text: &str| pill_width(text, cx);
        // A press on a magnified plot goes back, for which there is always room.
        let mut always = width("10.0× · Reset");
        if !theme::sidebar() {
            always += width("Adjust");
        }
        let words = self.bar_words(cx);
        if !self.analysing {
            let layouts = 2. * 34.;
            let all: f32 = words.iter().map(|w| width(&(w.full() + " ▾"))).sum();
            return if all + always + layouts <= room {
                Fit::Whole
            } else {
                Fit::Names
            };
        }
        let names = [true, false].map(|groups| self.palette_name(groups, cx));
        let palette = names.into_iter().flatten();
        let palette = palette.map(|name| width(&format!("Palette: {name} ▾")));
        let palette = palette.fold(width("Palette ▾"), f32::max);
        let by = width(&format!("Colour: {} ▾", self.colored_by()));
        if always + by + palette <= room {
            Fit::Whole
        } else {
            Fit::Names
        }
    }

    /// How wide the strip at each side of the view is. While something runs there is none.
    pub(super) fn strip(&self) -> f32 {
        if self.analysing && self.info.is_some() && self.busy.is_none() {
            STRIP
        } else {
            0.
        }
    }

    /// The plots the analysis is judged by, in their order.
    fn plots_judged(&self, info: &Info) -> Vec<Plot> {
        let views = JUDGED_BY.into_iter().filter(|v| *v != View::Embedding);
        let plots = views.map(|view| Plot {
            view,
            map: None,
            icon: view.key(),
            name: view.label().to_string(),
            says: view.tip(),
            why: self.why_not(view),
            to_make: false,
        });
        let mut maps = Self::maps(info);
        maps.sort_by_key(|(name, _)| !name.contains("pca"));
        let maps = maps.into_iter().map(|(name, there)| {
            let make = Self::is_to_make(info, &name);
            Plot {
                view: View::Embedding,
                icon: map_icon(&name),
                name: embedding_label(&name),
                says: match name.contains("pca") {
                    _ if make => MAKES,
                    _ if is_tissue(&name) => LIES,
                    true => "Main axes of variation",
                    false => "Similar cells close together",
                },
                why: (!there && !make).then_some("Run the analysis first"),
                map: Some(name),
                to_make: make,
            }
        });
        plots.chain(maps).collect()
    }

    fn is_shown(&self, plot: &Plot) -> bool {
        self.page().is_none()
            && self.view == plot.view
            && (plot.map.is_none() || self.embedding == plot.map)
    }

    fn show_judged(&mut self, view: View, map: Option<String>, cx: &mut Context<Self>) {
        match map {
            Some(_) => self.pick(view, map, false, cx),
            None => self.show(view, cx),
        }
    }

    /// The plots the analysis is judged by, at the left of the view.
    pub(super) fn plots(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let plots = self.plots_judged(self.info.as_ref()?);
        let icons = plots.into_iter().map(|plot| {
            let shown = self.is_shown(&plot);
            let says = plot.why.unwrap_or(plot.says);
            let button = press(
                plot.id(),
                plot.icon,
                shown,
                plot.why.is_some(),
                plot.to_make,
            );
            button
                .tooltip(named_tip(plot.name, says))
                // Pressing one that is not to be had says why.
                .when(plot.why.is_none() || plot.map.is_none(), |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.show_judged(plot.view, plot.map.clone(), cx)
                    }))
                })
                .into_any_element()
        });
        Some(self.upright("plots", icons.collect()))
    }

    /// The pages about the analysis, at the right of the view. One that is not there yet has its
    /// place, so that the others keep theirs.
    pub(super) fn report(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let icons = Page::REPORT.into_iter().map(|page| {
            let there = self.has_page(page);
            let id = format!("view-{}", page.key());
            let shown = self.page() == Some(page);
            let says = if there { page.about() } else { page.lacks() };
            press(id, page.key(), shown, !there, false)
                .tooltip(named_tip(page.label(), says))
                .when(there, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.finish_editing(cx);
                        this.open = None;
                        this.reading = Some(page);
                        cx.notify();
                    }))
                })
                .into_any_element()
        });
        self.upright("report", icons.collect())
    }

    /// Icons under each other on a card like that of the bar, in a column beside the view.
    fn upright(&self, name: &'static str, icons: Vec<gpui::AnyElement>) -> gpui::AnyElement {
        // A page that is read lies on something darker than the plots do.
        let behind = match self.page() {
            Some(page) if !page.is_in_panel() => theme::bar(),
            _ => theme::page(),
        };
        div()
            .flex_none()
            .w(px(STRIP))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(ABOVE))
            .pb(px(10.))
            .bg(behind)
            .child(
                group(Vec::new())
                    .id(name)
                    .debug_selector(move || name.into())
                    .flex_col()
                    .flex_nowrap()
                    .justify_start()
                    // More maps than there is room for are scrolled to.
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(icons),
            )
            .into_any_element()
    }
}

/// An icon of a strip: of what is `shown` now, is not to be had (`off`), or is there only once it is pressed
/// (`to_make`).
fn press(
    id: String,
    icon: &'static str,
    shown: bool,
    off: bool,
    to_make: bool,
) -> gpui::Stateful<gpui::Div> {
    let color = match shown {
        true => theme::on_ink(),
        false if off || to_make => theme::faint(),
        false => theme::muted(),
    };
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id)
        .flex_none()
        .px(px(6.))
        .py(px(5.))
        .rounded(px(5.))
        .when(shown, |d| d.bg(theme::ink()))
        .when(!shown && !off, |d| {
            d.cursor_pointer().hover(|s| s.bg(theme::sunken()))
        })
        .when(off, |d| d.opacity(0.6))
        .child(crate::icons::icon(icon, 16., color))
}
