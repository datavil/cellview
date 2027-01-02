"""Datasets of CELLxGENE Discover: the list of them, and one downloaded to be opened.

The list is kept in `list.json` in the folder `cellxgene` beside the cache. A dataset is there whole or
not at all: it is downloaded, checked and converted in a folder `.part-<version>`, and what came of it is
moved to `<version>` in one step, with `source.json` on where it is from. What a stop or a lost connection
leaves in the first is gone on with, but only while it is the same file.
"""

from __future__ import annotations

import base64
import contextlib
import datetime
import errno
import http.client
import json
import os
import re
import shutil
import ssl
import tempfile
import threading
import time
import urllib.error
import urllib.request
import zlib
from pathlib import Path

LIST = "https://api.cellxgene.cziscience.com/curation/v1/datasets"
# Only files from here are taken from the list.
FILES = "https://datasets.cellxgene.cziscience.com/"
# How old the list may be before it is asked for again, and a download that was given up.
FRESH, GIVEN_UP = 86400, 7 * 86400
# Their storage makes the checksum of a larger file from those of parts of this size.
PART = 8 << 20
# A file that is to be converted is there twice for a while. The new one is mostly smaller.
ROOM = 2
# How many seconds the list may take to begin. CELLxGENE makes it anew for each that asks, which was
# seen to take from 10 to 30.
PATIENCE = 120
# What a connection that is lost comes as.
LOST = (urllib.error.URLError, TimeoutError, ConnectionError, ssl.SSLError, http.client.HTTPException)


class Failed(Exception):
    """Something to tell the user as it is."""


# -- the list ------------------------------------------------------------------------------


def refresh(room: Path, report, now: bool = False, url: str = LIST) -> bool:
    """Fetches the list if it is old, or `now`, and says whether it did."""
    kept = room / "list.json"
    if not now and kept.is_file() and time.time() - kept.stat().st_mtime < FRESH:
        return False
    try:
        with _awaited(url, report) as answer:
            total, came = int(answer.headers.get("Content-Length") or 0), bytearray()
            while block := answer.read(1 << 18):
                came += block
                report("Getting the list of datasets", len(came) / total if total else None)
        if total and len(came) != total:
            raise ConnectionError("the list did not come whole")
        datasets = [one for each in json.loads(came) if (one := _slim(each))]
    except TimeoutError as error:
        raise Failed(f"CELLxGENE did not answer within {PATIENCE} seconds.") from error
    except (OSError, ValueError, http.client.HTTPException) as error:
        why = getattr(error, "reason", error)
        raise Failed("CELLxGENE cannot be reached. Check the connection to the internet. "
                     f"({getattr(why, 'strerror', None) or why})") from error
    if not datasets:
        raise Failed("CELLxGENE sent a list without datasets.")
    datasets.sort(key=lambda one: one["published"], reverse=True)
    _put(json.dumps(datasets, ensure_ascii=False), kept)
    return True


def _awaited(url: str, report):
    """Opens the list, and says meanwhile that it is waited for. `report` can end that, as it does when a
    dataset is to be downloaded."""
    came = []

    def ask() -> None:
        try:
            came.append(_open(url, patience=PATIENCE))
        except Exception as error:  # noqa: BLE001 (it is raised where it is waited for)
            came.append(error)

    # It does not keep the engine from ending.
    asking = threading.Thread(target=ask, daemon=True)
    asking.start()
    while asking.is_alive():
        report("Waiting for CELLxGENE to send its list")
        asking.join(0.5)
    if isinstance(came[0], Exception):
        raise came[0]
    return came[0]


def _slim(each: dict) -> dict | None:
    """What is shown of a dataset, or needed to download and to cite it. The rest is most of the list."""
    file = next((a for a in each.get("assets") or () if a.get("filetype") == "H5AD"), None)
    version = str(each.get("dataset_version_id") or "")
    if not file or not file.get("filesize") or not str(file.get("url")).startswith(FILES) or not is_version(version):
        return None

    def labels(key: str) -> list[str]:
        return [one["label"] for one in each.get(key) or ()]

    return {
        "version": version, "title": each.get("title") or version, "paper": each.get("collection_doi_label"),
        "doi": each.get("collection_doi"), "collection": each.get("collection_name") or "",
        "page": f"https://cellxgene.cziscience.com/collections/{each.get('collection_id')}",
        "tissue": labels("tissue"), "disease": labels("disease"), "organism": labels("organism"),
        "assay": labels("assay"), "cells": each.get("cell_count") or 0, "size": file["filesize"], "url": file["url"],
        "published": each.get("published_at") or "",
    }


def is_version(text: str) -> bool:
    """Whether this can name a folder of ours."""
    return bool(re.fullmatch(r"[0-9a-fA-F-]{8,64}", text))


def state(room: Path) -> dict:
    """Which datasets are here, how much of others is, how much the disk still takes, and how many times
    its size a dataset needs there."""
    here, parts = {}, {}
    for home in room.iterdir() if room.is_dir() else ():
        if home.name.startswith(".part-"):
            if size := sum(p.stat().st_size for p in _halves(home) if p.is_file()):
                parts[home.name.removeprefix(".part-")] = size
        elif (file := _data(home)) is not None:
            here[home.name] = str(file)
    room.mkdir(parents=True, exist_ok=True)
    return {"here": here, "parts": parts, "free": shutil.disk_usage(room).free, "room": ROOM}


def _halves(part: Path) -> tuple[Path, Path]:
    """The file while it comes, and once it is whole."""
    return part / "source.h5ad.part", part / "source.h5ad"


def _data(home: Path) -> Path | None:
    if not (home / "source.json").is_file():
        return None
    return next((p for p in home.iterdir() if p.suffix in (".cpx", ".h5ad")), None)


# -- one dataset ---------------------------------------------------------------------------


def download(version: str, room: Path, read, lock, report) -> Path:
    """Puts a dataset of the list in the `room` and says where it is. `read` opens a file as the window does,
    with a place for what is made of it, and `lock` holds a file."""
    one = next((o for o in json.loads((room / "list.json").read_text("utf-8")) if o["version"] == version), None)
    if one is None or not is_version(version):
        raise Failed("That dataset is no longer in the list.")
    home, part = room / version, room / f".part-{version}"
    with _held(part, lock):
        if there := _data(home):
            shutil.rmtree(part, ignore_errors=True)
            return there
        coming, whole = _halves(part)
        try:
            _room_for(one, coming, whole)
            if not whole.is_file():
                _fetch(one, coming, part / "part.json", report)
                os.replace(coming, whole)
            # A conversion that was stopped is begun anew.
            with tempfile.TemporaryDirectory(dir=part, ignore_cleanup_errors=True) as place:
                name = _made(one, whole, Path(place), read, report)
                os.replace(Path(place) / "new", home)
        except OSError as error:
            if error.errno in (errno.ENOSPC, errno.EDQUOT):
                raise Failed("The disk is full. Make room, then resume.") from error
            raise
        # Only now is what it was made of not needed.
        shutil.rmtree(part, ignore_errors=True)
    return home / name


def drop(version: str, room: Path, lock) -> None:
    """Deletes what there is of a download that was not finished."""
    if is_version(version) and (part := room / f".part-{version}").is_dir():
        with _held(part, lock):
            shutil.rmtree(part, ignore_errors=True)


@contextlib.contextmanager
def _held(part: Path, lock):
    """Keeps a download to oneself: two that write to one file would spoil it."""
    part.mkdir(parents=True, exist_ok=True)
    with open(part / "lock", "a") as held:
        if not lock(held):
            raise Failed("It is being downloaded in another window.")
        yield


def _room_for(one: dict, coming: Path, whole: Path) -> None:
    have = one["size"] if whole.is_file() else coming.stat().st_size if coming.is_file() else 0
    needed, free = ROOM * one["size"] - have, shutil.disk_usage(coming.parent).free
    if free < needed:
        raise Failed(f"Needs {_large(needed)}, {_large(free)} free.")


def _fetch(one: dict, coming: Path, note: Path, report) -> None:
    """Downloads a file, or the rest of it, and checks that it is whole."""
    size = one["size"]
    try:
        with _open(one["url"], method="HEAD") as answer:
            now = {"url": one["url"], "etag": answer.headers.get("ETag")}
            checksum, length = answer.headers.get("x-amz-checksum-crc32"), answer.headers.get("Content-Length")
        if length is not None and int(length) != size:
            raise Failed("CELLxGENE has another file for this dataset now. Get the list again.")
        have = coming.stat().st_size if coming.is_file() else 0
        # Without a tag it cannot be told whether what is here is of the same file.
        if have > size or now["etag"] is None or _noted(note) != now:
            coming.unlink(missing_ok=True)
            have = 0
            _put(json.dumps(now), note)
        if have < size:
            rest = {"Range": f"bytes={have}-", "If-Range": now["etag"]} if have else {}
            with _open(one["url"], **rest) as answer:
                if have and not (answer.status == 206 and
                                 (answer.headers.get("Content-Range") or "").startswith(f"bytes {have}-")):
                    have = 0  # All of it comes, not the rest.
                if not have and answer.headers.get("ETag") != now["etag"]:
                    raise Failed("CELLxGENE has another file for this dataset now. Try again.")
                with open(coming, "ab" if have else "wb") as out:
                    said = 0.0
                    while block := answer.read(1 << 18):
                        out.write(block)
                        have += len(block)
                        if (moment := time.monotonic()) - said > 0.2:
                            said = moment
                            report(f"Downloading {_of(have, size)}", have / size)
                    out.flush()
                    os.fsync(out.fileno())
    except urllib.error.HTTPError as error:
        raise Failed(f"CELLxGENE answered {error.code} for this dataset. Try again later.") from error
    except LOST as error:
        raise Failed("The download was cut off. Check the connection to the internet, then resume. "
                     f"({getattr(error, 'reason', error)})") from error
    if have < size:
        raise Failed("The download was cut off. Resume it.")
    if have > size or not _is_right(coming, checksum, report):
        coming.unlink()
        raise Failed("What arrived is not what CELLxGENE has. Download it again.")


def _is_right(file: Path, checksum: str | None, report) -> bool:
    """Whether a file has the checksum its server gave. Of a larger one that is made of those of its parts, as
    in `KWeuHw==-2`. CELLxGENE does not promise any, and without one only the size was compared."""
    if not checksum:
        return True
    parts, whole, size = [], 0, file.stat().st_size
    with open(file, "rb") as source:
        while block := source.read(PART):
            report("Checking the file", source.tell() / size)
            parts.append(zlib.crc32(block).to_bytes(4, "big"))
            whole = zlib.crc32(block, whole)
    if "-" not in checksum:
        return base64.b64encode(whole.to_bytes(4, "big")).decode() == checksum
    if int(checksum.rsplit("-", 1)[1]) != len(parts):
        return True  # Its parts are of another size, so it cannot be compared.
    return f"{base64.b64encode(zlib.crc32(b''.join(parts)).to_bytes(4, 'big')).decode()}-{len(parts)}" == checksum


def _made(one: dict, whole: Path, place: Path, read, report) -> str:
    """Makes the folder `new` in a `place`, with the data and where they are from, and says what the data are called.
    They are converted as the window reads the file, so that nothing it finds in it is lost."""
    import cytoplex as cp

    report("Converting")
    new, seen, stem = place / "new", place / "seen", _named(one["title"])
    for folder in (new, seen):
        folder.mkdir()
    with contextlib.closing(read(whole, seen)) as data:
        told = {"notes": data.notes, "count": [data.raw.count_cells(), data.raw.count_features()]}
        # Velocities go with the map in the file, and are taken out for another only of an .h5ad.
        keep = bool(data.velocities())
        name = f"{stem}.h5ad" if keep else f"{stem}.cpx"
        original = _said(f"{stem}.h5ad")
        code = ["import os", "import urllib.request", f"if not os.path.exists({original}):",
                f"    # {one['title']}, {_large(one['size'])}".replace("\n", " "),
                f"    urllib.request.urlretrieve({_said(one['url'])}, {_said(stem + '.h5ad.part')})",
                f"    os.replace({_said(stem + '.h5ad.part')}, {original})"]
        if not keep:
            lines = data.reading(stem)
            # The groups that are numbers are told anew of what is converted.
            lines = lines[:len(lines) - len(data.numbered)]
            code += [line.replace(_said(str(whole)), original) for line in lines]
            code.append(f"atlas.sink_zarr({_said(name)}, overwrite=True)")
            cp.scan(data.source, **data.scan_arguments).sink_zarr(
                new / name, progress=lambda done, all: report("Converting", done / max(all, 1)))
    if keep:
        os.link(whole, new / name)
    else:
        again = place / "again"
        again.mkdir()
        with contextlib.closing(read(new / name, again)) as data:
            if told["count"] != [data.raw.count_cells(), data.raw.count_features()]:
                raise Failed("The dataset could not be converted whole.")
    (new / "source.json").write_text(json.dumps(
        {**{k: one[k] for k in ("version", "title", "paper", "doi", "collection", "page", "url")},
         "day": datetime.date.today().isoformat(), "notes": told["notes"], "code": code},
        ensure_ascii=False, indent=2), "utf-8")
    # The analysis of a file is found by its time and size too: the same dataset has the same again.
    with contextlib.suppress(ValueError):
        stamp = datetime.datetime.fromisoformat(one["published"]).timestamp()
        os.utime(new / name, (stamp, stamp))
    for file in new.iterdir():
        with open(file, "rb") as written:
            os.fsync(written.fileno())
    return name


def told_of(path: Path, room: Path) -> dict | None:
    """Where a dataset is from, if it was downloaded here."""
    if path.resolve().parent.parent != room.resolve():
        return None
    try:
        return json.loads(path.with_name("source.json").read_text("utf-8"))
    except (OSError, ValueError):
        return None


def tidy(room: Path, days: int, used, lock) -> None:
    """Drops datasets that were not opened for so many days and are not `used`, and downloads that were given up."""
    for home in room.iterdir() if room.is_dir() else ():
        if home.name.startswith(".part-"):
            last = max((p.stat().st_mtime for p in (home, *_halves(home)) if p.exists()), default=0)
            if last < time.time() - GIVEN_UP:
                with contextlib.suppress(Failed):
                    drop(home.name.removeprefix(".part-"), room, lock)
        elif (file := _data(home)) and home.stat().st_mtime < time.time() - days * 86400 and not used(file):
            shutil.rmtree(home, ignore_errors=True)


# -- words and files -----------------------------------------------------------------------


def _named(title: str) -> str:
    """A title as the name of a file."""
    name = re.sub(r'[\x00-\x1f/\\:*?"<>|]+', "-", title).strip(" .-")
    return name.encode()[:120].decode(errors="ignore").strip() or "dataset"


def _large(size: float) -> str:
    return f"{size / 1e9:.1f} GB" if size >= 1e9 else f"{max(size / 1e6, 1):.0f} MB"


def _of(have: int, size: int) -> str:
    unit, by = ("GB", 1e9) if size >= 1e9 else ("MB", 1e6)
    return f"{have / by:.{1 if unit == 'GB' else 0}f} of {_large(size)}"


def _said(value) -> str:
    """Text as Python code."""
    return json.dumps(value, ensure_ascii=False)


def _noted(note: Path) -> dict | None:
    try:
        return json.loads(note.read_text("utf-8"))
    except (OSError, ValueError):
        return None


def _put(text: str, target: Path) -> None:
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name(f".{target.name}-{os.getpid()}-{threading.get_ident()}")
    part.write_text(text, "utf-8")
    os.replace(part, target)


def _open(url: str, method: str = "GET", patience: float = 30, **headers: str):
    headers = {"User-Agent": "cellview", "x-amz-checksum-mode": "ENABLED",
               **headers}
    asked = urllib.request.Request(url, headers=headers, method=method)
    return urllib.request.urlopen(asked, timeout=patience)  # noqa: S310
