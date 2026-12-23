#!/usr/bin/env bash
# Builds a release on the homeserver, which holds no GitHub token: this computer hands it
# the extracts of a GitHub run and publishes what it built.
#   scripts/homeserver.sh start <run id> [languages that may lose books]
#   scripts/homeserver.sh publish
set -euo pipefail

repository=shelf-books/catalogue
host=root@homeserver
directory=/srv/catalogue
target=x86_64-unknown-linux-gnu
notes="books.bin in parts of 256 MiB (books.json), app catalogues (manifest.json)."

# The address an artifact can be downloaded from for a minute, without a token.
signed() {
  gh auth token | sed 's/^/Authorization: Bearer /' |
    curl --fail --silent --show-error --header @- --output /dev/null \
      --write-out '%{redirect_url}' "$1"
}

start() {
  local run=$1 release hour
  hour=$(date -u +%-H)
  if ((hour < 2 || hour >= 20)); then
    echo "The homeserver may restart at 02:00 UTC: start between 02:00 and 20:00." >&2
    exit 1
  fi
  release=$(date -u +%F)
  if gh release view "catalogue-$release" --repo "$repository" > /dev/null 2>&1; then
    release=$release-$(gh run view "$run" --repo "$repository" --json number --jq .number)
  fi

  CFLAGS="-O3 -march=znver2" \
    RUSTFLAGS="-C target-feature=+crt-static -C target-cpu=znver2" \
    cargo build --release --target "$target"
  ssh "$host" "apk add --quiet --virtual .catalogue bash curl jq coreutils
    cd $directory 2> /dev/null || mkdir -p $directory && cd $directory
    rm -rf output app done work/extracts work/wikidata work/build
    mkdir -p work/extracts work/wikidata work/openlibrary
    if [ ! -e swap ]; then
      fallocate -l 16G swap && chmod 600 swap && mkswap swap && swapon swap
    fi"
  tar --create --directory "${CARGO_TARGET_DIR:-target}/$target/release" catalogue |
    ssh "$host" "tar -x -C $directory"
  tar --create scripts | ssh "$host" "tar -x -C $directory"

  gh api --paginate "repos/$repository/actions/runs/$run/artifacts" \
    --jq '.artifacts[] | "\(.name) \(.archive_download_url)"' |
    while read -r name url; do
      case $name in
        extract-*) folder=extracts ;;
        wikidata) folder=wikidata ;;
        *) continue ;;
      esac
      ssh -n "$host" "cd $directory/work/$folder &&
        curl --fail --silent --show-error --output part.zip '$(signed "$url")' &&
        unzip -oq part.zip && rm part.zip"
      echo "$name"
    done

  ssh -n "$host" "cd $directory && echo $release > release
    setsid nohup sh -c 'bash scripts/openlibrary.sh work/openlibrary &&
      bash scripts/build.sh ./catalogue $release ${*:2} && touch done' > log 2>&1 &"
  echo "building $release: ssh $host tail -f $directory/log"
}

publish() {
  local release files
  release=$(ssh "$host" "cd $directory && [ -e done ] && cat release")
  files=$(mktemp --directory "${TMPDIR:-/var/tmp}/catalogue.XXXXXX")
  ssh "$host" "cd $directory && tar -c output/books.* app/*.bin app/*.json" |
    tar --extract --directory "$files"
  cd "$files"
  gh release create "catalogue-$release" --repo "$repository" \
    --title "Catalogue $release" --notes "$notes" --draft output/books.bin.* app/*.bin
  gh release upload "catalogue-$release" --repo "$repository" \
    output/books.json app/manifest.json app/statistics.json
  gh release edit "catalogue-$release" --repo "$repository" --draft=false --latest
  rm -r "$files"
  ssh "$host" "cd $directory && swapoff swap && rm swap && apk del --quiet .catalogue"
}

"$@"
