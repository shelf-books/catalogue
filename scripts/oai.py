#!/usr/bin/env python3
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

"""Harvest the MARCXML records of an OAI-PMH repository into one gzipped file.

Date windows are harvested in parallel: a window with more than one page splits in
halves down to an hour, and a window whose pages fail starts over, since its
resumption token may have expired. A window that always fails splits down to a second.
"""

import argparse
import concurrent.futures
import datetime
import gzip
import http.client
import os
import re
import threading
import time
import urllib.parse
import urllib.request

AGENT = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Firefox/140.0"
RETRIES = 5
WINDOW_ATTEMPTS = 3
SMALLEST = datetime.timedelta(hours=1)
SECOND = datetime.timedelta(seconds=1)
METADATA = re.compile(r"<metadata>(.*?)</metadata>", re.S)
MARC = re.compile(r"<(?:marc:)?leader>.*</(?:marc:)?(?:data|control)field>", re.S)
TOKEN = re.compile(r"<resumptionToken[^>]*>([^<]+)</resumptionToken>")
EARLIEST = re.compile(r"<earliestDatestamp>(\d{4}-\d{2}-\d{2})")
BETWEEN_TAGS = re.compile(r">\s+<")


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": AGENT})
    for attempt in range(RETRIES):
        try:
            with urllib.request.urlopen(request, timeout=300) as response:
                return response.read().decode("utf-8")
        except (OSError, http.client.HTTPException):
            time.sleep(30 * (attempt + 1))
    raise RuntimeError(f"OAI page {url} unreachable")


def records(text):
    for metadata in METADATA.findall(text):
        marc = MARC.search(metadata)
        if marc:
            yield "<record>" + BETWEEN_TAGS.sub("><", marc.group()) + "</record>\n"


def stamp(moment):
    return moment.strftime("%Y-%m-%dT%H:%M:%SZ")


def halves(start, end):
    middle = start + (end - start) // SECOND // 2 * SECOND
    return [(start, middle), (middle + SECOND, end)]


class Harvest:
    def __init__(self, arguments, output):
        self.arguments = arguments
        self.output = output
        self.lock = threading.Lock()
        self.windows = self.kept = 0

    def page(self, query):
        text = fetch(self.arguments.base + "?" + urllib.parse.urlencode(query))
        token = TOKEN.search(text)
        return list(records(text)), token and token.group(1)

    def write(self, found):
        with self.lock:
            self.output.writelines(found)
            self.windows, self.kept = self.windows + 1, self.kept + len(found)
            if self.windows % 100 == 0:
                print(f"{self.windows} windows, {self.kept} records", flush=True)

    def window(self, start, end):
        query = {"verb": "ListRecords", "metadataPrefix": self.arguments.prefix}
        query |= {"from": stamp(start), "until": stamp(end)}
        if self.arguments.set:
            query["set"] = self.arguments.set
        found, token = self.page(query)
        if token and end - start > SMALLEST:
            return halves(start, end)
        while token:
            more, token = self.page({"verb": "ListRecords", "resumptionToken": token})
            found.extend(more)
        self.write(found)
        return []

    def attempted(self, start, end):
        for _ in range(WINDOW_ATTEMPTS):
            try:
                return self.window(start, end)
            except RuntimeError:
                print(f"{stamp(start)} to {stamp(end)} failed", flush=True)
        if end - start <= SECOND:
            raise RuntimeError(f"{stamp(start)} cannot be harvested")
        return halves(start, end)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base")
    parser.add_argument("prefix")
    parser.add_argument("output")
    parser.add_argument("--set")
    parser.add_argument("--parallel", type=int, default=8)
    arguments = parser.parse_args()

    earliest = EARLIEST.search(fetch(arguments.base + "?verb=Identify")).group(1)
    start = datetime.datetime.fromisoformat(earliest)
    end = datetime.datetime.now(datetime.UTC).replace(tzinfo=None, microsecond=0)
    partial = arguments.output + ".part"
    with gzip.open(partial, "wt", encoding="utf-8") as output:
        harvest = Harvest(arguments, output)
        with concurrent.futures.ThreadPoolExecutor(arguments.parallel) as pool:
            pending = {pool.submit(harvest.attempted, start, end)}
            while pending:
                done, pending = concurrent.futures.wait(
                    pending, return_when=concurrent.futures.FIRST_COMPLETED
                )
                for future in done:
                    parts = future.result()
                    pending |= {pool.submit(harvest.attempted, *part) for part in parts}
    os.replace(partial, arguments.output)
    print(f"{harvest.kept} records", flush=True)


if __name__ == "__main__":
    main()
