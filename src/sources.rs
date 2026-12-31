// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::books::{self, Language};
use crate::catalog::{self, Entry, publisher_key};
use crate::dumps::{
    self, Authors, Book, Context, Isbns, Redirects, Shapes, Signal, Titles, WorkFacts,
};
use crate::duplicates;
use crate::enrichment::{self, Enrichment, GutenbergBook, WikidataSeries, WikidataWork};
use crate::libraries::{self, Details, Library, Source, is_open_library};
use crate::model::{self, Catalogue};
use crate::release::{self, Selection};
use crate::search;
use crate::segment::Work;
use crate::sidecar::{self, EDITION_CAP, Edition, Extras, Links, Person};
use crate::translations::{self, Texts};
use crate::unify::{self, Node};
use crate::{
    Built, LANGUAGE_COUNT, LANGUAGES, language_index, parallel, people, tags, timed,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::thread;

/// Languages built from one pass over the works dump: a group's library records and
/// books have to fit in memory next to the editions of every language.
const GROUPS: [&[&str]; 7] = [
    &["en"],
    &["fr", "es"],
    &["pt", "nl", "it"],
    &["de"],
    &["pl", "sv", "fi", "cs", "et", "lv", "lt", "ru"],
    &["ja", "zh", "ko", "hi", "te"],
    &["da", "no", "hu", "ro", "tr", "hr", "ca", "el", "uk", "bg", "sr", "ar", "he"],
];
const REPLAY: &str = "works.jsonl";

/// One build from the dumps in `source` of every language in `built`, with scratch files
/// in `work`.
pub struct Options {
    pub source: String,
    pub work: PathBuf,
    pub release: String,
    pub libraries: Vec<(Source, String)>,
    pub cache: PathBuf,
    pub built: Built,
    pub wikidata: Option<PathBuf>,
    pub gutenberg: Option<String>,
    pub translations: Vec<PathBuf>,
    pub parallel: usize,
}

struct Base {
    redirects: Redirects,
    signals: HashMap<u32, Signal>,
    facts: WorkFacts,
    shapes: Shapes,
    authors: Authors,
    gutenberg: Vec<GutenbergBook>,
    enrichment: Enrichment,
}

/// One language group: the titles and ISBNs of its editions, and its books from a pass
/// over the works dump.
struct Group {
    titles: Titles,
    isbns: Isbns,
    books: Vec<Book>,
    details: HashMap<u32, Details>,
    renamed: Vec<Vec<(u32, u32)>>,
    people: HashMap<u32, Person>,
    prices: HashMap<u32, String>,
}

#[derive(Clone, Copy)]
struct Job<'a> {
    language: usize,
    books: &'a [Book],
    authors: &'a Authors,
    isbns: &'a Isbns,
    translations: &'a Texts,
    aliases: &'a [(u32, u32)],
    merged_ids: &'a HashMap<u32, Vec<u32>>,
    merged_isbns: &'a HashMap<u32, Vec<u32>>,
    titles: &'a Titles,
    enrichment: &'a Enrichment,
    details: &'a HashMap<u32, Details>,
    people: &'a HashMap<u32, Person>,
    prices: &'a HashMap<u32, String>,
}

#[derive(Clone, Copy)]
struct Placed<'a> {
    work: Work<'a>,
    book: &'a Book,
}

fn native_description<'a>(job: &Job<'a>, book: &'a Book) -> Option<&'a str> {
    if !book.description.is_empty() && book.description_language == Some(job.language) {
        return Some(&book.description);
    }
    let mut editions = job.titles.descriptions(book.work).iter();
    let edition = editions.find(|(language, _)| *language == job.language);
    if let Some((_, text)) = edition {
        return Some(text);
    }
    let library = job.details.get(&book.work).and_then(|details| {
        let mut found = details.descriptions.iter();
        found.find(|(language, _)| *language == job.language)
    });
    if let Some((_, text)) = library {
        return Some(text);
    }
    let gutenberg = job.enrichment.gutenberg.get(&book.work)?.first()?;
    let english = job.language == language_index("en") && !gutenberg.summary.is_empty();
    english.then_some(gutenberg.summary.as_str())
}

fn description<'a>(job: &Job<'a>, book: &'a Book) -> (&'a str, bool) {
    if let Some(text) = native_description(job, book) {
        return (text, false);
    }
    let merged = job.merged_ids.get(&book.work).into_iter().flatten();
    let mut works = std::iter::once(&book.work).chain(merged);
    let translated = works.find_map(|work| job.translations.get(work));
    let translated = translated.map(String::as_str);
    let native = |text: &&str| {
        catalog::detect_language(text).is_none_or(|language| language == job.language)
    };
    match translated.filter(native) {
        Some(text) => (text, true),
        None => ("", false),
    }
}

/// The subtitle most editions in the language give under this title.
fn edition_subtitle<'a>(
    titles: &'a Titles,
    language: usize,
    work: u32,
    title: &str,
) -> &'a str {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for record in titles.of(work) {
        let subtitle = titles.subtitle(record);
        let is_local = usize::from(record.language) == language;
        if is_local && !subtitle.is_empty() && titles.title(record) == title {
            *counts.entry(subtitle).or_default() += 1;
        }
    }
    let most = counts.into_iter().max_by_key(|&(_, count)| count);
    let own = most
        .map(|(subtitle, _)| subtitle)
        .filter(|subtitle| is_own_subtitle(titles, language, work, (title, subtitle)));
    own.unwrap_or_default()
}

const EDITION_WORDS: usize = 5;
const CLASSIC_EDITIONS: usize = 100;

/// Whether a subtitle tells of one edition, like `Large Print` or `Library Edition`.
fn is_of_edition(key: &str) -> bool {
    let kinds = ["large print", "box set", "boxed set", "annotated", "unabridged"];
    let is_short = key.split(' ').count() <= EDITION_WORDS;
    is_short && (key.ends_with(" edition") || kinds.iter().any(|kind| key.contains(kind)))
}

/// Whether a subtitle is the book's, as Open Library often has that of a single edition:
/// a tenth of the editions must have it, of a classic a quarter, as whole imports of
/// reprints share a wrong one.
fn is_own_subtitle(
    titles: &Titles,
    language: usize,
    work: u32,
    (title, subtitle): (&str, &str),
) -> bool {
    let key = catalog::title_key(subtitle, &[]);
    if is_of_edition(&key) || key == catalog::title_key(title, &[]) {
        return false;
    }
    let local = titles.of(work).iter().filter(|record| {
        usize::from(record.language) == language && !titles.title(record).is_empty()
    });
    let states = |text: &str| catalog::title_key(text, &[]).contains(&key);
    let (mut editions, mut stating) = (0, 0);
    for record in local {
        editions += 1;
        let is_stated = states(titles.subtitle(record)) || states(titles.title(record));
        stating += usize::from(is_stated);
    }
    let share = if editions < CLASSIC_EDITIONS { 10 } else { 4 };
    stating.max(1) * share >= editions
}

fn placed_works<'a>(job: &Job<'a>, selection: &'a Selection) -> Vec<Placed<'a>> {
    let series_names: HashSet<String> = selection
        .series
        .iter()
        .map(|series| catalog::title_key(&series.name, &[]))
        .collect();
    let mut placed: Vec<Placed> = selection
        .chosen
        .iter()
        .map(|chosen| {
            let (entry, book) = (chosen.entry, chosen.book);
            let retitled = entry.title != book.title;
            let spoken = catalog::detect_language(&book.subtitle);
            let foreign = spoken.is_some_and(|language| language != job.language);
            let (description, translated) = description(job, book);
            let (title, contents) = catalog::title_and_contents(&entry.title);
            let names_a_series = chosen.series.is_none()
                && series_names.contains(&catalog::title_key(title, &[]));
            let is_missing = retitled
                || foreign
                || book.subtitle.is_empty()
                || !is_own_subtitle(
                    job.titles,
                    job.language,
                    book.work,
                    (&book.title, &book.subtitle),
                );
            let subtitle = match is_missing {
                true => contents,
                false => &book.subtitle,
            };
            let work = Work {
                id: book.work,
                title,
                subtitle: match names_a_series && subtitle.is_empty() {
                    true => edition_subtitle(job.titles, job.language, book.work, title),
                    false => subtitle,
                },
                alternate: &entry.alternate,
                authors: &book.authors,
                year: book.year,
                cover: entry.cover,
                tags: &book.tags,
                themes: &book.themes,
                series: chosen
                    .series
                    .map(|(slot, order)| (&selection.series[slot], order)),
                description,
                translated,
                isbns: match job.merged_isbns.get(&book.work) {
                    Some(isbns) => isbns,
                    None => job.isbns.of(book.work, job.language),
                },
                library_cover: book
                    .library_cover
                    .filter(|cover| entry.cover == 0 && cover.language == job.language)
                    .map(|cover| (cover.source, cover.key)),
            };
            Placed { work, book }
        })
        .collect();
    placed.sort_by_key(|placed| placed.work.id);
    placed
}

const OPEN_LIBRARY_COVER: u8 = 5;

fn edition(job: &Job, placed: &Placed, popularity: f32) -> model::Edition {
    let (work, book) = (&placed.work, placed.book);
    let (cover_source, cover) = match work.library_cover {
        _ if work.cover != 0 => (OPEN_LIBRARY_COVER, work.cover),
        Some(found) => found,
        None => (0, 0),
    };
    let credits = work.authors.iter().map(|&author| model::Credit {
        author,
        name: job.authors.get(author).map_or_else(String::new, |found| found.name.into()),
    });
    let extras = extras_of(job, placed);
    let year = confirmed_year(&extras.editions, work.year);
    let details = model::Details {
        translated: work.translated,
        description: work.description.to_string(),
        isbns: work.isbns.iter().take(::books::OWN_ISBNS).copied().collect(),
        extras: extras.encode(),
    };
    let full_title = format!("{} {}", work.title, work.subtitle);
    model::Edition {
        work: work.id,
        unified: work.id,
        language: job.language as u8,
        title: work.title.to_string(),
        subtitle: work.subtitle.to_string(),
        alternate: work.alternate.to_string(),
        credits: credits.collect(),
        tags: work.tags.to_vec(),
        series: None,
        year,
        cover_source,
        cover,
        readers: book.signal.readers(),
        ratings: u32::from(book.signal.ratings),
        rating: (book.signal.mean_rating() * 20.0).round() as u8,
        editions: book.editions,
        popularity,
        is_companion: search::is_companion(&full_title) || search::is_omnibus(work.title),
        details: details.encode(&[]).into_boxed_slice(),
    }
}

fn node(job: &Job, placed: &Placed) -> Node {
    let work = &placed.work;
    let author_key = |&author: &u32| {
        let name = job.authors.get(author).map_or("", |found| found.name);
        (author, libraries::name_key(name))
    };
    let (series, position) = work.series.map_or((String::new(), 0), |(series, order)| {
        (libraries::match_key(&series.name), order)
    });
    Node {
        language: job.language,
        work: work.id,
        titles: unify::title_keys(work.title, work.alternate),
        links: links_of(job, placed),
        authors: work.authors.iter().map(author_key).collect(),
        series,
        position,
    }
}

fn listed(selection: &Selection) -> Vec<(String, Vec<(u32, u32)>)> {
    let orders: HashMap<u32, u16> = selection
        .chosen
        .iter()
        .filter_map(|chosen| Some((chosen.book.work, chosen.series?.1)))
        .collect();
    let volumes = |members: &[u32]| {
        let numbered = members.iter().enumerate().map(|(index, &work)| {
            let at = u32::from(orders.get(&work).copied().unwrap_or(0));
            (if at > 0 { at } else { index as u32 + 1 }, work)
        });
        numbered.collect()
    };
    let series = selection.series.iter();
    series.map(|series| (series.name.clone(), volumes(&series.members))).collect()
}

fn language_books(job: &Job, selection: &Selection, placed: &[Placed]) -> Language {
    let best = placed.iter().map(|placed| placed.book.scores.of(job.language));
    let best = f64::from(best.fold(0.0, f32::max));
    let scale = (1.0 + if best > 0.0 { best } else { 1.0 }).ln();
    let popularity = |placed: &Placed| {
        ((1.0 + f64::from(placed.book.scores.of(job.language))).ln() / scale) as f32
    };
    let editions =
        parallel::map(placed, |placed| edition(job, placed, popularity(placed)));
    let slots: HashMap<u32, (usize, u16)> = selection
        .chosen
        .iter()
        .filter_map(|chosen| Some((chosen.book.work, chosen.series?)))
        .collect();
    let series = placed.iter().map(|placed| {
        let found = slots.get(&placed.work.id);
        found.map(|&(slot, order)| (slot, u32::from(order)))
    });
    let credited: HashSet<u32> =
        placed.iter().flat_map(|placed| placed.work.authors.iter().copied()).collect();
    let births = credited.into_iter().map(|author| {
        (author, job.authors.get(author).map_or(0, |found| u32::from(found.birth)))
    });
    let isbns = placed
        .iter()
        .flat_map(|placed| placed.work.isbns.iter().map(|&isbn| (isbn, placed.work.id)));
    Language {
        language: job.language,
        editions,
        series: series.collect(),
        listed: listed(selection),
        nodes: parallel::map(placed, |placed| node(job, placed)),
        people: people_of(job, placed),
        aliases: job.aliases.to_vec(),
        births: births.collect(),
        isbns: isbns.collect(),
    }
}

fn label<'a>(linked: &'a WikidataWork, code: &str) -> Option<&'a str> {
    let found = linked.labels.iter().find(|(language, _)| language == code);
    found.map(|(_, label)| label.as_str())
}

/// The series Wikidata has in the language, where an entry has none, and its number where
/// the entry names the same series.
fn take_series(entry: &mut Entry, known: &[WikidataSeries], code: &str) {
    let key = catalog::series_family(&entry.series);
    let mut local = known.iter().filter(|series| series.language == code);
    let found = local.find(|series| {
        key.is_empty()
            || series.position > 0 && catalog::series_family(&series.name) == key
    });
    let Some(series) = found else {
        return;
    };
    if key.is_empty() {
        entry.series = series.name.clone();
    }
    entry.series_position = series.position;
}

/// Gives entries the series and title Wikidata has in the language. An edition title
/// that is the label of another work of the author gives way to the work's own.
fn localize(job: &Job, entries: &mut [Entry]) {
    let code = LANGUAGES[job.language];
    let key = |book: &Book, title: &str| {
        (book.authors.first().copied(), catalog::title_key(title, &[]))
    };
    let mut owners: HashMap<_, u32> = HashMap::new();
    for entry in entries.iter() {
        let book = &job.books[entry.book];
        let linked = job.enrichment.wikidata.works.get(&book.work);
        if let Some(label) = linked.and_then(|linked| label(linked, code)) {
            owners.entry(key(book, catalog::label_name(label))).or_insert(book.work);
        }
    }
    for entry in entries {
        let book = &job.books[entry.book];
        let Some(linked) = job.enrichment.wikidata.works.get(&book.work) else {
            continue;
        };
        take_series(entry, &linked.series, code);
        let Some(own) = label(linked, code) else {
            continue;
        };
        let owner = owners.get(&key(book, &entry.title));
        let is_taken = owner.is_some_and(|&owner| owner != book.work);
        let votes = if is_taken { 0 } else { entry.votes };
        let english = label(linked, "en").unwrap_or(&book.title);
        let title =
            catalog::localized_title(&entry.title, own, english, votes, job.language);
        if let Some(title) = title {
            let replaced = std::mem::replace(&mut entry.title, title);
            entry.alternate = if is_taken { String::new() } else { replaced };
        }
    }
}

/// `Days of the Harbour Pier` without the series it names, unless that is a short word.
fn without_series_name<'a>(title: &'a str, series: &str) -> &'a str {
    let rest = title.get(..series.len()).filter(|start| {
        start.eq_ignore_ascii_case(series) && series.split(' ').count() > 2
    });
    let rest = rest.and_then(|start| title[start.len()..].strip_prefix(' '));
    rest.filter(|rest| rest.starts_with(char::is_uppercase)).unwrap_or(title)
}

/// Gives the volumes of an Open Library series the name most of its volumes have here.
fn number_stated_volumes(entries: &mut [Entry], books: &[Book]) {
    let mut names: HashMap<u32, Vec<String>> = HashMap::new();
    for entry in entries.iter().filter(|entry| !entry.series.is_empty()) {
        if let Some((series, _)) = books[entry.book].series {
            names.entry(series).or_default().push(entry.series.clone());
        }
    }
    let named = names.into_iter().filter_map(|(series, names)| {
        Some((series, libraries::most_common(names.into_iter())?))
    });
    let named: HashMap<u32, String> = named.collect();
    for entry in entries {
        let Some((series, volume)) = books[entry.book].series else { continue };
        let Some(name) = named.get(&series) else { continue };
        let is_same =
            catalog::series_family(&entry.series) == catalog::series_family(name);
        if entry.series.is_empty() || is_same {
            entry.title = without_series_name(&entry.title, name).to_string();
            (entry.series, entry.series_position) = (name.clone(), volume);
        }
    }
}

/// The books one language selects from the sources.
fn build_language(job: &Job) -> Language {
    let code = LANGUAGES[job.language];
    let (mut entries, copies) = timed(&format!("{code} candidates"), || {
        catalog::candidates(job.books, job.titles, job.authors, job.language)
    });
    localize(job, &mut entries);
    number_stated_volumes(&mut entries, job.books);
    catalog::number_titled_volumes(&mut entries, job.books);
    let mut merged = duplicates::merge_duplicates(
        &mut entries,
        job.books,
        job.isbns,
        job.authors,
        job.language,
    );
    merged.extend(catalog::merge_spellings(&mut entries, job.books));
    merged.extend(copies);
    eprintln!("{code}: {} candidates, {} duplicates merged", entries.len(), merged.len());
    catalog::number_volumes(&mut entries, job.books);
    let aliases = libraries::with_merges(job.aliases, &merged);
    let merged_ids = merged_ids(&aliases);
    let merged_isbns = merged_isbns(job, &merged_ids);
    let job = &Job {
        aliases: &aliases,
        merged_ids: &merged_ids,
        merged_isbns: &merged_isbns,
        ..*job
    };
    let selection = release::select(&entries, job.books);
    let placed = placed_works(job, &selection);
    language_books(job, &selection, &placed)
}

fn language_code(code: &str) -> String {
    let known = catalog::TARGET_CODES.iter().position(|&target| target == code);
    known.map_or_else(|| code.to_string(), |index| LANGUAGES[index].to_string())
}

/// The ids that became aliases, per work.
fn merged_ids(aliases: &[(u32, u32)]) -> HashMap<u32, Vec<u32>> {
    let mut merged: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(from, to) in aliases {
        merged.entry(to).or_default().push(from);
    }
    merged
}

/// The ISBNs of works that had another one merged into them.
fn merged_isbns(job: &Job, merged: &HashMap<u32, Vec<u32>>) -> HashMap<u32, Vec<u32>> {
    let joined = merged.iter().map(|(&work, others)| {
        let works = std::iter::once(&work).chain(others);
        let isbns = works.flat_map(|&work| job.isbns.of(work, job.language));
        let mut seen = HashSet::new();
        (work, isbns.copied().filter(|&isbn| seen.insert(isbn)).collect())
    });
    joined.collect()
}

fn merged_open_library_ids(job: &Job, work: u32) -> impl Iterator<Item = u32> {
    let merged = job.merged_ids.get(&work).into_iter().flatten().copied();
    merged.filter(|&id| is_open_library(id))
}

fn open_library_ids(job: &Job, work: u32) -> Vec<u32> {
    let own = Some(work).filter(|&work| is_open_library(work));
    own.into_iter().chain(merged_open_library_ids(job, work)).collect()
}

fn original_title(job: &Job, work: u32, details: Option<&Details>) -> String {
    let local = details.map(|details| details.original.clone()).unwrap_or_default();
    if !local.is_empty() {
        return local;
    }
    let Some(linked) = job.enrichment.wikidata.works.get(&work) else {
        return String::new();
    };
    let labelled =
        linked.labels.iter().find(|(language, _)| *language == linked.language);
    labelled.map_or_else(String::new, |(_, label)| label.clone())
}

fn gutenberg_ids(job: &Job, work: u32) -> Vec<u32> {
    let linked = job.enrichment.wikidata.works.get(&work);
    let mut ids = linked.map_or_else(Vec::new, |linked| linked.gutenberg.clone());
    let matched = job.enrichment.gutenberg.get(&work).into_iter().flatten();
    ids.extend(matched.map(|book| book.id));
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn majority_language(job: &Job, book: &Book) -> Option<usize> {
    let local = job.titles.of(book.work).iter().map(|record| record.language as usize);
    book.main_language.or_else(|| libraries::most_common(local))
}

fn links_of(job: &Job, placed: &Placed) -> Links {
    let (work, book) = (&placed.work, placed.book);
    let details = job.details.get(&work.id);
    let linked = job.enrichment.wikidata.works.get(&work.id);
    let first = work.authors.first().copied();
    let name = first.and_then(|id| job.authors.get(id)).map(|author| author.name);
    let mut authorities =
        details.map_or_else(Vec::new, |details| details.authorities.clone());
    if let Some(author) = first.filter(|&id| is_open_library(id)) {
        authorities.push(format!("ol:OL{author}A"));
        authorities.extend(job.enrichment.author_ids(author).iter().cloned());
    }
    authorities.sort();
    authorities.dedup();
    let (series, position) = match work.series {
        Some((series, order)) => (series.name.as_str(), order),
        None => {
            details.map_or(("", 0), |details| (details.series.as_str(), details.volume))
        }
    };
    let original_language = details
        .map(|details| language_code(&details.original_language))
        .filter(|language| !language.is_empty())
        .or_else(|| linked.map(|linked| linked.language.clone()))
        .unwrap_or_default();
    Links {
        work: work.id,
        wikidata: linked.map_or(0, |linked| linked.item),
        open_library: open_library_ids(job, work.id),
        gutenberg: gutenberg_ids(job, work.id),
        original_title: libraries::match_key(&original_title(job, work.id, details)),
        original_language,
        authorities,
        author: name.map(libraries::name_key).unwrap_or_default(),
        series: catalog::series_key(series),
        position,
        records: details.map_or(0, |details| details.records) + u32::from(book.editions),
        language: majority_language(job, book)
            .and_then(|language| LANGUAGES.get(language))
            .map_or_else(String::new, |code| code.to_string()),
        originals: details.map_or_else(Vec::new, |details| details.originals.clone()),
        compilation: details.is_some_and(|details| details.compilation)
            || libraries::is_compilation_title(work.title),
    }
}

fn descriptions(
    job: &Job,
    placed: &Placed,
    details: Option<&Details>,
) -> Vec<(String, String)> {
    let book = placed.book;
    let native =
        book.description_language.map(|language| (language, book.description.clone()));
    let translated =
        placed.work.translated.then_some((job.language, placed.work.description));
    let library =
        details.into_iter().flat_map(|details| details.descriptions.iter().cloned());
    let gutenberg = job.enrichment.gutenberg.get(&book.work).into_iter().flatten();
    let english = language_index("en");
    let gutenberg = gutenberg.map(|book| (english, book.summary.clone()));
    let candidates = native
        .into_iter()
        .chain(job.titles.descriptions(book.work).iter().cloned())
        .chain(library)
        .chain(gutenberg)
        .chain(translated.map(|(language, text)| (language, text.to_string())));
    let mut chosen: Vec<(String, String)> = Vec::new();
    for (language, text) in candidates.filter(|(_, text)| !text.is_empty()) {
        let code = catalog::SOURCE_LANGUAGES[language].to_string();
        if !chosen.iter().any(|(known, _)| *known == code) {
            chosen.push((code, text));
        }
    }
    chosen
}

fn imprinted(isbns: &Isbns, edition: &mut Edition) {
    let found = catalog::isbn_key(&edition.isbn).and_then(|key| isbns.imprint(key));
    let Some(printing) = found else {
        return;
    };
    if edition.publisher.is_empty() {
        edition.publisher = printing.publisher.to_string();
    }
    if edition.year == 0 {
        edition.year = printing.year;
    }
    if edition.format == 0 {
        edition.format = printing.format;
    }
    if edition.cover == 0 {
        edition.cover = printing.cover;
    }
    if edition.pages == 0 {
        edition.pages = printing.pages;
    }
    if edition.language.is_empty() {
        edition.language =
            printing.language.map(libraries::language_code).unwrap_or_default();
    }
    if edition.identifier.is_empty() && printing.edition > 0 {
        edition.identifier = format!("ol:OL{}M", printing.edition);
    }
}

/// The Open Library editions of a book none of whose editions has an ISBN.
fn unnumbered_editions(job: &Job, work: u32) -> Vec<Edition> {
    let records = job.titles.of(work).iter();
    let own = records.filter(|record| usize::from(record.language) == job.language);
    let editions = own.map(|record| Edition {
        year: record.year,
        publisher: job.titles.publisher_name(record).to_string(),
        cover: record.cover,
        language: libraries::language_code(job.language),
        ..Edition::default()
    });
    let stated = |edition: &Edition| edition.year > 0 || !edition.publisher.is_empty();
    let mut editions: Vec<Edition> = editions.filter(stated).collect();
    let printing = |edition: &Edition| (edition.year, publisher_key(&edition.publisher));
    editions.sort_by_cached_key(printing);
    editions.dedup_by_key(|edition| printing(edition));
    editions
}

/// Drops the years of announced editions, and those of a stray few older than the book.
fn drop_early_years(editions: &mut [Edition], first: u16) {
    let is_early = |edition: &Edition| edition.year > 0 && edition.year < first;
    let are_strays = editions.iter().filter(|edition| is_early(edition)).count()
        < dumps::FIRST_EDITIONS;
    for edition in editions.iter_mut().filter(|edition| is_early(edition)) {
        if are_strays || edition.year + 1 == first {
            edition.year = 0;
        }
    }
}

/// The year of the second oldest edition if a quarter of them are older than the book. A
/// single one may be misdated.
fn confirmed_year(editions: &[Edition], first: u16) -> u16 {
    let years = editions.iter().map(|edition| edition.year).filter(|&year| year > 0);
    let mut years: Vec<u16> = years.collect();
    years.sort_unstable();
    let older = years.iter().filter(|&&year| year < first).count();
    if older > 1 && older * 4 >= years.len() { years[1] } else { first }
}

fn extras_of(job: &Job, placed: &Placed) -> Extras {
    let work = &placed.work;
    let details = job.details.get(&work.id);
    let linked = job.enrichment.wikidata.works.get(&work.id);
    let mut identifiers: Vec<String> =
        merged_open_library_ids(job, work.id).map(|id| format!("ol:OL{id}W")).collect();
    identifiers.extend(linked.map(|linked| format!("wikidata:Q{}", linked.item)));
    identifiers.extend(gutenberg_ids(job, work.id).iter().map(|id| format!("pg:{id}")));
    let own = |(language, edition): &(usize, Edition)| {
        (*language == job.language).then(|| edition.clone())
    };
    let merged = job.merged_ids.get(&work.id).into_iter().flatten();
    let merged = merged.filter_map(|id| job.details.get(id));
    let mut editions: Vec<Edition> = Vec::new();
    for edition in details.into_iter().chain(merged).flat_map(|known| &known.editions) {
        let fresh = own(edition)
            .filter(|found| !editions.iter().any(|known| known.isbn == found.isbn));
        editions.extend(fresh);
    }
    for &isbn in work.isbns {
        let isbn = catalog::isbn13(isbn);
        if !editions.iter().any(|edition| edition.isbn == isbn) {
            editions.push(Edition { isbn, ..Edition::default() });
        }
    }
    for edition in &mut editions {
        imprinted(job.isbns, edition);
        if edition.price.is_empty() {
            let price =
                catalog::isbn_key(&edition.isbn).and_then(|key| job.prices.get(&key));
            edition.price = price.cloned().unwrap_or_default();
        }
    }
    if editions.is_empty() {
        editions = unnumbered_editions(job, work.id);
    }
    drop_early_years(&mut editions, work.year);
    sidecar::without_reprints(&mut editions);
    sidecar::with_one_spelling(&mut editions);
    editions.truncate(EDITION_CAP);
    let contributors = contributors(job, work, details);
    let themes = tags::chosen_themes(work.tags, work.themes).into_iter();
    Extras {
        work: work.id,
        descriptions: descriptions(job, placed, details),
        identifiers,
        titles: linked.map_or_else(Vec::new, |linked| linked.labels.clone()),
        translators: translators(job, details, &contributors),
        original_title: original_title(job, work.id, details),
        editions,
        contributors,
        themes: themes.map(tags::theme_tag).collect(),
    }
}

fn translators(
    job: &Job,
    details: Option<&Details>,
    contributors: &[(String, String)],
) -> Vec<String> {
    let library = details.into_iter().flat_map(|details| &details.translators);
    let library = library.filter(|(language, _)| *language == job.language);
    let credited = contributors.iter().filter(|(role, _)| role == "translator");
    let names = library.map(|(_, name)| name).chain(credited.map(|(_, name)| name));
    let mut found: Vec<String> = Vec::new();
    for name in names {
        if !found.iter().any(|known| people::same_name(known, name)) {
            found.push(name.clone());
        }
    }
    found
}

/// `Vell Mara` as the name of the author `Mara Vell`, whose name it turns around.
fn unflipped(name: &str, authors: &[&str]) -> String {
    let key = libraries::name_key(name);
    let own = authors.iter().find(|author| libraries::name_key(author) == key);
    own.map_or(name, |author| *author).to_string()
}

fn contributors(
    job: &Job,
    work: &Work,
    details: Option<&Details>,
) -> Vec<(String, String)> {
    let authors: Vec<&str> = work
        .authors
        .iter()
        .filter_map(|&author| job.authors.get(author))
        .map(|author| author.name)
        .collect();
    let library = details.into_iter().flat_map(|details| details.contributors.iter());
    let open_library = job.titles.contributors.get(&work.id).into_iter().flatten();
    let own =
        library.chain(open_library).filter(|(language, _)| *language == job.language);
    let mut found: Vec<(String, String)> = Vec::new();
    for (_, (role, name)) in own {
        let name = unflipped(name, &authors);
        let known = found.iter().any(|(_, seen)| people::same_name(seen, &name));
        if !known && found.len() < people::MAX_CONTRIBUTORS {
            found.push((role.to_string(), name));
        }
    }
    found
}

/// Author page data of every credited author: Open Library record, Wikidata ids and the
/// authority ids libraries give the first author.
/// Adds the ids of a library record whose author has the name of the person, for the
/// schemes the person has no id of. Records often name a co-author or editor instead.
fn identify(person: &mut Person, name: &str, details: &Details) {
    let key = libraries::name_key(name);
    if key.is_empty() || key != libraries::name_key(&details.writer) {
        return;
    }
    let scheme = |id: &str| id.split(':').next().unwrap_or_default().to_string();
    let known: HashSet<String> = person.identifiers.iter().map(|id| scheme(id)).collect();
    let fresh = details.authorities.iter().filter(|id| !known.contains(&scheme(id)));
    person.identifiers.extend(fresh.cloned());
}

fn people_of(job: &Job, placed: &[Placed]) -> Vec<Person> {
    let mut found: BTreeMap<u32, Person> = BTreeMap::new();
    for placed in placed {
        let details = job.details.get(&placed.work.id);
        for &number in placed.work.authors {
            let person = found.entry(number).or_insert_with(|| {
                let mut person = job.people.get(&number).cloned().unwrap_or_default();
                person.number = number;
                person
                    .identifiers
                    .extend(job.enrichment.author_ids(number).iter().cloned());
                person
            });
            let name = job.authors.get(number).map_or("", |author| author.name);
            if let Some(details) = details {
                identify(person, name, details);
            }
        }
    }
    let mut people: Vec<Person> = found.into_values().collect();
    for person in &mut people {
        person.identifiers.sort();
        person.identifiers.dedup();
    }
    people.retain(|person| {
        person.died > 0
            || !person.bio.is_empty()
            || !person.names.is_empty()
            || !person.identifiers.is_empty()
    });
    people
}

fn translations_of(options: &Options, language: usize) -> Texts {
    let file = format!("translations-{}.bin", LANGUAGES[language]);
    let mut texts = Texts::default();
    for directory in &options.translations {
        let bytes = std::fs::read(directory.join(&file)).unwrap_or_default();
        texts.extend(translations::parse_descriptions(&bytes).unwrap_or_default());
    }
    texts
}

fn build_catalogue(
    options: &Options,
    base: &Base,
    group: &Group,
    language: usize,
) -> Language {
    let code = LANGUAGES[language];
    let aliases = libraries::aliases(&[], &group.renamed[language], &group.books);
    let local = base.enrichment.wikidata.author_names(code, &base.authors);
    let job = Job {
        language,
        books: &group.books,
        authors: &base.authors.localized(local),
        isbns: &group.isbns,
        translations: &translations_of(options, language),
        aliases: &aliases,
        merged_ids: &HashMap::new(),
        merged_isbns: &HashMap::new(),
        titles: &group.titles,
        enrichment: &base.enrichment,
        details: &group.details,
        people: &group.people,
        prices: &group.prices,
    };
    build_language(&job)
}

/// One pass over the works dump for `languages`, their books joined with `library`.
fn scan_group(
    options: &Options,
    base: &mut Base,
    languages: &[usize],
    mut library: Library,
    (mut titles, mut isbns): (Titles, Isbns),
) -> Group {
    let mut built = [false; LANGUAGE_COUNT];
    languages.iter().for_each(|&language| built[language] = true);

    library.link_authors(base.enrichment.wikidata.authors.clone());
    library.name_authors(base.enrichment.wikidata.author_labels.clone());
    timed("match library editions", || library.match_editions(&isbns));
    let context = Context {
        signals: &base.signals,
        facts: &base.facts,
        authors: &base.authors,
        shapes: &base.shapes,
        titles: &titles,
        library: &library,
        works: &base.enrichment.wikidata.works,
        built: &built,
    };
    let replay = options.work.join(REPLAY);
    let works = timed("scan works", || dumps::works(&options.source, &replay, &context));
    let mut books = works.books;
    let unlisted = |book: &mut Book| book.eligible.is_empty();
    let claimants: Vec<Book> = books.extract_if(.., unlisted).collect();
    books.shrink_to_fit();
    let copies = timed("find unlisted copies", || {
        duplicates::copies_of_listed(&works.unlisted, &books, &base.authors)
    });
    drop(works.unlisted);
    let kept = books.iter().chain(&claimants).map(|book| book.work);
    let mut kept: HashSet<u32> = kept.collect();
    titles.keep_only(&kept);
    kept.extend(copies.iter().map(|&(copy, _)| copy));
    isbns.keep_only(&kept);
    eprintln!("{} unlisted copies of listed books", copies.len());
    eprintln!("dumps of {}, {} books", works.month, books.len());
    base.enrichment.wikidata.unlink_strangers(&books);
    base.enrichment.wikidata.drop_unpublished(&mut books, &base.facts);
    base.enrichment.wikidata.correct_years(&mut books);
    base.enrichment.wikidata.add_subject_themes(&mut books);
    tags::fill_author_tags(&mut books);
    tags::rank_themes(&mut books);
    let credited = books.iter().flat_map(|book| book.authors.iter().copied());
    let credited: HashSet<u32> = credited.collect();
    let (people, gutenberg) = timed("scan people, match gutenberg", || {
        thread::scope(|scope| {
            let people = scope.spawn(|| dumps::people(&options.source, &credited));
            let wikidata = &base.enrichment.wikidata;
            let gutenberg = enrichment::match_gutenberg(
                &base.gutenberg,
                &books,
                &base.authors,
                wikidata,
            );
            (people.join().expect("people"), gutenberg)
        })
    });
    base.enrichment.gutenberg = gutenberg;
    let prices = std::mem::take(&mut library.prices);
    let mut details = HashMap::new();
    let mut renamed = vec![Vec::new(); LANGUAGES.len()];
    if !library.is_empty() {
        let authors = &mut base.authors;
        let outcome = timed("extend with libraries", || {
            library.extend(&mut books, claimants, &mut titles, &mut isbns, authors)
        });
        (details, renamed) = (outcome.details, outcome.aliases);
        tags::fill_author_tags(&mut books);
        tags::rank_themes(&mut books);
    }
    languages.iter().for_each(|&language| renamed[language].extend(&copies));
    let wikidata = &base.enrichment.wikidata;
    wikidata.find_original_years(&mut books, &titles, &base.authors);
    Group { titles, isbns, books, details, renamed, people, prices }
}

fn scan_base(options: &Options, built: &Built) -> (Base, (Titles, Isbns)) {
    let source = options.source.as_str();
    let (wikidata, gutenberg) =
        (options.wikidata.as_deref(), options.gutenberg.as_deref());
    let redirects = dumps::redirects(source);
    let signals = dumps::signals(source, &redirects);
    let (authors, (facts, shapes, editions), (wikidata, gutenberg)) =
        thread::scope(|scope| {
            let authors = scope.spawn(|| dumps::authors(source, &redirects));
            let editions =
                scope.spawn(|| dumps::editions(source, built, &signals, &redirects));
            let enrichment = Enrichment::load(wikidata, gutenberg, &redirects);
            let authors = authors.join().expect("authors");
            (authors, editions.join().expect("editions"), enrichment)
        });
    let base = Base {
        redirects,
        signals,
        facts,
        shapes,
        authors,
        gutenberg,
        enrichment: Enrichment { wikidata, ..Enrichment::default() },
    };
    (base, editions)
}

fn scan_editions(options: &Options, base: &Base, built: &Built) -> (Titles, Isbns) {
    let (signals, redirects) = (&base.signals, &base.redirects);
    timed("scan editions", || {
        dumps::editions(&options.source, built, signals, redirects).2
    })
}

/// The books of every language in `options`, linked across languages. The editions and
/// works dumps are scanned once per group of `GROUPS`, each with only its own titles,
/// libraries and books in memory.
pub fn build(options: &Options) -> Catalogue {
    std::fs::create_dir_all(&options.work).expect("create work directory");
    let groups: Vec<Vec<usize>> = GROUPS
        .iter()
        .map(|codes| {
            let languages = codes.iter().map(|code| language_index(code));
            languages.filter(|&language| options.built[language]).collect()
        })
        .filter(|group: &Vec<usize>| !group.is_empty())
        .collect();
    let built: Vec<Built> = groups
        .iter()
        .map(|group| std::array::from_fn(|language| group.contains(&language)))
        .collect();
    let load = |index: usize| {
        let languages = groups.get(index).map_or(&[][..], Vec::as_slice);
        let wanted = options.libraries.iter().filter(|(source, _)| {
            languages.iter().any(|&language| source.feeds(language))
        });
        let wanted: Vec<(Source, String)> = wanted.cloned().collect();
        Library::load(&wanted, languages, &options.cache)
    };
    let (scanned, mut library) = timed("scan dumps", || {
        thread::scope(|scope| {
            let first = scope.spawn(|| load(0));
            (scan_base(options, &built[0]), first.join().expect("libraries"))
        })
    });
    let (mut base, mut first) = scanned;
    let mut found = Vec::new();
    for (index, languages) in groups.iter().enumerate() {
        let editions = match index {
            0 => std::mem::take(&mut first),
            _ => scan_editions(options, &base, &built[index]),
        };
        let label = languages.iter().map(|&language| LANGUAGES[language]);
        let label = label.collect::<Vec<_>>().join(", ");
        let group = timed(&format!("scan {label}"), || {
            scan_group(options, &mut base, languages, library, editions)
        });
        found.extend(parallel::run(languages, options.parallel, |&language| {
            let label = format!("catalogue {}", LANGUAGES[language]);
            timed(&label, || build_catalogue(options, &base, &group, language))
        }));
        drop(group);
        library = timed("load libraries", || load(index + 1));
    }
    let _ = std::fs::remove_file(options.work.join(REPLAY));
    found.sort_by_key(|language| language.language);
    timed("link languages", || books::combine(found, &options.release))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_is_as_old_as_its_second_edition() {
        let edition = |&year: &u16| Edition { year, ..Edition::default() };
        let year = |years: &[u16], first| {
            confirmed_year(&years.iter().map(edition).collect::<Vec<_>>(), first)
        };
        assert_eq!(year(&[1988, 1988, 2001, 2004], 2004), 1988);
        assert_eq!(year(&[2004, 1958, 0], 2004), 2004, "one may be misdated");
        assert_eq!(
            year(&[1900, 1948, 1949, 1950, 1951, 1960, 1970, 1980, 1990], 1949),
            1949
        );
        assert_eq!(year(&[1995, 1999], 1950), 1950);
    }

    #[test]
    fn a_stray_few_editions_are_not_older_than_their_book() {
        let years = |years: &[u16]| {
            let edition = |&year| Edition { year, ..Edition::default() };
            let mut editions: Vec<Edition> = years.iter().map(edition).collect();
            drop_early_years(&mut editions, 1996);
            editions.iter().map(|edition| edition.year).collect::<Vec<_>>()
        };
        assert_eq!(years(&[1970, 1996, 2011, 0]), [0, 1996, 2011, 0]);
        assert_eq!(years(&[1984, 1985, 1985, 1995]), [1984, 1985, 1985, 0]);
    }

    #[test]
    fn volumes_take_the_name_and_number_of_their_stated_series() {
        let book = |series| Book { series, ..Book::default() };
        let books = [
            book(Some((5, 1))),
            book(Some((5, 2))),
            book(Some((5, 3))),
            book(None),
            book(Some((5, 4))),
        ];
        let entry = |book, series: &str| Entry {
            book,
            series: series.to_string(),
            ..Entry::default()
        };
        let mut entries = vec![
            entry(0, "Harbour"),
            entry(1, ""),
            entry(2, "Classics"),
            entry(3, ""),
            entry(4, "Harbour"),
        ];
        number_stated_volumes(&mut entries, &books);
        let found = entries.iter().map(|entry| (&*entry.series, entry.series_position));
        let expected =
            [("Harbour", 1), ("Harbour", 2), ("Classics", 0), ("", 0), ("Harbour", 4)];
        assert_eq!(found.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn long_series_names_are_cut_from_the_titles_of_volumes() {
        let cut = |title: &'static str, series| without_series_name(title, series);
        assert_eq!(cut("Days of the Harbour Pier", "Days of the Harbour"), "Pier");
        let title = "Days of the Harbour and the Pier";
        assert_eq!(cut(title, "Days of the Harbour"), title);
        assert_eq!(cut("Harbour Lights", "Harbour"), "Harbour Lights");
    }

    #[test]
    fn a_book_takes_the_subtitle_most_of_its_editions_give() {
        let mut titles = Titles::default();
        let separator = catalog::SUBTITLE_SEPARATOR;
        for (language, title) in [
            (0, format!("Lantern{separator}A Pop-Up Guide")),
            (0, format!("Lantern{separator}A Pop-Up Guide")),
            (0, format!("Lantern{separator}Paper Crafts")),
            (1, format!("Lantern{separator}Ein Leitfaden")),
            (0, "Lantern Days".to_string()),
        ] {
            titles.add((7, language), &title, ("", 0), 2018);
        }
        titles.sort();
        assert_eq!(edition_subtitle(&titles, 0, 7, "Lantern"), "A Pop-Up Guide");
        assert_eq!(edition_subtitle(&titles, 0, 7, "Lantern Days"), "");
    }

    #[test]
    fn subtitles_of_single_editions_are_not_the_books() {
        let is_own = |subtitle: &str, stating: usize, editions: usize| {
            let mut titles = Titles::default();
            let separator = catalog::SUBTITLE_SEPARATOR;
            for edition in 0..editions {
                let own = format!("Lantern{separator}{subtitle}");
                let title = if edition < stating { &own } else { "Lantern" };
                titles.add((7, 0), title, ("", 0), 2018);
            }
            titles.sort();
            let is_own = is_own_subtitle(&titles, 0, 7, ("Lantern", subtitle));
            let stated = edition_subtitle(&titles, 0, 7, "Lantern");
            assert_eq!(!stated.is_empty(), is_own && stating > 0);
            is_own
        };
        assert!(is_own("A Tale of the Pier", 1, 9) && is_own("A Novel", 12, 80));
        assert!(!is_own("A Tale of the Pier", 1, 11));
        assert!(!is_own("Lit for Little Hands", 46, 374));
        assert!(is_own("or, The Pier", 104, 374));
        assert!(!is_own("Large Print", 9, 9) && !is_own("[Library Edition]", 1, 2));
        assert!(!is_own("lantern", 3, 3));
    }

    #[test]
    fn merged_ids_are_kept_per_work() {
        let merged = merged_ids(&[(3, 7), (5, 7), (4, 8)]);
        assert_eq!(merged, HashMap::from([(7, vec![3, 5]), (8, vec![4])]));
    }

    #[test]
    fn wikidata_numbers_the_series_an_entry_names() {
        let series = |name: &str, position| WikidataSeries {
            language: "en".to_string(),
            name: name.to_string(),
            position,
        };
        let known = [series("City Watch", 3), series("Discworld", 19)];
        let numbered = |name: &str, position| {
            let mut entry = Entry {
                series: name.to_string(),
                series_position: position,
                ..Entry::default()
            };
            take_series(&mut entry, &known, "en");
            (entry.series, entry.series_position)
        };
        assert_eq!(numbered("Discworld", 17), ("Discworld".to_string(), 19));
        assert_eq!(numbered("", 0), ("City Watch".to_string(), 3));
        assert_eq!(numbered("Corgi Books", 5), ("Corgi Books".to_string(), 5));
    }

    #[test]
    fn people_take_only_the_ids_of_records_naming_them() {
        let details = |writer: &str, authorities: &[&str]| Details {
            writer: writer.to_string(),
            authorities: authorities.iter().map(|id| id.to_string()).collect(),
            ..Details::default()
        };
        let mut person =
            Person { identifiers: vec!["wikidata:Q1".to_string()], ..Person::default() };
        identify(&mut person, "Mara Vell", &details("", &["gnd:2"]));
        identify(&mut person, "Mara Vell", &details("Ilo Brand", &["gnd:3"]));
        identify(&mut person, "Mara Vell", &details("Mara Vell", &["wikidata:Q4"]));
        assert_eq!(person.identifiers, ["wikidata:Q1"]);

        identify(&mut person, "Mara Vell", &details("Vell, Mara", &["gnd:5", "viaf:6"]));
        assert_eq!(person.identifiers, ["wikidata:Q1", "gnd:5", "viaf:6"]);
    }

    #[test]
    fn contributors_with_the_turned_name_of_an_author_take_the_authors() {
        assert_eq!(unflipped("Vell Mara", &["Ilo Brand", "Mara Vell"]), "Mara Vell");
        assert_eq!(unflipped("Edda Moor", &["Mara Vell"]), "Edda Moor");
    }
}
