// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::Database;
use crate::isbn::isbn_key;
use crate::words::{ARTICLES, hash, tokenize};
use bytemuck::{Pod, Zeroable};
use std::cell::RefCell;
use std::io;
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;
use zstd::zstd_safe::{DCtx, DDict, get_frame_content_size};

pub const TITLE_END: u32 = u32::MAX - 1;
pub const COVERED: u16 = 1 << 15;
pub const POPULAR: usize = 2500;
pub const OWN_ISBNS: usize = 3;
/// Works with a higher number come from libraries, not from Open Library.
pub const LIBRARY_WORKS: u32 = 1_000_000_000;
const CARD_BYTES: usize = 128;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Edition {
    pub work: u32,
    pub group: u32,
    pub card: u32,
    pub series: u32,
    pub position: u32,
    pub cover: u32,
    pub readers: u32,
    pub ratings: u32,
    pub popularity: f32,
    pub year: u16,
    pub language: u8,
    pub rating: u8,
    pub editions_low: u8,
    pub cover_source: u8,
    pub is_companion: u8,
    pub editions_high: u8,
}

impl Edition {
    pub fn rating(&self) -> f64 {
        f64::from(self.rating) / 20.0
    }

    pub fn editions(&self) -> u16 {
        u16::from_le_bytes([self.editions_low, self.editions_high])
    }

    pub fn series(&self) -> Option<u32> {
        self.series.checked_sub(1)
    }

    pub fn has_cover(&self) -> bool {
        self.cover_source != 0
    }

    pub fn is_companion(&self) -> bool {
        self.is_companion == 1
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Author {
    pub number: u32,
    pub credit: u32,
    pub born: u32,
    pub died: u32,
    pub works: u32,
    pub unused: u32,
    pub languages: u64,
}

pub struct Card<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub tags: &'a [u8],
    pub credits: Vec<u32>,
}

#[derive(Default)]
pub struct CardWords {
    pub title: Vec<u32>,
    pub main_title: usize,
    pub alternate: Vec<u32>,
    pub main_alternate: usize,
    pub subtitle: Vec<u32>,
    pub series: Vec<u32>,
    pub authors: Vec<u32>,
    pub foreign: Vec<u32>,
}

impl CardWords {
    pub fn main_title(&self) -> &[u32] {
        &self.title[..self.main_title.min(self.title.len())]
    }

    pub fn all(&self) -> impl Iterator<Item = &u32> {
        let titles = self.title.iter().chain(&self.alternate).chain(&self.series);
        titles.chain(&self.authors).chain(&self.foreign)
    }

    pub fn own(&self) -> impl Iterator<Item = &u32> {
        let titles = self.title.iter().chain(&self.subtitle).chain(&self.alternate);
        titles.chain(&self.series).chain(&self.authors)
    }

    fn clear(&mut self) {
        for list in [
            &mut self.title,
            &mut self.alternate,
            &mut self.subtitle,
            &mut self.series,
            &mut self.authors,
            &mut self.foreign,
        ] {
            list.clear();
        }
    }
}

#[derive(Default)]
pub struct Details {
    pub translated: bool,
    pub description: String,
    pub isbns: Vec<u32>,
    pub machine_titles: Vec<(String, String)>,
    pub descriptions: Vec<(String, String)>,
    pub identifiers: Vec<String>,
    pub titles: Vec<(String, String)>,
    pub translators: Vec<String>,
    pub original_title: String,
    pub contributors: Vec<(String, String)>,
    /// Numbers of tags of its language.
    pub themes: Vec<u32>,
    record: Vec<u8>,
    printings: Range<usize>,
    /// Page counts of the printings, none if no printing has one.
    pages: Vec<u32>,
}

impl Details {
    /// The record of a work, with its own id and ISBNs where the record leaves them out.
    fn new(record: Vec<u8>, work: u32) -> Details {
        let mut bytes = Cursor(&record);
        let details = Details {
            translated: bytes.byte() == 1,
            description: bytes.text().to_string(),
            isbns: bytes.numbers(),
            machine_titles: bytes.pairs(),
            descriptions: bytes.pairs(),
            identifiers: bytes.texts(),
            titles: bytes.pairs(),
            translators: bytes.texts(),
            original_title: bytes.text().to_string(),
            ..Default::default()
        };
        let count = bytes.number();
        let start = record.len() - bytes.0.len();
        (0..count).for_each(|_| Printing::read(&mut bytes).ignore());
        let printings = start..record.len() - bytes.0.len();
        let contributors = bytes.pairs();
        let themes = bytes.numbers();
        let pages = bytes.numbers();
        let mut details =
            Details { printings, contributors, themes, pages, record, ..details };
        if details.isbns.is_empty() {
            details.isbns = own_isbns(details.printings().map(|printing| printing.isbn));
        }
        let own = format!("ol:OL{work}W");
        if work < LIBRARY_WORKS && !details.identifiers.contains(&own) {
            details.identifiers.insert(0, own);
        }
        details
    }

    pub fn printings(&self) -> impl Iterator<Item = Printing<'_>> {
        let mut bytes = Cursor(&self.record[self.printings.clone()]);
        let mut pages = self.pages.iter().copied();
        std::iter::from_fn(move || {
            let pages = pages.next().unwrap_or(0);
            (!bytes.0.is_empty())
                .then(|| Printing { pages, ..Printing::read(&mut bytes) })
        })
    }
}

pub struct Printing<'a> {
    pub year: u32,
    pub publisher: &'a str,
    pub isbn: &'a str,
    pub formats: u8,
    pub identifier: &'a str,
    pub cover: u32,
    pub language: &'a str,
    pub price: &'a str,
    /// 0 if unknown.
    pub pages: u32,
}

pub fn own_isbns<'a>(printed: impl Iterator<Item = &'a str>) -> Vec<u32> {
    printed.filter_map(isbn_key).take(OWN_ISBNS).collect()
}

impl<'a> Printing<'a> {
    pub fn read(bytes: &mut Cursor<'a>) -> Printing<'a> {
        Printing {
            year: bytes.number(),
            publisher: bytes.text(),
            isbn: bytes.text(),
            formats: bytes.byte(),
            identifier: bytes.text(),
            cover: bytes.number(),
            language: bytes.text(),
            price: bytes.text(),
            pages: 0,
        }
    }

    fn ignore(self) {}
}

#[derive(Default)]
pub struct Person {
    pub bio_language: String,
    pub bio: String,
    pub names: Vec<String>,
    pub identifiers: Vec<String>,
    pub translated_bios: Vec<(String, String)>,
}

pub const THEME: &str = "theme";

pub struct Tag {
    number: u32,
    pub slug: String,
    pub label: String,
    pub category: String,
    pub works: u32,
    pub weight: f32,
}

impl Tag {
    pub fn importance(&self) -> f32 {
        self.weight * self.weight
    }
}

pub struct Language {
    pub code: String,
    pub tags: Vec<Tag>,
    popular: OnceLock<Vec<Popular>>,
}

impl Language {
    pub fn tag(&self, number: u32) -> Option<&Tag> {
        self.tags.get(number as usize)
    }

    pub fn importance(&self, tag: u8) -> f32 {
        self.tag(tag.into()).map_or(0.0, Tag::importance)
    }
}

pub struct Popular {
    pub edition: u32,
    pub popularity: f32,
    pub tags: Vec<u8>,
    pub norm: f32,
}

#[derive(Clone, Default)]
struct Part {
    starts: Range<usize>,
    items: Range<usize>,
}

struct Records {
    part: Part,
    dictionary: DDict<'static>,
}

thread_local! {
    static DECOMPRESSOR: RefCell<DCtx<'static>> = RefCell::new(DCtx::create());
}

pub struct Books {
    database: Database,
    pub release: String,
    pub languages: Vec<Language>,
    editions: Range<usize>,
    cards: Range<usize>,
    listed: Part,
    listed_years: Range<usize>,
    tagged: Part,
    group_ids: Range<usize>,
    members: Part,
    ids: Range<usize>,
    isbns: Range<usize>,
    credit_authors: Range<usize>,
    credits: Part,
    series: Part,
    volumes: Part,
    authors: Range<usize>,
    author_works: Range<usize>,
    author_ids: Range<usize>,
    credit_hashes: Range<usize>,
    credit_names: Part,
    title_hashes: Range<usize>,
    foreign_titles: Part,
    people: Records,
    details: Records,
    terms: Part,
    postings: Part,
    prefixes: Range<usize>,
    prefix_matches: Range<usize>,
    typos: Range<usize>,
    pub articles: Vec<u32>,
}

impl Books {
    pub fn open(directory: &Path) -> io::Result<Books> {
        let (index, database) = Database::map_release(directory)?;
        Books::new(database, index.release)
    }

    pub fn new(database: Database, release: String) -> io::Result<Books> {
        let missing = |name: &str| io::Error::other(format!("books.bin has no {name}"));
        let range = |name: &str| match database.has(name) {
            true => Ok(database.range(name)),
            false => Err(missing(name)),
        };
        let part = |starts: &str, items: &str| {
            Ok::<_, io::Error>(Part { starts: range(starts)?, items: range(items)? })
        };
        let records = |name: &str| {
            let dictionary = database.bytes(&format!("{name}_dictionary"));
            Ok::<_, io::Error>(Records {
                part: part(&format!("{name}_starts"), name)?,
                dictionary: DDict::create(dictionary),
            })
        };
        let mut books = Books {
            release,
            languages: Vec::new(),
            editions: range("editions")?,
            cards: range("cards")?,
            listed: part("listed_starts", "listed")?,
            listed_years: range("listed_years")?,
            tagged: part("tagged_starts", "tagged")?,
            group_ids: range("groups")?,
            members: part("member_starts", "members")?,
            ids: range("ids")?,
            isbns: range("isbns")?,
            credit_authors: range("credit_authors")?,
            credits: part("credit_starts", "credits")?,
            series: part("series_starts", "series")?,
            volumes: part("volume_starts", "volumes")?,
            authors: range("authors")?,
            author_works: range("author_works")?,
            author_ids: range("author_ids")?,
            credit_hashes: range("credit_hashes")?,
            credit_names: part("credit_name_starts", "credit_names").unwrap_or_default(),
            title_hashes: range("title_hashes").unwrap_or_default(),
            foreign_titles: part("foreign_title_starts", "foreign_titles")
                .unwrap_or_default(),
            people: records("people")?,
            details: records("details")?,
            terms: part("term_starts", "terms")?,
            postings: part("posting_starts", "postings")?,
            prefixes: range("prefixes")?,
            prefix_matches: range("prefix_matches")?,
            typos: range("typos")?,
            articles: Vec::new(),
            database,
        };
        books.languages = books.read_languages().ok_or_else(|| missing("languages"))?;
        books.articles =
            ARTICLES.iter().filter_map(|word| books.find_term(word)).collect();
        Ok(books)
    }

    fn read_languages(&self) -> Option<Vec<Language>> {
        let meta = std::str::from_utf8(self.database.bytes("meta")).ok()?;
        let codes = meta.lines().find_map(|line| line.strip_prefix("languages="))?;
        let tags = self.database.lists::<u8>("tag_starts", "tags");
        let mut number = 0;
        let languages = codes.split(',').enumerate().map(|(index, code)| {
            let tags = read_tags(Cursor(tags.get(index)), number);
            number += tags.len() as u32;
            Language { code: code.to_string(), tags, popular: OnceLock::new() }
        });
        Some(languages.collect())
    }

    fn rows<T: Pod>(&self, range: &Range<usize>) -> &[T] {
        self.database.at(range)
    }

    fn list<T: Pod>(&self, part: &Part, index: u32) -> &[T] {
        let starts: &[u32] = self.rows(&part.starts);
        let index = index as usize;
        &self.rows(&part.items)[starts[index] as usize..starts[index + 1] as usize]
    }

    fn lists<T: Pod>(&self, part: &Part, lists: Range<u32>) -> &[T] {
        let starts: &[u32] = self.rows(&part.starts);
        let [start, end] = [lists.start, lists.end].map(|list| starts[list as usize]);
        &self.rows(&part.items)[start as usize..end as usize]
    }

    fn record(&self, records: &Records, index: u32) -> Option<Vec<u8>> {
        let compressed: &[u8] = self.list(&records.part, index);
        let size = get_frame_content_size(compressed).ok().flatten()?;
        let mut record = Vec::with_capacity(size as usize);
        DECOMPRESSOR
            .with_borrow_mut(|context| {
                context.decompress_using_ddict(
                    &mut record,
                    compressed,
                    &records.dictionary,
                )
            })
            .ok()?;
        Some(record)
    }

    pub fn release_memory(&self) {
        self.database.release_memory();
    }

    pub fn language(&self, code: &str) -> Option<u8> {
        let found = self.languages.iter().position(|language| language.code == code);
        found.map(|index| index as u8)
    }

    pub fn code(&self, language: u8) -> &str {
        &self.languages[usize::from(language)].code
    }

    pub fn editions(&self) -> &[Edition] {
        self.rows(&self.editions)
    }

    pub fn edition(&self, number: u32) -> &Edition {
        &self.editions()[number as usize]
    }

    pub fn id(&self, group: u32) -> u32 {
        self.rows::<u32>(&self.group_ids)[group as usize]
    }

    pub fn group_count(&self) -> usize {
        self.rows::<u32>(&self.group_ids).len()
    }

    pub fn group(&self, id: u32) -> Option<u32> {
        find(self.rows(&self.ids), id)
    }

    pub fn members(&self, group: u32) -> &[u32] {
        self.list(&self.members, group)
    }

    pub fn member(&self, group: u32, language: u8) -> Option<u32> {
        let mut members = self.members(group).iter().copied();
        members.find(|&number| self.edition(number).language == language)
    }

    pub fn shown(&self, group: u32, wanted: Option<u8>) -> u32 {
        let wanted = wanted.and_then(|language| self.member(group, language));
        wanted.unwrap_or_else(|| self.members(group)[0])
    }

    pub fn listed(&self, language: u8) -> &[u32] {
        self.list(&self.listed, language.into())
    }

    pub fn years(&self, language: u8) -> &[u16] {
        let starts: &[u32] = self.rows(&self.listed.starts);
        let start = starts[usize::from(language)] as usize;
        &self.rows(&self.listed_years)[start..start + self.listed(language).len()]
    }

    pub fn popular(&self, language: u8) -> &[Popular] {
        let own = &self.languages[usize::from(language)];
        own.popular.get_or_init(|| {
            let listed = self.listed(language);
            let listed = &listed[..listed.len().min(POPULAR)];
            self.load_cards(listed);
            let popular = listed.iter().map(|&number| {
                let edition = self.edition(number);
                let tags = self.card(edition).tags.to_vec();
                let norm: f32 = tags.iter().map(|&tag| own.importance(tag)).sum();
                Popular {
                    edition: number,
                    popularity: edition.popularity,
                    tags,
                    norm: norm.sqrt(),
                }
            });
            popular.collect()
        })
    }

    pub fn tagged(&self, tag: &Tag) -> &[u32] {
        self.list(&self.tagged, tag.number)
    }

    /// Whether an edition is on the list of a tag. Its card tells all tags but themes faster.
    pub fn is_tagged(&self, number: u32, tag: &Tag) -> bool {
        let listed = self.listed(self.edition(number).language);
        let place = listed.binary_search(&number);
        place.is_ok_and(|place| self.tagged(tag).binary_search(&(place as u32)).is_ok())
    }

    pub fn isbn(&self, key: u32) -> Option<u32> {
        find(self.rows(&self.isbns), key)
    }

    fn card_bytes(&self, edition: &Edition) -> Cursor<'_> {
        Cursor(&self.rows::<u8>(&self.cards)[edition.card as usize..])
    }

    pub fn card(&self, edition: &Edition) -> Card<'_> {
        let mut bytes = self.card_bytes(edition);
        for _ in 0..2 {
            bytes.skip_numbers();
            bytes.number();
        }
        bytes.skip_numbers();
        let credits = bytes.numbers();
        let count = bytes.number() as usize;
        let tags = bytes.take(count);
        Card { credits, tags, title: bytes.text(), subtitle: bytes.text() }
    }

    pub fn load_editions(&self, numbers: &[u32]) {
        let size = size_of::<Edition>();
        self.database.prefetch(numbers.iter().map(|&number| {
            let start = self.editions.start + number as usize * size;
            start..start + size
        }));
    }

    pub fn load_cards(&self, numbers: &[u32]) {
        self.load_editions(numbers);
        self.database.prefetch(numbers.iter().map(|&number| {
            let start = self.cards.start + self.edition(number).card as usize;
            start..start + CARD_BYTES
        }));
    }

    /// Everything `read_words` reads.
    pub fn load_words(&self, numbers: &[u32]) {
        self.load_cards(numbers);
        let editions = || numbers.iter().map(|&number| self.edition(number));
        let credits: Vec<u32> =
            editions().flat_map(|edition| self.card(edition).credits).collect();
        let groups: Vec<u32> = editions().map(|edition| edition.group).collect();
        self.load_lists(&[
            (&self.credits, 1, &credits),
            (&self.credit_names, 4, &credits),
            (&self.foreign_titles, 4, &groups),
        ]);
    }

    /// The lists at the given places, with the size of their items.
    fn load_lists(&self, lists: &[(&Part, usize, &[u32])]) {
        let lists = || lists.iter().filter(|(part, _, _)| !part.starts.is_empty());
        self.database.prefetch(lists().flat_map(|(part, _, places)| {
            places.iter().map(|&place| {
                let start = part.starts.start + place as usize * 4;
                start..start + 8
            })
        }));
        self.database.prefetch(lists().flat_map(|(part, size, places)| {
            let starts: &[u32] = self.rows(&part.starts);
            places.iter().map(move |&place| {
                let [start, end] =
                    [place, place + 1].map(|place| starts[place as usize] as usize);
                part.items.start + start * size..part.items.start + end * size
            })
        }));
    }

    pub fn read_words(&self, edition: &Edition, words: &mut CardWords) {
        words.clear();
        let mut bytes = self.card_bytes(edition);
        bytes.numbers_into(&mut words.title);
        words.main_title = bytes.number() as usize;
        bytes.numbers_into(&mut words.alternate);
        words.main_alternate = bytes.number() as usize;
        bytes.numbers_into(&mut words.subtitle);
        if let Some(series) = edition.series() {
            Cursor(self.list(&self.series, series)).numbers_into(&mut words.series);
        }
        let has_names = !self.credit_names.items.is_empty();
        for _ in 0..bytes.number() {
            let credit = bytes.number();
            Cursor(self.list(&self.credits, credit)).numbers_into(&mut words.authors);
            if has_names {
                words.authors.extend(self.list::<u32>(&self.credit_names, credit));
            }
        }
        if !self.foreign_titles.items.is_empty() {
            words.foreign.extend(self.list::<u32>(&self.foreign_titles, edition.group));
        }
    }

    pub fn titled(&self, title: &[&str]) -> impl Iterator<Item = u32> + '_ {
        let title = match title {
            [first, rest @ ..] if !rest.is_empty() && ARTICLES.contains(first) => rest,
            _ => title,
        };
        hashed(self.rows(&self.title_hashes), hash(&title.join(" ")))
    }

    pub fn details(&self, number: u32) -> Details {
        let work = self.edition(number).work;
        let record = self.record(&self.details, number);
        record.map(|record| Details::new(record, work)).unwrap_or_default()
    }

    pub fn credit_name(&self, credit: u32) -> &str {
        let mut bytes = Cursor(self.list(&self.credits, credit));
        bytes.skip_numbers();
        bytes.text()
    }

    pub fn credit_author(&self, credit: u32) -> u32 {
        self.rows::<u32>(&self.credit_authors)[credit as usize]
    }

    pub fn series_name(&self, series: u32) -> &str {
        let mut bytes = Cursor(self.list(&self.series, series));
        bytes.skip_numbers();
        bytes.text()
    }

    pub fn series_count(&self) -> usize {
        self.rows::<u32>(&self.series.starts).len().saturating_sub(1)
    }

    pub fn volumes(&self, series: u32) -> &[[u32; 2]] {
        self.list(&self.volumes, series)
    }

    pub fn author_of_number(&self, number: u32) -> Option<u32> {
        find(self.rows(&self.author_ids), number)
    }

    pub fn author_of_name(&self, name: &str) -> Option<u32> {
        let name = tokenize(name);
        let credits = hashed(self.rows(&self.credit_hashes), hash(&name.join(" ")));
        let credits =
            credits.filter(|&credit| tokenize(self.credit_name(credit)) == name);
        let authors = credits.map(|credit| self.credit_author(credit));
        authors
            .min_by_key(|&author| self.members(self.author_works(author)[0]).iter().min())
    }

    pub fn author_count(&self) -> usize {
        self.rows::<Author>(&self.authors).len().saturating_sub(1)
    }

    pub fn author(&self, index: u32) -> &Author {
        &self.rows::<Author>(&self.authors)[index as usize]
    }

    pub fn author_works(&self, index: u32) -> &[u32] {
        let [author, next] = [index, index + 1].map(|index| self.author(index).works);
        &self.rows(&self.author_works)[author as usize..next as usize]
    }

    pub fn author_languages(&self, index: u32) -> impl Iterator<Item = u8> {
        let languages = self.author(index).languages;
        (0..64).filter(move |language| languages >> language & 1 == 1)
    }

    pub fn author_name(&self, index: u32, wanted: Option<u8>) -> &str {
        let wanted = wanted.filter(|&language| {
            self.author_languages(index).any(|known| known == language)
        });
        let credited = wanted.and_then(|language| {
            let mut works = self.author_works(index).iter();
            let edition = works.find_map(|&group| self.member(group, language))?;
            let credits = self.card(self.edition(edition)).credits;
            credits.into_iter().find(|&credit| self.credit_author(credit) == index)
        });
        self.credit_name(credited.unwrap_or(self.author(index).credit))
    }

    pub fn person(&self, index: u32) -> Person {
        let Some(record) = self.record(&self.people, index) else {
            return Person::default();
        };
        let mut bytes = Cursor(&record);
        Person {
            bio_language: bytes.text().to_string(),
            bio: bytes.text().to_string(),
            names: bytes.texts(),
            identifiers: bytes.texts(),
            translated_bios: bytes.pairs(),
        }
    }
}

impl Books {
    pub fn term(&self, term: u32) -> &str {
        std::str::from_utf8(self.list(&self.terms, term)).unwrap_or_default()
    }

    fn term_count(&self) -> u32 {
        self.rows::<u32>(&self.terms.starts).len() as u32 - 1
    }

    fn boundary(&self, is_before: impl Fn(&[u8]) -> bool) -> u32 {
        let (mut low, mut high) = (0, self.term_count());
        while low < high {
            let middle = low.midpoint(high);
            match is_before(self.list(&self.terms, middle)) {
                true => low = middle + 1,
                false => high = middle,
            }
        }
        low
    }

    pub fn find_term(&self, word: &str) -> Option<u32> {
        let term = self.boundary(|text| text < word.as_bytes());
        (term < self.term_count() && self.term(term) == word).then_some(term)
    }

    pub fn terms_starting_with(&self, prefix: &str) -> Range<u32> {
        let prefix = prefix.as_bytes();
        let first = self.boundary(|text| text < prefix);
        first..self.boundary(|text| text < prefix || text.starts_with(prefix))
    }

    /// Everything `term` reads.
    pub fn load_terms(&self, terms: &[u32]) {
        self.load_lists(&[(&self.terms, 1, terms)]);
    }

    pub fn postings(&self, term: u32) -> &[u32] {
        self.list(&self.postings, term)
    }

    pub fn postings_of(&self, terms: &Range<u32>) -> &[u32] {
        self.lists(&self.postings, terms.clone())
    }

    pub fn common_prefix(&self, terms: &Range<u32>) -> Option<&[u32]> {
        let prefixes: &[[u32; 3]] = self.rows(&self.prefixes);
        let key = |row: &[u32; 3]| (row[0], std::cmp::Reverse(row[1]));
        let wanted = (terms.start, std::cmp::Reverse(terms.end));
        let row = prefixes.binary_search_by_key(&wanted, key).ok()?;
        let [start, end] = [row, row + 1].map(|row| prefixes[row][2] as usize);
        Some(&self.rows(&self.prefix_matches)[start..end])
    }

    /// The terms with any of the hashes. Searches for all of them in step, so each step
    /// waits for the disk once and not once per hash.
    pub fn typos(&self, hashes: &[u32]) -> Vec<u32> {
        let pairs: &[[u32; 2]] = self.rows(&self.typos);
        let mut places = vec![0..pairs.len(); hashes.len()];
        while places.iter().any(|place| place.start < place.end) {
            self.database.prefetch(places.iter().map(|place| {
                let middle = place.start.midpoint(place.end);
                let start = self.typos.start + middle * size_of::<[u32; 2]>();
                start..start + 1
            }));
            for (place, &hash) in places.iter_mut().zip(hashes) {
                let middle = place.start.midpoint(place.end);
                if middle < place.end && pairs[middle][0] < hash {
                    place.start = middle + 1;
                } else {
                    place.end = middle;
                }
            }
        }
        let found = places.iter().zip(hashes).flat_map(|(place, &hash)| {
            pairs[place.start..].iter().take_while(move |pair| pair[0] == hash)
        });
        found.map(|pair| pair[1]).collect()
    }
}

fn read_tags(mut bytes: Cursor, first: u32) -> Vec<Tag> {
    let mut tags = Vec::new();
    while !bytes.0.is_empty() {
        tags.push(Tag {
            number: first + tags.len() as u32,
            slug: bytes.text().to_string(),
            label: bytes.text().to_string(),
            category: bytes.text().to_string(),
            works: bytes.number(),
            weight: f32::from_le_bytes(bytes.take(4).try_into().unwrap_or_default()),
        });
    }
    tags
}

fn hashed(pairs: &[[u32; 2]], hash: u32) -> impl Iterator<Item = u32> + '_ {
    let first = pairs.partition_point(|&[known, _]| known < hash);
    let found = pairs[first..].iter().take_while(move |pair| pair[0] == hash);
    found.map(|pair| pair[1])
}

fn find(pairs: &[[u32; 2]], key: u32) -> Option<u32> {
    let index = pairs.binary_search_by_key(&key, |pair| pair[0]).ok()?;
    Some(pairs[index][1])
}

pub struct Cursor<'a>(pub &'a [u8]);

impl<'a> Cursor<'a> {
    pub fn take(&mut self, length: usize) -> &'a [u8] {
        let (taken, rest) = self.0.split_at(length.min(self.0.len()));
        self.0 = rest;
        taken
    }

    pub fn byte(&mut self) -> u8 {
        self.take(1).first().copied().unwrap_or_default()
    }

    pub fn number(&mut self) -> u32 {
        let mut value = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.byte();
            value |= u32::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                break;
            }
        }
        value
    }

    fn count(&mut self) -> usize {
        (self.number() as usize).min(self.0.len())
    }

    pub fn numbers_into(&mut self, numbers: &mut Vec<u32>) {
        let count = self.count();
        numbers.extend((0..count).map(|_| self.number()));
    }

    pub fn numbers(&mut self) -> Vec<u32> {
        let mut numbers = Vec::new();
        self.numbers_into(&mut numbers);
        numbers
    }

    pub fn skip_numbers(&mut self) {
        for _ in 0..self.number() {
            self.number();
        }
    }

    pub fn text(&mut self) -> &'a str {
        let length = self.number() as usize;
        std::str::from_utf8(self.take(length)).unwrap_or_default()
    }

    pub fn texts(&mut self) -> Vec<String> {
        let count = self.count();
        (0..count).map(|_| self.text().to_string()).collect()
    }

    pub fn pairs(&mut self) -> Vec<(String, String)> {
        let count = self.count();
        (0..count).map(|_| (self.text().to_string(), self.text().to_string())).collect()
    }
}
