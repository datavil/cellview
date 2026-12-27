"""Fetches an example dataset from the collection Cellucid publishes on GitHub, and the model
that names cell types from CellTypist.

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


def fetch_model(url: str, sha: str, target: Path) -> None:
    """Puts a model of CellTypist at `target`, if it is the one with this SHA-256."""
    try:
        with _open(url) as answer:
            model = answer.read()
    except (urllib.error.URLError, TimeoutError, ConnectionError) as error:
        raise Failed("The model could not be downloaded from CellTypist. Check the connection to "
                     f"the internet and try again. ({getattr(error, 'reason', error)})") from error
    if hashlib.sha256(model).hexdigest() != sha:
        raise Failed("The model that arrived is not the one expected. Try again.")
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name(f".part-{os.getpid()}-{threading.get_ident()}")
    part.write_bytes(model)
    os.replace(part, target)


def _open(url: str, method: str = "GET"):
    request = urllib.request.Request(url, headers={"User-Agent": "cellview"}, method=method)
    return urllib.request.urlopen(request, timeout=30)  # noqa: S310 (always one of ours)
