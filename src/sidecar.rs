use crate::text::{put_text, put_varint};

pub const EDITION_CAP: usize = 300;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Links {
    pub work: u32,
    pub wikidata: u32,
    pub open_library: Vec<u32>,
    pub gutenberg: Vec<u32>,
    pub original_title: String,
    pub original_language: String,
    pub authorities: Vec<String>,
    pub author: String,
    pub series: String,
    pub position: u16,
    pub records: u32,
    pub language: String,
    pub originals: Vec<(String, u32)>,
    pub compilation: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edition {
    pub year: u16,
    pub publisher: String,
    pub isbn: String,
    pub format: u8,
    pub identifier: String,
    pub cover: u32,
    pub language: String,
    pub price: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extras {
    pub work: u32,
    pub descriptions: Vec<(String, String)>,
    pub identifiers: Vec<String>,
    pub titles: Vec<(String, String)>,
    pub translators: Vec<String>,
    pub original_title: String,
    pub editions: Vec<Edition>,
    pub contributors: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub number: u32,
    pub died: u16,
    pub bio: String,
    pub names: Vec<String>,
    pub identifiers: Vec<String>,
}

pub fn without_reprints(editions: &mut Vec<Edition>) {
    let reprinted = |edition: &Edition| crate::catalog::is_reprinter(&edition.publisher);
    let better = |edition: &Edition| !edition.publisher.is_empty() && !reprinted(edition);
    if !editions.iter().any(better) {
        return;
    }
    editions.retain(|edition| !reprinted(edition));
}

fn put_texts(buffer: &mut Vec<u8>, texts: &[String]) {
    put_varint(buffer, texts.len() as u32);
    texts.iter().for_each(|text| put_text(buffer, text));
}

fn put_pairs(buffer: &mut Vec<u8>, pairs: &[(String, String)]) {
    put_varint(buffer, pairs.len() as u32);
    for (key, value) in pairs {
        put_text(buffer, key);
        put_text(buffer, value);
    }
}

fn put_votes(buffer: &mut Vec<u8>, votes: &[(String, u32)]) {
    put_varint(buffer, votes.len() as u32);
    for (key, count) in votes {
        put_text(buffer, key);
        put_varint(buffer, *count);
    }
}

fn put_numbers(buffer: &mut Vec<u8>, numbers: &[u32]) {
    put_varint(buffer, numbers.len() as u32);
    numbers.iter().for_each(|&number| put_varint(buffer, number));
}

impl Links {
    pub fn encode(&self) -> Vec<u8> {
        let mut buffer = Vec::new();
        put_varint(&mut buffer, self.wikidata);
        put_numbers(&mut buffer, &self.open_library);
        put_numbers(&mut buffer, &self.gutenberg);
        put_text(&mut buffer, &self.original_title);
        put_text(&mut buffer, &self.original_language);
        put_texts(&mut buffer, &self.authorities);
        put_text(&mut buffer, &self.author);
        put_text(&mut buffer, &self.series);
        put_varint(&mut buffer, u32::from(self.position));
        put_varint(&mut buffer, self.records);
        put_text(&mut buffer, &self.language);
        put_votes(&mut buffer, &self.originals);
        buffer.push(u8::from(self.compilation));
        buffer
    }
}

impl Extras {
    pub fn encode(&self) -> Vec<u8> {
        let mut buffer = Vec::new();
        put_pairs(&mut buffer, &self.descriptions);
        put_texts(&mut buffer, &self.identifiers);
        put_pairs(&mut buffer, &self.titles);
        put_texts(&mut buffer, &self.translators);
        put_text(&mut buffer, &self.original_title);
        put_varint(&mut buffer, self.editions.len() as u32);
        for edition in &self.editions {
            put_varint(&mut buffer, u32::from(edition.year));
            put_text(&mut buffer, &edition.publisher);
            put_text(&mut buffer, &edition.isbn);
            buffer.push(edition.format);
            put_text(&mut buffer, &edition.identifier);
            put_varint(&mut buffer, edition.cover);
            put_text(&mut buffer, &edition.language);
            put_text(&mut buffer, &edition.price);
        }
        put_pairs(&mut buffer, &self.contributors);
        buffer
    }
}

impl Edition {}

impl Person {
    pub fn encode(&self) -> Vec<u8> {
        let mut buffer = Vec::new();
        put_varint(&mut buffer, u32::from(self.died));
        put_text(&mut buffer, &self.bio);
        put_texts(&mut buffer, &self.names);
        put_texts(&mut buffer, &self.identifiers);
        buffer
    }
}
