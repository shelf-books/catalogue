// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

//! Cyrillic from Library of Congress romanisation (ALA-LC), for Russian, Ukrainian and
//! Bulgarian records without an original-script field. Measured against records that
//! carry both forms, see CONTRIBUTING.

use crate::search::is_cyrillic;
use unicode_normalization::UnicodeNormalization;

type Table = &'static [(&'static str, &'static str)];

const ROMAN_NUMERALS: &str = "IVXLC";
const INITIAL_WORDS: [&str; 2] = ["I", "V"];
const MARKS: [char; 6] = ['\'', '’', 'ʼ', 'ʹ', 'ʺ', '\u{361}'];
const SCHEME_MARKS: [char; 9] =
    ['ĭ', 'ʹ', 'ʺ', 'ė', 'ŭ', 'ï', '\u{361}', '\u{fe20}', '\u{fe21}'];
const LIGATURE_HALVES: [(char, &str); 3] =
    [('\u{fe20}', "\u{361}"), ('\u{fe21}', ""), ('\u{34f}', "")];

const SHARED: Table = &[
    ("a", "а"),
    ("b", "б"),
    ("v", "в"),
    ("d", "д"),
    ("e", "е"),
    ("zh", "ж"),
    ("z\u{361}h", "ж"),
    ("d\u{361}zh", "дж"),
    ("z", "з"),
    ("ĭ", "й"),
    ("k", "к"),
    ("l", "л"),
    ("m", "м"),
    ("n", "н"),
    ("o", "о"),
    ("p", "п"),
    ("r", "р"),
    ("s", "с"),
    ("t", "т"),
    ("u", "у"),
    ("f", "ф"),
    ("kh", "х"),
    ("t\u{361}s", "ц"),
    ("ch", "ч"),
    ("sh", "ш"),
    ("ʹ", "ь"),
    ("i\u{361}u", "ю"),
    ("i\u{361}a", "я"),
];

const UKRAINIAN: Table = &[
    ("h", "г"),
    ("g", "ґ"),
    ("y", "и"),
    ("i", "і"),
    ("ï", "ї"),
    ("i\u{361}e", "є"),
    ("shch", "щ"),
    ("'", "'"),
    ("’", "'"),
    ("ʼ", "'"),
];

const RUSSIAN: Table = &[
    ("g", "г"),
    ("i", "и"),
    ("y", "ы"),
    ("ė", "э"),
    ("ë", "ё"),
    ("shch", "щ"),
    ("ʺ", "ъ"),
];

const BULGARIAN: Table = &[("g", "г"), ("i", "и"), ("sht", "щ"), ("ŭ", "ъ"), ("ʺ", "ъ")];

const TYPED_LATIN: [(char, char); 22] = [
    ('i', 'і'),
    ('ï', 'ї'),
    ('a', 'а'),
    ('e', 'е'),
    ('o', 'о'),
    ('c', 'с'),
    ('p', 'р'),
    ('x', 'х'),
    ('y', 'у'),
    ('I', 'І'),
    ('Ï', 'Ї'),
    ('A', 'А'),
    ('E', 'Е'),
    ('O', 'О'),
    ('C', 'С'),
    ('P', 'Р'),
    ('X', 'Х'),
    ('K', 'К'),
    ('M', 'М'),
    ('H', 'Н'),
    ('B', 'В'),
    ('T', 'Т'),
];

fn tables(language: &str) -> Option<[Table; 2]> {
    match language {
        "uk" => Some([SHARED, UKRAINIAN]),
        "bg" => Some([SHARED, BULGARIAN]),
        "ru" => Some([SHARED, RUSSIAN]),
        _ => None,
    }
}

fn starts_with(rest: &str, roman: &str) -> bool {
    let mut letters = rest.chars().flat_map(char::to_lowercase);
    roman.chars().all(|wanted| letters.next() == Some(wanted))
}

fn longest(rest: &str, tables: &[Table; 2]) -> Option<(&'static str, &'static str)> {
    let entries = tables.iter().flat_map(|table| table.iter());
    let matching = entries.filter(|(roman, _)| starts_with(rest, roman));
    matching.max_by_key(|(roman, _)| roman.len()).copied()
}

fn capitalized(letters: &str) -> String {
    let mut letters = letters.chars();
    let first = letters.next().map(char::to_uppercase);
    first.into_iter().flatten().chain(letters).collect()
}

fn is_roman_numeral(word: &str, first: bool, abbreviated: bool) -> bool {
    let numeral = word.chars().all(|letter| ROMAN_NUMERALS.contains(letter));
    let initial = abbreviated && word.len() == 1;
    numeral && !initial && !(first && INITIAL_WORDS.contains(&word))
}

fn word(
    word: &str,
    first: bool,
    abbreviated: bool,
    tables: &[Table; 2],
) -> Option<String> {
    if is_roman_numeral(word, first, abbreviated) {
        return Some(word.to_string());
    }
    let mut written = String::with_capacity(word.len() * 2);
    let mut rest = word;
    while let Some(letter) = rest.chars().next() {
        let (roman, cyrillic) = longest(rest, tables)?;
        match letter.is_uppercase() {
            true => written.push_str(&capitalized(cyrillic)),
            false => written.push_str(cyrillic),
        }
        let letters = rest.chars().take(roman.chars().count());
        rest = &rest[letters.map(char::len_utf8).sum()..];
    }
    Some(written)
}

fn is_word_part(character: char) -> bool {
    character.is_alphabetic() || MARKS.contains(&character)
}

fn retyped(letter: char) -> char {
    let found = TYPED_LATIN.iter().find(|(latin, _)| *latin == letter);
    found.map_or(letter, |&(_, cyrillic)| cyrillic)
}

/// A Cyrillic text whose words carry Latin letters typed for the Cyrillic ones they look
/// like (`Панiка`, a lone `i`), with those letters in Cyrillic.
pub fn unmixed(text: &str) -> String {
    if !text.chars().any(is_cyrillic) {
        return text.to_string();
    }
    let words = text.split_inclusive(|character: char| !character.is_alphabetic());
    let mixed = |word: &str| {
        let alone = word.trim_end_matches(|character: char| !character.is_alphabetic());
        let lone = alone.chars().count() == 1 && alone.chars().all(char::is_lowercase);
        word.chars().any(is_cyrillic) || lone
    };
    let retype = |word: &str| match mixed(word) {
        true => word.chars().map(retyped).collect(),
        false => word.to_string(),
    };
    words.map(retype).collect()
}

/// The Cyrillic spelling of a romanised title or name, `None` when a word cannot be
/// one (letters outside the scheme) or the language has no table.
pub fn cyrillic(text: &str, language: &str) -> Option<String> {
    let tables = tables(language)?;
    let halves = LIGATURE_HALVES.iter();
    let text =
        halves.fold(text.to_string(), |text, (half, tie)| text.replace(*half, tie));
    let text: String = text.nfc().collect();
    let mut written = String::with_capacity(text.len() * 2);
    let mut rest = text.as_str();
    let mut first = true;
    while !rest.is_empty() {
        let end = rest.find(|character| !is_word_part(character));
        let (run, tail) = rest.split_at(end.unwrap_or(rest.len()));
        if !run.is_empty() {
            written.push_str(&word(run, first, tail.starts_with('.'), &tables)?);
            first = false;
        }
        let mut characters = tail.chars();
        written.extend(characters.next());
        rest = characters.as_str();
    }
    Some(written)
}

/// The Cyrillic spelling of a title in a catalogue that mixes schemes, only when a
/// letter of the Library of Congress scheme (`ĭ`, `ʹ`, tie bars) marks it as one.
pub fn marked_cyrillic(text: &str, language: &str) -> Option<String> {
    let marked = text.nfc().any(|character| SCHEME_MARKS.contains(&character));
    cyrillic(text, language).filter(|_| marked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const LOOKALIKES: [(char, char); 16] = [
        ('i', 'і'),
        ('ï', 'ї'),
        ('a', 'а'),
        ('e', 'е'),
        ('o', 'о'),
        ('c', 'с'),
        ('p', 'р'),
        ('x', 'х'),
        ('y', 'у'),
        ('k', 'к'),
        ('m', 'м'),
        ('h', 'н'),
        ('b', 'в'),
        ('t', 'т'),
        ('’', '\''),
        ('ʼ', '\''),
    ];

    #[test]
    fn library_of_congress_romanisation_reversed() {
        let ukrainian = [
            ("Ukraïnsʹkyĭ tranzyt", "Український транзит"),
            (
                "Kharkivsʹkyĭ universytet u roky Velykoï Vitchyzni︠a︡noï viĭny",
                "Харківський університет у роки Великої Вітчизняної війни",
            ),
            ("Slov'i︠a︡nsʹki movni relikty", "Слов'янські мовні релікти"),
            ("Shevchenko i t︠s︡erkva", "Шевченко і церква"),
            ("Khudoz︠h︡ni︠e︡ z︠h︡ytti︠a︡", "Художнє життя"),
            ("Bi︠u︡d︠z︡het Kyi︠e︡va", "Бюджет Києва"),
            ("Ukrai\u{34f}\u{308}nsʹki advokaty", "Українські адвокати"),
            ("V poloni XX stolitti︠a︡", "В полоні XX століття"),
            ("Tvory M.P. Drahomanova i Petra I", "Твори М.П. Драгоманова і Петра I"),
            ("Kot︠s︡ur, P. M.", "Коцур, П. М."),
        ];
        for (roman, native) in ukrainian {
            assert_eq!(cyrillic(roman, "uk").as_deref(), Some(native));
        }
        let bulgarian = [
            ("Vŭzkhodŭt na drakona", "Възходът на дракона"),
            ("1000 stranit︠s︡i Bŭlgarii︠a︡", "1000 страници България"),
            ("Ĭordanov, Nedi︠a︡lko", "Йорданов, Недялко"),
            ("Bakŭrdzhiev i shtastieto", "Бакърджиев и щастието"),
            ("Zaĭkovski trebnik ot XIV vek", "Зайковски требник от XIV век"),
        ];
        for (roman, native) in bulgarian {
            assert_eq!(cyrillic(roman, "bg").as_deref(), Some(native));
        }
        let russian = [
            ("Voĭna i mir", "Война и мир"),
            ("Sobranie sochineniĭ", "Собрание сочинений"),
            ("Ėkonomika Irkutskoĭ oblasti", "Экономика Иркутской области"),
            ("Pist︠s︡ovye knigi Novgorodskoĭ zemli", "Писцовые книги Новгородской земли"),
            ("Istorii︠a︡ i filosofii︠a︡ kulʹtury", "История и философия культуры"),
            ("Obshchestvo i subʺekt", "Общество и субъект"),
            ("Russkie skazki XIX veka", "Русские сказки XIX века"),
        ];
        for (roman, native) in russian {
            assert_eq!(cyrillic(roman, "ru").as_deref(), Some(native));
        }
    }

    #[test]
    fn mixed_catalogues_are_reversed_only_when_the_scheme_shows() {
        assert_eq!(marked_cyrillic("Voĭna i mir", "ru").as_deref(), Some("Война и мир"));
        assert_eq!(
            marked_cyrillic("Ukraïnsʹkyĭ tranzyt", "uk").as_deref(),
            Some("Український транзит")
        );
        assert_eq!(marked_cyrillic("Raspad", "ru"), None);
        assert_eq!(marked_cyrillic("Take it easy", "ru"), None);
        assert_eq!(marked_cyrillic("Kaliĭ", "de"), None);
    }

    #[test]
    fn latin_letters_typed_into_cyrillic_words_become_cyrillic() {
        assert_eq!(unmixed("Панiка на Парнасi"), "Паніка на Парнасі");
        assert_eq!(unmixed("Украïнські думи"), "Українські думи");
        assert_eq!(unmixed("Вогонь i Сльози"), "Вогонь і Сльози");
        assert_eq!(unmixed("Феодосія Kолесник"), "Феодосія Колесник");
        assert_eq!(unmixed("Петро I, цар"), "Петро I, цар");
        assert_eq!(unmixed("Про windows i linux"), "Про windows і linux");
        assert_eq!(unmixed("J. K. Rowling"), "J. K. Rowling");
    }

    #[test]
    fn words_outside_the_scheme_are_not_guessed() {
        assert_eq!(cyrillic("Windows dli︠a︡ vsikh", "uk"), None);
        assert_eq!(cyrillic("Quo vadis", "bg"), None);
        assert_eq!(cyrillic("Trojanow, Ilija", "bg"), None);
        assert_eq!(cyrillic("Lekt︠s︡īi po istorīi Frant︠s︡īi", "ru"), None);
        assert_eq!(cyrillic("Windows dlia vsekh", "ru"), None);
        assert_eq!(cyrillic("Voĭna i mir", "el"), None);
    }

    fn main_part(text: &str) -> String {
        let text: String = text.nfc().collect();
        let main = text.split(" = ").next().unwrap_or_default();
        let main = main.split(" : ").next().unwrap_or_default();
        let kept = |character: char| character.is_alphanumeric() || character == '.';
        let main = main.trim_matches(|character| !kept(character));
        main.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn comparable(text: &str) -> String {
        let lowered = main_part(text).to_lowercase();
        let unified = lowered.chars().map(|character| {
            let known = LOOKALIKES.iter().find(|(latin, _)| *latin == character);
            known.map_or(character, |&(_, cyrillic)| cyrillic)
        });
        unified.collect()
    }

    /// `SHELF_SCRIPT_PAIRS=<tsv> cargo test --release reversal_measured -- --nocapture`:
    /// rows of MARC language, source, field, record, romanised, original script.
    #[test]
    fn reversal_measured_on_records_with_both_forms() {
        let Ok(path) = std::env::var("SHELF_SCRIPT_PAIRS") else {
            return;
        };
        let pairs = std::fs::read_to_string(path).expect("pairs file");
        let mut rates: BTreeMap<(&str, &str, &str), [usize; 3]> = BTreeMap::new();
        for row in pairs.lines() {
            let fields: Vec<&str> = row.split('\t').collect();
            let [code, source, field, _, roman, native] = fields[..] else {
                continue;
            };
            let language = match code {
                "ukr" => "uk",
                "bul" => "bg",
                "rus" => "ru",
                _ => continue,
            };
            let rate = rates.entry((language, source, field)).or_default();
            rate[0] += 1;
            let Some(written) = cyrillic(&main_part(roman), language) else {
                continue;
            };
            rate[1] += 1;
            rate[2] += usize::from(comparable(&written) == comparable(native));
        }
        for ((language, source, field), [all, written, same]) in rates {
            let share = 100.0 * same as f64 / written as f64;
            let counts = format!("{all} pairs, {written} written, {share:.1} %");
            println!("{language} {source} {field}: {counts}");
        }
    }
}
