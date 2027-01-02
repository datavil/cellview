"""The code of an analysis as the cells of a Jupyter notebook, one for each step.

Nothing is written here that runs: the lines are those of `steps` and of the saved script, and only
divided. A step in a chain of calls gets a cell by going on from the `plan` of the cell before it. A new
step needs its heading in `HEADINGS`, or its lines stay with the step before it.
"""

from __future__ import annotations

# The call a step begins with, and what the step is called in the panel. What the panel has in
# one step is under the heading of that, unless another step comes between.
HEADINGS = {
    ".scrublet(": "Doublet detection",
    ".filter(qc.cells_detected(": "Filtering genes",
    ".normalize_total(": "Normalisation",
    ".hvg(": "Feature selection",
    ".pca(": "Dimensionality reduction",
    ".neighbors(": "Neighbours and UMAP",
    ".leiden(": "Clustering",
}


def of_steps(code: list[str]) -> list[dict]:
    """The lines of `steps` as cells, each with the name of its step. Their plan is the same."""
    if "plan = (" not in code:
        # Only the clusters are found again, which is one line.
        return [{"name": "Clustering", "code": "\n".join(code)}]
    start = code.index("plan = (")
    cells = []
    for line in code[start + 2:-1]:
        name = next((n for call, n in HEADINGS.items() if line.startswith("    " + call)), None)
        if name or not cells:
            cells.append((name or "Filtering", []))
        cells[-1][1].append(line)
    out = []
    for name, lines in cells:
        if out and len(lines) == 1:
            out.append({"name": name, "code": "plan = plan" + lines[0].strip()})
            continue
        before = ["plan = (", "    plan"] if out else [*code[:start], "plan = (", "    atlas"]
        out.append({"name": name, "code": "\n".join([*before, *lines, ")"])})
    return out


def of_script(lines: list[str], heads: list[tuple[int, str | None]]) -> list[dict]:
    """A script as cells. Each of `heads` has the line a part begins at and its name, which the
    steps of the analysis have none of, as they have their own."""
    out = []
    ends = [at for at, _ in heads[1:]] + [len(lines)]
    for (start, name), end in zip(heads, ends, strict=True):
        part = lines[start:end]
        if name is None:
            out += of_steps(part)
        elif code := "\n".join(part).strip("\n"):
            out.append({"name": name, "code": code})
    return out


def notebook(title: str, needs: str, cells: list[dict]) -> dict:
    """The cells as a notebook of nbformat 4.5. None was run, so none has an output."""
    made = []

    def add(kind: str, text: str, **more) -> None:
        made.append({"cell_type": kind, "id": f"cell-{len(made) + 1}", "metadata": {}, **more,
                     "source": text.splitlines(keepends=True)})

    add("markdown", f"# {title}\n\nWritten by cellview, and runs without it. Needs `pip install {needs}`.")
    for cell in cells:
        add("markdown", f"## {cell['name']}")
        add("code", cell["code"], execution_count=None, outputs=[])
    return {
        "cells": made,
        "metadata": {
            "kernelspec": {"display_name": "Python 3", "language": "python", "name": "python3"},
            "language_info": {"name": "python"},
        },
        "nbformat": 4, "nbformat_minor": 5,
    }
