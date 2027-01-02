"""Drives the engine as the window does: over its pipes, with the PBMC 3k sample.

    python engine/test_engine.py
"""

import base64
import contextlib
import functools
import hashlib
import http.server
import itertools
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import unittest.mock
import zlib
from pathlib import Path

HERE = Path(__file__).parent
SAMPLE = HERE.parent / "samples" / "pbmc3k.h5ad"
# Written as CellTypist writes its models, of four types and nine genes.
MODEL = HERE / "test_model.pkl"


class Engine:
    def __init__(self, cache):
        self.process = subprocess.Popen(
            [sys.executable, str(HERE / "cellview_engine.py"), str(cache)],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            text=True, encoding="utf-8",
        )
        self.last, self.progress = 0, []
        self.hello = json.loads(self.process.stdout.readline())["ok"]

    def post(self, op, data="1", **rest):
        self.last += 1
        self.process.stdin.write(json.dumps({"id": self.last, "op": op, "data": data, **rest}) + "\n")
        self.process.stdin.flush()
        return self.last

    def wait(self, number):
        self.progress = []
        while True:
            message = json.loads(self.process.stdout.readline())
            if message["id"] != number:
                continue
            if "ok" in message or "error" in message:
                return message
            self.progress.append(message)

    def ask(self, op, data="1", **rest):
        message = self.wait(self.post(op, data, **rest))
        if "error" in message:
            raise AssertionError(message["error"])
        return message["ok"]

    def close(self):
        self.process.stdin.close()
        self.process.wait(20)
        self.process.stdout.close()
        self.process.stderr.close()


class Storage:
    """A server of one file as that of CELLxGENE is: with a tag, a checksum made of those of its parts, and
    the rest of the file to whom has some of it. It can be `cut_at` some byte of an answer, and `wait` before one."""

    def __init__(self, data):
        self.data, self.right, self.tag, self.tag_of_head = data, data, '"one"', None
        self.cut_at, self.asked, self.wait = None, [], 0
        storage = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def answer(self, body, status, tag, **more):
                parts = [zlib.crc32(storage.right[at:at + (8 << 20)]).to_bytes(4, "big")
                         for at in range(0, len(storage.right), 8 << 20)]
                self.send_response(status)
                checksum = base64.b64encode(zlib.crc32(b"".join(parts)).to_bytes(4, "big")).decode()
                self.send_header("x-amz-checksum-crc32", f"{checksum}-{len(parts)}")
                self.send_header("ETag", tag)
                self.send_header("Content-Length", str(len(body)))
                for name, value in more.items():
                    self.send_header(name.replace("_", "-"), value)
                self.end_headers()

            def do_HEAD(self):  # noqa: N802
                self.answer(storage.data, 200, storage.tag_of_head or storage.tag)

            def do_GET(self):  # noqa: N802
                wanted, body = self.headers.get("Range"), storage.data
                storage.asked.append(wanted)
                time.sleep(storage.wait)
                if wanted and self.headers.get("If-Range") == storage.tag:
                    start = int(wanted.removeprefix("bytes=").rstrip("-"))
                    body = body[start:]
                    self.answer(body, 206, storage.tag,
                                Content_Range=f"bytes {start}-{len(storage.data) - 1}/{len(storage.data)}")
                else:
                    self.answer(body, 200, storage.tag)
                with contextlib.suppress(ConnectionError):
                    self.wfile.write(body[:storage.cut_at])
                self.close_connection = True

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}/file.h5ad"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def stop(self):
        self.server.shutdown()
        self.server.server_close()


# What draws only once a gene is chosen.
VIEWS = ("embedding", "violin", "dotplot", "heatmap", "matrix", "stacked", "volcano", "markers",
         "quality", "elbow", "density", "genes", "blend", "box", "ridge", "histogram", "sizes",
         "tracks", "scatter", "highest", "pair", "variable")
SPREADS = ("violin", "box", "ridge", "histogram")
NEED_GENES = ("violin", "box", "ridge", "histogram", "genes", "blend", "pair")


def spec(view, **rest):
    return {"view": view, "width": 700, "height": 500, "scale": 1, "embedding": "X_umap",
            "by": "leiden", "group": "leiden", "genes": [], **rest}


# Something for each plot, and each way a script has of writing it.
TUNE = {"title": "It's \"quoted\"", "caption": "Below", "theme": "light", "text_size": 9,
        "legend": "bottom", "size": 1.2, "alpha": 0.5, "points": False, "box": True, "mean": True,
        "contours": True, "y_trans": "sqrt", "y_from": 0.5, "c_reverse": True, "c_from": 0.5,
        "values": "normalized", "ncol": 1, "counts": True, "trend": "lm", "line_y": 1,
        "line_y_color": "#2f6fe8", "mean_shape": 23, "box_fill": "#ffbd00", "contours_bins": 5,
        "counts_size": 6, "trend_band": False, "point_color": "#c61c71",
        "kwargs": "alpha=0.4",
        "layers": "labs(tag='T') + theme(plot_title=element_text(color='#c61c71'))"}


def coloured(svg, names):
    """The colours of an SVG in the order they come, and the order of the names in it."""
    # Without the first tag, whose size has the figures some groups are named by.
    svg = svg[svg.index(">"):]
    colours = [c.lower() for c in re.findall("#[0-9a-fA-F]{6}", svg)]
    return list(dict.fromkeys(colours)), sorted(names, key=svg.index)


def listed(plot):
    """How many options there are for a plot, without those of its added layers, and of
    tooltips, which go with the marks."""
    return sum("under" not in o for s in plot["options"] for o in s["options"] if s["title"] != "Tooltips")


# What there is between the conditions of `test_conditions_are_compared_by_sample`: how many genes at
# 0.05, and of some the change and its standard error. By PyDESeq2 0.7.0, with the trend and the
# prior of the dispersions estimated as DESeq2 does in R, where PyDESeq2 has its own way.
REFERENCE = (
    ({}, {"called": 60, "genes": (
        ("RPS21", 1.7889, 0.1387), ("SAT1", 1.6443, 0.1417), ("CYC1", 1.8935, 0.3483),
        ("SIVA1", 0.8742, 0.2376))}),
    ({"sample": "pair"}, {"called": 56, "genes": (
        ("RPS21", 1.7912, 0.1668), ("SAT1", 1.6534, 0.1606), ("WIPF1", 1.7954, 0.3929),
        ("C17orf62", 1.5088, 0.4560))}),
)
TUTORIAL = {"min_genes": 200, "max_genes": 2499, "max_mito": 5, "min_cells": 3}
# The split scanpy 1.12 finds (igraph 0.11.9, until it changes no more) of a cluster on the graph
# the engine made: the best modularity of 20 seeds.
SPLIT = {"group": "4", "resolution": 0.3, "cells": [198, 135], "quality": 0.742925}
# The scores of scanpy 1.12.6, from the counts on and with genes left out after the cells: the
# mean, the spread and three of the cells.
SCORED = {
    "found": 77,
    "phase": {"G1": 1739, "S": 793, "G2M": 106},
    "scores": {
        "T cells": (-0.385551, 1.1364149, {
            "AAACATACAACCAC-1": 0.096225, "ATGCACGAGTTCGA-1": 0.882508, "GGGTTAACGTGCAT-1": -0.870136}),
        "S_score": (-0.0154773, 0.0502028, {
            "AAACATACAACCAC-1": 0.069058, "ATGCACGAGTTCGA-1": -0.053069, "GGGTTAACGTGCAT-1": -0.078036}),
        "G2M_score": (-0.086922, 0.0529232, {
            "AAACATACAACCAC-1": -0.096365, "ATGCACGAGTTCGA-1": -0.114155, "GGGTTAACGTGCAT-1": -0.164989}),
    },
}


class TestEngine(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        cls.cache = Path(cls.folder.name) / "cache"
        cls.engine = Engine(cls.cache)
        cls.opened = cls.engine.ask("open", path=str(SAMPLE))
        cls.suggested = cls.engine.ask("suggest")
        cls.info = cls.engine.ask("analyse", params=TUTORIAL)

    @classmethod
    def tearDownClass(cls):
        cls.engine.close()
        cls.folder.cleanup()

    def test_the_cells_stay_in_place_from_page_to_page(self):
        def drawn(by, **more):
            return self.engine.ask("plot", spec=spec("embedding", by=by, **more))["tooltips"][0]

        pages = ["leiden", "CST3", "pct_counts_mt"]
        self.assertNotEqual(drawn("leiden")["panel"], drawn("pct_counts_mt")["panel"])
        looks = ({}, {"labels": True}, {"arrows": True}, {"tune": {"legend": "bottom"}}, {"tune": {"fixed": True}},
                 {"tune": {"text_size": 16, "title": "Cells", "plot_width": 420}}, {"tune": {"legend": "none"}},
                 {"tune": {"layers": "theme(plot_margin=margin(30, 30, 30, 30))"}}, {"height": 160})
        for look in looks:
            places = {by: drawn(by, beside=pages, **look) for by in pages}
            panels = [place["panel"] for place in places.values()]
            for panel in panels[1:]:
                for one, other in zip(panels[0], panel):
                    self.assertAlmostEqual(one, other, places=3, msg=str(look))
            # Those with the widest legend lose nothing by it.
            alone = [drawn(by, **look)["panel"][2] for by in pages]
            self.assertAlmostEqual(panels[0][2], min(alone), delta=0.01, msg=str(look))
        # A page that is gone does no harm, nor does one group that is lit move the map.
        self.assertEqual(drawn("CST3", beside=["CST3", "no such gene"])["panel"], drawn("CST3")["panel"])
        lit = drawn("leiden", beside=pages, lit="1")["panel"]
        for one, other in zip(lit, drawn("leiden", beside=pages)["panel"]):
            self.assertAlmostEqual(one, other, places=3)

    def test_a_plot_has_the_size_it_was_given(self):
        ask = lambda view, **more: self.engine.ask("plot", spec=spec(view, **more))  # noqa: E731
        plain = ask("sizes")
        self.assertEqual((plain["width"], plain["height"]), (700, 500))
        self.assertEqual(plain["options"][0]["title"], "Size")
        one = ask("sizes", tune={"plot_width": 420})
        self.assertEqual((one["width"], one["height"]), (420, 500))
        # What is out of bounds or no number does no harm.
        odd = ask("sizes", tune={"plot_width": 9, "plot_height": "tall"})
        self.assertEqual((odd["width"], odd["height"]), (160, 500))
        # In a grid the plots share the room, and only the whole has a size.
        panel = {"view": "sizes", "by": "leiden", "group": "leiden", "tune": {"plot_width": 300}}
        grid = ask("grid", panels=[panel, panel], tune={"plot_width": 900, "text_size": 1})
        self.assertEqual(grid["width"], 900)
        self.assertEqual([p[0]["title"] for p in grid["panels"]], ["Place in the grid"] * 2)
        path = Path(self.folder.name) / "sized.py"
        self.engine.ask("save_script", path=str(path), spec=spec("sizes", width=420, tune={"plot_width": 420}))
        self.assertIn("plot += ggrust.ggsize(420, 500)", path.read_text("utf-8"))
        # So has a grid whose plots keep their shape, for which the window asks.
        self.engine.ask("save_script", path=str(path),
                        spec=spec("grid", height=250, panels=[panel, panel], tune={"keep_shape": True}))
        self.assertIn("plot += ggrust.ggsize(700, 250)", path.read_text("utf-8"))

    def test_an_analysis_is_kept_however_old(self):
        with tempfile.TemporaryDirectory() as folder:
            kept = {"analysed": "analysis.json", "subset": "subsets/1/subset.json",
                    "raw": "raw/analysis.json", "raw_subset": "raw/subsets/1/subset.json"}
            made = {**kept, "opened": None, "raw_opened": "raw/raw.h5ad", "raw_now": "raw/raw.h5ad",
                    "raw_analysed_now": "raw/analysis.json"}
            for name, file in made.items():
                (Path(folder) / name).mkdir()
                (Path(folder) / name / "used").touch()
                if not name.endswith("now"):
                    os.utime(Path(folder) / name / "used", (0, 0))
                if file:
                    (Path(folder) / name / file).parent.mkdir(parents=True, exist_ok=True)
                    (Path(folder) / name / file).write_text("{}")
            engine = Engine(Path(folder))
            engine.close()
            self.assertEqual({p.name for p in Path(folder).iterdir()}, {*kept, "raw_now", "raw_analysed_now"})
            for name, file in made.items():
                if file and name != "raw_opened":
                    self.assertTrue((Path(folder) / name / file).is_file(), name)

    def test_the_file_is_described(self):
        self.assertEqual(self.opened["cells"], 2700)
        self.assertEqual(len(self.opened["genes"]), 32738)
        self.assertEqual(self.opened["layers"], [{"name": "counts", "kind": "counts"}])
        self.assertFalse(self.opened["analysed"])
        self.assertGreater(self.suggested["max_genes"], 1000)

    def test_the_tutorials_cells_and_clusters_come_out(self):
        # scanpy's PBMC 3k tutorial keeps 2,638 cells with these cutoffs.
        self.assertEqual(self.info["cells"], 2638)
        # What is left is told beside what the file has.
        self.assertEqual((self.info["cells_read"], self.info["genes_read"]), (2700, 32738))
        # Genes in three of the cells that were kept. The tutorial counts them in all, and has 13,714.
        self.assertEqual(len(self.info["genes"]), 13656)
        self.assertEqual(self.engine.ask("passing", params=TUTORIAL)["cells"], 2638)
        groups = self.engine.ask("groups", column="leiden")["groups"]
        self.assertEqual(sum(g["cells"] for g in groups), 2638)
        self.assertTrue(6 <= len(groups) <= 12, groups)
        self.assertIn("X_umap", self.info["embeddings"])
        self.assertEqual(self.info["layer_kind"], "log")

    def test_the_cells_that_may_go_are_counted_by_each_cutoff(self):
        import anndata
        import numpy as np

        # Counted from the file itself, as scanpy does it.
        data = anndata.read_h5ad(SAMPLE)
        counts = data.X.toarray() if hasattr(data.X, "toarray") else np.asarray(data.X)
        genes = (counts > 0).sum(1)
        mito = 100 * counts[:, data.var_names.str.startswith("MT-")].sum(1) / counts.sum(1)
        for low, high, share in ((200, 2499, 5), (700, 1000, 2), (None, 1500, None), (None, None, None)):
            few = genes < low if low else genes < 0
            many = genes > high if high else genes < 0
            dying = mito > share if share else genes < 0
            lost = self.engine.ask("lost", params={"min_genes": low, "max_genes": high, "max_mito": share})
            times = few.astype(int) + many + dying
            self.assertEqual(lost["cells"], (times > 0).sum())
            self.assertEqual(lost["by"], {"min_genes": few.sum(), "max_genes": many.sum(),
                                          "max_mito": dying.sum()})
            self.assertEqual(lost["several"], (times > 1).sum())
            passing = self.engine.ask("passing", params={"min_genes": low, "max_genes": high, "max_mito": share})
            self.assertEqual(passing["cells"], 2700 - lost["cells"])

        # The analysis left 62 cells out, so they are on no map.
        told = self.engine.ask("measures")
        self.assertEqual((told["map"], told["missing"]), ("X_umap", 62))
        self.assertEqual(self.engine.ask("lost", params=TUTORIAL)["missing"], 62)
        self.assertEqual(self.engine.ask("lost", params=TUTORIAL)["places"], [])
        for bar, values in zip(told["bars"], (genes, mito, counts.sum(1))):
            self.assertEqual(sum(bar["cells"]), 2700)
            width = bar["top"] / len(bar["cells"])
            # All but the last, which has those further out as well.
            expected = np.histogram(values, np.arange(len(bar["cells"])) * width)[0]
            if bar["name"] != "pct_counts_mt":
                self.assertEqual(bar["cells"][:-2], expected[:-1].tolist())
            self.assertEqual(bar["over"], values.max() >= bar["top"])

    def test_cells_that_may_go_are_drawn_before_there_is_a_map(self):
        path = Path(self.folder.name) / "unseen.h5ad"
        shutil.copy(SAMPLE, path)
        self.engine.ask("open", data="unseen", path=str(path))
        told = self.engine.ask("measures", data="unseen")
        self.assertEqual((told["map"], told["missing"]), (None, 0))
        self.assertLess(max(told["places"]), told["wide"] * told["high"])
        lost = self.engine.ask("lost", data="unseen", params=TUTORIAL)
        self.assertEqual((lost["cells"], lost["missing"]), (62, 0))
        self.assertTrue(lost["places"] and set(lost["places"]) < set(told["places"]))
        # On the map of all of them, the same cells are where the map has them.
        info = self.engine.ask("analyse", data="unseen", params={"min_genes": 200})
        self.assertEqual(info["cells"], 2700)
        self.assertEqual(self.engine.ask("measures", data="unseen")["map"], "X_umap")
        lost = self.engine.ask("lost", data="unseen", params=TUTORIAL)
        self.assertEqual((lost["cells"], lost["missing"]), (62, 0))
        self.assertGreater(len(lost["places"]), 40)

    def test_a_resolution_is_seen_before_it_is_used(self):
        path = Path(self.folder.name) / "seen.h5ad"
        shutil.copy(SAMPLE, path)
        ask = functools.partial(self.engine.ask, data="seen")
        ask("open", path=str(path))
        with self.assertRaisesRegex(AssertionError, "Run the analysis first"):
            ask("preview", resolution=1)
        ask("analyse", params=TUTORIAL)
        now = ask("groups", column="leiden")["groups"]
        shown = ask("preview", resolution=1)
        self.assertEqual([(c["name"], c["cells"], c["color"]) for c in shown["clusters"]],
                         [(g["name"], g["cells"], g["color"]) for g in now])
        self.assertEqual(len(shown["places"]), len(shown["of"]))
        self.assertEqual(shown["places"], sorted(set(shown["places"])))
        self.assertEqual(set(shown["of"]), set(range(len(now))))

        # Those seen are those that come out, and seeing them changed nothing.
        finer = ask("preview", resolution=2)["clusters"]
        self.assertEqual(ask("groups", column="leiden")["groups"], now)
        self.assertGreater(len(finer), len(now))
        # Each of the colours now is still there, and no two have the same.
        self.assertEqual(len({c["color"] for c in finer}), len(finer))
        self.assertTrue({g["color"] for g in now} <= {c["color"] for c in finer})
        coarse = ask("preview", resolution=0.4, palette="brewer:Set2")["clusters"]
        self.assertLess(len(coarse), len(now))
        ask("name", column="leiden", names={"0": "T cells"})
        self.assertEqual(ask("preview", resolution=1)["clusters"][0]["called"], "T cells")
        self.assertEqual(ask("preview", resolution=2)["clusters"][0]["called"], None)
        ask("cluster", resolution=2)
        made = ask("groups", column="leiden")["groups"]
        self.assertEqual([(c["name"], c["cells"]) for c in finer], [(g["name"], g["cells"]) for g in made])

    def test_clusters_are_looked_for_again_with_other_settings(self):
        import cytoplex as cp

        path = Path(self.folder.name) / "again.h5ad"
        shutil.copy(SAMPLE, path)
        ask = functools.partial(self.engine.ask, data="again")
        ask("open", path=str(path))
        ask("analyse", params=TUTORIAL)
        first = ask("find_again", which=0)
        self.assertEqual((first["of"], first["name"]), (8, "1,000 variable genes"))
        tried = [first] + [ask("find_again", which=i) for i in range(1, 8)]
        self.assertEqual(len({one["name"] for one in tried}), 8)

        def clusters():
            # The run before is kept beside it.
            home = self.home_of(path)
            store = home / json.loads((home / "analysis.json").read_text("utf-8"))["store"]
            table = cp.scan(store).cells.to_polars()
            return dict(zip(table["cell_id"], table["leiden"].cast(str)))

        # What is told is what an analysis with that setting finds, by the sets of cells.
        def sets(of):
            return {name: {cell for cell, one in of.items() if one == name} for name in set(of.values())}

        old = sets(clusters())
        ask("analyse", params={**TUTORIAL, "n_top_genes": 1000})
        new = sets(clusters())
        self.assertEqual(first["clusters"], len(new))
        for name, cells in old.items():
            likest = max(len(cells & other) / len(cells | other) for other in new.values())
            self.assertAlmostEqual(first["kept"][name], likest, 6)
        joined = [sorted((n for n, cells in old.items() if 2 * len(cells & other) > len(cells)), key=int)
                  for other in new.values()]
        self.assertEqual(sorted(first["joined"]), sorted(j for j in joined if len(j) > 1))

    def test_markers_find_the_known_cell_types(self):
        found = self.engine.ask("markers", column="leiden")["markers"]
        tops = [{g["gene"] for g in m["genes"][:15]} for m in found]
        for gene in ("LYZ", "NKG7", "CD79A", "PF4"):
            self.assertTrue(any(gene in top for top in tops), gene)

    def test_one_test_is_behind_the_list_the_plots_and_the_tables(self):
        import polars as pl

        folder = Path(self.folder.name) / "tests"
        folder.mkdir()
        tops, pictures = {}, {}
        for test in ("wilcoxon", "t-test"):
            listed = self.engine.ask("markers", column="leiden", test=test)["markers"]
            tops[test] = {m["group"]: [g["gene"] for g in m["genes"][:5]] for m in listed}
            to = folder / "m.csv"
            self.engine.ask("save_markers", column="leiden", test=test, path=str(to))
            saved = pl.read_csv(to, schema_overrides={"group": pl.String})
            of = spec("volcano", chosen="1", test=test)
            self.engine.ask("save_comparison", spec=of, path=str(folder / "c.csv"))
            compared = pl.read_csv(folder / "c.csv")
            for group, top in tops[test].items():
                self.assertEqual(saved.filter(pl.col("group") == group)["gene"][:5].to_list(), top)
            self.assertEqual(compared["gene"][:5].to_list(), tops[test]["1"])
            for view in ("markers", "volcano", "dotplot"):
                drawn = self.engine.ask("plot", spec=spec(view, test=test))
                pictures[view, test] = drawn["png"]
            # The script finds the same genes, by the same test.
            self.engine.ask("save_script", spec=spec("dotplot", test=test), path=str(folder / "s.py"))
            text = (folder / "s.py").read_text()
            (folder / "s.py").write_text(text + "\nprint(best(ranking, n_genes=1))\n")
            run = subprocess.run([sys.executable, "s.py"], cwd=folder, capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stderr)
            first = {g: t[:1] for g, t in tops[test].items()}
            self.assertIn(str(first["1"]), run.stdout.splitlines()[-1])
        self.assertNotEqual(tops["wilcoxon"], tops["t-test"])
        self.assertEqual(len(set(pictures.values())), 6)
        # Without a word about it, all go by the first.
        self.assertEqual(self.engine.ask("plot", spec=spec("markers"))["png"],
                         pictures["markers", "wilcoxon"])

    def test_the_numbers_of_markers_are_those_of_scipy(self):
        import anndata
        import numpy as np
        import polars as pl
        from scipy import stats

        folder = Path(self.folder.name) / "numbers"
        folder.mkdir()
        self.engine.ask("save_comparison", spec=spec("volcano", chosen="0"), path=str(folder / "c.csv"))
        found = pl.read_csv(folder / "c.csv")
        self.engine.ask("save_data", path=str(folder / "d.h5ad"))
        data = anndata.read_h5ad(folder / "d.h5ad")
        ours = (data.obs["leiden"].astype(str) == "0").to_numpy()
        values = data[:, found["gene_id"].to_list()].X.toarray().astype(np.float64)
        # Wilcoxon's test, corrected for ties: most values of a gene are the same zero.
        test = stats.mannwhitneyu(values[ours], values[~ours], method="asymptotic", use_continuity=False)
        np.testing.assert_allclose(found["p_value"], np.nan_to_num(test.pvalue, nan=1), rtol=1e-6, atol=1e-300)
        # The fold change is that of the mean expression, not of the mean of its logarithms.
        one, other = (np.expm1(values[of]).mean(axis=0) + 1e-9 for of in (ours, ~ours))
        np.testing.assert_allclose(found["log_fold_change"], np.log2(one / other), rtol=1e-3, atol=1e-3)

    def test_two_groups_are_compared_with_each_other(self):
        import anndata
        import numpy as np
        import polars as pl
        from scipy import stats

        folder = Path(self.folder.name) / "compared"
        folder.mkdir()
        one, other = "0", "2"
        two = spec("volcano", chosen=one, against=other, test="t-test")

        def table(**what):
            to = folder / "c.csv"
            self.engine.ask("save_comparison", spec=spec("volcano", test="t-test", **what), path=str(to))
            return pl.read_csv(to, schema_overrides={"group": pl.String, "against": pl.String})

        found = table(chosen=one, against=other)
        self.assertEqual(found.select("group", "against").unique().rows(), [(one, other)])
        # As SciPy has it, of the values that are saved.
        self.engine.ask("save_data", path=str(folder / "d.h5ad"))
        data = anndata.read_h5ad(folder / "d.h5ad")
        self.assertEqual(len(found), data.n_vars)
        groups = data.obs["leiden"].astype(str)
        values = data[:, found["gene_id"].to_list()].X.toarray().astype(np.float64)
        test = stats.ttest_ind(values[groups == one], values[groups == other], equal_var=False)
        # A gene that neither group has is not different.
        np.testing.assert_allclose(found["statistic"], np.nan_to_num(test.statistic), rtol=1e-3, atol=1e-3)
        np.testing.assert_allclose(found["p_value"], np.nan_to_num(test.pvalue, nan=1), rtol=1e-2, atol=1e-9)
        # The other way round is the same, turned.
        turned = found.join(table(chosen=other, against=one), on="gene_id")
        np.testing.assert_allclose(
            turned["log_fold_change"], -turned["log_fold_change_right"], atol=1e-4)
        # The rest is something else, and is what it was.
        self.assertEqual(table(chosen=one)["against"].unique().to_list(), ["the rest"])
        pictures = {self.engine.ask("plot", spec=s)["png"]
                    for s in (two, spec("volcano", chosen=one), spec("volcano", chosen=other))}
        self.assertEqual(len(pictures), 3)

        # The script compares the same two, and gets the same numbers.
        self.engine.ask("save_script", spec=two, path=str(folder / "s.py"))
        text = (folder / "s.py").read_text()
        self.assertIn("'reference': '2'", text)
        (folder / "s.py").write_text(text + """
top = atlas.rank_genes_groups("leiden", method="t-test", groups=["0"], reference="2").collect()
print(top["feature_id"][:20].to_list())
""")
        run = subprocess.run([sys.executable, "s.py"], cwd=folder, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(run.stdout.splitlines()[-1], str(found["gene_id"][:20].to_list()))

        for wrong, why in ((one, "two different groups"), ("none", "fewer than two cells")):
            self.assertIn(why, self.engine.wait(self.engine.post(
                "plot", spec=spec("volcano", chosen=one, against=wrong)))["error"])

    def test_every_view_draws_light_and_dark(self):
        for view in VIEWS:
            for genes in ([], ["CST3", "NKG7"]):
                for dark in (False, True):
                    if view in NEED_GENES and not genes:
                        continue
                    with self.subTest(view=view, genes=genes, dark=dark):
                        out = self.engine.ask("plot", spec=spec(view, genes=genes, dark=dark))
                        png = base64.b64decode(out["png"])
                        self.assertEqual(int.from_bytes(png[16:20], "big"), 700)

    @staticmethod
    def another(option):
        """A value that is not the usual one."""
        usual, kind = option["default"], option["kind"]
        if option["key"] in ("top_n", "tip_digits"):
            return {"top_n": 3, "tip_digits": 0}[option["key"]]
        if kind == "switch":
            return not usual
        if kind == "text":
            return "Something"
        if kind == "color":
            return "#17a2b8"
        if kind == "code":
            return {"kwargs": "alpha=0.35", "layers": 'labs(caption="Typed")'}[option["key"]]
        if kind == "names":
            return "total_counts"
        if kind == "choice":
            return [c["value"] for c in option["choices"] if c["value"] != usual][-1]
        if "step" in option:
            return option["high"] if option["high"] != usual else option["low"]
        # An end of an axis, where most of them have something on either side.
        return {"x_from": 1, "x_to": 2, "y_from": 0.01, "y_to": 4000}.get(option["key"], 1.5)

    @staticmethod
    def troubles(plot):
        return {o["key"]: o["trouble"] for s in plot["options"] for o in s["options"]
                if o.get("trouble")}

    def test_cell_types_are_suggested(self):
        import anndata
        import numpy as np
        from scipy.sparse import csr_matrix

        model = Path(self.folder.name) / "models" / "Immune_All_Low.pkl"
        model.unlink(missing_ok=True)
        ask = self.engine.ask
        self.assertEqual(ask("suggest_types", tissue="Immune_All_Low", column="leiden"), {"missing": True})
        model.parent.mkdir(exist_ok=True)
        shutil.copy(MODEL, model)
        types = ask("suggest_types", tissue="Immune_All_Low", column="leiden")["types"]

        # The model is small enough to be worked out by hand: a type is as likely as its genes
        # are high, and the last one is what a cell without any of them is.
        kinds = (("B cells", ("MS4A1", "CD79A", "CD79B")), ("Monocytes", ("LYZ", "S100A9", "CST3")),
                 ("NK cells", ("NKG7", "GNLY", "GZMB")))
        data = anndata.read_h5ad(SAMPLE)
        counts = data.X.toarray().astype(float)
        logs = np.log1p(counts / counts.sum(1, keepdims=True) * 1e4)
        scores = [logs[:, [data.var_names.get_loc(g) for g in genes]].sum(1) - 5 for _, genes in kinds]
        best = np.argmax([*scores, np.zeros(len(logs))], 0)
        names = np.array([name for name, _ in kinds] + ["Other cells"])[best]
        saved = Path(self.folder.name) / "types.h5ad"
        ask("save_data", path=str(saved))
        groups = anndata.read_h5ad(saved).obs["leiden"].astype(str)
        label = dict(zip(data.obs_names, names, strict=True))
        self.assertEqual(set(types), set(groups))
        for group in set(groups):
            of = [label[cell] for cell in groups.index[groups == group]]
            for name, share in types[group]:
                self.assertAlmostEqual(share, of.count(name) / len(of))
            self.assertEqual(types[group][0][1], max(map(of.count, of)) / len(of))

        # Of a file with the logarithms alone it is the same, but not where they are of something
        # else, or of the genes of a mouse.
        logged = data.copy()
        logged.X = csr_matrix(logs)
        logged.obs["group"] = names.tolist()
        half = logged.copy()
        half.X = csr_matrix(np.log1p(np.expm1(logs) * 5))
        mouse = logged.copy()
        mouse.var_names = [f"{g.capitalize()}-m" for g in mouse.var_names]
        for file, why in ((logged, None), (half, "50,000"), (mouse, "same species")):
            path = Path(self.folder.name) / "logged.h5ad"
            file.write_h5ad(path)
            ask("open", data="typed", path=str(path))
            if why is None:
                found = ask("suggest_types", data="typed", tissue="Immune_All_Low", column="group")["types"]
                self.assertEqual(found, {name: [[name, 1.0]] for name in set(names)})
            else:
                with self.assertRaisesRegex(AssertionError, why):
                    ask("suggest_types", data="typed", tissue="Immune_All_Low", column="group")

    def test_spots_are_not_given_cell_types(self):
        import anndata
        import numpy as np

        self.assertEqual({t["key"].split("_")[0] == "Mouse" for t in self.opened["tissues"]}, {False})
        data = anndata.read_h5ad(SAMPLE)[:900].copy()
        data.obs["group"] = np.where(np.arange(900) % 2, "a", "b")
        side = np.arange(30.0) * 100
        grid = np.stack(np.meshgrid(side, side), -1).reshape(-1, 2)
        scattered = np.random.default_rng(0).uniform(0, 3000, (900, 2))
        model = Path(self.folder.name) / "models" / "Immune_All_Low.pkl"
        model.parent.mkdir(exist_ok=True)
        shutil.copy(MODEL, model)
        path = Path(self.folder.name) / "tissue.h5ad"
        for at, spots in ((grid, True), (scattered, False)):
            data.obsm["spatial"] = at
            data.write_h5ad(path)
            opened = self.engine.ask("open", data="tissue", path=str(path))
            # The window says so before it is asked.
            self.assertEqual((opened["spots"], self.opened["spots"]), (spots, False))
            asked = {"data": "tissue", "column": "group", "tissue": "Immune_All_Low"}
            if spots:
                with self.assertRaisesRegex(AssertionError, "has no one cell type"):
                    self.engine.ask("suggest_types", **asked)
            else:
                self.assertEqual(set(self.engine.ask("suggest_types", **asked)["types"]), {"a", "b"})
        # A mouse is offered the tissues of a mouse, by its genes.
        del data.obsm["spatial"]
        for names in ([g.capitalize() for g in data.var_names], [f"ENSMUSG{i:011}" for i in range(data.n_vars)]):
            data.var_names = names
            data.var_names_make_unique()
            data.write_h5ad(path)
            tissues = self.engine.ask("open", data="tissue", path=str(path))["tissues"]
            self.assertTrue(tissues and all(t["name"].endswith(", mouse") for t in tissues), tissues)

    def test_the_species_is_worked_out_once_for_the_window(self):
        from unittest import mock

        import anndata
        import cellview_engine
        import cellview_samples as samples

        data = anndata.read_h5ad(SAMPLE)[:100].copy()
        human = list(data.var_names)
        path = Path(self.folder.name) / "species.h5ad"
        for species, names in (("human", human), ("mouse", [g.capitalize() for g in human]),
                               (None, [f"gene{i}" for i in range(len(human))])):
            data.var_names = names
            data.var_names_make_unique()
            data.write_h5ad(path)
            with mock.patch.object(cellview_engine, "CACHE", self.cache.with_name("species")):
                dataset = cellview_engine.Dataset(str(path), lambda *_: None)
                self.addCleanup(dataset.close)
                with mock.patch.object(dataset, "species", wraps=dataset.species) as asked:
                    info = dataset.info()
                self.assertEqual((asked.call_count, dataset.species()), (1, species))
                dataset.close()
            # Where the genes do not tell, the tissues of both are offered and no table is.
            self.assertEqual([t["key"] for t in info["tissues"]],
                             [t[0] for t in samples.TISSUES if species in (None, t[2])])
            self.assertEqual([n["megabytes"] for n in info["networks"]],
                             [of[species][2] if species in of else None for _, _, of in samples.NETWORKS.values()])

    def test_a_panel_of_genes_keeps_its_cells(self):
        import anndata

        self.assertEqual(self.opened["params"]["min_genes"], 200)
        self.assertEqual(self.opened["least_genes"], 200)
        # The 300 genes most cells have: none of them has 200.
        data = anndata.read_h5ad(SAMPLE)
        found = (data.X > 0).sum(0).A1 if hasattr((data.X > 0).sum(0), "A1") else (data.X > 0).sum(0)
        panel = data[:, found.argsort()[-300:]].copy()
        path = Path(self.folder.name) / "panel.h5ad"
        panel.write_h5ad(path)
        opened = self.engine.ask("open", data="panel", path=str(path))
        params = opened["params"]
        self.assertTrue(0 < params["min_genes"] < 200, params)
        kept = self.engine.ask("passing", data="panel", params=params)["cells"]
        self.assertGreater(kept, 0.95 * opened["cells"])

    def test_only_the_model_expected_is_kept(self):
        sys.path.insert(0, str(HERE))
        self.addCleanup(sys.path.remove, str(HERE))
        import cellview_samples as samples

        target = Path(self.folder.name) / "fetched" / "model.pkl"
        with self.assertRaisesRegex(samples.Failed, "not the one expected"):
            samples.fetch_model(MODEL.as_uri(), "0" * 32, target)
        self.assertFalse(target.exists())
        samples.fetch_model(MODEL.as_uri(), hashlib.md5(MODEL.read_bytes()).hexdigest(), target)
        self.assertEqual(target.read_bytes(), MODEL.read_bytes())

    def test_what_tooltips_say_can_be_changed(self):
        def ask(view="embedding", **tune):
            return self.engine.ask("plot", spec=spec(view, tune=tune, genes=["CST3"]))

        def said(plot, layer=0):
            """The lines that are shown, as the first cell has them."""
            lines = [line for line in plot["tooltips"][layer]["lines"] if not line["hidden"]]
            return {line["label"]: line["values"][line["codes"][0]] for line in lines}

        plain = ask()
        self.assertEqual(list(said(plain)), ["Barcode", "leiden"])
        more = ask(**{"tip_also": "n_genes_by_counts, LYZ,leiden", "tip:Barcode": False})
        self.assertEqual(more["png"], plain["png"])
        self.assertEqual(list(said(more)), ["leiden", "n_genes_by_counts", "LYZ"])
        # Each cell has its own, as the file has them.
        import anndata

        saved = Path(self.folder.name) / "tips.h5ad"
        self.engine.ask("save_data", path=str(saved))
        data = anndata.read_h5ad(saved)
        name, *_, genes, lyz = more["tooltips"][0]["lines"]
        self.assertEqual((name["label"], name["hidden"]), ("Barcode", True))
        for mark in (0, 17, 2000):
            cell = data[name["values"][name["codes"][mark]]]
            self.assertEqual(int(genes["values"][genes["codes"][mark]].replace(",", "")),
                             int(cell.obs["n_genes_by_counts"].iloc[0]))
            self.assertAlmostEqual(float(lyz["values"][lyz["codes"][mark]]),
                                   float(cell[:, "LYZ"].X.toarray()[0, 0]), 4)
        fewer = said(ask(tip_also="pct_counts_mt", tip_digits=1))["pct_counts_mt"]
        self.assertRegex(fewer, r"^\d+\.\d$")
        self.assertEqual(said(ask(tips=False)), {})
        wrong = ask(tip_also="LYZ, nothing_like_it")
        self.assertIn("nothing_like_it", self.troubles(wrong)["tip_also"])
        self.assertIn("LYZ", said(wrong))
        # Marks that are no cells have only what they are made of.
        keys = [o["key"] for s in ask("dotplot")["options"] for o in s["options"]]
        self.assertIn("tip:mean_expression", keys)
        self.assertNotIn("tip_also", keys)

        # In a grid each plot has its own.
        panels = [spec("embedding", tune={"tip:leiden": False}), {"view": "blank"},
                  spec("genes", genes=["CST3", "NKG7"], tune={"tip_also": "leiden"}), spec("embedding")]
        grid = self.engine.ask("plot", spec=spec("grid", panels=panels, width=1100, height=800))
        self.assertEqual([list(said(grid, n)) for n in range(4)], [
            ["Barcode"], ["Barcode", "CST3", "leiden"], ["Barcode", "NKG7", "leiden"], ["Barcode", "leiden"]])
        there = [[s["title"] for s in p].count("Tooltips") for p in grid["panels"]]
        self.assertEqual(there, [1, 0, 1, 1])

    def test_arguments_and_layers_are_typed(self):
        def ask(view="embedding", **tune):
            return self.engine.ask("plot", spec=spec(view, genes=["CST3"], tune=tune))

        for view in ("embedding", "violin", "dotplot"):
            plain = ask(view)
            pictures = {plain["png"]}
            for typed in ({"kwargs": "alpha=0.2"}, {"layers": "+ theme_bw() + labs(title='Hi')"},
                          {"layers": "theme_bw(), labs(title='Hi', x=str(max(1, 2)))"}):
                out = ask(view, **typed)
                self.assertEqual(self.troubles(out), {})
                pictures.add(out["png"])
            self.assertEqual(len(pictures), 4)
        # An argument typed goes before the same one set in the panel.
        self.assertEqual(ask(size=1.0, kwargs="size=4")["png"], ask(size=4.0)["png"])

        # What does not work is said, and leaves the plot and all else as they are.
        plain = ask()["png"]
        for key, text, why in (
            ("kwargs", "size=", "name=value"), ("kwargs", "2", "name=value"),
            ("kwargs", "size=2)(3", "name=value"), ("kwargs", "size=foo", "nothing called foo"),
            ("kwargs", "dimensions='X_pca'", "set by the window"),
            ("kwargs", "nonsense=1", "has no nonsense"),
            ("layers", "geom_foo()", "nothing called geom_foo"), ("layers", "theme_bw(", "as they are added"),
            ("layers", "3", "not a layer"), ("layers", "open('x')", "nothing called open"),
            ("layers", "geom_point(aes(x='nope'))", "nope"), ("layers", "stream()", "Velocity columns"),
        ):
            with self.subTest(text):
                out = ask(**{key: text})
                self.assertIn(why, self.troubles(out)[key])
                self.assertEqual(out["png"], plain)
        out = ask(kwargs="alpha=0.2", layers="geom_foo()")
        self.assertEqual(list(self.troubles(out)), ["layers"])
        self.assertEqual(out["png"], ask(kwargs="alpha=0.2")["png"])
        out = ask(kwargs="nonsense=1", layers="geom_foo()")
        self.assertEqual(set(self.troubles(out)), {"kwargs", "layers"})
        # It is not left out of what is saved without a word.
        to = str(Path(self.folder.name) / "typed.py")
        broken = spec("embedding", tune={"layers": "geom_foo()"})
        self.assertIn("geom_foo", self.engine.wait(
            self.engine.post("save_script", spec=broken, path=to))["error"])
        # In a grid it is told of the plot it was typed for.
        grid = {**spec("grid"), "panels": [spec("sizes"), broken]}
        self.assertNotIn("Code", [s["title"] for s in self.engine.ask("plot", spec=grid)["options"]])
        panels = self.engine.ask("plot", spec=grid)["panels"]
        self.assertEqual([list(self.troubles({"options": p})) for p in panels], [[], ["layers"]])

    def added(self, view, **more):
        """What there is to add to a plot, with the code each starts from."""
        one = spec(view, genes=["CST3"] if view in ("genes", "violin", "box", "ridge", "histogram") else
                   ["CST3", "NKG7"] if view in ("blend", "pair", "dotplot", "heatmap", "matrix", "stacked") else [], **more)
        listed = self.engine.ask("additions", spec=one)["additions"]
        return one, {a["name"]: {**a, "code": a["before"] + a["value"] + a["after"]} for a in listed}

    def test_what_there_is_to_add_is_listed(self):
        one, listed = self.added("embedding")
        self.assertEqual(list(dict.fromkeys(a["kind"] for a in listed.values())), [
            "Cellestial", "Layers", "Statistics", "Scales", "Themes", "Axes and labels"])
        self.assertIn("orizontal", listed["geom_hline"]["about"])
        self.assertTrue(all(a["about"] for a in listed.values()))
        # One spelling of each, a scale only for what is shown, and nothing without what it needs.
        self.assertIn("scale_colour_hue", listed["scale_color_hue"]["also"])
        for name in ("scale_colour_hue", "scale_fill_hue", "scale_alpha_continuous", "geom_imshow", "element_text"):
            self.assertNotIn(name, listed)
        self.assertIn("scale_fill_hue", self.added("violin")[1])
        # The value is of this plot, and what is before and after it is left as it is.
        first = self.engine.ask("groups", column="leiden")["groups"][0]["name"]
        self.assertEqual(listed["highlight"]["code"], f"highlight(['{first}'])")
        self.assertEqual((listed["geom_hline"]["before"], listed["geom_hline"]["value"]), ("geom_hline(yintercept=", "0"))
        # What was added is told one by one, to be taken away again.
        text = "theme_bw(), labs(title='A + B') + geom_rug()"
        out = self.engine.ask("plot", spec=spec("embedding", tune={"layers": text}))
        pieces = [o["pieces"] for s in out["options"] for o in s["options"] if o["key"] == "layers"]
        self.assertEqual(pieces, [{text: ["theme_bw()", "labs(title='A + B')", "geom_rug()"]}])

    def test_what_is_offered_first_works(self):
        for view in ("embedding", "genes", "density", "blend", "violin", "box", "ridge", "histogram", "dotplot",
                     "heatmap", "matrix", "stacked", "volcano", "sizes", "scatter", "quality", "elbow", "markers",
                     "tracks", "highest", "pair", "variable"):
            one, listed = self.added(view)
            plain = self.engine.ask("plot", spec=one)["png"]
            offered = [a for a in listed.values() if a["first"]]
            self.assertGreater(len(offered), 2, view)
            for a in offered:
                with self.subTest(view=view, code=a["code"]):
                    out = self.engine.ask("plot", spec={**one, "tune": {"layers": a["code"]}})
                    self.assertEqual(self.troubles(out), {})
                    self.assertNotEqual(out["png"], plain)

    def works_somewhere(self, *kinds, part=lambda name: True):
        worked, failed = {"stream"}, {}
        for view in ("embedding", "sizes", "box", "histogram", "scatter", "dotplot"):
            one, listed = self.added(view)
            for a in listed.values():
                if a["kind"] in kinds and part(a["name"]) and a["name"] not in worked:
                    out = self.engine.ask("plot", spec={**one, "tune": {"layers": a["code"]}})
                    code = [o for s in out["options"] for o in s["options"] if o["key"] == "layers"]
                    self.assertEqual(len(code[0]["pieces"]), 1)
                    if trouble := self.troubles(out):
                        failed[a["name"]] = trouble["layers"]
                    else:
                        worked.add(a["name"])
            # What does not work must not be left out without a word.
            wrong = self.engine.ask("plot", spec={**one, "tune": {"layers": "geom_point(aes(x='nope'))"}})
            self.assertIn("nope", self.troubles(wrong)["layers"])
        self.assertEqual({k: v for k, v in failed.items() if k not in worked}, {})

    # In parts, which can run beside each other.
    def test_layers_that_are_listed_work(self):
        self.works_somewhere("Cellestial", "Layers", part=lambda name: name < "geom_q")

    def test_the_other_layers_that_are_listed_work(self):
        self.works_somewhere("Layers", part=lambda name: name >= "geom_q")

    def test_statistics_and_themes_that_are_listed_work(self):
        self.works_somewhere("Statistics", "Themes", "Axes and labels")

    def test_scales_that_are_listed_work(self):
        self.works_somewhere("Scales")

    def test_a_layer_too_large_to_draw_is_left_out(self):
        one = spec("embedding", tune={"layers": "geom_pwc()"})
        out = self.engine.ask("plot", spec=one)
        self.assertIn("more than a picture can hold", self.troubles(out)["layers"])
        self.assertEqual(out["png"], self.engine.ask("plot", spec=spec("embedding"))["png"])

    def test_a_map_of_three_components_is_drawn_in_depth(self):
        import anndata
        import numpy as np

        data = anndata.read_h5ad(SAMPLE)[:300].copy()
        place = np.random.default_rng(0).normal(size=(300, 4))
        data.obsm["X_umap"], data.obsm["X_umap_3d"] = place[:, :2], place[:, :3]
        data.obsm["X_wide"], data.obsm["spatial"] = place, place[:, :3]
        path = Path(self.folder.name) / "deep.h5ad"
        data.write_h5ad(path)
        self.engine.ask("open", data="deep", path=str(path))

        def ask(embedding, by="CST3", **tune):
            of = spec("embedding", embedding=embedding, by=by, labels=True, arrows=True, tune=tune)
            return self.engine.ask("plot", data="deep", spec=of), of

        def keys(out):
            return {o["key"] for s in out["options"] for o in s["options"]}

        # Only where there is a third, and not in a picture of a tissue.
        for flat in ("X_umap", "spatial"):
            self.assertNotIn("depth", keys(ask(flat)[0]))
            self.assertEqual(ask(flat, depth=True)[0]["png"], ask(flat)[0]["png"])
        plain, deep = ask("X_umap_3d")[0], ask("X_umap_3d", depth=True)[0]
        self.assertIn("contours", keys(plain))
        self.assertFalse(keys(deep) & {"contours", "fixed", "names"})
        self.assertLessEqual({"turn", "tilt", "behind"}, keys(deep))
        # Seen from elsewhere it is another picture, and the same again when turned back.
        turned = ask("X_umap_3d", depth=True, turn=40.0)[0]
        self.assertEqual(len({one["png"] for one in (plain, deep, turned)}), 3)
        self.assertEqual(ask("X_umap_3d", depth=True)[0]["png"], deep["png"])
        # Typed code is kept as it is turned, and what does not work is still left out.
        typed = [ask("X_umap_3d", depth=True, turn=t, layers="labs(tag='T')")[0]["png"] for t in (0.0, 40.0)]
        self.assertEqual(len({*typed, turned["png"]}), 3)
        wrong = [ask("X_umap_3d", depth=True, turn=t, layers="geom_foo()")[0]["png"] for t in (0.0, 40.0)]
        self.assertEqual(wrong[1], turned["png"])

        # In a grid each is turned on its own.
        parts = [ask("X_umap_3d", depth=True, turn=t)[1] for t in (0.0, 40.0)]
        grids = [self.engine.ask("plot", data="deep", spec=spec("grid", panels=[parts[0], other]))
                 for other in parts]
        self.assertFalse(grids[0]["blanks"])
        self.assertNotEqual(grids[0]["png"], grids[1]["png"])

        # The script has each axis from the component it is named by, and as it was turned.
        for embedding, tune, (x, y, z) in (("X_umap_3d", {}, (0, 2, 1)), ("X_wide", {"behind": 4}, (0, 3, 1)),
                                           ("X_wide", {"up": 4}, (0, 3, 2))):
            _, of = ask(embedding, depth=True, turn=40.0, **tune)
            to = path.with_suffix(".py")
            self.engine.ask("save_script", data="deep", spec=of, path=str(to))
            text = to.read_text()
            self.assertIn("azimuth=40.0", text)
            to.write_text(text + """
import json
layer = plot.build()["layers"][0]
print(json.dumps([[layer[a].to_list() for a in "xyz"], [plot.labels[a] for a in "xyz"]]))
""")
            run = subprocess.run([sys.executable, to.name], cwd=to.parent, capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stderr)
            drawn, named = json.loads(run.stdout.splitlines()[-1])
            np.testing.assert_allclose(np.array(drawn).T, place[:, [x, y, z]], atol=1e-5)
            self.assertEqual([name[-1] for name in named], [str(n + 1) for n in (x, y, z)])

    def test_streams_are_drawn_where_the_velocities_belong(self):
        import anndata
        import numpy as np

        data = anndata.read_h5ad(SAMPLE)[:400].copy()
        place = np.random.default_rng(0).normal(size=(400, 2))
        data.obsm["X_umap"], data.obsm["velocity_umap"] = place, np.ones((400, 2))
        path = Path(self.folder.name) / "velocity.h5ad"
        data.write_h5ad(path)
        self.engine.ask("open", data="v", path=str(path))
        one = {**spec("embedding"), "by": None}
        plain = self.engine.ask("plot", data="v", spec=one)["png"]
        streams = {**one, "tune": {"layers": "stream()"}}
        out = self.engine.ask("plot", data="v", spec=streams)
        self.assertEqual(self.troubles(out), {})
        self.assertNotEqual(out["png"], plain)
        # The analysis makes another map, which they do not belong to.
        self.engine.ask("analyse", data="v", params={})
        out = self.engine.ask("plot", data="v", spec=streams)
        self.assertIn("its own map", self.troubles(out)["layers"])
        # Nor are they saved with it, where they would be taken for its own.
        for name in ("after.h5ad", "after.cpx"):
            to = str(Path(self.folder.name) / name)
            self.engine.ask("save_data", data="v", path=to)
            saved = self.engine.ask("open", data=name, path=to)["embeddings"]
            self.assertEqual(sorted(saved), ["X_pca", "X_umap"])
        script = Path(self.folder.name) / "velocity.py"
        self.engine.ask("save_script", data="v", path=str(script), spec=one)
        run = subprocess.run([sys.executable, str(script)], cwd=self.folder.name,
                             capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        made = self.engine.ask("open", data="made", path=str(script.with_name("velocity-analysis.cpx")))
        self.assertEqual(sorted(made["embeddings"]), ["X_pca", "X_umap"])
        # They come back with the file as it was, and are saved with that.
        self.assertIn("velocity_umap", self.engine.ask("forget", data="v")["embeddings"])
        to = str(Path(self.folder.name) / "before.cpx")
        self.engine.ask("save_data", data="v", path=to)
        self.assertIn("velocity_umap", self.engine.ask("open", data="b", path=to)["embeddings"])
        # A .cpx cannot be read without them, so once analysed it is not saved.
        self.engine.ask("analyse", data="b", params={})
        refused = self.engine.wait(self.engine.post("save_data", data="b", path=to + "2.cpx"))
        self.assertIn("before the analysis", refused["error"])

    def test_whatever_can_be_changed_of_a_plot_changes_it(self):
        self.change_everything(VIEWS[::3], {"values", "title", "theme"})

    def test_whatever_can_be_changed_of_the_others_changes_them(self):
        self.change_everything(VIEWS[1::3], {"values", "legend"})

    def test_whatever_can_be_changed_of_the_rest_changes_them(self):
        self.change_everything(VIEWS[2::3], {"title", "legend"})

    def change_everything(self, views, some):
        seen = set()
        cutoffs = {"min_genes": 300, "max_genes": 2000, "max_mito": 5}
        for view in views:
            for more in ([{"by": "CST3"}, {"embedding": "X_pca"}, {"labels": True, "arrows": True}]
                         if view == "embedding" else
                         [{"arrows": True}] if view in ("density", "genes", "blend") else
                         [{}, {"genes": []}] if view in ("dotplot", "heatmap") else
                         [{"cutoffs": cutoffs}] if view in ("quality", "scatter") else [{}]):
                more = {"genes": ["CST3"] if view in SPREADS else ["CST3", "NKG7"], **more}

                def ask(tune):
                    out = self.engine.ask("plot", spec=spec(view, tune=tune, **more))
                    # What is said of its marks is as much of a plot as its picture.
                    return {**out, "png": (out["png"], json.dumps(out["tooltips"]))}

                first = ask({})
                options = [o for s in first["options"] for o in s["options"]]
                for option in options:
                    self.assertTrue(option["about"], option["label"])
                    # A phrase, to be read at a glance.
                    self.assertLessEqual(len(option["about"]), 40, option["label"])
                    key, to = option["key"], self.another(option)
                    with self.subTest(view=view, key=key, to=to, **more):
                        seen.add(key)
                        out = ask({key: to})
                        self.assertNotEqual(out["png"], first["png"])
                        if "under" in option:
                            continue
                        # What the change leaves without effect is no longer listed.
                        had = "legend_title" in json.dumps(options)
                        gone = int(key == "legend" and had) - int(key == "names" and not had)
                        # No contours and no units in 3D, but a component behind.
                        gone += int(key == "depth")
                        self.assertEqual(listed(first) - listed(out), gone, key)
                        # A layer that was added has settings of its own, and each does something.
                        there = {o["key"] for o in options}
                        for detail in (o for s in out["options"] for o in s["options"]):
                            if detail.get("under") != key or detail["key"] in there:
                                continue
                            with self.subTest(detail=detail["key"]):
                                self.assertTrue(detail["about"], detail["label"])
                                seen.add(detail["key"])
                                other = ask({key: to, detail["key"]: self.another(detail)})
                                self.assertNotEqual(other["png"], out["png"])
        self.assertLessEqual(some, seen)

    def test_a_layer_put_away_takes_its_settings_along(self):
        def keys(tune):
            out = self.engine.ask("plot", spec=spec("violin", genes=["CST3"], tune=tune))
            return {o["key"] for s in out["options"] for o in s["options"]}

        self.assertNotIn("mean_color", keys({}))
        self.assertLessEqual({"mean_shape", "mean_size", "mean_fill", "mean_color"}, keys({"mean": True}))
        self.assertNotIn("point_size", keys({"points": False}))
        self.assertIn("line_y_color", keys({"line_y": 0}))

    def test_the_halo_of_the_names_has_a_colour_while_there_is_one(self):
        def ask(**more):
            of = spec("embedding", labels=True, **more)
            out = self.engine.ask("plot", spec=of)
            return out["png"], {o["key"] for s in out["options"] for o in s["options"]}, of

        red = {"names_halo": 3.0, "names_halo_color": "#e4572e"}
        for dark in (False, True):
            plain, there, _ = ask(dark=dark, tune={"names_halo": 3.0})
            self.assertIn("names_halo_color", there)
            self.assertNotEqual(ask(dark=dark, tune=red)[0], plain)
        self.assertNotIn("names_halo_color", ask(tune={"names_halo": 0.0})[1])
        # Of itself it is wider than Cellestial's, in the script as well.
        self.assertEqual(ask()[0], ask(tune={"kwargs": "halo_width=1"})[0])
        self.assertNotEqual(ask()[0], ask(tune={"names_halo": 0.5})[0])
        plain = Path(self.folder.name) / "plain-halo.py"
        self.engine.ask("save_script", path=str(plain), spec=ask()[2])
        self.assertIn("halo_width=1.0", plain.read_text())
        script = Path(self.folder.name) / "halo.py"
        self.engine.ask("save_script", path=str(script), spec=ask(tune=red)[2])
        self.assertIn("halo_color='#e4572e'", script.read_text())

    def test_names_in_a_box_and_arrows_are_as_they_are_set(self):
        def ask(**more):
            of = spec("embedding", **{"labels": True, "arrows": True, **more})
            out = self.engine.ask("plot", spec=of)
            return out["png"], {o["key"] for s in out["options"] for o in s["options"]}, of

        # A name in a box has no halo, and the arrows have settings while they are there.
        boxed = ask(tune={"names_label": True})[1]
        self.assertFalse(boxed & {"names_halo", "names_halo_color"})
        arrows = {"arrow_length", "arrow_size", "arrow_color"}
        self.assertLessEqual(arrows, boxed)
        self.assertFalse(ask(arrows=False)[1] & arrows)
        # The box is white on a dark page too, where the names would be white on it.
        dark = {"dark": True}
        self.assertEqual(ask(**dark, tune={"names_label": True})[0],
                         ask(**dark, tune={"names_label": True, "names_color": "#3f3f3f"})[0])
        self.assertNotEqual(ask(**dark, tune={"names_label": True})[0],
                            ask(**dark, tune={"names_label": True, "names_color": "#ffffff"})[0])

        # Nor are they turned into the grey that lines have there.
        self.assertNotEqual(ask(**dark, tune={"names_label": True})[0],
                            ask(**dark, tune={"names_label": True, "names_color": "#8f8b83"})[0])

        tune = {"names_label": True, "names_bold": False, "arrow_length": 0.5, "arrow_color": "#e4572e"}
        script = Path(self.folder.name) / "names.py"
        self.engine.ask("save_script", path=str(script), spec=ask(tune=tune)[2])
        for said in ("ondata_label=True", "ondata_fontface='plain'", "arrow_length=0.5",
                     "arrow_color='#e4572e'", "axis_type='arrow'"):
            self.assertIn(said, script.read_text())

    def test_the_most_variable_genes_come_first(self):
        ranked = self.engine.ask("rank_genes")
        self.assertEqual(sorted(ranked["genes"]), sorted(self.info["genes"]))
        self.assertLessEqual({"PPBP", "LYZ", "S100A9", "GNLY", "NKG7"}, set(ranked["genes"][:30]))
        self.assertEqual(ranked["variable"], 2000)
        # Before an analysis too.
        copy = Path(self.folder.name) / "raw.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        self.engine.ask("open", data="raw", path=str(copy))
        self.assertIn("LYZ", self.engine.ask("rank_genes", data="raw")["genes"][:5])

    def grid(self, **tune):
        panels = [
            {**spec("embedding"), "tune": {"grid_cols": 2, "grid_rows": 2}},
            spec("violin", genes=["CST3"], tune={"mean": True, "values": "normalized"}),
            spec("box", genes=["NKG7"]),
            {**spec("heatmap", genes=["CST3", "NKG7"]), "tune": {"grid_cols": 3}},
            # One that is a grid itself.
            spec("quality"),
        ]
        return {**spec("grid"), "panels": panels, "tune": {"ncol": 3, **tune}}

    def test_the_opacity_shown_is_the_one_drawn(self):
        for view in VIEWS:
            genes = ["LYZ"] if view in SPREADS else ["LYZ", "NKG7"]
            for tune in ({}, {"outline": True}):
                plot = self.engine.ask("plot", spec=spec(view, genes=genes, tune=tune))
                said = {o["key"]: o["default"] for s in plot["options"] for o in s["options"]}
                if "alpha" not in said or not tune.keys() <= said.keys():
                    continue
                # Told outright, it is the same picture.
                told = {**tune, "kwargs": f"alpha={said['alpha']}"}
                again = self.engine.ask("plot", spec=spec(view, genes=genes, tune=told))
                self.assertEqual(again["png"], plot["png"], (view, tune))

    def said(self, layer, mark):
        """What a mark says, line by line."""
        rows = layer["targets"].get("rows")
        row = rows[mark] if rows else mark
        return {c["label"]: c["values"][c["codes"][row]] for c in layer["lines"]}

    def told(self, view, kind, **rest):
        plot = self.engine.ask("plot", spec=spec(view, **rest))
        layer = next(l for l in plot["tooltips"] if l["targets"]["kind"] == kind)
        return [self.said(layer, i) for i in range(len(layer["targets"]["x"]))]

    def test_bars_boxes_and_tiles_say_what_they_show(self):
        import cytoplex as cp
        import polars as pl

        saved = Path(self.folder.name) / "told.cpx"
        self.engine.ask("save_data", path=str(saved))
        atlas = cp.scan(saved).with_default_layer("log1p")
        cells = pl.DataFrame({"leiden": atlas.pull("leiden").cast(pl.String),
                              "LYZ": atlas.pull("LYZ")})
        by = {g: c["LYZ"] for (g,), c in cells.group_by("leiden")}

        bars = self.told("sizes", "rects")
        self.assertEqual({b["leiden"]: int(b["Cells"].replace(",", "")) for b in bars},
                         {g: len(c) for g, c in by.items()})
        for position in ("stack", "dodge"):
            bins = self.told("histogram", "rects", genes=["LYZ"], tune={"position": position})
            self.assertEqual(sum(int(b["Cells"].replace(",", "")) for b in bins), cells.height)
        for box in self.told("box", "rects", genes=["LYZ"]):
            for name, share in (("Upper quartile", 0.75), ("Median", 0.5), ("Lower quartile", 0.25)):
                self.assertAlmostEqual(
                    float(box[name]), by[box["leiden"]].quantile(share, "linear"), delta=0.01)
        for view in ("matrix", "heatmap"):
            tiles = self.told(view, "rects", genes=["LYZ", "NKG7"])
            self.assertEqual({t["variable"] for t in tiles}, {"LYZ", "NKG7"})
        for tile in self.told("matrix", "rects", genes=["LYZ"]):
            self.assertAlmostEqual(float(tile["value"]), by[tile["leiden"]].mean(), delta=0.001)
        plot = self.engine.ask("plot", spec=spec("highest"))["tooltips"][0]
        self.assertEqual(self.said(plot, 19)["Gene"], "MALAT1")
        self.assertEqual(len(set(plot["marker"]["codes"])), 20)
        # Each of a grid, in its place there.
        grid = {**spec("grid"), "panels": [spec("sizes"), spec("matrix", genes=["LYZ"])]}
        layers = self.engine.ask("plot", spec=grid)["tooltips"]
        self.assertEqual(len(layers), 2)
        self.assertGreater(min(layers[1]["targets"]["x"]), max(layers[0]["targets"]["x"]))

    def test_marks_say_their_own_text_where_some_are_left_out(self):
        # A logarithm has no place for the cells without the gene.
        tune = {"y_trans": "log10"}
        points = [float(p["LYZ"]) for p in
                  self.told("violin", "points", genes=["LYZ"], tune=tune)]
        everyone = self.told("violin", "points", genes=["LYZ"])
        self.assertLess(len(points), len(everyone))
        self.assertGreater(min(points), 0)

    def test_marks_are_told_with_their_colours(self):
        colors = {g["name"]: g["color"].lower()
                  for g in self.engine.ask("groups", column="leiden")["groups"]}
        for tune in ({}, {"outline": True, "alpha": 0.4}):
            cells = self.engine.ask("plot", spec=spec("embedding", tune=tune))["tooltips"][0]
            named = next(line for line in cells["lines"] if line["label"] == "leiden")
            groups = [named["values"][i] for i in named["codes"]]
            marks = [cells["marker"]["values"][i].lower() for i in cells["marker"]["codes"]]
            self.assertEqual(set(groups), set(colors))
            self.assertEqual(marks, [colors[g] for g in groups])
        # The dots of violins are all of one colour, which the window reads off the picture.
        dots = self.engine.ask("plot", spec=spec("violin", genes=["CST3"]))["tooltips"][0]
        self.assertNotIn("marker", dots)

    def test_plots_are_put_into_a_grid(self):
        first = self.engine.ask("plot", spec=self.grid())
        self.assertEqual(len(first["panels"]), 5)
        self.assertEqual(first["panels"][1][0]["title"], "Place in the grid")
        self.assertIn("mean_color", json.dumps(first["panels"][1]))
        self.assertGreater(len(first["tooltips"]), 1)
        for option in (o for s in first["options"] for o in s["options"]):
            to = {"ncol": 2, "tags": "I"}.get(option["key"], self.another(option))
            with self.subTest(key=option["key"], to=to):
                out = self.engine.ask("plot", spec=self.grid(**{option["key"]: to}))
                # The plots here have no legend in common.
                if option["key"] != "collect":
                    self.assertNotEqual(out["png"], first["png"])
        self.assertNotEqual(self.engine.ask("plot", spec={**self.grid(), "dark": True})["png"], first["png"])
        # What the plots are alone is as it was.
        alone = spec("box", genes=["NKG7"])
        self.assertEqual(self.engine.ask("plot", spec=alone)["png"], self.engine.ask("plot", spec=alone)["png"])
        bad = self.grid()
        bad["panels"][1]["genes"] = []
        bad["panels"][1]["by"] = None
        # The others are drawn all the same, and its cell says why it is empty. Saved it is not.
        blanks = self.engine.ask("plot", spec=bad)["blanks"]
        self.assertEqual([b["panel"] for b in blanks], [1])
        self.assertTrue(blanks[0]["why"])
        path = str(Path(self.folder.name) / "bad.png")
        message = self.engine.wait(self.engine.post("save_plot", spec={**bad, "path": path}))
        self.assertIn("Plot B of the grid", message["error"])
        self.assertIn("Add plots", self.engine.wait(self.engine.post("plot", spec=spec("grid")))["error"])

    def test_the_plan_and_the_data_are_described(self):
        told = self.engine.ask("passing", params={**TUTORIAL, "n_neighbors": 12})
        stages = [[step["name"] for step in stage["steps"]] for stage in told["plan"]["stages"]]
        self.assertEqual(stages[0], ["Open the data"])
        self.assertEqual(stages[-1], ["Find clusters"])
        # Cytoplex does these two at once, which only the plan as it runs says.
        self.assertIn(["Normalise", "Take logarithms"], stages)
        self.assertIn("n_neighbors=12", told["plan"]["text"])
        self.assertNotIn("/", told["plan"]["stages"][0]["steps"][0]["what"])
        self.assertGreater(told["plan"]["memory"], 0)
        sketch = told["sketch"]
        self.assertEqual((sketch["cells"], len(sketch["of_genes"]) > 0), (2638, True))
        self.assertIn("X_umap", [m["name"] for m in sketch["maps"]])
        says = {c["name"]: c["says"] for c in sketch["of_cells"] + sketch["of_genes"]}
        self.assertRegex(says["leiden"], r"^\d+ groups$")
        self.assertEqual(says["gene_ids"], "text")
        self.assertIn("not zero", sketch["layers"][0]["says"])

    def test_a_grid_can_start_empty(self):
        blank, plot = {"view": "blank"}, {"view": "sizes", "group": "leiden"}
        more = {"tune": {"ncol": 2, "text_size": 1}, "width": 800, "height": 600}
        empty = self.engine.ask("plot", spec=spec("grid", panels=[blank] * 4, **more))
        self.assertEqual([b["panel"] for b in empty["blanks"]], [0, 1, 2, 3])
        self.assertEqual([b["why"] for b in empty["blanks"]], [None] * 4)
        # Where ggrust puts the last of four, measured in a picture.
        last = {k: empty["blanks"][3][k] for k in ("x", "y", "width", "height")}
        self.assertEqual(last, {"x": 402, "y": 302, "width": 392, "height": 292})
        wide = {"view": "blank", "tune": {"grid_cols": 2}}
        some = self.engine.ask("plot", spec=spec("grid", panels=[plot, blank, wide], **more))
        self.assertEqual([(b["panel"], b["width"]) for b in some["blanks"]], [(1, 392), (2, 788)])
        self.assertEqual([p[0]["title"] for p in some["panels"]], ["Place in the grid"] * 3)
        self.assertEqual([some["cells"][b["panel"]]["width"] for b in some["blanks"]], [392, 788])
        # A legend that is shared takes room beside them all, also where the plots are lined up.
        umap = {"view": "embedding", "by": "leiden", "embedding": "X_umap"}
        for lined in (False, True):
            tune = {**more["tune"], "collect": True, "align": lined}
            shared = self.engine.ask("plot", spec=spec("grid", panels=[umap, blank, wide, umap], **{**more, "tune": tune}))
            first, second, third, last = shared["cells"]
            self.assertEqual((first["x"], first["y"]), (6, 6))
            self.assertLess(first["width"], 390)
            self.assertAlmostEqual(first["width"], second["width"], 1)
            self.assertAlmostEqual(third["width"], second["x"] + second["width"] - first["x"], 1)
            self.assertAlmostEqual(last["y"] + last["height"], 594, 0)
            self.assertEqual({k: shared["blanks"][0][k] for k in second}, second)
        path = Path(self.folder.name) / "some.py"
        self.engine.ask("save_script", path=str(path), spec=spec("grid", panels=[plot, blank], **more))
        self.assertIn("ggrust.gggrid([plot_a, None]", path.read_text("utf-8"))
        nothing = spec("grid", panels=[blank], path=str(path.with_suffix(".png")), **more)
        self.assertIn("empty", self.engine.wait(self.engine.post("save_plot", spec=nothing))["error"])

    def test_any_part_of_a_plot_can_be_drawn_from_its_shapes(self):
        for one in (spec("embedding"), spec("heatmap", genes=["CST3"]), self.grid()):
            svg = self.engine.ask("shapes", spec=one)["svg"]
            self.assertTrue(svg.startswith("<svg") and "Liberation Sans" in svg)

    def test_the_size_of_the_points_goes_on_from_the_one_drawn(self):
        from cellestial.util import _automatic_point_size
        from cellview_options import point_size

        def size(**more):
            answer = self.engine.ask("plot", spec=spec("embedding", **more))
            return next(o for part in answer["options"] for o in part["options"] if o["key"] == "size")

        drawn = round(_automatic_point_size(self.info["cells"]), 2)
        for tune in ({}, {"outline": True}):
            auto = size(tune=tune)
            self.assertEqual((auto["start"], auto["unset"], auto["default"]), (drawn, f"{drawn:g}", None))
        # Once it was chosen, the one drawn is not what an empty field stands for.
        chosen = size(tune={"size": 1.0})
        self.assertEqual((chosen["start"], chosen["step"], chosen.get("unset")), (1.0, 0.1, None))
        # Many cells are drawn small, and change by little.
        for cells, step in ((2_700, 0.2), (57_530, 0.1), (300_000, 0.05)):
            many = _automatic_point_size(cells)
            self.assertEqual(point_size(many, {})["step"], step)
            self.assertLess(step, many / 3)

    def test_changes_that_make_no_sense_are_left_out(self):
        plain = self.engine.ask("plot", spec=spec("violin", genes=["CST3"]))["png"]
        for tune in ({"point_size": "large"}, {"theme": "nonesuch"}, {"bins": 4}, {"points": 3},
                     {"title": "  "}, {"split": "nothing"}, {"y_trans": None}):
            out = self.engine.ask("plot", spec=spec("violin", genes=["CST3"], tune=tune))
            self.assertEqual(out["png"], plain, tune)
        message = self.engine.wait(self.engine.post(
            "plot", spec=spec("violin", genes=["CST3"], tune={"y_from": 900})))
        self.assertIn("ends of the axis", message["error"])

    def test_a_gene_and_a_number_colour_the_cells(self):
        for by in ("CST3", "total_counts", None):
            for ramp in (None, "viridis:viridis", "viridis:magma"):
                out = self.engine.ask("plot", spec=spec("embedding", by=by, ramp=ramp))
                self.assertEqual(len(out["tooltips"][0]["targets"]["x"]), 2638)

    def test_every_palette_of_ggrust_is_offered_and_changes_the_plots(self):
        offered = self.info["palettes"]
        for kind, some in (("groups", {"npg:nrc", "d3:category20", "brewer:Set2", "hue"}),
                           ("numbers", {"viridis:turbo", "brewer:Blues", "brewer:RdBu"})):
            keys = [p["key"] for p in offered[kind]]
            self.assertLessEqual(some, set(keys))
            self.assertEqual(len(keys), len(set(keys)))
            self.assertTrue(all(len(p["colors"]) > 5 for p in offered[kind]))
        # No two draw the same.
        for kind, option, view in (("groups", "palette", "sizes"), ("numbers", "ramp", "dotplot")):
            drawn = {
                self.engine.ask("plot", spec=spec(view, genes=["CST3"], **{option: p["key"]}))["png"]
                for p in offered[kind]
            }
            # But for D3's twenty colours, which begin with its ten.
            self.assertEqual(len(drawn), len(offered[kind]) - (kind == "groups"), kind)
        # Those for groups alone are not offered for numbers.
        numbers = {p["key"] for p in offered["numbers"]}
        self.assertFalse(numbers & {"npg:nrc", "nejm:default", "brewer:Set2", "dusk:distinct"})
        self.assertLessEqual({"dusk:blue", "dusk:diverging"}, numbers)
        # Every plot that has colours to choose takes them.
        for view, option in (
            ("embedding", "palette"), ("violin", "palette"), ("box", "palette"),
            ("ridge", "palette"), ("histogram", "palette"), ("sizes", "palette"),
            ("tracks", "palette"), ("heatmap", "palette"), ("heatmap", "ramp"),
            ("dotplot", "ramp"), ("matrix", "ramp"), ("stacked", "ramp"), ("density", "ramp"),
            ("genes", "ramp"), ("scatter", "ramp"), ("highest", "palette"),
        ):
            key = {"palette": "brewer:Dark2", "ramp": "viridis:plasma"}[option]
            with self.subTest(view=view, option=option):
                plain = self.engine.ask("plot", spec=spec(view, genes=["CST3"]))["png"]
                other = self.engine.ask("plot", spec=spec(view, genes=["CST3"], **{option: key}))
                self.assertNotEqual(plain, other["png"])

    def test_genes_are_hidden_from_plots_and_from_nothing_else(self):
        import anndata
        import numpy as np

        # Those of a kind are suggested as the data have them. A kinase is no ribosomal gene.
        plain = self.engine.ask("plot", spec=spec("highest"))
        kinds = {kind["name"]: kind["genes"] for kind in plain["hiding"][0]["kinds"]}
        self.assertEqual(list(kinds), ["Mitochondrial", "Ribosomal", "MALAT1, NEAT1"])
        self.assertTrue(all(gene.startswith("MT-") for gene in kinds["Mitochondrial"]))
        self.assertLessEqual({"RPS6", "RPL13A", "RPLP0", "RPSA", "RPS4Y1", "RPL36AL"}, set(kinds["Ribosomal"]))
        self.assertFalse({"RPS6KA1", "RPS6KB2", "RPS19BP1", "MRPL20"} & set(kinds["Ribosomal"]))

        # The next in rank take their place, with the shares of all counts that they had.
        hidden = [gene for genes in kinds.values() for gene in genes]
        counts = anndata.read_h5ad(SAMPLE)
        names = counts.var_names.to_numpy()
        shares = 100 * counts.X.toarray() / counts.X.sum(1).A1[:, None]
        order = names[np.argsort(-shares.mean(0), kind="stable")].tolist()
        drawn = self.engine.ask("plot", spec=spec("highest", hidden=hidden))
        told = drawn["hiding"][0]
        kept = [gene for gene in order if gene not in hidden][:20]
        self.assertEqual(told["drawn"], kept)
        self.assertEqual(told["left"], [g for g in order[:order.index(kept[-1])] if g in hidden])
        self.assertEqual(plain["hiding"][0]["drawn"], order[:20])
        self.assertEqual(plain["hiding"][0]["left"], [])
        box = next(layer for layer in drawn["tooltips"] if len(layer["targets"]["x"]) == 20)
        said = {line["label"]: line for line in box["lines"]}
        medians = {float(v) for v in said["Median"]["values"]}
        for median in np.median(shares[:, [names.tolist().index(g) for g in kept]], axis=0):
            self.assertLess(min(abs(v - median) for v in medians), 0.01)

        # Plots of markers go on with the next, and no number of the analysis is another.
        before = self.engine.ask("markers", column="leiden")
        for view in ("markers", "dotplot", "heatmap", "matrix", "stacked", "tracks", "volcano"):
            with self.subTest(view=view):
                first = self.engine.ask("plot", spec=spec(view))
                chosen = first["hiding"][0]["drawn"]
                out = [chosen[0], chosen[-1]]
                then = self.engine.ask("plot", spec=spec(view, hidden=out))
                told = then["hiding"][0]
                self.assertEqual(set(told["left"]), set(out))
                self.assertFalse(set(told["drawn"]) & set(out))
                self.assertLessEqual(set(chosen) - set(out), set(told["drawn"]))
                self.assertGreater(len(set(told["drawn"]) - set(chosen)), 0)
                self.assertNotEqual(first["png"], then["png"])
        self.assertEqual(self.engine.ask("markers", column="leiden"), before)
        # The points of a volcano plot stay where they are, also of genes without a name.
        gene = self.engine.ask("plot", spec=spec("volcano"))["hiding"][0]["drawn"][0]
        layers = [self.engine.ask("plot", spec=spec("volcano", hidden=some))["tooltips"][0]["targets"]
                  for some in ([], [gene])]
        self.assertEqual(*layers)
        # With all that could be named hidden it is drawn without names.
        every = spec("volcano", tune={"logfoldchange_threshold": 8.0, "top_n": 60}, hidden=[])
        while more := self.engine.ask("plot", spec=every)["hiding"][0]["drawn"]:
            every["hidden"] = every["hidden"] + more
        self.assertTrue(every["hidden"])

        # Genes that were chosen are drawn whatever is hidden, and a grid says it for each plot.
        given = spec("dotplot", genes=["CST3", "NKG7"])
        both = self.engine.ask("plot", spec={**given, "hidden": ["CST3"]})
        self.assertEqual(both["png"], self.engine.ask("plot", spec=given)["png"])
        self.assertEqual(both["hiding"], [None])
        grid = self.engine.ask("plot", spec=spec("grid", panels=[
            spec("highest", hidden=["MALAT1"]), spec("embedding")]))
        self.assertEqual(grid["hiding"][0]["left"], ["MALAT1"])
        self.assertIsNone(grid["hiding"][1])

    def test_genes_of_a_mouse_are_hidden_by_their_names(self):
        import anndata

        data = anndata.read_h5ad(SAMPLE)[:300].copy()
        data.var["gene_symbols"] = [
            g.lower() if g.startswith("MT-") else g.capitalize() for g in data.var_names]
        data.var_names = [f"ENSMUSG{i:011}" for i in range(data.n_vars)]
        path = Path(self.folder.name) / "mouse-hidden.h5ad"
        data.write_h5ad(path)
        self.engine.ask("open", data="mh", path=str(path))
        told = self.engine.ask("plot", data="mh", spec=spec("highest"))["hiding"][0]
        kinds = {kind["name"]: kind["genes"] for kind in told["kinds"]}
        self.assertEqual(list(kinds), ["Mitochondrial", "Ribosomal", "Malat1, Neat1"])
        self.assertIn("Rpl13a", kinds["Ribosomal"])
        self.assertEqual(told["drawn"][0], "Malat1")
        told = self.engine.ask("plot", data="mh", spec=spec(
            "highest", hidden=["Malat1", *kinds["Ribosomal"]]))["hiding"][0]
        self.assertEqual(len(told["drawn"]), 20)
        self.assertFalse({"Malat1", *kinds["Ribosomal"]} & set(told["drawn"]))

    def test_the_script_hides_the_same_genes(self):
        folder = Path(self.folder.name) / "hidden"
        folder.mkdir()
        want, head, lines = [], "", []
        for view in ("highest", "markers", "dotplot", "volcano"):
            first = self.engine.ask("plot", spec=spec(view))["hiding"][0]["drawn"]
            of = spec(view, hidden=first[:3])
            want.append(sorted(self.engine.ask("plot", spec=of)["hiding"][0]["drawn"]))
            self.engine.ask("save_script", spec=of, path=str(folder / "one.py"))
            text = (folder / "one.py").read_text()
            # The analysis is the same in each, and is made once. The functions are those of each.
            start = text.index("atlas = cp.scan(")
            at = text.index("# Left out of the plots only")
            self.assertEqual(text.count("def named("), int(view != "volcano"))
            lines.append(text[:start] + ("" if head else text[start:at]) + text[at:])
            head = head or text[start:at]
            lines.append({
                "highest": 'found = plot.props()["data"]["variable"].unique()',
                "volcano": 'found = names_of(plot).props()["data"]["variable"]',
                "dotplot": "found = [g for some in genes.values() for g in some]",
                "markers": 'names = ranking.uns["rank_genes_groups"]["names"]\n'
                           "found = {g for group in names.dtype.names for g in names[group][:10]}",
            }[view] + "\nprint(json.dumps(sorted(found)))")
        (folder / "all.py").write_text("import json\n" + "\n".join(lines))
        run = subprocess.run([sys.executable, "all.py"], cwd=folder, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        got = [json.loads(line) for line in run.stdout.splitlines() if line.startswith("[")]
        # The script has the cells after filtering, where the order of the highest can differ.
        self.assertEqual(got[1:], want[1:])
        self.assertEqual(len(got[0]), 20)
        self.engine.ask("save_script", spec=of, path=str(folder / "one.ipynb"))
        self.assertIn("## Hidden genes", (folder / "one.ipynb").read_text())

    def test_the_highest_expressed_take_any_palette_however_many_they_are(self):
        # This one has fewer colours than there are genes, and refuses more.
        drawn = [self.engine.ask("plot", spec=spec("highest", palette=p, tune={"n": 60}))["png"]
                 for p in ("cellestial", "dusk:distinct", "brewer:Set2")]
        self.assertEqual(len(set(drawn)), 3)

    def test_a_palette_shorter_than_the_groups_is_still_used(self):
        def colors(palette):
            groups = self.engine.ask("groups", column="leiden", palette=palette)["groups"]
            return [g["color"] for g in groups]

        short = colors("brewer:Set2")
        self.assertGreater(len(short), 8)
        self.assertEqual(len(set(short)), len(short))
        self.assertEqual(short[0].lower(), "#66c2a5")

    def test_a_group_is_lit_among_the_rest(self):
        plain = self.engine.ask("plot", spec=spec("embedding"))["png"]
        self.assertNotEqual(plain, self.engine.ask("plot", spec=spec("embedding", lit="2"))["png"])
        self.assertEqual(plain, self.engine.ask("plot", spec=spec("embedding", lit="no"))["png"])
        # In its own colour, whatever the palette, here and in the script.
        script = Path(self.folder.name) / "lit.py"
        for palette in (None, *(p["key"] for p in self.info["palettes"]["groups"])):
            for group in self.engine.ask("groups", column="leiden", palette=palette)["groups"][:4]:
                with self.subTest(palette=palette, group=group["name"]):
                    of = spec("embedding", lit=group["name"], palette=palette)
                    layers = self.engine.ask("plot", spec=of)["tooltips"]
                    drawn = {c.lower() for li in layers for c in li["marker"]["values"]}
                    self.assertIn(group["color"].lower(), drawn)
                    if palette not in (None, "cellestial") and group["name"] == "1":
                        self.engine.ask("save_script", path=str(script), spec=of)
                        said = f"scale_color_manual({ {'1': group['color']} !r})"
                        self.assertIn(said, script.read_text("utf-8"))

    def test_a_lit_group_leaves_every_panel_of_a_split_map(self):
        # Split by the clusters themselves, all panels but one have none of the lit group.
        of = spec("embedding", lit="1", tune={"split": "leiden"})
        names = [g["name"] for g in self.engine.ask("groups", column="leiden")["groups"]]
        picture, script = Path(self.folder.name) / "split.svg", Path(self.folder.name) / "split.py"
        self.engine.ask("save_plot", spec={**of, "path": str(picture)})
        strips = re.findall(r">([^<>]+)</text>", picture.read_text("utf-8"))
        self.assertLessEqual(set(names), set(strips))
        self.engine.ask("save_script", path=str(script), spec=of)
        written = script.read_text("utf-8")
        self.assertLess(written.index("facet_wrap"), written.index("cl.highlight('1', calculate_per_facet=True)"))
        ran = subprocess.run([sys.executable, str(script)], cwd=self.folder.name, capture_output=True, text=True)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.assertNotIn("GgrustWarning", ran.stderr)

    def test_naming_clusters_adds_a_column_and_outlives_the_window(self):
        first = self.engine.ask("groups", column="leiden")["groups"][0]
        # The other tests have the same data.
        self.addCleanup(self.engine.ask, "name", column="leiden", names={})
        named = self.engine.ask("name", column="leiden", names={first["name"]: "T cells"})
        self.assertIn("annotation", [c["name"] for c in named["columns"]])
        groups = {g["name"]: g["cells"] for g in self.engine.ask("groups", column="annotation")["groups"]}
        self.assertEqual(groups["T cells"], first["cells"])
        again = self.engine.ask("open", path=str(SAMPLE))
        self.assertTrue(again["analysed"])
        self.assertEqual(again["cells"], 2638)
        self.assertIn("annotation", [c["name"] for c in again["columns"]])

    def ran(self, ask, script, **of):
        """Saves a script, runs it, and gives the picture it makes, with that of the window."""
        ask("save_script", path=str(script), spec=of)
        size = f"ggrust.ggsize({of['width']}, {of['height']})"
        text = script.read_text("utf-8").replace('cl.save(plot, "plot.png")', f'cl.save(plot + {size}, "plot.svg")')
        script.write_text(text, "utf-8")
        run = subprocess.run([sys.executable, str(script)], cwd=script.parent, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        shown = script.with_name("shown.svg")
        ask("save_plot", spec={**of, "path": str(shown)})
        return script.with_name("plot.svg").read_text("utf-8"), shown.read_text("utf-8")

    def home_of(self, path):
        """Where what is made of a file is kept."""
        stat = path.stat()
        text = f"{path.resolve()}|{stat.st_mtime_ns}|{stat.st_size}"
        return self.cache / hashlib.sha256(text.encode()).hexdigest()[:20]

    def names_of(self, ask, column):
        return [g["name"] for g in ask("groups", column=column)["groups"]]

    def test_the_panels_of_one_plot_keep_its_shape(self):
        def size(view="embedding", **more):
            drawn = self.engine.ask("plot", spec=spec(view, **more))
            return drawn["squeezed"], drawn["width"], drawn["height"]

        genes = ["CST3", "NKG7", "MS4A1"]
        keep = {"keep_shape": True}
        self.assertEqual(size(tune=keep), (None, 700, 500))
        # Each gene is a plot of its own, so the whole has as much less as there are more of them.
        self.assertEqual(size("genes", genes=genes, tune={"ncol": 3}), (True, 700, 500))
        self.assertEqual(size("genes", genes=genes, tune={"ncol": 3, **keep}), (True, 700, 167))
        self.assertEqual(size("violin", by=None, genes=genes, tune={"ncol": 1, **keep}), (True, 233, 500))
        # As many across as down leaves each as it is.
        four = {"genes": [*genes, "CD3D"], "tune": keep}
        self.assertEqual(size("genes", **four), (False, 700, 500))
        # Of one that is split, the panels themselves have the shape it has whole.
        one = self.panel_shapes(700, 500, {})[0]
        for columns in (2, 3, 4):
            tune = {"split": "leiden", "split_ncol": columns}
            there, width, height = size(tune={**tune, **keep})
            self.assertTrue(there)
            self.assertTrue(width == 700 or height == 500, (width, height))
            self.assertLessEqual((width <= 700, height <= 500), (True, True))
            for shape in self.panel_shapes(width, height, tune):
                self.assertAlmostEqual(shape / one, 1, delta=0.03)
            self.assertGreater(abs(self.panel_shapes(700, 500, tune)[0] / one - 1), 0.05)
        # So many beside each other cannot be smaller, and have to stay within the picture.
        _, width, height = size(tune={"split": "leiden", "split_ncol": 9, **keep})
        self.assertEqual(width, 700)
        self.assertTrue(90 < height < 120, height)
        # A size that was set is the one it has.
        self.assertEqual(size(tune={**tune, **keep, "plot_width": 400})[1:], (400, 500))

    def panel_shapes(self, width, height, tune):
        """How wide the panels of the script's plot are to their height, as ggrust draws them."""
        import runpy

        path = Path(self.folder.name) / "panels.py"
        one = spec("embedding", width=width, height=height, tune={**tune, "keep_shape": True})
        self.engine.ask("save_script", path=str(path), spec=one)
        text = path.read_text("utf-8").replace("cl.save(plot", "0 and cl.save(plot")
        path.write_text(text, "utf-8")
        # It writes its analysis to the folder it runs in.
        with contextlib.chdir(self.folder.name):
            boxes = [panel["box"] for panel in runpy.run_path(str(path))["plot"].panels()]
        return [wide / tall for _, _, wide, tall in boxes]

    def test_names_go_beside_those_that_came_with_the_file(self):
        import anndata

        folder = Path(self.folder.name) / "beside"
        folder.mkdir()
        copy, saved = folder / "cells.h5ad", folder / "saved.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="beside")
        ask("open", path=str(copy))
        ask("analyse", params=TUTORIAL)
        self.assertEqual(ask("name", column="leiden", names={"0": "OLD T cells"})["named"], {"leiden": "annotation"})
        ask("save_data", path=str(saved))

        ask("open", path=str(saved))
        named = ask("name", column="leiden", names={"0": "New T cells"})
        self.assertEqual(named["named"], {"leiden": "annotation_2"})
        self.assertEqual(self.names_of(ask, "annotation")[0], "OLD T cells")
        self.assertEqual(self.names_of(ask, "annotation_2")[0], "New T cells")
        # A split goes by the clusters that were named, and back to their names.
        ask("split", column="annotation_2", group="New T cells", resolution=1)
        self.assertIn("New T cells,0", self.names_of(ask, "leiden_split"))
        back = ask("join_again", column="leiden_split", group="New T cells,0")
        self.assertEqual((back["column"], back["chosen"]), ("annotation_2", "New T cells"))
        # Both are saved, and the script makes them.
        script = folder / "again.py"
        self.ran(ask, script, **spec("sizes", group="annotation_2"))
        self.assertIn('"annotation_2": atlas.pull("leiden")', script.read_text("utf-8"))
        ask("save_data", path=str(folder / "twice.h5ad"))
        cells = anndata.read_h5ad(folder / "twice.h5ad").obs
        self.assertEqual((cells["annotation"] == "OLD T cells").to_list(), (cells["leiden"] == "0").to_list())
        self.assertEqual((cells["annotation_2"] == "New T cells").to_list(), (cells["leiden"] == "0").to_list())
        # It outlives the window. The file's own can be given other names like any column.
        self.assertEqual(ask("open", path=str(saved))["named"], {"leiden": "annotation_2"})
        both = ask("name", column="annotation", names={"OLD T cells": "T"})
        self.assertEqual(both["named"], {"leiden": "annotation_2", "annotation": "annotation_annotation"})

    def test_names_of_each_column_are_kept(self):
        import anndata

        folder = Path(self.folder.name) / "each"
        folder.mkdir()
        copy = folder / "cells.h5ad"
        data = anndata.read_h5ad(SAMPLE)
        data.obs["donor"] = ["a", "b"] * (data.n_obs // 2)
        data.write_h5ad(copy)
        ask = functools.partial(self.engine.ask, data="each")
        ask("open", path=str(copy))
        ask("analyse", params=TUTORIAL)
        ask("name", column="leiden", names={"0": "T cells"})
        both = ask("name", column="donor", names={"a": "Anna"})
        self.assertEqual(both["names"], {"leiden": {"0": "T cells"}, "donor": {"a": "Anna"}})
        self.assertEqual(both["named"], {"leiden": "annotation", "donor": "donor_annotation"})
        for asked in (lambda: None, lambda: ask("open", path=str(copy))):
            asked()
            self.assertIn("T cells", self.names_of(ask, "annotation"))
            self.assertEqual(self.names_of(ask, "donor_annotation"), ["Anna", "b"])
        ask("score", name="Cell cycle", genes=[])
        wrong = self.engine.wait(self.engine.post("name", data="each", column="phase", names={"S": "x"}))
        self.assertIn("made of a score", wrong["error"])
        # New clusters take their names away. Those of the other column stay where they were.
        self.assertEqual(ask("cluster", resolution=0.8)["named"], {"donor": "donor_annotation"})
        self.assertEqual(ask("name", column="leiden", names={"0": "B"})["named"], both["named"])
        # An analysis kept by a cellview that had the names of one column.
        for path in self.cache.glob("*/analysis.json"):
            state = json.loads(path.read_text("utf-8"))
            if "donor" in state["names"]:
                path.write_text(json.dumps({**state, "names": {"donor": {"a": "Anna"}}}), "utf-8")
        self.assertEqual(ask("open", path=str(copy))["named"], {"donor": "annotation"})

    def test_going_back_to_the_file_is_undone(self):
        copy = Path(self.folder.name) / "undone.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="undone")
        self.assertFalse(ask("open", path=str(copy))["can_bring_back"])
        ask("analyse", params=TUTORIAL)
        home = self.home_of(copy)
        ask("name", column="leiden", names={"0": "T cells"})
        ask("split", column="annotation", group="T cells", resolution=1)
        ask("score", name="B", genes=["CD79A", "MS4A1"])
        ask("keep_cells", name="Mine", cells=["AAACATACAACCAC-1", "AAACATTGAGCTAC-1"])
        ask("plot", spec=spec("sizes"))
        made = ask("open", path=str(copy))
        clusters = ask("groups", column="leiden_split")["groups"]

        gone = ask("forget")
        self.assertEqual((gone["analysed"], gone["names"], gone["picked"], gone["splits"], gone["scores"],
                          gone["drawn"], gone["cells"]), (False, {}, None, {}, [], [], 2700))
        self.assertTrue(gone["can_bring_back"])
        # It is there at the next start as well, and all of it is as it was.
        self.assertTrue(ask("open", path=str(copy))["can_bring_back"])
        self.assertEqual(ask("bring_back"), made)
        self.assertEqual(ask("groups", column="leiden_split")["groups"], clusters)
        self.assertEqual(ask("open", path=str(copy)), made)

        # What is made of the file in the meantime is not lost to the analysis, nor the other way round.
        ask("forget")
        ask("keep_cells", name="Later", cells=["AAACATACAACCAC-1"])
        back = ask("bring_back")
        self.assertIn("are kept with it", back["notes"][-1])
        self.assertEqual({**back, "notes": back["notes"][:-1]}, made)
        ask("forget")
        self.assertEqual([g["name"] for g in ask("groups", column="selection")["groups"]], ["Later", "other cells"])

        # One analysis is kept of a file, and another takes its place.
        self.assertEqual(len(list(home.glob("analysis-*.cpx"))), 1)
        stopped = self.engine.post("analyse", data="undone", params=TUTORIAL)
        self.engine.post("cancel", data="undone", target=stopped)
        self.assertTrue(self.engine.wait(stopped)["stopped"])
        self.assertTrue(ask("open", path=str(copy))["can_bring_back"])
        self.assertFalse(ask("analyse", params=TUTORIAL)["can_bring_back"])
        self.assertEqual(len(list(home.glob("analysis-*.cpx"))), 1)
        refused = self.engine.wait(self.engine.post("bring_back", data="undone"))
        self.assertIn("no analysis to redo", refused["error"])

    def test_what_was_named_before_the_first_run_is_there_when_it_is_undone(self):
        def change(data):
            data.obs["kind"] = ["ab"[i % 2] for i in range(data.n_obs)]
            data.obs["leiden"] = [str(i % 2) for i in range(data.n_obs)]

        path, info = self.made_of_sample("first", change)
        ask = functools.partial(self.engine.ask, data="first")
        ask("name", column="kind", names={"a": "Anna"})
        ask("name", column="leiden", names={"0": "Mono"})
        before = ask("keep_cells", name="Mine", cells=["AAACATACAACCAC-1"])
        done = ask("analyse", params=info["params"])
        # The clusters are new ones, and all else goes on.
        self.assertEqual(done["names"], {"kind": {"a": "Anna"}, "leiden": {}})
        self.assertEqual(done["picked"], "selection")
        self.assertIn("are kept with it", done["notes"][-1])
        self.assertFalse(done["can_bring_back"])
        ask("name", column="kind", names={"a": "Other"})

        ask("open", path=str(path))
        gone = ask("forget")
        for key in ("names", "named", "picked", "columns", "analysed"):
            self.assertEqual(gone[key], before[key], key)
        self.assertEqual(self.names_of(ask, gone["named"]["kind"]), ["Anna", "b"])
        self.assertEqual(ask("bring_back")["names"]["kind"], {"a": "Other"})
        # Nor do runs from there on lose them.
        ask("forget")
        for resolution in (0.8, 0.6):
            again = ask("analyse", params={**info["params"], "resolution": resolution})
            self.assertEqual(again["names"]["kind"], {"a": "Anna"})
        self.assertEqual(ask("forget")["names"], before["names"])

    def test_a_folder_that_was_written_over_is_read_anew(self):
        import anndata
        import scipy.io
        import scipy.sparse as sparse

        folder = Path(self.folder.name) / "matrix"
        folder.mkdir()
        data = anndata.read_h5ad(SAMPLE)

        def write(cells):
            some = data[:cells]
            with open(folder / "matrix.mtx", "wb") as file:
                scipy.io.mmwrite(file, sparse.coo_matrix(some.X.T).astype(int), field="integer")
            (folder / "barcodes.tsv").write_text("".join(f"{cell}\n" for cell in some.obs_names))
            (folder / "features.tsv").write_text("".join(f"{g}\t{g}\tGene Expression\n" for g in some.var_names))

        ask = functools.partial(self.engine.ask, data="matrix")
        write(300)
        self.assertEqual(ask("open", path=str(folder))["cells"], 300)
        ask("analyse", params=ask("open", path=str(folder))["params"])
        # What else is saved there changes nothing of it.
        (folder / "notes.txt").write_text("mine")
        self.assertTrue(ask("open", path=str(folder))["analysed"])
        # Its script runs twice.
        ask("save_script", spec=spec("embedding"), path=str(folder / "a.py"))
        for _ in range(2):
            run = subprocess.run([sys.executable, "a.py"], cwd=folder, capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stderr)
        write(200)
        again = ask("open", path=str(folder))
        self.assertEqual((again["cells"], again["analysed"]), (200, False))

    def test_a_script_leaves_the_files_of_others_alone(self):
        folder = Path(self.folder.name) / "notes"
        folder.mkdir()
        _, info = self.made_of_sample("notes", lambda data: None)
        ask = functools.partial(self.engine.ask, data="notes")
        ask("analyse", params=info["params"])
        ask("keep_cells", name="Mine", cells=["AAACATACAACCAC-1"])
        (folder / "a-selection.csv").write_text("my notes")
        # Saved again, it writes over its own.
        for _ in range(2):
            ask("save_script", spec=spec("embedding"), path=str(folder / "a.py"))
            self.assertEqual({p.name for p in folder.iterdir()}, {"a.py", "a-selection.csv", "a-selection-2.csv"})
        self.assertEqual((folder / "a-selection.csv").read_text(), "my notes")
        self.assertIn("a-selection-2.csv", (folder / "a.py").read_text())

    def test_a_group_of_one_cell_is_part_of_the_rest(self):
        import polars as pl

        def change(data):
            data.obs["kind"] = ["lone" if i == 0 else "ab"[i % 2] for i in range(data.n_obs)]
            # The same rest, with no group of one cell in it.
            data.obs["whole"] = ["a" if i % 2 == 0 and i else "rest" for i in range(data.n_obs)]

        _, info = self.made_of_sample("lone", change)
        ask = functools.partial(self.engine.ask, data="lone")
        ask("analyse", params=info["params"])
        tables = []
        for group in ("kind", "whole"):
            of = spec("volcano", group=group, chosen="a")
            self.assertIn("png", ask("plot", spec=of))
            path = Path(self.folder.name) / f"{group}.csv"
            ask("save_comparison", spec=of, path=str(path))
            tables.append(pl.read_csv(path))
        self.assertEqual(tables[0]["group"].unique().to_list(), ["a"])
        self.assertTrue(tables[0].equals(tables[1]))
        ask("save_markers", column="kind", path=str(path))
        self.assertEqual(sorted(pl.read_csv(path)["group"].unique()), ["a", "b"])
        refused = self.engine.wait(self.engine.post(
            "plot", data="lone", spec=spec("volcano", group="kind", chosen="lone")))
        self.assertIn("fewer than two cells", refused["error"])

    def test_the_methods_name_the_mitochondrial_genes_of_a_mouse(self):
        def change(data):
            data.var_names = [g.replace("MT-", "mt-") for g in data.var_names]

        _, info = self.made_of_sample("mouse", change)
        ask = functools.partial(self.engine.ask, data="mouse")
        ask("analyse", params={**info["params"], "max_mito": 5})
        self.assertIn("(those whose names start with mt-)", ask("methods")["paragraphs"][0])

    def test_a_file_is_open_in_one_window_at_a_time(self):
        copy = Path(self.folder.name) / "once.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        one = functools.partial(self.engine.ask, data="one")
        one("open", path=str(copy))
        one("analyse", params=TUTORIAL)
        self.assertEqual(one("name", column="leiden", names={"0": "T cells"})["named"], {"leiden": "annotation"})
        # Neither another window nor another cellview takes it from the first.
        other = Engine(self.cache)
        self.addCleanup(other.close)
        for engine in (self.engine, other):
            refused = engine.wait(engine.post("open", data="two", path=str(copy)))
            self.assertIn("once.h5ad is open in another window", refused["error"])
        # Which goes on as if nothing had been, and has its names.
        one("cluster", resolution=0.8)
        one("name", column="leiden", names={"0": "B cells"})
        one("plot", spec=spec("sizes", group="annotation"))

        # Closed in the middle of an analysis, it is waited for, and nothing of it is lost.
        self.engine.post("analyse", data="one", params={**TUTORIAL, "resolution": 0.5})
        self.engine.post("close", data="one")
        waited = self.engine.wait(self.engine.post("open", data="two", path=str(copy)))["ok"]
        self.assertIn("the window that was closed", self.engine.progress[0]["text"])
        self.assertEqual(waited["params"]["resolution"], 0.5)
        self.engine.ask("name", data="two", column="leiden", names={"0": "Mine"})
        # Whoever has it is gone without a word, as when the app is killed.
        self.engine.post("close", data="two")
        self.assertEqual(other.ask("open", data="two", path=str(copy))["names"], {"leiden": {"0": "Mine"}})
        other.process.kill()
        self.assertEqual(self.engine.ask("open", data="one", path=str(copy))["names"], {"leiden": {"0": "Mine"}})
        # Or its window is, in the middle of an analysis.
        self.engine.post("close", data="one")
        left = Engine(self.cache)
        self.addCleanup(left.process.kill)
        left.ask("open", path=str(copy))
        running = left.post("analyse", params=TUTORIAL)
        while json.loads(left.process.stdout.readline()).get("id") != running:
            pass
        left.close()
        self.assertEqual(self.engine.ask("open", data="one", path=str(copy))["names"], {"leiden": {"0": "Mine"}})

    def test_a_file_is_the_same_by_any_of_its_names(self):
        folder = Path(self.folder.name) / "Names"
        folder.mkdir()
        copy, link = folder / "Cells.h5ad", folder / "link.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        link.symlink_to(copy)
        names = [link]
        if (folder / "cells.h5ad").exists():
            names.append(folder / "cells.h5ad")
            # What an earlier cellview kept by such a name is not lost.
            before = self.home_of(folder / "cells.h5ad")
            before.mkdir(parents=True)
            kept = {"store": None, "names": {}, "splits": {}, "picked": {"Mine": ["AAACATACAACCAC-1"]}}
            (before / "analysis.json").write_text(json.dumps(kept), "utf-8")
            self.assertEqual(self.engine.ask("open", data="names", path=str(names[-1]))["picked"], "selection")
            self.assertFalse(before.exists())
        self.engine.ask("open", data="names", path=str(copy))
        for name in names:
            refused = self.engine.wait(self.engine.post("open", data="other", path=str(name)))
            self.assertIn("is open in another window", refused["error"])

    def test_the_script_has_named_groups_in_the_order_and_colours_shown(self):
        folder = Path(self.folder.name) / "order"
        folder.mkdir()
        copy = folder / "cells.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="order")
        ask("open", path=str(copy))
        ask("analyse", params=TUTORIAL)
        # By the alphabet they are in another order, and two clusters are one group.
        ask("name", column="leiden", names={"0": "T cells", "1": "Monocytes", "2": "B cells", "3": "T cells"})
        order = self.names_of(ask, "annotation")
        self.assertEqual(order[:3], ["T cells", "Monocytes", "B cells"])
        for view in ("embedding", "sizes"):
            made, shown = self.ran(ask, folder / f"{view}.py", **spec(view, by="annotation", group="annotation"))
            self.assertIn("T cells", made)
            self.assertEqual(coloured(made, order), coloured(shown, order), view)

    def test_a_script_has_what_is_beyond_the_alphabet(self):
        import anndata

        folder = Path(self.folder.name) / "cells \U0001f9ec"
        folder.mkdir()
        copy = folder / "blood \U0001fa78.h5ad"
        data = anndata.read_h5ad(SAMPLE)
        data.obs["donor \U0001f9d1"] = ["a \U0001f600", "b"] * (data.n_obs // 2)
        data.write_h5ad(copy)
        ask = functools.partial(self.engine.ask, data="beyond")
        ask("open", path=str(copy))
        info = ask("analyse", params=TUTORIAL)
        cells = [line for line in ask("plot", spec=spec("embedding"))["tooltips"][0]["lines"]
                 if line["label"] == "Barcode"][0]["values"][:50]
        ask("keep_cells", name="mine \U0001f44d", cells=cells)
        ask("name", column="leiden", names={"0": "T \U0001f642"})
        named = ask("name", column="donor \U0001f9d1", names={"b": "Bo \U0001f43b"})["named"]
        self.assertTrue(info["analysed"])
        for number, column in enumerate(["annotation", "selection", *named.values()]):
            made, _ = self.ran(ask, folder / f"{number} \U0001f4dc.py", **spec("sizes", group=column))
            self.assertIn(self.names_of(ask, column)[0], made)

    def test_cells_drawn_around_become_a_group(self):
        import numpy as np

        copy = Path(self.folder.name) / "drawn.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        self.engine.ask("open", data="drawn", path=str(copy))
        ask = functools.partial(self.engine.ask, data="drawn")
        ask("analyse", params=TUTORIAL)
        # The points say which cells they are, which the window goes by.
        points = ask("plot", spec=spec("embedding"))["tooltips"][0]["lines"]
        lines = {line["label"]: line for line in points}
        said = {name: [line["values"][i] for i in line["codes"]] for name, line in lines.items()}
        first = [c for c, g in zip(said["Barcode"], said["leiden"], strict=True) if g == "0"]
        size = len(first)
        about = ask("pick", cells=[*first, "no such cell"], column="leiden")
        self.assertEqual(about, {"cells": size, "of": 2638,
                                 "groups": [{"name": "0", "cells": size, "of": size}]})
        kept = ask("keep_cells", name=" Mine ", cells=first)
        self.assertEqual((kept["picked"], kept["kept"]), ("selection", "Mine"))
        groups = {g["name"]: g["cells"] for g in ask("groups", column="selection")["groups"]}
        self.assertEqual(groups, {"Mine": size, "other cells": 2638 - size})
        # A cluster drawn around has the markers of the cluster.
        genes = [ask("markers", column=c)["markers"][0]["genes"] for c in ("leiden", "selection")]
        self.assertEqual(*([gene["gene"] for gene in of] for of in genes))
        # The means are added up in another order, so their last digits differ.
        for name in ("score", "change", "p"):
            np.testing.assert_allclose(*([gene[name] for gene in of] for of in genes), rtol=1e-9)
        # A cell is in one group: the last it was put in.
        self.assertEqual(ask("keep_cells", name="", cells=first[:10])["kept"], "Group 1")
        groups = {g["name"]: g["cells"] for g in ask("groups", column="selection")["groups"]}
        self.assertEqual((groups["Mine"], groups["Group 1"]), (size - 10, 10))
        script = Path(self.folder.name) / "drawn.py"
        ask("save_script", path=str(script), spec=spec("sizes", group="selection"))
        run = subprocess.run([sys.executable, str(script)], cwd=self.folder.name, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        # It outlives the window and another analysis. Names and groups are given up one by one.
        again = self.engine.ask("open", data="drawn", path=str(copy))
        self.assertEqual(again["picked"], "selection")
        self.assertEqual(ask("analyse", params={**TUTORIAL, "n_neighbors": 12})["picked"], "selection")
        ask("name", column="selection", names={"Mine": "T cells"})
        names = [g["name"] for g in ask("groups", column="selection")["groups"]]
        self.assertEqual(names, ["T cells", "Group 1", "other cells"])
        wrong = self.engine.wait(self.engine.post("name", data="drawn", column="selection", names={"other cells": "x"}))
        self.assertIn("other cells", wrong["error"])
        ask("name", column="selection", names={"T cells": ""})
        self.assertIsNone(ask("name", column="selection", names={"Group 1": ""})["picked"])

    def test_cells_are_scored_as_scanpy_scores_them(self):
        import anndata
        import numpy as np

        copy = Path(self.folder.name) / "scored.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="scored")

        def refused(why, name="", genes=()):
            asked = self.engine.post("score", data="scored", name=name, genes=list(genes))
            self.assertRegex(self.engine.wait(asked)["error"], why)

        self.assertFalse(ask("open", path=str(copy))["can_score"])
        refused("Run the analysis", "T cells", ["CD3E"])
        self.assertTrue(ask("analyse", params=TUTORIAL)["can_score"])
        # In small letters, twice, and one that is not there.
        made = ask("score", name=" T cells ", genes=["cd3d", "CD3E", "CD3E", "IL32", "NOSUCH"])
        self.assertEqual(made["scored"], ["T cells"])
        self.assertEqual(made["scores"], [{"name": "T cells", "columns": ["T cells"], "found": 3,
                                           "missing": ["NOSUCH"], "why": None}])
        self.assertIn({"name": "T cells", "kind": "numbers"}, made["columns"])
        made = ask("score", name="Cell cycle", genes=[])
        self.assertEqual(made["scored"], ["S_score", "G2M_score", "phase"])
        self.assertIn({"name": "phase", "kind": "groups", "groups": 3}, made["columns"])
        found = {s["name"]: s["found"] for s in made["scores"]}["Cell cycle"]
        refused("None of these genes", "x", ["NOSUCH"])
        refused("Type the genes", "x")
        refused("colon", "a:b", ["CD3E"])
        refused("a gene called LYZ", "LYZ", ["CD3E"])
        refused("a column called leiden", "leiden", ["CD3E"])
        refused("Choose another", "Cell cycle", ["CD3E"])
        self.assertEqual(ask("score", name="", genes=["LYZ"])["scored"], ["Score 1"])
        self.assertEqual(len(ask("drop_score", name="Score 1")["scores"]), 2)

        # What scanpy makes of the same cells, genes and seed.
        saved = Path(self.folder.name) / "with-scores.h5ad"
        ask("save_data", path=str(saved))
        cells = anndata.read_h5ad(saved).obs
        self.assertEqual(found, SCORED["found"])
        self.assertEqual(cells["phase"].value_counts().to_dict(), SCORED["phase"])
        for column, (mean, spread, some) in SCORED["scores"].items():
            values = cells[column].to_numpy()
            np.testing.assert_allclose([values.mean(), values.std()], [mean, spread], atol=1e-6)
            np.testing.assert_allclose(cells.loc[list(some), column], list(some.values()), atol=1e-5)

        # Every plot takes them, and the script makes them again.
        for view, more in (("embedding", {"by": "T cells"}), ("violin", {"by": "T cells"}),
                           ("sizes", {"group": "phase"})):
            ask("plot", spec=spec(view, **more))
        script = Path(self.folder.name) / "scored.py"
        ask("save_script", path=str(script), spec=spec("embedding", by="T cells"))
        script.write_text(script.read_text("utf-8") + '\natlas.select("T cells", "phase").write_csv("again.csv")\n',
                          "utf-8")
        run = subprocess.run([sys.executable, str(script)], cwd=self.folder.name, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        import polars as pl
        again = pl.read_csv(Path(self.folder.name) / "again.csv")
        np.testing.assert_allclose(again["T cells"], cells["T cells"], atol=1e-6)
        self.assertEqual(again["phase"].to_list(), cells["phase"].to_list())

        # They outlive the window and another analysis, and go with it.
        kept = ask("open", path=str(copy))
        self.assertEqual([s["name"] for s in kept["scores"]], ["T cells", "Cell cycle"])
        other = ask("analyse", params={**TUTORIAL, "min_genes": 500})
        self.assertEqual([len(s["columns"]) for s in other["scores"]], [1, 3])
        bare = ask("forget")
        self.assertEqual((bare["scores"], bare["can_score"]), ([], False))

    def test_cells_are_put_in_order_from_a_group(self):
        import anndata
        import numpy as np
        from scipy.sparse import csr_matrix

        # Cells along a path on which one gene after another rises and falls, and an island.
        made = np.random.default_rng(0)
        time = np.linspace(0, 1, 300)
        means = np.zeros((400, 60))
        for gene in range(30):
            means[:300, gene] = 8 * np.exp(-((time - gene / 30) ** 2) / 0.02)
        means[300:, 40:] = 6
        data = anndata.AnnData(csr_matrix(made.poisson(means).astype("float32")))
        data.obs_names = [f"cell{i}" for i in range(400)]
        data.obs["stage"] = [("early", "middle", "late")[min(i // 100, 2)] if i < 300 else "island"
                             for i in range(400)]
        path = Path(self.folder.name) / "path.h5ad"
        data.write_h5ad(path)
        ask = functools.partial(self.engine.ask, data="path")

        def refused(why, **with_):
            asked = self.engine.post("order_cells", data="path", **with_)
            self.assertRegex(self.engine.wait(asked)["error"], why)

        self.assertIsNone(ask("open", path=str(path))["trajectory"])
        refused("Run the analysis first", column="stage", group="early")
        params = {**TUTORIAL, "min_genes": 1, "min_cells": 1, "max_genes": None, "max_mito": None,
                  "n_components": 20}
        ask("analyse", params=params)
        refused("no group nowhere", column="stage", group="nowhere")
        found = ask("order_cells", column="stage", group="early")
        order = found["trajectory"]
        self.assertEqual([order["column"], order["by"], order["group"], order["apart"]],
                         ["dpt_pseudotime", "stage", "early", 100])
        # The groups are in their true order, each connected to the one before, and the island to none.
        self.assertEqual([g["name"] for g in order["groups"]], ["early", "middle", "late", "island"])
        self.assertEqual([g["after"] for g in order["groups"]], [None, "early", "middle", None])
        self.assertIsNone(order["groups"][-1]["at"])
        self.assertIn({"name": "dpt_pseudotime", "kind": "numbers"}, found["columns"])

        saved = Path(self.folder.name) / "path-saved.h5ad"
        ask("save_data", path=str(saved))
        after = anndata.read_h5ad(saved)
        values = after.obs["dpt_pseudotime"].to_numpy(dtype=float)
        self.assertTrue(np.isnan(values[300:]).all())
        root = int(np.nanargmin(values))
        self.assertEqual(values[root], 0)
        later = np.arange(300) > root
        self.assertGreater(np.corrcoef(values[:300][later], time[later])[0, 1], 0.95)
        # The same as by the formula of Haghverdi et al. 2016, as scanpy has it.
        near = after.obsp["connectivities"].toarray().astype(float)
        near = near / np.outer(near.sum(0), near.sum(0))
        size = np.sqrt(near.sum(0))
        rates, maps = np.linalg.eigh(near / np.outer(size, size))
        rates, maps = rates[::-1][:10], maps[:300, ::-1][:, :10]
        # The path and the island have a steady state each, which says nothing of the way.
        moving = rates < 0.9999
        self.assertEqual(moving.sum(), 8)
        rates, maps = rates[moving], maps[:, moving]
        far = np.sqrt((((maps - maps[root]) * rates / (1 - rates)) ** 2).sum(1))
        np.testing.assert_allclose(values[:300], far / far.max(), atol=1e-4)

        # Plots leave out what has no place, and the script makes the same order.
        ask("plot", spec=spec("embedding", by="dpt_pseudotime", group="stage"))
        ask("plot", spec=spec("violin", by="dpt_pseudotime", group="stage", genes=["0"]))
        script = path.with_name("path.py")
        ask("save_script", path=str(script), spec=spec("embedding", by="dpt_pseudotime"))
        script.write_text(script.read_text("utf-8")
                          + '\natlas.sink_h5ad("path-script.h5ad", overwrite=True)\n', "utf-8")
        run = subprocess.run([sys.executable, str(script)], capture_output=True, text=True,
                             cwd=self.folder.name)
        self.assertEqual(run.returncode, 0, run.stderr)
        again = anndata.read_h5ad(path.with_name("path-script.h5ad")).obs["dpt_pseudotime"]
        np.testing.assert_allclose(again.to_numpy(dtype=float), values, atol=1e-6)

        # It is there when the file is opened again, and on coming back to the analysis.
        self.assertEqual(ask("open", path=str(path))["trajectory"], order)
        self.assertIsNone(ask("forget")["trajectory"])
        self.assertEqual(ask("bring_back")["trajectory"], order)
        # Clusters found anew leave the graph, and so the order, as it was. Another analysis does not.
        self.assertEqual(ask("cluster", resolution=0.3)["trajectory"], order)
        self.assertIsNone(ask("drop_order")["trajectory"])
        ask("order_cells", column="leiden", group="0")
        self.assertIsNone(ask("analyse", params=params)["trajectory"])

    def test_a_tsne_is_added_to_the_analysis(self):
        import anndata
        import numpy as np

        path = self.with_samples("tsne.h5ad", lambda i: "ab"[i % 2])
        ask = functools.partial(self.engine.ask, data="tsne")
        self.assertNotIn("X_tsne", ask("open", path=str(path))["embeddings"])
        self.assertIn("Run the analysis first", self.engine.wait(
            self.engine.post("add_tsne", data="tsne"))["error"])
        ask("analyse", params=TUTORIAL)
        names = ask("name", column="leiden", names={"0": "Kept"})
        done = ask("add_tsne")
        self.assertEqual(done["embeddings"][:3], ["X_umap", "X_tsne", "X_pca"])
        # The rest of the analysis is as it was.
        for key in ("cells", "names", "params", "can_compare"):
            self.assertEqual(done[key], names[key], key)

        # Those near each other among the components are so on the map (trustworthiness, of Venna and
        # Kaski, as scikit-learn has it). Of scikit-learn's own for these cells, which scanpy
        # runs, it is 0.9335.
        saved = Path(self.folder.name) / "tsne-saved.h5ad"
        ask("save_data", path=str(saved))
        after = anndata.read_h5ad(saved)

        def apart(places):
            squares = (places ** 2).sum(1)
            far = squares[:, None] + squares[None] - 2 * places @ places.T
            np.fill_diagonal(far, np.inf)
            return far

        count, near = after.n_obs, 15
        ranks = apart(np.asarray(after.obsm["X_pca"], float)).argsort(1).argsort(1) + 1
        shown = apart(np.asarray(after.obsm["X_tsne"], float)).argsort(1)[:, :near]
        beyond = np.maximum(np.take_along_axis(ranks, shown, 1) - near, 0).sum()
        self.assertGreater(1 - 2 * beyond / (count * near * (2 * count - 3 * near - 1)), 0.93)

        # The methods and the script have it, and the script makes the same.
        self.assertIn("also laid out with t-SNE (van der Maaten and Hinton, 2008) from the components, by "
                      "Euclidean distance and at a perplexity of 30.", " ".join(ask("methods")["paragraphs"]))
        script = path.with_name("tsne.py")
        ask("save_script", path=str(script), spec=spec("embedding", embedding="X_tsne"))
        script.write_text(script.read_text("utf-8")
                          + '\natlas.sink_h5ad("tsne-script.h5ad", overwrite=True)\n', "utf-8")
        run = subprocess.run([sys.executable, str(script)], capture_output=True, text=True,
                             cwd=self.folder.name)
        self.assertEqual(run.returncode, 0, run.stderr)
        again = anndata.read_h5ad(path.with_name("tsne-script.h5ad"))
        np.testing.assert_allclose(again.obsm["X_tsne"], after.obsm["X_tsne"], atol=1e-3)

        # It stays with the analysis, also with other clusters, and is not of another one.
        self.assertIn("X_tsne", ask("open", path=str(path))["embeddings"])
        self.assertNotIn("X_tsne", ask("forget")["embeddings"])
        self.assertIn("X_tsne", ask("bring_back")["embeddings"])
        self.assertIn("X_tsne", ask("cluster", resolution=0.5)["embeddings"])
        self.assertNotIn("X_tsne", ask("analyse", params={"batch": "donor", "metric": "cosine"})["embeddings"])
        # That is of the corrected components.
        ask("add_tsne")
        self.assertIn('.tsne("X_pca_harmony", into="X_tsne", perplexity=30.0, metric="cosine", seed=0)',
                      self.engine.progress[0]["code"])
        self.assertIn("from the corrected components, by cosine distance", " ".join(ask("methods")["paragraphs"]))
        ask("plot", spec=spec("variable"))

    def test_the_variable_genes_are_those_the_analysis_went_by(self):
        import anndata

        copy = Path(self.folder.name) / "variable.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="variable")
        ask("open", path=str(copy))
        self.assertIn("Run the analysis first", self.engine.wait(
            self.engine.post("plot", data="variable", spec=spec("variable")))["error"])
        for flavor in ("seurat", "cell_ranger", "seurat_v3"):
            ask("analyse", params={"flavor": flavor, "n_top_genes": 500})
            plot = ask("plot", spec=spec("variable"))
            layer, = plot["tooltips"]
            genes = next(line for line in layer["lines"] if line["label"] == "Gene")
            saved = copy.with_name("variable-saved.h5ad")
            ask("save_data", path=str(saved))
            table = anndata.read_h5ad(saved).var
            values = "variances_norm" if flavor == "seurat_v3" else "dispersions_norm"
            self.assertEqual(table["highly_variable"].sum(), 500)
            shown = [genes["values"][code] for code in genes["codes"]]
            self.assertEqual(set(shown), set(table.index[table[values].notna()]))
            # The higher in the picture, the more variable, and those chosen are in their colour.
            top = shown[min(range(len(shown)), key=lambda i: layer["targets"]["y"][i])]
            self.assertEqual(top, table[values].idxmax())
            scale = [o for s in plot["options"] for o in s["options"] if o["key"] == "x_trans"]
            self.assertEqual(scale[0]["default"], "log10" if flavor == "seurat_v3" else None)
            self.assertNotEqual(ask("plot", spec=spec("variable", tune={"x_trans": "identity"}))["png"]
                                == plot["png"], flavor == "seurat_v3")

    def test_what_is_active_is_found_and_shown(self):
        import anndata
        import numpy as np
        import polars as pl

        copy = Path(self.folder.name) / "active.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="active")
        table = Path(self.folder.name) / "models" / "collectri-human.csv"
        table.parent.mkdir(exist_ok=True)
        table.unlink(missing_ok=True)

        def refused(why, op="find_active", **with_):
            self.assertRegex(self.engine.wait(self.engine.post(op, data="active", **with_))["error"], why)

        opened = ask("open", path=str(copy))
        self.assertEqual([n["key"] for n in opened["networks"]], ["progeny", "collectri"])
        refused("Run the analysis first", key="collectri", column="leiden")
        ask("analyse", params=TUTORIAL)
        self.assertEqual(ask("find_active", key="collectri", column="leiden"), {"missing": True})
        # Two that switch genes on and off as in the B cells and the monocytes, the second of which
        # is itself in the monocytes, and one with too few genes.
        genes = {"PAX5": {"CD79A": 1, "CD79B": 1, "MS4A1": 1, "HLA-DQA1": 1, "TCL1A": 1, "CD3D": -1},
                 "SPI1": {"LYZ": 1, "S100A9": 1, "S100A8": 1, "CST3": 1, "FCN1": 1, "NOSUCH": 1},
                 "FEW": {"LYZ": 1, "CD3E": 1}}
        rows = [(name, gene, float(w)) for name, those in genes.items() for gene, w in those.items()]
        pl.DataFrame(rows, schema=["source", "target", "weight"], orient="row").write_csv(table)
        found = ask("find_active", key="collectri", column="leiden")
        self.assertEqual((found["found"], found["of"]), (12, 13))
        first = {group: (listed or [{"name": None}])[0]["name"] for group, listed in found["groups"].items()}
        markers = {m["group"]: [g["gene"] for g in m["genes"][:15]]
                   for m in ask("markers", column="leiden")["markers"]}
        b_cells = next(g for g, m in markers.items() if "CD79A" in m)
        monocytes = next(g for g, m in markers.items() if "S100A8" in m)
        self.assertEqual((first[b_cells], first[monocytes]), ("PAX5", "SPI1"))
        self.assertGreater(found["groups"][monocytes][0]["seen"], 0.3)

        made = ask("show_active", key="collectri", name="PAX5")
        self.assertEqual(made["shown"], "collectri_PAX5")
        self.assertIn({"name": "collectri_PAX5", "kind": "numbers"}, made["columns"])
        refused("Too few", op="show_active", key="collectri", name="FEW")
        told = ask("methods")
        self.assertIn("The activity of transcription factors (PAX5) was told in each cell from the genes of CollecTRI "
                      "(Müller-Dott et al., 2023) with a univariate linear model, as in decoupler (Badia-i-Mompel "
                      "et al., 2022).", told["paragraphs"])
        saved = Path(self.folder.name) / "active-saved.h5ad"
        ask("save_data", path=str(saved))
        data = anndata.read_h5ad(saved)
        values = data.obs["collectri_PAX5"].to_numpy(dtype=float)
        # The t-value of the slope of a line through a cell's genes, as decoupler's ulm has it.
        logs = data.X.toarray().astype(float)
        weights = np.array([genes["PAX5"].get(g, 0) for g in data.var_names], float)
        near = np.array([np.corrcoef(cell, weights)[0, 1] for cell in logs])
        wanted = near * np.sqrt((len(weights) - 2) / ((1 - near) * (1 + near)))
        np.testing.assert_allclose(values, wanted, rtol=1e-5)
        inside = (data.obs["leiden"].astype(str) == b_cells).to_numpy()
        by = (values[inside].mean() - values[~inside].mean()) / values.std()
        self.assertAlmostEqual(found["groups"][b_cells][0]["by"], by, places=4)

        # The script has the genes beside it, and makes the same.
        script = copy.with_name("active.py")
        ask("save_script", path=str(script), spec=spec("embedding", by="collectri_PAX5"))
        beside = pl.read_csv(copy.with_name("active-collectri.csv"))
        self.assertEqual(beside["source"].unique().to_list(), ["PAX5"])
        script.write_text(script.read_text("utf-8")
                          + '\natlas.sink_h5ad("active-script.h5ad", overwrite=True)\n', "utf-8")
        run = subprocess.run([sys.executable, str(script)], capture_output=True, text=True,
                             cwd=self.folder.name)
        self.assertEqual(run.returncode, 0, run.stderr)
        again = anndata.read_h5ad(copy.with_name("active-script.h5ad")).obs["collectri_PAX5"]
        np.testing.assert_allclose(again.to_numpy(dtype=float), values, rtol=1e-6)

        # It is there when the file is opened again, unless its table is gone, which is said.
        self.assertEqual(ask("open", path=str(copy))["active"], made["active"])
        table.unlink()
        self.assertRegex(ask("open", path=str(copy))["active"][0]["why"], "table of genes is gone")
        self.assertEqual(ask("drop_active", key="collectri", name="PAX5")["active"], [])
        states = [json.loads(p.read_text()) for p in Path(self.folder.name).rglob("analysis.json")]
        self.assertEqual([s["activity"] for s in states if s.get("activity")], [])

        # No guess is made for a mouse, whose regulators no table is of.
        data = anndata.read_h5ad(SAMPLE)
        data.var_names = [name.capitalize() for name in data.var_names]
        data.layers["log1p"] = data.X.copy()
        data.write_h5ad(copy.with_name("mouse.h5ad"))
        sizes = [n["megabytes"] for n in ask("open", path=str(copy.with_name("mouse.h5ad")))["networks"]]
        self.assertEqual((sizes[0] is None, sizes[1]), (False, None))

    def test_tables_of_genes_are_read_as_they_are_published(self):
        import struct
        from unittest import mock

        import cellview_samples as samples
        import polars as pl

        def text(word):
            return struct.pack(">ii", 0x40009, len(word)) + word.encode()

        def texts(words, flags=0):
            return struct.pack(">ii", 16 | flags, len(words)) + b"".join(map(text, words))

        def numbers(values):
            return struct.pack(">ii", 14, len(values)) + struct.pack(f">{len(values)}d", *values)

        def pair(name, value):
            return struct.pack(">ii", 0x402, 1) + text(name) + value

        end = struct.pack(">i", 254)
        # A table as R saves it, with the pathway as a factor.
        factor = (struct.pack(">iiii", 13 | 0x200, 3, 1, 1) + struct.pack(">i", 2)
                  + pair("levels", texts(["WNT", "p53"])) + end)
        whole = (b"RDX3\nX\n" + struct.pack(">iiii", 3, 0, 0, 5) + b"UTF-8"
                 + pair("model", struct.pack(">ii", 19 | 0x200, 4) + texts(["A", "B", "A"]) + factor
                        + numbers([1.5, -2.0, 3.0]) + numbers([0.01, 0.5, 0.001])
                        + pair("names", texts(["gene", "pathway", "weight", "p.value"])) + end) + end)
        import lzma
        packed = Path(self.folder.name) / "model.rda"
        packed.write_bytes(lzma.compress(whole))
        md5 = hashlib.md5(packed.read_bytes()).hexdigest()
        target = Path(self.folder.name) / "progeny.csv"
        with mock.patch.dict(samples.NETWORKS, progeny=("Pathways", "", {
                "human": (packed.as_uri(), md5, 1), "mouse": (packed.as_uri(), "0" * 32, 1)})):
            samples.fetch_network("progeny", "human", target)
            # The one that is as likely by chance is left out.
            self.assertEqual(pl.read_csv(target).rows(), [("WNT", "A", 1.5), ("p53", "A", 3.0)])
            with self.assertRaisesRegex(samples.Failed, "not the one expected"):
                samples.fetch_network("progeny", "mouse", target)

    def test_a_group_is_split_and_the_others_stay(self):
        import anndata
        import numpy as np

        copy = Path(self.folder.name) / "split.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="split")

        def refused(why, op="split", **with_):
            self.assertRegex(self.engine.wait(self.engine.post(op, data="split", **with_))["error"], why)

        def cells():
            saved = Path(self.folder.name) / "split-saved.h5ad"
            ask("save_data", path=str(saved))
            return anndata.read_h5ad(saved)

        def names(column):
            return [g["name"] for g in ask("groups", column=column)["groups"]]

        ask("open", path=str(copy))
        refused("Run the analysis first", column="leiden", group="0", resolution=0.5)
        ask("analyse", params=TUTORIAL)
        before = cells().obs["leiden"].astype(str)
        first = ask("split", column="leiden", group=SPLIT["group"], resolution=SPLIT["resolution"])
        self.assertEqual([first[k] for k in ("column", "chosen", "lone")], ["leiden_split", "4,0", 0])
        data = cells()
        now = data.obs["leiden_split"].astype(str)
        inside = (before == SPLIT["group"]).to_numpy()
        # Every other cell is where it was, and the clusters are kept.
        self.assertTrue((now[~inside] == before[~inside]).all())
        self.assertTrue((data.obs["leiden"].astype(str) == before).all())
        self.assertTrue(now[inside].str.startswith(SPLIT["group"] + ",").all())

        # On the same graph it is as good a split as scanpy finds, by what Leiden makes the most of.
        graph = data.obsp["connectivities"].tocsr()[inside][:, inside].astype(float)
        degree, total = np.asarray(graph.sum(1)).ravel(), graph.sum()
        quality = 0
        for label in now[inside].unique():
            here = (now[inside] == label).to_numpy()
            quality += graph[here][:, here].sum() / total
            quality -= SPLIT["resolution"] * (degree[here].sum() / total) ** 2
        self.assertEqual(now[inside].value_counts().to_list(), SPLIT["cells"])
        self.assertAlmostEqual(quality, SPLIT["quality"], 5)

        # One of what it made is split again, under the name given to it.
        ask("name", column="leiden_split", names={f"{SPLIT['group']},0": "Mine"})
        self.assertIn("Mine", names("leiden_split"))
        ask("split", column="leiden_split", group="Mine", resolution=1)
        self.assertIn("Mine,0", names("leiden_split"))
        self.assertNotIn("Mine", names("leiden_split"))
        # Names of clusters are followed, and a cluster is split under its name.
        ask("name", column="leiden", names={"0": "Many", "1": "Many"})
        self.assertIn("Many", names("leiden_split"))
        both = ask("split", column="annotation", group="Many", resolution=0.5)
        self.assertEqual(both["column"], "leiden_split")
        self.assertEqual(both["splits"]["leiden_split"]["from"]["Many,0"], "Many")
        self.assertEqual(both["splits"]["leiden_split"]["from"]["Mine,0"], "Mine")

        # Plots, markers and the script take the new groups.
        for view in ("embedding", "dotplot", "sizes"):
            ask("plot", spec=spec(view, by="leiden_split", group="leiden_split"))
        found = [m["group"] for m in ask("markers", column="leiden_split")["markers"]]
        self.assertEqual(sorted(found), sorted(names("leiden_split")))
        script = Path(self.folder.name) / "split.py"
        ask("save_script", path=str(script), spec=spec("embedding", by="leiden_split"))
        script.write_text(script.read_text("utf-8") + '\natlas.select("leiden_split").write_csv("split.csv")\n',
                          "utf-8")
        run = subprocess.run([sys.executable, str(script)], cwd=self.folder.name, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        import polars as pl
        again = pl.read_csv(Path(self.folder.name) / "split.csv", schema_overrides={"leiden_split": pl.String})
        last = cells().obs["leiden_split"].astype(str)
        self.assertEqual(again["leiden_split"].to_list(), last.to_list())

        # It outlives the window.
        kept = ask("open", path=str(copy))
        self.assertIn("leiden_split", kept["splits"])
        self.assertEqual(cells().obs["leiden_split"].astype(str).to_list(), last.to_list())

        # Joining again undoes a split and those of its parts, and no other.
        ask("join_again", column="leiden_split", group="Many,0")
        left = ask("join_again", column="leiden_split", group="Mine,0")
        self.assertIn("Mine", names("leiden_split"))
        self.assertEqual(left["column"], "leiden_split")
        ask("split", column="leiden_split", group="Mine", resolution=1)
        ask("name", column="leiden_split", names={"Mine,0": "Part"})
        other = f"{SPLIT['group']},1"
        gone = ask("join_again", column="leiden_split", group=other)
        # To the clusters under the names they have.
        self.assertEqual([gone[k] for k in ("column", "chosen", "splits")], ["annotation", "4", {}])
        self.assertNotIn("leiden_split", [c["name"] for c in gone["columns"]])

        refused("No smaller groups", column="leiden", group="0", resolution=0.01)
        ask("score", name="Cell cycle", genes=[])
        refused("made of a score", column="phase", group="S", resolution=0.5)
        # New clusters are others, so what was split of the old ones goes with them.
        ask("split", column="leiden", group=SPLIT["group"], resolution=SPLIT["resolution"])
        self.assertEqual(ask("cluster", resolution=0.8)["splits"], {})

        # Where it cannot be made as it was, the file opens without it and says so.
        ask("split", column="leiden", group="0", resolution=1)
        for broken in ({"cells": {"0,0": 1}}, {"steps": [{"groups": ["gone"], "resolution": 1, "made": []}]}):
            for path in self.cache.glob("*/analysis.json"):
                state = json.loads(path.read_text("utf-8"))
                if state["splits"]:
                    state["splits"]["leiden"].update(broken)
                    path.write_text(json.dumps(state), "utf-8")
            again = ask("open", path=str(copy))
            self.assertEqual(again["splits"], {})
            self.assertIn("whole again", " ".join(again["notes"]))
            ask("split", column="leiden", group="0", resolution=1)
        ask("split", column="leiden", group="0", resolution=1)
        self.assertEqual(ask("analyse", params=TUTORIAL)["splits"], {})
        ask("split", column="leiden", group="0", resolution=1)
        self.assertEqual(ask("forget")["splits"], {})

    def test_the_shares_of_samples_are_those_counted(self):
        import cytoplex as cp
        import polars as pl

        plain = self.engine.ask("plot", spec=spec("shares"))
        self.assertIn("which sample a cell is from", plain["refused"])
        # Each donor is in both conditions, and is called by a number. One has more cells.
        atlas = cp.scan(str(SAMPLE))
        ids = atlas.cell_ids()
        size = len(ids)
        more = pl.DataFrame({
            "cell_id": ids, "treated": ["yes" if i % 2 else "no" for i in range(size)],
            "donor": [1 if i < 1000 else 2 + i % 3 for i in range(size)]})
        path = Path(self.folder.name) / "shares.h5ad"
        atlas.join_cells(more, on="cell_id").sink_h5ad(path)
        ask = functools.partial(self.engine.ask, data="donors")
        ask("open", path=str(path))
        ask("analyse", params=TUTORIAL)

        def draw(**tune):
            plot = ask("plot", spec=spec("shares", tune=tune))
            said = []
            for layer in plot["tooltips"]:
                lines = {li["label"]: [li["values"][c] for c in li["codes"]] for li in layer["lines"]}
                said += zip(*(lines[k] for k in ("donor", "leiden", "Cells", "Share of cells (%)")))
            return plot, said

        def counted(*keys):
            table = ask("plot", spec=spec("embedding"))["tooltips"][0]["lines"]
            cells = {li["label"]: [li["values"][c] for c in li["codes"]] for li in table}
            found = pl.DataFrame({"cell_id": cells["Barcode"], "leiden": cells["leiden"]}).join(more, on="cell_id")
            of = dict(found.group_by(pl.concat_str(keys)).len().iter_rows())
            each = found.group_by(*keys, "leiden").len().iter_rows()
            return sorted((str(k[0]), k[-2], str(k[-1]), f"{100 * k[-1] / of[''.join(map(str, k[:-2]))]:.1f}")
                          for k in each)

        plot, said = draw()
        clean = lambda rows: sorted((a, b, c.replace(",", ""), d) for a, b, c, d in rows)  # noqa: E731
        self.assertEqual(clean(said), counted("donor"))
        listed = {o["key"]: o for s in plot["options"] for o in s["options"]}
        self.assertEqual(listed["sample"]["default"], "donor")
        _, said = draw(split="treated")
        self.assertEqual(clean(said), counted("donor", "treated"))
        for option in listed.values():
            if option["key"] not in ("plot_width", "plot_height", "kwargs", "layers"):
                with self.subTest(option=option["key"]):
                    other = ask("plot", spec=spec("shares", tune={option["key"]: self.another(option)}))
                    self.assertNotEqual((other["png"], other["tooltips"]), (plot["png"], plot["tooltips"]))
        other = ask("plot", spec=spec("shares", palette="brewer:Dark2"))
        self.assertNotEqual(other["png"], plot["png"])
        script = Path(self.folder.name) / "shares.py"
        ask("save_script", path=str(script), spec=spec("shares", tune={"split": "treated", "alpha": 0.5}))
        run = subprocess.run([sys.executable, str(script)], cwd=self.folder.name, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)

    def test_conditions_are_compared_by_sample_and_not_by_cell(self):
        import anndata
        import numpy as np
        import polars as pl
        import scipy.sparse as sparse

        # Six samples that differ a little, and 60 genes that three of them have less of.
        data = anndata.read_h5ad(SAMPLE)
        counts, some = sparse.coo_matrix(data.X), np.random.default_rng(0)
        cells, genes = counts.shape
        donor = some.integers(0, 6, cells)
        # Many genes have the same count. Without a stable sort their order, and so the genes
        # chosen, depends on the processor.
        most = np.argsort(-np.asarray(counts.sum(0)).ravel(), kind="stable")[100:1500]
        planted = some.choice(most, 60, replace=False)
        kept = some.uniform(0.75, 1, (6, genes))
        kept[np.ix_(range(3), planted)] *= 0.3
        left = some.binomial(counts.data.astype(int), kept[donor[counts.row], counts.col])
        made = anndata.AnnData(
            sparse.csr_matrix((left.astype("f4"), (counts.row, counts.col)), shape=counts.shape),
            obs=data.obs[[]].copy(), var=data.var[[]].copy())
        made.obs["donor"] = [f"d{i + 1}" for i in donor]
        made.obs["pair"] = [f"p{i % 3 + 1}" for i in donor]
        made.obs["condition"] = np.where(donor < 3, "ctrl", "stim")
        made.obs["kind"] = np.where(some.random(cells) < 0.7, "T", "B")
        path = Path(self.folder.name) / "six.h5ad"
        made.write_h5ad(path)
        ask = functools.partial(self.engine.ask, data="six")
        ask("open", path=str(path))
        ask("analyse", params={"min_genes": 0, "min_cells": 0})

        def of(group="kind", chosen="T", **tune):
            return spec("conditions", group=group, chosen=chosen, tune=tune)

        plot = ask("plot", spec=of())
        self.assertIn("3 against 3 samples", plot["about"])
        self.assertIn("right: higher in stim", plot["about"])
        csv = Path(self.folder.name) / "between.csv"
        # What another DESeq2 finds in the same sums, by itself and with the pairs in its design.
        for tune, usual in REFERENCE:
            ask("save_comparison", spec=of(**tune), path=str(csv))
            table = pl.read_csv(csv)
            called = table.filter(pl.col("adjusted_p_value") < 0.05)
            true = {made.var_names[i] for i in planted}
            self.assertEqual(called.height, usual["called"])
            self.assertGreater(len(true & set(called["gene"])), 50)
            for gene, change, error in usual["genes"]:
                row = table.row(by_predicate=pl.col("gene") == gene, named=True)
                self.assertAlmostEqual(row["log2_fold_change"], change, 3)
                self.assertAlmostEqual(row["log2_fold_change_se"], error, 2)
        paired = ask("plot", spec=of(sample="pair"))
        self.assertIn("3 against 3 samples, paired", paired["about"])
        # Turned over, what was higher is lower.
        ask("save_comparison", spec=of(treated="ctrl", control="stim"), path=str(csv))
        self.assertLess(pl.read_csv(csv)["log2_fold_change"][0], -1)

        listed = {o["key"]: o for s in plot["options"] for o in s["options"]}
        self.assertNotIn("paired", listed)
        for key in ("sample", "logfoldchange_threshold", "top_n", "size", "title"):
            other = ask("plot", spec=of(**{key: self.another(listed[key])}))
            self.assertNotEqual(other.get("png"), plot["png"], key)
        self.assertNotEqual(ask("plot", spec=of(sample="pair", paired=False))["png"], paired["png"])
        # Where there is too little to compare it says so, with what can be changed.
        few = ask("plot", spec=of(least_cells=400))
        self.assertIn("two samples or more", few["refused"])
        self.assertEqual(few["options"][0]["title"], "Comparison")
        none = self.engine.ask("plot", spec=spec("conditions"))
        self.assertIn("which sample a cell is from", none["refused"])
        script = Path(self.folder.name) / "between.py"
        both = {"view": "grid", "width": 900, "height": 500, "scale": 1,
                "panels": [of(), spec("markers", group="kind")]}
        for one in (of(sample="pair"), both):
            ask("save_script", path=str(script), spec=one)
            run = subprocess.run([sys.executable, str(script)], cwd=self.folder.name,
                                 capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stderr)

    def test_an_analysis_stops_when_asked(self):
        copy = Path(self.folder.name) / "other.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        self.engine.ask("open", data="stop", path=str(copy))
        number = self.engine.post("analyse", data="stop", params=TUTORIAL)
        self.engine.process.stdin.write(json.dumps(
            {"id": 0, "op": "cancel", "data": "stop", "target": number}) + "\n")
        self.engine.process.stdin.flush()
        self.assertTrue(self.engine.wait(number).get("stopped"))
        self.assertEqual(self.engine.ask("groups", column="leiden")["groups"][0]["name"], "0")

    def test_more_resolution_gives_more_clusters(self):
        copy = Path(self.folder.name) / "third.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        self.engine.ask("open", data="res", path=str(copy))
        self.engine.ask("analyse", data="res", params=TUTORIAL)
        few = len(self.engine.ask("groups", data="res", column="leiden")["groups"])
        info = self.engine.ask("cluster", data="res", resolution=3.0)
        self.assertEqual(info["params"]["resolution"], 3.0)
        self.assertGreater(len(self.engine.ask("groups", data="res", column="leiden")["groups"]), few)
        self.assertFalse(self.engine.ask("forget", data="res")["analysed"])

    def test_what_is_saved_can_be_read_back(self):
        folder = Path(self.folder.name)
        starts = {"png": b"\x89PNG", "jpg": b"\xff\xd8\xff", "tiff": b"II*\0", "svg": b"<svg", "pdf": b"%PDF",
                  "html": b"<!DOCTYPE html>", "ggrs": b"PK"}
        grid = spec("grid", panels=[spec("embedding"), spec("dotplot")])
        for view, of in (("embedding", spec("embedding")), ("dotplot", spec("dotplot")), ("grid", grid)):
            for kind, start in starts.items():
                saved = folder / f"{view}.{kind}"
                self.engine.ask("save_plot", spec={**of, "path": str(saved)})
                self.assertTrue(saved.read_bytes().startswith(start), saved)
                self.assertGreater(saved.stat().st_size, 1000)
        # The page has all it needs in it, and the plot file is the same plot again.
        self.assertNotRegex((folder / "embedding.html").read_text(), r'(src|href)="https?:')
        from ggrust import ggload
        self.assertEqual(ggload(folder / "embedding.ggrs").to_svg()[:4], "<svg")

    def test_a_plot_is_exported_as_it_was_asked_for(self):
        import re
        import struct
        import zlib

        folder = Path(self.folder.name)
        asked = {"width": 85 / 25.4, "height": 60 / 25.4, "dpi": 300, "quality": 95, "transparent": False}

        def saved(name, of=None, **change):
            path = folder / name
            self.engine.ask("save_plot", spec={**(of or spec("embedding")), "path": str(path)},
                            export={**asked, **change})
            return path

        def size(picture):
            return struct.unpack(">II", picture[16:24])

        def corner(picture):
            # Nothing is before the first pixel, so it is as it is whichever way the row is written.
            pixel = zlib.decompress(b"".join(self.chunks(picture, b"IDAT")))[1:5]
            return pixel if picture[25] == 6 else pixel[:3] + b"\xff"

        # As wide as asked for. The height is that of a plot of 321 by 227 pixels of ggrust.
        png = saved("e.png").read_bytes()
        self.assertEqual(size(png), (1004, 710))
        self.assertEqual(struct.unpack(">II", self.chunks(png, b"pHYs")[0][:8]), (11811, 11811))
        self.assertEqual(size(saved("fine.png", dpi=600).read_bytes()), (2008, 1419))
        jpeg = saved("e.jpg").read_bytes()
        self.assertEqual(struct.unpack(">HH", re.search(rb"\xff[\xc0-\xc2]\0.\x08(....)", jpeg, re.S)[1]),
                         (710, 1004))
        self.assertEqual(struct.unpack(">HH", jpeg[14:18]), (300, 300))
        tiff = saved("e.tiff").read_bytes()
        at = struct.unpack("<I", tiff[4:8])[0]
        count = struct.unpack("<H", tiff[at:at + 2])[0]
        tags = [struct.unpack("<HHII", tiff[at + 2 + 12 * i:at + 14 + 12 * i]) for i in range(count)]
        tags = {tag: value for tag, _, _, value in tags}
        self.assertEqual((tags[256], tags[257]), (1004, 710))
        self.assertRegex(saved("e.svg").read_text()[:200], r'width="3\.34\d*in"')
        small, large = (saved(f"q{q}.jpg", quality=q).stat().st_size for q in (40, 95))
        self.assertLess(small, large)
        # In the corner there is only the background, light or dark, or nothing.
        grid = spec("grid", panels=[spec("embedding"), spec("dotplot")])
        for of in (spec("embedding"), {**spec("embedding"), "dark": True}, grid, {**grid, "dark": True}):
            corners = []
            for clear in (False, True):
                corners.append(corner(saved("c.png", of, transparent=clear).read_bytes()))
                shown = self.engine.ask("preview_export", spec=of, longest=400,
                                        export={**asked, "transparent": clear})
                shown = base64.b64decode(shown["png"])
                self.assertAlmostEqual(max(size(shown)), 400, delta=2)
                self.assertEqual(corner(shown), corners[-1])
            self.assertEqual((corners[0][3], corners[1][3]), (255, 0))
            self.assertEqual(corners[0][0] < 128, bool(of.get("dark")))

    @staticmethod
    def chunks(png: bytes, kind: bytes) -> list[bytes]:
        found, at = [], 8
        while at < len(png):
            size = int.from_bytes(png[at:at + 4], "big")
            if png[at + 4:at + 8] == kind:
                found.append(png[at + 8:at + 8 + size])
            at += 12 + size
        return found

    def steps_told(self):
        """What the last request said it was doing, each thing once."""
        return [text for text, _ in itertools.groupby(m["text"] for m in self.engine.progress)]

    def assert_analysis_told(self, steps):
        """Each step was said, in this order. Cytoplex tells its count every 20 ms, and these two can
        be over before that with so few cells, so they may be missing."""
        told = self.steps_told()
        brief = {"Filtering", "Feature selection"} - set(told)
        self.assertEqual(told, [step for step in steps if step not in brief])

    def test_the_code_of_an_analysis_is_told(self):
        copy = Path(self.folder.name) / "code.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        params = self.engine.ask("open", data="code", path=str(copy))["params"]
        shown = self.engine.ask("passing", data="code", params=params)["code"]
        self.engine.ask("analyse", data="code", params=params)
        ran = [m["code"] for m in self.engine.progress if "code" in m]
        self.assertEqual(ran, [shown])
        # What is done is said by the names of the steps in the panel. How much of it is not, as
        # most of the time is work that Cytoplex does not count.
        self.assert_analysis_told([
            "Checking the cells", "Filtering", "Feature selection", "Dimensionality reduction",
            "Neighbours and UMAP, Clustering", "Saving the result"])
        self.assertFalse([m for m in self.engine.progress if "progress" in m])
        for part in ("n_genes_by_counts\") >= 200", "n_top_genes=2000", "resolution=1.0"):
            self.assertIn(part, shown)
        # The saved script has the very same lines.
        to = Path(self.folder.name) / "code.py"
        self.engine.ask("save_script", data="code", spec=spec("embedding"), path=str(to))
        self.assertIn(shown, to.read_text("utf-8"))
        # Only the clusters are found again where only their resolution changed.
        finer = {**params, "resolution": 1.5}
        shown = self.engine.ask("passing", data="code", params=finer)["code"]
        self.assertEqual(shown, 'plan = atlas.leiden(into="leiden", resolution=1.5, seed=0)')
        self.engine.ask("cluster", data="code", resolution=1.5)
        self.assertEqual([m["code"] for m in self.engine.progress if "code" in m], [shown])
        self.assertEqual(self.steps_told(), ["Clustering", "Saving the result"])
        other = self.engine.ask("passing", data="code", params={**finer, "n_neighbors": 20})
        self.assertIn("n_neighbors=20", other["code"])

    def test_a_zarr_folder_is_the_same_as_its_file(self):
        import anndata
        import numpy as np
        import scipy.sparse as sparse

        data = anndata.read_h5ad(SAMPLE)[:400].copy()
        data.obsm["X_umap"] = np.random.default_rng(0).normal(size=(400, 2))
        data.obs["half"] = np.repeat(["one", "two"], 200)
        # Stored gene by gene, as some are.
        data.X = sparse.csc_matrix(data.X)
        data.layers["spliced"] = data.X.copy()
        folder, file = (Path(self.folder.name) / f"same.{e}" for e in ("zarr", "h5ad"))
        data.write_zarr(folder)
        data.write_h5ad(file)
        a = self.engine.ask("open", data="z", path=str(folder))
        b = self.engine.ask("open", data="h", path=str(file))
        self.assertEqual(a["format"], "Zarr")
        for key in ("cells", "genes", "columns", "embeddings", "layer", "has_counts"):
            self.assertEqual(a[key], b[key], key)
        by = {"by": "half", "group": "half"}
        for view in ("embedding", "dotplot", "quality"):
            self.assertEqual(self.engine.ask("plot", data="z", spec=spec(view, **by))["png"],
                             self.engine.ask("plot", data="h", spec=spec(view, **by))["png"], view)
        # The script of either runs, with the map that is stored in it.
        for one, reads in (("z", "read_zarr"), ("h", "read_h5ad")):
            script = Path(self.folder.name) / f"from_{one}.py"
            self.engine.ask("save_script", data=one, spec=spec("embedding", **by), path=str(script))
            self.assertIn(reads, script.read_text("utf-8"))
            ran = subprocess.run([sys.executable, script.name], cwd=script.parent,
                                 capture_output=True, text=True)
            self.assertEqual(ran.returncode, 0, ran.stderr)

        # What was read is not shown for a folder that was changed inside.
        data[:300].copy().write_zarr(folder)
        self.assertEqual(self.engine.ask("open", data="z", path=str(folder))["cells"], 300)
        # A folder of something else says so.
        other = Path(self.folder.name) / "other"
        other.mkdir()
        self.assertIn("not a folder cellview can read", self.engine.wait(
            self.engine.post("open", data="o", path=str(other)))["error"])

    def test_a_sample_is_fetched_whole_or_not_at_all(self):
        import hashlib
        import http.server
        import threading

        sys.path.insert(0, str(HERE))
        import cellview_samples as samples

        web = Path(self.folder.name) / "web"
        contents = {"one.zarr/.zgroup": b"{}", "one.zarr/X/0.0": b"x" * 200_000, "two.h5": b"two"}
        shas = {}
        for name, data in contents.items():
            (web / name).parent.mkdir(parents=True, exist_ok=True)
            (web / name).write_bytes(data)
            shas[name] = hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()
        (web / "tree").write_text(json.dumps({"truncated": False, "tree": [
            {"type": "tree", "path": "X", "sha": "-"},
            *({"type": "blob", "path": n.split("/", 1)[1], "sha": shas[n], "size": len(d)}
              for n, d in contents.items() if "/" in n)]}))

        class Quiet(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *rest):
                super().__init__(*rest, directory=str(web))

            def log_message(self, *_):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Quiet)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        at = f"http://127.0.0.1:{server.server_port}"
        here = Path(self.folder.name) / "samples"

        def fetch(name, sha, report=lambda *_: None):
            samples.fetch(name, sha, here / name, report, lists=at, files=at)

        said = []
        fetch("one.zarr", "tree", lambda *what: said.append(what))
        fetch("two.h5", shas["two.h5"])
        for name, data in contents.items():
            self.assertEqual((here / name).read_bytes(), data)
        self.assertEqual(said[-1][1], 1)

        def nothing_is_left(name):
            self.assertEqual([p.name for p in here.iterdir() if p.name in (name, ) or
                              p.name.startswith(".part")], [])

        # Not what was tried.
        (here / "two.h5").unlink()
        (web / "two.h5").write_bytes(b"owt")
        with self.assertRaisesRegex(samples.Failed, "not what was expected"):
            fetch("two.h5", shas["two.h5"])
        nothing_is_left("two.h5")

        # Stopped on the way.
        def stop(text, fraction=None):
            if fraction is not None:
                raise KeyboardInterrupt

        with self.assertRaises(KeyboardInterrupt):
            samples.fetch("one.zarr", "tree", here / "again.zarr", stop, lists=at, files=at)
        nothing_is_left("again.zarr")
        # Not there, and nobody there.
        with self.assertRaisesRegex(samples.Failed, "404"):
            fetch("three.h5", "-")
        with self.assertRaisesRegex(samples.Failed, "Check the connection"):
            samples.fetch("two.h5", "-", here / "two.h5", lambda *_: None,
                          files="http://127.0.0.1:1")
        nothing_is_left("two.h5")

    def of_cellxgene(self, home, counts_in_raw=True, velocities=False):
        """A dataset as CELLxGENE has it, made of the sample: genes by Ensembl's IDs, and the counts in .raw
        beside logarithms, or in X alone. With its line in the list, and a server that has it."""
        import anndata
        import numpy as np

        data = anndata.read_h5ad(SAMPLE)
        data.var["feature_name"] = data.var_names.astype(str)
        data.var_names = [f"ENSG{i:011d}" for i in range(data.n_vars)]
        data.X = data.X.astype("float32")
        if counts_in_raw:
            data.raw = data.copy()
            data.X = self.normalised(data.X).log1p().astype("float32")
        if velocities:
            data.obsm["X_umap"] = np.random.default_rng(0).normal(size=(data.n_obs, 2))
            data.obsm["velocity_umap"] = np.ones((data.n_obs, 2))
        version = "0be8ebd5-bb46-4bc7-a998-f24ce59bb28a"
        web = home / "web"
        web.mkdir(parents=True)
        data.write_h5ad(web / f"{version}.h5ad")
        server = Storage((web / f"{version}.h5ad").read_bytes())
        self.addCleanup(server.stop)
        one = {"version": version, "title": "Blood: a/b", "paper": "Doe et al. (2026) Cell", "doi": "10.1/x",
               "collection": "Blood", "page": "https://cellxgene.cziscience.com/collections/c", "tissue": ["blood"],
               "disease": ["normal"], "organism": ["Homo sapiens"], "assay": ["10x 3' v3"], "cells": 2700,
               "size": len(server.data), "url": server.url, "published": "2026-12-18T17:53:45+00:00"}
        room = home / "cellxgene"
        room.mkdir()
        (room / "list.json").write_text(json.dumps([one]))
        return one, room, server

    def test_a_public_dataset_comes_whole_or_not_at_all(self):
        sys.path.insert(0, str(HERE))
        import cellview_public as public

        home = Path(self.folder.name) / "atomic"
        one, room, server = self.of_cellxgene(home)
        version, part = one["version"], room / f".part-{one['version']}"
        coming = part / "source.h5ad.part"

        class Stopped(Exception):
            pass

        def fetch(stop_at=None, lock=lambda file: True, read=None):
            def report(text, fraction=None):
                if stop_at and text.startswith(stop_at):
                    raise Stopped

            return public.download(version, room, read, lock, report)

        def nothing_there(some_is_kept):
            self.assertFalse((room / version).exists())
            state = public.state(room)
            self.assertEqual((state["here"], version in state["parts"]), ({}, some_is_kept))

        # Stopped by the user, then cut off by the server: what came is kept, and only the rest asked for.
        with self.assertRaises(Stopped):
            fetch("Downloading")
        nothing_there(True)
        server.cut_at = 2_000_000
        with self.assertRaisesRegex(public.Failed, "cut off"):
            fetch()
        nothing_there(True)
        had = coming.stat().st_size
        self.assertGreater(had, 0)
        server.cut_at, server.asked = None, []
        with self.assertRaises(Stopped):
            fetch("Checking")
        self.assertEqual(server.asked, [f"bytes={had}-"])
        self.assertEqual(coming.read_bytes(), server.data)
        nothing_there(True)

        # Two files are never joined: with another tag, all of it comes anew.
        os.truncate(coming, 1000)
        coming.write_bytes(b"y" * 1000)
        server.tag, server.asked = '"other"', []
        with self.assertRaises(Stopped):
            fetch("Checking")
        self.assertEqual(server.asked, [None])
        self.assertEqual(coming.read_bytes(), server.data)
        # Also where it changes between the two questions.
        os.truncate(coming, 1000)
        server.tag_of_head, server.tag = server.tag, '"third"'
        with self.assertRaisesRegex(public.Failed, "another file"):
            fetch()
        nothing_there(True)
        server.tag_of_head = None

        # One wrong byte, or another size than the list says, is not taken, and is not gone on with.
        right = server.data
        server.data = right[:-1] + bytes([right[-1] ^ 1])
        with self.assertRaisesRegex(public.Failed, "not what CELLxGENE has"):
            fetch()
        nothing_there(False)
        server.data = right + b"more"
        with self.assertRaisesRegex(public.Failed, "another file"):
            fetch()
        nothing_there(False)
        server.data = right

        # Only one at a time, only where there is room, and gone when it is given up.
        with self.assertRaisesRegex(public.Failed, "another window"):
            fetch(lock=lambda file: False)
        with unittest.mock.patch.object(public, "ROOM", 10**9), self.assertRaisesRegex(public.Failed, "^Needs .* free"):
            fetch()
        with self.assertRaises(Stopped):
            fetch("Checking")
        # A full disk says so.
        full = unittest.mock.patch.object(public, "_made", side_effect=OSError(28, "No space left"))
        with full, self.assertRaisesRegex(public.Failed, "disk is full"):
            fetch()
        nothing_there(True)
        # It was whole, so nothing is asked of the server for the conversion.
        server.asked = []
        with full, self.assertRaises(public.Failed):
            fetch()
        self.assertEqual(server.asked, [])
        public.tidy(room, 60, lambda store: False, lambda file: True)
        nothing_there(True)
        for file in (part, *part.iterdir()):
            os.utime(file, (0, 0))
        public.tidy(room, 60, lambda store: False, lambda file: False)
        nothing_there(True)
        for file in (part, *part.iterdir()):
            os.utime(file, (0, 0))
        public.tidy(room, 60, lambda store: False, lambda file: True)
        self.assertFalse(part.exists())
        server.stop()
        with self.assertRaisesRegex(public.Failed, "Check the connection"):
            fetch()
        public.drop(version, room, lambda file: True)
        self.assertEqual([p.name for p in room.iterdir()], ["list.json"])

    def test_the_list_of_public_datasets(self):
        sys.path.insert(0, str(HERE))
        import cellview_public as public

        room = Path(self.folder.name) / "listed" / "cellxgene"
        web = room.parent / "list"
        web.parent.mkdir()

        def each(version, day, **more):
            return {"dataset_version_id": version, "title": day, "published_at": day, "cell_count": 5,
                    "tissue": [{"label": "lung"}], "collection_doi_label": None, "assets": [
                        {"filetype": "H5AD", "filesize": 9, "url": public.FILES + version}], **more}

        web.write_text(json.dumps([
            each("aaaaaaaa-1", "2025"), each("bbbbbbbb-2", "2026"), each("cccccccc-3", "2024", assets=[]),
            each("dddddddd-4", "2024", assets=[{"filetype": "H5AD", "filesize": 9, "url": "https://else.where/x"}]),
            each("../../../up", "2024")]))
        get = functools.partial(public.refresh, room, lambda *_: None, url=web.as_uri())
        self.assertTrue(get())
        self.assertEqual([one["title"] for one in json.loads((room / "list.json").read_text())], ["2026", "2025"])
        self.assertFalse(get())
        self.assertTrue(get(now=True))
        # The one from before stays where another cannot be had.
        before = (room / "list.json").read_bytes()
        for wrong in ("not a list", "[]"):
            web.write_text(wrong)
            with self.assertRaises(public.Failed):
                get(now=True)
        web.unlink()
        with self.assertRaisesRegex(public.Failed, "cannot be reached"):
            get(now=True)
        self.assertEqual((room / "list.json").read_bytes(), before)
        self.assertEqual([p.name for p in room.iterdir()], ["list.json"])

    def test_the_list_of_public_datasets_is_waited_for(self):
        sys.path.insert(0, str(HERE))
        import cellview_public as public

        room = Path(self.folder.name) / "slow" / "cellxgene"
        server = Storage(json.dumps([
            {"dataset_version_id": "aaaaaaaa-1", "title": "Slow", "published_at": "2026", "assets": [
                {"filetype": "H5AD", "filesize": 9, "url": public.FILES + "a"}]}]).encode())
        self.addCleanup(server.stop)
        said, waiting = [], "Waiting for CELLxGENE to send its list"

        class Stopped(Exception):
            pass

        def stop(text, fraction=None):
            if said.append(text) or len(said) > 1:
                raise Stopped

        # It can take longer than anything else that is asked, and can be given up at any time.
        server.wait = 1.2
        began = time.monotonic()
        with self.assertRaises(Stopped):
            public.refresh(room, stop, url=server.url)
        self.assertLess(time.monotonic() - began, 1)
        self.assertEqual(said, [waiting] * 2)
        said.clear()
        self.assertTrue(public.refresh(room, lambda *told: said.append(told), url=server.url))
        self.assertEqual(said[0], (waiting,))
        self.assertEqual(said[-1], ("Getting the list of datasets", 1))
        with unittest.mock.patch.object(public, "PATIENCE", 0.5):
            with self.assertRaisesRegex(public.Failed, "did not answer within 0.5 seconds"):
                public.refresh(room, lambda *_: None, now=True, url=server.url)
        self.assertEqual([p.name for p in room.iterdir()], ["list.json"])

    def test_a_public_dataset_is_analysed_as_its_h5ad_is(self):
        for counts_in_raw in (True, False):
            home = Path(self.folder.name) / f"public-{counts_in_raw}"
            one, room, server = self.of_cellxgene(home, counts_in_raw)
            engine = Engine(home / "cache")
            self.addCleanup(engine.close)
            self.assertEqual(engine.ask("downloaded", "s")["here"], {})
            path = Path(engine.ask("download", "s", version=one["version"])["path"])
            self.assertEqual(sorted(p.name for p in path.parent.iterdir()), ["Blood- a-b.cpx", "source.json"])
            self.assertEqual([p.name for p in room.iterdir() if p.name.startswith(".")], [])
            self.assertEqual(engine.ask("downloaded", "s")["here"], {one["version"]: str(path)})
            # What is there is not downloaded again.
            server.asked = []
            self.assertEqual(engine.ask("download", "s", version=one["version"])["path"], str(path))
            self.assertEqual(server.asked, [])

            original = home / "original.h5ad"
            original.write_bytes(server.data)
            seen = {}
            for name, file in (("h5ad", original), ("cpx", path)):
                opened = engine.ask("open", name, path=str(file))
                self.assertTrue(opened["has_counts"])
                engine.ask("analyse", name, params=TUTORIAL)
                groups = engine.ask("groups", name, column="leiden")["groups"]
                markers = engine.ask("markers", name, column="leiden")
                seen[name] = (opened["genes_read"], opened["layers"], groups, markers, opened["notes"])
            self.assertEqual(seen["h5ad"], seen["cpx"])
            self.assertEqual(opened["source"], "Doe et al. (2026) Cell, from CELLxGENE")

            told = engine.ask("methods", "cpx")
            self.assertTrue(told["paragraphs"][0].startswith(
                "The data are the dataset “Blood: a/b” of Doe et al. (2026) Cell, downloaded from CELLxGENE Discover"))
            self.assertIn(one["version"], told["paragraphs"][0])
            self.assertEqual(told["references"][0], "Doe et al. (2026) Cell. https://doi.org/10.1/x")
            self.assertEqual(engine.ask("methods", "h5ad")["paragraphs"], told["paragraphs"][1:])

            # The script gets the same file again and comes to the same clusters.
            folder = home / "script"
            folder.mkdir()
            engine.ask("save_script", "cpx", spec=spec("embedding"), path=str(folder / "a.py"))
            text = (folder / "a.py").read_text()
            self.assertNotIn(str(room), text)
            (folder / "a.py").write_text(
                text + '\nprint(atlas.pull("leiden").value_counts()["count"].sort().to_list())\n')
            run = subprocess.run([sys.executable, "a.py"], cwd=folder, capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertEqual(json.loads(run.stdout.splitlines()[-1]), sorted(g["cells"] for g in seen["cpx"][2]))

            # Downloaded anew, it still has its analysis.
            engine.ask("name", "cpx", column="leiden", names={"0": "Kept"})
            engine.post("close", "cpx")
            shutil.rmtree(path.parent)
            engine.ask("download", "s", version=one["version"])
            self.assertEqual(engine.ask("open", "again", path=str(path))["names"], {"leiden": {"0": "Kept"}})

    def test_a_public_dataset_is_known_again_whatever_its_size(self):
        from unittest import mock

        sys.path.insert(0, str(HERE))
        import cellview_engine

        room = Path(self.folder.name) / "known" / "cellxgene"

        def named(folder, size):
            file = room.parent / folder / "Blood.cpx"
            file.parent.mkdir(parents=True, exist_ok=True)
            file.with_name("source.json").write_text("{\"version\": \"v\"}")
            file.write_bytes(b"0" * size)
            os.utime(file, (1, 1))
            with mock.patch.object(cellview_engine, "PUBLIC", room):
                return cellview_engine.fingerprint(file)

        # How long the conversion took is written in it, in more or fewer digits.
        self.assertEqual(named("cellxgene/v", 10), named("cellxgene/v", 11))
        self.assertNotEqual(named("cellxgene/v", 10), named("cellxgene/w", 10))
        # Any other file that changed is another.
        self.assertNotEqual(named("mine/v", 10), named("mine/v", 11))

    def test_a_public_dataset_with_velocities_is_not_converted(self):
        home = Path(self.folder.name) / "public-velocities"
        one, room, _ = self.of_cellxgene(home, velocities=True)
        engine = Engine(home / "cache")
        self.addCleanup(engine.close)
        path = Path(engine.ask("download", "s", version=one["version"])["path"])
        self.assertEqual(path.name, "Blood- a-b.h5ad")
        self.assertIsNotNone(engine.ask("open", "v", path=str(path))["source"])
        maps = engine.ask("analyse", "v", params=TUTORIAL)["embeddings"]
        self.assertFalse([m for m in maps if "velocity" in m])

    def test_a_tissue_is_the_right_way_up(self):
        import re

        import anndata
        import numpy as np

        data = anndata.read_h5ad(SAMPLE)[:200].copy()
        # Counted from the top, as in a picture: the first half of the cells is above.
        places = np.random.default_rng(0).uniform(0, 100, size=(200, 2))
        places[100:, 1] += 400
        data.obs["half"] = np.repeat(["above", "below"], 100)
        data.obsm["spatial"], data.obsm["X_umap"] = places, places
        path = Path(self.folder.name) / "tissue.h5ad"
        data.write_h5ad(path)
        genes = self.engine.ask("open", data="t", path=str(path))["genes"][:2]

        def heights(view, name, **rest):
            """How far down the cells of each half are drawn, by the colour of the half."""
            to = str(Path(self.folder.name) / "tissue.svg")
            self.engine.ask("save_plot", data="t", spec=spec(
                view, embedding=name, by="half", group="half", path=to, **rest))
            found = {}
            for circle in re.findall(r"<circle[^>]*>", Path(to).read_text("utf-8")):
                fill = re.search(r'\bfill="([^"]*)"', circle)
                # Those of the legend have theirs from what they are in.
                if fill:
                    y = float(re.search(r'\bcy="([^"]*)"', circle)[1])
                    found.setdefault(fill[1].lower(), []).append(y)
            colors = [g["color"].lower() for g in self.engine.ask(
                "groups", data="t", column="half")["groups"]]
            self.assertEqual([len(found[c]) for c in colors], [100, 100])
            return [np.mean(found[c]) for c in colors]

        above, below = heights("embedding", "spatial")
        self.assertLess(above, below)
        # Any other map has its second axis go up.
        above, below = heights("embedding", "X_umap")
        self.assertGreater(above, below)

        # The unit is the same both ways, unless that is turned off.
        def ask(view="embedding", **tune):
            return self.engine.ask("plot", data="t", spec=spec(
                view, embedding="spatial", by="half", group="half", genes=genes, tune=tune))

        self.assertNotEqual(ask()["png"], ask(fixed=False)["png"])
        options = {o["key"]: o for s in ask()["options"] for o in s["options"]}
        self.assertTrue(options["fixed"]["default"])
        # The script draws the same, and leaves the key to the colours of a blend as it is.
        for view in ("embedding", "density", "genes", "blend"):
            ask(view)
            script = Path(self.folder.name) / f"tissue_{view}.py"
            self.engine.ask("save_script", data="t", path=str(script), spec=spec(
                view, embedding="spatial", by="half", group="half", genes=genes))
            text = script.read_text("utf-8")
            self.assertIn("scale_y_continuous(trans='reverse')", text)
            self.assertEqual("if i < 3:" in text, view == "blend")
            ran = subprocess.run([sys.executable, script.name], cwd=script.parent,
                                 capture_output=True, text=True)
            self.assertEqual(ran.returncode, 0, ran.stderr)

    def test_a_tissue_is_drawn_over_its_image(self):
        import anndata
        import numpy as np

        data = anndata.read_h5ad(SAMPLE)[:200].copy()
        # Each pixel has its row and its column as its colour, and a cell is at every second of them.
        image = np.zeros((250, 120, 3), dtype=np.uint8)
        image[..., 0], image[..., 1] = np.arange(250)[:, None], np.arange(120)[None]
        places = np.random.default_rng(0).integers((40, 60), (200, 440), size=(200, 2)) * 1.0
        data.obs["half"] = np.repeat(["above", "below"], 100)
        data.obsm["spatial"], data.obsm["X_umap"] = places, places
        section = {"images": {"hires": image}, "scalefactors": {"tissue_hires_scalef": 0.5}}
        data.uns["spatial"] = {"one": section}
        folder = Path(self.folder.name)
        data.write_h5ad(folder / "pictured.h5ad")
        genes = self.engine.ask("open", data="p", path=str(folder / "pictured.h5ad"))["genes"][:2]

        def asked(view="embedding", name="spatial", **rest):
            return spec(view, embedding=name, by="half", group="half", genes=genes, **rest)

        def drawing(**rest):
            to = folder / "pictured.svg"
            self.engine.ask("save_plot", data="p", spec=asked(path=str(to), **rest))
            return to.read_text("utf-8")

        svg = drawing()
        # Under the cells, and only once.
        pictures = [m for m in re.finditer(r"<image[^>]*>", svg)]
        circles = [m for m in re.finditer(r"<circle[^>]*>", svg) if re.search(r'\bfill="', m[0])]
        self.assertEqual((len(pictures), len(circles)), (1, 200))
        self.assertLess(pictures[0].start(), circles[0].start())
        # Each cell lies on its own pixel.
        tag = pictures[0][0]
        pixels = self.pixels(base64.b64decode(re.search(r'base64,([^"]*)"', tag)[1]))
        tall, wide = pixels.shape[:2]
        # It is a square of 1 by 1 that is stretched, and turned over as the axis is.
        across, _, _, down, left, top = map(float, re.search(r'matrix\(([^)]*)\)', tag)[1].split())
        self.assertLess(tall, 250, "the image is not cut to the cells")
        for circle, (x, y) in zip(circles, places):
            at = [float(re.search(rf'\b{side}="([^"]*)"', circle[0])[1]) for side in ("cx", "cy")]
            under = pixels[int((at[1] - top) / down * tall), int((at[0] - left) / across * wide)]
            self.assertLessEqual(abs(int(under[0]) - y / 2), 1)
            self.assertLessEqual(abs(int(under[1]) - x / 2), 1)

        # It is turned off in the panel, which has it only where there is one. A group of a tissue has
        # no one place for its name, so names are not offered, and not written if they are wanted.
        def options(**rest):
            answer = self.engine.ask("plot", data="p", spec=asked(**rest))
            return {o["key"]: o for s in answer["options"] for o in s["options"]}

        self.assertNotIn("<image", drawing(tune={"tissue": False}))
        self.assertNotIn("<image", drawing(name="X_umap"))
        there = options(labels=True)
        self.assertTrue(there["tissue"]["default"])
        self.assertNotIn("names", there)
        self.assertEqual(drawing(labels=True), svg)
        there = options(name="X_umap", labels=True)
        self.assertIn("names", there)
        self.assertNotIn("tissue", there)

        # Every map has it, and so has its script.
        for view, panels in (("embedding", 1), ("density", 1), ("genes", 2), ("blend", 3)):
            self.assertEqual(drawing(view=view).count("<image"), panels, view)
            script = folder / f"pictured_{view}.py"
            self.engine.ask("save_script", data="p", path=str(script), spec=asked(view))
            self.assertIn("tissue_layer(atlas, 'spatial', 'hires')", script.read_text("utf-8"))
            ran = subprocess.run([sys.executable, script.name], cwd=folder, capture_output=True, text=True)
            self.assertEqual(ran.returncode, 0, ran.stderr)
        # An analysis keeps it.
        self.engine.ask("analyse", data="p", params=TUTORIAL)
        self.assertIn("<image", drawing())

        # Of two sections nothing says which of them a cell is from.
        data.uns["spatial"] = {"one": section, "two": section}
        data.write_h5ad(folder / "sections.h5ad")
        self.engine.ask("open", data="p", path=str(folder / "sections.h5ad"))
        self.assertNotIn("<image", drawing())

    def pixels(self, picture):
        """Those of a PNG of 8 bits, by row and column."""
        import numpy as np

        head = b"".join(self.chunks(picture, b"IHDR"))
        wide, tall = (int.from_bytes(head[i:i + 4], "big") for i in (0, 4))
        deep = {2: 3, 6: 4}[head[9]]
        raw = zlib.decompress(b"".join(self.chunks(picture, b"IDAT")))
        rows = np.frombuffer(raw, np.uint8).reshape(tall, 1 + wide * deep)
        out = np.zeros((tall + 1, wide + 1, deep), int)
        for y, (kind, line) in enumerate(((r[0], r[1:].reshape(wide, deep)) for r in rows), 1):
            for x, value in enumerate(line.astype(int), 1):
                left, up, corner = out[y, x - 1], out[y - 1, x], out[y - 1, x - 1]
                far = np.abs([up - corner, left - corner, left + up - 2 * corner])
                nearest = np.where((far[0] <= far[1]) & (far[0] <= far[2]), left,
                                   np.where(far[1] <= far[2], up, corner))
                out[y, x] = (value + [0, left, up, (left + up) // 2, nearest][kind]) % 256
        return out[1:, 1:]

    def test_proteins_are_not_counted_as_genes(self):
        import gzip

        folder = Path(self.folder.name) / "cite"
        folder.mkdir()
        cells, genes = 30, 20
        lines = [f"{g + 1} {c + 1} {(g * c) % 5 + 1}" for c in range(cells) for g in range(genes)]
        lines += [f"{genes + 1} {c + 1} 1000" for c in range(cells)]
        for name, rows in {
            "matrix.mtx.gz": ["%%MatrixMarket matrix coordinate integer general",
                              f"{genes + 1} {cells} {len(lines)}", *lines],
            "barcodes.tsv.gz": [f"cell{c}-1" for c in range(cells)],
            "features.tsv.gz": [*(f"ENSG{g:011d}\tGENE{g}\tGene Expression" for g in range(genes)),
                                "CD3\tCD3_TotalSeqB\tAntibody Capture"],
        }.items():
            with gzip.open(folder / name, "wt", encoding="utf-8") as file:
                file.write("\n".join(rows) + "\n")
        info = self.engine.ask("open", data="c", path=str(folder))
        self.assertEqual(sorted(info["genes"]), sorted(f"GENE{g}" for g in range(genes)))
        self.assertIn("1 other features", info["notes"][0])
        script = Path(self.folder.name) / "cite.py"
        self.engine.ask("save_script", data="c", spec=spec("highest"), path=str(script))
        self.assertIn('feature_col("feature_type") == "Gene Expression"', script.read_text("utf-8"))

    def test_an_analysis_of_log_values_comes_back(self):
        import anndata
        import numpy as np
        import scipy.sparse as sparse

        data = anndata.read_h5ad(SAMPLE)[:400].copy()
        counts = sparse.csr_matrix(data.X, dtype=np.float32)
        share = 1e4 / np.asarray(counts.sum(axis=1)).ravel()
        data.X = (sparse.diags(share.astype(np.float32)) @ counts).tocsr().log1p()
        data.layers.clear()
        path = Path(self.folder.name) / "log.h5ad"
        data.write_h5ad(path)
        self.assertFalse(self.engine.ask("open", data="l", path=str(path))["has_counts"])
        done = self.engine.ask("analyse", data="l", params={})
        self.engine.post("close", data="l")
        again = self.engine.ask("open", data="m", path=str(path))
        self.assertEqual((again["analysed"], again["layer"]), (True, done["layer"]))

    def made_of_sample(self, name, change, cells=600):
        """Opens a file made of the first cells of the sample, after `change` was made to it."""
        import anndata
        import numpy as np
        import scipy.sparse as sparse

        data = anndata.read_h5ad(SAMPLE)[:cells].copy()
        data.X = sparse.csr_matrix(data.X, dtype=np.float32)
        data = change(data) or data
        path = Path(self.folder.name) / f"{name}.h5ad"
        data.write_h5ad(path)
        return path, self.engine.ask("open", data=name, path=str(path))

    @staticmethod
    def normalised(counts, total=1e4):
        import numpy as np
        import scipy.sparse as sparse

        share = total / np.asarray(counts.sum(axis=1)).ravel()
        return (sparse.diags(share.astype(np.float32)) @ counts).tocsr().astype(np.float32)

    def test_a_part_of_the_counts_is_not_taken_for_them(self):
        def velocyto(whole=None):
            def change(data):
                counts = data.X
                for layer, times in (("ambiguous", 1), ("spliced", 3), ("unspliced", 2)):
                    data.layers[layer] = counts * times
                if whole:
                    data.layers[whole] = counts * 6
                data.X = self.normalised(counts).log1p()
            return change

        path, info = self.made_of_sample("velocyto", velocyto())
        self.assertIn("layer spliced is taken for the raw counts", " ".join(info["notes"]))
        code = self.engine.ask("passing", data="velocyto", params={})["code"]
        self.assertIn('.with_default_layer("spliced")', code)
        # All that was counted is better than what was spliced, and a name says it best.
        _, info = self.made_of_sample("loom", velocyto("matrix"))
        self.assertIn("layer matrix is taken for the raw counts", " ".join(info["notes"]))
        _, info = self.made_of_sample("named", velocyto("counts"))
        self.assertEqual(info["notes"], [])
        code = self.engine.ask("passing", data="named", params={})["code"]
        self.assertIn('.with_default_layer("counts")', code)

        def without(data):
            data.layers["unspliced"] = data.X.copy()
            data.X = self.normalised(data.X).log1p()

        _, info = self.made_of_sample("unspliced", without)
        self.assertEqual((info["has_counts"], info["layer"]), (False, "X"))

        # An analysis from before, which took the first by name, is not passed off as one of now.
        self.engine.ask("analyse", data="velocyto", params={})
        self.engine.post("close", data="velocyto")
        again = self.engine.ask("open", data="velocyto2", path=str(path))
        self.assertNotIn("Run it again", " ".join(again["notes"]))
        self.engine.post("close", data="velocyto2")
        for state in self.cache.glob("*/analysis.json"):
            kept = json.loads(state.read_text("utf-8"))
            if kept.get("counts") == "spliced":
                del kept["counts"]
                state.write_text(json.dumps(kept), "utf-8")
        again = self.engine.ask("open", data="velocyto3", path=str(path))
        self.assertIn("started from ambiguous, and would now from spliced", " ".join(again["notes"]))

        # Nor is it told of in the methods, also after a name was given and the file opened again.
        self.engine.ask("name", data="velocyto3", column="leiden", names={"0": "Named"})
        self.engine.post("close", data="velocyto3")
        again = self.engine.ask("open", data="velocyto4", path=str(path))
        self.assertIn("started from ambiguous", " ".join(again["notes"]))
        refused = self.engine.wait(self.engine.post("methods", data="velocyto4"))
        self.assertIn("started from another layer", refused["error"])
        self.engine.ask("analyse", data="velocyto4", params={})
        self.assertIn("paragraphs", self.engine.ask("methods", data="velocyto4"))

    def test_values_that_were_never_logged_are_told_from_logarithms(self):
        import numpy as np

        def of(total, logged, some=False, noise=0.0, dense=False):
            def change(data):
                data.X = self.normalised(data.X, total)
                if logged:
                    data.X = data.X.log1p()
                if noise:
                    data.X.data *= np.random.default_rng(0).uniform(1 - noise, 1 + noise, data.X.nnz)
                if dense:
                    data.X = data.X.toarray()
                # Without those that are high, no value of what was only normalised passes 20.
                low = np.asarray(data.X.max(axis=0).todense()).ravel() < 19 if not dense else slice(None)
                return data[:, low].copy()[:, ::7].copy() if some else None
            return change

        for name, change in {
            "log": of(1e4, True), "log_some": of(1e4, True, some=True), "log_cpm": of(1e6, True),
            "log_median": of(2000, True), "log_dense": of(1e4, True, dense=True),
        }.items():
            with self.subTest(name):
                info = self.made_of_sample(name, change)[1]
                self.assertEqual((info["layer_kind"], info["notes"]), ("log", []))
        for name, change in {
            "shares": of(1, False), "shares_some": of(1, False, some=True),
            "median_some": of(2000, False, some=True),
        }.items():
            with self.subTest(name):
                info = self.made_of_sample(name, change)[1]
                self.assertEqual(info["layer_kind"], "normalized")
                self.assertIn("no logarithms were taken", " ".join(info["notes"]))
        # Changed since, they have no marks of either, and that is said.
        info = self.made_of_sample("unsure", of(1e4, True, some=True, noise=0.2))[1]
        self.assertEqual(info["layer_kind"], "log")
        self.assertIn("X is taken for log-normalised values", " ".join(info["notes"]))

    @classmethod
    def processed(cls, data):
        """As a tutorial leaves it: all genes in .raw, and those that vary, scaled, in X."""
        import numpy as np
        import scipy.sparse as sparse

        data.X = cls.normalised(data.X).log1p()
        data.raw = data
        data = data[:, ::20].copy()
        data.X = data.X.toarray() - data.X.toarray().mean(axis=0)
        data.var["dispersions"] = 1.0
        data.varm["PCs"] = np.ones((data.n_vars, 2), np.float32)
        data.layers["residuals"] = -data.X
        data.obs["louvain"] = [f"c{i % 5}" for i in range(data.n_obs)]
        data.obsm["X_umap"] = np.random.default_rng(0).normal(size=(data.n_obs, 2)).astype(np.float32)
        ring = sparse.diags([1.0, 1.0], [1, -1], shape=(data.n_obs,) * 2).tocsr()
        data.obsp["connectivities"] = data.obsp["distances"] = ring.astype(np.float32)
        return data

    def test_all_genes_of_raw_are_shown_in_place_of_a_scaled_x(self):
        import anndata
        import cytoplex as cp
        import numpy as np

        path, info = self.made_of_sample("processed", self.processed)
        before = hashlib.sha256(path.read_bytes()).hexdigest()
        self.assertEqual((info["layers"], len(info["genes"])), ([{"name": "X", "kind": "log"}], 32738))
        notes = " ".join(info["notes"])
        self.assertIn("All 32,738 genes of .raw are shown, log-normalised values, in place of the 1,637", notes)
        self.assertIn("left out: the layers residuals; the columns of genes dispersions; the loadings PCs", notes)
        self.assertTrue(info["has_graph"])
        self.assertEqual(info["embeddings"], ["X_umap"])
        self.assertIn({"name": "louvain", "kind": "groups", "groups": 5}, info["columns"])
        self.engine.ask("plot", data="processed", spec=spec("embedding", by="CD3D"))
        # Run as a script it comes to the same, and both have the values of the file.
        folder = Path(self.folder.name) / "raw_script"
        folder.mkdir()
        self.engine.ask("analyse", data="processed", params={})
        self.engine.ask("save_data", data="processed", path=str(folder / "window.cpx"))
        self.engine.ask("save_script", data="processed", path=str(folder / "script.py"),
                        spec=spec("embedding", by="CD3D"))
        ran = subprocess.run([sys.executable, "script.py"], cwd=folder, capture_output=True, text=True)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        window, script = (cp.scan(folder / name) for name in ("window.cpx", "processed-analysis.cpx"))
        self.assertEqual(window.pull("leiden").to_list(), script.pull("leiden").to_list())
        raw = anndata.read_h5ad(path).raw.to_adata()
        self.assertEqual(list(window.cell_ids()), list(raw.obs_names))
        for atlas in (window, script):
            self.assertEqual(list(atlas.feature_ids()), list(raw.var_names))
            values = np.vstack([b.toarray() for b in atlas.layer("X").to_batches(n_cells=512)])
            np.testing.assert_array_equal(values, raw.X.toarray())
        self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), before)
        # It is kept for the next time, but not where it was made of X, by a cellview before.
        self.engine.ask("name", data="processed", column="louvain", names={"c1": "T cells"})
        self.engine.ask("name", data="processed", column="leiden", names={"0": "B cells"})
        self.engine.post("close", data="processed")
        again = self.engine.ask("open", data="processed2", path=str(path))
        self.assertTrue(again["analysed"])
        self.assertIn("in place of the 1,637", " ".join(again["notes"]))
        self.engine.post("close", data="processed2")
        [state] = [s for s in self.cache.glob("*/analysis.json") if (s.parent / "raw.h5ad").is_file()
                   and "T cells" in s.read_text("utf-8")]
        kept = json.loads(state.read_text("utf-8"))
        del kept["from_raw"]
        state.write_text(json.dumps(kept), "utf-8")
        for name, said in (("processed3", True), ("processed4", False)):
            old = self.engine.ask("open", data=name, path=str(path))
            self.assertFalse(old["analysed"])
            self.assertEqual("does not fit all genes" in " ".join(old["notes"]), said)
            self.assertEqual(old["names"], {"louvain": {"c1": "T cells"}, "leiden": {}})
            self.engine.post("close", data=name)

    def test_what_raw_holds_is_read_or_said(self):
        import anndata

        path, _ = self.made_of_sample("to_folder", self.processed)
        folder = path.with_suffix(".zarr")
        anndata.read_h5ad(path).write_zarr(folder)
        for _ in range(2):
            info = self.engine.ask("open", data="folder", path=str(folder))
            self.assertIn("All 32,738 genes of .raw are shown", " ".join(info["notes"]))
        script = Path(self.folder.name) / "folder.py"
        self.engine.ask("save_script", data="folder", spec=spec("sizes", group="louvain"), path=str(script))
        ran = subprocess.run([sys.executable, script.name], cwd=script.parent, capture_output=True, text=True)
        self.assertEqual(ran.returncode, 0, ran.stderr)

        # Not where .raw does not serve, and there is nothing to turn to.
        def scaled(data):
            data = self.processed(data)
            data.raw = data
            return data[:, ::2].copy()

        info = self.made_of_sample("scaled", scaled)[1]
        self.assertIn({"name": "X", "kind": "scaled"}, info["layers"])
        self.assertIn("not shown: scaled values of", " ".join(info["notes"]))
        self.assertEqual(info["sides"], [])

        def counted(by_gene):
            def change(data):
                if by_gene:
                    data.X = data.X.tocsc()
                data.raw = data
                data.X = self.normalised(data.X.tocsr()).log1p()
            return change

        # Counts of the same genes are read, and the analysis starts from them.
        path, info = self.made_of_sample("counted", counted(False))
        self.assertTrue(info["has_counts"])
        self.assertEqual(info["layer"], "X")
        self.assertIn("raw counts in .raw are read as well", " ".join(info["notes"]))
        self.made_of_sample("plain", lambda data: None)
        ask = lambda data: self.engine.ask("suggest", data=data)  # noqa: E731
        self.assertEqual(ask("counted"), ask("plain"))
        self.assertEqual(self.engine.ask("analyse", data="counted", params={})["layer"], "log1p")
        script = Path(self.folder.name) / "counted.py"
        self.engine.ask("save_script", data="counted", spec=spec("sizes"), path=str(script))
        self.assertIn('raw_layer="raw"', script.read_text("utf-8"))
        # Cytoplex reads none that is stored gene by gene.
        info = self.made_of_sample("by_gene", counted(True))[1]
        self.assertFalse(info["has_counts"])
        self.assertEqual([(s["kind"], s["shown"]) for s in info["sides"]],
                         [("log-normalised values", True), ("raw counts", False)])

    def test_data_that_were_processed_are_told_by_what_they_have(self):
        import numpy as np
        import scipy.sparse as sparse

        def of(*parts, log=True):
            def change(data):
                some = np.random.default_rng(0).normal(size=(data.n_obs, 2)).astype(np.float32)
                if log:
                    data.X = self.normalised(data.X).log1p()
                for part in parts:
                    if part.startswith(("X_", "spatial")):
                        data.obsm[part] = some
                    elif part == "graph":
                        ring = sparse.diags([1.0, 1.0], [1, -1], shape=(data.n_obs,) * 2).tocsr()
                        data.obsp["connectivities"] = data.obsp["distances"] = ring.astype(np.float32)
                    else:
                        data.obs[part] = ["same" if part == "cell_type_one" else f"c{i % 3}" for i in range(data.n_obs)]
            return change

        for number, (change, said) in enumerate((
            (of("X_pca", "X_umap", "X_tsne", "graph", "leiden", "cell_type_lvl1"),
             ["UMAP", "t-SNE", "PCA", "clusters", "cell types", "neighbours", "log values"]),
            (of("X_umap", "celltype", log=False), ["UMAP", "cell types"]),
            (of("X_pca", "graph"), ["PCA", "neighbours", "log values"]),
            # What was measured, or is of another kind, is no analysis.
            (of(), []), (of("leiden", "graph"), []), (of("X_umap"), []), (of("spatial", "leiden"), []),
            (of("X_umap", "sample", "cluster_size", "cell_type_one"), []),
        )):
            with self.subTest(said=said, number=number):
                name = f"processed_{number}"
                info = self.made_of_sample(name, change, cells=300)[1]
                self.assertEqual(info["processed"], said)
                self.engine.post("close", data=name)
        self.assertEqual(self.opened["processed"], [])

    @classmethod
    def with_counts_in_raw(cls, data):
        """As many keep it: counts of all genes in .raw, and logarithms of some in X."""
        import numpy as np

        data.raw = data
        data.X = cls.normalised(data.X).log1p()
        data = data[:, ::4].copy()
        data.var["dispersions"] = 1.0
        data.obs["louvain"] = [f"c{i % 5}" for i in range(data.n_obs)]
        data.obsm["X_umap"] = np.random.default_rng(0).normal(size=(data.n_obs, 2)).astype(np.float32)
        return data

    def test_raw_is_turned_to_and_has_an_analysis_of_its_own(self):
        import anndata
        import cytoplex as cp
        import numpy as np

        path, info = self.made_of_sample("sides", self.with_counts_in_raw)
        before = hashlib.sha256(path.read_bytes()).hexdigest()
        ask = functools.partial(self.engine.ask, data="sides")

        def shown(info):
            return next(s["key"] for s in info["sides"] if s["shown"])

        def clusters(atlas):
            return dict(zip(atlas.cell_ids().to_list(), atlas.pull("leiden").cast(str).to_list(), strict=True))

        # It opens on X, and only says what else there is.
        self.assertEqual(info["sides"], [
            {"key": "X", "genes": 8185, "kind": "log-normalised values", "shown": True},
            {"key": "raw", "genes": 32738, "kind": "raw counts", "shown": False}])
        self.assertEqual((info["genes_read"], info["has_counts"], info["notes"]), (8185, False, []))
        x = ask("analyse", params={})
        ask("name", column="leiden", names={"0": "Of X"})
        group = ask("groups", column="leiden")["groups"][0]["name"]
        of_x = ask("make_subset", name="X only", column="leiden", groups=[group])["made"]
        folder = Path(self.folder.name) / "sides"
        folder.mkdir()
        ask("save_data", path=str(folder / "x.cpx"))
        ask("save_script", path=str(folder / "x.py"), spec=spec("sizes", group="louvain"))
        self.assertIn("# X of the file is read, and not its .raw of 32,738 genes.", (folder / "x.py").read_text("utf-8"))
        said = "The file has log-normalised values of 8,185 genes in X and raw counts of 32,738 genes in .raw. Those in {} were used."
        self.assertIn(said.format("X"), ask("methods")["paragraphs"])

        # Nothing made of X is there, and the values are those anndata has.
        raw = ask("open", path=str(path), side="raw")
        self.assertEqual((shown(raw), raw["genes_read"], raw["has_counts"]), ("raw", 32738, True))
        self.assertEqual((raw["analysed"], raw["names"], raw["subsets"], raw["drawn"]), (False, {}, [], []))
        self.assertEqual(raw["notes"], ["Only in X: gene columns."])
        self.assertEqual(raw["embeddings"], ["X_umap"])
        ask("save_data", path=str(folder / "opened.cpx"))
        right, atlas = anndata.read_h5ad(path).raw.to_adata(), cp.scan(folder / "opened.cpx")
        self.assertEqual(list(atlas.cell_ids()), list(right.obs_names))
        self.assertEqual(list(atlas.feature_ids()), list(right.var_names))
        values = np.vstack([b.toarray() for b in atlas.layer("counts").to_batches(n_cells=512)])
        np.testing.assert_array_equal(values, right.X.toarray())
        # What comes of it is what comes of that saved as a file, as one was told to do before.
        right.write_h5ad(folder / "right.h5ad")
        self.engine.ask("open", data="right", path=str(folder / "right.h5ad"))
        self.engine.ask("analyse", data="right", params=TUTORIAL)
        self.engine.ask("save_data", data="right", path=str(folder / "right.cpx"))
        done = ask("analyse", params=TUTORIAL)
        ask("name", column="leiden", names={"1": "Of raw"})
        ask("save_data", path=str(folder / "raw.cpx"))
        found = clusters(cp.scan(folder / "raw.cpx"))
        self.assertEqual(found, clusters(cp.scan(folder / "right.cpx")))
        self.assertIn(said.format(".raw"), ask("methods")["paragraphs"])
        ask("save_script", path=str(folder / "s.py"), spec=spec("sizes", group="leiden"))
        self.assertIn(".raw.to_adata()", (folder / "s.py").read_text("utf-8"))
        ran = subprocess.run([sys.executable, "s.py"], cwd=folder, capture_output=True, text=True)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.assertEqual(found, clusters(cp.scan(folder / "sides-analysis.cpx")))
        names, code = self.notebook_of("sides", folder / "n.ipynb")
        self.assertIn(".raw.to_adata()", code[names.index("Opening the data")])
        group = ask("groups", column="leiden")["groups"][0]["name"]
        of_raw = ask("make_subset", name="Raw only", column="leiden", groups=[group])["made"]
        inner = ask("open", path=str(path), side="raw", subset=of_raw)
        self.assertEqual((shown(inner), inner["subset"], inner["genes_read"]), ("raw", of_raw, 32738))

        # One side is as it was left after the other, and the one shown last is opened.
        for side, kept, name, subset in (("X", x, {"0": "Of X"}, "X only"), (None, x, {"0": "Of X"}, "X only"),
                                         ("raw", done, {"1": "Of raw"}, "Raw only"),
                                         (None, done, {"1": "Of raw"}, "Raw only")):
            again = ask("open", path=str(path), side=side)
            self.assertEqual(shown(again), shown(kept))
            self.assertEqual((again["analysed"], again["params"], again["cells"]),
                             (True, kept["params"], kept["cells"]))
            self.assertEqual((again["names"], [s["name"] for s in again["subsets"]]), ({"leiden": name}, [subset]))
        # A subset of X is none of .raw.
        gone = ask("open", path=str(path), side="raw", subset=of_x)
        self.assertEqual((gone["subset"], shown(gone)), (None, "raw"))
        self.assertEqual(ask("open", path=str(path), side="X", subset=of_x)["subset"], of_x)
        # Where .raw cannot be read, X is there as it was.
        [copy] = [p for p in self.cache.glob("*/raw/raw.h5ad") if (p.parent / "subsets" / of_raw).is_dir()]
        copy.write_bytes(b"nothing")
        broken = ask("open", path=str(path), side="raw")
        self.assertEqual((shown(broken), broken["analysed"], broken["names"]), ("X", True, {"leiden": {"0": "Of X"}}))
        self.assertIn("The .raw could not be read. X is shown.", broken["notes"])
        self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), before)

    def test_numbers_that_name_clusters_or_samples_are_groups(self):
        def change(data):
            number = range(data.n_obs)
            data.obs["seurat_clusters"] = [i % 11 for i in number]
            data.obs["RNA_snn_res.0.8"] = [i % 3 for i in number]
            data.obs["donor"] = [i % 4 + 1 for i in number]
            data.obs["donor_age"] = [30 + i % 4 for i in number]
            data.obs["cluster_size"] = [100 + i % 11 for i in number]
            data.obs["n_genes"] = [i % 5 for i in number]
            data.obs["total_counts"] = data.X.sum(axis=1).astype(int).ravel().tolist()[0]

        path, info = self.made_of_sample("numbered", change)
        kinds = {c["name"]: c["kind"] for c in info["columns"]}
        self.assertEqual({n for n, k in kinds.items() if k == "groups"},
                         {"seurat_clusters", "RNA_snn_res.0.8", "donor"})
        self.assertEqual({n for n, k in kinds.items() if k == "numbers"},
                         {"donor_age", "cluster_size", "n_genes", "total_counts"})
        groups = self.engine.ask("groups", data="numbered", column="seurat_clusters")["groups"]
        self.assertEqual([g["name"] for g in groups], [str(i) for i in range(11)])
        self.engine.ask("analyse", data="numbered", params={"batch": "donor"})
        self.engine.ask("name", data="numbered", column="seurat_clusters", names={"10": "B cells"})
        by = spec("embedding", by="seurat_clusters", group="seurat_clusters", labels=True)
        self.engine.ask("plot", data="numbered", spec=by)
        self.engine.ask("markers", data="numbered", column="seurat_clusters")
        self.engine.ask("split", data="numbered", column="seurat_clusters", group="3", resolution=3.0)
        script = Path(self.folder.name) / "numbered.py"
        self.engine.ask("save_script", data="numbered", spec=by, path=str(script))
        ran = subprocess.run([sys.executable, script.name], cwd=script.parent, capture_output=True, text=True)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.engine.post("close", data="numbered")
        again = self.engine.ask("open", data="numbered2", path=str(path))
        self.assertIn({"name": "seurat_clusters", "kind": "groups", "groups": 11}, again["columns"])

    def test_many_samples_can_be_batches(self):
        def change(data):
            number = range(data.n_obs)
            data.obs["sample"] = [f"s{i % 150}" for i in number]
            data.obs["donor"] = [i % 120 for i in number]
            data.obs["barcode"] = [f"b{i // 2}" for i in number]

        info = self.made_of_sample("many", change, cells=2700)[1]
        self.assertEqual(info["batches"], ["sample", "donor"])
        self.assertEqual({c["kind"] for c in info["columns"]}, {"text"})
        done = self.engine.ask("analyse", data="many", params={"batch": "sample"})
        self.assertIn("X_pca_harmony", done["embeddings"])

    def test_what_says_something_of_a_cell_is_no_sample(self):
        def change(data):
            number = range(data.n_obs)
            for name in ("clusters_coarse", "cell_type", "seuratClusters", "phase", "majority_voting", "layer"):
                data.obs[name] = [f"{name} {i % 3}" for i in number]

        info = self.made_of_sample("one", change)[1]
        self.assertEqual(info["batches"], [])
        # Those left are taken: samples by any name, and one that has the word for both in it.
        def more(data):
            change(data)
            for name in ("Patient", "GSM", "label", "sample_cluster", "disease_phase"):
                data.obs[name] = [f"{name} {i % 2}" for i in range(data.n_obs)]

        info = self.made_of_sample("more", more)[1]
        self.assertEqual(info["batches"], ["Patient", "GSM", "label", "sample_cluster", "disease_phase"])

    def with_samples(self, name, of):
        """The sample with a column that says where each cell is from."""
        import anndata

        data = anndata.read_h5ad(SAMPLE)
        data.obs["donor"] = [of(i) for i in range(data.n_obs)]
        data.obs["same"] = "one"
        path = Path(self.folder.name) / name
        data.write_h5ad(path)
        return path

    def test_doublets_are_marked_or_removed(self):
        copy = Path(self.folder.name) / "doublets.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        opened = self.engine.ask("open", data="dbl", path=str(copy))
        self.assertEqual((opened["doublets"], opened["batches"]), (None, []))
        # scanpy 1.12 calls 43 to 45 of these cells, or 32, by the seed.
        marked = self.engine.ask("analyse", data="dbl", params={"doublets": 5})
        self.assert_analysis_told([
            "Checking the cells", "Doublet detection", "Filtering", "Feature selection",
            "Dimensionality reduction", "Neighbours and UMAP, Clustering", "Saving the result"])
        self.assertEqual(marked["cells"], 2700)
        self.assertTrue(30 <= marked["doublets"] <= 50, marked["doublets"])
        self.assertIn("predicted_doublet", [c["name"] for c in marked["columns"]])
        self.assertEqual(self.engine.ask("plot", data="dbl", spec=spec(
            "embedding", by="predicted_doublet"))["width"], 700)
        params = {"doublets": 5, "remove_doublets": True}
        removed = self.engine.ask("analyse", data="dbl", params=params)
        self.assertEqual(removed["doublets"], marked["doublets"])
        self.assertEqual(removed["cells"], 2700 - marked["doublets"])
        # It is known again when the file is opened the next time, and is in the script.
        self.engine.post("close", data="dbl")
        again = self.engine.ask("open", data="dbl2", path=str(copy))
        self.assertEqual(again["doublets"], marked["doublets"])
        to = Path(self.folder.name) / "doublets.py"
        self.engine.ask("save_script", data="dbl2", spec=spec("embedding"), path=str(to))
        self.assertIn('.scrublet(layer="counts", expected_doublet_rate=0.05, seed=0)',
                      to.read_text("utf-8"))

    def test_doublets_are_looked_for_within_samples(self):
        import cytoplex as cp

        path = self.with_samples("donors.h5ad", lambda i: "ab"[i % 2])
        self.assertEqual(self.engine.ask("open", data="don", path=str(path))["batches"], ["donor"])
        params = {"doublets": 5, "doublet_batch": "donor", "min_genes": None, "min_cells": None}
        found = self.engine.ask("analyse", data="don", params=params)["doublets"]
        alone = cp.scan(path).scrublet(
            layer="counts", batch_key="donor", expected_doublet_rate=0.05, seed=0)
        self.assertEqual(found, alone.pull("predicted_doublet").sum())

    def test_an_analysis_says_what_it_took(self):
        copy = Path(self.folder.name) / "cost.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="cost")
        self.assertIsNone(ask("open", path=str(copy))["cost"])
        start = time.monotonic()
        cost = ask("analyse", params=TUTORIAL)["cost"]
        took = time.monotonic() - start
        # The answer takes a moment more, to say what there is now.
        self.assertTrue(took / 4 < cost["seconds"] <= took, (cost, took))
        if sys.platform != "win32":
            # Python with Cytoplex alone has more than the one, and these data need less than the other.
            self.assertTrue(1e8 < cost["memory"] < 8e9, cost)
        # It is of the run of all the steps, and there again with the file.
        self.assertEqual(ask("cluster", resolution=0.4)["cost"], cost)
        self.assertEqual(ask("open", path=str(copy))["cost"], cost)
        self.assertIsNone(ask("forget")["cost"])
        self.assertEqual(ask("bring_back")["cost"], cost)

    def test_the_peak_of_memory_is_the_one_since_it_was_asked_for(self):
        import cellview_engine

        if sys.platform == "win32":
            self.assertIsNone(cellview_engine.peak_memory()())
            return
        # In a process of its own, as this one can still have the memory of the tests before.
        # The engine keeps the output for its answers, so that is taken before.
        code = ("import os, sys; out = os.fdopen(os.dup(1), 'w'); sys.path.insert(0, sys.argv.pop()); import cellview_engine, numpy as np;"
                "peak = cellview_engine.peak_memory(); before = peak(); held = np.ones(50_000_000);"
                "print(peak() - before, file=out); del held; print(peak() - before, file=out)")
        run = subprocess.run([sys.executable, "-c", code, str(Path(cellview_engine.__file__).parent)],
                             capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        held, after = map(int, run.stdout.split())
        self.assertAlmostEqual(held, 4e8, delta=5e7)
        self.assertGreater(after, 3e8)

    def test_a_run_is_compared_with_the_one_before(self):
        import cytoplex as cp
        import polars as pl
        from itertools import permutations

        copy = Path(self.folder.name) / "runs.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="runs")

        def refused():
            return self.engine.wait(self.engine.post("compare", data="runs"))["error"]

        ask("open", path=str(copy))
        self.assertIn("no run before", refused())
        ask("analyse", params={**TUTORIAL, "resolution": 0.3})
        ask("name", column="leiden", names={"0": "T cells"})
        ask("score", name="B", genes=["CD79A", "MS4A1"])
        first = ask("open", path=str(copy))
        self.assertFalse(first["can_compare"])
        self.assertIn("no run before", refused())
        home = self.home_of(copy)
        old = cp.scan(next(iter(home.glob("analysis-*.cpx"))))
        old = pl.DataFrame({"cell": old.cell_ids(), "was": old.pull("leiden").cast(pl.String)})

        # Other cells, genes and neighbours, and so other clusters.
        params = {**TUTORIAL, "resolution": 0.3, "max_genes": 2000, "n_top_genes": 1000, "metric": "cosine"}
        second = ask("analyse", params=params)
        self.assertTrue(second["can_compare"])
        found = ask("compare")
        self.assertEqual(found["settings"], [
            {"name": "Most genes in a cell", "now": "2,000", "before": "2,499"},
            {"name": "Variable genes", "now": "1,000, by Seurat", "before": "2,000, by Seurat"},
            {"name": "Neighbours", "now": "15, cosine", "before": "15, euclidean"},
        ])
        store = max(home.glob("analysis-*.cpx"), key=lambda p: p.name)
        new = cp.scan(store)
        new = pl.DataFrame({"cell": new.cell_ids(), "of": new.pull("leiden").cast(pl.String)})
        both = new.join(old, on="cell")
        self.assertEqual((found["both"], sum(c["cells"] for c in found["now"]["clusters"]),
                          sum(c["cells"] for c in found["before"]["clusters"])),
                         (both.height, new.height, old.height))
        self.assertLess(both.height, old.height)
        # Every way to match the clusters is tried: in none do more cells keep theirs.
        counts = {(of, was): n for of, was, n in both.group_by("of", "was").len().iter_rows()}
        few, many = sorted((sorted(new["of"].unique()), sorted(old["was"].unique())), key=len)
        turned = few != sorted(new["of"].unique())
        best = max(sum(counts.get((b, a) if turned else (a, b), 0) for a, b in zip(few, way, strict=True))
                   for way in permutations(many, len(few)))
        self.assertEqual(found["moved"], both.height - best)
        self.assertGreater(found["moved"], 0)
        match = {c["name"]: c["match"] for c in found["came"]}
        self.assertEqual(sum(counts.get(pair, 0) for pair in match.items()), best)
        for came in found["came"]:
            self.assertEqual(dict(map(tuple, came["from"])),
                             {was: n for (of, was), n in counts.items() if of == came["name"]})
        # Matched clusters have one colour, and the names are those of each run.
        color = [{c["name"]: c["color"] for c in found[run]["clusters"]} for run in ("now", "before")]
        for of, was in match.items():
            if was is not None:
                self.assertEqual(color[0][of], color[1][was])
        self.assertEqual([c["called"] for c in found["before"]["clusters"]][:2], ["T cells", None])
        self.assertIsNone(found["now"]["clusters"][0]["called"])
        # The cells that changed, and those only one run has, are drawn as such.
        for run in ("now", "before"):
            clusters = len(found[run]["clusters"])
            self.assertIn(clusters, found[run]["of"])
            self.assertEqual(clusters + 1 in found[run]["of"], run == "before")
            self.assertLessEqual(found[run]["of"].count(clusters), found["moved"])

        # The two change places, each with what was made of it, also after the next start.
        self.assertEqual(ask("use_before"), {**first, "can_compare": True})
        self.assertEqual(ask("open", path=str(copy)), {**first, "can_compare": True})
        back = ask("compare")
        self.assertEqual((back["moved"], back["both"]), (found["moved"], found["both"]))
        self.assertEqual([s["now"] for s in back["settings"]], [s["before"] for s in found["settings"]])
        self.assertEqual(ask("use_before"), second)

        # The same again does not push out the one before, and going back to the file keeps both.
        ask("analyse", params=params)
        self.assertEqual(ask("compare")["settings"], found["settings"])
        self.assertFalse(ask("forget")["can_compare"])
        self.assertIn("no run before", refused())
        self.assertEqual(len(list(home.glob("analysis-*.cpx"))), 2)
        self.assertTrue(ask("bring_back")["can_compare"])
        # One that was put away is the one before, once another is run.
        ask("forget")
        self.assertFalse(ask("analyse", params=TUTORIAL)["can_bring_back"])
        self.assertEqual(ask("compare")["settings"][0], {
            "name": "Most genes in a cell", "now": "2,499", "before": "2,000"})
        # Only the resolution was changed.
        ask("cluster", resolution=0.4)
        found = ask("compare")
        self.assertEqual(found["settings"], [{"name": "Cluster resolution", "now": "0.4", "before": "1.0"}])
        self.assertEqual(len(list(home.glob("analysis-*.cpx"))), 2)
        self.assertFalse(ask("drop_before")["can_compare"])
        self.assertEqual(len(list(home.glob("analysis-*.cpx"))), 1)

    def test_a_subset_is_analysed_as_a_file_of_its_cells_would_be(self):
        import anndata
        import cytoplex as cp

        folder = Path(self.folder.name) / "subset"
        folder.mkdir()
        path = folder / "cells.h5ad"
        path.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="subset")
        ask("open", path=str(path))
        whole = ask("analyse", params={**TUTORIAL, "n_top_genes": 1500})
        self.assertEqual((whole["subset"], whole["subsets"]), (None, []))
        sizes = {g["name"]: g["cells"] for g in ask("groups", column="leiden")["groups"]}
        two = [g for g, _ in sorted(sizes.items(), key=lambda one: -one[1])[:2]]

        def refused(**rest):
            return self.engine.wait(self.engine.post("make_subset", data="subset", name="", **rest))["error"]

        self.assertIn("at least 10 cells", refused(column="leiden", groups=["none"]))
        self.assertIn("all the cells", refused(column="leiden", groups=list(sizes)))
        self.assertIn("all of one leiden", refused(column="leiden", groups=two[:1], batch="leiden"))
        made = ask("make_subset", name=" ", column="leiden", groups=two)
        self.assertEqual([(s["name"], s["depth"], s["cells"]) for s in made["subsets"]],
                         [(", ".join(two), 1, sizes[two[0]] + sizes[two[1]])])
        first = made["made"]
        opened = ask("open", path=str(path), subset=first)
        cells = sizes[two[0]] + sizes[two[1]]
        self.assertEqual((opened["cells"], opened["cells_read"], opened["cells_in_file"], opened["analysed"]),
                         (cells, cells, 2700, False))
        # As before, but for the cutoffs, which these cells have passed.
        params = opened["params"]
        self.assertEqual((params["min_genes"], params["max_mito"], params["n_top_genes"]), (None, None, 1500))
        done = ask("analyse", params=params)

        # A file with only these cells has the same come of it.
        names = next(self.cache.glob(f"*/subsets/{first}/cells.csv")).read_text().split()[1:]
        alone = folder / "alone.h5ad"
        anndata.read_h5ad(path)[names].copy().write_h5ad(alone)
        self.engine.ask("open", data="alone", path=str(alone))
        other = self.engine.ask("analyse", data="alone", params=params)
        self.assertEqual(done["genes"], other["genes"])

        def clusters(name, given):
            to = folder / f"{name}.cpx"
            self.engine.ask("save_data", data=given, path=str(to))
            atlas = cp.scan(to)
            return dict(zip(atlas.cell_ids().to_list(), atlas.pull("leiden").cast(str).to_list(), strict=True))

        found = clusters("one", "subset")
        self.assertEqual(found, clusters("two", "alone"))
        self.assertEqual(set(found), set(names))

        # So has the script, which gets the cells beside it.
        script = folder / "s.py"
        ask("save_script", path=str(script), spec=spec("embedding", by="leiden"))
        run = subprocess.run([sys.executable, "s.py"], cwd=folder, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        atlas = cp.scan(folder / "cells-analysis.cpx")
        self.assertEqual(found, dict(zip(atlas.cell_ids().to_list(), atlas.pull("leiden").cast(str).to_list(),
                                         strict=True)))
        text = " ".join(ask("methods")["paragraphs"])
        self.assertIn(f"A subset of {cells:,} of the 2,700 cells in the file (the groups {two[0]} and {two[1]} of "
                      "leiden, as found in all cells) was analysed on its own", text)

        # One of the subset, of which that is said too. A name is given once.
        ask("name_subset", subset=first, name="T cells")
        sizes = {g["name"]: g["cells"] for g in ask("groups", column="leiden")["groups"]}
        nested = ask("make_subset", name="T cells", column="leiden", groups=[next(iter(sizes))])
        self.assertEqual([(s["name"], s["of"], s["depth"]) for s in nested["subsets"]],
                         [("T cells", None, 1), ("T cells 2", first, 2)])
        inner = ask("open", path=str(path), subset=nested["made"])
        self.assertEqual(inner["cells"], sizes[next(iter(sizes))])

        # All cells are as they were, and what is in a subset comes back with it.
        again = ask("open", path=str(path))
        self.assertEqual({**again, "subsets": []}, {**whole, "genes": again["genes"],
                                                    "variable": again["variable"], "drawn": again["drawn"]})
        back = ask("open", path=str(path), subset=first)
        self.assertEqual((back["analysed"], back["params"]), (True, params))
        self.assertIn("is shown", self.engine.wait(
            self.engine.post("drop_subset", data="subset", subset=first))["error"])

        # What was made of a deleted one stays, and that one is not found again.
        ask("open", path=str(path))
        left = ask("drop_subset", subset=first)["subsets"]
        self.assertEqual([(s["name"], s["of"], s["depth"]) for s in left], [("T cells 2", None, 1)])
        gone = ask("open", path=str(path), subset=first)
        self.assertEqual((gone["subset"], gone["cells"]), (None, whole["cells"]))
        self.assertIn("deleted", " ".join(gone["notes"]))

    def test_the_methods_say_what_was_done(self):
        import anndata
        import cytoplex as cp

        copy = Path(self.folder.name) / "methods.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        ask = functools.partial(self.engine.ask, data="methods")
        ask("open", path=str(copy))
        refused = self.engine.wait(self.engine.post("methods", data="methods"))
        self.assertIn("Run the analysis first", refused["error"])
        done = ask("analyse", params=TUTORIAL)
        # Counted anew, and not by what the engine says of it.
        file = anndata.read_h5ad(copy)
        genes, mito = (file.X > 0).sum(1).A1, file.var_names.str.startswith("MT-")
        share = 100 * file[:, mito].X.sum(1).A1 / file.X.sum(1).A1
        keep = (genes >= 200) & (genes <= 2499) & (share <= 5)
        left = int(((file.X[keep] > 0).sum(0).A1 >= 3).sum())
        groups = len(ask("groups", column="leiden")["groups"])
        told = ask("methods")
        self.assertEqual(told["paragraphs"], [
            "Cells with fewer than 200 or more than 2,499 genes detected, or with more than 5% of their counts "
            "from mitochondrial genes (those whose names start with MT-), were removed. "
            f"This left {keep.sum():,} of 2,700 cells. Genes detected in fewer than 3 of these cells were "
            f"removed, which left {left:,} of 32,738 genes.",
            "The counts of each cell were scaled to a total of 10,000 and log-transformed (the natural logarithm "
            "of one plus the value). The 2,000 most variable genes were chosen by the method of Seurat (Satija et "
            "al., 2015). On their log-transformed values, centred but not scaled, 50 principal components were "
            "computed.",
            "The 15 nearest neighbours of each cell, itself counted as one, were found by Euclidean distance in "
            "the components. On the graph of these neighbours, the cells were laid out with UMAP (McInnes et al., "
            "2018) at a minimum distance of 0.5, and clustered with the Leiden algorithm (Traag et al., 2019) at "
            f"a resolution of 1.0, which gave {groups} clusters.",
            f"The analysis was run in cellview with Cytoplex {cp.__version__}. Every step that draws random "
            "numbers started from the seed 0.",
        ])
        self.assertEqual([r.split(" ")[0] for r in told["references"]], ["Satija", "McInnes", "Traag"])
        self.assertFalse(any("called" in line for line in told["left"]))

        # What was made of the clusters since is in it, and what the user has to say themselves is not.
        ask("name", column="leiden", names={"4": "Kept"})
        ask("split", column="leiden", group="4", resolution=SPLIT["resolution"])
        ask("score", name="T cells", genes=["CD3D", "cd3e", "NOSUCH"])
        ask("score", name="Cell cycle", genes=[])
        first = ask("order_cells", column="leiden", group="0")
        told = ask("methods")
        text = " ".join(told["paragraphs"])
        self.assertIn("Cluster 4 (Kept) was clustered again apart from the other cells, on the same graph, with "
                      "the Leiden algorithm at a resolution of 0.3, which gave 2 groups.", text)
        self.assertIn("The score “T cells” is of CD3D and CD3E.", text)
        self.assertIn(f"told by {SCORED['found']} genes of S and G2/M phase", text)
        self.assertRegex(text, r"starting from the cell [ACGT]+-1, of the group 0\.")
        self.assertEqual(first["trajectory"]["group"], "0")
        self.assertTrue(any("called" in line for line in told["left"]))
        # Each work is cited once, and listed.
        names = [r.split(" ")[0] for r in told["references"]]
        self.assertEqual(names, ["Satija", "McInnes", "Traag", "Tirosh", "Haghverdi"])

        # It is about the run, with the numbers there are where fewer came of it than were asked for.
        again = ask("analyse", params={"min_genes": None, "min_cells": None, "doublets": 5, "flavor": "seurat_v3",
                                       "remove_doublets": True, "metric": "cosine", "n_components": 20})
        text = " ".join(ask("methods")["paragraphs"])
        self.assertTrue(text.startswith(
            "Doublets were looked for with Scrublet (Wolock et al., 2019) at an expected rate of 5%; the "
            f"{again['doublets']} found were removed. This left {2700 - again['doublets']:,} of 2,700 cells. The counts"
        ), text)
        self.assertIn("the method of Seurat v3 (Stuart et al., 2019), on the raw counts.", text)
        self.assertIn("20 principal components", text)
        self.assertIn("by cosine distance", text)
        self.assertNotIn("clustered again", text)
        # Of the file itself there is nothing to tell.
        ask("forget")
        self.assertIn("error", self.engine.wait(self.engine.post("methods", data="methods")))
        ask("bring_back")
        self.assertEqual(" ".join(ask("methods")["paragraphs"]), text)
        self.assertNotEqual(done["cells"], again["cells"])

    def test_the_methods_name_the_samples_and_what_is_not_known(self):
        path = self.with_samples("methods-of-two.h5ad", lambda i: "ab"[i % 2])
        self.engine.ask("open", data="two", path=str(path))
        params = {"batch": "donor", "doublets": 5, "doublet_batch": "donor"}
        done = self.engine.ask("analyse", data="two", params=params)
        text = " ".join(self.engine.ask("methods", data="two")["paragraphs"])
        self.assertIn("looked for within each donor with Scrublet", text)
        self.assertIn(f"the {done['doublets']} found were marked and kept. All 2,700 cells were kept.", text)
        self.assertIn("(Satija et al., 2015), within each donor and then combined.", text)
        self.assertIn("corrected for donor with Harmony (Korsunsky et al., 2019)", text)
        self.assertIn("in the corrected components", text)

        # Without counts nothing is said of cutoffs, and how the values were made is left to the user.
        def logs(data):
            data.X = self.normalised(data.X).log1p()

        self.made_of_sample("methods-log", logs, cells=400)
        self.engine.ask("analyse", data="methods-log", params={"n_neighbors": 10})
        told = self.engine.ask("methods", data="methods-log")
        self.assertTrue(told["paragraphs"][0].startswith(
            "The analysis started from the log-normalised values that came with the data, of 400 cells and "
            "32,738 genes, none of which were removed."), told["paragraphs"][0])
        self.assertIn("The 10 nearest neighbours", told["paragraphs"][1])
        self.assertTrue(any("normalised before" in line for line in told["left"]))

    def test_batches_are_corrected_as_harmony_does(self):
        import cytoplex as cp
        import numpy as np

        path = self.with_samples("batches.h5ad", lambda i: "ab"[i % 2])
        opened = self.engine.ask("open", data="bat", path=str(path))
        # It is never chosen for the user.
        self.assertIsNone(opened["params"]["batch"])
        plain = self.engine.ask("passing", data="bat", params={})["code"]
        self.assertNotIn("harmony", plain)
        params = {"batch": "donor"}
        shown = self.engine.ask("passing", data="bat", params=params)["code"]
        self.assertIn('n_top_genes=2000, batch_key="donor")', shown)
        self.assertIn('.neighbors("X_pca_harmony", n_neighbors=15)', shown)
        done = self.engine.ask("analyse", data="bat", params=params)
        self.assertEqual([m["code"] for m in self.engine.progress if "code" in m], [shown])
        self.assertEqual(self.steps_told()[-3:], [
            "Dimensionality reduction", "Dimensionality reduction, Neighbours and UMAP, Clustering",
            "Saving the result"])
        self.assertIn("X_pca_harmony", done["embeddings"])
        self.assertEqual(done["params"]["batch"], "donor")
        self.engine.ask("plot", data="bat", spec=spec("embedding", embedding="X_pca_harmony"))
        # The correction is of the components, which are kept as they were beside it.
        saved = Path(self.folder.name) / "batches.cpx"
        self.engine.ask("save_data", data="bat", path=str(saved))
        atlas = cp.scan(saved)
        alone = atlas.harmony_integrate("donor", "X_pca", into="again", seed=0)
        now, before = (atlas.embedding(n).to_numpy() for n in ("X_pca_harmony", "X_pca"))
        np.testing.assert_allclose(now, alone.embedding("again").to_numpy(), atol=1e-4)
        self.assertGreater(np.abs(now - before).max(), 0.1)
        # The clusters can be found again, still of the corrected cells.
        again = self.engine.ask("cluster", data="bat", resolution=2.0)
        self.assertEqual((again["params"]["batch"], again["analysed"]), ("donor", True))
        # Without it, nothing of the correction is left.
        off = self.engine.ask("analyse", data="bat", params={})
        self.assertNotIn("X_pca_harmony", off["embeddings"])

    def test_variable_genes_and_distances_are_found_as_chosen(self):
        import cytoplex as cp
        import numpy as np

        copy = Path(self.folder.name) / "ways.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        self.engine.ask("open", data="ways", path=str(copy))
        usual = self.engine.ask("passing", data="ways", params={})["code"]
        self.assertNotIn("flavor", usual)
        self.assertNotIn("metric", usual)
        found = {}
        for flavor, layer in (("cell_ranger", "log1p"), ("seurat_v3", "counts")):
            params = {"flavor": flavor, "metric": "cosine"}
            shown = self.engine.ask("passing", data="ways", params=params)["code"]
            # Seurat's third way is of the counts, and wrong of anything else.
            self.assertIn(f'.hvg(layer="{layer}", flavor="{flavor}", n_top_genes=2000)', shown)
            self.assertIn('.neighbors("X_pca", n_neighbors=15, metric="cosine")', shown)
            done = self.engine.ask("analyse", data="ways", params=params)
            self.assertEqual((done["params"]["flavor"], done["params"]["metric"]),
                             (flavor, "cosine"))
            saved = Path(self.folder.name) / f"{flavor}.cpx"
            self.engine.ask("save_data", data="ways", path=str(saved))
            atlas = cp.scan(saved)
            genes = atlas.features.to_polars().filter("highly_variable")["feature_id"]
            self.assertEqual(len(genes), 2000)
            found[flavor] = set(genes)
            # The distances kept are one less the cosine of the angle between two cells.
            cells = atlas.embedding("X_pca").to_numpy().astype(float)
            cells /= np.linalg.norm(cells, axis=1, keepdims=True)
            nearest = np.sort(1 - cells[0] @ cells.T)[1:15]
            kept = atlas.neighbors("X_pca", n_neighbors=15, metric="cosine", into="again")
            for name in ("distances", "again_distances"):
                row = kept.graph(name).to_scipy().tocsr()[0]
                np.testing.assert_allclose(np.sort(row.data), nearest, atol=1e-4)
        self.assertNotEqual(found["cell_ranger"], found["seurat_v3"])

    def test_counts_are_asked_for_where_variable_genes_need_them(self):
        import anndata

        cells = anndata.read_h5ad(SAMPLE)
        cells.X = cells.X.astype("float32").log1p()
        path = Path(self.folder.name) / "logged.h5ad"
        cells.write_h5ad(path)
        self.assertFalse(self.engine.ask("open", data="log", path=str(path))["has_counts"])
        params = {"flavor": "seurat_v3"}
        said = self.engine.wait(self.engine.post("analyse", data="log", params=params))["error"]
        self.assertIn("this file has none", said)
        # So few cells of a batch are enough for Seurat's way alone.
        path = self.with_samples("scarce.h5ad", lambda i: "few" if i < 20 else "many")
        self.engine.ask("open", data="scarce", path=str(path))
        params = {"flavor": "seurat_v3", "batch": "donor"}
        said = self.engine.wait(self.engine.post("analyse", data="scarce", params=params))["error"]
        self.assertIn("Choose Seurat in Feature selection", said)

    def test_a_sample_too_small_for_doublets_is_named(self):
        path = self.with_samples("small.h5ad", lambda i: "few" if i < 20 else "many")
        self.engine.ask("open", data="few", path=str(path))
        params = {"doublets": 5, "doublet_batch": "donor"}
        said = self.engine.wait(self.engine.post("analyse", data="few", params=params))["error"]
        self.assertIn("Only 20 cells of few pass", said)
        path = self.with_samples("none.h5ad", lambda i: None if i < 20 else "ab"[i % 2])
        self.engine.ask("open", data="none", path=str(path))
        for params in (params, {"batch": "donor"}):
            said = self.engine.wait(self.engine.post("analyse", data="none", params=params))["error"]
            self.assertIn("Some cells have no donor", said)

    def tenx(self, path, data, empty=0, proteins=0):
        """Writes counts as 10x does, with some empty droplets, and surface proteins, in every cell."""
        import h5py
        import numpy as np
        import scipy.sparse as sparse

        counts = sparse.csr_matrix(data.X).astype("int32")
        genes, cells = list(data.var_names), list(data.obs_names)
        if empty:
            # Each has one gene.
            few = (np.ones(empty, "int32"), (np.arange(empty), np.arange(empty) % len(genes)))
            counts = sparse.vstack([counts, sparse.csr_matrix(few, shape=(empty, len(genes)))]).tocsr()
            cells += [f"EMPTY{i}-1" for i in range(empty)]
        if proteins:
            more = sparse.csr_matrix(np.ones((counts.shape[0], proteins), "int32"))
            counts = sparse.hstack([counts, more]).tocsr()
        counts.sort_indices()
        names = [*genes, *(f"P{i}" for i in range(proteins))]
        kinds = ["Gene Expression"] * len(genes) + ["Antibody Capture"] * proteins
        path.parent.mkdir(parents=True, exist_ok=True)
        with h5py.File(path, "w") as file:
            matrix = file.create_group("matrix")
            for name in ("data", "indices", "indptr"):
                matrix[name] = getattr(counts, name)
            matrix["shape"] = np.array(counts.shape[::-1], "int32")
            matrix["barcodes"] = np.array(cells, "S")
            for name, values in (("id", [f"ENSG-{g}" for g in names]), ("name", names), ("feature_type", kinds),
                                 ("genome", ["GRCh38"] * len(names))):
                matrix[f"features/{name}"] = np.array(values, "S")

    def test_samples_are_combined_as_anndata_does(self):
        import anndata
        import cytoplex as cp
        import numpy as np

        whole = anndata.read_h5ad(SAMPLE)
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder).resolve() / "GSE1"
            parts = [whole[:900].copy(), whole[900:1500].copy(), whole[1500:2100].copy()]
            # The same barcode in two samples is two cells.
            parts[1].obs_names = [parts[0].obs_names[0], *parts[1].obs_names[1:]]
            # A gene one of them does not have.
            parts[2] = parts[2][:, parts[2].var_names != "CD3E"].copy()
            files = [folder / f"{name}_raw_feature_bc_matrix.h5" for name in ("week8_a", "week14_b", "week9_c")]
            self.tenx(files[0], parts[0], empty=5000)
            self.tenx(files[1], parts[1], proteins=3)
            self.tenx(files[2], parts[2])
            guessed = self.engine.ask("suggest_samples", "c", paths=[str(f) for f in files])
            self.assertEqual(guessed, {"names": ["week8_a", "week14_b", "week9_c"],
                                       "columns": [{"name": "week", "values": ["8", "14", "9"]}]})
            seen = [self.engine.ask("look_at", "c", path=str(f)) for f in files]
            few = int((np.diff(parts[0].X.tocsr().indptr) < 200).sum())
            self.assertEqual(seen, [{"cells": 900 - few, "empty": 5000 + few}, {"cells": 600, "empty": 0},
                                    {"cells": 600, "empty": 0}])

            asked = {"files": [{"path": str(f), "name": n} for f, n in zip(files, guessed["names"], strict=True)],
                     "columns": [*guessed["columns"], {"name": "", "values": ["", "", ""]}]}
            made = self.engine.ask("combine", "c", **asked)["path"]
            self.assertEqual(Path(made).name, "GSE1, 3 samples.cpx")
            info = self.engine.ask("open", "c", path=made)
            self.assertEqual((info["cells"], info["has_counts"]), (2100 - few, True))
            self.assertIn("sample", info["batches"])
            self.assertTrue(any("genes that every sample has" in note for note in info["notes"]), info["notes"])
            weeks = self.engine.ask("groups", "c", column="week")["groups"]
            self.assertEqual([(g["name"], g["cells"]) for g in weeks], [("8", 900 - few), ("9", 600), ("14", 600)])

            kept = parts[0][np.diff(parts[0].X.tocsr().indptr) >= 200]
            right = anndata.concat([kept, *parts[1:]], keys=guessed["names"], label="sample")
            store = cp.scan(made)
            data = store.to_anndata()
            data.var_names = data.var["symbol"].astype(str)
            self.assertEqual(data.obs["sample"].astype(str).to_list(), right.obs["sample"].astype(str).to_list())
            self.assertEqual(set(data.var_names), set(right.var_names))
            self.assertEqual(abs(data[:, right.var_names].X - right.X).sum(), 0)
            # The same again is there already.
            changed = Path(made).stat().st_mtime_ns
            self.assertEqual(self.engine.ask("combine", "c", **asked)["path"], made)
            self.assertEqual(Path(made).stat().st_mtime_ns, changed)

            self.engine.ask("analyse", "c", params={"min_genes": 200, "batch": "sample"})
            said = " ".join(self.engine.ask("methods", "c")["paragraphs"])
            self.assertIn("The raw counts of 3 samples (week8_a, week14_b and week9_c) were combined.", said)
            self.assertIn(f"({5000 + few:,} barcodes)", said)
            self.assertIn("found in every sample were kept", said)
            # The script makes it again from the files, without what cellview keeps.
            script = folder / "script.py"
            self.engine.ask("save_script", "c", spec=spec("embedding"), path=str(script))
            self.assertNotIn("combined/", script.read_text())
            done = subprocess.run([sys.executable, str(script)], cwd=folder, capture_output=True, text=True)
            self.assertEqual(done.returncode, 0, done.stderr[-2000:])
            again = cp.scan(folder / "GSE1, 3 samples.cpx")
            self.assertEqual(again.cell_ids().to_list(), store.cell_ids().to_list())
            self.assertEqual(again.pull("week").to_list(), store.pull("week").to_list())
            groups = {g["name"]: g["cells"] for g in self.engine.ask("groups", "c", column="leiden")["groups"]}
            found = cp.scan(folder / "GSE1, 3 samples-analysis.cpx").pull("leiden").cast(str).value_counts()
            self.assertEqual(dict(found.iter_rows()), groups)
        self.engine.post("close", "c")

    def test_only_counts_are_combined(self):
        import anndata
        import numpy as np

        whole = anndata.read_h5ad(SAMPLE)
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            # One is processed, with its counts in a layer, and the other has only logarithms.
            first, second, third = whole[:500].copy(), whole[500:900].copy(), whole[900:1200].copy()
            for one in (first, third):
                one.layers["counts"] = one.X.copy()
                total = np.asarray(one.X.sum(axis=1)).ravel()
                one.X = one.X.multiply(1e4 / total[:, None]).tocsr().log1p()
            del third.layers["counts"]
            first.obs["sample"] = "own"
            # Clusters of one file are not those of another.
            first.obs["leiden"] = second.obs["leiden"] = "0"
            files = [folder / f"{name}.h5ad" for name in ("first", "second", "third")]
            for one, file in zip((first, second, third), files, strict=True):
                one.write_h5ad(file)
            with self.assertRaisesRegex(AssertionError, "third.h5ad has no raw counts"):
                self.engine.ask("look_at", "k", path=str(files[2]))

            def combine(names, columns=(), which=files[:2]):
                asked = [{"path": str(f), "name": n} for f, n in zip(which, names, strict=True)]
                return self.engine.ask("combine", "k", files=asked, columns=list(columns))["path"]

            with self.assertRaisesRegex(AssertionError, "Two samples are called a"):
                combine(["a", "a "])
            with self.assertRaisesRegex(AssertionError, "Name the sample of second.h5ad"):
                combine(["a", ""])
            with self.assertRaisesRegex(AssertionError, "already"):
                combine(["a", "b"], [{"name": "leiden", "values": ["1", "2"]}])
            info = self.engine.ask("open", "k", path=combine(["a", "b"], [{"name": "dose", "values": ["1", ""]}]))
            self.assertEqual((info["cells"], [one["name"] for one in info["layers"]]), (900, ["counts"]))
            # What the file calls sample is kept.
            self.assertIn("sample_file", [c["name"] for c in info["columns"]])
            self.assertNotIn("leiden", [c["name"] for c in info["columns"]])
            self.assertTrue(any("leiden of each file was left out" in note for note in info["notes"]), info["notes"])
            other = second.copy()
            other.var_names = [f"ENSG{i}" for i in range(other.n_vars)]
            other.write_h5ad(folder / "other.h5ad")
            with self.assertRaisesRegex(AssertionError, "no gene in common"):
                combine(["a", "b"], which=[files[1], folder / "other.h5ad"])
        self.assertEqual([p.name for p in (self.cache.parent / "combined").iterdir() if p.name.startswith("tmp")], [])
        self.engine.post("close", "k")

    def test_samples_are_named_by_what_differs(self):
        def names(*paths):
            return self.engine.ask("suggest_samples", "n", paths=list(paths))["names"]

        self.assertEqual(names("/d/A1/outs/filtered_feature_bc_matrix.h5", "/d/B2/outs/filtered_feature_bc_matrix.h5"),
                         ["A1", "B2"])
        self.assertEqual(names("/d/GSM1_10X_19_001.raw_feature_bc_matrix.h5", "/d/two.h5ad"),
                         ["GSM1_10X_19_001", "two"])
        self.assertEqual(names("/d/x/one.h5ad", "/d/x/one.h5"), ["one", "one-2"])

    def test_no_cutoff_is_suggested_that_no_cell_is_beyond(self):
        import anndata
        import numpy as np

        self.assertEqual(self.suggested["max_genes"], 1900)
        # Half of the cells are poor, with a tenth of their genes, so there are two populations.
        data = anndata.read_h5ad(SAMPLE)
        counts = data.X.tocsr().copy()
        poor = np.repeat(np.arange(counts.shape[0]) % 2 == 0, np.diff(counts.indptr))
        counts.data[poor & (np.random.default_rng(0).random(counts.nnz) > 0.1)] = 0
        counts.eliminate_zeros()
        data.X = counts
        with tempfile.TemporaryDirectory() as folder:
            data.write_h5ad(Path(folder) / "poor.h5ad")
            self.engine.ask("open", "poor", path=str(Path(folder) / "poor.h5ad"))
            found = self.engine.ask("suggest", "poor")
        self.engine.post("close", "poor")
        self.assertIsNone(found["max_genes"])
        self.assertIsNotNone(found["max_mito"])

    def test_the_saved_script_gives_the_same_clusters(self):
        folder = Path(self.folder.name) / "script"
        folder.mkdir()
        self.engine.ask("save_script", spec=spec("embedding"), path=str(folder / "a.py"))
        tail = '\nprint(atlas.pull("leiden").value_counts()["count"].sort().to_list())\n'
        (folder / "a.py").write_text((folder / "a.py").read_text() + tail)
        run = subprocess.run([sys.executable, "a.py"], cwd=folder, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        groups = self.engine.ask("groups", column="leiden")["groups"]
        self.assertEqual(json.loads(run.stdout.splitlines()[-1]), sorted(g["cells"] for g in groups))
        self.assertTrue((folder / "plot.png").is_file())

    def notebook_of(self, data, to, **of):
        """A notebook saved, checked to be one of nbformat 4.5 with the code of the script, as the names and
        the code of its cells."""
        self.engine.ask("save_script", data, spec=spec("embedding", **of), path=str(to))
        made = json.loads(to.read_text("utf-8"))
        self.assertEqual(set(made), {"cells", "metadata", "nbformat", "nbformat_minor"})
        self.assertEqual((made["nbformat"], made["nbformat_minor"]), (4, 5))
        self.assertEqual(made["metadata"]["kernelspec"]["name"], "python3")
        ids = [cell["id"] for cell in made["cells"]]
        self.assertEqual(len(set(ids)), len(ids))
        names, code = [], []
        for cell in made["cells"]:
            self.assertRegex(cell["id"], r"^[a-zA-Z0-9-_]{1,64}$")
            self.assertTrue(all(isinstance(line, str) for line in cell["source"]))
            keys = {"cell_type", "id", "metadata", "source"}
            if cell["cell_type"] == "code":
                keys |= {"outputs", "execution_count"}
                self.assertEqual((cell["outputs"], cell["execution_count"]), ([], None))
                code.append("".join(cell["source"]))
            else:
                self.assertEqual(cell["cell_type"], "markdown")
                names.append("".join(cell["source"]))
            self.assertEqual(set(cell), keys)
        self.assertEqual(code[-1], "plot")
        # Without where one cell goes on from the plan of the last, it is the script.
        script = to.with_suffix(".py")
        self.engine.ask("save_script", data, spec=spec("embedding", **of), path=str(script))
        joined = re.sub(r"(?m)^plan = plan(\..*)$", r"plan = (\n    plan\n    \1\n)", "\n".join(code[:-1]))
        joined = joined.replace("\n)\nplan = (\n    plan\n", "\n")
        # A table of its own is beside each, and the second to be saved leaves that of the first alone.
        written = script.read_text("utf-8").replace("-selection-2.csv", "-selection.csv")
        lines = [line for line in written.split("\n") if line]
        self.assertEqual([line for line in joined.split("\n") if line], lines)
        self.assertEqual(len(names), len(code) + 1)
        return [name.removeprefix("## ") for name in names[1:]], code

    def test_the_saved_notebook_gives_the_same_clusters(self):
        folder = Path(self.folder.name) / "notebook"
        folder.mkdir()
        names, code = self.notebook_of("1", folder / "a.ipynb")
        steps = ["Filtering", "Filtering genes", "Normalisation", "Feature selection", "Dimensionality reduction",
                 "Neighbours and UMAP", "Clustering"]
        self.assertEqual(names, ["Setup", "Opening the data", *steps, "Running the steps", "Drawing the plot",
                                 "The plot"])
        # Each by itself, one after the other, as Jupyter does.
        (folder / "cells.json").write_text(json.dumps(code))
        (folder / "run.py").write_text(
            "import json\nnames = {}\nfor cell in json.load(open('cells.json')):\n    exec(cell, names)\n"
            "assert '<svg' in names['plot']._repr_html_()\n"
            "names['atlas'].select('leiden').write_csv('clusters.csv')\n")
        run = subprocess.run([sys.executable, "run.py"], cwd=folder, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        import anndata
        import polars as pl

        made = pl.read_csv(folder / "clusters.csv", schema_overrides={"leiden": pl.String})
        self.engine.ask("save_data", path=str(folder / "shown.h5ad"))
        shown = anndata.read_h5ad(folder / "shown.h5ad").obs["leiden"].astype(str)
        self.assertGreater(len(set(shown)), 5)
        self.assertEqual(dict(zip(made["cell_id"], made["leiden"], strict=True)), shown.to_dict())

    def test_a_notebook_has_all_that_was_done(self):
        _, info = self.made_of_sample("cells", lambda data: None)
        ask = functools.partial(self.engine.ask, data="cells")
        params = {**info["params"], "doublets": 6, "remove_doublets": True, "min_cells": 3}
        shown = ask("passing", params=params)["notebook"]
        steps = ["Filtering", "Doublet detection", "Filtering genes", "Normalisation", "Feature selection",
                 "Dimensionality reduction", "Neighbours and UMAP", "Clustering"]
        self.assertEqual([cell["name"] for cell in shown], steps)
        self.assertIn("predicted_doublet", shown[1]["code"])
        ask("analyse", params=params)
        finer = ask("passing", params={**params, "resolution": 2})["notebook"]
        self.assertEqual([cell["name"] for cell in finer], ["Clustering"])
        ask("add_tsne")
        ask("score", name="T cells", genes=["CD3D", "CD3E", "IL32"])
        ask("name", column="leiden", names={"0": "Größte \"Gruppe\""})
        ask("keep_cells", name="Mine", cells=["AAACATACAACCAC-1"])
        to = Path(self.folder.name) / "all.ipynb"
        names, code = self.notebook_of("cells", to)
        self.assertEqual(names, ["Setup", "Opening the data", *steps, "Running the steps", "t-SNE", "Names of groups",
                                 "Selected cells", "Scores", "Drawing the plot", "The plot"])
        # What the window shows is what is saved.
        self.assertEqual(code[2:2 + len(steps)], [cell["code"] for cell in shown])
        # The cells drawn around are in a file beside it, which it names.
        self.assertTrue(to.with_name("all-selection.csv").is_file())
        self.assertIn("all-selection.csv", code[names.index("Selected cells")])

    def test_the_script_of_every_plot_runs(self):
        folder = Path(self.folder.name) / "plots"
        folder.mkdir()
        head, lines = "", []
        for view in ("embedding", "heatmap", "density", "genes", "blend", "violin", "box", "ridge", "histogram", "sizes",
                     "tracks", "scatter", "highest", "stacked", "pair", "variable"):
            for genes in (["CST3", "NKG7"], ["CST3"]):
                if view in ("blend", "pair") and len(genes) < 2:
                    continue
                to = folder / f"{view}{len(genes)}.py"
                # Once in the usual colours and once in others.
                other = {} if len(genes) == 1 else {
                    "palette": "brewer:Set2", "ramp": "viridis:magma", "lit": "1", "tune": TUNE}
                self.engine.ask("save_script", spec=spec(view, genes=genes, **other), path=str(to))
                text = to.read_text()
                # The analysis is the same in each, and is made once.
                before, plot = text[: text.index("plot = ")], text[text.index("plot = "):]
                # That of a plot with typed code imports more.
                head = max(head, before, key=len)
                lines.append(plot.replace("plot.png", f"{view}{len(genes)}.png"))
        to = folder / "grid.py"
        self.engine.ask("save_script", spec=self.grid(tags="A", title="All"), path=str(to))
        text = to.read_text()
        lines.append(text[text.index("whole = "):].replace("plot.png", "grid.png"))
        (folder / "all.py").write_text(head + "\n".join(lines))
        run = subprocess.run([sys.executable, "all.py"], cwd=folder, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(len(list(folder.glob("*.png"))), len(lines))

    def test_the_plots_drawn_are_remembered_with_the_file(self):
        copy = Path(self.folder.name) / "drawn.h5ad"
        copy.write_bytes(SAMPLE.read_bytes())
        self.assertEqual(self.engine.ask("open", data="d", path=str(copy))["drawn"], [])
        for view in ("quality", "scatter", "quality"):
            self.engine.ask("plot", data="d", spec=spec(view))
        # One that could not be drawn is not among them.
        self.assertIn("error", self.engine.wait(self.engine.post("plot", data="d", spec=spec("box"))))
        self.engine.post("close", data="d")
        again = self.engine.ask("open", data="e", path=str(copy))
        self.assertEqual(again["drawn"], ["quality", "scatter"])
        self.assertEqual(self.engine.ask("forget", data="e")["drawn"], [])

    def test_errors_are_said_and_do_not_end_the_engine(self):
        for request in ({"op": "open", "data": "x", "path": "/nowhere.h5ad"},
                        {"op": "plot", "spec": spec("embedding", by="leidenn")},
                        {"op": "analyse", "params": {"min_genes": 100000}}):
            message = self.engine.wait(self.engine.post(**request))
            self.assertTrue(message["error"])
        self.assertEqual(self.engine.ask("passing", params={})["cells"], 2700)


if __name__ == "__main__":
    unittest.main()
