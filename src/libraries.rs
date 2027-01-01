// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::catalog::{self, MIN_SCORE, TARGET_CODES, tokenize};
use crate::dumps::{
    self, Authors, Book, FLAG_ISBN, FLAG_PUBLISHER, FLAG_READABLE, LibraryCover,
};
use crate::dumps::{Facts, Isbns, LanguageSet, Scores, Signal, Titles};
use crate::duplicates::{Title, known_title};
use crate::inventaire;
use crate::linked;
use crate::marc::{self, Marc};
use crate::parallel;
use crate::people;
use crate::release;
use crate::search::edit_distance;
use crate::sidecar::{EDITION_CAP, Edition};
use crate::tags::{self, Classes};
use crate::{LANGUAGE_COUNT, LANGUAGES};
use books::price::Price;
use flate2::Compression;
use flate2::write::GzEncoder;
use regex::Regex;
use rustc_hash::FxHashSet;
use serde::{Deserialize, Deserializer, Serialize};
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;
use unicode_normalization::UnicodeNormalization;

pub const SYNTHETIC: u32 = 1_000_000_000;
pub const EXTENDED: u32 = 500_000_000;
const EXTENDED_IDS: u32 = 1 << 31;
const MAX_VOLUME: u16 = 40;
pub const MAX_SERIAL_VOLUME: u16 = 400;
const MAX_NAME_BYTES: usize = 120;
const RECENT_YEARS: f32 = 10.0;
const MAX_ALIAS_HOPS: usize = 8;
const LOADS: usize = 4;
const CACHE_CHUNK: usize = 1 << 16;
const KID_AUDIENCE: &str = "4030550-8";
const TEEN_AUDIENCE: &str = "4028859-6";
const DROPPED_TYPES: [&str; 3] = ["/bibo/Collection", "/bibo/Periodical", "/bibo/Series"];
const ARTICLES: [&str; 21] = [
    "the", "a", "an", "der", "die", "das", "den", "dem", "des", "ein", "eine", "le",
    "la", "les", "l", "un", "une", "el", "los", "las", "lo",
];
const APOSTROPHES: [char; 6] = ['\'', '’', '‘', '`', 'ʼ', '´'];
const ELISIONS: [&str; 20] = [
    "l", "d", "j", "n", "s", "c", "m", "t", "qu", "jusqu", "lorsqu", "puisqu", "dell",
    "nell", "sull", "dall", "all", "coll", "quell", "un",
];
const NAME_CUTS: [&str; 7] = [" und ", " mit ", " en ", " & ", ", ", "/", " ("];
const ROLES: [&str; 8] = [
    "autor",
    "autorin",
    "autoren",
    "autorinnen",
    "herausgeber",
    "herausgeberin",
    "redaktion",
    "illustrationen",
];
const PERFORMERS: [&str; 9] = [
    "hörspiel",
    "erzähler",
    "sprecher",
    "gelesen",
    "lesung",
    "regie",
    "besetzung",
    "bearbeitung",
    "gesprochen",
];
const GENERIC_TITLES: usize = 4;
const GENRE_TITLES: [&str; 4] = ["krimi", "western", "erzahlung", "thriller"];
const VOLUME_WORDS: [&str; 6] = ["Band", "Bd.", "Folge", "Teil", "Heft", "Nr."];
const TITLE_SEPARATORS: [&str; 6] = [". ", " - ", " – ", ": ", " oder ", "\u{1f}"];
const HONORIFICS: [&str; 4] = ["sir", "dame", "dr", "prof"];
const NAME_PREFIXES: [&str; 6] = ["von ", "by ", "par ", "door ", "Autorin ", "Autor "];
pub const HARDCOVER: u8 = 1;
pub const PAPERBACK: u8 = 2;
pub const EBOOK: u8 = 4;
pub const AUDIO: u8 = 8;
pub const COMIC: u8 = 16;
pub const MASS_MARKET: u8 = 32;
const FORMAT_WORDS: [(u8, &[&str]); 6] = [
    (
        AUDIO,
        &[
            "audio",
            "audiobook",
            "sound",
            "cassette",
            "mp3",
            "hörbuch",
            "hörspiel",
            "livre audio",
        ],
    ),
    (
        EBOOK,
        &[
            "electronic",
            "ebook",
            "e-book",
            "e book",
            "elektronische",
            "électronique",
            "electrónico",
            "digital",
            "pdf",
            "epub",
            "kindle",
            "online",
            "e-kirja",
            "e-raamat",
            "verkkoaineisto",
        ],
    ),
    (COMIC, &["comic", "comics", "manga", "graphic novel", "bande dessinée"]),
    (
        MASS_MARKET,
        &["mass market", "mass-market", "pocket", "pocket book", "bunko", "poche"],
    ),
    (
        HARDCOVER,
        &[
            "hardcover",
            "hardback",
            "hard cover",
            "hbk",
            "hb",
            "library binding",
            "board book",
            "cloth",
            "leather",
            "leather-bound",
            "turtleback",
            "hd bd",
            "gebunden",
            "gebundene",
            "geb",
            "pp",
            "pappband",
            "lw",
            "leinen",
            "gewebe",
            "hlw",
            "festeinband",
            "tapa dura",
            "relié",
            "cartonné",
            "rilegato",
            "inbunden",
            "inb",
            "ib",
            "innb",
            "innbundet",
            "twarda",
            "köites",
            "váz",
            "sidottu",
            "kovakantinen",
            "rel",
            "enc",
            "encadernado",
            "cart",
            "leder",
            "iesiets",
            "kötött",
            "keménytábla",
            "vázáno",
        ],
    ),
    (
        PAPERBACK,
        &[
            "paperback",
            "paperbound",
            "softcover",
            "soft cover",
            "softback",
            "pbk",
            "pb",
            "kart",
            "kartoniert",
            "kartonierte",
            "geh",
            "geheftet",
            "br",
            "brož",
            "brožováno",
            "brochado",
            "brošēts",
            "fűzött",
            "tűzött",
            "nidottu",
            "pehmeäkantinen",
            "brosz",
            "heftet",
            "brosch",
            "broschiert",
            "broschur",
            "broché",
            "brossura",
            "tapa blanda",
            "rústica",
            "rustica",
            "miękka",
            "taschenbuch",
            "häftad",
            "hft",
            "trade paper",
        ],
    ),
];
const ERB_AUTHOR_IDS: u64 = 140_000_000;
const LOCAL_IDS: u32 = 100_000_000;
const MAX_DNB_ID: u32 = 200_000_000;
pub const ERB_IDS: u32 = 20_000_000;
pub const CINII_IDS: u32 = 27_000_000;
const PUBLISHER_SERIES_WRITERS: usize = 3;
const RARE_SUBTITLE_RECORDS: u32 = 2;
const RARE_TITLE_RECORDS: u32 = 3;
/// Readers a work needs for the ISBNs of a record to count, and for the title the record
/// states. Stray copies have them too, but few readers.
const ISBN_READERS: u32 = 100;
const TITLE_READERS: u32 = 50;
/// Sources after this one are read after all others, in the order they were added. They
/// would otherwise keep out records of the same books that name the original title.
const NEWEST: Source = Source::Vbk;
const ORIGINAL_PAIR_RECORDS: u32 = 2;
const COMPILATION_HALF_RECORDS: u32 = 3;
const COMPILATION_JOINS: [&str; 9] =
    [" and ", " & ", " und ", " y ", " et ", " i ", " ja ", " un ", " ir "];
const SUBTITLE_SEPARATORS: [&str; 3] = [": ", " - ", " – "];
const MAX_TRANSLATORS: usize = 12;

const DNB_FORMS: [(&str, &str); 16] = [
    ("roman", "fiction"),
    ("historischer roman", "fiction / historical"),
    ("liebesroman", "fiction / romance"),
    ("fantasy-roman", "fiction / fantasy"),
    ("science-fiction-roman", "fiction / science fiction"),
    ("kriminalroman", "fiction / mystery & detective"),
    ("krimi", "fiction / mystery & detective"),
    ("ein krimi", "fiction / mystery & detective"),
    ("thriller", "fiction / thrillers"),
    ("psychothriller", "fiction / thrillers"),
    ("novelle", "fiction"),
    ("erzählung", "fiction"),
    ("erzählungen", "fiction / short stories"),
    ("kurzgeschichten", "fiction / short stories"),
    ("gedichte", "poetry"),
    ("lyrik", "poetry"),
];

const THEMA: [(&str, &str, &str); 24] = [
    ("FBC", "fiction / classics", "fiction / classics"),
    ("FB", "fiction / literary", "fiction / literary"),
    ("FDB", "fiction / dystopian", "young adult fiction / dystopian"),
    ("FF", "fiction / mystery & detective", "fiction / mystery & detective"),
    ("FH", "fiction / thrillers", "fiction / thrillers"),
    ("FJ", "fiction / action & adventure", "fiction / action & adventure"),
    ("FK", "fiction / horror", "fiction / horror"),
    ("FL", "fiction / science fiction", "young adult fiction / science fiction"),
    ("FMB", "fiction / fantasy / epic", "young adult fiction / fantasy"),
    ("FM", "fiction / fantasy", "young adult fiction / fantasy"),
    ("FRH", "fiction / romance / historical", "young adult fiction / romance"),
    ("FR", "fiction / romance", "young adult fiction / romance"),
    ("FU", "fiction / humorous", "fiction / humorous"),
    ("FV", "fiction / historical", "fiction / historical"),
    ("FYB", "fiction / short stories", "fiction / short stories"),
    ("YFH", "juvenile fiction / fantasy & magic", "young adult fiction / fantasy"),
    (
        "YFG",
        "juvenile fiction / science fiction",
        "young adult fiction / science fiction",
    ),
    ("YFM", "juvenile fiction", "young adult fiction / romance"),
    ("YN", "juvenile nonfiction", "young adult nonfiction"),
    ("YF", "juvenile fiction", "young adult fiction"),
    ("YB", "juvenile fiction", "juvenile fiction"),
    ("X", "comics & graphic novels", "comics & graphic novels"),
    ("DC", "poetry", "poetry"),
    ("DD", "drama", "drama"),
];

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub enum Source {
    #[default]
    Dnb,
    Erb,
    Libris,
    Bnp,
    Nkp,
    Nlk,
    Fennica,
    Bnf,
    Bnb,
    Bne,
    Cinii,
    LnbLv,
    BnPt,
    LnbRu,
    LocRu,
    LocIt,
    LocPt,
    LocHi,
    LocZh,
    Ncl,
    Nbt,
    B3kat,
    K10plus,
    Loc,
    Harvard,
    Columbia,
    Ndl,
    SwissDe,
    SwissFr,
    SwissIt,
    Hnm,
    Banq,
    Inventaire,
    Nb,
    Onb,
    HbzDe,
    HbzFr,
    Yale,
    Skc,
    Princeton,
    Michigan,
    Hathi,
    Seattle,
    Doab,
    Eisbn,
    Ufg,
    Taiwan,
    Rome,
    Greek,
    Madrid,
    Gencat,
    Vbk,
    Piedmont,
    Hongkong,
    Montreal,
    Crossref,
    Melinda,
}

pub const DNB_COVER: u8 = 1;
const DIGAR_COVER: u8 = 2;
const ISBN_COVER: u8 = 3;
const BOOKBITES_COVER: u8 = 4;

const NAMES: [(&str, Source); 57] = [
    ("dnb", Source::Dnb),
    ("erb", Source::Erb),
    ("libris", Source::Libris),
    ("bnp", Source::Bnp),
    ("nkp", Source::Nkp),
    ("nlk", Source::Nlk),
    ("fennica", Source::Fennica),
    ("bnf", Source::Bnf),
    ("bnb", Source::Bnb),
    ("bne", Source::Bne),
    ("cinii", Source::Cinii),
    ("lnb_lv", Source::LnbLv),
    ("bn_pt", Source::BnPt),
    ("lnb_ru", Source::LnbRu),
    ("loc_ru", Source::LocRu),
    ("loc_it", Source::LocIt),
    ("loc_pt", Source::LocPt),
    ("loc_hi", Source::LocHi),
    ("loc_zh", Source::LocZh),
    ("ncl", Source::Ncl),
    ("nbt", Source::Nbt),
    ("b3kat", Source::B3kat),
    ("k10plus", Source::K10plus),
    ("loc", Source::Loc),
    ("harvard", Source::Harvard),
    ("columbia", Source::Columbia),
    ("ndl", Source::Ndl),
    ("swiss_de", Source::SwissDe),
    ("swiss_fr", Source::SwissFr),
    ("swiss_it", Source::SwissIt),
    ("hnm", Source::Hnm),
    ("banq", Source::Banq),
    ("inventaire", Source::Inventaire),
    ("nb", Source::Nb),
    ("onb", Source::Onb),
    ("hbz_de", Source::HbzDe),
    ("hbz_fr", Source::HbzFr),
    ("yale", Source::Yale),
    ("skc", Source::Skc),
    ("princeton", Source::Princeton),
    ("michigan", Source::Michigan),
    ("hathi", Source::Hathi),
    ("seattle", Source::Seattle),
    ("doab", Source::Doab),
    ("eisbn", Source::Eisbn),
    ("ufg", Source::Ufg),
    ("taiwan", Source::Taiwan),
    ("rome", Source::Rome),
    ("greek", Source::Greek),
    ("madrid", Source::Madrid),
    ("gencat", Source::Gencat),
    ("vbk", Source::Vbk),
    ("piedmont", Source::Piedmont),
    ("hongkong", Source::Hongkong),
    ("montreal", Source::Montreal),
    ("crossref", Source::Crossref),
    ("melinda", Source::Melinda),
];

pub const ID_RANGES: [(Source, u32, u32); 39] = [
    (Source::Dnb, 0, MAX_DNB_ID),
    (Source::Libris, 200_000_000, LOCAL_IDS),
    (Source::Bnp, 300_000_000, LOCAL_IDS),
    (Source::Nkp, 400_000_000, LOCAL_IDS),
    (Source::Nlk, 500_000_000, LOCAL_IDS),
    (Source::Fennica, 600_000_000, LOCAL_IDS),
    (Source::Bnf, 700_000_000, LOCAL_IDS),
    (Source::Bnb, 800_000_000, 10_000_000),
    (Source::Harvard, 810_000_000, 20_000_000),
    (Source::Columbia, 830_000_000, 15_000_000),
    (Source::Ndl, 845_000_000, 30_000_000),
    (Source::SwissDe, 875_000_000, 4_000_000),
    (Source::SwissFr, 879_000_000, 4_000_000),
    (Source::SwissIt, 883_000_000, 2_000_000),
    (Source::Hnm, 885_000_000, 1_000_000),
    (Source::Banq, 886_000_000, 5_000_000),
    (Source::Nb, 891_000_000, 9_000_000),
    (Source::Bne, 900_000_000, LOCAL_IDS),
    (Source::Erb, 1_000_000_000, ERB_IDS),
    (Source::Cinii, 1_020_000_000, CINII_IDS),
    (Source::LnbLv, 1_047_000_000, 10_000_000),
    (Source::BnPt, 1_057_000_000, 10_000_000),
    (Source::LnbRu, 1_067_000_000, 10_000_000),
    (Source::LocRu, 1_077_000_000, 30_000_000),
    (Source::LocIt, 1_107_000_000, 20_000_000),
    (Source::LocPt, 1_127_000_000, 20_000_000),
    (Source::LocHi, 1_147_000_000, 480_000),
    (Source::LocZh, EXTENDED_IDS, 100_000_000),
    (Source::Ncl, EXTENDED_IDS + 100_000_000, 100_000_000),
    (Source::Nbt, EXTENDED_IDS + 200_000_000, LOCAL_IDS),
    (Source::B3kat, EXTENDED_IDS + 300_000_000, LOCAL_IDS),
    (Source::K10plus, EXTENDED_IDS + 400_000_000, 40_000_000),
    (Source::Loc, EXTENDED_IDS + 440_000_000, 10_000_000),
    (Source::Inventaire, EXTENDED_IDS + 470_000_000, 10_000_000),
    (Source::Onb, EXTENDED_IDS + 480_000_000, 10_000_000),
    (Source::HbzDe, EXTENDED_IDS + 450_000_000, 11_000_000),
    (Source::HbzFr, EXTENDED_IDS + 461_000_000, 3_000_000),
    (Source::Yale, EXTENDED_IDS + 464_000_000, 6_000_000),
    (Source::Skc, EXTENDED_IDS + 490_000_000, 10_000_000),
];

/// Numbers Fennica will not reach, for the records of `Source::is_pooled`.
const POOLED_IDS: (u32, u32) = (630_000_000, 70_000_000);

/// Languages the union catalogues have fed under ids of their own range.
pub const SHARED_LANGUAGES: [&str; 16] = [
    "da", "no", "hu", "ro", "tr", "hr", "ca", "el", "uk", "bg", "sr", "ar", "he", "it",
    "lt", "ru",
];
const LANGUAGE_SLOTS: u32 = 40;

impl Source {
    pub fn named(name: &str) -> Option<Source> {
        let found = NAMES.iter().find(|(known, _)| *known == name);
        found.map(|&(_, source)| source)
    }

    pub fn name(self) -> &'static str {
        let found = NAMES.iter().find(|(_, source)| *source == self);
        found.map_or("", |&(name, _)| name)
    }

    pub fn cover(self) -> u8 {
        match self {
            Source::Dnb => DNB_COVER,
            Source::Erb => DIGAR_COVER,
            Source::Libris => BOOKBITES_COVER,
            _ => ISBN_COVER,
        }
    }

    pub fn language(self) -> usize {
        let code = match self {
            Source::Dnb | Source::SwissDe | Source::Onb | Source::HbzDe => "de",
            Source::Erb => "et",
            Source::Libris => "sv",
            Source::Bnp | Source::Eisbn => "pl",
            Source::Nkp | Source::Skc => "cs",
            Source::Nlk => "ko",
            Source::Fennica | Source::Melinda => "fi",
            Source::Bnf | Source::SwissFr | Source::Banq | Source::HbzFr => "fr",
            Source::Montreal => "fr",
            Source::Bnb => "en",
            Source::Bne | Source::Madrid => "es",
            Source::Greek => "el",
            Source::Gencat => "ca",
            Source::Cinii | Source::Ndl => "ja",
            Source::LnbLv | Source::Vbk => "lv",
            Source::BnPt | Source::LocPt | Source::Ufg => "pt",
            Source::LnbRu | Source::LocRu => "ru",
            Source::LocIt | Source::SwissIt | Source::Rome | Source::Piedmont => "it",
            Source::LocHi => "hi",
            Source::LocZh | Source::Ncl | Source::Taiwan => "zh",
            Source::Hongkong => "zh",
            Source::Nbt => "nl",
            Source::Hnm => "hu",
            Source::Nb => "no",
            Source::B3kat | Source::K10plus => "de",
            Source::Loc | Source::Harvard | Source::Columbia => "en",
            Source::Yale | Source::Inventaire => "en",
            Source::Princeton | Source::Michigan | Source::Hathi => "en",
            Source::Seattle | Source::Doab | Source::Crossref => "en",
        };
        crate::language_index(code)
    }

    /// Records of a union catalogue in a language it was added for later. There are too
    /// many of them for its range.
    pub fn is_pooled(self, language: usize) -> bool {
        let shared = SHARED_LANGUAGES.contains(&LANGUAGES[language]);
        self.is_supplement() || self.is_union() && !shared || self.is_foreign(language)
    }

    /// A national library read for a language that is not its own.
    fn is_foreign(self, language: usize) -> bool {
        self.is_open() && !self.is_first_in(language)
    }

    /// National libraries whose books in foreign languages are added after all others.
    fn is_open(self) -> bool {
        let national = [Source::Loc, Source::Libris, Source::Bnp, Source::Bne];
        national.contains(&self)
            || matches!(self, Source::Fennica | Source::Nb | Source::Onb)
    }

    /// Adds only the books no other library has.
    fn is_supplement(self) -> bool {
        self == Source::Skc || self.is_newcomer()
    }

    /// Has no id range of its own.
    fn is_newcomer(self) -> bool {
        matches!(
            self,
            Source::Princeton
                | Source::Michigan
                | Source::Hathi
                | Source::Seattle
                | Source::Doab
                | Source::Eisbn
                | Source::Ufg
                | Source::Taiwan
                | Source::Rome
                | Source::Greek
                | Source::Madrid
                | Source::Gencat
                | Source::Vbk
                | Source::Piedmont
                | Source::Hongkong
                | Source::Montreal
                | Source::Crossref
                | Source::Melinda
        )
    }

    /// Added after books were published under the ids of the other libraries.
    fn came_late(self) -> bool {
        matches!(self, Source::HbzDe | Source::HbzFr | Source::Yale)
    }

    fn is_late(self, language: usize) -> bool {
        self.came_late() || self.is_pooled(language)
    }

    fn has_early(self) -> bool {
        !self.came_late() && !self.is_supplement()
    }

    fn has_late(self) -> bool {
        self.came_late() || self.is_union() || self.is_open()
    }

    pub fn is_shared(self) -> bool {
        self.is_union() || self.is_american()
    }

    pub fn is_union(self) -> bool {
        let is_early = matches!(
            self,
            Source::B3kat
                | Source::K10plus
                | Source::Harvard
                | Source::Columbia
                | Source::Yale
        );
        is_early || self.is_supplement()
    }

    /// Catalogued to Library of Congress rules: 240 `$l` marks a translation, non-Latin
    /// scripts are romanised the LC way.
    pub fn is_american(self) -> bool {
        let congress = matches!(self, Source::Loc | Source::LocRu);
        let universities = [
            Source::Harvard,
            Source::Columbia,
            Source::Yale,
            Source::Princeton,
            Source::Michigan,
            Source::Hathi,
        ];
        congress || universities.contains(&self) || self == Source::Seattle
    }

    pub fn feeds(self, language: usize) -> bool {
        // These read their languages from the same files as `Loc`.
        let congress = [Source::LocIt, Source::LocRu, Source::LocPt, Source::LocZh];
        match self {
            Source::Loc => !congress.iter().any(|own| own.language() == language),
            Source::Inventaire => true,
            _ => self.is_union() || self.is_open() || self.is_first_in(language),
        }
    }

    /// The languages a national library is read for before the union catalogues.
    fn is_first_in(self, language: usize) -> bool {
        let code = LANGUAGES[language];
        match self {
            Source::Loc => {
                SHARED_LANGUAGES.contains(&code) || matches!(code, "hi" | "te")
            }
            _ => language == self.language(),
        }
    }

    fn is_cached(self) -> bool {
        let congress = [
            Source::LocRu,
            Source::LocIt,
            Source::LocPt,
            Source::LocHi,
            Source::LocZh,
            Source::Loc,
        ];
        let static_dumps = [Source::Bnb, Source::Ndl, Source::Inventaire];
        congress.contains(&self) || static_dumps.contains(&self) || self.is_union()
    }

    fn separator(self) -> &'static [u8] {
        match self {
            Source::Dnb => b"\n</rdf:Description>\n",
            Source::Erb | Source::Fennica => b"</marc:record>",
            Source::B3kat | Source::K10plus => b"</marc:record>",
            Source::Harvard
            | Source::Columbia
            | Source::Yale
            | Source::Hnm
            | Source::Nb
            | Source::Onb => b"</record>",
            Source::SwissDe | Source::SwissFr | Source::SwissIt => b"</record>",
            Source::Nkp | Source::Skc | Source::LnbLv | Source::LnbRu => b"</record>",
            Source::Princeton | Source::Michigan | Source::Hathi => b"</record>",
            Source::Seattle | Source::Doab | Source::Eisbn => b"</record>",
            Source::Ufg | Source::Taiwan => b"</record>",
            Source::Rome | Source::Greek | Source::Madrid => b"</record>",
            Source::Gencat => b"</record>",
            Source::Vbk | Source::Piedmont | Source::Melinda => b"</record>",
            Source::Hongkong | Source::Montreal => b"</record>",
            Source::BnPt => b"</mx:record>",
            Source::Bnp | Source::Bnf | Source::Bne => b"\x1d",
            Source::LocRu | Source::LocIt | Source::LocPt | Source::LocHi => b"\x1d",
            Source::LocZh | Source::Loc => b"\x1d",
            Source::Nlk => linked::NLK_SEPARATOR,
            Source::Libris | Source::Bnb | Source::Nbt => b"\n",
            Source::Cinii | Source::Ncl | Source::Ndl | Source::Banq => b"\n",
            Source::HbzDe | Source::HbzFr => b"\n",
            Source::Inventaire | Source::Crossref => b"\n",
        }
    }

    pub fn parse(self, bytes: &[u8]) -> Option<Record> {
        let text = || std::str::from_utf8(bytes).ok();
        match self {
            Source::Dnb => dnb_record(text()?),
            Source::Erb => marc::marc21_record(&Marc::xml(text()?), self, &marc::ERB),
            Source::Nkp => marc::marc21_record(&Marc::xml(text()?), self, &marc::NKP),
            Source::Fennica => {
                marc::shared_record(Marc::xml(text()?), self, &marc::FENNICA)
            }
            Source::LnbLv | Source::LnbRu => {
                marc::marc21_record(&Marc::xml(text()?), self, &marc::LNB_LV)
            }
            Source::B3kat => {
                let own = marc::numbered_book(text()?, "DE-604")?;
                marc::shared_record(Marc::xml(own), self, &marc::UNION)
            }
            Source::K10plus => {
                let own = marc::numbered_book(text()?, "DE-627")?;
                marc::shared_record(Marc::xml(own), self, &marc::UNION)
            }
            Source::Skc => {
                let own = marc::numbered_book(text()?, "")?;
                marc::shared_record(Marc::xml(own), self, &marc::NKP)
            }
            Source::LocIt | Source::LocPt => {
                marc::marc21_record(&Marc::binary(bytes)?, self, &marc::LOC)
            }
            Source::LocHi => {
                let marc = Marc::binary(bytes)?.vernacular();
                marc::marc21_record(&marc, self, &marc::LOC).filter(is_native)
            }
            Source::Loc | Source::LocRu => {
                marc::shared_record(Marc::binary(bytes)?, self, &marc::LOC)
            }
            Source::Doab | Source::Ufg | Source::Taiwan => {
                let own = marc::numbered_book(text()?, "")?;
                marc::shared_record(Marc::xml(own), self, &marc::UNION)
            }
            Source::Eisbn => {
                let own = marc::numbered_book(text()?, "")?;
                marc::shared_record(Marc::xml(own), self, &marc::BNP)
            }
            Source::Rome
            | Source::Greek
            | Source::Madrid
            | Source::Gencat
            | Source::Piedmont => {
                let own = marc::numbered_book(text()?, "")?;
                marc::shared_record(Marc::xml(own), self, &marc::PLAIN)
            }
            Source::Hongkong | Source::Montreal => {
                let own = marc::numbered_book(text()?, "")?;
                marc::shared_record(Marc::xml(own), self, &marc::SHELVES)
            }
            Source::Vbk => {
                let own = marc::numbered_book(text()?, "")?;
                marc::shared_record(Marc::xml(own), self, &marc::LNB_LV)
            }
            Source::Harvard
            | Source::Columbia
            | Source::Yale
            | Source::Princeton
            | Source::Michigan
            | Source::Hathi
            | Source::Seattle => {
                let own = marc::numbered_book(text()?, "")?;
                marc::shared_record(Marc::xml(own), self, &marc::AMERICAN)
            }
            Source::LocZh => {
                let marc = Marc::binary(bytes)?.vernacular();
                marc::marc21_record(&marc, self, &marc::LOC_ZH).filter(is_native)
            }
            Source::Bnp => marc::shared_record(Marc::binary(bytes)?, self, &marc::BNP),
            Source::Bne => marc::shared_record(Marc::binary(bytes)?, self, &marc::BNE),
            Source::Bnf => marc::unimarc_record(&Marc::binary(bytes)?, &marc::BNF),
            Source::BnPt => marc::unimarc_record(&Marc::xml(text()?), &marc::BN_PT),
            Source::Nlk => linked::nlk_record(text()?),
            Source::Cinii => linked::cinii_record(text()?),
            Source::Ncl => linked::ncl_record(text()?),
            Source::Ndl => linked::ndl_record(text()?),
            Source::HbzDe | Source::HbzFr => linked::hbz_record(text()?, self),
            Source::Crossref => linked::crossref_record(text()?),
            Source::Melinda => {
                let own = marc::numbered_book(text()?, "")?;
                marc::shared_record(Marc::xml(own), self, &marc::FENNICA)
            }
            Source::SwissDe | Source::SwissFr | Source::SwissIt => {
                marc::marc21_record(&Marc::xml(text()?), self, &marc::UNION)
            }
            Source::Onb => marc::shared_record(Marc::xml(text()?), self, &marc::UNION),
            Source::Hnm => marc::marc21_record(&Marc::xml(text()?), self, &marc::PLAIN),
            Source::Nb => marc::shared_record(Marc::xml(text()?), self, &marc::NB),
            Source::Banq => linked::banq_record(&windows_1252(bytes)),
            Source::Libris | Source::Bnb | Source::Nbt | Source::Inventaire => None,
        }
    }

    fn id_range(self) -> (u32, u32) {
        let owner = if self.is_newcomer() { Source::Fennica } else { self };
        let found = ID_RANGES.iter().find(|(source, ..)| *source == owner);
        found.map(|&(_, base, size)| (base, size)).expect("id range")
    }

    pub fn local_id(self, raw: &str) -> u32 {
        let (base, size) = self.id_range();
        let number = raw.parse().ok().filter(|&number| number > 0 && number < size);
        let hashed = || (hash(&[raw.as_bytes()]) % u64::from(size)) as u32;
        base + number.unwrap_or_else(hashed)
    }

    pub fn slot_id(self, raw: &str, language: usize) -> u32 {
        let (base, size) = self.id_range();
        let slot = size / LANGUAGE_SLOTS;
        let hashed = (hash(&[raw.as_bytes()]) % u64::from(slot)) as u32;
        base + language as u32 * slot + hashed
    }

    pub fn pooled_id(self, raw: &str) -> u32 {
        let (base, size) = POOLED_IDS;
        let hashed = hash(&[self.name().as_bytes(), raw.as_bytes()]);
        base + (hashed % u64::from(size)) as u32
    }

    pub fn author_id(self, name: &str) -> u32 {
        if name.is_empty() {
            return 0;
        }
        let key = name_key(name);
        if self == Source::Erb {
            let hashed = hash(&[b"erb", key.as_bytes()]) % ERB_AUTHOR_IDS;
            return synthetic(hashed as u32);
        }
        let (base, size) = self.id_range();
        base + (hash(&[key.as_bytes()]) % u64::from(size)) as u32
    }
}

fn is_native(record: &Record) -> bool {
    record
        .title
        .chars()
        .any(|character| character.is_alphabetic() && character > '\u{24f}')
}

#[derive(Default, Serialize, Deserialize)]
pub struct Record {
    pub source: Source,
    pub id: u32,
    pub identifier: String,
    pub language: usize,
    pub isbns: Vec<u32>,
    pub links: Vec<u32>,
    pub title: String,
    pub original: String,
    pub original_language: String,
    pub series: String,
    pub volume: u16,
    pub author: u32,
    pub authority: u64,
    pub authorities: Vec<String>,
    pub name: String,
    pub translators: Vec<String>,
    #[serde(deserialize_with = "interned_credits")]
    pub contributors: Vec<(&'static str, String)>,
    pub publisher: String,
    pub description: String,
    pub year: u16,
    pub format: u8,
    #[serde(default)]
    pub pages: u16,
    pub price: String,
    pub classes: Classes,
    #[serde(deserialize_with = "interned_texts")]
    pub subjects: Vec<&'static str>,
    pub themes: Vec<u16>,
    pub digar: u32,
    pub compilation: bool,
    pub joins_only: bool,
}

pub fn synthetic(id: u32) -> u32 {
    match id.checked_sub(EXTENDED_IDS) {
        Some(offset) => EXTENDED + offset,
        None => SYNTHETIC + id,
    }
}

pub fn is_open_library(id: u32) -> bool {
    id < EXTENDED
}

impl Record {
    /// Has an author and can be a book of its own. Only these keep a late record of the
    /// same ISBN out, it may name the author the others lack.
    fn is_usable(&self) -> bool {
        self.author > 0 && !self.joins_only
    }

    fn is_late(&self) -> bool {
        self.source.is_late(self.language)
    }

    /// Millions of records are kept at once, most with one entry in each list.
    fn drop_spare_room(&mut self) {
        self.isbns.shrink_to_fit();
        self.links.shrink_to_fit();
        self.authorities.shrink_to_fit();
        self.translators.shrink_to_fit();
        self.contributors.shrink_to_fit();
        self.subjects.shrink_to_fit();
        self.themes.shrink_to_fit();
    }

    fn work(&self) -> u32 {
        synthetic(self.id)
    }

    fn stated_price(&self) -> Option<String> {
        let language = LANGUAGES[self.language];
        let price = Price::read(&self.price, language, self.year.into())?;
        Some(price.to_string())
    }

    fn cover_key(&self) -> Option<u32> {
        match self.source {
            Source::Erb => Some(self.digar).filter(|&digar| digar > 0),
            _ => self.isbns.first().copied(),
        }
    }

    fn titles(&self) -> impl Iterator<Item = &str> {
        variants(&self.title).chain(variants(&self.original))
    }

    fn joinable_titles<'a>(&'a self, rarity: &Rarity) -> impl Iterator<Item = &'a str> {
        let writer = writer_key(&self.name);
        let usable = !writer.is_empty() && !self.compilation;
        let head = rarity.rare_subtitle_head(self, &writer);
        let originals =
            rarity.allows_original(self, &writer).then(|| variants(&self.original));
        let titles =
            variants(&self.title).chain(head).chain(originals.into_iter().flatten());
        titles.filter(move |_| usable)
    }

    fn volume_key(&self, writer: &str) -> u64 {
        let series = catalog::series_key(&self.series);
        let volume = self.volume.to_le_bytes();
        hash(&[b"volume", writer.as_bytes(), series.as_bytes(), &volume])
    }

    fn keys(&self, generic: &Generic, rarity: &Rarity) -> (Vec<u64>, Vec<u64>) {
        let language = self.language.to_le_bytes();
        let local = |key: u64| hash(&[&key.to_le_bytes(), &language]);
        let isbns = self.isbns.iter();
        let isbns = isbns.map(|isbn| local(hash(&[b"isbn", &isbn.to_le_bytes()])));
        let writer = writer_key(&self.name);
        let specific = |key: &u64| !generic.contains(&(*key, self.language));
        let titles = self.joinable_titles(rarity);
        let mut keys: Vec<u64> = titles.map(|title| title_hash(&writer, title)).collect();
        // Union catalogues number the volumes of one series in many ways.
        let is_numbered = self.volume > 0 && !self.source.is_newcomer();
        if is_numbered && !writer.is_empty() && !self.compilation {
            keys.push(self.volume_key(&writer));
        }
        let keys = keys.into_iter().filter(specific).map(local);
        (isbns.collect(), keys.collect())
    }

    fn is_translation(&self) -> bool {
        !self.original.is_empty() || !self.translators.is_empty()
    }

    fn conflicts(&self, other: &Record) -> bool {
        self.authority != 0 && other.authority != 0 && self.authority != other.authority
            || self.translates_another(other)
    }

    /// Libraries name volumes only by their series, `Els jocs de la fam` can be any of
    /// three books. Spellings of one original have a word in common.
    fn translates_another(&self, other: &Record) -> bool {
        let words = |record: &Record| -> HashSet<String> {
            let words = match_key(&record.original);
            words.split(' ').filter(|word| word.len() > 3).map(str::to_string).collect()
        };
        let (own, others) = (words(self), words(other));
        !own.is_empty() && !others.is_empty() && own.is_disjoint(&others)
    }

    fn facts(&self) -> Facts {
        let mut facts = Facts {
            editions: 1,
            languages: catalog::language_bit(TARGET_CODES[self.language]),
            translated_languages: u64::from(self.is_translation()) << self.language,
            first_year: self.year,
            flags: FLAG_ISBN | FLAG_PUBLISHER | FLAG_READABLE,
            classes: self.classes,
            ..Facts::default()
        };
        facts.language_editions[self.language] = 1;
        facts
    }
}

struct Line<'a> {
    depth: usize,
    tag: &'a str,
    resource: &'a str,
    text: &'a str,
}

impl<'a> Line<'a> {
    fn parse(raw: &'a str) -> Option<Line<'a>> {
        let content = raw.trim_start_matches('\t');
        let body = content.strip_prefix('<').filter(|body| !body.starts_with('/'))?;
        let tag = &body[..body.find([' ', '>', '/']).unwrap_or(body.len())];
        let resource = attribute(body, "rdf:resource=\"")
            .or_else(|| attribute(body, "rdf:about=\""))
            .unwrap_or_default();
        let text = body
            .split_once('>')
            .and_then(|(_, rest)| rest.split_once("</"))
            .map_or("", |(text, _)| text);
        Some(Line { depth: raw.len() - content.len(), tag, resource, text })
    }
}

fn attribute<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let start = body.find(name)? + name.len();
    body[start..].split('"').next()
}

fn last_segment(uri: &str) -> &str {
    uri.trim_end_matches('/').rsplit('/').next().unwrap_or(uri)
}

pub fn format_of(text: &str) -> u8 {
    if text.is_empty() {
        return 0;
    }
    let lowered = text.to_lowercase();
    let words = lowered.split(|letter: char| !letter.is_alphanumeric() && letter != '-');
    let spaced = format!(
        " {} ",
        words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
    );
    let is_stated = |word: &&str| {
        spaced.match_indices(word).any(|(at, _)| {
            spaced[..at].ends_with(' ') && spaced[at + word.len()..].starts_with(' ')
        })
    };
    let found = FORMAT_WORDS.iter().find(|(_, words)| words.iter().any(is_stated));
    found.map_or(0, |(format, _)| *format)
}

pub fn price_of(text: &str) -> String {
    let text = text.replace("&#163;", "£").replace("&#322;", "ł");
    let (binding, terms) = text.split_once(" : ").unwrap_or((&text, ""));
    let amounts = terms.split(" : ").chain([binding]).map(|part| {
        let amount = part.split('(').next().unwrap_or_default();
        amount.split(", ").next().unwrap_or_default().trim()
    });
    let has_digit =
        |amount: &&str| amount.contains(|letter: char| letter.is_ascii_digit());
    amounts.into_iter().find(has_digit).unwrap_or_default().to_string()
}

pub fn language_code(language: usize) -> String {
    crate::LANGUAGES.get(language).copied().unwrap_or_default().to_string()
}

fn record_id(identifier: &str) -> Option<u32> {
    let body = identifier.get(..identifier.len().checked_sub(1)?)?;
    let id: u32 = body.parse().ok()?;
    (id > 0 && id < MAX_DNB_ID).then_some(id)
}

const WINDOWS_1252: [(char, u8); 27] = [
    ('€', 0x80),
    ('‚', 0x82),
    ('ƒ', 0x83),
    ('„', 0x84),
    ('…', 0x85),
    ('†', 0x86),
    ('‡', 0x87),
    ('ˆ', 0x88),
    ('‰', 0x89),
    ('Š', 0x8a),
    ('‹', 0x8b),
    ('Œ', 0x8c),
    ('Ž', 0x8e),
    ('‘', 0x91),
    ('’', 0x92),
    ('“', 0x93),
    ('”', 0x94),
    ('•', 0x95),
    ('–', 0x96),
    ('—', 0x97),
    ('˜', 0x98),
    ('™', 0x99),
    ('š', 0x9a),
    ('›', 0x9b),
    ('œ', 0x9c),
    ('ž', 0x9e),
    ('Ÿ', 0x9f),
];
const MOJIBAKE_LEADS: [char; 4] = ['Ã', 'Â', 'Å', 'â'];
const INVISIBLE: [char; 8] = [
    '\u{200b}', '\u{200c}', '\u{200d}', '\u{200e}', '\u{200f}', '\u{2060}', '\u{feff}',
    '\u{ad}',
];

pub fn windows_1252(bytes: &[u8]) -> String {
    let special = |byte: u8| WINDOWS_1252.iter().find(|pair| pair.1 == byte);
    let character = |&byte: &u8| special(byte).map_or(char::from(byte), |pair| pair.0);
    bytes.iter().map(character).collect()
}

pub fn unmojibaked(text: &str) -> String {
    if !text.contains(MOJIBAKE_LEADS) {
        return text.to_string();
    }
    let byte = |character: char| {
        let latin = u8::try_from(u32::from(character)).ok();
        latin
            .or_else(|| WINDOWS_1252.iter().find(|pair| pair.0 == character).map(|p| p.1))
    };
    let bytes: Option<Vec<u8>> = text.chars().map(byte).collect();
    if let Some(decoded) = bytes.and_then(|bytes| String::from_utf8(bytes).ok()) {
        return decoded;
    }
    if !text.contains(' ') {
        return text.to_string();
    }
    text.split(' ').map(unmojibaked).collect::<Vec<_>>().join(" ")
}

fn is_elision(word: &str) -> bool {
    ELISIONS.contains(&word.to_lowercase().as_str())
}

fn with_tight_elisions(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut kept = String::with_capacity(text.len());
    let mut word = String::new();
    for (index, &character) in characters.iter().enumerate() {
        let after = characters.get(index + 1).copied().unwrap_or(' ');
        let before = index.checked_sub(1).map_or(' ', |before| characters[before]);
        let character = match character {
            '´' | '`' if before.is_alphabetic() && after.is_alphabetic() => '\'',
            other => other,
        };
        let elided = before == '\'' || before == '’';
        let skipped = character == ' '
            && elided
            && is_elision(word.trim_end_matches(['\'', '’']))
            && characters.get(index + 1).is_some_and(|next| next.is_alphabetic());
        if character.is_alphabetic() || APOSTROPHES.contains(&character) {
            word.push(character);
        } else {
            word.clear();
        }
        if !skipped {
            kept.push(character);
        }
    }
    kept
}

fn without_garbage(text: &str) -> String {
    let text = text.replace("\u{1b}p0", "").replace("\u{1b}s", "");
    let kept = text
        .chars()
        .filter(|character| !INVISIBLE.contains(character) && *character != '\u{fffd}')
        .filter(|character| !character.is_control() || character.is_whitespace());
    kept.collect()
}

/// Text of ASCII letters, digits and plain punctuation with single spaces.
fn is_plain(text: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b" ,.:;!?()-".contains(&byte);
    text.bytes().all(plain) && text.trim() == text && !text.contains("  ")
}

/// `InformaÇÃo` → `Informação`, but Irish `hÉireann` stays.
fn with_quiet_accents(word: &str) -> String {
    let letters: Vec<char> = word.chars().collect();
    let starts_small = letters.first().is_some_and(|letter| letter.is_lowercase());
    let is_mixed = letters.iter().any(char::is_ascii_lowercase);
    let first = if starts_small { 2 } else { 1 };
    let quiet = |(index, &letter): (usize, &char)| {
        let is_inside = index >= first && letters[index - 1].is_alphabetic();
        let before_capital = letters.get(index + 1).is_some_and(char::is_ascii_uppercase);
        let is_misplaced = is_mixed && is_inside && !before_capital;
        match letter {
            'Á' | 'Ã' | 'Ç' | 'É' | 'Ê' | 'Í' | 'Ñ' | 'Ó' | 'Ô' | 'Õ' | 'Ú'
                if is_misplaced =>
            {
                letter.to_lowercase().next().unwrap_or(letter)
            }
            _ => letter,
        }
    };
    letters.iter().enumerate().map(quiet).collect()
}

pub fn sanitized(text: &str) -> String {
    if is_plain(text) {
        return text.to_string();
    }
    let unescaped = catalog::unescaped(&unmojibaked(text));
    let unescaped =
        unescaped.replace("\\'", "'").replace("\\\"", "\"").replace('\\', " / ");
    let garbageless = without_garbage(&unescaped);
    let garbageless = INLINE_TAGS.replace_all(&garbageless, "");
    let garbageless = BLOCK_TAGS.replace_all(&garbageless, " ");
    let words: Vec<String> =
        garbageless.split_whitespace().map(with_quiet_accents).collect();
    with_tight_elisions(&words.join(" ")).nfc().collect()
}

pub fn clean(text: &str) -> String {
    let ogoneks = text.replace('\u{31c}', "\u{328}");
    sanitized(&ogoneks.replace('@', "")).trim().to_string()
}

pub fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

/// `Crimson River | Die Edens 5 |` → `Crimson River`: German publishers put advertising
/// after the title. `Gnam gnam|` is a misread `!`, and `Flash | back` a title.
pub fn without_advertising(title: &str) -> String {
    let head = title.strip_suffix('|').unwrap_or_default();
    if head.ends_with(char::is_alphabetic) && !head.contains('|') {
        return format!("{head}!");
    }
    let bare = title.trim_matches([' ', '|']);
    let parts = bare.split_once(" | ").filter(|(_, tail)| {
        let is_guide = STUDY_GUIDES.iter().any(|word| tail.contains(word));
        !is_guide && (tail.contains(' ') || title.ends_with('|'))
    });
    parts.map_or(bare, |(head, _)| head.trim_end()).to_string()
}

const STUDY_GUIDES: [&str; 4] = ["Summary", "Analysis", "Takeaways", "Study Guide"];

pub fn without_series(title: &str, series: &str) -> String {
    let head = title.get(..series.len()).unwrap_or_default();
    let rest = &title[head.len()..];
    let named = !series.is_empty() && head.to_lowercase() == series.to_lowercase();
    if !named || rest.trim_start().starts_with(char::is_alphabetic) {
        return title.to_string();
    }
    let separators = |character: char| {
        character.is_ascii_digit()
            || character.is_whitespace()
            || ".-–:,".contains(character)
    };
    match rest.trim_start_matches(separators) {
        "" => title.to_string(),
        remainder => capitalized(remainder),
    }
}

fn variants(title: &str) -> impl Iterator<Item = &str> {
    let tails = TITLE_SEPARATORS
        .iter()
        .filter_map(|separator| title.split_once(separator).map(|(_, tail)| tail));
    let heads = [" (", " oder "]
        .iter()
        .filter_map(|separator| title.split_once(separator).map(|(head, _)| head));
    let all = std::iter::once(title).chain(tails).chain(heads);
    all.filter(|variant| !variant.trim().is_empty())
}

fn heads(title: &str) -> impl Iterator<Item = &str> {
    let heads = [". ", "\u{1f}"]
        .iter()
        .filter_map(|separator| title.split_once(separator).map(|(head, _)| head));
    variants(title).chain(heads)
}

/// High numbers are mostly those of a publisher's series, unless the book is named like
/// its series, as the volumes of long manga are.
pub fn is_volume(volume: u16, series: &str, title: &str) -> bool {
    let is_serial = !series.is_empty() && match_key(series) == match_key(title);
    let last = if is_serial { MAX_SERIAL_VOLUME } else { MAX_VOLUME };
    (1..=last).contains(&volume)
}

fn volume_label(title: &str) -> Option<(&str, u16)> {
    let (rest, number) = title.rsplit_once(' ')?;
    let number = number.parse().ok()?;
    let head = VOLUME_WORDS.iter().find_map(|word| rest.strip_suffix(word))?;
    Some((head.trim_end_matches([' ', ',', '-', '–', ':']), number))
}

pub fn is_genre(title: &str) -> bool {
    let key = match_key(title);
    GENRE_TITLES.contains(&key.as_str()) || !key.contains(' ') && key.ends_with("roman")
}

pub fn is_numbered_genre(title: &str) -> bool {
    TITLE_SEPARATORS.iter().any(|separator| {
        let split = title.rsplit_once(separator);
        split.is_some_and(|(head, tail)| {
            head.ends_with(|c: char| c.is_ascii_digit()) && is_genre(tail)
        })
    })
}

pub fn first_number(text: &str) -> Option<u16> {
    let digits: String = text
        .chars()
        .skip_while(|character| !character.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn sentence_end(text: &str) -> usize {
    let ends_word = |at: usize| {
        let letters = text[..at].chars().rev().take(2);
        letters.filter(|character| character.is_alphabetic()).count() == 2
    };
    let mut ends = text.match_indices(". ").map(|(at, _)| at);
    ends.find(|&at| ends_word(at)).unwrap_or(text.len())
}

fn with_shared_surname(names: &str) -> String {
    let pair = names.split_once(" und ").or_else(|| names.split_once(" & "));
    let Some((given, partner)) = pair.filter(|(given, _)| !given.contains(' ')) else {
        return names.to_string();
    };
    let partner: Vec<&str> = partner.split_whitespace().collect();
    let named = partner.iter().all(|word| word.starts_with(char::is_uppercase));
    match partner.last() {
        Some(surname) if partner.len() > 1 && named => format!("{given} {surname}"),
        _ => names.to_string(),
    }
}

static INLINE_TAGS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)</?(?:b|bdo|em|i|small|span|strong|sub|sup|u)(?:\s[^<>]*)?>")
        .expect("inline tags")
});

static BLOCK_TAGS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)</?(?:br|div|p|pre|subtitle)(?:\s[^<>]*)?/?>").expect("block tags")
});

static DEGREES: LazyLock<Regex> = LazyLock::new(|| {
    let title = "Univ|Priv|Prof|DDr|Dr|Drs|Dra|Dipl|Ing|Mag|Mgr|MUDr|JUDr|PhDr|RNDr";
    let degree = format!(r"(?:{title})\.(?:-\p{{L}}+\.)*");
    let name = r"\p{Lu}[\p{L}.'’-]*\s+(?:(?:von|van|de|der|zu)\s+)*\p{Lu}";
    let pattern = format!(r"\b(?:{degree}\s*(?:(?:\p{{Ll}}+|E\.\s?h)\.\s*)*)+({name})");
    Regex::new(&pattern).expect("degree pattern")
});

/// `Prof. Dr. med. Mara Vell` → `Mara Vell`; `Dr. Seuss` stays.
pub fn without_degrees(statement: &str) -> Cow<'_, str> {
    DEGREES.replace_all(statement, "$1")
}

pub fn author_name(statement: &str) -> String {
    let statement = clean(statement);
    let statement = without_degrees(&statement);
    let first = statement.split(" ; ").next().unwrap_or_default();
    let lowered = first.to_lowercase();
    if PERFORMERS.iter().any(|role| lowered.contains(role)) {
        return String::new();
    }
    let first = first.split('[').next().unwrap_or_default();
    let first = first.rsplit(": ").next().unwrap_or_default();
    let first = with_shared_surname(&first[..sentence_end(first)]);
    let first = NAME_CUTS
        .iter()
        .fold(first.as_str(), |name, cut| name.split(cut).next().unwrap_or(name));
    let first = NAME_PREFIXES
        .iter()
        .fold(first, |name, prefix| name.strip_prefix(prefix).unwrap_or(name));
    let name = clean(first.trim_matches(['[', ']', ' ', '.']));
    let role = ROLES.contains(&name.to_lowercase().as_str());
    let usable =
        name.starts_with(char::is_uppercase) && name.len() <= MAX_NAME_BYTES && !role;
    if usable { normalized_name(&name) } else { String::new() }
}

const CJK_ROLE_SUFFIXES: [&str; 18] = [
    "責任編集",
    "編集代表",
    "著者代表",
    "編集",
    "監修",
    "執筆",
    "主編",
    "編著",
    "编著",
    "編",
    "编",
    "著",
    "譯",
    "译",
    "繪",
    "绘",
    "圖",
    "图",
];
/// Roles written as a word of their own after a name, as in `山田花子 漫`.
const CJK_ROLE_WORDS: [&str; 40] = [
    "漫",
    "作",
    "原案",
    "まんが",
    "マンガ",
    "劇",
    "コミック",
    "脚本",
    "原作",
    "ライター",
    "シナリオ",
    "編集",
    "編集協力",
    "責任編集",
    "校注",
    "編纂",
    "絵と",
    "ネーム",
    "構成",
    "作・構成",
    "撰",
    "校訂",
    "執筆",
    "全訳注",
    "企画",
    "企画編集",
    "訳注",
    "編",
    "著",
    "訳",
    "絵",
    "さく",
    "さく・え",
    "ぶん",
    "写真",
    "文・写真",
    "監修",
    "著者代表",
    "編集代表",
    "지음",
];
/// `and others` after a name.
const CJK_OTHERS: [&str; 8] =
    ["〔ほか〕", "〔ほか", "[ほか]", " ほか", "ほか", " 他", " 等", " 외"];
const AUTHOR_ROLES: [&str; 11] = [
    "hrsg",
    "hrsg.",
    "undifferentiated",
    "narrator",
    "illustrator",
    "translator",
    "editor",
    "author",
    "ed.",
    "eds.",
    "trans.",
];
const LEADING_ROLES: [&str; 14] = [
    "text",
    "edited",
    "compiled",
    "translated",
    "illustrated",
    "introduction",
    "foreword",
    "selected",
    "editor",
    "editors",
    "ed.",
    "hrsg.",
    "hrsg",
    "herausgegeben",
];
const ROLE_LINKS: [&str; 6] = ["by", "with", "von", "and", "-", ":"];
const NOT_NAME_WORDS: [&str; 4] = ["various", "collectif", "anonymous", "distributed"];
const SURNAME_TYPOS: usize = 1;
const LONG_SURNAME: usize = 7;
const LEGAL_SUFFIXES: [&str; 6] = ["ltd", "ltd.", "inc", "inc.", "s.a.", "gmbh"];
const NAME_SUFFIXES: [&str; 7] = ["jr", "sr", "ii", "iii", "iv", "esq", "phd"];
const NAME_PARTICLES: [&str; 14] = [
    "von", "van", "de", "der", "den", "da", "di", "du", "la", "le", "del", "zu", "af",
    "bin",
];
const NOT_PEOPLE: [&str; 13] = [
    "books",
    "publishing",
    "publishers",
    "publisher",
    "verlag",
    "förlag",
    "forlag",
    "editorial",
    "edizioni",
    "éditions",
    "editions",
    "kidkiddos",
    "time-life",
];
const NOT_NAMES: [&str; 81] = [
    "autor desconocido",
    "autori vari",
    "multiple authors",
    "no contributor",
    "no name",
    "not known",
    "not specified",
    "tba",
    "tbd",
    "to be announced",
    "various",
    "vv. aa",
    "v. v. a. a",
    "aa. vv",
    "aavv",
    "vvaa",
    "varios autores",
    "diversos autores",
    "varios",
    "collectif",
    "anonyme",
    "anonymus",
    "anónimo",
    "anonymous",
    "unknown",
    "none",
    "n/a",
    "dr",
    "prof",
    "text",
    "anon",
    "anonym",
    "germany",
    "sweden",
    "spain",
    "great britain",
    "france",
    "poland",
    "united states",
    "czech republic",
    "praca zbiorowa",
    "vários",
    "vários autores",
    "kolektif",
    "kolektiv",
    "komisyon",
    "collective",
    "colectivo",
    "diverse",
    "diversen",
    "diverse autoren",
    "staff",
    "author",
    "unknown author",
    "author unknown",
    "unnamed",
    "not available",
    "no author",
    "no author stated",
    "no author listed",
    "no author credited",
    "no author specified",
    "no author noted",
    "null",
    "undefined",
    "xxx",
    "desconocido",
    "inconnu",
    "unbekannt",
    "anoniem",
    "okänd",
    "tuntematon",
    "sine nomine",
    "bez autora",
    "autor",
    "verfasser",
    "autorenkollektiv",
    "коллектив авторов",
    "佚名",
    "편집부",
    "작자미상",
];
const ACRONYMS: [&str; 17] = [
    "aarp", "adac", "afnor", "anwb", "fao", "iaea", "ibm", "ieee", "insee", "nasa",
    "nato", "oecd", "unep", "unesco", "unicef", "who", "wto",
];
const ADDRESS_MARKS: [&str; 6] = ["www.", "http", ".com", ".org", ".net", "@"];
const TRANSLITERATION_MARKS: [char; 5] =
    ['\u{2b9}', '\u{2ba}', '\u{360}', '\u{361}', '\u{362}'];

fn is_bracketed_role(text: &str) -> bool {
    let kanji = |character: char| {
        crate::search::is_cjk(character) && !crate::search::is_kana(character)
            || character == '・'
    };
    (1..=3).contains(&text.chars().count()) && text.chars().all(kanji)
}

fn without_cjk_role(name: &str) -> &str {
    let name = name.trim_end();
    let others = CJK_OTHERS.iter().find_map(|others| name.strip_suffix(others));
    let mut name = others.unwrap_or(name).trim_end();
    while let Some((head, role)) =
        name.trim_end_matches(['〕', '］']).rsplit_once(['〔', '［'])
    {
        if !is_bracketed_role(role.trim()) {
            break;
        }
        name = head.trim_end();
    }
    while let Some((head, _)) =
        name.rsplit_once(' ').filter(|(_, word)| CJK_ROLE_WORDS.contains(word))
    {
        name = head.trim_end();
    }
    let han = |text: &str| text.chars().all(crate::search::is_cjk);
    let stripped = CJK_ROLE_SUFFIXES.iter().find_map(|role| name.strip_suffix(role));
    match stripped {
        Some(rest) if rest.chars().count() >= 3 && han(rest) => rest,
        _ => name,
    }
}

fn without_brackets(text: &str) -> String {
    let mut depth = 0usize;
    let mut kept = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => kept.push(character),
            _ => {}
        }
    }
    kept
}

fn is_word(word: &str, wanted: &str) -> bool {
    word.trim_end_matches('.').eq_ignore_ascii_case(wanted)
}

fn without_leading_roles(words: Vec<&str>) -> Vec<&str> {
    let lowered = |word: &&str| word.trim_end_matches(',').to_lowercase();
    if !words.first().is_some_and(|word| LEADING_ROLES.contains(&lowered(word).as_str()))
    {
        return words;
    }
    let is_role = |word: &&str| {
        let word = lowered(word);
        LEADING_ROLES.contains(&word.as_str()) || ROLE_LINKS.contains(&word.as_str())
    };
    words.into_iter().skip_while(is_role).collect()
}

/// `The British The British Library`: a run of two or more words given twice in a row.
fn without_repeated_run(mut words: Vec<&str>) -> Vec<&str> {
    let same = |left: &[&str], right: &[&str]| {
        left.iter().zip(right).all(|(one, other)| one.eq_ignore_ascii_case(other))
    };
    for length in (2..=words.len() / 2).rev() {
        let repeated = (0..=words.len() - 2 * length).find(|&start| {
            same(
                &words[start..start + length],
                &words[start + length..start + 2 * length],
            )
        });
        if let Some(start) = repeated {
            words.drain(start..start + length);
            return words;
        }
    }
    words
}

fn without_et_al(words: Vec<&str>) -> Vec<&str> {
    let mut kept = Vec::with_capacity(words.len());
    let mut index = 0;
    while index < words.len() {
        let word = words[index];
        let pair =
            is_word(word, "et") && words.get(index + 1).is_some_and(|w| is_word(w, "al"));
        index += if pair { 2 } else { 1 };
        if !pair && !is_word(word, "m.fl") {
            kept.push(word);
        }
    }
    kept
}

fn cased(word: &str, all_shouted: bool) -> String {
    let lowered = word.to_lowercase();
    if NAME_PARTICLES.contains(&lowered.as_str()) {
        return lowered;
    }
    let first_upper = word.chars().next().is_some_and(char::is_uppercase);
    if !all_shouted && first_upper {
        return word.to_string();
    }
    lowered.split('-').map(capitalized).collect::<Vec<_>>().join("-")
}

fn surname_words(last: &str) -> usize {
    let words = last.split_whitespace().map(str::to_lowercase);
    words.filter(|word| !NAME_PARTICLES.contains(&word.as_str()) && word != "y").count()
}

const GIVEN_NAMES: usize = 4;
/// Arabic names state the father and his fathers.
const ARABIC_GIVEN_NAMES: usize = 10;

fn is_arabic(text: &str) -> bool {
    text.chars().any(|letter| ('\u{620}'..='\u{64a}').contains(&letter))
}

fn inverted(name: &str) -> String {
    let Some((last, first)) = name.split_once([',', '،']) else {
        return name.to_string();
    };
    let (last, first) = (last.trim_end(), first.trim_start());
    let suffix =
        NAME_SUFFIXES.contains(&first.trim_end_matches('.').to_lowercase().as_str());
    let given = if is_arabic(first) { ARABIC_GIVEN_NAMES } else { GIVEN_NAMES };
    let plausible = surname_words(last) <= 3 && first.split_whitespace().count() <= given;
    if first.is_empty() || first.contains([',', '،']) || suffix || !plausible {
        return name.to_string();
    }
    format!("{first} {last}")
}

const SHOUTED_SURNAME: usize = 5;

pub fn spelling_quality(name: &str) -> (Reverse<usize>, usize) {
    let flaws = name.split_whitespace().filter(|word| {
        let letters: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
        let capitals = letters.iter().filter(|c| c.is_uppercase()).count();
        let shouted = letters.len() > 1 && capitals == letters.len() || capitals > 2;
        let doubled = matches!(letters.as_slice(), [_, second, third, ..]
            if second.is_uppercase() && third.is_lowercase());
        shouted || doubled || letters.len() > 2 && word.ends_with('.')
    });
    let accented =
        name.chars().filter(|c| c.is_alphabetic() && !c.is_ascii() || *c == '\'').count();
    (Reverse(flaws.count()), accented)
}

/// `Mira TOLLANDER` → `Mira Tollander`; short words like `APRN` may be a degree.
fn with_quiet_surname(name: String) -> String {
    let Some((given, last)) = name.rsplit_once(' ') else {
        return name;
    };
    let is_written = |word: &str| {
        let mut letters = word.chars();
        letters.next().is_some_and(char::is_uppercase)
            && letters.all(|letter| letter.is_lowercase() || ".-'".contains(letter))
    };
    let is_shouted = last.chars().count() >= SHOUTED_SURNAME
        && last.chars().all(char::is_uppercase)
        && !last.chars().all(|letter| "IVXLCDM".contains(letter))
        && last.to_lowercase().contains(['a', 'e', 'i', 'o', 'u', 'y']);
    if !is_shouted || !given.split(' ').all(is_written) {
        return name;
    }
    format!("{given} {}", cased(last, true))
}

pub fn normalized_name(raw: &str) -> String {
    let transliterated: String = clean(raw)
        .replace("<<", "")
        .replace(">>", "")
        .chars()
        .filter(|character| !TRANSLITERATION_MARKS.contains(character))
        .map(|character| match character {
            'ĭ' => 'i',
            'Ĭ' => 'I',
            other => other,
        })
        .collect();
    let head = transliterated.split(';').next().unwrap_or_default();
    let head = head.split(" pseud").next().unwrap_or_default();
    let head = head.split(" = ").next().unwrap_or_default();
    // `Block, Joel D./ Neumann, Kimberly` are two people.
    let pair =
        head.split_once('/').filter(|(one, two)| one.contains(',') && two.contains(','));
    let head = pair.map_or(head, |(first, _)| first);
    let head = without_cjk_role(head);
    let head = match head.trim_end().strip_suffix(", .") {
        Some(given_first) => given_first.replace(',', ""),
        None => head.to_string(),
    };
    let head = without_brackets(&head.replace("...", " "));
    let words = head
        .split_whitespace()
        .filter(|word| !word.chars().any(|character| character.is_ascii_digit()))
        .collect();
    let mut words = without_repeated_run(without_leading_roles(without_et_al(words)));
    while let Some(last) = words.last() {
        let lowered = last.trim_end_matches(',').to_lowercase();
        if !AUTHOR_ROLES.contains(&lowered.as_str())
            && !LEGAL_SUFFIXES.contains(&lowered.as_str())
        {
            break;
        }
        words.pop();
    }
    let joined = words.join(" ");
    let name = joined.trim_matches(|c: char| !c.is_alphanumeric() && !".'".contains(c));
    let last_word = name.rsplit(' ').next().unwrap_or_default();
    let abbreviated =
        last_word.len() <= 3 || NAME_SUFFIXES.contains(&last_word.trim_end_matches('.'));
    let name = if abbreviated { name } else { name.trim_end_matches('.') };
    let name = inverted(name);
    let letters = name.chars().filter(|character| character.is_alphabetic());
    let (total, shouted) = letters.fold((0, 0), |(total, shouted), character| {
        (total + 1, shouted + usize::from(character.is_uppercase()))
    });
    let lowered = name.to_lowercase();
    let lowered = lowered.trim_matches(['(', ')', '.']);
    let minimum = if name.is_ascii() { 3 } else { 2 };
    let rejected = total < minimum
        || NOT_NAMES.contains(&lowered)
        || lowered.split_whitespace().any(|word| NOT_NAME_WORDS.contains(&word))
        || ADDRESS_MARKS.iter().any(|mark| lowered.contains(mark))
        || lowered.split_whitespace().any(|word| NOT_PEOPLE.contains(&word))
        || name.len() > MAX_NAME_BYTES;
    if rejected {
        return String::new();
    }
    if ACRONYMS.contains(&lowered) {
        return lowered.to_uppercase();
    }
    let uniform = total > 3 && (shouted == total || shouted == 0);
    if !uniform {
        return with_quiet_surname(name);
    }
    let words: Vec<String> =
        name.split(' ').map(|word| cased(word, shouted == total)).collect();
    words.join(" ")
}

pub fn hash(parts: &[&[u8]]) -> u64 {
    let bytes = parts.iter().flat_map(|part| part.iter().chain(&[0xff]));
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

pub fn folded(text: &str) -> String {
    let marks =
        |character: &char| !unicode_normalization::char::is_combining_mark(*character);
    let quotes = |character: &char| !APOSTROPHES.contains(character);
    text.chars().filter(quotes).nfkd().filter(marks).nfc().collect()
}

pub fn match_key(title: &str) -> String {
    let words = tokenize(&folded(title));
    match words.split_first() {
        Some((first, rest)) if ARTICLES.contains(&first.as_str()) => rest.join(" "),
        _ => words.join(" "),
    }
}

pub fn spaceless_key(title: &str) -> String {
    tokenize(&folded(title)).concat()
}

pub fn name_key(name: &str) -> String {
    let mut words = tokenize(&folded(name));
    words.sort_unstable();
    words.join(" ")
}

/// Two spellings of one surname after the same given names, as in
/// `Jean Montclairé, Jean Montclairre`.
pub fn is_misspelt(name: &str, other: &str) -> bool {
    let [name, other] = [name, other].map(|name| tokenize(&folded(name)));
    let (Some((last, given)), Some((other_last, other_given))) =
        (name.split_last(), other.split_last())
    else {
        return false;
    };
    let length = last.chars().count().min(other_last.chars().count());
    let is_close = edit_distance(last, other_last, SURNAME_TYPOS) <= SURNAME_TYPOS;
    !given.is_empty() && given == other_given && length >= LONG_SURNAME && is_close
}

pub fn writer_key(name: &str) -> String {
    let ordered = match name.split_once(", ") {
        Some((last, first)) => format!("{first} {last}"),
        None => name.to_string(),
    };
    let mut words = tokenize(&folded(&ordered));
    words.retain(|word| !HONORIFICS.contains(&word.as_str()));
    let Some((last, given)) = words.split_last() else {
        return String::new();
    };
    let spelled = given.iter().find(|word| word.chars().nth(1).is_some());
    let first = spelled.or(given.first()).unwrap_or(last);
    format!("{last} {}", first.chars().next().unwrap_or_default())
}

/// Whether two names can be one person's: the same surname and initial, or the written out
/// words of one in the other (`Berg Anna`, `Anna Berg`).
pub fn names_agree(name: &str, other: &str) -> bool {
    is_name_within(name, other) || writer_key(name) == writer_key(other)
}

/// Whether the written out words of one name are all in the other, and more than one.
pub fn is_name_within(name: &str, other: &str) -> bool {
    let [own, others] = [name, other].map(|name| {
        let mut words = tokenize(&folded(name));
        words.retain(|word| word.chars().nth(1).is_some());
        words
    });
    let has_all = |words: &[String], known: &[String]| {
        words.len() > 1 && words.iter().all(|word| known.contains(word))
    };
    has_all(&own, &others) || has_all(&others, &own)
}

fn title_hash(writer: &str, title: &str) -> u64 {
    hash(&[b"title", writer.as_bytes(), match_key(title).as_bytes()])
}

fn thema_subject(code: &str, teen: bool) -> Option<&'static str> {
    let (_, general, teenage) =
        THEMA.iter().find(|(prefix, ..)| code.starts_with(prefix))?;
    Some(if teen { teenage } else { general })
}

#[derive(Default)]
struct Fields<'a> {
    about: &'a str,
    dropped: bool,
    languages: Vec<&'a str>,
    isbns: Vec<&'a str>,
    links: Vec<&'a str>,
    title: &'a str,
    original: &'a str,
    citations: Vec<&'a str>,
    authors: Vec<&'a str>,
    statement: &'a str,
    subtitle: &'a str,
    publisher: &'a str,
    issued: &'a str,
    extent: &'a str,
    carrier: &'a str,
    contents: Vec<&'a str>,
    binding: &'a str,
    genres: Vec<u16>,
    categories: Vec<&'a str>,
    thema: Vec<&'a str>,
    gnd_subjects: Vec<&'a str>,
    keywords: Vec<&'a str>,
    audiences: Vec<&'a str>,
    thesis: bool,
}

struct Reader {
    juvenile: bool,
    kid: bool,
    teen: bool,
    middle: bool,
    picture: bool,
}

impl<'a> Fields<'a> {
    fn read(&mut self, parent: &str, line: Line<'a>) {
        let Line { resource, text, .. } = line;
        match (parent, line.tag) {
            ("rdf:Description", "rdf:Description") => self.about = resource,
            ("rdf:type", "rdf:type") => {
                self.dropped |= DROPPED_TYPES.iter().any(|kind| resource.ends_with(kind));
            }
            ("bibo:isbn13" | "bibo:isbn10", _) => self.isbns.push(text),
            ("dcterms:language", _) => self.languages.push(resource),
            ("dc:title", _) if self.title.is_empty() => self.title = text,
            ("schema:exampleOfWork", "gndo:preferredName") => self.original = text,
            ("dcterms:bibliographicCitation", _) => self.citations.push(text),
            ("marcRole:aut" | "dcterms:creator", _) if resource.contains("/gnd/") => {
                self.authors.push(resource);
            }
            ("rdau:P60327", _) => self.statement = text,
            ("rdau:P60493", _) if self.subtitle.is_empty() => self.subtitle = text,
            ("dc:publisher", _) if self.publisher.is_empty() => self.publisher = text,
            ("dcterms:issued", _) => self.issued = text,
            ("isbd:P1053", _) => self.extent = text,
            ("dcterms:medium", _) => self.carrier = last_segment(resource),
            ("rdau:P60049", _) if resource.contains("RDAContentType") => {
                self.contents.push(last_segment(resource));
            }
            ("rdau:P60521", _) => self.binding = text,
            ("dcterms:isFormatOf", _) => self.links.push(last_segment(resource)),
            ("schema:genre", "skos:notation") => {
                self.genres.extend(text.parse::<u16>().ok())
            }
            ("dc:subject", _) => self.categories.push(text),
            ("dcterms:subject", _) if resource.contains("/thema/") => {
                self.thema.push(last_segment(resource));
            }
            ("dcterms:subject", _) if resource.contains("/gnd/") => {
                self.gnd_subjects.push(last_segment(resource));
            }
            ("dcterms:subject", "rdf:value") => self.keywords.push(text),
            ("dcterms:audience", _) => self.audiences.push(last_segment(resource)),
            ("rdau:P60489", _) => self.thesis = true,
            _ => {}
        }
    }

    fn has_genre(&self, range: std::ops::Range<u16>) -> bool {
        self.genres.iter().any(|genre| range.contains(genre))
    }

    fn has_thema(&self, prefixes: &[&str]) -> bool {
        let matches =
            |code: &&str| prefixes.iter().any(|prefix| code.starts_with(prefix));
        self.thema.iter().any(matches)
    }

    fn is_german(&self) -> bool {
        let german = Some(Source::Dnb.language());
        if self.languages.is_empty() {
            let local =
                self.isbns.iter().any(|isbn| catalog::isbn_language(isbn) == german);
            return local
                && catalog::detect_language(self.title)
                    .is_none_or(|found| Some(found) == german);
        }
        self.languages.iter().any(|code| catalog::target_language(code) == german)
    }

    fn topic(&self) -> Option<u8> {
        let mut dewey = self.categories.iter().filter(|category| category.len() == 3);
        dewey.find_map(|category| tags::dewey_topic(category))
    }

    fn form(&self) -> Option<&'static str> {
        let subtitle = self.subtitle.trim().trim_end_matches('.').to_lowercase();
        let named = DNB_FORMS.iter().find(|(form, _)| *form == subtitle);
        named.map(|&(_, subject)| subject)
    }

    fn is_life_story(&self) -> bool {
        self.has_thema(&["DN", "WQY"]) || self.categories.contains(&"920")
    }

    fn is_fiction(&self) -> bool {
        self.has_genre(100..200)
            || self.categories.contains(&"B")
            || self.has_thema(&["F"])
            || self.form().is_some_and(|subject| subject.starts_with("fiction"))
    }

    fn reader(&self) -> Reader {
        let ages: Vec<char> = self
            .thema
            .iter()
            .filter_map(|code| code.strip_prefix("5A")?.chars().next())
            .collect();
        let aged = |range: std::ops::RangeInclusive<char>| {
            ages.iter().any(|age| range.contains(age))
        };
        let kid = aged('B'..='M')
            || self.has_genre(250..260)
            || self.audiences.contains(&KID_AUDIENCE);
        let teen = aged('N'..='T')
            || self.has_genre(220..230)
            || self.has_genre(260..270)
            || self.audiences.contains(&TEEN_AUDIENCE);
        Reader {
            juvenile: kid
                || teen
                || self.has_genre(200..300)
                || self.categories.contains(&"K")
                || self.has_thema(&["Y"]),
            kid: kid && !teen,
            teen,
            middle: aged('J'..='M') && !teen,
            picture: self.has_thema(&["YB"]),
        }
    }

    fn format(&self) -> u8 {
        match () {
            _ if self.contents.contains(&"1013") => AUDIO,
            _ if self.contents.contains(&"1014") => COMIC,
            _ if self.carrier == "1018" => EBOOK,
            _ => format_of(self.binding.split(" : ").next().unwrap_or_default()),
        }
    }

    fn themes(&self) -> Vec<u16> {
        let gnd = self.gnd_subjects.iter().map(|id| format!("gnd:{id}"));
        let thema = self.thema.iter().map(|code| format!("thema:{code}"));
        let keywords = self.keywords.iter().map(|keyword| keyword.to_string());
        tags::themes_of(gnd.chain(thema).chain(keywords))
    }

    fn subjects(&self, reader: &Reader) -> Vec<&'static str> {
        let mapped =
            self.thema.iter().filter_map(|code| thema_subject(code, reader.teen));
        let mut subjects: Vec<&str> = mapped.chain(self.form()).collect();
        let base = match () {
            _ if self.has_genre(280..290) => Some("juvenile nonfiction"),
            _ if self.has_thema(&["DNXC"]) => Some("true crime"),
            _ if self.is_life_story() && !self.is_fiction() => {
                Some("biography & autobiography")
            }
            _ if reader.teen => Some("young adult fiction"),
            _ if reader.juvenile => Some("juvenile fiction"),
            _ if self.is_fiction() => Some("fiction"),
            _ => None,
        };
        subjects.extend(base);
        if reader.middle {
            subjects.push("middle grade");
        }
        subjects.sort_unstable();
        subjects.dedup();
        subjects
    }

    fn series(&self) -> (String, u16) {
        let parsed = self.citations.iter().find_map(|citation| {
            let cleaned = clean(citation);
            let (name, rest) = cleaned.split_once(" ; ")?;
            let volume = first_number(rest)?;
            let (name, _) = release::parse_series(&[name])?;
            is_volume(volume, &name, &clean(self.title)).then_some((name, volume))
        });
        parsed.unwrap_or_default()
    }

    fn is_merchandise(&self) -> bool {
        self.has_genre(290..300) || self.has_thema(&["YZ", "WZ", "YBG", "YBL", "YP"])
    }

    fn titled(&self) -> Option<(String, String, u16)> {
        let (series, volume) = self.series();
        let title = without_series(&clean(self.title), &series);
        if is_genre(&title) || is_numbered_genre(&title) {
            return None;
        }
        let Some((head, number)) = volume_label(&title) else {
            return Some((title, series, volume)).filter(|(title, ..)| !title.is_empty());
        };
        let (series, volume) = match series.is_empty() {
            true => (head.to_string(), number),
            false => (series, volume),
        };
        let numbered = !series.is_empty() && (1..=MAX_SERIAL_VOLUME).contains(&volume);
        numbered.then(|| (format!("{series} {volume}"), series, volume))
    }

    fn record(&self) -> Option<Record> {
        if self.dropped || self.thesis || self.is_merchandise() || !self.is_german() {
            return None;
        }
        let language = Source::Dnb.language();
        let mut isbns: Vec<u32> = Vec::new();
        let native = self.isbns.iter().filter(|isbn| !catalog::is_foreign_isbn(isbn));
        for key in native.filter_map(|isbn| catalog::isbn_key(isbn)) {
            if !isbns.contains(&key) {
                isbns.push(key);
            }
        }
        if isbns.is_empty() {
            return None;
        }
        let (title, series, volume) = self.titled()?;
        let title_text = clean(self.title);
        let gnd =
            self.authors.first().map(|author| format!("gnd:{}", last_segment(author)));
        let reader = self.reader();
        let format = self.format();
        let contributors = people::statement_credits(self.statement);
        let classes = Classes {
            classified: 1,
            picture: u16::from(reader.picture),
            juvenile: u16::from(reader.juvenile),
            comics: u16::from(self.has_thema(&["X"])),
            poetry: u16::from(self.has_thema(&["DC"]) || self.form() == Some("poetry")),
            drama: u16::from(self.has_thema(&["DD"])),
            kid: u16::from(reader.kid),
            teen: u16::from(reader.teen),
            young_picture: u16::from(reader.picture),
            topic: self.topic(),
            ..Classes::default()
        };
        Some(Record {
            source: Source::Dnb,
            id: record_id(last_segment(self.about))?,
            language,
            isbns,
            links: self.links.iter().filter_map(|link| record_id(link)).collect(),
            title,
            original: clean(self.original),
            series,
            volume,
            author: self
                .authors
                .iter()
                .find_map(|author| record_id(last_segment(author)))
                .unwrap_or(0),
            identifier: format!("dnb:{}", last_segment(self.about)),
            authority: gnd.as_ref().map_or(0, |id| hash(&[id.as_bytes()])),
            authorities: gnd.into_iter().collect(),
            name: author_name(self.statement),
            translators: people::translators(&contributors),
            contributors,
            year: dumps::year_of(self.issued),
            publisher: clean(self.publisher),
            format,
            pages: dumps::page_count(self.extent),
            price: price_of(self.binding),
            classes,
            subjects: self.subjects(&reader),
            themes: self.themes(),
            compilation: title_text.contains(" ; "),
            ..Record::default()
        })
    }
}

fn dnb_record(text: &str) -> Option<Record> {
    let mut fields = Fields::default();
    let mut parent = "";
    for line in text.lines().filter_map(Line::parse) {
        if line.depth <= 1 {
            parent = line.tag;
        }
        fields.read(parent, line);
    }
    fields.record()
}

fn root(parents: &mut [u32], mut node: u32) -> u32 {
    while parents[node as usize] != node {
        let grandparent = parents[parents[node as usize] as usize];
        parents[node as usize] = grandparent;
        node = grandparent;
    }
    node
}

fn union(parents: &mut [u32], left: u32, right: u32) {
    let (left, right) = (root(parents, left), root(parents, right));
    parents[left.max(right) as usize] = left.min(right);
}

type Generic = HashSet<(u64, usize)>;

fn subtitled(title: &str) -> Option<&str> {
    let split =
        SUBTITLE_SEPARATORS.iter().find_map(|separator| title.split_once(separator));
    split.map(|(head, _)| head).filter(|head| !head.trim().is_empty())
}

pub fn is_compilation_title(title: &str) -> bool {
    title.contains(" ; ") || title.contains(" / ")
}

/// How many records have a title. The Polish ISBN agency has a record for each format of a
/// book, other late sources and national libraries in foreign languages one for each
/// edition, they count as one. More would make the best known translations too common to be
/// joined by their original title.
#[derive(Default)]
struct Rarity {
    titles: HashMap<(u64, usize), u32>,
    pairs: HashMap<(u64, usize), u32>,
}

impl Rarity {
    fn of(records: &[Record]) -> Rarity {
        let mut rarity = Rarity::default();
        let is_late = |record: &&Record| {
            record.source.is_newcomer() || record.source.is_foreign(record.language)
        };
        let named = records.iter().filter(|record| !record.name.is_empty());
        let (late, early): (Vec<&Record>, Vec<&Record>) = named.partition(is_late);
        for record in early.iter().chain(&late) {
            let writer = writer_key(&record.name);
            let title = title_hash(&writer, &record.title);
            let known = rarity.titles.entry((title, record.language)).or_default();
            *known = if is_late(record) { (*known).max(1) } else { *known + 1 };
            if !record.original.is_empty() {
                let pair = hash(&[
                    &title.to_le_bytes(),
                    &original_key(&record.original).to_le_bytes(),
                ]);
                *rarity.pairs.entry((pair, record.language)).or_default() += 1;
            }
        }
        rarity
    }

    fn records(&self, writer: &str, title: &str, language: usize) -> u32 {
        let key = (title_hash(writer, title), language);
        self.titles.get(&key).copied().unwrap_or(0)
    }

    fn rare_subtitle_head<'a>(
        &self,
        record: &'a Record,
        writer: &str,
    ) -> Option<&'a str> {
        let head = subtitled(&record.title)?;
        let rare =
            self.records(writer, &record.title, record.language) < RARE_SUBTITLE_RECORDS;
        rare.then_some(head)
    }

    fn allows_original(&self, record: &Record, writer: &str) -> bool {
        if record.original.is_empty() {
            return false;
        }
        let title = title_hash(writer, &record.title);
        let pair =
            hash(&[&title.to_le_bytes(), &original_key(&record.original).to_le_bytes()]);
        let paired = self.pairs.get(&(pair, record.language)).copied().unwrap_or(0);
        let rare =
            self.records(writer, &record.title, record.language) < RARE_TITLE_RECORDS;
        rare || paired >= ORIGINAL_PAIR_RECORDS
    }

    fn is_compilation(&self, record: &Record) -> bool {
        let writer = writer_key(&record.name);
        let halves =
            COMPILATION_JOINS.iter().find_map(|join| record.title.split_once(join));
        halves.is_some_and(|(left, right)| {
            let known = |half: &str| {
                self.records(&writer, half, record.language) >= COMPILATION_HALF_RECORDS
            };
            known(left) && known(right)
        })
    }
}

fn generic_titles(records: &[Record]) -> Generic {
    let mut sources: HashMap<(u64, usize), Vec<u64>> = HashMap::new();
    let mut add = |key: (u64, usize), source: u64| {
        let known = sources.entry(key).or_default();
        if known.len() < GENERIC_TITLES && !known.contains(&source) {
            known.push(source);
        }
    };
    for record in records.iter().filter(|record| !record.name.is_empty()) {
        let writer = writer_key(&record.name);
        let language = record.language;
        let full = title_hash(&writer, &record.title);
        for variant in variants(&record.title).skip(1) {
            add((title_hash(&writer, variant), language), full);
        }
        for variant in variants(&record.original).filter(|_| !record.original.is_empty())
        {
            add((title_hash(&writer, variant), language), full);
        }
        if record.volume > 0 {
            add((full, language), hash(&[b"volume", &record.volume.to_le_bytes()]));
            add((record.volume_key(&writer), language), full);
        }
    }
    let generic = sources.into_iter().filter(|(_, known)| known.len() >= GENERIC_TITLES);
    generic.map(|(key, _)| key).collect()
}

fn grouped(records: &[Record], generic: &Generic, rarity: &Rarity) -> Vec<Vec<u32>> {
    let mut parents: Vec<u32> = (0..records.len() as u32).collect();
    let mut owners: HashMap<u64, u32> = HashMap::new();
    let positions: HashMap<(Source, u32), u32> = (0..)
        .zip(records)
        .map(|(index, record)| ((record.source, record.id), index))
        .collect();
    for (index, record) in (0..records.len() as u32).zip(records) {
        let links = record.links.iter().map(|&link| (record.source, link));
        let linked = links.filter_map(|link| positions.get(&link).copied());
        let mut others: Vec<u32> = linked.collect();
        let (isbns, titles) = record.keys(generic, rarity);
        for key in isbns {
            others.push(*owners.entry(key).or_insert(index));
        }
        for key in titles {
            let owner = *owners.entry(key).or_insert(index);
            if !record.conflicts(&records[owner as usize]) {
                others.push(owner);
            }
        }
        others.into_iter().for_each(|other| union(&mut parents, index, other));
    }
    let mut slots = vec![u32::MAX; records.len()];
    let mut groups: Vec<Vec<u32>> = Vec::new();
    for index in 0..records.len() as u32 {
        let top = root(&mut parents, index) as usize;
        if slots[top] == u32::MAX {
            slots[top] = groups.len() as u32;
            groups.push(Vec::new());
        }
        groups[slots[top] as usize].push(index);
    }
    groups
}

struct Holder {
    source: Source,
    volume: u16,
    titles: Vec<u64>,
}

/// ISBNs of sets: one library prints them on unrelated titles, or two on other volumes.
/// Libraries wording the title of one book differently do not make its ISBN shared.
fn shared_isbns(records: &[Record]) -> HashSet<u32> {
    let mut holders: HashMap<u32, Holder> = HashMap::new();
    let mut shared = HashSet::new();
    for record in records {
        let titles: Vec<u64> = record.titles().map(original_key).collect();
        for &isbn in &record.isbns {
            let holder = holders.entry(isbn).or_insert_with(|| Holder {
                source: record.source,
                volume: record.volume,
                titles: titles.clone(),
            });
            let same_library = holder.source == record.source;
            let volumes = [holder.volume, record.volume];
            let other_volume = !volumes.contains(&0) && volumes[0] != volumes[1];
            let is_other_title =
                !titles.iter().any(|title| holder.titles.contains(title));
            if is_other_title && (same_library || other_volume) {
                shared.insert(isbn);
            }
            if !same_library {
                holder.source = record.source;
                let fresh = titles.iter().filter(|title| !holder.titles.contains(title));
                let fresh: Vec<u64> = fresh.copied().collect();
                holder.titles.extend(fresh);
            }
        }
    }
    shared
}

fn have_one_title(record: &Record, other: &Record) -> bool {
    let keys = |record: &Record| -> HashSet<u64> {
        let titles = record.titles().chain(subtitled(&record.title));
        titles.map(original_key).collect()
    };
    !keys(record).is_disjoint(&keys(other))
        || Title::of(&record.title).is_like(&Title::of(&other.title))
}

/// Libraries describe a set under the title of its first volume, with the ISBNs of all.
/// An ISBN stays with the volume that has it alone.
fn drop_isbns_of_other_volumes(records: &mut [Record]) {
    let mut volumes: Vec<(u32, u32)> = (0..)
        .zip(records.iter())
        .filter(|(_, record)| record.isbns.len() == 1 && !record.name.is_empty())
        .map(|(index, record)| (record.isbns[0], index))
        .collect();
    volumes.sort_unstable();
    let known: &[Record] = records;
    let is_another = |record: &Record, isbn: u32| {
        let start = volumes.partition_point(|volume| volume.0 < isbn);
        let holders = volumes[start..].iter().take_while(|volume| volume.0 == isbn);
        let holders = holders.map(|&(_, index)| &known[index as usize]);
        let mut holders =
            holders.filter(|other| other.language == record.language).peekable();
        holders.peek().is_some() && holders.all(|other| !have_one_title(record, other))
    };
    let others = parallel::map(known, |record| -> Vec<u32> {
        let isbns = record.isbns.iter().copied().filter(|_| record.isbns.len() > 1);
        isbns.filter(|&isbn| is_another(record, isbn)).collect()
    });
    for (record, others) in records.iter_mut().zip(others) {
        record.isbns.retain(|isbn| !others.contains(isbn));
    }
}

fn drop_publisher_series(records: &mut [Record]) {
    let series_of =
        |record: &Record| (catalog::series_key(&record.series), record.language);
    let mut writers: HashMap<(String, usize), HashSet<String>> = HashMap::new();
    for record in records.iter().filter(|record| record.volume > 0) {
        if match_key(&record.title).contains(&match_key(&record.series)) {
            continue;
        }
        let names = writers.entry(series_of(record)).or_default();
        names.insert(writer_key(&record.name));
    }
    let many = |names: &HashSet<String>| names.len() >= PUBLISHER_SERIES_WRITERS;
    for record in records.iter_mut() {
        if writers.get(&series_of(record)).is_some_and(many) {
            record.series.clear();
            record.volume = 0;
        }
    }
}

pub fn most_common<T: Ord + Clone>(values: impl Iterator<Item = T>) -> Option<T> {
    let mut sorted: Vec<T> = values.collect();
    sorted.sort();
    let runs = sorted.chunk_by(|left, right| left == right);
    let best = runs.rev().max_by_key(|run| run.len())?;
    Some(best[0].clone())
}

pub fn aliases(
    previous: &[(u32, u32)],
    fresh: &[(u32, u32)],
    books: &[Book],
) -> Vec<(u32, u32)> {
    let known: BTreeMap<u32, u32> = previous.iter().chain(fresh).copied().collect();
    let is_live = |work: u32| books.binary_search_by_key(&work, |book| book.work).is_ok();
    let resolve = |mut target: u32| {
        for _ in 0..MAX_ALIAS_HOPS {
            match known.get(&target) {
                Some(&next) if next != target => target = next,
                _ => break,
            }
        }
        target
    };
    known
        .iter()
        .map(|(&from, &to)| (from, resolve(to)))
        .filter(|&(from, to)| from != to && !is_live(from))
        .collect()
}

pub fn with_merges(aliases: &[(u32, u32)], merged: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let targets: HashMap<u32, u32> = merged.iter().copied().collect();
    let end = |mut work: u32| {
        while let Some(&target) = targets.get(&work) {
            work = target;
        }
        work
    };
    let moved = merged.iter().chain(aliases).map(|&(from, to)| (from, end(to)));
    let mut all: Vec<(u32, u32)> = moved.collect();
    all.sort_by_key(|&(from, _)| from);
    all.dedup_by_key(|&mut (from, _)| from);
    all
}

/// Hands each record of the dump at `location` to `absorb` as soon as it is converted.
fn scan_source<T: Send>(
    sources: &[Source],
    location: &str,
    convert: impl Fn(Record) -> T + Sync,
    mut absorb: impl FnMut(T) + Send,
) {
    let joined = match sources[0] {
        Source::Libris => linked::libris_records(location),
        Source::Bnb => linked::bnb_records(location),
        Source::Nbt => linked::nbt_records(location),
        Source::Inventaire => inventaire::records(location),
        Source::Bne => marc::bne_records(location),
        source => {
            let parse = |bytes: &[u8]| {
                let parsed = sources.iter().filter_map(|source| source.parse(bytes));
                Some(parsed.map(&convert).collect::<Vec<T>>())
            };
            let files: Vec<&str> = location.split(',').collect();
            let absorb = Mutex::new(absorb);
            parallel::run(&files, LOADS, |file| {
                let reader = dumps::open_location(file, source.separator());
                dumps::scan_records(reader, source.separator(), parse, |parsed| {
                    let mut absorb = absorb.lock().expect("absorb records");
                    parsed.into_iter().for_each(&mut *absorb);
                });
            });
            return;
        }
    };
    joined.into_iter().map(convert).for_each(&mut absorb);
}

fn load_source(sources: &[Source], location: &str) -> Vec<Record> {
    let started = Instant::now();
    let mut records = Vec::new();
    scan_source(sources, location, |record| record, |record| records.push(record));
    let elapsed = started.elapsed();
    eprintln!("{location}: {} records in {elapsed:.0?}", records.len());
    records
}

fn interned(text: String) -> &'static str {
    static KNOWN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut known = KNOWN.lock().expect("interned texts");
    if let Some(found) = known.get(text.as_str()) {
        return found;
    }
    let leaked: &'static str = text.leak();
    known.insert(leaked);
    leaked
}

fn interned_texts<'a, D: Deserializer<'a>>(
    input: D,
) -> Result<Vec<&'static str>, D::Error> {
    let texts = Vec::<String>::deserialize(input)?;
    Ok(texts.into_iter().map(interned).collect())
}

fn interned_credits<'a, D: Deserializer<'a>>(
    input: D,
) -> Result<Vec<people::Credit>, D::Error> {
    let credits = Vec::<(String, String)>::deserialize(input)?;
    let interned = credits.into_iter().map(|(role, name)| (interned(role), name));
    Ok(interned.collect())
}

/// Cache file of the records parsed from `location`, named after the size and
/// modification time of its files: a changed dump gets a new name.
fn cache_file(sources: &[Source], location: &str, cache: &Path) -> PathBuf {
    let names: Vec<&str> = sources.iter().map(|source| source.name()).collect();
    let stamps: Vec<String> = location
        .split(',')
        .map(|file| {
            let stamp = std::fs::metadata(file)
                .and_then(|found| Ok((found.len(), found.modified()?)));
            format!("{file} {stamp:?}")
        })
        .collect();
    let stamp = hash(&[stamps.join("\n").as_bytes()]);
    cache.join(format!("{}-{stamp:016x}.jsonl", names.join("+")))
}

fn json_line(record: &Record) -> String {
    serde_json::to_string(record).expect("record json") + "\n"
}

fn write_cache(file: &Path, records: &[Record]) {
    let partial = file.with_extension("partial");
    let mut writer =
        BufWriter::new(File::create(&partial).expect("create library cache"));
    for chunk in records.chunks(CACHE_CHUNK) {
        let lines = parallel::map(chunk, json_line);
        let written = lines.iter().try_for_each(|line| writer.write_all(line.as_bytes()));
        written.expect("write library cache");
    }
    writer.flush().expect("write library cache");
    std::fs::rename(&partial, file).expect("keep library cache");
}

/// Removes the cache files `sources` wrote for dumps that have changed since.
fn remove_stale_caches(sources: &[Source], kept: &Path, cache: &Path) {
    let names: Vec<&str> = sources.iter().map(|source| source.name()).collect();
    let prefix = format!("{}-", names.join("+"));
    let entries = std::fs::read_dir(cache).into_iter().flatten().flatten();
    let paths = entries.map(|entry| entry.path());
    let named = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let hashed = name.strip_prefix(&prefix).and_then(|rest| rest.split_once('.'));
        hashed.is_some_and(|(stamp, _)| stamp.len() == 16)
    };
    let stale = paths.filter(|path| path != kept && named(path));
    stale.for_each(|path| std::fs::remove_file(path).expect("remove stale cache"));
}

/// Ends the name of an extract: the records of one dump, written by `extract`.
pub const EXTRACT: &str = ".records.gz";

/// Writes the records of the dump at `location` to `output`, which ends in `EXTRACT`.
pub fn extract(sources: &[Source], location: &str, output: &Path) -> usize {
    let partial = output.with_extension("partial");
    let file = BufWriter::new(File::create(&partial).expect("create extract"));
    let mut writer = GzEncoder::new(file, Compression::default());
    let mut count = 0;
    let convert = |record: Record| json_line(&record);
    scan_source(sources, location, convert, |line| {
        writer.write_all(line.as_bytes()).expect("write extract");
        count += 1;
    });
    let mut file = writer.finish().expect("write extract");
    file.flush().expect("write extract");
    std::fs::rename(&partial, output).expect("keep extract");
    count
}

type Kept<'a> = dyn Fn(&Record) -> bool + Sync + 'a;

fn read_records(file: &str, sources: &[Source], is_kept: &Kept) -> Vec<Record> {
    let mut records = Vec::new();
    let reader = dumps::open_location(file, b"\n");
    let parse = |line: &[u8]| {
        let mut record = serde_json::from_slice::<Record>(line).ok()?;
        record.drop_spare_room();
        (sources.contains(&record.source) && is_kept(&record)).then_some(record)
    };
    dumps::scan_records(reader, b"\n", parse, |record| records.push(record));
    eprintln!("{file}: {} records", records.len());
    records.shrink_to_fit();
    records
}

/// The records of `location`, parsed once for dumps that change rarely or never.
fn cached_source(
    sources: &[Source],
    location: &str,
    cache: &Path,
    is_kept: &Kept,
) -> Vec<Record> {
    if location.ends_with(EXTRACT) {
        return read_records(location, sources, is_kept);
    }
    if !sources[0].is_cached() {
        return load_source(sources, location);
    }
    let file = cache_file(sources, location, cache);
    if !file.exists() {
        let records = load_source(sources, location);
        std::fs::create_dir_all(cache).expect("create cache directory");
        write_cache(&file, &records);
        remove_stale_caches(sources, &file, cache);
        return records;
    }
    read_records(&file.to_string_lossy(), sources, is_kept)
}

#[derive(Default)]
pub struct Library {
    records: Vec<Record>,
    groups: Vec<Vec<u32>>,
    languages: Vec<usize>,
    by_work: HashMap<u32, Vec<u32>>,
    by_title: HashMap<u64, Vec<u32>>,
    originals: HashMap<u64, u32>,
    generic: Generic,
    rarity: Rarity,
    /// What late records that were not loaded say an ISBN costs.
    pub prices: HashMap<u32, String>,
    authorities: HashMap<u32, Vec<String>>,
    author_labels: HashMap<u32, Vec<(String, String)>>,
    newest: u16,
}

#[derive(Clone, Copy)]
pub struct Writer<'a> {
    pub id: u32,
    pub name: &'a str,
    pub birth: u16,
}

/// A pooled id for a book whose own id `taken` has for another one.
pub fn free_id(work: u32, taken: &FxHashSet<u32>) -> u32 {
    let (base, size) = POOLED_IDS;
    let mut pooled = (1..size).map(|step| synthetic(base + (work % size + step) % size));
    pooled.find(|id| !taken.contains(id)).expect("a free id")
}

/// Keeps the smallest text, as records arrive in any order and builds must repeat.
fn keep_price(prices: &mut HashMap<u32, String>, record: &Record) {
    let Some(price) = record.stated_price() else {
        return;
    };
    for &isbn in &record.isbns {
        let kept = prices.entry(isbn).or_insert_with(|| price.clone());
        if price < *kept {
            kept.clone_from(&price);
        }
    }
}

fn disagrees(known: &[String], found: &[String]) -> bool {
    let scheme = |id: &String| id.split(':').next().unwrap_or_default().to_string();
    let shared = found.iter().any(|id| known.contains(id));
    let clash = found.iter().any(|id| known.iter().any(|own| scheme(own) == scheme(id)));
    clash && !shared
}

fn separate_collisions(records: &mut [Record]) {
    let mut taken = HashSet::new();
    for record in records.iter_mut() {
        let (base, size) = match record.source.is_pooled(record.language) {
            true => POOLED_IDS,
            false => record.source.id_range(),
        };
        while !taken.insert(record.id) {
            record.id = base + record.id.wrapping_sub(base).wrapping_add(1) % size;
        }
    }
}

pub struct Outcome {
    pub aliases: Vec<Vec<(u32, u32)>>,
    pub enriched: [usize; LANGUAGE_COUNT],
    pub added: [usize; LANGUAGE_COUNT],
    pub details: HashMap<u32, Details>,
}

#[derive(Default)]
pub struct Details {
    pub original: String,
    pub original_language: String,
    pub series: String,
    pub volume: u16,
    pub authorities: Vec<String>,
    /// The name `authorities` belong to, empty when the record names nobody.
    pub writer: String,
    pub translators: Vec<(usize, String)>,
    pub contributors: Vec<(usize, people::Credit)>,
    pub editions: Vec<(usize, Edition)>,
    pub descriptions: Vec<(usize, String)>,
    pub records: u32,
    pub originals: Vec<(String, u32)>,
    pub compilation: bool,
}

fn original_votes(records: &[&Record]) -> Vec<(String, u32)> {
    let mut keys: Vec<String> = records
        .iter()
        .map(|record| match_key(&record.original))
        .filter(|key| !key.is_empty())
        .collect();
    keys.sort_unstable();
    let mut votes: Vec<(String, u32)> = keys
        .chunk_by(|left, right| left == right)
        .map(|same| (same[0].clone(), same.len() as u32))
        .collect();
    votes.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    votes
}

fn common(values: impl Iterator<Item = String>) -> String {
    most_common(values.filter(|value| !value.is_empty())).unwrap_or_default()
}

/// Distinct values of each record language, at most `cap` per language: a work's library
/// records span catalogues, its translators and editions belong to one.
fn per_language<T: PartialEq>(
    values: impl Iterator<Item = (usize, T)>,
    cap: usize,
) -> Vec<(usize, T)> {
    let mut kept: Vec<(usize, T)> = Vec::new();
    for value in values {
        let used = kept.iter().filter(|(language, _)| *language == value.0).count();
        if used < cap && !kept.contains(&value) {
            kept.push(value);
        }
    }
    kept
}

/// One edition per ISBN and language, with what all its records know.
fn merged_editions(
    editions: impl Iterator<Item = (usize, Edition)>,
) -> Vec<(usize, Edition)> {
    let mut places: HashMap<(usize, String), usize> = HashMap::new();
    let mut merged: Vec<(usize, Edition)> = Vec::new();
    for (language, edition) in editions {
        let place =
            *places.entry((language, edition.isbn.clone())).or_insert(merged.len());
        match merged.get_mut(place) {
            Some((_, known)) => known.fill(edition),
            None => merged.push((language, edition)),
        }
    }
    merged
}

impl Details {
    fn of(records: &[&Record]) -> Details {
        let compilations = records.iter().filter(|record| record.compilation).count();
        let singles: Vec<&Record> =
            records.iter().copied().filter(|record| !record.compilation).collect();
        let voters = if singles.is_empty() { records } else { &singles };
        let numbered = voters.iter().filter(|record| record.volume > 0);
        let (series, volume) =
            most_common(numbered.map(|record| (&record.series, record.volume)))
                .map_or((String::new(), 0), |(series, volume)| (series.clone(), volume));
        let writer = records.iter().find(|record| !record.authorities.is_empty());
        let translators = records.iter().flat_map(|record| {
            let names = record.translators.iter();
            names.map(|name| (record.language, name.clone()))
        });
        let contributors = records.iter().flat_map(|record| {
            let credits = record.contributors.iter();
            credits.map(|credit| (record.language, credit.clone()))
        });
        let editions = records.iter().flat_map(|record| {
            let language = language_code(record.language);
            let price = record.stated_price().unwrap_or_default();
            record.isbns.iter().map(move |&isbn| {
                let edition = Edition {
                    year: record.year,
                    publisher: catalog::publisher_name(&record.publisher),
                    isbn: catalog::isbn13(isbn),
                    format: record.format,
                    pages: record.pages,
                    identifier: record.identifier.clone(),
                    language: language.clone(),
                    price: price.clone(),
                    ..Edition::default()
                };
                (record.language, edition)
            })
        });
        let translated = voters.iter().filter(|record| {
            let original = match_key(&record.original);
            !original.is_empty() && original != match_key(&record.title)
        });
        Details {
            original: common(translated.map(|record| record.original.clone())),
            original_language: common(
                records.iter().map(|r| r.original_language.clone()),
            ),
            series,
            volume,
            writer: writer.map_or_else(String::new, |record| record.name.clone()),
            authorities: writer
                .map_or_else(Vec::new, |record| record.authorities.clone()),
            translators: per_language(translators, MAX_TRANSLATORS),
            contributors: per_language(contributors, people::MAX_CONTRIBUTORS),
            editions: per_language(merged_editions(editions).into_iter(), EDITION_CAP),
            descriptions: best_descriptions(records),
            records: records.len() as u32,
            originals: original_votes(voters),
            compilation: compilations * 2 > records.len(),
        }
    }
}

fn best_descriptions(records: &[&Record]) -> Vec<(usize, String)> {
    let mut scored: Vec<(i64, usize, String)> = records
        .iter()
        .filter(|record| !record.description.is_empty())
        .filter_map(|record| {
            let text = catalog::clean_description(&record.description);
            let score = catalog::description_score(&text, &record.title)?;
            let cataloguing = record.source.language();
            let fallback = (record.language == cataloguing).then_some(cataloguing);
            let language = catalog::detect_language(&text).or(fallback)?;
            Some((score, language, text))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
    let mut chosen: Vec<(usize, String)> = Vec::new();
    for (_, language, text) in scored {
        if !chosen.iter().any(|(known, _)| *known == language) {
            chosen.push((language, text));
        }
    }
    chosen
}

struct Placed {
    work: u32,
    group: usize,
}

fn each<'a>(records: &'a [Record], group: &'a [u32]) -> impl Iterator<Item = &'a Record> {
    group.iter().map(|&index| &records[index as usize])
}

fn original_key(original: &str) -> u64 {
    hash(&[match_key(original).as_bytes()])
}

/// Whether someone born in `birth` can have a book printed in `year`: a namesake wrote
/// what came out before their childhood ended.
pub fn is_grown(birth: u16, year: u16) -> bool {
    birth == 0 || year == 0 || year >= birth + MIN_WRITER_AGE
}

const MIN_WRITER_AGE: u16 = 10;

/// The most read author of each name in `books`, and of what Wikidata calls them in other
/// languages if that is the name of one of them only.
fn named_authors(
    books: &[Book],
    authors: &Authors,
    labels: &HashMap<u32, Vec<(String, String)>>,
) -> HashMap<String, u32> {
    let mut counts: HashMap<u32, u32> = HashMap::new();
    for book in books.iter().filter(|book| is_open_library(book.work)) {
        for &author in &book.authors {
            *counts.entry(author).or_default() += 1 + book.signal.readers();
        }
    }
    let mut labelled: HashMap<String, Option<u32>> = HashMap::new();
    for &author in counts.keys() {
        for (_, label) in labels.get(&author).into_iter().flatten() {
            let known = labelled.entry(name_key(label)).or_insert(Some(author));
            *known = known.filter(|&known| known == author);
        }
    }
    let mut best: HashMap<String, (u32, Reverse<u32>)> = HashMap::new();
    for (author, count) in counts {
        let Some(known) = authors.get(author) else {
            continue;
        };
        let entry = best.entry(name_key(known.name)).or_insert((count, Reverse(author)));
        *entry = (*entry).max((count, Reverse(author)));
    }
    let labelled = labelled.into_iter();
    let mut named: HashMap<String, u32> =
        labelled.filter_map(|(name, author)| Some((name, author?))).collect();
    named.extend(best.into_iter().map(|(name, (_, Reverse(author)))| (name, author)));
    named.remove("");
    named
}

fn usable_isbns(records: &[Record]) -> impl Iterator<Item = u32> {
    let usable = records.iter().filter(|record| record.is_usable());
    usable.flat_map(|record| record.isbns.iter().copied())
}

impl Library {
    /// Loads at most `LOADS` dumps at a time; sources reading the same files share a scan.
    /// Late records mostly repeat the others, so they follow one dump after the other, each
    /// with only the records that have an ISBN no dump before it has. Pooled records also
    /// need an author, there are too many of them.
    pub fn load(
        sources: &[(Source, String)],
        languages: &[usize],
        cache: &Path,
    ) -> Library {
        let mut dumps: Vec<(Vec<Source>, &str)> = Vec::new();
        for (source, location) in sources {
            match dumps.iter_mut().find(|(_, known)| known == location) {
                Some((sharing, _)) => sharing.push(*source),
                None => dumps.push((vec![*source], location)),
            }
        }
        let early = dumps.iter().filter(|(sources, _)| sources[0].has_early());
        let early: Vec<_> = early.collect();
        let mut loaded = parallel::run(&early, LOADS, |(sources, location)| {
            cached_source(sources, location, cache, &|record| !record.is_late())
        });
        let mut known: HashSet<u32> =
            loaded.iter().flat_map(|part| usable_isbns(part)).collect();
        let mut late = dumps;
        late.retain(|(sources, _)| sources[0].has_late());
        late.sort_by_key(|(sources, _)| {
            (!sources[0].came_late(), sources[0].max(NEWEST))
        });
        let prices = Mutex::new(HashMap::new());
        for (sources, location) in late {
            let part = cached_source(&sources, location, cache, &|record| {
                let is_wanted = languages.contains(&record.language);
                let pooled = record.source.is_pooled(record.language);
                let is_kept = record.is_late()
                    && (!pooled || record.is_usable() && is_wanted)
                    && record.isbns.iter().any(|isbn| !known.contains(isbn));
                if record.is_late() && !is_kept && is_wanted {
                    keep_price(&mut prices.lock().expect("prices"), record);
                }
                is_kept
            });
            known.extend(usable_isbns(&part));
            loaded.push(part);
        }
        loaded.sort_by_key(|part| Reverse(part.len()));
        let parts = loaded.into_iter();
        let records = parts.reduce(|mut records, part| {
            records.extend(part);
            records
        });
        let library = Library::from_records(records.unwrap_or_default());
        Library { prices: prices.into_inner().expect("prices"), ..library }
    }

    fn from_records(mut records: Vec<Record>) -> Library {
        records.sort_unstable_by(|left, right| {
            let key = |record: &Record| (record.source, record.id);
            (key(left), &left.identifier).cmp(&(key(right), &right.identifier))
        });
        for record in records.iter_mut().filter(|record| record.title.contains('|')) {
            record.title = without_advertising(&record.title);
        }
        records.dedup_by(|later, earlier| {
            let key = |record: &Record| (record.source, record.id);
            key(later) == key(earlier) && later.identifier == earlier.identifier
        });
        separate_collisions(&mut records);
        let shared = shared_isbns(&records);
        for record in &mut records {
            record.isbns.retain(|isbn| !shared.contains(isbn));
        }
        drop_isbns_of_other_volumes(&mut records);
        records.retain(|record| !record.isbns.is_empty());
        for record in &mut records {
            record.year = dumps::plausible_year(record.year, true, record.format);
            record.joins_only |= catalog::is_essay_mill(&record.publisher);
        }
        drop_publisher_series(&mut records);
        let rarity = Rarity::of(&records);
        for record in &mut records {
            record.compilation |= rarity.is_compilation(record);
        }
        let generic = generic_titles(&records);
        let groups = grouped(&records, &generic, &rarity);
        let languages = groups
            .iter()
            .map(|group| most_common(each(&records, group).map(|record| record.language)))
            .map(|language| language.unwrap_or(0))
            .collect();
        let mut originals: HashMap<u64, u32> = HashMap::new();
        for group in &groups {
            let named =
                each(&records, group).filter(|record| !record.original.is_empty());
            let keys: HashSet<u64> =
                named.map(|record| original_key(&record.original)).collect();
            keys.into_iter().for_each(|key| *originals.entry(key).or_default() += 1);
        }
        let newest = records.iter().map(|record| record.year).max().unwrap_or(0);
        eprintln!("libraries: {} records, {} works", records.len(), groups.len());
        Library {
            records,
            groups,
            languages,
            originals,
            generic,
            rarity,
            newest,
            ..Library::default()
        }
    }

    pub fn link_authors(&mut self, authorities: HashMap<u32, Vec<String>>) {
        self.authorities = authorities;
    }

    /// Names of Open Library authors in other languages and scripts.
    pub fn name_authors(&mut self, labels: HashMap<u32, Vec<(String, String)>>) {
        self.author_labels = labels;
    }

    fn members(&self, group: usize) -> impl Iterator<Item = &Record> {
        each(&self.records, &self.groups[group])
    }

    pub fn match_editions(&mut self, isbns: &Isbns) {
        if self.groups.is_empty() {
            return;
        }
        let mut owners: HashMap<u32, u32> = HashMap::new();
        for group in 0..self.groups.len() {
            for &isbn in self.members(group).flat_map(|record| &record.isbns) {
                owners.entry(isbn).or_insert(group as u32);
            }
        }
        let mut votes: HashMap<(u32, u32), u32> = HashMap::new();
        for (work, isbn) in isbns.entries() {
            if let Some(&group) = owners.get(&isbn) {
                *votes.entry((group, work)).or_default() += 1;
            }
        }
        let mut ranked: Vec<((u32, u32), u32)> = votes.into_iter().collect();
        ranked.sort_unstable_by_key(|&((group, work), count)| {
            (group, Reverse(count), work)
        });
        for best in ranked.chunk_by(|left, right| left.0.0 == right.0.0) {
            let ((group, work), _) = best[0];
            self.by_work.entry(work).or_default().push(group);
        }
        let mut keys = Vec::new();
        for group in 0..self.groups.len() {
            for record in self.members(group) {
                let writer = writer_key(&record.name);
                let titles = record.joinable_titles(&self.rarity);
                let hashed = titles.map(|title| title_hash(&writer, title));
                let language = record.language;
                let specific =
                    hashed.filter(|&key| !self.generic.contains(&(key, language)));
                keys.extend(specific.map(|key| (key, group as u32)));
            }
        }
        for (key, group) in keys {
            let groups = self.by_title.entry(key).or_default();
            if groups.last() != Some(&group) {
                groups.push(group);
            }
        }
        eprintln!(
            "libraries: {} works matched by ISBN, {} title keys",
            self.by_work.len(),
            self.by_title.len()
        );
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub fn claim(&self, work: u32, titles: &[&str], writer: Option<Writer>) -> Vec<u32> {
        let mut groups = self.by_work.get(&work).cloned().unwrap_or_default();
        if let Some(writer) = writer.filter(|_| !self.by_title.is_empty()) {
            groups.extend(self.title_claims(titles, &writer));
        }
        groups.sort_unstable();
        groups.dedup();
        groups
    }

    /// The name of a writer and the names Wikidata has in other languages and scripts.
    fn names_of<'a>(&'a self, writer: &Writer<'a>) -> Vec<&'a str> {
        let labels = self.author_labels.get(&writer.id).into_iter().flatten();
        let labels = labels.map(|(_, label)| label.as_str());
        std::iter::once(writer.name).chain(labels).collect()
    }

    fn title_claims(&self, titles: &[&str], writer: &Writer) -> Vec<u32> {
        let known = self.authorities.get(&writer.id).map_or(&[][..], Vec::as_slice);
        let weak = known.is_empty() && writer.birth == 0;
        let names = self.names_of(writer);
        let mut keys: Vec<String> = names.iter().map(|name| writer_key(name)).collect();
        keys.retain(|key| !key.is_empty());
        keys.sort_unstable();
        keys.dedup();
        let names: HashSet<String> = names.iter().map(|name| name_key(name)).collect();
        let usable = titles.iter().filter(|title| !is_compilation_title(title));
        let hashes = usable.flat_map(|title| heads(title)).flat_map(|title| {
            let hashed = keys.iter().map(move |key| title_hash(key, title));
            hashed.collect::<Vec<u64>>()
        });
        let found = hashes.filter_map(|hash| self.by_title.get(&hash)).flatten().copied();
        let fits = |&group: &u32| self.fits(group as usize, &names, known, weak);
        found.filter(fits).collect()
    }

    fn fits(
        &self,
        group: usize,
        names: &HashSet<String>,
        known: &[String],
        weak: bool,
    ) -> bool {
        let mut named = self.members(group).filter(|record| !record.name.is_empty());
        let Some(record) = named.next() else {
            return false;
        };
        let same_name = names.contains(&name_key(&record.name));
        !disagrees(known, &record.authorities) && (!weak || same_name)
    }

    pub fn facts(&self, groups: &[u32]) -> Facts {
        let mut facts = Facts::default();
        let records = groups.iter().flat_map(|&group| self.members(group as usize));
        records.for_each(|record| facts.absorb(&record.facts()));
        facts
    }

    pub fn themes(&self, groups: &[u32]) -> Vec<u16> {
        let records = groups.iter().flat_map(|&group| self.members(group as usize));
        records.flat_map(|record| record.themes.iter().copied()).collect()
    }

    pub fn subjects(&self, groups: &[u32]) -> Vec<&'static str> {
        let records = groups.iter().flat_map(|&group| self.members(group as usize));
        let mut subjects: Vec<&str> =
            records.flat_map(|record| record.subjects.iter().copied()).collect();
        subjects.sort_unstable();
        subjects.dedup();
        subjects
    }

    fn series(&self, group: usize) -> &str {
        let named = self.members(group).filter(|record| record.volume > 0);
        most_common(named.map(|record| record.series.as_str())).unwrap_or_default()
    }

    fn any_series(&self, group: usize) -> &str {
        let named = self.members(group).filter(|record| !record.series.is_empty());
        let numbered = Some(self.series(group)).filter(|series| !series.is_empty());
        numbered
            .or_else(|| most_common(named.map(|record| record.series.as_str())))
            .unwrap_or_default()
    }

    fn title(&self, group: usize) -> String {
        let series = self.series(group);
        let titles: Vec<String> = self
            .members(group)
            .map(|record| without_series(&record.title, series))
            .collect();
        let key = most_common(titles.iter().map(|title| match_key(title)));
        let mut matching = titles.into_iter();
        let found = matching.find(|title| key.as_ref() == Some(&match_key(title)));
        found.unwrap_or_default()
    }

    fn cover(&self, group: usize) -> Option<LibraryCover> {
        let printed = |record: &&Record| record.format & (EBOOK | AUDIO | COMIC) == 0;
        let newest = |record: &&Record| (record.year, Reverse(record.id));
        let covered: Vec<&Record> =
            self.members(group).filter(|record| record.cover_key().is_some()).collect();
        let best = covered.iter().copied().filter(printed).max_by_key(newest);
        let record = best.or_else(|| covered.into_iter().max_by_key(newest))?;
        Some(LibraryCover {
            source: record.source.cover(),
            key: record.cover_key()?,
            language: self.languages[group],
        })
    }

    fn writer(&self, group: usize) -> Option<&Record> {
        let named = self.members(group).filter(|record| record.author > 0);
        let mut named = named.filter(|record| !record.name.is_empty());
        named.next()
    }

    fn score(&self, group: usize) -> f32 {
        let formats = self
            .members(group)
            .map(|record| if record.format == 0 { PAPERBACK } else { record.format })
            .fold(0, |all, format| all | format);
        let editions = self.groups[group].len() as f32;
        let translations = self
            .members(group)
            .filter(|record| !record.original.is_empty())
            .filter_map(|record| self.originals.get(&original_key(&record.original)))
            .max()
            .copied()
            .unwrap_or(0);
        let series = self.members(group).any(|record| record.volume > 0);
        let latest = self.members(group).map(|record| record.year).max();
        let age = f32::from(self.newest.saturating_sub(latest.unwrap_or(0)));
        let recency = (1.0 - age / RECENT_YEARS).clamp(0.0, 1.0);
        MIN_SCORE
            + 20.0 * (formats.count_ones() as f32).ln_1p()
            + 15.0 * editions.ln_1p()
            + 20.0 * (translations as f32).ln_1p()
            + if series { 15.0 } else { 0.0 }
            + 10.0 * recency
    }

    /// Language and score of the groups that are books of their own by `writer`.
    pub fn books_by(&self, groups: &[u32], writer: &Writer) -> Vec<(usize, f32)> {
        let names = self.names_of(writer).into_iter().map(writer_key);
        let names: HashSet<String> = names.filter(|key| !key.is_empty()).collect();
        let groups = groups.iter().map(|&group| group as usize);
        let own = groups.filter(|&group| {
            let written = |record: &Record| names.contains(&writer_key(&record.name));
            self.writer(group).is_some_and(written)
                && self.members(group).any(|record| !record.joins_only)
        });
        own.map(|group| (self.languages[group], self.score(group))).collect()
    }

    /// Whether a group names the author of `book` and its title as the original one.
    /// Without an original only English titles tell, others may be those of a stray copy.
    fn is_original_of(&self, book: &Book, group: usize, authors: &Authors) -> bool {
        let stated = |text: fn(&Record) -> &str| {
            let texts = self.members(group).map(text);
            most_common(texts.filter(|text| !text.is_empty()))
        };
        let is_english = self.languages[group] == 0;
        let original = stated(|record| &record.original)
            .or_else(|| stated(|record| &record.title).filter(|_| is_english));
        let title = match_key(&book.title) + " ";
        let opens = |name: &str| title.starts_with(&(match_key(name) + " "));
        if !original.is_some_and(|original| variants(original).any(opens)) {
            return false;
        }
        let writer = book.authors.first().and_then(|&id| {
            authors.get(id).map(|author| Writer { id, name: author.name, birth: 0 })
        });
        writer.is_some_and(|writer| {
            let names = self.names_of(&writer).into_iter().map(writer_key);
            let names: HashSet<String> = names.collect();
            self.members(group).any(|record| names.contains(&writer_key(&record.name)))
        })
    }

    /// Open Library names some works by a translation, `La meta` for `The Goal`. That is no
    /// other title than the one a record states.
    fn is_comparable(&self, book: &Book, group: usize) -> bool {
        let languages = self.members(group).map(|record| &record.original_language);
        let stated = most_common(languages.filter(|language| !language.is_empty()));
        let stated = stated.and_then(|language| catalog::target_language(language));
        let stated = stated.unwrap_or(crate::language_index("en"));
        catalog::is_mostly_latin(&book.title)
            && (known_title(book).is_some()
                || !catalog::is_foreign_title(&book.title, stated))
    }

    /// The work each group belongs to: of those claiming it the one with the title it
    /// states, else with its ISBNs, else with the most readers. Open Library has the ISBNs
    /// of many translations under a stray copy nobody reads.
    fn winners(&self, books: &[Book], authors: &Authors) -> Vec<Option<usize>> {
        let mut winners: Vec<Option<usize>> = vec![None; self.groups.len()];
        let rank = |index: usize, group: u32, language: usize| {
            let book = &books[index];
            let by_isbn = self.by_work.get(&book.work);
            let by_isbn = by_isbn.is_some_and(|groups| groups.contains(&group));
            let claimed =
                book.claim.as_ref().map_or(0.0, |claim| claim.scores.of(language));
            let readers = book.signal.readers();
            let group = group as usize;
            let is_unclear =
                by_isbn && readers >= ISBN_READERS && !self.is_comparable(book, group);
            let is_original = is_unclear
                || readers >= TITLE_READERS && self.is_original_of(book, group, authors);
            (
                is_original,
                by_isbn && readers >= ISBN_READERS && !is_original,
                readers,
                book.eligible.contains(language),
                by_isbn,
                claimed,
                Reverse(book.work),
            )
        };
        for (index, book) in books.iter().enumerate() {
            let Some(claim) = &book.claim else { continue };
            for &group in &claim.groups {
                let language = self.languages[group as usize];
                let slot = &mut winners[group as usize];
                let better = slot.is_none_or(|known| {
                    let order = rank(index, group, language)
                        .partial_cmp(&rank(known, group, language));
                    order.is_some_and(|order| order.is_gt())
                });
                let is_robbed =
                    book.authors.is_empty() && self.writer(group as usize).is_some();
                if better && !is_robbed && claim.eligible.contains(language) {
                    *slot = Some(index);
                }
            }
        }
        winners
    }

    fn canonical_writers(
        &self,
        books: &[Book],
        winners: &[Option<usize>],
        authors: &Authors,
    ) -> HashMap<u32, u32> {
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        for (group, winner) in winners.iter().enumerate() {
            let (Some(index), Some(record)) = (winner, self.writer(group)) else {
                continue;
            };
            let Some(&author) = books[*index].authors.first() else {
                continue;
            };
            let named = authors.get(author).map(|known| writer_key(known.name));
            if named == Some(writer_key(&record.name)) {
                pairs.push((record.author, author));
            }
        }
        let mut writers = HashMap::new();
        pairs.sort_unstable();
        for same_writer in pairs.chunk_by(|left, right| left.0 == right.0) {
            let ids = same_writer.iter().map(|&(_, author)| author);
            writers.insert(same_writer[0].0, most_common(ids).expect("pairs"));
        }
        writers
    }

    fn apply_claim(
        &self,
        book: &mut Book,
        groups: &[usize],
        names: &HashMap<String, u32>,
        authors: &Authors,
    ) {
        let Some(claim) = book.claim.take() else {
            return;
        };
        for language in groups.iter().map(|&group| self.languages[group]) {
            book.scores.set(language, claim.scores.of(language));
            if claim.eligible.contains(language) {
                book.eligible.insert(language);
            }
        }
        book.tags = claim.tags;
        book.themes = claim.themes;
        book.editions = claim.editions;
        book.library_cover = groups.iter().find_map(|&group| self.cover(group));
        let mut canonical: Vec<u32> = Vec::new();
        for &author in &book.authors {
            let own = authors.get(author);
            let named = own.as_ref().and_then(|own| names.get(&name_key(own.name)));
            let is_same = |named: &u32| {
                let birth = own.as_ref().map_or(0, |own| own.birth);
                let other = authors.get(*named).map_or(0, |other| other.birth);
                birth == other || birth == 0 && is_grown(other, book.year)
            };
            let id = named.copied().filter(is_same).unwrap_or(author);
            if !canonical.contains(&id) {
                canonical.push(id);
            }
        }
        book.authors = canonical;
    }

    fn author(
        writer: &Record,
        writers: &HashMap<u32, u32>,
        names: &mut HashMap<String, u32>,
        authors: &mut Authors,
    ) -> u32 {
        let key = name_key(&writer.name);
        let known = [writers.get(&writer.author), names.get(&key)];
        let mut known =
            known.map(|id| id.copied()).into_iter().flatten().filter(|&known| {
                let birth = authors.get(known).map_or(0, |known| known.birth);
                is_grown(birth, writer.year)
            });
        if let Some(known) = known.next() {
            return known;
        }
        let writer_name = writer_key(&writer.name);
        let mut id = synthetic(writer.author);
        while authors.get(id).is_some_and(|known| writer_key(known.name) != writer_name) {
            id += 1;
        }
        authors.add(id, &writer.name);
        names.entry(key).or_insert(id);
        id
    }

    /// Most records without an author are reports, laws and exam papers. Stories and what a
    /// publisher describes are books for readers.
    fn is_nameless_book(&self, group: usize, tags: &[u8]) -> bool {
        let is_story = !tags.is_empty() && !tags.contains(&tags::tag("nonfiction"));
        self.members(group).any(|record| {
            catalog::is_choosing(&record.publisher)
                && (is_story || !record.description.is_empty())
        })
    }

    fn orphan(&self, group: usize, work: u32, author: Option<u32>) -> Option<Book> {
        if self.members(group).all(|record| record.joins_only) {
            return None;
        }
        let title = self.title(group);
        if title.is_empty() || catalog::is_bad_title(&title) {
            return None;
        }
        let language = self.languages[group];
        let facts = self.facts(&[group as u32]);
        let subjects = self.subjects(&[group as u32]);
        let themes =
            tags::theme_support(std::iter::empty(), &self.themes(&[group as u32]));
        let tags = tags::confident_tags(
            subjects.into_iter(),
            &themes,
            &facts.classes,
            facts.editions,
        );
        if author.is_none() && !self.is_nameless_book(group, &tags) {
            return None;
        }
        let years = self.members(group).map(|record| record.year);
        Some(Book {
            work,
            title,
            subtitle: String::new(),
            authors: author.into_iter().collect(),
            tags,
            themes,
            description: String::new(),
            description_language: None,
            covers: Vec::new(),
            year: years.filter(|&year| year > 0).min().unwrap_or(0),
            first_edition: 0,
            first_editions: [0; dumps::FIRST_EDITIONS],
            editions: facts.editions,
            signal: Signal::default(),
            scores: Scores::from_iter([(language, self.score(group))]),
            eligible: LanguageSet::from_iter([language]),
            claim: None,
            library_cover: self.cover(group),
            main_language: Some(language),
            series: None,
        })
    }

    /// The smallest record id no other book has, a late one only if there is no other.
    fn identity(&self, group: usize, taken: &HashSet<u32>) -> Option<u32> {
        let free = self.members(group).filter(|record| !taken.contains(&record.work()));
        let first = free.min_by_key(|record| (record.is_late(), record.work()));
        first.map(Record::work)
    }

    pub fn extend(
        &self,
        books: &mut Vec<Book>,
        claimants: Vec<Book>,
        titles: &mut Titles,
        isbns: &mut Isbns,
        authors: &mut Authors,
    ) -> Outcome {
        let mut outcome = Outcome {
            aliases: vec![Vec::new(); LANGUAGES.len()],
            enriched: [0; LANGUAGE_COUNT],
            added: [0; LANGUAGE_COUNT],
            details: HashMap::new(),
        };
        if self.groups.is_empty() {
            return outcome;
        }
        let claimed: HashSet<u32> = claimants.iter().map(|book| book.work).collect();
        books.extend(claimants);
        books.sort_unstable_by_key(|book| book.work);
        let winners = self.winners(books, authors);
        let mut names = named_authors(books, authors, &self.author_labels);
        let mut won: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (group, winner) in winners.iter().enumerate() {
            if let Some(index) = winner {
                won.entry(*index).or_default().push(group);
            }
        }
        let mut placed: Vec<Placed> = Vec::new();
        for (&index, groups) in &won {
            self.apply_claim(&mut books[index], groups, &names, authors);
            outcome.enriched[self.languages[groups[0]]] += 1;
            let work = books[index].work;
            placed.extend(groups.iter().map(|&group| Placed { work, group }));
        }
        books.iter_mut().for_each(|book| book.claim = None);
        let writers = self.canonical_writers(books, &winners, authors);
        let mut orphans = Vec::new();
        let mut taken = HashSet::new();
        for group in (0..self.groups.len()).filter(|&group| winners[group].is_none()) {
            let writer = self.writer(group);
            let author = writer
                .map(|writer| Library::author(writer, &writers, &mut names, authors));
            let Some(work) = self.identity(group, &taken) else {
                continue;
            };
            let Some(book) = self.orphan(group, work, author) else {
                continue;
            };
            taken.insert(work);
            outcome.added[self.languages[group]] += 1;
            orphans.push(book);
            placed.push(Placed { work, group });
        }
        books.extend(orphans);
        books.retain(|book| !claimed.contains(&book.work) || !book.eligible.is_empty());
        books.sort_unstable_by_key(|book| book.work);
        for &Placed { work, group } in &placed {
            let members = self.members(group).map(Record::work);
            let renamed = members.filter(|&old| old != work);
            outcome.aliases[self.languages[group]].extend(renamed.map(|old| (old, work)));
        }
        self.index(&placed, titles, isbns);
        outcome.details = self.details(&placed);
        outcome
    }

    fn details(&self, placed: &[Placed]) -> HashMap<u32, Details> {
        let mut members: HashMap<u32, Vec<&Record>> = HashMap::new();
        for &Placed { work, group } in placed {
            members.entry(work).or_default().extend(self.members(group));
        }
        let details = members.into_iter();
        details.map(|(work, records)| (work, Details::of(&records))).collect()
    }

    fn index(&self, placed: &[Placed], titles: &mut Titles, isbns: &mut Isbns) {
        let named: HashSet<(u32, usize)> = placed
            .iter()
            .map(|placed| {
                (placed.work, self.languages[placed.group], self.any_series(placed.group))
            })
            .filter(|&(work, language, series)| {
                titles.has_local_title(work, language, series)
            })
            .map(|(work, language, _)| (work, language))
            .collect();
        let mut rows = Vec::new();
        for &Placed { work, group } in placed {
            let series = self.series(group);
            for record in self.members(group) {
                let language = record.language as u8;
                rows.extend(record.isbns.iter().map(|&isbn| (work, language, isbn)));
                let volume = (record.series.as_str(), record.volume);
                let shown = without_series(&record.title, series);
                let kept = named.contains(&(work, record.language))
                    && !titles.lacks_accents(work, record.language, &shown);
                if kept && record.series.is_empty() {
                    continue;
                }
                let title = match kept {
                    true => String::new(),
                    false => catalog::edition_title(&shown, ""),
                };
                titles.add((work, language), &title, volume, record.year);
            }
        }
        titles.sort();
        isbns.extend(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marc::Persons;

    #[test]
    fn authors_are_known_by_the_names_wikidata_gives_only_them() {
        let mut authors = Authors::default();
        let wrote =
            |work, author| Book { work, authors: vec![author], ..Book::default() };
        let books = [wrote(1, 7), wrote(2, 8)];
        authors.add(7, "Taro Yamada");
        authors.add(8, "Taro Suzuki");
        let label = |name: &str| ("ja".to_string(), name.to_string());
        let labels = HashMap::from([
            (7, vec![label("山田太郎"), label("太郎")]),
            (8, vec![label("太郎")]),
        ]);
        let names = named_authors(&books, &authors, &labels);
        assert_eq!(names.get(&name_key("山田太郎")), Some(&7));
        assert_eq!(names.get(&name_key("Taro Suzuki")), Some(&8));
        assert_eq!(names.get(&name_key("太郎")), None);
    }

    #[test]
    fn the_most_read_namesake_gets_the_books_he_can_have_written() {
        let mut authors = Authors::default();
        authors.add_born(7, "Mara Vell", 1977);
        authors.add(8, "Mara Vell");
        let wrote =
            |work, author| Book { work, authors: vec![author], ..Book::default() };
        let mut read = wrote(1, 7);
        read.signal.want = 50;
        let books = [read, wrote(2, 8), wrote(3, 8), wrote(4, 8)];
        let mut names = named_authors(&books, &authors, &HashMap::new());
        assert_eq!(names.get(&name_key("Mara Vell")), Some(&7));
        let mut author_of = |year| {
            let writer = Record {
                name: "Mara Vell".to_string(),
                author: 9,
                year,
                ..Record::default()
            };
            Library::author(&writer, &HashMap::new(), &mut names, &mut authors)
        };
        assert_eq!((author_of(2012), author_of(1736)), (7, synthetic(9)));
        assert_eq!(author_of(2012), 7);
    }

    #[test]
    fn names_of_one_person_agree() {
        assert!(names_agree("Berg Anna", "Anna Berg"));
        assert!(names_agree("J. Moreau", "Jules Célestin Moreau"));
        assert!(!names_agree("Peter Holm", "Anita Rao"));
        assert!(!names_agree("R. D. Holm", "D. R. Holm"));
    }

    #[test]
    fn and_others_is_not_part_of_a_name() {
        assert_eq!(normalized_name("山田花子 ほか"), "山田花子");
        assert_eq!(normalized_name("山田花子"), "山田花子");
        assert_eq!(normalized_name("山田花子 作 漫"), "山田花子");
        assert_eq!(normalized_name("山田花子責任編集"), "山田花子");
        assert_eq!(normalized_name("山田花子 さく・え"), "山田花子");
        assert_eq!(normalized_name("山田花子〔ほか"), "山田花子");
        assert_eq!(normalized_name("홍길동 지음"), "홍길동");
        assert_eq!(normalized_name("山田 花子"), "山田 花子");
        assert_eq!(normalized_name("Stahl, Mara <<von>>"), "Mara von Stahl");
    }

    #[test]
    fn misspelt_surnames_are_told_from_relatives() {
        assert!(is_misspelt("Jean Montclairé", "Jean Montclairre"));
        assert!(!is_misspelt("Alice Lindqvist", "Martin Lindqvist"));
        assert!(!is_misspelt("Anna Smith", "Anna Smyth"));
        assert!(!is_misspelt("Montclairé", "Montclairre"));
    }

    #[test]
    fn formats_map_from_messy_physical_formats() {
        let cases = [
            ("Paperback", PAPERBACK),
            ("Mass Market Paperback", MASS_MARKET),
            ("paperback bunko", MASS_MARKET),
            ("Hardcover", HARDCOVER),
            ("School & Library Binding", HARDCOVER),
            ("tankobon hardcover", HARDCOVER),
            ("Gebundene Ausgabe", HARDCOVER),
            ("tapa blanda", PAPERBACK),
            ("Broché", PAPERBACK),
            ("[electronic resource] :", EBOOK),
            ("Kindle Edition", EBOOK),
            ("Audio CD", AUDIO),
            ("preloaded digital audio player", AUDIO),
            ("Comic", COMIC),
            ("Pp.", HARDCOVER),
            ("Lw.", HARDCOVER),
            ("kart.", PAPERBACK),
            ("br.", PAPERBACK),
            ("brož.", PAPERBACK),
            ("hd.bd.", HARDCOVER),
            ("ib.", HARDCOVER),
            ("pbk. : alk. paper", PAPERBACK),
            ("cloth : alk. paper", HARDCOVER),
            ("encuadernación rústica", PAPERBACK),
            ("Unknown Binding", 0),
            ("microform", 0),
            ("CD-ROM", 0),
            ("spiralgeh.", 0),
            ("", 0),
        ];
        for (text, format) in cases {
            assert_eq!(format_of(text), format, "{text}");
        }
    }

    #[test]
    fn prices_keep_the_first_stated_amount() {
        let price = price_of("kart. : EUR 9.99 (DE), EUR 10.30 (AT), ca. sfr 17.90");
        assert_eq!(price, "EUR 9.99");
        assert_eq!(price_of("Pp. : ca. EUR 22.60 (AT)"), "ca. EUR 22.60");
        assert_eq!(price_of("br. : 16,50 EUR"), "16,50 EUR");
        assert_eq!(price_of("£7.99"), "£7.99");
        assert_eq!(price_of("&#163;14.95"), "£14.95");
        assert_eq!(price_of("£7.99 : CIP entry (Apr.)"), "£7.99");
        assert_eq!(price_of("CIP rev. : $12.95"), "$12.95");
        assert_eq!(price_of("kart. (Pr. nicht mitget.)"), "");
        assert_eq!(price_of(""), "");
    }

    #[test]
    fn best_native_description_kept_per_language() {
        let record = |description: &str| Record {
            title: "Le Petit Prince".to_string(),
            language: crate::language_index("fr"),
            description: description.to_string(),
            ..Record::default()
        };
        let contents =
            record("Chapitre 1 ; Chapitre 2 ; Chapitre 3 ; Chapitre 4 ; Chapitre 5");
        let blurb = record(
            "Le Petit Prince raconte la rencontre d'un aviateur perdu dans le désert avec un \
             enfant venu d'une autre planète, et ce que cet enfant lui apprend de l'amitié.",
        );
        let english = record(
            "The little prince leaves his tiny planet and visits the stars, where he meets \
             a king, a businessman and a fox who teaches him what it means to be friends.",
        );
        let descriptions = best_descriptions(&[&contents, &english, &blurb]);
        let languages: Vec<usize> =
            descriptions.iter().map(|(language, _)| *language).collect();
        let (french, english_index) =
            (crate::language_index("fr"), crate::language_index("en"));
        assert_eq!(languages, [french, english_index]);
        assert!(descriptions[0].1.starts_with("Le Petit Prince raconte"));
    }

    #[test]
    fn library_descriptions_take_a_language_the_text_or_library_shows() {
        let record = |edition: &str, description: &str| Record {
            title: "Begin Again".to_string(),
            source: Source::Nkp,
            language: crate::language_index(edition),
            description: description.to_string(),
            ..Record::default()
        };
        let czech = "YA romantický příběh dvou vysokoškolských studentů, kteří ve snaze \
                     překlenout fyzickou vzdálenost svých škol způsobí nejeden zmatek.";
        let detected = best_descriptions(&[&record("es", czech)]);
        assert_eq!(detected[0].0, crate::language_index("cs"));

        let unplaced = "Romantický příběh dvou vysokoškolských studentů způsobí nejeden \
                        zmatek a smích na obou kolejích daleko od domova.";
        assert_eq!(catalog::detect_language(unplaced), None);
        let cataloguing = best_descriptions(&[&record("cs", unplaced)]);
        assert_eq!(cataloguing[0].0, crate::language_index("cs"));
        assert!(best_descriptions(&[&record("es", unplaced)]).is_empty());
    }

    const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rdf:RDF\n\
                          \txmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n";

    #[derive(Clone, Copy)]
    struct Edition<'a> {
        id: &'a str,
        isbn: &'a str,
        title: &'a str,
        citation: &'a str,
        original: &'a str,
        statement: &'a str,
        medium: &'a str,
        links: &'a str,
    }

    const STRAW: Edition = Edition {
        id: "1378381130",
        isbn: "9783833911316",
        title: "Jetzt reicht's!",
        citation: "Gregs Tagebuch ; 3",
        original: "Diary of a wimpy kid - The last straw",
        statement: "Jeff Kinney ; aus dem Englischen von Collin McMahon",
        medium: "1044",
        links: "",
    };

    const DNB: &str = "https://d-nb.info";
    const RDA: &str = "http://rdaregistry.info/termList";
    const ISO: &str = "http://id.loc.gov/vocabulary/iso639-2";
    const THEMA_URI: &str = "https://ns.editeur.org/thema";
    const CONCEPT: &str = "http://www.w3.org/2004/02/skos/core#Concept";

    fn rdf(edition: &Edition) -> String {
        let link = match edition.links {
            "" => String::new(),
            id => format!("\t<dcterms:isFormatOf rdf:resource=\"{DNB}/{id}\"/>\n"),
        };
        let original = match edition.original {
            "" => String::new(),
            title => format!(
                "\t<schema:exampleOfWork>\n\t\t<rdf:Description rdf:nodeID=\"n1\">\n\
                 \t\t\t<gndo:preferredName>{title}</gndo:preferredName>\n\
                 \t\t</rdf:Description>\n\t</schema:exampleOfWork>\n"
            ),
        };
        format!(
            "<rdf:Description rdf:about=\"{DNB}/{id}\">\n\
             \t<dcterms:medium rdf:resource=\"{RDA}/RDACarrierType/{medium}\"/>\n\
             \t<rdau:P60049 rdf:resource=\"{RDA}/RDAContentType/1020\"/>\n\
             \t<bibo:isbn13 rdf:datatype=\"x#string\">{isbn}</bibo:isbn13>\n\
             \t<dcterms:language rdf:resource=\"{ISO}/ger\"/>\n\
             \t<rdau:P60327 rdf:datatype=\"x#string\">{statement}</rdau:P60327>\n\
             \t<dc:title rdf:datatype=\"x#string\">{title}</dc:title>\n\
             {original}\
             \t<marcRole:aut rdf:resource=\"{DNB}/gnd/133953513\"/>\n\
             \t<dcterms:bibliographicCitation>{citation}\
             </dcterms:bibliographicCitation>\n\
             {link}\
             \t<schema:genre>\n\t\t<rdf:Description rdf:nodeID=\"n2\">\n\
             \t\t\t<skos:notation rdf:datatype=\"x#notation\">250</skos:notation>\n\
             \t\t\t<rdf:type rdf:resource=\"{CONCEPT}\"/>\n\
             \t\t</rdf:Description>\n\t</schema:genre>\n\
             \t<dcterms:subject rdf:resource=\"{THEMA_URI}/YFQ\"/>\n\
             \t<dcterms:subject rdf:resource=\"{THEMA_URI}/5AL\"/>\n\
             \t<dc:publisher rdf:datatype=\"x#string\">Carlsen</dc:publisher>\n\
             \t<dcterms:issued rdf:datatype=\"x#string\">2024</dcterms:issued>\n\
             \t<isbd:P1053 rdf:datatype=\"x#string\">217 Seiten</isbd:P1053>\n",
            id = edition.id,
            medium = edition.medium,
            isbn = edition.isbn,
            statement = edition.statement,
            title = edition.title,
            citation = edition.citation,
        )
    }

    fn library(editions: &[Edition]) -> Library {
        let separator = std::str::from_utf8(Source::Dnb.separator()).expect("utf-8");
        let dump = HEADER.to_string()
            + &editions.iter().map(rdf).collect::<Vec<_>>().join(separator)
            + separator
            + "</rdf:RDF>\n";
        let mut records = Vec::new();
        let reader = Box::new(std::io::Cursor::new(dump.into_bytes()));
        dumps::scan_records(
            reader,
            Source::Dnb.separator(),
            |bytes| Source::Dnb.parse(bytes),
            |record| {
                records.push(record);
            },
        );
        Library::from_records(records)
    }

    #[test]
    fn only_german_books_kept() {
        let english = rdf(&STRAW).replace("/ger\"", "/eng\"");
        assert!(Source::Dnb.parse(english.as_bytes()).is_none());
        let russian = rdf(&STRAW).replace(STRAW.isbn, "9785992504408");
        assert!(Source::Dnb.parse(russian.as_bytes()).is_none());
        let calendar = rdf(&STRAW).replace("thema/YFQ", "thema/YZSD");
        assert!(Source::Dnb.parse(calendar.as_bytes()).is_none());
        let teaching = rdf(&STRAW).replace("thema/YFQ", "thema/YPCA");
        assert!(Source::Dnb.parse(teaching.as_bytes()).is_none());
        let untitled = rdf(&STRAW).replace(STRAW.title, "Arztroman");
        assert!(Source::Dnb.parse(untitled.as_bytes()).is_none());
        let puzzles = rdf(&STRAW).replace(">250<", ">290<");
        assert!(Source::Dnb.parse(puzzles.as_bytes()).is_none());
        let parsed = Source::Dnb.parse(rdf(&STRAW).as_bytes()).expect("straw parses");
        assert_eq!(parsed.publisher, "Carlsen");
    }

    fn history() -> String {
        let factual = rdf(&STRAW).replace(">250<", ">999<");
        factual.replace("thema/5AL", "thema/1DFG").replace("thema/YFQ", "thema/NHD")
    }

    #[test]
    fn memoirs_and_family_histories_kept_as_biographies() {
        let plain = Source::Dnb.parse(history().as_bytes()).expect("nonfiction");
        assert!(!plain.subjects.contains(&"biography & autobiography"));
        for thema in ["WQY", "DNC"] {
            let story = history().replace("thema/NHD", &format!("thema/{thema}"));
            let record = Source::Dnb.parse(story.as_bytes()).expect("life story");
            assert_eq!(record.subjects, ["biography & autobiography"]);
        }
    }

    #[test]
    fn dnb_nonfiction_without_subject_or_language_kept() {
        let record = |fields: &str| {
            let text = format!(
                "<rdf:Description rdf:about=\"https://d-nb.info/95824717X\">\n\
                 \t<bibo:isbn13>9783895019654</bibo:isbn13>\n\
                 \t<rdau:P60327>Fritz René Allemann</rdau:P60327>\n\
                 \t<dc:title>Bonn ist nicht Weimar</dc:title>\n\
                 \t<dcterms:issued>2000</dcterms:issued>\n{fields}"
            );
            Source::Dnb.parse(text.as_bytes())
        };
        let book = record("").expect("book");
        assert_eq!((book.name.as_str(), book.year), ("Fritz René Allemann", 2000));
        assert!(!book.joins_only && book.subjects.is_empty());
        let history = record("\t<dc:subject>943</dc:subject>\n").expect("history");
        assert_eq!(history.classes.topic.map(tags::slug), Some("history"));
        assert!(
            record("\t<rdau:P60489>Freiburg, Univ., Diss.</rdau:P60489>\n").is_none()
        );
        let english = "iso639-2/eng\"/>\n";
        assert!(
            record(&format!("\t<dcterms:language rdf:resource=\"{english}")).is_none()
        );
    }

    #[test]
    fn novels_named_only_in_the_subtitle_kept() {
        let subtitled = |subtitle: &str| {
            let line =
                format!("\t<rdau:P60493>{subtitle}</rdau:P60493>\n\t<dc:publisher");
            Source::Dnb.parse(history().replace("\t<dc:publisher", &line).as_bytes())
        };
        let law = subtitled("Roman law in context").expect("nonfiction");
        assert!(!law.subjects.contains(&"fiction"));
        let novel = subtitled("Roman").expect("novel");
        assert_eq!(novel.subjects, ["fiction"]);
        let poems = subtitled("Gedichte").expect("poems");
        assert_eq!(
            (poems.subjects.as_slice(), poems.classes.poetry),
            (&["poetry"][..], 1)
        );
    }

    #[test]
    fn record_parsed() {
        let library = library(&[STRAW]);
        let record = &library.records[0];
        assert_eq!(record.id, 137838113);
        assert_eq!(record.language, 1);
        assert_eq!(record.title, "Jetzt reicht's!");
        assert_eq!(record.series, "Gregs Tagebuch");
        assert_eq!(record.volume, 3);
        assert_eq!(record.name, "Jeff Kinney");
        assert_eq!(record.author, 13395351);
        assert_eq!(record.original, "Diary of a wimpy kid - The last straw");
        assert_eq!((record.year, record.pages), (2024, 217));
        assert_eq!(record.isbns, vec![catalog::isbn_key(STRAW.isbn).expect("isbn")]);
        assert_eq!(record.classes.kid, 1);
        assert!(record.subjects.contains(&"juvenile fiction"));
        assert!(record.subjects.contains(&"middle grade"));
    }

    #[test]
    fn formats_grouped_into_one_work() {
        let ebook = Edition {
            id: "1068521406",
            isbn: "9783732508709",
            title: "Gregs Tagebuch 3 - Jetzt reicht's!",
            citation: "",
            original: "",
            medium: "1018",
            links: "1378381130",
            ..STRAW
        };
        let audio = Edition {
            id: "1148232885",
            isbn: "9783838786551",
            original: "",
            statement: "Jeff Kinney ; gelesen von Marco Eßer",
            medium: "1003",
            ..STRAW
        };
        let next = Edition {
            id: "1148232893",
            isbn: "9783838786568",
            title: "Ich war's nicht!",
            citation: "Gregs Tagebuch ; 4",
            original: "Diary of a wimpy kid - Dog days",
            ..STRAW
        };
        let library = library(&[STRAW, ebook, audio, next]);
        assert_eq!(library.groups.len(), 2);
        let third = library.groups.iter().position(|group| group.len() == 3);
        let third = third.expect("group");
        assert_eq!(library.title(third), "Jetzt reicht's!");
        assert_eq!(library.series(third), "Gregs Tagebuch");
    }

    #[test]
    fn statements_named() {
        for (statement, name) in [
            ("Siegfried Lenz. [Ill. von Helmut Hellmessen", "Siegfried Lenz"),
            ("J. K. Rowling ; aus dem Englischen", "J. K. Rowling"),
            ("Charles Dickens. Übers. von Trude Geissler", "Charles Dickens"),
            ("Text und Illustrationen: Franz Hohler", "Franz Hohler"),
            ("von Erich Ka\u{308}stner", "Erich Kästner"),
            ("mit vielen Bildern von Walter Trier", ""),
            ("Autorinnen und Autoren: Kollektiv", "Kollektiv"),
            ("Autorinnen und Autoren", ""),
            ("Hörspielfassung: Theresia Singer ; Besetzung: Greg: Marco Eßer", ""),
            ("Erzählerin Laura Maire", ""),
            ("Douglas Preston &amp; Lincoln Child. Aus dem Amerikan.", "Douglas Preston"),
            ("Douglas Preston/Lincoln Child", "Douglas Preston"),
            ("Werner Schlummer (Hrsg.)", "Werner Schlummer"),
            ("Autorin Nina Wilkening", "Nina Wilkening"),
            (
                "Dorothy und Thomas Hoobler. Aus dem Amerikan. von Yvonne Hergane",
                "Dorothy Hoobler",
            ),
            ("Jacob &amp; Wilhelm Grimm", "Jacob Grimm"),
            ("Brinx und Kömmerling", "Brinx"),
            ("Anna und die wilden Tiere", "Anna"),
            ("Prof. Dr. med. Mara Vell", "Mara Vell"),
            ("Univ.-Prof. Dr.-Ing. Ilo von Brand. Ill. von Edda Moor", "Ilo von Brand"),
            ("Dr. h. c. M. J. Vell und Dr. Ilo Brand", "M. J. Vell"),
            ("Herausgeber: Prof. Dr.-Ing. Dr.-Ing. E.h. Mara Vell", "Mara Vell"),
            ("Prof. Mara Vell mit Dr. Ilo Brand", "Mara Vell"),
            ("Prof. Vell", ""),
            ("Drs. M. J. Vell", "M. J. Vell"),
            ("PhDr. Mgr. Mara Vell", "Mara Vell"),
        ] {
            assert_eq!(author_name(statement), name, "{statement}");
        }
    }

    #[test]
    fn apostrophes_ignored_in_keys() {
        assert_eq!(
            match_key("Die Toten vom Gare d’Austerlitz"),
            match_key("Toten vom Gare d‘Austerlitz")
        );
        assert_eq!(match_key("A Pigeon`s Tale"), match_key("A Pigeon's Tale"));
    }

    #[test]
    fn punctuation_ignored_in_keys() {
        assert_eq!(
            match_key("Darth Vader: Schatten und Geheimnisse"),
            match_key("Darth Vader - Schatten und Geheimnisse")
        );
        assert_eq!(match_key("Novelle / Das Märchen"), match_key("Novelle, Das Märchen"));
        assert_ne!(match_key("Darth Vader: Der Auserwählte"), match_key("Darth Vader"));
        let parenthesized = match_key("Millionäre küsst man (nicht)");
        assert_eq!(parenthesized, match_key("Millionäre küsst man nicht"));
    }

    #[test]
    fn volume_labels_become_series_titles() {
        let parsed = |title: &str, citation: &str| {
            let edition = Edition { title, citation, ..STRAW };
            Source::Dnb
                .parse(rdf(&edition).as_bytes())
                .map(|record| (record.title, record.series, record.volume))
        };
        let numbered = |title: &str, series: &str, volume| {
            Some((title.to_string(), series.to_string(), volume))
        };
        let labelled = parsed("Band 3", "Gregs Tagebuch ; 3");
        assert_eq!(labelled, numbered("Gregs Tagebuch 3", "Gregs Tagebuch", 3));
        let named = parsed("Gregs Tagebuch, Band 3", "");
        assert_eq!(named, numbered("Gregs Tagebuch 3", "Gregs Tagebuch", 3));
        assert_eq!(parsed("Band 3", ""), None);
        assert_eq!(parsed("Gregs Tagebuch - Folge 1946", ""), None);
    }

    fn subfield_xml(code: char, text: &str) -> String {
        format!(r#"<marc:subfield code="{code}">{text}</marc:subfield>"#)
    }

    fn datafield(tag: &str, subfields: &[(char, &str)]) -> String {
        let inner = subfields
            .iter()
            .map(|(code, text)| subfield_xml(*code, text))
            .collect::<Vec<_>>()
            .join("\n");
        format!("<marc:datafield tag=\"{tag}\">\n{inner}\n</marc:datafield>\n")
    }

    fn marc(control: &str, fixed: &str, fields: &[(&str, &[(char, &str)])]) -> String {
        let data: String =
            fields.iter().map(|(tag, subfields)| datafield(tag, subfields)).collect();
        format!(
            "<marc:record>\n  <leader>02673nam a22006972i 4500</leader>\n\
             <marc:controlfield tag=\"001\">{control}</marc:controlfield>\n\
             <marc:controlfield tag=\"008\">{fixed}</marc:controlfield>\n{data}"
        )
    }

    const NOVEL: &str = "201023s2020    er            000 1 est d";

    fn erb(fields: &[(&str, &[(char, &str)])]) -> Option<Record> {
        Source::Erb.parse(marc("b5536158x", NOVEL, fields).as_bytes())
    }

    #[test]
    fn erb_novel_parsed() {
        let record = erb(&[
            ("020", &[('a', "9789916142257"), ('q', "(köites)")]),
            ("041", &[('a', "est"), ('h', "eng")]),
            ("100", &[('a', "Schwab, V. E.,"), ('e', "autor.")]),
            ("245", &[('a', "Addie LaRue nähtamatu elu /"), ('c', "V. E. Schwab")]),
            ("246", &[('a', "The invisible life of Addie LaRue.")]),
            ("300", &[('a', "493, [2] lk. ;"), ('c', "22 cm")]),
            ("490", &[('a', "Põnevikud ;"), ('v', "3.")]),
            ("655", &[('a', "romaanid (vormimärksõna)")]),
            ("856", &[('u', "https://www.digar.ee/arhiiv/nlib-digar:882325")]),
        ])
        .expect("record");
        assert_eq!(record.id, SYNTHETIC + 5536158);
        assert_eq!(record.work(), 2 * SYNTHETIC + 5536158);
        assert_eq!(record.language, 4);
        assert_eq!(record.title, "Addie LaRue nähtamatu elu");
        assert_eq!(record.name, "V. E. Schwab");
        assert_eq!(record.original, "The invisible life of Addie LaRue");
        assert_eq!((record.series.as_str(), record.volume), ("Põnevikud", 3));
        assert_eq!((record.format, record.digar), (HARDCOVER, 882325));
        assert_eq!(record.pages, 493);
        assert_eq!(record.cover_key(), Some(882325));
        assert_eq!(record.subjects, ["fiction"]);
        let authors = SYNTHETIC..SYNTHETIC + ERB_AUTHOR_IDS as u32;
        assert!(authors.contains(&record.author));
    }

    #[test]
    fn swiss_book_feeds_the_catalogue_of_its_language() {
        let fixed = |code| format!("221208s2022    sz            000 1 {code} d");
        let fields: &[(&str, &[(char, &str)])] = &[
            ("020", &[('a', "9783257072235")]),
            ("100", &[('a', "Suter, Martin")]),
            ("245", &[('a', "Allmen und die Libellen :"), ('b', "Roman")]),
            ("655", &[('a', "Fiktionale Darstellung")]),
        ];
        let parsed = |source: Source, code| {
            source.parse(marc("991018990055703976", &fixed(code), fields).as_bytes())
        };
        let record = parsed(Source::SwissDe, "ger").expect("record");
        assert_eq!(record.title, "Allmen und die Libellen");
        assert_eq!(record.language, crate::language_index("de"));
        assert!((875_000_000..879_000_000).contains(&record.id) && !record.joins_only);
        assert!(parsed(Source::SwissFr, "ger").is_none());
        assert!(parsed(Source::SwissIt, "ita").is_some());
    }

    #[test]
    fn austrian_national_library_keeps_german_fiction() {
        let fixed =
            |form, code| format!("190304s2019    au            000 {form} {code} d");
        let fields = |genre| -> Vec<(&str, Vec<(char, &str)>)> {
            vec![
                ("020", vec![('a', "9783701716890")]),
                ("100", vec![('a', "Haushofer, Marlen")]),
                ("245", vec![('a', "Die Wand :"), ('b', "Roman")]),
                ("655", vec![('a', genre)]),
            ]
        };
        let parsed = |form, code, genre| {
            let fields = fields(genre);
            let fields: Vec<_> = fields
                .iter()
                .map(|(tag, subfields)| (*tag, subfields.as_slice()))
                .collect();
            let text = marc("990001234560603331", &fixed(form, code), &fields);
            Source::Onb.parse(text.as_bytes())
        };

        let record = parsed('1', "ger", "Fiktionale Darstellung").expect("novel");
        assert_eq!(record.title, "Die Wand");
        assert_eq!(record.language, crate::language_index("de"));
        let range = EXTENDED_IDS + 480_000_000..EXTENDED_IDS + 490_000_000;
        assert!(range.contains(&record.id) && !record.joins_only);
        let catalogue = parsed('0', "ger", "Ausstellungskatalog").expect("join");
        assert!(catalogue.joins_only);
        let foreign = parsed('1', "eng", "Fiktionale Darstellung").expect("foreign");
        assert!(foreign.is_late() && !range.contains(&foreign.id));
    }

    #[test]
    fn norwegian_bibliography_keeps_literature_and_memoirs() {
        let fixed =
            |form, code| format!("140813s2011    no#|||||||||||000|{form}|{code}| ");
        let fields = |genre| -> Vec<(&str, Vec<(char, &str)>)> {
            vec![
                ("020", vec![('a', "9788282685023")]),
                ("100", vec![('a', "Hackman, Gene")]),
                ("245", vec![('a', "Oppgjør ved Morning Peak")]),
                ("655", vec![('a', genre)]),
            ]
        };
        let parsed = |form, code, genre| {
            let fields = fields(genre);
            let fields: Vec<_> = fields
                .iter()
                .map(|(tag, subfields)| (*tag, subfields.as_slice()))
                .collect();
            let text = marc("991218033414702201", &fixed(form, code), &fields);
            Source::Nb.parse(text.as_bytes())
        };

        let record = parsed('f', "nob", "Romaner").expect("novel");
        assert_eq!(record.language, crate::language_index("no"));
        assert!((891_000_000..900_000_000).contains(&record.id) && !record.joins_only);
        assert!(parsed('0', "nno", "Memoarer").is_some());
        assert!(parsed('0', "nob", "Lærebøker").is_none());
        assert!(parsed('f', "swe", "Romaner").is_some_and(|swedish| swedish.is_late()));
    }

    fn banq_row(genre: &str, dewey: &str, language: &str) -> Vec<u8> {
        let row = format!(
            "3278267,\"9782896330287\",\"Pas de vacances pour l'amour ; \",\
             \"Desrosiers\",\" Danièle\",\"\",\"\",\"\",\"\",\"\",\
             \"Éditions Pierre Tisseyre\",\"PUBLIÉ\",\
             \"2011\",\"12-APR-07\",\"15-AUG-19\",\"{genre}\",\"{dewey}\",\"194\",\
             \"18 cm\",\"{language}\",\"https://cap.banq.qc.ca/notice\"\n"
        );
        row.chars()
            .map(|letter| u8::try_from(u32::from(letter)).expect("latin-1"))
            .collect()
    }

    #[test]
    fn banq_rows_decoded_and_literature_kept() {
        let quebec = "Littérature canadienne et québécoise";
        let record = Source::Banq.parse(&banq_row("Romans", quebec, "français"));
        let record = record.expect("record");
        assert_eq!(record.title, "Pas de vacances pour l'amour");
        assert_eq!((record.name.as_str(), record.year), ("Danièle Desrosiers", 2011));
        assert_eq!(record.publisher, "Éditions Pierre Tisseyre");
        assert_eq!(record.identifier, "banq:3278267");
        assert_eq!(record.subjects, ["fiction"]);
        assert!(!record.joins_only);
        assert!(Source::Banq.parse(&banq_row("Romans", quebec, "anglais")).is_none());
        let essay = Source::Banq.parse(&banq_row("", "Psychologie", "français"));
        let essay = essay.expect("record");
        assert!(!essay.joins_only && essay.subjects.is_empty());
    }

    #[test]
    fn erb_volumes_and_contributors_read() {
        let record = erb(&[
            ("020", &[('a', "9789916099896"), ('q', "(pdf)")]),
            ("245", &[('a', "Tõde ja õigus :"), ('n', "1. [kd.] /")]),
            ("700", &[('a', "Helk, Vello,"), ('e', "tõlkija.")]),
            ("700", &[('a', "Tammsaare, A. H.,"), ('e', "autor.")]),
            ("655", &[('a', "lastekirjandus"), ('a', "pildiraamatud")]),
        ])
        .expect("record");
        assert_eq!(record.title, "Tõde ja õigus 1");
        assert_eq!((record.series.as_str(), record.volume), ("Tõde ja õigus", 1));
        assert_eq!(record.name, "A. H. Tammsaare");
        assert_eq!((record.format, record.cover_key()), (EBOOK, None));
        assert_eq!((record.classes.kid, record.classes.picture), (1, 1));
        assert_eq!(record.subjects, ["juvenile fiction", "picture books"]);
    }

    #[test]
    fn erb_year_parts_are_not_volumes() {
        let record = erb(&[
            ("020", &[('a', "9985303601")]),
            ("245", &[('a', "Harry Potter ja tarkade kivi."), ('n', "[1. aasta")]),
        ])
        .expect("record");
        assert_eq!(
            (record.title.as_str(), record.volume),
            ("Harry Potter ja tarkade kivi", 0)
        );
    }

    #[test]
    fn erb_non_literature_skipped() {
        let isbn = ("020", &[('a', "9789949059324")][..]);
        let title = ("245", &[('a', "Matemaatika 5. klassile")][..]);
        let textbook = ("655", &[('a', "õpikud"), ('a', "ilukirjandus")][..]);
        assert!(erb(&[isbn, title, textbook]).is_none());
        assert!(erb(&[title, ("655", &[('a', "romaanid")])]).is_none());
        let english = NOVEL.replace("est d", "eng d");
        let record = marc("b5536158x", &english, &[isbn, title]);
        assert!(Source::Erb.parse(record.as_bytes()).is_none());
        let plain = NOVEL.replace(" 1 est", " 0 est");
        let record = marc("b5536158x", &plain, &[isbn, title]);
        let guide = Source::Erb.parse(record.as_bytes()).expect("nonfiction");
        assert!(!guide.joins_only && guide.subjects.is_empty());
        let parallel = ("245", &[('a', "Farsi kroonikad = The chronicles /")][..]);
        let titled = erb(&[isbn, parallel]).map(|record| record.title);
        assert_eq!(titled.as_deref(), Some("Farsi kroonikad"));
    }

    #[test]
    fn colliding_library_authors_split() {
        let mut authors = Authors::default();
        let writer = Record {
            author: SYNTHETIC + 7,
            name: "Mari Tamm".to_string(),
            ..Record::default()
        };
        authors.add(2 * SYNTHETIC + 7, "Jaan Kask");
        let mut names = HashMap::new();
        let id = Library::author(&writer, &HashMap::new(), &mut names, &mut authors);
        assert_eq!(id, 2 * SYNTHETIC + 8);
        let renamed = Record { name: "Tamm, Mari".to_string(), ..writer };
        let again = Library::author(&renamed, &HashMap::new(), &mut names, &mut authors);
        assert_eq!(again, id);
    }

    #[test]
    fn genre_issues_dropped() {
        let parsed = |title| {
            let edition = Edition { title, ..STRAW };
            Source::Dnb.parse(rdf(&edition).as_bytes())
        };
        for title in [
            "Familienroman",
            "Sophienlust 348 - Familienroman",
            "Toni der Hüttenwirt 233 – Heimatroman",
            "G.F. Barner 166 – Western",
            "Butler Parker Paket 2 – Kriminalroman",
        ] {
            assert!(parsed(title).is_none(), "{title}");
        }
        for title in
            ["Atlan 183: Der Mutantenjäger", "Roman eines Schicksallosen", "Romane"]
        {
            assert!(parsed(title).is_some(), "{title}");
        }
        let escaped = parsed("bark &amp;amp; bite").map(|record| record.title);
        assert_eq!(escaped.as_deref(), Some("bark & bite"));
    }

    #[test]
    fn set_isbns_do_not_merge_volumes() {
        let first = Edition {
            id: "1070098897",
            isbn: "9783551556837",
            title: "Der verschwundene Halbgott",
            citation: "Helden des Olymp ; 1",
            original: "",
            ..STRAW
        };
        let third = Edition {
            id: "1370098899",
            isbn: "9783551556851",
            title: "Das Zeichen der Athene",
            citation: "Helden des Olymp ; 3",
            ..first
        };
        let with_set = |edition: &Edition| {
            let set = "<bibo:isbn13>9783551556899</bibo:isbn13>\n\t<dcterms:language";
            let text = rdf(edition).replacen("<dcterms:language", set, 1);
            Source::Dnb.parse(text.as_bytes()).expect("record")
        };
        let records = vec![with_set(&first), with_set(&third)];
        assert!(records.iter().all(|record| record.isbns.len() == 2));
        let library = Library::from_records(records);
        assert_eq!(library.groups.len(), 2);
        assert!(library.records.iter().all(|record| record.isbns.len() == 1));
    }

    #[test]
    fn generic_subtitles_do_not_merge_works() {
        let edition = |id, isbn, title| Edition {
            id,
            isbn,
            title,
            citation: "",
            original: "",
            ..STRAW
        };
        let library = library(&[
            edition("1000000011", "9783732500017", "Gregs Ranch - Western"),
            edition("1000000021", "9783732500024", "Gregs Rache - Western"),
            edition("1000000031", "9783732500031", "Gregs Ritt - Western"),
            edition("1000000061", "9783732500062", "Gregs Ruhm - Western"),
            edition("1000000041", "9783732500048", "Der Hobbit oder hin und zurück"),
            edition("1000000051", "9783732500055", "Der Hobbit"),
        ]);
        assert_eq!(library.groups.len(), 5);
    }

    #[test]
    fn series_originals_do_not_merge_volumes() {
        let volume = |id, isbn, title| Edition {
            id,
            isbn,
            title,
            citation: "",
            original: "Diary of a wimpy kid",
            ..STRAW
        };
        let library = library(&[
            volume("1000000101", "9783732500109", "Gibt's Probleme?"),
            volume("1000000111", "9783732500116", "Jetzt reicht's!"),
            volume("1000000121", "9783732500123", "Ich war's nicht!"),
            volume("1000000131", "9783732500130", "Geht's noch?"),
        ]);
        assert_eq!(library.groups.len(), 4);
    }

    #[test]
    fn series_named_volumes_stay_apart() {
        let volume = |id, isbn, citation| Edition {
            id,
            isbn,
            title: "Gregs Tagebuch",
            citation,
            original: "",
            ..STRAW
        };
        let library = library(&[
            volume("1000000101", "9783732500109", "Gregs Tagebuch ; 1"),
            volume("1000000111", "9783732500116", "Gregs Tagebuch ; 2"),
            volume("1000000121", "9783732500123", "Gregs Tagebuch ; 3"),
            volume("1000000131", "9783732500130", "Gregs Tagebuch ; 4"),
        ]);
        assert_eq!(library.groups.len(), 4);
    }

    #[test]
    fn title_variants_cover_alternatives() {
        assert!(
            variants("Jetzt reicht's! (Roman)").any(|title| title == "Jetzt reicht's!")
        );
        let alternative: Vec<&str> =
            variants("Fabian oder Der Gang vor die Hunde").collect();
        assert!(alternative.contains(&"Fabian"));
        assert!(alternative.contains(&"Der Gang vor die Hunde"));
        assert!(heads("Grüne Tomaten. Roman.").any(|title| title == "Grüne Tomaten"));
        let subtitled =
            format!("Die Spur der Katze{}Band 1", catalog::SUBTITLE_SEPARATOR);
        assert!(heads(&subtitled).any(|title| title == "Die Spur der Katze"));
        assert!(!heads("Das Sams - Sams in Gefahr").any(|title| title == "Das Sams"));
        assert!(!variants("Grüne Tomaten. Roman.").any(|title| title == "Grüne Tomaten"));
        let dashed = "Spinster Girls 3 – Was ist schon Liebe?";
        assert!(variants(dashed).any(|title| title == "Was ist schon Liebe?"));
    }

    #[test]
    fn initials_ignored_in_writer_keys() {
        assert_eq!(writer_key("A. Meredith Walters"), writer_key("Meredith Walters"));
        assert_eq!(writer_key("Kinney, Jeff"), writer_key("Jeff Kinney"));
        assert_eq!(writer_key("J. K. Rowling"), writer_key("Joanne K. Rowling"));
        assert_ne!(writer_key("Jeff Kinney"), writer_key("Kate Kinney"));
        assert_eq!(writer_key("Sir Walter Scott"), writer_key("Walter Scott"));
        assert_eq!(
            writer_key("Frances Hodgson Burnett"),
            writer_key("Frances H. Burnett")
        );
    }

    #[test]
    fn series_prefix_removed() {
        for (title, series, expected) in [
            ("Gregs Tagebuch 3 - Jetzt reicht's!", "Gregs Tagebuch", "Jetzt reicht's!"),
            ("Gregs Tagebuch. Ich war's nicht!", "Gregs Tagebuch", "Ich war's nicht!"),
            ("Gregs Tagebuch Spezial 1. Mach's selbst", "Gregs Tagebuch", ""),
            ("Gregs Tagebuch 3", "Gregs Tagebuch", "Gregs Tagebuch 3"),
        ] {
            let expected = if expected.is_empty() { title } else { expected };
            assert_eq!(without_series(title, series), expected, "{title}");
        }
    }

    #[test]
    fn publisher_series_dropped() {
        let volume = |name: &str, title: &str, series: &str, volume| Record {
            name: name.to_string(),
            title: title.to_string(),
            series: series.to_string(),
            volume,
            ..Record::default()
        };
        let mut records = vec![
            volume("Henryk Sienkiewicz", "Quo vadis", "Kanon Lektur", 1),
            volume("Bolesław Prus", "Lalka", "Kanon Lektur", 2),
            volume("Rudyard Kipling", "Księga dżungli", "Kanon Lektur", 8),
            volume("Andrzej Sapkowski", "Ostatnie życzenie", "Saga o wiedźminie", 1),
            volume("Andrzej Sapkowski", "Miecz przeznaczenia", "Saga o wiedźminie", 2),
            volume("Ben Nevis", "Die drei ??? und der Fluch", "Die drei ???", 3),
            volume(
                "Marco Sonnleitner",
                "Die drei ??? und das Phantom",
                "Die drei ???",
                4,
            ),
            volume("Kari Erlhoff", "Die drei ??? und die Rache", "Die drei ???", 5),
        ];
        drop_publisher_series(&mut records);
        let kept: Vec<u16> = records.iter().map(|record| record.volume).collect();
        assert_eq!(kept, [0, 0, 0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn merges_redirect_older_aliases() {
        let merged = with_merges(&[(3, 11), (4, 20)], &[(11, 10)]);
        assert_eq!(merged, [(3, 10), (4, 20), (11, 10)]);
    }

    #[test]
    fn aliases_follow_later_moves() {
        let books: Vec<Book> = Vec::new();
        let merged =
            aliases(&[(SYNTHETIC + 5, SYNTHETIC + 9)], &[(SYNTHETIC + 9, 42)], &books);
        assert_eq!(merged, vec![(SYNTHETIC + 5, 42), (SYNTHETIC + 9, 42)]);
    }

    fn open_library_book(work: u32, title: &str, author: u32) -> Book {
        Book {
            work,
            title: title.to_string(),
            subtitle: String::new(),
            authors: vec![author],
            tags: Vec::new(),
            themes: Vec::new(),
            description: String::new(),
            description_language: None,
            covers: Vec::new(),
            year: 0,
            first_edition: 0,
            first_editions: [0; dumps::FIRST_EDITIONS],
            editions: 1,
            signal: Signal::default(),
            scores: Scores::from_iter([(0, 200.0)]),
            eligible: LanguageSet::from_iter([0]),
            claim: None,
            library_cover: None,
            main_language: None,
            series: None,
        }
    }

    fn writer(id: u32, name: &str) -> Writer<'_> {
        Writer { id, name, birth: 1971 }
    }

    fn claimed(library: &Library, mut book: Book, authors: &Authors) -> Book {
        let id = book.authors[0];
        let named = authors.get(id).map(|author| writer(id, author.name));
        let groups = library.claim(book.work, &[&book.title], named);
        if !groups.is_empty() {
            book.claim = Some(Box::new(dumps::Claim {
                groups,
                scores: Scores::from_iter([(0, 200.0), (1, 250.0)]),
                eligible: LanguageSet::from_iter([0, 1]),
                tags: Vec::new(),
                themes: Vec::new(),
                editions: 2,
            }));
        }
        book
    }

    fn straw_isbn() -> u32 {
        catalog::isbn_key(STRAW.isbn).expect("isbn")
    }

    struct Run {
        books: Vec<Book>,
        outcome: Outcome,
        isbns: Isbns,
        titles: Titles,
    }

    fn run(library: &Library, books: Vec<Book>) -> Run {
        titled_run(library, books, Titles::default())
    }

    fn titled_run(library: &Library, books: Vec<Book>, titles: Titles) -> Run {
        let (mut books, mut titles) = (books, titles);
        let mut isbns = Isbns::default();
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let outcome =
            library.extend(&mut books, Vec::new(), &mut titles, &mut isbns, &mut authors);
        Run { books, outcome, isbns, titles }
    }

    fn matched(editions: &[Edition], work: u32) -> Library {
        let mut library = library(editions);
        library.match_editions(&Isbns::from_rows(vec![(work, 0, straw_isbn())]));
        library
    }

    #[test]
    fn claimed_titles_keep_open_library_names() {
        let library = matched(&[STRAW], 42);
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let mut titles = Titles::default();
        titles.add((42, 1), "Ich war's nicht!", ("", 0), 2009);
        let book = open_library_book(42, "The Last Straw", 7);
        let run = titled_run(&library, vec![claimed(&library, book, &authors)], titles);
        let records = run.titles.of(42);
        let names = records.iter().map(|record| run.titles.title(record));
        let names: Vec<&str> = names.filter(|name| !name.is_empty()).collect();
        assert_eq!(names, ["Ich war's nicht!"]);
        let series =
            records.iter().map(|record| (run.titles.series(record), record.position));
        assert!(series.collect::<Vec<_>>().contains(&("Gregs Tagebuch", 3)));
        assert_eq!(run.isbns.of(42, 1), &[straw_isbn()]);
    }

    #[test]
    fn stories_and_described_books_need_no_author() {
        let mut library = library(&[Edition { statement: "", ..STRAW }]);
        let mut listed =
            |subjects: &[&'static str], description: &str, publisher: &str| {
                let record = &mut library.records[0];
                // The edition is classed as a story for children.
                record.classes = Default::default();
                record.subjects = subjects.to_vec();
                record.description = description.to_string();
                record.publisher = publisher.to_string();
                let books = run(&library, Vec::new()).books;
                assert!(books.iter().all(|book| book.authors.is_empty()));
                books.len()
            };
        assert_eq!(listed(&["juvenile fiction"], "", "Harbour Press"), 1);
        assert_eq!(listed(&[], "All about harbours.", "Harbour Press"), 1);
        assert_eq!(listed(&[], "", "Harbour Press"), 0);
        assert_eq!(listed(&["history"], "", "Harbour Press"), 0);
        assert_eq!(listed(&["juvenile fiction"], "", "AuthorHouse"), 0);
    }

    #[test]
    fn volumes_named_by_their_series_stay_apart() {
        let volume = |id, isbn, title, original| Edition {
            id,
            isbn,
            title,
            citation: "",
            original,
            ..STRAW
        };
        let library = library(&[
            volume("1000000101", "9783732500109", "Tribute von Panem", "Hunger games"),
            volume("1000000111", "9783732500116", "Tribute von Panem", "Catching fire"),
            volume("1000000121", "9783732500123", "Tribute von Panem", "Mockingjay"),
            volume("1000000131", "9783732500130", "Flammender Zorn", "Mockingjay"),
            volume("1000000141", "9783732500147", "Tribute von Panem", "The hunger game"),
        ]);
        assert_eq!(library.groups.len(), 4);
    }

    #[test]
    fn a_famous_volume_leaves_the_others_their_records() {
        let library = matched(&[STRAW], 42);
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let book = |work, title, readers| {
            let mut book = open_library_book(work, title, 7);
            book.signal.want = readers;
            book
        };
        let winner = |own: Book, famous: Book| {
            let famous = claimed(&library, famous, &authors);
            library.winners(&[claimed(&library, own, &authors), famous], &authors)
        };
        let mut famous = book(99, "The Last Straw", 9000);
        assert_eq!(winner(book(42, "Straw", 150), famous), [Some(1)]);
        famous = book(99, "Jetzt reicht's!", 9000);
        assert_eq!(winner(book(42, "Straw", 150), famous), [Some(0)]);
        famous = book(99, "Jetzt reicht's!", 9000);
        assert_eq!(winner(book(42, "The Last Straw (Wimpy Kid)", 60), famous), [Some(0)]);
        famous = book(99, "Jetzt reicht's!", 9000);
        assert_eq!(winner(book(42, "The Last Straw", 30), famous), [Some(1)]);
        famous = book(99, "The Last Straw", 9000);
        assert_eq!(winner(book(42, "The Last Straw", 150), famous), [Some(1)]);
        let copy = || book(99, "The Last Straw", 60);
        assert_eq!(winner(book(42, "Cabin Fever", 993), copy()), [Some(1)]);
        assert_eq!(winner(book(42, "La gota que colma el vaso", 993), copy()), [Some(0)]);
        assert_eq!(winner(book(42, "Последняя капля", 993), copy()), [Some(0)]);
    }

    #[test]
    fn readers_outweigh_the_isbn_of_a_stray_copy() {
        let library = matched(&[STRAW], 42);
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let copy = open_library_book(42, "Jetzt reicht's!", 7);
        let copy = claimed(&library, copy, &authors);
        let read = open_library_book(99, "The Last Straw", 7);
        let read = claimed(&library, read, &authors);
        let mut books = [copy, read];
        assert_eq!(library.winners(&books, &authors), [Some(0)]);
        books[1].signal.want = 900;
        assert_eq!(library.winners(&books, &authors), [Some(1)]);
    }

    #[test]
    fn open_library_books_without_an_author_leave_library_books_theirs() {
        let library = matched(&[STRAW], 42);
        let book = open_library_book(42, "The Last Straw", 7);
        let mut book = claimed(&library, book, &Authors::default());
        book.authors.clear();
        let run = run(&library, vec![book]);
        assert!(run.books.iter().any(|book| !is_open_library(book.work)
            && book.title == "Jetzt reicht's!"
            && !book.authors.is_empty()));
    }

    #[test]
    fn one_book_without_an_author_is_listed_per_title() {
        let nameless = |work, title| Book {
            authors: Vec::new(),
            ..open_library_book(work, title, 7)
        };
        let books = [
            nameless(1, "Cinderella"),
            nameless(2, "Cinderella"),
            nameless(3, "Emma"),
            open_library_book(4, "Emma", 7),
        ];
        let mut titles = Titles::default();
        for book in &books {
            titles.add((book.work, 0), &book.title, ("", 0), 1990);
        }
        titles.sort();
        let (entries, aliases) =
            catalog::candidates(&books, &titles, &Authors::default(), 0);
        let works: Vec<u32> =
            entries.iter().map(|entry| books[entry.book].work).collect();
        assert_eq!((works, aliases.len()), (vec![1, 4], 0));
    }

    #[test]
    fn open_library_series_prefix_dropped_for_library_series() {
        let library = matched(&[STRAW], 42);
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let mut titles = Titles::default();
        titles.add((42, 1), "Gregs Tagebuch 03 . Jetzt reicht's!", ("", 0), 2009);
        let book =
            claimed(&library, open_library_book(42, "The Last Straw", 7), &authors);
        let run = titled_run(&library, vec![book], titles);
        let (entries, _) = catalog::candidates(&run.books, &run.titles, &authors, 1);
        let entry = &entries[0];
        assert_eq!(entry.title, "Jetzt reicht's!");
        assert_eq!((entry.series.as_str(), entry.series_position), ("Gregs Tagebuch", 3));
        assert_eq!(entry.alternate, "The Last Straw");
    }

    #[test]
    fn open_library_volumes_join_library_series() {
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let mut titles = Titles::default();
        let prefixed = "Gregs Tagebuch 01 . Von Idioten umzingelt!";
        titles.add((42, 1), prefixed, ("", 0), 2008);
        let mut book = open_library_book(42, "Diary of a Wimpy Kid", 7);
        book.eligible.insert(1);
        book.scores.set(1, 200.0);
        let run = titled_run(&library(&[STRAW]), vec![book], titles);
        let (entries, _) = catalog::candidates(&run.books, &run.titles, &authors, 1);
        let mut shelved: Vec<(&str, &str, u16)> = entries
            .iter()
            .map(|entry| (&entry.title[..], &entry.series[..], entry.series_position))
            .collect();
        shelved.sort_unstable_by_key(|&(.., position)| position);
        assert_eq!(
            shelved,
            [
                ("Von Idioten umzingelt!", "Gregs Tagebuch", 1),
                ("Jetzt reicht's!", "Gregs Tagebuch", 3)
            ]
        );
        let opened = entries.iter().find(|entry| entry.series_position == 1);
        assert_eq!(
            opened.map(|entry| &entry.alternate[..]),
            Some("Diary of a Wimpy Kid")
        );
    }

    #[test]
    fn same_writer_duplicates_dropped() {
        let mut authors = Authors::default();
        authors.add(7, "Thomas Harris");
        authors.add(8, "Thomas Harris");
        authors.add(9, "Sir Walter Scott");
        authors.add(10, "Thomas Mann");
        authors.add(11, "Mann");
        authors.add(SYNTHETIC + 1, "Walter Scott");
        let cover =
            LibraryCover { source: Source::Dnb.cover(), key: straw_isbn(), language: 1 };
        let mut books = vec![
            open_library_book(1, "Hannibal", 7),
            open_library_book(2, "Hannibal", 8),
            open_library_book(3, "Ivanhoe", 9),
            open_library_book(5, "Tonio Kröger", 10),
            open_library_book(6, "Tonio Kröger", 11),
            open_library_book(7, "Königliche Hoheit", 11),
            Book {
                library_cover: Some(cover),
                ..open_library_book(SYNTHETIC + 4, "Ivanhoe", SYNTHETIC + 1)
            },
        ];
        let mut titles = Titles::default();
        for book in &mut books {
            book.eligible = LanguageSet::from_iter([1]);
            book.scores = Scores::from_iter([(1, 200.0)]);
            titles.add((book.work, 1), &book.title, ("", 0), 2000);
        }
        titles.sort();
        books[1].covers = vec![70];
        let (entries, copies) = catalog::candidates(&books, &titles, &authors, 1);
        let mut kept: Vec<&str> = entries.iter().map(|entry| &entry.title[..]).collect();
        kept.sort_unstable();
        assert_eq!(kept, ["Hannibal", "Ivanhoe", "Königliche Hoheit", "Tonio Kröger"]);
        assert_eq!(copies, [(2, 1), (6, 5), (SYNTHETIC + 4, 3)]);
        let hannibal = entries.iter().find(|entry| entry.title == "Hannibal");
        assert_eq!(hannibal.map(|entry| entry.cover), Some(70));
    }

    fn entries_of(
        books: Vec<Book>,
        titles: &[(u32, usize, &str, (&str, u16))],
    ) -> Vec<catalog::Entry> {
        let mut authors = Authors::default();
        authors.add(7, "J. K. Rowling");
        let mut books = books;
        for book in &mut books {
            book.eligible = LanguageSet::from_iter([1]);
            book.scores = Scores::from_iter([(1, 200.0)]);
        }
        let mut shelf = Titles::default();
        for &(work, language, title, series) in titles {
            shelf.add((work, language as u8), title, series, 2000);
        }
        shelf.sort();
        catalog::candidates(&books, &shelf, &authors, 1).0
    }

    #[test]
    fn unnumbered_copy_of_numbered_volume_dropped() {
        let title = "Harry Potter und der Stein der Weisen";
        let books = vec![open_library_book(1, title, 7), open_library_book(2, title, 7)];
        let titles = [(1, 1, title, ("Harry Potter", 1)), (2, 1, title, ("", 0))];
        let entries = entries_of(books, &titles);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].series_position, 1);
    }

    #[test]
    fn library_years_older_than_isbns_or_audiobooks_dropped() {
        let record = |id: u32, year: u16, format: u8| Record {
            source: Source::Bnb,
            id,
            isbns: vec![id + 100],
            title: format!("Harbour Lights {id}"),
            year,
            format,
            ..Record::default()
        };
        let records =
            vec![record(1, 1958, 0), record(2, 1974, AUDIO), record(3, 1999, 0)];
        let library = Library::from_records(records);
        let years: Vec<u16> = library.records.iter().map(|record| record.year).collect();
        assert_eq!(years, [0, 1974, 1999]);
    }

    #[test]
    fn library_title_replaces_bare_series_name_of_unnumbered_series() {
        let record = Record {
            source: Source::Bnb,
            id: Source::Bnb.local_id("1"),
            language: 1,
            isbns: vec![straw_isbn()],
            title: "Jetzt reicht's!".to_string(),
            series: "Gregs Tagebuch".to_string(),
            name: "Jeff Kinney".to_string(),
            author: Source::Bnb.author_id("Jeff Kinney"),
            ..Record::default()
        };
        let mut library = Library::from_records(vec![record]);
        library.match_editions(&Isbns::from_rows(vec![(42, 0, straw_isbn())]));
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let mut titles = Titles::default();
        titles.add((42, 1), "Gregs Tagebuch", ("", 0), 2009);
        let book = open_library_book(42, "The Last Straw", 7);
        let run = titled_run(&library, vec![claimed(&library, book, &authors)], titles);
        let records = run.titles.of(42);
        let names: Vec<&str> =
            records.iter().map(|record| run.titles.title(record)).collect();
        assert!(names.contains(&"Jetzt reicht's!"), "{names:?}");
    }

    #[test]
    fn library_titles_replace_transcribed_ones() {
        let language = crate::language_index("zh");
        let record = Record {
            source: Source::Bnb,
            id: Source::Bnb.local_id("1"),
            language,
            isbns: vec![straw_isbn()],
            title: "海港的灯".to_string(),
            name: "Jeff Kinney".to_string(),
            author: Source::Bnb.author_id("Jeff Kinney"),
            ..Record::default()
        };
        let mut library = Library::from_records(vec![record]);
        library.match_editions(&Isbns::from_rows(vec![(42, 0, straw_isbn())]));
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let mut titles = Titles::default();
        titles.add((42, language as u8), "Hai gang de deng", ("", 0), 2009);
        let mut book =
            claimed(&library, open_library_book(42, "Hai gang de deng", 7), &authors);
        book.claim.as_mut().expect("claim").eligible.insert(language);
        let run = titled_run(&library, vec![book], titles);
        let (entries, _) =
            catalog::candidates(&run.books, &run.titles, &authors, language);
        let titles: Vec<&str> = entries.iter().map(|entry| &entry.title[..]).collect();
        assert_eq!(titles, ["海港的灯"]);
    }

    #[test]
    fn eponymous_series_opener_keeps_title() {
        let title = "The Mysterious Benedict Society";
        let labelled =
            "The Mysterious Benedict Society (The Mysterious Benedict Society #1)";
        let books = vec![open_library_book(1, labelled, 7)];
        let titles = [(1, 1, labelled, ("", 0)), (1, 1, "", (title, 1))];
        let entries = entries_of(books, &titles);
        assert_eq!(entries[0].title, title);
    }

    #[test]
    fn real_title_replaces_bare_series_name() {
        let books = vec![open_library_book(1, "Discworld", 7)];
        let titles = [
            (1, 1, "Discworld", ("", 0)),
            (1, 1, "Mort", ("A Discworld", 0)),
            (1, 1, "Discworld Box Set Edition", ("", 0)),
            (1, 1, "Discworld Box Set Edition", ("", 0)),
        ];
        let entries = entries_of(books, &titles);
        assert_eq!(entries[0].title, "Mort");
    }

    #[test]
    fn series_prefix_dropped_from_titles() {
        let title = "Warrior Cats - In die Wildnis";
        let books = vec![open_library_book(1, title, 7)];
        let entries = entries_of(books, &[(1, 1, title, ("Warrior Cats", 1))]);
        assert_eq!(entries[0].title, "In die Wildnis");
    }

    #[test]
    fn franchise_series_used_when_local_title_names_it() {
        let local = "Harry Potter und der Orden des Phönix";
        let books = vec![open_library_book(1, local, 7)];
        let titles = [
            (1, 0, "Harry Potter and the Order of the Phoenix", ("Harry Potter", 5)),
            (1, 1, local, ("", 0)),
        ];
        let entries = entries_of(books, &titles);
        assert_eq!(
            (&entries[0].series[..], entries[0].series_position),
            ("Harry Potter", 5)
        );
    }

    #[test]
    fn numbered_volumes_survive_stripped_tails() {
        let mut authors = Authors::default();
        authors.add(7, "Atsushi Ohkubo");
        let mut books = vec![
            open_library_book(1, "Soul Eater, Vol. 1", 7),
            open_library_book(2, "Soul Eater, Vol. 2", 7),
        ];
        let mut titles = Titles::default();
        for book in &mut books {
            book.eligible = LanguageSet::from_iter([1]);
            book.scores = Scores::from_iter([(1, 200.0)]);
            titles.add((book.work, 1), &book.title, ("", 0), 2000);
        }
        titles.sort();
        let (entries, _) = catalog::candidates(&books, &titles, &authors, 1);
        let mut kept: Vec<(&str, u16)> = entries
            .iter()
            .map(|entry| (&entry.title[..], entry.series_position))
            .collect();
        kept.sort_unstable();
        assert_eq!(kept, [("Soul Eater, Vol. 1", 1), ("Soul Eater, Vol. 2", 2)]);
    }

    #[test]
    fn isbn_match_enriches_open_library_work() {
        let library = matched(&[STRAW], 42);
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let book = open_library_book(42, "The Last Straw", 7);
        let run = run(&library, vec![claimed(&library, book, &authors)]);
        assert_eq!(run.books.len(), 1);
        assert_eq!((run.outcome.enriched[1], run.outcome.added[1]), (1, 0));
        let book = &run.books[0];
        assert!(book.eligible.contains(1) && book.eligible.contains(0));
        assert_eq!(book.scores, Scores::from_iter([(0, 200.0), (1, 250.0)]));
        assert_eq!(book.library_cover.map(|cover| cover.key), Some(straw_isbn()));
        assert_eq!(run.isbns.of(42, 1), &[straw_isbn()]);
    }

    #[test]
    fn library_translations_list_a_book_read_in_another_language() {
        let translated = matched(&[STRAW], 42);
        let (english, german) = (0, crate::language_index("de"));
        let mut facts = Facts {
            editions: 10,
            languages: catalog::language_bit("eng"),
            flags: dumps::FLAG_ISBN | dumps::FLAG_READABLE,
            ..Facts::default()
        };
        facts.language_editions[english] = 10;
        let traits = catalog::Traits {
            has_author: true,
            good_title: true,
            has_subjects: true,
            bad_subject: false,
            has_description: false,
            has_cover: false,
        };
        let signal = Signal::default();
        assert!(!catalog::is_eligible(&traits, &facts, &signal, german));
        facts.absorb(&translated.facts(&translated.claim(42, &[], None)));
        assert!(catalog::score(&traits, &facts, &signal, german) < MIN_SCORE);
        assert!(catalog::is_eligible(&traits, &facts, &signal, german));
        let untranslated = Edition { original: "", statement: "Jeff Kinney", ..STRAW };
        let untranslated = library(&[untranslated]).facts(&[0]);
        assert_eq!(untranslated.translated_languages, 0);
    }

    #[test]
    fn original_title_claims_without_isbn() {
        let library = matched(&[STRAW], 99);
        let mut authors = Authors::default();
        authors.add(7, "Kinney, Jeff");
        let book = open_library_book(42, "The Last Straw", 7);
        assert_eq!(
            claimed(&library, book, &authors).claim.map(|claim| claim.groups),
            Some(vec![0])
        );
    }

    #[test]
    fn synthetic_ids_stay_stable_and_alias_to_open_library() {
        let first = run(&library(&[STRAW]), Vec::new());
        let work = first.books[0].work;
        assert_eq!(work, SYNTHETIC + 137838113);
        assert_eq!(first.books[0].authors, vec![SYNTHETIC + 13395351]);
        let older = Edition {
            id: "1068521406",
            isbn: "9783732508709",
            title: "Gregs Tagebuch 3 - Jetzt reicht's!",
            citation: "",
            original: "",
            medium: "1018",
            ..STRAW
        };
        let fresh = run(&library(&[STRAW, older]), Vec::new());
        assert_eq!(fresh.books[0].work, SYNTHETIC + 106852140);
        let oldest = fresh.books[0].work;
        assert_eq!(fresh.outcome.aliases[1], vec![(work, oldest)]);

        let library = matched(&[STRAW, older], 42);
        let mut authors = Authors::default();
        authors.add(7, "Jeff Kinney");
        let book =
            claimed(&library, open_library_book(42, "Diary of a Wimpy Kid", 7), &authors);
        let gained = run(&library, vec![book]);
        assert_eq!(gained.books.len(), 1);
        let merged = aliases(&[], &gained.outcome.aliases[1], &gained.books);
        assert_eq!(merged, vec![(oldest, 42), (work, 42)]);
    }

    #[test]
    fn labels_of_the_writer_claim_books_in_another_script() {
        let library = || {
            let mut library = library(&[STRAW]);
            library.records[0].name = "Джефф Кинни".to_string();
            library
        };
        let claims = |mut library: Library| {
            library.match_editions(&Isbns::default());
            let title = library.records[0].title.clone();
            library.claim(42, &[&title], Some(writer(7, "Jeff Kinney")))
        };
        let mut labelled = library();
        let label = ("ru".to_string(), "Джефф Кинни".to_string());
        labelled.name_authors(HashMap::from([(7, vec![label])]));
        assert!(claims(library()).is_empty());
        assert_eq!(claims(labelled), [0]);
    }

    #[test]
    fn library_books_vouch_for_works_of_the_same_writer() {
        let books_by = |joins_only: bool, writer: &str| {
            let mut library = library(&[STRAW]);
            library.records[0].joins_only = joins_only;
            library.books_by(&[0], &self::writer(7, writer))
        };
        let vouched = books_by(false, "Jeff Kinney");
        assert!(matches!(vouched[..], [(1, score)] if score >= MIN_SCORE));
        assert!(books_by(false, "Jane Austen").is_empty());
        assert!(books_by(false, "").is_empty());
        assert!(books_by(true, "Jeff Kinney").is_empty());
    }

    #[test]
    fn library_books_take_the_smallest_free_id_and_late_ids_last() {
        let record = |source, id| Record { source, id, ..Record::default() };
        let german = record(Source::Dnb, 5);
        let union = record(Source::HbzDe, EXTENDED_IDS + 450_000_000);
        let mut library = library(&[STRAW]);
        library.records = vec![union, german];
        library.groups = vec![vec![0, 1]];
        let mut taken = HashSet::new();
        assert_eq!(library.identity(0, &taken), Some(SYNTHETIC + 5));
        taken.insert(SYNTHETIC + 5);
        assert_eq!(library.identity(0, &taken), Some(EXTENDED + 450_000_000));
        taken.insert(EXTENDED + 450_000_000);
        assert_eq!(library.identity(0, &taken), None);
    }

    #[test]
    fn empty_library_changes_nothing() {
        let library = Library::default();
        let book = open_library_book(42, "Emma", 7);
        let austen = Some(writer(7, "Jane Austen"));
        assert!(library.claim(42, &["Emma"], austen).is_empty());
        let run = run(&library, vec![book]);
        assert_eq!(run.books[0].scores, Scores::from_iter([(0, 200.0)]));
        assert!(run.books[0].library_cover.is_none());
    }

    #[test]
    fn backslash_escapes_undone() {
        assert_eq!(sanitized("A Doll\\'s House"), "A Doll's House");
        assert_eq!(sanitized("Hats \\Head to Toe"), "Hats / Head to Toe");
        assert_eq!(sanitized("Notes on <i>Grey Harbour</i>"), "Notes on Grey Harbour");
        assert_eq!(sanitized("Matrices<br/> of H<sub>2</sub>O"), "Matrices of H2O");
        let marked = r#"<div align="right"><bdo dir="rtl">Pier</bdo></div>"#;
        assert_eq!(clean(marked), "Pier");
        assert_eq!(sanitized("Neue <centesimale> Teilung"), "Neue <centesimale> Teilung");
        assert_eq!(sanitized("Department <<X>>"), "Department <<X>>");
    }

    #[test]
    fn names_normalised() {
        for (raw, expected) in [
            ("Hargreaves, Roger", "Roger Hargreaves"),
            ("Wróblewski, Jerzy.", "Jerzy Wróblewski"),
            ("Kennedy, Daniel Joseph, 1862-1930", "Daniel Joseph Kennedy"),
            ("Chekhov, Anton Pavlovich", "Anton Pavlovich Chekhov"),
            ("Grover Gardner narrator", "Grover Gardner"),
            ("Lisa Flanagan (Narrator)", "Lisa Flanagan"),
            ("Kelsey (Illustrator) Oseid", "Kelsey Oseid"),
            ("Philippa (1954- ) Gregory", "Philippa Gregory"),
            ("E. M. (Edith Martha) 189 Almedingen", "E. M. Almedingen"),
            ("MICHAEL A. LEBOWITZ", "Michael A. Lebowitz"),
            ("ellen queen", "Ellen Queen"),
            ("Mira TOLLANDER", "Mira Tollander"),
            ("Mira J. TOLLANDER", "Mira J. Tollander"),
            ("Mira Tollander APRN", "Mira Tollander APRN"),
            ("Mira XVIII", "Mira XVIII"),
            ("Mira Tollander - undifferentiated", "Mira Tollander"),
            ("Mira Tollander undifferentiated", "Mira Tollander"),
            ("Ana Momplet Chico;", "Ana Momplet Chico"),
            ("Hans-Werner et al. Bartsch", "Hans-Werner Bartsch"),
            ("\u{1b}p0\u{1b}sAsne Seierstad", "Asne Seierstad"),
            ("Emmi ItÃ¤ranta", "Emmi Itäranta"),
            ("Nikolaĭ Vasilʹevich  Gogolʹ", "Nikolai Vasilevich Gogol"),
            ("Martin Luther King, Jr.", "Martin Luther King, Jr."),
            ("Jose Echegaray ; translated by Hannah Lynch", "Jose Echegaray"),
            ("赤川次郎〔著", "赤川次郎"),
            ("A.J.クィネル〔著〕", "A.J.クィネル"),
            ("林小瑜編", "林小瑜"),
            ("王宏圖", "王宏圖"),
            ("李国文", "李国文"),
            ("كرم, صابر, .", "كرم صابر"),
        ] {
            assert_eq!(normalized_name(raw), expected, "{raw}");
        }
    }

    #[test]
    fn inverted_names_with_particles_tight_commas_and_pseudonyms_turned() {
        for (raw, expected) in [
            ("García de la Mata, Antonio", "Antonio García de la Mata"),
            ("Bonilla y San Martín, Adolfo", "Adolfo Bonilla y San Martín"),
            ("Sánchez Sánchez,Carlos", "Carlos Sánchez Sánchez"),
            ("Teng, Tais pseud. van Thijs Tengbergen", "Tais Teng"),
            ("Giraud,", "Giraud"),
            ("ديورانت ، ول", "ول ديورانت"),
            ("الفسوي, أبو يوسف يعقوب بن سفيان", "أبو يوسف يعقوب بن سفيان الفسوي"),
            ("Edward Steers, Jr.", "Edward Steers, Jr."),
            ("One Two Three Four, Given", "One Two Three Four, Given"),
        ] {
            assert_eq!(normalized_name(raw), expected, "{raw}");
        }
    }

    #[test]
    fn advertising_after_a_title_is_left_out() {
        for (raw, expected) in [
            ("Crimson River | Die Edens 5 |", "Crimson River"),
            ("Reif trifft jung | Erotische Geschichten", "Reif trifft jung"),
            ("Good to Great | Analysis & Review", "Good to Great | Analysis & Review"),
            ("Reunions, y'en a marre |", "Reunions, y'en a marre"),
            ("Gnam gnam|", "Gnam gnam!"),
            ("Flash | back", "Flash | back"),
            ("Viel|seitig 5", "Viel|seitig 5"),
            ("Quiet Harbours", "Quiet Harbours"),
        ] {
            assert_eq!(without_advertising(raw), expected);
        }
    }

    #[test]
    fn elided_articles_closed_up_and_partial_mojibake_repaired() {
        for (raw, expected) in [
            ("L' école des femmes", "L'école des femmes"),
            ("Histoire de l' art", "Histoire de l'art"),
            ("Dell' amore", "Dell'amore"),
            ("Carol´s Christmas", "Carol's Christmas"),
            ("Rock 'n' roll", "Rock 'n' roll"),
            ("The girls' school", "The girls' school"),
            ("Un po' di tutto", "Un po' di tutto"),
            ("LÂ sous lÂAncien RÃ©gime", "LÂ sous lÂAncien Régime"),
            ("Insan Haklari <br> Baska", "Insan Haklari Baska"),
            ("InteraÇÃo da FamÍlia", "Interação da Família"),
            ("Seoda na hÉireann", "Seoda na hÉireann"),
            ("INTRODUÇÃO", "INTRODUÇÃO"),
        ] {
            assert_eq!(sanitized(raw), expected, "{raw}");
        }
        assert_eq!(match_key("Carol´s Christmas"), match_key("Carol's Christmas"));
    }

    #[test]
    fn non_people_rejected_as_names() {
        for raw in [
            "-",
            "B",
            "0",
            "(none)",
            "FF 8282",
            "Various",
            "Vv. Aa.",
            "V. V. A. A.",
            "Anónimo",
            "Dr",
            "et al",
            "Great Britain.",
            "Time-Life Books",
            "Kidkiddos Books",
            "dskimp2000naver.com",
            "www.kindermusik.de",
            "Praca Zbiorowa",
            "VÁRIOS",
            "No Author Stated.",
            "佚名",
        ] {
            assert_eq!(normalized_name(raw), "", "{raw}");
        }
    }

    #[test]
    fn controls_and_markup_removed() {
        assert_eq!(sanitized("\u{98}L'\u{9c}arche"), "L'arche");
        assert_eq!(sanitized("Yht\u{fffd}\u{fffd} sirkusta"), "Yht sirkusta");
        assert_eq!(sanitized("PostÅ™iÅ¾iny"), "Postřižiny");
        assert_eq!(sanitized("a &#4928; b"), "a \u{1340} b");
    }

    #[test]
    fn placeholder_and_future_years_ignored() {
        assert_eq!(dumps::year_of("1900"), 0);
        assert_eq!(dumps::year_of("1800"), 0);
        assert_eq!(dumps::year_of("2099"), 0);
        assert_eq!(dumps::year_of("c1954"), 1954);
    }

    #[test]
    fn best_spelling_preferred() {
        let better = |good: &str, bad: &str| {
            assert!(spelling_quality(good) > spelling_quality(bad), "{good}");
        };
        better("Ed McBain", "ED McBAIN");
        better("Marion Lennox", "MArion Lennox");
        better("Christie Watson", "Christie WATSON");
        better("Helmi Üprus", "Helmi Uprus");
        better("Eugène Sue", "Eugène. Sue");
        better("Andrea Kane", "Andrea KANe");
        assert_eq!(normalized_name("© Mattel"), "Mattel");
    }

    #[test]
    fn roles_and_placeholders_are_no_names() {
        assert_eq!(normalized_name("Edited By Mara Vell"), "Mara Vell");
        assert_eq!(
            normalized_name("Compiled with Introduction by Ilo Brand"),
            "Ilo Brand"
        );
        assert_eq!(normalized_name("Editor Vell Mara"), "Vell Mara");
        assert_eq!(normalized_name("Mara Vell Hrsg"), "Mara Vell");
        assert_eq!(normalized_name("Hrsg"), "");
        assert_eq!(
            normalized_name("The Harbour The Harbour Society"),
            "The Harbour Society"
        );
        assert_eq!(normalized_name("Mara Vell Mara Vell"), "Mara Vell");
        assert_eq!(normalized_name("Ford Madox Ford"), "Ford Madox Ford");
        assert_eq!(normalized_name("Text - Ilo"), "Ilo");
        assert_eq!(normalized_name("OECD"), "OECD");
        assert_eq!(normalized_name("Unesco."), "UNESCO");
        assert_eq!(normalized_name("Vell, Mara P./ Brand, Ilo"), "Mara P. Vell");
        assert_eq!(normalized_name("Harbour/Vell"), "Harbour/Vell");
        assert_eq!(normalized_name("Authors Various"), "");
        assert_eq!(normalized_name("Ilo Brand Collectif"), "");
        assert_eq!(normalized_name("Edith Vell"), "Edith Vell");
    }

    #[test]
    fn distributors_are_no_names() {
        assert_eq!(normalized_name("Distributed By Mondhafen Press"), "");
    }

    #[test]
    fn id_ranges_fit_below_the_app_limit_and_never_overlap() {
        let mut ranges = ID_RANGES.to_vec();
        ranges.sort_by_key(|&(_, base, _)| base);
        for pair in ranges.windows(2) {
            let ((left, base, size), (right, next, _)) = (pair[0], pair[1]);
            assert!(base + size <= next, "{left:?} overlaps {right:?}");
        }
        let (classic, extended): (Vec<_>, Vec<_>) =
            ranges.iter().partition(|&&(_, base, _)| base < EXTENDED_IDS);
        let (_, base, size) = classic[classic.len() - 1];
        assert!(u64::from(SYNTHETIC) + u64::from(base + size) <= 1 << 31);
        let (_, base, size) = extended[extended.len() - 1];
        assert!(synthetic(base) + size <= SYNTHETIC);
        assert!(NAMES.iter().all(|(_, source)| source.id_range().1 > 0));
        let mut ncids = linked::NCID_RANGES.to_vec();
        ncids.sort_by_key(|&(_, base, _)| base);
        let mut next = 0;
        for (prefix, base, size) in ncids {
            assert_eq!(base, next, "{prefix}");
            next = base + size;
        }
        assert_eq!(next, CINII_IDS);
    }

    fn shelf_record(id: u32, title: &str, name: &str) -> Record {
        let source = Source::Bne;
        Record {
            source,
            id: source.local_id(&id.to_string()),
            identifier: format!("bne:{id}"),
            language: source.language(),
            isbns: vec![840_000_000 + id],
            title: title.to_string(),
            name: name.to_string(),
            ..Record::default()
        }
    }

    fn group_count(records: Vec<Record>) -> usize {
        Library::from_records(records).groups.len()
    }

    #[test]
    fn libraries_wording_a_title_differently_keep_its_isbn() {
        let held = |source: Source, title: &str, volume: u16| Record {
            source,
            id: source.local_id(title),
            identifier: format!("{source:?}:{title}"),
            language: Source::Bnf.language(),
            isbns: vec![226_484_338],
            volume,
            ..shelf_record(1, title, "Rick Riordan")
        };
        let chalice = || held(Source::Bnf, "Le calice des dieux", 0);
        let series = held(Source::Banq, "Percy Jackson", 0);
        assert_eq!(group_count(vec![chalice(), series]), 1);
        let unrelated = held(Source::Bnf, "La colère de la déesse", 0);
        assert_eq!(group_count(vec![chalice(), unrelated]), 0);
        let first = held(Source::Bnf, "Le voleur de foudre", 1);
        let second = held(Source::Banq, "La mer des monstres", 2);
        assert_eq!(group_count(vec![first, second]), 0);
    }

    #[test]
    fn sets_with_the_isbns_of_their_volumes_do_not_join_them() {
        let held = |source: Source, title: &str, isbns: &[u32]| Record {
            source,
            id: source.local_id(title),
            identifier: format!("{source:?}:{title}"),
            language: Source::Fennica.language(),
            isbns: isbns.to_vec(),
            ..shelf_record(1, title, "Camilla Läckberg")
        };
        let mermaid = held(Source::Fennica, "Merenneito", &[951_208_353]);
        let keeper = held(Source::Fennica, "Majakanvartija", &[951_208_808]);
        let set = held(Source::Melinda, "Merenneito", &[951_208_353, 951_208_808]);
        assert_eq!(group_count(vec![mermaid, keeper, set]), 2);
    }

    #[test]
    fn union_catalogues_do_not_join_volumes_by_their_number() {
        let held = |source: Source, title: &str, isbn: u32, volume: u16| Record {
            source,
            id: source.local_id(&format!("{title} {volume}")),
            identifier: format!("{source:?}:{title} {volume}"),
            language: Source::Libris.language(),
            isbns: vec![isbn],
            series: "Tintins äventyr".to_string(),
            volume,
            ..shelf_record(1, title, "Hergé")
        };
        let weapon = held(Source::Libris, "Det hemliga vapnet", 916_384_046, 18);
        let ear = held(Source::Melinda, "Det sönderslagna örat", 915_100_107, 18);
        assert_eq!(group_count(vec![weapon, ear]), 2);
    }

    #[test]
    fn colliding_hashed_ids_are_probed_apart() {
        let first = shelf_record(1, "Niebla", "Miguel de Unamuno");
        let second = Record {
            identifier: "bne:other".to_string(),
            isbns: vec![840_000_002],
            ..shelf_record(1, "Paz en la guerra", "Miguel de Unamuno")
        };
        let library = Library::from_records(vec![first, second]);
        assert_eq!(library.records.len(), 2);
        assert_ne!(library.records[0].id, library.records[1].id);
    }

    #[test]
    fn compilations_never_join_by_title() {
        let single = shelf_record(1, "Niebla", "Miguel de Unamuno");
        let bundle = Record {
            compilation: true,
            ..shelf_record(2, "Niebla", "Miguel de Unamuno")
        };
        assert_eq!(group_count(vec![single, bundle]), 2);
        let mut records: Vec<Record> = (10..13)
            .flat_map(|id| {
                [
                    shelf_record(id, "Niebla", "Miguel de Unamuno"),
                    shelf_record(id + 10, "Abel Sánchez", "Miguel de Unamuno"),
                ]
            })
            .collect();
        records.push(shelf_record(30, "Niebla y Abel Sánchez", "Miguel de Unamuno"));
        let library = Library::from_records(records);
        let joined = library.records.iter().find(|record| record.title.contains(" y "));
        assert!(joined.is_some_and(|record| record.compilation));
    }

    #[test]
    fn rare_subtitles_join_their_main_title() {
        let plain = shelf_record(1, "Dune", "Frank Herbert");
        let subtitled = shelf_record(2, "Dune: edición especial", "Frank Herbert");
        assert_eq!(group_count(vec![plain, subtitled]), 1);
        let plain = shelf_record(1, "Dune", "Frank Herbert");
        let distinct =
            [2, 3].map(|id| shelf_record(id, "Dune: el mesías", "Frank Herbert"));
        let mut records = vec![plain];
        records.extend(distinct);
        assert_eq!(group_count(records), 2);
    }

    #[test]
    fn original_titles_join_only_rare_titles() {
        let emma = |id: u32, original: &str| Record {
            original: original.to_string(),
            ..shelf_record(id, "Emma", "Jane Austen")
        };
        let persuasion = Record {
            original: "Persuasion".to_string(),
            ..shelf_record(9, "Persuasión", "Jane Austen")
        };
        let records = vec![emma(1, ""), emma(2, ""), emma(3, "Persuasion"), persuasion];
        assert_eq!(group_count(records), 2);
        let rare = vec![
            emma(3, "Persuasion"),
            Record {
                original: "Persuasion".to_string(),
                ..shelf_record(9, "Persuasión", "Jane Austen")
            },
        ];
        assert_eq!(group_count(rare), 1);
    }

    #[test]
    fn formats_and_editions_of_late_sources_leave_a_title_rare() {
        let tide = |id: u32, source: Source, original: &str| Record {
            source,
            original: original.to_string(),
            ..shelf_record(id, "Przypływ", "Mara Vell")
        };
        let mut records = vec![tide(1, Source::Bnp, "The Tide")];
        records.extend((2..6).map(|id| tide(id, Source::Eisbn, "")));
        records.extend((6..9).map(|id| tide(id, Source::Seattle, "")));
        records.extend((9..12).map(|id| tide(id, Source::Nb, "")));
        records.extend((12..14).map(|id| tide(id, Source::Bne, "")));
        let rarity = Rarity::of(&records);
        assert!(rarity.allows_original(&records[0], &writer_key("Mara Vell")));
    }

    #[test]
    fn authority_ids_beat_names() {
        let poems = |id: u32, authority: &str| Record {
            authority: hash(&[authority.as_bytes()]),
            authorities: vec![authority.to_string()],
            ..shelf_record(id, "Poemas", "Juan Ruiz")
        };
        let namesakes = vec![poems(1, "viaf:1"), poems(2, "viaf:2")];
        assert_eq!(group_count(namesakes), 2);
        let same = vec![poems(1, "viaf:1"), poems(2, "viaf:1")];
        assert_eq!(group_count(same), 1);
    }

    #[test]
    fn dutch_national_bibliography_links_by_isbn_and_original_title() {
        let records = crate::linked::tests::nbt_fixture_records;
        let novel = records()[1].isbns[0];
        let mut by_isbn = Library::from_records(records());
        by_isbn.match_editions(&Isbns::from_rows(vec![(42, 0, novel)]));
        assert_eq!(by_isbn.claim(42, &["A farewell to arms"], None).len(), 1);
        let mut by_title = Library::from_records(records());
        by_title.match_editions(&Isbns::default());
        let hemingway = Writer { id: 7, name: "Ernest Hemingway", birth: 1899 };
        let claimed = by_title.claim(43, &["A farewell to arms"], Some(hemingway));
        assert_eq!(claimed.len(), 1);
        let other = Writer { id: 8, name: "Ernest Bramah", birth: 1868 };
        assert!(by_title.claim(43, &["A farewell to arms"], Some(other)).is_empty());
    }

    #[test]
    fn weak_open_library_authors_need_the_full_name() {
        let record = shelf_record(1, "El proceso", "Franz Kafka");
        let mut library = Library::from_records(vec![record]);
        library.match_editions(&Isbns::default());
        let weak = |name| Writer { id: 7, name, birth: 0 };
        let titles = ["The Trial", "El proceso"];
        assert_eq!(library.claim(42, &titles, Some(weak("Franz Kafka"))), [0]);
        assert!(library.claim(42, &titles, Some(weak("F. Kafka"))).is_empty());
        assert!(library.claim(42, &titles, Some(weak("Fritz Kafka"))).is_empty());
        let strong = Writer { birth: 1883, ..weak("Franz Kafka") };
        assert_eq!(library.claim(42, &["El proceso"], Some(strong)), [0]);
        library.link_authors(HashMap::from([(7, vec!["viaf:9".to_string()])]));
        let mut known = Library::from_records(vec![Record {
            authorities: vec!["viaf:8".to_string()],
            authority: 8,
            ..shelf_record(1, "El proceso", "Franz Kafka")
        }]);
        known.link_authors(HashMap::from([(7, vec!["viaf:9".to_string()])]));
        known.match_editions(&Isbns::default());
        assert!(known.claim(42, &["El proceso"], Some(weak("Franz Kafka"))).is_empty());
    }

    fn binary_marc(fields: &[(&str, String)]) -> Vec<u8> {
        let (mut directory, mut data) = (Vec::new(), Vec::new());
        for (tag, content) in fields {
            let start = data.len();
            data.extend_from_slice(content.as_bytes());
            data.push(0x1e);
            let entry = format!("{tag}{:04}{start:05}", data.len() - start);
            directory.extend_from_slice(entry.as_bytes());
        }
        directory.push(0x1e);
        let base = 24 + directory.len();
        let length = base + data.len() + 1;
        let leader = format!("{length:05}nam a22{base:05} u 4500");
        let mut record = leader.into_bytes();
        record.extend(directory);
        record.extend(data);
        record.push(0x1d);
        record
    }

    fn subfields(pairs: &[(char, &str)]) -> String {
        let joined: String =
            pairs.iter().map(|(code, text)| format!("\u{1f}{code}{text}")).collect();
        format!("1 {joined}")
    }

    #[test]
    fn bne_novel_joins_its_persona_authority() {
        let bib = binary_marc(&[
            ("001", "991061093353708606".to_string()),
            ("008", "250220s2024    sp     |||||| 000 f spa| ".to_string()),
            ("020", subfields(&[('a', "978-84-1058-105-0")])),
            ("041", subfields(&[('a', "spa"), ('h', "eng")])),
            (
                "100",
                subfields(&[('a', "James, Henry"), ('d', "1843-1916"), ('4', "aut")]),
            ),
            ("240", subfields(&[('a', "The turn of the screw"), ('l', "Español")])),
            ("245", subfields(&[('a', "Otra vuelta de tuerca"), ('c', "Henry James")])),
            ("264", subfields(&[('a', "Barcelona"), ('b', "Planeta DeAgostini,")])),
            ("520", subfields(&[('a', "Una institutriz cuida de dos niños.")])),
            ("655", subfields(&[('a', "Novelas de terror")])),
            ("700", subfields(&[('a', "Pérez, Ana"), ('e', "traductor")])),
        ]);
        let persona = binary_marc(&[
            ("001", "981061092852208606".to_string()),
            ("024", subfields(&[('a', "https://viaf.org/viaf/34463780"), ('2', "viaf")])),
            ("100", subfields(&[('a', "James, Henry"), ('d', "1843-1916")])),
        ]);
        let ((key, ids), persons) = {
            let found = marc::bne_person(&persona).expect("persona");
            (found.clone(), Persons::from([found]))
        };
        assert_eq!((key.1, ids), (1843, vec!["viaf:34463780".to_string()]));
        let record = marc::bne_record(&bib, &persons).expect("record");
        assert_eq!(record.id, 900_000_000 + 61_093_353);
        assert_eq!(record.identifier, "bne:991061093353708606");
        assert_eq!(record.title, "Otra vuelta de tuerca");
        assert_eq!(record.name, "Henry James");
        assert_eq!(record.original, "The turn of the screw");
        assert_eq!(record.original_language, "eng");
        assert_eq!(record.translators, ["Ana Pérez"]);
        assert_eq!(record.publisher, "Planeta DeAgostini");
        assert_eq!(record.authorities, ["viaf:34463780"]);
        assert_ne!(record.authority, 0);
        assert_eq!(record.subjects, ["fiction", "fiction / horror"]);
        assert_eq!(record.description, "Una institutriz cuida de dos niños.");
    }

    #[test]
    fn lnb_latvia_novel_parsed() {
        let fixed = "141210s2014    lv            000 1 lav d";
        let record = marc(
            "NBA02-000020771",
            fixed,
            &[
                ("020", &[('a', "9789934151002")]),
                ("080", &[('a', "821.111-31")]),
                ("100", &[('a', "Rowling, J. K.,"), ('4', "aut")]),
                ("245", &[('a', "Harijs Poters un Filozofu akmens /")]),
                ("655", &[('a', "Angļu romāni.")]),
            ],
        );
        let record = Source::LnbLv.parse(record.as_bytes()).expect("record");
        assert_eq!(record.id, 1_047_000_000 + 5_000_000 + 20771);
        assert_eq!(record.language, crate::language_index("lv"));
        assert_eq!(record.title, "Harijs Poters un Filozofu akmens");
        assert_eq!(record.original_language, "eng");
        assert_eq!(record.subjects, ["fiction"]);
    }

    #[test]
    fn portuguese_unimarc_novel_parsed() {
        let record = r#"<mx:record format="Unimarc" type="bibliographic">
            <mx:leader>00747cam  2200241   450 </mx:leader>
            <mx:controlfield tag="001">1234567</mx:controlfield>
            <mx:datafield tag="010" ind1=" " ind2=" ">
              <mx:subfield code="a">978-972-23-2529-5</mx:subfield>
              <mx:subfield code="b">enc.</mx:subfield></mx:datafield>
            <mx:datafield tag="100" ind1=" " ind2=" ">
              <mx:subfield code="a">20000508d2000    k  y0pory0103    ba</mx:subfield>
            </mx:datafield>
            <mx:datafield tag="101" ind1="1" ind2=" ">
              <mx:subfield code="a">por</mx:subfield>
              <mx:subfield code="c">eng</mx:subfield></mx:datafield>
            <mx:datafield tag="200" ind1="1" ind2=" ">
              <mx:subfield code="a">Harry Potter e a pedra filosofal</mx:subfield>
            </mx:datafield>
            <mx:datafield tag="215" ind1=" " ind2=" ">
              <mx:subfield code="a">255 p.</mx:subfield></mx:datafield>
            <mx:datafield tag="675" ind1=" " ind2=" ">
              <mx:subfield code="a">821.111-31"19"</mx:subfield></mx:datafield>
            <mx:datafield tag="700" ind1=" " ind2="1">
              <mx:subfield code="a">Rowling,</mx:subfield>
              <mx:subfield code="b">J. K.,</mx:subfield></mx:datafield>
            </mx:record>"#;
        let record = Source::BnPt.parse(record.as_bytes()).expect("record");
        assert_eq!(record.id, 1_057_000_000 + 1_234_567);
        assert_eq!(record.identifier, "bn_pt:1234567");
        assert_eq!(record.language, crate::language_index("pt"));
        assert_eq!(record.title, "Harry Potter e a pedra filosofal");
        assert_eq!(record.name, "J. K. Rowling");
        assert_eq!(record.original_language, "eng");
        assert_eq!((record.format, record.pages), (HARDCOVER, 255));
        assert_eq!(record.subjects, ["fiction"]);
    }

    fn french(extra: &[(&str, &str)]) -> Option<Record> {
        let mut fields = vec![
            ("001", "FRBNF473829100000008"),
            ("100", "  \u{1f}a20240102d2024    m  y0frey50      ba"),
            ("101", "0 \u{1f}afre"),
            ("105", "  \u{1f}a||||z   00|y|"),
            ("200", "1 \u{1f}aMa vie est un sport d'équipe"),
        ];
        fields.extend_from_slice(extra);
        fields.sort_unstable();
        Source::Bnf.parse(&iso2709(&fields))
    }

    #[test]
    fn french_life_stories_kept_as_biographies() {
        let isbn = ("010", "  \u{1f}a978-2-07-036822-8");
        assert!(french(&[isbn]).expect("nonfiction").subjects.is_empty());
        let signals = [
            (
                "686",
                "  \u{1f}a920\u{1f}2Cadre de classement de la Bibliographie nationale",
            ),
            ("608", "  \u{1f}aRécits personnels"),
            ("676", "  \u{1f}a920.71"),
        ];
        for signal in signals {
            let memoir = french(&[isbn, signal]).expect("life story");
            assert_eq!(memoir.subjects, ["biography & autobiography"]);
        }
        let genealogy = french(&[isbn, ("676", "  \u{1f}a929.2")]);
        assert!(genealogy.expect("nonfiction").subjects.is_empty());
    }

    #[test]
    fn french_ean_used_without_isbn() {
        let class = ("686", "  \u{1f}a920");
        assert!(french(&[class, ("073", " 0\u{1f}a3127020501755")]).is_none());
        let ean = ("073", " 0\u{1f}a9782070368228");
        let record = french(&[class, ean]).expect("isbn from ean");
        assert_eq!(record.isbns, [catalog::isbn_key("9782070368228").expect("key")]);
    }

    #[test]
    fn polish_binding_read_from_920() {
        let fields = [
            ("001", "b0000006123456"),
            ("008", "240102s2024    pl            000 1 pol  "),
            ("020", "  \u{1f}a9788308081235"),
            ("245", "10\u{1f}aLalka :\u{1f}bpowieść."),
            ("920", "  \u{1f}a(Oprawa twarda)"),
        ];
        let record = Source::Bnp.parse(&iso2709(&fields)).expect("record");
        assert_eq!(record.format, HARDCOVER);
    }

    #[test]
    fn binding_read_after_the_isbn() {
        let fields = [
            ("001", "b0000006123457"),
            ("008", "240102s2024    pl            000 1 pol  "),
            ("020", "  \u{1f}a9788308081235 (pbk.) :"),
            ("245", "10\u{1f}aLalka :\u{1f}bpowieść."),
        ];
        let record = Source::Bnp.parse(&iso2709(&fields)).expect("record");
        assert_eq!((record.format, record.isbns.len()), (PAPERBACK, 1));
    }

    #[test]
    fn binding_and_price_read_from_terms_and_notes() {
        let stated = |isbn: &str| {
            let fields = [
                ("001", "b0000006123458"),
                ("008", "240102s2024    pl            000 1 pol  "),
                ("020", isbn),
                ("245", "10\u{1f}aLalka :\u{1f}bpowieść."),
            ];
            let record = Source::Bnp.parse(&iso2709(&fields)).expect("record");
            (record.format, record.price)
        };
        let terms = stated("  \u{1f}a9788308081235\u{1f}ckart. : DM 9.80");
        assert_eq!(terms, (PAPERBACK, "DM 9.80".to_string()));
        let hungarian = stated("  \u{1f}a9788308081235\u{1f}qkötött\u{1f}c39,- Ft");
        assert_eq!(hungarian.0, HARDCOVER);
        let note = stated("  \u{1f}a9788308081235\u{1f}qPp. : DM 12.80");
        assert_eq!(note, (HARDCOVER, "DM 12.80".to_string()));
        let both =
            stated("  \u{1f}a9788308081235\u{1f}qbrož.\u{1f}c19 Kčs (25 Kčs váz.)");
        assert_eq!(both, (PAPERBACK, "19 Kčs".to_string()));
    }

    fn iso2709(fields: &[(&str, &str)]) -> Vec<u8> {
        let mut directory = String::new();
        let mut data = String::new();
        for (tag, value) in fields {
            let field = format!("{value}\u{1e}");
            directory += &format!("{tag}{:04}{:05}", field.len(), data.len());
            data += &field;
        }
        let base = 24 + directory.len() + 1;
        let length = base + data.len() + 1;
        format!("{length:05}nam a22{base:05} a 4500{directory}\u{1e}{data}\u{1d}")
            .into_bytes()
    }

    #[test]
    fn library_of_congress_keeps_only_its_language() {
        let fixed = "110321s2011    ru            000 1 rus  ";
        let fields = [
            ("001", "  2011401234 "),
            ("008", fixed),
            ("020", "  \u{1f}a9785389074354"),
            ("100", "1 \u{1f}aБулгаков, Михаил Афанасьевич,\u{1f}d1891-1940."),
            ("245", "10\u{1f}aМастер и Маргарита :\u{1f}bроман."),
        ];
        let bytes = iso2709(&fields);
        let record = Source::LocRu.parse(&bytes).expect("record");
        assert_eq!(record.identifier, "loc_ru:2011401234");
        assert_eq!(record.language, crate::language_index("ru"));
        assert_eq!(record.title, "Мастер и Маргарита");
        assert!(Source::LocIt.parse(&bytes).is_none());
        let italian = fixed.replace("ru            000 1 rus", "it            000 1 ita");
        let fields =
            [("008", italian.as_str()), ("020", "  \u{1f}a9788804538660"), fields[4]];
        let record = Source::LocIt.parse(&iso2709(&fields)).expect("record");
        assert_eq!(record.language, crate::language_index("it"));
    }

    #[test]
    fn russian_library_of_congress_titles_come_in_cyrillic() {
        let parse = |fields: &[(&str, &str)]| {
            let fixed = ("008", "110321s2011    ru            000 1 rus  ");
            let fields = [&[fixed, ("020", "  \u{1f}a9785389074354")], fields].concat();
            Source::LocRu.parse(&iso2709(&fields))
        };
        let record = parse(&[
            ("100", "1 \u{1f}6880-01\u{1f}aBulgakov, Mikhail,\u{1f}d1891-1940."),
            ("245", "10\u{1f}6880-02\u{1f}aMaster i Margarita :\u{1f}broman."),
            ("880", "1 \u{1f}6100-01/(N\u{1f}aБулгаков, Михаил,\u{1f}d1891-1940."),
            ("880", "10\u{1f}6245-02/(N\u{1f}aМастер и Маргарита :\u{1f}bроман."),
        ]);
        let record = record.expect("record");
        assert_eq!(titled(&record), ("Мастер и Маргарита", "Михаил Булгаков"));
        let romanised = [
            ("100", "1 \u{1f}aTolstoĭ, Lev,\u{1f}d1828-1910."),
            ("245", "10\u{1f}aVoĭna i mir :\u{1f}broman."),
        ];
        let record = parse(&romanised).expect("record");
        assert_eq!(titled(&record), ("Война и мир", "Лев Толстой"));
        let english_heading =
            [("100", "1 \u{1f}aTolstoy, Leo,\u{1f}d1828-1910."), romanised[1]];
        let record = parse(&english_heading).expect("record");
        assert_eq!(titled(&record), ("Война и мир", "Leo Tolstoy"));
        let stated = [
            ("100", "1 \u{1f}aZhvalevskii, Andrei"),
            ("245", "10\u{1f}aVremi&#865;a /\u{1f}cAndre&#301; Zhvalevski&#301;."),
        ];
        let record = parse(&stated).expect("record");
        assert_eq!(titled(&record), ("Время", "Андрей Жвалевский"));
        let english = [("245", "10\u{1f}aWindows for everyone.")];
        assert!(parse(&english).is_none());
    }

    #[test]
    fn chinese_library_of_congress_reads_vernacular_titles_into_the_extended_range() {
        let fields = [
            ("001", "  2012385011"),
            ("008", "120321s2011    ch            000 1 chi  "),
            ("020", "  \u{1f}a9787020002207"),
            ("050", "00\u{1f}aPL2877.6.H8\u{1f}bA6 2011"),
            ("100", "1 \u{1f}6880-01\u{1f}aYu, Hua,\u{1f}d1960-"),
            ("245", "10\u{1f}6880-02\u{1f}aHuo zhe /\u{1f}cYu Hua zhu."),
            ("880", "1 \u{1f}6100-01/$1\u{1f}a余华,\u{1f}d1960-"),
            ("880", "10\u{1f}6245-02/$1\u{1f}a活着 /\u{1f}c余华著."),
        ];
        let record = Source::LocZh.parse(&iso2709(&fields)).expect("record");
        assert_eq!(record.title, "活着");
        assert_eq!(record.name, "余华");
        assert_eq!(record.language, crate::language_index("zh"));
        assert!((EXTENDED..SYNTHETIC).contains(&record.work()));
        assert!(!is_open_library(record.work()));
    }

    #[test]
    fn chinese_and_hindi_library_of_congress_drop_romanised_only_titles() {
        let romanised = |language: &str| {
            [
                ("001", "  2012385011".to_string()),
                ("008", format!("120321s2011    ii            000 1 {language}  ")),
                ("020", "  \u{1f}a9787020002207".to_string()),
                ("100", "1 \u{1f}aYu, Hua,\u{1f}d1960-".to_string()),
                ("245", "10\u{1f}aHuo zhe /\u{1f}cYu Hua zhu.".to_string()),
            ]
        };
        for (source, language) in [(Source::LocZh, "chi"), (Source::LocHi, "hin")] {
            let fields = romanised(language);
            let fields: Vec<_> =
                fields.iter().map(|(tag, value)| (*tag, &**value)).collect();
            assert!(source.parse(&iso2709(&fields)).is_none());
        }
        let mut fields = romanised("hin").to_vec();
        fields[4].1 = "10\u{1f}6880-02\u{1f}aGodāna /\u{1f}cPremacanda.".to_string();
        fields.push(("880", "10\u{1f}6245-02/(B\u{1f}aगोदान /\u{1f}cप्रेमचंद.".to_string()));
        let fields: Vec<_> = fields.iter().map(|(tag, value)| (*tag, &**value)).collect();
        let record = Source::LocHi.parse(&iso2709(&fields)).expect("record");
        assert_eq!(record.title, "गोदान");
    }

    #[test]
    fn taiwan_notices_keep_novels_with_parallel_titles() {
        let notice = r#"{"isbn": "9786263101234", "title": "白鯨記: 全譯本= Moby dick",
            "author": "梅爾維爾作; 陳榮彬譯", "publisher": "漫遊者", "date": "2024-05-00",
            "audience": "成人(一般)", "type": "圖書", "shelf": "小說", "language": "繁體中文",
            "subject": "語言/文學", "keywords": "冒險"}"#;
        let record =
            Source::Ncl.parse(notice.replace('\n', " ").as_bytes()).expect("record");
        assert_eq!(record.title, "白鯨記");
        assert_eq!(record.original, "Moby dick");
        assert_eq!(record.name, "梅爾維爾");
        assert_eq!(record.translators, ["陳榮彬"]);
        assert!(record.subjects.contains(&"fiction / action & adventure"));
        assert!((EXTENDED..SYNTHETIC).contains(&record.work()));
        let textbook = notice.replace("小說", "考試用書");
        assert!(Source::Ncl.parse(textbook.replace('\n', " ").as_bytes()).is_none());
    }

    #[test]
    fn russian_books_in_latvian_bibliography_parsed() {
        let fixed = "141210s2014    lv            000 1 rus d";
        let record = marc(
            "LNC04-000001234",
            fixed,
            &[("020", &[('a', "9789934151002")]), ("245", &[('a', "Рижские истории /")])],
        );
        assert!(Source::LnbLv.parse(record.as_bytes()).is_none());
        let record = Source::LnbRu.parse(record.as_bytes()).expect("record");
        assert_eq!(record.id, 1_067_000_000 + 1234);
        assert_eq!(record.language, crate::language_index("ru"));
    }

    #[test]
    fn cyrillic_titles_search_and_detect_as_russian() {
        assert_eq!(crate::search::tokenize("Ёжик в тумане"), ["ежик", "в", "тумане"]);
        assert_eq!(
            catalog::detect_language("Мастер и Маргарита"),
            Some(crate::language_index("ru"))
        );
        assert_eq!(
            catalog::detect_language("Кобзар і думи"),
            Some(crate::language_index("uk"))
        );
        assert_eq!(catalog::detect_language("Шчодры вечар, ўсім"), None);
        assert_eq!(
            catalog::isbn_language("9788804538660"),
            Some(crate::language_index("it"))
        );
    }

    #[test]
    fn details_keep_each_language_apart() {
        let record = |language: &str, translator: &str, isbn: &str| Record {
            language: crate::language_index(language),
            translators: vec![translator.to_string()],
            isbns: vec![catalog::isbn_key(isbn).unwrap()],
            ..Record::default()
        };
        let spanish = record("es", "Alicia Dellepiane", "9788498382662");
        let japanese = record("ja", "Yuko Matsuoka", "9784915512377");
        let details = Details::of(&[&spanish, &japanese, &spanish]);
        let ja = crate::language_index("ja");
        assert_eq!(details.translators.len(), 2);
        assert_eq!(details.translators[1], (ja, "Yuko Matsuoka".to_string()));
        assert_eq!(details.editions.len(), 2);
        assert_eq!(details.editions[1].0, ja);
    }

    #[test]
    fn records_of_one_isbn_make_one_edition() {
        let isbns = vec![catalog::isbn_key("9788498382662").unwrap()];
        let dated = Record { isbns: isbns.clone(), year: 1997, ..Record::default() };
        let named = Record {
            isbns,
            year: 2004,
            publisher: "Salamandra".to_string(),
            ..Record::default()
        };
        let editions = Details::of(&[&dated, &named]).editions;
        assert_eq!(editions.len(), 1);
        let edition = &editions[0].1;
        assert_eq!((edition.year, edition.publisher.as_str()), (1997, "Salamandra"));
    }

    #[test]
    fn omnibus_records_name_no_original_of_a_single_work() {
        let record = |title: &str, original: &str, compilation: bool| Record {
            title: title.to_string(),
            original: original.to_string(),
            series: "Salzweg".to_string(),
            volume: if compilation { 1 } else { 2 },
            compilation,
            ..Record::default()
        };
        let omnibus = record("Die Salzweg-Saga", "The Salt Road Trilogy", true);
        let single = record("Kinder des Salzwegs", "Children of the Salt Road", false);
        let details = Details::of(&[&omnibus, &omnibus, &single]);
        assert_eq!(details.original, "Children of the Salt Road");
        assert_eq!(details.volume, 2);
        assert_eq!(details.originals.len(), 1);
        let alone = Details::of(&[&omnibus]);
        assert_eq!(alone.original, "The Salt Road Trilogy");
    }

    const DANISH: &str = "201023s2020    dk            000 | dan d";
    const FARM: (&str, &[(char, &str)]) = ("020", &[('a', "9788702173222")]);
    const BLIXEN: (&str, &[(char, &str)]) =
        ("100", &[('a', "Blixen, Karen"), ('4', "aut")]);
    const MACHINE_FICTION: (&str, &[(char, &str)]) =
        ("655", &[('8', "1\\p"), ('a', "Fiktionale Darstellung")]);

    fn union(
        source: Source,
        fixed: &str,
        fields: &[(&str, &[(char, &str)])],
    ) -> Option<Record> {
        let agency = if source == Source::K10plus { "DE-627" } else { "DE-604" };
        let number = "BV012345678</marc:controlfield>\n<marc:controlfield tag=\"003\">";
        source.parse(marc(&format!("{number}{agency}"), fixed, fields).as_bytes())
    }

    fn danish(fields: &[(&str, &[(char, &str)])]) -> Record {
        let fields = [&[FARM, BLIXEN], fields].concat();
        union(Source::B3kat, DANISH, &fields).expect("record")
    }

    #[test]
    fn dewey_and_udc_classes_mark_literature() {
        let title = ("245", &[('a', "Den afrikanske farm")][..]);
        assert!(danish(&[title]).subjects.is_empty());
        let national = danish(&[title, ("082", &[('a', "B"), ('2', "23sdnb")])]);
        assert_eq!(national.subjects, ["fiction"]);
        let biography = danish(&[title, ("082", &[('a', "B"), ('2', "23")])]);
        assert_eq!(biography.subjects, ["biography & autobiography"]);
        let picture = danish(&[title, ("082", &[('a', "[E]")])]);
        assert_eq!(picture.classes.picture, 1);
        let latvian = danish(&[title, ("081", &[('a', "821.174-3")])]);
        assert_eq!(latvian.classes.classified, 1);
    }

    #[test]
    fn dewey_and_udc_ranges_name_the_topic() {
        let title = ("245", &[('a', "Den afrikanske farm")][..]);
        let topic = |field| danish(&[title, field]).classes.topic.map(tags::slug);
        assert_eq!(topic(("082", &[('a', "944.04")])), Some("history"));
        assert_eq!(topic(("082", &[('a', "[320.973]")])), Some("politics"));
        assert_eq!(topic(("082", &[('a', "940.5318")])), Some("war-history"));
        assert_eq!(topic(("080", &[('a', "94(474.5)")])), Some("history"));
        assert_eq!(topic(("080", &[('a', "159.9:316.6")])), Some("psychology"));
        assert_eq!(topic(("082", &[('a', "813.54")])), None);
        assert_eq!(topic(("080", &[('a', "821.111-31")])), None);
    }

    #[test]
    fn nkp_and_bne_genre_terms_name_the_genre() {
        let czech = "200101s2020    xr            000 1 cze d";
        let genre = |term| {
            let fields: &[(&str, &[(char, &str)])] = &[
                ("020", &[('a', "9788025712344")]),
                ("245", &[('a', "Noc v lese")]),
                ("655", &[('a', term)]),
            ];
            Source::Nkp.parse(marc("nkc20203212345", czech, fields).as_bytes())
        };
        let subjects = |term| genre(term).expect("record").subjects;
        assert!(subjects("kriminální romány").contains(&"fiction / mystery & detective"));
        assert!(subjects("válečné romány").contains(&"war stories"));
        let comic = binary_marc(&[
            ("001", "991061093353708606".to_string()),
            ("008", "250220s2024    sp     |||||| 000 f spa| ".to_string()),
            ("020", subfields(&[('a', "978-84-1058-105-0")])),
            ("245", subfields(&[('a', "La casa oscura")])),
            ("655", subfields(&[('a', "Cómics de terror")])),
        ]);
        let record = marc::bne_record(&comic, &Persons::new()).expect("record");
        assert!(record.subjects.contains(&"fiction / horror"));
    }

    #[test]
    fn udc_forms_and_english_genre_headings_name_the_genre() {
        let title = ("245", &[('a', "Den afrikanske farm")][..]);
        let poems = danish(&[title, ("080", &[('a', "821.113.4-1")])]);
        assert_eq!(poems.subjects, ["poetry"]);
        let heading = [('a', "Murder"), ('v', "Detective and mystery fiction.")];
        let mystery = danish(&[title, ("650", &heading)]);
        assert!(!mystery.joins_only);
        assert!(mystery.subjects.contains(&"fiction / mystery & detective"));
    }

    #[test]
    fn union_catalogue_records_land_in_the_language_of_the_record() {
        let title = ("245", &[('a', "Den afrikanske farm"), ('b', "roman")][..]);
        let record = danish(&[title]);
        assert_eq!(record.identifier, "b3kat:BV012345678");
        assert_eq!(record.id, EXTENDED_IDS + 300_000_000 + 12_345_678);
        assert_eq!(record.language, crate::language_index("da"));
        assert_eq!(record.name, "Karen Blixen");
        assert!(!is_open_library(record.work()));
        let fields = [FARM, BLIXEN, title];
        let norwegian = DANISH.replace("dan", "nob");
        let record = union(Source::K10plus, &norwegian, &fields).expect("record");
        let language = crate::language_index("no");
        assert_eq!(record.language, language);
        let (base, size) = Source::K10plus.id_range();
        let slot = size / LANGUAGE_SLOTS;
        let start = base + language as u32 * slot;
        assert!((start..start + slot).contains(&record.id));
        assert!(LANGUAGE_COUNT <= LANGUAGE_SLOTS as usize);
    }

    #[test]
    fn only_academic_records_are_no_books_of_their_own() {
        let title = ("245", &[('a', "Den afrikanske farm")][..]);
        let plain = danish(&[title]);
        assert!(!plain.joins_only && plain.subjects.is_empty());
        let fiction = ("655", &[('a', "Fiktionale Darstellung")][..]);
        assert_eq!(danish(&[title, fiction]).subjects, ["fiction"]);
        let guide = ("655", &[('a', "Ratgeber")][..]);
        let guide = danish(&[title, fiction, guide]);
        assert!(!guide.joins_only && guide.subjects.is_empty());
        let thesis = ("655", &[('a', "Hochschulschrift")][..]);
        assert!(danish(&[title, fiction, thesis]).joins_only);
        let degree = ("502", &[('a', "Aarhus, 1999")][..]);
        assert!(danish(&[title, degree]).joins_only);
        let proceedings = DANISH.replace("000 | dan", "100 | dan");
        let record = union(Source::B3kat, &proceedings, &[FARM, BLIXEN, title]);
        assert!(record.expect("record").joins_only);
        let poems = ("245", &[('a', "Vinterens hjerte"), ('b', "digte")][..]);
        assert_eq!(danish(&[poems]).subjects, ["poetry"]);
        let study = ("245", &[('a', "Blixen"), ('b', "en studie i romanen")][..]);
        assert!(danish(&[study]).subjects.is_empty());
    }

    #[test]
    fn machine_assigned_fiction_is_ignored_for_books_about_a_person() {
        let title = ("245", &[('a', "Karen Blixen i Afrika")][..]);
        assert_eq!(danish(&[title, MACHINE_FICTION]).subjects, ["fiction"]);
        let about = ("600", &[('a', "Blixen, Karen")][..]);
        assert!(danish(&[title, MACHINE_FICTION, about]).subjects.is_empty());
        let stated = ("655", &[('a', "Fiktionale Darstellung")][..]);
        assert_eq!(danish(&[title, stated, about]).subjects, ["fiction"]);
    }

    #[test]
    fn german_cataloguing_marks_removed_from_titles() {
        let titled = |title: &str| danish(&[("245", &[('a', title)])]).title;
        assert_eq!(titled("\u{98}Den\u{9c} afrikanske farm"), "Den afrikanske farm");
        assert_eq!(titled("&lt;Den&gt; afrikanske farm"), "Den afrikanske farm");
        assert_eq!(titled("¬Den¬ afrikanske farm /"), "Den afrikanske farm");
        assert_eq!(
            titled("Syv fantastiske fortællinger [u.a.]"),
            "Syv fantastiske fortællinger"
        );
        assert_eq!(titled("Vintereventyr : roman = Winter's tales"), "Vintereventyr");
        assert_eq!(titled("[Skæbne-anekdoter]"), "Skæbne-anekdoter");
    }

    #[test]
    fn union_series_lose_author_headings_and_parts_lose_edition_notes() {
        let volume = |series: &str, part: &str| {
            let title = [('a', "Samlede værker"), ('n', "2"), ('p', part)];
            let series = [('a', series), ('v', "3")];
            let record = danish(&[("245", &title), ("490", &series)]);
            (record.title, record.series)
        };
        let (title, _) =
            volume("Gyldendals bibliotek", "Vintereventyr. - 1. udg. - 1991");
        assert_eq!(title, "Vintereventyr");
        let (title, _) = volume("Gyldendals bibliotek", "- 1. udg. - 1991. - (... ; 95)");
        assert_eq!(title, "Samlede værker 2");
        let series = |name: &str| {
            let title = [('a', "Den afrikanske farm")];
            danish(&[("245", &title), ("490", &[('a', name), ('v', "3")])]).series
        };
        assert_eq!(series("Blixen, Karen: Samlede værker"), "Samlede værker");
        assert_eq!(
            series("Gyldendals bibliotek: Ny række"),
            "Gyldendals bibliotek: Ny række"
        );
    }

    #[test]
    fn hungarian_headings_become_given_name_first() {
        let fixed = DANISH.replace("dan", "hun");
        let named = |heading: &str| {
            let fields = [
                ("020", &[('a', "9789631412345")][..]),
                ("100", &[('a', heading)]),
                ("245", &[('a', "Sátántangó"), ('b', "regény")]),
            ];
            union(Source::K10plus, &fixed, &fields).expect("record")
        };
        let record = named("Krasznahorkai, László");
        assert_eq!(record.name, "László Krasznahorkai");
        assert_eq!(record.language, crate::language_index("hu"));
        assert_eq!(record.subjects, ["fiction"]);
    }

    fn library_of_congress_farm() -> Record {
        let fields = [
            ("001", "   85123456 "),
            ("008", "850321s1985    dk            000 1 dan  "),
            ("020", "  \u{1f}a9788702173222"),
            ("100", "1 \u{1f}aBlixen, Karen,\u{1f}d1885-1962."),
            ("245", "14\u{1f}aDen afrikanske farm /\u{1f}cKaren Blixen."),
        ];
        Source::Loc.parse(&iso2709(&fields)).expect("record")
    }

    #[test]
    fn autobiographies_kept_as_biographies() {
        let parse = |fixed: &str| {
            let fields = [
                ("001", "   85123456 "),
                ("008", fixed),
                ("020", "  \u{1f}a9788702173222"),
                ("245", "10\u{1f}aMit liv."),
            ];
            Source::Loc.parse(&iso2709(&fields))
        };
        let essays = "850321s1985    dk            000 0 dan  ";
        assert!(parse(essays).expect("essays").subjects.is_empty());
        let memoir = parse(&essays.replace("000 0 ", "000 0a")).expect("memoir");
        assert_eq!(memoir.subjects, ["biography & autobiography"]);
    }

    #[test]
    fn one_isbn_in_three_catalogues_is_one_work() {
        let title = ("245", &[('a', "&lt;Den&gt; afrikanske farm")][..]);
        let plain =
            || union(Source::K10plus, DANISH, &[FARM, BLIXEN, title]).expect("record");
        let marked = danish(&[title, MACHINE_FICTION]);
        let congress = library_of_congress_farm();
        assert_eq!(congress.language, crate::language_index("da"));
        assert!(!congress.joins_only);
        let (base, size) = Source::Loc.id_range();
        assert!((base..base + size).contains(&congress.id));
        let library = Library::from_records(vec![plain(), marked, congress]);
        assert_eq!(library.groups.len(), 1);
        assert_eq!(library.members(0).count(), 3);
        assert_eq!(library.languages, [crate::language_index("da")]);
        assert!(library.orphan(0, EXTENDED, Some(7)).is_some());
        let unmarked = Library::from_records(vec![plain()]);
        assert!(unmarked.orphan(0, EXTENDED, Some(7)).is_some());
        let printed = Record { publisher: "GRIN Verlag".to_string(), ..plain() };
        let essay = Library::from_records(vec![printed]);
        assert!(essay.orphan(0, EXTENDED, Some(7)).is_none());
    }

    #[test]
    fn unions_feed_every_language_and_congress_the_shared_ones() {
        for code in SHARED_LANGUAGES {
            let language = crate::language_index(code);
            assert_eq!(Source::Loc.feeds(language), code != "it" && code != "ru");
            assert_eq!(Source::LocIt.feeds(language), code == "it");
            assert!(!Source::Loc.is_pooled(language));
        }
        let german = crate::language_index("de");
        assert!(Source::Loc.feeds(german) && Source::Loc.is_pooled(german));
        assert!(!Source::Loc.feeds(crate::language_index("pt")));
        assert!(!Source::Dnb.feeds(crate::language_index("en")));
        assert!(Source::K10plus.feeds(crate::language_index("de")));
        assert_eq!(Source::named("b3kat"), Some(Source::B3kat));
        assert_eq!(Source::K10plus.name(), "k10plus");
    }

    #[test]
    fn unions_keep_their_own_numbered_books_and_pool_the_ids_of_new_languages() {
        let title = ("245", &[('a', "Der Ruf der Farm")][..]);
        let parse = |source, code: &str, fields: Fields| {
            union(source, &DANISH.replace("dan", code), fields)
        };
        let german = parse(Source::K10plus, "ger", &[FARM, title]).expect("record");
        let (base, size) = POOLED_IDS;
        assert!(german.is_late() && (base..base + size).contains(&german.id));
        let czech = parse(Source::Skc, "cze", &[FARM, title]).expect("record");
        assert_ne!(czech.id, german.id);
        assert!(!parse(Source::K10plus, "dan", &[FARM, title]).unwrap().is_late());
        assert!(parse(Source::K10plus, "ger", &[title]).is_none());
        assert!(parse(Source::K10plus, "slo", &[FARM, title]).is_none());
        let foreign = marc("1", &DANISH.replace("dan", "ger"), &[FARM, title]);
        assert!(Source::K10plus.parse(foreign.as_bytes()).is_none());

        let (fennica, fennica_size) = Source::Fennica.id_range();
        assert!(base >= fennica && base + size <= fennica + fennica_size);
    }

    #[test]
    fn romanised_hindi_is_written_in_devanagari() {
        let title = ("245", &[('a', "Prācīna samīkshā")][..]);
        let author = ("100", &[('a', "Śarmā, Rāma, 1933-")][..]);
        let hindi = DANISH.replace("dan", "hin");
        let record = union(Source::Harvard, &hindi, &[FARM, author, title]);
        let record = record.expect("record");
        assert_eq!(record.title, "प्राचीन समीक्षा");
        assert_eq!(record.name, "राम शर्मा");
        assert!(union(Source::B3kat, &hindi, &[FARM, author, title]).is_none());
    }

    #[test]
    fn every_fuzz_seed_is_a_readable_record() {
        let seeds = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/fuzz/seeds/record");
        for entry in std::fs::read_dir(seeds).expect("seeds") {
            let seed = std::fs::read(entry.expect("seed").path()).expect("seed");
            let end = seed.iter().position(|&byte| byte == b'\n').expect("line break");
            let name = std::str::from_utf8(&seed[..end]).expect("name");
            let source = Source::named(name).expect("source");
            assert!(source.parse(&seed[end + 1..]).is_some(), "{name}");
        }
    }

    #[test]
    fn newcomers_pool_their_ids_and_never_replace_other_libraries() {
        let (base, size) = POOLED_IDS;
        let title = ("245", &[('a', "Der Ruf der Farm")][..]);
        for name in [
            "hathi", "doab", "eisbn", "taiwan", "rome", "greek", "madrid", "gencat",
            "vbk", "piedmont", "hongkong", "montreal", "melinda",
        ] {
            let source = Source::named(name).expect("source");
            let german = DANISH.replace("dan", "ger");
            let record = union(source, &german, &[FARM, BLIXEN, title]).expect("record");
            assert!(record.is_late() && !source.has_early());
            assert!((base..base + size).contains(&record.id));
        }
    }

    #[test]
    fn latvian_union_records_read_genres_and_skip_workbooks() {
        let latvian = DANISH.replace("dan", "lav");
        let title = ("245", &[('a', "Klusā osta :"), ('b', "romāns /")][..]);
        let parse = |genre: &'static str| {
            let genre = [('a', genre)];
            let fields = [FARM, BLIXEN, title, ("655", &genre[..])];
            union(Source::Vbk, &latvian, &fields)
        };
        let novel = parse("Latviešu romāni").expect("record");
        assert_eq!((novel.language, novel.title.as_str()), (11, "Klusā osta"));
        assert!(novel.subjects.contains(&"fiction"));
        assert!(!parse("Latviešu romāni").unwrap().joins_only);
        let workbook = parse("Uzdevumi un vingrinājumi");
        assert!(workbook.is_none_or(|record| record.joins_only));
    }

    #[test]
    fn late_records_need_a_new_isbn_and_a_wanted_language() {
        let german = crate::language_index("de");
        let held = |source, language, isbn: u32| Record {
            source,
            id: isbn,
            identifier: format!("{source:?}:{isbn}"),
            language,
            author: 1,
            title: "Der Ruf der Farm".to_string(),
            isbns: vec![isbn],
            price: format!("EUR {isbn}.00"),
            ..Record::default()
        };
        let directory = std::env::temp_dir().join(format!("late-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("create directory");
        let extract = |source: Source, records: &[Record]| {
            let name = format!("{}{EXTRACT}", source.name());
            let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
            let lines: String = records.iter().map(json_line).collect();
            gzip.write_all(lines.as_bytes()).expect("write records");
            let file = directory.join(name);
            std::fs::write(&file, gzip.finish().expect("write records")).expect("write");
            (source, file.to_string_lossy().into_owned())
        };
        let sources = [
            extract(
                Source::B3kat,
                &[1, 2, 3, 4].map(|isbn| held(Source::B3kat, german, isbn)),
            ),
            extract(Source::Dnb, &[held(Source::Dnb, german, 1)]),
            extract(Source::HbzDe, &[1, 2].map(|isbn| held(Source::HbzDe, german, isbn))),
            extract(
                Source::Skc,
                &[
                    held(Source::Skc, german, 4),
                    held(Source::Skc, crate::language_index("cs"), 5),
                    Record { author: 0, ..held(Source::Skc, german, 6) },
                ],
            ),
        ];
        let library = Library::load(&sources, &[german], &directory);
        std::fs::remove_dir_all(&directory).expect("remove directory");
        let kept = library.records.iter().map(|record| (record.source, record.isbns[0]));
        let expected = [
            (Source::Dnb, 1),
            (Source::B3kat, 3),
            (Source::B3kat, 4),
            (Source::HbzDe, 2),
        ];
        assert_eq!(kept.collect::<Vec<_>>(), expected);
        assert_eq!(library.prices[&1], "EUR 1.00");
    }

    type Fields<'a> = &'a [(&'a str, &'a [(char, &'a str)])];
    const FICTION: (&str, &[(char, &str)]) = ("655", &[('a', "Fiktionale Darstellung")]);

    fn scripted(
        source: Source,
        code: &str,
        isbn: &str,
        fields: Fields,
    ) -> Option<Record> {
        let fixed = DANISH.replace("dan", code);
        let number = [('a', isbn)];
        let fields = [&[("020", &number[..]), FICTION], fields].concat();
        union(source, &fixed, &fields)
    }

    fn titled(record: &Record) -> (&str, &str) {
        (&record.title, &record.name)
    }

    #[test]
    fn k10plus_codes_and_misread_ogoneks_leave_the_title() {
        let parse = |code: &str, title: &str| {
            scripted(Source::K10plus, code, "9788673461236", &[("245", &[('a', title)])])
        };
        let coded = parse("rus", "$UCyrl$Lrus%Мойра").expect("record");
        assert_eq!(coded.title, "Мойра");
        let lithuanian = parse("lit", "Baltu\u{31c} tango").expect("record");
        assert_eq!(lithuanian.title, "Baltų tango");
        assert_eq!(lithuanian.language, crate::language_index("lt"));
    }

    #[test]
    fn ukrainian_union_records_need_the_original_script() {
        let romanised = [
            ("100", &[('6', "880-01"), ('a', "Ševčenko, Taras")][..]),
            ("245", &[('6', "880-02"), ('a', "Kobzar")]),
        ];
        let original = [
            ("880", &[('6', "100-01/(N"), ('a', "Шевченко, Тарас")][..]),
            ("880", &[('6', "245-02/(N"), ('a', "Кобзар")]),
        ];
        for source in [Source::B3kat, Source::K10plus] {
            let parse = |fields: Fields| scripted(source, "ukr", "9789660312340", fields);
            assert!(parse(&romanised).is_none());
            let record = parse(&[romanised, original].concat()).expect("record");
            assert_eq!(titled(&record), ("Кобзар", "Тарас Шевченко"));
            assert_eq!(record.language, crate::language_index("uk"));
            assert!(!record.joins_only);
        }
    }

    #[test]
    fn untranslated_names_without_the_original_script_are_dropped() {
        let title = ("880", &[('6', "245-01/(N"), ('a', "Гаррі Поттер")][..]);
        let romanised = ("245", &[('6', "880-01"), ('a', "Harri Potter")][..]);
        let rowling = ("100", &[('a', "Rowling, J. K.")][..]);
        let translated = ("041", &[('a', "ukr"), ('h', "eng")][..]);
        let parse = |fields: Fields| {
            scripted(Source::K10plus, "ukr", "9789660312340", fields).expect("record")
        };
        let record = parse(&[rowling, romanised, title, translated]);
        assert_eq!(titled(&record), ("Гаррі Поттер", "J. K. Rowling"));
        let original = ("240", &[('a', "Harry Potter")][..]);
        let record = parse(&[rowling, romanised, title, original]);
        assert_eq!(titled(&record), ("Гаррі Поттер", "J. K. Rowling"));
        let heading = ("100", &[('a', "Kocjubynsʹkyj, Mychajlo")][..]);
        let record = parse(&[heading, romanised, title]);
        assert_eq!(titled(&record), ("Гаррі Поттер", ""));
    }

    fn congress(code: &str, isbn: &str, heading: &str, title: &str) -> Option<Record> {
        let fields = [
            ("001", "   85123456 ".to_string()),
            ("008", format!("850321s1985    xx            000 1 {code}  ")),
            ("020", format!("  \u{1f}a{isbn}")),
            ("100", format!("1 \u{1f}a{heading},\u{1f}d1864-1913.")),
            ("240", "10\u{1f}aWorks.\u{1f}kSelections".to_string()),
            ("245", format!("10\u{1f}a{title} /\u{1f}cthe author.")),
        ];
        let fields: Vec<(&str, &str)> =
            fields.iter().map(|(tag, value)| (*tag, value.as_str())).collect();
        Source::Loc.parse(&iso2709(&fields))
    }

    #[test]
    fn library_of_congress_romanisation_becomes_cyrillic() {
        let heading = "Kot\u{fe20}s\u{fe21}i\u{fe20}u\u{fe21}bynsʹkyĭ, Mykhaĭlo";
        let record = congress("ukr", "9789660312340", heading, "Tini zabutykh predkiv");
        let record = record.expect("record");
        assert_eq!(titled(&record), ("Тіні забутих предків", "Михайло Коцюбинський"));
        assert_eq!(record.language, crate::language_index("uk"));
        let record = congress("bul", "9789540901237", "Vazov, Ivan", "Pod igoto");
        let record = record.expect("record");
        assert_eq!(titled(&record), ("Под игото", "Иван Вазов"));
        assert_eq!(record.language, crate::language_index("bg"));
        assert!(
            congress("ukr", "9789660312340", "Shevchenko, Taras", "Quo vadis").is_none()
        );
        assert!(
            congress("gre", "9789600312348", "Kazantzakēs, Nikos", "Ho Christos")
                .is_none()
        );
        assert!(
            congress("ara", "9789770912348", "Maḥfūẓ, Najīb", "Awlād ḥāratinā").is_none()
        );
    }

    #[test]
    fn greek_arabic_and_hebrew_come_only_from_original_script_fields() {
        let parse = |code: &str, isbn: &str, heading: &str, title: &str| {
            let fields = [
                ("100", &[('6', "880-01"), ('a', "Romanised, Name")][..]),
                ("245", &[('6', "880-02"), ('a', "Romanised title")]),
                ("880", &[('6', "100-01/(N"), ('a', heading)]),
                ("880", &[('6', "245-02/(N"), ('a', title)]),
            ];
            scripted(Source::K10plus, code, isbn, &fields)
        };
        let greek =
            |title: &str| parse("gre", "9789600312348", "Καζαντζάκης, Νίκος", title);
        let record = greek("Ο τελευταίος πειρασμός").expect("record");
        assert_eq!(titled(&record), ("Ο τελευταίος πειρασμός", "Νίκος Καζαντζάκης"));
        assert_eq!(record.language, crate::language_index("el"));
        assert!(greek("Ο τελευταιος πειρασμος").is_none());
        assert!(greek("Ο ΤΕΛΕΥΤΑΙΟΣ ΠΕΙΡΑΣΜΟΣ").is_some());
        let record = parse("ara", "9789770912348", "محفوظ ، نجيب", "أولاد حارتنا ؛");
        let record = record.expect("record");
        assert_eq!(titled(&record), ("أولاد حارتنا", "نجيب محفوظ"));
        assert_eq!(record.language, crate::language_index("ar"));
        let record = parse("heb", "9789651312342", "עוז,עמוס", "סיפור על אהבה וחושך");
        let record = record.expect("record");
        assert_eq!(titled(&record), ("סיפור על אהבה וחושך", "עמוס עוז"));
        assert_eq!(record.language, crate::language_index("he"));
    }

    #[test]
    fn serbian_is_kept_in_both_of_its_scripts() {
        let latin = [
            ("100", &[('6', "880-01"), ('a', "Andrić, Ivo")][..]),
            ("245", &[('6', "880-02"), ('a', "Na Drini ćuprija")]),
        ];
        let cyrillic = [
            ("880", &[('6', "100-01/(N"), ('a', "Андрић, Иво")][..]),
            ("880", &[('6', "245-02/(N"), ('a', "На Дрини ћуприја")]),
        ];
        let parse = |code: &str, fields: Fields| {
            scripted(Source::B3kat, code, "9788673461236", fields).expect("record")
        };
        let record = parse("srp", &latin);
        assert_eq!(titled(&record), ("Na Drini ćuprija", "Ivo Andrić"));
        assert_eq!(record.language, crate::language_index("sr"));
        let record = parse("scc", &[latin, cyrillic].concat());
        assert_eq!(titled(&record), ("На Дрини ћуприја", "Иво Андрић"));
        assert_eq!(record.language, crate::language_index("sr"));
    }

    #[test]
    fn every_shared_language_has_its_own_identifier_slot() {
        let (base, size) = Source::K10plus.id_range();
        let slot = size / LANGUAGE_SLOTS;
        for code in SHARED_LANGUAGES {
            let language = crate::language_index(code) as u32;
            assert!(base + (language + 1) * slot <= base + size, "{code}");
        }
    }
}
