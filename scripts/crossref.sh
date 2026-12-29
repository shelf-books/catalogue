#!/usr/bin/env bash
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

# Harvests the books with an ISBN from Crossref, the registry of DOIs, as JSON lines.
# Started again, it continues with the first missing year:
#   scripts/crossref.sh <work dir> <output>.jsonl.gz
set -euo pipefail

work=$1
output=$2
mkdir -p "$work"

FIRST_YEAR=1970
# Abstracts are left out, as publishers may hold rights in them.
FIELDS=ISBN,title,subtitle,author,publisher,published,type,DOI

fetch() {
  curl --fail --location --silent --show-error --compressed --max-time 300 --retry 8 \
    --retry-delay 30 --retry-all-errors --user-agent "shelf-books catalogue" \
    --get --output "$work/page.json" https://api.crossref.org/works --data rows=1000 \
    --data-urlencode "select=$FIELDS" --data-urlencode "filter=$1" \
    --data-urlencode "cursor=$2"
}

harvest() {
  local type=$1 year=$2 cursor="*"
  : > "$work/partial"
  while true; do
    fetch "type:$type,from-pub-date:$year,until-pub-date:$year" "$cursor"
    [ "$(jq '.message.items | length' "$work/page.json")" -gt 0 ] || break
    jq --compact-output '.message.items[] | select(.ISBN)' "$work/page.json" |
      gzip >> "$work/partial"
    cursor=$(jq --raw-output '.message["next-cursor"]' "$work/page.json")
    sleep 1
  done
  mv "$work/partial" "$work/$type-$year.gz"
}

for type in monograph book edited-book reference-book; do
  for year in $(seq $(($(date +%Y) + 1)) -1 "$FIRST_YEAR"); do
    [ -e "$work/$type-$year.gz" ] || harvest "$type" "$year"
  done
done
cat "$work"/*-[0-9]*.gz > "$output"
