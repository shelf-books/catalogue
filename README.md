# catalogue

Builds `books.bin`, the book database behind [shlf.bid](https://shlf.bid) and the
[Shelf](https://github.com/tn3w/Shelf) app, on GitHub Actions.

```
sources + machine translations  ->  books.bin
books.bin + filter + edits and crawls of shlf.bid  ->  app catalogues   (planned)
```

`books.bin` comes in parts of 256 MiB. A server maps them one behind the other and answers
a lookup or a search from the mapped pages, without unpacking anything: opening it takes
about 1 MB of memory. The layout is in [docs/format.md](docs/format.md).

## Status

The builder is being ported from Shelf's `tooling/builder`. `sources` builds books.bin from
the book sources alone: every language selects its books, then they are linked across
languages in memory. Until the static sources are hosted for Actions, the workflow still
runs `build` on the previous database, which keeps every id.

| Step | State |
| --- | --- |
| Read a previous database into the model | done |
| Machine translations: descriptions, titles, author bios | done |
| Search index, ids, ISBNs, series, tags, authors, details | done |
| Parts of 256 MiB with `books.json` | done |
| Open Library dumps: works, readers, ratings, covers | done |
| Linking languages: same ids, Wikidata, votes, libraries, series | done |
| National library and union catalogue records, Wikidata, Gutenberg | ported, not on Actions |
| App catalogues | to port |

The first database was built on `catalogue-2026-12-13-4` of Shelf, the last one of the old
builder.

## Use

```sh
cargo build --release
target/release/catalogue sources --open-library <dir> --release <label> --output <dir> \
    [--library <name>=<file>[,<file>]]... [--wikidata <file>] [--gutenberg <file>] \
    [--languages en,de,...] [--parallel <languages>] [--translations <dir>]... [--work <dir>]
target/release/catalogue build --previous <dir> --release <label> --output <dir> \
    [--translations <dir>]... [--work <dir>]
target/release/catalogue check <dir>
```

`--open-library` is a directory with the `ol_dump_*` files from
<https://openlibrary.org/data/>.

`--previous` is a directory with `books.json` and its parts. Each `--translations`
directory may hold `translations-<language>.bin` (descriptions by work id),
`titles-<language>.bin` (titles by unified id) and `bios-<language>.bin` (bios by author
number), all as written by Shelf's `tooling/translate.py`. Later directories win.

`check` verifies the checksums and sizes of the parts and prints what the database holds.

A build of the 6.5 million editions takes about 2 minutes and 13 GB of memory.

## Workflows

| Workflow | Does |
| --- | --- |
| `check` | format, lints, tests |
| `build` | by hand: builds on the newest release (or the one given), adds the translations from `$SOURCES_URL/translations/`, else from the temporary release `translations`, checks and publishes the release `books-<date>` |

The repository variable `SOURCES_URL` names the server with the static sources.

## License

MIT
