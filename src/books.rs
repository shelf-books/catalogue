// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::catalog::{
    SOURCE_LANGUAGES, capitalized, detect_language, without_series_prefix,
};
use crate::duplicates::Title;
use crate::libraries::{free_id, is_open_library};
use crate::model::{self, Author, Catalogue, Edition, Tag};
use crate::sidecar::Person;
use crate::unify::{self, Node};
use crate::{LANGUAGES, tags};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

const FORM_WEIGHT: f64 = 0.25;
const AGREEING_VOLUMES: usize = 2;
const PLACE_VOTES: usize = 2;
const AGREEING_LANGUAGES: usize = 3;
/// Fewer books may only share a title, like the two volumes of a handbook.
const MIN_NAMED_SERIES: usize = 3;

/// The books one language selected from the sources, before they are linked across
/// languages: every edition's `unified` is still its own work.
pub struct Language {
    pub language: usize,
    pub editions: Vec<Edition>,
    pub series: Vec<Option<(usize, u32)>>,
    pub listed: Vec<(String, Vec<(u32, u32)>)>,
    pub nodes: Vec<Node>,
    pub people: Vec<Person>,
    pub aliases: Vec<(u32, u32)>,
    pub births: Vec<(u32, u32)>,
    pub isbns: Vec<(u32, u32)>,
}

type SeriesKey = (usize, usize);
type Volumes = BTreeMap<u32, u32>;
/// How many lists have a book at a place, and its readers.
type Support = (usize, u32);

struct Listed {
    name: String,
    volumes: Volumes,
}

struct Books<'a> {
    editions: &'a [Edition],
    keys: &'a [Option<SeriesKey>],
    members: FxHashMap<u32, Vec<usize>>,
    known: FxHashMap<SeriesKey, Listed>,
    support: FxHashMap<(u32, u32), Support>,
}

fn is_gapless(volumes: &Volumes) -> bool {
    volumes.keys().copied().eq(1..=volumes.len() as u32)
}

/// Publishers number books of others in between.
fn is_sparse(volumes: &Volumes) -> bool {
    last(volumes) as usize > volumes.len() * 2
}

fn last(volumes: &Volumes) -> u32 {
    volumes.keys().next_back().copied().unwrap_or(0)
}

fn agrees(ours: &Volumes, theirs: &Volumes) -> bool {
    let place = |group: &u32| ours.iter().find(|(_, known)| *known == group);
    let shares = theirs.iter().any(|(at, group)| ours.get(at) == Some(group));
    shares
        && theirs.iter().all(|(at, group)| {
            ours.get(at).is_none_or(|known| known == group)
                && place(group).is_none_or(|(known, _)| known == at)
        })
}

impl Books<'_> {
    fn support(&self) -> FxHashMap<(u32, u32), Support> {
        let mut support: FxHashMap<(u32, u32), Support> = FxHashMap::default();
        for (&at, &group) in self.known.values().flat_map(|series| &series.volumes) {
            let members = self.members.get(&group).into_iter().flatten();
            let readers = members.map(|&member| self.editions[member].readers).max();
            let (lists, most) = support.entry((at, group)).or_default();
            (*lists, *most) = (*lists + 1, readers.unwrap_or(0));
        }
        support
    }

    /// Whether more books have one place in both lists than two. A book more languages
    /// list at a place may take it from another.
    fn mostly_agrees(&self, ours: &Volumes, theirs: &Volumes) -> bool {
        let is_shared = |(at, group): &(&u32, &u32)| ours.get(at) == Some(group);
        let is_opposed = |(at, group): &(&u32, &u32)| match ours.get(at) {
            Some(known) => {
                let support = |group: u32| self.support.get(&(**at, group));
                known != *group && support(*known) >= support(**group)
            }
            None => ours.values().any(|known| known == *group),
        };
        let shared = theirs.iter().filter(is_shared).count();
        shared > theirs.iter().filter(is_opposed).count()
    }

    /// The series of an edition: its own language's, else one its title names, with gaps
    /// filled from other languages whose numbering agrees.
    fn resolve(&self, number: usize) -> Option<(Listed, u32)> {
        let own = &self.editions[number];
        let title = own.title.to_lowercase();
        let mut sources: Vec<(usize, &Listed)> = self.members[&own.unified]
            .iter()
            .filter_map(|&member| Some((member, &self.known[&self.keys[member]?])))
            .collect();
        sources.sort_by_key(|(member, series)| {
            (*member != number, !title.contains(&series.name.to_lowercase()))
        });
        let (name, main) = sources.iter().find_map(|&(member, series)| {
            let is_local = self.editions[member].language == own.language;
            let name = match is_local {
                true => &series.name,
                false => &self.local_series(own, &series.volumes)?.name,
            };
            Some((name.clone(), series))
        })?;
        let mut volumes = main.volumes.clone();
        let others = sources.iter().map(|&(_, series)| series);
        let agreeing: Vec<&Volumes> = others
            .filter(|series| !std::ptr::eq(*series, main))
            .map(|series| &series.volumes)
            .filter(|theirs| agrees(&volumes, theirs))
            .collect();
        let complete = agreeing.iter().filter(|theirs| is_gapless(theirs));
        let end = complete.map(|theirs| last(theirs)).fold(last(&volumes), u32::max);
        for theirs in agreeing {
            let open = is_gapless(theirs);
            for (&at, &group) in theirs.iter().filter(|(at, _)| open || **at <= end) {
                volumes.entry(at).or_insert(group);
            }
        }
        let position = volumes.iter().find(|(_, group)| **group == own.unified);
        let position = position.map_or(0, |(&at, _)| at);
        Some((Listed { name, volumes }, position))
    }

    /// The series in the language of a book with most of `volumes` among those that do not
    /// count them another way: a publisher's series has books of several others.
    fn local_series(&self, own: &Edition, volumes: &Volumes) -> Option<&Listed> {
        let is_certain = volumes.iter().any(|(&at, &group)| {
            group == own.unified
                && self.support.get(&(at, group)).is_some_and(|known| known.0 > 1)
        });
        if is_sparse(volumes) && !is_certain {
            return None;
        }
        let mut counts: BTreeMap<SeriesKey, usize> = BTreeMap::new();
        let members = volumes.values().filter_map(|group| self.members.get(group));
        for &member in members.flatten() {
            let Some(key) = self.keys[member] else { continue };
            if self.editions[member].language == own.language {
                *counts.entry(key).or_default() += 1;
            }
        }
        counts.retain(|key, _| self.mostly_agrees(&self.known[key].volumes, volumes));
        let most = counts.into_iter().max_by_key(|&(key, count)| (count, Reverse(key)));
        Some(&self.known[&most?.0])
    }
}

/// A short list, or one with a volume of the other, is no other series of the same name.
fn is_one_series(listed: &[(u32, u32)], own: &Volumes) -> bool {
    own.len() < MIN_NAMED_SERIES
        || listed.iter().any(|(at, group)| own.get(at) == Some(group))
}

/// A listed series and the first author of its longest list.
type Slot = (u32, Option<u32>);

fn series(
    editions: &mut [Edition],
    keys: &[Option<SeriesKey>],
    known: FxHashMap<SeriesKey, Listed>,
) -> Vec<model::Series> {
    let mut members: FxHashMap<u32, Vec<usize>> = FxHashMap::default();
    for (number, edition) in editions.iter().enumerate() {
        members.entry(edition.unified).or_default().push(number);
    }
    let mut books =
        Books { editions, keys, members, known, support: FxHashMap::default() };
    books.support = books.support();
    let found: Vec<Option<(Listed, u32)>> =
        (0..editions.len()).into_par_iter().map(|number| books.resolve(number)).collect();

    let support = books.support;
    let numbers: FxHashMap<(u8, u32), usize> = (0..)
        .zip(editions.iter())
        .map(|(number, edition)| ((edition.language, edition.unified), number))
        .collect();
    let size = |number: &usize| found[*number].as_ref().map(|(own, _)| own.volumes.len());
    let mut order: Vec<usize> = (0..editions.len()).collect();
    order.retain(|number| found[*number].is_some());
    order.sort_by_key(|number| Reverse(size(number)));
    let mut listed: Vec<model::Series> = Vec::new();
    let mut named: FxHashMap<(u8, &str), Vec<Slot>> = FxHashMap::default();
    for number in order {
        let Some((own, position)) = &found[number] else { continue };
        let edition = &mut editions[number];
        let author = edition.credits.first().map(|credit| credit.author);
        let known = named.entry((edition.language, &own.name)).or_default();
        let placed = known.iter().find_map(|&(series, _)| {
            let volumes = &listed[series as usize].volumes;
            let at = volumes.iter().find(|(_, group)| *group == edition.unified)?.0;
            Some((series, at))
        });
        if placed.is_some() {
            edition.series = placed;
            continue;
        }
        let open = known.iter().find(|&&(series, writer)| {
            let volumes = &listed[series as usize].volumes;
            let is_free = volumes.iter().all(|(at, _)| at != position);
            writer == author && *position > 0 && is_free
        });
        if let Some(&(series, _)) = open {
            let volumes = &mut listed[series as usize].volumes;
            volumes.push((*position, edition.unified));
            volumes.sort_unstable();
            edition.series = Some((series, *position));
            continue;
        }
        let rival = known.iter().find_map(|&(series, writer)| {
            let volumes = &listed[series as usize].volumes;
            let at = volumes.iter().position(|(at, _)| at == position)?;
            let is_same = writer == author && is_one_series(volumes, &own.volumes);
            is_same.then_some((series, at))
        });
        if let Some((series, at)) = rival {
            let place = &mut listed[series as usize].volumes[at].1;
            let holder = numbers.get(&(edition.language, *place)).copied();
            let of = |group: u32| support.get(&(*position, group));
            let is_better = of(*place) < of(edition.unified);
            edition.series = Some((series, if is_better { *position } else { 0 }));
            if is_better {
                *place = edition.unified;
                if let Some(holder) = holder {
                    editions[holder].series = Some((series, 0));
                }
            }
            continue;
        }
        let next = listed.len() as u32;
        known.push((next, author));
        edition.series = Some((next, *position));
        let volumes = own.volumes.iter().map(|(&at, &group)| (at, group)).collect();
        listed.push(model::Series { name: own.name.clone(), volumes });
    }
    listed
}

/// Cuts the name of a series off the titles of its volumes.
fn cut_series_names(editions: &mut [Edition], series: &[model::Series]) {
    for edition in editions {
        let Some((number, _)) = edition.series else { continue };
        let listed = &series[number as usize];
        let title = without_series_prefix(&edition.title, &listed.name);
        if listed.volumes.len() >= MIN_NAMED_SERIES && title != edition.title {
            edition.title = capitalized(title);
        }
    }
}

/// The year most languages give a book, when at least `AGREEING_LANGUAGES` do, else the
/// earliest: the others date a translation.
fn agreed_year(years: &[u16]) -> u16 {
    let mut counts: BTreeMap<u16, usize> = BTreeMap::new();
    years.iter().filter(|&&year| year > 0).for_each(|&year| {
        *counts.entry(year).or_default() += 1;
    });
    let most = counts.iter().max_by_key(|&(&year, &count)| (count, Reverse(year)));
    match most {
        Some((&year, &count))
            if count >= AGREEING_LANGUAGES && count * 2 > years.len() =>
        {
            year
        }
        _ => counts.keys().next().copied().unwrap_or(0),
    }
}

/// Gives a book one first year in every language.
fn agree_on_years(editions: &mut [Edition]) {
    let mut years: FxHashMap<u32, Vec<u16>> = FxHashMap::default();
    for edition in editions.iter() {
        years.entry(edition.unified).or_default().push(edition.year);
    }
    let agreed: FxHashMap<u32, u16> =
        years.into_iter().map(|(book, years)| (book, agreed_year(&years))).collect();
    for edition in editions {
        edition.year = agreed[&edition.unified];
    }
}

fn tags(index: usize, language: usize, editions: &[Edition]) -> Vec<Tag> {
    let own = editions.iter().filter(|edition| usize::from(edition.language) == index);
    let mut counts = vec![0u32; tags::rules().len()];
    let mut works = 0.0;
    for edition in own {
        works += 1.0;
        edition.tags.iter().for_each(|&tag| counts[usize::from(tag)] += 1);
    }
    let weighed = tags::rules().iter().zip(counts).map(|(rule, count)| {
        let rarity = (1.0 + works / f64::from(count.max(1))).ln();
        let category = rule.category.name();
        let weight = match category {
            "form" | "audience" => rarity * FORM_WEIGHT,
            "accolade" => 0.0,
            _ => rarity,
        };
        Tag {
            slug: rule.slug.clone(),
            label: rule.labels[LANGUAGES[language]].clone(),
            category: category.to_string(),
            weight: weight as f32,
        }
    });
    let themes = tags::themes().iter().map(|rule| Tag {
        slug: rule.slug.clone(),
        label: rule.labels[LANGUAGES[language]].clone(),
        category: rule.category.name().to_string(),
        weight: 0.0,
    });
    weighed.chain(themes).collect()
}

/// One person of the records merged into it, the first of which counts most.
fn merged(records: Vec<Person>) -> Person {
    let mut person = Person::default();
    for found in records {
        if person.died == 0 {
            person.died = found.died;
        }
        if person.bio.is_empty() {
            person.bio = found.bio;
        }
        for name in found.names {
            if !person.names.contains(&name) {
                person.names.push(name);
            }
        }
        person.identifiers.extend(found.identifiers);
    }
    person.identifiers.sort();
    person.identifiers.dedup();
    person
}

fn authors(
    languages: &[Language],
    aliases: &FxHashMap<u32, u32>,
) -> FxHashMap<u32, Author> {
    let own = |number: u32| *aliases.get(&number).unwrap_or(&number);
    let mut authors: FxHashMap<u32, Author> = FxHashMap::default();
    let mut records: BTreeMap<u32, Vec<Person>> = BTreeMap::new();
    for language in languages {
        for &(number, born) in &language.births {
            let author = authors.entry(own(number)).or_default();
            if author.born == 0 || own(number) == number {
                author.born = born;
            }
        }
        for person in &language.people {
            records.entry(own(person.number)).or_default().push(person.clone());
        }
    }
    for (number, mut found) in records {
        found.sort_by_key(|person| person.number != number);
        let person = merged(found);
        let author = authors.entry(number).or_default();
        author.died = u32::from(person.died);
        author.person = Some(model::Person {
            bio_language: detect_language(&person.bio)
                .map_or("", |index| SOURCE_LANGUAGES[index])
                .to_string(),
            bio: person.bio,
            names: person.names,
            identifiers: person.identifiers,
            translated_bios: Vec::new(),
        });
    }
    authors
}

/// The authors that Wikidata knows.
fn identities(languages: &[Language]) -> HashMap<u32, unify::Identity> {
    let births = languages.iter().flat_map(|language| &language.births);
    let births: HashMap<u32, u32> = births.copied().collect();
    let people = languages.iter().flat_map(|language| &language.people);
    let known = people.filter_map(|person| {
        let mut identifiers = person.identifiers.iter();
        let item = identifiers.find(|identifier| identifier.starts_with("wikidata:"))?;
        let born = births.get(&person.number).copied().unwrap_or(0);
        Some((person.number, (item.clone(), born)))
    });
    known.collect()
}

fn ids(
    languages: &[Language],
    unified: &FxHashMap<u32, u32>,
    groups: &FxHashSet<u32>,
) -> FxHashMap<u32, u32> {
    let mut ids = unified.clone();
    let aliases = languages.iter().flat_map(|language| &language.aliases);
    for &(old, work) in aliases {
        let group = *unified.get(&work).unwrap_or(&work);
        if groups.contains(&group) && !groups.contains(&old) {
            ids.entry(old).or_insert(group);
        }
    }
    ids.retain(|id, group| id != group && groups.contains(group));
    ids
}

/// Volumes of every series a language lists, by position and unified id. Of two with one
/// position, the one most languages have there counts.
fn listed_series(
    languages: &[Language],
    unified: &FxHashMap<u32, u32>,
    groups: &FxHashSet<u32>,
) -> FxHashMap<SeriesKey, Listed> {
    let place = |&(position, work): &(u32, u32)| {
        let group = *unified.get(&work).unwrap_or(&work);
        groups.contains(&group).then_some((position, group))
    };
    let mut lists: FxHashMap<(u32, u32), usize> = FxHashMap::default();
    for (_, members) in languages.iter().flat_map(|language| &language.listed) {
        members
            .iter()
            .filter_map(place)
            .for_each(|at| *lists.entry(at).or_default() += 1);
    }
    let mut known = FxHashMap::default();
    for (index, language) in languages.iter().enumerate() {
        for (slot, (name, members)) in language.listed.iter().enumerate() {
            let mut places: Vec<(u32, u32)> =
                members.iter().rev().filter_map(place).collect();
            places.sort_by_key(|place| lists[place]);
            let volumes = places.into_iter().collect();
            known.insert((index, slot), Listed { name: name.clone(), volumes });
        }
    }
    known
}

/// Moves a volume that other languages count differently. Only series that agree on two
/// more volumes count, and the place they give has to be free.
fn agree_on_places(known: &mut FxHashMap<SeriesKey, Listed>) {
    let mut places: FxHashMap<u32, Vec<SeriesKey>> = FxHashMap::default();
    for (&key, listed) in known.iter() {
        for &group in listed.volumes.values() {
            places.entry(group).or_default().push(key);
        }
    }
    let mut moves: Vec<(SeriesKey, u32, u32)> = Vec::new();
    for (&key, listed) in known.iter() {
        for (&at, group) in &listed.volumes {
            let others = places[group].iter().filter(|other| other.0 != key.0);
            let others = others.map(|other| &known[other].volumes);
            if let Some(place) = voted_place(&listed.volumes, at, others) {
                moves.push((key, at, place));
            }
        }
    }
    moves.sort_unstable();
    for (key, at, place) in moves {
        let volumes = &mut known.get_mut(&key).expect("listed series").volumes;
        if volumes.contains_key(&place) {
            continue;
        }
        let group = volumes.remove(&at).expect("listed volume");
        volumes.insert(place, group);
    }
}

fn voted_place<'a>(
    ours: &Volumes,
    at: u32,
    others: impl Iterator<Item = &'a Volumes>,
) -> Option<u32> {
    let group = ours[&at];
    let is_shared = |theirs: &&Volumes| {
        let same = theirs.iter().filter(|(place, other)| ours.get(place) == Some(other));
        same.filter(|(place, _)| **place != at).count() >= AGREEING_VOLUMES
    };
    let mut votes: BTreeMap<u32, usize> = BTreeMap::new();
    for theirs in others.filter(is_shared) {
        let place = theirs.iter().find(|(_, other)| **other == group);
        *votes.entry(*place?.0).or_default() += 1;
    }
    let own = votes.get(&at).copied().unwrap_or(0);
    let (&place, &count) =
        votes.iter().max_by_key(|&(&place, &count)| (count, Reverse(place)))?;
    (count >= PLACE_VOTES && count > own && !ours.contains_key(&place)).then_some(place)
}

/// Drops from a language the second copy of a book another language found to be kept
/// twice in Open Library, where the language has both.
fn drop_known_copies(languages: &mut [Language]) {
    let copies = languages.iter().flat_map(|language| &language.aliases);
    let copies =
        copies.filter(|(from, to)| is_open_library(*from) && is_open_library(*to));
    let copies: FxHashMap<u32, u32> = copies.copied().collect();
    let ends: FxHashSet<u32> =
        copies.iter().flat_map(|(&from, &to)| [from, to]).collect();
    for language in languages {
        let titles: FxHashMap<u32, Title> = language
            .editions
            .iter()
            .filter(|edition| ends.contains(&edition.work))
            .map(|edition| (edition.work, Title::of(&edition.title)))
            .collect();
        let kept = |work: u32| {
            let to = *copies.get(&work)?;
            let is_copy = titles.get(&work)?.is_like(titles.get(&to)?);
            (is_copy && !copies.contains_key(&to)).then_some(to)
        };
        let is_kept: Vec<bool> = language
            .editions
            .iter()
            .map(|edition| kept(edition.work).is_none())
            .collect();
        let mut flags = is_kept.iter();
        language.series.retain(|_| *flags.next().expect("a series slot per edition"));
        language.editions.retain(|edition| kept(edition.work).is_none());
        language.nodes.retain(|node| kept(node.work).is_none());
        for (_, work) in language.isbns.iter_mut().chain(&mut language.aliases) {
            *work = kept(*work).unwrap_or(*work);
        }
        let dropped = titles.keys().filter_map(|&work| Some((work, kept(work)?)));
        let dropped: Vec<(u32, u32)> = dropped.collect();
        language.aliases.extend(dropped);
    }
}

/// A library book has one language, but its hashed id may be that of another book in a
/// language that was loaded apart. The later language gives its book a free id.
fn separate_library_books(languages: &mut [Language]) {
    let editions = languages.iter().flat_map(|language| &language.editions);
    let works = editions.map(|edition| edition.work);
    let mut taken: FxHashSet<u32> =
        works.filter(|&work| !is_open_library(work)).collect();
    let mut seen = FxHashSet::default();
    for language in languages {
        let mut moved = FxHashMap::default();
        for edition in &language.editions {
            let work = edition.work;
            if !is_open_library(work) && !seen.insert(work) {
                let free = free_id(work, &taken);
                taken.insert(free);
                moved.insert(work, free);
            }
        }
        let current = |work: u32| *moved.get(&work).unwrap_or(&work);
        for edition in &mut language.editions {
            edition.work = current(edition.work);
        }
        for node in &mut language.nodes {
            node.work = current(node.work);
        }
        let volumes = language.listed.iter_mut().flat_map(|(_, volumes)| volumes);
        for (_, work) in volumes.chain(&mut language.isbns).chain(&mut language.aliases) {
            *work = current(*work);
        }
    }
}

/// Links the books of every language into one catalogue.
pub fn combine(mut languages: Vec<Language>, release: &str) -> Catalogue {
    separate_library_books(&mut languages);
    drop_known_copies(&mut languages);
    let nodes: Vec<Node> = languages
        .iter_mut()
        .flat_map(|language| std::mem::take(&mut language.nodes))
        .collect();
    let copies = languages.iter().flat_map(|language| language.aliases.iter().copied());
    let copies = copies.filter(|&(from, _)| is_open_library(from));
    let copies: Vec<(u32, u32)> = copies.collect();
    let (works, stats) = unify::unify(&nodes, &copies, &identities(&languages));
    eprint!("{}", unify::summary(&works, &stats));
    drop(nodes);
    let unified: FxHashMap<u32, u32> = works.unified_ids().into_iter().collect();
    let author_aliases: FxHashMap<u32, u32> = works.authors.iter().copied().collect();

    let mut editions = Vec::new();
    let mut keys = Vec::new();
    let mut isbns = Vec::new();
    for (index, language) in languages.iter_mut().enumerate() {
        let code = index as u8;
        language.editions.iter_mut().for_each(|edition| edition.language = code);
        isbns.extend(language.isbns.iter().map(|&(isbn, work)| (isbn, code, work)));
        let places =
            language.series.iter().map(|place| place.map(|(slot, _)| (index, slot)));
        keys.extend(places);
        editions.append(&mut language.editions);
    }
    for edition in &mut editions {
        edition.unified = *unified.get(&edition.work).unwrap_or(&edition.work);
        for credit in &mut edition.credits {
            credit.author = *author_aliases.get(&credit.author).unwrap_or(&credit.author);
        }
    }
    agree_on_years(&mut editions);
    tags::fold_rare(&mut editions);
    let groups: FxHashSet<u32> = editions.iter().map(|edition| edition.unified).collect();
    let mut known = listed_series(&languages, &unified, &groups);
    agree_on_places(&mut known);
    let series = series(&mut editions, &keys, known);
    cut_series_names(&mut editions, &series);
    let codes: Vec<usize> = languages.iter().map(|language| language.language).collect();
    Catalogue {
        release: release.to_string(),
        languages: codes
            .iter()
            .map(|&language| LANGUAGES[language].to_string())
            .collect(),
        tags: codes
            .iter()
            .enumerate()
            .map(|(index, &language)| tags(index, language, &editions))
            .collect(),
        series,
        authors: authors(&languages, &author_aliases),
        ids: ids(&languages, &unified, &groups),
        isbns,
        machine_titles: FxHashMap::default(),
        author_aliases,
        editions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language_index;
    use crate::libraries::SYNTHETIC;
    use crate::model::Credit;

    #[test]
    fn volumes_of_a_real_series_lose_its_name() {
        let series = [("Fox Runner", 3), ("Harbour Law", 2)].map(|(name, size)| {
            let volumes = (1..=size).map(|at| (at, at)).collect();
            model::Series { name: name.to_string(), volumes }
        });
        let title = |title: &str, number| {
            let mut editions = [Edition {
                title: title.to_string(),
                series: Some((number, 1)),
                ..Edition::default()
            }];
            cut_series_names(&mut editions, &series);
            editions[0].title.clone()
        };
        assert_eq!(title("Fox Runner - Der Ruf des Falken", 0), "Der Ruf des Falken");
        assert_eq!(title("Fox Runner : die Flucht", 0), "Die Flucht");
        assert_eq!(title("Harbour Law: At Sea", 1), "Harbour Law: At Sea");
    }

    fn language(code: &str, works: &[(u32, &str)]) -> Language {
        let language = language_index(code);
        let editions = works.iter().map(|&(work, title)| Edition {
            work,
            unified: work,
            title: title.to_string(),
            ..Edition::default()
        });
        let nodes = works.iter().map(|&(work, title)| Node {
            language,
            work,
            titles: unify::title_keys(title, ""),
            ..Node::default()
        });
        Language {
            language,
            editions: editions.collect(),
            series: vec![None; works.len()],
            listed: Vec::new(),
            nodes: nodes.collect(),
            people: Vec::new(),
            aliases: Vec::new(),
            births: Vec::new(),
            isbns: works.iter().map(|&(work, _)| (work + 100, work)).collect(),
        }
    }

    #[test]
    fn accolades_weigh_nothing_for_similar_books() {
        let acclaimed = tags::tag("acclaimed");
        let editions: Vec<Edition> = [vec![acclaimed, tags::tag("fantasy")], vec![]]
            .into_iter()
            .map(|tags| Edition { tags, ..Edition::default() })
            .collect();
        let weighed = super::tags(0, 0, &editions);
        assert_eq!(weighed[usize::from(acclaimed)].weight, 0.0);
        assert!(weighed[usize::from(tags::tag("fantasy"))].weight > 0.0);
    }

    #[test]
    fn a_volume_most_languages_count_differently_moves() {
        let listed = |volumes: &[(u32, u32)]| Listed {
            name: "Lantern".to_string(),
            volumes: volumes.iter().copied().collect(),
        };
        let usual = [(1, 11), (2, 12), (3, 13)];
        let mut known = FxHashMap::default();
        known.insert((0, 0), listed(&usual));
        known.insert((1, 0), listed(&usual));
        known.insert((2, 0), listed(&[(2, 12), (3, 13), (6, 11)]));
        known.insert((3, 0), listed(&[(3, 13), (6, 11)]));
        agree_on_places(&mut known);
        assert!(known[&(2, 0)].volumes.iter().map(|(&at, &group)| (at, group)).eq(usual));
        assert_eq!(known[&(3, 0)].volumes[&6], 11);
        assert_eq!(known[&(0, 0)].volumes[&1], 11);
    }

    #[test]
    fn an_author_keeps_the_years_of_the_own_record() {
        let mut english = language("en", &[(5, "The Glass Orchard")]);
        english.births = vec![(3, 1478), (4, 1610)];
        let person = |number, died| Person { number, died, ..Person::default() };
        english.people = vec![person(4, 1685), person(3, 1535)];
        let authors = authors(&[english], &FxHashMap::from_iter([(4, 3)]));
        assert_eq!((authors[&3].born, authors[&3].died), (1478, 1535));
    }

    #[test]
    fn a_book_has_one_year_in_every_language() {
        assert_eq!(agreed_year(&[1998, 1998, 2000, 1998, 0]), 1998);
        assert_eq!(agreed_year(&[1957, 1975, 1975, 1975]), 1975);
        assert_eq!(agreed_year(&[1910, 1899]), 1899);
        assert_eq!(agreed_year(&[0, 0]), 0);
    }

    #[test]
    fn a_volume_listed_apart_joins_the_series_of_its_author() {
        let joined = |authors: [u32; 3]| {
            let mut editions: Vec<Edition> = (1..)
                .zip(authors)
                .map(|(work, author)| Edition {
                    work,
                    unified: work,
                    credits: vec![Credit { author, name: String::new() }],
                    ..Edition::default()
                })
                .collect();
            let listed = |volumes: &[(u32, u32)]| Listed {
                name: "Lantern".to_string(),
                volumes: volumes.iter().copied().collect(),
            };
            let mut known = FxHashMap::default();
            known.insert((0, 0), listed(&[(1, 1), (3, 2)]));
            known.insert((0, 1), listed(&[(2, 3)]));
            let keys = [Some((0, 0)), Some((0, 0)), Some((0, 1))];
            series(&mut editions, &keys, known).swap_remove(0).volumes
        };
        assert_eq!(joined([5, 5, 5]), [(1, 1), (2, 3), (3, 2)]);
        assert_eq!(joined([5, 5, 6]), [(1, 1), (3, 2)]);
    }

    #[test]
    fn the_book_most_languages_have_at_a_place_keeps_it() {
        let lists: [&[(u32, u32)]; 3] = [&[(1, 7), (1, 5), (2, 6)], &[(1, 5)], &[(1, 5)]];
        let languages = lists.map(|volumes| Language {
            listed: vec![("Moon".to_string(), volumes.to_vec())],
            ..language("en", &[])
        });
        let groups = FxHashSet::from_iter([5, 6, 7]);
        let known = listed_series(&languages, &FxHashMap::default(), &groups);
        assert_eq!(known[&(0, 0)].volumes, Volumes::from([(1, 5), (2, 6)]));
    }

    #[test]
    fn a_number_of_a_publisher_is_no_place_in_a_series() {
        let listed = |name: &str, volumes: &[(u32, u32)]| Listed {
            name: name.to_string(),
            volumes: volumes.iter().copied().collect(),
        };
        let edition = |(language, work)| Edition {
            language,
            work,
            unified: work,
            ..Edition::default()
        };
        let places = |foreign: &[(u32, u32)]| {
            let known = FxHashMap::from_iter([
                ((0, 0), listed("Lantern", &[(1, 1), (2, 2), (3, 3)])),
                ((1, 0), listed("Laterne", foreign)),
            ]);
            let works = [(0, 1), (0, 2), (0, 3), (0, 4), (1, 1), (1, 4)];
            let mut editions: Vec<Edition> = works.map(edition).into();
            let [own, other] = [Some((0, 0)), Some((1, 0))];
            let keys = [own, own, own, None, other, other];
            series(&mut editions, &keys, known);
            editions[3].series.map(|(_, position)| position)
        };
        assert_eq!(places(&[(1, 1), (4, 4)]), Some(4));
        assert_eq!(places(&[(1, 1), (9, 4)]), None);
        assert_eq!(places(&[(1, 1), (2, 4)]), None);
        assert_eq!(places(&[(1, 4), (2, 1)]), None);
    }

    #[test]
    fn volumes_of_one_series_share_its_longest_list() {
        let mut editions: Vec<Edition> = (1..=3)
            .map(|work| Edition { work, unified: work, ..Edition::default() })
            .collect();
        let listed = |volumes: &[(u32, u32)]| Listed {
            name: "Lantern".to_string(),
            volumes: volumes.iter().copied().collect(),
        };
        let known = FxHashMap::from_iter([
            ((0, 0), listed(&[(1, 1), (2, 2), (3, 3)])),
            ((0, 1), listed(&[(1, 3), (2, 2)])),
        ]);
        let keys = [Some((0, 0)), Some((0, 1)), Some((0, 0))];
        let series = series(&mut editions, &keys, known);
        assert_eq!(series.len(), 1);
        let places = editions.iter().map(|edition| edition.series);
        assert_eq!(places.collect::<Vec<_>>(), [(0, 1), (0, 2), (0, 3)].map(Some));
    }

    #[test]
    fn a_copy_found_in_one_language_leaves_the_others() {
        let mut german = language("de", &[(5, "Mondgarten")]);
        german.aliases = vec![(6, 5)];
        let french =
            language("fr", &[(5, "Jardin de lune"), (6, "Le jardin de la lune")]);
        let polish = language("pl", &[(6, "Ogród")]);
        let dutch = language("nl", &[(5, "Maantuin"), (6, "De dochters")]);
        let catalogue = combine(vec![german, french, polish, dutch], "test");

        let works =
            catalogue.editions.iter().map(|edition| (edition.language, edition.work));
        assert_eq!(works.collect::<Vec<_>>(), [(0, 5), (1, 5), (2, 6), (3, 5), (3, 6)]);
        assert!(catalogue.isbns.contains(&(106, 1, 5)));
    }

    #[test]
    fn library_books_of_two_languages_with_one_id_stay_apart() {
        let shared = SYNTHETIC + 5;
        let mut italian = language("it", &[(7, "Il giardino segreto")]);
        italian.aliases = vec![(shared, 7)];
        let english = language("en", &[(shared, "Biofuels")]);
        let mut greek = language("el", &[(shared, "Ξένοι")]);
        greek.listed = vec![("Ξένοι".to_string(), vec![(1, shared)])];
        let catalogue = combine(vec![italian, english, greek], "test");

        let books = catalogue.editions.iter().map(|edition| edition.unified);
        let books: Vec<u32> = books.collect();
        assert_eq!(books[..2], [7, shared]);
        assert!(books[2] != shared && !is_open_library(books[2]));
        assert!(!catalogue.ids.contains_key(&shared));
        assert_eq!(catalogue.isbns[2].2, books[2]);
    }

    #[test]
    fn languages_are_linked_into_one_catalogue() {
        let mut english = language("en", &[(5, "Moon Garden"), (6, "Moon Harbour")]);
        english.listed = vec![("Moon".to_string(), vec![(1, 5), (2, 6)])];
        english.series = vec![Some((0, 1)), Some((0, 2))];
        let german = language("de", &[(5, "Mondgarten")]);
        let catalogue = combine(vec![english, german], "test");

        assert_eq!(catalogue.languages, ["en", "de"]);
        let languages = catalogue.editions.iter().map(|edition| edition.language);
        assert_eq!(languages.collect::<Vec<_>>(), [0, 0, 1]);
        assert_eq!(catalogue.series.len(), 1);
        assert_eq!(catalogue.series[0].volumes, [(1, 5), (2, 6)]);
        let places = catalogue.editions.iter().map(|edition| edition.series);
        assert_eq!(places.collect::<Vec<_>>(), [Some((0, 1)), Some((0, 2)), None]);
        assert!(catalogue.isbns.contains(&(105, 1, 5)));
        assert_eq!(catalogue.tags[1].len(), tags::rules().len() + tags::themes().len());
    }
}
