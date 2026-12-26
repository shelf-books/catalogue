#!/usr/bin/env bash
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

# Downloads the Open Library dumps into <output dir>, all at once and each in parallel
# ranges: archive.org serves one connection at well under 1 MB/s. Keeps files of the same
# size.
set -euo pipefail

output=$1
parts=16
mkdir -p "$output"

fetch() {
  curl --fail --location --retry 10 --retry-delay 10 --retry-all-errors --silent \
    --show-error "$@"
}

download() {
  local file=$output/ol_dump_$1_latest.txt.gz
  local url size length
  url=$(fetch --head --output /dev/null --write-out '%{url_effective}' \
    "https://openlibrary.org/data/ol_dump_$1_latest.txt.gz")
  size=$(fetch --head "$url" | tr -d '\r' | awk 'tolower($1) == "content-length:" {print $2}')
  [ "$(stat -c %s "$file" 2> /dev/null)" != "$size" ] || return 0
  length=$(( (size + parts - 1) / parts ))
  for part in $(seq 0 $((parts - 1))); do
    local start=$((part * length))
    local end=$((start + length - 1 < size - 1 ? start + length - 1 : size - 1))
    fetch --range "$start-$end" --output "$file.$part" "$url" &
  done
  wait
  for part in $(seq 0 $((parts - 1))); do
    cat "$file.$part" >> "$file.partial"
    rm "$file.$part"
  done
  [ "$(stat -c %s "$file.partial")" -eq "$size" ]
  mv "$file.partial" "$file"
  echo "$1: $size bytes"
}

downloads=()
for name in editions works authors covers_metadata ratings reading-log redirects; do
  download "$name" &
  downloads+=($!)
done
for download in "${downloads[@]}"; do
  wait "$download"
done
