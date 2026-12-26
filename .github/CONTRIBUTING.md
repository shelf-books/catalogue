# Contributing

Bug reports, new sources, ideas and code are all welcome.

| You want to | Go to |
|---|---|
| Report a bug or share an idea | [Issues](https://github.com/shelf-books/catalogue/issues) |
| Report a security problem | [SECURITY.md](SECURITY.md) |
| Correct a book | [shlf.bid/edit](https://shlf.bid/edit), no account needed |
| Suggest a source | [Add a source](#add-a-source) |
| Change the code | [Setup](#setup), then [Workflow](#workflow) |

New here? Correcting a book or suggesting a source needs no knowledge of the code. Or pick an
issue marked
[good first issue](https://github.com/shelf-books/catalogue/labels/good%20first%20issue).

## Who decides

[tn3w](https://github.com/tn3w) maintains the catalogue alone: reviews and merges changes,
builds and publishes the releases and answers security reports. Decisions are made in the
open, in issues and pull requests, and anyone can argue for a different one there.
Contributors write code, report bugs and suggest sources; that needs no special access.
Everyone follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Setup

You need Linux, the current stable [Rust](https://rustup.rs), a C compiler and Python 3.

```sh
cargo build --release --locked
```

The tests need no downloads. A whole build needs about 32 GB of memory and 32 GB of swap, so
try a change on one source first:

```sh
scripts/extract.sh madrid work/madrid work/extracts
```

## Code map

The [README](../README.md#repository) lists what each file holds,
[docs/pipeline.md](../docs/pipeline.md) explains how a build works, and
[docs/format.md](../docs/format.md) describes `books.bin`.

## Workflow

1. For a large feature or a new source, open an issue first so we can agree on it.
2. Fork and branch off `main`. One topic per pull request.
3. Make the change. Every bug fix and every major new feature needs automated tests.
4. Run the checks. Warnings fail them:

   ```sh
   cargo fmt --all --check
   cargo clippy --locked --workspace --all-targets -- -D warnings
   cargo test --locked --workspace
   python3 -m unittest discover scripts
   ```

   For a single test: `cargo test --locked <part of its name>`

5. Update the README and `docs/` if behaviour changed, and [CHANGELOG.md](CHANGELOG.md) if
   users of the catalogue notice it.
6. Open the pull request. Say what changed and how you tested it.

If you change how records are read, fuzz them too, with
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) and nightly Rust:

```sh
mkdir -p scripts/fuzz/corpus/record
cargo +nightly fuzz run --fuzz-dir scripts/fuzz --dev record \
  scripts/fuzz/corpus/record scripts/fuzz/seeds/record
```

A seed is the name of a source, a line break and one of its records.

### Review

Pull requests from contributors are read line by line before they are merged. A change is
accepted when:

- it fits the catalogue, covers one topic and is no larger than needed
- it trusts nothing that comes from a source
- ids of books stay the same, because the app and the website store them
- `books.bin` stays readable for the website and the app, or its format number changes
- new dependencies, downloads and workflow changes have a reason
- its tests fail without the change and pass with it
- all checks on GitHub pass

## Add a source

A source must allow commercial use and passing the data on, and its site must allow automated
downloads. Say in the issue where the data is, under which licence, how many books with an
ISBN it has and in which languages.

In the code a source needs its name in `src/libraries.rs`, its download in
`scripts/extract.sh`, a job in `.github/workflows/extract.yml` and a row with its licence in
[docs/pipeline.md](../docs/pipeline.md#sources). If it has no MARC records,
`scripts/marcxml.py` converts them.

## Style

- `rustfmt` formats the code and Clippy checks it.
- Follow the surrounding code. Less code beats more code.
- Self-documenting names, early returns, shallow nesting, at most 90 characters per line.
- No comments that repeat the code.
- Every source file starts with the copyright and license lines the others have.

## License

The code is under the [MIT license](../LICENSE), and so is what you contribute.
