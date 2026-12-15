use std::ops::RangeInclusive;
use unicode_normalization::UnicodeNormalization;

const MAX_TOKEN_CHARACTERS: usize = 24;
const FULLWIDTH_OFFSET: u32 = 0xfee0;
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
        if length >= MAX_TOKEN_CHARACTERS {
            push_word(&mut word, &mut length, &mut tokens);
        }
    }
    push_bigrams(&mut run, &mut tokens);
    push_word(&mut word, &mut length, &mut tokens);
    tokens
}

pub fn without_article(text: &str) -> &str {
    let stripped =
        ARTICLES.iter().find_map(|article| text.strip_prefix(article)?.strip_prefix(' '));
    stripped.unwrap_or(text)
}

pub fn main_title(title: &str) -> &str {
    title.split([':', ';', '(', '/']).next().unwrap_or(title)
}

pub fn edit_distance(left: &str, right: &str, limit: usize) -> usize {
    let (left, right): (Vec<char>, Vec<char>) =
        (left.chars().collect(), right.chars().collect());
    if left.len().abs_diff(right.len()) > limit {
        return limit + 1;
    }
    let mut before_previous: Option<Vec<usize>> = None;
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    for i in 1..=left.len() {
        let mut current = vec![0; right.len() + 1];
        current[0] = i;
        for j in 1..=right.len() {
            let cost = usize::from(left[i - 1] != right[j - 1]);
            current[j] =
                (previous[j] + 1).min(current[j - 1] + 1).min(previous[j - 1] + cost);
            let swapped = i > 1
                && j > 1
                && left[i - 1] == right[j - 2]
                && left[i - 2] == right[j - 1];
            if let Some(earlier) = before_previous.as_ref().filter(|_| swapped) {
                current[j] = current[j].min(earlier[j - 2] + 1);
            }
        }
        if current.iter().min().is_some_and(|&least| least > limit) {
            return limit + 1;
        }
        before_previous = Some(previous);
        previous = current;
    }
    previous[right.len()]
}

pub fn allowed_typos(token: &str) -> usize {
    match token.encode_utf16().count() {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

static COMPANION: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    let pattern = [
        r"box(ed)? set|collection set|books? collection|[0-9] ?books? set|gift set|",
        r"books? bundle|\buntitled\b|",
        r"\bseries ?(box|set|collection)?\s*$|",
        r"\(series\)|\b[0-9]{1,2}\s*[-–]\s*[0-9]{1,2}\b|omnibus|slipcase|",
        r"complete (series|collection|novels|saga|works)|collected (works|novels)|",
        r"trilogy|tetralogy|trilogie|gesamtausgabe|gesamtwerk|sammelband|",
        r"coffret|int[ée]grale|estuche|obras completas|colecci[óo]n completa|",
        r"colou?ring book|activity book|sticker|annual [0-9]{4}|calendar|planner|",
        r"study guide|sparknotes|cliffs ?notes|summary of|analysis of|quiz|trivia|",
        r"unofficial|companion|movie storybook|the making of|selections from|",
        r"big book|adventure game|lesson plan|workbook|journal\s*$|notes\s*$|",
        r"\blevel [0-9]|[0-9] ?(paperback|hardcover)",
    ];
    regex::Regex::new(&format!("(?i){}", pattern.concat())).expect("companion pattern")
});

static OMNIBUS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    let articles = ["The|A|An", "Der|Die|Das", "Le|La|Les", "El|La|Los|Las"];
    let pattern = articles
        .map(|set| format!(r"^({set}) [^,&/;+]+( and| /|;) ({set}) \p{{Lu}}"))
        .join("|");
    regex::Regex::new(&pattern).expect("omnibus pattern")
});

pub fn is_companion(text: &str) -> bool {
    COMPANION.is_match(text)
}

pub fn is_omnibus(title: &str) -> bool {
    OMNIBUS.is_match(title)
}
