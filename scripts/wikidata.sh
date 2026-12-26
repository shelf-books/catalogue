#!/usr/bin/env bash
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

# Runs scripts/wikidata/*.rq on QLever into <output dir>/<name>.tsv, labels per language.
set -euo pipefail

output=$1
queries=$(dirname "$0")/wikidata
endpoint=https://qlever.dev/api/wikidata
languages="en de fr es et sv pl cs ko fi ja lv pt ru it te hi zh nl da nb hu ro tr hr ca
  el uk bg sr ar he"

fetch() {
  curl --fail --location --retry 15 --retry-delay 20 --retry-all-errors --max-time 120 \
    --silent --show-error --header "Accept: text/tab-separated-values" \
    --data-urlencode "query=$2" --output "$output/part.tsv" "$endpoint"
  cat "$output/part.tsv" >> "$output/$1.tsv"
  rm "$output/part.tsv"
}

mkdir -p "$output"
for query in "$queries"/*.rq; do
  name=$(basename "$query" .rq)
  : > "$output/$name.tsv"
  if grep -q LANGUAGE "$query"; then
    for language in $languages; do
      fetch "$name" "$(sed "s/LANGUAGE/$language/" "$query")"
    done
  else
    fetch "$name" "$(cat "$query")"
  fi
  echo "$name: $(wc -l < "$output/$name.tsv") rows"
done
