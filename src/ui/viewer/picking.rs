//! Cells chosen by drawing around them on a map: the loop, what is in it, and making a group
//! of it that is there for every plot.

use super::*;
use gpui::PathBuilder;

/// A place on the picture, in its own units, so that it stays where it is when magnified.
pub(super) type Place = (f32, f32);

/// The cells last drawn around.
pub(super) struct Picked {
    cells: Arc<Vec<String>>,
    around: Vec<Place>,
    /// The picture it was drawn on: on another one the loop would be around other cells.
    on: String,
    about: Option<About>,
}

#[derive(serde::Deserialize)]
struct About {
    cells: usize,
    of: usize,
    groups: Vec<Share>,
}

/// How many of the cells of a group are inside.
#[derive(serde::Deserialize)]
struct Share {
    name: String,
    cells: usize,
    of: usize,
}

/// How many groups are listed before the rest are counted.
const LISTED: usize = 6;

#[cfg(test)]
impl Picked {
    /// How many there are, once the card says so.
    pub(super) fn told(&self) -> Option<usize> {
        self.about.as_ref().map(|_| self.cells.len())
    }
}

impl Viewer {
    /// For a photograph: a loop around the upper part of the map.
    #[cfg(debug_assertions)]
    pub(super) fn pick_some(&mut self, cx: &mut Context<Self>) {
        let Some(picture) = &self.picture else { return };
        let (w, h) = (picture.width, picture.height);
        let turn = |i| i as f32 / 60. * std::f32::consts::TAU;
        let round = (0..60).map(|i| {
            let far = 1. + 0.12 * (3. * turn(i)).sin();
            (
                w * (0.27 + 0.17 * far * turn(i).cos()),
                h * (0.42 + 0.2 * far * turn(i).sin()),
            )
        });
        self.around = Some(round.collect());
        self.picking = true;
        self.close_loop(cx);
    }

    /// Whether there are cells here to draw around.
    pub(super) fn can_pick(&self) -> bool {
        self.view == View::Embedding && self.picture.is_some() && self.busy.is_none()
    }

    fn place_at(&self, at: Point<Pixels>) -> Option<Place> {
        let picture = self.picture.as_ref()?;
        let shown = self.painted.get();
        let scale = f32::from(shown.size.width) / picture.width;
        let there = at - shown.origin;
        Some((f32::from(there.x) / scale, f32::from(there.y) / scale))
    }

    pub(super) fn start_loop(&mut self, at: Point<Pixels>) {
        self.picked = None;
        self.hover = None;
        self.around = self.place_at(at).map(|place| vec![place]);
    }

    /// Goes on with the loop, if one is being drawn.
    pub(super) fn draw_loop(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let place = self.place_at(at);
        let (Some(around), Some(place)) = (&mut self.around, place) else {
            return false;
        };
        around.push(place);
        cx.notify();
        true
    }

    /// Closes the loop and asks what is in it.
    pub(super) fn close_loop(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(around) = self.around.take() else {
            return false;
        };
        cx.notify();
        let Some(picture) = &self.picture else {
            return true;
        };
        let cells = picture.tips.cells_within(&around);
        if !cells.is_empty() {
            self.picked = Some(Picked {
                cells: Arc::new(cells),
                around,
                on: picture.key.clone(),
                about: None,
            });
            self.naming.update(cx, |field, cx| field.set_text("", cx));
            self.ask_about_picked(cx);
        }
        true
    }

    /// Asks which of the groups in the panel the chosen cells are from.
    pub(super) fn ask_about_picked(&mut self, cx: &mut Context<Self>) {
        let Some(picked) = &self.picked else { return };
        let cells = picked.cells.clone();
        let with = json!({ "cells": *cells, "column": self.grouping });
        self.ask_soon("pick", with, cx, move |this, value, _| {
            // Others may have been drawn around meanwhile.
            let now = this.picked.as_mut();
            let Some(picked) = now.filter(|p| Arc::ptr_eq(&p.cells, &cells)) else {
                return;
            };
            match value.map(serde_json::from_value) {
                Ok(about) => picked.about = about.ok(),
                Err(f) => this.error = Some(f.error.into()),
            }
        });
    }

    /// Lets go of the chosen cells, and then of choosing.
    pub(super) fn stop_picking(&mut self, cx: &mut Context<Self>) {
        self.around = None;
        if self.picked.take().is_none() {
            self.picking = false;
        }
        cx.notify();
    }

    /// Makes a group of the chosen cells, and colours the map by it.
    pub(super) fn keep_picked(&mut self, cx: &mut Context<Self>) {
        let Some(picked) = &self.picked else { return };
        let name = self.naming.read(cx).text().trim().to_string();
        let with = json!({ "name": name, "cells": *picked.cells });
        self.ask_soon("keep_cells", with, cx, |this, value, cx| match value {
            Ok(value) => {
                let column = value["picked"].as_str().map(String::from);
                this.chosen = value["kept"].as_str().map(String::from);
                this.against = None;
                this.by = column.clone();
                this.grouping = column;
                this.picked = None;
                if let Err(why) = this.set.update(cx, |set, cx| set.named(value, cx)) {
                    this.error = Some(why.into());
                }
            }
            Err(f) => this.error = Some(f.error.into()),
        });
    }

    /// The loop over the map, while it is drawn and after.
    pub(super) fn loop_over(&self, place: Bounds<Pixels>) -> Option<impl IntoElement> {
        let picture = self.picture.as_ref()?;
        let around = match (&self.around, &self.picked) {
            (Some(around), _) => around,
            (None, Some(picked)) if picked.on == picture.key => &picked.around,
            _ => return None,
        };
        let scale = f32::from(place.size.width) / picture.width;
        let points: Vec<Point<Pixels>> = around
            .iter()
            .map(|(x, y)| place.origin + point(px(x * scale), px(y * scale)))
            .collect();
        let paint = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
            let points: Vec<_> = points.iter().map(|p| *p + bounds.origin).collect();
            for (mut path, color) in [
                (PathBuilder::fill(), theme::ink().opacity(0.07)),
                (PathBuilder::stroke(px(1.5)), theme::ink()),
            ] {
                path.add_polygon(&points, true);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        };
        Some(canvas(|_, _, _| (), paint).absolute().size_full())
    }

    /// What the chosen cells are, and what to do with them.
    pub(super) fn picked_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let picked = self.picked.as_ref()?;
        let about = picked.about.as_ref()?;
        let line = || div().text_size(px(11.)).text_color(theme::muted());
        let rows = about.groups.iter().take(LISTED).map(|share| {
            let group = self.groups.iter().find(|g| g.name == share.name);
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_none()
                        .size(px(8.))
                        .rounded_full()
                        .bg(group.map_or(theme::faint(), |g| g.hue().into())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(11.))
                        .text_color(theme::text())
                        .child(clip(&share.name, 18)),
                )
                .child(line().flex_none().child(format!(
                    "{} of {}",
                    thousands(share.cells),
                    thousands(share.of)
                )))
        });
        let more = about.groups.len().saturating_sub(LISTED);
        let percent = 100. * about.cells as f64 / about.of.max(1) as f64;
        let cells = if about.cells == 1 { "cell" } else { "cells" };
        Some(
            card()
                .occlude()
                .debug_selector(|| "picked".into())
                .absolute()
                .top(px(30.))
                .right(px(16.))
                .w(px(230.))
                .gap(px(8.))
                .bg(theme::surface())
                .shadow_md()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::ink())
                                .child(format!("{} {cells}", thousands(about.cells))),
                        )
                        .child(line().flex_1().child(format!("{percent:.1}% of all")))
                        .child(
                            div()
                                .id("unpick")
                                .debug_selector(|| "unpick".into())
                                .px(px(4.))
                                .text_size(px(13.))
                                .text_color(theme::faint())
                                .cursor_pointer()
                                .hover(|s| s.text_color(theme::ink()))
                                .child("×")
                                .tooltip(tip("Let these cells go. Escape does it too"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.picked = None;
                                    window.focus(&this.focus);
                                    cx.notify();
                                })),
                        ),
                )
                .children(rows)
                .when(more > 0, |d| {
                    d.child(line().child(format!("and {more} more groups")))
                })
                .child(
                    div()
                        .px(px(7.))
                        .py(px(4.))
                        .rounded(px(5.))
                        .bg(theme::surface())
                        .border_1()
                        .border_color(theme::border())
                        .text_size(px(11.))
                        .child(self.naming.clone()),
                )
                .child(
                    div().flex().child(
                        secondary(
                            "keep-cells",
                            "Keep as a group",
                            "In a column of its own, for every plot. A name it has already gets these cells too",
                        )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.keep_picked(cx);
                                window.focus(&this.focus);
                            })),
                    ),
                ),
        )
    }
}
