// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::database::Database;
use crate::text::{Cursor, put_numbers, put_pairs, put_text, put_texts};
use rayon::prelude::*;
use rustc_hash::FxHashMap;

pub const OPEN_LIBRARY_COVER: u8 = 5;
const EMPTY_EXTRAS: [u8; 7] = [0; 7];

pub use books::{Author as AuthorRow, Edition as EditionRow};

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Credit {
    pub author: u32,
    pub name: String,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Details {
    pub translated: bool,
    pub description: String,
    pub isbns: Vec<u32>,
    pub extras: Vec<u8>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Edition {
    pub work: u32,
    pub unified: u32,
    pub language: u8,
    pub title: String,
    pub subtitle: String,
    pub alternate: String,
    pub credits: Vec<Credit>,
    pub tags: Vec<u8>,
    pub series: Option<(u32, u32)>,
    pub year: u16,
    pub cover_source: u8,
    pub cover: u32,
    pub readers: u32,
    pub ratings: u32,
    pub rating: u8,
    pub editions: u16,
    pub popularity: f32,
    pub is_companion: bool,
    pub details: Box<[u8]>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Series {
    pub name: String,
    pub volumes: Vec<(u32, u32)>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Person {
    pub bio_language: String,
    pub bio: String,
    pub names: Vec<String>,
    pub identifiers: Vec<String>,
    pub translated_bios: Vec<(String, String)>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Author {
    pub born: u32,
    pub died: u32,
    pub person: Option<Person>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Tag {
    pub slug: String,
    pub label: String,
    pub category: String,
    pub weight: f32,
}

#[derive(Default)]
pub struct Catalogue {
    pub release: String,
    pub languages: Vec<String>,
    pub tags: Vec<Vec<Tag>>,
    pub editions: Vec<Edition>,
    pub series: Vec<Series>,
    pub authors: FxHashMap<u32, Author>,
    pub author_aliases: FxHashMap<u32, u32>,
    pub ids: FxHashMap<u32, u32>,
    pub isbns: Vec<(u32, u8, u32)>,
    pub machine_titles: FxHashMap<u32, Vec<(String, String)>>,
}

/// The ISBNs of the first editions, which a book states only when its own differ, and the
/// numbers of its themes.
fn isbns_and_themes(extras: &[u8]) -> (Vec<u32>, Vec<u32>) {
    if extras.is_empty() {
        return Default::default();
    }
    let mut cursor = books::Cursor(extras);
    cursor.pairs();
    cursor.texts();
    cursor.pairs();
    cursor.texts();
    cursor.text();
    let count = cursor.number();
    let printed: Vec<&str> =
        (0..count).map(|_| books::Printing::read(&mut cursor).isbn).collect();
    cursor.pairs();
    (books::own_isbns(printed.into_iter()), cursor.numbers())
}

impl Details {
    pub fn is_empty(&self) -> bool {
        self.description.is_empty() && self.isbns.is_empty() && self.extras.is_empty()
    }

    pub fn encode(&self, machine_titles: &[(String, String)]) -> Vec<u8> {
        if self.is_empty() && machine_titles.is_empty() {
            return Vec::new();
        }
        let mut record = vec![u8::from(self.translated)];
        put_text(&mut record, &self.description);
        let is_repeated = isbns_and_themes(&self.extras).0 == self.isbns;
        let isbns = if is_repeated { &[][..] } else { &self.isbns };
        put_numbers(&mut record, isbns);
        put_pairs(&mut record, machine_titles);
        match self.extras.is_empty() {
            true => record.extend(EMPTY_EXTRAS),
            false => record.extend(&self.extras),
        }
        record
    }

    pub fn unpacked(record: &[u8]) -> Details {
        Details::decode(record).0
    }

    pub fn decode(record: &[u8]) -> (Details, Vec<(String, String)>) {
        if record.is_empty() {
            return Default::default();
        }
        let mut cursor = Cursor(record);
        let translated = cursor.byte() == 1;
        let description = cursor.text();
        let mut isbns = cursor.numbers();
        let machine_titles = cursor.pairs();
        let extras = match cursor.0 == EMPTY_EXTRAS {
            true => Vec::new(),
            false => cursor.0.to_vec(),
        };
        if isbns.is_empty() {
            isbns = isbns_and_themes(&extras).0;
        }
        (Details { translated, description, isbns, extras }, machine_titles)
    }

    pub fn themes(&self) -> Vec<u32> {
        isbns_and_themes(&self.extras).1
    }

    pub fn titles(&self) -> Vec<String> {
        let mut cursor = Cursor(&self.extras);
        cursor.pairs();
        cursor.texts();
        let labels = cursor.pairs().into_iter().map(|(_, title)| title);
        cursor.texts();
        let original = cursor.text();
        labels.chain([original]).filter(|title| !title.is_empty()).collect()
    }
}

impl Person {
    pub fn encode(&self) -> Vec<u8> {
        let mut record = Vec::new();
        put_text(&mut record, &self.bio_language);
        put_text(&mut record, &self.bio);
        put_texts(&mut record, &self.names);
        put_texts(&mut record, &self.identifiers);
        put_pairs(&mut record, &self.translated_bios);
        record
    }

    pub fn decode(record: &[u8]) -> Option<Person> {
        if record.is_empty() {
            return None;
        }
        let mut cursor = Cursor(record);
        Some(Person {
            bio_language: cursor.text(),
            bio: cursor.text(),
            names: cursor.texts(),
            identifiers: cursor.texts(),
            translated_bios: cursor.pairs(),
        })
    }
}

/// Compressed records of one section, decompressed one at a time on request.
pub struct Records<'a> {
    lists: crate::database::Lists<'a, u8>,
    dictionary: &'a [u8],
}

impl Records<'_> {
    pub fn new<'a>(database: &'a Database, name: &str) -> Records<'a> {
        Records {
            lists: database.lists(&format!("{name}_starts"), name),
            dictionary: database.bytes(&format!("{name}_dictionary")),
        }
    }

    pub fn len(&self) -> usize {
        self.lists.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lists.is_empty()
    }

    fn decompressor(&self) -> zstd::bulk::Decompressor<'static> {
        zstd::bulk::Decompressor::with_dictionary(self.dictionary).expect("zstd")
    }

    fn record(
        &self,
        decompressor: &mut zstd::bulk::Decompressor,
        index: usize,
    ) -> Vec<u8> {
        let compressed = self.lists.get(index);
        if compressed.is_empty() {
            return Vec::new();
        }
        let size = zstd::zstd_safe::get_frame_content_size(compressed)
            .ok()
            .flatten()
            .expect("record size") as usize;
        decompressor.decompress(compressed, size).expect("valid record")
    }

    /// Returns a function that decompresses record `index`, reusing one decompressor.
    pub fn reader(&self) -> impl FnMut(usize) -> Vec<u8> + '_ {
        let mut decompressor = self.decompressor();
        move |index| self.record(&mut decompressor, index)
    }

    fn read_all<T: Send>(&self, decode: impl Fn(&[u8]) -> T + Sync) -> Vec<T> {
        let indices: Vec<usize> = (0..self.lists.len()).collect();
        indices
            .par_iter()
            .map_init(
                || self.decompressor(),
                |decompressor, &index| decode(&self.record(decompressor, index)),
            )
            .collect()
    }
}

fn read_tags(mut cursor: Cursor) -> Vec<(Tag, u32)> {
    let mut tags = Vec::new();
    while !cursor.0.is_empty() {
        let tag = Tag {
            slug: cursor.text(),
            label: cursor.text(),
            category: cursor.text(),
            weight: 0.0,
        };
        let works = cursor.number();
        let weight = f32::from_le_bytes(cursor.take(4).try_into().expect("four bytes"));
        tags.push((Tag { weight, ..tag }, works));
    }
    tags
}

pub struct Card {
    pub title: String,
    pub subtitle: String,
    pub alternate: String,
    pub credits: Vec<u32>,
    pub tags: Vec<u8>,
}

pub fn read_card(cards: &[u8], offset: u32) -> Card {
    let mut cursor = Cursor(&cards[offset as usize..]);
    for _ in 0..2 {
        cursor.numbers();
        cursor.number();
    }
    cursor.numbers();
    let credits = cursor.numbers();
    let count = cursor.number() as usize;
    let tags = cursor.take(count).to_vec();
    Card {
        title: cursor.text(),
        subtitle: cursor.text(),
        alternate: cursor.text(),
        credits,
        tags,
    }
}

fn named(database: &Database, starts: &str, items: &str) -> Vec<String> {
    let lists = database.lists::<u8>(starts, items);
    let read = |index: usize| {
        let mut cursor = Cursor(lists.get(index));
        cursor.numbers();
        cursor.text()
    };
    (0..lists.len()).into_par_iter().map(read).collect()
}

impl Catalogue {
    pub fn read(database: &Database) -> Catalogue {
        let meta = String::from_utf8_lossy(database.bytes("meta")).into_owned();
        let value = |key: &str| {
            let line =
                meta.lines().find_map(|line| line.strip_prefix(&format!("{key}=")));
            line.unwrap_or_default().to_string()
        };
        let languages: Vec<String> =
            value("languages").split(',').map(str::to_string).collect();
        let groups: &[u32] = database.column("groups");
        let authors: &[AuthorRow] = database.column("authors");
        let authors = &authors[..authors.len().saturating_sub(1)];
        let credit_authors: &[u32] = database.column("credit_authors");
        let credit_names = named(database, "credit_starts", "credits");
        let tag_lists = database.lists::<u8>("tag_starts", "tags");
        let tags =
            (0..tag_lists.len()).map(|index| read_tags(Cursor(tag_lists.get(index))));
        let tags = tags.map(|tags| tags.into_iter().map(|(tag, _)| tag).collect());

        let rows: &[EditionRow] = database.column("editions");
        let cards = database.bytes("cards");
        let mut machine_titles = FxHashMap::default();
        let decoded = Records::new(database, "details").read_all(|record| {
            let (details, titles) = Details::decode(record);
            (details.encode(&[]).into_boxed_slice(), titles)
        });
        let details: Vec<Box<[u8]>> = decoded
            .into_iter()
            .zip(rows)
            .map(|((details, titles), row)| {
                if !titles.is_empty() {
                    machine_titles.insert(groups[row.group as usize], titles);
                }
                details
            })
            .collect();
        let editions: Vec<Edition> = rows
            .par_iter()
            .zip(details)
            .map(|(row, details)| {
                let card = read_card(cards, row.card);
                let credit = |credit: &u32| Credit {
                    author: authors[credit_authors[*credit as usize] as usize].number,
                    name: credit_names[*credit as usize].clone(),
                };
                Edition {
                    work: row.work,
                    unified: groups[row.group as usize],
                    language: row.language,
                    title: card.title,
                    subtitle: card.subtitle,
                    alternate: card.alternate,
                    credits: card.credits.iter().map(credit).collect(),
                    tags: card.tags,
                    series: row
                        .series
                        .checked_sub(1)
                        .map(|series| (series, row.position)),
                    year: row.year,
                    cover_source: row.cover_source,
                    cover: row.cover,
                    readers: row.readers,
                    ratings: row.ratings,
                    rating: row.rating,
                    editions: row.editions(),
                    popularity: row.popularity,
                    is_companion: row.is_companion == 1,
                    details,
                }
            })
            .collect();

        let series_names = named(database, "series_starts", "series");
        let volumes = database.lists::<[u32; 2]>("volume_starts", "volumes");
        let series = series_names.into_iter().enumerate().map(|(index, name)| {
            let listed = volumes.get(index).iter();
            let volumes =
                listed.map(|&[position, group]| (position, groups[group as usize]));
            Series { name, volumes: volumes.collect() }
        });

        let people = Records::new(database, "people").read_all(Person::decode);
        let authors_by_number = authors.iter().zip(people).map(|(row, person)| {
            (row.number, Author { born: row.born, died: row.died, person })
        });
        let author_ids: &[[u32; 2]] = database.column("author_ids");
        let author_aliases = author_ids.iter().filter_map(|&[id, index]| {
            let number = authors[index as usize].number;
            (id != number).then_some((id, number))
        });
        let ids: &[[u32; 2]] = database.column("ids");
        let isbns: &[[u32; 2]] = database.column("isbns");
        let isbns = isbns.iter().map(|&[isbn, edition]| {
            let row = &rows[edition as usize];
            (isbn, row.language, row.work)
        });

        Catalogue {
            release: value("month"),
            languages,
            tags: tags.collect(),
            editions,
            series: series.collect(),
            authors: authors_by_number.collect(),
            author_aliases: author_aliases.collect(),
            ids: ids.iter().map(|&[id, group]| (id, groups[group as usize])).collect(),
            isbns: isbns.collect(),
            machine_titles,
        }
    }

    pub fn language(&self, code: &str) -> Option<u8> {
        self.languages.iter().position(|known| known == code).map(|index| index as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sidecar::{Edition, Extras};

    #[test]
    fn isbns_the_editions_repeat_are_left_out_and_come_back() {
        let printed =
            |isbn: &str| Edition { isbn: isbn.to_string(), ..Edition::default() };
        let editions = ["9783803121448", "", "9780950953113"].map(printed).to_vec();
        let extras = Extras { editions, ..Extras::default() }.encode();
        let own = isbns_and_themes(&extras).0;
        assert_eq!(own.len(), 2);
        for isbns in [own.clone(), vec![own[1], own[0]], vec![7]] {
            let details = Details { isbns, extras: extras.clone(), ..Details::default() };
            assert_eq!(Details::unpacked(&details.encode(&[])), details);
        }
        let repeated =
            Details { isbns: own, extras: extras.clone(), ..Details::default() };
        let stated = Details { isbns: vec![7], extras, ..Details::default() };
        assert!(repeated.encode(&[]).len() < stated.encode(&[]).len());
    }
}
