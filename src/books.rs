use crate::catalog::{SOURCE_LANGUAGES, detect_language};
use crate::model::{self, Author, Catalogue, Edition, Tag};
use crate::sidecar::Person;
use crate::unify::{self, Node};
use crate::{LANGUAGES, tags};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cmp::Reverse;
use std::collections::BTreeMap;

const FORM_WEIGHT: f64 = 0.25;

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

struct Listed {
    name: String,
    volumes: Volumes,
}

struct Books<'a> {
    editions: &'a [Edition],
    keys: &'a [Option<SeriesKey>],
    members: FxHashMap<u32, Vec<usize>>,
    known: FxHashMap<SeriesKey, Listed>,
}

fn is_gapless(volumes: &Volumes) -> bool {
    volumes.keys().copied().eq(1..=volumes.len() as u32)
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
        let &(first, main) = sources.first()?;
        let mut volumes = main.volumes.clone();
        let agreeing: Vec<&Volumes> = sources[1..]
            .iter()
            .map(|(_, series)| &series.volumes)
            .filter(|theirs| agrees(&volumes, theirs))
            .collect();
        let last = |found: &Volumes| found.keys().next_back().copied().unwrap_or(0);
        let complete = agreeing.iter().filter(|theirs| is_gapless(theirs));
        let end = complete.map(|theirs| last(theirs)).fold(last(&volumes), u32::max);
        for theirs in agreeing {
            let open = is_gapless(theirs);
            for (&at, &group) in theirs.iter().filter(|(at, _)| open || **at <= end) {
                volumes.entry(at).or_insert(group);
            }
        }
        let name = match self.editions[first].language == own.language {
            true => main.name.clone(),
            false => self.local_name(own.language, &volumes)?,
        };
        let position = volumes.iter().find(|(_, group)| **group == own.unified);
        let position = position.map_or(0, |(&at, _)| at);
        Some((Listed { name, volumes }, position))
    }

    /// The name most volumes give the series in `language`.
    fn local_name(&self, language: u8, volumes: &Volumes) -> Option<String> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        let members = volumes.values().filter_map(|group| self.members.get(group));
        for &member in members.flatten() {
            let Some(key) = self.keys[member] else { continue };
            if self.editions[member].language == language {
                *counts.entry(&self.known[&key].name).or_default() += 1;
            }
        }
        let most = counts.into_iter().max_by_key(|&(name, count)| (count, Reverse(name)));
        most.map(|(name, _)| name.to_string())
    }
}

fn series(
    editions: &mut [Edition],
    keys: &[Option<SeriesKey>],
    known: FxHashMap<SeriesKey, Listed>,
) -> Vec<model::Series> {
    let mut members: FxHashMap<u32, Vec<usize>> = FxHashMap::default();
    for (number, edition) in editions.iter().enumerate() {
        members.entry(edition.unified).or_default().push(number);
    }
    let books = Books { editions, keys, members, known };
    let found: Vec<Option<(Listed, u32)>> =
        (0..editions.len()).into_par_iter().map(|number| books.resolve(number)).collect();

    let mut listed = Vec::new();
    let mut numbered: FxHashMap<(String, Vec<(u32, u32)>), u32> = FxHashMap::default();
    for (edition, found) in editions.iter_mut().zip(found) {
        let Some((series, position)) = found else { continue };
        let volumes: Vec<(u32, u32)> = series.volumes.into_iter().collect();
        let next = listed.len() as u32;
        let key = (series.name.clone(), volumes.clone());
        let number = *numbered.entry(key).or_insert(next);
        if number == next {
            listed.push(model::Series { name: series.name, volumes });
        }
        edition.series = Some((number, position));
    }
    listed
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
    weighed.collect()
}

fn merged(records: Vec<Person>) -> Person {
    let mut person = Person::default();
    for found in records {
        person.died = person.died.max(found.died);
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
            author.born = author.born.max(born);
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

fn ids(
    languages: &[Language],
    unified: &FxHashMap<u32, u32>,
    groups: &FxHashSet<u32>,
) -> FxHashMap<u32, u32> {
    let mut ids = unified.clone();
    let aliases = languages.iter().flat_map(|language| &language.aliases);
    for &(old, work) in aliases {
        let group = *unified.get(&work).unwrap_or(&work);
        if groups.contains(&group) {
            ids.entry(old).or_insert(group);
        }
    }
    ids.retain(|id, group| id != group && groups.contains(group));
    ids
}

/// Volumes of every series a language lists, by position and unified id.
fn listed_series(
    languages: &[Language],
    unified: &FxHashMap<u32, u32>,
    groups: &FxHashSet<u32>,
) -> FxHashMap<SeriesKey, Listed> {
    let mut known = FxHashMap::default();
    for (index, language) in languages.iter().enumerate() {
        for (slot, (name, members)) in language.listed.iter().enumerate() {
            let mut volumes = Volumes::new();
            for &(position, work) in members {
                let group = *unified.get(&work).unwrap_or(&work);
                if groups.contains(&group) {
                    volumes.entry(position).or_insert(group);
                }
            }
            known.insert((index, slot), Listed { name: name.clone(), volumes });
        }
    }
    known
}

/// Links the books of every language into one catalogue.
pub fn combine(mut languages: Vec<Language>, release: &str) -> Catalogue {
    let nodes: Vec<Node> = languages
        .iter_mut()
        .flat_map(|language| std::mem::take(&mut language.nodes))
        .collect();
    let (works, stats) = unify::unify(&nodes);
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
    tags::fold_rare(&mut editions);
    let groups: FxHashSet<u32> = editions.iter().map(|edition| edition.unified).collect();
    let known = listed_series(&languages, &unified, &groups);
    let series = series(&mut editions, &keys, known);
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
        assert_eq!(catalogue.tags[1].len(), tags::rules().len());
    }
}
