"""What can be changed of a plot, beyond what it is a plot of.

`options` lists what makes sense for the plot shown, in sections, for the window to put
into its panel; the window knows none of them by name. What was changed comes back as
`tune` in the plot's request, and is applied here in one of two ways: `arguments` go to
the Cellestial function that draws it, and `additions` are added to what it drew.

An addition is a `Call`: it can be made, for the window, or written, for the script. So
a script says what the window did.
"""

from __future__ import annotations

import ast
import functools
import re

ACCENT, INK = "#e4572e", "#1f1f1f"
# The variable genes, and the others.
CHOSEN = {"varied_color": ACCENT, "other_color": "#bfbfbf"}

# The axes that are numbers. Of an embedding they mean nothing, and are left alone.
AXES = {
    "violin": "y", "box": "y", "ridge": "x", "histogram": "xy", "sizes": "y",
    "volcano": "xy", "conditions": "xy", "elbow": "xy", "scatter": "xy", "quality": "y", "highest": "y",
    "pair": "xy", "variable": "xy",
}
MAPS = ("embedding", "density", "genes", "blend")
SPREADS = ("violin", "box", "ridge", "histogram")
TABLES = ("dotplot", "heatmap", "matrix", "stacked", "tracks")
# What numbers are coloured by, where they are.
RAMPS = {
    "embedding": "color", "density": "color", "genes": "color", "scatter": "color",
    "dotplot": "fill", "heatmap": "fill", "matrix": "fill", "stacked": "fill",
}
THEMES = (("bw", "Framed"), ("classic", "Classic"), ("minimal", "Minimal"), ("light", "Light"),
          ("gray", "Grey"), ("linedraw", "Line drawing"))
TRANSFORMS = (("sqrt", "Square root"), ("log1p", "Log of 1 + x"), ("log10", "Log 10"),
              ("log2", "Log 2"), ("reverse", "Reversed"))
LINES = (("solid", "Solid"), ("dashed", "Dashed"), ("dotted", "Dotted"), ("dotdash", "Dot and dash"),
         ("longdash", "Long dashes"))
SHAPES = ((21, "Circle"), (22, "Square"), (23, "Diamond"), (24, "Triangle"), (4, "Cross"))
# The colours at hand for a layer. Any other is typed.
COLORS = ("#1f1f1f", "#6b6b6b", "#bfbfbf", "#ffffff", "#e4572e", "#c61c71", "#8e44ad", "#2f6fe8",
          "#17a2b8", "#00b3a1", "#42a85f", "#ffbd00")
# How wide the halo around the names on a map is. Cellestial has half of it, which is hardly seen.
HALO = 1.0
# The counts of fewer cells than this say little of a sample.
LEAST_CELLS = 10
# As many plots as a grid takes.
PANELS = 16


# --------------------------------------------------------------------------------------
# The list
# --------------------------------------------------------------------------------------


def switch(key, label, on=False):
    return {"key": key, "label": label, "kind": "switch", "default": on}


def number(key, label, default, low, high, step, start=None):
    """A figure. Without a default it is worked out, and the first step goes from `start`."""
    return {"key": key, "label": label, "kind": "number", "default": default,
            "low": low, "high": high, "step": step, "start": default if start is None else start}


def size_of_points(plot: dict) -> float | None:
    """How large the cells are in a plot, given as ggrust has it. An outline is made of larger points
    under them. Without a size ggrust makes them 3."""
    sizes = []
    for layer in plot.get("layers", []):
        if layer.get("geom") != "point":
            break
        size = layer.get("size")
        sizes.append(3.0 if size is None else size)
    return round(min(sizes), 2) if sizes else None


def point_size(drawn: float | None, tune: dict) -> dict:
    """The size of the cells. How large they are `drawn` depends on how many there are, so it goes on from
    there, by smaller steps where they are small."""
    drawn = drawn or 2.4
    step = 0.2 if drawn >= 1.5 else 0.1 if drawn >= 0.5 else 0.05
    option = number("size", "Point size", None, 0.1, 12.0, step, start=drawn)
    # Once it was chosen, what is drawn is no longer what it is of itself.
    return option if tune.get("size") is not None else {**option, "unset": f"{drawn:g}"}


def bound(key, label, unset="auto"):
    """An end of an axis or the like: any number, or none."""
    return {"key": key, "label": label, "kind": "number", "default": None, "unset": unset}


def text(key, label):
    return {"key": key, "label": label, "kind": "text", "default": None}


def code(key, label, hint):
    """Python that is typed. `hint` is an example of it."""
    return {"key": key, "label": label, "kind": "code", "default": None, "unset": hint}


def choice(key, label, choices, default=None, unset="As drawn"):
    """One of a few. `unset` is what the default is called, if it is not among them."""
    choices = [{"value": value, "name": name} for value, name in choices]
    if all(c["value"] != default for c in choices):
        choices.insert(0, {"value": default, "name": unset})
    return {"key": key, "label": label, "kind": "choice", "default": default, "choices": choices}


def color(key, label, default):
    """A colour, as #rrggbb. Without a default the plot has one of its own."""
    return {"key": key, "label": label, "kind": "color", "default": default,
            "choices": [{"value": c, "name": c} for c in COLORS]}


def under(parent: str, *items) -> list[dict]:
    """Options of a layer, which are there while the layer is."""
    return [{**item, "under": parent} for item in items]


def stroke(key, ink, size, line=None) -> list[dict]:
    """What a line of a layer can have: its colour, how thick it is and how it is drawn."""
    return [color(f"{key}_color", "Colour", ink), number(f"{key}_size", "Thickness", size, 0.1, 6.0, 0.1),
            *([choice(f"{key}_linetype", "Line", LINES, line)] if line else [])]


# Where a map in 3D is seen from, in degrees, until it is turned.
TURN, TILT = -60.0, 20.0


def layer_details(view: str, facts: dict) -> list[dict]:
    """What can be changed of the layers that are added to a plot, each under its own."""
    ink = ACCENT if view == "scatter" else INK
    bars = {"tracks": ("#bfbfbf", 0.4)}.get(view, ("#ffffff", 0.6))
    points = [
        number("point_size", "Size", 0.5, 0.1, 6.0, 0.1),
        number("point_alpha", "Opacity", 0.7, 0.05, 1.0, 0.05),
        color("point_color", "Colour", INK),
    ]
    # A name in a box has no halo.
    boxed = (facts.get("tune") or {}).get("names_label")
    out = [
        *under("outline",
               number("outline_size", "Thickness", 0.3, 0.05, 2.0, 0.05),
               color("outline_color", "Colour", "#000000")),
        *under("contours", *stroke("contours", ink, 0.4, "solid"),
               number("contours_alpha", "Opacity", 1.0, 0.05, 1.0, 0.05),
               number("contours_bins", "Levels", None, 2, 40, 1, start=10)),
        *under("depth",
               number("turn", "Turn", TURN, -180.0, 180.0, 15.0),
               number("tilt", "Tilt", TILT, -90.0, 90.0, 5.0)),
        *under("names",
               number("names_size", "Size", 12, 4, 40, 1),
               color("names_color", "Colour", None),
               switch("names_bold", "Bold", True),
               switch("names_label", "Filled label"),
               *([] if boxed else [number("names_halo", "Halo width", HALO, 0.0, 5.0, 0.1)]),
               *([color("names_halo_color", "Halo colour", None)]
                 if not boxed and (facts.get("tune") or {}).get("names_halo") != 0 else [])),
        *under("points", *points),
        *under("box",
               number("box_width", "Width", 0.12, 0.02, 1.0, 0.02),
               color("box_fill", "Fill", "#ffffff"), color("box_color", "Outline", None),
               number("box_alpha", "Opacity", 1.0, 0.05, 1.0, 0.05)),
        *under("mean",
               choice("mean_shape", "Shape", SHAPES, 21),
               number("mean_size", "Size", 3.0, 0.5, 12.0, 0.5),
               *([color("mean_fill", "Fill", "#ffffff")]
                 if (facts.get("tune") or {}).get("mean_shape") != 4 else []),
               color("mean_color", "Outline", INK)),
        *under("test",
               choice("test_method", "Test", (("anova", "ANOVA"),), unset="By ranks"),
               number("test_size", "Size", None, 1.0, 14.0, 0.5, start=4.0),
               color("test_color", "Colour", INK)),
        *under("trend", *stroke("trend", ACCENT, 1.0, "solid"),
               switch("trend_band", "Confidence band", True)),
        *under("correlation",
               choice("correlation_method", "Method", (("pearson", "Pearson"), ("spearman", "Spearman"),
                                                       ("kendall", "Kendall")), "pearson"),
               number("correlation_size", "Size", None, 1.0, 14.0, 0.5, start=4.0),
               color("correlation_color", "Colour", INK)),
        *under("sides",
               color("sides_fill", "Fill", None),
               number("sides_alpha", "Opacity", None, 0.05, 1.0, 0.05, start=0.5)),
        *under("rug",
               choice("rug_sides", "At", (("bl", "Bottom and left"), ("b", "Bottom"), ("l", "Left"),
                                          ("tr", "Top and right")), "bl"),
               color("rug_color", "Colour", None),
               number("rug_alpha", "Opacity", 0.2, 0.05, 1.0, 0.05)),
        *under("counts",
               number("counts_size", "Size", None, 1.0, 14.0, 0.5, start=4.0),
               color("counts_color", "Colour", INK)),
        *under("cutoffs", *stroke("cutoffs", ACCENT, 0.7, "dashed")),
        *under("line_x", *stroke("line_x", ACCENT, 0.7, "dashed")),
        *under("line_y", *stroke("line_y", ACCENT, 0.7, "dashed")),
        *under("split", number("split_ncol", "Columns", None, 1, 12, 1, start=2)),
        *under("group_lines", *stroke("group_lines", *bars)),
        *under("group_bars", number("group_bars_size", "Thickness", 6, 1, 20, 1)),
        *under("threshold_lines", *stroke("threshold", "#3f3f3f", 0.4, "dashed")),
        *under("label",
               number("label_size", "Size", 4.0, 1.0, 12.0, 0.5),
               number("label_every", "One in", 5, 1, 20, 1)),
        *under("top_n",
               number("label_size", "Size", 4.0, 1.0, 12.0, 0.5),
               color("label_color", "Colour", INK)),
    ]
    return out


def is_on(option: dict, tune: dict) -> bool:
    """Whether what an option adds to the plot is there."""
    value = tune.get(option["key"], option["default"])
    return value is not None and value is not False and not (option["key"] == "top_n" and value == 0)


def with_details(layers: list[dict], details: list[dict], tune: dict) -> list[dict]:
    """The layers, each followed by what can be changed of it while it is there."""
    out = []
    for option in layers:
        out.append(option)
        if is_on(option, tune):
            out += [d for d in details if d["under"] == option["key"]]
    return out


# How small and how large a plot can be made.
SIDES = {"plot_width": (160, 4000), "plot_height": (120, 4000)}


# The small tabs of the panel, and the sections in each.
SHELVES = {
    "plot": ("Layout", "Place in the grid", "Comparison", "Layers", "Values"),
    "scales": ("Scales",),
    "labels": ("Labels", "Tooltips"),
    "style": ("Size", "Theme"),
    "code": ("Code",),
}


# What each option does, by its label: said in the window while the pointer rests on it,
# in a phrase of at most 40 letters that is read at a glance.
# X stands for either axis.
ABOUT = {
    "3D": "A third component as depth",
    "Against": "Condition to compare with",
    "Also show": "Extra columns or genes on hover",
    "Arguments of the plot": "Extra Python arguments",
    "Arrow colour": "Colour of the axes",
    "Arrow length": "Share of the axis they cover",
    "Arrow thickness": "Thickness of the axes",
    "At": "Sides with ticks",
    "Bins": "Number of bars",
    "Bold": "Heavier letters",
    "Box width": "Width of each box",
    "Box inside": "Median and quartiles in each violin",
    "Caption": "Small text under the plot",
    "Cells a sample needs": "Fewest cells in a sample",
    "Colour": "Colour of this layer",
    "Colour from": "Value of the first colour",
    "Colour scale": "How values become colours",
    "Colour to": "Value of the last colour",
    "Coloured by": "What the colour shows",
    "Columns": "Plots in a row",
    "Columns wide": "Width in grid columns",
    "Compare": "Condition of interest",
    "Component across": "Component on the horizontal axis",
    "Component behind": "Component on the depth axis",
    "Component up": "Component on the vertical axis",
    "Components": "Number of components",
    "Conditions": "Column with the conditions",
    "Confidence band": "95% range around the line",
    "Correlation": "Correlation and its p-value",
    "Cut at the ends": "Trim violins to the data",
    "Cutoff lines": "Lines at the filter cutoffs",
    "Decimals": "Digits after the point",
    "Densities beside": "Distributions along the edges",
    "Density contours": "Lines around crowded areas",
    "Dot size": "Scale of all the dots",
    "Drawn as": "Shape of each cell's value",
    "Expressed above": "Lowest value that counts as expressed",
    "Fade by rank": "Paler for weaker markers",
    "Fill": "Colour inside the shape",
    "Filled label": "White box behind each name",
    "Fold change": "Lowest log fold change to mark",
    "Frame": "Box around the plot",
    "Gap across": "Space between columns",
    "Gap down": "Space between rows",
    "Genes": "Number of genes",
    "Genes a group": "Markers for each group",
    "Grid lines": "Lines behind the plot",
    "Group bars": "Coloured bar for each group",
    "Groups": "Stacked, overlaid or side by side",
    "Halo colour": "Colour of the edge around the names",
    "Halo width": "Edge around the names",
    "Highly variable": "Colour of the variable genes",
    "Joined by a line": "Line through the genes of a group",
    "Layers to add": "Extra Python layers",
    "Legend": "Place of the legend",
    "Letters": "A, B, C on the plots",
    "Levels": "Number of contour lines",
    "Line": "Solid, dashed or dotted",
    "Line at X": "Straight line at a value",
    "Line thickness": "Thickness of the line",
    "Line up the panels": "Align the axes of the plots",
    "Lines between": "Lines between groups",
    "Mark the mean": "Mean of each group",
    "Method": "Kind of correlation",
    "Name size": "Text size of the gene names",
    "Name the groups": "Group names beside the genes",
    "Named genes": "Number of genes with names",
    "Names on cells": "Group names on the map",
    "Notches": "Uncertainty of the median",
    "Number them": "Number of each component",
    "One fill for all": "Replaces the palette",
    "One in": "Components from one number to the next",
    "One scale for all": "Same axis for every group",
    "Only above": "Hide cells below a value",
    "Opacity": "Lower to see through",
    "Other genes": "Colour of the other genes",
    "Outlier opacity": "Lower to see through",
    "Outlier size": "Size of the cells beyond the whiskers",
    "Outline": "Colour of the edge",
    "Outline the cells": "Dark rim around the cells",
    "Overlap": "How far the ridges overlap",
    "P-value": "Highest adjusted p-value to mark",
    "Paired by sample": "Same donors in both conditions",
    "Point and line colour": "Colour of the curve",
    "Point opacity": "Lower to see through",
    "Point size": "Size of each cell",
    "Points": "Every cell as a point",
    "Quartile lines": "Lines at the median and quartiles",
    "Read from": "Counts or normalised values",
    "Reverse colours": "Flip the colour order",
    "Rows tall": "Height in grid rows",
    "Same unit both ways": "Equal steps on both axes",
    "Samples": "Column with the samples",
    "Scale to 0–1": "Compare patterns, not amounts",
    "Shape": "Shape of the mark",
    "Share equal legends": "One legend for equal ones",
    "Show on hover": "Values under the pointer",
    "Size": "Size of this layer",
    "Size of text and marks": "Scale of text, points and lines",
    "Smoothing": "Higher for smoother curves",
    "Split by": "One plot for each group",
    "Subtitle": "Smaller text under the title",
    "Swap the axes": "Turn the plot on its side",
    "Test": "Statistical test between groups",
    "Test the groups": "P-values between groups",
    "Text size": "Size of all text",
    "Theme": "Background and frame style",
    "Thickness": "Thickness of the line",
    "Threshold lines": "Lines at the cutoffs",
    "Ticks at the edges": "One tick for each cell",
    "Tilt": "Seen from above or below",
    "Tissue image": "Microscope image behind the cells",
    "Title": "Text over the plot",
    "Trend": "Line through the cells",
    "Width": "Width of this layer",
    "Height": "Height of this layer",
    "Widths": "What the width stands for",
    "Write the counts": "Number of cells on each bar",
    "X axis": "Title of the axis",
    "X from": "Start of the axis",
    "X scale": "Linear, log or root",
    "X text": "Angle of the names",
    "X to": "End of the axis",
    "Turn": "Angle around the upright axis",
}


def about(option: dict) -> str | None:
    """What an option does. Of the lines of a tip, which are called as columns are, only that
    they can be left out."""
    if option["key"].startswith("tip:"):
        return "Show it on hover"
    return ABOUT.get(option["label"], ABOUT.get(re.sub(r"\bY\b", "X", option["label"])))


def section(title: str, options: list[dict]) -> dict:
    """Options that belong together, on the shelf they are looked for."""
    shelf = next(shelf for shelf, titles in SHELVES.items() if title in titles)
    return {"title": title, "shelf": shelf, "options": [{**o, "about": about(o)} for o in options]}


def size_options(width: int, height: int) -> dict:
    """What a plot is laid out in. It fills the window where nothing is set."""
    return section("Size", [
        number(key, label, None, *SIDES[key], 20, start=start)
        for key, label, start in (("plot_width", "Width", width), ("plot_height", "Height", height))
    ])


def sized(tune: dict | None, width: int, height: int) -> tuple[int, int]:
    """The size a plot is drawn at, where the window has this much room."""
    def side(key, room):
        value = (tune or {}).get(key)
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            return room
        return int(min(max(value, SIDES[key][0]), SIDES[key][1]))

    return side("plot_width", width), side("plot_height", height)


def grid_options(count: int, columns: int, size: float = 1) -> list[dict]:
    """The sections for a grid of plots."""
    return [
        section("Layout", [
            number("ncol", "Columns", None, 1, 12, 1, start=columns),
            number("text_size", "Size of text and marks", None, 0.4, 1.6, 0.1, start=size),
            switch("align", "Line up the panels"),
            switch("collect", "Share equal legends"),
            number("hspace", "Gap across", None, 0, 120, 4, start=8),
            number("vspace", "Gap down", None, 0, 120, 4, start=8),
        ]),
        section("Labels", [
            choice("tags", "Letters", (("A", "A, B, C"), ("a", "a, b, c"), ("1", "1, 2, 3"),
                                       ("I", "I, II, III")), unset="None"),
            text("title", "Title"), text("subtitle", "Subtitle"), text("caption", "Caption"),
        ]),
    ]


def tip_options(labels: list[str], cells: bool, decimals: bool, trouble: str | None = None) -> dict:
    """What is said of a mark under the pointer. `labels` are the lines the plot has of itself,
    `cells` whether its marks are cells, of which anything known can be said, and `decimals`
    whether any of it has some."""
    also = {"key": "tip_also", "label": "Also show", "kind": "names", "default": None, "trouble": trouble}
    return section("Tooltips", [
        switch("tips", "Show on hover", True),
        *under("tips", *(switch(f"tip:{name}", name, True) for name in labels),
               *([number("tip_digits", "Decimals", None, 0, 6, 1, start=2)] if decimals else []),
               *([also] if cells else [])),
    ])


def place_options() -> dict:
    """How much of the grid one of its plots takes."""
    return section("Place in the grid", [
        number("grid_cols", "Columns wide", 1, 1, 6, 1),
        number("grid_rows", "Rows tall", 1, 1, 6, 1),
    ])


def design(spans: list[tuple[int, int]], columns: int) -> str:
    """The layout of a grid, a character a cell: each plot goes to the first place with
    room for it, row by row."""
    marks = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
    rows: list[list[str]] = []
    for mark, (wide, tall) in zip(marks, spans):
        wide, top = min(wide, columns), 0
        while True:
            while len(rows) < top + tall:
                rows.append(["#"] * columns)
            left = next((
                x for x in range(columns - wide + 1)
                if all(rows[y][i] == "#" for y in range(top, top + tall) for i in range(x, x + wide))
            ), None)
            if left is not None:
                break
            top += 1
        for y in range(top, top + tall):
            rows[y][left:left + wide] = mark * wide
    while rows and set(rows[-1]) == {"#"}:
        rows.pop()
    return "\n".join("".join(row) for row in rows)


def comparison(facts: dict) -> list[dict]:
    """What is compared with what, where samples of two conditions are."""
    if not facts.get("condition"):
        return []

    def among(key, label, names, now):
        return choice(key, label, [(n, n) for n in names], now)

    levels = facts["levels"]
    return [
        among("sample", "Samples", facts["samples"], facts["sample"]),
        among("condition", "Conditions", facts["conditions"], facts["condition"]),
        *([among("treated", "Compare", [n for n in levels if n != facts["control_now"]], facts["treated"]),
           among("control", "Against", levels, facts["control"])] if len(levels) > 1 else []),
        *([switch("paired", "Paired by sample", facts["paired"])] if facts["pairs"] else []),
        number("least_cells", "Cells a sample needs", LEAST_CELLS, 1, 1000, 5),
    ]


def options(view: str, facts: dict) -> list[dict]:
    """The sections for a plot.

    `facts`: `by` is what the cells are coloured by ("groups", "numbers" or None), `gene`
    whether that is a gene, `image` whether there is one of the tissue, `genes` how many genes are chosen, `panels` how many plots it
    is made of, `width` of the embedding, `columns` that group the cells, the `layers` of
    values and the `layer` used. `theme` is that of the plot as drawn, which says what the
    look of it is already, and `point` how large its cells are; they are not known before there is a plot. `tune` is what was
    changed: an option that would do nothing because of it is not listed.
    """
    genes, panels = facts["genes"], facts["panels"]
    # Only points can be drawn in depth: no text, no contours, and no plane to measure in.
    can_be_deep = view == "embedding" and facts["width"] > 2 and not facts["tissue"]
    deep = can_be_deep and bool((facts.get("tune") or {}).get("depth"))
    columns = [(name, name) for name in facts["columns"]]
    split = choice("split", "Split by", columns, unset="Nothing")
    alpha = number("alpha", "Opacity", 1.0, 0.05, 1.0, 0.05)
    size = point_size(facts.get("point"), facts.get("tune") or {})
    # Its places are those of the first two components.
    flat = [(facts.get("tune") or {}).get(key, usual) for key, usual in (("across", 1), ("up", 2))]
    tissue = [switch("tissue", "Tissue image", True)] if facts["image"] and flat == [1, 2] else []
    means = [
        switch("mean", "Mark the mean"),
        switch("test", "Test the groups"),
    ]
    layers = {
        "embedding": [
            size, alpha, *tissue,
            switch("outline", "Outline the cells"),
            *([] if deep else [switch("contours", "Density contours")]),
            *([switch("depth", "3D")] if can_be_deep else []),
            *([split] if columns else []),
        ],
        "density": [
            size, *tissue, number("adjust", "Smoothing", 1.0, 0.1, 5.0, 0.1),
            *([choice("group_by", "Split by", columns, unset="Nothing")] if columns else []),
        ],
        "genes": [size, alpha, *tissue, switch("outline", "Outline the cells"),
                  switch("contours", "Density contours")],
        "blend": [size, alpha, *tissue],
        "elbow": [
            {**number("n_pcs", "Components", None, 2, max(facts["components"] - 1, 2), 1,
                      start=facts["components"]), "unset": "all"},
            switch("label", "Number them"),
            choice("linetype", "Line", (("solid", "Solid"), ("dashed", "Dashed"),
                                        ("dotted", "Dotted")), "dashed"),
            number("size", "Point size", 4.0, 0.5, 12.0, 0.5),
            number("line_size", "Line thickness", 1.0, 0.1, 6.0, 0.1),
            color("geom_color", "Point and line colour", INK),
            number("alpha", "Point opacity", 1.0, 0.05, 1.0, 0.05),
        ],
        "violin": [
            switch("points", "Points", True),
            switch("box", "Box inside"),
            switch("quantile_lines", "Quartile lines"),
            *means,
            choice("scale", "Widths", (("area", "Equal areas"), ("width", "Equal widths"),
                                       ("count", "By cells")), "area"),
            number("adjust", "Smoothing", 1.0, 0.1, 5.0, 0.1),
            switch("trim", "Cut at the ends", True),
            alpha,
            bound("threshold", "Only above", "none"),
            *([split] if columns else []),
        ],
        "box": [
            switch("points", "Points"),
            switch("notch", "Notches"),
            *means,
            number("width", "Width", 0.75, 0.05, 1.0, 0.05),
            alpha,
            bound("threshold", "Only above", "none"),
            *([split] if columns else []),
        ],
        "ridge": [
            number("scale", "Overlap", 2.0, 0.2, 8.0, 0.2),
            alpha,
            bound("threshold", "Only above", "none"),
        ],
        "histogram": [
            number("bins", "Bins", 30, 2, 200, 1),
            choice("position", "Groups", (("stack", "Stacked"), ("identity", "Overlaid"),
                                          ("dodge", "Side by side"), ("fill", "As shares")),
                   "stack"),
            alpha,
            bound("threshold", "Only above", "none"),
            *([split] if columns else []),
        ],
        "sizes": [switch("counts", "Write the counts"), alpha],
        "shares": [
            *([choice("sample", "Samples", [(n, n) for n in facts["samples"]], facts["sample"])]
              if facts.get("sample") else []),
            *([choice("split", "Conditions", [(n, n) for n in facts["conditions"]],
                      unset="Not shown")] if facts.get("conditions") else []),
            alpha,
        ],
        "dotplot": [
            number("size_scale", "Dot size", 1.0, 0.2, 3.0, 0.1),
            number("expression_threshold", "Expressed above", 0.0, 0.0, 1000.0, 0.5),
            switch("rectangle", "Frame", True),
        ],
        "heatmap": [
            choice("scale_axis", "Scale to 0–1", ((0, "Each gene"), (1, "Each cell")),
                   unset="No"),
            switch("group_bars", "Group bars", True),
            switch("group_lines", "Lines between", True),
        ],
        "matrix": [
            choice("scale_axis", "Scale to 0–1", ((0, "Each gene"), (1, "Each group")),
                   unset="No"),
            switch("group_lines", "Lines between", True),
        ],
        "stacked": [
            choice("scale", "Widths", (("width", "Equal widths"), ("area", "Equal areas"),
                                       ("count", "By cells")), "width"),
            choice("fill_statistic", "Coloured by", (("median", "Median"), ("mean", "Mean")),
                   "median"),
            switch("rectangle", "Frame", True),
        ],
        "tracks": [
            choice("geom", "Drawn as", (("bar", "Bars"), ("area", "Areas")), "bar"),
            switch("group_bars", "Group bars", True),
            switch("group_lines", "Lines between", True),
        ],
        "volcano": [
            number("logfoldchange_threshold", "Fold change", 1.0, 0.0, 10.0, 0.25),
            choice("pvalue_threshold", "P-value", ((0.05, "0.05"), (0.01, "0.01"),
                                                   (0.001, "0.001"), (1e-5, "0.00001"),
                                                   (1e-10, "1e-10")), 0.05),
            switch("threshold_lines", "Threshold lines", True),
            number("top_n", "Named genes", 10, 0, 60, 1),
            number("size", "Point size", 2.0, 0.2, 10.0, 0.2),
            number("alpha", "Opacity", 0.8, 0.05, 1.0, 0.05),
        ],
        "markers": [
            number("n_genes", "Genes", 10, 1, 40, 1),
            number("text_size", "Name size", 4.0, 1.0, 12.0, 0.5),
            switch("rank_color", "Fade by rank"),
            switch("line", "Joined by a line"),
            number("ncol", "Columns", 3, 1, 10, 1),
            switch("share_axis", "One scale for all"),
        ],
        "quality": [
            switch("points", "Points", True),
            switch("box", "Box inside"),
            switch("quantile_lines", "Quartile lines"),
            color("geom_fill", "Fill", None),
            color("geom_color", "Outline", None),
            number("adjust", "Smoothing", 1.0, 0.1, 5.0, 0.1),
            switch("trim", "Cut at the ends", True),
        ],
        "scatter": [
            size, alpha,
            choice("trend", "Trend", (("lm", "Straight line"), ("loess", "Curve")),
                   unset="None"),
            switch("correlation", "Correlation"),
            switch("contours", "Density contours"),
            switch("sides", "Densities beside"),
            switch("rug", "Ticks at the edges"),
        ],
        "pair": [
            size, alpha,
            choice("trend", "Trend", (("lm", "Straight line"), ("loess", "Curve")),
                   unset="None"),
            switch("correlation", "Correlation"),
            switch("contours", "Density contours"),
            switch("rug", "Ticks at the edges"),
            *([split] if columns else []),
        ],
        "variable": [
            size, alpha,
            color("varied_color", "Highly variable", CHOSEN["varied_color"]),
            color("other_color", "Other genes", CHOSEN["other_color"]),
        ],
        "highest": [
            number("n", "Genes", 20, 2, 60, 1),
            color("fill", "One fill for all", None),
            color("geom_color", "Outline", INK),
            number("width", "Box width", 0.75, 0.05, 1.0, 0.05),
            alpha,
            number("outlier_size", "Outlier size", 0.2, 0.1, 6.0, 0.1),
            number("outlier_alpha", "Outlier opacity", 0.5, 0.05, 1.0, 0.05),
        ],
    }["volcano" if view == "conditions" else view]
    if view in TABLES and not genes:
        layers = [number("n_genes", "Genes a group", 3, 1, 20, 1), *layers,
                  switch("key_labels", "Name the groups", True)]
    if view == "embedding" and facts.get("labels") and facts["by"] == "groups" and not deep:
        # Turned on by the button over the plot, for every plot of cells.
        layers.append(switch("names", "Names on cells", True))
    if view in MAPS and facts.get("arrows") and not deep:
        # The button over the plot has them on or off, for every map.
        layers = [*layers, number("arrow_length", "Arrow length", 0.25, 0.05, 1.0, 0.05),
                  number("arrow_size", "Arrow thickness", 1.0, 0.2, 5.0, 0.2),
                  color("arrow_color", "Arrow colour", None)]
    if facts.get("cutoffs"):
        layers.append(switch("cutoffs", "Cutoff lines", True))
    axes = AXES.get(view, "")
    if view not in ("quality", "highest"):
        layers = layers + [bound(f"line_{a}", f"Line at {a.upper()}", "none") for a in axes]
    if panels > 1 and view in ("genes", *SPREADS):
        layers = layers + [number("ncol", "Columns", None, 1, 12, 1, start=facts["ncol"])]

    # Which of the layers of the file the values are read from.
    reads = view in ("genes", "blend", "pair") or (view in TABLES and genes) or (
        view == "embedding" and facts["gene"]) or (view in SPREADS and genes)
    values = []
    if reads and len(facts["layers"]) > 1:
        values = [choice("values", "Read from", [(n, n) for n in facts["layers"]],
                         facts["layer"], unset="The main matrix")]

    scales = []
    if view in MAPS and not deep:
        scales.append(switch("fixed", "Same unit both ways", facts["tissue"]))
    if view == "embedding" and facts["width"] > 2:
        scales += [
            number("across", "Component across", 1, 1, facts["width"], 1),
            number("up", "Component up", 2, 1, facts["width"], 1),
        ]
    if deep:
        scales.append(number("behind", "Component behind", 3, 1, facts["width"], 1))
    for a in axes:
        name = a.upper()
        if a == "x" and facts.get("counted"):
            # Means of counts are drawn so from the start.
            scales.append(choice("x_trans", "X scale", (("identity", "Linear"), *TRANSFORMS), "log10"))
        else:
            scales.append(choice(f"{a}_trans", f"{name} scale", TRANSFORMS, unset="Linear"))
        if view != "quality":
            scales += [bound(f"{a}_from", f"{name} from"), bound(f"{a}_to", f"{name} to")]
    if view in ("violin", "box", "histogram", "sizes", "shares"):
        scales.append(switch("flip", "Swap the axes"))
    if view in RAMPS and (view != "embedding" or facts["by"] == "numbers"):
        scales += [
            choice("c_trans", "Colour scale", TRANSFORMS[:2], unset="Linear"),
            bound("c_from", "Colour from"), bound("c_to", "Colour to"),
            switch("c_reverse", "Reverse colours"),
        ]

    labels = [text("title", "Title"), text("subtitle", "Subtitle"), text("caption", "Caption")]
    if panels == 1:
        labels += [text("x_label", "X axis"), text("y_label", "Y axis")]
        if view not in ("elbow", "highest", "sizes", *SPREADS) and (
            view != "embedding" or facts["by"]):
            labels.append(text("legend_title", "Legend"))

    drawn = facts.get("theme") or {}
    known = "theme" in facts
    blank = (drawn.get("panel_grid") or {}).get("blank", drawn.get("name") == "classic")
    # The panels of the marker genes are framed.
    now = drawn.get("name") or ("bw" if view == "markers" else None)
    # Many genes are written upright without the theme saying so.
    usual = 90 if view in ("heatmap", "matrix") and not genes else 0
    upright = (drawn.get("axis_text_x") or {}).get("angle", usual)
    look = [
        choice("theme", "Theme", THEMES, now),
        # The names of the genes have a size of their own there.
        *([] if view == "markers" else [number("text_size", "Text size", None, 5, 40, 1, start=12)]),
        switch("grid", "Grid lines", not blank if known else None),
    ]
    if view not in ("quality", "elbow", "markers", "highest", "tracks") and (
        view != "embedding" or facts["by"]):
        look.append(choice("legend", "Legend", (
            ("right", "Right"), ("left", "Left"), ("top", "Top"), ("bottom", "Bottom"),
            ("none", "Hidden")), drawn.get("legend_position", "right") if known else None))
    if view in ("violin", "box", "sizes", "shares", *TABLES):
        look.append(choice("x_angle", "X text", ((0, "Level"), (45, "Slanted"), (90, "Upright")),
                           upright if known else None))

    tune = facts.get("tune") or {}
    layers = with_details(layers, layer_details(view, facts), tune)
    trouble = facts.get("trouble") or {}
    typed = [
        code("kwargs", "Arguments of the plot", "size=2, alpha=0.4"),
        code("layers", "Layers to add", "stream()" if view in MAPS else "geom_rug() + theme_bw()"),
    ]
    typed = [{**o, "trouble": trouble.get(o["key"])} for o in typed]
    if layers_typed := tune.get("layers"):
        # Each on its own, by the text they were read from, so that one can be taken away.
        try:
            typed[1]["pieces"] = {layers_typed: [one.text for one in typed_layers(layers_typed)]}
        except ValueError:
            pass
    found = (("Comparison", comparison(facts)), ("Layers", layers), ("Code", typed), ("Values", values), ("Scales", scales),
             ("Labels", labels), ("Theme", look))
    idle = set()
    if tune.get("legend") == "none" or (
        view == "embedding" and facts.get("labels") and facts["by"] == "groups"
        and tune.get("names", True) and not deep):
        idle.add("legend_title")
    return [
        section(title, [o for o in items if o["key"] not in idle])
        for title, items in found if items
    ]


def cleaned(sections: list[dict], tune: dict | None) -> dict:
    """What was changed, without what is not for this plot, makes no sense or is as usual."""
    out = {}
    for option in (o for s in sections for o in s["options"]):
        value = (tune or {}).get(option["key"])
        if value is None or value == option["default"]:
            continue
        kind = option["kind"]
        if kind == "number":
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                continue
            if option.get("step") is not None:
                value = min(max(value, option["low"]), option["high"])
                if isinstance(option["step"], int):
                    value = int(value)
        elif kind == "color":
            if not (isinstance(value, str) and re.fullmatch("#[0-9a-fA-F]{6}", value)):
                continue
        elif kind == "switch" and not isinstance(value, bool):
            continue
        elif kind in ("text", "code", "names") and not (isinstance(value, str) and value.strip()):
            continue
        elif kind == "choice" and all(c["value"] != value for c in option["choices"]):
            continue
        out[option["key"]] = value
    return out


# --------------------------------------------------------------------------------------
# Applied
# --------------------------------------------------------------------------------------


class Call:
    """A call of ggrust, to be made on a plot or written down."""

    def __init__(self, name: str, /, *args, **options) -> None:
        self.name, self.args, self.options = name, args, options

    def on(self, plot):
        import ggrust

        def made(value):
            return value.on(plot) if isinstance(value, Call) else value

        return getattr(ggrust, self.name)(
            *map(made, self.args), **{k: made(v) for k, v in self.options.items()}
        )

    def write(self, plot: str) -> str:
        def said(value) -> str:
            return value.write(plot) if isinstance(value, Call) else repr(value)

        inside = [*map(said, self.args), *(f"{k}={said(v)}" for k, v in self.options.items())]
        return f"ggrust.{self.name}({', '.join(inside)})"


class Column(Call):
    """The column the plot has on an axis."""

    def __init__(self, axis: str) -> None:
        self.axis = axis

    def on(self, plot):
        import cellestial as cl

        return cl.get_mapping(plot)[self.axis]

    def write(self, plot: str) -> str:
        return f'cl.get_mapping({plot})["{self.axis}"]'


class Themed(Call):
    """A theme by name, with what the plot itself had set kept: a theme replaces it all."""

    def on(self, plot):
        import ggrust

        kept = {k: v for k, v in plot.as_dict().get("theme", {}).items() if k != "name"}
        return super().on(plot) + ggrust.theme(**kept)

    def write(self, plot: str) -> str:
        return (f"{super().write(plot)} + ggrust.theme(**{{\n    k: v for k, v in "
                f'{plot}.as_dict().get("theme", {{}}).items() if k != "name"\n}})')


ARGUMENTS = {
    "arrow_length", "arrow_size", "arrow_color", "size", "alpha", "outline", "adjust", "group_by", "n_pcs", "label", "linetype", "points",
    "point_size", "point_alpha", "point_color", "quantile_lines", "scale", "trim", "threshold", "notch",
    "width", "bins", "position", "size_scale", "expression_threshold", "rectangle",
    "scale_axis", "group_bars", "group_lines", "fill_statistic", "geom", "n_genes",
    "key_labels", "logfoldchange_threshold", "pvalue_threshold", "threshold_lines", "top_n",
    "label_size", "label_color", "text_size", "group_lines_color", "group_lines_size",
    "group_bars_size", "threshold_color", "threshold_size", "threshold_linetype", "rank_color", "line", "share_axis", "n",
    "geom_fill", "geom_color", "fill", "line_size", "label_every", "outlier_size", "outlier_alpha",
}


# The layers of Cellestial, which are typed without `cl.` as those of ggrust are.
LAYERS = ("arrow_axis", "borders", "bracket", "cluster_outlines", "highlight", "ondata_legend", "stream")
# What the script needs for the names in typed code.
IMPORTS = ["from ggrust import *", f"from cellestial import {', '.join(LAYERS)}"]


@functools.cache
def vocabulary() -> dict:
    """The names that typed code can use. Python's own that open files or run programs
    are not among them: a plot needs none, and it may be code copied from somewhere."""
    import builtins

    import cellestial as cl
    import ggrust
    import polars as pl

    plain = ("abs", "bool", "dict", "float", "int", "len", "list", "max", "min", "range", "round",
             "set", "sorted", "str", "sum", "tuple", "zip")
    return {
        **{name: getattr(ggrust, name) for name in ggrust.__all__},
        **{name: getattr(cl, name) for name in LAYERS},
        "cl": cl, "ggrust": ggrust, "pl": pl,
        "__builtins__": {name: getattr(builtins, name) for name in plain},
    }


# The kinds of things there are to add, by how their names begin.
KINDS = (("Layers", ("geom_",)), ("Statistics", ("stat_",)), ("Scales", ("scale_",)),
         ("Themes", ("theme", "flavor_")),
         ("Axes and labels", ("coord_", "facet_", "guides", "labs", "lims", "xlim", "ylim", "xlab", "ylab",
                              "ggtitle", "expand_limits", "annotat")))
# What a call needs, or does nothing without, to start from. What is between the marks is what
# there is to change, and is selected in the field.
STARTS = {
    "annotate": "'text', x=0, y=0, label='«Text»'", "cluster_outlines": "[«{groups}»]",
    "expand_limits": "y=«0»", "facet_grid": "x='«{group}»'", "facet_wrap": "'«{group}»'", "geom_abline": "intercept=0, slope=«1»",
    "geom_band": "ymin=«0, ymax=1», alpha=0.2", "geom_function": "fun=lambda x: «x»",
    "geom_hline": "yintercept=«0»", "geom_label": "aes(label='«{label}»')",
    "geom_label_repel": "aes(label='«{label}»')", "geom_text": "aes(label='«{label}»')",
    "geom_text_repel": "aes(label='«{label}»')", "geom_rect": "xmin=«0, xmax=1, ymin=0, ymax=1», alpha=0.2",
    "geom_segment": "x=«0, y=0, xend=1, yend=1»", "geom_curve": "x=«0, y=0, xend=1, yend=1»",
    "geom_vline": "xintercept=«0»", "ggtitle": "'«Title»'", "guides": "color='«none»', fill='none'",
    "highlight": "[«{groups}»]", "labs": "title='«Title»'", "lims": "x=(«0, 10»), y=(0, 10)",
    "scale_color_gradientn": "colors=[«'#ffffff', '#e4572e'»]", "scale_fill_gradientn": "colors=[«'#ffffff', '#e4572e'»]",
    "scale_color_stepsn": "colors=[«'#ffffff', '#e4572e'»]", "scale_fill_stepsn": "colors=[«'#ffffff', '#e4572e'»]",
    "scale_color_manual": "values=[«{colors}»]", "scale_fill_manual": "values=[«{colors}»]",
    "scale_size_manual": "values=[«1, 2, 3»]", "scale_x_continuous": "breaks=[«0, 5, 10»]",
    "scale_y_continuous": "breaks=[«0, 5, 10»]", "theme": "legend_position='«bottom»'",
    "xlab": "'«Name»'", "ylab": "'«Name»'", "xlim": "«0, 10»", "ylim": "«0, 10»",
}
# Not listed, for they work on none of the plots here, or change none: they want columns that
# the data of a plot has not, or a package that is not here. They can be typed.
UNLISTED = {
    "coord_3d", "facet_null", "flavor_standard", "geom_blank", "geom_bracket", "geom_bracket_dodge",
    "geom_contour", "geom_contour_filled", "geom_contourf", "geom_crossbar", "geom_errorbar",
    "geom_linerange", "geom_pointrange", "geom_qq", "geom_qq_line", "geom_ribbon", "geom_streamline",
    "geom_surface", "scale_color_cmapmpl", "scale_fill_cmapmpl", "stat_qq", "stat_qq_line",
    "stat_streamline", "stat_summary_2d", "theme_defaults",
}
# Those worth a look for a kind of plot, which are offered before anything is typed. No colours
# of groups: the palette of the window changes them in the panel too.
_ON_MAP = ("geom_density_2d", "geom_rug", "theme_void", "coord_equal")
_ON_TABLE = ("scale_fill_viridis", "scale_fill_distiller", "coord_flip", "theme_minimal")
FIRST = {
    "embedding": ("cluster_outlines", "highlight", "geom_mark_hull", *_ON_MAP),
    "genes": (*_ON_MAP, "scale_color_viridis"), "density": (*_ON_MAP, "scale_color_viridis"), "blend": _ON_MAP,
    **dict.fromkeys(("violin", "box"), ("bracket", "stat_summary", "stat_compare_means", "geom_hline",
                                        "scale_y_sqrt", "coord_flip")),
    **dict.fromkeys(("ridge", "histogram"), ("geom_vline", "geom_rug", "scale_x_sqrt")),
    **dict.fromkeys(("dotplot", "heatmap", "matrix", "stacked"), _ON_TABLE),
    "volcano": ("geom_hline", "geom_vline", "geom_rug", "annotate", "theme_classic"),
    "sizes": ("geom_hline", "scale_y_log10", "coord_flip", "coord_polar"),
    "shares": ("coord_flip", "theme_classic"),
    "scatter": ("geom_density_2d", "geom_smooth", "stat_cor", "geom_hline", "geom_vline", "scale_x_log10",
                "scale_y_log10"),
    "pair": ("geom_smooth", "geom_density_2d", "geom_hline", "geom_vline", "facet_wrap"),
    "variable": ("geom_hline", "geom_vline", "scale_x_sqrt", "theme_classic"),
    "quality": ("geom_hline", "stat_summary", "scale_y_log10", "coord_flip"),
    "elbow": ("geom_vline", "geom_area", "scale_y_log10", "theme_classic"),
    "conditions": ("geom_hline", "geom_vline", "geom_rug", "annotate", "theme_classic"),
}


@functools.cache
def catalogue() -> list[dict]:
    """What there is to add to a plot: ggrust's and Cellestial's own names, and what they say of them."""
    import inspect

    names: dict[int, list[str]] = {}
    for name, made in vocabulary().items():
        if callable(made) and not name.startswith("__"):
            names.setdefault(id(made), []).append(name)
    out = []
    for same in names.values():
        # Written in several ways, it is listed once, by the longest and as ggrust spells colour.
        name, *others = sorted(same, key=lambda n: ("colour" in n, -len(n), n))
        kind = "Cellestial" if name in LAYERS else next((k for k, starts in KINDS if name.startswith(starts)), None)
        if kind is None or name in UNLISTED:
            continue
        needed = (p for p in inspect.signature(vocabulary()[name]).parameters.values()
                  if p.default is p.empty and p.kind not in (p.VAR_POSITIONAL, p.VAR_KEYWORD))
        if name not in STARTS and any(needed):
            continue
        first = " ".join((inspect.getdoc(vocabulary()[name]) or "").split("\n\n")[0].split())
        out.append({"name": name, "kind": kind, "also": others, "about": first.replace("`", "")})
    order = ["Cellestial", *(kind for kind, _ in KINDS)]
    return sorted(out, key=lambda one: (order.index(one["kind"]), one["name"]))


def to_add(view: str, shown: set[str] | None, facts: dict[str, str]) -> list[dict]:
    """The catalogue for one plot, with the code each starts from: what is before the value to
    change, the value, and what is after. `shown` is what its layers show things by, as colour
    or size: a scale of anything else would do nothing. `facts` fill in the marks of `STARTS`."""
    out = []
    for one in catalogue():
        name = one["name"]
        scale = re.match("scale_([a-z]+)_", name)
        if scale and shown is not None and scale[1] not in shown | {"x", "y"}:
            continue
        if name == "geom_pwc" and view in (*MAPS, "scatter", "pair", "variable", "volcano", "elbow", "markers"):
            # It compares each two of what is along x, which are groups in other plots.
            continue
        before, _, rest = STARTS.get(name, "").format(**facts).partition("«")
        value, _, after = rest.partition("»")
        out.append({**one, "first": name in FIRST.get(view, ("theme_classic", "theme_minimal", "labs")),
                    "before": f"{name}({before}", "value": value, "after": f"{after})"})
    return out


class Typed:
    """A piece of typed code: a value in the window, and itself in the script."""

    def __init__(self, node: ast.expr) -> None:
        self.text = ast.unparse(node)

    def value(self):
        return eval(self.text, dict(vocabulary()))  # noqa: S307 (typed by the user to be run)

    def __repr__(self) -> str:
        return self.text

    # As a `Call` is.
    name = ""

    def on(self, plot):
        return self.value()

    def write(self, plot: str) -> str:
        return self.text


def typed_arguments(text: str) -> dict[str, Typed]:
    """`size=2, alpha=0.4`, by name."""
    try:
        call = ast.parse(f"plot({text}\n)", mode="eval").body
    except SyntaxError:
        call = None
    if (not isinstance(call, ast.Call) or not isinstance(call.func, ast.Name) or call.args
            or any(k.arg is None for k in call.keywords)):
        raise ValueError("Write arguments as name=value, with commas between them: size=2, alpha=0.4")
    return {k.arg: Typed(k.value) for k in call.keywords}


def typed_layers(text: str) -> list[Typed]:
    """`stream() + theme_bw()`, one by one. A + before the first is as good as none."""
    try:
        node = ast.parse(text.strip().lstrip("+").strip(), mode="eval").body
    except SyntaxError as error:
        raise ValueError(
            "Write layers as they are added to a plot: stream() + theme_bw()"
        ) from error
    out = []
    # With commas between them they are as good, and one more may follow with a +.
    for one in node.elts if isinstance(node, ast.Tuple) else [node]:
        added = []
        while isinstance(one, ast.BinOp) and isinstance(one.op, ast.Add):
            added.insert(0, Typed(one.right))
            one = one.left
        out += [Typed(one), *added]
    return out


def in_depth(tune: dict) -> tuple[int, int, int]:
    """The components of a map in 3D: across, behind and up. Cellestial has the components up to
    the highest of the two it is given, so the highest has to be one of them."""
    across, up, behind = tune.get("across", 1), tune.get("up", 2), tune.get("behind", 3)
    return (across, up, behind) if up > max(across, behind) else (across, behind, up)


def seen_from(tune: dict) -> Call:
    return Call("coord_3d", azimuth=tune.get("turn", TURN), elevation=tune.get("tilt", TILT))


def arguments(view: str, tune: dict, write: bool = False) -> dict:
    """What the function that draws the plot is told. To be written, what was typed is left
    as it is."""
    out = _arguments(view, tune)
    for name, typed in typed_arguments(tune.get("kwargs", "")).items():
        out[name] = typed if write else typed.value()
    return out


def _arguments(view: str, tune: dict) -> dict:
    out = {k: v for k, v in tune.items() if k in ARGUMENTS}
    if view != "markers":
        # Of every other plot it is the size of the text around it.
        out.pop("text_size", None)
    if tune.get("quantile_lines"):
        out["quantiles"] = [0.25, 0.5, 0.75]
    if tune.get("split") and view != "shares":
        out["add_keys"] = [tune["split"]]
    if view == "embedding" and tune.get("depth"):
        out["xy"] = in_depth(tune)[:2]
    elif view == "embedding" and ("across" in tune or "up" in tune):
        out["xy"] = (tune.get("across", 1), tune.get("up", 2))
    if tune.get("outline"):
        # Cellestial fades outlined cells unless it is told, and the panel would still say 1.
        out.setdefault("alpha", 1.0)
    if "outline_size" in tune:
        # The rim, and the gap between it and the cells.
        out["outline_width"] = (tune["outline_size"], 0.05)
    if "outline_color" in tune:
        out["outline_color"] = (tune["outline_color"], "white")
    if "names_size" in tune:
        out["ondata_size"] = tune["names_size"]
    if "names_color" in tune:
        out["ondata_color"] = tune["names_color"]
    if "names_bold" in tune:
        out["ondata_fontface"] = "plain"
    if tune.get("names_label"):
        out["ondata_label"] = True
    if "names_halo" in tune:
        out["halo_width"] = tune["names_halo"]
    if "names_halo_color" in tune:
        out["halo_color"] = tune["names_halo_color"]
    if view == "markers" and "ncol" in tune:
        out["ncol"] = tune["ncol"]
    return out


def additions(view: str, tune: dict, plot, colors) -> list[Call | Typed]:
    """What is added to the plot, or to each of those it is made of.

    `colors` gives the colours of its scale of numbers, and that scale's name.
    """
    import cellestial as cl

    def across(**more) -> Call:
        return Call("aes", x=Column("x"), y=Column("y"), **more)

    def had(**options) -> dict:
        """Options by the key of the tune they are from; those not changed are left out."""
        return {k: tune[key] for k, key in options.items() if key in tune}

    out = []
    if tune.get("box"):
        out.append(Call("geom_boxplot", across(), **{
            "width": 0.12, "fill": "white", "outlier_alpha": 0,
            **had(width="box_width", fill="box_fill", color="box_color", alpha="box_alpha")}))
    if tune.get("mean"):
        out.append(Call("stat_summary", across(), **{
            "fun": "mean", "geom": "point", "size": 3, "shape": 21, "fill": "white", "color": INK,
            **had(size="mean_size", shape="mean_shape", fill="mean_fill", color="mean_color")}))
    if tune.get("test"):
        out.append(Call("stat_compare_means", across(), **{
            "color": INK, **had(method="test_method", size="test_size", color="test_color")}))
    if tune.get("contours"):
        out.append(Call("geom_density_2d", across(), **{
            "color": ACCENT if view == "scatter" else INK, "size": 0.4,
            **had(color="contours_color", size="contours_size", linetype="contours_linetype",
                  alpha="contours_alpha", bins="contours_bins")}))
    if tune.get("trend"):
        out.append(Call("geom_smooth", across(), **{
            "method": tune["trend"], "color": ACCENT,
            **had(color="trend_color", size="trend_size", linetype="trend_linetype",
                  se="trend_band")}))
    if tune.get("correlation"):
        out.append(Call("stat_cor", across(), **{
            "color": INK, **had(method="correlation_method", size="correlation_size",
                                color="correlation_color")}))
    if tune.get("rug"):
        out.append(Call("geom_rug", across(), **{
            "alpha": 0.2, **had(alpha="rug_alpha", color="rug_color", sides="rug_sides")}))
    if tune.get("sides"):
        more = had(fill="sides_fill", alpha="sides_alpha")
        out += [Call("geom_xsidedensity", Call("aes", x=Column("x")), **more),
                Call("geom_ysidedensity", Call("aes", y=Column("y")), **more)]
    if tune.get("counts"):
        label = Call("after_stat", "count")
        out.append(Call("geom_text", Call("aes", x=Column("x"), label=label), **{
            "stat": "count", "vjust": 1.3 if tune.get("y_trans") == "reverse" else -0.4,
            "hjust": -0.2 if tune.get("flip") else 0.5, "color": INK,
            **had(size="counts_size", color="counts_color")}))
        if tune.get("flip"):
            out[-1].options["vjust"] = 0.5
    for axis, geom in (("y", "geom_hline"), ("x", "geom_vline")):
        line = f"line_{axis}"
        if line in tune:
            out.append(Call(geom, **{
                f"{axis}intercept": float(tune[line]), "color": ACCENT, "linetype": "dashed",
                "size": 0.7,
                **had(color=f"{line}_color", linetype=f"{line}_linetype", size=f"{line}_size")}))

    if tune.get("split"):
        free = {"scales": "free_x"} if view in ("violin", "box", "shares") else {}
        if view == "shares" and "split_ncol" not in tune:
            # Beside each other, where the bars can be compared.
            free["nrow"] = 1
        out.append(Call("facet_wrap", tune["split"], **free, **had(ncol="split_ncol")))

    for axis in "xy":
        scale = {"trans": tune[f"{axis}_trans"]} if f"{axis}_trans" in tune else {}
        if axis == "y" and (tune.get("counts") or tune.get("test")):
            # Room for what is written over the highest.
            scale["expand"] = (0.08, 0)
        if scale:
            out.append(Call(f"scale_{axis}_continuous", **scale))
    # The ends are where the picture is cut: cells beyond them still count.
    ends = {
        f"{axis}lim": (tune.get(f"{axis}_from"), tune.get(f"{axis}_to"))
        for axis in "xy" if f"{axis}_from" in tune or f"{axis}_to" in tune
    }
    if tune.get("flip") or (ends and view == "highest"):
        out.append(Call("coord_flip", **ends))
    elif ends:
        out.append(Call("coord_cartesian", **ends))
    elif tune.get("fixed"):
        out.append(Call("coord_fixed"))
    if tune.get("depth"):
        across, _, up = in_depth(tune)
        column, name = cl.get_mapping(plot)["x"], plot.labels["x"]
        out += [Call("aes", z=f"{column.removesuffix(str(across))}{up}"),
                Call("labs", z=f"{name.removesuffix(str(across))}{up}"),
                seen_from(tune),
                # Nothing says how deep a cell is without them.
                Call("theme", axis_line=Call("element_line", color="#8a8a8a"),
                     panel_grid=Call("element_line", color="#e5e5e5"))]

    if any(k in tune for k in ("c_trans", "c_from", "c_to", "c_reverse")):
        listed, name = colors(plot)
        scale = {"colors": listed[::-1] if tune.get("c_reverse") else listed}
        if name:
            scale["name"] = name
        if "c_from" in tune or "c_to" in tune:
            # What lies beyond has the colour of the end.
            scale |= {"limits": (tune.get("c_from"), tune.get("c_to")), "oob": "squish"}
        if "c_trans" in tune:
            scale["trans"] = tune["c_trans"]
        out.append(Call(f"scale_{RAMPS[view]}_gradientn", **scale))

    over = "z" if tune.get("depth") and in_depth(tune)[2] == tune.get("up", 2) else "y"
    names = {"x": tune.get("x_label"), over: tune.get("y_label")}
    if tune.get("legend_title"):
        names["fill" if RAMPS.get(view) == "fill" or view == "shares" else "color"] = tune["legend_title"]
    names = {k: v for k, v in names.items() if v}
    if names:
        out.append(Call("labs", **names))
    if "theme" in tune:
        out.append(Themed(f"theme_{tune['theme']}"))

    look = {}
    drawn = plot.as_dict().get("theme", {})
    # An axis title some plots leave out is wanted once it is given a text.
    for axis in "xy":
        if names.get(axis):
            look[f"axis_title_{axis}"] = Call("element_text")
    if "text_size" in tune and view != "markers":
        size = tune["text_size"]
        for part, share in (("axis_title", 1), ("axis_text", 0.85), ("legend_title", 1),
                            ("legend_text", 0.85), ("plot_title", 1.2), ("strip_text", 0.9)):
            sizes = Call("element_text", size=round(size * share, 1))
            # Those of one axis are not reached through those of both, and what is left
            # out stays out.
            for key in (part, f"{part}_x", f"{part}_y"):
                styled = drawn.get(key)
                if (styled is None and key != part) or (styled or {}).get("blank"):
                    continue
                look[key] = sizes
            for axis in "xy":
                if part == "axis_title" and names.get(axis):
                    look[f"axis_title_{axis}"] = sizes
    if tune.get("x_angle") is not None:
        look["axis_text_x"] = Call("element_text", angle=tune["x_angle"],
                                   **look["axis_text_x"].options if "axis_text_x" in look else {})
    if "grid" in tune:
        look["panel_grid"] = Call("element_line", color="#e5e5e5") if tune["grid"] else Call("element_blank")
    if "legend" in tune:
        look["legend_position"] = tune["legend"]
    if look:
        out.append(Call("theme", **look))
    # Last, so that what is typed has the last word.
    typed = typed_layers(tune["layers"]) if "layers" in tune else []
    if any(re.match(r"(geom|stat)_", one.text) for one in typed):
        # The plots keep their axes to their own layers. Those typed are of the same.
        axes = [axis for axis in "xy" if axis in cl.get_mapping(plot) and axis not in plot.mapping]
        if axes:
            out.append(Call("aes", **{axis: Column(axis) for axis in axes}))
    return out + typed


def titles(tune: dict) -> list[Call]:
    """What is written over and under the whole."""
    out = []
    if "title" in tune or "subtitle" in tune:
        more = {"subtitle": tune["subtitle"]} if "subtitle" in tune else {}
        out.append(Call("ggtitle", tune.get("title", ""), **more))
    if "caption" in tune:
        out.append(Call("labs", caption=tune["caption"]))
    return out


def cutoff_lines(tune: dict) -> dict | None:
    """How the lines at the cutoffs are drawn, or None where they are put away."""
    if tune.get("cutoffs") is False:
        return None
    return {"color": tune.get("cutoffs_color", ACCENT), "size": tune.get("cutoffs_size", 0.7),
            "linetype": tune.get("cutoffs_linetype", "dashed")}
