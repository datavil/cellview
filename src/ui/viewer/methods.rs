//! What the analysis did, in words for the methods of a paper. The engine writes it from what was
//! run, and it is asked for when the page is open, as few look at it.

use super::cells::read;
use super::*;
use crate::data::Methods;

#[derive(Default)]
pub(super) struct Writing {
    /// Beside the data it is about: names and scores change it as an analysis does.
    written: Option<(u64, Result<Arc<Methods>, SharedString>)>,
    asking: bool,
}

impl Viewer {
    /// Asks for the text unless it is there. Called for every frame the page is in.
    pub(super) fn keep_writing(&mut self, cx: &mut Context<Self>) {
        let about = (self.data, self.revision);
        if self.writing.asking || self.methods_now().is_some() {
            return;
        }
        self.writing.asking = true;
        self.ask_soon("methods", json!({}), cx, move |this, value, _| {
            this.writing.asking = false;
            if about == (this.data, this.revision) {
                this.writing.written = Some((about.1, read(value).map(Arc::new)));
            }
        });
    }

    fn methods_now(&self) -> Option<&Result<Arc<Methods>, SharedString>> {
        let written = self.writing.written.as_ref();
        written.filter(|w| w.0 == self.revision).map(|w| &w.1)
    }

    #[cfg(test)]
    pub(super) fn methods_seen(&self) -> Option<String> {
        self.methods_now().map(|written| match written {
            Ok(methods) => methods.text(),
            Err(why) => why.to_string(),
        })
    }

    /// The page, and what there is to copy.
    pub(super) fn methods_page(&self) -> (gpui::AnyElement, Option<String>) {
        let page = div()
            .flex()
            .flex_col()
            // In a row, where its width is settled before the text is measured. Alone, GPUI 0.2.2
            // counts the lines of a wider page, and they run into each other.
            .flex_1()
            .min_w_0()
            .max_w(px(680.))
            .gap(px(12.))
            .text_size(px(13.))
            .line_height(px(21.))
            .text_color(theme::text());
        let row = |page: gpui::Div| div().flex().child(page).into_any_element();
        let small = || {
            div()
                .text_size(px(11.5))
                .line_height(px(17.))
                .text_color(theme::muted())
        };
        let methods = match self.methods_now() {
            None => return (row(page.child(small().child("Writing it"))), None),
            Some(Err(why)) => {
                return (
                    row(page.child(
                        trouble(why.clone())
                            .text_size(px(13.))
                            .text_color(theme::text()),
                    )),
                    None,
                )
            }
            Some(Ok(methods)) => methods,
        };
        let head = |text: &'static str| {
            div()
                .text_size(px(12.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::ink())
                .child(text)
        };
        let changed = self.info.as_ref().is_some_and(|i| i.params != self.params);
        let page = page
            .when(changed, |d| {
                d.child(small().text_color(theme::code_number()).child(
                    "This is about the analysis shown. The settings you changed since are not in it \
                     until you run it again.",
                ))
            })
            .children(
                methods
                    .paragraphs
                    .iter()
                    .map(|text| div().child(text.clone())),
            )
            .child(
                div()
                    .mt(px(8.))
                    .p(px(14.))
                    .rounded(px(8.))
                    .bg(theme::sunken())
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(head("To complete"))
                    .children(methods.left.iter().cloned().map(|line| small().child(line))),
            )
            .child(div().mt(px(8.)).child(head("References")))
            .children(methods.references.iter().cloned().map(|r| small().child(r)));
        (row(page), Some(methods.text()))
    }
}
