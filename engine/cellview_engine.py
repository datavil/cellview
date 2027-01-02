"""The engine behind the cellview window.

cellview draws the window in Rust. The analysis is Cytoplex's and the plots are
Cellestial's, both of which are Python packages, so one of these runs beside the
window for as long as it is open.

It reads one JSON request per line from stdin and writes one JSON message per line to
stdout:

    -> {"id": 7, "op": "plot", "data": "1", ...}
    <- {"id": 7, "progress": 0.4, "text": "..."}     any number of these, with "code" once
                                                     the code of an analysis is known
    <- {"id": 7, "ok": {...}}  or  {"id": 7, "error": "..."}

Each dataset has a thread of its own, so an analysis in one tab does not hold up
another. Nothing here changes a file the user opened: what is worked out goes into the
cache folder given as the first argument.
"""

from __future__ import annotations

import base64
import contextlib
import copy
import functools
import hashlib
import inspect
import itertools
import json
import math
import os
import queue
import re
import shutil
import sys
import tempfile
import textwrap
import threading
import time
import traceback
import warnings
from collections import OrderedDict
from pathlib import Path

# Started with `-I`, it is not told to look beside itself.
sys.path.append(str(Path(__file__).resolve().parent))
import cellview_combine as combining  # noqa: E402
import cellview_methods as methods  # noqa: E402
import cellview_notebook as notebooks  # noqa: E402
import cellview_options as tuning  # noqa: E402
import cellview_public as public  # noqa: E402
import cellview_samples as samples  # noqa: E402

# The pipe belongs to the messages. Whatever a library prints goes to stderr.
_OUT = os.fdopen(os.dup(1), "w", encoding="utf-8", newline="\n")
os.dup2(2, 1)
sys.stdout = sys.stderr
_LOCK = threading.Lock()

CACHE = Path(sys.argv[1]) if len(sys.argv) > 1 else Path.home() / ".cellview" / "cache"

# Where samples that were combined are kept, each store in a folder of its own.
COMBINED = CACHE.parent / "combined"

# Where datasets of CELLxGENE are kept, each in a folder of its version.
PUBLIC = CACHE.parent / "cellxgene"

# The models of CellTypist cell types are suggested with and the genes that tell what is active in
# a cell, once they are downloaded.
MODELS = CACHE.parent / "models"

# A cached file nobody has opened for this long, nor analysed, is dropped at the start.
KEEP_DAYS = 60

# Where cells lie in a tissue, by the name squidpy and scanpy give it.
TISSUE = ("spatial", "x_spatial")
# Where cells of the maps the analysis makes anew were heading in the file's own ones.
VELOCITIES = {"velocity_umap": "X_umap", "velocity_pca": "X_pca"}
METRICS = ("n_genes_by_counts", "total_counts", "pct_counts_mt")
SYMBOLS = ("feature_name", "gene_symbols", "gene_symbol", "gene_names", "gene_name", "SYMBOL")
# The cutoffs for cells, by their names among the settings.
CUTOFFS = ("min_genes", "max_genes", "max_mito")
# What is varied to see whether clusters are found again, how it is called, and how many times as
# much is tried.
VARIED = (("n_top_genes", "{:,} variable genes", (0.5, 1.5)), ("n_components", "{} components", (0.6, 0.4)),
          ("n_neighbors", "{} neighbours", (2 / 3, 2)), ("resolution", "resolution {}", (0.8, 1.2)))
# How many bars the measures of the cells have, and the picture their places are given in, which
# is drawn small: cells that share a place there are drawn once, however many there are.
BARS, WIDE, HIGH = 48, 300, 200
# The column cluster names given in the window are kept in.
NAMES = "annotation"
# The column with the groups of cells drawn on a map, and what the cells in none are called.
PICKED, REST = "selection", "other cells"
# The genes the phase of the cell cycle is told by (Tirosh et al. 2016, doi:10.1126/science.aad0501),
# under the names of now. What three of them were called then is looked for where those are missing.
# Seurat's list of 2019 has other genes in the place of MCM2, RPA2 and BRIP1, so it is not used.
CYCLE = {
    "s_genes": """MCM5 PCNA TYMS FEN1 MCM2 MCM4 RRM1 UNG GINS2 MCM6 CDCA7 DTL PRIM1 UHRF1 CENPU HELLS
        RFC2 RPA2 NASP RAD51AP1 GMNN WDR76 SLBP CCNE2 UBR7 POLD3 MSH2 ATAD2 RAD51 RRM2 CDC45 CDC6
        EXO1 TIPIN DSCC1 BLM CASP8AP2 USP1 CLSPN POLA1 CHAF1B BRIP1 E2F8""".split(),
    "g2m_genes": """HMGB2 CDK1 NUSAP1 UBE2C BIRC5 TPX2 TOP2A NDC80 CKS2 NUF2 CKS1B MKI67 TMPO CENPF
        TACC3 PIMREG SMC4 CCNB2 CKAP2L CKAP2 AURKB BUB1 KIF11 ANP32E TUBB4B GTSE1 KIF20B HJURP
        CDCA3 JPT1 CDC20 TTK CDC25C KIF2C RANGAP1 NCAPD2 DLGAP5 CDCA2 CDCA8 ECT2 KIF23 HMMR AURKA
        PSRC1 ANLN LBR CKAP5 CENPE CTCF NEK2 G2E3 GAS2L3 CBX5 CENPA""".split(),
}
ONCE = {"CENPU": "MLF1IP", "PIMREG": "FAM64A", "JPT1": "HN1"}
# What the scores of the cell cycle are kept under, and the columns they make.
PHASES, PHASED = "Cell cycle", ("S_score", "G2M_score", "phase")
# The column the order of the cells along a trajectory is in, under the name scanpy gives it.
PSEUDOTIME = "dpt_pseudotime"
# How many pixels ggrust lays a plot out in to the inch.
LAID_OUT = 96
# How many regulators are listed of a group, of some 600, and how many are scored at a time.
MOST_ACTIVE, AT_A_TIME = 12, 100
# Layers that hold only a part of what was counted, and never the counts of a cell: what velocities
# are made of, by the names velocyto, STARsolo and kallisto give it.
PARTS = ("ambiguous", "unspliced", "nascent")
# Layers whose whole numbers are the counts by their name. X is what the file is about, and raw is
# what cellview calls the counts it finds in .raw.
COUNTED = ("counts", "raw_counts", "X", "raw")
# What the column of the samples is likely called, that of their conditions, and the condition
# the others are compared with.
SAMPLES = "sample|donor|patient|subject|individual|mouse|animal|replicate|batch|orig.?ident"
# What a column of clusters is likely called, and the words that make one of either a measurement,
# as in cluster_size or donor_age.
CLUSTERS = "clust|leiden|louvain|snn_res|phenograph|cell.?type|annotation"
# Those of them that say what the cells are.
TYPES = "cell.?type|annotation"
# What an analysis makes to lay the cells out, and what people call it.
LAID = {"x_umap": "UMAP", "x_tsne": "t-SNE", "x_pca": "PCA"}
# What says something of each cell, so that it is no sample, nor the condition of one.
OF_CELLS = (CLUSTERS + "|cell.?(class|state|label|name|ontology|cycle)|subclass|lineage|majority.?voting|"
            r"predicted.?(label|doublet)|(?<![a-z])(doublets?|singlets?|layer|domain)(?![a-z])|"
            # Of the cell cycle, and not of a disease or a treatment.
            r"^((cc|predicted).?)?phase$")
MEASURED = (r"(?<![a-z])(n|num|of|counts?|size|total|sum|mean|median|pct|percent|fraction|ratio|score|age|"
            r"weight|height|time|days?|weeks?|months?|years?|dose|depth|reads|umis?|genes|cells|distance|"
            r"rank|passage)(?![a-z])")
CONDITIONS = "condition|treat|stim|disease|status|diagnosis|genotype|group|dose|time|sex"
CONTROLS = r"^(ctrl|control|untreated|unstim|vehicle|healthy|normal|wt|wild|baseline|mock|before|pre|no$|none|false|0)"
# An SVG longer than this, of some half a million cells, is not sent to the window.
MOST_SHAPES = 40_000_000
# What tables of genes call how variable a gene is, and whether more of it is more variable.
VARIABLE = (("variances_norm", True), ("highly_variable_rank", False),
            ("dispersions_norm", True), ("vst.variance.standardized", True),
            ("residual_variances", True), ("dispersions", True))
# The t-SNE of the cells, under the name scanpy gives it.
TSNE = "X_tsne"
# How long to wait, in seconds, for another window to let go of a file. One that was just closed
# may still be drawing a plot.
WAIT = 3
# Genes that are often among the first of a plot and seldom of interest, by what their names are. The
# ribosomal ones are those of the ribosome itself: RPS6KA1, by its name near them, is a kinase.
SELDOM_WANTED = (("Mitochondrial", r"(MT|mt|Mt)-.+"),
                 ("Ribosomal", r"(?i:RP[SL](A|P\d|\d+[AXYL]{0,2}\d*))"),
                 (None, r"(?i:MALAT1|NEAT1)"))
# More groups than this are not a grouping anyone reads from a legend.
MAX_GROUPS = 100

# The views of how a value is spread within groups, and what each calls what it draws.
SPREADS = {"violin": "violins", "box": "boxes", "ridge": "ridges", "histogram": "histogram"}

# What Cellestial calls the name of a cell where a plot tells it.
CELL = "Barcode"
# What ggrust tells of a box, in its order.
BOX = ("Upper whisker", "Upper quartile", "Median", "Lower quartile", "Lower whisker")

# Fewer genes than this in a file are a panel of chosen ones.
PANEL = 5_000

DEFAULTS = {
    "min_genes": 200,
    "max_genes": None,
    "max_mito": None,
    "min_cells": 3,
    # How many doublets are expected, in percent. They are looked for only where it is given.
    "doublets": None,
    "remove_doublets": False,
    "doublet_batch": None,
    "n_top_genes": 2000,
    "flavor": "seurat",
    "n_components": 50,
    # The column whose groups are batches to correct for. Never chosen for the user: what
    # differs between samples can be what they are about.
    "batch": None,
    "n_neighbors": 15,
    "metric": "euclidean",
    "min_dist": 0.5,
    "resolution": 1.0,
}

# What the user made of the cells, by the names it is kept under.
MADE = ("names", "picked", "splits", "scores", "trajectory", "activity")

# The test groups are compared by, unless the window says another. The list of markers, every
# plot of them and what is saved go by the same.
TEST = "wilcoxon"

# Scrublet's components, which each sample has to have more cells than.
DOUBLET_COMPONENTS = 30


def send(message: dict) -> None:
    text = json.dumps(message, default=str, allow_nan=False)
    with _LOCK:
        _OUT.write(text + "\n")
        _OUT.flush()


def quoted(value) -> str:
    """Text, or a list or dict of it, as Python code. Beyond ASCII it is left as it is: json would
    write an emoji as two \\u numbers, which Python reads as two characters that are none."""
    return json.dumps(value, ensure_ascii=False)


# What the steps of a plan are called in the window.
STEPS = {
    "SCAN": "Open the data",
    "WITH_DEFAULT_LAYER": "Take the values",
    "WITH_CELLS": "Measure each cell",
    "FILTER_CELLS": "Keep cells",
    "FILTER_GENES": "Keep genes",
    "SCRUBLET": "Find doublets",
    "NORMALIZE_TOTAL": "Normalise",
    "LOG1P": "Take logarithms",
    "HIGHLY_VARIABLE_GENES": "Find variable genes",
    "PCA": "Principal components",
    "HARMONY": "Correct batches",
    "NEIGHBORS": "Find neighbours",
    "UMAP": "UMAP",
    "LEIDEN": "Find clusters",
}

# What is said while one of them runs: the step of the panel it belongs to. The others are of the first.
DOING = {
    "SCRUBLET": "Doublet detection",
    "HIGHLY_VARIABLE_GENES": "Feature selection",
    "PCA": "Dimensionality reduction",
    "HARMONY": "Dimensionality reduction",
    "NEIGHBORS": "Neighbours and UMAP",
    "UMAP": "Neighbours and UMAP",
    "LEIDEN": "Clustering",
    "TSNE": "Computing the t-SNE",
}


class Problem(Exception):
    """Something to tell the user, in words written for them."""


class Cancelled(Exception):
    """The user stopped the job."""


def explain(error: BaseException) -> str:
    """The part of an error worth showing: what went wrong and the hint, not the links."""
    if "give both limits" in str(error):
        return "Nothing lies between the ends of the axis. Change one, or give both."
    lines = [line.strip() for line in str(error).splitlines() if line.strip()]
    lines = [line for line in lines if not line.startswith("docs:")]
    return "\n".join(lines[:3]) or type(error).__name__


def explain_typed(error: BaseException) -> str:
    """What is wrong with code that was typed for a plot."""
    twice = re.search(r"multiple values for keyword argument '(\w+)'", str(error))
    if twice:
        return f"{twice[1]} is set by the window already. Choose it there."
    if "unsupported operand type(s) for +" in str(error):
        return "That is not a layer, or anything else to add to a plot."
    if isinstance(error, NameError) and getattr(error, "name", None):
        return f"There is nothing called {error.name}."
    if "nodes limit reached" in str(error):
        return "That draws more than a picture can hold."
    return explain(error)


# --------------------------------------------------------------------------------------
# Opening
# --------------------------------------------------------------------------------------


def fingerprint(path: Path) -> str:
    """Names the cache of a file by where it is and when it last changed."""
    # A store is a folder, whose own time says little; its schema is rewritten with it.
    inner = path / "schema.json" if (path / "schema.json").is_file() else path
    stat = inner.stat()
    changed, size = stat.st_mtime_ns, stat.st_size
    if is_matrix_folder(path):
        # Its files can be written over without the folder showing it. What else is saved there is
        # nothing to it.
        parts = [(p.name, p.stat()) for p in sorted(path.iterdir()) if p.name.startswith(MATRIX_PARTS)]
        changed = [(name, p.st_mtime_ns) for name, p in parts]
        size = sum(p.st_size for _, p in parts)
    if is_zarr(path):
        # A part of it can be written anew without the folder itself showing it.
        parts = [p.stat() for p in path.rglob("*")]
        changed = max([changed, *(p.st_mtime_ns for p in parts)])
        size = sum(p.st_size for p in parts)
    if public.told_of(path, PUBLIC):
        # The same dataset downloaded anew is the same, but how long its conversion took is written in
        # it, which can make it a few bytes longer.
        size = 0
    text = f"{path.resolve()}|{changed}|{size}"
    return hashlib.sha256(text.encode()).hexdigest()[:20]


def beside(script: Path, what: str) -> Path:
    """The place of a table that a script reads, beside it. One of that name is written over only if
    the script there was reads it: the user was asked about the script alone."""
    before = script.read_text("utf-8", errors="replace") if script.is_file() else ""
    for number in itertools.count(1):
        place = script.with_name(f"{script.stem}-{what}{'' if number == 1 else f'-{number}'}.csv")
        if not place.exists() or place.name in before:
            return place


def as_stored(path: Path) -> Path:
    """The place of a file as the system has it. A Mac finds one by a name in other capitals too."""
    path = path.resolve()
    if sys.platform != "darwin":
        return path
    import fcntl

    file = os.open(path, os.O_RDONLY)
    try:
        return Path(os.fsdecode(fcntl.fcntl(file, fcntl.F_GETPATH, bytes(1024)).rstrip(b"\0")))
    finally:
        os.close(file)


def cache_of(path: Path) -> Path:
    """The folder for what is made of a file."""
    home, before = CACHE / fingerprint(as_stored(path)), CACHE / fingerprint(path)
    # A cellview before this one went by the name as it was written.
    if before.is_dir() and not home.exists():
        with contextlib.suppress(OSError):
            before.rename(home)
    return home


def read_apart(path: Path, place: Path) -> Dataset:
    """A file opened to be combined with others. What is made of it goes to some `place`, so one that is
    open in a window can be read too."""
    return Dataset(str(path), lambda *_: None, place=place)


def tidy() -> None:
    """Drops what was made of files nobody opens any more, but never an analysis: that is
    somebody's work, and the names they gave its clusters are nowhere else."""
    if not CACHE.is_dir():
        return
    limit = time.time() - KEEP_DAYS * 86400
    for folder in CACHE.iterdir():
        used = folder / "used"
        # What was made of .raw is in a folder of its own.
        if any((side / "analysis.json").is_file() or any(side.glob("subsets/*/subset.json"))
               for side in (folder, folder / "raw")):
            continue
        if used.is_file() and used.stat().st_mtime < limit:
            shutil.rmtree(folder, ignore_errors=True)
    combining.tidy(COMBINED, KEEP_DAYS, lambda store: cache_of(store).is_dir())
    public.tidy(PUBLIC, KEEP_DAYS, lambda store: cache_of(store).is_dir(), lock)


def is_zarr(path: Path) -> bool:
    return any((path / name).is_file() for name in (".zgroup", "zarr.json"))


# What the names of the files in a folder of 10x begin with.
MATRIX_PARTS = ("matrix.mtx", "barcodes.tsv", "features.tsv", "genes.tsv")


def is_matrix_folder(path: Path) -> bool:
    return any((path / name).is_file() for name in ("matrix.mtx", "matrix.mtx.gz"))


def is_mixed(atlas) -> bool:
    """Whether surface proteins, peaks or the like are counted beside the genes."""
    genes = atlas.features.to_polars()
    if "feature_type" not in genes.columns:
        return False
    kinds = set(genes["feature_type"].cast(str).to_list())
    return "Gene Expression" in kinds and len(kinds) > 1


def uneven_totals(block) -> float:
    """How far the totals of the cells are from one another, as a share of the usual total."""
    import numpy as np

    totals = np.asarray(block.sum(axis=1), dtype=float).ravel()
    totals = totals[totals > 0]
    # A few cells can have like totals by chance.
    if len(totals) < 10:
        return math.inf
    usual = float(np.median(totals))
    return float(np.median(np.abs(totals - usual))) / usual


def uneven_steps(block) -> float:
    """How far the values of a cell are from whole multiples of its lowest one. Counts that were
    divided by something of their cell still are such multiples, also where genes were left out."""
    import numpy as np

    found = []
    for row in block[:200]:
        values = row.data[row.data > 0]
        if not values.size:
            continue
        times = values / values.min()
        # Those as low as the lowest say nothing, and the highest are no longer exact.
        times = times[(times > 1.01) & (times < 20)]
        if times.size:
            # The lowest is mostly a count of one, else of two or three.
            found.append(min((np.abs(times * n - np.round(times * n)) for n in (1, 2, 3)), key=np.mean))
    values = np.concatenate(found) if found else np.empty(0)
    return float(values.mean()) if values.size >= 20 else math.inf


def is_logged(block) -> bool | None:
    """Whether values are the logarithms of normalised counts, or those counts themselves. Of the
    two, it is what has the marks of counts brought to one total. None where neither has."""
    import numpy as np
    import scipy.sparse as sparse

    block = sparse.csr_matrix(block, dtype=np.float64)
    for uneven in (uneven_totals, uneven_steps):
        plain, back = uneven(block), uneven(block.expm1())
        if min(plain, back) < 0.01:
            return back <= plain
    return None


def layer_kind(blocks) -> tuple[str, bool]:
    """What a layer holds, told from its values in the first cells: counts, log, normalized or
    scaled, and whether that is certain.

    A file's layer names are not to be trusted: a log-normalised X is often what is left
    in an .h5ad, and normalising it a second time gives a wrong answer without an error.
    """
    import numpy as np

    low, high, whole, seen, first = 0.0, 0.0, True, 0, None
    for batch in blocks:
        first = batch if first is None else first
        values = np.asarray(batch.data)
        if values.size:
            low, high = min(low, float(values.min())), max(high, float(values.max()))
            whole = whole and bool((values == np.round(values)).all())
        seen += 1
        if seen >= 4:
            break
    if low < 0:
        return "scaled", True
    if whole:
        return "counts", True
    # log1p of anything a cell can hold stays below this; normalised counts pass it.
    if high >= 20:
        return "normalized", True
    logged = is_logged(first)
    return "normalized" if logged is False else "log", logged is not None


# What the kinds are called in a note.
KINDS = {"counts": "raw counts", "log": "log-normalised values", "scaled": "scaled values",
         "normalized": "values that were not logged"}


def raw_of(path: Path) -> tuple[int, str, bool] | None:
    """What anndata keeps in .raw of a file: of how many genes, and what kind of values."""
    import anndata
    import h5py

    if path.is_dir():
        import zarr

        opened = contextlib.nullcontext(zarr.open_group(path, mode="r"))
    else:
        opened = h5py.File(path, "r")
    with opened as file:
        # Before its version 0.8, anndata wrote it as raw.X.
        values = file["raw/X"] if "raw" in file and "X" in file["raw"] else file.get("raw.X")
        if values is None:
            return None
        if not hasattr(values, "shape"):
            values = anndata.io.sparse_dataset(values)
        cells, genes = values.shape
        if getattr(values, "format", "csr") != "csr":
            # Stored gene by gene: some cells of it cannot be had without reading all.
            values = anndata.io.read_elem(values.group)
        blocks = (values[at:at + 512] for at in range(0, cells, 512))
        return genes, *layer_kind(blocks)


def raw_step(path: Path, copy: str) -> str:
    """Making a file of all genes in .raw, as Python. It is this that runs, and that a script has."""
    return "\n".join([
        "import anndata",
        "from scipy.sparse import csr_matrix",
        f"data = anndata.read_{'zarr' if path.is_dir() else 'h5ad'}({quoted(str(path))}).raw.to_adata()",
        "data.X = csr_matrix(data.X)",
        f"data.write_h5ad({quoted(copy)})",
    ])


def is_store(path: Path) -> bool:
    """Whether Cytoplex wrote this: one file, or a folder before its version 0.4."""
    return (path / "schema.json").is_file() or (path.suffix.lower() == ".cpx" and path.is_file())


def in_words(name: str) -> str:
    """The name of a column in small letters: clusterSize is read as cluster_size."""
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).lower()


def is_of_cells(name: str) -> bool:
    """Whether a column of this name says what a cell is like, and not where it is from."""
    name = in_words(name)
    return bool(re.search(OF_CELLS, name)) and not re.search(SAMPLES, name)


def numbers_groups(name: str) -> bool:
    """Whether whole numbers in a column of this name are those of clusters or samples. How many
    there are does not tell: there may be as few ages, or genes of a panel."""
    name = in_words(name)
    return bool(re.search(f"{CLUSTERS}|{SAMPLES}", name)) and not re.search(MEASURED, name)


def are_samples(groups: int, cells: int) -> bool:
    """Whether as many groups can be samples: a name hardly any cells share is something else."""
    return groups <= max(MAX_GROUPS, cells // 10)


def lock(file) -> bool:
    """Whether a file could be locked, which one at a time can. The system lets it go when the file
    is closed, also when the engine is killed."""
    try:
        if os.name == "nt":
            import msvcrt

            msvcrt.locking(file.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl

            fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except (BlockingIOError, PermissionError):
        return False
    except OSError as error:
        # Some drives cannot lock. That is no reason not to open anything on them.
        print(f"the cache could not be locked: {error}", file=sys.stderr)
    return True


class Dataset:
    # The caches this engine uses, and whether the window each is for has closed: what was begun
    # in it runs to its end.
    using: dict[Path, object] = {}

    def __init__(self, path: str, report, closed=lambda: False, subset: str | None = None,
                 place: Path | None = None, side: str | None = None) -> None:
        self.path = Path(path).expanduser()
        if not self.path.exists():
            raise Problem(f"There is no file at {self.path}")
        # What is made of the file is in `root`, what of its .raw, if that is shown, in the folder raw
        # there, which is `base` then, and what of the cells shown in `home`.
        self.root = self.base = self.home = place or cache_of(self.path)
        self.apart = place is not None
        self.home.mkdir(parents=True, exist_ok=True)
        (self.home / "used").touch()
        self._hold(report)
        Dataset.using[self.root] = closed
        self.subset = subset
        # Which of X and .raw was asked for, or else was shown last.
        self.side = side or self._last_side()
        try:
            self._open(report)
        except BaseException:
            self.close()
            raise

    def _hold(self, report) -> None:
        """Keep the cache of this file to oneself. Two that write there would undo each other's
        work, be they windows of one cellview or of two."""
        self.held = open(self.root / "lock", "a")  # noqa: SIM115 (`close` does)
        start = time.monotonic()
        while not lock(self.held):
            if (closed := Dataset.using.get(self.root)) and closed():
                report("Finishing what was begun in the window that was closed")
            elif time.monotonic() - start > WAIT:
                self.held.close()
                raise Problem(f"{self.path.name} is open in another window of cellview. Go on there, or "
                              "close it there and open it again here.")
            time.sleep(0.05)

    def close(self) -> None:
        """Let others have the cache."""
        Dataset.using.pop(self.root, None)
        self.held.close()

    def _open(self, report) -> None:
        self.notes: list[str] = []
        self.plots: OrderedDict[str, object] = OrderedDict()
        self.themes: dict[str, dict] = {}
        # How large the points of each are, as many cells get smaller ones.
        self.points: dict[str, float | None] = {}
        # The genes a plot chose itself, and those it left out as they are hidden.
        self.chose: dict[str, tuple[list[str], list[str]]] = {}
        self.by_share: list[str] | None = None
        # What `sound` found, by the plot.
        self.sounded: OrderedDict[str, tuple[dict, dict]] = OrderedDict()
        self.ranked: dict[tuple, object] = {}
        # The type each cell of the file looks like, by the model that says so.
        self.cell_types: dict[str, object] = {}
        # What tooltips say besides, by cell.
        self.told_of: dict[tuple, dict] = {}
        # The image of the tissue as it is drawn, with the data it was read of.
        self.tissue: tuple | None = None
        self.metrics = None
        self.drawn_at = None
        self.params: dict | None = None
        # The file the analysis shown is kept in, and what was put away on going back to the file,
        # or on going from there to the analysis again.
        self.store: str | None = None
        self.aside: dict | None = None
        # The analysis that the one shown took the place of, to compare the two and to go back to.
        self.before: dict | None = None
        # The names given to groups, by the column they are the groups of. The first has its names in
        # the column `NAMES`, so one without names any more keeps its place.
        self.names: dict[str, dict[str, str]] = {}
        # The `column` those names are in and the `code` that makes it, by the column they are of.
        self.named: dict[str, dict[str, str]] = {}
        # The cells of each group that was drawn on a map.
        self.picked: dict[str, list[str]] = {}
        self.picked_in: str | None = None
        # How groups of a column were split further, by that column: which `steps` were taken, the
        # `names` given to what they made, and how many `cells` each group had then.
        self.splits: dict[str, dict] = {}
        # What was made of that, by the name of the column it is in.
        self.split: dict[str, dict] = {}
        # The genes each score was asked for, by its name. Those of the cell cycle have none.
        self.scores: dict[str, list[str]] = {}
        self.scored: list[dict] = []
        # The `root` the cells were put in order from, a cell, and the `column` it was chosen in as
        # the middle of a group. What was made of that is in `ordered`.
        self.trajectory: dict | None = None
        self.ordered: dict | None = None
        # The pathways and regulators whose activity is a column, by the key of `samples.NETWORKS`,
        # and what was made of that.
        self.activity: dict[str, list[str]] = {}
        self.active: list[dict] = []
        # The columns made by some code, by that code, and the analysis they are of.
        self.made: dict[str, object] = {}
        self.values_of = None
        self.columns_seen: dict[str, object] = {}
        self.scan_arguments: dict = {}
        self.only_genes = False
        # Whether all genes of .raw are read in place of X.
        self.from_raw = False
        # X and .raw, where the user can turn from one to the other.
        self.sides: list[dict] = []

        # The samples it was made of, where it was here.
        self.combined = combining.told_of(self.path, COMBINED)
        if self.combined and self.combined["genes"] < self.combined["most"]:
            self.notes.append(f"Only the {self.combined['genes']:,} genes that every sample has are kept, of up to "
                              f"{self.combined['most']:,}.")
        if self.combined and self.combined["dropped"]:
            self.notes.append(f"{', '.join(self.combined['dropped'])} of each file was left out, as it was made of "
                              "that file alone.")
        # Where it was downloaded from, by the window.
        self.downloaded = public.told_of(self.path, PUBLIC)

        report("Reading the file")
        self.raw = self._scan(report)
        self._tell_kinds()
        # The file without its velocities, which the analysis starts from.
        self.start = None
        self._name_layers()
        self._read_raw(report)
        if self.subset is not None and self._subset_state(self.subset) is not None:
            self.home = self.base / "subsets" / self.subset
        self.counts = self._first("counts", COUNTED)
        # The counts the analysis shown started from, which may be others than one would now.
        self.began = self.counts
        # How long the analysis took, and the most memory meanwhile.
        self.cost: dict | None = None
        self._note_kinds()
        # What was said of the file it was converted from is still so.
        self.notes[:0] = [n for n in (self.downloaded or {}).get("notes", ()) if n not in self.notes]
        self.raw, self.numbered = self._number_groups(self.raw)
        self.cells_in_file = self.raw.count_cells()
        if self.subset is not None and self.home == self.base:
            self.subset = None
            self.notes.append("That subset was deleted, or the file has changed since. All cells are shown.")
        self.raw = self._only_subset(self.raw)
        self.atlas = self.raw
        self.drawn = self._drawn_before()
        self._restore()
        self._settle()

    # -- the file --------------------------------------------------------------------

    def _scan(self, report):
        import cytoplex as cp
        from cytoplex.errors import InputFileError, StoreInputError

        path, suffix = self.path, self.path.suffix.lower()
        self.source = path
        if is_store(path):
            self.format = "Cytoplex"
            return cp.scan(path)
        if suffix == ".h5ad" or (path.is_dir() and not is_matrix_folder(path)):
            self.format = "Zarr" if path.is_dir() else "H5AD"
            self.scan_arguments = {"on_duplicate_ids": "suffix"}
            if path.is_dir():
                # As a file it is read like any other, X and the layers by their names.
                report("Converting the folder")
                return self._with_symbols(self._rewrite(Problem(
                    f"{path.name} is not a folder cellview can read. It opens .cpx, a .zarr "
                    "saved by anndata, and the matrix folders of 10x.")))
            try:
                atlas = cp.scan(path, **self.scan_arguments)
            except StoreInputError:
                # The file has a layer called counts beside an X of something else.
                self.scan_arguments["layer"] = "X"
                atlas = cp.scan(path, **self.scan_arguments)
            except InputFileError as error:
                # Written by an old anndata, or stored gene by gene.
                report("Converting the file")
                atlas = self._rewrite(error)
        elif suffix == ".h5" or suffix == ".mtx" or path.is_dir():
            self.format = "10x"
            store = self.root / "source.cpx"
            if not is_store(store):
                report("Converting the matrix")
                cp.convert(path, store, on_duplicate_ids="suffix")
            self.source = store
            atlas = cp.scan(store)
            if is_mixed(atlas):
                # Their counts would weigh in every total, as if they were genes. Scanpy
                # leaves them out as well.
                everything = atlas.count_features()
                atlas = atlas.filter(cp.feature_col("feature_type") == "Gene Expression")
                self.only_genes = True
                self.notes.append(f"Only the genes are read: {everything - atlas.count_features():,} "
                                  "other features, such as surface proteins, are left out.")
            return atlas
        else:
            raise Problem(
                f"{path.name} is not a kind of file cellview reads. "
                "It opens .h5ad, .zarr, .cpx, 10x .h5 and Matrix Market."
            )
        return self._with_symbols(atlas)

    def _rewrite(self, error):
        import anndata
        import cytoplex as cp
        import scipy.sparse as sparse
        from cytoplex.errors import StoreInputError

        copy = self.root / "source.h5ad"
        if not copy.is_file():
            try:
                with warnings.catch_warnings():
                    warnings.simplefilter("ignore")
                    read = anndata.read_zarr if self.path.is_dir() else anndata.read_h5ad
                    data = read(self.path)
            except Exception:
                raise error from None
            if sparse.issparse(data.X):
                data.X = data.X.tocsr()
            for name in list(data.layers):
                if sparse.issparse(data.layers[name]):
                    data.layers[name] = data.layers[name].tocsr()
            data.raw = None
            part = copy.with_suffix(".part.h5ad")
            data.write_h5ad(part)
            os.replace(part, copy)
        self.source = copy
        try:
            return cp.scan(copy, **self.scan_arguments)
        except StoreInputError:
            self.scan_arguments["layer"] = "X"
            return cp.scan(copy, **self.scan_arguments)

    def _with_symbols(self, atlas):
        """Read gene symbols from the column that holds them, where the IDs are Ensembl's."""
        import cytoplex as cp

        genes = atlas.features.to_polars()
        ids = genes["feature_id"].head(200).to_list()
        ensembl = sum(str(i).startswith("ENS") for i in ids) > len(ids) / 2
        if "symbol" in genes.columns or not ensembl:
            return atlas
        for name in SYMBOLS:
            if name in genes.columns and genes[name].null_count() == 0:
                self.scan_arguments["symbol"] = name
                return cp.scan(self.source, **self.scan_arguments)
        return atlas

    def _tell_kinds(self) -> None:
        self.kinds = {}
        # The layers whose kind could not be told for certain.
        self.unsure: set[str] = set()
        for layer in self.raw.schema()["layers"]:
            name = layer["name"]
            self.kinds[name], certain = layer_kind(self.raw.layer(name).to_batches(n_cells=512))
            if not certain:
                self.unsure.add(name)

    def _name_layers(self) -> None:
        """Give an .h5ad's X a name that says what is in it."""
        import cytoplex as cp

        if self.format not in ("H5AD", "Zarr"):
            return
        # Cytoplex calls X "counts" unless told otherwise.
        kind = self.kinds.get("counts")
        if kind not in (None, "counts"):
            import h5py

            with h5py.File(self.source, "r") as file:
                stored = set(file.get("layers", {}))
            if "counts" not in stored and "X" not in stored:
                self.scan_arguments["layer"] = "X"
                self.raw = cp.scan(self.source, **self.scan_arguments)
                self.kinds = {("X" if n == "counts" else n): k for n, k in self.kinds.items()}
                self.unsure = {"X" if n == "counts" else n for n in self.unsure}

    def _read_raw(self, report) -> None:
        """Read .raw as a layer where it is of the same genes and has what the layers have not, or
        in place of X where nothing can be made of that. Any else the user can turn to, if there is
        something to be made of it."""
        import cytoplex as cp
        from cytoplex.errors import CytoplexError

        if self.format not in ("H5AD", "Zarr"):
            return
        try:
            there = raw_of(self.path)
        except Exception as error:  # noqa: BLE001 (what is beside the data is no reason to fail)
            print(f".raw could not be read: {error}", file=sys.stderr)
            self.notes.append("The file has a .raw, which could not be read and is not shown.")
            return
        if there is None:
            return
        genes, kind, certain = there
        here = self.raw.count_features()
        wanted = kind in ("counts", "log") and certain and self._first(kind) is None
        if wanted and genes == here and self.source == self.path and "raw" not in self.kinds:
            arguments = {**self.scan_arguments, "raw_layer": "raw"}
            try:
                self.raw = cp.scan(self.source, **arguments)
            except CytoplexError as error:
                print(f".raw is not read as a layer: {error}", file=sys.stderr)
            else:
                self.scan_arguments, self.kinds["raw"] = arguments, kind
                self.notes.append(f"The {KINDS[kind]} in .raw are read as well, as the layer raw.")
                return
        serves = self._first("counts") or self._start_layer()
        offered = kind != "scaled" and (wanted or genes != here) and not self.apart
        if kind in ("counts", "log") and genes >= here and not serves:
            had = dict(self.__dict__)
            try:
                self._take_raw(report)
                return
            except Exception as error:  # noqa: BLE001 (what can be read is shown, as before)
                self.__dict__.update(had)
                offered = False
                print(f".raw could not be converted: {error}", file=sys.stderr)
        if offered:
            self._offer_raw(genes, kind, report)
            return
        of = "as many genes" if genes == here else f"{genes:,} genes, beside the {here:,} read here"
        self.notes.append(f"The file also has a .raw, which is not shown: {KINDS[kind]} of {of}.")

    def _last_side(self) -> str:
        try:
            return (self.root / "side").read_text("utf-8")
        except OSError:
            return "X"

    def _offer_raw(self, genes: int, kind: str, report) -> None:
        """Let the user turn from X to .raw and back, and show the one chosen. What is made of .raw has
        a folder of its own, with all a file has there, so neither is mixed with the other."""
        own = self.kinds[self.scan_arguments.get("layer", "counts")]
        x = {"key": "X", "genes": self.raw.count_features(), "kind": KINDS[own]}
        if self.side == "raw":
            had = dict(self.__dict__)
            try:
                self.base = self.home = self.root / "raw"
                self.base.mkdir(exist_ok=True)
                self._take_raw(report, chosen=True)
            except Cancelled:
                raise
            except Exception as error:  # noqa: BLE001 (X can be shown, as before)
                self.__dict__.update(had)
                # A subset of .raw is none of X.
                self.side, self.subset = "X", None
                print(f".raw could not be converted: {error}", file=sys.stderr)
                self.notes.append("The .raw could not be read. X is shown.")
        self.sides = [{**x, "shown": not self.from_raw},
                      {"key": "raw", "genes": genes, "kind": KINDS[kind], "shown": self.from_raw}]
        part = self.root / "side.part"
        part.write_text("raw" if self.from_raw else "X", "utf-8")
        os.replace(part, self.root / "side")

    def _take_raw(self, report, chosen: bool = False) -> None:
        """Show all genes of .raw in place of X, from a copy: of an X that is scaled or the like, or as
        the user has `chosen`."""
        import cytoplex as cp

        copy = self.base / "raw.h5ad"
        if not copy.is_file():
            report("Converting the file")
            part = copy.with_suffix(".part.h5ad")
            with warnings.catch_warnings():
                warnings.simplefilter("ignore")
                exec(raw_step(self.path, str(part)), {})  # noqa: S102 (written here, from quoted names)
            # Another was made of X.
            (self.base / "start.h5ad").unlink(missing_ok=True)
            os.replace(part, copy)
        atlas = cp.scan(copy, on_duplicate_ids="suffix")
        before, own = self.raw.schema(), self.scan_arguments.get("layer", "counts")
        kind = KINDS[self.kinds[own]]
        self.source, self.scan_arguments = copy, {"on_duplicate_ids": "suffix"}
        self.raw, self.from_raw = self._with_symbols(atlas), True
        self._tell_kinds()
        self._name_layers()
        after = self.raw.schema()

        def names(schema: dict, part: str) -> set[str]:
            if part in ("cells", "features"):
                return {c["name"] for c in schema[part]["columns"]}
            return {one["name"] for one in schema[part]}

        if not chosen:
            self.notes.append(f"All {after['n_features']:,} genes of .raw are shown, "
                              f"{KINDS[next(iter(self.kinds.values()))]}, in place of the "
                              f"{before['n_features']:,} of X, which has {kind}.")
        lost = [short if chosen else f"{what} {', '.join(sorted(gone))}" for part, what, short in (
            ("layers", "the layers", "layers"), ("features", "the columns of genes", "gene columns"),
            ("cells", "the columns of cells", "cell columns"), ("embeddings", "the loadings", "loadings"),
            ("graphs", "the graphs", "graphs"),
        ) if (gone := names(before, part) - names(after, part) - ({own} if part == "layers" else set()))]
        if lost and chosen:
            self.notes.append(f"Only in X: {', '.join(lost)}.")
        elif lost:
            self.notes.append(f"What goes with X alone is left out: {'; '.join(lost)}.")

    def _note_kinds(self) -> None:
        """Say what was taken for the counts or the logarithms without being certain of it."""
        if self.counts is not None and self.counts not in COUNTED:
            part = " It leaves out what was not spliced." if self.counts.lower() == "spliced" else ""
            self.notes.append(f"The layer {self.counts} is taken for the raw counts, as it has whole "
                              f"numbers and no layer is called counts.{part}")
        layer = self._start_layer()
        if layer in self.unsure:
            self.notes.append(f"{layer} is taken for log-normalised values, but its numbers do not look "
                              "like logarithms of normalised counts. If they are none, the results are wrong.")
        if self.counts is None and layer is None and (layer := self._first("normalized")):
            self.notes.append(f"{layer} was normalised, but no logarithms were taken of it. The analysis "
                              "needs raw counts or log-normalised values, as sc.pp.log1p makes them.")

    @staticmethod
    def _number_groups(atlas):
        """The columns that number clusters or samples as groups, and the code that makes them so.
        Seurat and others write whole numbers there, which are names and nothing measured."""
        import polars as pl

        code = []
        for column in atlas.schema()["cells"]["columns"]:
            name = column["name"]
            if "Int" not in column["dtype"] or not numbers_groups(name):
                continue
            values = atlas.pull(name).drop_nulls().unique().sort()
            if len(values) > MAX_GROUPS and not (
                    re.search(SAMPLES, name, re.IGNORECASE) and are_samples(len(values), atlas.count_cells())):
                continue
            code += [
                "numbered = pl.DataFrame({",
                '    "cell_id": atlas.cell_ids(),',
                f"    {quoted(name)}: atlas.pull({quoted(name)}).cast(pl.String)",
                f"        .cast(pl.Enum({quoted(values.cast(pl.String).to_list())})),",
                "})",
                'atlas = atlas.join_cells(numbered, on="cell_id")',
            ]
        names = {"atlas": atlas, "pl": pl}
        exec("\n".join(code), names)  # noqa: S102 (written here, from quoted names)
        return names["atlas"], code

    def velocities(self) -> list[str]:
        """The velocities of an .h5ad, which go with the map in the file and no other."""
        if self.format not in ("H5AD", "Zarr"):
            return []
        return [e["name"] for e in self.raw.schema()["embeddings"] if e["name"].lower() in VELOCITIES]

    def _begin(self):
        """What the analysis starts from. Cytoplex cannot leave an embedding out of a file, so
        velocities are taken out of a copy of it."""
        import cytoplex as cp

        found = self.velocities()
        if found and self.start is None:
            import h5py

            copy = self.base / "start.h5ad"
            if not copy.is_file():
                part = copy.with_suffix(".part.h5ad")
                shutil.copyfile(self.source, part)
                with h5py.File(part, "a") as file:
                    for name in found:
                        del file["obsm"][name]
                os.replace(part, copy)
            self.start = self._only_subset(self._number_groups(cp.scan(copy, **self.scan_arguments))[0])
        return self.start or self.raw

    # -- subsets -----------------------------------------------------------------------
    # Some of the cells, analysed on their own from the counts of the file. Each has a folder with
    # the names of its cells and all that a file has too, so nothing else has to know of them.

    def _subset_state(self, which: str) -> dict | None:
        try:
            return json.loads((self.base / "subsets" / which / "subset.json").read_text("utf-8"))
        except (OSError, ValueError):
            return None

    def _write_subset(self, which: str, state: dict) -> None:
        place = self.base / "subsets" / which / "subset.json"
        place.with_suffix(".part").write_text(json.dumps(state, indent=2), "utf-8")
        os.replace(place.with_suffix(".part"), place)

    def _only_subset(self, atlas):
        if self.subset is None:
            return atlas
        import polars as pl

        cells = pl.read_csv(self.home / "cells.csv", schema_overrides={"cell_id": pl.String})
        return atlas.take_cells(cells["cell_id"].to_list())

    def subsets(self) -> list[dict]:
        """The subsets of this file, each after the one it was made of."""
        states = {folder.name: state for folder in sorted((self.base / "subsets").glob("*"))
                  if (state := self._subset_state(folder.name)) is not None}
        out = []

        def add(of: str | None, depth: int) -> None:
            for which, state in states.items():
                if state["of"] == of:
                    out.append({"id": which, "name": state["name"], "of": of, "depth": depth,
                                "cells": state["cells"]})
                    add(which, depth + 1)

        add(None, 1)
        return out

    def make_subset(self, name: str, column: str, groups: list[str], batch: str | None) -> dict:
        """Puts the cells of some groups down as a subset, and says which it is. It is analysed once it
        is opened, with the settings of now but for the cutoffs, which its cells have passed."""
        import polars as pl

        found = pl.DataFrame({"cell_id": self.shown.cell_ids(), "of": self.column(column).cast(pl.String)})
        cells = found.filter(pl.col("of").is_in(groups)).select("cell_id")
        if len(cells) < 10:
            raise Problem(f"A subset needs at least 10 cells, and these are {len(cells)}.")
        if len(cells) == len(found):
            raise Problem("These are all the cells there are. Leave a group out.")
        if batch and self.column(batch).filter(found["of"].is_in(groups)).n_unique() < 2:
            raise Problem(f"These cells are all of one {batch}. Choose None for the batch correction.")
        params = {**DEFAULTS, **(self.params or {}), **dict.fromkeys(CUTOFFS), "batch": batch,
                  **{key: DEFAULTS[key] for key in ("doublets", "remove_doublets", "doublet_batch")}}
        which = str(time.time_ns())
        (self.base / "subsets" / which).mkdir(parents=True)
        cells.write_csv(self.base / "subsets" / which / "cells.csv")
        self._write_subset(which, {"name": self._own_name(name.strip() or ", ".join(groups)), "of": self.subset,
                                   "column": column, "groups": groups, "cells": len(cells), "params": params})
        return {**self.info(), "made": which}

    def _own_name(self, name: str, own: str | None = None) -> str:
        taken = {one["name"] for one in self.subsets() if one["id"] != own}
        free, number = name, 2
        while free in taken:
            free, number = f"{name} {number}", number + 1
        return free

    def _the_subset(self, which: str) -> dict:
        state = self._subset_state(which)
        if state is None:
            raise Problem("That subset is not there any more.")
        return state

    def name_subset(self, which: str, name: str) -> dict:
        state = self._the_subset(which)
        if name.strip():
            self._write_subset(which, {**state, "name": self._own_name(name.strip(), which)})
        return self.info()

    def drop_subset(self, which: str) -> dict:
        """Deletes a subset and what was made of it. Those made of it have their own cells and stay."""
        state = self._the_subset(which)
        if which == self.subset:
            raise Problem("This subset is shown. Go to another first.")
        for one in self.subsets():
            if one["of"] == which:
                self._write_subset(one["id"], {**self._the_subset(one["id"]), "of": state["of"]})
        shutil.rmtree(self.base / "subsets" / which, ignore_errors=True)
        return self.info()

    def _first(self, kind: str, prefer=()) -> str | None:
        names = [name for name, k in self.kinds.items() if k == kind and name.lower() not in PARTS]
        # What was spliced is a part as well, though the best one there may be.
        names.sort(key=lambda name: name.lower() == "spliced")
        return next((n for n in prefer if n in names), names[0] if names else None)

    # -- what was worked out -----------------------------------------------------------

    def _state(self) -> Path:
        return self.home / "analysis.json"

    def _restore(self) -> None:
        """Pick up the analysis made of this file last time."""
        try:
            state = json.loads(self._state().read_text("utf-8"))
        except (OSError, ValueError):
            return
        self.aside, self.before = state.get("aside"), state.get("before")
        self._take_up(state)

    def _take_up(self, state: dict) -> None:
        """Show the analysis some state is of, with the names and groups that go with it."""
        import cytoplex as cp

        self.atlas, self.params, self.store = self.raw, None, state.get("store")
        self.began = self.counts
        self.cost = state.get("cost")
        self.names = state.get("names", {})
        self.picked = state.get("picked", {})
        self.scores = state.get("scores", {})
        self.trajectory = state.get("trajectory")
        self.activity = state.get("activity", {})
        self.splits = {}
        store = state.get("store")
        if store and self.from_raw and not state.get("from_raw"):
            # Of other genes and values. What was named or drawn of the file's own cells still fits.
            if "leiden" in self.names:
                self.names["leiden"] = {}
            self.trajectory = None
            self._save(None)
            self.notes.append("The last analysis was made of X and does not fit all genes of .raw. Run it again.")
            return
        # Those of an analysis that is gone do not fit the clusters of the file.
        self.splits = {} if store else state.get("splits", {})
        if store and is_store(self.home / store):
            try:
                atlas = cp.scan(self.home / store)
                if self.only_genes and is_mixed(atlas):
                    # Made by a cellview that took them for genes.
                    self.names = {}
                    return
                self.atlas, _ = self._number_groups(atlas)
                self.params = state.get("params")
                self._note_other_start(state)
                self.splits = state.get("splits", {})
            except Exception as error:
                self.notes.append(f"The last analysis could not be reopened: {explain(error)}")

    def _note_other_start(self, state: dict) -> None:
        """Say when the last analysis was made from another layer than it would be now."""
        whole = [n for n, k in self.kinds.items() if k == "counts" and n != "raw"]
        # A cellview that did not write it down took the first with whole numbers.
        usual = next((n for n in ("counts", "raw_counts") if n in whole), whole[0] if whole else None)
        before = state.get("counts", usual)
        if before != self.counts:
            self.began = before
            self.notes.append(f"The last analysis started from {before or 'values that are no counts'}, and "
                              f"would now from {self.counts or self._start_layer() or 'nothing in the file'}. "
                              "Run it again.")

    def _kept(self) -> dict:
        """All there is to keep of what is shown."""
        return {"store": self.store, "counts": self.began, "from_raw": self.from_raw,
                "params": self.params, "cost": self.cost, "names": self.names,
                "picked": self.picked, "splits": self.splits, "scores": self.scores,
                "trajectory": self.trajectory, "activity": self.activity}

    def _save(self, store: str | None) -> None:
        self.store = store
        text = json.dumps({**self._kept(), "aside": self.aside, "before": self.before}, indent=2)
        part = self._state().with_suffix(".part")
        part.write_text(text, "utf-8")
        os.replace(part, self._state())
        # Only now, so that what is written down never names a store that is gone.
        for old in self.home.glob("analysis-*.cpx"):
            if old.name in (store, *(kept["store"] for kept in (self.aside, self.before) if kept)):
                continue
            if old.is_dir():
                shutil.rmtree(old, ignore_errors=True)
            else:
                # On Windows a file still open stays until the next time.
                with contextlib.suppress(OSError):
                    old.unlink()

    # Which plots were made of this file, for the window to tell them from the rest. Kept
    # apart from the analysis, which another tab with the same file may be writing.

    def _drawn_before(self) -> list[str]:
        try:
            drawn = json.loads((self.home / "drawn.json").read_text("utf-8"))
        except (OSError, ValueError):
            return []
        return [d for d in drawn if isinstance(d, str)] if isinstance(drawn, list) else []

    def _remember_drawn(self, spec: dict) -> None:
        view = spec["view"]
        if view == "grid":
            return
        name = f"embedding:{spec['embedding']}" if view == "embedding" else view
        if name in self.drawn:
            return
        self.drawn.append(name)
        self._write_drawn()

    def _write_drawn(self) -> None:
        # Not being able to note it is no reason to keep the plot back.
        try:
            part = self.home / "drawn.part"
            part.write_text(json.dumps(self.drawn), "utf-8")
            os.replace(part, self.home / "drawn.json")
        except OSError as error:
            print(f"could not note the plot: {error}", file=sys.stderr)

    def _settle(self) -> None:
        """Take stock of the atlas shown: its columns, genes and the layer plots read."""
        self.schema = self.atlas.schema()
        layers = [layer["name"] for layer in self.schema["layers"]]
        if self.atlas is self.raw:
            kinds = self.kinds
            self.layer = next(
                (self._first(k, ("log1p", "lognorm", "X")) for k in ("log", "normalized", "counts")
                 if self._first(k)),
                next((n for n in layers if n.lower() not in PARTS), layers[0] if layers else None),
            )
        else:
            kinds = {**self.kinds, "log1p": "log"}
            self.layer = "log1p" if "log1p" in layers else self._start_layer()
        self.layer_says = kinds.get(self.layer, "unknown")
        self.shown = self.atlas.with_default_layer(self.layer) if self.layer else self.atlas
        self._apply_names()
        self._apply_picked()
        self._apply_splits()
        self._read_genes()
        self._apply_trajectory()
        self._apply_scores()
        self._apply_activity()
        self.plots.clear()
        self.sounded.clear()
        self.themes.clear()
        self.points.clear()
        self.chose.clear()
        self.ranked.clear()
        self.told_of.clear()
        self.columns_seen.clear()

    @staticmethod
    def _naming(column: str, into: str, names: dict[str, str], order: list[str]) -> str:
        """Giving groups other names, as Python. It is this that runs, and that a saved script has.
        Plots go by the order of the groups, also for their colours."""
        changed = {group: name for group, name in names.items() if group != name}
        return "\n".join([
            "names = pl.DataFrame({",
            '    "cell_id": atlas.cell_ids(),',
            f"    {quoted(into)}: atlas.pull({quoted(column)}).cast(pl.String)",
            f"        .replace({quoted(changed)}).cast(pl.Enum({quoted(order)})),",
            "})",
            'atlas = atlas.join_cells(names, on="cell_id")',
        ])

    def _apply_names(self) -> None:
        """Makes a column of the names given to the groups of each column, beside it."""
        import polars as pl

        self.named = {}
        columns = {c["name"] for c in self.schema["cells"]["columns"]}
        for number, (base, names) in enumerate(self.names.items()):
            names = {k: v for k, v in names.items() if v and v != k}
            if base not in columns or not names:
                continue
            values = self.atlas.pull(base)
            # Clusters given one name become one group, at the place of the first.
            order = (
                values.dtype.categories.to_list() if isinstance(values.dtype, pl.Enum)
                else values.drop_nulls().unique().sort().cast(pl.String).to_list()
            )
            order = list(dict.fromkeys(names.get(group, group) for group in order))
            column = self._free_name(f"{base}_{NAMES}" if number else NAMES)
            code = self._naming(base, column, names, order)
            self.shown = self.shown.join_cells(self._made(code, column), on="cell_id")
            self.named[base] = {"column": column, "code": code}

    def _named_of(self, column: str) -> str | None:
        """The column whose groups have their names in this one."""
        return next((base for base, one in self.named.items() if one["column"] == column), None)

    def _free_name(self, wanted: str) -> str:
        """What a column made here is called: a file saved with one has the name."""
        columns = {c["name"] for c in self.schema["cells"]["columns"]}
        number, name = 1, wanted
        while name in columns:
            number += 1
            name = f"{wanted}_{number}"
        return name

    def _apply_picked(self) -> None:
        import polars as pl

        self.picked_in = None
        if not self.picked:
            return
        groups = {cell: name for name, cells in self.picked.items() for cell in cells}
        ids = self.atlas.cell_ids()
        # An analysis with other cutoffs may have left out some, or all of a group.
        values = [groups.get(cell, REST) for cell in ids]
        there = set(values)
        if there == {REST}:
            return
        self.picked_in = self._free_name(PICKED)
        order = [name for name in (*self.picked, REST) if name in there]
        frame = pl.DataFrame({
            "cell_id": ids, self.picked_in: pl.Series(values, dtype=pl.Enum(order)),
        })
        self.shown = self.shown.join_cells(frame, on="cell_id")

    def pick(self, cells: list[str], column: str | None) -> dict:
        """What some cells are: how many, and how many of them are in each group of a column."""
        import polars as pl

        ids = pl.Series(self.shown.cell_ids())
        inside = ids.is_in(cells)
        out = {"cells": int(inside.sum()), "of": len(ids), "groups": []}
        if column is not None:
            values = self.column(column).cast(pl.String)
            counts = values.filter(inside).drop_nulls().value_counts()
            here = dict(counts.iter_rows())
            out["groups"] = [
                {"name": g["name"], "cells": here[g["name"]], "of": g["cells"]}
                for g in self.groups(column) if g["name"] in here
            ]
            out["groups"].sort(key=lambda g: -g["cells"])
        return out

    def keep_cells(self, name: str, cells: list[str]) -> dict:
        """Makes a group of cells that were drawn around, or adds them to the one of that
        name. A cell is in one group: the last it was put in."""
        there = set(self.atlas.cell_ids())
        cells = [cell for cell in cells if cell in there]
        if not cells:
            raise Problem("None of these cells are in the data any more. Select them again.")
        name = name.strip()
        if name.lower() == REST:
            raise Problem(f"The cells in no group are called {REST}. Choose another name.")
        if not name:
            number = 1
            while f"Group {number}" in self.picked:
                number += 1
            name = f"Group {number}"
        new = set(cells)
        kept = {n: [c for c in old if c not in new] for n, old in self.picked.items()}
        kept[name] = [*kept.get(name, []), *cells]
        self._keep_picked(kept)
        return {**self.info(), "kept": name}

    def _keep_picked(self, picked: dict[str, list[str]]) -> None:
        self.picked = {name: cells for name, cells in picked.items() if cells}
        self._settle()
        self._save(self.store)

    def _rename_picked(self, names: dict[str, str]) -> None:
        """Gives drawn groups other names. Without a name a group is taken away, and two of
        one name become one."""
        if REST in names or any(n.strip().lower() == REST for n in names.values()):
            raise Problem(f"The cells in no group are called {REST}, and nothing else is.")
        kept: dict[str, list[str]] = {}
        for old, cells in self.picked.items():
            if name := names.get(old, old).strip():
                kept.setdefault(name, []).extend(cells)
        self._keep_picked(kept)

    # Smaller groups are looked for within one with Leiden, on the graph of the analysis and
    # between the cells of that group alone, as scanpy's `restrict_to` does. Variable genes, PCA and
    # neighbours are not made anew for those cells: that is another method, with other groups.

    @staticmethod
    def _split_step(base: str, column: str, number: int, step: dict) -> str:
        """One split as Python. It is this that runs, and that a saved script has. The first
        starts from the groups as they were, and each other from what the one before made."""
        return (f"atlas = atlas.leiden(restrict_to=({quoted(column if number else base)}, "
                f"{quoted(step['groups'])}), into={quoted(column)}, "
                f"resolution={float(step['resolution'])}, seed=0)")

    def _split_labels(self, base: str, steps: list[dict]):
        """The groups after some splits, by the names Leiden gives them, as 0,1 of 0."""
        column = self._free_name(f"{base}_split")
        code = "\n".join(self._split_step(base, column, i, s) for i, s in enumerate(steps))
        return column, code, self._made(code, column)[column]

    def _split_names(self, base: str, labels: list[str]) -> dict[str, str]:
        """What each group is called: the name given to it, or else that of the group it is of
        with its number, or that of the column it was in from the start."""
        kept, before = self.splits[base], self.names.get(base, {})
        made = {label: step for step in kept["steps"] for label in step["made"]}

        def called(label: str) -> str:
            if name := kept["names"].get(label):
                return name
            if step := made.get(label):
                return called(step["groups"][0]) + "," + label.rpartition(",")[2]
            return before.get(label) or label

        return {label: called(label) for label in labels}

    def _apply_splits(self) -> None:
        """Makes a column of each that was split, beside the one it was split from."""
        import polars as pl
        from cytoplex.errors import CytoplexError

        self.split = {}
        columns = {c["name"] for c in self.schema["cells"]["columns"]}
        for base, kept in list(self.splits.items()):
            if base not in columns or not self.has_graph():
                continue
            try:
                column, code, values = self._split_labels(base, kept["steps"])
                cells = dict(values.drop_nulls().cast(pl.String).value_counts().iter_rows())
            except CytoplexError as error:
                print(f"a split could not be made again: {error}", file=sys.stderr)
                cells = None
            if cells != kept["cells"]:
                # Another version of Leiden may find others, which the names were not given to.
                del self.splits[base]
                self.notes.append(f"The groups of {base} that were split are whole again, as this version "
                                  "of cellview splits them otherwise. Split them again.")
                continue
            names = self._split_names(base, values.dtype.categories.to_list())
            if any(label != name for label, name in names.items()):
                # Groups given one name become one, at the place of the first.
                code += "\n" + self._naming(column, column, names, list(dict.fromkeys(names.values())))
            self.shown = self.shown.join_cells(self._made(code, column), on="cell_id")
            self.split[column] = {"base": base, "names": names, "code": code}

    def has_graph(self) -> bool:
        return any(g["name"] == "connectivities" for g in self.schema["graphs"])

    @staticmethod
    def _without(kept: dict, groups: set[str]) -> dict:
        """Splits without those of some groups, nor those of what they were split into."""
        steps, gone = [], set()
        for step in kept["steps"]:
            if (groups | gone).intersection(step["groups"]):
                gone.update(step["made"])
            else:
                steps.append(step)
        names = {label: name for label, name in kept["names"].items() if label not in gone}
        return {"steps": steps, "names": names, "cells": {}}

    def split_group(self, column: str, group: str, resolution: float) -> dict:
        """Looks for smaller groups within one, and leaves all the others as they are."""
        import polars as pl

        if not self.has_graph():
            raise Problem("Groups are split by which cells are neighbours, and these data do not say. Run "
                          "the analysis first.")
        if column == self.picked_in:
            raise Problem("Groups drawn on a map are not split. Split the clusters instead.")
        there = {c["name"]: c["dtype"] for c in self.schema["cells"]["columns"]}
        base, groups = column, [group]
        if column in self.split:
            # Under the names they are shown by, several may be one.
            base, names = self.split[column]["base"], self.split[column]["names"]
            groups = [label for label, name in names.items() if name == group]
        elif column not in there and (of := self._named_of(column)) is not None:
            # The names given to clusters, which are split as the clusters they are.
            base = of
            given = self.names[base]
            labels = self.atlas.pull(base).cast(pl.String).unique(maintain_order=True).drop_nulls()
            groups = [label for label in labels if (given.get(label) or label) == group]
        elif column not in there:
            raise Problem(f"The groups in {column} were made of a score, and only clusters and groups that "
                          "came with the file are split.")
        if there[base] not in ("Enum", "Categorical", "String"):
            raise Problem(f"{base} says yes or no of each cell, and only groups with names are split.")
        before = self.splits.get(base, {"steps": [], "names": {}, "cells": {}})
        kept = self._without(before, set(groups))
        old = (set(self._split_labels(base, kept["steps"])[2].cast(pl.String)) if kept["steps"]
               else set(self.atlas.pull(base).cast(pl.String)))
        step = {"groups": groups, "resolution": float(resolution)}
        labels = self._split_labels(base, [*kept["steps"], step])[2].drop_nulls()
        order = [label for label in labels.dtype.categories.to_list() if label not in old]
        if len(order) < 2:
            raise Problem(f"No smaller groups were found in {group} at {resolution:g}. A higher number "
                          "looks for smaller ones.")
        cells = dict(labels.cast(pl.String).value_counts().iter_rows())
        if len(cells) > MAX_GROUPS:
            raise Problem(f"That makes {len(cells)} groups, more than the {MAX_GROUPS} that can be shown. "
                          "Choose a lower number.")
        kept["steps"].append({**step, "made": order})
        self.splits[base] = {**kept, "cells": cells}
        self._settle()
        self._save(self.store)
        made = next(name for name, one in self.split.items() if one["base"] == base)
        return {**self.info(), "column": made, "chosen": self.split[made]["names"][order[0]],
                "lone": sum(cells[label] == 1 for label in order)}

    def join_again(self, column: str, group: str) -> dict:
        """Undoes the split a group came from, and any made of its parts since."""
        import polars as pl

        base, names = self.split[column]["base"], self.split[column]["names"]
        kept = self.splits[base]
        labels = {label for label, name in names.items() if name == group}
        step = next((s for s in reversed(kept["steps"]) if labels.intersection(s["made"])), None)
        if step is None:
            raise Problem(f"{group} was not split from another group.")
        kept = self._without(kept, set(step["groups"]))
        if kept["steps"]:
            labels = self._split_labels(base, kept["steps"])[2].drop_nulls().cast(pl.String)
            self.splits[base] = {**kept, "cells": dict(labels.value_counts().iter_rows())}
        else:
            del self.splits[base]
        self._settle()
        self._save(self.store)
        whole = step["groups"][0]
        if column in self.split:
            return {**self.info(), "column": column, "chosen": self.split[column]["names"][whole]}
        given = self.names.get(base, {})
        shown = self.named[base]["column"] if base in self.named else base
        return {**self.info(), "column": shown, "chosen": given.get(whole) or whole}

    def _rename_split(self, column: str, names: dict[str, str]) -> None:
        """Gives groups that were split other names, or without one those they had."""
        kept = self.splits[self.split[column]["base"]]["names"]
        for label, now in self.split[column]["names"].items():
            if (name := names.get(now)) is None:
                continue
            kept.pop(label, None)
            if name.strip():
                kept[label] = name.strip()
        self._settle()
        self._save(self.store)

    def _split_of(self, column: str) -> dict:
        """For the window: the groups that were split from another, and which that was."""
        base, names = self.split[column]["base"], self.split[column]["names"]
        out = {}
        for step in self.splits[base]["steps"]:
            before = self._split_names(base, step["groups"])
            for label in step["made"]:
                if label in names:
                    out[names[label]] = before[step["groups"][0]]
        return {"from": out}

    def _made(self, code: str, *columns: str):
        """The columns some code makes of the atlas, with the cells they are of."""
        import polars as pl

        if self.values_of is not self.atlas:
            self.made, self.values_of = {}, self.atlas
        if code not in self.made:
            names = {"atlas": self.atlas, "pl": pl}
            exec(code, names)  # noqa: S102 (written here, from numbers and quoted names)
            self.made[code] = names["atlas"].select(*columns)
        return self.made[code]

    def _found(self, wanted: list[str]) -> tuple[list[str], list[str]]:
        """Which genes of a list are in the data, by the names they have there, and which are not.
        Lists are often of the other species, or written in small letters."""
        written = {gene.upper(): gene for gene in reversed(self.genes)}
        ids = self.gene_names
        found, missing = {}, []
        for gene in wanted:
            here = gene if gene in self.gene_set else ids.get(gene) or written.get(gene.upper())
            here = here or written.get(ONCE.get(gene, ""))
            if here:
                found[here] = None
            else:
                missing.append(gene)
        return list(found), missing

    def _score_step(self, name: str, found: dict[str, list[str]]) -> str:
        """The scoring as Python. It is this that runs, and that a saved script has."""
        ids = {gene: i for i, gene in self.gene_names.items()}
        genes = [gene for some in found.values() for gene in some]
        # By symbol where all of them have one that is theirs alone, which reads better.
        by = "symbol" if all(ids[gene] != gene for gene in genes) else "id"
        lists = {k: quoted([ids[g] if by == "id" else g for g in some]) for k, some in found.items()}
        rest = f'by="{by}", layer={quoted(self.layer)}'
        if name == PHASES:
            return (f'atlas = atlas.score_genes_cell_cycle(s_genes={lists["s_genes"]}, '
                    f'g2m_genes={lists["g2m_genes"]}, {rest}, seed=0)')
        return f'atlas = atlas.score_genes({lists["genes"]}, {rest}, into={quoted(name)}, seed=0)'

    def _score(self, name: str, wanted: list[str]) -> dict:
        """What is known of a score, with its values as `cells`."""
        from cytoplex.errors import PlanError

        if self.layer_says != "log":
            raise Problem("Scores are made of log-normalised values, and these data have none yet. "
                          "Run the analysis first.")
        lists = CYCLE if name == PHASES else {"genes": wanted}
        looked = {k: self._found(genes) for k, genes in lists.items()}
        found = {k: here for k, (here, _) in looked.items()}
        missing = [gene for _, those in looked.values() for gene in those]
        if name == PHASES:
            for phase, k in (("S", "s_genes"), ("G2/M", "g2m_genes")):
                if len(found[k]) < len(CYCLE[k]) / 2:
                    raise Problem(f"Only {len(found[k])} of the {len(CYCLE[k])} genes that tell {phase} "
                                  "phase are in these data, too few to go by.")
        elif not found["genes"]:
            raise Problem("None of these genes are in the data. Names are looked for as they are "
                          "written in the file, such as CD3E.")
        columns = list(PHASED) if name == PHASES else [name]
        code = self._score_step(name, found)
        try:
            cells = self._made(code, *columns)
        except PlanError as error:
            raise Problem("A score compares the genes with others that are as high in the cells, and "
                          "these data have too few genes for that.") from error
        return {"name": name, "columns": columns, "code": code, "missing": missing,
                "found": sum(map(len, found.values())), "cells": cells}

    def _apply_scores(self) -> None:
        """Makes columns of the scores that were asked for."""
        self.scored = []
        for name, wanted in self.scores.items():
            try:
                score = self._score(name, wanted)
                there = {c["name"] for c in self.shown.schema()["cells"]["columns"]}
                if taken := there.intersection(score["columns"]):
                    raise Problem(f"There is a column called {min(taken)} now. Score the genes "
                                  "again under another name.")
            except Problem as problem:
                # With other cutoffs its genes may be back.
                self.scored.append({"name": name, "columns": [], "found": 0, "missing": [],
                                    "why": str(problem)})
                continue
            self.shown = self.shown.join_cells(score["cells"], on="cell_id")
            self.scored.append(score)

    def score(self, name: str, genes: list[str]) -> dict:
        """Scores each cell for a set of genes, or for the cell cycle by the name of that."""
        name = name.strip()
        if not name:
            number = 1
            while f"Score {number}" in self.scores:
                number += 1
            name = f"Score {number}"
        if ":" in name:
            raise Problem("A name cannot have a colon in it. Choose another.")
        if name == PHASES and genes:
            raise Problem(f"{PHASES} is the name of the scores of its phases. Choose another.")
        if name != PHASES and not genes:
            raise Problem("Type the genes of the set, with a space or a comma between them.")
        own = {c for s in self.scored if s["name"] == name for c in s["columns"]}
        there = {c["name"] for c in self.shown.schema()["cells"]["columns"]} - own
        for column in PHASED if name == PHASES else (name,):
            if column in there or column in self.gene_set:
                what = "gene" if column in self.gene_set else "column"
                raise Problem(f"There is a {what} called {column} already."
                              + ("" if name == PHASES else " Choose another name."))
        # Asked before anything is kept, so that what cannot be scored is said and not listed.
        self._score(name, genes)
        self.scores[name] = genes
        self._settle()
        self._save(self.store)
        return {**self.info(), "scored": self._columns_of(name)}

    def _columns_of(self, name: str) -> list[str]:
        return next(s["columns"] for s in self.scored if s["name"] == name)

    def drop_score(self, name: str) -> dict:
        self.scores.pop(name, None)
        self._settle()
        self._save(self.store)
        return self.info()

    def _trajectory_step(self, root: str) -> str:
        """Putting the cells in order as Python. It is this that runs, and that a saved script has.
        Cells no path of neighbours leads to have no place in the order, which Cytoplex writes as
        infinity."""
        into = quoted(self._free_name(PSEUDOTIME))
        return "\n".join([
            f"atlas = atlas.diffmap(seed=0).dpt({quoted(root)}, into={into})",
            "order = pl.DataFrame({",
            '    "cell_id": atlas.cell_ids(),',
            f'    {into}: atlas.pull({into}).replace(float("inf"), None),',
            "})",
            'atlas = atlas.join_cells(order, on="cell_id")',
        ])

    def _apply_trajectory(self) -> None:
        """Makes a column of the order of the cells, and says where in it each group is."""
        from cytoplex.errors import CytoplexError

        self.ordered = None
        if self.trajectory is None or not self.has_graph():
            return
        root, into = self.trajectory["root"], self._free_name(PSEUDOTIME)
        code = self._trajectory_step(root)
        try:
            cells = self._made(code, into)
        except CytoplexError as error:
            print(f"the cells could not be put in order again: {error}", file=sys.stderr)
            self.trajectory = None
            self.notes.append("The order of the cells could not be made again. Make it anew.")
            return
        self.shown = self.shown.join_cells(cells, on="cell_id")
        there = {c["name"] for c in self.shown.schema()["cells"]["columns"]}
        # Names that were taken back are gone with their column.
        column = next((c for c in (self.trajectory["column"], "leiden") if c in there), None)
        group, groups = self._along(column, into, root) if column else (None, [])
        self.ordered = {"column": into, "group": group, "groups": groups,
                        "apart": cells[into].null_count(), "by": column, "code": code}

    def _along(self, by: str, into: str, root: str) -> tuple[str | None, list[dict]]:
        """The group the first cell is in, and all of them in the order of their middle cells. Each
        has the one before it that it is most connected to by PAGA, which says how many times as
        many neighbours they share as they would by chance, and 1 at the most."""
        import polars as pl

        cells = self.shown.select(by, into).drop_nulls(by).with_columns(pl.col(by).cast(pl.String))
        first = cells.filter(pl.col("cell_id") == root)[by]
        first = first[0] if len(first) else None
        middles = cells.group_by(by).agg(pl.col(into).median()).iter_rows()
        # The first is where the user said it begins, though its middle may be a little later than
        # that of the next.
        middles = sorted(middles, key=lambda one: (one[0] != first, one[1] is None, one[1] or 0, one[0]))
        graphs = {g["name"] for g in self.schema["graphs"]}
        graph = "distances" if "distances" in graphs else "connectivities"
        links: dict[str, dict[str, float]] = {}
        for row in self.shown.paga(by, graph=graph).collect().iter_rows(named=True):
            one, other = row["group"], row["other_group"]
            links.setdefault(one, {})[other] = links.setdefault(other, {})[one] = row["connectivity"]
        out, before = [], []
        for name, at in middles:
            near = {b: links.get(name, {}).get(b, 0) for b in before}
            nearest = max(near, key=near.get, default=None)
            linked = nearest is not None and at is not None and near[nearest] > 0
            out.append({"name": name, "at": finite(at), "after": nearest if linked else None,
                        "link": finite(near[nearest]) if linked else None})
            before.append(name)
        return first, out

    def order_cells(self, column: str, group: str) -> dict:
        """Puts the cells in order from a group on: how far each is from the cell in the middle of
        it, by steps from neighbour to neighbour (diffusion pseudotime)."""
        import numpy as np
        import polars as pl
        from cytoplex.errors import CytoplexError

        if not self.has_graph():
            raise Problem("Cells are put in order by which are neighbours, and these data do not say. Run "
                          "the analysis first.")
        inside = (self.column(column).cast(pl.String) == group).fill_null(False).to_numpy()
        if not inside.any():
            raise Problem(f"There is no group {group} in {column}. Choose another to start from.")
        try:
            # The steady state comes first and says nothing, and `dpt` goes by the nine after it.
            places = self.atlas.diffmap(seed=0).collect().embedding("X_diffmap").to_numpy()[:, 1:10]
            # In the middle, as a cell at the edge of a group can be at the wrong end of it.
            apart = ((places[inside] - places[inside].mean(axis=0)) ** 2).sum(axis=1)
            root = self.atlas.cell_ids()[int(np.flatnonzero(inside)[apart.argmin()])]
            self._made(self._trajectory_step(root), self._free_name(PSEUDOTIME))
        except CytoplexError as error:
            raise Problem("These cells are too few, or too loosely connected, to be put in order. Run the "
                          "analysis with more neighbours.") from error
        self.trajectory = {"column": column, "root": root}
        self._settle()
        self._save(self.store)
        return self.info()

    def drop_order(self) -> dict:
        self.trajectory = None
        self._settle()
        self._save(self.store)
        return self.info()

    def _network(self, key: str) -> Path:
        """The table that tells how active some pathways or regulators are, if it is downloaded."""
        name, _, of = samples.NETWORKS[key]
        species = self.species()
        if species is None:
            raise Problem(f"{name} are told by genes of human or mouse, and the names of these genes are "
                          "of neither.")
        if species not in of:
            raise Problem(f"{name} are told by genes of {' or '.join(of)}, and these are of {species}. "
                          "There is no table of those.")
        return MODELS / f"{key}-{species}.csv"

    def _activity_step(self, key: str, some: list[str], table: Path) -> str:
        """Telling how active something is, as Python. It is this that runs, and that a saved script
        has. The activity of one does not depend on which others are asked for."""
        features = self.atlas.features.to_polars()
        by, twice = "id", []
        if "symbol" in features.columns:
            symbols = features["symbol"].cast(str).drop_nulls()
            by, twice = "symbol", sorted(symbols.filter(symbols.is_duplicated()).unique())
        # A name several genes have says nothing of either.
        known = f'~pl.col("target").is_in({quoted(twice)}), ' if twice else ""
        return "\n".join([
            f"genes = pl.read_csv({quoted(str(table))})",
            f'genes = genes.filter({known}pl.col("source").is_in({quoted(some)}))',
            f'atlas = atlas.score_gene_sets(genes, by="{by}", layer={quoted(self.layer)}, into="{key}")',
        ])

    def _apply_activity(self) -> None:
        """Makes columns of the activities that were asked for."""
        from cytoplex.errors import CytoplexError

        self.active = []
        for key, some in self.activity.items():
            for name in some:
                column, why = f"{key}_{name}", None
                try:
                    if self.layer_says != "log":
                        raise Problem("It is made of log-normalised values, and these data have none. "
                                      "Run the analysis.")
                    if not self._network(key).is_file():
                        raise Problem("Its table of genes is gone. Compute the activity to get it again.")
                    if column in {c["name"] for c in self.shown.schema()["cells"]["columns"]}:
                        raise Problem(f"There is a column called {column} already.")
                    cells = self._made(self._activity_step(key, [name], self._network(key)), column)
                    self.shown = self.shown.join_cells(cells, on="cell_id")
                except Problem as problem:
                    why = str(problem)
                except CytoplexError as error:
                    # With other cutoffs its genes may be back.
                    print(f"{column} could not be made: {error}", file=sys.stderr)
                    why = "Too few of the genes that tell it are in the data now."
                self.active.append({"key": key, "name": name, "column": None if why else column, "why": why})

    def find_active(self, key: str, column: str, fetch: bool) -> dict:
        """Which pathways or regulators are more active in each group than in the other cells, by how
        many standard deviations. Without the table that is only said, for the user to agree to the
        download."""
        import numpy as np
        import polars as pl

        if self.layer_says != "log":
            raise Problem("Activity is told from log-normalised values, and these data have none yet. "
                          "Run the analysis first.")
        table = self._network(key)
        if not table.is_file():
            if not fetch:
                return {"missing": True}
            try:
                samples.fetch_network(key, self.species(), table)
            except samples.Failed as error:
                raise Problem(str(error)) from error
        groups = self.column(column).cast(pl.String).to_numpy()
        names = [name for name in dict.fromkeys(groups) if name is not None]
        if len(names) < 2:
            raise Problem(f"Groups are compared with each other, and {column} has only one.")
        features = self.atlas.features.to_polars()
        there = set(features["symbol" if "symbol" in features.columns else "feature_id"].cast(pl.String))
        genes = pl.read_csv(table).with_columns(here=pl.col("target").is_in(list(there)))
        found = genes.filter("here").group_by("source", maintain_order=True).len()
        # Decoupler's least number of genes to go by, as in Cytoplex.
        known = found.filter(pl.col("len") >= 5)["source"].to_list()
        if not known:
            raise Problem("Too few of the genes that tell what is active are in these data. Files where "
                          "genes were left out cannot be used.")
        apart = {name: [] for name in names}
        inside = {name: groups == name for name in names}
        for start in range(0, len(known), AT_A_TIME):
            some = known[start:start + AT_A_TIME]
            code = self._activity_step(key, some, table)
            scope = {"atlas": self.atlas, "pl": pl}
            exec(code, scope)  # noqa: S102 (written here, from quoted names)
            values = scope["atlas"].select(*(f"{key}_{name}" for name in some)).drop("cell_id")
            values = values.cast(pl.Float64).fill_null(float("nan")).to_numpy()
            spread = np.nanstd(values, axis=0)
            for name in names:
                more = np.nanmean(values[inside[name]], 0) - np.nanmean(values[~inside[name]], 0)
                with np.errstate(divide="ignore", invalid="ignore"):
                    apart[name] += (more / spread).tolist()
        out = {}
        for name in names:
            listed = [(one, by) for one, by in zip(known, apart[name], strict=True) if math.isfinite(by)]
            listed.sort(key=lambda one: -one[1])
            if key == "collectri":
                # What is less active has no end, and says less.
                listed = [one for one in listed if one[1] > 0][:MOST_ACTIVE]
            out[name] = listed
        shares = self._shares_with(sorted({one for listed in out.values() for one, _ in listed}), inside)
        return {
            "groups": {group: [{"name": one, "by": by, "seen": shares.get((group, one))}
                               for one, by in listed] for group, listed in out.items()},
            "found": genes.filter("here")["target"].n_unique(), "of": genes["target"].n_unique(),
        }

    def _shares_with(self, some: list[str], inside: dict) -> dict[tuple[str, str], float]:
        """Which share of the cells of each group has any of a gene, for those of the names that are
        genes in the data."""
        from cytoplex import feature_col

        ids = {gene: i for i, gene in self.gene_names.items()}
        ids = {ids[name]: name for name in some if name in ids}
        if not ids:
            return {}
        few = self.atlas.filter(feature_col("feature_id").is_in(list(ids)))
        has = few.layer(self.layer).to_scipy().tocsr() > 0
        order = [ids[i] for i in few.feature_ids()]
        return {(group, name): float(share) for group, those in inside.items()
                for name, share in zip(order, has[those.nonzero()[0]].mean(axis=0).A1, strict=True)}

    def show_active(self, key: str, name: str) -> dict:
        """Makes a column of the activity of one pathway or regulator."""
        some = self.activity.setdefault(key, [])
        if name not in some:
            some.append(name)
        self._settle()
        made = next(a for a in self.active if (a["key"], a["name"]) == (key, name))
        if made["why"]:
            self._forget_active(key, name)
            raise Problem(made["why"])
        self._save(self.store)
        return {**self.info(), "shown": made["column"]}

    def drop_active(self, key: str, name: str) -> dict:
        self._forget_active(key, name)
        self._save(self.store)
        return self.info()

    def _forget_active(self, key: str, name: str) -> None:
        # A key with nothing left would look like something made, to `_change_places`.
        left = {k: [one for one in some if (k, one) != (key, name)] for k, some in self.activity.items()}
        self.activity = {k: some for k, some in left.items() if some}
        self._settle()

    def _networks(self, species: str | None) -> list[dict]:
        """For the window: what the activity of can be told, and of which size the download is."""
        out = []
        for key, (name, about, of) in samples.NETWORKS.items():
            megabytes = of[species][2] if species in of else None
            out.append({"key": key, "name": name, "of": about, "megabytes": megabytes})
        return out

    def _read_genes(self) -> None:
        table = self.atlas.features.to_polars()
        ids = table["feature_id"].to_list()
        if "symbol" in table.columns:
            symbols = [None if s is None else str(s) for s in table["symbol"].to_list()]
            counts: dict[str, int] = {}
            for s in symbols:
                counts[s] = counts.get(s, 0) + 1
            known = set(ids)
            self.genes = [
                s if s and counts[s] == 1 and s not in known else i
                for i, s in zip(ids, symbols, strict=True)
            ]
        else:
            self.genes = ids
        self.gene_set = set(self.genes)
        self.gene_names = dict(zip(ids, self.genes, strict=True))
        self.by_variance, self.variable = self._by_variance(table)
        self.gene_rank = False

    def _by_variance(self, table) -> tuple[list[str] | None, int]:
        """The genes, those that vary most among the cells first, and how many are marked as
        highly variable. None where the table does not say."""
        import polars as pl

        found = next(((name, down) for name, down in VARIABLE if name in table.columns
                      and table[name].dtype.is_numeric()), None)
        if found is None:
            return None, 0
        name, down = found
        marked = pl.lit(False)
        if table.schema.get("highly_variable") == pl.Boolean:
            marked = pl.col("highly_variable").fill_null(False)
        order = table.select(
            pl.Series("gene", self.genes), marked.alias("marked"),
            pl.col(name).cast(pl.Float64).fill_nan(None).alias("by"),
        ).sort(["marked", "by"], descending=[True, down], nulls_last=True, maintain_order=True)
        return order["gene"].to_list(), int(order["marked"].sum())

    def rank_genes(self) -> dict:
        """The genes, the most variable first.

        By their variance in the counts against what is usual at their mean (Seurat's
        third way), where there are counts. The score of the analysis is relative to genes
        of a like mean, which puts genes hardly any cell has at the head.
        """
        if not self.gene_rank:
            most = min(int((self.params or DEFAULTS)["n_top_genes"]), len(self.genes))
            has = {layer["name"] for layer in self.schema["layers"]}
            try:
                if self.counts in has:
                    plan = self.shown.hvg(layer=self.counts, flavor="seurat_v3", n_top_genes=most)
                    table = plan.features.to_polars()
                    self.by_variance, self.variable = self._by_variance(table)
                elif self.by_variance is None:
                    plan = self.shown.hvg(layer=self.layer, n_top_genes=most)
                    self.by_variance, self.variable = self._by_variance(plan.features.to_polars())
            except Exception as error:  # noqa: BLE001 (an order is no reason to fail)
                print(f"the genes could not be ranked: {error}", file=sys.stderr)
            self.gene_rank = True
        return {"genes": self.by_variance or self.genes, "variable": self.variable}

    # -- describing it -----------------------------------------------------------------

    def column(self, name: str):
        if name not in self.columns_seen:
            self.columns_seen[name] = self.shown.pull(name)
        return self.columns_seen[name]

    def columns(self) -> list[dict]:
        out = []
        for column in self.shown.schema()["cells"]["columns"]:
            name, dtype = column["name"], column["dtype"]
            if name == "cell_id":
                continue
            if dtype in ("Enum", "Categorical", "String", "Boolean"):
                groups = column.get("n_categories")
                # A subset can lack some of the groups its column knows.
                if groups is None or self.subset is not None:
                    groups = self.column(name).n_unique()
                kind = "groups" if groups <= MAX_GROUPS else "text"
                out.append({"name": name, "kind": kind, "groups": groups})
            elif "Int" in dtype or "Float" in dtype:
                out.append({"name": name, "kind": "numbers"})
        return out

    def processed(self) -> list[str]:
        """What the file has that an analysis makes, if it was analysed elsewhere: the cells laid out, and
        their neighbours or groups. By what is in it alone, and nothing of a subset, which is there to
        be analysed."""
        if self.subset is not None:
            return []
        schema = self.raw.schema()
        there = {e["name"].lower() for e in schema["embeddings"] if e["axis"] == "cells" and (e["width"] or 0) >= 2}
        laid = [said for name, said in LAID.items() if name in there]
        groups = set()
        for column in schema["cells"]["columns"]:
            name = in_words(column["name"])
            if (column["dtype"] not in ("Enum", "Categorical", "String") or not re.search(CLUSTERS, name)
                    or re.search(MEASURED, name)):
                continue
            count = column.get("n_categories") or self.raw.pull(column["name"]).n_unique()
            if 1 < count <= MAX_GROUPS:
                groups.add("cell types" if re.search(TYPES, name) else "clusters")
        found = sorted(groups, reverse=True)
        if any(g["name"] == "connectivities" for g in schema["graphs"]):
            found.append("neighbours")
        if not laid or not found:
            return []
        log = self._start_layer()
        return [*laid, *found, *(["log values"] if log and log not in self.unsure else [])]

    def maps(self) -> list[str]:
        """What the cells can be drawn on."""
        embeddings = [
            e["name"] for e in self.shown.schema()["embeddings"]
            if e["axis"] == "cells" and (e["width"] or 0) >= 2
        ]
        # The picture people look for first leads.
        order = {"X_umap": 0, "X_tsne": 1, "X_pca": 2}
        embeddings.sort(key=lambda n: (order.get(n, 3), n))
        return embeddings

    def info(self) -> dict:
        title = self.path.name
        for ending in (".h5ad", ".cpx", ".zarr", ".h5", ".mtx"):
            title = title.removesuffix(ending)
        # Asked for once, as it reads the names of all genes.
        found = self.species()
        return {
            "title": title,
            "path": str(self.path),
            "source": self.downloaded and f"{self.downloaded['paper'] or self.downloaded['title']}, from CELLxGENE",
            "format": self.format,
            "cells": self.shown.count_cells(),
            "cells_read": self.raw.count_cells(),
            "cells_in_file": self.cells_in_file,
            "subset": self.subset,
            "subsets": self.subsets(),
            "sides": self.sides,
            "processed": self.processed(),
            "genes_read": self.raw.count_features(),
            # The most variable first, as they are suggested.
            "genes": self.by_variance or self.genes,
            "variable": self.variable,
            "columns": self.columns(),
            "embeddings": self.maps(),
            "layers": [{"name": n, "kind": k} for n, k in self.kinds.items()],
            "layer": self.layer,
            "layer_kind": self.layer_says,
            "analysed": self.params is not None,
            "cost": self.cost if self.params is not None else None,
            "can_bring_back": self.can_bring_back(),
            "can_compare": self.can_compare(),
            "has_counts": self.counts is not None,
            "batches": self.batches(),
            "doublets": self.doublets_found(),
            "has_graph": self.has_graph(),
            "params": self.params or (self._the_subset(self.subset)["params"] if self.subset else
                                      {**DEFAULTS, "min_genes": self.least_genes()}),
            "names": self.names,
            "named": {base: one["column"] for base, one in self.named.items()},
            "picked": self.picked_in,
            "splits": {column: self._split_of(column) for column in self.split},
            "scores": [{k: s.get(k) for k in ("name", "columns", "found", "missing", "why")}
                       for s in self.scored],
            "can_score": self.layer_says == "log",
            "networks": self._networks(found),
            "active": self.active,
            "trajectory": self.ordered and {k: v for k, v in self.ordered.items() if k != "code"},
            "drawn": self.drawn,
            "palettes": palettes(),
            "tissues": [
                {"key": key, "name": name if species == "human" else f"{name}, {species}",
                 "types": types, "megabytes": size, "of": of}
                for key, name, species, types, size, _, _, of in samples.TISSUES
                if found in (None, species)
            ],
            "spots": self.spots,
            "least_genes": self.least_genes(),
            "notes": self.notes + self._left_with_file(),
        }

    # -- quality control ---------------------------------------------------------------

    def mito(self):
        """The mitochondrial genes: MT- in people, mt- in mice."""
        from cytoplex import feature_col

        names = {c["name"] for c in self.raw.schema()["features"]["columns"]}
        column = feature_col("symbol" if "symbol" in names else "feature_id").str
        return column.starts_with("MT-") | column.starts_with("mt-") | column.starts_with("Mt-")

    def mito_begins(self) -> list[str]:
        """What the names of the mitochondrial genes begin with in these data."""
        genes = self.raw.features.to_polars()
        names = genes["symbol" if "symbol" in genes.columns else "feature_id"].cast(str).drop_nulls()
        return [begin for begin in ("MT-", "mt-", "Mt-") if names.str.starts_with(begin).any()]

    def with_metrics(self):
        from cytoplex import qc

        return self.raw.with_default_layer(self.counts).with_cells(
            n_genes_by_counts=qc.features_detected(),
            total_counts=qc.total_counts(),
            pct_counts_mt=qc.percent_counts_in(self.mito()),
        )

    def quality(self):
        if self.counts is None:
            raise Problem("Quality control needs raw counts, and this file has none.")
        if self.metrics is None:
            table = self.with_metrics().cells.to_polars()
            self.metrics = table.select("cell_id", *METRICS)
        return self.metrics

    def suggest(self) -> dict:
        """Cutoffs from the data: how far a cell may stray from the median.

        The number of genes on a log scale within 5 median absolute deviations and the
        mitochondrial share within 3, as the single-cell best practices book does. That takes the
        cells for one population. With as many poor ones as good ones the median is between the
        two and the deviation is huge, so that no cell is beyond it: then there is none to suggest.
        """
        import numpy as np

        table = self.quality()
        genes = np.log1p(table["n_genes_by_counts"].to_numpy().astype(float))
        mito = np.nan_to_num(table["pct_counts_mt"].to_numpy().astype(float))
        median = float(np.median(genes))
        spread = float(np.median(np.abs(genes - median)))
        most = math.ceil(math.expm1(median + 5 * spread) / 100) * 100
        middle = float(np.median(mito))
        share = middle + 3 * float(np.median(np.abs(mito - middle)))
        return {
            "max_genes": most if math.expm1(genes.max()) > most else None,
            # Data without mitochondrial genes has nothing to cut.
            "max_mito": round(max(share, 1.0), 1) if mito.max() > 0 else None,
        }

    def least_genes(self) -> int:
        """The fewest genes of a cell to start from. The usual number is for all genes of a
        species. Where only some hundreds were measured it would take most cells away, so there
        a cell may stray from the median as far as `suggest` lets it upwards."""
        import numpy as np

        usual = DEFAULTS["min_genes"]
        if self.counts is None or len(self.raw_genes()) >= PANEL:
            return usual
        genes = np.log1p(self.quality()["n_genes_by_counts"].to_numpy().astype(float))
        median = float(np.median(genes))
        spread = float(np.median(np.abs(genes - median)))
        return min(usual, max(1, math.floor(math.expm1(median - 5 * spread))))

    def passing(self, params: dict):
        return self.quality().filter(self.passes(params)).height

    @staticmethod
    def passes(params: dict):
        """Whether a cell of `quality` is within the cutoffs."""
        import polars as pl

        keep = pl.lit(True)
        if params.get("min_genes") is not None:
            keep &= pl.col("n_genes_by_counts") >= params["min_genes"]
        if params.get("max_genes") is not None:
            keep &= pl.col("n_genes_by_counts") <= params["max_genes"]
        if params.get("max_mito") is not None:
            keep &= pl.col("pct_counts_mt") <= params["max_mito"]
        return keep

    def measures(self) -> dict:
        """What the cells of the file are like, for the step that chooses among them: how many
        have so many genes, counts and so much mitochondrial RNA, and where each cell is drawn."""
        import numpy as np

        table, bars = self.quality(), []
        # Those with a cutoff first.
        for name in ("n_genes_by_counts", "pct_counts_mt", "total_counts"):
            values = np.nan_to_num(table[name].to_numpy().astype(float))
            # A few far out would press all others into a corner, so the last bar has those too.
            most = float(values.max(initial=0))
            top = max(min(most, 2 * float(np.quantile(values, 0.99))) if len(values) else 0, 1.0)
            if name == "pct_counts_mt":
                width = math.ceil(top) / BARS
            else:
                # Whole numbers, so that every bar stands for as many of them.
                width = float(math.ceil((top + 1) / BARS))
            at = np.minimum(values // width, BARS - 1).astype(int)
            bars.append({"name": name, "top": width * BARS, "over": most >= width * BARS,
                         "cells": np.bincount(at, minlength=BARS).tolist()})
        on, rows, at = self._drawn_at()
        return {"bars": bars, "map": on, "wide": WIDE, "high": HIGH,
                "places": _places(at), "missing": table.height - len(rows)}

    def _on_map(self, high: int):
        """The map cells are drawn on in a small picture of WIDE by so many, which of the cells shown
        have a place on it, and those places. None where there is no map."""
        if not (maps := self.maps()):
            return None
        return maps[0], *self._placed(self.shown.embedding(maps[0]), high)

    @staticmethod
    def _placed(embedding, high: int):
        """Which cells of a map have a place on such a picture, and those places."""
        import numpy as np

        room = np.array([WIDE - 1, high - 1])
        at = embedding.to_numpy()[:, :2].astype(float)
        there = np.isfinite(at).all(axis=1)
        at = at[there]
        low, size = at.min(axis=0), np.maximum(np.ptp(at, axis=0), 1e-9)
        # As far across as down, and in the middle.
        scale = float((room / size).min())
        at = (at - low) * scale + (room - size * scale) / 2
        return np.flatnonzero(there), at.round().astype(int)

    def _drawn_at(self):
        """The map cells that may go are shown on, the rows of `quality` that are on it, and
        their places there. Without a map it is their counts and genes."""
        import numpy as np
        import polars as pl

        if self.drawn_at is not None and self.drawn_at[0] is self.shown:
            return self.drawn_at[1]
        table = self.quality()
        if (found := self._on_map(HIGH)) is not None:
            on, there, at = found
            row = dict(zip(table["cell_id"], range(table.height)))
            rows = np.array([row[cell] for cell in self.shown.cell_ids()], dtype=int)[there]
        else:
            on, rows = None, np.arange(table.height)
            at = table.select(pl.col("total_counts", "n_genes_by_counts").cast(pl.Float64)).to_numpy()
            at = at / np.maximum(at.max(axis=0), 1.0) * np.array([WIDE - 1, HIGH - 1])
            at = at.round().astype(int)
        self.drawn_at = (self.shown, (on, rows, at))
        return self.drawn_at[1]

    def lost(self, params: dict) -> dict:
        """The cells the cutoffs would leave out: how many by each, and where they are drawn."""
        import numpy as np
        import polars as pl

        table = self.quality()
        # Each cutoff by itself is what `passes` makes of it alone, so the two cannot differ.
        each = {name: ~self.passes({name: params.get(name)}) for name in CUTOFFS}
        out = table.with_columns(**each).select(pl.col(CUTOFFS).fill_null(True))
        times = out.select(pl.sum_horizontal(pl.all().cast(pl.Int32))).to_series().to_numpy()
        _, rows, at = self._drawn_at()
        gone = times > 0
        return {
            "cells": int(gone.sum()),
            "by": {name: int(out[name].sum()) for name in CUTOFFS},
            "several": int((times > 1).sum()),
            "places": _places(at[gone[rows]]),
            "missing": int(gone.sum() - gone[rows].sum()),
        }

    def batches(self) -> list[str]:
        """The columns of the file that could say which sample a cell is from."""
        read = {c["name"] for c in self.raw.schema()["cells"]["columns"]}
        cells = self.shown.count_cells()
        # Only a name is chosen of them, so there may be more than a legend can hold.
        return [c["name"] for c in self.columns() if c["name"] in read
                and c["kind"] != "numbers" and c["groups"] > 1 and are_samples(c["groups"], cells)
                and not is_of_cells(c["name"])]

    def doublets_found(self) -> int | None:
        """How many doublets the analysis shown found, whether they are marked or gone."""
        p = {**DEFAULTS, **(self.params or {})}
        if p["doublets"] is None or self.counts is None:
            return None
        if p["remove_doublets"]:
            return self.passing(p) - self.shown.count_cells()
        return int(self.column("predicted_doublet").sum() or 0)

    def _samples(self, column: str):
        """Which sample each cell of the file is from, where all of them have one."""
        import polars as pl

        of = self.raw.pull(column)
        if of.null_count():
            raise Problem(f"Some cells have no {column}, so it cannot say which sample each is "
                          "from. Choose another column, or none.")
        return of.cast(pl.String)

    def _refuse_small_batches(self, p: dict) -> None:
        """Say which sample is too small to look for doublets in, before the run fails on it."""
        import polars as pl

        column = p["doublet_batch"]
        cells = self.quality()
        of = self._samples(column) if column else pl.repeat("the data", cells.height, eager=True)
        sizes = cells.with_columns(of.alias("of")).filter(self.passes(p))
        few = sizes["of"].value_counts().filter(pl.col("count") <= DOUBLET_COMPONENTS).sort("of")
        if few.height:
            name, count = few.row(0)
            raise Problem(f"Only {count} cells of {name} pass the cutoffs, and doublets are looked "
                          f"for among more than {DOUBLET_COMPONENTS}. "
                          + ("Set the sample column to all cells, or turn doublets off." if column
                             else "Loosen the cutoffs, or turn doublets off."))

    # -- the analysis --------------------------------------------------------------------

    def plan(self, params: dict):
        """The steps from the file as opened to clusters, as one Cytoplex plan, and its code."""
        p = {**DEFAULTS, **params}
        if self.counts is not None:
            kept = self.passing(p)
            if kept < 10:
                raise Problem(f"Only {kept} cells pass these cutoffs. Loosen them and try again.")
            if p["doublets"] is not None:
                self._refuse_small_batches(p)
        elif self._start_layer() is None:
            raise Problem(
                "The analysis starts from raw counts or log-normalised values, "
                "and this file has neither."
            )
        elif p["flavor"] == "seurat_v3":
            raise Problem("Seurat v3 finds variable genes in raw counts, and this file has none. "
                          "Choose Seurat or Cell Ranger.")
        if p["batch"]:
            self._samples(p["batch"])
        code = self.steps(p)
        return self._planned(code, self._begin()), p, code

    def _start_layer(self) -> str | None:
        return self._first("log", ("log1p", "lognorm", "X"))

    @staticmethod
    def _planned(code: list[str], atlas):
        """The plan some code makes. It is this code that runs, so what is shown of an
        analysis cannot differ from what was done."""
        from cytoplex import cell_col, feature_col, qc

        names = {"atlas": atlas, "cell_col": cell_col, "feature_col": feature_col, "qc": qc}
        exec("\n".join(code), names)  # noqa: S102 (written by `steps`, from numbers and quoted names)
        return names["plan"]

    def steps(self, p: dict) -> list[str]:
        """The analysis as Python, which makes `plan` of the `atlas` that was opened."""
        out, plan = [], []
        if self.counts is not None:
            symbol = "symbol" if "symbol" in self.raw.features.columns else "feature_id"
            name = f'feature_col("{symbol}").str.starts_with'
            out += ["mito = (", f'    {name}("MT-")', f'    | {name}("mt-")',
                    f'    | {name}("Mt-")', ")"]
            plan += [
                f".with_default_layer({quoted(self.counts)})",
                ".with_cells(",
                "    n_genes_by_counts=qc.features_detected(),",
                "    total_counts=qc.total_counts(),",
                "    pct_counts_mt=qc.percent_counts_in(mito),",
                ")",
            ]
            if p["min_genes"] is not None:
                plan.append(f'.filter(cell_col("n_genes_by_counts") >= {int(p["min_genes"])})')
            if p["max_genes"] is not None:
                plan.append(f'.filter(cell_col("n_genes_by_counts") <= {int(p["max_genes"])})')
            if p["max_mito"] is not None:
                plan.append(f'.filter(cell_col("pct_counts_mt") <= {float(p["max_mito"])})')
            if p["doublets"] is not None:
                within = p["doublet_batch"]
                within = f"batch_key={quoted(within)}, " if within else ""
                rate = round(float(p["doublets"]) / 100, 6)
                plan.append(f".scrublet(layer={quoted(self.counts)}, {within}"
                            f"expected_doublet_rate={rate}, seed=0)")
                if p["remove_doublets"]:
                    # A cell too poor to be scored was not found to be one.
                    called = 'cell_col("predicted_doublet")'
                    plan.append(f".filter({called}.is_null() | ~{called})")
            if p["min_cells"]:
                plan.append(f".filter(qc.cells_detected() >= {int(p['min_cells'])})")
            plan += [
                f'.normalize_total(1e4, layer={quoted(self.counts)}, into="normalized")',
                '.log1p(layer="normalized", into="log1p")',
            ]
            layer = "log1p"
        else:
            layer = self._start_layer()
        genes, width, near = self.sizes(p)
        batch, close = p["batch"], "X_pca"
        within = f", batch_key={quoted(batch)}" if batch else ""
        flavor, metric = p["flavor"], p["metric"]
        # Seurat's third way models the counts themselves, the others their logarithms.
        varied = self.counts if flavor == "seurat_v3" else layer
        by = f", flavor={quoted(flavor)}" if flavor != DEFAULTS["flavor"] else ""
        apart = f", metric={quoted(metric)}" if metric != DEFAULTS["metric"] else ""
        plan += [
            f".hvg(layer={quoted(varied)}{by}, n_top_genes={genes}{within})",
            f'.pca(layer={quoted(layer)}, into="X_pca", n_components={width}, seed=0)',
        ]
        if batch:
            close = "X_pca_harmony"
            plan.append(f'.harmony_integrate({quoted(batch)}, "X_pca", into="{close}", seed=0)')
        plan += [
            f'.neighbors("{close}", n_neighbors={near}{apart})',
            f'.umap(into="X_umap", min_dist={float(p["min_dist"])}, seed=0)',
            self.leiden(p["resolution"]),
        ]
        return [*out, "plan = (", "    atlas", *("    " + line for line in plan), ")"]

    def sizes(self, p: dict) -> tuple[int, int, int]:
        """How many variable genes, components and neighbours are asked for: no more than the data
        have."""
        kept = self.raw.count_cells() if self.counts is None else self.passing(p)
        return (min(int(p["n_top_genes"]), len(self.raw_genes())),
                max(min(int(p["n_components"]), kept - 1, int(p["n_top_genes"]) - 1), 2),
                max(min(int(p["n_neighbors"]), kept - 1), 2))

    @staticmethod
    def leiden(resolution: float) -> str:
        return f'.leiden(into="leiden", resolution={float(resolution)}, seed=0)'

    def _only_clusters(self, p: dict) -> bool:
        """Whether nothing but the resolution changed since the last analysis."""
        before = {**DEFAULTS, **(self.params or p)}
        return p != before and {**p, "resolution": 0} == {**before, "resolution": 0}

    def outline(self, params: dict) -> dict | None:
        """How Cytoplex would run the analysis, in the order of the work, or why it cannot. It
        is asked of the plan itself: steps it runs as one are together, and nothing is read."""
        p = {**DEFAULTS, **params}
        code = self.code(params)
        if code is None:
            return None
        try:
            plan = self._planned([code], self.atlas) if self._only_clusters(p) else self.plan(p)[0]
        except Problem as problem:
            return {"why": str(problem)}
        told, cost = plan.explain(format="json"), plan.estimate()
        steps = {step["id"]: step for step in told["logical"]}
        stages = []
        for node in reversed(told["optimized"]["nodes"]):
            made = []
            for number in node["origin"]:
                step = steps[number]
                what = step["parameters"]
                if step["name"] == "SCAN":
                    # Without the path, which is that of a copy in the cache for some files.
                    what = re.sub(r'^".*" \((.*)\)$', r"\1", what)
                name = STEPS.get(step["name"], step["name"].replace("_", " ").capitalize())
                made.append({"name": name, "what": what, "note": step["note"]})
            stages.append({"steps": made, "how": self._how(node)})
        return {
            "text": plan.explain(), "stages": stages,
            "reads": cost["bytes_read"], "memory": cost["peak_memory"],
        }

    @staticmethod
    def _how(node: dict) -> str:
        """How a step of a plan goes over the cells, in words."""
        if node["blocks"] == "none":
            return "reads nothing"
        if node["blocks"] == "in_memory":
            how = "in memory"
        else:
            times = node["passes"]
            how = "once over the cells" if times == 1 else f"{times} times over the cells"
            if node["stops_early"]:
                how = "at most " + how
            how += f", {node['block_cells']:,} at a time"
            if node["holds_input"]:
                how += ", kept in memory"
        return how if node["device"] == "cpu" else f"{how}, on {node['device']}"

    def sketch(self) -> dict:
        """What there is in the data now, for a drawing of it: names, and a few words on each."""
        schema = self.atlas.schema()
        cells, genes = schema["n_cells"], schema["n_features"]

        def numbers(dtype: str) -> str:
            return "decimal numbers" if "float" in dtype.lower() else "whole numbers"

        def column(one: dict, rows: int | None) -> dict:
            kind = one["dtype"]
            # Names that hardly any two share are no groups.
            if one.get("n_categories") is not None and one["n_categories"] < (rows or 0) / 2:
                says = f"{one['n_categories']:,} groups"
            elif kind == "Boolean":
                says = "yes or no"
            else:
                says = "text" if kind in ("String", "Enum", "Categorical") else numbers(kind)
            return {"name": one["name"], "says": says}

        def layer(one: dict) -> dict:
            says = numbers(one["dtype"])
            if one.get("nnz") is not None and cells and genes:
                says += f", {100 * one['nnz'] / (cells * genes):.1f}% not zero"
            return {"name": one["name"], "says": says}

        def maps(axis: str) -> list[dict]:
            return [{"name": m["name"], "says": f"{m['width']} dimensions"}
                    for m in schema["embeddings"] if m["axis"] == axis]

        def graphs(axis: str) -> list[dict]:
            return [{"name": g["name"], "says": f"{g['nnz']:,} links"}
                    for g in schema["graphs"] if g["axis"] == axis]

        # The one the plots take their values from is on top.
        layers = sorted(schema["layers"], key=lambda one: one["name"] != self.layer)
        return {
            "cells": cells, "genes": genes, "layers": [layer(one) for one in layers],
            "of_cells": [column(c, cells) for c in schema["cells"]["columns"]],
            "of_genes": [column(c, genes) for c in schema["features"]["columns"]] + maps("features"),
            "maps": maps("cells"), "graphs": graphs("cells"),
        }

    def code(self, params: dict) -> str | None:
        """The code the analysis would run with these settings: all of it, or only the
        clusters where nothing else changed since the last."""
        p = {**DEFAULTS, **params}
        if self._only_clusters(p):
            return "plan = atlas" + self.leiden(p["resolution"])
        if self.counts is None and self._start_layer() is None:
            return None
        return "\n".join(self.steps(p))

    def methods(self) -> dict:
        """What the analysis shown did, in words for a paper."""
        if self.params is None:
            raise Problem("Run the analysis first. The text says what it did.")
        if self.began != self.counts:
            raise Problem("The last analysis started from another layer than it would now, so not all of what "
                          "it did is known. Run it again.")
        return methods.written(self, {**DEFAULTS, **self.params})

    def raw_genes(self):
        return self.raw.feature_ids()

    @staticmethod
    def _phases(plan) -> tuple[int, list[tuple[int, bool, str]]]:
        """How many times a plan goes over the cells, and what it does meanwhile: after how many of
        these times each thing begins, whether it is work in memory, and the steps of the panel it is.

        Cytoplex counts the cells it has gone over, but not the work in memory between, which
        takes most of the time. So the count tells what is being done, and not how much is left."""
        nodes = plan.explain(format="json")["optimized"]["nodes"][::-1]
        phases, times = [], 0
        # What is read more than once is held in memory, which takes a time of its own.
        held = sum(node["holds_input"] for node in nodes if node["name"] == "SCAN")
        for node in nodes:
            name = DOING.get(node["name"], "Filtering")
            # Harmony reads the batch of each cell before it works in memory.
            if again := node["statistics_passes"] + (node["name"] == "HARMONY"):
                phases.append((times, False, name))
                times += again + node["holds_input"] + held
                held = 0
            if node["blocks"] == "in_memory":
                if phases and phases[-1][1]:
                    if name not in phases[-1][2].split(", "):
                        phases[-1] = (times, True, f"{phases[-1][2]}, {name}")
                else:
                    phases.append((times, True, name))
        return times + 1, [*phases, (times, False, "Saving the result")]

    def _run(self, plan, report, code: str) -> str:
        """Run a plan into a new store of the cache and show that from now on."""
        import cytoplex as cp

        times, phases = self._phases(plan)
        last, said = 0.0, phases[0][2]
        report(said, code=code)

        def progress(done: int, total: int) -> None:
            nonlocal last, said
            cells, other = divmod(total, times)
            doing = next(name for after, in_memory, name in reversed(phases)
                         if done > after * cells or done == after * cells and (in_memory or not after))
            if other:
                # It goes over them another number of times than was thought.
                doing = "Running the steps"
            now = time.monotonic()
            # What is begun is always said, as nothing may be counted again until it is done.
            if doing != said or now - last > 0.08:
                last, said = now, doing
                report(doing)

        store = f"analysis-{time.time_ns()}.cpx"
        plan.sink_zarr(self.home / store, progress=progress)
        self.atlas = cp.scan(self.home / store)
        return store

    def _replace(self, p: dict, began: str | None) -> None:
        """The analysis just run with `p` takes the place of the one there was, shown or put away,
        which is kept as the one before."""
        old = self._kept() if self.params is not None else self.aside
        if self.params is None:
            # What was named or drawn before the first run is there again when that is undone. A copy,
            # as the analysis goes on with the same.
            made = copy.deepcopy({**self._kept(), "store": None, "drawn": self.drawn})
            self.aside = made if self._has_any(made) else None
        self.params, self.began = p, began
        if not old or not old["store"]:
            return
        try:
            other = self._scanned(old)
        except Exception as error:
            print(f"the run before is not kept: {explain(error)}", file=sys.stderr)
            return
        # The same again would only push out one that is worth comparing with.
        if self._differences(self._kept(), self.atlas, old, other):
            # A copy, as names and splits are changed in place.
            self.before = copy.deepcopy(old)

    def analyse(self, params: dict, report) -> dict:
        report("Checking the cells")
        began = time.monotonic()
        peak = peak_memory()
        plan, p, code = self.plan(params)
        try:
            store = self._run(plan, report, "\n".join(code))
        except Exception as error:
            if "highly_variable_genes" not in str(error) or p["flavor"] == DEFAULTS["flavor"]:
                raise
            # The other ways need more cells than Seurat's, of each batch.
            print(f"variable genes were not found: {error}", file=sys.stderr)
            within = f" of each {p['batch']}" if p["batch"] else ""
            raise Problem(f"The cells{within} are too few or too alike to find variable genes "
                          "this way. Choose Seurat in Feature selection.") from error
        self._replace(p, self.counts)
        # The clusters are new ones, so names given to the old ones no longer fit.
        self._forget_names("leiden")
        # Nor do splits of any group or the order of the cells, as the graph they were found on is
        # another.
        self.splits, self.trajectory = {}, None
        self._settle()
        self.cost = {"seconds": time.monotonic() - began, "memory": peak()}
        self._save(store)
        return self.info()

    def cluster(self, resolution: float, report) -> dict:
        code = "plan = atlas" + self.leiden(resolution)
        store = self._run(self._planned([code], self.atlas), report, code)
        self._replace({**DEFAULTS, **(self.params or {}), "resolution": float(resolution)}, self.began)
        self._forget_names("leiden")
        # The graph is the same, so what was split of other columns stays.
        self.splits.pop("leiden", None)
        self._settle()
        self._save(store)
        return self.info()

    def _tsne_step(self) -> str:
        """Laying the cells out with t-SNE, from the components and by the distance the neighbours of
        the analysis were found by. It is this that runs, and that a saved script has."""
        p = {**DEFAULTS, **self.params}
        close = "X_pca_harmony" if p["batch"] else "X_pca"
        apart = f", metric={quoted(p['metric'])}" if p["metric"] != DEFAULTS["metric"] else ""
        return f'.tsne("{close}", into="{TSNE}", perplexity={self.tsne_perplexity()}{apart}, seed=0)'

    def tsne_perplexity(self) -> float:
        """As scanpy has it, and less where there are too few cells for that."""
        return min(30.0, round((self.atlas.count_cells() - 1) / 3, 1))

    def made_tsne(self) -> bool:
        """Whether the t-SNE shown was made here. The one that came with a file is left as it is."""
        def has(atlas) -> bool:
            return any(e["name"] == TSNE for e in atlas.schema()["embeddings"])

        return self.params is not None and has(self.atlas) and not has(self.raw)

    def add_tsne(self, report) -> dict:
        """Adds a t-SNE to the analysis shown, which stays as it is otherwise. It is made only when
        it is asked for, as it can take longer than all the rest."""
        if self.params is None:
            raise Problem("Run the analysis first. A t-SNE is made of its components.")
        if TSNE not in self.maps():
            code = "plan = atlas" + self._tsne_step()
            store = self._run(self._planned([code], self.atlas), report, code)
            self._settle()
            self._save(store)
        return self.info()

    def _clusters_now(self):
        """The cluster of each cell in the analysis shown, which others are compared with."""
        if self.params is None or not self.has_graph():
            raise Problem("There are no clusters yet. Run the analysis first.")
        return self.atlas.pull("leiden").cast(str)

    def preview(self, resolution: float, palette: str | None) -> dict:
        """The clusters at another resolution, and where they are on a small map. It is the code of
        `cluster` that finds them, so these are the ones that come out. Nothing is kept."""
        import polars as pl

        now = self._clusters_now()
        found = self._planned(["plan = atlas" + self.leiden(resolution)], self.atlas).pull("leiden").cast(str)
        # A cluster has the colour of the one now that it shares the most cells with, each once.
        shared = pl.DataFrame({"new": found, "old": now}).group_by("new", "old").len()
        colors = {g["name"]: g["color"] for g in self.groups("leiden", palette)}
        given: dict[str, str] = {}
        for new, old, _ in shared.sort("len", "new", "old", descending=[True, False, False]).iter_rows():
            if new not in given and old in colors:
                given[new] = colors.pop(old)
        names = self.names.get("leiden", {}) if found.equals(now) else {}
        _, there, at = self._on_map(WIDE)
        return self._drawn_small(found, there, at, given, names, palette)

    @staticmethod
    def _drawn_small(found, there, at, given: dict[str, str], names: dict[str, str], palette: str | None,
                     marks=None) -> dict:
        """The clusters some cells were found in, and which has each place of a small map. Those not
        `given` a colour get one of the rest. A cell with a mark above 0 is not drawn as of its
        cluster but as that many past the last, over the others."""
        import numpy as np
        import polars as pl
        from cellestial import category_colors

        sizes = dict(found.value_counts().iter_rows())
        others = (colors_of(palette, MANY) if known(palette, "groups")
                  else category_colors(len(given) + len(sizes)))
        used = set(given.values())
        others = [color for color in others if color not in used] or list(others)
        order = sorted(sizes, key=int)
        colors = dict(given)
        for i, new in enumerate(name for name in order if name not in given):
            colors[new] = others[i % len(others)]
        of = found.replace_strict(order, range(len(order)), return_dtype=pl.Int64).to_numpy()[there]
        marks = np.zeros(len(of), dtype=int) if marks is None else marks[there]
        drawn = np.where(marks > 0, len(order) - 1 + marks, of)
        # Where several share a place, the most have it.
        spots = pl.DataFrame({"place": at[:, 1] * WIDE + at[:, 0], "of": drawn, "over": marks == 1})
        spots = spots.group_by("place", "of", "over").len().sort(
            "place", "over", "len", "of", descending=[False, True, True, False]).unique(
            "place", keep="first", maintain_order=True)
        return {
            "wide": WIDE, "high": WIDE,
            "places": spots["place"].to_list(), "of": spots["of"].to_list(),
            "clusters": [
                {"name": name, "called": names.get(name) or None, "cells": sizes[name], "color": colors[name],
                 "at": np.median(at[of == i], axis=0).tolist() if (of == i).any() else None}
                for i, name in enumerate(order)
            ],
        }

    # -- the run before ----------------------------------------------------------------------

    def can_compare(self) -> bool:
        return (self.params is not None and self.before is not None
                and self.before["from_raw"] == self.from_raw and is_store(self.home / self.before["store"]))

    def _scanned(self, state: dict):
        import cytoplex as cp

        return self._number_groups(cp.scan(self.home / state["store"]))[0]

    def _the_one_before(self):
        if not self.can_compare():
            raise Problem("There is no run before this one to compare with. It is kept once you run the analysis "
                          "again with another setting.")
        try:
            return self._scanned(self.before)
        except Exception as error:
            raise Problem(f"The run before could not be opened again: {explain(error)}") from error

    @staticmethod
    def _differences(now: dict, atlas, before: dict, other) -> list[dict]:
        """The settings two runs differ in, with the value each had. One that did nothing in either,
        such as the share of doublets where none were looked for, is not one of them."""
        def told(state: dict, of) -> dict[str, str]:
            p = {**DEFAULTS, **state["params"]}
            counted = state["counts"] is not None
            doublets = counted and p["doublets"] is not None

            def number(value) -> str:
                return "none" if value is None else f"{value:,.6g}" if value < 1e4 else f"{value:,.0f}"

            return {
                "Counts": state["counts"] or "none, so no cutoffs",
                "Fewest genes in a cell": number(p["min_genes"] or None) if counted else "none",
                "Most genes in a cell": number(p["max_genes"]) if counted else "none",
                "Most mitochondrial": f"{p['max_mito']:g}%" if counted and p["max_mito"] is not None else "none",
                "Fewest cells with a gene": number(p["min_cells"] or None) if counted else "none",
                "Doublets": (f"{p['doublets']:g}% expected, {'removed' if p['remove_doublets'] else 'marked'}"
                             + (f", within each {p['doublet_batch']}" if p["doublet_batch"] else "")
                             if doublets else "not looked for"),
                "Variable genes": f"{number(p['n_top_genes'])}, by {methods.FLAVORS[p['flavor']][0]}",
                "Principal components": number(p["n_components"]),
                "Corrected for batch": p["batch"] or "no",
                "Neighbours": f"{number(p['n_neighbors'])}, {p['metric']}",
                "UMAP distance": f"{p['min_dist']:g}",
                "Cluster resolution": f"{float(p['resolution'])}",
                "Cytoplex": of.metadata()["cytoplex_version"],
            }

        one, two = told(now, atlas), told(before, other)
        return [{"name": name, "now": one[name], "before": two[name]} for name in one if one[name] != two[name]]

    def compare(self, palette: str | None) -> dict:
        """This run beside the one before: the settings they differ in, the map of each, and which
        cells are not in the same cluster.

        The numbers of clusters say nothing across runs, so each is matched with one of the other at
        most, in the way that leaves the fewest cells to change (the assignment problem). A cell
        changed if its two clusters are not a match."""
        import numpy as np
        import polars as pl
        from scipy.optimize import linear_sum_assignment

        other = self._the_one_before()
        runs = [pl.DataFrame({"cell": atlas.cell_ids(), "of": atlas.pull("leiden").cast(str)})
                for atlas in (self.atlas, other)]
        both = runs[0].join(runs[1], on="cell", suffix="_before")
        shared = both.group_by("of", "of_before").len()
        orders = [sorted(run["of"].unique(), key=int) for run in runs]
        table = np.zeros([len(order) for order in orders], dtype=int)
        for of, was, count in shared.iter_rows():
            table[orders[0].index(of), orders[1].index(was)] = count
        match = {orders[0][i]: orders[1][j] for i, j in zip(*linear_sum_assignment(-table), strict=True)
                 if table[i, j]}
        moved = both.filter(pl.col("of").replace_strict(match, default=None).ne_missing(pl.col("of_before")))["cell"]

        colors = {g["name"]: g["color"] for g in self.groups("leiden", palette)}
        given = [colors, {was: colors[of] for of, was in match.items()}]
        maps = []
        for atlas, run, there_too, state, colored in zip(
                (self.atlas, other), runs, reversed(runs), (self._kept(), self.before), given, strict=True):
            # 1 for a cell that changed and 2 for one that the other run has not.
            marks = run.select(pl.when(pl.col("cell").is_in(moved.implode())).then(1)
                               .when(pl.col("cell").is_in(there_too["cell"].implode())).then(0)
                               .otherwise(2))[:, 0].to_numpy()
            maps.append(self._drawn_small(run["of"], *self._placed(atlas.embedding("X_umap"), WIDE), colored,
                                          state["names"].get("leiden", {}), palette, marks))
        came = shared.sort("len", "of_before", descending=[True, False])
        return {
            "settings": self._differences(self._kept(), self.atlas, self.before, other),
            "now": maps[0], "before": maps[1],
            "both": both.height, "moved": len(moved),
            "came": [
                {"name": name, "match": match.get(name),
                 "from": [list(row) for row in came.filter(pl.col("of") == name)
                          .select("of_before", "len").iter_rows()]}
                for name in orders[0]
            ],
        }

    def use_before(self) -> dict:
        """The run before is shown again, with the names, groups and scores it had, and this one is
        the one before."""
        self._the_one_before()
        now, before = copy.deepcopy(self._kept()), self.before
        self.before = now
        self._take_up(before)
        self.notes = list(dict.fromkeys(self.notes))
        self._settle()
        self._save(self.store)
        return self.info()

    def drop_before(self) -> dict:
        self.before = None
        self._save(self.store)
        return self.info()

    def _variations(self) -> list[tuple[str, list[str]]]:
        """Other settings one might as well have chosen, each by its name and the code from the
        variable genes to the clusters. The cells and their values stay, and no map is made."""
        p = {**DEFAULTS, **self.params}

        def code(p: dict) -> list[str]:
            lines = self.steps(p)
            first = next(i for i, line in enumerate(lines) if line.startswith("    .hvg("))
            rest = [line for line in lines[first:] if not line.startswith("    .umap(")]
            return ["plan = (", "    atlas", *rest]

        out, seen = [], [code(p)]
        for key, name, times in VARIED:
            for by in times:
                value = round(p[key] * by, 2) if key == "resolution" else max(round(p[key] * by), 2)
                made = code({**p, key: value})
                # No more is taken than the data have, so it can be what was done already.
                if made not in seen:
                    seen.append(made)
                    out.append((name.format(value), made))
        return out

    def find_again(self, which: int) -> dict:
        """Finds the clusters with one of `_variations`, and says how much each of those now is
        the same there: the cells it shares with its likest, of all that are in either (Jaccard)."""
        import polars as pl
        from cytoplex.errors import CytoplexError

        now, variations = self._clusters_now(), self._variations()
        name, code = variations[which]
        out = {"of": len(variations), "name": name, "clusters": 0, "kept": {}, "joined": []}
        try:
            found = self._planned(code, self.atlas).pull("leiden").cast(str)
        except CytoplexError as error:
            # Such as too few cells for so many neighbours. The others can still tell.
            print(f"the clusters were not found with {name}: {error}", file=sys.stderr)
            return out
        both = pl.DataFrame({"old": now, "new": found})
        shared = both.group_by("old", "new").len("both").with_columns(
            old_size=pl.col("both").sum().over("old"), new_size=pl.col("both").sum().over("new"))
        alike = pl.col("both") / (pl.col("old_size") + pl.col("new_size") - pl.col("both"))
        out["clusters"] = found.n_unique()
        out["kept"] = dict(shared.group_by("old").agg(alike.max()).iter_rows())
        # Those that have most of their cells in the same one.
        most = shared.filter(pl.col("both") * 2 > pl.col("old_size"))
        for olds in most.group_by("new").agg("old").sort("new")["old"].to_list():
            if len(olds) > 1:
                out["joined"].append(sorted(olds, key=int))
        return out

    def name_groups(self, column: str, names: dict[str, str]) -> dict:
        if column == self.picked_in:
            self._rename_picked(names)
            return self.info()
        if column in self.split:
            self._rename_split(column, names)
            return self.info()
        if column not in {c["name"] for c in self.schema["cells"]["columns"]}:
            raise Problem(f"The groups in {column} were made of a score, and only clusters and groups that "
                          "came with the file are given names.")
        if not any(self.names.values()):
            self.names = {}
        self.names[column] = {str(k): str(v).strip() for k, v in names.items()}
        self._settle()
        self._save(self.store)
        return self.info()

    def _forget_names(self, column: str) -> None:
        """Without its place, the names of another column would move to `NAMES`."""
        if column in self.names:
            self.names[column] = {}

    def forget(self) -> dict:
        """Go back to the file. What was made of it is put away, for `bring_back`."""
        self._change_places()
        return self.info()

    def bring_back(self) -> dict:
        """Show the analysis again that was there before going back to the file."""
        if not self.can_bring_back():
            raise Problem("There is no analysis to redo. Run it again.")
        self._change_places()
        return self.info()

    def can_bring_back(self) -> bool:
        store = (self.aside or {}).get("store")
        return bool(store) and is_store(self.home / store)

    def _left_with_file(self) -> list[str]:
        """Said of what was made of the file as opened, and is not in the analysis."""
        if self.params is None or not self.aside:
            return []

        def there(state: dict) -> set:
            return {(k, name) for k in MADE for name, made in (state.get(k) or {}).items() if made}

        if not there(self.aside) - there(self._kept()):
            return []
        return ["Names, groups, scores and the like made on the data as opened are kept with it. Undo the "
                "analysis to see them."]

    @staticmethod
    def _has_any(state: dict) -> bool:
        return bool(state["store"]) or any(state[k] for k in MADE)

    def _change_places(self) -> None:
        """What is shown and what was put away change places. So names given to groups of the file
        after going back are not lost to the analysis either: they are there on going back again."""
        now, before = self._kept(), self.aside or {}
        self.aside = {**now, "drawn": self.drawn} if self._has_any(now) else None
        self._take_up(before)
        # What is said of an analysis is said once.
        self.notes = list(dict.fromkeys(self.notes))
        self.drawn = before.get("drawn", [])
        self._write_drawn()
        self._settle()
        self._save(self.store)

    # -- groups and markers ----------------------------------------------------------------

    def groups(self, column: str, palette: str | None = None) -> list[dict]:
        """The groups of a column, their sizes and the colours the plots give them."""
        import polars as pl
        from cellestial import category_colors

        values = self.column(column)
        counts = values.drop_nulls().value_counts()
        names = counts[column].cast(pl.String).to_list()
        sizes = dict(zip(names, counts["count"].to_list(), strict=True))
        if isinstance(values.dtype, pl.Enum):
            order = values.dtype.categories.to_list()
        else:
            order = [str(v) for v in values.drop_nulls().unique().sort().cast(pl.String).to_list()]
        if known(palette, "groups"):
            # Past as many as every palette here can tell apart, they come round again.
            colors = colors_of(palette, min(len(order), MANY))
        else:
            colors = category_colors(len(order))
        return [
            {"name": name, "cells": sizes[name], "color": colors[i % len(colors)]}
            for i, name in enumerate(order)
            if name in sizes
        ]

    def suggest_types(self, column: str, tissue: str, fetch: bool) -> dict:
        """What the cells of each group look like, the commonest first, as shares of them. Without the
        model that is only said, for the user to agree to the download. The tissue is the user's to
        say: a model knows the types of its own alone, and is as sure of the cells of another."""
        import polars as pl

        if self.spots:
            raise Problem("Each spot of this tissue holds several cells, so it has no one cell type.")
        name, *_, folder, md5, _ = next(t for t in samples.TISSUES if t[0] == tissue)
        model = MODELS / f"{name}.pkl"
        if not model.is_file():
            if not fetch:
                return {"missing": True}
            try:
                samples.fetch_model(f"{samples.MODELS}/{folder}/{name}.pkl", md5, model)
            except samples.Failed as error:
                raise Problem(str(error)) from error
        if tissue not in self.cell_types:
            self.cell_types[tissue] = self._cell_types(model)
        cells = pl.DataFrame({
            "cell_id": self.shown.cell_ids(), "group": self.column(column).cast(pl.String),
        }).drop_nulls().join(self.cell_types[tissue], on="cell_id")
        counted = cells.group_by("group", "label").len().sort("len", "label", descending=[True, False])
        totals = dict(cells.group_by("group").len().iter_rows())
        types = {group: [] for group in totals}
        for group, label, count in counted.iter_rows():
            if len(types[group]) < 3:
                types[group].append([label, count / totals[group]])
        return {"types": types}

    @functools.cached_property
    def spots(self) -> bool:
        """Whether a tissue was measured in spots and not cell by cell: spots lie as far apart as
        they were printed, and cells do not."""
        import numpy as np

        found = [e["name"] for e in self.raw.schema()["embeddings"] if e["name"].lower() in TISSUE]
        if not found:
            return False
        at = self.raw.embedding(found[0]).to_numpy()[:, :2].astype(float)
        at = at[np.isfinite(at).all(axis=1)]
        if len(at) < 50:
            return False
        from scipy.spatial import cKDTree

        some = at[np.linspace(0, len(at) - 1, 500).astype(int)]
        nearest = cKDTree(at).query(some, k=2)[0][:, 1]
        usual = np.median(nearest)
        return bool((np.abs(nearest - usual) <= 0.1 * usual).mean() > 0.9)

    def species(self) -> str | None:
        """Human or mouse, as the genes of one are written CD3E and those of the other Cd3e. None
        where neither is most of them."""
        genes = self.raw.features.to_polars()
        ids = [str(g) for g in genes["feature_id"].to_list()]
        names = [str(g) for g in genes["symbol"].to_list()] if "symbol" in genes.columns else ids
        for species, form in (("mouse", r"ENSMUSG\d|[A-Z][a-z]"),
                              ("human", r"ENSG\d|(?!ENS)[A-Z][A-Z0-9]+(-|\.|$)")):
            if sum(re.match(form, n) is not None for n in names) > len(names) / 2:
                return species
        return None

    def _cell_types(self, model: Path):
        """The label of the model for each cell of the file. It was made for the logarithms of
        counts brought to 10,000 a cell over all genes, so those are made of the file itself."""
        import numpy as np
        import polars as pl
        from cytoplex.errors import PlanError

        atlas, layer = self.raw, self._first("log")
        if self.counts is not None:
            atlas = atlas.normalize_total(1e4, layer=self.counts, into="for_types")
            atlas, layer = atlas.log1p(layer="for_types", into="for_types_log"), "for_types_log"
        elif layer is None:
            raise Problem("Cell types are told from counts or their logarithms, and this file has neither.")
        else:
            some = next(iter(atlas.layer(layer).to_batches(n_cells=512)))
            each = float(np.median(np.asarray(some.expm1().sum(axis=1))))
            if not 9_500 < each < 10_500:
                raise Problem("Cell types are told from values normalised to 10,000 a cell over all genes. "
                              f"The cells of this file have {each:,.0f}, and it has no counts to do it from.")
        by = "symbol" if "symbol" in atlas.features.columns else "id"
        few = ("Too few of the genes this model goes by are in this file{}. Choose a tissue of the same "
               "species. Files where genes were left out cannot be used.")
        try:
            plan = atlas.annotate_cell_types(model, by=by, layer=layer, prefix="type_")
        except PlanError as error:
            if "is a feature of the plan" in str(error):
                raise Problem(few.format("")) from error
            raise
        here, of = map(int, re.search(r"features=(\d+)/(\d+)", str(plan)).groups())
        if here < of / 2:
            raise Problem(few.format(f": {here:,} of {of:,}"))
        found = plan.select("type_predicted_labels")
        return found.select("cell_id", label=pl.col("type_predicted_labels").cast(pl.String))

    def tested(self, column: str) -> list[str] | None:
        """The groups with cells enough to be tested, or None where all of them have."""
        groups = self.groups(column)
        if len(groups) < 2:
            raise Problem(f"Markers compare groups, and {column} has only one.")
        enough = [g["name"] for g in groups if g["cells"] >= 2]
        return enough if len(enough) < len(groups) else None

    def ranking(self, spec: dict):
        """The ranking the plots of markers are drawn from. Kept, as a change to the look of
        a plot leaves it as it is."""
        tune, group = self.tuned(spec), spec["group"]
        test = spec.get("test") or TEST
        key = ("ranking", group, test, tune.get("values"))
        if key not in self.ranked:
            self.ranked[key] = rank(self.read_from(tune), group, test, self.tested(group))
        return self.ranked[key]

    def seldom_wanted(self) -> list[dict]:
        """The genes to suggest for hiding, by kind, of those that are in the data."""
        out = []
        for name, form in SELDOM_WANTED:
            if genes := [gene for gene in self.genes if re.fullmatch(form, gene)]:
                if name is None:
                    genes.sort()
                out.append({"name": name or ", ".join(genes), "genes": genes})
        return out

    def hiding(self, key: str) -> dict | None:
        """What can be hidden in a plot that chooses its genes itself, the genes it has, and those it
        would have but for being hidden."""
        if key not in self.chose:
            return None
        drawn, left = self.chose[key]
        return {"kinds": self.seldom_wanted(), "drawn": drawn, "left": left}

    def _note_genes(self, spec: dict, orders: list[list[str]], most: int) -> None:
        """Remembers the genes a plot has: the first `most` of each of the orders it takes them from."""
        hidden = set(spec.get("hidden") or [])
        drawn, left = {}, {}
        for order in orders:
            kept = 0
            for gene in order:
                if kept == most:
                    break
                kept += gene not in hidden
                (left if gene in hidden else drawn)[gene] = None
        self.chose[self.key_of(spec)] = (list(drawn), list(left))

    def _most_expressed(self) -> list[str]:
        """The genes by their share of the counts. Kept, as only another file changes it."""
        if self.by_share is None:
            self.by_share = by_share(self.raw.with_default_layer(self.counts))
        return self.by_share

    def _named_in(self, spec: dict, draw, more: dict):
        """A volcano plot, with names only at genes that are not hidden."""
        hidden, most = spec.get("hidden") or [], more.pop("top_n", 10) or 0
        plot = draw(top_n=most + len(hidden) if most else 0, **more)
        at = names_of(plot)
        orders = [] if at is None else [
            part["variable"].to_list() for part in at.props()["data"].partition_by("significance")]
        self._note_genes(spec, orders, most)
        return name_next(plot, hidden, most) if hidden and most else plot

    def _ranked_for(self, spec: dict, most: int):
        """The ranking a plot of markers is made from, without the genes that are hidden."""
        ranking, hidden = self.ranking(spec), spec.get("hidden") or []
        names = ranking.uns["rank_genes_groups"]["names"]
        self._note_genes(spec, [names[group][:most + len(hidden)] for group in names.dtype.names], most)
        return without(ranking, hidden) if hidden else ranking

    def markers(self, column: str, method: str = TEST, count: int = 25) -> list[dict]:
        key = (column, method, count)
        if key not in self.ranked:
            import polars as pl

            table = self.shown.rank_genes_groups(
                column, method=method, layer=self.layer, n_features=count, groups=self.tested(column)
            ).collect()
            out = []
            for group in table["group"].unique(maintain_order=True).to_list():
                rows = table.filter(pl.col("group") == group)
                out.append({
                    "group": str(group),
                    "genes": [
                        {
                            "gene": self.gene_names.get(r["feature_id"], r["feature_id"]),
                            "score": finite(r["statistic"]),
                            "change": finite(r["log_fold_change"]),
                            "p": finite(r["adjusted_p_value"]),
                        }
                        for r in rows.iter_rows(named=True)
                    ],
                })
            self.ranked[key] = out
        return self.ranked[key]

    # -- plots ---------------------------------------------------------------------------

    def plot(self, spec: dict) -> dict:
        from ggrust import ggsize
        from ggrust.export import to_png_with_tooltips

        width, height, scale = self.size_of(spec)
        sound, trouble = self.sound(spec)
        faults: dict[int, str] = {}
        if spec["view"] == "grid":
            sound, faults = self.drawable(sound)
        try:
            plot = self.level(self.figure(sound) + ggsize(width, height), spec, width, height)
        except Exception as error:  # noqa: BLE001 (whatever is wrong is said)
            if spec["view"] not in ("shares", "conditions"):
                raise
            # What is compared can be the reason, and has to be there to be changed.
            return {"refused": explain(error), "options": self.options(spec, trouble=trouble)}
        if spec["view"] == "grid":
            cells = self.cells_of_grid(sound, width, height, plot)
            said = {**self.grid_options(spec), "cells": cells, "blanks": self.blanks(sound, faults, cells)}
        else:
            key = self.key_of(sound)
            said = {"options": self.options(spec, theme=self.themes[key], point=self.points[key], trouble=trouble),
                    "squeezed": squeezed(spec["view"], plot), "hiding": [self.hiding(key)]}
        said["options"] = [tuning.size_options(width, height), *said["options"]]
        drawn = to_png_with_tooltips(plot, scale=scale)
        layers = drawn.tooltips.get("layers", [])
        if (tiled := self.in_tiles(sound)) is not None:
            # Only for what its tiles say: this picture is thrown away.
            try:
                plot = self.figure(tiled) + ggsize(width, height)
                layers = to_png_with_tooltips(plot, scale=0.1).tooltips.get("layers", [])
            except Exception as error:  # noqa: BLE001 (typed code may suit no tiles)
                print(f"the tiles of a heatmap say nothing: {error}", file=sys.stderr)
        self._remember_drawn(spec)
        return {
            "png": base64.b64encode(drawn.png).decode("ascii"),
            "width": width,
            "height": height,
            "tooltips": self.tips(spec, layers, said),
            "about": self.about(spec),
            **said,
        }

    def level(self, plot, spec: dict, width: int, height: int):
        """A map with the room its other pages (`beside`) need for their legends, so that the
        cells stay where they are as the pages are turned. Only in the window: a saved picture
        and the script have the plot as it is alone."""
        from ggrust import coord_cartesian, ggsize, margin, theme

        pages = [page for page in spec.get("beside") or [] if page != spec.get("by")]
        if not pages:
            return plot

        def around(one) -> list[float]:
            """What is left of, over, right of and under the panels, where they fill their
            room: one with the same unit both ways is in the middle of it."""
            with warnings.catch_warnings():
                # A map in 3D is measured flat, which leaves its depth out and says so.
                warnings.simplefilter("ignore")
                boxes = [panel["box"] for panel in (one + coord_cartesian()).panels()]
            return [min(b[0] for b in boxes), min(b[1] for b in boxes),
                    width - max(b[0] + b[2] for b in boxes), height - max(b[1] + b[3] for b in boxes)]

        # Colours take no room, and a legend of the one group lit takes less than all of them.
        plain = {k: v for k, v in spec.items() if k not in ("palette", "ramp", "lit", "dark", "beside")}
        try:
            rooms = [around(plot)]
            alone = around(plot + theme(plot_margin=margin(0, 0, 0, 0)))
        except Exception:  # noqa: BLE001 (typed code may leave no panel to measure)
            return plot
        for page in dict.fromkeys([spec.get("by"), *pages]):
            # One that is no longer there, or cannot be drawn, needs no room.
            with contextlib.suppress(Exception):
                one = self.sound({**plain, "by": page})[0]
                rooms.append(around(self.figure(one) + ggsize(width, height)))
        left, top, right, bottom = (max(side) - own for side, own in zip(zip(*rooms), alone))
        return plot + theme(plot_margin=margin(t=top, r=right, b=bottom, l=left))

    def in_tiles(self, spec: dict) -> dict | None:
        """The same plot with its heatmaps in tiles, or None where it has none. They are drawn
        as one picture, which looks better but says nothing of its parts."""
        if spec["view"] in ("heatmap", "matrix"):
            return {**spec, "tiles": True}
        panels = [self.in_tiles(panel) for panel in spec.get("panels") or []]
        if not any(panels):
            return None
        return {**spec, "panels": [new or old for new, old in zip(panels, spec["panels"])]}

    def tips(self, spec: dict, layers: list[dict], said: dict) -> list[dict]:
        """What the marks of a plot say, as it was set for each plot. Its settings are added to
        those in `said`: which lines there are is only known once it is drawn. A saved picture
        has no tooltips, so the script has none of this."""
        told = self.told(layers)
        if spec["view"] != "grid":
            self._set_tips(spec, told, said["options"])
            return told
        for (one, _), place, options in zip(self.panels_of(spec), said["cells"], said["panels"]):
            def inside(layer, place=place):
                x, y, wide, tall = layer["panel"]
                x, y = x + wide / 2 - place["x"], y + tall / 2 - place["y"]
                return 0 <= x <= place["width"] and 0 <= y <= place["height"]

            self._set_tips(one, [layer for layer in told if inside(layer)], options)
        return told

    def _set_tips(self, spec: dict, told: list[dict], options: list[dict]) -> None:
        labels = list(dict.fromkeys(line["label"] for layer in told for line in layer["lines"]))
        if not labels:
            return
        typed = str((spec.get("tune") or {}).get("tip_also") or "")
        also, trouble = {}, None
        for name in dict.fromkeys(n.strip() for n in typed.split(",") if n.strip()):
            if name in self.gene_set or any(c["name"] == name for c in self.columns()):
                also[name] = None
            else:
                trouble = f"There is no column or gene called {name}."
        for layer in told:
            cells = next((line for line in layer["lines"] if line["label"] == CELL), None)
            if cells is not None:
                layer_read = self.tuned(spec).get("values")
                there = {line["label"] for line in layer["lines"]}
                layer["lines"] += [self._line_of(name, layer_read, cells) for name in also if name not in there]
        lines = [line for layer in told for line in layer["lines"]]
        decimals = any(has_decimals(v) for line in lines for v in line["values"])
        section = tuning.tip_options(labels, CELL in labels, decimals, trouble)
        at = next((i for i, s in enumerate(options, 1) if s["title"] == "Labels"), len(options))
        options.insert(at, section)
        tune = tuning.cleaned([section], spec.get("tune"))
        shown, digits = tune.get("tips", True), tune.get("tip_digits")
        for line in lines:
            # Left out by the window and not here, as it knows the cells by their line.
            line["hidden"] = not (shown and tune.get(f"tip:{line['label']}", True))
            if digits is not None:
                line["values"] = [rounded(v, digits) for v in line["values"]]

    def _line_of(self, name: str, layer: str | None, cells: dict) -> dict:
        """What a column or a gene is in each of the cells another line names."""
        import polars as pl

        column = (name, layer if name in self.gene_set else None)
        if column not in self.told_of:
            values = self.read_from({"values": column[1]}).pull(name)
            if values.dtype.is_float():
                values = [None if v is None or math.isnan(v) else f"{v:.6g}" for v in values.to_list()]
            elif values.dtype.is_integer():
                values = [None if v is None else f"{v:,}" for v in values.to_list()]
            else:
                values = values.cast(pl.String).to_list()
            if len(self.told_of) >= 12:
                self.told_of.pop(next(iter(self.told_of)))
            self.told_of[column] = dict(zip(self.shown.cell_ids(), values, strict=True))
        found = [self.told_of[column].get(cell) for cell in cells["values"]]
        return {"label": name, "values": found, "codes": cells["codes"]}

    def told(self, layers: list[dict]) -> list[dict]:
        """What the marks of a plot say, of those the window can find: points, and what is
        square."""
        out = []
        for layer in layers:
            targets, lines = layer["targets"], layer.get("lines") or []
            if targets["kind"] not in ("points", "rects"):
                continue
            if sides := layer.get("side_tooltips"):
                # A box. Its other line is the mean, under the name of the gene.
                lines = [line for line in lines if not self._is_number(line["label"])]
                lines += [{**side["text"], "label": name} for name, side in zip(BOX, sides)]
            if not lines:
                continue
            if targets.get("rows") == list(range(len(targets["x"]))):
                del targets["rows"]
            # The colour of each mark, where the plot gives them different ones.
            marker = {"marker": layer["marker"]} if "marker" in layer else {}
            out.append({"panel": layer["panel"], "targets": targets, "lines": lines, **marker})
        return out

    def shapes(self, spec: dict) -> dict:
        """The plot as SVG, for the window to draw any part of as large as it likes."""
        from ggrust import ggsize

        width, height, _ = self.size_of(spec)
        sound = self.sound(spec)[0]
        if spec["view"] == "grid":
            sound = self.drawable(sound)[0]
        plot = self.level(self.figure(sound) + ggsize(width, height), spec, width, height)
        text = str(plot.to_svg())
        # As many shapes as that would take the window's memory.
        return {"svg": text if len(text) < MOST_SHAPES else None}

    # -- a grid of plots -----------------------------------------------------------------

    def size_of(self, spec: dict) -> tuple[int, int, float]:
        """What a plot is laid out in, and the pixels to a unit of it. A grid is laid out in
        more than the window has, so that its text is smaller and leaves the plots room."""
        width, height = tuning.sized(spec.get("tune"), int(spec["width"]), int(spec["height"]))
        scale = float(spec["scale"])
        if spec["view"] != "grid":
            tune = spec.get("tune") or {}
            if tune.get("keep_shape") and not tuning.SIDES.keys() & tune.keys():
                width, height = self.shaped(spec, width, height)
            return width, height, scale
        size = (spec.get("tune") or {}).get("text_size") or self.text_size(spec)
        size = min(max(float(size), 0.4), 1.6)
        return round(width / size), round(height / size), scale * size

    def shaped(self, spec: dict, width: int, height: int) -> tuple[int, int]:
        """The largest size in this room at which each panel of a plot has the shape that the plot
        has when it is not split."""
        from ggrust import facet_null, ggsize

        try:
            plot = self.level(self.figure(self.sound(spec)[0]) + ggsize(width, height), spec, width, height)
            columns, rows = across(spec["view"], plot)
            if columns == rows == 1:
                return width, height
            if hasattr(plot, "figures"):
                # Each is a plot of its own, with all that is around it.
                most = max(columns, rows)
                return round(width * columns / most), round(height * rows / most)
            _, _, wide, tall = (plot + facet_null()).panels()[0]["box"]
            shape, size = wide / tall, (width, height)
            # What is around the panels and between them takes about the same room at any size, but
            # not quite, as axes have fewer labels where they are short. So it is measured again.
            for _ in range(3):
                _, _, wide, tall = (plot + ggsize(*size)).panels()[0]["box"]
                beside, over = size[0] - columns * wide, size[1] - rows * tall
                wide = min((width - beside) / columns, (height - over) / rows * shape)
                # Smaller ones than this would be drawn over the edge.
                size = (min(round(columns * max(wide, LEAST) + beside), width),
                        min(round(rows * max(wide / shape, LEAST) + over), height))
            return size
        except Exception:  # noqa: BLE001 (one that cannot be drawn is refused where it is drawn)
            return width, height

    def text_size(self, spec: dict) -> float:
        rows = self.grid_layout(spec)["design"].split("\n")
        return round(max(1 / (1 + 0.25 * (max(len(rows), len(rows[0])) - 1)), 0.4), 1)

    @staticmethod
    def panels_of(spec: dict) -> list[tuple[dict, tuple[int, int]]]:
        """The plots of a grid, as they would be asked for alone, and the cells each takes."""
        out = []
        for panel in (spec.get("panels") or [])[:tuning.PANELS]:
            tune = dict(panel.get("tune") or {})
            span = tuple(
                min(max(int(tune.pop(key, 1) or 1), 1), 6) for key in ("grid_cols", "grid_rows")
            )
            alone = {k: v for k, v in panel.items() if k != "tune"} | {"dark": spec.get("dark", False)}
            alone |= {"paper": spec["paper"]} if "paper" in spec else {}
            out.append((alone | ({"tune": tune} if tune else {}), span))
        return out

    def grid_layout(self, spec: dict) -> dict:
        """What the grid is told of how to lay its plots out."""
        panels = self.panels_of(spec)
        tune = tuning.cleaned(tuning.grid_options(len(panels), 1), spec.get("tune"))
        columns = tune.get("ncol") or columns_for(sum(w * h for _, (w, h) in panels))
        out = {"design": tuning.design([span for _, span in panels], columns)}
        for key, name in (("align", "align"), ("hspace", "hspace"), ("vspace", "vspace"),
                          ("tags", "tag_levels")):
            if key in tune:
                out[name] = tune[key]
        if tune.get("collect"):
            out["guides"] = "collect"
        return out

    def drawable(self, spec: dict) -> tuple[dict, dict[int, str]]:
        """A grid with the cells left empty whose plots cannot be drawn, and why they cannot, by
        their place. So one of them does not keep the others from being seen."""
        panels, faults = list(spec.get("panels") or []), {}
        for number, (one, _) in enumerate(self.panels_of(spec)):
            if one["view"] == "blank":
                continue
            try:
                self.figure(self.sound(one)[0])
            except Exception as error:  # noqa: BLE001 (typed code may do anything)
                faults[number] = explain(error)
                panels[number] = {**panels[number], "view": "blank"}
        return {**spec, "panels": panels}, faults

    def blanks(self, spec: dict, faults: dict[int, str], cells: list[dict]) -> list[dict]:
        """Where the empty cells of a grid are, for the window to offer plots there."""
        return [
            {"panel": number, **place, "why": faults.get(number)}
            for number, ((one, _), place) in enumerate(zip(self.panels_of(spec), cells))
            if one["view"] == "blank"
        ]

    def cells_of_grid(self, spec: dict, width: int, height: int, plot) -> list[dict]:
        """Where each plot of a grid is, which is `plot` as ggrust has it."""
        layout = self.grid_layout(spec)
        if "guides" in layout:
            return measured_cells(plot)
        tune = tuning.cleaned(tuning.grid_options(1, 1), spec.get("tune"))
        rows = layout["design"].split("\n")
        # What ggrust leaves around the plots, between them, and for what is written.
        edge, across, down = 6, layout.get("hspace", 4), layout.get("vspace", 4)
        top = edge + 18 * ("title" in tune) + 21 * ("subtitle" in tune)
        bottom = edge + 15 * ("caption" in tune)
        wide = (width - 2 * edge - across * (len(rows[0]) - 1)) / len(rows[0])
        tall = (height - top - bottom - down * (len(rows) - 1)) / len(rows)
        out = []
        for number in range(len(self.panels_of(spec))):
            mark = chr(65 + number)
            ys = [y for y, row in enumerate(rows) if mark in row]
            x, columns = rows[ys[0]].index(mark), rows[ys[0]].count(mark)
            out.append({
                "x": edge + x * (wide + across), "y": top + ys[0] * (tall + down),
                "width": columns * wide + (columns - 1) * across,
                "height": len(ys) * tall + (len(ys) - 1) * down,
            })
        return out

    def grid_options(self, spec: dict) -> dict:
        panels = self.panels_of(spec)
        columns = columns_for(sum(w * h for _, (w, h) in panels))

        def listed(one: dict) -> list[dict]:
            if one["view"] == "blank":
                return []
            sound, trouble = self.sound(one)
            key = self.key_of(sound)
            return self.options(one, theme=self.themes.get(key, {}), point=self.points.get(key), trouble=trouble)

        return {
            "options": tuning.grid_options(len(panels), columns, self.text_size(spec)),
            "panels": [
                [tuning.place_options(), *listed(one)] for one, _ in panels
            ],
            "hiding": [self.hiding(self.key_of(self.sound(one)[0])) for one, _ in panels],
        }

    def grid_figure(self, spec: dict):
        from ggrust import gggrid

        panels = self.panels_of(spec)
        if not panels:
            raise Problem("Add plots to the grid to see them together.")
        figures = []
        for number, (one, _) in enumerate(panels):
            if one["view"] == "blank":
                figures.append(None)
                continue
            try:
                plot = self.figure(self.sound(one)[0])
                # The grid sets things of its plots, and these are kept for other pictures.
                figures.append(type(plot).duplicate(plot))
            except Exception as error:
                raise Problem(f"Plot {chr(65 + number)} of the grid: {explain(error)}") from error
        layout = self.grid_layout(spec)
        grid = gggrid(figures, **layout)
        tune = tuning.cleaned(tuning.grid_options(len(panels), 1), spec.get("tune"))
        for call in tuning.titles(tune):
            grid = grid + call.on(grid)
        return with_dark_paper(grid, spec.get("paper", PAGE)) if spec.get("dark") else grid

    def script_grid(self, spec: dict) -> list[str]:
        panels = self.panels_of(spec)
        if all(one["view"] == "blank" for one, _ in panels):
            raise Problem("Add plots to the grid first: there is none to write down yet.")
        out, names = ["whole = atlas", ""], []
        for number, (one, _) in enumerate(panels):
            if one["view"] == "blank":
                names.append("None")
                continue
            name = f"plot_{chr(97 + number)}"
            names.append(name)
            out += [*self.script_plot(one), *self.script_changes(one), f"{name} = plot"]
            if self.tuned(one).get("values"):
                out.append("atlas = whole")
            out.append("")
        layout = "".join(f", {k}={v!r}" for k, v in self.grid_layout(spec).items())
        out.append(f"plot = ggrust.gggrid([{', '.join(names)}]{layout})")
        tune = tuning.cleaned(tuning.grid_options(len(panels), 1), spec.get("tune"))
        return out + [f"plot += {call.write('plot')}" for call in tuning.titles(tune)]

    def options(self, spec: dict, **more) -> list[dict]:
        """What can be changed of this plot."""
        view, by = spec["view"], spec.get("by")
        genes = [g for g in spec.get("genes") or [] if g in self.gene_set]
        panels = {"genes": len(genes[:12]), "blend": 4, "markers": 2, "quality": 3}.get(view, 1)
        if view in SPREADS:
            panels = len(self._spread_of(genes, by))
        kind = None
        if by is not None:
            kind = "groups" if self._groups_things(by) else "numbers"
        schema = self.shown.schema()
        return tuning.options(view, {
            "by": kind,
            "gene": by in self.gene_set,
            "genes": len(genes),
            "panels": panels,
            "ncol": columns_for(panels),
            "width": next(
                (e["width"] or 2 for e in schema["embeddings"] if e["name"] == spec.get("embedding")),
                2,
            ),
            "components": next(
                (e["width"] or 50 for e in schema["embeddings"] if e["name"] == "X_pca"), 50),
            "columns": [c["name"] for c in self.columns() if c["kind"] == "groups"],
            "layers": [layer["name"] for layer in schema["layers"]],
            "layer": self.layer,
            "labels": self._names_groups(spec),
            "counted": view == "variable" and self.params is not None and self._varies_by()[2],
            "arrows": bool(spec.get("arrows")),
            "tissue": self._is_tissue(spec),
            "image": self._tissue_image(spec) is not None,
            "cutoffs": view in ("scatter", "quality") and any(
                (spec.get("cutoffs") or {}).get(k) is not None
                for k in (("min_genes", "max_genes") if view == "scatter"
                          else ("min_genes", "max_genes", "max_mito"))),
            "tune": spec.get("tune"),
            **(self.samples_for(spec) if view == "shares" else {}),
            **(self.conditions_for(spec) if view == "conditions" else {}),
            **more,
        })

    def samples_for(self, spec: dict) -> dict:
        """The columns that could say which sample a cell is from, the one to go by, and those
        that are left for its condition."""
        columns = [c for c in self.batches() if self._groups_things(c) and c != spec.get("group")]
        if not columns:
            return {"samples": [], "sample": None, "conditions": []}
        likely = [c for c in columns if re.search(SAMPLES, c, re.IGNORECASE)]
        usual = (self.params or {}).get("batch")
        usual = usual if usual in columns else (likely or columns)[0]
        chosen = (spec.get("tune") or {}).get("sample")
        chosen = chosen if chosen in columns else usual
        return {"samples": columns, "sample": usual,
                "conditions": [c for c in columns if c != chosen]}

    def sample_of(self, spec: dict) -> str:
        sample = self.tuned(spec).get("sample") or self.samples_for(spec)["sample"]
        if sample is None:
            raise Problem("This plot compares samples, and no column of this file says which "
                          "sample a cell is from. Join the samples in one file, with a column "
                          "that names them, such as donor.")
        return sample

    def conditions_for(self, spec: dict) -> dict:
        """What the samples of a group are compared by: the columns, the two conditions, how
        many samples each has, and whether they are in pairs."""
        import polars as pl

        facts, tune = self.samples_for(spec), spec.get("tune") or {}
        columns = facts["conditions"]
        if not columns:
            return facts
        likely = [c for c in columns if re.search(CONDITIONS, c, re.IGNORECASE)]
        usual = (likely or columns)[0]
        now = tune.get("condition") if tune.get("condition") in columns else usual
        sample = tune.get("sample") if tune.get("sample") in facts["samples"] else facts["sample"]
        levels = [g["name"] for g in self.groups(now)]
        control = next((n for n in levels if re.search(CONTROLS, n, re.IGNORECASE)), levels[0])
        against = tune.get("control") if tune.get("control") in levels else control
        others = [n for n in levels if n != against]
        treated = next(iter(others), None)
        chosen = tune.get("treated") if tune.get("treated") in others else treated
        least = tune.get("least_cells")
        least = least if isinstance(least, (int, float)) else tuning.LEAST_CELLS
        # Each sample of a condition, with the cells it has of the group.
        text = {"group": spec["group"], "sample": sample, "condition": now}
        cells = pl.DataFrame({k: self.column(c).cast(pl.String) for k, c in text.items()})
        cells = cells.filter(pl.col("group") == self.group_of(spec), pl.col("condition").is_in([chosen, against]))
        found = cells.drop_nulls().group_by("sample", "condition").len()
        units = found.filter(pl.col("len") >= least)
        has = {n: set(units.filter(pl.col("condition") == n)["sample"]) for n in (chosen, against) if n}
        both = set.intersection(*has.values()) if len(has) == 2 else set()
        either = set().union(*has.values())
        # A pair takes the difference between its samples out, which costs one of them each.
        pairs = len(both) > 1 and units.height > len(either) + 1
        paired = pairs and both == either
        return {
            **facts, "condition": usual, "levels": levels, "control": control, "control_now": against,
            "treated": treated, "pairs": pairs, "paired": paired,
            "now": {"sample": sample, "condition": now, "treated": chosen, "control": against,
                    "least": int(least), "paired": pairs and bool(tune.get("paired", paired))},
            "has": {name: len(names) for name, names in has.items()}, "both": len(both),
            "small": found.height - units.height,
        }

    def group_of(self, spec: dict) -> str:
        """The group a comparison is about."""
        names = [g["name"] for g in self.groups(spec["group"])]
        return spec["chosen"] if spec.get("chosen") in names else names[0]

    def between_of(self, spec: dict) -> dict:
        """What `between` is told for a plot, or why it cannot be asked."""
        if self.counts is None:
            raise Problem("Comparing conditions needs raw counts, and this file has none.")
        self.sample_of(spec)
        facts = self.conditions_for(spec)
        if not facts["conditions"]:
            raise Problem("This plot compares conditions, and besides that of the samples no column "
                          "of this file says which condition a cell is from, such as treated or not.")
        now, group = facts["now"], self.group_of(spec)
        if now["treated"] is None:
            raise Problem(f"All cells are of one {now['condition']}. Choose another column under "
                          "Conditions, in the panel at the right.")
        few = {name: count for name, count in facts["has"].items() if count < 2}
        if few:
            has = " and ".join(f"{name} has {count}" for name, count in facts["has"].items())
            raise Problem(f"Each condition needs two samples or more, better three, with "
                          f"{now['least']} cells of {group} or more. By {now['sample']}, {has}.")
        return {"layer": self.counts, "group": spec["group"], "name": group, **now}

    def compared_samples(self, spec: dict):
        """The genes of a comparison between conditions. Kept, as a ranking is."""
        told = self.between_of(spec)
        key = ("between", *told.values())
        if key not in self.ranked:
            self.ranked[key] = between(self.shown, **told)
        return self.ranked[key]

    def about(self, spec: dict) -> str | None:
        """What has to be known to read a plot, in a line over it."""
        if spec["view"] != "conditions":
            return None
        facts, table = self.conditions_for(spec), self.compared_samples(spec)
        now, has = facts["now"], facts["has"]
        said = [f"right: higher in {now['treated']}", f"left: higher in {now['control']}",
                f"{has[now['treated']]} against {has[now['control']]} samples"]
        if now["paired"]:
            said[-1] += ", paired"
        elif facts["both"]:
            said[-1] += f", {facts['both']} of them the same but not paired"
        if facts["small"]:
            said.append(f"{facts['small']} more left out, with fewer than {now['least']} cells")
        if unsure := table["adjusted_p_value"].null_count():
            said.append(f"{unsure:,} of {table.height:,} genes too rare to judge")
        return " · ".join(said)

    def tuned(self, spec: dict) -> dict:
        """What was changed of this plot, as far as it can be."""
        tune = tuning.cleaned(self.options(spec), spec.get("tune")) if spec.get("tune") else {}
        if self._is_tissue(spec):
            # Its places are those of a picture, counted from the top, and are distances.
            tune = {"y_trans": "reverse", "fixed": True, **tune}
        return tune

    @staticmethod
    def _is_tissue(spec: dict) -> bool:
        return spec["view"] in tuning.MAPS and str(spec.get("embedding")).lower() in TISSUE

    def _names_groups(self, spec: dict) -> bool:
        """Whether the names of the groups may be written on the cells. In a tissue a group lies here
        and there, and has no one place for its name."""
        return bool(spec.get("labels")) and not self._is_tissue(spec)

    def _pictured(self):
        """The data as shown, or as in the file where an analysis made before Cytoplex kept images has none."""
        return self.shown if self.shown.images else self.raw

    def _tissue_image(self, spec: dict) -> str | None:
        """The image of the tissue the cells lie in, the sharpest there is. Of several sections none, as
        nothing says which of them a cell is from."""
        if not self._is_tissue(spec):
            return None
        sections = self._pictured().images
        if len(sections) != 1:
            return None
        scales, (names,) = self._pictured().scale_factors(), sections.values()
        there = [name for name in names if scales.get(f"tissue_{name}_scalef")]
        return next((name for name in ("hires", "lowres") if name in there), there[0] if there else None)

    def _under(self, spec: dict, tune: dict) -> str | None:
        """The image to draw under the cells of a plot, if any."""
        if tune.get("tissue") is False or tuple(tuning.arguments(spec["view"], tune).get("xy", (1, 2))) != (1, 2):
            return None
        return self._tissue_image(spec)

    def ramp_of(self, spec: dict, plot) -> tuple[list[str], str | None]:
        """The colours of a plot's scale of numbers, and what that scale is called."""
        aesthetic = tuning.RAMPS[spec["view"]]
        scale = next(
            s for s in reversed(plot.as_dict()["scales"])
            if s["aesthetic"] == aesthetic and str(s.get("scale_mapper_kind")).startswith("color_")
        )
        key = spec.get("ramp")
        if not known(key, "numbers") and spec["view"] == "scatter":
            key = SCATTER_RAMP
        if known(key, "numbers"):
            colors = colors_of(key, 9, numbers=True)
        else:
            colors = scale.get("colors") or [scale[k] for k in ("low", "mid", "high") if scale.get(k)]
        return list(colors), scale.get("name")

    def finished(self, spec: dict, plot):
        """The plot with the changes that are added to it."""
        from ggrust.plot.subplots import SupPlotsSpec

        view, tune = spec["view"], self.tuned(spec)
        if not tune:
            return plot

        def finish(one, index=0):
            for call in tuning.additions(view, tune, one, lambda p: self.ramp_of(spec, p)):
                # The fourth of a blend is the key to its colours, and not turned with the maps.
                if not (view == "blend" and index == 3 and call.name == "scale_y_continuous"):
                    one = one + call.on(one)
            return one

        if isinstance(plot, SupPlotsSpec):
            for index, figure in enumerate(plot.figures):
                if figure is not None:
                    plot[index] = finish(figure, index)
        else:
            plot = finish(plot)
        if lit := self.lit_in_panels(spec):
            import cellestial as cl

            plot += cl.highlight(lit, calculate_per_facet=True)
        if image := self._under(spec, tune):
            atlas = self._pictured()
            if self.tissue is None or self.tissue[0] is not atlas:
                # Kept, as every plot of the tissue has it.
                self.tissue = (atlas, tissue_layer(atlas, spec["embedding"], image))
            if isinstance(plot, SupPlotsSpec):
                for index, figure in enumerate(plot.figures):
                    if figure is not None and not (view == "blend" and index == 3):
                        plot[index] = beneath(figure, self.tissue[1])
            else:
                plot = beneath(plot, self.tissue[1])
        for call in tuning.titles(tune):
            plot = plot + call.on(plot)
        return plot

    @staticmethod
    def key_of(spec: dict) -> str:
        keep = {k: v for k, v in spec.items() if k not in ("width", "height", "scale", "path", "beside")}
        # Tooltips are no part of the picture, its size is given to it later, and `figure` turns a map in 3D once it is made.
        keep["tune"] = {k: v for k, v in (spec.get("tune") or {}).items()
                        if not k.startswith("tip") and k not in ("turn", "tilt", "keep_shape")}
        return json.dumps(keep, sort_keys=True)

    def sound(self, spec: dict) -> tuple[dict, dict[str, str]]:
        """The plot without what was typed for it that does not work, and why it does not. So
        a slip leaves the plot in sight, with what is wrong beside where it was typed."""
        from ggrust.export import to_png_with_tooltips

        tune = spec.get("tune") or {}
        typed = [key for key in ("kwargs", "layers") if tune.get(key)]
        if not typed or spec["view"] == "grid":
            return spec, {}
        key = self.key_of(spec)
        if key in self.sounded:
            before, trouble = self.sounded[key]
            left = [k for k in typed if k not in before["tune"]]
            return {**spec, "tune": {k: v for k, v in tune.items() if k not in left}}, trouble

        def without(*keys) -> dict:
            return {**spec, "tune": {k: v for k, v in tune.items() if k not in keys}}

        heard = []

        def fault(one: dict) -> str | None:
            try:
                # Some of it is only found out as it is drawn.
                self._refuse_old_velocities(one)
                with warnings.catch_warnings(record=True) as caught:
                    warnings.simplefilter("always")
                    to_png_with_tooltips(self.figure(one), scale=0.1)
                heard.extend(caught)
            except Exception as error:  # noqa: BLE001 (whatever typed code may do)
                return explain_typed(error)
            return None

        trouble, ignored = {}, {}
        whole = fault(spec)
        if whole and fault(without(*typed)) is None:
            for one in typed:
                why = fault(without(*(k for k in typed if k != one)))
                if why:
                    trouble[one] = why
            # Each works, and not both.
            trouble = trouble or {"layers": whole}
        for said in heard:
            # What a layer does not know is left out with no more than a warning.
            found = re.search(r"(\w+) does not support option '(\w+)'", str(said.message))
            for one in typed if found else []:
                if re.search(rf"\b{found[2]}\s*=", tune[one]):
                    ignored[one] = f"{found[1]} has no {found[2]}, so it does nothing."
        out = (without(*(typed if whole and not trouble else trouble)), ignored | trouble)
        self.sounded[key] = out
        while len(self.sounded) > 64:
            self.sounded.popitem(last=False)
        return out

    def additions(self, spec: dict) -> dict:
        """What there is to add to a plot, with values from the plot to start from."""
        view, group = spec["view"], spec.get("group")
        if view == "embedding" and spec.get("by") and self._groups_things(spec["by"]):
            group = spec["by"]
        groups = self.groups(group, spec.get("palette")) if group else []
        try:
            plot = self.figure(self.sound(spec)[0])
            layers = [layer for one in getattr(plot, "figures", [plot]) if one is not None
                      for layer in one.layers]
            shown = {name for layer in layers for name in (layer.as_dict().get("mapping") or {})}
        except Exception:  # noqa: BLE001 (a plot that cannot be drawn can still be added to)
            shown = None
        return {"additions": tuning.to_add(view, shown, {
            "group": group or "column",
            "groups": repr(groups[0]["name"]) if groups else "'group'",
            "label": "variable" if view in ("volcano", "markers", "highest") else (
                "Variable" if view == "variable" else group or "column"),
            "colors": ", ".join(repr(g["color"]) for g in groups) or "'#4c78a8', '#e4572e'",
        })}

    def _refuse_old_velocities(self, spec: dict) -> None:
        """Velocities point where the cells of the file's own embedding go. The analysis puts
        the cells elsewhere under the same name, and streams there would be wrong."""
        layers = (spec.get("tune") or {}).get("layers", "")
        if (self.params is not None
                and re.search(r"\b(stream|geom_streamline|stat_streamline)\s*\(", layers)
                and any(VELOCITIES.get(e["name"].lower()) == spec.get("embedding")
                        for e in self.raw.schema()["embeddings"])):
            raise Problem("The velocities in the file go with its own map of the cells, not with "
                          "the one made here. Press Undo analysis to draw them.")

    def refuse_faults(self, spec: dict) -> None:
        """What is saved has all that was typed, or is not saved."""
        for one in [p for p, _ in self.panels_of(spec)] if spec["view"] == "grid" else [spec]:
            sound, trouble = self.sound(one)
            if sound != one:
                raise Problem(f"What was typed for the plot does not work: {'. '.join(trouble.values())}")

    def figure(self, spec: dict):
        """A plot, from those kept where it can be. A map in 3D is turned as it is dragged, which
        has to be quick, so it is kept and only seen from elsewhere."""
        plot, tune = self._figure(spec), spec.get("tune") or {}
        if spec["view"] != "embedding" or not tune.get("depth") or "coord_" in tune.get("layers", ""):
            return plot
        tune = self.tuned(spec)
        return plot + tuning.seen_from(tune).on(plot) if tune.get("depth") else plot

    def _figure(self, spec: dict):
        key = self.key_of(spec)
        if key in self.plots:
            self.plots.move_to_end(key)
            return self.plots[key]
        if spec["view"] == "grid":
            # Made of plots that are kept, so not kept itself.
            return self.grid_figure(spec)
        plot = self.build(spec)
        first = plot.figures[0] if hasattr(plot, "figures") else plot
        # What it looks like of itself, before it is changed.
        looks = first.as_dict()
        self.themes[key] = dict(looks.get("theme", {}))
        self.points[key] = tuning.size_of_points(looks)
        plot = self.finished(spec, plot)
        if spec.get("dark"):
            plot = darken(plot, spec.get("paper", PAGE))
        self.plots[key] = plot
        while len(self.plots) > 12 + tuning.PANELS:
            oldest = self.plots.popitem(last=False)[0]
            self.themes.pop(oldest, None)
            self.points.pop(oldest, None)
            self.chose.pop(oldest, None)
        return plot

    def build(self, spec: dict):
        import cellestial as cl
        from ggrust import (
            aes, labs, layer_tooltips, scale_color_manual, scale_fill_manual, theme,
        )

        view, tune = spec["view"], self.tuned(spec)
        more = tuning.arguments(view, tune)
        atlas = self.read_from(tune)
        by, group = spec.get("by"), spec.get("group")
        genes = [g for g in spec.get("genes") or [] if g in self.gene_set]

        if view == "quality":
            return self.quality_figure(spec)
        if view == "scatter":
            return self.scatter_figure(spec)
        if view == "variable":
            return self.variable_figure(spec)
        if view == "highest":
            if self.counts is None:
                raise Problem("This plot needs raw counts, and this file has none.")
            order, hidden, most = self._most_expressed(), spec.get("hidden") or [], more.pop("n", 20)
            self._note_genes(spec, [order], most)
            counted = self.raw.with_default_layer(self.counts)
            more = {"tooltips": layer_tooltips().line("Gene|@variable"), **more}
            plot = (highest_but(counted, order, hidden, most, **more) if hidden
                    else cl.highest_expressed_genes(counted, most, **more))
            hues = box_colors(spec, most)
            return plot + scale_fill_manual(hues) if hues else plot
        if view == "embedding":
            return self.cells_figure(spec, by)
        if view == "density":
            name = spec["embedding"]
            return ramped(cl.embedding_density(
                atlas, dimensions=name, embedding_key=name, **{**self._axes(spec), **more}
            ), spec, "color", name="density")
        if view == "genes":
            if not genes:
                raise Problem("Search for genes to see each of them on the cells.")
            return in_grid([self.cells_figure(spec, gene) for gene in genes[:12]], tune.get("ncol"))
        if view == "blend":
            if len(genes) < 2:
                raise Problem("Search for two genes to see where they are expressed together.")
            name = spec["embedding"]
            return cl.blend(
                atlas, tuple(genes[-2:]), dimensions=name, embedding_key=name,
                **{**self._axes(spec), **more},
            )
        if view == "elbow":
            return cl.elbow(atlas, **more)

        if group is None:
            raise Problem("Choose a column to group the cells by.")
        # The groups in the colours they have among the cells.
        hues = [g["color"] for g in self.groups(group, spec.get("palette"))]
        colors = scale_fill_manual(hues)
        if view == "pair":
            if len(genes) < 2:
                raise Problem("Search for two genes to see one against the other.")
            return cl.xyplot(atlas, *genes[-2:], mapping=aes(color=group), **more) + scale_color_manual(hues)
        if view in SPREADS:
            keys = self._spread_of(genes, by)
            if not keys:
                raise Problem(f"Search for a gene, or choose a number, to see its {SPREADS[view]}.")
            draw = {"box": "boxplot"}.get(view, view)
            draw = functools.partial(getattr(cl, draw), group_by=group, fill=group)
            if view == "box":
                # The points besides would show its outliers twice.
                more = {"points": False, **more}
            # Only a histogram does not write the groups on an axis.
            plain = theme() if view == "histogram" else theme(legend_position="none")
            plots = [draw(atlas, key, **more) + colors + plain for key in keys]
            if view == "histogram" and "tooltips" not in more:
                # Cellestial refuses the count, which is not a column.
                for plot, key in zip(plots, keys):
                    says = layer_tooltips([group, key]).line("Cells|@..count..")
                    plot.layers[0].props()["tooltips"] = says
            return in_grid(plots, tune.get("ncol"))
        if view == "sizes":
            return (
                cl.bar(atlas, aes(x=group, fill=group), **{
                    "tooltips": layer_tooltips([group]).line("Cells|@..count.."), **more})
                + colors + theme(legend_position="none") + labs(y="Cells")
            )
        if view == "shares":
            sample, split = self.sample_of(spec), tune.get("split")
            return draw_shares(shares(atlas, sample, group, split), sample, group, **more) + colors
        if view == "volcano":
            chosen, against = self.compared(spec)
            draw = functools.partial(cl.volcano, atlas, chosen, group_by=group, **against)
            return self._named_in(spec, draw, more)
        if view == "conditions":
            treated = self.between_of(spec)["treated"]
            return self._named_in(spec, functools.partial(
                draw_between, self.compared_samples(spec), treated), more)
        if view == "markers":
            more = {"n_genes": 10, **more}
            return cl.markers(self._ranked_for(spec, more["n_genes"]), **more)

        draw = {
            "dotplot": cl.dotplot,
            "heatmap": cl.heatmap,
            "matrix": cl.matrixplot,
            "stacked": cl.stacked_violin,
            "tracks": cl.tracksplot,
        }[view]
        if spec.get("tiles"):
            more |= {"geom": "tile", "tooltips": [group, "variable", "value"]}
        if genes:
            plot = draw(atlas, genes, group, **more)
        else:
            which = {"n_genes": 3, **{k: more.pop(k) for k in WHICH if k in more}}
            plot = draw(atlas, best(self._ranked_for(spec, which["n_genes"]), **which), group, **more)
        if view in ("heatmap", "tracks"):
            # The bars that tell the groups apart.
            plot += scale_color_manual(hues)
        return plot if view == "tracks" else ramped(plot, spec, "fill")

    def read_from(self, tune: dict):
        """The data, with the layer the values are to be read from."""
        layer = tune.get("values")
        return self.shown.with_default_layer(layer) if layer else self.shown

    @staticmethod
    def _axes(spec: dict) -> dict:
        if not spec.get("arrows"):
            return {}
        return {"axis_type": "arrow", **({"arrow_color": SOFT} if spec.get("dark") else {})}

    def cells_figure(self, spec: dict, by: str | None):
        """The cells of an embedding, coloured by a column or a gene."""
        import cellestial as cl
        from ggrust import scale_color_manual

        grouped = by is not None and self._groups_things(by)
        name, tune = spec["embedding"], self.tuned(spec)
        options = {} if tune.get("depth") else self._axes(spec)
        atlas = self.read_from(tune)
        told = tuning.arguments(spec["view"], tune)
        if grouped:
            named = self._names_groups(spec) and tune.get("names", True) and not tune.get("depth")
            options["legend_ondata"] = bool(named)
            if named and not tune.get("names_label"):
                options["halo_width"] = tuning.HALO
            if spec.get("dark"):
                # In a box, which is white there too, they are dark as they are.
                options |= {} if tune.get("names_label") else {"ondata_color": "#ffffff", "halo_color": PAGE}
        options |= told
        short = {"X_umap": cl.umap, "X_pca": cl.pca, "X_tsne": cl.tsne}.get(name)
        if short is not None:
            plot = short(atlas, by, **options)
        else:
            plot = cl.dimensional(atlas, by, dimensions=name, embedding_key=name, **options)
        if not grouped:
            return plot if by is None else ramped(plot, spec, "color")
        groups = self.groups(by, spec.get("palette"))
        lit = spec.get("lit")
        hues = {g["name"]: g["color"] for g in groups}
        if known(spec.get("palette"), "groups"):
            # Only the lit group reaches the scale, which would give it the first colour.
            plot += scale_color_manual({lit: hues[lit]} if lit in hues else list(hues.values()))
        if lit in hues and not tune.get("split"):
            plot += cl.highlight(lit)
        return plot

    def scatter_figure(self, spec: dict):
        """Counts against genes, a cell a point, with the cutoffs on the genes."""
        import cellestial as cl
        from ggrust import aes, geom_hline, labs

        self.quality()
        cutoffs = spec.get("cutoffs") or {}
        genes, counts, mito = METRICS
        plot = cl.xyplot(self.with_metrics(), counts, genes, mapping=aes(color=mito),
                         **tuning.arguments("scatter", self.tuned(spec)))
        lines = tuning.cutoff_lines(self.tuned(spec))
        for value in (cutoffs.get("min_genes"), cutoffs.get("max_genes")):
            if value is not None and lines is not None:
                plot += geom_hline(yintercept=float(value), **lines)
        plot = ramped(plot, spec, "color", default=SCATTER_RAMP)
        return plot + labs(x="Counts in a cell", y="Genes in a cell", color="Mitochondrial, %")

    def _varies_by(self) -> tuple[str, str, bool]:
        """The column variable genes were chosen by, what it is called, and whether their means are
        of counts, which are too far apart to be shown as they are."""
        if self.params is None:
            raise Problem("Run the analysis first. It chooses the variable genes.")
        if {**DEFAULTS, **self.params}["flavor"] == "seurat_v3":
            return "variances_norm", "Standardised variance", True
        return "dispersions_norm", "Normalised dispersion", False

    def variable_figure(self, spec: dict):
        """How much each gene varies against its mean, with those the analysis went by in colour."""
        import cellestial as cl
        from ggrust import aes, labs, layer_tooltips, scale_color_manual, scale_x_log10

        column, name, counted = self._varies_by()
        plot = cl.xyplot(self.shown, "means", column, mapping=aes(color="highly_variable"), axis=1, **{
            "tooltips": layer_tooltips().line("Gene|@Variable"),
            **tuning.arguments("variable", self.tuned(spec))})
        hues = chosen_colors(self.tuned(spec))
        plot += scale_color_manual(hues, breaks=list(hues), labels=["Highly variable", "Other genes"])
        plot += labs(x="Mean expression", y=name, color="")
        return plot + scale_x_log10() if counted else plot

    def quality_figure(self, spec: dict):
        """The three measures of a cell, with the cutoffs drawn across them."""
        import cellestial as cl
        from ggrust import geom_hline, gggrid, labs

        self.quality()
        cutoffs = spec.get("cutoffs") or {}
        atlas = self.with_metrics()
        lines = {
            "n_genes_by_counts": [cutoffs.get("min_genes"), cutoffs.get("max_genes")],
            "total_counts": [],
            "pct_counts_mt": [cutoffs.get("max_mito")],
        }
        said = dict(zip(METRICS, ("Genes in a cell", "Counts in a cell", "Mitochondrial, %")))
        plots, drawn = [], tuning.cutoff_lines(self.tuned(spec))
        for key in METRICS:
            fill = {"geom_fill": "#2b4a6f" if spec.get("dark") else "#dbe9fb"}
            plot = cl.violin(atlas, key, **{**fill, **tuning.arguments("quality", self.tuned(spec))})
            for value in lines[key]:
                if value is not None and drawn is not None:
                    plot = plot + geom_hline(yintercept=float(value), **drawn)
            plots.append(plot + labs(y=said[key], x=""))
        return gggrid(plots, ncol=3)

    # -- saving ----------------------------------------------------------------------------

    def save_plot(self, spec: dict, export: dict | None = None) -> dict:
        """Writes a plot in the format of its path. In `export` are its `width` and `height` in
        inches, its `dpi`, the `quality` of a JPEG and whether its background is `transparent`."""
        if export is None:
            export = {"width": spec["width"] / LAID_OUT, "height": spec["height"] / LAID_OUT,
                      "dpi": spec["scale"] * LAID_OUT}
        kind = Path(spec["path"]).suffix.lower()
        options = {}
        if kind in (".html", ".htm"):
            # A page of its own, not a frame to put into another.
            options["iframe"] = False
        elif kind == ".svg":
            options |= {"w": export["width"], "h": export["height"], "unit": "in"}
        elif kind != ".ggrs":
            # A plot is laid out in whole pixels of its own, which are made as large as it takes for
            # the file to be as wide as it was asked for.
            dpi = 300 if kind == ".pdf" else round(export["dpi"])
            across = int(export["width"] * dpi + 0.5) + 0.01
            options |= {"dpi": dpi, "scale": across / dpi / (laid_out(export["width"]) / LAID_OUT)}
        if kind in (".jpg", ".jpeg"):
            # The usual 75 blurs the text.
            options["quality"] = export.get("quality", 95)
        elif export.get("transparent") and kind != ".ggrs":
            options["bg"] = "transparent"
        return {"path": self._write_plot(spec, export, spec["path"], options)}

    def preview_export(self, spec: dict, export: dict, longest: int) -> dict:
        """The picture `save_plot` would write, its longer side so many pixels."""
        options = {"scale": longest / max(laid_out(export["width"]), laid_out(export["height"]))}
        if export["transparent"]:
            options["bg"] = "transparent"
        with tempfile.TemporaryDirectory() as folder:
            path = self._write_plot(spec, export, str(Path(folder) / "plot.png"), options)
            return {"png": base64.b64encode(Path(path).read_bytes()).decode("ascii")}

    def _write_plot(self, spec: dict, export: dict, path: str, options: dict) -> str:
        from ggrust import ggsave, ggsize

        self.refuse_faults(spec)
        if spec["view"] == "grid" and all(p["view"] == "blank" for p, _ in self.panels_of(spec)):
            raise Problem("Add plots to the grid first: it is empty.")
        if options.get("bg"):
            # ggrust leaves a background alone that has a colour of its own, as the dark one has.
            spec = {**spec, "paper": options["bg"]}
        size = ggsize(laid_out(export["width"]), laid_out(export["height"]))
        return ggsave(self.figure(spec) + size, path, **options)

    def save_data(self, path: str, report) -> dict:
        target = Path(path)

        def progress(done: int, total: int) -> None:
            report("Saving", done / total if total else None)

        if target.resolve() == self.path.resolve():
            raise Problem("That is the file being read. Choose another name.")
        if self.params is not None and any(
                e["name"].lower() in VELOCITIES for e in self.shown.schema()["embeddings"]):
            # Of a .cpx, or analysed by a cellview that kept them.
            raise Problem("The velocities in these data go with the map from before the analysis, and "
                          "would be saved with the new one. Open the .h5ad they come from, run the "
                          "analysis there, and save that.")
        if target.suffix.lower() == ".h5ad":
            self.shown.sink_h5ad(target, overwrite=True, progress=progress)
        else:
            self.shown.sink_zarr(target, overwrite=True, progress=progress)
        return {"path": str(target)}

    def save_markers(self, column: str, path: str, method: str = TEST) -> dict:
        import polars as pl

        names = pl.DataFrame({
            "feature_id": list(self.gene_names),
            "gene": list(self.gene_names.values()),
        })
        table = self.shown.rank_genes_groups(
            column, method=method, layer=self.layer, groups=self.tested(column)).collect()
        table = table.join(names, on="feature_id", how="left", maintain_order="left")
        table = table.rename({"feature_id": "gene_id"})
        table.select("group", "gene", pl.exclude("group", "gene")).write_csv(path)
        return {"path": path}

    def compared(self, spec: dict) -> tuple[str, dict]:
        """The group a volcano plot is about, and what it is compared with, if not the rest."""
        groups = {g["name"]: g["cells"] for g in self.groups(spec["group"])}
        chosen, against = spec.get("chosen") or next(iter(groups)), spec.get("against")
        test = {"method": spec.get("test") or TEST}
        for name in (chosen, against):
            if name is not None and groups.get(name, 0) < 2:
                raise Problem(f"{name} has fewer than two cells, too few to compare.")
        if against is None:
            # Groups of one cell are still part of the rest.
            enough = self.tested(spec["group"])
            return chosen, {"rank_genes_kwargs": {**test, "groups": enough} if enough else test}
        if chosen == against:
            raise Problem("Choose two different groups to compare.")
        return chosen, {"rank_genes_kwargs": {**test, "groups": [chosen], "reference": against}}

    def save_comparison(self, spec: dict, path: str) -> dict:
        """Every gene of a volcano plot, as it was compared for it."""
        import polars as pl

        if spec["view"] == "conditions":
            told = self.between_of(spec)
            table = self.compared_samples(spec).select(
                pl.lit(told["name"]).alias("group"), pl.lit(told["treated"]).alias("compared"),
                pl.lit(told["control"]).alias("against"), pl.col("name").alias("gene"),
                pl.col("feature_id").alias("gene_id"), pl.exclude("name", "feature_id"))
            table.sort("p_value", nulls_last=True).write_csv(path)
            return {"path": path}
        chosen, against = self.compared(spec)
        options = {**against["rank_genes_kwargs"], "groups": [chosen]}
        names = pl.DataFrame({
            "feature_id": list(self.gene_names),
            "gene": list(self.gene_names.values()),
        })
        table = self.shown.rank_genes_groups(spec["group"], layer=self.layer, **options).collect()
        table = table.join(names, on="feature_id", how="left", maintain_order="left")
        table = table.with_columns(against=pl.lit(options.get("reference", "the rest")))
        table = table.rename({"feature_id": "gene_id"})
        table.select("group", "against", "gene", pl.exclude("group", "against", "gene")).write_csv(path)
        return {"path": path}

    def save_script(self, spec: dict, path: str) -> dict:
        import polars as pl

        listed = None
        tables = {key: beside(Path(path), key)
                  for key in dict.fromkeys(a["key"] for a in self.active if a["column"])}
        for key, table in tables.items():
            some = [a["name"] for a in self.active if a["key"] == key and a["column"]]
            pl.read_csv(self._network(key)).filter(pl.col("source").is_in(some)).write_csv(table)
        if self.picked_in is not None:
            # Which cells were drawn around cannot be worked out again, so they go with it.
            listed = beside(Path(path), "selection")
        cells = None
        if self.subset is not None:
            cells = beside(Path(path), "cells")
            shutil.copyfile(self.home / "cells.csv", cells)
        if Path(path).suffix.lower() == ".ipynb":
            text = self.notebook(spec, listed, tables, cells)
        else:
            text = self.script(spec, listed, tables, cells)
        if listed is not None:
            pl.DataFrame({
                "cell_id": self.shown.cell_ids(),
                self.picked_in: self.column(self.picked_in),
            }).write_csv(listed)
        Path(path).write_text(text, "utf-8")
        return {"path": path}

    def reading(self, stem: str) -> list[str]:
        """Opening the file as Python, which makes the `atlas`. Copies it needs are called by the `stem`."""
        # One that was combined is made again by the script, beside it.
        # So is one that was downloaded.
        ours = self.combined or self.downloaded
        source, out = quoted(self.path.name if ours else str(self.path)), []
        if self.downloaded:
            out += [*self.downloaded["code"], ""]
        if self.format == "10x":
            # A name of its own, as one that is there is written over.
            store = quoted(stem + "-converted.cpx")
            out.append(f'cp.convert({source}, {store}, on_duplicate_ids="suffix", overwrite=True)')
            out.append(f"atlas = cp.scan({store})")
            if self.only_genes:
                out.append('atlas = atlas.filter(feature_col("feature_type") == "Gene Expression")')
        else:
            if self.from_raw:
                copy = stem + "-all-genes.h5ad"
                out += ["# All genes of .raw, in place of X." if self.sides else
                        "# X has only some genes, or values nothing can be made of. All are in .raw.",
                        raw_step(self.path, copy)]
                source = quoted(copy)
            elif self.source != self.path:
                copy = quoted(stem + "-rewritten.h5ad")
                folder = self.format == "Zarr"
                out += [
                    "# Saved as a file first, as cellview read it."
                    if folder else "# Written by an older anndata, so it is saved again first.",
                    "import anndata",
                    "from scipy.sparse import csr_matrix",
                    f"data = anndata.read_{'zarr' if folder else 'h5ad'}({source})",
                    "data.X = csr_matrix(data.X)",
                    "for name in list(data.layers):",
                    "    data.layers[name] = csr_matrix(data.layers[name])",
                    f"data.write_h5ad({copy})",
                ]
                source = copy
            if self.sides and not self.from_raw:
                out.insert(0, f"# X of the file is read, and not its .raw of {self.sides[1]['genes']:,} genes.")
            left = self.velocities() if self.params is not None else []
            if left:
                copy = quoted(stem + "-start.h5ad")
                out += ["# The velocities belong to the map in the file, not to the new one.",
                        "import shutil", "import h5py", f"shutil.copyfile({source}, {copy})",
                        f'with h5py.File({copy}, "a") as file:', f"    for name in {quoted(left)}:",
                        '        del file["obsm"][name]']
                source = copy
            options = "".join(f", {k}={quoted(v)}" for k, v in self.scan_arguments.items())
            out.append(f"atlas = cp.scan({source}{options})")
        out += self.numbered
        return out

    def script(self, spec: dict, listed: Path | None = None, tables: dict[str, Path] | None = None,
               cells: Path | None = None) -> str:
        """What the window did, as Python to run without it."""
        return "\n".join(self._script(spec, listed, tables, cells)[0])

    def notebook(self, spec: dict, listed: Path | None = None, tables: dict[str, Path] | None = None,
                 cells: Path | None = None) -> str:
        """The same as a Jupyter notebook, which has the plot in it too once it is run."""
        import cellestial
        import cytoplex

        parts = notebooks.of_script(*self._script(spec, listed, tables, cells))
        needs = f"cytoplex=={cytoplex.__version__} cellestial=={cellestial.__version__}"
        made = notebooks.notebook(self.path.stem, needs, [*parts, {"name": "The plot", "code": "plot"}])
        return json.dumps(made, ensure_ascii=False, indent=1) + "\n"

    def _script(self, spec: dict, listed: Path | None, tables: dict[str, Path] | None,
                cells: Path | None) -> tuple[list[str], list[tuple[int, str | None]]]:
        """The lines of the script, and where in them each part begins, by its name. The cells that
        were drawn around are read from the file they are `listed` in, what tells the activity of
        pathways and regulators from the `tables`, and which cells a subset has from `cells`."""
        self.refuse_faults(spec)
        plots = [p for p, _ in self.panels_of(spec)] if spec["view"] == "grid" else [spec]
        typed = any((p.get("tune") or {}).get(k) for p in plots for k in ("kwargs", "layers"))
        # First, so that no name of theirs stands before one of the script.
        out = list(tuning.IMPORTS) if typed else []
        heads: list[tuple[int, str | None]] = [(0, "Setup")]
        out += ["import cellestial as cl", "import cytoplex as cp", "import ggrust",
               "import polars as pl"]
        out += ["from cytoplex import cell_col, feature_col, qc", ""]
        if any(p["view"] == "markers" or (p["view"] in tuning.TABLES and not p.get("genes"))
               for p in plots):
            for one in (named, rank, best):
                out += ["", *inspect.getsource(one).splitlines(), ""]
            out.append("")
        if any(p["view"] == "shares" for p in plots):
            for one in (shares, draw_shares):
                out += ["", *inspect.getsource(one).splitlines(), ""]
            out.append("")
        if any(p["view"] == "conditions" for p in plots):
            for one in (between, draw_between) if "def named(table, atlas):" in out else (
                    named, between, draw_between):
                out += ["", *inspect.getsource(one).splitlines(), ""]
            out.append("")
        # Genes that were chosen are drawn whatever is hidden.
        hiding = [p for p in plots if p.get("hidden") and not (p["view"] in tuning.TABLES and p.get("genes"))]
        hidden = hiding[0]["hidden"] if hiding else None
        if hidden:
            views, needs = {p["view"] for p in hiding}, []
            if "highest" in views:
                needs += [by_share, highest_but]
                if "def named(table, atlas):" not in out:
                    needs.insert(0, named)
            if views & {"markers", *tuning.TABLES}:
                needs.append(without)
            if views & {"volcano", "conditions"}:
                needs += [names_of, name_next]
            for one in needs:
                out += ["", *inspect.getsource(one).splitlines(), ""]
            out.append("")
        if any(self._under(p, self.tuned(p)) for p in plots):
            for one in (tissue_layer, beneath):
                out += ["", *inspect.getsource(one).splitlines(), ""]
            out.append("")
        heads.append((len(out), "Opening the data"))
        if self.combined:
            out += [*self.combined["code"], ""]
        out += self.reading(self.path.stem)
        if self.subset is not None:
            out += [f"# Only the cells of the subset {quoted(self._the_subset(self.subset)['name'])}.",
                    f"subset = pl.read_csv({quoted(str(cells or self.home / 'cells.csv'))}, "
                    'schema_overrides={"cell_id": pl.String})',
                    'atlas = atlas.take_cells(subset["cell_id"].to_list())']
        if self.params is not None:
            store = quoted(self.path.stem + "-analysis.cpx")
            out.append("")
            # The steps, which have names of their own.
            heads.append((len(out), None))
            out += self.steps({**DEFAULTS, **self.params})
            heads.append((len(out), "Running the steps"))
            out += [f"plan.sink_zarr({store}, overwrite=True)", f"atlas = cp.scan({store})"]
            if self.made_tsne():
                heads.append((len(out), "t-SNE"))
                out.append("atlas = atlas" + self._tsne_step())
        if self.layer:
            out.append(f"atlas = atlas.with_default_layer({quoted(self.layer)})")
        heads.append((len(out), "Names of groups"))
        out += [one["code"] for one in self.named.values()]
        if listed is not None:
            heads.append((len(out), "Selected cells"))
            groups = self.column(self.picked_in).dtype.categories.to_list()
            out += [
                f"picked = pl.read_csv({quoted(str(listed))}, schema_overrides={{",
                f'    "cell_id": pl.String, {quoted(self.picked_in)}: pl.Enum({quoted(groups)}),',
                "})",
                'atlas = atlas.join_cells(picked, on="cell_id")',
            ]
        heads.append((len(out), "Split groups"))
        out += [split["code"] for split in self.split.values()]
        if self.ordered:
            heads.append((len(out), "Trajectory"))
            out += [f"# From the cell in the middle of {quoted(self.ordered['group'])}."
                    if self.ordered["group"] else "# From one cell on.", self.ordered["code"]]
        heads.append((len(out), "Scores"))
        out += [score["code"] for score in self.scored if "code" in score]
        heads.append((len(out), "Activity of pathways and regulators"))
        for key, table in (tables or {}).items():
            some = [a["name"] for a in self.active if a["key"] == key and a["column"]]
            out.append(self._activity_step(key, some, table))
        if hidden:
            heads.append((len(out), "Hidden genes"))
            names = textwrap.wrap(", ".join(map(quoted, hidden)), 100, break_long_words=False, break_on_hyphens=False)
            out += ["# Left out of the plots only, and of no number of the analysis.",
                    "hidden = [", *(f"    {line}" for line in names), "]"]
        if spec["view"] == "grid":
            plot = self.script_grid(spec)
        else:
            plot = [*self.script_plot(spec), *self.script_changes(spec)]
        # Plots that keep their shape do so at the size they have in the window.
        if {*tuning.SIDES, "keep_shape"} & (spec.get("tune") or {}).keys():
            plot.append(f"plot += ggrust.ggsize({int(spec['width'])}, {int(spec['height'])})")
        heads.append((len(out), "Drawing the plot"))
        out += ["", *plot,
                'cl.save(plot, "plot.png")', ""]
        return out, heads

    def _groups_things(self, name: str | None) -> bool:
        return any(c["name"] == name and c["kind"] == "groups" for c in self.columns())

    def _spread_of(self, genes: list[str], by: str | None) -> list[str]:
        """What the violins and their like show: the genes, and the number chosen."""
        more = [by] if by and by not in genes and self._is_number(by) else []
        return (genes + more)[-12:]

    def _is_number(self, name: str) -> bool:
        """Whether a violin can be drawn of it: a column of numbers, or a gene."""
        return name in self.gene_set or any(
            c["name"] == name and c["kind"] == "numbers" for c in self.columns()
        )

    def lit_in_panels(self, spec: dict) -> str | None:
        """The group that is lit on a split map. It is lit after the panels are made, and panel by
        panel, as one without the group would be left out."""
        by, lit = spec.get("by"), spec.get("lit")
        if spec["view"] != "embedding" or not (lit and by and self.tuned(spec).get("split")):
            return None
        there = self._groups_things(by) and any(g["name"] == lit for g in self.groups(by))
        return lit if there else None

    def script_changes(self, spec: dict) -> list[str]:
        """What `finished` does, written down."""
        from ggrust.plot.subplots import SupPlotsSpec

        view, tune = spec["view"], self.tuned(spec)
        if not tune:
            return []
        plot = self.build(spec)
        grid = isinstance(plot, SupPlotsSpec)
        name, first = ("one", plot.figures[0]) if grid else ("plot", plot)
        out = []
        for call in tuning.additions(view, tune, first, lambda p: self.ramp_of(spec, p)):
            line = f"{name} += {call.write(name)}"
            if view == "blend" and call.name == "scale_y_continuous":
                line = f"if i < 3:\n    {line}"
            out += line.split("\n")
        if grid and out:
            out = ["for i, one in enumerate(plot.figures):", "    if one is None:",
                   "        continue", *("    " + line for line in out), "    plot[i] = one"]
        if lit := self.lit_in_panels(spec):
            out.append(f"plot += cl.highlight({lit!r}, calculate_per_facet=True)")
        if image := self._under(spec, tune):
            out.append(f"tissue = tissue_layer(atlas, {spec['embedding']!r}, {image!r})")
            out += ["for i, one in enumerate(plot.figures):",
                    f"    if one is not None{' and i < 3' if view == 'blend' else ''}:",
                    "        plot[i] = beneath(one, tissue)"] if grid else ["plot = beneath(plot, tissue)"]
        return out + [f"plot += {call.write('plot')}" for call in tuning.titles(tune)]

    def script_plot(self, spec: dict) -> list[str]:
        tune = self.tuned(spec)
        told = tuning.arguments(spec["view"], tune, write=True)

        def more(**usual) -> str:
            return "".join(f", {k}={v!r}" for k, v in {**usual, **told}.items())

        def named_next(draw) -> list[str]:
            """A volcano plot, where genes are hidden with more names than asked for, to have the next."""
            most = tuning.arguments(spec["view"], tune).get("top_n", 10)
            if not (spec.get("hidden") and most):
                return [draw()]
            told["top_n"] = most + len(spec["hidden"])
            return [draw(), f"plot = name_next(plot, hidden, {most})"]

        if tune.get("values"):
            layer = tune.pop("values")
            left = {**spec, "tune": tune}
            return [f"atlas = atlas.with_default_layer({layer!r})", *self.script_plot(left)]
        view, by, group = spec["view"], spec.get("by"), spec.get("group")
        genes = [g for g in spec.get("genes") or [] if g in self.gene_set]
        palette = written(spec.get("palette"), "groups", "color")

        def ramp(aesthetic: str) -> str:
            return written(spec.get("ramp"), "numbers", aesthetic)

        if view == "embedding":
            name = spec["embedding"]
            short = {"X_umap": "umap", "X_pca": "pca", "X_tsne": "tsne"}.get(name)
            named = self._names_groups(spec) and tune.get("names", True) and not tune.get("depth")
            options = {"legend_ondata": True} if named else {}
            options |= {"halo_width": tuning.HALO} if named and not tune.get("names_label") else {}
            options |= {"axis_type": "arrow"} if spec.get("arrows") and not tune.get("depth") else {}
            options = more(**options)
            if short:
                out = [f"plot = cl.{short}(atlas, {by!r}{options})"]
            else:
                out = [f"plot = cl.dimensional(atlas, {by!r}, dimensions={quoted(name)}, "
                       f"embedding_key={quoted(name)}{options})"]
            grouped = self._groups_things(by)
            if palette and grouped and spec.get("lit"):
                hues = {g["name"]: g["color"] for g in self.groups(by, spec["palette"])}
                hue = {k: v for k, v in hues.items() if k == spec["lit"]}
                palette = f" + ggrust.scale_color_manual({hue!r})" if hue else palette
            out[0] += palette if grouped else ramp("color") if by else ""
            if grouped and spec.get("lit") and not tune.get("split"):
                out.append(f"plot += cl.highlight({spec['lit']!r})")
            return out
        place = f"dimensions={spec.get('embedding')!r}, embedding_key={spec.get('embedding')!r}"
        place += ', axis_type="arrow"' if spec.get("arrows") and "axis_type" not in told else ""
        if view == "density":
            return [f"plot = cl.embedding_density(atlas, {place}{more()}){ramp('color')}"]
        if view == "genes":
            if not genes:
                raise Problem("Choose genes first: there is no plot to write down yet.")
            if len(genes) == 1:
                return [f"plot = cl.dimensional(atlas, {genes[0]!r}, {place}{more()}){ramp('color')}"]
            return ["plot = ggrust.gggrid([",
                    f"    cl.dimensional(atlas, key, {place}{more()}){ramp('color')}",
                    f"    for key in {genes[:12]!r}",
                    f"], ncol={tune.get('ncol') or columns_for(len(genes[:12]))})"]
        if view == "blend":
            if len(genes) < 2:
                raise Problem("Choose two genes first: there is no plot to write down yet.")
            return [f"plot = cl.blend(atlas, {tuple(genes[-2:])!r}, {place}{more()})"]
        if view == "elbow":
            return [f"plot = cl.elbow(atlas{more()})"]
        if view == "variable":
            column, name, counted = self._varies_by()
            hues = chosen_colors(tune)
            return [f"plot = cl.xyplot(atlas, 'means', {column!r}, "
                    f"mapping=ggrust.aes(color='highly_variable'), axis=1{more()})",
                    f"plot += ggrust.scale_color_manual({hues!r}, breaks={list(hues)!r}, "
                    "labels=['Highly variable', 'Other genes'])",
                    f"plot += ggrust.labs(x='Mean expression', y={name!r}, color='')",
                    *(["plot += ggrust.scale_x_log10()"] if counted else [])]
        if view == "highest":
            hues = box_colors(spec, tuning.arguments(view, tune).get("n", 20))
            fills = f" + ggrust.scale_fill_manual({hues!r})" if hues else ""
            counted = f"atlas.with_default_layer({self.counts!r})"
            line = f"plot = cl.highest_expressed_genes({counted}{more()}){fills}"
            if spec.get("hidden"):
                line = f"plot = highest_but({counted}, by_share({counted}), hidden{more()}){fills}"
            return [line] if self.params is None else [
                "# Of the cells after filtering; the window shows them before it.", line]
        if view == "scatter":
            genes_in, counts, mito = METRICS
            return ["# The cells after filtering; the window shows them before it.",
                    f"plot = cl.xyplot(atlas, {counts!r}, {genes_in!r}, "
                    f"mapping=ggrust.aes(color={mito!r}){more()}){ramp('color')}"]
        if view == "quality":
            return ["# The cells after filtering; the window shows them before it.",
                    f"plot = cl.violins(atlas, {list(METRICS)!r}{more()})"]
        if view == "pair":
            if len(genes) < 2:
                raise Problem("Choose two genes first: there is no plot to write down yet.")
            hues = palette or f" + ggrust.scale_color_manual({[g['color'] for g in self.groups(group)]!r})"
            return [f"plot = cl.xyplot(atlas, {genes[-2]!r}, {genes[-1]!r}, "
                    f"mapping=ggrust.aes(color={group!r}){more()}){hues}"]
        fills = written(spec.get("palette"), "groups", "fill")
        if not fills and group:
            fills = [g["color"] for g in self.groups(group)]
            fills = f" + ggrust.scale_fill_manual({fills!r})"
        if view in SPREADS and view != "histogram" or view == "sizes":
            fills += ' + ggrust.theme(legend_position="none")'
        if view in SPREADS:
            keys = self._spread_of(genes, by)
            if not keys:
                raise Problem("Choose a gene first: there is no plot to write down yet.")
            draw = {"box": "boxplot"}.get(view, view)
            said = more(points=False) if view == "box" else more()
            if len(keys) == 1:
                return [f"plot = cl.{draw}(atlas, {keys[0]!r}, group_by={group!r}, "
                        f"fill={group!r}{said}){fills}"]
            return ["plot = ggrust.gggrid([",
                    f"    cl.{draw}(atlas, key, group_by={group!r}, fill={group!r}{said}){fills}",
                    f"    for key in {keys!r}",
                    f"], ncol={tune.get('ncol') or columns_for(len(keys))})"]
        if view == "sizes":
            return [f"plot = cl.bar(atlas, ggrust.aes(x={group!r}, fill={group!r}){more()}){fills}"
                    ' + ggrust.labs(y="Cells")']
        if view == "shares":
            sample, split = self.sample_of(spec), tune.get("split")
            split = f", {split!r}" if split else ""
            return [f"table = shares(atlas, {sample!r}, {group!r}{split})",
                    f"plot = draw_shares(table, {sample!r}, {group!r}{more()}){fills}"]
        if view == "volcano":
            chosen, against = self.compared(spec)
            told_against = "".join(f", {k}={v!r}" for k, v in against.items())
            return named_next(lambda: f"plot = cl.volcano(atlas, {chosen!r}, group_by={group!r}{told_against}{more()})")
        if view == "conditions":
            asked = self.between_of(spec)
            asked = "".join(f"\n    {k}={v!r}," for k, v in asked.items())
            treated = self.between_of(spec)["treated"]
            return [f"table = between(\n    atlas,{asked}\n)",
                    *named_next(lambda: f"plot = draw_between(table, {treated!r}{more()})")]
        if view == "markers":
            return [self.script_ranking(spec), f"plot = cl.markers(ranking{more(n_genes=10)})"]
        draw = {"dotplot": "dotplot", "heatmap": "heatmap", "matrix": "matrixplot",
                "stacked": "stacked_violin", "tracks": "tracksplot"}[view]
        scales = palette if view in ("heatmap", "tracks") else ""
        scales += "" if view == "tracks" else ramp("fill")
        if genes:
            return [f"plot = cl.{draw}(atlas, {genes!r}, {group!r}{more()}){scales}"]
        which = {"n_genes": 3, **{k: told.pop(k) for k in WHICH if k in told}}
        which = "".join(f", {k}={v!r}" for k, v in which.items())
        return [self.script_ranking(spec), f"genes = best(ranking{which})",
                f"plot = cl.{draw}(atlas, genes, {group!r}{more()}){scales}"]

    def script_ranking(self, spec: dict) -> str:
        groups = self.tested(spec["group"])
        groups = f", {groups!r}" if groups else ""
        ranking = f"rank(atlas, {spec['group']!r}, {spec.get('test') or TEST!r}{groups})"
        return f"ranking = without({ranking}, hidden)" if spec.get("hidden") else f"ranking = {ranking}"


# What of a plot of markers says which genes those are, not how they are drawn.
WHICH = ("n_genes", "groups")


# The saved script has these two as well, as they are written here.
def named(table, atlas):
    """A table of genes with the name of each."""
    import polars as pl

    genes = atlas.features.to_polars().with_columns(name=pl.col("feature_id").cast(pl.String))
    if "symbol" in genes.columns:
        # By its symbol, where that means this gene alone.
        symbol = pl.col("symbol").cast(pl.String)
        alone = symbol.is_unique() & (symbol != "") & ~symbol.is_in(genes["name"].implode())
        genes = genes.with_columns(name=pl.when(alone).then(symbol).otherwise("name"))
    return table.join(genes.select("feature_id", "name"), on="feature_id", how="left", maintain_order="left")


def rank(atlas, by: str, test: str, groups: list[str] | None = None):
    """The genes of each group, the best markers first, as Cellestial reads a ranking."""
    import anndata
    import numpy as np
    import polars as pl

    table = atlas.rank_genes_groups(by, method=test, groups=groups).collect()
    table = named(table.with_columns(pl.col("group").cast(pl.String)), atlas)
    found = {"params": {"groupby": by, "method": test}}
    parts = table.partition_by("group", maintain_order=True)
    for field, column, kind in (("names", "name", object), ("scores", "statistic", float)):
        found[field] = np.rec.fromarrays(
            [part[column].to_numpy().astype(kind) for part in parts],
            dtype=[(part["group"][0], kind) for part in parts])
    return anndata.AnnData(uns={"rank_genes_groups": found})


def best(ranking, **which) -> dict[str, list[str]]:
    """The best markers of each group. One that marks two is drawn once, with the first."""
    import cellestial as cl

    out, seen = {}, set()
    for group, genes in cl.marker_genes_dict(ranking, **which).items():
        out[group] = [gene for gene in genes if gene not in seen]
        seen.update(genes)
    return out


def by_share(atlas) -> list[str]:
    """The genes, those with the highest mean share of the counts of a cell first."""
    import polars as pl
    from cytoplex import qc

    shares = atlas.normalize_total(100, into="share")
    table = shares.with_features(share=qc.feature_mean_counts(layer="share")).features.to_polars()
    table = named(table.select(pl.col("feature_id").cast(pl.String), "share"), atlas)
    return table.sort("share", descending=True, maintain_order=True)["name"].to_list()


def highest_but(atlas, order: list[str], hidden: list[str], n: int = 20, **more):
    """The highest expressed genes but for the hidden, with the next in order in their place. The
    shares are still of all counts."""
    import cellestial as cl
    import polars as pl

    kept = [gene for gene in order if gene not in set(hidden)][:n]
    # As many as it takes for the last of them to be there.
    plot = cl.highest_expressed_genes(atlas, order.index(kept[-1]) + 1, **more)
    plot.props()["data"] = plot.props()["data"].filter(pl.col("variable").is_in(kept))
    return plot


def without(ranking, hidden: list[str]):
    """A ranking of markers without some genes. What was found of the others stays as it is."""
    import anndata
    import numpy as np

    found = dict(ranking.uns["rank_genes_groups"])
    groups = found["names"].dtype.names
    kept = {group: ~np.isin(found["names"][group].astype(str), hidden) for group in groups}
    for field in ("names", "scores"):
        found[field] = np.rec.fromarrays(
            [found[field][group][kept[group]] for group in groups], dtype=found[field].dtype)
    return anndata.AnnData(uns={"rank_genes_groups": found})


def names_of(plot):
    """The layer of a volcano plot with the names of the first genes, if it has any."""
    return next((layer for layer in plot.layers if layer.props().get("geom") == "text_repel"), None)


def name_next(plot, hidden: list[str], most: int):
    """A volcano plot without the names of the hidden genes, and with so many others at each side."""
    import polars as pl

    layer = names_of(plot)
    if layer is not None:
        kept = layer.props()["data"].filter(~pl.col("variable").is_in(hidden))
        layer.props()["data"] = kept.group_by("significance", maintain_order=True).head(most)
    return plot


def between(atlas, layer: str, group: str, name: str, sample: str, condition: str,
            treated: str, control: str, least: int = 10, paired: bool = False):
    """The genes that differ between two conditions in one group of cells. The counts of each
    sample are added up and compared by DESeq2, so a sample counts once and not as its cells."""
    import polars as pl
    from cytoplex import cell_col

    columns = {"of_group": group, "of_sample": sample, "of_condition": condition}
    cells = pl.DataFrame({k: atlas.pull(c).cast(pl.String) for k, c in columns.items()})
    cells = cells.with_columns(cell_id=pl.Series(atlas.cell_ids()))
    ours = (pl.col("of_group") == name) & pl.col("of_condition").is_in([treated, control])
    cells = cells.with_columns(
        pl.when(ours).then(pl.col(k)).alias(k) for k in ("of_sample", "of_condition"))
    cells = cells.select("cell_id", "of_sample", "of_condition")
    samples = atlas.join_cells(cells, on="cell_id").aggregate(["of_sample", "of_condition"], layer=layer)
    samples = samples.filter(cell_col("n_cells") >= least)
    table = samples.differential_expression(
        "of_condition", test=treated, reference=control, covariates=["of_sample"] if paired else [])
    return named(table.collect(), atlas)


def draw_between(table, treated: str, **more):
    """The volcano plot of a comparison, without the genes that could not be judged."""
    import anndata
    import cellestial as cl
    import numpy as np

    table = table.drop_nulls("adjusted_p_value")
    found = {"params": {"groupby": "condition", "method": "deseq2"}}
    for field, column, kind in (
            ("names", "name", object), ("scores", "statistic", float), ("pvals", "p_value", float),
            ("pvals_adj", "adjusted_p_value", float), ("logfoldchanges", "log2_fold_change", float)):
        found[field] = np.rec.fromarrays([table[column].to_numpy().astype(kind)], dtype=[(treated, kind)])
    return cl.volcano(anndata.AnnData(uns={"rank_genes_groups": found}), treated, **more)


def shares(atlas, sample: str, group: str, split: str | None = None):
    """How much of each sample each group is, in percent of the sample's cells. One that is
    in several conditions is counted in each by itself."""
    import polars as pl

    keys = [c for c in (sample, split, group) if c]
    table = pl.DataFrame({c: atlas.pull(c) for c in keys}).drop_nulls()
    table = table.group_by(keys).agg(pl.len().alias("Cells")).sort(keys)
    share = 100 * pl.col("Cells") / pl.col("Cells").sum().over(keys[:-1])
    # A sample that is called by a number is still no number.
    names = [str(v) for v in table[sample].unique().sort().to_list()]
    return table.with_columns(
        share.alias("Share of cells (%)"), pl.col(sample).cast(pl.String).cast(pl.Enum(names)))


def draw_shares(table, sample: str, group: str, **more):
    from ggrust import aes, geom_col, ggplot, layer_tooltips, theme_classic

    share = "Share of cells (%)"
    says = layer_tooltips([sample, group, "Cells"]).format(f"@{{{share}}}", ".1f")
    says = says.line(f"{share}|@{{{share}}}")
    return (ggplot(table, aes(x=sample, y=share, fill=group))
            + geom_col(**{"tooltips": says, "size": 0.1, "width": 0.8, **more}) + theme_classic())


def tissue_layer(atlas, place: str, image: str):
    """The image of the tissue, cut to where the cells lie, in their coordinates."""
    import numpy as np
    from ggrust import geom_imshow

    whole = atlas.image(image)
    at = atlas.embedding(place).to_numpy()[:, :2].astype(float) * whole.scale
    first, last = np.nanmin(at, axis=0), np.nanmax(at, axis=0)
    around, size = 0.05 * (last - first).max(), whole.pixels.shape[1::-1]
    left, top = (int(v) for v in np.clip(first - around, 0, size))
    right, bottom = (int(v) for v in np.clip(last + around + 1, 0, size))
    if left >= right or top >= bottom:
        return None
    pixels = whole.pixels[top:bottom, left:right]
    # A place is the middle of a pixel. The first row is at the top, as the axis is turned over.
    box = [(side - 0.5) / whole.scale for side in (left, right, bottom, top)]
    return geom_imshow(pixels[..., 0] if pixels.shape[2:] == (1,) else pixels, extent=box, show_legend=False)


def beneath(plot, layer):
    """The plot with a layer under all others. ggrust itself only adds one over them."""
    from ggrust.plot.core import FeatureSpec, PlotSpec

    if layer is None:
        return plot
    scales = [FeatureSpec("scale", **{"name": None, **scale}) for scale in plot.scales]
    out = PlotSpec(None, None, scales, [layer, *plot.layers])
    out.props().update(plot.props())
    return out


def measured_cells(grid) -> list[dict]:
    """Where each plot of a grid is drawn, found by a background of its own colour. Legends that are
    shared take room beside the plots, and only ggrust knows how much."""
    from ggrust import element_rect, ggplot, theme

    colors = [f"#fe01{number:02x}" for number in range(len(grid.figures))]
    # Lined up, a plot is less than its cell.
    marked = grid.with_layout(align=False)
    for number, (figure, color) in enumerate(zip(grid.figures, colors)):
        marked = marked.with_figure(number, (figure or ggplot()) + theme(plot_background=element_rect(fill=color)))
    svg, out = marked.to_svg(), []
    for color in colors:
        found = re.search(rf'<g fill="{color}"[^>]*>\s*<rect ([^>]*)/>', svg)
        out.append({k: float(v) for k, v in re.findall(r'(x|y|width|height)="([\d.]+)"', found[1])})
    return out


# The least a panel is wide and tall, which is ggrust's to say.
LEAST = 50


def across(view: str, plot) -> tuple[int, int]:
    """How many panels a plot has beside each other, and how many over each other."""
    if hasattr(plot, "figures"):
        columns = min(plot.ncol or len(plot.figures), len(plot.figures))
        return columns, math.ceil(len(plot.figures) / columns)
    # Those with a panel for each gene are made of narrow ones.
    if plot.facet is None or view in ("tracks", "stacked"):
        return 1, 1
    boxes = [panel["box"] for panel in plot.panels()]
    return len({round(box[0]) for box in boxes}), len({round(box[1]) for box in boxes})


def squeezed(view: str, plot) -> bool | None:
    """Whether the panels of a plot have another shape than it has alone. None is for a plot of one
    panel. As many plots across as down have theirs, but panels share what is around them."""
    columns, rows = across(view, plot)
    if columns == rows == 1:
        return None
    return columns != rows or not hasattr(plot, "figures")


def peak_memory():
    """Starts to watch how much memory the engine takes. What it gives says the most there was since
    then, in bytes, as the system counted it, or None where it does not tell."""
    if sys.platform == "darwin":
        import ctypes

        system, told = ctypes.CDLL(None), (ctypes.c_uint64 * 64)()

        def most() -> int | None:
            # `ri_interval_max_phys_footprint` of `rusage_info_v4`: what Activity Monitor calls memory.
            failed = system.proc_pid_rusage(os.getpid(), 4, ctypes.byref(told))
            return None if failed else told[35] or None

        reset = getattr(system, "proc_reset_footprint_interval", None)
        return most if reset is not None and reset(os.getpid()) == 0 else lambda: None
    try:
        Path("/proc/self/clear_refs").write_text("5")
    except OSError:
        return lambda: None

    def most() -> int | None:
        found = re.search(r"VmHWM:\s*(\d+) kB", Path("/proc/self/status").read_text())
        return int(found[1]) * 1024 if found else None

    return most


def columns_for(panels: int) -> int:
    return math.ceil(panels ** 0.5)


def in_grid(plots: list, ncol: int | None = None):
    from ggrust import gggrid

    return plots[0] if len(plots) == 1 else gggrid(plots, ncol=ncol or columns_for(len(plots)))


def has_decimals(text) -> bool:
    return re.fullmatch(r"-?[\d,]*\.\d+", str(text)) is not None


def rounded(text, digits: int):
    """A figure as text with so many decimals at most. One that would become nought stays."""
    if not has_decimals(text) or len(str(text).split(".")[1]) <= digits:
        return text
    out = f"{float(text.replace(',', '')):,.{digits}f}"
    return out if float(out.replace(",", "")) else text


def finite(value) -> float | None:
    """A number JSON can carry, or nothing."""
    return float(value) if value is not None and math.isfinite(value) else None


# --------------------------------------------------------------------------------------
# Looks
# --------------------------------------------------------------------------------------


# Which colours there are is ggrust's to say, and so is what they are: this asks it, and
# keeps no list of its own. A palette goes by the scale that makes it and its name there,
# `brewer:Set2` for `scale_color_brewer(palette="Set2")`; anything else is Cellestial's.


MANY = 30
# What the scatter of counts is coloured in when nothing else is chosen.
SCATTER_RAMP = "viridis:viridis"


def scale_of(key: str, aesthetic: str, **options):
    import ggrust

    family, _, name = key.partition(":")
    if name:
        options["option" if family == "viridis" else "palette"] = name
    return getattr(ggrust, f"scale_{aesthetic}_{family}")(**options)


@functools.lru_cache(maxsize=512)
def colors_of(key: str, count: int, numbers: bool = False) -> list[str]:
    """The colours ggrust gives so many groups, or as many steps of a range of numbers."""
    from ggrust import aes, geom_point, ggplot

    if numbers:
        # At its ticks, which are the only places a colour bar names.
        data = {"at": [0.0, 1.0]}
        options = {"breaks": [i / (count - 1) for i in range(count)]}
    else:
        data, options = {"at": [f"{i:04}" for i in range(count)]}, {}
    with warnings.catch_warnings():
        # More groups than the palette has colours: ggrust makes further ones of them.
        warnings.simplefilter("ignore")
        plot = ggplot(data, aes("at", "at", color="at")) + geom_point()
        return (plot + scale_of(key, "color", **options)).build()["guides"][0]["values"]


def _names_in_refusal(family: str) -> list[tuple[str, str]]:
    """The names a scale takes, each after its kind. ggrust gives those of ColorBrewer and
    the viridis family only when it refuses a name, so it is given one to refuse."""
    try:
        colors_of(f"{family}:?", 3, numbers=True)
    except Exception as error:
        said = str(error).split("?", 1)[-1]
    else:
        return []
    out, kind = [], ""
    for part in re.finditer(r"([A-Z][a-z]+): |['\"]([A-Za-z][A-Za-z0-9]+)['\"]", said):
        if part[1]:
            kind = part[1]
        else:
            out.append((kind, part[2]))
    return out


@functools.cache
def palettes() -> dict:
    """What there is for groups and for numbers, with a few colours of each to show."""
    from typing import get_args

    from cellestial import category_colors
    from ggrust.plot import scale_dusk, scale_ggsci

    found = []
    for module, heading in ((scale_ggsci, "Journals (ggsci)"), (scale_dusk, "ggrust")):
        for function in module.__all__:
            if not function.startswith("scale_color_"):
                continue
            family = function.removeprefix("scale_color_")
            # Its names are the alias the argument is typed with.
            typed = inspect.signature(getattr(module, function)).parameters["palette"]
            names = get_args(getattr(module, str(typed.annotation).split("|")[0].strip()))
            for name in names:
                title = family if len(names) == 1 else f"{family} {name}"
                found.append((heading, f"{family}:{name}", title, None))
    found.append(("ggrust", "hue", "hue", True))
    for kind, name in _names_in_refusal("brewer"):
        found.append((f"ColorBrewer, {kind.lower()}", f"brewer:{name}", name,
                      kind == "Qualitative"))
    for _, name in _names_in_refusal("viridis"):
        found.append(("Viridis", f"viridis:{name}", name, False))

    own = {"key": "cellestial", "name": "Cellestial", "family": ""}
    ramp = ["#ececec", "#b3d4ff", "#70adfb", "#2885ef", "#0161bd", "#004387", "#012854"]
    out = {"groups": [{**own, "colors": category_colors(8)}],
           "numbers": [{**own, "colors": ramp}]}
    for heading, key, title, grouped in found:
        try:
            colors = colors_of(key, 8)
            if grouped is None:
                # A ramp is stretched to its last colour, however many are asked for; colours
                # for groups are taken one after another.
                grouped = colors_of(key, 5)[-1] != colors_of(key, 7)[-1]
            if grouped:
                colors_of(key, MANY)
            else:
                colors = colors_of(key, 8, numbers=True)
        except Exception:
            # One for a few groups and no more.
            continue
        kind = "groups" if grouped else "numbers"
        out[kind].append({"key": key, "name": title, "family": heading, "colors": colors})
    return out


def chosen_colors(tune: dict) -> dict[str, str]:
    """The colours of the variable genes and of the others."""
    now = {**tuning.CHOSEN, **tune}
    return {"true": now["varied_color"], "false": now["other_color"]}


def box_colors(spec: dict, count: int) -> list[str] | None:
    """The colours of the chosen palette for so many genes, or None to leave them as they are. As those
    of groups, they come round again where there are more."""
    if not known(spec.get("palette"), "groups"):
        return None
    colors = colors_of(spec["palette"], min(count, MANY))
    return [colors[i % len(colors)] for i in range(count)]


def known(key: str | None, kind: str) -> bool:
    return key != "cellestial" and any(p["key"] == key for p in palettes()[kind])


def ramped(plot, spec: dict, aesthetic: str, default: str | None = None, **options):
    """The plot with the colours chosen for numbers, or as it was."""
    key = spec.get("ramp") if known(spec.get("ramp"), "numbers") else default
    return plot + scale_of(key, aesthetic, **options) if key else plot


def written(key: str | None, kind: str, aesthetic: str) -> str:
    """The scale as a script adds it."""
    if not known(key, kind):
        return ""
    family, _, name = key.partition(":")
    argument = "option" if family == "viridis" else "palette"
    return f" + ggrust.scale_{aesthetic}_{family}({f'{argument}={name!r}' if name else ''})"


PAGE, INK, SOFT, FAINT = "#1c1c1b", "#d9d6ce", "#8f8b83", "#33322f"
# The near-blacks Cellestial draws outlines and labels in, unseen on a dark page.
DARK_INKS = {"#1f1f1f", "#3f3f3f", "black", "#000000"}


def laid_out(inches: float) -> int:
    """How many pixels of its own ggrust lays a side of a plot out in."""
    return max(1, int(inches * LAID_OUT + 0.5))


def with_dark_paper(grid, page: str):
    """The page around the plots of a grid, and what is written on it."""
    from ggrust import element_rect, element_text, theme

    paper = element_rect(fill=page, color=page)
    return grid + theme(plot_background=paper, text=element_text(color=INK))


def darken(plot, page: str):
    """The same plot on a dark page: paper and ink turned over, data left alone."""
    from ggrust import element_line, element_rect, element_text, theme
    from ggrust.plot.subplots import SupPlotsSpec

    if isinstance(plot, SupPlotsSpec):
        for index, figure in enumerate(plot.figures):
            if figure is not None:
                plot[index] = darken(figure, page)
        return with_dark_paper(plot, page)

    plot = plot + theme(
        plot_background=element_rect(fill=page, color=page),
        panel_background=element_rect(fill=page, color=page),
        legend_background=element_rect(fill=page, color=page),
    )
    set_already = plot.as_dict().get("theme", {})
    # An element the plot styles is given the colour and keeps the rest; one it leaves
    # out keeps its place; one it blanks stays blank.
    extra = {}
    for key, make, color in (
        ("text", element_text, INK),
        ("axis_title", element_text, INK),
        ("axis_text", element_text, INK),
        ("axis_text_x", element_text, INK),
        ("axis_text_y", element_text, INK),
        ("legend_text", element_text, INK),
        ("legend_title", element_text, INK),
        ("strip_text", element_text, INK),
        ("title", element_text, INK),
        ("axis_line", element_line, SOFT),
        ("axis_ticks", element_line, SOFT),
        ("panel_grid", element_line, FAINT),
        ("panel_border", element_rect, SOFT),
        # The brackets over groups of genes.
        ("legendry_bracket", element_line, SOFT),
    ):
        styled = set_already.get(key)
        if styled is None:
            # The classic theme has no grid, and must not be given one.
            if key in ("panel_border", "axis_text_x", "axis_text_y", "legendry_bracket") or (
                key == "panel_grid" and set_already.get("name") == "classic"
            ):
                continue
            extra[key] = make(color=color)
        elif isinstance(styled, dict) and not styled.get("blank"):
            kept = {k: v for k, v in styled.items() if k not in ("blank", "color", "name")}
            extra[key] = make(color=color, **kept)
    plot = plot + theme(**extra)
    for layer in plot.layers:
        properties = layer.props()
        written = str(properties.get("geom", "")).startswith("text")
        if str(properties.get("geom", "")).startswith("label") and properties.get("fill") == "white":
            # What is written in a box is not on the page.
            continue
        if properties.get("color") in DARK_INKS:
            properties["color"] = INK if written else SOFT
    return plot


# --------------------------------------------------------------------------------------
# Requests
# --------------------------------------------------------------------------------------


class Worker(threading.Thread):
    """Everything asked of one dataset, in order."""

    def __init__(self) -> None:
        super().__init__(daemon=True)
        self.requests: queue.Queue = queue.Queue()
        self.dataset: Dataset | None = None
        self.closed = False
        self.cancelled: set[int] = set()
        self.start()

    def run(self) -> None:
        while (request := self.requests.get()) is not None:
            answer(request, self)
        self.let_go()

    def let_go(self) -> None:
        if self.dataset is not None:
            self.dataset.close()
            self.dataset = None


def answer(request: dict, worker: Worker) -> None:
    number = request["id"]

    def report(text: str, fraction: float | None = None, code: str | None = None) -> None:
        if number in worker.cancelled:
            raise Cancelled
        message = {"id": number, "text": text}
        if fraction is not None:
            message["progress"] = min(max(fraction, 0.0), 1.0)
        if code is not None:
            message["code"] = code
        send(message)

    try:
        if number in worker.cancelled:
            raise Cancelled
        send({"id": number, "ok": perform(request, worker, report)})
    except Cancelled:
        send({"id": number, "error": "Stopped", "stopped": True})
    except Problem as problem:
        send({"id": number, "error": str(problem)})
    except Exception as error:  # noqa: BLE001 (one bad request must not end the engine)
        traceback.print_exc()
        send({"id": number, "error": explain(error)})
    finally:
        worker.cancelled.discard(number)


def _places(at) -> list[int]:
    """The places some cells have in the picture, each once, as numbers row by row."""
    import numpy as np

    return np.unique(at[:, 1] * WIDE + at[:, 0]).tolist()


def perform(request: dict, worker: Worker, report) -> dict:
    op = request["op"]
    if op == "open":
        worker.let_go()
        if (wanted := request.get("sample")) and not Path(request["path"]).exists():
            try:
                samples.fetch(wanted["name"], wanted["sha"], Path(request["path"]), report)
            except samples.Failed as error:
                raise Problem(str(error)) from error
        worker.dataset = Dataset(request["path"], report, lambda: worker.closed, request.get("subset"),
                                 side=request.get("side"))
        return worker.dataset.info()
    if op in ("datasets", "downloaded", "download", "drop_download"):
        try:
            if op == "download":
                return {"path": str(public.download(request["version"], PUBLIC, read_apart, lock, report))}
            if op == "drop_download":
                public.drop(request["version"], PUBLIC, lock)
            fetched = op == "datasets" and public.refresh(PUBLIC, report, bool(request.get("now")))
        except public.Failed as error:
            raise Problem(str(error)) from error
        return {**public.state(PUBLIC), "fetched": fetched}
    if op == "suggest_samples":
        return combining.suggested(request["paths"])
    if op in ("look_at", "combine"):
        try:
            if op == "look_at":
                return combining.look(Path(request["path"]), read_apart, COMBINED, PANEL)
            made = combining.combine(request["files"], request["columns"], read_apart, COMBINED, PANEL,
                                     lambda path: fingerprint(as_stored(path)), report)
        except combining.Refused as error:
            raise Problem(str(error)) from error
        return {"path": str(made)}
    data = worker.dataset
    if data is None:
        raise Problem("Nothing is open.")
    if op == "plot":
        return data.plot(request["spec"])
    if op == "additions":
        return data.additions(request["spec"])
    if op == "shapes":
        return data.shapes(request["spec"])
    if op == "rank_genes":
        return data.rank_genes()
    if op == "groups":
        return {"groups": data.groups(request["column"], request.get("palette"))}
    if op == "markers":
        return {"markers": data.markers(request["column"], request.get("test") or TEST)}
    if op == "suggest_types":
        return data.suggest_types(request["column"], request["tissue"], bool(request.get("fetch")))
    if op == "suggest":
        return data.suggest()
    if op == "measures":
        return data.measures()
    if op == "lost":
        return data.lost(request["params"])
    if op == "preview":
        return data.preview(request["resolution"], request.get("palette"))
    if op == "find_again":
        return data.find_again(request["which"])
    if op == "passing":
        params = request["params"]
        cells = data.passing(params) if data.counts is not None else None
        code = data.code(params)
        return {
            "cells": cells, "code": code, "plan": data.outline(params),
            "notebook": notebooks.of_steps(code.split("\n")) if code else [],
            "sketch": data.sketch(),
        }
    if op == "compare":
        return data.compare(request.get("palette"))
    if op == "use_before":
        return data.use_before()
    if op == "drop_before":
        return data.drop_before()
    if op == "methods":
        return data.methods()
    if op == "analyse":
        return data.analyse(request["params"], report)
    if op == "cluster":
        return data.cluster(request["resolution"], report)
    if op == "add_tsne":
        return data.add_tsne(report)
    if op == "name":
        return data.name_groups(request["column"], request["names"])
    if op == "pick":
        return data.pick(request["cells"], request.get("column"))
    if op == "keep_cells":
        return data.keep_cells(request["name"], request["cells"])
    if op == "make_subset":
        return data.make_subset(request["name"], request["column"], request["groups"], request.get("batch"))
    if op == "name_subset":
        return data.name_subset(request["subset"], request["name"])
    if op == "drop_subset":
        return data.drop_subset(request["subset"])
    if op == "split":
        return data.split_group(request["column"], request["group"], request["resolution"])
    if op == "join_again":
        return data.join_again(request["column"], request["group"])
    if op == "score":
        return data.score(request["name"], request["genes"])
    if op == "drop_score":
        return data.drop_score(request["name"])
    if op == "find_active":
        return data.find_active(request["key"], request["column"], bool(request.get("fetch")))
    if op == "show_active":
        return data.show_active(request["key"], request["name"])
    if op == "drop_active":
        return data.drop_active(request["key"], request["name"])
    if op == "order_cells":
        return data.order_cells(request["column"], request["group"])
    if op == "drop_order":
        return data.drop_order()
    if op == "forget":
        return data.forget()
    if op == "bring_back":
        return data.bring_back()
    if op == "save_plot":
        return data.save_plot(request["spec"], request.get("export"))
    if op == "preview_export":
        return data.preview_export(request["spec"], request["export"], request["longest"])
    if op == "save_data":
        return data.save_data(request["path"], report)
    if op == "save_markers":
        return data.save_markers(request["column"], request["path"], request.get("test") or TEST)
    if op == "save_comparison":
        return data.save_comparison(request["spec"], request["path"])
    if op == "save_script":
        return data.save_script(request["spec"], request["path"])
    raise Problem(f"The engine does not know {op!r}.")


def main() -> None:
    import cellestial
    import cytoplex

    CACHE.mkdir(parents=True, exist_ok=True)
    tidy()
    send({
        "id": 0,
        "ok": {"cytoplex": cytoplex.__version__, "cellestial": cellestial.__version__},
    })
    workers: dict[str, Worker] = {}
    for line in sys.stdin:
        if not line.strip():
            continue
        request = json.loads(line)
        name = request.get("data", "")
        if request["op"] == "close":
            if worker := workers.pop(name, None):
                worker.closed = True
                worker.requests.put(None)
            continue
        worker = workers.get(name)
        if request["op"] == "cancel":
            if worker:
                worker.cancelled.add(request["target"])
            continue
        if worker is None:
            worker = workers[name] = Worker()
        worker.requests.put(request)


if __name__ == "__main__":
    main()
