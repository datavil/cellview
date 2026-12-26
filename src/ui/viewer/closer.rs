//! The part of a plot in sight, drawn sharp where the whole would be too large a picture.

use super::*;
use crate::shapes::Shapes;

/// The longest side a part is drawn at when there is no going ahead of the zoom: about what
/// the largest screens need, and no more than every graphics card takes.
const MOST: f32 = 8192.;

/// A plot as shapes, once the engine sent them. None when it has too many to send.
pub(super) type Shaped = Option<(String, Option<Arc<Shapes>>)>;

/// The part of a plot last drawn by itself.
pub(super) struct Detail {
    pub image: Arc<RenderImage>,
    /// Where it is on the plot, in the units the plot was laid out in.
    pub part: Bounds<f32>,
    pub scale: f32,
    /// The picture it is a part of.
    key: String,
}

/// The pixels to draw a part at. A step ahead, as whole plots are, unless that is too many.
fn part_scale(screen: f32, zoom: f32, longest: f32) -> f32 {
    let ahead = screen * sharpness(zoom);
    if longest * ahead <= LARGEST {
        return ahead;
    }
    (ahead / 2f32.sqrt()).min(MOST / longest)
}

/// Grows a part to all sides by a share of its size, but not past the plot.
fn grown(part: Bounds<f32>, by: f32, plot: gpui::Size<f32>) -> Bounds<f32> {
    let (w, h) = (part.size.width * by, part.size.height * by);
    let from = point((part.origin.x - w).max(0.), (part.origin.y - h).max(0.));
    let to = point(
        (part.origin.x + part.size.width + w).min(plot.width),
        (part.origin.y + part.size.height + h).min(plot.height),
    );
    Bounds::new(from, size(to.x - from.x, to.y - from.y))
}

fn holds(outer: &Bounds<f32>, inner: &Bounds<f32>) -> bool {
    const SLACK: f32 = 0.05;
    outer.origin.x <= inner.origin.x + SLACK
        && outer.origin.y <= inner.origin.y + SLACK
        && outer.origin.x + outer.size.width + SLACK >= inner.origin.x + inner.size.width
        && outer.origin.y + outer.size.height + SLACK >= inner.origin.y + inner.size.height
}

impl Viewer {
    pub(super) fn drop_detail(&mut self) {
        if let Some(old) = self.detail.take() {
            self.stale.push(old.image);
        }
    }

    /// The part of the plot in sight, in its own units, and how much it is magnified.
    fn in_sight(&self, window: &Window) -> Option<(Bounds<f32>, f32)> {
        let picture = self.picture.as_ref()?;
        let place = self.place(window);
        let zoom = f32::from(place.size.width) / picture.width;
        let seen = place.intersect(&Bounds::new(Point::default(), self.stage_size(window)));
        if seen.size.width <= px(1.) || seen.size.height <= px(1.) {
            return None;
        }
        let part = Bounds::new(
            point(
                f32::from(seen.origin.x - place.origin.x) / zoom,
                f32::from(seen.origin.y - place.origin.y) / zoom,
            ),
            size(
                f32::from(seen.size.width) / zoom,
                f32::from(seen.size.height) / zoom,
            ),
        );
        Some((part, zoom))
    }

    /// Asks for the part in sight as it should be now, where the picture of the whole plot
    /// is not sharp enough. Called when that picture is as it should be.
    pub(super) fn look_closer(&mut self, spec: Value, window: &Window, cx: &mut Context<Self>) {
        if self.closing_in.is_some() {
            return;
        }
        let Some(picture) = &self.picture else { return };
        let plot = size(picture.width, picture.height);
        let (key, drawn_at) = (
            picture.key.clone(),
            spec["scale"].as_f64().unwrap_or(1.) as f32,
        );
        if window.scale_factor() * sharpness(self.zoom) <= drawn_at + 0.01 {
            return self.drop_detail();
        }
        let shapes = match &self.shapes {
            Some((of, shapes)) if *of == key => shapes.clone(),
            _ => return self.fetch_shapes(spec, key, cx),
        };
        let (Some(shapes), Some((seen, zoom))) = (shapes, self.in_sight(window)) else {
            return;
        };
        let part = grown(seen, 0.12, plot);
        let longest = part.size.width.max(part.size.height);
        let scale = part_scale(window.scale_factor(), zoom, longest);
        let fits = |d: &Detail| {
            // At the edge of the plot, a part is smaller and could be drawn sharper: that is
            // no reason to draw it again.
            d.key == key
                && d.scale >= window.scale_factor() * zoom
                && (d.scale - scale).abs() < scale * 0.5
                && holds(&d.part, &grown(seen, 0.03, plot))
        };
        if self.detail.as_ref().is_some_and(fits) {
            return;
        }
        let left = (part.origin.x * scale).floor();
        let top = (part.origin.y * scale).floor();
        let across = ((part.origin.x + part.size.width) * scale).ceil() - left;
        let down = ((part.origin.y + part.size.height) * scale).ceil() - top;
        let drawing = cx.background_executor().spawn(async move {
            let mut drawn =
                shapes.draw(scale, left as i32, top as i32, across as u32, down as u32)?;
            // gpui paints blue first.
            for pixel in drawn.data_mut().chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            let image = image::RgbaImage::from_raw(across as u32, down as u32, drawn.take())?;
            let image = RenderImage::new(smallvec::smallvec![image::Frame::new(image)]);
            Some(Arc::new(image))
        });
        self.closing_in = Some(cx.spawn(async move |this, cx| {
            let image = drawing.await;
            let _ = this.update(cx, |this, cx| {
                this.closing_in = None;
                // Another plot may have come meanwhile.
                let current = this.picture.as_ref().is_some_and(|p| p.key == key);
                if let Some(image) = image.filter(|_| current) {
                    this.drop_detail();
                    this.detail = Some(Detail {
                        image,
                        part: Bounds::new(
                            point(left / scale, top / scale),
                            size(across / scale, down / scale),
                        ),
                        scale,
                        key,
                    });
                }
                cx.notify();
            });
        }));
    }

    fn fetch_shapes(&mut self, spec: Value, key: String, cx: &mut Context<Self>) {
        let asked = self.ask(
            "shapes",
            json!({ "spec": spec }),
            cx,
            move |this, value, cx| {
                let svg = value
                    .ok()
                    .and_then(|v| v["svg"].as_str().map(str::to_string));
                let reading = cx
                    .background_executor()
                    .spawn(async move { Shapes::read(&svg?).ok().map(Arc::new) });
                this.closing_in = Some(cx.spawn(async move |this, cx| {
                    let shapes = reading.await;
                    let _ = this.update(cx, |this, cx| {
                        this.shapes = Some((key, shapes));
                        this.closing_in = None;
                        cx.notify();
                    });
                }));
            },
        );
        self.closing_in = Some(asked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_sharp_enough_and_not_too_large() {
        let mut zoom = 1.01;
        while zoom < CLOSEST {
            for wide in [300., 900., 2560.] {
                // What is in sight gets smaller as it is magnified.
                let longest = wide / zoom * 1.24;
                let scale = part_scale(2., zoom, longest);
                assert!(scale >= 2. * zoom * 0.99, "{zoom} {wide}");
                assert!(longest * scale <= MOST + 1., "{zoom} {wide}");
            }
            zoom *= 1.07;
        }
    }

    #[test]
    fn a_part_does_not_grow_past_the_plot() {
        let part = Bounds::new(point(0., 50.), size(100., 100.));
        let more = grown(part, 0.1, size(400., 155.));
        assert_eq!(more, Bounds::new(point(0., 40.), size(110., 115.)));
        assert!(holds(&more, &part) && !holds(&part, &more));
    }
}
