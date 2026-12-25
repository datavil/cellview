"""What can be changed of a plot, beyond what it is a plot of.

`options` lists what makes sense for the plot shown, in sections, for the window to put
into its panel; the window knows none of them by name. What was changed comes back as
`tune` in the plot's request, and is applied here in one of two ways: `arguments` go to
the Cellestial function that draws it, and `additions` are added to what it drew.

An addition is a `Call`: it can be made, for the window, or written, for the script. So
a script says what the window did.
"""

from __future__ import annotations

ACCENT, INK = "#e4572e", "#1f1f1f"

# The axes that are numbers. Of an embedding they mean nothing, and are left alone.
AXES = {
    "violin": "y", "box": "y", "ridge": "x", "histogram": "xy", "sizes": "y",
    "volcano": "xy", "elbow": "xy", "scatter": "xy", "quality": "y", "highest": "y",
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


# --------------------------------------------------------------------------------------
# The list
# --------------------------------------------------------------------------------------


def switch(key, label, on=False):
    return {"key": key, "label": label, "kind": "switch", "default": on}


def number(key, label, default, low, high, step, start=None):
    """A figure. Without a default it is worked out, and the first step goes from `start`."""
    return {"key": key, "label": label, "kind": "number", "default": default,
            "low": low, "high": high, "step": step, "start": default if start is None else start}


def bound(key, label, unset="auto"):
    """An end of an axis or the like: any number, or none."""
    return {"key": key, "label": label, "kind": "number", "default": None, "unset": unset}


def text(key, label):
    return {"key": key, "label": label, "kind": "text", "default": None}


def choice(key, label, choices, default=None, unset="As drawn"):
    """One of a few. `unset` is what the default is called, if it is not among them."""
    choices = [{"value": value, "name": name} for value, name in choices]
    if all(c["value"] != default for c in choices):
        choices.insert(0, {"value": default, "name": unset})
    return {"key": key, "label": label, "kind": "choice", "default": default, "choices": choices}


def options(view: str, facts: dict) -> list[dict]:
    """The sections for a plot.

    `facts`: `by` is what the cells are coloured by ("groups", "numbers" or None), `gene`
    whether that is a gene, `genes` how many genes are chosen, `panels` how many plots it
    is made of, `width` of the embedding, `columns` that group the cells, the `layers` of
    values and the `layer` used. `theme` is that of the plot as drawn, which says what the
    look of it is already; it is not known before there is a plot. `tune` is what was
    changed: an option that would do nothing because of it is not listed.
    """
    genes, panels = facts["genes"], facts["panels"]
    columns = [(name, name) for name in facts["columns"]]
    split = choice("split", "Split by", columns, unset="Nothing")
    alpha = number("alpha", "Opacity", 1.0, 0.05, 1.0, 0.05)
    size = number("size", "Point size", None, 0.1, 12.0, 0.2, start=2.4)
    means = [
        switch("mean", "Mark the mean"),
        switch("test", "Test the groups"),
    ]
    layers = {
        "embedding": [
            size, alpha,
            switch("outline", "Outline the cells"),
            switch("contours", "Density contours"),
            *([split] if columns else []),
        ],
        "density": [
            size, number("adjust", "Smoothing", 1.0, 0.1, 5.0, 0.1),
            *([choice("group_by", "Split by", columns, unset="Nothing")] if columns else []),
        ],
        "genes": [size, alpha, switch("outline", "Outline the cells"),
                  switch("contours", "Density contours")],
        "blend": [size, alpha],
        "elbow": [
            number("n_pcs", "Components", None, 2, 200, 1, start=20),
            switch("label", "Number them"),
            choice("linetype", "Line", (("solid", "Solid"), ("dashed", "Dashed"),
                                        ("dotted", "Dotted")), "dashed"),
            number("size", "Point size", 4.0, 0.5, 12.0, 0.5),
        ],
        "violin": [
            switch("points", "Points", True),
            number("point_size", "Point size", 0.5, 0.1, 6.0, 0.1),
            number("point_alpha", "Point opacity", 0.7, 0.05, 1.0, 0.05),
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
            number("label_size", "Name size", 4.0, 1.0, 12.0, 0.5),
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
            number("point_size", "Point size", 0.5, 0.1, 6.0, 0.1),
            number("point_alpha", "Point opacity", 0.7, 0.05, 1.0, 0.05),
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
        "highest": [number("n", "Genes", 20, 2, 60, 1)],
    }[view]
    if view in TABLES and not genes:
        layers = [number("n_genes", "Genes a group", 3, 1, 20, 1), *layers,
                  switch("key_labels", "Name the groups", True)]
    axes = AXES.get(view, "")
    if view not in ("quality", "highest"):
        layers = layers + [bound(f"line_{a}", f"Line at {a.upper()}", "none") for a in axes]
    if panels > 1 and view in ("genes", *SPREADS):
        layers = layers + [number("ncol", "Columns", None, 1, 12, 1, start=facts["ncol"])]

    # Which of the layers of the file the values are read from.
    reads = view in ("genes", "blend") or (view in TABLES and genes) or (
        view == "embedding" and facts["gene"]) or (view in SPREADS and genes)
    values = []
    if reads and len(facts["layers"]) > 1:
        values = [choice("values", "Read from", [(n, n) for n in facts["layers"]],
                         facts["layer"], unset="The main matrix")]

    scales = []
    if view in MAPS:
        scales.append(switch("fixed", "Same unit both ways"))
    if view == "embedding" and facts["width"] > 2:
        scales += [
            number("across", "Component across", 1, 1, facts["width"], 1),
            number("up", "Component up", 2, 1, facts["width"], 1),
        ]
    for a in axes:
        name = a.upper()
        scales.append(choice(f"{a}_trans", f"{name} scale", TRANSFORMS, unset="Linear"))
        if view != "quality":
            scales += [bound(f"{a}_from", f"{name} from"), bound(f"{a}_to", f"{name} to")]
    if view in ("violin", "box", "histogram", "sizes"):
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
    if view in ("violin", "box", "sizes", *TABLES):
        look.append(choice("x_angle", "X text", ((0, "Level"), (45, "Slanted"), (90, "Upright")),
                           upright if known else None))

    found = (("Layers", layers), ("Values", values), ("Scales", scales), ("Labels", labels),
             ("Theme", look))
    tune, idle = facts.get("tune") or {}, set()
    if tune.get("points") is False:
        idle |= {"point_size", "point_alpha"}
    if tune.get("top_n") == 0:
        idle.add("label_size")
    if tune.get("legend") == "none":
        idle.add("legend_title")
    return [
        {"title": title, "options": [o for o in items if o["key"] not in idle]}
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
        elif kind == "switch" and not isinstance(value, bool):
            continue
        elif kind == "text" and not (isinstance(value, str) and value.strip()):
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
    "size", "alpha", "outline", "adjust", "group_by", "n_pcs", "label", "linetype", "points",
    "point_size", "point_alpha", "quantile_lines", "scale", "trim", "threshold", "notch",
    "width", "bins", "position", "size_scale", "expression_threshold", "rectangle",
    "scale_axis", "group_bars", "group_lines", "fill_statistic", "geom", "n_genes",
    "key_labels", "logfoldchange_threshold", "pvalue_threshold", "threshold_lines", "top_n",
    "label_size", "text_size", "rank_color", "line", "share_axis", "n",
}


def arguments(view: str, tune: dict) -> dict:
    """What the function that draws the plot is told."""
    out = {k: v for k, v in tune.items() if k in ARGUMENTS}
    if view != "markers":
        # Of every other plot it is the size of the text around it.
        out.pop("text_size", None)
    if tune.get("quantile_lines"):
        out["quantiles"] = [0.25, 0.5, 0.75]
    if tune.get("split"):
        out["add_keys"] = [tune["split"]]
    if view == "embedding" and ("across" in tune or "up" in tune):
        out["xy"] = (tune.get("across", 1), tune.get("up", 2))
    if view == "markers" and "ncol" in tune:
        out["ncol"] = tune["ncol"]
    return out


def additions(view: str, tune: dict, plot, colors) -> list[Call]:
    """What is added to the plot, or to each of those it is made of.

    `colors` gives the colours of its scale of numbers, and that scale's name.
    """
    def across(**more) -> Call:
        return Call("aes", x=Column("x"), y=Column("y"), **more)

    out = []
    if tune.get("box"):
        out.append(Call("geom_boxplot", across(), width=0.12, fill="white", outlier_alpha=0))
    if tune.get("mean"):
        out.append(Call("stat_summary", across(), fun="mean", geom="point", size=3, shape=21,
                        fill="white", color=INK))
    if tune.get("test"):
        out.append(Call("stat_compare_means", across(), color=INK))
    if tune.get("contours"):
        color = ACCENT if view == "scatter" else INK
        out.append(Call("geom_density_2d", across(), color=color, size=0.4))
    if tune.get("trend"):
        out.append(Call("geom_smooth", across(), method=tune["trend"], color=ACCENT))
    if tune.get("correlation"):
        out.append(Call("stat_cor", across(), color=INK))
    if tune.get("rug"):
        out.append(Call("geom_rug", across(), alpha=0.2))
    if tune.get("sides"):
        out += [Call("geom_xsidedensity", Call("aes", x=Column("x"))),
                Call("geom_ysidedensity", Call("aes", y=Column("y")))]
    if tune.get("counts"):
        label = Call("after_stat", "count")
        out.append(Call("geom_text", Call("aes", x=Column("x"), label=label), stat="count",
                        vjust=1.3 if tune.get("y_trans") == "reverse" else -0.4,
                        hjust=-0.2 if tune.get("flip") else 0.5, color=INK))
        if tune.get("flip"):
            out[-1].options["vjust"] = 0.5
    for axis, geom in (("y", "geom_hline"), ("x", "geom_vline")):
        if f"line_{axis}" in tune:
            at = {f"{axis}intercept": float(tune[f"line_{axis}"])}
            out.append(Call(geom, **at, color=ACCENT, linetype="dashed", size=0.7))

    if tune.get("split"):
        free = {"scales": "free_x"} if view in ("violin", "box") else {}
        out.append(Call("facet_wrap", tune["split"], **free))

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

    names = {"x": tune.get("x_label"), "y": tune.get("y_label")}
    if tune.get("legend_title"):
        names["fill" if RAMPS.get(view) == "fill" else "color"] = tune["legend_title"]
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
    return out


def titles(tune: dict) -> list[Call]:
    """What is written over and under the whole."""
    out = []
    if "title" in tune or "subtitle" in tune:
        more = {"subtitle": tune["subtitle"]} if "subtitle" in tune else {}
        out.append(Call("ggtitle", tune.get("title", ""), **more))
    if "caption" in tune:
        out.append(Call("labs", caption=tune["caption"]))
    return out
