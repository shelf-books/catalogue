//! Finds the books a language lists twice, see docs/pipeline.md.

use crate::catalog::Entry;
use crate::dumps::{Authors, Book, Isbns};
use crate::libraries::{folded, hash, match_key, writer_key};
use crate::search::{edit_distance, tokenize};
use crate::{LANGUAGES, parallel};
use std::collections::HashMap;

const SMALL_WORDS: [&str; 59] = [
    "the", "a", "an", "and", "of", "in", "to", "for", "with", "on", "der", "die", "das",
    "den", "und", "ein", "eine", "von", "im", "zu", "zum", "zur", "mit", "le", "la",
    "les", "et", "de", "du", "des", "d", "l", "un", "une", "el", "los", "las", "y", "en",
    "del", "al", "il", "lo", "gli", "e", "di", "het", "een", "van", "os", "as", "do",
    "da", "dos", "och", "og", "det", "av", "til",
];
const EDITION_WORDS: [&str; 34] = [
    "edition",
    "ed",
    "edn",
    "revised",
    "rev",
    "updated",
    "expanded",
    "enlarged",
    "auflage",
    "aufl",
    "neuauflage",
    "ausgabe",
    "uberarbeitete",
    "erweiterte",
    "aktualisierte",
    "edicion",
    "revisada",
    "revue",
    "augmentee",
    "edizione",
    "herziene",
    "druk",
    "uitgave",
    "wydanie",
    "vydani",
    "upplagan",
    "upplaga",
    "painos",
    "uudistettu",
    "utgave",
    "edicao",
    "издание",
    "개정판",
    "증보판",
];
/// Their short titles often belong to volumes whose number a library left out.
const ISBN_ONLY: [&str; 2] = ["ja", "zh"];
const MIN_LETTERS: usize = 4;
const DISTINCT_LETTERS: usize = 8;
const ONE_EDIT: usize = 14;
const TWO_EDITS: usize = 24;
const BLOCK_LETTERS: usize = 6;
const MAX_CANDIDATES: usize = 200;
const KEYED_AUTHORS: usize = 3;

pub struct Title {
    letters: String,
    words: Vec<String>,
    numbers: Vec<String>,
}

fn is_number(word: &str) -> bool {
    let is_roman = word.chars().all(|letter| "ivxlc".contains(letter));
    is_roman || word.chars().any(|letter| letter.is_ascii_digit())
}

impl Title {
    pub fn of(title: &str) -> Title {
        let mut words = tokenize(&folded(title));
        let letters = words.concat();
        words.sort_unstable();
        let numbers = words.iter().filter(|word| is_number(word)).cloned().collect();
        let is_small =
            |word: &str| SMALL_WORDS.contains(&word) || EDITION_WORDS.contains(&word);
        words.retain(|word| !is_small(word));
        if words.concat().chars().count() < MIN_LETTERS {
            words = vec![letters.clone()];
        }
        Title { letters, words, numbers }
    }

    fn is_distinct(&self) -> bool {
        self.words.len() > 1 && self.words.concat().chars().count() >= DISTINCT_LETTERS
    }

    fn is_misspelt(&self, other: &Title) -> bool {
        let length = [self, other].map(|title| title.letters.chars().count());
        let length = length[0].min(length[1]);
        let allowed = usize::from(length >= ONE_EDIT) + usize::from(length >= TWO_EDITS);
        allowed > 0
            && self.numbers == other.numbers
            && edit_distance(&self.letters, &other.letters, allowed) <= allowed
    }

    /// The same title with other articles, word order, edition words or typos.
    pub fn is_like(&self, other: &Title) -> bool {
        !self.letters.is_empty()
            && (self.letters == other.letters
                || self.words == other.words
                || self.is_misspelt(other))
    }
}

struct Listed<'a> {
    title: Title,
    series: String,
    subtitle: String,
    position: u16,
    authors: &'a [u32],
    name: &'a str,
    birth: u16,
    isbns: &'a [u32],
}

/// The same surname with the same given names, or the initial of one of them.
fn is_one_person(name: &str, other: &str) -> bool {
    let [own, others] = [name, other].map(|name| {
        let mut words = tokenize(&folded(name));
        words.retain(|word| word.chars().nth(1).is_some());
        words
    });
    let has_all = |words: &[String], known: &[String]| {
        words.iter().all(|word| known.contains(word))
    };
    writer_key(name) == writer_key(other)
        && (has_all(&own, &others) || has_all(&others, &own))
}

impl Listed<'_> {
    fn has_writer_of(&self, other: &Listed) -> bool {
        let (Some(own), Some(others)) = (self.authors.first(), other.authors.first())
        else {
            return false;
        };
        let is_long = self.title.letters.chars().count() >= DISTINCT_LETTERS;
        let is_shared = self.authors.contains(others) || other.authors.contains(own);
        if own == others || is_long && is_shared {
            return true;
        }
        let births = [self.birth, other.birth];
        self.title.is_distinct()
            && (births.contains(&0) || births[0] == births[1])
            && is_one_person(self.name, other.name)
    }

    fn is_twin_of(&self, other: &Listed, isbn_only: bool) -> bool {
        let positions = [self.position, other.position];
        let is_one_volume = positions.contains(&0) || positions[0] == positions[1];
        let is_one_subtitle = self.subtitle.is_empty()
            || other.subtitle.is_empty()
            || self.subtitle == other.subtitle;
        if !is_one_volume || !is_one_subtitle || !self.title.is_like(&other.title) {
            return false;
        }
        let shares_isbn =
            self.isbns.iter().any(|isbn| other.isbns.binary_search(isbn).is_ok());
        let is_named = |book: &Listed| {
            book.position == 0
                || book.title.is_distinct() && book.series != book.title.letters
        };
        let is_certain =
            positions[0] == positions[1] || is_named(self) && is_named(other);
        shares_isbn || !isbn_only && is_certain && self.has_writer_of(other)
    }

    /// Two books can only be twins when they have one of these in common.
    fn keys(&self) -> Vec<u64> {
        let words = self.title.words.join(" ");
        let letters: Vec<char> = self.title.letters.chars().collect();
        let first: String = letters.iter().take(BLOCK_LETTERS).collect();
        let last: String = letters.iter().rev().take(BLOCK_LETTERS).collect();
        let mut keys: Vec<u64> =
            self.isbns.iter().map(|isbn| hash(&[b"isbn", &isbn.to_le_bytes()])).collect();
        for author in self.authors.iter().take(KEYED_AUTHORS) {
            let author = author.to_le_bytes();
            let blocks = [(b"w", &words), (b"f", &first), (b"l", &last)];
            let blocks =
                blocks.map(|(kind, text)| hash(&[kind, &author, text.as_bytes()]));
            keys.extend(blocks);
        }
        if !self.authors.is_empty() {
            keys.push(hash(&[writer_key(self.name).as_bytes(), words.as_bytes()]));
        }
        keys
    }
}

/// Drops the less known copy of every book kept twice, its id becomes an alias.
pub fn merge_duplicates(
    entries: &mut Vec<Entry>,
    books: &[Book],
    isbns: &Isbns,
    authors: &Authors,
    language: usize,
) -> Vec<(u32, u32)> {
    let isbn_only = ISBN_ONLY.contains(&LANGUAGES[language]);
    let listed = parallel::map(entries, |entry| {
        let book = &books[entry.book];
        let author = book.authors.first().copied();
        let known = author.and_then(|author| authors.get(author));
        let listed = Listed {
            title: Title::of(&entry.title),
            series: Title::of(&entry.series).letters,
            subtitle: match_key(&book.subtitle),
            position: entry.series_position,
            authors: &book.authors,
            name: known.as_ref().map_or("", |author| author.name),
            birth: known.as_ref().map_or(0, |author| author.birth),
            isbns: isbns.of(book.work, language),
        };
        let keys = listed.keys();
        (listed, keys)
    });

    let mut kept: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut twins: Vec<Option<usize>> = Vec::with_capacity(entries.len());
    for (index, (book, keys)) in listed.iter().enumerate() {
        let known = keys.iter().filter_map(|key| kept.get(key)).flatten().copied();
        let mut known = known.take(MAX_CANDIDATES);
        let twin = known.find(|&other| book.is_twin_of(&listed[other].0, isbn_only));
        twins.push(twin);
        if twin.is_none() {
            keys.iter().for_each(|&key| kept.entry(key).or_default().push(index));
        }
    }
    drop(listed);

    let mut aliases = Vec::new();
    for (index, twin) in twins.iter().enumerate() {
        let Some(twin) = *twin else { continue };
        aliases.push((books[entries[index].book].work, books[entries[twin].book].work));
        if entries[twin].cover == 0 {
            entries[twin].cover = entries[index].cover;
        }
        if entries[twin].series.is_empty() {
            entries[twin].series = std::mem::take(&mut entries[index].series);
            entries[twin].series_position = entries[index].series_position;
        }
    }
    let mut twins = twins.iter();
    entries.retain(|_| twins.next().is_some_and(Option::is_none));
    aliases
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_alike_across_articles_order_editions_and_typos() {
        let is_like =
            |left: &str, right: &str| Title::of(left).is_like(&Title::of(right));
        for (left, right) in [
            ("L'enfer", "L' enfer"),
            ("The Guide to Quiet Harbours", "Guide to the Quiet Harbours"),
            ("Quiet Harbours", "Quiet Harbours, revised edition"),
            ("Lehrbuch der Hafenkunde", "Lehrbuch der Hafenkunnde"),
        ] {
            assert!(is_like(left, right), "{left} / {right}");
        }
        for (left, right) in [
            ("", ""),
            ("The Hunter", "The Hunters"),
            ("History of the Harbour 1", "History of the Harbour 2"),
            ("History of the Harbour I", "History of the Harbour II"),
            ("Harbour", "Harbour Lights"),
            ("Neue Gedichte", "Gedichte"),
        ] {
            assert!(!is_like(left, right), "{left} / {right}");
        }
    }

    #[test]
    fn one_person_is_written_out_or_with_initials() {
        assert!(is_one_person("Mara Vell", "M. Vell"));
        assert!(is_one_person("Mara Vell", "Mara J. Vell"));
        assert!(is_one_person("Vell, Mara", "Mara Vell"));
        assert!(!is_one_person("Mara Vell", "Miriam Vell"));
        assert!(!is_one_person("Mara Vell", "Jonas Vell"));
    }

    fn merged(books: &[(&str, u32, u16, &[u32])], code: &str) -> Vec<(u32, u32)> {
        let language = crate::language_index(code);
        let rows = books.iter().enumerate().flat_map(|(index, (_, _, _, isbns))| {
            isbns.iter().map(move |&isbn| (index as u32 + 10, language as u8, isbn))
        });
        let isbns = Isbns::from_rows(rows.collect());
        let mut entries: Vec<Entry> = Vec::new();
        let mut works: Vec<Book> = Vec::new();
        for (index, &(title, author, series_position, _)) in books.iter().enumerate() {
            let title = title.to_string();
            entries.push(Entry {
                book: index,
                title,
                series_position,
                ..Entry::default()
            });
            let (work, authors) = (index as u32 + 10, vec![author]);
            works.push(Book { work, authors, ..Book::default() });
        }
        let authors = Authors::default();
        let aliases = merge_duplicates(&mut entries, &works, &isbns, &authors, language);
        assert_eq!(entries.len() + aliases.len(), books.len());
        aliases
    }

    #[test]
    fn a_writer_beside_an_adapter_is_the_same_writer() {
        let listed =
            |title: &str, authors: &'static [u32], series: &str, position| Listed {
                title: Title::of(title),
                series: Title::of(series).letters,
                subtitle: String::new(),
                position,
                authors,
                name: ["Mara Vell", "Ilo Brand", "Edda Moor"][authors[0] as usize - 7],
                birth: 0,
                isbns: &[],
            };
        let is_twin = |left: &Listed, right: &Listed| left.is_twin_of(right, false);
        let book = listed("The Quiet Harbour", &[7], "", 0);
        assert!(is_twin(&listed("Quiet Harbour", &[9, 7], "", 0), &book));
        assert!(is_twin(&listed("Quiet Harbour", &[7], "Coast Tales", 3), &book));
        assert!(!is_twin(&listed("Quiet Harbour", &[7], "Quiet Harbour", 3), &book));
        let volumes =
            [3, 3, 4].map(|at| listed("Quiet Harbour", &[7], "Quiet Harbour", at));
        assert!(is_twin(&volumes[0], &volumes[1]) && !is_twin(&volumes[0], &volumes[2]));
        let yearly = listed("Best Harbour Stories", &[8, 7], "", 0);
        assert!(!is_twin(&listed("Best Harbour Stories", &[9, 7], "", 0), &yearly));
    }

    #[test]
    fn a_merged_copy_leaves_its_series() {
        let entry = |book, series: &str, series_position| Entry {
            book,
            title: "The Quiet Harbour".to_string(),
            series: series.to_string(),
            series_position,
            ..Entry::default()
        };
        let mut entries = vec![entry(0, "", 0), entry(1, "Coast Tales", 3)];
        let works =
            [10, 11].map(|work| Book { work, authors: vec![7], ..Book::default() });
        let isbns = Isbns::from_rows(Vec::new());
        merge_duplicates(&mut entries, &works, &isbns, &Authors::default(), 0);
        assert_eq!(entries.len(), 1);
        assert_eq!((&*entries[0].series, entries[0].series_position), ("Coast Tales", 3));
    }

    #[test]
    fn copies_by_one_author_or_with_one_isbn_merge_into_the_first() {
        let books: &[(&str, u32, u16, &[u32])] = &[
            ("L'enfer", 7, 0, &[]),
            ("L' enfer", 7, 0, &[]),
            ("Retribution", 7, 2, &[5]),
            ("Retribution", 7, 3, &[5]),
            ("Retribution", 8, 0, &[6]),
            ("The Retribution", 9, 0, &[6]),
            ("Harbour", 8, 0, &[6]),
        ];
        assert_eq!(merged(books, "en"), [(11, 10), (15, 14)]);
        let books: &[(&str, u32, u16, &[u32])] =
            &[("七つの大罪", 7, 0, &[]), ("七つの大罪", 7, 0, &[])];
        assert!(merged(books, "ja").is_empty());
        assert_eq!(merged(books, "ko"), [(11, 10)]);
    }
}
