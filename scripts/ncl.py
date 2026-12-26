#!/usr/bin/env python3
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

"""Download Taiwan NCL new-title notices (ISBN applications) as one JSONL file."""

import argparse
import csv
import datetime
import io
import json
import time
import urllib.error
import urllib.request

URL = "https://isbn.ncl.edu.tw/NEW_ISBNNet/opendata/{}_isbn.csv"
DATASET = "https://data.gov.tw/api/v2/rest/dataset/6730"
AGENT = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Firefox/140.0"
FIRST_MONTH = (2024, 1)
RETRIES = 4
COLUMNS = {
    "isbn": "ISBN",
    "title": "申請書名",
    "author": "作者",
    "publisher": "出版機構",
    "date": "預訂出版日",
    "audience": "適讀對象",
    "type": "資料類型",
    "shelf": "建議上架分類",
    "language": "作品語文",
    "subject": "圖書主題",
    "keywords": "關鍵字",
}


def months(today):
    year, month = FIRST_MONTH
    while (year, month) <= (today.year, today.month):
        yield f"{year}{month:02d}"
        year, month = (year + 1, 1) if month == 12 else (year, month + 1)


def published():
    text = fetch(DATASET)
    resources = json.loads(text)["result"]["distribution"]
    return [resource["resourceDownloadUrl"] for resource in resources]


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": AGENT})
    for attempt in range(RETRIES):
        try:
            with urllib.request.urlopen(request, timeout=120) as response:
                return response.read().decode("utf-8-sig")
        except urllib.error.HTTPError as error:
            if error.code == 404:
                return None
            time.sleep(30 * (attempt + 1))
    raise RuntimeError(f"NCL notices {url} unreachable")


def notices(text):
    for row in csv.DictReader(io.StringIO(text)):
        notice = {key: (row.get(column) or "").strip() for key, column in COLUMNS.items()}
        if notice["isbn"]:
            yield notice


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output")
    arguments = parser.parse_args()

    monthly = [URL.format(month) for month in months(datetime.date.today())]
    urls = list(dict.fromkeys(monthly + published()))
    latest = {}
    for url in urls:
        text = fetch(url)
        if text is None:
            continue
        for notice in notices(text):
            latest[notice["isbn"]] = notice
        print(url, len(latest), flush=True)

    with open(arguments.output, "w", encoding="utf-8") as output:
        for notice in latest.values():
            output.write(json.dumps(notice, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
