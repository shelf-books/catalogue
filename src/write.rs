// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::database::{Sections, Writer, section};
use crate::libraries::is_name_within;
use crate::model::{AuthorRow, Catalogue, Credit, Details, Edition, EditionRow, Person};
use crate::text::{
    hash, main_title, put_numbers, put_text, put_varint, title_words, tokenize,
};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

const COVERED: u16 = 1 << 15;
const WIDE_PREFIX: usize = 32;
const PREFIX_MATCHES: usize = 256;
const TYPO_PREFIX: usize = 7;
const COMMON_TERM: usize = 4;
const FOREIGN_TITLES: usize = 20;
const TITLE_END: u32 = u32::MAX - 1;
const DICTIONARY_BYTES: usize = 1 << 20;
const DICTIONARY_SAMPLES: usize = 40_000;
const COMPRESSION: i32 = 19;
const CHUNK: usize = 1 << 14;
const COMPRESSED_BLOCK: usize = 1 << 16;

#[derive(Clone, Copy)]
struct Tokens<'a> {
    all: &'a [u32],
    main: usize,
}

#[derive(Default)]
struct Texts {
    starts: Vec<u64>,
    tokens: Vec<u32>,
    mains: Vec<u32>,
}

impl Texts {
    fn push(&mut self, tokens: impl Iterator<Item = u32>, main: usize) {
        self.tokens.extend(tokens);
        self.starts.push(self.tokens.len() as u64);
        self.mains.push(main as u32);
    }

    fn get(&self, index: usize) -> Tokens<'_> {
        let start = index.checked_sub(1).map_or(0, |before| self.starts[before]);
        let all = &self.tokens[start as usize..self.starts[index] as usize];
        Tokens { all, main: self.mains[index] as usize }
    }
}

fn index_of(sorted: &[u32], value: u32) -> Option<u32> {
    sorted.binary_search(&value).ok().map(|index| index as u32)
}

fn joined<T>(lists: impl Iterator<Item = Vec<T>>) -> (Vec<u32>, Vec<T>) {
    let (mut starts, mut items) = (vec![0], Vec::new());
    for list in lists {
        items.extend(list);
        starts.push(u32::try_from(items.len()).expect("section fits 32 bit offsets"));
    }
    (starts, items)
}

struct Groups {
    ids: Vec<u32>,
    of: Vec<u32>,
    members: Vec<Vec<u32>>,
}

impl Groups {
    fn new(editions: &[Edition]) -> Groups {
        let mut ids: Vec<u32> = editions.iter().map(|edition| edition.unified).collect();
        ids.par_sort_unstable();
        ids.dedup();
        let of: Vec<u32> = editions
            .par_iter()
            .map(|edition| index_of(&ids, edition.unified).expect("group of an edition"))
            .collect();
        let mut members = vec![Vec::new(); ids.len()];
        for (edition, &group) in of.iter().enumerate() {
            members[group as usize].push(edition as u32);
        }
        members.par_iter_mut().for_each(|members| {
            members.sort_by_key(|&member| editions[member as usize].language)
        });
        Groups { ids, of, members }
    }

    fn first(&self, group: usize) -> u32 {
        *self.members[group].iter().min().expect("edition of a group")
    }
}

struct Authors<'a> {
    numbers: Vec<u32>,
    credits: Vec<(u32, &'a str)>,
    credit_of: FxHashMap<(u32, &'a str), u32>,
    works: Vec<Vec<u32>>,
}

impl<'a> Authors<'a> {
    fn new(catalogue: &'a Catalogue) -> Authors<'a> {
        let credited = catalogue.editions.iter().flat_map(|edition| &edition.credits);
        let numbers: BTreeSet<u32> = credited.map(|credit| credit.author).collect();
        let numbers: Vec<u32> = numbers.into_iter().collect();
        let mut works = vec![Vec::new(); numbers.len()];
        let (mut credits, mut credit_of) = (Vec::new(), FxHashMap::default());
        for (number, edition) in catalogue.editions.iter().enumerate() {
            for credit in &edition.credits {
                let index = index_of(&numbers, credit.author).expect("author");
                works[index as usize].push(number as u32);
                credit_of.entry((credit.author, credit.name.as_str())).or_insert_with(
                    || {
                        credits.push((index, credit.name.as_str()));
                        credits.len() as u32 - 1
                    },
                );
            }
        }
        Authors { numbers, credits, credit_of, works }
    }

    fn credit(&self, author: u32, name: &str) -> u32 {
        self.credit_of[&(author, name)]
    }

    fn ids(&self, catalogue: &Catalogue) -> Vec<[u32; 2]> {
        let aliases =
            catalogue.author_aliases.iter().map(|(&alias, &number)| (alias, number));
        let own = self.numbers.iter().map(|&number| (number, number));
        let ids: BTreeMap<u32, u32> = aliases.chain(own).collect();
        let found = ids.into_iter();
        found.filter_map(|(id, own)| Some([id, index_of(&self.numbers, own)?])).collect()
    }

    fn sections(&self, catalogue: &Catalogue, groups: &Groups) -> Sections {
        let editions = &catalogue.editions;
        let mut listed: Vec<u32> = Vec::new();
        let mut rows = Vec::with_capacity(self.works.len() + 1);
        for (index, works) in self.works.iter().enumerate() {
            let number = self.numbers[index];
            let edition = |work: &u32| &editions[*work as usize];
            let first = works.iter().min_by_key(|work| edition(work).language);
            let credit = first.and_then(|work| {
                let mut credits = edition(work).credits.iter();
                let mine = credits.find(|credit| credit.author == number)?;
                Some(self.credit(number, &mine.name))
            });
            let mut by_popularity = works.clone();
            by_popularity.sort_by(|a, b| {
                let (a, b) = (edition(a), edition(b));
                b.popularity.total_cmp(&a.popularity).then(a.language.cmp(&b.language))
            });
            let start = listed.len() as u32;
            let mut seen = FxHashSet::default();
            for work in by_popularity {
                let group = groups.of[work as usize];
                if seen.insert(group) {
                    listed.push(group);
                }
            }
            let author = catalogue.authors.get(&number);
            let (born, died) =
                author.map_or((0, 0), |author| life(author.born, author.died));
            let languages = works.iter().map(|work| edition(work).language);
            rows.push(AuthorRow {
                number,
                credit: credit.expect("credit of an author"),
                born,
                died,
                works: start,
                unused: 0,
                languages: languages.fold(0, |bits, language| bits | 1 << language),
            });
        }
        rows.push(AuthorRow { works: listed.len() as u32, ..AuthorRow::default() });
        let mut sections = vec![
            section("authors", &rows),
            section("author_works", &listed),
            section("author_ids", &self.ids(catalogue)),
        ];
        sections.extend(compressed("people", self.numbers.len(), |index| {
            let author = catalogue.authors.get(&self.numbers[index]);
            let person = author.and_then(|author| author.person.as_ref());
            person.map(Person::encode).unwrap_or_default()
        }));
        sections
    }
}

struct Vocabulary {
    terms: Vec<String>,
    texts: Texts,
}

impl Vocabulary {
    fn new(texts: &[&str]) -> Vocabulary {
        let chunks: Vec<(FxHashMap<String, u32>, Texts)> = texts
            .par_chunks(CHUNK)
            .map(|chunk| {
                let mut numbers: FxHashMap<String, u32> = FxHashMap::default();
                let mut texts = Texts::default();
                for text in chunk {
                    let main = tokenize(main_title(text)).len();
                    let all = tokenize(text).into_iter().map(|token| {
                        let next = numbers.len() as u32;
                        *numbers.entry(token).or_insert(next)
                    });
                    texts.push(all, main);
                }
                (numbers, texts)
            })
            .collect();
        let distinct: FxHashSet<&String> =
            chunks.iter().flat_map(|(numbers, _)| numbers.keys()).collect();
        let mut terms: Vec<String> = distinct.into_iter().cloned().collect();
        terms.par_sort_unstable();
        let renumbered: Vec<Texts> = chunks
            .into_par_iter()
            .map(|(numbers, mut texts)| {
                let mut places = vec![0; numbers.len()];
                for (term, number) in numbers {
                    places[number as usize] =
                        terms.binary_search(&term).expect("term") as u32;
                }
                let tokens = texts.tokens.iter_mut();
                tokens.for_each(|token| *token = places[*token as usize]);
                texts
            })
            .collect();
        let mut texts = Texts::default();
        for chunk in renumbered {
            for index in 0..chunk.mains.len() {
                let tokens = chunk.get(index);
                texts.push(tokens.all.iter().copied(), tokens.main);
            }
        }
        Vocabulary { terms, texts }
    }

    fn sections(&self, postings: &[Vec<u32>]) -> Sections {
        let (starts, bytes) =
            joined(self.terms.iter().map(|term| term.as_bytes().to_vec()));
        let (posting_starts, listed) = joined(postings.iter().cloned());
        let (prefixes, matches) = self.prefixes(postings);
        vec![
            section("term_starts", &starts),
            ("terms".to_string(), bytes),
            section("posting_starts", &posting_starts),
            section("postings", &listed),
            section("prefixes", &prefixes),
            section("prefix_matches", &matches),
            section("typos", &self.typos(postings)),
        ]
    }

    fn prefixes(&self, postings: &[Vec<u32>]) -> (Vec<[u32; 3]>, Vec<u32>) {
        let mut ranges: BTreeSet<(usize, Reverse<usize>)> = BTreeSet::new();
        let longest = self.terms.iter().map(|term| term.chars().count()).max();
        for length in 1..=longest.unwrap_or(0) {
            let prefix = |term: &String| {
                let (at, last) = term.char_indices().nth(length - 1)?;
                Some(term[..at + last.len_utf8()].to_string())
            };
            let mut first = 0;
            for run in self.terms.chunk_by(|left, right| prefix(left) == prefix(right)) {
                let end = first + run.len();
                if run.len() > WIDE_PREFIX && prefix(&run[0]).is_some() {
                    ranges.insert((first, Reverse(end)));
                }
                first = end;
            }
        }
        let ranges: Vec<(usize, usize)> =
            ranges.into_iter().map(|(first, Reverse(end))| (first, end)).collect();
        let matches: Vec<Vec<u32>> = ranges
            .par_iter()
            .map(|&(first, end)| {
                let heads = postings[first..end].iter();
                let heads = heads.flat_map(|list| list.iter().take(PREFIX_MATCHES));
                let mut best: Vec<u32> = heads.copied().collect();
                best.sort_unstable();
                best.dedup();
                best.truncate(PREFIX_MATCHES);
                best
            })
            .collect();
        let (starts, matches) = joined(matches.into_iter());
        let rows = ranges.iter().zip(starts);
        let rows = rows.map(|(&(first, end), start)| [first as u32, end as u32, start]);
        (rows.chain([[u32::MAX, u32::MAX, matches.len() as u32]]).collect(), matches)
    }

    fn typos(&self, postings: &[Vec<u32>]) -> Vec<[u32; 2]> {
        let mut typos: Vec<[u32; 2]> = self
            .terms
            .par_iter()
            .enumerate()
            .filter(|(_, term)| is_word(term))
            .flat_map_iter(|(number, term)| {
                let length = term.chars().count();
                let removed = match postings[number].len() {
                    0 | 1 => 0,
                    COMMON_TERM.. if length >= 5 => 2,
                    _ => 1,
                };
                let hashes = (removed > 0).then(|| shortened(term, removed));
                let hashes = hashes.into_iter().flatten();
                hashes.map(move |text| [hash(&text), number as u32])
            })
            .collect();
        typos.par_sort_unstable();
        typos.dedup();
        typos
    }
}

fn life(born: u32, died: u32) -> (u32, u32) {
    match born > 0 && died > 0 && died < born {
        true => (0, 0),
        false => (born, died),
    }
}

/// Keeps the first credit of a person, whom sources may name twice: `Mara Vell`,
/// `Mara J. Vell`.
pub fn distinct(credits: &mut Vec<Credit>) {
    let mut kept: Vec<Credit> = Vec::new();
    for credit in credits.drain(..) {
        let is_same = |known: &Credit| {
            known.author == credit.author || is_name_within(&known.name, &credit.name)
        };
        if !kept.iter().any(is_same) {
            kept.push(credit);
        }
    }
    *credits = kept;
}

fn is_word(term: &str) -> bool {
    term.chars().count() >= 3 && !term.contains(|character: char| character.is_numeric())
}

fn shortened(term: &str, removed: usize) -> BTreeSet<String> {
    let mut found = BTreeSet::from([term.chars().take(TYPO_PREFIX).collect::<String>()]);
    for _ in 0..removed {
        let shorter: Vec<String> = found
            .iter()
            .flat_map(|text| {
                text.char_indices().map(|(at, character)| {
                    format!("{}{}", &text[..at], &text[at + character.len_utf8()..])
                })
            })
            .collect();
        found.extend(shorter);
    }
    found
}

fn title_hashes(editions: &[Edition], foreign: &[(u32, &str)]) -> Vec<[u32; 2]> {
    let own = editions.par_iter().enumerate().flat_map_iter(|(number, edition)| {
        let titles = [edition.title.as_str(), edition.alternate.as_str()];
        let titles = titles.into_iter().flat_map(|title| [title, main_title(title)]);
        let words = titles.map(title_words).filter(|words| !words.is_empty());
        words.map(move |words| [hash(&words.join(" ")), number as u32])
    });
    let foreign = foreign
        .par_iter()
        .map(|&(number, title)| [hash(&title_words(title).join(" ")), number]);
    let mut hashes: Vec<[u32; 2]> = own.chain(foreign).collect();
    hashes.par_sort_unstable();
    hashes.dedup();
    hashes
}

fn credit_hashes(names: &[&str]) -> Vec<[u32; 2]> {
    let mut hashes: Vec<[u32; 2]> = names
        .par_iter()
        .enumerate()
        .map(|(credit, name)| [hash(&tokenize(name).join(" ")), credit as u32])
        .collect();
    hashes.par_sort_unstable();
    hashes
}

fn compressed(
    name: &str,
    count: usize,
    record: impl Fn(usize) -> Vec<u8> + Sync,
) -> Sections {
    let step = count.div_ceil(DICTIONARY_SAMPLES).max(1);
    let samples: Vec<Vec<u8>> =
        (0..count).step_by(step).map(&record).filter(|record| record.len() > 8).collect();
    let dictionary =
        zstd::dict::from_samples(&samples, DICTIONARY_BYTES).unwrap_or_default();
    let prepared = zstd::dict::EncoderDictionary::copy(&dictionary, COMPRESSION);
    let compress = |compressor: &mut zstd::bulk::Compressor, number| {
        let record = record(number);
        match record.is_empty() {
            true => Vec::new(),
            false => compressor.compress(&record).expect("compress record"),
        }
    };
    let new_compressor = || {
        let mut compressor =
            zstd::bulk::Compressor::with_prepared_dictionary(&prepared).expect("zstd");
        compressor.include_contentsize(true).expect("zstd sizes");
        compressor.include_checksum(false).expect("zstd checksums");
        compressor.include_dictid(false).expect("zstd dictionary ids");
        compressor
    };
    let (mut starts, mut bytes) = (vec![0], Vec::new());
    for first in (0..count).step_by(COMPRESSED_BLOCK) {
        let block = first..count.min(first + COMPRESSED_BLOCK);
        let packed: Vec<Vec<u8>> =
            block.into_par_iter().map_init(new_compressor, compress).collect();
        for record in packed {
            bytes.extend(record);
            starts.push(u32::try_from(bytes.len()).expect("section fits 32 bit offsets"));
        }
    }
    vec![
        section(&format!("{name}_starts"), &starts),
        (name.to_string(), bytes),
        (format!("{name}_dictionary"), dictionary),
    ]
}

fn foreign_titles(catalogue: &Catalogue, groups: &Groups) -> Vec<Vec<String>> {
    let editions = &catalogue.editions;
    (0..groups.ids.len())
        .into_par_iter()
        .map(|group| {
            let members =
                groups.members[group].iter().map(|&member| &editions[member as usize]);
            let titles = members
                .clone()
                .flat_map(|edition| Details::unpacked(&edition.details).titles());
            let mut titles: Vec<String> = titles.collect();
            let machine = catalogue.machine_titles.get(&groups.ids[group]).into_iter();
            titles.extend(machine.flatten().map(|(_, title)| title.clone()));
            let own = members.flat_map(|edition| [&edition.title, &edition.alternate]);
            let own = own.flat_map(|title| [title.as_str(), main_title(title)]);
            let mut known: FxHashSet<Vec<String>> = own.map(title_words).collect();
            known.insert(Vec::new());
            titles.retain(|title| known.insert(title_words(title)));
            titles.truncate(FOREIGN_TITLES);
            titles
        })
        .collect()
}

fn ids(catalogue: &Catalogue, groups: &Groups) -> Vec<[u32; 2]> {
    let aliases = catalogue
        .ids
        .iter()
        .filter_map(|(&id, &unified)| Some([id, index_of(&groups.ids, unified)?]));
    let own = groups.ids.iter().enumerate().map(|(group, &id)| [id, group as u32]);
    let mut ids: Vec<[u32; 2]> = own.chain(aliases).collect();
    ids.par_sort_by_key(|&[id, _]| id);
    ids.dedup_by_key(|&mut [id, _]| id);
    ids
}

fn isbns(catalogue: &Catalogue) -> Vec<[u32; 2]> {
    let editions = catalogue.editions.iter().enumerate();
    let numbers: FxHashMap<(u8, u32), u32> = editions
        .map(|(number, edition)| ((edition.language, edition.work), number as u32))
        .collect();
    let owners = catalogue.isbns.iter().filter_map(|&(isbn, language, work)| {
        Some([isbn, *numbers.get(&(language, work))?])
    });
    let mut owners: Vec<[u32; 2]> = owners.collect();
    owners.par_sort_by_key(|&[isbn, _]| isbn);
    owners.dedup_by_key(|&mut [isbn, _]| isbn);
    owners
}

fn series_sections(
    catalogue: &Catalogue,
    groups: &Groups,
    texts: &Texts,
    first: usize,
) -> Sections {
    let names: Vec<&str> =
        catalogue.series.iter().map(|series| series.name.as_str()).collect();
    let (series_starts, rows) = named(&names, texts, first);
    let volumes = catalogue.series.iter().map(|series| {
        let mut seen = FxHashSet::default();
        let listed = series.volumes.iter();
        let listed =
            listed.filter_map(|&(at, id)| Some([at, index_of(&groups.ids, id)?]));
        listed.filter(|&[_, group]| seen.insert(group)).collect::<Vec<_>>()
    });
    let (volume_starts, volumes) = joined(volumes);
    vec![
        section("series_starts", &series_starts),
        ("series".to_string(), rows),
        section("volume_starts", &volume_starts),
        section("volumes", &volumes),
    ]
}

fn named(names: &[&str], texts: &Texts, first: usize) -> (Vec<u32>, Vec<u8>) {
    let rows = names.iter().enumerate().map(|(index, name)| {
        let mut row = Vec::new();
        put_numbers(&mut row, texts.get(first + index).all);
        put_text(&mut row, name);
        row
    });
    joined(rows)
}

fn languages(catalogue: &Catalogue) -> Sections {
    let count = catalogue.languages.len();
    let (mut listed, mut years) = (vec![Vec::new(); count], vec![Vec::new(); count]);
    let mut tagged: Vec<Vec<Vec<u32>>> =
        catalogue.tags.iter().map(|tags| vec![Vec::new(); tags.len()]).collect();
    let themes: Vec<Vec<u32>> = catalogue
        .editions
        .par_iter()
        .map(|edition| Details::unpacked(&edition.details).themes())
        .collect();
    for (number, edition) in catalogue.editions.iter().enumerate() {
        let language = usize::from(edition.language);
        let place = listed[language].len() as u32;
        let tags = edition.tags.iter().copied().map(u32::from);
        let tags: BTreeSet<u32> = tags.chain(themes[number].iter().copied()).collect();
        for tag in tags {
            if let Some(list) = tagged[language].get_mut(tag as usize) {
                list.push(place);
            }
        }
        listed[language].push(number as u32);
        let covered = if edition.cover_source != 0 { COVERED } else { 0 };
        years[language].push(edition.year | covered);
    }
    let tags = catalogue.tags.iter().zip(&tagged).map(|(tags, tagged)| {
        let mut bytes = Vec::new();
        for (tag, works) in tags.iter().zip(tagged) {
            put_text(&mut bytes, &tag.slug);
            put_text(&mut bytes, &tag.label);
            put_text(&mut bytes, &tag.category);
            put_varint(&mut bytes, works.len() as u32);
            bytes.extend(tag.weight.to_le_bytes());
        }
        bytes
    });
    let (tag_starts, tags) = joined(tags);
    let (listed_starts, listed) = joined(listed.into_iter());
    let (tagged_starts, tagged) = joined(tagged.into_iter().flatten());
    vec![
        section("listed_starts", &listed_starts),
        section("listed", &listed),
        section("listed_years", &years.concat()),
        section("tag_starts", &tag_starts),
        ("tags".to_string(), tags),
        section("tagged_starts", &tagged_starts),
        section("tagged", &tagged),
    ]
}

fn put_title(buffer: &mut Vec<u8>, title: Tokens) {
    put_numbers(buffer, title.all);
    put_varint(buffer, title.main as u32);
}

fn post(postings: &mut [Vec<u32>], tokens: &[u32], number: u32) {
    for &token in tokens.iter().filter(|&&token| token != TITLE_END) {
        let list = &mut postings[token as usize];
        if list.last() != Some(&number) {
            list.push(number);
        }
    }
}

pub fn sections(catalogue: &mut Catalogue, writer: &mut Writer) {
    catalogue.editions.par_sort_by(|a, b| b.popularity.total_cmp(&a.popularity));
    catalogue.editions.par_iter_mut().for_each(|edition| distinct(&mut edition.credits));
    let groups = Groups::new(&catalogue.editions);
    let foreign = foreign_titles(catalogue, &groups);
    writer.extend(languages(catalogue));
    writer.extend(details(catalogue, &groups));
    catalogue.machine_titles = FxHashMap::default();
    let catalogue = &*catalogue;
    let editions = &catalogue.editions;
    let authors = Authors::new(catalogue);

    let credited: Vec<&str> = authors.credits.iter().map(|(_, name)| *name).collect();
    let other_names: Vec<String> = authors
        .credits
        .iter()
        .map(|&(author, _)| {
            let author = catalogue.authors.get(&authors.numbers[author as usize]);
            let person = author.and_then(|author| author.person.as_ref());
            person.map_or_else(String::new, |person| person.names.join(" "))
        })
        .collect();
    let series: Vec<&str> =
        catalogue.series.iter().map(|series| series.name.as_str()).collect();
    let titles = editions.iter().flat_map(|edition| {
        [edition.title.as_str(), edition.subtitle.as_str(), edition.alternate.as_str()]
    });
    let texts: Vec<&str> = titles
        .chain(credited.iter().copied())
        .chain(other_names.iter().map(String::as_str))
        .chain(series.iter().copied())
        .chain(foreign.iter().flatten().map(String::as_str))
        .collect();
    let vocabulary = Vocabulary::new(&texts);
    drop(texts);
    let texts = &vocabulary.texts;
    let credit_first = 3 * editions.len();
    let other_first = credit_first + credited.len();
    let series_first = other_first + credited.len();
    let mut foreign_first = series_first + series.len();
    let credit_tokens = |credit: u32| texts.get(credit_first + credit as usize).all;
    let other_tokens = |credit: u32| texts.get(other_first + credit as usize).all;
    let foreign_terms: Vec<Vec<u32>> = foreign
        .iter()
        .map(|titles| {
            let own = foreign_first..foreign_first + titles.len();
            foreign_first = own.end;
            let ended = own.flat_map(|index| {
                texts.get(index).all.iter().copied().chain([TITLE_END])
            });
            ended.collect()
        })
        .collect();

    let mut postings: Vec<Vec<u32>> = vec![Vec::new(); vocabulary.terms.len()];
    let mut cards = Vec::new();
    let mut rows = Vec::with_capacity(editions.len());
    for (number, edition) in editions.iter().enumerate() {
        let [title, subtitle, alternate] = [0, 1, 2].map(|at| texts.get(3 * number + at));
        let credits: Vec<u32> = edition
            .credits
            .iter()
            .map(|credit| authors.credit(credit.author, &credit.name))
            .collect();
        let number = number as u32;
        post(&mut postings, title.all, number);
        post(&mut postings, alternate.all, number);
        for &credit in &credits {
            post(&mut postings, credit_tokens(credit), number);
            post(&mut postings, other_tokens(credit), number);
        }
        if let Some((series, _)) = edition.series {
            let series = texts.get(series_first + series as usize);
            post(&mut postings, series.all, number);
        }
        let group = groups.of[number as usize] as usize;
        if groups.first(group) == number {
            post(&mut postings, &foreign_terms[group], number);
        }
        let card = u32::try_from(cards.len()).expect("cards fit 32 bit offsets");
        put_title(&mut cards, title);
        put_title(&mut cards, alternate);
        put_numbers(&mut cards, subtitle.all);
        put_numbers(&mut cards, &credits);
        put_varint(&mut cards, edition.tags.len() as u32);
        cards.extend(&edition.tags);
        for text in [&edition.title, &edition.subtitle, &edition.alternate] {
            put_text(&mut cards, text);
        }
        let (series, position) =
            edition.series.map_or((0, 0), |(at, place)| (at + 1, place));
        let [editions_low, editions_high] = edition.editions.to_le_bytes();
        rows.push(EditionRow {
            work: edition.work,
            group: group as u32,
            card,
            series,
            position,
            cover: edition.cover,
            readers: edition.readers,
            ratings: edition.ratings,
            popularity: edition.popularity,
            year: edition.year,
            language: edition.language,
            rating: edition.rating,
            editions_low,
            cover_source: edition.cover_source,
            is_companion: u8::from(edition.is_companion),
            editions_high,
        });
    }

    let meta = format!(
        "format={}\nmonth={}\nlanguages={}\n",
        crate::database::FORMAT,
        catalogue.release,
        catalogue.languages.join(",")
    );
    writer.add(("meta".to_string(), meta.into_bytes()));
    writer.add(section("editions", &rows));
    drop(rows);
    writer.add(("cards".to_string(), cards));
    let (member_starts, members) = joined(groups.members.iter().cloned());
    writer.add(section("groups", &groups.ids));
    writer.add(section("member_starts", &member_starts));
    writer.add(section("members", &members));
    writer.add(section("ids", &ids(catalogue, &groups)));
    writer.add(section("isbns", &isbns(catalogue)));
    let credit_authors: Vec<u32> =
        authors.credits.iter().map(|(author, _)| *author).collect();
    writer.add(section("credit_authors", &credit_authors));
    writer.add(section("credit_hashes", &credit_hashes(&credited)));
    let others = (0..credited.len() as u32).map(|credit| other_tokens(credit).to_vec());
    let (name_starts, names) = joined(others);
    writer.add(section("credit_name_starts", &name_starts));
    writer.add(section("credit_names", &names));
    let (foreign_starts, foreign_terms) = joined(foreign_terms.into_iter());
    writer.add(section("foreign_title_starts", &foreign_starts));
    writer.add(section("foreign_titles", &foreign_terms));
    let foreign_hashed: Vec<(u32, &str)> = foreign
        .iter()
        .enumerate()
        .flat_map(|(group, titles)| {
            let number = groups.first(group);
            titles.iter().map(move |title| (number, title.as_str()))
        })
        .collect();
    writer.add(section("title_hashes", &title_hashes(editions, &foreign_hashed)));
    let (credit_starts, credit_rows) = named(&credited, texts, credit_first);
    writer.add(section("credit_starts", &credit_starts));
    writer.add(("credits".to_string(), credit_rows));
    writer.extend(series_sections(catalogue, &groups, texts, series_first));
    writer.extend(vocabulary.sections(&postings));
    drop(postings);
    writer.extend(authors.sections(catalogue, &groups));
}

fn details(catalogue: &mut Catalogue, groups: &Groups) -> Sections {
    let editions = &catalogue.editions;
    let sections = compressed("details", editions.len(), |number| {
        let group = groups.of[number] as usize;
        let is_first = groups.members[group][0] == number as u32;
        let titles = catalogue.machine_titles.get(&groups.ids[group]);
        let titles = titles.filter(|_| is_first).map_or(&[][..], Vec::as_slice);
        match titles.is_empty() {
            true => editions[number].details.to_vec(),
            false => Details::unpacked(&editions[number].details).encode(titles),
        }
    });
    catalogue.editions.par_iter_mut().for_each(|edition| {
        edition.details = Default::default();
    });
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_author_is_credited_once_per_edition() {
        let credit = |author: u32, name: &str| Credit { author, name: name.into() };
        let mut credits =
            vec![credit(7, "Mara Vell"), credit(9, "Ilo Brand"), credit(7, "M. Vell")];
        distinct(&mut credits);
        let names: Vec<&str> =
            credits.iter().map(|credit| credit.name.as_str()).collect();
        assert_eq!(names, ["Mara Vell", "Ilo Brand"]);

        let mut credits = vec![
            credit(7, "Mara Vell"),
            credit(8, "Mara J. Vell"),
            credit(9, "Ilo Brand Mara Vell"),
            credit(10, "M. K. Vell"),
        ];
        distinct(&mut credits);
        let names: Vec<&str> =
            credits.iter().map(|credit| credit.name.as_str()).collect();
        assert_eq!(names, ["Mara Vell", "M. K. Vell"]);
    }

    #[test]
    fn nobody_dies_before_being_born() {
        assert_eq!(life(1945, 1844), (0, 0));
        assert_eq!(life(1900, 1978), (1900, 1978));
        assert_eq!(life(0, 1978), (0, 1978));
        assert_eq!(life(1950, 0), (1950, 0));
    }
    #[test]
    fn the_books_reader_reads_what_was_written() {
        use crate::database::Writer;
        use crate::model::{Author, Series, Tag};
        use crate::sidecar::{self, Extras};
        let tag = Tag {
            slug: "sea".into(),
            label: "Sea".into(),
            weight: 0.5,
            ..Tag::default()
        };
        let theme =
            Tag { slug: "ghosts".into(), category: "theme".into(), ..Tag::default() };
        let printed = |pages| sidecar::Edition { pages, ..sidecar::Edition::default() };
        let editions = [0, 217].map(printed).to_vec();
        let themed = Extras { themes: vec![1], editions, ..Extras::default() }.encode();
        let themed = Details { extras: themed, ..Details::default() }.encode(&[]);
        let edition = |work: u32, unified: u32, language: u8, title: &str| Edition {
            work,
            unified,
            language,
            title: title.into(),
            credits: vec![Credit { author: 7, name: "Mara Vell".into() }],
            tags: vec![0],
            year: 1990,
            readers: 100 - work,
            popularity: 1.0 / work as f32,
            cover_source: 1,
            series: Some((0, work)),
            editions: 300 * work as u16,
            ..Edition::default()
        };
        let mut catalogue = Catalogue {
            release: "2026-01-01".into(),
            languages: vec!["en".into(), "de".into()],
            tags: vec![vec![tag.clone(), theme], vec![tag]],
            editions: vec![
                edition(1, 1, 0, "The Quiet Harbour"),
                edition(2, 1, 1, "Der stille Hafen"),
                Edition {
                    details: themed.into_boxed_slice(),
                    ..edition(3, 3, 0, "Salt Roads")
                },
                Edition {
                    series: None,
                    popularity: 0.2,
                    ..edition(4, 4, 0, "Harbour Tales: The Exhibition")
                },
            ],
            series: vec![Series {
                name: "Harbour Tales".into(),
                volumes: vec![(1, 1), (2, 3)],
            }],
            isbns: vec![(747_532_699, 0, 3)],
            ..Catalogue::default()
        };
        catalogue.authors.insert(7, Author { born: 1950, ..Author::default() });
        catalogue.ids.insert(99, 3);

        let directory =
            std::env::temp_dir().join(format!("books-{}", std::process::id()));
        let mut writer = Writer::new(&directory.join("spill")).expect("writer");
        sections(&mut catalogue, &mut writer);
        writer.finish(&directory, "2026-01-01", 4096).expect("write");
        let books = books::Books::open(&directory).expect("read");

        assert_eq!(books.release, "2026-01-01");
        assert_eq!(books.editions().len(), 4);
        let group = books.group(1).expect("work 1");
        assert_eq!(books.members(group).len(), 2);
        let german = books.member(group, books.language("de").unwrap()).unwrap();
        assert_eq!(books.card(books.edition(german)).title, "Der stille Hafen");
        assert_eq!(books.edition(german).editions(), 600, "counts past 255");
        assert_eq!(books.group(99), books.group(3));
        let found = books.isbn(747_532_699).map(|number| books.edition(number).work);
        assert_eq!(found, Some(3));
        let author = books.author_of_number(7).expect("author 7");
        assert_eq!(books.author(author).born, 1950);
        assert_eq!(books.author_name(author, None), "Mara Vell");
        assert_eq!(books.author_works(author).len(), 3);
        let series = books.edition(german).series().expect("series");
        assert_eq!(books.series_name(series), "Harbour Tales");
        assert_eq!(books.languages[0].tags[0].slug, "sea");
        let ghosts = books.languages[0].tag(1).expect("theme");
        assert_eq!((&*ghosts.slug, ghosts.works), ("ghosts", 1));
        let [place] = books.tagged(ghosts) else { panic!("one book has the theme") };
        let number = books.listed(0)[*place as usize];
        assert_eq!(books.edition(number).work, 3);
        let details = books.details(number);
        assert_eq!(details.themes, [1]);
        let pages: Vec<u32> =
            details.printings().map(|printing| printing.pages).collect();
        assert_eq!(pages, [0, 217]);
        assert!(books.is_tagged(number, ghosts) && !books.is_tagged(german, ghosts));

        let exported = directory.join("export");
        assert_eq!(crate::export::export(&books, &exported).expect("export"), 4);
        let lines = |name: &str| -> Vec<serde_json::Value> {
            let file = std::fs::File::open(exported.join(name)).expect(name);
            let text = std::io::read_to_string(flate2::read::GzDecoder::new(file));
            let text = text.expect("gzip");
            text.lines().map(|line| serde_json::from_str(line).expect("JSON")).collect()
        };
        assert_eq!(lines("books-en-00.jsonl.gz").len(), 3);
        let translation = &lines("books-de-00.jsonl.gz")[0];
        assert_eq!(translation["title"], "Der stille Hafen");
        assert_eq!(translation["authors"][0]["name"], "Mara Vell");
        assert_eq!(translation["series"]["position"], 2);
        assert_eq!(translation["subtitle"], serde_json::Value::Null);
        let english = lines("books-en-00.jsonl.gz");
        let themed = english.iter().find(|book| book["id"] == 3).expect("Salt Roads");
        assert_eq!(themed["tags"], serde_json::json!(["sea", "ghosts"]));
        assert_eq!(themed["editions"][1]["pages"], 217);
        assert!(books.details(german).themes.is_empty());
        let hits =
            books::search::Query::new(&books, "quiet harbor").search(5, |_, _| true);
        assert_eq!(books.edition(hits[0].edition).group, group);
        let hits =
            books::search::Query::new(&books, "harbour tales").search(5, |_, _| true);
        let ids: Vec<u32> =
            hits.iter().map(|hit| books.id(books.edition(hit.edition).group)).collect();
        assert_eq!(ids, [1, 3, 4], "volumes come before books about the series");
        std::fs::remove_dir_all(directory).expect("clean up");
    }
}
