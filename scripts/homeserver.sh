#!/usr/bin/env bash
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

# Builds a release on the homeserver from the extracts of a GitHub run, and publishes it:
#   scripts/homeserver.sh start <run id> [languages that may lose books]
#   scripts/homeserver.sh publish
# They run `build` and `upload` there, which go on when this computer is off.
set -euo pipefail

host=root@homeserver
directory=/srv/catalogue
export GH_REPO=shelf-books/catalogue

run_there() {
  tar --create scripts .github/CHANGELOG.md |
    ssh "$host" "mkdir -p $directory && cd $directory && tar -x
    setsid nohup bash scripts/homeserver.sh $* > $1.log 2>&1 &"
  echo "ssh $host tail -f $directory/$1.log"
}

start() {
  local hour
  hour=$(date -u +%-H)
  if ((hour < 2 || hour >= 22)); then
    echo "The homeserver may restart at 02:00 UTC: start between 02:00 and 22:00." >&2
    exit 1
  fi
  run_there build "$@"
}

publish() {
  local release
  release=$(ssh "$host" "[ -e $directory/done ] && cat $directory/release") ||
    { echo "No finished build." >&2; exit 1; }
  grep -qx "## $release" .github/CHANGELOG.md ||
    { echo "The changelog lacks $release." >&2; exit 1; }
  run_there upload
}

use_token() {
  GH_TOKEN=$(cat /etc/shelf-build/github-token)
  export GH_TOKEN
}

add_swap() {
  if [ ! -e swap ]; then
    fallocate -l 32G swap && chmod 600 swap && mkswap swap
  fi
  grep -q "$directory/swap" /proc/swaps || swapon swap
}

# Every job of the run must have succeeded, or its extract be in extra/.
check_run() {
  local failed name
  failed=$(gh run view "$1" --json jobs \
    --jq '.jobs[] | select(.conclusion != "success") | .name')
  while read -r name; do
    [[ $name =~ ^extract\ \((.+)\)$ && -e extra/${BASH_REMATCH[1]}.records.gz ]] && continue
    echo "Run $1 lacks $name." >&2
    exit 1
  done < <(printf %s "${failed:+$failed$'\n'}")
}

build() {
  local run=$1 release
  use_token
  check_run "$run"
  add_swap
  rm -rf output app export done work/artifacts work/extracts work/wikidata work/build
  mkdir -p work/extracts work/openlibrary

  release=$(date -u +%F)
  if gh release view "catalogue-$release" > /dev/null 2>&1; then
    release=$release-$(gh run view "$run" --json number --jq .number)
  fi
  echo "$release" > release

  TMPDIR=$PWD/work gh run download "$run" --dir work/artifacts
  mv work/artifacts/extract-*/*.records.gz work/extracts
  if compgen -G 'extra/*.records.gz' > /dev/null; then
    cp extra/*.records.gz work/extracts
  fi
  mv work/artifacts/wikidata work/wikidata
  install work/artifacts/catalogue/catalogue catalogue
  if [ -e extra/catalogue ]; then install extra/catalogue catalogue; fi

  bash scripts/openlibrary.sh work/openlibrary
  bash scripts/build.sh ./catalogue "$release" "${@:2}"
  touch done
}

notes_of() {
  awk -v heading="## $1" '/^## / {found = $0 == heading; next} found' .github/CHANGELOG.md
  echo "books.bin is in parts of 256 MiB (books.json), app catalogues in manifest.json."
}

upload() {
  local release
  release=$(cat release)
  use_token
  gh release create "catalogue-$release" --title "Catalogue $release" \
    --notes "$(notes_of "$release")" --draft output/books.* app/*.bin app/*.json
  gh release edit "catalogue-$release" --draft=false --latest
  echo "published catalogue-$release"
  # A release of its own, as dl.shlf.bid mirrors every file of the others.
  gh release create "export-$release" --title "Books as JSON $release" --draft \
    --notes "The books of catalogue-$release, one per line. Fields: docs/format.md.
Sources and their licences, to credit when passing the data on: docs/pipeline.md." \
    export/*.jsonl.gz
  gh release edit "export-$release" --draft=false --latest=false
  echo "published export-$release"
}

"$@"
