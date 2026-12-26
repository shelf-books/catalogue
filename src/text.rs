// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::search::ARTICLES;

pub use crate::search::{main_title, tokenize};

pub fn title_words(title: &str) -> Vec<String> {
    let mut words = tokenize(title);
    if words.len() > 1 && ARTICLES.contains(&words[0].as_str()) {
        words.remove(0);
    }
    words
}

pub fn hash(text: &str) -> u32 {
    let mix = |hash: u32, byte: u8| (hash ^ u32::from(byte)).wrapping_mul(16_777_619);
    text.bytes().fold(2_166_136_261, mix)
}

pub fn put_varint(buffer: &mut Vec<u8>, mut value: u32) {
    while value >= 0x80 {
        buffer.push(value as u8 | 0x80);
        value >>= 7;
    }
    buffer.push(value as u8);
}

pub fn put_text(buffer: &mut Vec<u8>, text: &str) {
    put_varint(buffer, text.len() as u32);
    buffer.extend_from_slice(text.as_bytes());
}

pub fn put_numbers(buffer: &mut Vec<u8>, numbers: &[u32]) {
    put_varint(buffer, numbers.len() as u32);
    numbers.iter().for_each(|&number| put_varint(buffer, number));
}

pub fn put_texts(buffer: &mut Vec<u8>, texts: &[String]) {
    put_varint(buffer, texts.len() as u32);
    texts.iter().for_each(|text| put_text(buffer, text));
}

pub fn put_pairs(buffer: &mut Vec<u8>, pairs: &[(String, String)]) {
    put_varint(buffer, pairs.len() as u32);
    for (key, value) in pairs {
        put_text(buffer, key);
        put_text(buffer, value);
    }
}

pub struct Cursor<'a>(pub &'a [u8]);

impl<'a> Cursor<'a> {
    pub fn byte(&mut self) -> u8 {
        let (&first, rest) = self.0.split_first().unwrap_or((&0, &[]));
        self.0 = rest;
        first
    }

    pub fn number(&mut self) -> u32 {
        let mut value = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.byte();
            value |= u32::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                break;
            }
        }
        value
    }

    pub fn take(&mut self, count: usize) -> &'a [u8] {
        let (taken, rest) = self.0.split_at(count.min(self.0.len()));
        self.0 = rest;
        taken
    }

    pub fn text(&mut self) -> String {
        let length = self.number() as usize;
        String::from_utf8_lossy(self.take(length)).into_owned()
    }

    pub fn numbers(&mut self) -> Vec<u32> {
        (0..self.number()).map(|_| self.number()).collect()
    }

    pub fn texts(&mut self) -> Vec<String> {
        (0..self.number()).map(|_| self.text()).collect()
    }

    pub fn pairs(&mut self) -> Vec<(String, String)> {
        (0..self.number()).map(|_| (self.text(), self.text())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_scripts_like_the_app() {
        assert_eq!(tokenize("Mädchen ŁÓDŹ"), ["madchen", "lodz"]);
        assert_eq!(tokenize("Ёлка"), ["елка"]);
        assert_eq!(tokenize("Ὀδύσσεια"), ["οδυσσεια"]);
        assert_eq!(tokenize("ＡＢＣ"), ["abc"]);
        assert_eq!(tokenize("O'Brien"), ["obrien"]);
    }

    #[test]
    fn splits_kana_and_han_into_bigrams() {
        let expected = ["ノル", "ルウ", "ウェ", "ェイ", "イの", "の森"];
        assert_eq!(tokenize("ノルウェイの森"), expected);
        assert_eq!(tokenize("森・海"), ["森", "海"]);
    }

    #[test]
    fn title_words_drop_a_leading_article() {
        assert_eq!(
            title_words("The Hobbit: Or There and Back"),
            ["hobbit", "or", "there", "and", "back"]
        );
        assert_eq!(title_words("The"), ["the"]);
        assert_eq!(main_title("Dune: Messiah"), "Dune");
    }

    #[test]
    fn varints_read_back() {
        let mut buffer = Vec::new();
        put_numbers(&mut buffer, &[0, 127, 128, 300_000, u32::MAX]);
        put_pairs(&mut buffer, &[("de".into(), "Hallo".into())]);
        let mut cursor = Cursor(&buffer);
        assert_eq!(cursor.numbers(), [0, 127, 128, 300_000, u32::MAX]);
        assert_eq!(cursor.pairs(), [("de".to_string(), "Hallo".to_string())]);
        assert!(cursor.0.is_empty());
    }
}
