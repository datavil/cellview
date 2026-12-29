"""Several samples made into one dataset, for the table a window asks about them in.

`suggested` guesses what each file is called, `look` says how many cells it has, and `combine` writes
one store of them all under `combined`, beside the cache. Only raw counts are put together, as values
that were normalised apart cannot be compared. The Python that does it is kept beside the store, in
`combined.json`, for the saved script.
"""

from __future__ import annotations

import contextlib
import hashlib
import inspect
import json
import os
import re
import shutil
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

# With fewer genes a barcode of an unfiltered file is taken for an empty droplet. The analysis starts
# with the same cutoff.
FEWEST = 200
# What the programs of 10x add to the name of a sample.
ADDED = re.compile(r"[._ -]?(raw|filtered|sample_filtered|sample_raw)?_?(feature|gene)_bc_matri(x|ces)(_h5)?(_mex)?$",
                   re.IGNORECASE)
ENDINGS = (".h5ad", ".h5", ".mtx", ".cpx", ".zarr")
# What names of samples tell besides, by the word before a number.
TOLD = re.compile(r"(?<![a-z])(week|day|month|hour|stage|dose|patient|donor|subject|mouse|replicate|rep|batch)"
                  r"[ _-]?(\d+)(?!\d)", re.IGNORECASE)


# The columns the analysis makes, which a sample cannot be described by.
KEPT = ("cell_id", "n_genes_by_counts", "total_counts", "pct_counts_mt", "predicted_doublet", "doublet_score",
        "leiden", "annotation", "selection", "dpt_pseudotime", "S_score", "G2M_score", "phase")

# What was found in each file apart. Cluster 0 of one is not that of another.
APART = ("leiden", "louvain", "seurat_clusters", "dpt_pseudotime")


class Refused(Exception):
    """The files cannot be combined, and why, for the user."""


def _called(path: Path) -> str:
    name = path.name
    for ending in (".gz", *ENDINGS):
        name = name[:-len(ending)] if name.lower().endswith(ending) else name
    name = ADDED.sub("", name)
    return "" if name.lower() in ("matrix", "outs", "count") else name


def suggested(paths: list[str]) -> dict:
    """A name for each file, and the columns the names tell of. Cell Ranger calls every file the same, so
    the folder that differs is taken there."""
    places = [Path(path) for path in paths]
    names = [_called(place) for place in places]
    if "" in names or len(set(names)) < len(names):
        above = [place.parts[1:-1][::-1] for place in places]
        for level in range(min(map(len, above), default=0)):
            here = [parts[level] for parts in above]
            if len(set(here)) == len(here):
                names = here
                break
    taken: dict[str, int] = {}
    for i, name in enumerate(names):
        name = name or "sample"
        taken[name] = taken.get(name, 0) + 1
        names[i] = name if taken[name] == 1 else f"{name}-{taken[name]}"
    told = [{word.lower(): number for word, number in TOLD.findall(name)} for name in names]
    columns = [word for word in (told[0] if told else {}) if all(word in one for one in told)
               and len({one[word] for one in told}) > 1]
    return {"names": names, "columns": [{"name": word, "values": [one[word] for one in told]} for word in columns]}


def _genes_seen(path: Path):
    """How many genes each barcode of a 10x file has, read without its counts, or None where that takes
    reading it all."""
    import h5py
    import numpy as np

    if path.suffix.lower() != ".h5":
        return None
    with h5py.File(path, "r") as file:
        if "matrix/features/feature_type" not in file or set(file["matrix"]) != {
                "barcodes", "data", "features", "indices", "indptr", "shape"}:
            return None
        if set(file["matrix/features/feature_type"][:]) != {b"Gene Expression"}:
            return None
        return np.diff(file["matrix/indptr"][:]), int(file["matrix/shape"][0])


def without_empty(source, target, fewest):
    """Copies the barcodes of an unfiltered 10x file that have enough genes. Nearly all are empty
    droplets, so to store them first takes most of the time."""
    import h5py
    import numpy as np

    with h5py.File(source, "r") as file, h5py.File(target, "w") as copy:
        matrix = file["matrix"]
        starts = matrix["indptr"][:]
        seen = np.diff(starts)
        kept = seen >= fewest
        counts = np.repeat(kept, seen)
        to = copy.create_group("matrix")
        file.copy(matrix["features"], to)
        to["barcodes"] = matrix["barcodes"][:][kept]
        to["data"] = matrix["data"][:][counts]
        to["indices"] = matrix["indices"][:][counts]
        to["indptr"] = np.concatenate([[0], np.cumsum(seen[kept])])
        to["shape"] = np.array([matrix["shape"][0], kept.sum()], matrix["shape"].dtype)


def look(path: Path, read, room: Path, panel: int) -> dict:
    """How many cells a file adds, and how many barcodes are left out as empty. `read` opens it as a
    `Dataset`, with a folder in the `room` for what it makes of it."""
    seen, genes = _genes_seen(path) or (None, 0)
    if seen is None:
        with _folder(room) as place, contextlib.closing(read(path, place)) as data:
            seen, genes = _measured(data)
    empty = _empty(seen, genes, panel)
    return {"cells": len(seen) - empty, "empty": empty}


def _empty(seen, genes: int, panel: int) -> int:
    """How many barcodes are empty droplets, where most are, as in what 10x calls the raw matrix. There
    are none in a filtered one, and a panel of few genes finds few in real cells too."""
    few = int((seen < FEWEST).sum())
    return few if genes >= panel and few * 2 > len(seen) else 0


@contextlib.contextmanager
def _folder(room: Path):
    room.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=room) as place:
        yield Path(place)


def _measured(data):
    from cytoplex import qc

    if data.counts is None:
        raise Refused(f"{data.path.name} has no raw counts. Values that were normalised apart cannot be compared, "
                      "so only files with raw counts can be combined.")
    counted = data.raw.with_default_layer(data.counts).with_cells(n_genes_by_counts=qc.features_detected())
    return counted.pull("n_genes_by_counts").to_numpy(), data.raw.count_features()


def _keeping(data, empty: int, place: str) -> list[str]:
    """What is kept of one file, as Python: its counts, and what is known of its cells and genes."""
    out = [f"atlas = atlas.with_default_layer({json.dumps(data.counts)})"]
    if empty:
        out += ["# Barcodes with fewer genes are empty droplets.",
                "atlas = atlas.with_cells(n_genes_by_counts=qc.features_detected())",
                f'atlas = atlas.filter(cell_col("n_genes_by_counts") >= {FEWEST})']
    if data.format == "10x":
        return [*out, f"atlas.sink_zarr({json.dumps(place)}, overwrite=True)"]
    # Other layers, the maps and the clusters were made of each file apart.
    return ["import anndata", *out, "data = atlas.to_anndata()",
            f'data.obs = data.obs.drop(columns={json.dumps(APART)}, errors="ignore")',
            "data = anndata.AnnData(data.X, data.obs, data.var)",
            f"data.write_h5ad({json.dumps(place)})"]


def _said(value) -> str:
    return json.dumps(value, ensure_ascii=False)


def _joining(parts: list[str], label: str, names: list[str], joined: str) -> list[str]:
    return ["cp.concat(", f"    {_said(parts)},", f"    {_said(joined)},",
            f"    label={_said(label)}, keys={_said(names)},",
            '    on_duplicate_ids="suffix", overwrite=True,', ")", f'atlas = cp.scan({_said(joined)}).with_default_layer("counts")']


def _describing(label: str, names: list[str], columns: list[dict], symbols: str | None) -> list[str]:
    """What the samples are described by, for each cell, and the symbols where the files differ in some."""
    out = []
    if symbols:
        out += [f'symbols = cp.scan({_said(symbols)}).features.to_polars().select("feature_id", "symbol")',
                'atlas = atlas.join_features(symbols, on="feature_id")']
    if columns:
        out += ["samples = pl.DataFrame({", f"    {_said(label)}: {_said(names)},"]
        for column in columns:
            values = [value or None for value in column["values"]]
            # In the order of their numbers, so that week 14 comes after week 8.
            order = sorted({v for v in values if v}, key=lambda v: [
                (0, int(part), "") if part.isdecimal() else (1, 0, part) for part in re.split(r"(\d+)", v) if part])
            values = "[" + ", ".join("None" if v is None else _said(v) for v in values) + "]"
            out.append(f"    {_said(column['name'])}: pl.Series({values}, dtype=pl.Enum({_said(order)})),")
        out += ["})", "cells = pl.DataFrame({",
                f'    "cell_id": atlas.cell_ids(), {_said(label)}: atlas.pull({_said(label)}).cast(pl.String),',
                f"}}).join(samples, on={_said(label)}, how=\"left\", maintain_order=\"left\").drop({_said(label)})",
                'atlas = atlas.join_cells(cells, on="cell_id")']
    return out


def _run(lines: list[str], **names) -> dict:
    import cytoplex as cp
    import polars as pl
    from cytoplex import cell_col, qc

    names = {"cp": cp, "pl": pl, "cell_col": cell_col, "qc": qc, **names}
    exec("\n".join(lines), names)  # noqa: S102 (written here, from quoted names)
    return names


def _checked(files: list[dict], columns: list[dict]) -> tuple[list[str], list[dict]]:
    names = [file["name"].strip() for file in files]
    if len(files) < 2:
        raise Refused("Add another file. One alone can be opened as it is.")
    if "" in names:
        raise Refused(f"Name the sample of {Path(files[names.index('')]['path']).name}.")
    if twice := next((name for name in names if names.count(name) > 1), None):
        raise Refused(f"Two samples are called {twice}. Give each its own name.")
    kept = []
    for column in columns:
        name, values = column["name"].strip(), [value.strip() for value in column["values"]]
        if not any(values):
            continue
        if not name:
            raise Refused("Name the column you filled in.")
        if name in [one["name"] for one in kept]:
            raise Refused(f"Two columns are called {name}. Give each its own name.")
        kept.append({"name": name, "values": values})
    return names, kept


def _at_once() -> int:
    """How many files are read at a time. An unfiltered one takes up to 2 GB."""
    try:
        memory = os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES")
    except (AttributeError, OSError, ValueError):
        return 1
    return min(max(memory // 6_000_000_000, 1), 4)


def _kept(i: int, path: Path, name: str, read, place: Path, panel: int) -> dict:
    """Writes what is kept of one file to the `place`, and says what it was."""
    seen, genes = _genes_seen(path) or (None, 0)
    if seen is not None and (empty := _empty(seen, genes, panel)):
        return _kept_quickly(i, path, name, place, {"cells": len(seen) - empty, "empty": empty}, genes)
    own = place / f"reading-{i + 1}"
    own.mkdir()
    with contextlib.closing(read(path, own)) as data:
        seen, genes = _measured(data)
        empty = _empty(seen, genes, panel)
        part = f"sample-{i + 1}.{'cpx' if data.format == '10x' else 'h5ad'}"
        _run(_keeping(data, empty, str(place / part)), atlas=data.raw)
        code = [f"# {name}", *data.reading(f"file-{i + 1}"), *_keeping(data, empty, part), ""]
        columns = {column["name"] for column in data.raw.schema()["cells"]["columns"]}
    shutil.rmtree(own)
    return {"part": part, "code": code, "columns": columns, "genes": genes,
            "sample": {"name": name, "path": str(path), "cells": len(seen) - empty, "empty": empty}}


def _kept_quickly(i: int, path: Path, name: str, place: Path, found: dict, genes: int) -> dict:
    """The same of an unfiltered 10x file, without storing its empty droplets."""
    import cytoplex as cp

    def lines(copy: str, part: str) -> list[str]:
        return [f"without_empty({_said(str(path))}, {_said(copy)}, {FEWEST})",
                f'cp.convert({_said(copy)}, {_said(part)}, on_duplicate_ids="suffix", overwrite=True)']

    copy, part = f"file-{i + 1}.h5", f"sample-{i + 1}.cpx"
    _run(lines(str(place / copy), str(place / part)), without_empty=without_empty)
    (place / copy).unlink()
    columns = {column["name"] for column in cp.scan(place / part).schema()["cells"]["columns"]}
    return {"part": part, "code": [f"# {name}", *lines(copy, part), ""], "columns": columns, "genes": genes,
            "sample": {"name": name, "path": str(path), **found}}


def combine(files: list[dict], columns: list[dict], read, room: Path, panel: int, prints, report) -> Path:
    """Makes one store of some files, each with the `name` of its sample, and says where it is. A column has
    a value for each of them. The same samples are not combined twice."""
    names, columns = _checked(files, columns)
    paths = [Path(file["path"]) for file in files]
    for path in paths:
        if not path.exists():
            raise Refused(f"There is no file at {path}")
    told = json.dumps([[prints(path) for path in paths], names, columns])
    home = room / hashlib.sha256(told.encode()).hexdigest()[:20]
    above = Path(os.path.commonpath([path.parent for path in paths])).name
    called = f"{above}, {len(files)} samples.cpx" if above else f"{len(files)} samples.cpx"
    if (home / "combined.json").is_file() and (home / called).is_file():
        return home / called
    with _folder(room) as place:
        code, taken = [], set()
        with ThreadPoolExecutor(_at_once()) as pool:
            begun = [pool.submit(_kept, i, path, name, read, place, panel)
                     for i, (path, name) in enumerate(zip(paths, names, strict=True))]
            try:
                for done, _ in enumerate(as_completed(begun)):
                    report(f"Read {done + 1} of {len(paths)} samples", (done + 1) / len(paths))
            except BaseException:
                pool.shutdown(cancel_futures=True)
                raise
        found = [one.result() for one in begun]
        for one in found:
            code += one["code"]
            taken |= one["columns"]
        if any(line.startswith("without_empty(") for line in code):
            code = [*inspect.getsource(without_empty).splitlines(), "", "", *code]
        parts, genes, samples = ([one[key] for one in found] for key in ("part", "genes", "sample"))
        label = next(one for one in ("sample", "sample_file", "sample_combined") if one not in taken)
        for column in columns:
            if column["name"] in {*taken, *KEPT, label}:
                raise Refused(f"The files have a column {column['name']} already. Choose another name.")
        report("Combining the samples")
        joined = str(place / "joined.cpx")
        atlas = _run(_joining([str(place / part) for part in parts], label, names, joined))["atlas"]
        shared = atlas.count_features()
        if not shared:
            raise Refused("The files have no gene in common. Some may name genes by symbol and others by Ensembl ID.")
        had = "symbol" in _run([f"atlas = cp.scan({_said(str(place / parts[0]))})"])["atlas"].features.columns
        symbols = had and "symbol" not in atlas.features.columns
        report("Saving them as one dataset")
        done = place / "done"
        done.mkdir()
        _run([*_describing(label, names, columns, str(place / parts[0]) if symbols else None),
              f"atlas.sink_zarr({_said(str(done / called))})"], atlas=atlas)
        code += [*_joining(parts, label, names, "joined.cpx"),
                 *_describing(label, names, columns, parts[0] if symbols else None),
                 f"atlas.sink_zarr({_said(called)}, overwrite=True)"]
        (done / "combined.json").write_text(json.dumps({
            "samples": samples, "label": label, "columns": [column["name"] for column in columns],
            "genes": shared, "most": max(genes), "dropped": [name for name in APART if name in taken],
            "code": code}, indent=2), "utf-8")
        shutil.rmtree(home, ignore_errors=True)
        os.replace(done, home)
    return home / called


def told_of(path: Path, room: Path) -> dict | None:
    """How a store was combined, if it was here."""
    if path.resolve().parent.parent != room.resolve():
        return None
    try:
        return json.loads(path.with_name("combined.json").read_text("utf-8"))
    except (OSError, ValueError):
        return None


def tidy(room: Path, days: int, used) -> None:
    """Drops what was combined and is not `used` any more, and what a crash left."""
    if not room.is_dir():
        return
    for home in room.iterdir():
        if home.stat().st_mtime < time.time() - days * 86400 and not any(used(s) for s in home.glob("*.cpx")):
            shutil.rmtree(home, ignore_errors=True)
