// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::libraries::{Source, synthetic};
use crate::model::{Catalogue, Credit, Details, Edition, Series};
use crate::write::distinct;
use ::books::isbn::isbn_key;
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::iter::successors;
use std::path::Path;

const NO_COVER: &str = "none";

/// A line of https://dl.shlf.bid/edits/edits.jsonl. An empty value removes the old one.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Edit {
    kind: String,
    id: u32,
    field: String,
    value: String,
    old: String,
    detail: String,
    language: String,
    edition: String,
}

impl Edit {
    fn is(&self, kind: &str, field: &str) -> bool {
        self.kind == kind && self.field == field
    }
}

/// Places of the edited books' editions by unified id.
type Places = FxHashMap<u32, Vec<usize>>;

/// Applies the edits of shlf.bid. Only the app catalogues get them: the site lays them
/// over books.bin itself, and no longer exports those that books.bin already shows.
pub fn apply(catalogue: &mut Catalogue, file: &Path) {
    let text = std::fs::read_to_string(file).expect("read edits");
    let edits = text.lines().map(|line| serde_json::from_str(line).expect("an edit"));
    apply_all(catalogue, edits.collect());
}

fn apply_all(catalogue: &mut Catalogue, mut edits: Vec<Edit>) {
    edits.retain(|edit| edit.kind != "new");
    for edit in &mut edits {
        let ids = match edit.kind.as_str() {
            "author" => &catalogue.author_aliases,
            _ => &catalogue.ids,
        };
        edit.id = current(ids, edit.id);
    }
    let merged_books = merges(&edits, "work", &catalogue.ids);
    let merged_authors = merges(&edits, "author", &catalogue.author_aliases);
    let mut places = places(&catalogue.editions, &edits, &merged_books);
    let missing =
        edits.iter().filter(|edit| edit.kind == "work" && !places.contains_key(&edit.id));
    eprintln!("{} edits, {} of missing books", edits.len(), missing.count());

    for edit in edits.iter().filter(|edit| edit.kind != "author") {
        let language = catalogue.language(&edit.language);
        for &place in places.get(&edit.id).into_iter().flatten() {
            let own = catalogue.editions[place].language;
            if language.is_none_or(|language| own == language) {
                change(catalogue, place, edit);
            }
        }
    }
    change_authors(catalogue, &edits, &merged_authors);
    merge_books(catalogue, &merged_books, &mut places);
}

fn current(ids: &FxHashMap<u32, u32>, id: u32) -> u32 {
    ids.get(&id).copied().unwrap_or(id)
}

/// Merged ids and what they finally lead to, without those that lead in circles.
fn merges(edits: &[Edit], kind: &str, ids: &FxHashMap<u32, u32>) -> BTreeMap<u32, u32> {
    let merged = edits.iter().filter(|edit| edit.is(kind, "merged_into"));
    let next: BTreeMap<u32, u32> = merged
        .filter_map(|edit| Some((edit.id, current(ids, edit.value.parse().ok()?))))
        .filter(|(from, into)| from != into)
        .collect();
    let last = |&id: &u32| {
        let path = successors(Some(id), |id| next.get(id).copied());
        let path: Vec<u32> = path.take(next.len() + 2).collect();
        (path.len() < next.len() + 2).then(|| (id, path[path.len() - 1]))
    };
    next.keys().filter_map(last).collect()
}

fn places(editions: &[Edition], edits: &[Edit], merged: &BTreeMap<u32, u32>) -> Places {
    let books = edits.iter().filter(|edit| edit.kind != "author").map(|edit| edit.id);
    let wanted: FxHashSet<u32> = books.chain(merged.values().copied()).collect();
    let mut places = Places::default();
    for (place, edition) in editions.iter().enumerate() {
        if wanted.contains(&edition.unified) {
            places.entry(edition.unified).or_default().push(place);
        }
    }
    places
}

fn is_same(one: &str, other: &str) -> bool {
    let letters = |text: &str| -> String {
        text.to_lowercase().chars().filter(|letter| letter.is_alphanumeric()).collect()
    };
    letters(one) == letters(other)
}

fn change(catalogue: &mut Catalogue, place: usize, edit: &Edit) {
    let edition = &mut catalogue.editions[place];
    match (edit.kind.as_str(), edit.field.as_str()) {
        ("work", "title") if !edit.value.is_empty() => {
            edition.title = edit.value.clone();
            edition.subtitle.clear();
        }
        ("work", "first_published") => {
            edition.year = edit.value.parse().unwrap_or(edition.year);
        }
        ("work", "cover") if edit.value == NO_COVER => edition.cover = 0,
        ("work", "summary") => change_details(edition, |details| {
            details.description = edit.value.clone();
            details.translated = false;
        }),
        ("work", "author") => change_credit(&mut edition.credits, edit),
        ("work", "series") => change_series(catalogue, place, edit),
        ("edition", "isbn") => change_details(edition, |details| {
            let Some(old) = isbn_key(&edit.edition) else { return };
            let new = isbn_key(&edit.value);
            let isbns = details.isbns.iter();
            let isbns =
                isbns.filter_map(|&isbn| if isbn == old { new } else { Some(isbn) });
            details.isbns = isbns.collect();
        }),
        ("series", "name") if !edit.value.is_empty() => {
            if let Some((number, _)) = edition.series {
                catalogue.series[number as usize].name = edit.value.clone();
            }
        }
        _ => {}
    }
}

fn change_details(edition: &mut Edition, change: impl FnOnce(&mut Details)) {
    let mut details = Details::unpacked(&edition.details);
    change(&mut details);
    edition.details = details.encode(&[]).into_boxed_slice();
}

fn change_credit(credits: &mut Vec<Credit>, edit: &Edit) {
    let place = credits.iter().position(|credit| is_same(&credit.name, &edit.old));
    if let Some(place) = place {
        credits.remove(place);
    }
    if edit.value.is_empty() {
        return;
    }
    let named = || synthetic(Source::Fennica.author_id(&edit.value));
    let author = edit.detail.parse().unwrap_or_else(|_| named());
    let credit = Credit { author, name: edit.value.clone() };
    credits.insert(place.unwrap_or(credits.len()), credit);
    distinct(credits);
}

fn change_series(catalogue: &mut Catalogue, place: usize, edit: &Edit) {
    let (book, own) =
        (catalogue.editions[place].unified, catalogue.editions[place].series);
    let own = own.map(|(number, _)| number);
    let is_own = |name: &str| {
        own.is_some_and(|own| is_same(&catalogue.series[own as usize].name, name))
    };
    if edit.value.is_empty() && !is_own(&edit.old) {
        return;
    }
    let number = match is_own(&edit.value) {
        true => own,
        false => series_named(catalogue, &edit.value, catalogue.editions[place].language),
    };
    if let Some(own) = own {
        catalogue.series[own as usize].volumes.retain(|&(_, volume)| volume != book);
    }
    catalogue.editions[place].series = None;
    if edit.value.is_empty() {
        return;
    }
    let number = number.unwrap_or_else(|| {
        catalogue.series.push(Series { name: edit.value.clone(), volumes: Vec::new() });
        catalogue.series.len() as u32 - 1
    });
    let position = edit.detail.parse().unwrap_or(0);
    let volumes = &mut catalogue.series[number as usize].volumes;
    volumes.push((position, book));
    volumes.sort_by_key(|&(position, _)| (position == 0, position));
    catalogue.editions[place].series = Some((number, position));
}

/// The longest series of that name in a language.
fn series_named(catalogue: &Catalogue, name: &str, language: u8) -> Option<u32> {
    let series = catalogue.series.iter().zip(0..);
    let named: FxHashSet<u32> = series
        .filter(|(series, _)| is_same(&series.name, name))
        .map(|(_, number)| number)
        .collect();
    let editions = catalogue.editions.iter();
    let editions = editions.filter(|edition| edition.language == language);
    let numbers = editions.filter_map(|edition| Some(edition.series?.0));
    let known = numbers.filter(|number| named.contains(number));
    known.max_by_key(|&number| catalogue.series[number as usize].volumes.len())
}

fn change_authors(
    catalogue: &mut Catalogue,
    edits: &[Edit],
    merged: &BTreeMap<u32, u32>,
) {
    let mut names: FxHashMap<(u32, Option<u8>), &str> = FxHashMap::default();
    for edit in edits.iter().filter(|edit| edit.kind == "author") {
        match edit.field.as_str() {
            "name" if !edit.value.is_empty() => {
                let language = catalogue.language(&edit.language);
                names.insert((edit.id, language), &edit.value);
            }
            "born" => {
                let year =
                    edit.value.split('-').next().and_then(|year| year.parse().ok());
                let author = catalogue.authors.entry(edit.id).or_default();
                author.born = year.unwrap_or(0);
            }
            _ => {}
        }
    }
    catalogue.editions.par_iter_mut().for_each(|edition| {
        for credit in &mut edition.credits {
            let own = names.get(&(credit.author, Some(edition.language)));
            if let Some(name) = own.or_else(|| names.get(&(credit.author, None))) {
                credit.name = name.to_string();
            }
            credit.author = merged.get(&credit.author).copied().unwrap_or(credit.author);
        }
        distinct(&mut edition.credits);
    });
}

/// Leads merged books to the book they are the same as, which gets their ISBNs and, where
/// it has none, their description. Editions in languages it lacks become its own.
fn merge_books(
    catalogue: &mut Catalogue,
    merged: &BTreeMap<u32, u32>,
    places: &mut Places,
) {
    let mut dropped = FxHashSet::default();
    let mut moved: FxHashMap<u32, u32> = FxHashMap::default();
    for (&from, &into) in merged {
        if !places.contains_key(&into) {
            continue;
        }
        moved.insert(from, into);
        for place in places.remove(&from).unwrap_or_default() {
            catalogue.ids.insert(catalogue.editions[place].work, into);
            let kept = places.entry(into).or_default();
            let language = catalogue.editions[place].language;
            let same =
                kept.iter().find(|&&at| catalogue.editions[at].language == language);
            let Some(&same) = same else {
                catalogue.editions[place].unified = into;
                kept.push(place);
                continue;
            };
            let theirs = Details::unpacked(&catalogue.editions[place].details);
            change_details(&mut catalogue.editions[same], |details| add(details, theirs));
            dropped.insert(place);
        }
    }
    catalogue.ids.values_mut().for_each(|id| *id = current(&moved, *id));
    catalogue.ids.extend(&moved);
    for series in &mut catalogue.series {
        if series.volumes.iter().any(|(_, book)| moved.contains_key(book)) {
            let mut seen = FxHashSet::default();
            series
                .volumes
                .iter_mut()
                .for_each(|(_, book)| *book = current(&moved, *book));
            series.volumes.retain(|&(_, book)| seen.insert(book));
        }
    }
    let mut place = 0..;
    catalogue.editions.retain(|_| place.next().is_some_and(|at| !dropped.contains(&at)));
}

fn add(details: &mut Details, theirs: Details) {
    let fresh = theirs.isbns.iter().filter(|isbn| !details.isbns.contains(isbn));
    let fresh: Vec<u32> = fresh.copied().collect();
    details.isbns.extend(fresh);
    if details.description.is_empty() {
        details.description = theirs.description;
        details.translated = theirs.translated;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Author;

    const TIDE: u32 = 10;
    const COPY: u32 = 11;
    const REEF: u32 = 12;

    fn edition(book: u32, language: u8, title: &str) -> Edition {
        let details = Details { isbns: vec![book], ..Details::default() };
        Edition {
            work: book,
            unified: book,
            language,
            title: title.to_string(),
            credits: vec![Credit { author: 1, name: "Mira Quel".to_string() }],
            details: details.encode(&[]).into_boxed_slice(),
            ..Edition::default()
        }
    }

    fn edit(kind: &str, id: u32, field: &str, value: &str) -> Edit {
        let [kind, field, value] = [kind, field, value].map(str::to_string);
        Edit { kind, id, field, value, ..Edit::default() }
    }

    fn edited(edits: Vec<Edit>) -> Catalogue {
        let mut catalogue = Catalogue {
            languages: vec!["en".to_string(), "de".to_string()],
            editions: vec![
                Edition { series: Some((0, 2)), ..edition(TIDE, 0, "Tide") },
                edition(COPY, 0, "Tide (Large Print)"),
                edition(COPY, 1, "Flut"),
                Edition { series: Some((0, 1)), ..edition(REEF, 0, "Reef") },
            ],
            series: vec![Series {
                name: "Coast".to_string(),
                volumes: vec![(1, REEF), (2, TIDE)],
            }],
            ids: FxHashMap::from_iter([(5, COPY), (6, TIDE)]),
            authors: FxHashMap::from_iter([(1, Author::default())]),
            ..Catalogue::default()
        };
        apply_all(&mut catalogue, edits);
        catalogue
    }

    #[test]
    fn later_edits_win_and_reach_books_by_their_old_ids() {
        let catalogue = edited(vec![
            Edit { language: "en".into(), ..edit("work", 6, "title", "Tides") },
            Edit { language: "en".into(), ..edit("work", 6, "title", "The Tide") },
            Edit { language: "de".into(), ..edit("work", 11, "summary", "Wasser.") },
            edit("work", 10, "first_published", "1984"),
            edit("work", 99, "title", "Nowhere"),
        ]);
        assert_eq!(
            (&*catalogue.editions[0].title, catalogue.editions[0].year),
            ("The Tide", 1984)
        );
        let summary =
            |at: usize| Details::unpacked(&catalogue.editions[at].details).description;
        assert_eq!((summary(1), summary(2)), (String::new(), "Wasser.".to_string()));
    }

    #[test]
    fn merged_books_leave_one_edition_per_language() {
        let catalogue = edited(vec![
            edit("work", 11, "merged_into", "10"),
            edit("work", 12, "merged_into", "99"),
        ]);
        let books = catalogue.editions.iter();
        let books: Vec<(u32, &str)> =
            books.map(|edition| (edition.unified, edition.title.as_str())).collect();
        assert_eq!(books, [(TIDE, "Tide"), (TIDE, "Flut"), (REEF, "Reef")]);
        assert_eq!(Details::unpacked(&catalogue.editions[0].details).isbns, [TIDE, COPY]);
        assert_eq!([5, 6, COPY].map(|id| catalogue.ids[&id]), [TIDE; 3]);
    }

    #[test]
    fn merges_in_circles_or_into_the_same_book_are_left_out() {
        let line = |from, into| edit("work", from, "merged_into", into);
        let edits = [
            line(10, "11"),
            line(11, "10"),
            line(12, "13"),
            line(13, "14"),
            line(14, "14"),
        ];
        let merged = merges(&edits, "work", &FxHashMap::default());
        assert_eq!(merged, BTreeMap::from([(12, 14), (13, 14)]));
    }

    #[test]
    fn volumes_move_within_and_between_series() {
        let catalogue = edited(vec![
            Edit {
                old: "Coast".into(),
                detail: "3".into(),
                ..edit("work", 10, "series", "coast")
            },
            Edit {
                detail: "2".into(),
                language: "en".into(),
                ..edit("work", 11, "series", "Coast")
            },
            Edit { old: "Coast".into(), ..edit("work", 12, "series", "") },
            Edit {
                detail: "1".into(),
                language: "de".into(),
                ..edit("work", 11, "series", "Küste")
            },
        ]);
        assert_eq!(catalogue.series[0].volumes, [(2, COPY), (3, TIDE)]);
        assert_eq!((&*catalogue.series[1].name, catalogue.series.len()), ("Küste", 2));
        let places: Vec<_> =
            catalogue.editions.iter().map(|edition| edition.series).collect();
        assert_eq!(places, [Some((0, 3)), Some((0, 2)), Some((1, 1)), None]);
    }

    #[test]
    fn authors_are_renamed_replaced_and_merged() {
        let catalogue = edited(vec![
            Edit { language: "en".into(), ..edit("author", 1, "name", "Mira Quell") },
            edit("author", 1, "born", "1958-06-22"),
            edit("author", 2, "merged_into", "1"),
            Edit {
                old: "Mira Quel".into(),
                detail: "7".into(),
                ..edit("work", 12, "author", "Ben Oar")
            },
            Edit { detail: "2".into(), ..edit("work", 10, "author", "M. Quell") },
        ]);
        let names = catalogue.editions.iter().map(|edition| {
            let credits = edition.credits.iter();
            credits.map(|credit| (credit.author, credit.name.as_str())).collect()
        });
        let names: Vec<Vec<(u32, &str)>> = names.collect();
        assert_eq!(names[0], [(1, "Mira Quell")]);
        assert_eq!(
            (&names[2], &names[3]),
            (&vec![(1, "Mira Quel")], &vec![(7, "Ben Oar")])
        );
        assert_eq!(catalogue.authors[&1].born, 1958);
    }

    #[test]
    fn wrong_isbns_are_removed() {
        let catalogue = edited(vec![Edit {
            edition: "9780000000101".into(),
            ..edit("edition", 10, "isbn", "")
        }]);
        let isbns = |at: usize| Details::unpacked(&catalogue.editions[at].details).isbns;
        assert_eq!((isbns(0), isbns(1)), (Vec::new(), vec![COPY]));
    }
}
