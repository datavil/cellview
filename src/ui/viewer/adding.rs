//! The bar that adds to a plot what ggrust and Cellestial have for it: layers, scales, themes and
//! the like, found by name or by what they do. What there is, the engine says.

use super::*;
use crate::data::Addition;
use gpui::ScrollHandle;

/// The heading over those worth a look for the plot shown.
const FIRST: &str = "For this plot";

pub(super) struct Adding {
    input: Entity<TextInput>,
    _input: Subscription,
    all: Arc<Vec<Addition>>,
    /// Those listed, each under its heading.
    hits: Vec<(SharedString, usize)>,
    highlight: usize,
    scroll: ScrollHandle,
    /// The one whose value is being written.
    writing: bool,
    error: Option<SharedString>,
}

impl Adding {
    pub(super) fn focused(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }
}

/// How well something is called what was typed: less is better. Every word has to be in it.
fn fit(one: &Addition, text: &str) -> Option<usize> {
    let name = one.name.to_lowercase();
    let mut names = one.also.iter().map(|n| n.to_lowercase());
    let about = one.about.to_lowercase();
    let whole = text.replace(' ', "_");
    let words: Vec<&str> = text.split_whitespace().collect();
    let called = |word: &str| name.contains(word) || one.also.iter().any(|n| n.contains(word));
    if name == whole || names.any(|n| n == whole) {
        Some(0)
    } else if name.split('_').skip(1).collect::<Vec<_>>().join("_") == whole {
        Some(1)
    } else if words.iter().all(|w| called(w)) {
        // The shorter name has less in it that was not asked for.
        Some(2 + name.len())
    } else if words.iter().all(|w| called(w) || about.contains(w)) {
        Some(200)
    } else {
        None
    }
}

/// What to list for a text, by kind, the kind with the best first.
fn found(all: &[Addition], text: &str) -> Vec<(SharedString, usize)> {
    let text = text.trim().to_lowercase();
    let text = text.trim_end_matches(['(', ')']);
    let each = all.iter().enumerate();
    if text.is_empty() {
        let first = each.clone().filter(|(_, one)| one.first);
        let first = first.map(|(i, _)| (FIRST.into(), i));
        return first
            .chain(each.map(|(i, one)| (one.kind.clone().into(), i)))
            .collect();
    }
    let mut hits: Vec<(usize, usize)> = each
        .filter_map(|(i, one)| Some((fit(one, text)?, i)))
        .collect();
    hits.sort();
    let mut kinds: Vec<&String> = Vec::new();
    for (_, i) in &hits {
        if !kinds.contains(&&all[*i].kind) {
            kinds.push(&all[*i].kind);
        }
    }
    let of = |kind: &String| {
        let of_kind = hits.iter().filter(|(_, i)| all[*i].kind == *kind);
        let named = of_kind.map(|(_, i)| (SharedString::from(kind.clone()), *i));
        named.collect::<Vec<_>>()
    };
    kinds.into_iter().flat_map(of).collect()
}

impl Viewer {
    /// The option that holds what is added to the plot shown, or to the chosen one of a grid.
    pub(super) fn layers_option(&self) -> Option<Opt> {
        let (_, sections) = self.options.as_ref().filter(|(v, _)| *v == self.view)?;
        let sections = match self.chosen_panel() {
            Some(i) => self.panel_options.get(i)?,
            None => sections,
        };
        let mut options = sections.iter().flat_map(|s| &s.options);
        options.find(|o| o.key == "layers").cloned()
    }

    pub fn start_adding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.adding.take().is_some() || !self.is_ready() || self.page().is_some() {
            return cx.notify();
        }
        if self.layers_option().is_none() {
            if self.view == View::Grid {
                self.error =
                    Some("Choose one of the plots of the grid first, to add to it.".into());
            }
            return cx.notify();
        }
        self.finish_editing(cx);
        (self.open, self.hover) = (None, None);
        let input = cx.new(|cx| TextInput::new("Add a layer, a scale, a theme…", cx));
        let _input = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Changed => this.list_additions(cx),
            InputEvent::Submit => this.submit_addition(window, cx),
            InputEvent::Cancel => this.stop_adding(window, cx),
            InputEvent::Up => this.step_addition(-1, cx),
            InputEvent::Down => this.step_addition(1, cx),
        });
        window.focus(&input.read(cx).focus_handle(cx));
        self.adding = Some(Adding {
            input,
            _input,
            all: Arc::default(),
            hits: Vec::new(),
            highlight: 0,
            scroll: ScrollHandle::new(),
            writing: false,
            error: None,
        });
        let spec = match self.chosen_panel() {
            Some(i) => self.grid_specs(cx).swap_remove(i),
            None => self.spec(600., 400., 1., cx),
        };
        self.ask_soon(
            "additions",
            json!({ "spec": spec }),
            cx,
            |this, value, cx| {
                let Some(adding) = &mut this.adding else {
                    return;
                };
                match value.map(|mut v| serde_json::from_value(v["additions"].take())) {
                    Ok(Ok(all)) => adding.all = Arc::new(all),
                    Ok(Err(e)) => {
                        adding.error =
                            Some(format!("The engine said something unexpected: {e}").into())
                    }
                    Err(f) => adding.error = Some(f.error.into()),
                }
                this.list_additions(cx);
            },
        );
        cx.notify();
    }

    /// Back from the value to the list, and from the list to the plot.
    fn stop_adding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.adding {
            Some(adding) if adding.writing => {
                adding.writing = false;
                let input = adding.input.clone();
                input.update(cx, |input, cx| input.set_text("", cx));
            }
            _ => {
                self.adding = None;
                window.focus(&self.focus);
            }
        }
        cx.notify();
    }

    fn list_additions(&mut self, cx: &mut Context<Self>) {
        if let Some(adding) = self.adding.as_mut().filter(|a| !a.writing) {
            adding.hits = found(&adding.all, adding.input.read(cx).text());
            adding.highlight = 0;
            adding.scroll.scroll_to_item(0);
        }
        cx.notify();
    }

    /// Types in the bar for a screenshot, once the engine has said what there is.
    #[cfg(debug_assertions)]
    pub(super) fn type_addition(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(adding) = &self.adding {
            adding
                .input
                .update(cx, |input, cx| input.set_text(text, cx));
        }
    }

    fn step_addition(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(adding) = self.adding.as_mut().filter(|a| !a.hits.is_empty()) {
            let n = adding.hits.len() as isize;
            adding.highlight = (adding.highlight as isize + by).rem_euclid(n) as usize;
            adding.scroll.scroll_to_item(adding.highlight);
            cx.notify();
        }
    }

    pub(super) fn submit_addition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(adding) = &self.adding else { return };
        if adding.writing {
            let code = adding.input.read(cx).text().trim().to_string();
            if !code.is_empty() {
                self.add_to_plot(code, window, cx);
            }
        } else {
            self.choose_addition(adding.highlight, window, cx);
        }
    }

    /// Adds one of those listed, once its value is written if it has one.
    fn choose_addition(&mut self, hit: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(adding) = &mut self.adding else {
            return;
        };
        let Some((_, i)) = adding.hits.get(hit) else {
            return;
        };
        let one = adding.all[*i].clone();
        let code = format!("{}{}{}", one.before, one.value, one.after);
        if one.value.is_empty() {
            return self.add_to_plot(code, window, cx);
        }
        adding.writing = true;
        let chosen = one.before.len()..one.before.len() + one.value.len();
        adding.input.update(cx, |input, cx| {
            input.set_text(code, cx);
            input.select(chosen, cx);
        });
        window.focus(&adding.input.read(cx).focus_handle(cx));
        cx.notify();
    }

    fn add_to_plot(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        self.adding = None;
        window.focus(&self.focus);
        if let Some(option) = self.layers_option() {
            let code = match self.tuned(&option).as_str() {
                Some(there) => format!("{there} + {code}"),
                None => code,
            };
            self.tune(&option, json!(code), cx);
            self.shelf = Shelf::Code;
            // What was added is listed in the panel, and what is wrong with it said.
            if !theme::sidebar() {
                window.dispatch_action(Box::new(crate::ui::workspace::AdjustPlot), cx);
            }
        }
        cx.notify();
    }

    /// What was added to the plot, each with a button that takes it away.
    pub(super) fn added(&self, o: &Opt, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let pieces = o.pieces.get(self.tuned(o).as_str()?)?;
        let rows = pieces.iter().enumerate().map(|(i, piece)| {
            let (option, mut left) = (o.clone(), pieces.clone());
            left.remove(i);
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(6.))
                .py(px(1.5))
                .rounded(px(4.))
                .bg(theme::sunken())
                .font_family(theme::MONO)
                .text_size(px(10.))
                .text_color(theme::text())
                .child(clip(piece, 38))
                .child(
                    div()
                        .id(("take-away", i))
                        .debug_selector(move || format!("take-away-{i}"))
                        .px(px(3.))
                        .text_color(theme::faint())
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme::ink()))
                        .child("×")
                        .tooltip(tip("Remove this layer"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let left = match left.is_empty() {
                                true => Value::Null,
                                false => json!(left.join(" + ")),
                            };
                            this.editing = None;
                            this.tune(&option, left, cx)
                        })),
                )
        });
        Some(div().flex().flex_col().gap(px(3.)).children(rows))
    }

    pub(super) fn adding_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let adding = self.adding.as_ref()?;
        let text = adding.input.read(cx).text().trim().to_string();
        let faint = || {
            div()
                .px(px(10.))
                .py(px(6.))
                .text_size(px(10.5))
                .text_color(theme::faint())
        };
        let mut before: Option<&SharedString> = None;
        let rows = adding.hits.iter().enumerate().map(|(i, (kind, at))| {
            let one = &adding.all[*at];
            let heading = (before != Some(kind)).then(|| kind.clone());
            before = Some(kind);
            let row = div()
                .id(("addition", i))
                .debug_selector(move || format!("addition-{i}"))
                .flex()
                .items_baseline()
                .gap(px(10.))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(i == adding.highlight, |d| d.bg(theme::sunken()))
                .hover(|s| s.bg(theme::sunken()))
                .child(
                    div()
                        .flex_none()
                        .w(px(170.))
                        .overflow_hidden()
                        .font_family(theme::MONO)
                        .text_size(px(11.))
                        .text_color(theme::ink())
                        .child(clip(&one.name, 25)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(11.))
                        .text_color(theme::muted())
                        .child(clip(&one.about, 58)),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.choose_addition(i, window, cx)),
                );
            div()
                .flex_none()
                .children(heading.map(|h| {
                    div()
                        .px(px(10.))
                        .pt(px(8.))
                        .pb(px(3.))
                        .text_size(px(10.))
                        .text_color(theme::faint())
                        .child(h)
                }))
                .child(row)
        });
        let rows: Vec<_> = rows.collect();
        let nothing = rows.is_empty() && !text.is_empty() && !adding.all.is_empty();
        let hint = match (adding.writing, text.is_empty()) {
            (true, _) => "Change what is selected · ↵ to add it · esc to go back",
            (_, true) => "Type a name, or what it does · ↑↓ to choose · ↵ to add",
            _ => "↑↓ to choose · ↵ to add · esc to close",
        };
        let card = div()
            .debug_selector(|| "adding".into())
            .w(px(540.))
            .p(px(6.))
            .rounded(px(11.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .flex()
            .flex_col()
            // The wheel over it is for the list, and not for the plot behind.
            .occlude()
            .on_mouse_down(MouseButton::Left, swallow)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.adding = None;
                cx.notify();
            }))
            .child(
                div()
                    .px(px(10.))
                    .py(px(9.))
                    .text_size(px(14.))
                    .text_color(theme::text())
                    .when(adding.writing, |d| {
                        d.font_family(theme::MONO).text_size(px(12.))
                    })
                    .child(adding.input.clone()),
            )
            .child(divide())
            .when(!adding.writing && !rows.is_empty(), |d| {
                d.child(
                    div()
                        .id("additions")
                        .flex()
                        .flex_col()
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .track_scroll(&adding.scroll)
                        .children(rows),
                )
            })
            .when(nothing && !adding.writing, |d| {
                d.child(faint().child(format!("Nothing is called “{}”", clip(&text, 24))))
            })
            .children(
                adding
                    .error
                    .clone()
                    .map(|why| faint().text_color(theme::danger()).child(why)),
            )
            .child(faint().child(hint));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(card),
        )
    }
}

#[cfg(test)]
impl Viewer {
    /// The names listed in the bar, while it is open.
    pub(super) fn additions(&self) -> Option<Vec<String>> {
        let adding = self.adding.as_ref()?;
        let names = adding.hits.iter().map(|(_, i)| adding.all[*i].name.clone());
        Some(names.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additions_are_found_by_name_and_by_what_they_do() {
        let one = |name: &str, kind: &str, also: &str, about: &str| Addition {
            name: name.into(),
            kind: kind.into(),
            also: also.split_whitespace().map(String::from).collect(),
            about: about.into(),
            ..Default::default()
        };
        let mut all = vec![
            one("geom_hline", "Layers", "", "Horizontal reference lines"),
            one("geom_line", "Layers", "", "Connect observations"),
            one("scale_color_hue", "Scales", "scale_colour_hue", "Hues"),
            one("theme_linedraw", "Themes", "", "A black frame"),
        ];
        all[3].first = true;
        let names = |text: &str| -> Vec<String> {
            let hits = found(&all, text);
            hits.into_iter().map(|(_, i)| all[i].name.clone()).collect()
        };
        assert_eq!(names("line"), ["geom_line", "geom_hline", "theme_linedraw"]);
        assert_eq!(names("horizontal"), ["geom_hline"]);
        assert_eq!(names("colour hue"), ["scale_color_hue"]);
        assert_eq!(names("geom_line()"), ["geom_line"]);
        assert!(names("nothing").is_empty());
        // Before anything is typed, those for the plot come first, and then all.
        assert_eq!(names("")[0], "theme_linedraw");
        assert_eq!(names("").len(), 5);
    }
}
