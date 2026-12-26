// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::catalog;
use crate::model::{Catalogue, Details};
use crate::text::{Cursor, put_text, put_varint};
use flate2::read::DeflateDecoder;
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::io::Read;
use std::path::Path;

const MAGIC: &[u8; 4] = b"SHLT";
const VERSION: u32 = 1;

const MIN_DESCRIPTION_BYTES: usize = 60;

pub type Texts = FxHashMap<u32, String>;

pub fn parse(bytes: &[u8]) -> Option<Texts> {
    let version = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    if bytes.get(..4)? != MAGIC || version != VERSION {
        return None;
    }
    let mut body = Vec::new();
    DeflateDecoder::new(&bytes[8..]).read_to_end(&mut body).ok()?;
    let mut cursor = Cursor(&body);
    let mut texts = Texts::default();
    let mut id = 0;
    while !cursor.0.is_empty() {
        id += cursor.number();
        texts.insert(id, cursor.text());
    }
    Some(texts)
}

pub fn parse_descriptions(bytes: &[u8]) -> Option<Texts> {
    let texts = parse(bytes)?.into_iter();
    Some(texts.filter_map(|(id, text)| Some((id, readable(&text)?))).collect())
}

pub fn encode(texts: &Texts) -> Vec<u8> {
    let mut sorted: Vec<(&u32, &String)> = texts.iter().collect();
    sorted.sort_unstable();
    let mut body = Vec::new();
    let mut previous = 0;
    for (&id, text) in sorted {
        put_varint(&mut body, id - previous);
        put_text(&mut body, text);
        previous = id;
    }
    let mut bytes = MAGIC.to_vec();
    bytes.extend(VERSION.to_le_bytes());
    let mut encoder =
        flate2::write::DeflateEncoder::new(bytes, flate2::Compression::best());
    std::io::Write::write_all(&mut encoder, &body).expect("compress in memory");
    encoder.finish().expect("compress in memory")
}

fn load(directory: &Path, kind: &str, code: &str) -> Texts {
    let path = directory.join(format!("{kind}-{code}.bin"));
    let Ok(bytes) = std::fs::read(&path) else {
        return Texts::default();
    };
    parse(&bytes).unwrap_or_else(|| panic!("{}: not a translation file", path.display()))
}

#[derive(Default, Debug, PartialEq)]
pub struct Added {
    pub descriptions: usize,
    pub titles: usize,
    pub bios: usize,
}

type Languages = FxHashMap<u32, u64>;

pub fn merge(catalogue: &mut Catalogue, directory: &Path) -> Added {
    let codes = catalogue.languages.clone();
    let mut added = Added::default();
    let (mut held, mut credited) = (FxHashMap::default(), FxHashMap::default());
    for edition in &catalogue.editions {
        *held.entry(edition.unified).or_default() |= 1 << edition.language;
        for credit in &edition.credits {
            *credited.entry(credit.author).or_default() |= 1 << edition.language;
        }
    }
    for (language, code) in codes.iter().enumerate() {
        let language = language as u8;
        let descriptions = load(directory, "translations", code);
        added.descriptions += add_descriptions(catalogue, language, &descriptions);
        let titles = load(directory, "titles", code);
        added.titles += add_titles(catalogue, &held, language, code, &titles);
        let bios = load(directory, "bios", code);
        added.bios += add_bios(catalogue, &credited, language, code, &bios);
    }
    added
}

fn add_descriptions(catalogue: &mut Catalogue, language: u8, texts: &Texts) -> usize {
    if texts.is_empty() {
        return 0;
    }
    let editions = catalogue.editions.par_iter_mut();
    let own = editions.filter(|edition| edition.language == language);
    own.filter_map(|edition| {
        let text = texts.get(&edition.work).and_then(|text| readable(text))?;
        let mut details = Details::unpacked(&edition.details);
        if !details.description.is_empty() && !details.translated {
            return None;
        }
        let is_new = details.description != text;
        details.description = text;
        details.translated = true;
        edition.details = details.encode(&[]).into_boxed_slice();
        is_new.then_some(())
    })
    .count()
}

fn readable(text: &str) -> Option<String> {
    let text = catalog::clean_description(text);
    let starts_cut = text.starts_with(char::is_lowercase);
    (text.len() >= MIN_DESCRIPTION_BYTES && !starts_cut).then_some(text)
}

fn add_titles(
    catalogue: &mut Catalogue,
    held: &Languages,
    language: u8,
    code: &str,
    texts: &Texts,
) -> usize {
    let mut added = 0;
    for (&unified, title) in texts {
        let Some(&languages) = held.get(&unified) else {
            continue;
        };
        if languages & 1 << language != 0 || title.is_empty() {
            continue;
        }
        let titles = catalogue.machine_titles.entry(unified).or_default();
        titles.retain(|(known, _)| known != code);
        titles.push((code.to_string(), title.clone()));
        titles.sort();
        added += 1;
    }
    added
}

fn add_bios(
    catalogue: &mut Catalogue,
    credited: &Languages,
    language: u8,
    code: &str,
    texts: &Texts,
) -> usize {
    let mut added = 0;
    for (number, text) in texts {
        let languages = credited.get(number).copied().unwrap_or(0);
        if languages & 1 << language == 0 || text.is_empty() {
            continue;
        }
        let author = catalogue.authors.get_mut(number);
        let Some(person) = author.and_then(|author| author.person.as_mut()) else {
            continue;
        };
        if person.bio.is_empty() || person.bio_language == code {
            continue;
        }
        let bios = &mut person.translated_bios;
        bios.retain(|(known, _)| known != code);
        bios.push((code.to_string(), text.clone()));
        bios.sort();
        added += 1;
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_read_back() {
        let texts: Texts = [(7, "Sieben".to_string()), (300, "Dreihundert".into())]
            .into_iter()
            .collect();
        assert_eq!(parse(&encode(&texts)), Some(texts));
        assert_eq!(parse(b"SHLX\x01\0\0\0"), None);
    }

    #[test]
    fn descriptions_of_one_repeated_letter_are_not_read() {
        let story =
            "Eine Gärtnerin findet im Winter einen Schlüssel, der jede Tür öffnet.";
        let texts: Texts =
            [(7, story.to_string()), (8, "的".repeat(90))].into_iter().collect();
        let read = parse_descriptions(&encode(&texts)).expect("descriptions");
        assert_eq!(read, Texts::from_iter([(7, story.to_string())]));
    }

    #[test]
    fn labels_and_cut_texts_are_no_descriptions() {
        let story =
            "Eine Gärtnerin findet im Winter einen Schlüssel, der jede Tür öffnet.";
        assert_eq!(readable(story).as_deref(), Some(story));
        assert_eq!(readable("Ein Buch von Mara Vell"), None);
        assert_eq!(readable(&story.to_lowercase()), None);
    }
}
