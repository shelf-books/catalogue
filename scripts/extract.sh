#!/usr/bin/env bash
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

# Downloads one source and writes its records to <output>/<source>.records.gz.
# Static sources come from https://dl.shlf.bid/sources/.
set -euo pipefail

source=$1
root=$PWD
catalogue=$root/target/release/catalogue
mkdir -p "$2" "$3"
output=$(realpath "$3")
cd "$2"

SOURCES=https://dl.shlf.bid/sources

fetch() {
  curl --fail --location --retry 15 --retry-delay 60 --retry-all-errors --silent \
    --show-error --continue-at - --speed-limit 50000 --speed-time 120 \
    --user-agent "shelf-books catalogue" "$@"
}

static() {
  fetch --output SHA256SUMS "$SOURCES/SHA256SUMS?$(date +%s)"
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
  local list
  printf -v list '%s,' "$@"
  echo "${list%,}"
}

extract() {
  local arguments=()
  for name in "${@:2}"; do arguments+=("$name=$1"); done
  "$catalogue" extract "$output/$source.records.gz" "${arguments[@]}"
}

# Extracts files that `marcxml.py` reads.
convert() {
  python3 "$root/scripts/marcxml.py" "$source" "$@" | gzip -1 > "$source.xml.gz"
  extract "$PWD/$source.xml.gz" "$source"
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
    [ -e swissbook.xml.gz ] || static swissbook.xml.gz
    extract "$PWD/swissbook.xml.gz" swiss_de swiss_fr swiss_it ;;
  hbz)
    page=https://lobid.org/download/dumps/lobid-resources/
    dump=$(links "$page" '[0-9-]+_lobid-resources.jsonl.gz' | sort | tail -1)
    fetch --output hbz.jsonl.gz "$page$dump"
    extract "$PWD/hbz.jsonl.gz" hbz_de hbz_fr ;;
  harvard)
    static '*.bib.xml.gz'
    files=("$PWD"/*.bib.xml.gz)
    extract "$(joined "${files[@]}")" harvard ;;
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
  skc)
    fetch --remote-name https://aleph.nkp.cz/data/skc.xml.gz
    extract "$PWD/skc.xml.gz" skc ;;
  princeton)
    for part in {0..30}; do
      fetch --output "$part.xml.gz" \
        "https://lib-jobs.princeton.edu/open-marc-records/download/$part"
    done
    files=("$PWD"/*.xml.gz)
    extract "$(joined "${files[@]}")" princeton ;;
  michigan)
    fetch --remote-name \
      https://archive.org/download/UniversityOfMichiganMarcCatalogRecords/umich_bib.xml.gz
    extract "$PWD/umich_bib.xml.gz" michigan ;;
  hathi)
    files=https://www.hathitrust.org/files/hathifiles
    fetch --output hathi.txt.gz \
      "$(fetch $files/hathi_file_list.json | jq --raw-output 'map(select(.full).url) | max')"
    convert hathi.txt.gz ;;
  seattle)
    table=https://data.seattle.gov/resource/6vkj-f5xf.json
    month=$(fetch "$table?\$select=max(reportdate)" | jq --raw-output '.[0].max_reportdate')
    columns=bibnum,title,author,isbn,publicationyear,publisher,subjects
    for page in {0..29}; do
      fetch --get --output "$page.json" "$table" \
        --data-urlencode "\$select=distinct $columns" \
        --data-urlencode "\$where=reportdate='$month' AND isbn IS NOT NULL" \
        --data-urlencode "\$order=bibnum" --data-urlencode "\$limit=50000" \
        --data-urlencode "\$offset=$((page * 50000))"
      [ "$(jq length "$page.json")" -gt 0 ] || break
    done
    convert ./*.json ;;
  doab)
    fetch --output doab.csv 'https://directory.doabooks.org/download-export?format=csv'
    convert doab.csv ;;
  ufg)
    dataset=https://dados.ufg.br/dataset/8b2fe084-c02d-4af2-8ae8-a65eafb83b29
    fetch --remote-name "$dataset/resource/384cbebe-6814-461f-a91b-7193bd3cbb7c/download/da_registros_bibliograficos_2023.csv"
    convert ./*.csv ;;
  taiwan)
    for number in 7502 27311; do
      fetch --output "$number.csv" "$(fetch "https://data.gov.tw/api/v2/rest/dataset/$number" |
        jq --raw-output '.result.distribution[0].resourceDownloadUrl')"
    done
    convert ./*.csv ;;
  rome)
    package=https://dati.comune.roma.it/catalog/api/3/action/package_show?id=d879
    fetch "$package" | jq --raw-output '.result.resources[].url | select(test("exportbf"))' |
      while read -r url; do
        # The server once answered with status 200 but no JSON.
        until [[ -e part.rdf && $(head -c 1 part.rdf) == "{" ]]; do
          [ ! -e part.rdf ] || { head -c 300 part.rdf >&2; rm part.rdf; sleep 60; }
          fetch --output part.rdf "$url"
        done
        python3 "$root/scripts/marcxml.py" rome part.rdf < /dev/null
        rm part.rdf
      done | gzip -1 > rome.xml.gz
    extract "$PWD/rome.xml.gz" rome ;;
  greek)
    libraries="books-eudoxus katalogos-tekmirion-dramalibrary
      katalogos-tekmirion-vivliothikis
      vivliografikos-katalogos-dimosias-kentrikis-vivliothikis-pyrgoy
      katalogos-tekmirion-dimosias-roymaneioy-vivliothikis-molaon
      katalogos-tekmirion-dimosias-vivliothikis-areopolis"
    for library in $libraries; do
      url=$(fetch "https://data.gov.gr/api/3/action/package_show?id=$library" |
        jq --raw-output '.result.resources[0].url')
      fetch --output "$library.${url##*.}" "$url"
    done
    convert ./*.xlsx ./*.csv ;;
  madrid)
    package=https://datos.madrid.es/api/3/action/package_show?id=300493-0-biblioteca-especializada-catalog
    fetch --output madrid.gz "$(fetch "$package" | jq --raw-output \
      '[.result.resources[].url | select(test("catalogo[0-9]+.xml.gz$"))] | max_by(.[-13:])')"
    zcat madrid.gz | sed 's/" >/">/g' | gzip -1 > madrid.xml.gz
    extract "$PWD/madrid.xml.gz" madrid ;;
  gencat)
    for table in 38wg-dg8h tajd-qtp8; do
      fetch --output "$table.json" \
        "https://analisi.transparenciacatalunya.cat/resource/$table.json?\$limit=100000"
    done
    convert ./*.json ;;
  piedmont)
    search=https://www.dati.gov.it/opendata/api/3/action/package_search
    fetch --output piedmont.csv "$(fetch "$search?rows=100&q=%22SBN+TO0%22" |
      jq --raw-output \
      '[.result.results[] | select(.title | test("Titolo e autore"))]
      | max_by(.title).resources[0].url')"
    convert piedmont.csv ;;
  hongkong)
    # The two files of all years only hold the first of them.
    package=https://data.gov.hk/en-data/api/3/action/package_show?id=hk-lcsd-lib-lib-bro
    fetch "$package" | jq --raw-output '.result.resources[].url' |
      grep --extended-regexp 'Q[1-4][ce]\.csv$' > lists
    while read -r url; do fetch --output "${url##*/}" "$url"; done < lists
    convert ./*.csv ;;
  montreal)
    dataset=7ae1499a-8387-40b0-a248-86eb5b528da7
    fetch --output montreal.zip "$(
      fetch "https://donnees.montreal.ca/api/3/action/package_show?id=$dataset" |
        jq --raw-output '.result.resources[0].url')"
    convert montreal.zip ;;
  eisbn)
    static eisbn.xml.gz
    extract "$PWD/eisbn.xml.gz" eisbn ;;
  vbk)
    static vbk.xml.gz
    extract "$PWD/vbk.xml.gz" vbk ;;
  crossref)
    static crossref.jsonl.gz
    extract "$PWD/crossref.jsonl.gz" crossref ;;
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
    files=("$PWD"/b3kat_export_*.xml.gz)
    extract "$(joined "${files[@]}")" b3kat ;;
  k10plus)
    for name in $(links https://swblod.bsz-bw.de/od/ 'SA-MARC-verbund-[0-9]+\.xml\.gz'); do
      fetch --remote-name "https://swblod.bsz-bw.de/od/$name"
    done
    files=("$PWD"/SA-MARC-verbund-*.xml.gz)
    extract "$(joined "${files[@]}")" k10plus ;;
  columbia)
    base=https://lito.cul.columbia.edu/extracts/ColumbiaLibraryCatalog/full/
    for name in $(links "$base" 'extract-[0-9]+\.xml\.gz'); do
      fetch --remote-name "$base$name"
    done
    files=("$PWD"/extract-*.xml.gz)
    # The folder once held only the first of its 111 files.
    [ ${#files[@]} -ge 100 ]
    extract "$(joined "${files[@]}")" columbia ;;
  yale)
    page=https://metadata.library.yale.edu/MARCXML/
    folder=$(links "$page" 'bib_[0-9]+_full/' | sort | tail -1)
    fetch --output list.tsv "$page${folder%/}.tsv"
    for name in $(awk 'NR > 1 {print $1}' list.tsv); do
      fetch --remote-name "$page$folder$name"
    done
    files=("$PWD"/bib_*.xml.gz)
    extract "$(joined "${files[@]}")" yale ;;
  *)
    echo "unknown source: $source" >&2
    exit 2 ;;
esac
