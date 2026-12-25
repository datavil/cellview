"""Drives the engine as the window does: over its pipes, with the PBMC 3k sample.

    python engine/test_engine.py
"""

import base64
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).parent
SAMPLE = HERE.parent / "samples" / "pbmc3k.h5ad"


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


# What draws only once a gene is chosen.
NEED_GENES = ("violin", "box", "ridge", "histogram", "genes", "blend")


def spec(view, **rest):
    return {"view": view, "width": 700, "height": 500, "scale": 1, "embedding": "X_umap",
            "by": "leiden", "group": "leiden", "genes": [], **rest}


TUTORIAL = {"min_genes": 200, "max_genes": 2499, "max_mito": 5, "min_cells": 3}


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

    def test_the_file_is_described(self):
        self.assertEqual(self.opened["cells"], 2700)
        self.assertEqual(len(self.opened["genes"]), 32738)
        self.assertEqual(self.opened["layers"], [{"name": "counts", "kind": "counts"}])
        self.assertFalse(self.opened["analysed"])
        self.assertGreater(self.suggested["max_genes"], 1000)

    def test_the_tutorials_cells_and_clusters_come_out(self):
        # scanpy's PBMC 3k tutorial keeps 2,638 cells with these cutoffs.
        self.assertEqual(self.info["cells"], 2638)
        self.assertEqual(self.engine.ask("passing", params=TUTORIAL)["cells"], 2638)
        groups = self.engine.ask("groups", column="leiden")["groups"]
        self.assertEqual(sum(g["cells"] for g in groups), 2638)
        self.assertTrue(6 <= len(groups) <= 12, groups)
        self.assertIn("X_umap", self.info["embeddings"])
        self.assertEqual(self.info["layer_kind"], "log")

    def test_markers_find_the_known_cell_types(self):
        found = self.engine.ask("markers", column="leiden")["markers"]
        tops = [{g["gene"] for g in m["genes"][:15]} for m in found]
        for gene in ("LYZ", "NKG7", "CD79A", "PF4"):
            self.assertTrue(any(gene in top for top in tops), gene)

    def test_every_view_draws_light_and_dark(self):
        for view in ("embedding", "violin", "dotplot", "heatmap", "matrix", "stacked",
                     "volcano", "markers", "quality", "elbow", "density", "genes", "blend",
                     "box", "ridge", "histogram", "sizes", "tracks", "scatter", "highest"):
            for genes in ([], ["CST3", "NKG7"]):
                for dark in (False, True):
                    if view in NEED_GENES and not genes:
                        continue
                    with self.subTest(view=view, genes=genes, dark=dark):
                        out = self.engine.ask("plot", spec=spec(view, genes=genes, dark=dark))
                        png = base64.b64decode(out["png"])
                        self.assertEqual(int.from_bytes(png[16:20], "big"), 700)

    def test_a_gene_and_a_number_colour_the_cells(self):
        for by in ("CST3", "total_counts", None):
            for palette in (None, "viridis", "magma"):
                out = self.engine.ask("plot", spec=spec("embedding", by=by, palette=palette))
                self.assertEqual(len(out["tooltips"][0]["targets"]["x"]), 2638)

    def test_naming_clusters_adds_a_column_and_outlives_the_window(self):
        first = self.engine.ask("groups", column="leiden")["groups"][0]
        named = self.engine.ask("name", column="leiden", names={first["name"]: "T cells"})
        self.assertIn("annotation", [c["name"] for c in named["columns"]])
        groups = {g["name"]: g["cells"] for g in self.engine.ask("groups", column="annotation")["groups"]}
        self.assertEqual(groups["T cells"], first["cells"])
        again = self.engine.ask("open", data="again", path=str(SAMPLE))
        self.assertTrue(again["analysed"])
        self.assertEqual(again["cells"], 2638)
        self.assertIn("annotation", [c["name"] for c in again["columns"]])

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
        for name in ("plot.png", "plot.svg", "plot.pdf"):
            self.engine.ask("save_plot", spec=spec("embedding", path=str(folder / name)))
            self.assertGreater((folder / name).stat().st_size, 1000)
        self.engine.ask("save_markers", column="leiden", path=str(folder / "m.csv"))
        self.assertIn("log_fold_change", (folder / "m.csv").read_text().splitlines()[0])
        for name in ("saved.h5ad", "saved.cpx"):
            self.engine.ask("save_data", path=str(folder / name))
            back = self.engine.ask("open", data=name, path=str(folder / name))
            self.assertEqual(back["cells"], 2638)
            self.assertIn("X_umap", back["embeddings"])
            self.assertEqual(back["layer_kind"], "log")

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

    def test_the_script_of_every_plot_runs(self):
        folder = Path(self.folder.name) / "plots"
        folder.mkdir()
        lines = []
        for view in ("density", "genes", "blend", "violin", "box", "ridge", "histogram", "sizes",
                     "tracks", "scatter", "highest", "stacked"):
            for genes in (["CST3", "NKG7"], ["CST3"]):
                if view == "blend" and len(genes) < 2:
                    continue
                to = folder / f"{view}{len(genes)}.py"
                self.engine.ask("save_script", spec=spec(view, genes=genes), path=str(to))
                text = to.read_text()
                # The analysis is the same in each, and is made once.
                head, plot = text[: text.index("plot = ")], text[text.index("plot = "):]
                lines.append(plot.replace("plot.png", f"{view}{len(genes)}.png"))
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
