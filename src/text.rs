use std::ops::RangeInclusive;
use unicode_normalization::UnicodeNormalization;

const MAX_TOKEN_CHARACTERS: usize = 24;
pub const ARTICLES: [&str; 12] =
    ["the", "a", "an", "der", "die", "das", "le", "la", "les", "el", "los", "las"];

const FOLDED: [(&str, char); 24] = [
    ("áàâäãåąÁÀÂÄÃÅĄ", 'a'),
    ("éèêëęěÉÈÊËĘĚ", 'e'),
    ("íìîïÍÌÎÏ", 'i'),
    ("óòôöõøÓÒÔÖÕØ", 'o'),
    ("úùûüůÚÙÛÜŮ", 'u'),
    ("ñńňÑŃŇ", 'n'),
    ("çćčÇĆČ", 'c'),
    ("ýÿÝ", 'y'),
    ("ßšśŠŚșȘşŞ", 's'),
    ("žźżŽŹŻ", 'z'),
    ("łľĺŁĽĹ", 'l'),
    ("řŕŘŔ", 'r'),
    ("ďĎđĐ", 'd'),
    ("ťŤțȚţŢ", 't'),
    ("āĀăĂæÆ", 'a'),
    ("ēėĒĖ", 'e'),
    ("īįĪĮıİ", 'i'),
    ("ūųŪŲűŰ", 'u'),
    ("ģĢğĞ", 'g'),
    ("ķĶ", 'k'),
    ("ļĻ", 'l'),
    ("ņŅ", 'n'),
    ("ŗŖ", 'r'),
    ("ōŌőŐ", 'o'),
];
const HANGUL: RangeInclusive<char> = '\u{ac00}'..='\u{d7a3}';
const CYRILLIC: RangeInclusive<char> = '\u{400}'..='\u{4ff}';
const TELUGU: RangeInclusive<char> = '\u{c00}'..='\u{c7f}';
const DEVANAGARI: RangeInclusive<char> = '\u{900}'..='\u{97f}';
const GREEK: [RangeInclusive<char>; 2] = ['\u{370}'..='\u{3ff}', '\u{1f00}'..='\u{1fff}'];
const HEBREW: RangeInclusive<char> = '\u{5d0}'..='\u{5ea}';
const ARABIC: RangeInclusive<char> = '\u{620}'..='\u{6d3}';
const MARKS: [RangeInclusive<char>; 5] = [
    '\u{300}'..='\u{36f}',
    '\u{591}'..='\u{5c7}',
    '\u{640}'..='\u{640}',
    '\u{64b}'..='\u{65f}',
    '\u{670}'..='\u{670}',
];
const ARABIC_FOLDED: [(&str, char); 3] = [("أإآٱ", 'ا'), ("ى", 'ي'), ("ة", 'ه')];
const KANA: [RangeInclusive<char>; 3] =
    ['\u{3040}'..='\u{30ff}', '\u{31f0}'..='\u{31ff}', '\u{ff66}'..='\u{ff9f}'];
const KANJI: [RangeInclusive<char>; 3] =
    ['\u{3400}'..='\u{4dbf}', '\u{4e00}'..='\u{9fff}', '\u{f900}'..='\u{faff}'];
const FULLWIDTH: RangeInclusive<char> = '\u{ff01}'..='\u{ff5e}';
const FULLWIDTH_OFFSET: u32 = 0xfee0;

fn is_ignored(character: char) -> bool {
    matches!(character, '\'' | '’')
        || MARKS.iter().any(|range| range.contains(&character))
}

fn is_cjk(character: char) -> bool {
    let is_kanji = KANJI.iter().any(|range| range.contains(&character));
    let is_kana = KANA.iter().any(|range| range.contains(&character));
    is_kanji || is_kana && character != '・'
}

fn folded_greek(character: char) -> Option<char> {
    let base = std::iter::once(character).nfd().next()?;
    let lowered = base.to_lowercase().next().filter(|letter| letter.is_alphabetic())?;
    Some(if lowered == 'ς' { 'σ' } else { lowered })
}

fn folded_semitic(character: char) -> char {
    let found = ARABIC_FOLDED.iter().find(|(set, _)| set.contains(character));
    found.map_or(character, |&(_, folded)| folded)
}

fn fold(character: char) -> Option<char> {
    let narrow = FULLWIDTH
        .contains(&character)
        .then(|| char::from_u32(character as u32 - FULLWIDTH_OFFSET))
        .flatten();
    let lowered = narrow.unwrap_or(character).to_ascii_lowercase();
    let is_kept =
        [HANGUL, TELUGU, DEVANAGARI].iter().any(|range| range.contains(&character));
    if lowered.is_ascii_alphanumeric() || is_kept {
        return Some(lowered);
    }
    if CYRILLIC.contains(&character) {
        let lowered = character.to_lowercase().next()?;
        return Some(if lowered == 'ё' { 'е' } else { lowered });
    }
    if GREEK.iter().any(|range| range.contains(&character)) {
        return folded_greek(character);
    }
    if ARABIC.contains(&character) || HEBREW.contains(&character) {
        return Some(folded_semitic(character));
    }
    let found = FOLDED.iter().find(|(set, _)| set.contains(character));
    found.map(|&(_, folded)| folded)
}

fn push_word(word: &mut String, length: &mut usize, tokens: &mut Vec<String>) {
    if !word.is_empty() {
        tokens.push(std::mem::take(word));
    }
    *length = 0;
}

fn push_bigrams(run: &mut Vec<char>, tokens: &mut Vec<String>) {
    match run.as_slice() {
        [] => return,
        [single] => tokens.push(single.to_string()),
        pairs => tokens.extend(pairs.windows(2).map(|pair| pair.iter().collect())),
    }
    run.clear();
}

pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut run = Vec::new();
    let mut length = 0;
    for character in text.chars().filter(|&character| !is_ignored(character)) {
        if is_cjk(character) {
            push_word(&mut word, &mut length, &mut tokens);
            run.push(character);
            continue;
        }
        push_bigrams(&mut run, &mut tokens);
        let Some(folded) = fold(character) else {
            push_word(&mut word, &mut length, &mut tokens);
            continue;
        };
        word.push(folded);
        length += 1;
        if length >= MAX_TOKEN_CHARACTERS {
            push_word(&mut word, &mut length, &mut tokens);
        }
    }
    push_bigrams(&mut run, &mut tokens);
    push_word(&mut word, &mut length, &mut tokens);
    tokens
}

pub fn main_title(title: &str) -> &str {
    title.split([':', ';', '(', '/']).next().unwrap_or(title)
}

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
