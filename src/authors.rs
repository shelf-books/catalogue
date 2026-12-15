use crate::libraries::{is_open_library, name_key};
use crate::model::{Author, Catalogue};
use rustc_hash::{FxHashMap, FxHashSet};

const YEAR_SLACK: u32 = 1;
const MIN_NAME_WORDS: usize = 2;

/// Joins the authors that libraries numbered on their own into the one Open Library
/// author of the same name, or library authors of one name into the smallest number.
/// Returns how many numbers were joined.
pub fn merge(catalogue: &mut Catalogue) -> usize {
    let joined = joins(catalogue);
    let target = |number: u32| joined.get(&number).copied().unwrap_or(number);
    for edition in &mut catalogue.editions {
        for credit in &mut edition.credits {
            credit.author = target(credit.author);
        }
    }
    for (&from, &to) in &joined {
        if let Some(author) = catalogue.authors.remove(&from) {
            let kept = catalogue.authors.entry(to).or_default();
            absorb(kept, author);
        }
        catalogue.author_aliases.insert(from, to);
    }
    for number in catalogue.author_aliases.values_mut() {
        *number = target(*number);
    }
    joined.len()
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

    let mut joined: FxHashMap<u32, u32> = FxHashMap::default();
    for numbers in groups {
        let mut open = numbers.iter().copied().filter(|&number| is_open_library(number));
        let canonical = match (open.next(), open.next()) {
            (Some(only), None) => only,
            (None, _) => numbers[0],
            _ => continue,
        };
        let canonical = root(&joined, canonical);
        for number in numbers {
            let fits = !is_open_library(number)
                && !joined.contains_key(&number)
                && number != canonical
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
fn keys(name: &str) -> Vec<String> {
    let mut keys = vec![name_key(name)];
    let inner = name.strip_suffix(')').and_then(|rest| rest.rsplit_once('('));
    if let Some((outer, inner)) = inner {
        keys.extend([name_key(outer), name_key(inner)]);
    }
    keys.retain(|key| key.split(' ').count() >= MIN_NAME_WORDS);
    keys.dedup();
    keys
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
    let identifiers = |author: &Author| {
        let person = author.person.as_ref();
        person.map_or_else(Vec::new, |person| person.identifiers.clone())
    };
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
        assert_eq!(merge(&mut catalogue), 2);
        let credited: Vec<u32> =
            catalogue.editions.iter().map(|edition| edition.credits[0].author).collect();
        assert_eq!(credited, [OPEN; 3]);
        assert_eq!(catalogue.author_aliases[&LIBRARY], OPEN);
        let identifiers = &catalogue.authors[&OPEN].person.as_ref().unwrap().identifiers;
        assert_eq!(identifiers, &["wikidata:Q1", "gnd:7"]);
        assert!(!catalogue.authors.contains_key(&OTHER_LIBRARY));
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
