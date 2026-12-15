# catalogue

Builds `books.bin`, the book database behind [shlf.bid](https://shlf.bid) and the
[Shelf](https://github.com/tn3w/Shelf) app, on GitHub Actions.

```
sources + machine translations  ->  books.bin
books.bin + filter + edits and crawls of shlf.bid  ->  app catalogues
```

`books.bin` comes in parts of 256 MiB. A server maps them one behind the other and answers
a lookup or a search from the mapped pages, without unpacking anything: opening it takes
about 1 MB of memory. The layout is in [docs/format.md](docs/format.md).

## Status

The builder is being ported from Shelf's `tooling/builder`. `sources` builds books.bin from
the book sources alone: every language selects its books, then they are linked across
languages in memory. No build reads an earlier one.

| Step | State |
| --- | --- |
| Machine translations: descriptions, titles, author bios | done |
| Search index, ids, ISBNs, series, tags, authors, details | done |
| Parts of 256 MiB with `books.json` | done |
| Open Library dumps: works, readers, ratings, covers | done |
| Linking languages: same ids, Wikidata, votes, libraries, series | done |
| National library and union catalogue records, Wikidata, Gutenberg | done |
| App catalogues: core, genre packs, ranks, manifest | done |

The first database was built on `catalogue-2026-12-13-4` of Shelf, the last one of the old
builder.

## Use

```sh
cargo build --release
target/release/catalogue sources --open-library <dir> --release <label> --output <dir> \
    [--library <name>=<file>[,<file>]]... [--wikidata <file>] [--gutenberg <file>] \
    [--languages en,de,...] [--parallel <languages>] [--translations <dir>]... [--work <dir>]
target/release/catalogue extract <output>.records.gz <name>=<file>[,<file>]...
target/release/catalogue union <output dir> <union>=<dump>...
target/release/catalogue app <books dir> <output dir> <url>
target/release/catalogue check <dir>
```

`app` writes the app catalogues from a books.bin: per language its most popular 62 % of
editions (all up to 20,000), a light core of the most popular books (1 to 3 MB, more for
larger catalogues, with ISBNs for the scanner but no descriptions), genre packs holding
every kept book in full (packs under 2 MB join their parent pack), ranks and
`manifest.json` with the files under `<url>`.

`--open-library` is a directory with the `ol_dump_*` files from
<https://openlibrary.org/data/>.

`extract` writes the normalized records of one library dump, which `sources` reads with
`--library <name>=<file>.records.gz`; `scripts/extract.sh <source>` downloads a source and
extracts it. Each `--translations`
directory may hold `translations-<language>.bin` (descriptions by work id),
`titles-<language>.bin` (titles by unified id) and `bios-<language>.bin` (bios by author
number), all as written by Shelf's `tooling/translate.py`. Later directories win.

`check` verifies the checksums and sizes of the parts and prints what the database holds.

Writing books.bin from the 6.5 million editions takes about 2 minutes and 13 GB of memory.

## Workflows

| Workflow | Does |
| --- | --- |
| `check` | format, lints, tests |
| `build` | by hand: one job per source downloads and extracts it (`scripts/extract.sh`), then one job builds from the extracts, the Open Library dumps, Wikidata, Gutenberg and the translations, checks and publishes the release `books-<date>` |

The repository variable `SOURCES_URL` names the server with the static sources and translations; without it they come from the releases `sources` and `translations`.

## License

MIT
