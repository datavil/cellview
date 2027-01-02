//! The bar under the view, which stays on one row. Where it has too little room it leaves out what is
//! chosen, which the menus have, and then the icons of the plots, which become a menu.

use super::grid::{map_icon, JUDGED_BY, LIES, MAKES};
use super::*;

/// How much of itself the bar has room for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Fit {
    Whole,
    /// Without what is chosen.
    Names,
    /// With a menu of the plots too.
    Least,
}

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
        let stage = f32::from(window.viewport_size().width) - self.aside() - list;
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
        let Some(info) = &self.info else {
            return Fit::Whole;
        };
        let icons = 27. * self.plots_judged(info).len() as f32;
        // The line between them too.
        always += icons + width("Report ▾") + 11.;
        let names = [true, false].map(|groups| self.palette_name(groups, cx));
        let palette = names.into_iter().flatten();
        let palette = palette.map(|name| width(&format!("Palette: {name} ▾")));
        let palette = palette.fold(width("Palette ▾"), f32::max);
        let by = width(&format!("Colour: {} ▾", self.colored_by()));
        if always + by + palette <= room {
            Fit::Whole
        } else if always + width("Colour ▾") + width("Palette ▾") <= room {
            Fit::Names
        } else {
            Fit::Least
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

    /// The plots the analysis is judged by: an icon for each, or a menu.
    pub(super) fn plots(&self, info: &Info, fit: Fit, cx: &mut Context<Self>) -> gpui::AnyElement {
        let plots = self.plots_judged(info);
        if fit == Fit::Least {
            let shown = plots.iter().find(|p| self.is_shown(p));
            let name = shown.map_or("Plots".into(), |p| clip(&p.name, 12));
            let says = "Plots of the analysis";
            let name = format!("{name} ▾");
            return self.pill_with_menu(
                Dropdown::Plots,
                "plots-menu",
                name,
                says,
                cx,
                |this, cx| {
                    let line = |plot: Plot| {
                        let id = SharedString::from(plot.id());
                        let line = item(id, plot.name.clone(), this.is_shown(&plot))
                            .child(label(plot.why.unwrap_or(plot.says)));
                        if plot.why.is_some() {
                            return line.opacity(0.6).into_any_element();
                        }
                        line.on_click(cx.listener(move |this, _, _, cx| {
                            this.show_judged(plot.view, plot.map.clone(), cx)
                        }))
                        .into_any_element()
                    };
                    plots.into_iter().map(line).collect()
                },
            );
        }
        let icons = plots.into_iter().map(|plot| {
            let (id, shown) = (plot.id(), self.is_shown(&plot));
            let color = match plot.why {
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
                .when(!shown && plot.why.is_none(), |d| {
                    d.cursor_pointer().hover(|s| s.bg(theme::sunken()))
                })
                .when(plot.why.is_some(), |d| d.opacity(0.6))
                .tooltip(named_tip(plot.name, plot.why.unwrap_or(plot.says)))
                .child(crate::icons::icon(plot.icon, 16., color))
                // Pressing one that is not to be had says why.
                .when(plot.why.is_none() || plot.map.is_none(), |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.show_judged(plot.view, plot.map.clone(), cx)
                    }))
                })
        });
        div()
            .debug_selector(|| "plots".into())
            .flex()
            .flex_wrap()
            .gap(px(1.))
            .children(icons)
            .into_any_element()
    }
}
