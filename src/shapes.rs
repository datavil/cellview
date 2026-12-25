//! A plot as shapes, of which any part is drawn at any size.
//!
//! ggrust draws whole plots, and one magnified twelve times is too large a picture to keep.
//! So the engine sends the plot as SVG, once, and the part in sight is drawn from it here.
//! Its writing is in the typeface ggrust measures and draws with, so both look the same.

use std::sync::{Arc, LazyLock};

use resvg::tiny_skia::{
    BlendMode, FillRule, FilterQuality, IntRect, Paint, Pattern, Pixmap, PixmapMut, Rect,
    SpreadMode, Transform,
};
use resvg::usvg::{self, Group, Node, Tree};

const FAMILY: &str = "Liberation Sans";

static OPTIONS: LazyLock<usvg::Options<'static>> = LazyLock::new(|| {
    let mut options = usvg::Options {
        font_family: FAMILY.into(),
        ..Default::default()
    };
    let fonts = options.fontdb_mut();
    for face in [
        &include_bytes!("../assets/fonts/LiberationSans-Regular.ttf")[..],
        include_bytes!("../assets/fonts/LiberationSans-Bold.ttf"),
        include_bytes!("../assets/fonts/LiberationSans-Italic.ttf"),
        include_bytes!("../assets/fonts/LiberationSans-BoldItalic.ttf"),
    ] {
        fonts.load_font_source(usvg::fontdb::Source::Binary(Arc::new(face)));
    }
    fonts.set_sans_serif_family(FAMILY);
    options
});

pub struct Shapes(Tree);

impl Shapes {
    pub fn read(svg: &str) -> anyhow::Result<Self> {
        Ok(Self(Tree::from_str(svg, &OPTIONS)?))
    }

    /// Draws `width` by `height` pixels from `left`, `top` of the plot at `scale`.
    pub fn draw(&self, scale: f32, left: i32, top: i32, width: u32, height: u32) -> Option<Pixmap> {
        let mut to = Pixmap::new(width, height)?;
        let view = Transform::from_row(scale, 0., 0., scale, -left as f32, -top as f32);
        group(self.0.root(), view, view, &mut to.as_mut());
        Some(to)
    }
}

/// Draws what is in a group. `view` is where the plot is, `at` where the group is.
///
/// resvg would do, but it gives a clipped group a layer of twenty-five times the picture
/// when the group is larger than that, and here most are.
fn group(of: &Group, view: Transform, at: Transform, to: &mut PixmapMut) {
    let at = at.pre_concat(of.transform());
    let (width, height) = (to.width() as f32, to.height() as f32);
    let seen = |bounds: Rect| {
        bounds.transform(view).is_none_or(|b| {
            b.right() > -2. && b.bottom() > -2. && b.left() < width + 2. && b.top() < height + 2.
        })
    };
    for node in of.children() {
        match node {
            // Not looked at for its size: that of a group around an image is not known.
            Node::Group(inner) if !inner.should_isolate() => group(inner, view, at, to),
            Node::Group(inner) if clipped(inner, view, at, to).is_some() => {}
            Node::Path(path) => {
                if seen(path.abs_stroke_bounding_box()) && outline(path, at, to).is_none() {
                    whole(node, at, to);
                }
            }
            Node::Text(text) => {
                if seen(text.abs_stroke_bounding_box()) {
                    group(text.flattened(), view, at, to);
                }
            }
            _ => whole(node, at, to),
        }
    }
}

/// Leaves a node to resvg.
fn whole(node: &Node, at: Transform, to: &mut PixmapMut) {
    if let Some(bounds) = node.abs_layer_bounding_box() {
        // It takes the node to its own corner, and here it is to stay where it is.
        resvg::render_node(node, at.pre_translate(bounds.x(), bounds.y()), to);
    }
}

/// Draws a path in plain colours. None when it has others. resvg leaves out a line straight
/// up or across when asked for it alone, as it covers no area.
fn outline(path: &usvg::Path, at: Transform, to: &mut PixmapMut) -> Option<()> {
    let paint = |with: &usvg::Paint, opacity: usvg::Opacity| {
        let usvg::Paint::Color(c) = with else {
            return None;
        };
        let mut paint = Paint {
            anti_alias: path.rendering_mode().use_shape_antialiasing(),
            ..Default::default()
        };
        paint.set_color_rgba8(c.red, c.green, c.blue, opacity.to_u8());
        Some(paint)
    };
    let fill = match path.fill() {
        Some(fill) => Some((paint(fill.paint(), fill.opacity())?, fill.rule())),
        None => None,
    };
    let stroke = match path.stroke() {
        Some(stroke) => Some((
            paint(stroke.paint(), stroke.opacity())?,
            stroke.to_tiny_skia(),
        )),
        None => None,
    };
    if !path.is_visible() {
        return Some(());
    }
    let bounds = path.data().bounds();
    let fill = fill.filter(|_| bounds.width() > 0. && bounds.height() > 0.);
    let draw_fill = |to: &mut PixmapMut| {
        if let Some((paint, rule)) = &fill {
            let rule = match rule {
                usvg::FillRule::NonZero => FillRule::Winding,
                usvg::FillRule::EvenOdd => FillRule::EvenOdd,
            };
            to.fill_path(path.data(), paint, rule, at, None);
        }
    };
    let fill_first = path.paint_order() == usvg::PaintOrder::FillAndStroke;
    if fill_first {
        draw_fill(to);
    }
    if let Some((paint, stroke)) = &stroke {
        to.stroke_path(path.data(), paint, stroke, at, None);
    }
    if !fill_first {
        draw_fill(to);
    }
    Some(())
}

/// Draws a group clipped to a rectangle, as a panel is. None when it is anything else.
fn clipped(of: &Group, view: Transform, at: Transform, to: &mut PixmapMut) -> Option<()> {
    let clip = of.clip_path()?;
    let plain = of.mask().is_none()
        && of.filters().is_empty()
        && of.opacity().get() == 1.
        && of.blend_mode() == usvg::BlendMode::Normal
        && clip.clip_path().is_none();
    let [Node::Path(path)] = clip.root().children() else {
        return None;
    };
    let edge = path.data().bounds();
    if !plain || !path.is_visible() || path.data().len() != 5 {
        return None;
    }
    let placed = at
        .pre_concat(of.transform())
        .pre_concat(clip.transform())
        .pre_concat(path.abs_transform());
    if placed.has_skew() {
        return None;
    }
    let edge = edge.transform(placed)?;
    let whole = Rect::from_xywh(0., 0., to.width() as f32, to.height() as f32)?;
    let Some(part) = edge.intersect(&whole) else {
        return Some(());
    };
    let layer: IntRect = part.round_out()?;
    let mut inside = Pixmap::new(layer.width(), layer.height())?;
    let (x, y) = (layer.x() as f32, layer.y() as f32);
    let shift = |t: Transform| t.post_translate(-x, -y);
    group(of, shift(view), shift(at), &mut inside.as_mut());
    let paint = Paint {
        shader: Pattern::new(
            inside.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Nearest,
            1.,
            Transform::from_translate(x, y),
        ),
        blend_mode: BlendMode::SourceOver,
        ..Default::default()
    };
    to.fill_rect(part, &paint, Transform::identity(), None);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLOT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80">
        <rect width="100" height="80" fill="#ffffff"/>
        <defs><clipPath id="c"><rect x="10" y="10" width="60" height="50"/></clipPath></defs>
        <g clip-path="url(#c)"><circle cx="20" cy="20" r="15" fill="#2f86e8"/></g>
        <line x1="5" y1="40" x2="95" y2="40" stroke="#1f1f1f" stroke-width="2"/>
        <text x="30" y="30" font-family="Liberation Sans" font-size="12">CST3</text>
        </svg>"##;

    #[test]
    fn a_part_is_the_same_as_in_the_whole() {
        let shapes = Shapes::read(PLOT).unwrap();
        let whole = shapes.draw(4., 0, 0, 400, 320).unwrap();
        let part = shapes.draw(4., 40, 60, 200, 120).unwrap();
        let at = |p: &Pixmap, x: u32, y: u32| p.pixel(x, y).unwrap();
        // Edges are smoothed a little differently where the picture ends.
        let (mut some, mut most) = (0, 0);
        for (x, y) in (0..200).flat_map(|x| (0..120).map(move |y| (x, y))) {
            let (a, b) = (at(&part, x, y), at(&whole, x + 40, y + 60));
            let far = a.red().abs_diff(b.red()).max(a.blue().abs_diff(b.blue()));
            most = most.max(far);
            some += usize::from(far > 8);
        }
        assert!(
            some <= 24 && most < 64,
            "{some} pixels differ, by up to {most}"
        );
        // The line, the circle within its clip, and the text are there.
        assert!(at(&whole, 360, 160).red() < 60);
        assert!(at(&whole, 80, 80).blue() > 200 && at(&whole, 80, 80).red() < 80);
        assert_eq!(at(&whole, 24, 80).red(), 255);
        assert!((120..240).any(|x| at(&whole, x, 104).red() < 100));
    }
}
