//! The pages of a plot: a map has one for each thing it was coloured by, and a volcano plot
//! one for each group, as that of two conditions has. A dot stands for each in the bar under
//! the plot, between arrows to turn them.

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

    /// The arrows and dots, which stand in the bar before the name of the page shown: a name
    /// is longer or shorter, and must not move the arrow under the pointer.
    pub(super) fn pager(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (pages, at) = self.paged();
        let at = at.filter(|_| pages.len() > 1)?;
        let count = pages.len();
        let dots = pages.iter().enumerate().map(|(i, page)| {
            let name = page.clone();
            div()
                .id(("page", i))
                .debug_selector(move || format!("page-{i}"))
                .group("page")
                .px(px(4.))
                .py(px(8.))
                .cursor_pointer()
                .tooltip(tip(clip(page, 40)))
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
                // As wide for 9 as for 10.
                .min_w(px(52.))
                .text_center()
                .text_size(px(11.))
                .text_color(theme::muted())
                .child(format!("{} of {count}", at + 1))
        } else {
            div().flex().children(dots)
        };
        let back = press("page-back", "‹", "Previous page  ←")
            .on_click(cx.listener(|this, _, _, cx| this.turn_page(-1, cx)));
        let on = press("page-on", "›", "Next page  →")
            .on_click(cx.listener(|this, _, _, cx| this.turn_page(1, cx)));
        let row = div().flex().flex_none().items_center();
        Some(row.child(back).child(middle).child(on).into_any_element())
    }

    /// What takes the page shown out, beside its name. The groups of a volcano plot stay.
    pub(super) fn page_out(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (pages, at) = self.paged();
        at.filter(|_| pages.len() > 1 && self.view == View::Embedding)?;
        let out = press("page-drop", "×", "Remove this page");
        let drop = cx.listener(|this, _, _, cx| {
            this.drop_page(cx);
            cx.notify();
        });
        Some(out.on_click(drop).into_any_element())
    }
}

fn press(id: &'static str, sign: &'static str, says: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .px(px(5.))
        .rounded(px(5.))
        .text_size(px(15.))
        .line_height(px(22.))
        .text_color(theme::muted())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
        .tooltip(tip(says))
        .child(sign)
}
