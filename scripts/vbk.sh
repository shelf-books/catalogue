#!/usr/bin/env bash
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

# Harvests the Latvian books of the union catalogue (VBK) whose ISBN the national library
# (LNB) lacks, as MARCXML. Started again, it continues where it stopped:
#   scripts/vbk.sh <work dir> <output>.xml.gz <LNB dump>.xml...
set -euo pipefail
export LC_ALL=C

work=$1
output=$2
dumps=("${@:3}")
mkdir -p "$work/years" "$work/records"

RECORDS=https://vbk.gov.lv/public/opendata/records
LANGUAGE=lav
# Libraries also file foreign books under Latvian, so only ISBNs of Latvia count.
LATVIA='^99(34|84)'
# Books have ISBNs from 1970 on.
FIRST_YEAR=1970
PAGE_SIZE=100
# The server refuses later pages, and more than 30 requests a minute.
LAST_PAGE=100
PAUSE=2.1

fetch() {
  sleep "$PAUSE"
  curl --fail --silent --show-error --retry 10 --retry-delay 60 --retry-all-errors \
    --max-time 120 "$RECORDS$1"
}

list_year() {
  local year=$1 page=1 pages=1 answer
  while ((page <= pages)); do
    answer=$(fetch "?lang=$LANGUAGE&year=$year&page=$page")
    pages=$((($(jq .totalRecords <<< "$answer") + PAGE_SIZE - 1) / PAGE_SIZE))
    if ((pages > LAST_PAGE)); then
      echo "$year has more records than the server gives out." >&2
      exit 1
    fi
    jq --compact-output '.records[]' <<< "$answer"
    page=$((page + 1))
  done
}

# The nine digits that ISBN-10 and ISBN-13 share, from lines of `<ISBN> <anything>`.
isbn_cores() {
  sed -nE 's/^978([0-9]{9})[0-9]( |$)/\1\2/p; s/^([0-9]{9})[0-9X]( |$)/\1\2/p'
}

# One `<ISBN core> <id> <year> <language>` for every ISBN the dumps lack.
missing_books() {
  grep -ohE '[0-9][0-9-]{8,15}[0-9X]' \
    "${dumps[@]}" | tr -d - | isbn_cores | sort -u > "$work/known"
  cat "$work"/years/*.jsonl |
    jq --raw-output 'select(.isbn) |
      (if .title | test("^\\W*\\p{Cyrillic}") then "rus" else "lav" end) as $language |
      "\(.isbn | gsub("-"; "") | split(" ")[0]) \(.id) \(.year) \($language)"' |
    isbn_cores | grep -E "$LATVIA" | sort -u -k 1,1 |
    join -v 1 - "$work/known"
}

# The records lack field 008, which holds the year and the language.
fetch_record() {
  local fixed="000000s$2    xx            000 | $3  "
  fetch "/$1?format=marcxml" | tr -d '\r\n' |
    sed "s#</leader>#&<controlfield tag=\"008\">$fixed</controlfield>#; s#> *<#><#g"
  echo
}

for ((year = $(date +%Y) + 1; year >= FIRST_YEAR; year--)); do
  file=$work/years/$year.jsonl
  [ ! -e "$file" ] || continue
  list_year "$year" > "$file.part"
  mv "$file.part" "$file"
  echo "$year: $(wc -l < "$file")"
done

missing_books > "$work/missing"
echo "$(wc -l < "$work/missing") books to fetch"
while read -r _ id year language; do
  file=$work/records/$id.xml
  [ ! -e "$file" ] || continue
  fetch_record "$id" "$year" "$language" > "$file.part"
  mv "$file.part" "$file"
done < "$work/missing"

find "$work/records" -name '*.xml' -exec cat {} + | gzip > "$output"
echo "harvested $(zcat "$output" | wc -l) records"
