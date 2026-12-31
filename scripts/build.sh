#!/usr/bin/env bash
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

# Builds a release from work/extracts, work/openlibrary and work/wikidata: books.bin into
# output, the app catalogues into app. Languages named after the release may lose books.
set -euo pipefail

catalogue=$(realpath "$1")
release=$2
shrinking=${*:3}

fetch() {
  curl --fail --location --retry 5 --retry-all-errors --silent --show-error "$@"
}

mkdir -p work/static work/ranks
for name in wikidata.tar.gz gutenberg.rdf.gz translations.tar.gz; do
  fetch --output "work/static/$name" "https://dl.shlf.bid/sources/$name?$(date +%s)"
done
tar -xzf work/static/translations.tar.gz -C work
if [ ! -s work/wikidata/label.tsv ]; then
  mkdir -p work/wikidata
  tar -xzf work/static/wikidata.tar.gz -C work/wikidata --strip-components 1
fi

libraries=()
for file in work/extracts/*.records.gz; do
  name=$(basename "$file" .records.gz)
  case $name in
    loc) names="loc loc_ru loc_it loc_pt loc_hi loc_zh" ;;
    swiss) names="swiss_de swiss_fr swiss_it" ;;
    lnb) names="lnb_lv lnb_ru" ;;
    hbz) names="hbz_de hbz_fr" ;;
    *-electronic) names=${name%-electronic} ;;
    *) names=$name ;;
  esac
  for library in $names; do libraries+=(--library "$library=$PWD/$file"); done
done
"$catalogue" sources --open-library work/openlibrary --wikidata work/wikidata \
  --gutenberg work/static/gutenberg.rdf.gz --translations work/translations \
  "${libraries[@]}" --release "$release" --output output --work work/build
"$catalogue" check output
"$catalogue" export output export

# Ranks of the releases apps still use.
for earlier in 2026-12-03-1 2026-12-12 2026-12-13 2026-12-13-4 2026-12-23; do
  files=https://dl.shlf.bid/catalogue-$earlier
  for id in $(fetch "$files/manifest.json" |
    jq --raw-output '.segments[] | select(.pack == "ranks") | .id'); do
    fetch --output "work/ranks/$id.bin" "$files/$id.bin"
  done
done
fetch https://github.com/shelf-books/catalogue/releases/latest/download/statistics.json |
  jq 'del(.[$ARGS.positional[]])' --args $shrinking > work/ranks/statistics.json
fetch --output work/edits.jsonl https://dl.shlf.bid/edits/edits.jsonl
"$catalogue" app output app "https://dl.shlf.bid/catalogue-$release" work/ranks work/edits.jsonl
