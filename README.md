# catalogue

[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/18795/badge)](https://www.bestpractices.dev/projects/18795)

Builds one of the largest open book catalogues, over 20 million works in 33 languages, from
open library data. [shlf.bid](https://shlf.bid) and the
[Shelf](https://github.com/shelf-books/android) app run on it.

```
book sources + machine translations  ->  books.bin         (website, servers)
books.bin                            ->  app catalogues    (phones)
books.bin                            ->  JSON Lines        (everyone else)
```

Every build starts from the sources alone. No build reads an earlier one, and ids stay the
same from build to build because they come from the source records
([docs/pipeline.md](docs/pipeline.md#ids)).

## Use

```sh
cargo build --release --locked
```

A build has three steps. Each is a subcommand of `target/release/catalogue`.

### 1. Extract the library sources

```sh
scripts/extract.sh <source> <work dir> <output dir>
```

Downloads one source and writes its normalized records to `<output dir>/<source>.records.gz`
(some sources write a second file, such as `bne-electronic.records.gz`). Static sources come
from <https://dl.shlf.bid/sources/>, where files over 256 MiB are stored as `<file>.000`,
`<file>.001`, … and joined after download; live sources come from their origin. The sources are listed in [docs/pipeline.md](docs/pipeline.md#sources).

`swissbook.xml.gz` is a harvest, which takes some hours. To make a newer one:

```sh
python3 scripts/oai.py https://helveticat.nb.admin.ch/view/oai/41SNL_51_INST/request marc21 \
    <work dir>/swissbook.xml.gz --set swissbook
```

The script runs these commands, which can also be used directly:

```sh
catalogue extract <output>.records.gz <name>=<file>[,<file>]...
```

- `extract` parses one dump and writes its records. Give several names for a dump that feeds
  several libraries, all with the same files: `loc=… loc_ru=… loc_it=…`.

### 2. Build books.bin

GitHub makes the extracts, because its runners work on all sources at once. The homeserver
downloads them, builds and publishes, with a token in `/etc/shelf-build/github-token`:

```sh
gh workflow run extract.yml                   # 1 to 2 hours
scripts/homeserver.sh start <run id> [lt ru]  # about 2 hours; languages that may lose books
scripts/homeserver.sh publish                 # once /srv/catalogue/done exists there
```

`publish` needs a section for the release in the [changelog](.github/CHANGELOG.md), which becomes
its release notes.

An extract in `/srv/catalogue/extra/` is used instead of the run's own, whose job may fail.
A newer binary there, `extra/catalogue`, builds instead of the run's own.

`start` runs `scripts/build.sh`, which calls:

```sh
catalogue sources --open-library <dir> --release <label> --output <dir> \
    [--library <name>=<file>]... [--wikidata <dir>] [--gutenberg <file>] \
    [--translations <dir>]... [--languages en,de,...] [--parallel <count>] [--work <dir>]
```

| Option | Meaning |
| --- | --- |
| `--open-library` | directory with the `ol_dump_*.txt.gz` files of <https://openlibrary.org/data/>: editions, works, authors, covers_metadata, ratings, reading-log, redirects |
| `--release` | label of the build, `YYYY-MM-DD` or `YYYY-MM-DD-N` |
| `--output` | where `books.bin.000`, `books.bin.001`, … and `books.json` go |
| `--library` | an extract from step 1, once per library name it holds (`loc.records.gz` holds `loc`, `loc_ru`, `loc_it`, `loc_pt`, `loc_hi`, `loc_zh`) |
| `--wikidata` | directory with the Wikidata TSVs (`label.tsv`, `openlibrary.tsv`, …) |
| `--gutenberg` | the Project Gutenberg catalogue, `gutenberg.rdf.gz` |
| `--translations` | directory with machine translations (below); later directories win |
| `--languages` | build only these catalogue languages; default all 33 |
| `--parallel` | languages built at once; default 2 |
| `--work` | scratch directory; default `<output>/work` |

Every language selects its books from the sources, then the languages are linked into one
book layer, authors are joined, translations are added and the database is written in parts
of 256 MiB. The steps are described in [docs/pipeline.md](docs/pipeline.md), the file in
[docs/format.md](docs/format.md).

A translations directory may hold files written by `scripts/translate.py`:

| File | Holds |
| --- | --- |
| `translations-<language>.bin` | descriptions, by work id |
| `titles-<language>.bin` | titles, by unified id |
| `bios-<language>.bin` | author bios, by author number |

### 3. Write the app catalogues

```sh
catalogue app <books dir> <output dir> <url> <earlier ranks dir> <edits.jsonl>
```

Reads a books.bin and writes, per language, a core, genre packs and ranks, plus
`manifest.json` listing every file under `<url>`. `<earlier ranks dir>` holds the
`<language>-ranks-*.bin` of the releases apps still use, so their ids keep working, and the
`statistics.json` of the last release. See
[App catalogues](docs/pipeline.md#app-catalogues) for how books are chosen and split, and
[docs/app.md](docs/app.md) for the releases the app depends on.

### Export the books as JSON

```sh
catalogue export <books dir> <output dir>
```

Writes every book as gzipped JSON Lines, 250,000 per file: `books-en-00.jsonl.gz`. The files
of each build are in the [releases](https://github.com/shelf-books/catalogue/releases) named
`export-<date>`, from the next build on. [docs/format.md](docs/format.md#json-export) lists
the fields.

### Check a database

```sh
catalogue check <dir>
```

Verifies the size and checksum of every part and of the whole, opens the database and
prints what it holds.

## Workflows

| Workflow | Runs | Does |
| --- | --- | --- |
| `check` | every push to `main` and pull request | formatting, Clippy, the tests, and one minute of fuzzing the record parsers |
| `codeql`, `semgrep`, `scorecard` | the same, and weekly | look for security problems |
| `extract` | by hand | one job per source runs `scripts/extract.sh`, and one queries Wikidata on QLever |

The homeserver refuses a run with a failed job, unless `extra/` holds the extract of that
source. Then it builds and checks books.bin, writes the app catalogues and publishes both as the
release `catalogue-<date>`, which tn1 mirrors to `dl.shlf.bid/catalogue-<date>/`.

Static sources and translations come from <https://dl.shlf.bid/>, which lists its folders.

## Repository

| Path | Holds |
| --- | --- |
| `src/main.rs` | the command line |
| `src/sources.rs` | per language: candidates, selection, descriptions, links, extras, people |
| `src/books.rs`, `src/unify.rs` | linking the languages into one book layer |
| `src/authors.rs` | joining library authors into Open Library authors |
| `src/translations.rs` | adding machine translations |
| `src/model.rs`, `src/write.rs`, `src/database.rs` | the books.bin model, its writer and parts |
| `books/` | the `books` crate: reads books.bin (mapping, rows, ids, ISBNs, authors, series, search) |
| `src/export.rs` | the books as JSON Lines |
| `src/edits.rs` | corrections made on shlf.bid, for the app catalogues |
| `src/app.rs`, `src/segment.rs`, `src/reader.rs` | app catalogues, their writer and a reader that mirrors the app |
| `src/dumps.rs`, `src/catalog.rs`, `src/release.rs`, `src/tags.rs`, `src/search.rs` | Open Library dumps, book selection, series, tags, search terms |
| `src/libraries.rs`, `src/marc.rs`, `src/linked.rs`, `src/inventaire.rs` | library records |
| `src/enrichment.rs` | Wikidata and Gutenberg |
| `src/tags.json` | the tag taxonomy and its labels in every language |
| `scripts/extract.sh`, `scripts/bnf.py`, `scripts/oai.py` | downloading, harvesting and extracting the sources |
| `scripts/marcxml.py` | converts sources without MARC records to MARCXML |
| `scripts/harvard.py`, `scripts/ncl.py`, `scripts/ndl.py`, `scripts/vbk.sh`, `scripts/crossref.sh` | run by hand to renew the static files of Harvard, Taiwan, NDL, Latvia and Crossref |
| `scripts/translate.py` | machine translations of descriptions, titles and bios with Hy-MT3 on a graphics card, run by hand |
| `scripts/openlibrary.sh`, `scripts/wikidata.sh`, `scripts/wikidata/` | Open Library dumps and Wikidata TSVs for the build |
| `scripts/fuzz/` | fuzzing of the record parsers |
| `docs/` | pipeline and file format |

## Contributing

[Issues](https://github.com/shelf-books/catalogue/issues) and pull requests are welcome:
see [CONTRIBUTING.md](.github/CONTRIBUTING.md). Report security problems
[privately](.github/SECURITY.md). What changed is in the [changelog](.github/CHANGELOG.md).

The code is mirrored daily on [Codeberg](https://codeberg.org/shelf-books/catalogue).

## License

The code is MIT. The data keeps the licence of its source, listed in
[docs/pipeline.md](docs/pipeline.md#sources).
