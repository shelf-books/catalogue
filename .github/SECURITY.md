# Security Policy

## Supported versions

The latest `main` and the newest catalogue release.

## Reporting a vulnerability

Report privately through
[GitHub Security Advisories](https://github.com/shelf-books/catalogue/security/advisories/new).
Please do not open a public issue.

Include the commit or release, steps to reproduce and the impact you see. Expect a first
reply within seven days and a fix or a plan before any public disclosure.

## Scope

Relevant reports: records of a source that run code, write outside the work directory or
stop a build, a `books.bin` that makes the `books` crate read outside the file, and ways to
replace a release or the files on dl.shlf.bid.

Wrong book data is not a security problem: [correct it](https://shlf.bid/edit) instead.

## What you can expect

- The data is about published books and their authors. It holds nothing about readers except
  public totals, such as how many people of Open Library read a book.
- A release never changes after it is published. A correction is a new release.
- Every part of a release has its SHA-256 in `books.json` or `manifest.json`.

## How the builder is protected

Everything that comes from outside is untrusted:

| From outside | What could go wrong | Protection |
|---|---|---|
| Records of the sources | Crafted records crash the build or run code | Parsers written in Rust, without `unsafe`, that only read data. They are fuzzed on every change |
| Downloads | Replaced or broken files | HTTPS only, and SHA-256 for the source files stored on dl.shlf.bid |
| Texts in records | Markup or scripts on the website | The website escapes everything it shows |
| Pull requests | Workflows that leak a token or publish a release | Workflows can only read the repository and have no secrets. Actions are pinned to a commit |

GitHub makes the extracts, and the maintainer's own server builds and publishes the release.
The token for publishing is only there. CodeQL and Semgrep check
every change, and Dependabot reports vulnerable dependencies.

The only `unsafe` code maps `books.bin` and the app catalogues into memory, in
[`books/src/lib.rs`](../books/src/lib.rs) and [`src/reader.rs`](../src/reader.rs).

## Verify a release

Download all `books.*` files of a [release](https://github.com/shelf-books/catalogue/releases)
into one folder. This compares every part and the whole with the listed SHA-256:

```sh
cargo run --release --locked -- check <folder>
```

Commits on `main` are signed: `git verify-commit HEAD`.

## Known limits

- The checksums come from the same release as the files. They show a broken download, not a
  release someone else published.
- Releases are not signed, and two builds differ when a source has changed in between.
- `books` trusts the contents of a `books.bin`. Run `check` on files from elsewhere first,
  and replace a file in use only by renaming a new one over it.
