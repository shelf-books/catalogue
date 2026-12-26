// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use std::ops::RangeInclusive;
use unicode_normalization::UnicodeNormalization;

const TYPO_PREFIX: usize = 7;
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
    ("ßẞšśŠŚșȘşŞ", 's'),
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
pub const HANGUL: RangeInclusive<char> = '\u{ac00}'..='\u{d7a3}';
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

pub fn is_greek(character: char) -> bool {
    GREEK.iter().any(|range| range.contains(&character))
}

pub fn is_hebrew(character: char) -> bool {
    HEBREW.contains(&character)
}

pub fn is_arabic(character: char) -> bool {
    ARABIC.contains(&character)
}

fn is_ignored(character: char) -> bool {
    matches!(character, '\'' | '’')
        || MARKS.iter().any(|range| range.contains(&character))
}

fn folded_greek(character: char) -> Option<char> {
    let base = std::iter::once(character).nfd().next()?;
    let lowered = base.to_lowercase().next().filter(|letter| letter.is_alphabetic())?;
    Some(if lowered == 'ς' { 'σ' } else { lowered })
}

fn folded_arabic(character: char) -> char {
    let found = ARABIC_FOLDED.iter().find(|(set, _)| set.contains(character));
    found.map_or(character, |&(_, folded)| folded)
}

pub fn is_devanagari(character: char) -> bool {
    DEVANAGARI.contains(&character)
}

pub fn is_telugu(character: char) -> bool {
    TELUGU.contains(&character)
}

pub fn is_cyrillic(character: char) -> bool {
    CYRILLIC.contains(&character)
}
const KANA: [RangeInclusive<char>; 3] =
    ['\u{3040}'..='\u{30ff}', '\u{31f0}'..='\u{31ff}', '\u{ff66}'..='\u{ff9f}'];
const KANJI: [RangeInclusive<char>; 3] =
    ['\u{3400}'..='\u{4dbf}', '\u{4e00}'..='\u{9fff}', '\u{f900}'..='\u{faff}'];
const FULLWIDTH: RangeInclusive<char> = '\u{ff01}'..='\u{ff5e}';
const FULLWIDTH_OFFSET: u32 = 0xfee0;

pub fn is_kana(character: char) -> bool {
    KANA.iter().any(|range| range.contains(&character))
}

pub fn is_cjk(character: char) -> bool {
    let kanji = KANJI.iter().any(|range| range.contains(&character));
    kanji || is_kana(character) && character != '・'
}

fn fold(character: char) -> Option<char> {
    let narrow = FULLWIDTH
        .contains(&character)
        .then(|| char::from_u32(character as u32 - FULLWIDTH_OFFSET))
        .flatten();
    let lowered = narrow.unwrap_or(character).to_ascii_lowercase();
    if lowered.is_ascii_alphanumeric()
        || HANGUL.contains(&character)
        || is_telugu(character)
        || is_devanagari(character)
    {
        return Some(lowered);
    }
    if is_cyrillic(character) {
        let lowered = character.to_lowercase().next()?;
        return Some(if lowered == 'ё' { 'е' } else { lowered });
    }
    if is_greek(character) {
        return folded_greek(character);
    }
    if is_arabic(character) || is_hebrew(character) {
        return Some(folded_arabic(character));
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
    let kept = text.chars().filter(|&character| !is_ignored(character));
    for character in kept {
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
        if matches!(character, 'ß' | 'ẞ') {
            word.push('s');
            length += 1;
        }
        if length >= MAX_TOKEN_CHARACTERS {
            push_word(&mut word, &mut length, &mut tokens);
        }
    }
    push_bigrams(&mut run, &mut tokens);
    push_word(&mut word, &mut length, &mut tokens);
    tokens
}

pub fn hash(text: &str) -> u32 {
    let mix = |hash: u32, byte: u8| (hash ^ u32::from(byte)).wrapping_mul(16_777_619);
    text.bytes().fold(2_166_136_261, mix)
}

pub fn allowed_typos(word: &str) -> usize {
    match word.chars().count() {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

pub fn typo_hashes(word: &str, removed: usize) -> Vec<u32> {
    let letters: Vec<char> = word.chars().take(TYPO_PREFIX).collect();
    let end = letters.len();
    let hash_without = |skipped: [usize; 2]| {
        let kept =
            letters.iter().enumerate().filter(|(index, _)| !skipped.contains(index));
        hash(&kept.map(|(_, letter)| letter).collect::<String>())
    };
    let pairs =
        (0..=end).flat_map(|first| (first..=end).map(move |second| [first, second]));
    let is_allowed = |[first, second]: &[usize; 2]| match removed {
        0 => *first == end,
        1 => *second == end,
        _ => true,
    };
    let mut hashes: Vec<u32> = pairs.filter(is_allowed).map(hash_without).collect();
    hashes.sort_unstable();
    hashes.dedup();
    hashes
}

pub struct Pattern {
    length: usize,
    letters: Vec<char>,
    ascii: [u32; 128],
}

impl Pattern {
    pub fn new(word: &str) -> Pattern {
        let letters: Vec<char> = word.chars().take(MAX_TOKEN_CHARACTERS).collect();
        let mut ascii = [0; 128];
        for (index, &letter) in letters.iter().enumerate() {
            if letter.is_ascii() {
                ascii[letter as usize] |= 1 << index;
            }
        }
        Pattern { length: letters.len(), letters, ascii }
    }

    fn places(&self, letter: char) -> u32 {
        if letter.is_ascii() {
            return self.ascii[letter as usize];
        }
        let places =
            self.letters.iter().enumerate().filter(|(_, known)| **known == letter);
        places.fold(0, |places, (index, _)| places | 1 << index)
    }

    pub fn distance(&self, other: &str, allowed: usize) -> Option<usize> {
        let count = other.chars().count();
        if count.abs_diff(self.length) > allowed {
            return None;
        }
        if self.length == 0 {
            return Some(count);
        }
        let last = 1 << (self.length - 1);
        let (mut more, mut less) = (u32::MAX, 0);
        let (mut kept, mut previous) = (0, 0);
        let mut distance = self.length;
        for letter in other.chars() {
            let places = self.places(letter);
            let swapped = ((!kept & places) << 1) & previous;
            kept = ((places & more).wrapping_add(more) ^ more) | places | less | swapped;
            let right = less | !(kept | more);
            let left = kept & more;
            distance += usize::from(right & last != 0);
            distance -= usize::from(left & last != 0);
            let right = right << 1 | 1;
            more = left << 1 | !(kept | right);
            less = right & kept;
            previous = places;
        }
        Some(distance).filter(|&distance| distance <= allowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_lose_case_accents_and_punctuation() {
        assert_eq!(tokenize("Les Misérables: Ça!"), ["les", "miserables", "ca"]);
        assert_eq!(tokenize("Schloß SCHLOẞ Schloss"), ["schloss"; 3]);
        assert_eq!(tokenize("O'Brien’s ＡＢ１"), ["obriens", "ab1"]);
        assert_eq!(tokenize("Ёлка Όμηρος"), ["елка", "ομηροσ"]);
        assert_eq!(tokenize("ノルウェイ 村"), ["ノル", "ルウ", "ウェ", "ェイ", "村"]);
    }

    #[test]
    fn distances_count_edits_and_swaps() {
        let distance = |one: &str, other| Pattern::new(one).distance(other, 3);
        assert_eq!(distance("poter", "potter"), Some(1));
        assert_eq!(distance("teh", "the"), Some(1));
        assert_eq!(distance("kitten", "sitting"), Some(3));
        assert_eq!(distance("kitten", "mississippi"), None);
    }

    #[test]
    fn typo_hashes_leave_out_up_to_two_letters() {
        let expected = |words: &[&str]| {
            let mut hashes: Vec<u32> = words.iter().map(|word| hash(word)).collect();
            hashes.sort_unstable();
            hashes
        };
        assert_eq!(typo_hashes("abc", 1), expected(&["abc", "bc", "ac", "ab"]));
        assert_eq!(typo_hashes("abcdefghij", 0), expected(&["abcdefg"]));
    }
}
