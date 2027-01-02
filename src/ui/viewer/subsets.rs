//! Subsets: some of the cells, analysed on their own. The window turns to one as it turns to
//! another file, so each has its own steps, names, plots and tabs. What it was made of stays.

use super::*;
use crate::data::Subset;
use crate::ui::dataset::{at_side, at_subset};

/// How wide the menu and the card are, and how high the card can get.
const MENU: f32 = 252.;
const CARD: f32 = 300.;
const TALL: f32 = 330.;
/// With fewer cells of a sample than this, Harmony tends to split them more finely than they
/// differ: 873 cells of 34 patients had 15 clusters without it and 25 with it.
const FEW_OF_A_SAMPLE: usize = 50;

/// The card a subset is made in.
pub(super) struct Making {
    name: Entity<TextInput>,
    _typed: Subscription,
    groups: Vec<String>,
    batch: Option<String>,
    /// How far down in the window it is.
    top: Pixels,
    working: bool,
    error: Option<SharedString>,
}

impl Viewer {
    // -- turning to one ----------------------------------------------------------------

    /// Shows a subset, or all cells, and then does what it was wanted for.
    fn turn_to_subset(
        &mut self,
        which: Option<&str>,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let Some(origin) = &self.origin else { return };
        self.open_part(at_subset(origin, which), cx, then);
    }

    /// Opens another part of the file, whose name stays meanwhile.
    fn open_part(
        &mut self,
        origin: String,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        (self.open, self.making) = (None, None);
        self.turning = self.info.clone();
        let then = Self::then(cx, then);
        let opened = self.set.update(cx, |set, cx| set.open(&origin, cx, then));
        if let Err(why) = opened {
            self.error = Some(why.into());
        }
        cx.notify();
    }

    /// The line under the name of the file with X and .raw, to turn from one to the other. Most
    /// files have none, as there is nothing to choose.
    pub(super) fn side_line(
        &self,
        info: &Info,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if info.sides.is_empty() {
            return None;
        }
        let sides = info.sides.iter().map(|side| {
            let (name, id) = match side.key.as_str() {
                "X" => ("X", "side-x"),
                _ => (".raw", "side-raw"),
            };
            let (key, shown) = (side.key.clone(), side.shown);
            div()
                .id(id)
                .debug_selector(move || id.into())
                .px(px(7.))
                .rounded(px(4.))
                .cursor_pointer()
                .map(|d| match shown {
                    true => d.bg(theme::surface()).text_color(theme::ink()),
                    false => d
                        .text_color(theme::muted())
                        .hover(|s| s.text_color(theme::ink())),
                })
                .tooltip(named_tip(
                    format!("{} genes", thousands(side.genes)),
                    side.kind.clone(),
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let Some(origin) = this.origin.clone().filter(|_| !shown) else {
                        return;
                    };
                    this.open_part(at_side(&origin, &key), cx, |_, _| {})
                }))
                .child(name)
        });
        let sides: Vec<_> = sides.collect();
        Some(
            div()
                .flex()
                .my(px(3.))
                .child(
                    div()
                        .flex()
                        .gap(px(1.))
                        .p(px(1.5))
                        .rounded(px(5.))
                        .bg(theme::sunken())
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .children(sides),
                )
                .into_any_element(),
        )
    }

    /// The line under the name of the file that says which of its cells these are, with the menu
    /// of the others. There is none before the first subset.
    pub(super) fn subset_line(
        &self,
        info: &Info,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if info.subsets.is_empty() {
            return None;
        }
        let shown = info.shown_subset();
        let of = shown.and_then(|s| info.subsets.iter().find(|o| Some(&o.id) == s.of.as_ref()));
        let faint = |text: String| div().flex_none().text_color(theme::faint()).child(text);
        let name = match shown {
            Some(one) => clip(&one.name, if of.is_some() { 18 } else { 28 }),
            None => "All cells".into(),
        };
        let list = (self.open == Some(Dropdown::Subsets))
            .then(|| self.closing(self.subset_menu(info, cx), cx));
        Some(
            div()
                .relative()
                .child(
                    div()
                        .id("subsets")
                        .debug_selector(|| "subsets".into())
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(theme::text())
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme::ink()))
                        .tooltip(tip("Switch between subsets"))
                        .on_mouse_down(MouseButton::Left, swallow)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle(Dropdown::Subsets, cx)))
                        .when(shown.is_some(), |d| d.child(faint("└".into())))
                        .children(of.map(|of| faint(format!("{} ›", clip(&of.name, 12)))))
                        .child(div().font_weight(gpui::FontWeight::MEDIUM).child(name))
                        .child(faint("▾".into()).text_size(px(10.))),
                )
                .children(list.map(|list| hang(list, false)))
                .into_any_element(),
        )
    }

    fn subset_menu(&self, info: &Info, cx: &mut Context<Self>) -> gpui::Div {
        let rows = info.subsets.iter().enumerate();
        let rows: Vec<_> = rows.map(|(i, s)| self.subset_row(i, s, info, cx)).collect();
        let whole = info.subset.is_none();
        let all = subset_line_of("all-cells".into(), whole, 0)
            .child(div().flex_1().child("All cells"))
            .child(cells_of(info.cells_in_file))
            .on_click(cx.listener(move |this, _, _, cx| match whole {
                true => this.toggle(Dropdown::Subsets, cx),
                false => this.turn_to_subset(None, cx, |_, _| {}),
            }));
        menu(MENU)
            .relative()
            .top_0()
            .left_0()
            .child(
                div()
                    .id("subset-list")
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .child(all)
                    .children(rows),
            )
            .child(divide())
            .child(
                item("new-subset", "+  New subset…", false).on_click(cx.listener(
                    |this, e: &gpui::ClickEvent, window, cx| {
                        this.start_subset(e.position().y, window, cx)
                    },
                )),
            )
    }

    fn subset_row(
        &self,
        i: usize,
        one: &Subset,
        info: &Info,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let here = info.subset.as_ref() == Some(&one.id);
        let editing = match &self.editing {
            Some((Editing::Subset(id), field, _)) if *id == one.id => Some(field.clone()),
            _ => None,
        };
        let row = subset_line_of(format!("subset-{i}").into(), here, one.depth);
        let row = row.child(div().flex_none().text_color(theme::faint()).child("└"));
        if let Some(field) = editing {
            let field = div()
                .flex_1()
                .min_w_0()
                .px(px(4.))
                .rounded(px(4.))
                .border_1()
                .border_color(theme::border_focus())
                .on_mouse_down(MouseButton::Left, swallow)
                .child(field);
            return row.child(field).into_any_element();
        }
        if self.dropping.as_ref() == Some(&one.id) {
            let (id, gone) = (one.id.clone(), one.id.clone());
            let keep = secondary("keep-subset", "Keep", "Leave it as it is");
            let drop = secondary("drop-subset", "Delete", "Delete it and its analysis");
            return row
                .child(
                    div()
                        .flex_1()
                        .child(clip(&format!("Delete {}?", one.name), 18)),
                )
                .child(
                    keep.px(px(6.))
                        .py(px(1.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.dropping.take_if(|d| *d == id);
                            cx.stop_propagation();
                            cx.notify();
                        })),
                )
                .child(
                    drop.px(px(6.))
                        .py(px(1.))
                        .text_color(theme::danger())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.drop_subset(gone.clone(), cx);
                        })),
                )
                .into_any_element();
        }
        let small = |what: &'static str, says: &'static str| {
            div()
                .id((what, i))
                .debug_selector(move || format!("{what}-{i}"))
                .flex_none()
                .size(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .text_color(theme::faint())
                // The pointer on the row shows what can be done with it.
                .invisible()
                .group_hover(format!("subset-row-{}", one.id), |s| s.visible())
                .hover(|s| s.text_color(theme::ink()))
                .tooltip(tip(says))
        };
        let (go, edit, ask) = (one.id.clone(), one.id.clone(), one.id.clone());
        row.group(format!("subset-row-{}", one.id))
            .child(div().flex_1().child(clip(&one.name, 22)))
            .child(
                small("rename-subset", "Rename")
                    .child(crate::icons::icon("rename", 12., theme::muted()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.edit(Editing::Subset(edit.clone()), window, cx);
                    })),
            )
            .when(!here, |d| {
                d.child(
                    small("ask-drop-subset", "Delete")
                        .child("×")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.dropping = Some(ask.clone());
                            cx.notify();
                        })),
                )
            })
            .child(cells_of(one.cells))
            .on_click(cx.listener(move |this, _, _, cx| match here {
                true => this.toggle(Dropdown::Subsets, cx),
                false => this.turn_to_subset(Some(&go), cx, |_, _| {}),
            }))
            .into_any_element()
    }

    /// Asks for something to be done with a subset, which leaves the plots as they are.
    fn change_subset(&mut self, op: &'static str, with: Value, cx: &mut Context<Self>) {
        self.ask_soon(op, with, cx, |this, value, cx| {
            let taken = value.map_err(|f| f.error).and_then(|value| {
                let named = |set: &mut Dataset, cx: &mut Context<Dataset>| set.named(value, cx);
                this.set.update(cx, named)
            });
            if let Err(why) = taken {
                this.error = Some(why.into());
            }
        });
    }

    pub(super) fn rename_subset(&mut self, id: &str, name: String, cx: &mut Context<Self>) {
        self.change_subset("name_subset", json!({ "subset": id, "name": name }), cx);
    }

    fn drop_subset(&mut self, id: String, cx: &mut Context<Self>) {
        self.dropping = None;
        if let Some(origin) = &self.origin {
            settings::forget_look(&at_subset(origin, Some(&id)));
        }
        self.change_subset("drop_subset", json!({ "subset": id }), cx);
    }

    // -- making one --------------------------------------------------------------------

    /// Opens the card, with the group that was chosen last.
    pub(super) fn start_subset(&mut self, at: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        let hint = "Name, if you like";
        let name = cx.new(|cx| TextInput::new(hint, cx));
        let _typed = cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
            InputEvent::Submit => this.make_subset(cx),
            InputEvent::Cancel => this.stop_making(window, cx),
            _ => {}
        });
        let focus = name.read(cx).focus_handle(cx);
        window.focus(&focus);
        let room = window.viewport_size().height - px(TALL + 48.);
        self.making = Some(Making {
            name,
            _typed,
            groups: self.chosen.iter().cloned().collect(),
            // Never one the user did not choose: what differs between samples can be what they
            // are about.
            batch: self.info.as_ref().and_then(|i| i.params.batch.clone()),
            top: (at - px(150.)).min(room).max(px(8.)),
            working: false,
            error: None,
        });
        cx.notify();
    }

    fn stop_making(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.making = None;
        window.focus(&self.focus);
        cx.notify();
    }

    fn make_subset(&mut self, cx: &mut Context<Self>) {
        let (Some(making), Some(column)) = (&mut self.making, &self.grouping) else {
            return;
        };
        if making.working || making.groups.is_empty() {
            return;
        }
        (making.working, making.error) = (true, None);
        let with = json!({
            "name": making.name.read(cx).text().trim(),
            "column": column,
            "groups": making.groups,
            "batch": making.batch,
        });
        self.ask_soon("make_subset", with, cx, |this, value, cx| match value {
            Ok(value) => {
                let made = value["made"].as_str().unwrap_or_default().to_string();
                this.turn_to_subset(Some(&made), cx, |this, cx| this.analyse(cx));
            }
            Err(f) => {
                if let Some(making) = &mut this.making {
                    (making.working, making.error) = (false, Some(f.error.into()));
                }
            }
        });
        cx.notify();
    }

    pub(super) fn subset_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (making, info) = (self.making.as_ref()?, self.info.as_ref()?);
        let small = |text: String| {
            div()
                .text_size(px(10.5))
                .text_color(theme::muted())
                .child(text)
        };
        let (inside, others): (Vec<_>, Vec<_>) =
            (self.groups.iter()).partition(|g| making.groups.contains(&g.name));
        let cells: usize = inside.iter().map(|g| g.cells).sum();
        let chosen = inside.iter().enumerate().map(|(i, g)| {
            let name = g.name.clone();
            let says = clip(&g.name, 30);
            chip(("subset-group", i), format!("{says}  ×"), false)
                .debug_selector(move || format!("subset-group-{i}"))
                .tooltip(tip("Leave this group out"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(making) = &mut this.making {
                        making.groups.retain(|g| *g != name);
                    }
                    cx.notify();
                }))
                .into_any_element()
        });
        let chosen: Vec<_> = chosen.collect();
        let names: Vec<_> = others.iter().map(|g| g.name.clone()).collect();
        let listed = names.iter().map(|n| clip(n, 26)).collect();
        let add = (!names.is_empty()).then(|| {
            self.small_menu(
                Dropdown::SubsetGroup,
                "subset-add",
                "+ Add".into(),
                listed,
                None,
                cx,
                move |this, i, cx| {
                    if let Some(making) = &mut this.making {
                        making.groups.push(names[i].clone());
                    }
                    cx.notify();
                },
            )
        });
        let batches: Vec<_> = std::iter::once(None)
            .chain(info.batches.iter().cloned().map(Some))
            .collect();
        let called = |b: &Option<String>| b.as_ref().map_or("None".into(), |b| clip(b, 22));
        let correct = self.small_menu(
            Dropdown::SubsetBatch,
            "subset-batch",
            called(&making.batch),
            batches.iter().map(called).collect(),
            batches.iter().position(|b| *b == making.batch),
            cx,
            move |this, i, cx| {
                if let Some(making) = &mut this.making {
                    making.batch = batches[i].clone();
                }
                cx.notify();
            },
        );
        let samples = making.batch.as_ref().and_then(|batch| {
            let column = info.columns.iter().find(|c| c.name == *batch)?;
            column.groups.filter(|n| *n > 0)
        });
        let each = samples.map(|n| cells / n);
        let few = each.is_some_and(|each| each < FEW_OF_A_SAMPLE);
        let ready = !making.groups.is_empty() && !making.working;
        let sheet = div()
            .debug_selector(|| "making-subset".into())
            .absolute()
            .top(making.top)
            .left(px(self.panel_width + 10.))
            .w(px(CARD))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(7.))
            .rounded(px(11.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .occlude()
            .on_mouse_down(MouseButton::Left, swallow)
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .child("Analyse subset"),
            )
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme::border())
                    .text_size(px(11.5))
                    .child(making.name.clone()),
            )
            .child(small("Groups".into()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .children(chosen)
                    .children(add),
            )
            .child(
                setting_row(
                    "Batch correction",
                    "subset-batch-name",
                    "Correct for differences between samples",
                )
                .child(correct),
            )
            .children(each.filter(|_| few && cells > 0).map(|n| {
                small(format!(
                    "Only about {n} cells per {}. Compare with None.",
                    clip(making.batch.as_deref().unwrap_or_default(), 16)
                ))
                .text_color(theme::danger())
            }))
            .children(making.error.clone().map(trouble))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(6.))
                    .child(small(format!("{} cells", thousands(cells))).flex_1())
                    .child(
                        secondary("subset-cancel", "Cancel", "Close without analysing").on_click(
                            cx.listener(|this, _, window, cx| this.stop_making(window, cx)),
                        ),
                    )
                    .child(
                        primary("subset-go", "Analyse", "Run all steps on these cells")
                            .when(!ready, |d| d.opacity(0.4))
                            .on_click(cx.listener(|this, _, _, cx| this.make_subset(cx))),
                    ),
            );
        Some(sheet)
    }

    /// The names of the subsets as the menu has them, and which is shown.
    #[cfg(test)]
    pub(super) fn subsets_seen(&self) -> (Vec<String>, Option<String>) {
        let Some(info) = &self.info else {
            return Default::default();
        };
        let names = info.subsets.iter().map(|s| s.name.clone()).collect();
        (names, info.shown_subset().map(|s| s.name.clone()))
    }
}

/// A line of the menu, further in the more it is a part of.
fn subset_line_of(id: SharedString, here: bool, depth: usize) -> gpui::Stateful<gpui::Div> {
    let selector = id.clone();
    div()
        .id(id)
        .debug_selector(move || selector.to_string())
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(24.))
        .pr(px(8.))
        .pl(px(8. + 12. * depth as f32))
        .rounded(px(5.))
        .text_size(px(11.5))
        .text_color(theme::text())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sunken()))
        .when(here, |d| {
            d.bg(theme::sunken())
                .text_color(theme::ink())
                .font_weight(gpui::FontWeight::SEMIBOLD)
        })
}

fn cells_of(cells: usize) -> gpui::Div {
    div()
        .flex_none()
        .font_family(theme::MONO)
        .font_weight(gpui::FontWeight::NORMAL)
        .text_size(px(10.))
        .text_color(theme::muted())
        .child(thousands(cells))
}
