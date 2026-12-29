//! What else is said of a cell under the pointer: any column or gene, picked from a list that is
//! searched. The option is their names, with commas between.

use super::*;
use crate::data::to_tell;
use gpui::ScrollHandle;

/// How many genes are listed at a time.
const GENES: usize = 40;

/// The list, while it is open.
pub(super) struct Telling {
    option: Opt,
    input: Entity<TextInput>,
    _typed: Subscription,
    found: Vec<Hit>,
    highlight: usize,
    scroll: ScrollHandle,
}

fn names(value: &Value) -> Vec<String> {
    let names = value.as_str().unwrap_or_default().split(',');
    let names = names.map(|n| n.trim().to_string());
    names.filter(|n| !n.is_empty()).collect()
}

impl Viewer {
    fn start_telling(&mut self, option: Opt, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let input = cx.new(|cx| TextInput::new("Search columns and genes", cx));
        let _typed = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Changed => this.list_told(cx),
            InputEvent::Submit => {
                if let Some(telling) = &this.telling {
                    this.tell(telling.highlight, cx);
                }
            }
            InputEvent::Cancel => this.stop_telling(window, cx),
            InputEvent::Up => this.step_told(-1, cx),
            InputEvent::Down => this.step_told(1, cx),
        });
        window.focus(&input.read(cx).focus_handle(cx));
        self.telling = Some(Telling {
            option,
            input,
            _typed,
            found: Vec::new(),
            highlight: 0,
            scroll: ScrollHandle::new(),
        });
        self.open = Some(Dropdown::Telling);
        self.list_told(cx);
    }

    fn stop_telling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.open, self.telling) = (None, None);
        window.focus(&self.focus);
        cx.notify();
    }

    fn list_told(&mut self, cx: &mut Context<Self>) {
        let (Some(telling), Some(info)) = (&self.telling, &self.info) else {
            return;
        };
        let text = telling.input.read(cx).text().to_string();
        let mut there = names(self.tuned(&telling.option));
        // What the plot says of itself.
        let sections = match (self.chosen_panel(), &self.options) {
            (Some(i), _) => self.panel_options.get(i),
            (None, options) => options.as_ref().map(|(_, sections)| &**sections),
        };
        let options = sections.into_iter().flatten().flat_map(|s| &s.options);
        there.extend(options.filter_map(|o| o.key.strip_prefix("tip:").map(String::from)));
        let found = to_tell(info, &text, &there, GENES);
        if let Some(telling) = &mut self.telling {
            (telling.found, telling.highlight) = (found, 0);
            telling.scroll.scroll_to_item(0);
        }
        cx.notify();
    }

    fn step_told(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(telling) = &mut self.telling else {
            return;
        };
        if !telling.found.is_empty() {
            let now = telling.highlight as isize + by;
            telling.highlight = now.rem_euclid(telling.found.len() as isize) as usize;
            telling.scroll.scroll_to_item(telling.highlight);
            cx.notify();
        }
    }

    /// Adds one of those listed. The list stays, for another.
    fn tell(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(telling) = &self.telling else { return };
        let Some(hit) = telling.found.get(i) else {
            return;
        };
        let (option, input) = (telling.option.clone(), telling.input.clone());
        let mut all = names(self.tuned(&option));
        all.push(hit.name().to_string());
        self.tune(&option, json!(all.join(", ")), cx);
        input.update(cx, |input, cx| input.set_text("", cx));
        self.list_told(cx);
    }

    pub(super) fn names_row(&self, o: &Opt, cx: &mut Context<Self>) -> impl IntoElement {
        let told = names(self.tuned(o));
        let chips = told.iter().enumerate().map(|(i, name)| {
            let (option, mut rest) = (o.clone(), told.clone());
            rest.remove(i);
            chip(("told", i), format!("{}  ×", clip(name, 28)), false)
                .debug_selector(move || format!("told-{i}"))
                .tooltip(tip("Leave out of the tooltip"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let value = match rest.is_empty() {
                        true => option.default.clone(),
                        false => json!(rest.join(", ")),
                    };
                    this.tune(&option, value, cx)
                }))
        });
        let chips: Vec<_> = chips.collect();
        let list = self.telling.as_ref();
        let list = list.filter(|_| self.open == Some(Dropdown::Telling));
        let list = list.map(|telling| hang(self.telling_card(telling, cx), false));
        let (option, open) = (o.clone(), list.is_some());
        let add = div().relative().flex_none().child(
            div()
                .id("tell")
                .debug_selector(|| "tell".into())
                .px(px(6.))
                .py(px(1.5))
                .rounded(px(4.))
                .text_size(px(10.5))
                .text_color(theme::ink())
                .bg(theme::sunken())
                .cursor_pointer()
                .hover(|s| s.bg(theme::border()))
                // It would lie over the list.
                .when(!open, |d| d.tooltip(tip("Add a column or gene")))
                .on_mouse_down(MouseButton::Left, swallow)
                .child("+ Add ▾")
                // A press while it is open has put it away already.
                .on_click(cx.listener(move |this, _, window, cx| {
                    match this.shut.take() == Some(Dropdown::Telling) {
                        true => cx.notify(),
                        false => this.start_telling(option.clone(), window, cx),
                    }
                })),
        );
        let trouble = o.trouble.clone().filter(|_| !told.is_empty());
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(5.))
            .py(px(4.))
            .when(o.under.is_some(), |d| {
                d.ml(px(5.))
                    .pl(px(9.))
                    .border_l_1()
                    .border_color(theme::border())
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.))
                    .text_color(theme::text())
                    .child(div().child(o.label.clone()).when(!told.is_empty(), |d| {
                        d.text_color(theme::ink())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    }))
                    .child(add.children(list)),
            )
            .when(!chips.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap(px(4.)).children(chips))
            })
            .children(trouble.map(|why| {
                div()
                    .debug_selector(|| "trouble-tip_also".into())
                    .text_size(px(10.5))
                    .text_color(theme::danger())
                    .child(why)
            }))
    }

    fn telling_card(&self, telling: &Telling, cx: &mut Context<Self>) -> gpui::Div {
        let rows = telling.found.iter().enumerate().map(|(i, hit)| {
            let kind = match hit {
                Hit::Gene(_) => "gene",
                Hit::Column(_) => "column",
            };
            div()
                .id(("tell", i))
                .debug_selector(move || format!("tell-{i}"))
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .h(px(22.))
                .px(px(8.))
                .rounded(px(5.))
                .text_size(px(11.))
                .text_color(theme::text())
                .cursor_pointer()
                .when(i == telling.highlight, |d| {
                    d.bg(theme::sunken()).text_color(theme::ink())
                })
                .hover(|s| s.bg(theme::sunken()))
                .child(clip(hit.name(), 28))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(10.))
                        .text_color(theme::faint())
                        .child(kind),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.tell(i, cx)))
        });
        let rows: Vec<_> = rows.collect();
        let none = rows.is_empty();
        menu(230.)
            .relative()
            .top_0()
            .left_0()
            .child(
                div()
                    .mb(px(4.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(theme::border())
                    .text_size(px(11.))
                    .child(telling.input.clone()),
            )
            .child(
                div()
                    .id("told-list")
                    .track_scroll(&telling.scroll)
                    .flex()
                    .flex_col()
                    .max_h(px(264.))
                    .overflow_y_scroll()
                    .children(rows)
                    .when(none, |d| {
                        d.child(
                            div()
                                .px(px(8.))
                                .py(px(4.))
                                .text_size(px(11.))
                                .text_color(theme::faint())
                                .child("Nothing by that name"),
                        )
                    }),
            )
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.shut = Some(Dropdown::Telling);
                this.stop_telling(window, cx)
            }))
    }

    /// What is listed, and what is said beside what the plot says.
    #[cfg(test)]
    pub(super) fn telling_seen(&self) -> (Vec<String>, Vec<String>) {
        let found = self.telling.iter().flat_map(|t| &t.found);
        let option = self.option("tip_also");
        (
            found.map(|h| h.name().to_string()).collect(),
            option.map_or(Vec::new(), |o| names(self.tuned(o))),
        )
    }
}
