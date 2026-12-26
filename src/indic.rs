// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use unicode_normalization::UnicodeNormalization;

const VIRAMA: u32 = 0x4d;
const ANUSVARA: u32 = 0x02;
const NASALS: [u32; 5] = [0x19, 0x1e, 0x23, 0x28, 0x2e];
const SOFT: [u32; 10] = [0x19, 0x1e, 0x23, 0x28, 0x2e, 0x2f, 0x30, 0x32, 0x33, 0x35];
const DIACRITICS: &str = "āīūēōôṃṅñṭḍṇśṣḷḥṛ\u{325}";

type Vowel = (&'static str, u32, Option<u32>);

struct Script {
    language: &'static str,
    base: u32,
    vowels: &'static [Vowel],
    consonants: &'static [(&'static str, u32)],
}

const MODIFIERS: [(&str, u32); 3] = [("m\u{310}", 0x01), ("ṃ", ANUSVARA), ("ḥ", 0x03)];

const SHARED_VOWELS: [Vowel; 11] = [
    ("r\u{325}\u{304}", 0x60, Some(0x44)),
    ("r\u{325}", 0x0b, Some(0x43)),
    ("ai", 0x10, Some(0x48)),
    ("au", 0x14, Some(0x4c)),
    ("ā", 0x06, Some(0x3e)),
    ("a", 0x05, None),
    ("ī", 0x08, Some(0x40)),
    ("i", 0x07, Some(0x3f)),
    ("ū", 0x0a, Some(0x42)),
    ("u", 0x09, Some(0x41)),
    ("ē", 0x0f, Some(0x47)),
];

const TELUGU_VOWELS: [Vowel; 15] = [
    SHARED_VOWELS[0],
    SHARED_VOWELS[1],
    ("ṛ", 0x0b, Some(0x43)),
    SHARED_VOWELS[2],
    SHARED_VOWELS[3],
    SHARED_VOWELS[4],
    SHARED_VOWELS[5],
    SHARED_VOWELS[6],
    SHARED_VOWELS[7],
    SHARED_VOWELS[8],
    SHARED_VOWELS[9],
    SHARED_VOWELS[10],
    ("e", 0x0e, Some(0x46)),
    ("ō", 0x13, Some(0x4b)),
    ("o", 0x12, Some(0x4a)),
];

const HINDI_VOWELS: [Vowel; 15] = [
    SHARED_VOWELS[0],
    SHARED_VOWELS[1],
    SHARED_VOWELS[2],
    SHARED_VOWELS[3],
    SHARED_VOWELS[4],
    SHARED_VOWELS[5],
    SHARED_VOWELS[6],
    SHARED_VOWELS[7],
    SHARED_VOWELS[8],
    SHARED_VOWELS[9],
    SHARED_VOWELS[10],
    ("e", 0x0f, Some(0x47)),
    ("ō", 0x13, Some(0x4b)),
    ("o", 0x13, Some(0x4b)),
    ("ô", 0x11, Some(0x49)),
];

const TELUGU_CONSONANTS: [(&str, u32); 37] = [
    ("kh", 0x16),
    ("k", 0x15),
    ("gh", 0x18),
    ("g", 0x17),
    ("ṅ", 0x19),
    ("ch", 0x1b),
    ("c", 0x1a),
    ("jh", 0x1d),
    ("j", 0x1c),
    ("ñ", 0x1e),
    ("ṭh", 0x20),
    ("ṭ", 0x1f),
    ("ḍh", 0x22),
    ("ḍ", 0x21),
    ("ṇ", 0x23),
    ("th", 0x25),
    ("t", 0x24),
    ("dh", 0x27),
    ("d", 0x26),
    ("n", 0x28),
    ("ph", 0x2b),
    ("p", 0x2a),
    ("bh", 0x2d),
    ("b", 0x2c),
    ("m", 0x2e),
    ("y", 0x2f),
    ("ṟ", 0x31),
    ("r\u{331}", 0x31),
    ("r\u{332}", 0x31),
    ("r", 0x30),
    ("l", 0x32),
    ("ḷ", 0x33),
    ("v", 0x35),
    ("ś", 0x36),
    ("ṣ", 0x37),
    ("s", 0x38),
    ("h", 0x39),
];

const HINDI_CONSONANTS: [(&str, u32); 38] = [
    ("sh", 0x37),
    ("ṛh", 0x5d),
    ("ṛ", 0x5c),
    ("z", 0x5b),
    ("f", 0x5e),
    TELUGU_CONSONANTS[0],
    TELUGU_CONSONANTS[1],
    TELUGU_CONSONANTS[2],
    TELUGU_CONSONANTS[3],
    TELUGU_CONSONANTS[4],
    TELUGU_CONSONANTS[5],
    TELUGU_CONSONANTS[6],
    TELUGU_CONSONANTS[7],
    TELUGU_CONSONANTS[8],
    TELUGU_CONSONANTS[9],
    TELUGU_CONSONANTS[10],
    TELUGU_CONSONANTS[11],
    TELUGU_CONSONANTS[12],
    TELUGU_CONSONANTS[13],
    TELUGU_CONSONANTS[14],
    TELUGU_CONSONANTS[15],
    TELUGU_CONSONANTS[16],
    TELUGU_CONSONANTS[17],
    TELUGU_CONSONANTS[18],
    TELUGU_CONSONANTS[19],
    TELUGU_CONSONANTS[20],
    TELUGU_CONSONANTS[21],
    TELUGU_CONSONANTS[22],
    TELUGU_CONSONANTS[23],
    TELUGU_CONSONANTS[24],
    TELUGU_CONSONANTS[25],
    TELUGU_CONSONANTS[29],
    TELUGU_CONSONANTS[30],
    TELUGU_CONSONANTS[32],
    TELUGU_CONSONANTS[33],
    TELUGU_CONSONANTS[34],
    TELUGU_CONSONANTS[35],
    TELUGU_CONSONANTS[36],
];

const SCRIPTS: [Script; 2] = [
    Script {
        language: "te",
        base: 0xc00,
        vowels: &TELUGU_VOWELS,
        consonants: &TELUGU_CONSONANTS,
    },
    Script {
        language: "hi",
        base: 0x900,
        vowels: &HINDI_VOWELS,
        consonants: &HINDI_CONSONANTS,
    },
];

fn matched<T: Copy>(rest: &str, table: &[(&'static str, T)]) -> Option<(usize, T)> {
    let found = table.iter().find(|(latin, _)| rest.starts_with(latin));
    found.map(|&(latin, value)| (latin.len(), value))
}

fn vowel(rest: &str, vowels: &[Vowel]) -> Option<(usize, u32, Option<u32>)> {
    let found = vowels.iter().find(|(latin, ..)| rest.starts_with(latin));
    found.map(|&(latin, letter, sign)| (latin.len(), letter, sign))
}

struct Writer {
    base: u32,
    text: String,
    last: Option<u32>,
    open: bool,
}

impl Writer {
    fn push(&mut self, letter: u32) {
        self.text.extend(char::from_u32(self.base + letter));
        self.last = Some(letter);
    }

    fn close(&mut self) {
        if self.open {
            self.push(VIRAMA);
        }
        self.open = false;
    }

    fn consonant(&mut self, letter: u32) {
        let nasal = self.open && self.last.is_some_and(|last| NASALS.contains(&last));
        if nasal && !SOFT.contains(&letter) {
            self.text.pop();
            self.push(ANUSVARA);
        } else if self.open {
            self.push(VIRAMA);
        }
        self.push(letter);
        self.open = true;
    }

    fn vowel(&mut self, letter: u32, sign: Option<u32>) {
        match (self.open, sign) {
            (true, Some(sign)) => self.push(sign),
            (true, None) => {}
            (false, _) => self.push(letter),
        }
        self.open = false;
    }

    fn other(&mut self, character: char) {
        self.close();
        self.text.push(character);
        self.last = None;
    }
}

pub fn indic_script(title: &str, language: &str) -> Option<String> {
    let script = SCRIPTS.iter().find(|script| script.language == language)?;
    let text: String = title.to_lowercase().nfc().collect();
    if !text.contains(|character| DIACRITICS.contains(character)) {
        return None;
    }
    let mut writer = Writer {
        base: script.base,
        text: String::with_capacity(text.len() * 3),
        last: None,
        open: false,
    };
    let mut position = 0;
    while let Some(rest) = text.get(position..).filter(|rest| !rest.is_empty()) {
        if let Some((length, modifier)) = matched(rest, &MODIFIERS) {
            writer.close();
            writer.push(modifier);
            position += length;
            continue;
        }
        if let Some((length, letter, sign)) = vowel(rest, script.vowels) {
            writer.vowel(letter, sign);
            position += length;
            continue;
        }
        if let Some((length, letter)) = matched(rest, script.consonants) {
            writer.consonant(letter);
            position += length;
            continue;
        }
        let character = rest.chars().next()?;
        if character.is_alphabetic() {
            return None;
        }
        writer.other(character);
        position += character.len_utf8();
    }
    writer.close();
    Some(writer.text.nfc().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn romanized_telugu_titles_written_in_telugu() {
        for (romanized, telugu) in [
            ("Mahāprasthānaṃ", "మహాప్రస్థానం"),
            ("Paśuvula divāṇaṃ", "పశువుల దివాణం"),
            ("Telugu Bhārati", "తెలుగు భారతి"),
            ("Āndhrula caritra", "ఆంధ్రుల చరిత్ర"),
            ("Kauṭilīyārthaśāstramu", "కౌటిలీయార్థశాస్త్రము"),
            ("Sundara Vālmīkamu", "సుందర వాల్మీకము"),
            ("Kāṅgresu caritra", "కాంగ్రెసు చరిత్ర"),
            ("Janmabhūmi", "జన్మభూమి"),
            ("Amr̥tahr̥daya, lēka, Praḷayāntakarāju", "అమృతహృదయ, లేక, ప్రళయాంతకరాజు"),
            ("Raṣyā viplavamu", "రష్యా విప్లవము"),
        ] {
            assert_eq!(
                indic_script(romanized, "te").as_deref(),
                Some(telugu),
                "{romanized}"
            );
        }
    }

    #[test]
    fn romanized_hindi_titles_written_in_devanagari() {
        for (romanized, hindi) in [
            ("Godāna", "गोदान"),
            ("Premacanda kī kahāniyām̐", "प्रेमचंद की कहानियाँ"),
            ("Madhuśālā", "मधुशाला"),
            ("Kāmāyanī", "कामायनी"),
            ("Rāga darabārī", "राग दरबारी"),
            ("Baṛe ghara kī beṭī", "बड़े घर की बेटी"),
            ("Zindagī", "ज़िंदगी"),
            ("Samīkshā", "समीक्षा"),
            ("Marḍara ôna Orienṭa Eksapresa", "मर्डर ऑन ओरिएंट एक्सप्रेस"),
        ] {
            assert_eq!(
                indic_script(romanized, "hi").as_deref(),
                Some(hindi),
                "{romanized}"
            );
        }
    }

    #[test]
    fn english_and_unmarked_titles_left_alone() {
        for title in
            ["Macbeth", "Tolstoy kathalu", "Sir Walter Scott's Kenilworth", "Kēnilworth"]
        {
            assert_eq!(indic_script(title, "te"), None, "{title}");
        }
        assert_eq!(indic_script("Bhārati 2", "te").as_deref(), Some("భారతి 2"));
        assert_eq!(indic_script("Godāna", "en"), None);
    }
}
