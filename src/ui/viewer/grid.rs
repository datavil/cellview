//! The tabs over the view: the plots there are, by what they are for.

use super::*;

impl Viewer {
    /// The tabs over the view: the kinds of plots, and under them the plots of the kind.
    /// Those drawn of these data before are bold, and the rest are pale.
    pub(super) fn shelves(&self, info: &Info, cx: &mut Context<Self>) -> impl IntoElement {
        let kinds = KINDS.iter().map(|(title, _)| title.to_string());
        let tabs = kinds.enumerate().map(|(i, title)| {
            let on = i == self.shelf;
            div()
                .id(("shelf", i))
                .debug_selector(move || format!("shelf-{i}"))
                .flex_none()
                .h_full()
                .px(px(9.))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .text_size(px(11.5))
                .cursor_pointer()
                .border_b_2()
                .when(on, |d| {
                    d.border_color(theme::ink())
                        .text_color(theme::ink())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                })
                .when(!on, |d| {
                    d.border_color(gpui::transparent_black())
                        .text_color(theme::muted())
                        .hover(|s| s.text_color(theme::ink()))
                })
                .child(title)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.finish_editing(cx);
                    this.open = None;
                    this.shelf = i;
                    cx.notify();
                }))
        });
        let tabs: Vec<_> = tabs.collect();
        let plots = self.shelf_plots(info, cx);
        div()
            .flex_none()
            .w_full()
            .h(px(SHELVES))
            .flex()
            .flex_col()
            .bg(theme::surface())
            .border_b_1()
            .border_color(theme::border())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.open = None;
                    this.listing = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("shelves")
                    .flex()
                    .flex_none()
                    .h(px(30.))
                    .px(px(8.))
                    .overflow_x_scroll()
                    .children(tabs),
            )
            .child(
                div()
                    .id("plots")
                    .debug_selector(|| "plots".into())
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(2.))
                    .px(px(9.))
                    .border_t_1()
                    .border_color(theme::border())
                    .overflow_x_scroll()
                    .children(plots),
            )
    }

    /// The embeddings there are, and the two an analysis makes, with whether each is there.
    fn maps(info: &Info) -> Vec<(String, bool)> {
        let mut maps: Vec<(String, bool)> =
            info.embeddings.iter().map(|m| (m.clone(), true)).collect();
        for name in ["X_umap", "X_pca"] {
            if !info.embeddings.iter().any(|m| m == name) {
                maps.push((name.into(), false));
            }
        }
        maps
    }

    fn shelf_plots(&self, info: &Info, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let row = |id: String, name: String, view, embedding: Option<&str>, out| {
            let shown = self.view == view
                && (view != View::Embedding || self.embedding.as_deref() == embedding);
            let standing = match out {
                Some(_) => Standing::Out,
                None if shown => Standing::Shown,
                None if self.drawn.contains(&drawn_key(view, embedding)) => Standing::Drawn,
                None => Standing::New,
            };
            plot_row(SharedString::from(id.clone()), name, standing)
                .debug_selector(move || id)
                .tooltip(tip(out.unwrap_or(view.tip())))
        };
        let mut out: Vec<gpui::AnyElement> = Vec::new();
        if self.shelf == 0 {
            for (name, there) in Self::maps(info) {
                let why = (!there).then_some("Run the analysis first");
                let title = clip(&embedding_label(&name), 22);
                out.push(
                    row(
                        format!("view-{name}"),
                        title,
                        View::Embedding,
                        Some(&name),
                        why,
                    )
                    .when(there, |d| {
                        d.on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.show_embedding(name.clone(), cx)
                            }),
                        )
                    })
                    .into_any_element(),
                );
            }
        }
        out.extend(KINDS[self.shelf].1.iter().map(|&view| {
            let (id, name) = (format!("view-{}", view.key()), view.label().to_string());
            row(id, name, view, None, self.why_not(view))
                .on_click(cx.listener(move |this, _, _, cx| this.show(view, cx)))
                .into_any_element()
        }));
        out
    }
}
