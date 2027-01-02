//! The pieces the window is made of: pills, menus, cards and rows.

use std::time::Duration;

use gpui::{
    deferred, div, prelude::*, px, App, ClipboardItem, Context, MouseButton, MouseDownEvent,
    Render, SharedString, Stateful, Window,
};

use crate::theme;

/// One choice of a row over the view: filled while it is the one in use. As every button, it
/// `says` what it does while the pointer rests on it.
pub fn pill(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    says: impl Into<SharedString>,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(9.))
        .py(px(3.))
        .rounded(px(5.))
        .text_size(px(11.))
        .whitespace_nowrap()
        .cursor_pointer()
        .when(active, |d| d.bg(theme::ink()).text_color(theme::on_ink()))
        .when(!active, |d| {
            d.text_color(theme::muted())
                .hover(|s| s.bg(theme::sunken()).text_color(theme::text()))
        })
        .tooltip(tip(says.into()))
        .child(label.into())
}

/// A row of pills on a card of its own.
pub fn group(children: Vec<gpui::AnyElement>) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .justify_center()
        .max_w_full()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(8.))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::border())
        .shadow_sm()
        .children(children)
}

/// What is said of a button while the pointer rests on it: a phrase on one line, to be read
/// at a glance, under the name of what has only a picture.
struct Tip {
    name: Option<SharedString>,
    text: SharedString,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let name = self.name.clone();
        div()
            .debug_selector(|| "tip".into())
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(theme::ink())
            .shadow_md()
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(theme::on_ink())
            .whitespace_nowrap()
            .children(name.map(|name| div().font_weight(gpui::FontWeight::SEMIBOLD).child(name)))
            .child(self.text.clone())
    }
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    said(None, text.into())
}

/// The tip of a button that is only a picture.
pub fn named_tip(
    name: impl Into<SharedString>,
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    said(Some(name.into()), text.into())
}

fn said(
    name: Option<SharedString>,
    text: SharedString,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    // Longer ones are not read. Every button drawn in a test comes by here. The place of a
    // file is as long as it is.
    #[cfg(test)]
    assert!(
        text.chars().count() <= 44 || text.starts_with('/'),
        "too long for a tip: {text}"
    );
    move |_, cx| {
        let (name, text) = (name.clone(), text.clone());
        cx.new(|_| Tip { name, text }).into()
    }
}

/// A menu title in the top bar. Filled while its menu is open.
pub fn tab(
    id: &'static str,
    text: &'static str,
    open: bool,
    says: &'static str,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || format!("menu-{id}"))
        .on_mouse_down(MouseButton::Left, swallow)
        .px(px(6.5))
        .py(px(3.))
        .rounded(px(5.))
        .text_size(px(11.5))
        .cursor_pointer()
        .when(open, |d| d.bg(theme::sunken()).text_color(theme::ink()))
        // Its menu would be under what is said of it.
        .when(!open, |d| {
            d.tooltip(tip(says))
                .text_color(theme::muted())
                .hover(|s| s.bg(theme::sunken()).text_color(theme::text()))
        })
        .child(text)
}

/// The card a menu is drawn on, hanging under its title.
pub fn menu(width: f32) -> gpui::Div {
    div()
        .absolute()
        .top(px(24.))
        .left(px(-3.))
        .w(px(width))
        .p(px(3.))
        .rounded(px(8.))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::border())
        .shadow_md()
        .flex()
        .flex_col()
        .gap(px(1.))
        // What is under it hears nothing of the pointer: the wheel would magnify the plot.
        .occlude()
        .on_mouse_down(MouseButton::Left, swallow)
}

/// A menu card hung from the button it belongs to, just under it or, `up`, just over
/// it; moved along to stay inside the window where it would run past an edge.
pub fn hang(list: impl IntoElement, up: bool) -> impl IntoElement {
    let (corner, below) = if up {
        (gpui::Corner::BottomLeft, px(-4.))
    } else {
        (gpui::Corner::TopLeft, px(28.))
    };
    // Held at the button's top-left corner, the point it is measured from.
    div().absolute().top_0().left_0().child(
        deferred(
            gpui::anchored()
                .anchor(corner)
                .offset(gpui::point(px(-3.), below))
                .snap_to_window_with_margin(px(8.))
                .child(list),
        )
        .with_priority(2),
    )
}

/// Keep a press on a floating card to itself. A menu hangs out over the view, which
/// closes menus on mouse down; without this the menu would be gone before the click on
/// its item finished.
pub fn swallow(_: &MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// One line of a menu: a name, a tick when it is the one in use.
pub fn item(
    id: impl Into<gpui::ElementId>,
    text: impl Into<SharedString>,
    chosen: bool,
) -> Stateful<gpui::Div> {
    let id = id.into();
    let selector = id.to_string();
    div()
        .id(id)
        .debug_selector(move || selector)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|s| s.bg(theme::sunken()))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(if chosen { theme::ink() } else { theme::text() })
                .child(text.into()),
        )
        .when(chosen, |d| {
            d.child(
                div()
                    .text_size(px(10.))
                    .text_color(theme::muted())
                    .child("✓"),
            )
        })
}

/// What a menu item's shortcut is, at its right.
pub fn keys(text: &str) -> impl IntoElement {
    div()
        .flex_none()
        .text_size(px(10.5))
        .text_color(theme::faint())
        .child(theme::keys(text))
}

/// The hairline between groups of menu items.
pub fn divide() -> impl IntoElement {
    div().flex_none().my(px(3.)).h(px(1.)).bg(theme::border())
}

/// A switch, on or off.
pub fn toggle(on: bool) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .w(px(26.))
        .h(px(15.))
        .p(px(2.))
        .rounded_full()
        .bg(if on { theme::ink() } else { theme::border() })
        .when(on, |d| d.justify_end())
        .child(div().size(px(11.)).rounded_full().bg(theme::surface()))
}

/// A few colours in a row, to show a palette by.
pub fn swatch(colors: &[String]) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .rounded(px(3.))
        .overflow_hidden()
        .children(colors.iter().map(|c| {
            let color = gpui::Rgba::try_from(c.as_str()).unwrap_or(gpui::rgb(0x999999));
            div().w(px(9.)).h(px(11.)).bg(color)
        }))
}

/// The heading of a group of menu items.
pub fn heading(text: &str) -> impl IntoElement {
    div()
        .px(px(8.))
        .pt(px(4.))
        .pb(px(2.))
        .child(label(spaced(text)))
}

pub fn label(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .text_size(px(9.5))
        .text_color(theme::faint())
        .child(text.into())
}

/// The button of the thing most likely wanted next.
pub fn primary(
    id: &'static str,
    text: impl Into<SharedString>,
    says: impl Into<SharedString>,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .px(px(12.))
        .py(px(5.))
        .rounded(px(6.))
        .text_size(px(11.5))
        .bg(theme::ink())
        .text_color(theme::on_ink())
        .cursor_pointer()
        .hover(|s| s.opacity(0.86))
        .tooltip(tip(says.into()))
        .child(text.into())
}

/// An action beside the primary one: same size, outlined rather than filled.
pub fn secondary(
    id: &'static str,
    text: impl Into<SharedString>,
    says: impl Into<SharedString>,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .px(px(11.))
        .py(px(4.))
        .rounded(px(6.))
        .text_size(px(11.5))
        .border_1()
        .border_color(theme::border())
        .text_color(theme::muted())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sunken()).text_color(theme::text()))
        .tooltip(tip(says.into()))
        .child(text.into())
}

/// What went wrong, with a button that copies all of it. Every error is shown by this.
pub fn trouble(why: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(10.5))
        .text_color(theme::danger())
        .child(Trouble(why.into()))
}

#[derive(IntoElement)]
struct Trouble(SharedString);

impl RenderOnce for Trouble {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = SharedString::from(format!("copy-{}", self.0));
        // Whether it was copied just now.
        let copied = window.use_keyed_state(id.clone(), cx, |_, _| false);
        let done = *copied.read(cx);
        let why = self.0.to_string();
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .child(div().min_w_0().child(self.0))
            .child(
                div()
                    .id(id)
                    .debug_selector(move || if done { "copied" } else { "copy-error" }.into())
                    .flex_none()
                    .text_color(theme::muted())
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme::ink()))
                    .tooltip(tip("Copy the error"))
                    .on_mouse_down(MouseButton::Left, swallow)
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(why.clone()));
                        copied.update(cx, |copied, cx| {
                            *copied = true;
                            cx.notify();
                            cx.spawn(async move |this, cx| {
                                cx.background_executor().timer(Duration::from_secs(2)).await;
                                let _ = this.update(cx, |copied, cx| {
                                    *copied = false;
                                    cx.notify();
                                });
                            })
                            .detach();
                        });
                    })
                    .child(if done { "Copied" } else { "Copy" }),
            )
    }
}

/// A gene, to press.
pub fn chip(id: impl Into<gpui::ElementId>, text: String, active: bool) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(6.))
        .py(px(1.5))
        .rounded(px(4.))
        .font_family(theme::MONO)
        .text_size(px(10.))
        .whitespace_nowrap()
        .cursor_pointer()
        .when(active, |d| d.bg(theme::ink()).text_color(theme::on_ink()))
        .when(!active, |d| {
            d.bg(theme::sunken())
                .text_color(theme::text())
                .hover(|s| s.bg(theme::border()).text_color(theme::ink()))
        })
        .child(text)
}

/// A card for what belongs together.
pub fn card() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .p(px(12.))
        .rounded(px(10.))
        .bg(theme::paper())
        .border_1()
        .border_color(theme::border())
}

/// gpui has no letter spacing, so the small capitals are spaced by hand.
pub fn spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for (i, c) in text.chars().enumerate() {
        if i > 0 {
            out.push('\u{2009}');
        }
        out.push(c);
    }
    out
}

/// Text cut to a number of characters with an ellipsis. gpui measures a line that does
/// not wrap once, at its full width, so its own ellipsis never appears in a flexible
/// row; this does it by count.
pub fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}
