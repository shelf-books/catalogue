#!/usr/bin/env python3
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

"""Download the Harvard Library bibliographic dataset, answering its Dataverse guestbook.

The guestbook wants a name and an email: set HARVARD_NAME and HARVARD_EMAIL.
"""

import argparse
import concurrent.futures
import hashlib
import json
import os
import pathlib
import shutil
import urllib.request

SERVER = "https://dataverse.harvard.edu/api"
DATASET = f"{SERVER}/datasets/:persistentId/?persistentId=doi:10.7910/DVN/I8L0ZZ"
AGENT = {"User-Agent": "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Firefox/140.0"}


def requested(url, body=None):
    headers = AGENT | ({"Content-Type": "application/json"} if body else {})
    data = json.dumps(body).encode() if body else None
    return urllib.request.urlopen(urllib.request.Request(url, data, headers), timeout=300)


def dumps():
    with requested(DATASET) as response:
        files = json.load(response)["data"]["latestVersion"]["files"]
    data = [entry["dataFile"] for entry in files]
    return [file for file in data if file["filename"].endswith(".bib.xml.gz")]


def md5(path):
    digest = hashlib.md5(usedforsecurity=False)
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def download(file, directory, guestbook):
    target = directory / file["filename"]
    if target.exists() and target.stat().st_size == file["filesize"]:
        return f"{target.name} kept"
    url = f"{SERVER}/access/datafile/{file['id']}"
    with requested(url, {"guestbookResponse": guestbook}) as response:
        signed = json.load(response)["data"]["signedUrl"]
    partial = target.with_name(target.name + ".part")
    with requested(signed) as response, open(partial, "wb") as output:
        shutil.copyfileobj(response, output, 1 << 20)
    if partial.stat().st_size != file["filesize"] or md5(partial) != file["md5"]:
        raise RuntimeError(f"{target.name}: size or md5 mismatch")
    partial.rename(target)
    return f"{target.name} {file['filesize']} bytes"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=pathlib.Path)
    parser.add_argument("--parallel", type=int, default=6)
    arguments = parser.parse_args()

    guestbook = {
        "name": os.environ["HARVARD_NAME"],
        "email": os.environ["HARVARD_EMAIL"],
        "institution": os.environ.get("HARVARD_INSTITUTION", "Independent"),
        "position": os.environ.get("HARVARD_POSITION", "Developer"),
    }
    directory = arguments.directory
    directory.mkdir(parents=True, exist_ok=True)
    files = dumps()
    with concurrent.futures.ThreadPoolExecutor(arguments.parallel) as pool:
        jobs = [pool.submit(download, file, directory, guestbook) for file in files]
        for done in concurrent.futures.as_completed(jobs):
            print(done.result(), flush=True)
    print(f"{len(files)} files in {directory}")


if __name__ == "__main__":
    main()
