#!/usr/bin/env bash
# Downloads one source and writes its records to <output>/<source>.records.gz.
# Static sources come from https://dl.shlf.bid/sources/; those that may not be redistributed
# from a private path named by $PRIVATE_SOURCES.
set -euo pipefail

source=$1
root=$PWD
catalogue=$root/target/release/catalogue
mkdir -p "$2" "$3"
output=$(realpath "$3")
cd "$2"

SOURCES=https://dl.shlf.bid/sources
PRIVATE=https://dl.shlf.bid/${PRIVATE_SOURCES:-}

fetch() {
  curl --fail --location --retry 15 --retry-delay 60 --retry-all-errors --silent \
    --show-error --continue-at - \
    --user-agent "shelf-books catalogue" "$@"
}

static() {
  fetch --output SHA256SUMS "$SOURCES/SHA256SUMS"
  for pattern in "$@"; do
    for name in $(awk '{print $2}' SHA256SUMS); do
      [[ ${name%.[0-9][0-9][0-9]} == $pattern ]] || continue
      fetch --output "$name" "$SOURCES/$name"
    done
  done
  sha256sum --check --ignore-missing --quiet SHA256SUMS
  for first in *.000; do
    [ -f "$first" ] || continue
    cat "${first%.000}".[0-9][0-9][0-9] > "${first%.000}"
    rm "${first%.000}".[0-9][0-9][0-9]
  done
}

# Every link on a page whose file name matches a pattern, once, in page order.
links() {
  fetch "$1" | grep --only-matching --extended-regexp "$2" | awk '!seen[$0]++'
}

joined() {
  local IFS=,
  echo "$*"
}

extract() {
  local arguments=()
  for name in "${@:2}"; do arguments+=("$name=$1"); done
  "$catalogue" extract "$output/$source.records.gz" "${arguments[@]}"
}

union() {
  local name=$1
  shift
  "$catalogue" union union "${@/#/$name=}"
  local extracts=("$PWD"/union/"$name"-*.xml.gz)
  extract "$(joined "${extracts[@]}")" "$name"
}

case $source in
  bnb)
    static BNBLODBooks_201805_nt.zip
    extract "$PWD/BNBLODBooks_201805_nt.zip" bnb ;;
  loc)
    static 'BooksAll.2016.part*.utf8.gz'
    parts=("$PWD"/BooksAll.2016.part*.utf8.gz)
    extract "$(joined "${parts[@]}")" loc loc_ru loc_it loc_pt loc_hi loc_zh ;;
  bne)
    static 'bne-*.mrc.zst.part00'
    for name in monomodernas persona recelectronicos; do
      zstd --decompress --quiet --rm "bne-$name.mrc.zst.part00" -o "bne-$name.mrc"
    done
    "$catalogue" extract "$output/bne-electronic.records.gz" \
      "bne=$PWD/bne-recelectronicos.mrc"
    extract "$PWD/bne-monomodernas.mrc,$PWD/bne-persona.mrc" bne ;;
  cinii)
    static cinii.jsonl.zst.part00
    zstd --decompress --quiet --rm cinii.jsonl.zst.part00 -o cinii.jsonl
    extract "$PWD/cinii.jsonl" cinii ;;
  lnb)
    static 'lnb-bk_*.xml.zst.part00'
    for part in lnb-bk_*.xml.zst.part00; do
      zstd --decompress --quiet --rm "$part" -o "${part%.zst.part00}"
    done
    files=("$PWD"/lnb-bk_*.xml)
    extract "$(joined "${files[@]}")" lnb_lv lnb_ru ;;
  fennica)
    static 'Fennica-bib-*.zip'
    extract "$(ls "$PWD"/Fennica-bib-*.zip)" fennica ;;
  ncl)
    static ncl.jsonl
    extract "$PWD/ncl.jsonl" ncl ;;
  ndl)
    static ndl.jsonl.gz
    extract "$PWD/ndl.jsonl.gz" ndl ;;
  hnm)
    static hnm.xml.gz
    extract "$PWD/hnm.xml.gz" hnm ;;
  nb)
    static norbok.xml.gz
    extract "$PWD/norbok.xml.gz" nb ;;
  onb)
    static 'onb.xml.gz.part*'
    cat onb.xml.gz.part* > onb.xml.gz && rm onb.xml.gz.part*
    extract "$PWD/onb.xml.gz" onb ;;
  swiss)
    [ -e swissbook.xml.gz ] || SOURCES=$PRIVATE static swissbook.xml.gz
    extract "$PWD/swissbook.xml.gz" swiss_de swiss_fr swiss_it ;;
  lnb_lt)
    [ -e lnb_lt.jsonl.gz ] || SOURCES=$PRIVATE static lnb_lt.jsonl.gz
    extract "$PWD/lnb_lt.jsonl.gz" lnb_lt lnb_lt_ru ;;
  hbz)
    page=https://lobid.org/download/dumps/lobid-resources/
    dump=$(links "$page" '[0-9-]+_lobid-resources.jsonl.gz' | sort | tail -1)
    fetch --output hbz.jsonl.gz "$page$dump"
    extract "$PWD/hbz.jsonl.gz" hbz_de hbz_fr ;;
  harvard)
    static '*.bib.xml.gz'
    union harvard "$PWD"/*.bib.xml.gz ;;
  dnb)
    [ -s dnb-all_lds.rdf.gz ] ||
      fetch --remote-name https://data.dnb.de/opendata/dnb-all_lds.rdf.gz
    extract "$PWD/dnb-all_lds.rdf.gz" dnb ;;
  erb)
    fetch --remote-name https://data.digar.ee/erb/ERB_eestikeelne_raamat.zip
    extract "$PWD/ERB_eestikeelne_raamat.zip" erb ;;
  nkp)
    fetch --remote-name https://aleph.nkp.cz/data/nkc.xml.gz
    extract "$PWD/nkc.xml.gz" nkp ;;
  libris)
    selection='https://libris.kb.se/api/emm/full?download=.ndjsonld.gz&selection=type'
    [ -s libris-instances.ndjsonld.gz ] ||
      fetch --output libris-instances.ndjsonld.gz "$selection:Instance"
    [ -s libris-persons.ndjsonld.gz ] ||
      fetch --output libris-persons.ndjsonld.gz "$selection:Person"
    extract "$PWD/libris-instances.ndjsonld.gz,$PWD/libris-persons.ndjsonld.gz" libris ;;
  bnp)
    fetch --remote-name https://data.bn.org.pl/db/networks/bibs-ksiazka.marc
    fetch --remote-name https://data.bn.org.pl/db/networks/bibs-e_book.marc
    "$catalogue" extract "$output/bnp-electronic.records.gz" \
      "bnp=$PWD/bibs-e_book.marc"
    extract "$PWD/bibs-ksiazka.marc" bnp ;;
  bn_pt)
    static catalogo.marcxchange.zip
    extract "$PWD/catalogo.marcxchange.zip" bn_pt ;;
  nbt)
    fetch --output nbt.trig.gz 'https://data.bibliotheken.nl/KB/Production/download.trig.gz?graph=http%3A%2F%2Fdata.bibliotheken.nl%2Fnbt'
    extract "$PWD/nbt.trig.gz" nbt ;;
  inventaire)
    fetch --remote-name https://dumps.inventaire.io/inv/latest/entities.ndjson.gz
    extract "$PWD/entities.ndjson.gz" inventaire ;;
  nlk)
    name=$(links https://lod.nl.go.kr/home/dataset/datadownload.do 'book_json_[0-9]{8}' |
      sort | tail -1)
    fetch --output "$name.zip" \
      "https://lod.nl.go.kr/home/dataset/datasetdownload.do?fileName=$name.zip"
    extract "$PWD/$name.zip" nlk ;;
  banq)
    name=$(links \
      https://www.donneesquebec.ca/recherche/dataset/documents_publies_quebec \
      'extract_notice_scp_[0-9]{8}\.csv' | sort | tail -1)
    fetch --remote-name "https://www.donneesquebec.ca/recherche/dataset/9724834a-d6c5-4838-af8d-7b006f92f128/resource/0fab8d3e-7b40-4eb9-a212-286e5c404a24/download/$name"
    extract "$PWD/$name" banq ;;
  bnf)
    python3 "$root/scripts/bnf.py" c06ebbc0-5dd9-44e8-966b-56c91dcf59c5 bnf \
      BNF-Livres_2025 BNF-Livres_2025_Unimarc_UTF8
    files=("$PWD"/bnf/*.zip)
    extract "$(joined "${files[@]}")" bnf ;;
  b3kat)
    page=https://www.bib-bvb.de/web/b3kat/open-data
    export=$(links "$page" 'b3kat_export_[0-9]{4}_[0-9]{2}' | sort | tail -1)
    for name in $(links "$page" "${export}_teil[0-9]+\.xml\.gz"); do
      fetch --remote-name "https://www.bib-bvb.de/OpenData/$name"
    done
    union b3kat "$PWD"/b3kat_export_*.xml.gz ;;
  k10plus)
    for name in $(links https://swblod.bsz-bw.de/od/ 'SA-MARC-verbund-[0-9]+\.xml\.gz'); do
      fetch --remote-name "https://swblod.bsz-bw.de/od/$name"
    done
    union k10plus "$PWD"/SA-MARC-verbund-*.xml.gz ;;
  columbia)
    base=https://lito.cul.columbia.edu/extracts/ColumbiaLibraryCatalog/full/
    for name in $(links "$base" 'extract-[0-9]+\.xml\.gz'); do
      fetch --remote-name "$base$name"
    done
    union columbia "$PWD"/extract-*.xml.gz ;;
  yale)
    page=https://metadata.library.yale.edu/MARCXML/
    folder=$(links "$page" 'bib_[0-9]+_full/' | sort | tail -1)
    fetch --output list.tsv "$page${folder%/}.tsv"
    for name in $(awk 'NR > 1 {print $1}' list.tsv); do
      fetch --remote-name "$page$folder$name"
    done
    union yale "$PWD"/bib_*.xml.gz ;;
  *)
    echo "unknown source: $source" >&2
    exit 2 ;;
esac
