// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

//! Finds the books a language lists twice, see docs/pipeline.md.

use crate::catalog::{BRAND_TAILS, Entry, is_foreign_title, series_family, title_key};
use crate::dumps::{Authors, Book, Isbns};
use crate::libraries::{folded, hash, match_key, writer_key};
use crate::search::{edit_distance, tokenize};
use crate::{LANGUAGES, language_index, parallel};
use std::collections::{HashMap, HashSet};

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
const GENRE_WORDS: [&str; 8] =
    ["novel", "novela", "novella", "roman", "romanzo", "powiesc", "thriller", "memoir"];
const YEAR_DIGITS: usize = 4;
/// Their short titles often belong to volumes whose number a library left out.
const ISBN_ONLY: [&str; 2] = ["ja", "zh"];
/// One letter or two apart, but never a typo of each other.
const OPPOSITES: [(&str, &str); 4] =
    [("macro", "micro"), ("hyper", "hypo"), ("inter", "intra"), ("first", "fifth")];
const MIN_LETTERS: usize = 4;
const DISTINCT_LETTERS: usize = 8;
const ONE_EDIT: usize = 14;
const TWO_EDITS: usize = 24;
const BLOCK_LETTERS: usize = 6;
const MAX_CANDIDATES: usize = 200;
const KEYED_AUTHORS: usize = 3;
const WELL_READ: u32 = 50;
/// Two numbers of one title are often those of two orders of reading.
const MIN_SERIAL_VOLUMES: usize = 3;
/// A series of an author may have a guest.
const MIN_PUBLISHED_AUTHORS: usize = 3;

pub struct Title {
    letters: String,
    words: Vec<String>,
    numbers: Vec<String>,
}

/// `Inductive` and `Deductive` or `Macroeconomics` and `Microeconomics`. Typos seldom hit
/// the first letter of a word.
fn are_two_words(word: &str, other: &str) -> bool {
    let is_opposite = |&(one, two): &(&str, &str)| {
        word.starts_with(one) && other.starts_with(two)
            || word.starts_with(two) && other.starts_with(one)
    };
    word.chars().next() != other.chars().next() || OPPOSITES.iter().any(is_opposite)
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
            && !self.has_another_word(other)
            && edit_distance(&self.letters, &other.letters, allowed) <= allowed
    }

    /// Whether the titles differ in one word, which is no typo.
    fn has_another_word(&self, other: &Title) -> bool {
        let missing = |words: &[String], known: &[String]| -> Vec<String> {
            words.iter().filter(|word| !known.contains(word)).cloned().collect()
        };
        let own = missing(&self.words, &other.words);
        let others = missing(&other.words, &self.words);
        matches!((&own[..], &others[..]), ([own], [other]) if are_two_words(own, other))
    }

    /// The same title with other articles, word order, edition words or typos.
    pub fn is_like(&self, other: &Title) -> bool {
        !self.letters.is_empty()
            && (self.letters == other.letters
                || self.words == other.words
                || self.is_misspelt(other))
    }

    /// `Canmore` and `Canmore and Kananaskis`.
    fn is_part_of(&self, other: &Title) -> bool {
        self.numbers == other.numbers
            && self.words.iter().all(|word| other.words.contains(word))
    }

    /// `Dune` and `God Emperor of Dune`, but not `Dune` and `Dune: The Graphic Novel`.
    fn is_another(&self, other: &Title) -> bool {
        !self.is_like(other)
            && !self.letters.starts_with(&other.letters)
            && !other.letters.starts_with(&self.letters)
    }
}

/// The title of a well-read work in English. Open Library has some books once more under
/// their original title, so only English titles tell two works apart.
pub fn known_title(book: &Book) -> Option<Title> {
    let english = language_index("en");
    let is_known = book.signal.readers() >= WELL_READ
        && book.main_language == Some(english)
        && book.title.chars().all(|letter| letter.is_ascii() || !letter.is_alphabetic())
        && !is_foreign_title(&book.title, english);
    is_known.then(|| Title::of(&book.title))
}

/// Libraries give a volume the ISBNs of its whole set or only the name of its series.
pub fn are_two_works(own: Option<&Title>, other: Option<&Title>) -> bool {
    own.zip(other).is_some_and(|(own, other)| own.is_another(other))
}

/// What follows the main title: a subtitle, or whatever stands behind a colon.
#[derive(PartialEq, Eq, Hash)]
pub struct Tail {
    words: Vec<String>,
    numbers: Vec<String>,
}

impl Tail {
    pub fn of(title: &str, subtitle: &str) -> Tail {
        let start = title.find([':', ';', '(', '/']).unwrap_or(title.len());
        let behind = &title[start..];
        let text = if behind.is_empty() { subtitle } else { behind };
        let is_contents = text.contains('/');
        let named = if is_contents { text.to_string() } else { outside_brackets(text) };

        let mut words = tokenize(&folded(&named));
        let is_empty_word = |word: &str| {
            SMALL_WORDS.contains(&word)
                || EDITION_WORDS.contains(&word)
                || GENRE_WORDS.contains(&word)
        };
        words.retain(|word| !is_empty_word(word));
        words.sort_unstable();
        words.dedup();

        let full = format!("{title} {subtitle}");
        let digits = full.split(|letter: char| !letter.is_ascii_digit());
        let mut numbers: Vec<String> = digits
            .map(|number| number.trim_start_matches('0').to_string())
            .filter(|number| (1..YEAR_DIGITS).contains(&number.len()))
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        Tail { words, numbers }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// A brand like `Chicken Soup for the Soul` alone is none of its many books.
    pub fn is_like(&self, other: &Tail, is_brand: bool) -> bool {
        let is_numbered = !self.numbers.is_empty() && !other.numbers.is_empty();
        if is_numbered && self.numbers != other.numbers {
            return false;
        }
        if self.is_empty() || other.is_empty() {
            return !is_brand || self.words == other.words;
        }
        let shared = self.words.iter().filter(|word| other.words.contains(word)).count();
        shared * 2 > self.words.len().min(other.words.len())
    }
}

/// A work too little known to be listed, by hashes of what tells it from others.
pub struct Unlisted {
    work: u32,
    title: u64,
    tail: u32,
    numbers: u32,
}

impl Unlisted {
    pub fn of(book: (u32, &str, &str), author: u32, name: &str) -> Option<Unlisted> {
        let (work, title, subtitle) = book;
        let main = title_key(title, &[name]);
        if main.is_empty() {
            return None;
        }
        let tail = Tail::of(title, subtitle);
        let short = |words: &[String]| match words {
            [] => 0,
            words => hash(&[words.join(" ").as_bytes()]) as u32 | 1,
        };
        Some(Unlisted {
            work,
            title: hash(&[&author.to_le_bytes(), main.as_bytes()]),
            tail: short(&tail.words),
            numbers: short(&tail.numbers),
        })
    }
}

/// The listed book each unlisted copy of it belongs to, by author and title.
pub fn copies_of_listed(
    unlisted: &[Unlisted],
    books: &[Book],
    authors: &Authors,
) -> Vec<(u32, u32)> {
    let identified = parallel::map(books, |book| {
        let author = *book.authors.first()?;
        let name = authors.get(author)?.name;
        let listed = (book.work, book.title.as_str(), book.subtitle.as_str());
        Some((Unlisted::of(listed, author, name)?, book.signal.readers()))
    });
    let mut listed: HashMap<u64, Vec<(Unlisted, u32)>> = HashMap::new();
    for (book, readers) in identified.into_iter().flatten() {
        listed.entry(book.title).or_default().push((book, readers));
    }
    let mut tails: HashMap<u64, HashSet<u32>> = HashMap::new();
    for book in unlisted.iter().chain(listed.values().flatten().map(|(book, _)| book)) {
        if book.tail != 0 && listed.contains_key(&book.title) {
            tails.entry(book.title).or_default().insert(book.tail);
        }
    }

    let owner = |copy: &Unlisted| {
        let is_brand =
            tails.get(&copy.title).is_some_and(|tails| tails.len() >= BRAND_TAILS);
        let is_same = |book: &Unlisted| {
            let is_open = !is_brand && (book.tail == 0 || copy.tail == 0);
            book.numbers == copy.numbers && (book.tail == copy.tail || is_open)
        };
        let known = listed.get(&copy.title)?.iter().filter(|(book, _)| is_same(book));
        let best = known.max_by_key(|(book, readers)| (book.tail == copy.tail, *readers));
        best.map(|(book, _)| (copy.work, book.work))
    };
    parallel::map(unlisted, owner).into_iter().flatten().collect()
}

fn outside_brackets(text: &str) -> String {
    let parts = text.split('(');
    let outside = parts.enumerate().filter_map(|(index, part)| match index {
        0 => Some(part),
        _ => part.split_once(')').map(|(_, outside)| outside),
    });
    outside.collect::<Vec<_>>().join(" ")
}

struct Listed<'a> {
    title: Title,
    /// The title of the work itself, in any language.
    known_title: Option<Title>,
    series: Title,
    kind: Kind,
    subtitle: String,
    position: u16,
    year: u16,
    authors: &'a [u32],
    name: &'a str,
    birth: u16,
    isbns: &'a [u32],
}

/// What the number of a book in its series tells.
#[derive(Clone, Copy, Default, PartialEq)]
enum Kind {
    #[default]
    Own,
    /// A series with books of several authors, whose numbers tell no volumes apart.
    Publishers,
    /// A series with several volumes of this one title.
    Serial,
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

    /// Whether the number belongs to a title of its own, not to one that is the series'.
    fn is_named(&self) -> bool {
        self.position == 0
            || self.kind != Kind::Serial
                && (self.position == 1 || self.series.letters != self.title.letters)
    }

    /// Whether numbers leave the titles one volume: two publishers number a book apart, so
    /// do lists by year of print and by time of the story.
    fn is_one_volume(&self, other: &Listed) -> bool {
        let is_numbered = self.position > 0 && other.position > 0;
        if !is_numbered || self.position == other.position {
            return true;
        }
        let kinds = [self.kind, other.kind];
        let is_typo = self.title.words != other.title.words;
        let is_named = self.is_named() && other.is_named();
        if is_typo || !is_named || kinds.contains(&Kind::Serial) {
            return false;
        }
        if self.series.letters != other.series.letters {
            return kinds.contains(&Kind::Publishers);
        }
        let is_apart = |book: &Listed| {
            book.title.is_distinct()
                && !book.title.is_part_of(&book.series)
                && !book.series.is_part_of(&book.title)
        };
        self.year > 0 && self.year == other.year && is_apart(self) && is_apart(other)
    }

    fn is_twin_of(&self, other: &Listed, isbn_only: bool) -> bool {
        let is_one_subtitle = self.subtitle.is_empty()
            || other.subtitle.is_empty()
            || self.subtitle == other.subtitle;
        let are_two =
            are_two_works(self.known_title.as_ref(), other.known_title.as_ref());
        if !self.is_one_volume(other) || !is_one_subtitle || are_two {
            return false;
        }
        let is_shared = |isbn: &&u32| other.isbns.binary_search(isbn).is_ok();
        let shared = self.isbns.iter().filter(is_shared).count();
        if !self.title.is_like(&other.title) {
            return !isbn_only && self.is_shortened(other, shared);
        }
        // One wrong ISBN must not join namesakes, like the two books `The Art of War`.
        let is_unsigned = self.authors.is_empty() || other.authors.is_empty();
        let shares_isbn = shared > 0
            && (is_unsigned
                || self.has_writer_of(other)
                || !self.name.is_empty() && is_one_person(self.name, other.name)
                || self.shares_most(other, shared));
        let is_certain =
            self.position == other.position || self.is_named() && other.is_named();
        shares_isbn || !isbn_only && is_certain && self.has_writer_of(other)
    }

    fn shares_most(&self, other: &Listed, shared: usize) -> bool {
        shared * 2 > self.isbns.len().min(other.isbns.len())
    }

    /// One wrong ISBN must not join a book with its sequel, so most have to be shared.
    fn is_shortened(&self, other: &Listed, shared: usize) -> bool {
        self.shares_most(other, shared)
            && self.has_writer_of(other)
            && (self.title.is_part_of(&other.title)
                || other.title.is_part_of(&self.title))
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

/// The kind of series of every entry.
fn kinds(entries: &[Entry], books: &[Book]) -> Vec<Kind> {
    let author = |entry: &Entry| books[entry.book].authors.first().copied();
    let keys = parallel::map(entries, |entry| {
        (series_family(&entry.series), title_key(&entry.title, &[]))
    });
    let mut authors: HashMap<&str, HashSet<u32>> = HashMap::new();
    let mut places: HashMap<_, HashSet<u16>> = HashMap::new();
    for (entry, (family, title)) in entries.iter().zip(&keys) {
        let Some(author) = author(entry).filter(|_| !family.is_empty()) else { continue };
        authors.entry(family).or_default().insert(author);
        if entry.series_position > 0 {
            let volumes = places.entry((author, family, title)).or_default();
            volumes.insert(entry.series_position);
        }
    }
    let kind = |(entry, (family, title)): (&Entry, &(String, String))| {
        let place = author(entry).map(|author| (author, family, title));
        let volumes = place.and_then(|place| places.get(&place)).map_or(0, HashSet::len);
        let writers = authors.get(family.as_str()).map_or(0, HashSet::len);
        match (volumes, writers) {
            (MIN_SERIAL_VOLUMES.., _) => Kind::Serial,
            (_, MIN_PUBLISHED_AUTHORS..) => Kind::Publishers,
            _ => Kind::Own,
        }
    };
    entries.iter().zip(&keys).map(kind).collect()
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
    let kinds = kinds(entries, books);
    let numbered: Vec<(&Entry, Kind)> = entries.iter().zip(kinds).collect();
    let listed = parallel::map(&numbered, |&(entry, kind)| {
        let book = &books[entry.book];
        let author = book.authors.first().copied();
        let known = author.and_then(|author| authors.get(author));
        let series = Title::of(&series_family(&entry.series));
        let listed = Listed {
            title: Title::of(&entry.title),
            known_title: known_title(book)
                .filter(|title| title.letters != series.letters),
            series,
            kind,
            subtitle: match_key(&book.subtitle),
            position: entry.series_position,
            year: book.year,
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
            ("The Colour of the Harbour", "The Color of the Harbour"),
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
            ("The Elements of Deductive Logic", "The Elements of Inductive Logic"),
            ("Principles of Macroeconomics", "Principles of Microeconomics"),
        ] {
            assert!(!is_like(left, right), "{left} / {right}");
        }
    }

    #[test]
    fn only_english_titles_of_read_works_tell_them_apart() {
        let is_known = |title: &str, readers| {
            let mut book = Book { title: title.to_string(), ..Book::default() };
            book.main_language = Some(language_index("en"));
            book.signal.want = readers;
            known_title(&book).is_some()
        };
        assert!(is_known("The Titan’s Curse", 50) && !is_known("The Titan’s Curse", 49));
        assert!(!is_known("Ὀδύσσεια", 900) && !is_known("Метро 2033", 900));
    }

    #[test]
    fn read_volumes_with_the_isbns_of_their_set_stay_apart() {
        let volume = |own_title: Option<&str>| Listed {
            title: Title::of("Percy Jackson"),
            known_title: own_title.map(Title::of),
            series: Title::of(""),
            kind: Kind::Own,
            subtitle: String::new(),
            position: 0,
            year: 0,
            authors: &[7],
            name: "Rick Riordan",
            birth: 0,
            isbns: &[1, 2],
        };
        let is_twin = |own, other| volume(own).is_twin_of(&volume(other), false);
        assert!(!is_twin(Some("The Last Olympian"), Some("The Titan's Curse")));
        assert!(!is_twin(Some("Prelude to Foundation"), Some("Foundation")));
        assert!(is_twin(None, Some("The Titan's Curse")));
        assert!(is_twin(Some("Titan's curse"), Some("The Titan's Curse")));
        assert!(is_twin(Some("Dune"), Some("Dune: The Graphic Novel")));
    }

    #[test]
    fn shortened_titles_need_their_author_and_most_isbns() {
        let book = |title: &str, isbns: &'static [u32], authors: &'static [u32]| Listed {
            title: Title::of(title),
            known_title: None,
            series: Title::of(""),
            kind: Kind::Own,
            subtitle: String::new(),
            position: 0,
            year: 0,
            authors,
            name: "Mara Vell",
            birth: 0,
            isbns,
        };
        let harbour = book("The Harbour", &[1, 2, 3], &[7]);
        let is_twin = |other: &Listed| harbour.is_twin_of(other, false);
        assert!(is_twin(&book("The Harbour and its Gulls", &[2], &[7])));
        assert!(!is_twin(&book("The Harbour and its Gulls", &[2], &[8])));
        assert!(!is_twin(&book("Harbour Lights", &[3, 4, 5], &[7])));
        assert!(!is_twin(&book("The Harbour 2", &[2], &[7])));
        assert!(!is_twin(&book("Gulls", &[2], &[7])));
    }

    #[test]
    fn tails_tell_the_books_of_one_main_title_apart() {
        let is_like = |left: (&str, &str), right: (&str, &str), is_brand| {
            Tail::of(left.0, left.1).is_like(&Tail::of(right.0, right.1), is_brand)
        };
        let harbour = ("The Harbour", "");
        for (left, right) in [
            (harbour, ("The Harbour: A Novel", "")),
            (harbour, ("The Harbour (Coast Library)", "")),
            (harbour, ("The Harbour", "how the coast was won")),
            (("The Harbour (1941)", ""), ("The Harbour (Coast Library)", "")),
            (
                ("The Harbour", "coast stories of love"),
                ("The Harbour: Coast stories", ""),
            ),
        ] {
            assert!(is_like(left, right, false), "{left:?} / {right:?}");
        }
        for (left, right) in [
            (("The Harbour", "Shadowland"), ("The Harbour", "Darkest Hour")),
            (("The Harbour: (Book 2: Dawn)", ""), ("The Harbour: (Book 3: Dawn)", "")),
            (("Harbour Tales (Gulls / Tide)", ""), ("Harbour Tales (Fog / Rain)", "")),
        ] {
            assert!(!is_like(left, right, false), "{left:?} / {right:?}");
        }
        assert!(!is_like(harbour, ("The Harbour", "Darkest Hour"), true));
        assert!(is_like(harbour, ("The Harbour", "a novel"), true));
    }

    #[test]
    fn unlisted_copies_belong_to_the_listed_book_of_their_author() {
        let mut authors = Authors::default();
        authors.add(7, "Mara Vell");
        let book = |work, title: &str, subtitle: &str| Book {
            work,
            title: title.to_string(),
            subtitle: subtitle.to_string(),
            authors: vec![7],
            ..Book::default()
        };
        let books = [
            book(1, "The Harbour", ""),
            book(2, "Coast Tales", "Gulls"),
            book(3, "Coast Tales", "Tide"),
            book(4, "Coast Tales", "Fog"),
        ];
        let unlisted = |work, title, subtitle, author| {
            Unlisted::of((work, title, subtitle), author, "Mara Vell").unwrap()
        };
        let copies = [
            unlisted(11, "Harbour: a novel", "", 7),
            unlisted(12, "The Harbour", "", 8),
            unlisted(13, "The Harbour", "book 2", 7),
            unlisted(14, "Coast tales", "tide", 7),
            unlisted(15, "Coast Tales", "Rain", 7),
            unlisted(16, "Coast Tales", "", 7),
        ];
        assert_eq!(copies_of_listed(&copies, &books, &authors), [(11, 1), (14, 3)]);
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
                known_title: None,
                series: Title::of(series),
                kind: Kind::Own,
                subtitle: String::new(),
                position,
                year: 0,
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
        let published = |title, at| Listed {
            kind: Kind::Publishers,
            ..listed(title, &[7], "Pocket Classics", at)
        };
        let numbered = listed("Quiet Harbour", &[7], "Coast Tales", 3);
        assert!(is_twin(&published("Quiet Harbour", 40), &numbered));
        assert!(!is_twin(&published("Quite Harbour", 40), &numbered));
        assert!(!is_twin(&listed("Quiet Harbour", &[7], "Other Tales", 4), &numbered));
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
        let books: &[(&str, u32, u16, &[u32])] = &[
            ("The Art of War", 7, 0, &[1, 2, 3, 4]),
            ("The Art of War", 8, 0, &[4, 5, 6]),
        ];
        assert!(merged(books, "en").is_empty());
        let books: &[(&str, u32, u16, &[u32])] =
            &[("七つの大罪", 7, 0, &[]), ("七つの大罪", 7, 0, &[])];
        assert!(merged(books, "ja").is_empty());
        assert_eq!(merged(books, "ko"), [(11, 10)]);
    }
}
