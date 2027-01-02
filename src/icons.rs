//! The small pictures of the plots, for their tabs and the list they are chosen from, of
//! the switches over a plot and of the pages about the analysis.
//! They are drawn in one colour, that of the text beside them.

use std::borrow::Cow;

use gpui::{svg, AssetSource, IntoElement, SharedString, Styled};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn bytes(name: &str) -> Option<&'static [u8]> {
            match name {
                $($name => Some(include_bytes!(concat!("../assets/plots/", $name, ".svg"))),)*
                _ => None,
            }
        }
    };
}

icons!(
    "active",
    "analysis",
    "arrows",
    "blend",
    "box",
    "code",
    "compare",
    "conditions",
    "contours",
    "correlation",
    "counts",
    "cube",
    "cutoffs",
    "data",
    "density",
    "dotplot",
    "elbow",
    "embedding",
    "genes",
    "grid",
    "heatmap",
    "highest",
    "histogram",
    "markers",
    "matrix",
    "mean",
    "methods",
    "names",
    "new",
    "notebook",
    "order",
    "outline",
    "pair",
    "pca",
    "plan",
    "points",
    "quality",
    "rename",
    "ridge",
    "scatter",
    "select",
    "shape",
    "shares",
    "sizes",
    "spatial",
    "stacked",
    "test",
    "tissue",
    "tracks",
    "tsne",
    "variable",
    "violin",
    "volcano",
);

/// Where GPUI looks for them.
pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(bytes(path).map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

pub fn icon(name: &'static str, size: f32, color: gpui::Hsla) -> impl IntoElement {
    svg()
        .path(name)
        .flex_none()
        .size(gpui::px(size))
        .text_color(color)
}

#[cfg(test)]
mod tests {
    use crate::data::View;

    #[test]
    fn every_plot_has_an_icon() {
        for view in View::all().chain([View::Grid]) {
            assert!(super::bytes(view.key()).is_some(), "{}", view.key());
        }
        for map in ["pca", "tsne", "spatial"] {
            assert!(super::bytes(map).is_some(), "{map}");
        }
    }
}
