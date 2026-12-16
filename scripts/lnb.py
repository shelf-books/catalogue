#!/usr/bin/env python3
"""Page the Lithuanian national library's LIBIS records (data.gov.lt) to gzipped JSONL."""

import argparse
import gzip
import json
import os
import time
import urllib.parse
import urllib.request

BASE = "https://get.data.gov.lt/datasets/gov/lnb/bibliografiniai_irasai/Irasas"
AGENT = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Firefox/140.0"
CLASSES = ("821", "929")
PAGE = 1000
RETRIES = 6
DROPPED = ("_type", "_id", "_revision", "_base")


def fetch(query):
    url = BASE + "?" + urllib.parse.quote(query, safe='=&()",.')
    request = urllib.request.Request(url, headers={"User-Agent": AGENT})
    for attempt in range(RETRIES):
        try:
            with urllib.request.urlopen(request, timeout=300) as response:
                return json.load(response)
        except OSError:
            time.sleep(30 * (attempt + 1))
    raise RuntimeError(f"LIBIS page {url} unreachable")


def pages(udc):
    query = f'leidinio_tipas="Knyga"&leidinio_udk.startswith("{udc}")&limit({PAGE})'
    token = None
    while True:
        page = fetch(query + (f'&page("{token}")' if token else ""))
        yield page["_data"]
        token = page.get("_page", {}).get("next")
        if not token or not page["_data"]:
            return


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output")
    output = parser.parse_args().output

    count = 0
    with gzip.open(output + ".part", "wt", encoding="utf-8") as file:
        for udc in CLASSES:
            for records in pages(udc):
                for record in records:
                    kept = {key: value for key, value in record.items() if key not in DROPPED}
                    file.write(json.dumps(kept, ensure_ascii=False) + "\n")
                count += len(records)
                print(f"{udc}: {count} records", flush=True)
    os.replace(output + ".part", output)


if __name__ == "__main__":
    main()
