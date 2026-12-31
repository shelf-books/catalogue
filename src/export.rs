// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::parallel;
use books::isbn::isbn13;
use books::{Books, Edition, Printing};
use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

/// Keeps every file small enough to open whole.
const FILE_BOOKS: usize = 250_000;

const FORMATS: [&str; 6] =
    ["hardcover", "paperback", "ebook", "audiobook", "comic", "mass market"];

fn known<T: Default + PartialEq>(value: T) -> Option<T> {
    (value != T::default()).then_some(value)
}

fn printing(printing: Printing) -> Value {
    let formats = FORMATS.iter().enumerate();
    let formats = formats.filter(|(bit, _)| printing.formats & 1 << bit != 0);
    json!({
        "isbn": known(printing.isbn),
        "year": known(printing.year),
        "publisher": known(printing.publisher),
        "pages": known(printing.pages),
        "formats": formats.map(|(_, name)| name).collect::<Vec<_>>(),
        "language": known(printing.language),
    })
}

fn book(books: &Books, number: u32, edition: &Edition) -> Value {
    let card = books.card(edition);
    let details = books.details(number);
    let language = &books.languages[usize::from(edition.language)];
    let tags =
        card.tags.iter().map(|&tag| tag.into()).chain(details.themes.iter().copied());
    let tags = tags.filter_map(|tag| language.tag(tag));
    let authors = card.credits.iter().map(|&credit| {
        let author = books.author(books.credit_author(credit));
        json!({"id": author.number, "name": books.credit_name(credit)})
    });
    let position = known(edition.position);
    let series = edition.series().map(|series| books.series_name(series));
    let series = series.map(|name| json!({"name": name, "position": position}));
    json!({
        "id": books.id(edition.group),
        "language": language.code,
        "title": card.title,
        "subtitle": known(card.subtitle),
        "original_title": known(details.original_title.as_str()),
        "authors": authors.collect::<Vec<_>>(),
        "translators": details.translators,
        "year": known(edition.year),
        "series": series,
        "description": known(details.description.as_str()),
        "description_is_machine_translated": details.translated,
        "tags": tags.map(|tag| &tag.slug).collect::<Vec<_>>(),
        "isbns": details.isbns.iter().map(|&key| isbn13(key)).collect::<Vec<_>>(),
        "identifiers": details.identifiers,
        "readers": edition.readers,
        "ratings": edition.ratings,
        "rating": known(edition.rating()),
        "editions": details.printings().map(printing).collect::<Vec<_>>(),
    })
}

fn write(books: &Books, listed: &[u32], path: &Path) -> io::Result<()> {
    let file = BufWriter::new(File::create(path)?);
    let mut output = GzEncoder::new(file, Compression::default());
    for &number in listed {
        writeln!(output, "{}", book(books, number, books.edition(number)))?;
    }
    output.finish()?.flush()
}

/// Every book of every language as gzipped JSON Lines.
pub fn export(books: &Books, output: &Path) -> io::Result<usize> {
    std::fs::create_dir_all(output)?;
    let mut files = Vec::new();
    for language in 0..books.languages.len() as u8 {
        let code = books.code(language);
        let chunks = books.listed(language).chunks(FILE_BOOKS).enumerate();
        files.extend(chunks.map(|(index, listed)| {
            (output.join(format!("books-{code}-{index:02}.jsonl.gz")), listed)
        }));
    }
    let written = parallel::run(&files, parallel::threads(), |(path, listed)| {
        write(books, listed, path).map(|()| listed.len())
    });
    written.into_iter().sum()
}
