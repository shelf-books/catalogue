// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::catalog::{
    Entry, is_mostly_arabic, is_mostly_cyrillic, is_mostly_devanagari, is_mostly_greek,
    is_mostly_hebrew, is_mostly_japanese, is_mostly_latin, is_mostly_telugu,
    series_family, series_key, title_key, tokenize,
};
use crate::dumps::Book;
use crate::{search, tags};
use std::collections::{BTreeMap, HashMap, HashSet};

const MIN_SERIES_MEMBERS: usize = 2;
const MAX_SERIES_MEMBERS: usize = 400;
const MIN_SERIES_NAME: usize = 4;
const MAX_SERIES_NAME: usize = 80;

const VOLUME_MARKERS: &[&str] = &[
    "no", "nos", "v", "vol", "volume", "bk", "book", "part", "pt", "band", "tome",
    "issue",
];

const SERIES_MARKERS: &[&str] =
    &["seria", "seeria", "nivel", "level", "serie", "série", "bk", "bk.", "vol", "vol."];

const GENERIC_SERIES: &[&str] = &[
    "a novel",
    "novel",
    "fiction",
    "classics",
    "the classics",
    "classic",
    "collection",
    "the collection",
    "collected works",
    "library",
    "the library",
    "series",
    "the series",
    "new edition",
    "omnibus",
    "boxed set",
    "box set",
    "anthology",
    "reader",
    "readers",
    "picture books",
    "chapter books",
    "graphic novels",
    "large print",
    "audiobook",
];

const IMPRINT_ENDINGS: [&str; 3] = ["文庫", "新書", "box set"];

const PAPERBACK_LINES: [&str; 5] =
    ["folio junior", "paperbacks", "poche", "taschenbuch", "taschenbücher"];
const PAPERBACK_SERIES: &str = "lustiges taschenbuch";

const IMPRINT_WORDS: &[&str] = &[
    "biblioteca",
    "biblioteka",
    "bibliothek",
    "bibliothèque",
    "colección",
    "coleccion",
    "coleção",
    "colecção",
    "collection",
    "collana",
];

fn roman_value(token: &str) -> Option<u32> {
    let digits: Vec<i64> = token
        .chars()
        .map(|character| match character {
            'i' => Some(1),
            'v' => Some(5),
            'x' => Some(10),
            'l' => Some(50),
            'c' => Some(100),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let total: i64 = digits
        .iter()
        .enumerate()
        .map(|(slot, &value)| {
            let subtracted = digits[slot + 1..].iter().any(|&later| later > value);
            if subtracted { -value } else { value }
        })
        .sum();
    u32::try_from(total).ok().filter(|&total| total > 0)
}

fn position_of(part: &str) -> Option<u16> {
    let tokens = tokenize(part);
    let (number, markers) = tokens.split_last()?;
    let all_markers = markers.iter().all(|token| {
        VOLUME_MARKERS.contains(&token.as_str()) || roman_value(token).is_some()
    });
    if !all_markers {
        return None;
    }
    let value = number.parse().ok().or_else(|| roman_value(number))?;
    u16::try_from(value).ok().filter(|&value| value > 0 && value < 500)
}

fn tidy(text: &str) -> &str {
    text.trim().trim_end_matches([';', ',', '.', ':']).trim()
}

fn strip_volume_suffix(name: &str) -> &str {
    match name.rfind([',', '#']) {
        Some(cut) if cut > 0 && position_of(&name[cut..]).is_some() => {
            name[..cut].trim_end()
        }
        _ => name,
    }
}

fn strip_marked_number(name: &str) -> &str {
    let tail = name.rsplit_once(' ').filter(|(_, number)| number.parse::<u16>().is_ok());
    let marked = tail.and_then(|(rest, _)| rest.rsplit_once(' '));
    match marked {
        Some((head, marker))
            if SERIES_MARKERS.contains(&marker.to_lowercase().as_str()) =>
        {
            head
        }
        _ => name,
    }
}

fn without_dashes(name: &str) -> &str {
    match name.split_once("--") {
        Some((head, tail)) if tail.trim().is_empty() || position_of(tail).is_some() => {
            head
        }
        _ => name,
    }
}

fn without_open_bracket(mut name: &str) -> &str {
    while name.matches('(').count() > name.matches(')').count() {
        name = name[..name.rfind('(').unwrap_or(0)].trim_end();
    }
    name
}

fn is_paperback_line(lowered: &str) -> bool {
    !lowered.contains(PAPERBACK_SERIES)
        && PAPERBACK_LINES.iter().any(|line| lowered.ends_with(line))
}

fn clean_series_name(raw: &str) -> Option<String> {
    let unbracketed = tidy(raw).trim_start_matches('[').trim_end_matches(']');
    let name = tidy(without_dashes(tidy(unbracketed)));
    let name = tidy(strip_marked_number(strip_volume_suffix(without_open_bracket(name))));
    let name = name.strip_suffix("-sarja").unwrap_or(name);
    let name = name.trim_end_matches('-').trim_end();
    let lowered = name.to_lowercase();
    let plain = (MIN_SERIES_NAME..=MAX_SERIES_NAME).contains(&name.len())
        && [
            is_mostly_latin,
            is_mostly_japanese,
            is_mostly_cyrillic,
            is_mostly_telugu,
            is_mostly_devanagari,
            is_mostly_greek,
            is_mostly_arabic,
            is_mostly_hebrew,
        ]
        .iter()
        .any(|script| script(name))
        && name.chars().any(char::is_alphabetic)
        && position_of(name).is_none()
        && !name.contains(" / ")
        && !lowered.contains("bestseller")
        && !GENERIC_SERIES.contains(&lowered.as_str())
        && !is_paperback_line(&lowered)
        && !IMPRINT_ENDINGS.iter().any(|ending| lowered.ends_with(ending))
        && !lowered.split(' ').next().is_some_and(|word| IMPRINT_WORDS.contains(&word));
    plain.then(|| name.to_string())
}

/// A name ending in a bracketed volume, like `Moon (Band 2)`, and that volume.
fn bracketed_volume(name: &str) -> Option<(&str, u16)> {
    let (head, volume) = name.strip_suffix(')')?.rsplit_once('(')?;
    Some((head.trim_end(), position_of(volume)?))
}

/// All series of a list like `Harbour crime, no. 12, Mara Vell mysteries, v. 3`.
pub fn all_series(parts: &[&str]) -> Vec<(String, u16)> {
    let is_name = |part: &&str| clean_series_name(part).is_some();
    let starts = (0..parts.len()).filter(|&at| is_name(&parts[at]));
    let mut found: Vec<(String, u16)> = Vec::new();
    for start in starts {
        let numbers = parts[start + 1..].iter().take_while(|part| !is_name(part)).count();
        let Some(series) = parse_series(&parts[start..=start + numbers]) else {
            continue;
        };
        if !found.iter().any(|(name, _)| series_family(name) == series_family(&series.0))
        {
            found.push(series);
        }
    }
    found
}

pub fn parse_series(parts: &[&str]) -> Option<(String, u16)> {
    let first = tidy(parts.first()?);
    if let Some((head, position)) = bracketed_volume(first) {
        return Some((clean_series_name(head)?, position));
    }
    let name = clean_series_name(first)?;
    let end = first.find(&name).map_or(first.len(), |at| at + name.len());
    let tail = first[end..].trim_start_matches([',', ']', '#', ' ']);
    let later = parts[1..].iter().find_map(|part| position_of(part));
    Some((name, later.or_else(|| position_of(tail)).unwrap_or(0)))
}
pub struct Series {
    pub name: String,
    pub members: Vec<u32>,
}

pub struct Chosen<'a> {
    pub entry: &'a Entry,
    pub book: &'a Book,
    pub volume: u16,
    pub series: Option<(usize, u16)>,
}

pub struct Selection<'a> {
    pub chosen: Vec<Chosen<'a>>,
    pub series: Vec<Series>,
}

pub fn select<'a>(entries: &'a [Entry], books: &'a [Book]) -> Selection<'a> {
    let mut chosen: Vec<Chosen> = entries
        .iter()
        .map(|entry| Chosen {
            entry,
            book: &books[entry.book],
            volume: entry.series_position,
            series: None,
        })
        .collect();
    let series = group_series(&mut chosen);
    Selection { chosen, series }
}

fn dominant_author(chosen: &[Chosen], members: &[usize]) -> Option<u32> {
    let mut authors: Vec<u32> = members
        .iter()
        .filter_map(|&index| chosen[index].book.authors.first().copied())
        .collect();
    authors.sort_unstable();
    let largest = authors.chunk_by(|a, b| a == b).max_by_key(|same| same.len())?;
    (largest.len() * 2 > members.len()).then_some(largest[0])
}

fn reading_order(chosen: &[Chosen], mut members: Vec<usize>) -> (Vec<usize>, bool) {
    let mut positions: Vec<u16> =
        members.iter().map(|&index| chosen[index].volume).collect();
    positions.sort_unstable();
    positions.dedup();
    let numbered = positions.len() == members.len() && !positions.contains(&0);
    let volume = |index: usize| chosen[index].volume;
    let year = |index: usize| chosen[index].book.year;
    let anchor = |index: usize| {
        let earlier = members
            .iter()
            .filter(|&&other| volume(other) > 0 && year(other) <= year(index));
        earlier.map(|&other| volume(other)).max().unwrap_or(0)
    };
    let mut keyed: Vec<((u16, bool, u16), usize)> = members
        .iter()
        .map(|&index| match volume(index) {
            0 => ((anchor(index), true, year(index)), index),
            known => ((known, false, year(index)), index),
        })
        .collect();
    keyed.sort_unstable();
    members = keyed.into_iter().map(|(_, index)| index).collect();
    (members, numbered)
}

fn is_single_title(chosen: &[Chosen], members: &[usize], name: &str) -> bool {
    let key = series_key(name);
    members.iter().all(|&index| title_key(&chosen[index].entry.title, &[]) == key)
}

/// The authors of several volumes titled like their series: two manga can share a name.
fn serial_authors(chosen: &[Chosen], members: &[usize]) -> HashSet<u32> {
    let is_serial = |index: &&usize| {
        let item = &chosen[**index];
        item.volume > 0 && is_single_title(chosen, &[**index], &item.entry.series)
    };
    let serial = members.iter().filter(is_serial);
    let authors = serial.filter_map(|&index| chosen[index].book.authors.first().copied());
    let mut seen = HashSet::new();
    authors.filter(|&author| !seen.insert(author)).collect()
}

/// The books of a series by name and author. An author has a series when most books with
/// its exact name, or with any variant of it, are theirs, or volumes of theirs have it as
/// their title.
fn series_members(chosen: &[Chosen]) -> BTreeMap<(String, u32), Vec<usize>> {
    let mut members: BTreeMap<_, Vec<usize>> = BTreeMap::new();
    for name in [series_key, series_family] {
        let mut named: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, item) in chosen.iter().enumerate() {
            if !item.entry.series.is_empty() {
                named.entry(name(&item.entry.series)).or_default().push(index);
            }
        }
        for group in named.into_values() {
            let family = series_family(&chosen[group[0]].entry.series);
            let mut owners = serial_authors(chosen, &group);
            owners.extend(dominant_author(chosen, &group));
            let author = |index: usize| chosen[index].book.authors.first().copied();
            for (index, owner) in group.iter().filter_map(|&at| Some((at, author(at)?))) {
                if owners.contains(&owner) {
                    let key = (family.clone(), owner);
                    members.entry(key).or_default().push(index);
                }
            }
        }
    }
    for indexes in members.values_mut() {
        indexes.sort_unstable();
        indexes.dedup();
    }
    members
}

/// Numbers the volumes without a number between two others when they are as many as the
/// numbers missing there.
fn fill_gaps(chosen: &mut [Chosen], members: &[usize]) {
    let volumes = members.iter().copied().filter(|&index| !is_companion(&chosen[index]));
    let (ordered, _) = reading_order(chosen, volumes.collect());
    let numbered: Vec<usize> =
        (0..ordered.len()).filter(|&at| chosen[ordered[at]].volume > 0).collect();
    for ends in numbered.windows(2) {
        let [first, last] = [ends[0], ends[1]].map(|at| &chosen[ordered[at]]);
        let missing = last.volume.saturating_sub(first.volume + 1);
        let between = &ordered[ends[0] + 1..ends[1]];
        let fits = between.iter().all(|&index| {
            let year = chosen[index].book.year;
            year > 0 && (first.book.year..=last.book.year).contains(&year)
        });
        if missing as usize != between.len() || !fits {
            continue;
        }
        let start = first.volume + 1;
        for (volume, &index) in (start..).zip(between) {
            chosen[index].volume = volume;
        }
    }
}

fn group_series(chosen: &mut [Chosen]) -> Vec<Series> {
    let mut series = Vec::new();
    for kept in series_members(chosen).into_values() {
        fill_gaps(chosen, &kept);
        let mut kept = volumes_only(chosen, kept);
        let is_stated = |index: &&usize| chosen[**index].entry.series_position > 0;
        if kept.iter().filter(is_stated).count() * 2 > kept.len() {
            kept.retain(|&index| chosen[index].volume > 0);
        }
        if kept.len() < MIN_SERIES_MEMBERS {
            continue;
        }
        let (mut ordered, numbered) = reading_order(chosen, kept);
        ordered.truncate(MAX_SERIES_MEMBERS);
        let mut spellings: Vec<&str> =
            ordered.iter().map(|&index| chosen[index].entry.series.as_str()).collect();
        spellings.sort_unstable();
        let name = spellings
            .chunk_by(|a, b| a == b)
            .max_by_key(|same| same.len())
            .expect("members")[0];
        if !numbered && is_single_title(chosen, &ordered, name) {
            continue;
        }
        let members = ordered.iter().map(|&index| chosen[index].book.work).collect();
        series.push(Series { name: name.to_string(), members });
        let volumes: Vec<u16> = ordered
            .iter()
            .map(|&index| chosen[index].volume)
            .filter(|&volume| volume > 0)
            .collect();
        let distinct = volumes
            .iter()
            .all(|volume| volumes.iter().filter(|other| *other == volume).count() == 1);
        for (order, &index) in ordered.iter().enumerate() {
            let volume = chosen[index].volume;
            let known = distinct && !volumes.is_empty();
            let order = if known { volume } else { order as u16 + 1 };
            chosen[index].series = Some((series.len() - 1, order));
        }
    }
    series
}

fn is_companion(item: &Chosen) -> bool {
    let title = &item.entry.title;
    search::is_companion(&format!("{title} {}", item.book.subtitle))
        || search::is_omnibus(title)
}

fn is_play(item: &Chosen) -> bool {
    item.book.tags.contains(&tags::tag("drama"))
}

/// The members that are volumes: no companions or omnibus editions, no plays in a series
/// of other books, and of several books at one position the best known.
fn volumes_only(chosen: &[Chosen], mut members: Vec<usize>) -> Vec<usize> {
    members.retain(|&index| !is_companion(&chosen[index]));
    let plays = members.iter().filter(|&&index| is_play(&chosen[index])).count();
    if plays * 2 < members.len() {
        members.retain(|&index| !is_play(&chosen[index]));
    }
    let mut taken = HashSet::new();
    members.retain(|&index| {
        let position = chosen[index].volume;
        position == 0 || taken.insert(position)
    });
    members
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_take_only_volumes_and_one_book_per_position() {
        let drama = vec![tags::tag("drama")];
        let book = |work, year, tags: &Vec<u8>| Book {
            work,
            year,
            authors: vec![9],
            tags: tags.clone(),
            ..Book::default()
        };
        let books = [
            book(1, 1971, &vec![]),
            book(2, 1980, &vec![]),
            book(3, 1975, &vec![]),
            book(4, 1990, &vec![]),
            book(5, 1999, &drama),
            book(6, 1985, &vec![]),
        ];
        let entry = |book, title: &str, series_position| Entry {
            book,
            title: title.to_string(),
            series: "Lantern Isles".to_string(),
            series_position,
            ..Entry::default()
        };
        let entries = [
            entry(0, "The Lantern Keeper", 1),
            entry(1, "Lantern Isles, Part One", 1),
            entry(2, "The Tide Lantern", 2),
            entry(3, "The Lantern Isles Box Set", 3),
            entry(4, "The Lantern Keeper: The Play", 3),
            entry(5, "The Last Lantern", 3),
        ];
        let selection = select(&entries, &books);
        assert_eq!(selection.series.len(), 1);
        assert_eq!(selection.series[0].members, [1, 3, 6]);
        let orders: Vec<Option<u16>> = selection
            .chosen
            .iter()
            .map(|chosen| chosen.series.map(|(_, order)| order))
            .collect();
        assert_eq!(orders, [Some(1), None, Some(2), None, None, Some(3)]);
    }

    #[test]
    fn volumes_without_a_number_fill_a_gap_they_match() {
        let numbered = |years: &[(u16, u16)]| -> Vec<Option<u16>> {
            let books: Vec<Book> = (1..)
                .zip(years)
                .map(|(work, &(_, year))| Book {
                    work,
                    year,
                    authors: vec![9],
                    ..Book::default()
                })
                .collect();
            let entries: Vec<Entry> = years
                .iter()
                .enumerate()
                .map(|(book, &(series_position, _))| Entry {
                    book,
                    title: format!("Lantern {book}"),
                    series: "Lantern Isles".to_string(),
                    series_position,
                    ..Entry::default()
                })
                .collect();
            let chosen = select(&entries, &books).chosen;
            chosen.iter().map(|item| item.series.map(|(_, volume)| volume)).collect()
        };
        let known = [(1, 2001), (2, 2003), (0, 2004), (4, 2005)];
        assert_eq!(numbered(&known)[2], Some(3));
        assert_eq!(numbered(&[known.as_slice(), &[(0, 2004)]].concat())[2], None);
        assert_eq!(numbered(&[(1, 2001), (2, 2003), (0, 2009), (4, 2005)])[2], None);
        let mostly_filled = [(1, 2001), (0, 2002), (3, 2003), (0, 2004), (0, 2005)];
        assert!(numbered(&mostly_filled).iter().all(Option::is_some));
    }

    #[test]
    fn authors_keep_their_series_beside_a_similar_name() {
        let names = ["Ocean Life", "Ocean Life", "The Ocean Life series"];
        let names = [names.as_slice(), &["Ocean Life series", "Harbour"]].concat();
        let authors = [1, 1, 2, 2, 3];
        let works = [1, 2, 3, 4, 5];
        let books = works.map(|work| Book {
            work,
            authors: vec![authors[work as usize - 1]],
            ..Book::default()
        });
        let entries: Vec<Entry> = names
            .iter()
            .enumerate()
            .map(|(book, name)| Entry {
                book,
                title: format!("Title {book}"),
                series: name.to_string(),
                series_position: book as u16 % 2 + 1,
                ..Entry::default()
            })
            .collect();
        let series = select(&entries, &books).series;
        let members: Vec<&[u32]> = series.iter().map(|one| &one.members[..]).collect();
        assert_eq!(members, [[1, 2], [3, 4]]);
    }

    #[test]
    fn two_serials_can_share_a_name() {
        let volumes = [(7, 1), (7, 2), (7, 3), (8, 1), (8, 2), (9, 1)];
        let books: Vec<Book> = (1..)
            .zip(volumes)
            .map(|(work, (author, _))| Book {
                work,
                authors: vec![author],
                ..Book::default()
            })
            .collect();
        let entries: Vec<Entry> = (0..)
            .zip(volumes)
            .map(|(book, (_, series_position))| Entry {
                book,
                title: "風光る".to_string(),
                series: "風光る".to_string(),
                series_position,
                ..Entry::default()
            })
            .collect();
        let mut members: Vec<Vec<u32>> =
            select(&entries, &books).series.into_iter().map(|own| own.members).collect();
        members.sort_unstable();
        assert_eq!(members, [vec![1, 2, 3], vec![4, 5]]);
    }

    #[test]
    fn series_names_lose_catalogue_brackets() {
        assert_eq!(parse_series(&["[Vell-serien]"]), Some(("Vell-serien".into(), 0)));
        let ended = parse_series(&["[Harbour tales];", "5"]);
        assert_eq!(ended, Some(("Harbour tales".into(), 5)));
        let open = parse_series(&["[The Harbour readers. Second book"]);
        assert_eq!(open, Some(("The Harbour readers. Second book".into(), 0)));
        assert_eq!(
            parse_series(&["Grey Harbour Bk. 2"]),
            Some(("Grey Harbour".into(), 2))
        );
    }

    #[test]
    fn every_stated_series_is_found_with_its_number() {
        let series = |parts: &[&str]| all_series(parts);
        assert_eq!(
            series(&["Harbour crime,", "no. 12", "A Mara Vell mystery ;", "v. 3"]),
            [("Harbour crime".into(), 12), ("A Mara Vell mystery".into(), 3)]
        );
        let repeated = ["Harbour tales -- 5", "The Harbour tales series -- 5."];
        assert_eq!(series(&repeated), [("Harbour tales".into(), 5)]);
        assert_eq!(series(&["Fiction", "Harbour tales"]), [("Harbour tales".into(), 0)]);
        assert!(series(&["no. 3"]).is_empty());
    }

    #[test]
    fn bracketed_series_keep_their_number() {
        let parsed = parse_series(&["[Mondgärtenŭ]", "3"]);
        assert_eq!(parsed, Some(("Mondgärtenŭ".to_string(), 3)));
    }

    #[test]
    fn bracketed_volumes_are_positions() {
        let parsed = parse_series(&["Mondhexe (Band 2)", "21"]);
        assert_eq!(parsed, Some(("Mondhexe".to_string(), 2)));
    }

    #[test]
    fn imprints_are_no_series() {
        assert_eq!(parse_series(&["ムーン文庫"]), None);
        assert_eq!(parse_series(&["Moon Garden Box Set"]), None);
    }
}
