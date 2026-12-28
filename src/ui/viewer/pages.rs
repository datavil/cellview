//! The pages of a plot: a map has one for each thing it was coloured by, and a volcano plot
//! one for each group, as that of two conditions has. A dot stands for each under the
//! plot, between arrows to turn them.

use super::*;

/// As many as there is room for a dot each. Of more it is said which one it is.
const DOTS: usize = 12;

impl Viewer {
    /// Remembers what the map is coloured by, after those before it.
    pub(super) fn note_page(&mut self) {
        if self.view != View::Embedding || self.info.is_none() {
            return;
        }
        if let Some(by) = self.by.as_ref().filter(|by| !self.pages.contains(by)) {
            if self.pages.len() == DOTS {
                self.pages.remove(0);
            }
            self.pages.push(by.clone());
        }
    }

    /// The pages of the plot shown, and which of them is.
    fn paged(&self) -> (Vec<String>, Option<usize>) {
        let (pages, now) = match self.view {
            View::Embedding => (self.pages.clone(), &self.by),
            View::Volcano | View::Conditions => {
                let names = self.groups.iter().map(|g| g.name.clone());
                (names.collect(), &self.chosen)
            }
            _ => return (Vec::new(), None),
        };
        let at = pages.iter().position(|p| Some(p) == now.as_ref());
        (pages, at)
    }

    /// Turns so many pages on, from the last to the first again.
    pub(super) fn turn_page(&mut self, by: isize, cx: &mut Context<Self>) {
        let (pages, at) = self.paged();
        if let Some(at) = at.filter(|_| pages.len() > 1) {
            let to = (at as isize + by).rem_euclid(pages.len() as isize);
            self.turn_to(&pages[to as usize], cx);
        }
    }

    fn turn_to(&mut self, page: &str, cx: &mut Context<Self>) {
        if self.view == View::Embedding {
            self.color_by(page.to_string(), cx);
        } else {
            self.compare(page.to_string());
            cx.notify();
        }
    }

    /// Takes the page shown away, and shows the one after it.
    fn drop_page(&mut self, cx: &mut Context<Self>) {
        if let (_, Some(at)) = self.paged() {
            self.turn_page(1, cx);
            self.pages.remove(at);
        }
    }

    pub(super) fn pager(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (pages, at) = self.paged();
        let at = at.filter(|_| pages.len() > 1)?;
        let press = |id: &'static str, sign: &'static str, says: String| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .px(px(7.))
                .rounded(px(5.))
                .text_size(px(15.))
                .line_height(px(18.))
                .text_color(theme::muted())
                .cursor_pointer()
                .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                .tooltip(tip(says))
                .child(sign)
        };
        let count = pages.len();
        let beside = |by: usize| pages[(at + by) % count].clone();
        let dots = pages.iter().enumerate().map(|(i, page)| {
            let name = page.clone();
            div()
                .id(("page", i))
                .debug_selector(move || format!("page-{i}"))
                .group("page")
                .p(px(4.))
                .cursor_pointer()
                .tooltip(tip(page.clone()))
                .child(
                    div()
                        .size(px(7.))
                        .rounded_full()
                        .bg(theme::ink().opacity(if i == at { 1. } else { 0.2 }))
                        .group_hover("page", |s| s.bg(theme::ink().opacity(0.6))),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.turn_to(&name, cx)))
        });
        let middle = if count > DOTS {
            div()
                .px(px(6.))
                .text_size(px(11.))
                .text_color(theme::muted())
                .child(format!("{} of {count}", at + 1))
        } else {
            div().flex().children(dots)
        };
        Some(
            div()
                .flex()
                .items_center()
                .on_mouse_down(MouseButton::Left, swallow)
                .child(
                    press("page-back", "‹", beside(count - 1))
                        .on_click(cx.listener(|this, _, _, cx| this.turn_page(-1, cx))),
                )
                .child(middle)
                .child(
                    press("page-on", "›", beside(1))
                        .on_click(cx.listener(|this, _, _, cx| this.turn_page(1, cx))),
                )
                .when(self.view == View::Embedding, |d| {
                    d.child(
                        press("page-drop", "×", format!("Take {} out", pages[at])).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.drop_page(cx);
                                cx.notify();
                            }),
                        ),
                    )
                }),
        )
    }
}
