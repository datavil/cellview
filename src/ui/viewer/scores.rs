//! Scores of the cells: how much of a set of genes each has, and the phase of the cell cycle it
//! is in. The engine makes columns of them, which every plot takes as it does any other.

use super::*;
use crate::data::Score;

/// What the engine calls the scores of the cell cycle.
const PHASES: &str = "Cell cycle";
/// How many of the genes that are not in the data are named.
const NAMED_MISSING: usize = 6;

/// The genes in a text pasted from a paper, a table or code.
fn genes_in(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || ",;|\"'[]()".contains(c))
        .filter(|gene| !gene.is_empty())
        .map(String::from)
        .collect()
}

impl Viewer {
    /// Scores the cells for the genes typed.
    pub(super) fn score_typed(&mut self, cx: &mut Context<Self>) {
        let genes = genes_in(self.scoring.genes.read(cx).text());
        let name = self.scoring.name.read(cx).text().trim().to_string();
        self.score(name, genes, cx);
    }

    fn score(&mut self, name: String, genes: Vec<String>, cx: &mut Context<Self>) {
        if self.scoring.working {
            return;
        }
        let phases = genes.is_empty() && name == PHASES;
        (self.scoring.working, self.scoring.error) = (true, None);
        let with = json!({ "name": name, "genes": genes });
        self.ask_soon("score", with, cx, move |this, value, cx| {
            this.scoring.working = false;
            match value {
                Ok(value) => {
                    let made = value["scored"].as_array().and_then(|c| c.last()?.as_str());
                    let made = made.map(String::from);
                    if let Err(why) = this.set.update(cx, |set, cx| set.named(value, cx)) {
                        this.scoring.error = Some(why.into());
                    }
                    if !phases {
                        for field in [&this.scoring.genes, &this.scoring.name] {
                            field.update(cx, |field, cx| field.set_text("", cx));
                        }
                    }
                    if let Some(column) = made {
                        // Known here only once `follow` has run, and the plot can wait for it.
                        this.follow(cx);
                        this.show_column(column, cx);
                    }
                }
                Err(f) => this.scoring.error = Some(f.error.into()),
            }
            cx.notify();
        });
        cx.notify();
    }

    fn drop_score(&mut self, name: &str, cx: &mut Context<Self>) {
        self.scoring.error = None;
        self.ask_soon(
            "drop_score",
            json!({ "name": name }),
            cx,
            |this, value, cx| {
                let done = value.map_err(|f| f.error);
                let done = done.and_then(|v| this.set.update(cx, |set, cx| set.named(v, cx)));
                this.scoring.error = done.err().map(Into::into);
            },
        );
    }

    pub(super) fn score_part(&self, info: &Arc<Info>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let note = (!info.scores.is_empty()).then(|| info.scores.len().to_string());
        let info = info.clone();
        self.fold(
            Part::Scores,
            "part-scores",
            "Scores",
            note,
            cx,
            move |this, cx| {
                let small = || div().text_size(px(10.5)).text_color(theme::muted());
                let body = div().flex().flex_col().gap(px(8.));
                if !info.can_score {
                    return body
                        .child(small().child(
                            "Run the analysis first. Scores are made of its log-normalised values.",
                        ))
                        .into_any_element();
                }
                let rows = info.scores.iter().enumerate();
                let rows: Vec<_> = rows.map(|(i, s)| this.score_row(i, s, cx)).collect();
                let phases = info.scores.iter().find(|s| s.name == PHASES);
                let field = |id: &'static str, input: &Entity<TextInput>| {
                    div()
                        .debug_selector(move || id.into())
                        .px(px(7.))
                        .py(px(4.))
                        .rounded(px(5.))
                        .bg(theme::surface())
                        .border_1()
                        .border_color(theme::border())
                        .text_size(px(11.))
                        .child(input.clone())
                };
                let actions = div().flex().flex_wrap().items_center().gap(px(6.));
                let actions = if this.scoring.working {
                    actions.child(label("Scoring the cells…"))
                } else {
                    actions
                        .child(
                            secondary(
                                "score-genes",
                                "Score these genes",
                                "How much each cell has of these genes, less what it has of others that are as high in all cells",
                            )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.score_typed(cx);
                                    window.focus(&this.focus);
                                })),
                        )
                        .when(phases.is_none(), |d| {
                            d.child(
                                secondary(
                                    "score-phases",
                                    PHASES,
                                    "The phase each cell is in, by 97 genes of S and G2/M phase (Tirosh et al. 2016)",
                                )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.score(PHASES.into(), Vec::new(), cx)
                                    })),
                            )
                        })
                };
                body.when(!rows.is_empty(), |d| {
                    d.child(div().flex().flex_col().children(rows))
                })
                .when(phases.is_some_and(|s| s.why.is_none()), |d| {
                    d.child(small().child(
                        "Every cell is given a phase. Where few cells divide, as in blood, many \
                         are called S or G2M by chance: look at MKI67 before you trust them.",
                    ))
                })
                .child(field("score-set", &this.scoring.genes))
                .child(field("score-name", &this.scoring.name))
                .child(actions)
                .children(
                    this.scoring
                        .error
                        .clone()
                        .map(|why| small().text_color(theme::danger()).child(why)),
                )
                .into_any_element()
            },
        )
    }

    /// A score: press it to colour the cells by it.
    fn score_row(&self, i: usize, score: &Score, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = score.columns.last().cloned();
        let lit = self
            .by
            .as_ref()
            .is_some_and(|by| score.columns.contains(by));
        let gone = score.name.clone();
        let missing = score.missing.len();
        let mut says = format!("{} of {} genes", score.found, score.found + missing);
        let mut below = score.why.clone();
        if below.is_some() {
            says = "not now".into();
        } else if missing > 0 && score.name != PHASES {
            let named = score.missing.iter().take(NAMED_MISSING).cloned();
            let mut text = format!("Not in the data: {}", named.collect::<Vec<_>>().join(", "));
            if missing > NAMED_MISSING {
                text += &format!(" and {} more", missing - NAMED_MISSING);
            }
            below = Some(text);
        }
        let row = div()
            .id(("score", i))
            .debug_selector(move || format!("score-{i}"))
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(21.))
            .mx(px(-6.))
            .px(px(6.))
            .rounded(px(5.))
            .text_size(px(11.))
            .text_color(theme::text())
            .when(lit, |d| d.bg(theme::sunken()).text_color(theme::ink()))
            .when_some(shown, |d, column| {
                d.cursor_pointer()
                    .hover(|s| s.bg(theme::sunken()))
                    .tooltip(tip("Colour the cells by this score"))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.show_column(column.clone(), cx)),
                    )
            })
            .child(div().flex_1().min_w_0().child(clip(&score.name, 24)))
            .child(label(says))
            .child(
                div()
                    .id(("drop-score", i))
                    .debug_selector(move || format!("drop-score-{i}"))
                    .px(px(3.))
                    .text_color(theme::faint())
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme::ink()))
                    .child("×")
                    .tooltip(tip("Take this score away"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.drop_score(&gone, cx)
                    })),
            );
        div().child(row).children(below.map(|text| {
            div()
                .pb(px(4.))
                .text_size(px(10.))
                .text_color(theme::muted())
                .child(text)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::genes_in;

    #[test]
    fn genes_are_read_however_they_are_listed() {
        for text in [
            "CD3D CD3E  HLA-DRA",
            "CD3D, CD3E,\tHLA-DRA,",
            "['CD3D', \"CD3E\"; HLA-DRA]",
        ] {
            assert_eq!(genes_in(text), ["CD3D", "CD3E", "HLA-DRA"], "{text}");
        }
        assert!(genes_in(" , ").is_empty());
    }
}
