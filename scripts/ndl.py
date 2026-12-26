#!/usr/bin/env python3
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

"""Filter the NDL full OAI-PMH dump to its own literary books as gzipped JSONL."""

import argparse
import concurrent.futures
import gzip
import json
import os
import re
import time
import urllib.request
import xml.etree.ElementTree as ElementTree

LIST = "https://ndlsearch.ndl.go.jp/files/oaipmhAllData/xmlList.txt"
AGENT = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Firefox/140.0"
RETRIES = 4
NAMESPACES = {
    "rdf": "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
    "dc": "http://purl.org/dc/elements/1.1/",
    "dcterms": "http://purl.org/dc/terms/",
    "dcndl": "http://ndl.go.jp/dcndl/terms/",
    "foaf": "http://xmlns.com/foaf/0.1/",
}
DATATYPE = "{http://www.w3.org/1999/02/22-rdf-syntax-ns#}datatype"
LITERARY = re.compile(r'terms/NDC\d*">(?:9|28[0-79]|726\.[16])|<rdf:value>漫画</rdf:value>')
GRAPH = re.compile(r"<rdf:RDF .*?</rdf:RDF>", re.S)
VALUE = "rdf:Description/rdf:value"


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": AGENT})
    for attempt in range(RETRIES):
        try:
            with urllib.request.urlopen(request, timeout=300) as response:
                return response.read()
        except OSError:
            time.sleep(30 * (attempt + 1))
    raise RuntimeError(f"NDL dump {url} unreachable")


def values(resource, path):
    texts = (element.text for element in resource.findall(path, NAMESPACES))
    return [text.strip() for text in texts if text and text.strip()]


def typed(resource, path, kind):
    elements = resource.findall(path, NAMESPACES)
    chosen = [element for element in elements if element.get(DATATYPE, "").endswith(kind)]
    return [element.text.strip() for element in chosen if element.text]


def book(record):
    graph = ElementTree.fromstring(GRAPH.search(record).group())
    resource = graph.find("dcndl:BibResource", NAMESPACES)
    kinds = ("NDC10", "NDC9", "NDC8")
    classes = [typed(resource, "dc:subject", f"/{kind}") for kind in kinds]
    return {
        "id": typed(resource, "dcterms:identifier", "/NDLBibID"),
        "isbns": typed(resource, "dcterms:identifier", "/ISBN"),
        "title": values(resource, "dcterms:title"),
        "series": values(resource, f"dcndl:seriesTitle/{VALUE}"),
        "volume": values(resource, f"dcndl:volume/{VALUE}"),
        "creators": values(resource, "dc:creator"),
        "publisher": values(resource, "dcterms:publisher/foaf:Agent/foaf:name"),
        "issued": values(resource, "dcterms:issued"),
        "classes": [code for kind in classes for code in kind],
        "subjects": values(resource, f"dcterms:subject/{VALUE}"),
        "genres": values(resource, f"dcndl:genre/{VALUE}"),
        "audience": values(resource, "dcterms:audience"),
        "languages": values(resource, "dcterms:language"),
        "originals": values(resource, "dcndl:originalLanguage"),
        "descriptions": values(resource, "dcterms:description"),
        "price": values(resource, "dcndl:price"),
    }


def books(url):
    text = gzip.decompress(fetch(url)).decode("utf-8")
    records = text.split("<record>")[1:]
    national = (
        record
        for record in records
        if "iss-ndl-opac-national" in record and 'ndltype/Book"' in record
    )
    literary = (book(record) for record in national if LITERARY.search(record))
    return [json.dumps(found, ensure_ascii=False) for found in literary if found["isbns"]]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output")
    parser.add_argument("--workers", type=int, default=8)
    arguments = parser.parse_args()

    urls = fetch(LIST).decode("utf-8").split()
    kept = 0
    partial = arguments.output + ".part"
    with gzip.open(partial, "wt", encoding="utf-8") as output:
        with concurrent.futures.ThreadPoolExecutor(arguments.workers) as pool:
            for done, lines in enumerate(pool.map(books, urls), 1):
                output.writelines(line + "\n" for line in lines)
                kept += len(lines)
                if done % 500 == 0:
                    print(f"{done}/{len(urls)} files, {kept} books", flush=True)
    os.replace(partial, arguments.output)
    print(f"{kept} books", flush=True)


if __name__ == "__main__":
    main()
