"""Fetches an example dataset from the collection Cellucid publishes on GitHub, and the models
that name the cell types of a tissue from CellTypist.

Each is named by its Git checksum, so what arrives is what was tried with cellview, and a
file that differs is refused. It comes into a folder beside its place and is moved there
when whole.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import tempfile
import threading
import urllib.error
import urllib.request
from concurrent.futures import FIRST_EXCEPTION, ThreadPoolExecutor, wait
from pathlib import Path, PurePosixPath

LISTS = "https://api.github.com/repos/theislab/cellucid-datasets/git/trees"
FILES = ("https://raw.githubusercontent.com/theislab/cellucid-datasets/"
         "157adb8b67841a9fede9f7844f410e5dc6eca0f1/anndata")
AT_ONCE = 12

MODELS = "https://celltypist.cog.sanger.ac.uk/models"
# Those offered: name, tissue, species, how many types it knows, megabytes, where it is, and
# the MD5 it is published with, and what CellTypist says it is of.
TISSUES = (
    ("Immune_All_Low", "Immune cells", "human", 98, 2.8,
     "Pan_Immune_CellTypist/v2", "f0ecbcf5687f2dff6dc5a46cecc9dab5",
     "immune sub-populations combined from 20 tissues of 18 studies"),
    ("Adult_Human_PrefrontalCortex", "Brain, prefrontal cortex", "human", 113, 2.0,
     "Human_PFC_Ma/v1", "1f6dc211cf63a407503df1201a1d60cb",
     "cell types and subtypes from the adult human dorsolateral prefrontal cortex"),
    ("Human_AdultAged_Hippocampus", "Brain, hippocampus", "human", 15, 0.3,
     "Human_Hippocampus_Zhou/v1", "c60dffbc01567ad7502caf5443465e9a",
     "cell types from the hippocampus of adult and aged humans"),
    ("Developing_Human_Brain", "Brain, first trimester", "human", 129, 0.5,
     "Human_Devbrain_Braun/v1", "9a3d63e37122ce4ceeec10e692dabaa6",
     "cell types from the first-trimester developing human brain"),
    ("Cells_Adult_Breast", "Breast", "human", 58, 1.0,
     "Adult_Breast_Kumar/v1", "c14640f327710f7d5e524b0a449ac924",
     "cell types from the adult human breast"),
    ("Healthy_Adult_Heart", "Heart", "human", 75, 1.2,
     "Human_Heart_Kanemaru/v1", "89ea97b54f2fd4767998f9066293efb5",
     "cell types from eight anatomical regions of the healthy adult human heart"),
    ("Cells_Intestinal_Tract", "Intestine", "human", 134, 3.8,
     "Intestinal_Tract_Elmentaite/v1", "6830230a21ecc5b294225112714590bb",
     "intestinal cells from fetal, pediatric (healthy and Crohn's disease) and adult human gut"),
    ("Human_Colorectal_Cancer", "Colorectal cancer", "human", 36, 0.7,
     "Colorectal_Cancer_Lee/v1", "0015c833e45592602e81f8679bbd5627",
     "cell types of colon tissues from patients with colorectal cancer"),
    ("Healthy_Human_Liver", "Liver", "human", 17, 0.2,
     "Human_Liver_Guilliams/v1", "bf5c3881f1d617674efc89ff8f2c5f08",
     "cell types from scRNA-seq and snRNA-seq of the adult human liver"),
    ("Human_Lung_Atlas", "Lung", "human", 61, 1.3,
     "Human_Lung_Sikkema/v2", "bb198782a612415e56f6565fa9401d21",
     "integrated Human Lung Cell Atlas"),
    ("Adult_Human_PancreaticIslet", "Pancreatic islets", "human", 12, 0.2,
     "Human_Pancreas_Tritschler/v1", "01182b91857800c6782079e8968f3c80",
     "cell types from pancreatic islets of healthy adult humans"),
    ("Human_Placenta_Decidua", "Placenta", "human", 32, 0.6,
     "Human_Placenta_VentoTormo/v1", "21ca639a5b2743a41e8c30a607d95ae0",
     "cell types from first-trimester human placentas with matched maternal blood and decidua"),
    ("Adult_Human_Skin", "Skin", "human", 34, 0.5,
     "Human_Skin_Reynolds/v1", "bee5681d9913e83e48ee3b2d13a11085",
     "cell types from human healthy adult skin"),
    ("Developing_Human_Thymus", "Thymus", "human", 55, 2.3,
     "Human_Thymus_Park/v1", "f0010dc64bcd49c454b9d5854e51368a",
     "cell populations in embryonic, fetal, pediatric, and adult stages of the human thymus"),
    ("Cells_Human_Tonsil", "Tonsil", "human", 117, 4.8,
     "Human_Tonsil_Badosa/v1", "f940dc6b1fd17df9c0f32871ca4989bd",
     "tonsillar cell types from humans (3-65 years)"),
    ("Human_Endometrium_Atlas", "Uterus, endometrium", "human", 36, 0.6,
     "Human_Endometrium_Mareckova/v1", "89969ba97434dd5077e8487794b8a071",
     "endometrial cell types integrated from seven datasets across the menstrual cycle"),
    ("Mouse_Whole_Brain", "Brain", "mouse", 334, 7.6,
     "Adult_MouseBrain_Yao/v1", "c94a89f17ce5e4c6eff945f9b5f9bf0c",
     "cell types from the whole adult mouse brain"),
    ("Developing_Mouse_Brain", "Brain, embryonic", "mouse", 174, 5.4,
     "Mouse_Devbrain_Manno/v1", "52bfb664bde4954b8420c8895fac8ebf",
     "cell types from the embryonic mouse brain between gastrulation and birth"),
    ("Adult_Mouse_Gut", "Intestine", "mouse", 126, 4.4,
     "Mouse_Gut_Casado/v2", "ff123ed2036a88584c4f55a12657f569",
     "cell types in the adult mouse gut combined from eight datasets"),
    ("Healthy_Mouse_Liver", "Liver", "mouse", 17, 0.3,
     "Mouse_Liver_Guilliams/v1", "10aa80b4211dc4ea15449bbd4cc15254",
     "cell types from scRNA-seq and snRNA-seq of the healthy murine liver"),
)


class Failed(Exception):
    """Something to tell the user as it is."""


def fetch(name: str, sha: str, target: Path, report, lists: str = LISTS, files: str = FILES) -> None:
    """Puts the file or folder `name` at `target`. `report` is told how far it is, and stops
    it by raising."""
    target.parent.mkdir(parents=True, exist_ok=True)
    part = Path(tempfile.mkdtemp(prefix=".part-", dir=target.parent))
    stop = threading.Event()
    done = [0]
    lock = threading.Lock()

    def one(path: str, sha: str, size: int) -> None:
        to = part / "whole" / path if path else part / "whole"
        to.parent.mkdir(parents=True, exist_ok=True)
        seen = hashlib.sha1(b"blob %d\0" % size)
        with _open(f"{files}/{name}{'/' + path if path else ''}") as source, open(to, "wb") as out:
            while block := source.read(1 << 16):
                if stop.is_set():
                    return
                out.write(block)
                seen.update(block)
                with lock:
                    done[0] += len(block)
        if seen.hexdigest() != sha:
            raise Failed(f"What arrived of {name} is not what was expected. Try again.")

    try:
        report("Asking GitHub for it")
        if name.endswith(".zarr"):
            with _open(f"{lists}/{sha}?recursive=1") as answer:
                listed = json.load(answer)
            if listed.get("truncated"):
                raise Failed(f"GitHub did not list all of {name}.")
            wanted = [(e["path"], e["sha"], e["size"]) for e in listed["tree"] if e["type"] == "blob"]
            for path, _, _ in wanted:
                if PurePosixPath(path).is_absolute() or ".." in PurePosixPath(path).parts:
                    raise Failed(f"The list of {name} has a file outside of it.")
        else:
            with _open(f"{files}/{name}", "HEAD") as answer:
                wanted = [("", sha, int(answer.headers["Content-Length"]))]
        total = sum(size for _, _, size in wanted)
        with ThreadPoolExecutor(AT_ONCE) as pool:
            left = {pool.submit(one, *file) for file in wanted}
            try:
                while left:
                    ended, left = wait(left, 0.2, FIRST_EXCEPTION)
                    for file in ended:
                        file.result()
                    report(f"Downloading {total / 1e6:.0f} MB", done[0] / max(total, 1))
            except BaseException:
                stop.set()
                pool.shutdown(wait=False, cancel_futures=True)
                raise
        try:
            os.replace(part / "whole", target)
        except OSError:
            # Another window may have been first.
            if not target.exists():
                raise
    except urllib.error.HTTPError as error:
        why = ("GitHub allows only so many downloads an hour. Try again later."
               if error.code in (403, 429) else f"GitHub answered {error.code} for {name}.")
        raise Failed(why) from error
    except (urllib.error.URLError, TimeoutError, ConnectionError) as error:
        raise Failed("The dataset could not be downloaded. Check the connection to the "
                     f"internet and try again. ({getattr(error, 'reason', error)})") from error
    finally:
        shutil.rmtree(part, ignore_errors=True)


def fetch_model(url: str, md5: str, target: Path) -> None:
    """Puts a model of CellTypist at `target`, if it is the one with this MD5."""
    try:
        with _open(url) as answer:
            model = answer.read()
    except (urllib.error.URLError, TimeoutError, ConnectionError) as error:
        raise Failed("The model could not be downloaded from CellTypist. Check the connection to "
                     f"the internet and try again. ({getattr(error, 'reason', error)})") from error
    if hashlib.md5(model, usedforsecurity=False).hexdigest() != md5:
        raise Failed("The model that arrived is not the one expected. Try again.")
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name(f".part-{os.getpid()}-{threading.get_ident()}")
    part.write_bytes(model)
    os.replace(part, target)


def _open(url: str, method: str = "GET"):
    request = urllib.request.Request(url, headers={"User-Agent": "cellview"}, method=method)
    return urllib.request.urlopen(request, timeout=30)  # noqa: S310 (always one of ours)
