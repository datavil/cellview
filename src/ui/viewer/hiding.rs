//! Hiding genes from the plots that choose theirs: those of a kind, or one that is in the plot.

use super::*;

impl Viewer {
    /// What can be hidden in the plot the panel is about.
    fn hiding(&self) -> Option<&Hiding> {
        // While another plot is on its way, this is about the one before.
        self.options.as_ref().filter(|(v, _)| *v == self.view)?;
        let at = match (self.view, self.chosen_panel()) {
            (View::Grid, None) => return None,
            (_, panel) => panel.unwrap_or(0),
        };
        self.picture.as_ref()?.hiding.get(at)?.as_ref()
    }

    fn hide(&mut self, genes: &[String], hide: bool, cx: &mut Context<Self>) {
        self.set.update(cx, |set, cx| set.hide(genes, hide, cx));
    }

    /// The section of the panel: the kinds, then the genes of the plot, then those hidden one by one.
    pub(super) fn hidden_genes(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let hiding = self.hiding()?;
        let all_hidden = |kind: &&GeneKind| kind.genes.iter().all(|g| self.hidden.contains(g));
        let of_kinds: HashSet<&String> = hiding
            .kinds
            .iter()
            .filter(all_hidden)
            .flat_map(|kind| &kind.genes)
            .collect();
        let alone = self.hidden.iter().filter(|g| !of_kinds.contains(g));
        let kinds = hiding.kinds.iter().enumerate().map(|(i, kind)| {
            let (on, genes) = (all_hidden(&kind), kind.genes.clone());
            div()
                .id(("hide-kind", i))
                .debug_selector(move || format!("hide-kind-{i}"))
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(24.))
                .cursor_pointer()
                .text_size(px(11.))
                .text_color(theme::text())
                .tooltip(tip(if on {
                    "Show them again"
                } else {
                    "Leave them out of plots"
                }))
                .child(kind.name.clone())
                .child(
                    div()
                        .flex_1()
                        .text_color(theme::faint())
                        .child(thousands(kind.genes.len())),
                )
                .child(toggle(on))
                .on_click(cx.listener(move |this, _, _, cx| this.hide(&genes, !on, cx)))
        });
        let kinds: Vec<_> = kinds.collect();
        let genes = |genes: Vec<&String>, hide: bool| {
            let chips = genes.into_iter().map(|gene| {
                let (id, pressed) = (if hide { "hide" } else { "unhide" }, gene.clone());
                let selector = format!("{id}-{gene}");
                chip(SharedString::from(selector.clone()), clip(gene, 20), false)
                    .debug_selector(move || selector)
                    .when(!hide, |d| d.line_through().text_color(theme::muted()))
                    .tooltip(tip(if hide {
                        "Hide this gene"
                    } else {
                        "Show it again"
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.hide(std::slice::from_ref(&pressed), hide, cx)
                    }))
            });
            let chips: Vec<_> = chips.collect();
            div()
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .pb(px(6.))
                .children(chips)
        };
        let drawn = genes(hiding.drawn.iter().collect(), true);
        let alone: Vec<&String> = alone.collect();
        let hidden = (!alone.is_empty()).then(|| {
            let chips = genes(alone, false);
            div()
                .child(label("Hidden one by one"))
                .child(chips.pt(px(3.)))
        });
        Some(
            div()
                .debug_selector(|| "hidden-genes".into())
                .flex()
                .flex_col()
                .child(
                    div()
                        .pb(px(2.))
                        .text_size(px(10.))
                        .text_color(theme::muted())
                        .child("Hidden genes"),
                )
                .children(kinds)
                .when(!hiding.drawn.is_empty(), |d| {
                    d.child(div().pt(px(6.)).child(label("Press a gene to hide it")))
                        .child(drawn.pt(px(3.)))
                })
                .children(hidden)
                .into_any_element(),
        )
    }

    /// Said over a plot that would have other genes if none were hidden.
    pub(super) fn says_hidden(&self) -> Option<String> {
        let plots = self.picture.as_ref().filter(|_| !self.is_empty())?;
        let plots = plots.hiding.iter().flatten();
        let left: HashSet<&String> = plots.flat_map(|h| &h.left).collect();
        match left.len() {
            0 => None,
            1 => Some("1 gene hidden · ".into()),
            n => Some(format!("{n} genes hidden · ")),
        }
    }
}
