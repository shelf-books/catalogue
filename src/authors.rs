// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::catalog::{is_mostly_japanese, is_mostly_latin, tokenize};
use crate::libraries::{is_open_library, name_key};
use crate::model::{Author, Catalogue};
use rustc_hash::{FxHashMap, FxHashSet};

const YEAR_SLACK: u32 = 1;
const MIN_WRITER_AGE: u32 = 10;
const MIN_NAME_WORDS: usize = 2;
const MIN_TYPO_LETTERS: usize = 6;
/// Unspaced names as long as `東野圭吾`: shorter ones are often shared.
const MIN_UNSPACED_LETTERS: usize = 4;

/// Joins the authors that libraries numbered on their own into the one Open Library
/// author of the same name, or library authors of one name into the smallest number.
/// Returns how many numbers were joined.
pub fn merge(catalogue: &mut Catalogue) -> usize {
    let joined = joins(catalogue);
    join(catalogue, &joined);
    let varied = variants(catalogue);
    join(catalogue, &varied);
    let is_impossible = |author: &Author| author.died < author.born + MIN_WRITER_AGE;
    for author in catalogue.authors.values_mut().filter(|author| is_impossible(author)) {
        author.died = 0;
    }
    joined.len() + varied.len()
}

fn join(catalogue: &mut Catalogue, joined: &FxHashMap<u32, u32>) {
    let target = |number: u32| joined.get(&number).copied().unwrap_or(number);
    for edition in &mut catalogue.editions {
        for credit in &mut edition.credits {
            credit.author = target(credit.author);
        }
        let mut seen = FxHashSet::default();
        edition.credits.retain(|credit| seen.insert(credit.author));
    }
    for (&from, &to) in joined {
        if let Some(author) = catalogue.authors.remove(&from) {
            let kept = catalogue.authors.entry(to).or_default();
            absorb(kept, author);
        }
        catalogue.author_aliases.insert(from, to);
    }
    for number in catalogue.author_aliases.values_mut() {
        *number = target(*number);
    }
}

/// Spellings Open Library keeps as authors of their own, `G. Vell`, `Vell` or `Mara Vel`,
/// joined into the better known author they share an edition with.
fn variants(catalogue: &Catalogue) -> FxHashMap<u32, u32> {
    let credits = catalogue.editions.iter().flat_map(|edition| &edition.credits);
    let mut editions: FxHashMap<u32, usize> = FxHashMap::default();
    credits.for_each(|credit| *editions.entry(credit.author).or_default() += 1);
    let mut fuller: FxHashMap<u32, FxHashSet<u32>> = FxHashMap::default();
    for edition in &catalogue.editions {
        let credits = &edition.credits;
        let pairs = credits
            .iter()
            .flat_map(|short| credits.iter().map(move |full| (short, full)));
        let varied = pairs.filter(|(short, full)| {
            editions[&full.author] > editions[&short.author]
                && is_variant(&short.name, &full.name)
        });
        for (short, full) in varied {
            fuller.entry(short.author).or_default().insert(full.author);
        }
    }
    let mut joined: FxHashMap<u32, u32> = fuller
        .into_iter()
        .filter(|(_, authors)| authors.len() == 1)
        .filter_map(|(short, authors)| Some((short, authors.into_iter().next()?)))
        .filter(|(short, full)| {
            agree(catalogue.authors.get(short), catalogue.authors.get(full))
        })
        .collect();
    let numbers: Vec<u32> = joined.keys().copied().collect();
    for number in numbers {
        let top = root(&joined, number);
        joined.insert(number, top);
    }
    joined
}

fn is_variant(short: &str, full: &str) -> bool {
    let (short, full) = (tokenize(short), tokenize(full));
    let (Some(surname), Some(last)) = (short.last(), full.last()) else {
        return false;
    };
    if short == full || full.len() < MIN_NAME_WORDS {
        return false;
    }
    if short.len() == 1 {
        return surname == last;
    }
    if short.len() != full.len() {
        return false;
    }
    if surname != last {
        return short[..short.len() - 1] == full[..full.len() - 1]
            && is_typo(surname, last);
    }
    let initial = |(word, whole): (&String, &String)| {
        word == whole || word.chars().count() == 1 && whole.starts_with(word.as_str())
    };
    short.iter().zip(&full).all(initial)
}

/// Whether `short` is `long` with one letter missing.
fn is_typo(short: &str, long: &str) -> bool {
    let letters: Vec<char> = long.chars().collect();
    let dropped = |at: usize| {
        let kept = letters.iter().enumerate().filter(|&(index, _)| index != at);
        kept.map(|(_, letter)| letter).collect::<String>() == short
    };
    letters.len() >= MIN_TYPO_LETTERS
        && letters.len() == short.chars().count() + 1
        && (0..letters.len()).any(dropped)
}

fn joins(catalogue: &Catalogue) -> FxHashMap<u32, u32> {
    let mut named: FxHashMap<String, FxHashSet<u32>> = FxHashMap::default();
    let credits = catalogue.editions.iter().flat_map(|edition| &edition.credits);
    for credit in credits {
        for key in keys(&credit.name) {
            named.entry(key).or_default().insert(credit.author);
        }
    }
    let mut groups: Vec<Vec<u32>> = named
        .into_values()
        .filter(|numbers| numbers.len() > 1)
        .map(|numbers| {
            let mut numbers: Vec<u32> = numbers.into_iter().collect();
            numbers.sort_unstable();
            numbers
        })
        .collect();
    groups.sort_unstable();
    let mut earliest: FxHashMap<u32, u32> = FxHashMap::default();
    for edition in catalogue.editions.iter().filter(|edition| edition.year > 0) {
        for credit in &edition.credits {
            let year = earliest.entry(credit.author).or_insert(u32::MAX);
            *year = u32::from(edition.year).min(*year);
        }
    }

    let mut joined: FxHashMap<u32, u32> = FxHashMap::default();
    for numbers in groups {
        let mut open: Vec<u32> = Vec::new();
        for &number in numbers.iter().filter(|&&number| is_open_library(number)) {
            let number = root(&joined, number);
            let author = catalogue.authors.get(&number);
            let is_known = |known: &&u32| {
                **known == number || is_one_person(catalogue.authors.get(known), author)
            };
            match open.iter().find(is_known) {
                Some(&known) if known == number => {}
                Some(&known) => _ = joined.insert(number, known),
                None => open.push(number),
            }
        }
        let canonical = match open[..] {
            [only] => only,
            [] => numbers[0],
            _ => continue,
        };
        let canonical = root(&joined, canonical);
        let is_grown = |canonical: u32, number: u32| {
            let born = catalogue.authors.get(&canonical).map_or(0, |author| author.born);
            earliest.get(&number).is_none_or(|&year| year >= born + MIN_WRITER_AGE)
        };
        for number in numbers {
            let fits = !is_open_library(number)
                && !joined.contains_key(&number)
                && number != canonical
                && is_grown(canonical, number)
                && agree(
                    catalogue.authors.get(&number),
                    catalogue.authors.get(&canonical),
                );
            if fits {
                joined.insert(number, canonical);
            }
        }
    }
    let numbers: Vec<u32> = joined.keys().copied().collect();
    for number in numbers {
        let top = root(&joined, number);
        joined.insert(number, top);
    }
    joined
}

fn root(joined: &FxHashMap<u32, u32>, mut number: u32) -> u32 {
    while let Some(&next) = joined.get(&number) {
        number = next;
    }
    number
}

/// The name, and for `阿嘉莎.克莉絲蒂(Agatha Christie)` both of its spellings.
/// `髙` and `﨑` are variants of `高` and `崎` that only some libraries write.
fn keys(name: &str) -> Vec<String> {
    let name = &name.replace('髙', "高").replace('﨑', "崎");
    let mut keys = vec![name_key(name)];
    let inner = name.strip_suffix(')').and_then(|rest| rest.rsplit_once('('));
    if let Some((outer, inner)) = inner {
        keys.extend([name_key(outer), name_key(inner)]);
    }
    keys.retain(|key| key.split(' ').count() >= MIN_NAME_WORDS || is_unspaced_name(key));
    keys.dedup();
    keys
}

fn is_unspaced_name(key: &str) -> bool {
    let is_east_asian = is_mostly_japanese(key) && !is_mostly_latin(key);
    is_east_asian && key.chars().count() >= MIN_UNSPACED_LETTERS
}

/// Whether two Open Library authors of one name are the same: they share an authority id,
/// or their year of birth and nothing contradicts it.
fn is_one_person(left: Option<&Author>, right: Option<&Author>) -> bool {
    let (Some(one), Some(other)) = (left, right) else {
        return false;
    };
    let others = identifiers(other);
    let is_shared = identifiers(one).iter().any(|identifier| others.contains(identifier));
    is_shared || one.born > 0 && one.born == other.born && agree(left, right)
}

fn identifiers(author: &Author) -> &[String] {
    author.person.as_ref().map_or(&[], |person| &person.identifiers)
}

fn agree(left: Option<&Author>, right: Option<&Author>) -> bool {
    let (Some(left), Some(right)) = (left, right) else {
        return true;
    };
    let close = |one: u32, other: u32| {
        one == 0 || other == 0 || one.abs_diff(other) <= YEAR_SLACK
    };
    close(left.born, right.born)
        && close(left.died, right.died)
        && !authorities_differ(left, right)
}

fn authorities_differ(left: &Author, right: &Author) -> bool {
    let (left, right) = (identifiers(left), identifiers(right));
    let scheme =
        |identifier: &String| identifier.split(':').next().unwrap_or("").to_string();
    left.iter().any(|identifier| {
        right.iter().any(|other| scheme(other) == scheme(identifier))
            && !right.contains(identifier)
    })
}

fn absorb(kept: &mut Author, merged: Author) {
    if kept.born == 0 {
        kept.born = merged.born;
    }
    if kept.died == 0 {
        kept.died = merged.died;
    }
    let Some(person) = merged.person else {
        return;
    };
    match &mut kept.person {
        None => kept.person = Some(person),
        Some(known) => {
            for identifier in person.identifiers {
                if !known.identifiers.contains(&identifier) {
                    known.identifiers.push(identifier);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Credit, Edition, Person};

    #[test]
    fn unspaced_names_are_keys_when_long_enough() {
        assert_eq!(keys("東野圭吾").len(), 1);
        assert_eq!(keys("髙橋ヒロシ"), keys("高橋ヒロシ"));
        assert!(keys("余華").is_empty());
        assert!(keys("Homer").is_empty());
    }

    const OPEN: u32 = 4_021;
    const LIBRARY: u32 = 671_088_674;
    const OTHER_LIBRARY: u32 = 1_012_994_793;

    fn edition(work: u32, credits: &[(u32, &str)]) -> Edition {
        let credits =
            credits.iter().map(|&(author, name)| Credit { author, name: name.into() });
        Edition { work, credits: credits.collect(), ..Edition::default() }
    }

    fn known(born: u32, identifiers: &[&str]) -> Author {
        let identifiers = identifiers.iter().map(|id| id.to_string()).collect();
        Author {
            born,
            person: Some(Person { identifiers, ..Person::default() }),
            ..Author::default()
        }
    }

    #[test]
    fn library_numbers_join_the_open_library_author() {
        let mut catalogue = Catalogue {
            editions: vec![
                edition(1, &[(OPEN, "Mara Vell")]),
                edition(2, &[(LIBRARY, "瑪拉.維爾(Mara Vell)")]),
                edition(3, &[(OTHER_LIBRARY, "Mara Vell")]),
            ],
            ..Catalogue::default()
        };
        catalogue.authors.insert(OPEN, known(1950, &["wikidata:Q1"]));
        catalogue.authors.insert(OTHER_LIBRARY, known(0, &["gnd:7"]));
        catalogue.authors.get_mut(&OPEN).unwrap().died = 1950;
        assert_eq!(merge(&mut catalogue), 2);
        assert_eq!(catalogue.authors[&OPEN].died, 0);
        let credited: Vec<u32> =
            catalogue.editions.iter().map(|edition| edition.credits[0].author).collect();
        assert_eq!(credited, [OPEN; 3]);
        assert_eq!(catalogue.author_aliases[&LIBRARY], OPEN);
        let identifiers = &catalogue.authors[&OPEN].person.as_ref().unwrap().identifiers;
        assert_eq!(identifiers, &["wikidata:Q1", "gnd:7"]);
        assert!(!catalogue.authors.contains_key(&OTHER_LIBRARY));
    }

    #[test]
    fn spellings_sharing_an_edition_join_the_known_author() {
        let full = (OPEN, "Mara Vellington");
        let mut editions: Vec<Edition> =
            (1..5).map(|work| edition(work, &[full])).collect();
        editions.extend([
            edition(
                10,
                &[full, (OPEN + 1, "M. Vellington"), (OPEN + 2, "Mara Velington")],
            ),
            edition(11, &[(OPEN + 1, "M. Vellington")]),
            edition(12, &[full, (OPEN + 3, "Vellington")]),
            edition(
                13,
                &[full, (OPEN + 4, "Ilse Vellington"), (OPEN + 5, "K. Vellington")],
            ),
            edition(
                14,
                &[
                    (OPEN + 6, "Vellington"),
                    (OPEN + 7, "Tom Vellington"),
                    (OPEN + 8, "Ann Vellington"),
                ],
            ),
            edition(15, &[(OPEN + 7, "Tom Vellington")]),
            edition(16, &[(OPEN + 8, "Ann Vellington")]),
        ]);
        let mut catalogue = Catalogue { editions, ..Catalogue::default() };
        assert_eq!(merge(&mut catalogue), 3);
        let credited = |work: u32| {
            let edition = catalogue.editions.iter().find(|edition| edition.work == work);
            edition
                .unwrap()
                .credits
                .iter()
                .map(|credit| credit.author)
                .collect::<Vec<_>>()
        };
        assert_eq!(credited(10), [OPEN]);
        assert_eq!(credited(11), [OPEN]);
        assert_eq!(credited(12), [OPEN]);
        assert_eq!(credited(13), [OPEN, OPEN + 4, OPEN + 5]);
        assert_eq!(credited(14), [OPEN + 6, OPEN + 7, OPEN + 8]);
        assert_eq!(catalogue.author_aliases[&(OPEN + 2)], OPEN);
    }

    #[test]
    fn one_person_kept_twice_by_open_library_is_joined() {
        let merged = |first: Author, second: Author| {
            let mut catalogue = Catalogue {
                editions: vec![
                    edition(1, &[(OPEN, "Mara Vell")]),
                    edition(2, &[(OPEN + 1, "Mara Vell")]),
                    edition(3, &[(LIBRARY, "Mara Vell")]),
                ],
                ..Catalogue::default()
            };
            catalogue.authors.extend([(OPEN, first), (OPEN + 1, second)]);
            merge(&mut catalogue)
        };
        assert_eq!(merged(known(1950, &["gnd:1"]), known(1950, &[])), 2);
        assert_eq!(merged(known(0, &["gnd:1"]), known(1950, &["gnd:1", "lc:2"])), 2);
        assert_eq!(merged(known(1950, &["gnd:1"]), known(1950, &["gnd:2"])), 0);
        assert_eq!(merged(known(1950, &[]), known(1951, &[])), 0);
        assert_eq!(merged(known(0, &[]), known(0, &[])), 0);
    }

    #[test]
    fn books_printed_before_an_author_was_born_are_by_a_namesake() {
        let mut old = edition(2, &[(LIBRARY, "Mara Vell")]);
        old.year = 1883;
        let editions = vec![edition(1, &[(OPEN, "Mara Vell")]), old];
        let mut catalogue = Catalogue { editions, ..Catalogue::default() };
        catalogue.authors.insert(OPEN, known(1948, &[]));
        assert_eq!(merge(&mut catalogue), 0);
        catalogue.editions[1].year = 1983;
        assert_eq!(merge(&mut catalogue), 1);
    }

    #[test]
    fn namesakes_stay_apart() {
        let mut catalogue = Catalogue {
            editions: vec![
                edition(1, &[(OPEN, "Ilo Brand")]),
                edition(2, &[(OPEN + 1, "Ilo Brand")]),
                edition(3, &[(LIBRARY, "Ilo Brand")]),
                edition(4, &[(OTHER_LIBRARY + 5, "Edda Moor")]),
                edition(5, &[(OTHER_LIBRARY, "Edda Moor")]),
                edition(6, &[(OPEN + 2, "Katz")]),
                edition(7, &[(LIBRARY + 9, "Katz")]),
            ],
            ..Catalogue::default()
        };
        catalogue.authors.insert(OTHER_LIBRARY + 5, known(1801, &["gnd:1"]));
        catalogue.authors.insert(OTHER_LIBRARY, known(1960, &["gnd:2"]));
        assert_eq!(merge(&mut catalogue), 0);
    }
}
