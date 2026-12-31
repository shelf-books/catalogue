// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::LANGUAGES;
use crate::catalog;
use crate::cyrillic::{cyrillic, marked_cyrillic, unmixed};
use crate::dumps;
use crate::indic::indic_script;
use crate::libraries::{
    self, COMIC, EBOOK, ERB_IDS, HARDCOVER, MAX_SERIAL_VOLUME, Record, SYNTHETIC, Source,
    clean, first_number, folded, format_of, hash, is_genre, is_numbered_genre, is_volume,
    match_key, name_key, normalized_name, without_series,
};
use crate::people;
use crate::release;
use crate::tags::{self, Classes};
use std::collections::HashMap;

const FICTION_FORMS: &str = "1fjpdmhc";
const LIFE_STORY_FORMS: &str = "ab";
const BIOGRAPHY: &str = "biography & autobiography";
const JUVENILE: &str = "juvenile fiction";
const LIFE_STORY_TERMS: [&str; 9] = [
    "memoir",
    "biograph",
    "biograf",
    "personal narratives",
    "diaries",
    "tagebuch",
    "mémoires",
    "récits personnels",
    "journaux intimes",
];
const BNF_LIFE_STORIES: &str = "920";
const VOLUME_PARTS: [&str; 21] = [
    "kd", "köide", "osa", "raamat", "jagu", "vihik", "t", "tom", "cz", "część", "díl",
    "d", "sv", "svazek", "část", "nide", "tome", "vol", "volume", "livre", "partie",
];
const ELECTRONIC: [&str; 6] =
    ["epub", "pdf", "e-book", "e-kirja", "verkkoaineisto", "e-raamat"];
const BOUND: [&str; 6] =
    ["köites", "oprawa twarda", "váz", "sidottu", "kovakant", "rel."];
const AUTHOR_ROLES: [&str; 3] = ["autor", "kirjoittaja", "aut"];
const LNB_LV_PREFIXES: [&str; 2] = ["LNC04", "NBA02"];
const LNB_LV_SLOT: u32 = 5_000_000;
const BNE_SEQUENCE_START: u64 = 1_000_000_000;
const JUVENILE_AUDIENCES: &str = "abcj";
const BNF_JUVENILE: &str = "abcd";
const BNF_THESES: &str = "mv";
const BKL_TEXTS: [&str; 2] = ["17.97", "17.98"];
const BKL_PHILOLOGY: [&str; 2] = ["17.", "18."];
const HEADING_WORDS: usize = 3;
const CATALOGUING_NOTES: [&str; 3] = ["[u.a.]", "[et al.]", "[Elektronische Ressource]"];
const SUBTITLE_WORDS: usize = 2;
const BISCRIPTAL: [&str; 1] = ["sr"];

pub struct Profile {
    joins: bool,
    classes: &'static [(&'static str, u16, u16)],
    forms: &'static [(&'static str, &'static str)],
    literature: &'static [&'static str],
    nonfiction: &'static [&'static str],
    pub skipped: &'static [&'static str],
    pub subjects: &'static [(&'static str, &'static str)],
    pub kids: &'static [&'static str],
    pub teens: &'static [&'static str],
}

pub const PLAIN: Profile = Profile {
    joins: false,
    classes: &[],
    forms: &[],
    literature: &[],
    nonfiction: &[],
    skipped: &[],
    subjects: &[],
    kids: &[],
    teens: &[],
};

pub const ERB: Profile = Profile {
    literature: &[
        "ilukirjandus",
        "romaanid",
        "jutustused",
        "jutud",
        "luuletused",
        "näidendid",
        "koomiksid",
    ],
    skipped: &[
        "värvimisraamatud",
        "kleepsud",
        "vigurraamatud",
        "tegelusraamatud",
        "pusled",
        "nuputamisülesanded",
        "ülesanded",
        "harjutused",
        "õpikud",
        "kooliõpikud",
        "õppematerjalid",
        "töövihikud",
        "lugemikud",
        "aabitsad",
        "kalendrid",
        "laulikud",
        "lauluraamatud",
    ],
    subjects: &[
        ("romaanid", "fiction"),
        ("jutustused", "fiction"),
        ("lühiromaanid", "fiction"),
        ("psühholoogilised romaanid", "fiction / literary"),
        ("perekonnaromaanid", "fiction / literary"),
        ("armastusromaanid", "fiction / romance"),
        ("kriminaalromaanid", "fiction / mystery & detective"),
        ("kriminaaljutud", "fiction / mystery & detective"),
        ("põnevusromaanid", "fiction / thrillers"),
        ("spiooniromaanid", "fiction / thrillers"),
        ("ajaloolised romaanid", "fiction / historical"),
        ("fantaasiaromaanid", "fiction / fantasy"),
        ("ulmeromaanid", "fiction / science fiction"),
        ("ulmejutud", "fiction / science fiction"),
        ("õudusromaanid", "fiction / horror"),
        ("õudusjutud", "fiction / horror"),
        ("seiklusromaanid", "fiction / action & adventure"),
        ("sõjaromaanid", "war stories"),
        ("huumor", "humor"),
        ("humoreskid", "humor"),
        ("komöödiad", "comedies"),
        ("novellid", "fiction / short stories"),
        ("jutud", "fiction / short stories"),
        ("antoloogiad", "anthologies"),
        ("luuletused", "poetry"),
        ("poeemid", "poetry"),
        ("näidendid", "drama"),
        ("koomiksid", "comics & graphic novels"),
        ("graafilised romaanid", "comics & graphic novels"),
        ("muinasjutud", "fairy tales"),
        ("rahvajutud", "folklore"),
        ("legendid", "legends"),
        ("pildiraamatud", "picture books"),
        ("mälestused", "memoir"),
        ("autobiograafiad", "autobiography"),
        ("biograafiad", "biography"),
    ],
    kids: &["lastekirjandus", "pildiraamatud"],
    teens: &["noorsookirjandus"],
    ..PLAIN
};

pub const BNP: Profile = Profile {
    literature: &["literatura piękna", "proza", "powieść", "opowiadani", "nowel"],
    skipped: &[
        "podręcznik",
        "ćwiczeni",
        "kolorowank",
        "łamigłówk",
        "kalendarz",
        "śpiewnik",
    ],
    subjects: &[
        ("powieść", "fiction"),
        ("proza", "fiction"),
        ("opowiadani", "fiction / short stories"),
        ("kryminał", "fiction / mystery & detective"),
        ("sensacj", "fiction / thrillers"),
        ("thriller", "fiction / thrillers"),
        ("fantasy", "fiction / fantasy"),
        ("fantastyka", "fiction / science fiction"),
        ("science fiction", "fiction / science fiction"),
        ("romans", "fiction / romance"),
        ("powieść historyczna", "fiction / historical"),
        ("horror", "fiction / horror"),
        ("grozy", "fiction / horror"),
        ("przygodow", "fiction / action & adventure"),
        ("obyczajow", "fiction / literary"),
        ("psychologiczn", "fiction / literary"),
        ("humor", "humor"),
        ("komiks", "comics & graphic novels"),
        ("poezja", "poetry"),
        ("wiersze", "poetry"),
        ("dramat", "drama"),
        ("baśń", "fairy tales"),
        ("bajki", "fairy tales"),
        ("komiks historyczny", "fiction / historical"),
        ("manga", "comics & graphic novels"),
        ("baśni", "fairy tales"),
        ("książki obrazkowe", "picture books"),
    ],
    kids: &["literatura dziecięca", "dla dzieci", "książki obrazkowe"],
    teens: &["literatura młodzieżowa", "dla młodzieży"],
    ..PLAIN
};

pub const NKP: Profile = Profile {
    literature: &["romány", "povídky", "novely", "beletrie", "próza"],
    skipped: &[
        "učebnice",
        "pracovní sešity",
        "omalovánky",
        "hádanky",
        "kalendáře",
        "zpěvníky",
        "kuchařky",
    ],
    subjects: &[
        ("romány", "fiction"),
        ("povídky", "fiction / short stories"),
        ("detektiv", "fiction / mystery & detective"),
        ("thriller", "fiction / thrillers"),
        ("napínav", "fiction / thrillers"),
        ("fantasy", "fiction / fantasy"),
        ("vědeckofantast", "fiction / science fiction"),
        ("vědecko-fantast", "fiction / science fiction"),
        ("sci-fi", "fiction / science fiction"),
        ("milostn", "fiction / romance"),
        ("historické romány", "fiction / historical"),
        ("historické povídky", "fiction / historical"),
        ("historické příběhy", "fiction / historical"),
        ("kriminální", "fiction / mystery & detective"),
        ("romantické", "fiction / romance"),
        ("válečné", "war stories"),
        ("horor", "fiction / horror"),
        ("dobrodružn", "fiction / action & adventure"),
        ("psychologick", "fiction / literary"),
        ("humoristick", "humor"),
        ("komiks", "comics & graphic novels"),
        ("poezie", "poetry"),
        ("básně", "poetry"),
        ("divadelní hry", "drama"),
        ("pohádky", "fairy tales"),
        ("obrázkové knihy", "picture books"),
        ("leporela", "picture books"),
    ],
    kids: &["pro děti", "dětsk", "obrázkové knihy", "leporela"],
    teens: &["pro mládež"],
    ..PLAIN
};

pub const FENNICA: Profile = Profile {
    literature: &["romaanit", "kertomukset", "novellit", "kaunokirjallisuus", "proosa"],
    skipped: &[
        "oppikirjat",
        "harjoituskirjat",
        "värityskirjat",
        "tehtäväkirjat",
        "kalenterit",
        "laulukirjat",
    ],
    subjects: &[
        ("romaanit", "fiction"),
        ("kertomukset", "fiction"),
        ("novellit", "fiction / short stories"),
        ("dekkarit", "fiction / mystery & detective"),
        ("salapoliisi", "fiction / mystery & detective"),
        ("rikosromaanit", "fiction / mystery & detective"),
        ("jännitys", "fiction / thrillers"),
        ("trillerit", "fiction / thrillers"),
        ("fantasia", "fiction / fantasy"),
        ("tieteis", "fiction / science fiction"),
        ("rakkausromaanit", "fiction / romance"),
        ("historialliset romaanit", "fiction / historical"),
        ("kauhu", "fiction / horror"),
        ("seikkailu", "fiction / action & adventure"),
        ("huumori", "humor"),
        ("sarjakuvat", "comics & graphic novels"),
        ("runot", "poetry"),
        ("näytelmät", "drama"),
        ("sadut", "fairy tales"),
        ("kuvakirjat", "picture books"),
    ],
    kids: &["lastenkirjallisuus", "kuvakirjat"],
    teens: &["nuortenkirjallisuus"],
    ..PLAIN
};

pub const NB: Profile = Profile {
    literature: &["romaner", "noveller", "fortellinger", "skjønnlitteratur", "dikt"],
    skipped: &[
        "lærebøker",
        "arbeidsbøker",
        "fargeleggingsbøker",
        "aktivitetsbøker",
        "kalendere",
        "sangbøker",
        "avhandlinger",
    ],
    subjects: &[
        ("romaner", "fiction"),
        ("fortellinger", "fiction"),
        ("noveller", "fiction / short stories"),
        ("kriminalromaner", "fiction / mystery & detective"),
        ("spenningsromaner", "fiction / thrillers"),
        ("fantasy", "fiction / fantasy"),
        ("science fiction", "fiction / science fiction"),
        ("kjærlighetsromaner", "fiction / romance"),
        ("historiske romaner", "fiction / historical"),
        ("grøsser", "fiction / horror"),
        ("humor", "humor"),
        ("tegneserier", "comics & graphic novels"),
        ("dikt", "poetry"),
        ("skuespill", "drama"),
        ("eventyr", "fairy tales"),
        ("bildebøker", "picture books"),
        ("memoarer", "memoir"),
        ("erindringer", "memoir"),
    ],
    kids: &["barnebøker", "bildebøker", "barnelitteratur"],
    teens: &["ungdomsromaner", "ungdomslitteratur"],
    ..PLAIN
};

pub const BNE: Profile = Profile {
    literature: &[
        "novelas",
        "cuentos",
        "relatos",
        "poesía",
        "teatro",
        "narrativa",
        "cómics",
        "novelas gráficas",
        "microrrelatos",
    ],
    skipped: &[
        "libros de texto",
        "cuadernos de ejercicios",
        "libros para colorear",
        "libros de actividades",
        "calendarios",
        "cancioneros",
        "guías didácticas",
        "pasatiempos",
    ],
    subjects: &[
        ("novelas", "fiction"),
        ("novelas policiacas", "fiction / mystery & detective"),
        ("novelas negras", "fiction / mystery & detective"),
        ("ciencia ficción", "fiction / science fiction"),
        ("novelas fantásticas", "fiction / fantasy"),
        ("fantasía", "fiction / fantasy"),
        ("novelas románticas", "fiction / romance"),
        ("novelas rosa", "fiction / romance"),
        ("novelas históricas", "fiction / historical"),
        ("novelas de terror", "fiction / horror"),
        ("novelas de aventuras", "fiction / action & adventure"),
        ("novelas de suspense", "fiction / thrillers"),
        ("novelas de amor", "fiction / romance"),
        ("novelas de acción y aventuras", "fiction / action & adventure"),
        ("novelas psicológicas", "fiction / literary"),
        ("novelas sociales", "fiction / literary"),
        ("novelas del oeste", "fiction / westerns"),
        ("novelas de guerra", "war stories"),
        ("cuentos fantásticos", "fiction / fantasy"),
        ("cómics fantásticos", "fiction / fantasy"),
        ("cómics de terror", "fiction / horror"),
        ("cómics del oeste", "fiction / westerns"),
        ("cómics de detectives", "fiction / mystery & detective"),
        ("cómics negros", "fiction / crime"),
        ("cómics de amor", "fiction / romance"),
        ("cómics históricos", "fiction / historical"),
        ("cómics de guerra", "war stories"),
        ("cómics del espacio", "fiction / science fiction"),
        ("cómics distópicos", "fiction / dystopian"),
        ("cómics de espionaje", "fiction / thrillers"),
        ("cómics de acción y aventuras", "fiction / action & adventure"),
        ("cómics de humor", "humor"),
        ("mangas", "comics & graphic novels"),
        ("novelas de espionaje", "fiction / thrillers"),
        ("thrillers", "fiction / thrillers"),
        ("cuentos", "fiction / short stories"),
        ("relatos", "fiction / short stories"),
        ("humor", "humor"),
        ("poesía", "poetry"),
        ("teatro", "drama"),
        ("cómics", "comics & graphic novels"),
        ("novelas gráficas", "comics & graphic novels"),
        ("historietas", "comics & graphic novels"),
        ("cuentos de hadas", "fairy tales"),
        ("álbumes ilustrados", "picture books"),
        ("libros ilustrados", "picture books"),
    ],
    kids: &[
        "literatura infantil",
        "cuentos infantiles",
        "libros infantiles",
        "álbumes ilustrados",
        "infantiles",
    ],
    teens: &["juvenil"],
    ..PLAIN
};

/// The shelves of Montreal's libraries and the classes of Hong Kong's list of books.
pub const SHELVES: Profile = Profile {
    literature: &["fiction", "小說"],
    subjects: &[
        ("小說", "fiction"),
        ("fiction", "fiction"),
        ("漫畫", "comics & graphic novels"),
        ("傳記", BIOGRAPHY),
        ("biography", BIOGRAPHY),
    ],
    kids: &["兒童", "children", "jeunesse"],
    ..PLAIN
};

pub const LNB_LV: Profile = Profile {
    literature: &[
        "romāni",
        "stāsti",
        "dzeja",
        "proza",
        "daiļliteratūra",
        "noveles",
        "lugas",
        "pasakas",
        "komiksi",
    ],
    skipped: &[
        "krāsojamās grāmatas",
        "uzlīmju grāmatas",
        "uzdevumi",
        "mācību līdzekļi",
        "attēlu mīklas",
        "promocijas darb",
        "uzziņu līdzekļi",
        "gadagrāmatas",
        "kalendāri",
        "dziesm",
    ],
    subjects: &[
        ("romāni", "fiction"),
        ("stāsti", "fiction"),
        ("proza", "fiction"),
        ("detektīv", "fiction / mystery & detective"),
        ("kriminālromāni", "fiction / mystery & detective"),
        ("trilleri", "fiction / thrillers"),
        ("fantāzij", "fiction / fantasy"),
        ("fantastiskā proza", "fiction / fantasy"),
        ("spriedzes proza", "fiction / thrillers"),
        ("vēsturiskā proza", "fiction / historical"),
        ("romantiskā proza", "fiction / romance"),
        ("fantastika", "fiction / science fiction"),
        ("mīlas", "fiction / romance"),
        ("vēsturiskie romāni", "fiction / historical"),
        ("šausmu", "fiction / horror"),
        ("piedzīvojumu", "fiction / action & adventure"),
        ("humor", "humor"),
        ("noveles", "fiction / short stories"),
        ("dzeja", "poetry"),
        ("lugas", "drama"),
        ("komiksi", "comics & graphic novels"),
        ("pasakas", "fairy tales"),
        ("bilžu grāmatas", "picture books"),
    ],
    kids: &["bērn", "cietlapu grāmatas"],
    teens: &["jauniešiem", "pusaudž"],
    ..PLAIN
};

pub const LOC: Profile = Profile {
    literature: &["fiction", "novels", "short stories", "poetry", "drama"],
    nonfiction: &["cookbooks"],
    skipped: &["coloring books", "textbooks", "readers (", "exercises"],
    subjects: &[
        ("detective and mystery", "fiction / mystery & detective"),
        ("science fiction", "fiction / science fiction"),
        ("fantasy", "fiction / fantasy"),
        ("romance", "fiction / romance"),
        ("historical fiction", "fiction / historical"),
        ("horror", "fiction / horror"),
        ("thrillers", "fiction / thrillers"),
        ("adventure", "fiction / action & adventure"),
        ("short stories", "fiction / short stories"),
        ("humor", "humor"),
        ("comics", "comics & graphic novels"),
        ("graphic novels", "comics & graphic novels"),
        ("picture books", "picture books"),
        ("fairy tales", "fairy tales"),
        ("poetry", "poetry"),
        ("drama", "drama"),
    ],
    kids: &["juvenile", "children's"],
    teens: &["young adult"],
    ..PLAIN
};

/// Literary forms named in the first words of a 245 `$b` subtitle (`roman`, `versek`).
const FORM_WORDS: &[(&str, &str)] = &[
    ("roman", "fiction"),
    ("romaner", "fiction"),
    ("regény", "fiction"),
    ("kisregény", "fiction"),
    ("regények", "fiction"),
    ("kriminalroman", "fiction / mystery & detective"),
    ("krimi", "fiction / mystery & detective"),
    ("thriller", "fiction / thrillers"),
    ("krimithriller", "fiction / thrillers"),
    ("spenningsroman", "fiction / thrillers"),
    ("noveller", "fiction / short stories"),
    ("fortællinger", "fiction / short stories"),
    ("fortellinger", "fiction / short stories"),
    ("elbeszélések", "fiction / short stories"),
    ("novellák", "fiction / short stories"),
    ("nuvele", "fiction / short stories"),
    ("povestiri", "fiction / short stories"),
    ("öyküler", "fiction / short stories"),
    ("hikayeler", "fiction / short stories"),
    ("pripovijetke", "fiction / short stories"),
    ("novele", "fiction / short stories"),
    ("contes", "fiction / short stories"),
    ("narracions", "fiction / short stories"),
    ("novel·la", "fiction"),
    ("digte", "poetry"),
    ("dikt", "poetry"),
    ("versek", "poetry"),
    ("poezii", "poetry"),
    ("versuri", "poetry"),
    ("poeme", "poetry"),
    ("şiirler", "poetry"),
    ("pjesme", "poetry"),
    ("poemes", "poetry"),
    ("skuespil", "drama"),
    ("skuespill", "drama"),
    ("színmű", "drama"),
    ("eventyr", "fairy tales"),
    ("mesék", "fairy tales"),
    ("masallar", "fairy tales"),
    ("роман", "fiction"),
    ("повість", "fiction"),
    ("повісті", "fiction"),
    ("повест", "fiction"),
    ("оповідання", "fiction / short stories"),
    ("новели", "fiction / short stories"),
    ("разкази", "fiction / short stories"),
    ("приповетке", "fiction / short stories"),
    ("приче", "fiction / short stories"),
    ("pripovetke", "fiction / short stories"),
    ("priče", "fiction / short stories"),
    ("вірші", "poetry"),
    ("поезії", "poetry"),
    ("поезія", "poetry"),
    ("стихове", "poetry"),
    ("стихотворения", "poetry"),
    ("песме", "poetry"),
    ("pesme", "poetry"),
    ("казки", "fairy tales"),
    ("приказки", "fairy tales"),
    ("μυθιστόρημα", "fiction"),
    ("νουβέλα", "fiction"),
    ("διηγήματα", "fiction / short stories"),
    ("ποιήματα", "poetry"),
    ("ποίηση", "poetry"),
    ("παραμύθια", "fairy tales"),
    ("رواية", "fiction"),
    ("قصص", "fiction / short stories"),
    ("شعر", "poetry"),
    ("مسرحية", "drama"),
    ("רומן", "fiction"),
    ("סיפורים", "fiction / short stories"),
    ("שירים", "poetry"),
    ("מחזה", "drama"),
];

pub const UNION: Profile = Profile {
    joins: true,
    forms: FORM_WORDS,
    literature: &["fiktionale darstellung", "erzählende literatur", "theaterstück"],
    nonfiction: &[
        "aufsatzsammlung",
        "biografie",
        "interview",
        "sachbilderbuch",
        "sachbuch",
        "lehrbuch",
        "briefsammlung",
        "wörterbuch",
        "quelle",
        "bildband",
        "einführung",
        "kommentar",
        "ratgeber",
        "führer",
        "erlebnisbericht",
        "reisebericht",
    ],
    skipped: &[
        "hochschulschrift",
        "konferenzschrift",
        "bibliografie",
        "schulbuch",
        "lehrmittel",
        "katalog",
        "festschrift",
        "verzeichnis",
    ],
    subjects: &[
        ("fiktionale darstellung", "fiction"),
        ("erzählende literatur", "fiction"),
        ("comic", "comics & graphic novels"),
        ("graphic novel", "comics & graphic novels"),
        ("bilderbuch", "picture books"),
        ("märchen", "fairy tales"),
        ("humoristische darstellung", "humor"),
        ("theaterstück", "drama"),
    ],
    kids: &["kinderbuch", "bilderbuch"],
    teens: &["jugendbuch"],
    ..PLAIN
};

pub const AMERICAN: Profile = Profile { joins: true, forms: FORM_WORDS, ..LOC };

pub const LOC_ZH: Profile =
    Profile { classes: &[("PL", 2250, 3300), ("PZ", 0, 10_000)], ..LOC };

const BNF_SUBJECTS: [(&str, &str); 13] = [
    ("policier", "fiction / mystery & detective"),
    ("science-fiction", "fiction / science fiction"),
    ("fantasy", "fiction / fantasy"),
    ("sentimental", "fiction / romance"),
    ("d'amour", "fiction / romance"),
    ("historique", "fiction / historical"),
    ("horreur", "fiction / horror"),
    ("thriller", "fiction / thrillers"),
    ("aventure", "fiction / action & adventure"),
    ("albums", "picture books"),
    ("bandes dessinées", "comics & graphic novels"),
    ("contes", "fairy tales"),
    ("humour", "humor"),
];

const BN_PT_SUBJECTS: [(&str, &str); 13] = [
    ("policia", "fiction / mystery & detective"),
    ("ficção científica", "fiction / science fiction"),
    ("fantasia", "fiction / fantasy"),
    ("romances de amor", "fiction / romance"),
    ("romances históricos", "fiction / historical"),
    ("terror", "fiction / horror"),
    ("suspense", "fiction / thrillers"),
    ("aventuras", "fiction / action & adventure"),
    ("livros ilustrados", "picture books"),
    ("banda desenhada", "comics & graphic novels"),
    ("histórias em quadrinhos", "comics & graphic novels"),
    ("contos de fadas", "fairy tales"),
    ("humor", "humor"),
];

const GENRE_FORMS: &[(&str, &str)] = &[
    ("detective and mystery", "fiction / mystery & detective"),
    ("mystery and detective", "fiction / mystery & detective"),
    ("mystery fiction", "fiction / mystery & detective"),
    ("crime fiction", "fiction / crime"),
    ("noir fiction", "fiction / crime"),
    ("thrillers", "fiction / thrillers"),
    ("suspense fiction", "fiction / thrillers"),
    ("spy fiction", "fiction / thrillers"),
    ("spy stories", "fiction / thrillers"),
    ("science fiction", "fiction / science fiction"),
    ("fantasy fiction", "fiction / fantasy"),
    ("paranormal fiction", "fiction / fantasy"),
    ("romance fiction", "fiction / romance"),
    ("love stories", "fiction / romance"),
    ("historical fiction", "fiction / historical"),
    ("horror fiction", "fiction / horror"),
    ("horror tales", "fiction / horror"),
    ("ghost stories", "fiction / horror"),
    ("adventure fiction", "fiction / action & adventure"),
    ("adventure stories", "fiction / action & adventure"),
    ("sea stories", "fiction / action & adventure"),
    ("western stories", "fiction / westerns"),
    ("western fiction", "fiction / westerns"),
    ("war fiction", "war stories"),
    ("war stories", "war stories"),
    ("dystopia", "fiction / dystopian"),
    ("psychological fiction", "fiction / literary"),
    ("domestic fiction", "fiction / literary"),
    ("humorous fiction", "humor"),
    ("humorous stories", "humor"),
    ("graphic novels", "comics & graphic novels"),
    ("comic books, strips", "comics & graphic novels"),
    ("comics", "comics & graphic novels"),
    ("picture books", "picture books"),
    ("fairy tales", "fairy tales"),
];

const UDC_FORMS: [(&str, &str); 5] = [
    ("-1", "poetry"),
    ("-2", "drama"),
    ("-31", "fiction"),
    ("-32", "fiction / short stories"),
    ("-93", "juvenile fiction"),
];

pub struct Unimarc {
    source: Source,
    language: &'static str,
    subjects: &'static [(&'static str, &'static str)],
}

pub const BNF: Unimarc =
    Unimarc { source: Source::Bnf, language: "fre", subjects: &BNF_SUBJECTS };

pub const BN_PT: Unimarc =
    Unimarc { source: Source::BnPt, language: "por", subjects: &BN_PT_SUBJECTS };

const BNF_CLASSES: [(&str, &str); 5] = [
    ("801", "poetry"),
    ("802", "drama"),
    ("803", "fiction"),
    ("805", "comics & graphic novels"),
    ("809", "juvenile fiction"),
];

pub struct Field<'a> {
    pub tag: &'a str,
    pub value: &'a str,
    pub subfields: Vec<(char, &'a str)>,
}

impl<'a> Field<'a> {
    fn get(&self, code: char) -> Option<&'a str> {
        let found = self.subfields.iter().find(|(known, _)| *known == code);
        found.map(|&(_, value)| value)
    }
}

#[derive(Default)]
pub struct Marc<'a> {
    pub leader: &'a str,
    pub fields: Vec<Field<'a>>,
}

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn attribute<'a>(tag: &'a str, name: &str) -> &'a str {
    let pattern = format!("{name}=\"");
    let Some(start) = tag.find(&pattern).map(|at| at + pattern.len()) else {
        return "";
    };
    tag[start..].split('"').next().unwrap_or_default()
}

impl<'a> Marc<'a> {
    pub fn xml(text: &'a str) -> Marc<'a> {
        let mut marc = Marc::default();
        let mut rest = text;
        while let Some(open) = rest.find('<') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('>') else { break };
            let tag = &after[..close];
            rest = &after[close + 1..];
            if tag.starts_with(['/', '?', '!']) || tag.ends_with('/') {
                continue;
            }
            let name = local_name(tag.split_whitespace().next().unwrap_or_default());
            let content = &rest[..rest.find('<').unwrap_or(rest.len())];
            let field = |value| Field {
                tag: attribute(tag, "tag"),
                value,
                subfields: Vec::new(),
            };
            match name {
                "leader" => marc.leader = content,
                "controlfield" => marc.fields.push(field(content)),
                "datafield" => marc.fields.push(field("")),
                "subfield" => {
                    let code = attribute(tag, "code").chars().next().unwrap_or(' ');
                    let content = without_codes(content);
                    let last = marc.fields.last_mut();
                    last.into_iter()
                        .for_each(|field| field.subfields.push((code, content)));
                }
                _ => {}
            }
        }
        marc
    }

    pub fn binary(bytes: &'a [u8]) -> Option<Marc<'a>> {
        let bytes = bytes.trim_ascii_start();
        let leader = std::str::from_utf8(bytes.get(..24)?).ok()?;
        let base: usize = leader.get(12..17)?.trim().parse().ok()?;
        let directory = bytes.get(24..base.checked_sub(1)?)?;
        let mut marc = Marc { leader, fields: Vec::new() };
        for entry in directory.as_chunks::<12>().0 {
            let number = |range: std::ops::Range<usize>| -> Option<usize> {
                std::str::from_utf8(&entry[range]).ok()?.parse().ok()
            };
            let (Some(length), Some(start)) = (number(3..7), number(7..12)) else {
                continue;
            };
            let data = bytes.get(base + start..base + start + length);
            let text = data.and_then(|data| std::str::from_utf8(data).ok());
            let (Ok(tag), Some(text)) = (std::str::from_utf8(&entry[..3]), text) else {
                continue;
            };
            let text = text.trim_end_matches('\u{1e}');
            if tag < "010" {
                marc.fields.push(Field { tag, value: text, subfields: Vec::new() });
                continue;
            }
            let parts = text.split('\u{1f}').skip(1);
            let subfields = parts
                .filter_map(|part| {
                    let code = part.chars().next()?;
                    Some((code, &part[code.len_utf8()..]))
                })
                .collect();
            marc.fields.push(Field { tag, value: "", subfields });
        }
        Some(marc)
    }

    pub fn vernacular(mut self) -> Self {
        let link = |field: &Field<'a>| field.get('6').and_then(|link| link.get(..3));
        let scripts: Vec<&str> = self
            .fields
            .iter()
            .filter(|field| field.tag == "880")
            .filter_map(link)
            .collect();
        let romanized = |field: &Field<'a>| {
            scripts.contains(&field.tag) && link(field) == Some("880")
        };
        self.fields.retain(|field| !romanized(field));
        for field in &mut self.fields {
            if let Some(tag) = link(field).filter(|_| field.tag == "880") {
                field.tag = tag;
            }
        }
        self
    }

    pub fn control(&self, tag: &str) -> &'a str {
        self.fields(tag).next().map_or("", |field| field.value)
    }

    pub fn fields<'b>(&'b self, tag: &'b str) -> impl Iterator<Item = &'b Field<'a>> {
        self.fields.iter().filter(move |field| field.tag == tag)
    }

    pub fn values<'b>(
        &'b self,
        tag: &'b str,
        code: char,
    ) -> impl Iterator<Item = &'a str> {
        let subfields = self.fields(tag).flat_map(|field| field.subfields.iter());
        subfields.filter(move |(found, _)| *found == code).map(|&(_, text)| text)
    }

    pub fn first(&self, tag: &str, code: char) -> &'a str {
        self.values(tag, code).next().unwrap_or_default()
    }

    fn authored_contributor(&self) -> Option<&Field<'a>> {
        let is_author = |field: &&Field| {
            let roles =
                field.subfields.iter().filter(|(code, _)| matches!(code, 'e' | '4'));
            let mut roles = roles.map(|(_, role)| role.to_lowercase());
            roles.any(|role| AUTHOR_ROLES.iter().any(|known| role.starts_with(known)))
        };
        self.fields("700").find(is_author)
    }
}

fn field_text(text: &str) -> String {
    let noted = CATALOGUING_NOTES.iter();
    let text = noted.fold(clean(text), |text, note| text.replace(note, ""));
    let text = text.replace(['¬', '<', '>', '[', ']'], "");
    let text = text.split(" = ").next().unwrap_or_default();
    let text = text.split(" : ").next().unwrap_or_default();
    let text = text.trim_end_matches([' ', ':', '/', ';', '=', ',', '.', '؛', '،', '\\']);
    let text = text.trim_end_matches([' ', '／', '：', '；', '，', '＝']);
    undivided(text.trim_start())
}

/// American libraries write `中国 法制史` with a space after every word.
fn undivided(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let words = text.split(' ').count();
    let is_divided = words > 1 && characters.len() < 4 * words;
    if !is_divided || !text.contains(catalog::is_cjk) {
        return text.to_string();
    }
    let unspaced =
        |character: char| catalog::is_cjk(character) || !character.is_alphanumeric();
    let kept = characters.iter().enumerate().filter(|&(index, &character)| {
        character != ' '
            || !unspaced(characters[index - 1])
            || !unspaced(characters[index + 1])
    });
    kept.map(|(_, character)| character).collect()
}

fn genre_term(term: &str) -> String {
    let term = term.split(" (").next().unwrap_or(term);
    clean(term).trim_end_matches('.').to_lowercase()
}

fn genre_terms(marc: &Marc) -> Vec<String> {
    let about_person = marc.fields("600").next().is_some();
    let fields = ["655", "380"].iter().flat_map(|tag| marc.fields(tag));
    let stated = fields.filter(|field| !about_person || field.get('8').is_none());
    let terms = stated.flat_map(|field| field.subfields.iter());
    let terms = terms.filter(|(code, _)| *code == 'a');
    let forms = ["650", "651", "655"].iter().flat_map(|tag| marc.values(tag, 'v'));
    terms.map(|&(_, term)| term).chain(forms).map(genre_term).collect()
}

fn subtitle_words(marc: &Marc) -> Vec<String> {
    let subtitle = marc.first("245", 'b').to_lowercase();
    let words =
        subtitle.split(|character: char| !character.is_alphabetic() && character != '·');
    let words = words.filter(|word| !word.is_empty());
    words.take(SUBTITLE_WORDS).map(str::to_string).collect()
}

fn dewey_subject(marc: &Marc) -> Option<&'static str> {
    marc.fields("082").find_map(|field| {
        let code = field.get('a')?.trim_matches(['[', ']']);
        let national = field.get('2').is_some_and(|scheme| scheme.contains("sdnb"));
        match (code, national) {
            ("B", true) | ("Fic", _) => Some("fiction"),
            ("K", true) => Some(JUVENILE),
            ("E", false) => Some("picture books"),
            ("B" | "92" | "920", false) => Some(BIOGRAPHY),
            _ => None,
        }
    })
}

fn mentions(terms: &[String], stems: &[&str]) -> bool {
    let named = |term: &String| stems.iter().any(|stem| term.contains(stem));
    terms.iter().any(named)
}

fn isbn_keys<'a>(values: impl Iterator<Item = &'a str>) -> Vec<u32> {
    let mut keys = Vec::new();
    for key in values.filter_map(catalog::isbn_key) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// K10plus leaves codes of script and language before a text: `$UCyrl$Lrus%Москва`.
fn without_codes(text: &str) -> &str {
    let coded = text.split_once("$L").filter(|_| text.starts_with('$'));
    let text = coded.map_or(text, |(_, rest)| rest.get(3..).unwrap_or_default());
    if coded.is_some() { text.trim_start_matches('%') } else { text }
}

pub fn heading_name(heading: &str) -> String {
    let parts = heading.split([',', '،']).map(str::trim);
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    normalized_name(&parts.join(", "))
}

/// `$aJan Paweł$bII` is `Jan Paweł II`. With a full stop it is an initial.
fn numbered_name(field: &Field) -> String {
    let name = heading_name(field.get('a').unwrap_or_default());
    let numeral = field.get('b').unwrap_or_default().trim_matches([',', ' ']);
    match is_numeral(numeral) {
        true if !name.is_empty() => format!("{name} {numeral}"),
        _ => name,
    }
}

fn is_numeral(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|letter| "IVX".contains(letter))
}

fn without_heading(series: &str) -> &str {
    let Some((heading, name)) = series.split_once(": ") else {
        return series;
    };
    let surname = heading.split(", ").next().unwrap_or_default();
    let personal = heading.contains(", ")
        && !surname.contains(char::is_numeric)
        && surname.split(' ').count() <= HEADING_WORDS;
    if personal { name } else { series }
}

fn part_title(part: &str) -> &str {
    let part = part.split(". - ").next().unwrap_or_default();
    let part = part.split(" / ").next().unwrap_or_default();
    if part.starts_with(['-', '(']) { "" } else { part }
}

fn series_of(marc: &Marc, title: &str, tags: &[&str], code: char) -> (String, u16) {
    let title = field_text(title);
    let parsed = tags.iter().find_map(|tag| {
        let volume = first_number(marc.first(tag, 'v'))?;
        let statement = without_heading(marc.first(tag, code));
        let name = field_text(statement.split(" / ").next().unwrap_or(statement));
        let (name, _) = release::parse_series(&[name.as_str()])?;
        is_volume(volume, &name, &title).then_some((name, volume))
    });
    parsed.unwrap_or_default()
}

fn is_volume_number(text: &str) -> bool {
    let words = text.split(|character: char| !character.is_alphabetic());
    let mut words = words.filter(|word| !word.is_empty()).map(str::to_lowercase);
    words.all(|word| VOLUME_PARTS.contains(&word.as_str()))
}

fn titled(main: &str, part: &str, number: &str, series: (String, u16)) -> Option<Titled> {
    let main = field_text(main);
    let part = field_text(part);
    let volume = first_number(number).filter(|_| is_volume_number(number));
    if let Some(volume) = volume.filter(|&volume| volume > 0) {
        let title = match part.is_empty() {
            true => format!("{main} {volume}"),
            false => part,
        };
        return match volume <= MAX_SERIAL_VOLUME {
            true => Some((title, main, volume)),
            false => Some((title, String::new(), 0)),
        };
    }
    let (series, volume) = series;
    let title = match volume > 0 && match_key(&main) == match_key(&series) {
        true => format!("{main} {volume}"),
        false => without_series(&main, &series),
    };
    let usable = !title.is_empty() && !is_genre(&title) && !is_numbered_genre(&title);
    usable.then_some((title, series, volume))
}

type Titled = (String, String, u16);

/// Theses and conference proceedings.
fn is_academic(marc: &Marc, fixed: &[char]) -> bool {
    marc.fields("502").next().is_some() || fixed.get(29) == Some(&'1')
}

fn in_classes(marc: &Marc, classes: &[(&str, u16, u16)]) -> bool {
    let calls = marc.values("050", 'a').chain(marc.values("090", 'a'));
    calls.into_iter().any(|call| {
        classes.iter().any(|&(prefix, from, to)| {
            let number = call.strip_prefix(prefix).and_then(first_number);
            number.is_some_and(|number| (from..to).contains(&number))
        })
    })
}

fn is_text_class(classes: Vec<&str>) -> bool {
    let philological =
        |class: &&str| BKL_PHILOLOGY.iter().any(|main| class.starts_with(main));
    classes.iter().all(philological)
        && classes.iter().any(|class| BKL_TEXTS.contains(class))
}

fn class_topic(marc: &Marc) -> Option<u8> {
    let dewey = marc.values("082", 'a').find_map(tags::dewey_topic);
    let udc = || udc_codes(marc).find_map(tags::udc_topic);
    dewey.or_else(udc).or_else(|| marc.values("050", 'a').find_map(tags::lc_topic))
}

fn udc_codes<'a>(marc: &'a Marc) -> impl Iterator<Item = &'a str> {
    marc.values("080", 'a').chain(marc.values("081", 'a'))
}

fn literary_class(marc: &Marc) -> (bool, bool) {
    let udc: Vec<&str> = udc_codes(marc).collect();
    let classes = |scheme: &'static str| {
        let fields = marc.fields("084");
        let scheme = fields.filter(move |field| field.get('2') == Some(scheme));
        scheme.filter_map(|field| field.get('a'))
    };
    let ykl: Vec<&str> = classes("ykl").collect();
    let literary = udc.iter().any(|code| code.starts_with("821"))
        || ykl
            .iter()
            .any(|code| ("80".."86").contains(&code.get(..2).unwrap_or_default()))
        || is_text_class(classes("bkl").collect());
    let juvenile = udc.iter().any(|code| code.starts_with("821") && code.contains("-93"))
        || ykl.iter().any(|code| code.starts_with("85"));
    (literary, juvenile)
}

fn marc_format(marc: &Marc, source: Source, terms: &[String], comics: bool) -> u8 {
    let bindings = marc.values("920", 'a').filter(|_| source == Source::Bnp);
    let notes = marc.values("020", 'a').filter_map(|isbn| isbn.split_once('('));
    let notes = notes.map(|(_, note)| note);
    let qualifiers = marc.values("020", 'q').chain(notes).chain(bindings);
    let qualifiers = qualifiers.collect::<Vec<_>>().join(" ").to_lowercase();
    let online = marc.values("338", 'b').any(|carrier| carrier == "cr");
    let electronic = ELECTRONIC.iter().any(|kind| qualifiers.contains(kind));
    let digital = online || electronic || mentions(terms, &["e-raamat", "e-book"]);
    let stated = match () {
        _ if comics => COMIC,
        _ if digital => EBOOK,
        _ if BOUND.iter().any(|kind| qualifiers.contains(kind)) => HARDCOVER,
        _ => format_of(&qualifiers),
    };
    let terms = || marc.values("020", 'c').map(format_of).find(|&format| format > 0);
    if stated > 0 { stated } else { terms().unwrap_or(0) }
}

/// The price in the terms of an ISBN, or in its note like `: DM 9.80 (kart.)`.
fn marc_price(marc: &Marc) -> String {
    let notes = marc.values("020", 'q').filter(|note| note.contains(':'));
    let prices = marc.values("020", 'c').chain(notes).map(libraries::price_of);
    prices.into_iter().find(|price| !price.is_empty()).unwrap_or_default()
}

struct Reader {
    kid: bool,
    teen: bool,
    picture: bool,
    comics: bool,
    poetry: bool,
    drama: bool,
    fiction: bool,
}

fn classes(reader: &Reader) -> Classes {
    Classes {
        classified: 1,
        picture: u16::from(reader.picture),
        juvenile: u16::from(reader.kid || reader.teen),
        comics: u16::from(reader.comics),
        poetry: u16::from(reader.poetry),
        drama: u16::from(reader.drama),
        kid: u16::from(reader.kid),
        teen: u16::from(reader.teen),
        young_picture: u16::from(reader.picture),
        ..Classes::default()
    }
}

const MARC21_HEADINGS: [&str; 6] = ["650", "651", "653", "655", "648", "689"];
const UNIMARC_HEADINGS: [&str; 4] = ["606", "607", "608", "610"];

fn themes(marc: &Marc, tags: &[&str]) -> Vec<u16> {
    let fields = tags.iter().flat_map(|&tag| marc.fields(tag));
    let subfields = fields.flat_map(|field| field.subfields.iter());
    let headings = subfields.filter(|(code, _)| matches!(code, 'a' | 'x' | 'v'));
    tags::themes_of(headings.map(|&(_, text)| text))
}

fn finished(mut subjects: Vec<&'static str>, reader: &Reader) -> Vec<&'static str> {
    let base = match () {
        _ if reader.teen => Some("young adult fiction"),
        _ if reader.kid => Some("juvenile fiction"),
        _ if reader.fiction => Some("fiction"),
        _ => None,
    };
    subjects.extend(base);
    subjects.sort_unstable();
    subjects.dedup();
    subjects
}

fn erb_id(control: &str) -> Option<u32> {
    let digits = control.strip_prefix('b')?;
    let number: u32 = digits.get(..digits.len().checked_sub(1)?)?.parse().ok()?;
    (number > 0 && number < ERB_IDS).then_some(SYNTHETIC + number)
}

fn bne_sequence(control: &str) -> Option<String> {
    let core: u64 = control.strip_prefix("99")?.get(..control.len() - 7)?.parse().ok()?;
    Some((core / 10).checked_sub(BNE_SEQUENCE_START)?.to_string())
}

fn lnb_lv_sequence(control: &str) -> Option<String> {
    let (prefix, digits) = control.split_once('-')?;
    let slot = LNB_LV_PREFIXES.iter().position(|known| *known == prefix)? as u32;
    let number: u32 = digits.parse().ok().filter(|&number| number < LNB_LV_SLOT)?;
    Some((slot * LNB_LV_SLOT + number).to_string())
}

fn marc_id(source: Source, control: &str, language: usize) -> Option<u32> {
    if source.is_pooled(language) {
        return Some(source.pooled_id(control));
    }
    let sequence = match source {
        Source::Erb => return erb_id(control),
        Source::K10plus | Source::Loc | Source::Harvard | Source::Columbia => {
            return Some(source.slot_id(control, language));
        }
        Source::Bne => bne_sequence(control),
        Source::LnbLv | Source::LnbRu => lnb_lv_sequence(control),
        Source::B3kat => control.strip_prefix("BV").map(str::to_string),
        _ => None,
    };
    Some(source.local_id(sequence.as_deref().unwrap_or(control)))
}

pub fn authority_id(value: &str) -> Option<String> {
    let value = value.trim();
    let tail = value.trim_end_matches('/').rsplit(['/', ')']).next()?;
    let scheme = match () {
        _ if value.starts_with("(DE-588)") || value.contains("d-nb.info/gnd/") => "gnd",
        _ if value.contains("viaf.org") => "viaf",
        _ if value.contains("isni") => "isni",
        _ if value.contains("wikidata.org") => "wikidata",
        _ if value.contains("id.loc.gov") => "lc",
        _ => return None,
    };
    let tail = tail.replace(' ', "");
    (!tail.is_empty()).then(|| format!("{scheme}:{tail}"))
}

fn heading_authorities(marc: &Marc) -> Vec<String> {
    let heading = marc.fields("100").next();
    let values = heading.into_iter().flat_map(|field| field.subfields.iter());
    let linked = values.filter(|(code, _)| matches!(code, '0' | '1'));
    linked.filter_map(|(_, value)| authority_id(value)).collect()
}

fn contributors(marc: &Marc) -> Vec<(&'static str, String)> {
    let mut found: Vec<(&'static str, String)> = Vec::new();
    for field in marc.fields("700").chain(marc.fields("702")) {
        let mut roles =
            field.subfields.iter().filter(|(code, _)| matches!(code, 'e' | '4'));
        let Some(role) = roles.find_map(|(_, role)| people::role_of(role)) else {
            continue;
        };
        let surname = field.get('a').unwrap_or_default();
        let name = match field.get('b').map(clean) {
            Some(given) if !given.is_empty() && !is_numeral(given.trim_matches(',')) => {
                normalized_name(&format!("{given} {surname}"))
            }
            _ => numbered_name(field),
        };
        let known = found.iter().any(|(_, seen)| people::same_name(seen, &name));
        if !name.is_empty() && !known && found.len() < people::MAX_CONTRIBUTORS {
            found.push((role, name));
        }
    }
    found
}

pub fn translators(contributors: &[(&'static str, String)]) -> Vec<String> {
    let translating = contributors.iter().filter(|(role, _)| *role == "translator");
    translating.map(|(_, name)| name.clone()).collect()
}

fn publisher(marc: &Marc, tags: &[&str], code: char) -> String {
    let found = tags.iter().find_map(|tag| marc.values(tag, code).next());
    field_text(found.unwrap_or_default())
}

fn birth_year(dates: &str) -> u16 {
    first_number(dates).filter(|&year| year > 999).unwrap_or(0)
}

pub type Persons = HashMap<(String, u16), Vec<String>>;

pub fn person_key(marc: &Marc) -> Option<(String, u16)> {
    let heading = marc.fields("100").next()?;
    let name = heading_name(heading.get('a')?);
    let birth = birth_year(heading.get('d').unwrap_or_default());
    (!name.is_empty()).then(|| (name_key(&name), birth))
}

pub fn bne_person(bytes: &[u8]) -> Option<((String, u16), Vec<String>)> {
    let marc = Marc::binary(bytes)?;
    if marc.values("100", 't').next().is_some() {
        return None;
    }
    let ids: Vec<String> = marc.values("024", 'a').filter_map(authority_id).collect();
    (!ids.is_empty()).then_some((person_key(&marc)?, ids))
}

pub fn bne_record(bytes: &[u8], persons: &Persons) -> Option<Record> {
    let marc = Marc::binary(bytes)?;
    let known = person_key(&marc).and_then(|key| persons.get(&key));
    let mut record = shared_record(marc, Source::Bne, &BNE)?;
    if let Some(ids) = known.filter(|ids| !ids.is_empty()) {
        record.authority = hash(&[ids[0].as_bytes()]);
        record.authorities = ids.clone();
    }
    Some(record)
}

pub fn bne_records(location: &str) -> Vec<Record> {
    let (bibs, people) = location.split_once(',').unwrap_or((location, ""));
    let mut persons = Persons::new();
    if !people.is_empty() {
        let reader = dumps::open_location(people, b"\x1d");
        dumps::scan_records(reader, b"\x1d", bne_person, |(key, ids)| {
            let entry = persons.entry(key).or_insert_with(|| ids.clone());
            if *entry != ids {
                entry.clear();
            }
        });
    }
    let mut records = Vec::new();
    let reader = dumps::open_location(bibs, b"\x1d");
    let parse = |bytes: &[u8]| bne_record(bytes, &persons);
    dumps::scan_records(reader, b"\x1d", parse, |record| records.push(record));
    records
}

fn digar(marc: &Marc) -> u32 {
    let ids = marc.values("856", 'u').filter_map(|url| {
        let (_, rest) = url.split_once("nlib-digar:")?;
        rest.split(|character: char| !character.is_ascii_digit()).next()?.parse().ok()
    });
    ids.into_iter().next().unwrap_or(0)
}

pub fn marc21_record(marc: &Marc, source: Source, profile: &Profile) -> Option<Record> {
    let fixed: Vec<char> = marc.control("008").chars().collect();
    let code: String = fixed.get(35..38).unwrap_or_default().iter().collect();
    let language =
        catalog::target_language(&code).filter(|&found| source.feeds(found))?;
    if marc.leader.get(6..8) != Some("am") {
        return None;
    }
    let terms = genre_terms(marc);
    let has = |stems: &[&str]| mentions(&terms, stems);
    let form = fixed.get(33).copied().unwrap_or(' ');
    let (classified, juvenile_class) = literary_class(marc);
    let classified = classified || in_classes(marc, profile.classes);
    let mapped = profile.subjects.iter().filter(|(stem, _)| has(&[stem]));
    let form_names = subtitle_words(marc);
    let named = |(word, _): &&(&str, &str)| form_names.iter().any(|name| name == word);
    let mapped = mapped.chain(profile.forms.iter().filter(named));
    let shared = GENRE_FORMS.iter().filter(|(stem, _)| has(&[stem]));
    let mut subjects: Vec<&'static str> =
        mapped.chain(shared).map(|&(_, subject)| subject).collect();
    let udc = udc_forms(udc_codes(marc));
    subjects.extend(udc.into_iter().filter(|&form| form != "juvenile fiction"));
    let dewey = dewey_subject(marc);
    let biography = fixed.get(34).copied().unwrap_or(' ');
    let life_story = LIFE_STORY_FORMS.contains(biography)
        || has(&LIFE_STORY_TERMS)
        || dewey == Some(BIOGRAPHY);
    if life_story && !FICTION_FORMS.contains(form) {
        subjects.push(BIOGRAPHY);
    }
    subjects.extend(dewey.filter(|&subject| subject != BIOGRAPHY));
    let literary = FICTION_FORMS.contains(form)
        || classified
        || !subjects.is_empty()
        || has(profile.literature)
        || has(profile.kids)
        || has(profile.teens);
    let skipped = has(profile.skipped) || is_academic(marc, &fixed);
    if skipped && !profile.joins {
        return None;
    }
    let literary = literary && !skipped && !has(profile.nonfiction);
    if !literary {
        subjects.retain(|&subject| subject == BIOGRAPHY);
    }
    let isbns = isbn_keys(marc.values("020", 'a'));
    if isbns.is_empty() {
        return None;
    }
    let (main, part) = (marc.first("245", 'a'), part_title(marc.first("245", 'p')));
    let series = series_of(marc, main, &["830", "490"], 'a');
    let (title, series, volume) = titled(main, part, marc.first("245", 'n'), series)?;
    let audience = fixed.get(22).copied().unwrap_or(' ');
    let comics = subjects.contains(&"comics & graphic novels");
    let picture = subjects.contains(&"picture books") && !comics;
    let teen = audience == 'd' || has(profile.teens);
    let young = JUVENILE_AUDIENCES.contains(audience)
        || juvenile_class
        || has(profile.kids)
        || dewey == Some(JUVENILE);
    let reader = Reader {
        kid: (young || picture) && !teen,
        teen,
        picture,
        comics,
        poetry: form == 'p' || form != '0' && subjects.contains(&"poetry"),
        drama: form == 'd' || form != '0' && subjects.contains(&"drama"),
        fiction: "1fj".contains(form) || dewey == Some("fiction"),
    };
    let original_language = marc.values("041", 'h').next();
    let udc = udc_codes(marc).find_map(catalog::udc_language);
    let original_language = original_language
        .or(udc.filter(|&original| original != catalog::TARGET_CODES[language]))
        .unwrap_or_default();
    let translated = marc.values("041", 'h').next().is_some();
    let original = marc.values("240", 'a').next();
    let variant = marc.values("246", 'a').next().filter(|_| translated);
    let heading = marc.fields("100").find(|field| field.get('a').is_some());
    let name = heading
        .or_else(|| marc.authored_contributor())
        .map(numbered_name)
        .unwrap_or_default();
    let year: String = fixed.get(7..11).unwrap_or_default().iter().collect();
    let control = marc.control("001").trim();
    let authorities = heading_authorities(marc);
    let contributors = contributors(marc);
    Some(Record {
        source,
        id: marc_id(source, control, language)?,
        identifier: format!("{}:{control}", source.name()),
        language,
        isbns,
        title,
        original: original.or(variant).map(field_text).unwrap_or_default(),
        original_language: original_language.to_string(),
        series,
        volume,
        author: source.author_id(&name),
        authority: authorities.first().map_or(0, |id| hash(&[id.as_bytes()])),
        authorities,
        name,
        translators: translators(&contributors),
        contributors,
        publisher: publisher(marc, &["264", "260"], 'b'),
        description: clean(marc.first("520", 'a')),
        year: dumps::year_of(&year),
        format: marc_format(marc, source, &terms, reader.comics),
        pages: dumps::page_count(marc.first("300", 'a')),
        price: marc_price(marc),
        classes: Classes { topic: class_topic(marc), ..classes(&reader) },
        subjects: finished(subjects, &reader),
        themes: themes(marc, &MARC21_HEADINGS),
        digar: digar(marc),
        compilation: main.trim_end().ends_with(';') || main.contains(" ; "),
        joins_only: skipped,
        links: Vec::new(),
    })
}

/// `text` if it is a book of `agency` with an ISBN in one of our languages. Most records
/// of a union catalogue are not, so this looks before the fields are parsed.
pub fn numbered_book<'a>(text: &'a str, agency: &str) -> Option<&'a str> {
    let after = |marker: &str| text.split_once(marker).map(|(_, rest)| rest);
    let is_book = after("leader>")?.get(6..8) == Some("am");
    let is_own = after("tag=\"003\">").unwrap_or_default().starts_with(agency);
    let is_numbered = text.contains("tag=\"020\"");
    let language = after("tag=\"008\">")?.get(35..38)?;
    let is_ours = catalog::target_language(language).is_some();
    (is_book && is_own && is_numbered && is_ours).then_some(text)
}

fn language_of(marc: &Marc) -> Option<usize> {
    catalog::target_language(marc.control("008").get(35..38)?)
}

/// A record of a source that feeds several catalogues. Languages with a script of their
/// own read the original-script 880 fields and keep only what is written in it: Library
/// of Congress romanisation is turned back where that is reliable (`unromanized`), a
/// translated author keeps the name of the original, anything else is dropped. Serbian
/// is printed in both scripts and stays as catalogued.
pub fn shared_record(marc: Marc, source: Source, profile: &Profile) -> Option<Record> {
    let scripted =
        language_of(&marc).filter(|&language| catalog::has_own_script(language));
    let Some(language) = scripted else {
        return marc21_record(&marc, source, profile);
    };
    let original = if source.is_american() { 'l' } else { 'a' };
    let translated =
        marc.values("041", 'h').chain(marc.values("240", original)).next().is_some();
    let heading = clean(marc.first("100", 'a'));
    let statement = clean(marc.first("245", 'c'));
    let record = marc21_record(&marc.vernacular(), source, profile)?;
    let code = LANGUAGES[language];
    if BISCRIPTAL.contains(&code) {
        return Some(record);
    }
    let own = |text: &str| catalog::is_own_script(text, language);
    let reversed = |text: &str| unromanized(text, code).filter(|_| source.is_american());
    let written = |text: &str| match own(text) {
        true => Some(unmixed(text)),
        false => reversed(text),
    };
    let printed = |title: &String| code != "el" || catalog::is_accented_greek(title);
    let title = written(&record.title).filter(printed)?;
    let series = written(&record.series).unwrap_or_default();
    let name = match own(&record.name) || translated {
        true => unmixed(&record.name),
        false => {
            written_heading(&heading, &statement, code, source).unwrap_or_else(|| {
                match code {
                    "ru" => record.name.clone(),
                    _ => String::new(),
                }
            })
        }
    };
    let mut translators = record.translators;
    translators.retain(|name| own(name));
    Some(Record {
        title,
        volume: if series.is_empty() { 0 } else { record.volume },
        series,
        author: source.author_id(&name),
        name,
        translators,
        ..record
    })
}

/// A romanised heading in Cyrillic. Russian headings often keep the English form of a
/// famous name (`Tolstoy, Leo`), so only those spelled in the scheme or as on the title
/// page are turned back.
fn unromanized(text: &str, code: &str) -> Option<String> {
    cyrillic(text, code).or_else(|| indic_script(text, code))
}

fn written_heading(
    heading: &str,
    statement: &str,
    code: &str,
    source: Source,
) -> Option<String> {
    let written = match code {
        "ru" => stated_heading(heading, statement)
            .and_then(|stated| cyrillic(&stated, code))
            .or_else(|| marked_cyrillic(heading, code)),
        _ => unromanized(heading, code),
    };
    written.filter(|_| source.is_american()).map(|name| heading_name(&name))
}

/// `Zhvalevskii, Andrei` spelled as in the statement `Andreĭ Zhvalevskiĭ`, if that has
/// the surname.
fn stated_heading(heading: &str, statement: &str) -> Option<String> {
    let bare = |word: &str| folded(word.trim_matches(|c: char| c.is_ascii_punctuation()));
    let stated =
        |word: &str| statement.split(' ').find(|found| bare(found) == bare(word));
    let surname = heading.split(',').next()?;
    if !surname.split(' ').all(|word| stated(word).is_some()) {
        return None;
    }
    let spelled = |word: &str| {
        let ending = &word[word.trim_end_matches(['.', ',']).len()..];
        let found = stated(word).unwrap_or(word);
        found.trim_matches(|c: char| ".,;:/[]()".contains(c)).to_string() + ending
    };
    Some(heading.split(' ').map(spelled).collect::<Vec<_>>().join(" "))
}

fn unimarc_name(marc: &Marc) -> String {
    let authors = marc.fields("700").chain(marc.fields("701"));
    let mut authors =
        authors.filter(|field| field.get('4').is_none_or(|role| role == "070"));
    let Some(author) = authors.next() else {
        return String::new();
    };
    let part = |code| clean(author.get(code).unwrap_or_default().trim_end_matches(','));
    let (surname, given) = (part('a'), part('b'));
    match given.is_empty() {
        true => normalized_name(&surname),
        false => normalized_name(&format!("{given} {surname}")),
    }
}

fn udc_forms<'a>(codes: impl Iterator<Item = &'a str>) -> Vec<&'static str> {
    let literary = |class: &&str| class.starts_with("821");
    let classes: Vec<&str> = codes.filter(literary).collect();
    let listed = |suffix: &str| classes.iter().any(|class| class.contains(suffix));
    let forms = UDC_FORMS.iter().filter(|(suffix, _)| listed(suffix));
    forms.map(|&(_, subject)| subject).collect()
}

fn is_unimarc_life_story(marc: &Marc) -> bool {
    let biography = |code: &str| {
        let code = code.trim_matches(['[', ']']);
        code == "B" || code.starts_with("92") && !code.starts_with("929")
    };
    let genres: Vec<String> = marc.values("608", 'a').map(genre_term).collect();
    marc.values("686", 'a').any(|class| class.starts_with(BNF_LIFE_STORIES))
        || marc.values("676", 'a').any(biography)
        || mentions(&genres, &LIFE_STORY_TERMS)
}

fn unimarc_isbns(marc: &Marc) -> Vec<u32> {
    match isbn_keys(marc.values("010", 'a')) {
        isbns if isbns.is_empty() => isbn_keys(marc.values("073", 'a')),
        isbns => isbns,
    }
}

pub fn unimarc_record(marc: &Marc, profile: &Unimarc) -> Option<Record> {
    let source = profile.source;
    let coded: Vec<char> = marc.first("100", 'a').chars().collect();
    let literature = marc.first("105", 'a').chars().nth(11).unwrap_or('y');
    let forms = udc_forms(marc.values("675", 'a'));
    if marc.leader.get(6..8) != Some("am") || marc.first("101", 'a') != profile.language {
        return None;
    }
    let life_story = is_unimarc_life_story(marc);
    let contents: Vec<char> = marc.first("105", 'a').chars().skip(4).take(5).collect();
    let (forms_of_contents, conference) =
        contents.split_at_checked(4).unwrap_or_default();
    if forms_of_contents.iter().any(|form| BNF_THESES.contains(*form))
        || conference == ['1']
    {
        return None;
    }
    let isbns = unimarc_isbns(marc);
    if isbns.is_empty() {
        return None;
    }
    let class = marc.first("686", 'a').get(..3).unwrap_or_default();
    let tags = ["606", "608"].iter();
    let terms: Vec<String> =
        tags.flat_map(|tag| marc.values(tag, 'a')).map(genre_term).collect();
    let mapped = profile.subjects.iter().filter(|(stem, _)| mentions(&terms, &[stem]));
    let mut subjects: Vec<&'static str> = mapped.map(|&(_, subject)| subject).collect();
    if life_story && literature != 'a' && !forms.contains(&"fiction") {
        subjects.push(BIOGRAPHY);
    }
    subjects.extend(forms.iter().filter(|&&form| form != "juvenile fiction"));
    let classed = BNF_CLASSES.iter().filter(|(code, _)| *code == class);
    subjects.extend(classed.map(|&(_, subject)| subject));
    subjects.extend(match literature {
        'b' => Some("drama"),
        'f' => Some("fiction / short stories"),
        'g' => Some("poetry"),
        _ => None,
    });
    let audience = coded.get(17).copied().unwrap_or(' ');
    let teen = audience == 'e';
    let juvenile = class == "809" || forms.contains(&"juvenile fiction");
    let kid = !teen && (BNF_JUVENILE.contains(audience) || juvenile);
    let comics = subjects.contains(&"comics & graphic novels");
    let reader = Reader {
        kid,
        teen,
        picture: subjects.contains(&"picture books"),
        comics,
        poetry: subjects.contains(&"poetry"),
        drama: subjects.contains(&"drama"),
        fiction: literature == 'a' || class == "803" || forms.contains(&"fiction"),
    };
    let (main, part) = (marc.first("200", 'a'), marc.first("200", 'i'));
    let series = series_of(marc, main, &["225", "461"], 'a');
    let series = match series.0.is_empty() {
        true => series_of(marc, main, &["461"], 't'),
        false => series,
    };
    let (title, series, volume) = titled(main, part, marc.first("200", 'h'), series)?;
    let binding = marc.first("010", 'b');
    let format = match () {
        _ if comics => COMIC,
        _ if ["rel", "cart", "enc"].iter().any(|bound| binding.starts_with(bound)) => {
            HARDCOVER
        }
        _ => format_of(binding),
    };
    let control = marc.control("001");
    let digits: String = control.chars().filter(char::is_ascii_digit).take(8).collect();
    let name = unimarc_name(marc);
    let contributors = contributors(marc);
    let year: String = coded.get(9..13).unwrap_or_default().iter().collect();
    Some(Record {
        source,
        id: source.local_id(&digits),
        identifier: format!("{}:{control}", source.name()),
        language: source.language(),
        isbns,
        title,
        original: field_text(marc.first("454", 't')),
        original_language: marc.first("101", 'c').to_string(),
        series,
        volume,
        author: source.author_id(&name),
        name,
        translators: translators(&contributors),
        contributors,
        publisher: publisher(marc, &["214", "210"], 'c'),
        description: clean(marc.first("330", 'a')),
        year: dumps::year_of(&year),
        format,
        pages: dumps::page_count(marc.first("215", 'a')),
        price: libraries::price_of(marc.first("010", 'd')),
        classes: classes(&reader),
        subjects: finished(subjects, &reader),
        themes: themes(marc, &UNIMARC_HEADINGS),
        compilation: marc.values("200", 'a').nth(1).is_some(),
        ..Record::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popes_and_kings_keep_their_numeral() {
        let field = |surname, given| Field {
            tag: "700",
            value: "",
            subfields: vec![('a', surname), ('b', given), ('4', "trl")],
        };
        assert_eq!(numbered_name(&field("Jan Paweł", "II,")), "Jan Paweł II");
        assert_eq!(numbered_name(&field("Vell, Mara", "")), "Mara Vell");
        let fields = vec![field("Henry", "VIII,"), field("Vell", "V.")];
        let marc = Marc { leader: "", fields };
        let names = translators(&contributors(&marc));
        assert_eq!(names, ["Henry VIII", "V. Vell"]);
    }

    #[test]
    fn divided_chinese_and_japanese_titles_are_joined() {
        for (divided, title) in [
            ("北朝 文化 特质 与 文学 进程 ／", "北朝文化特质与文学进程"),
            ("「佐賀 の 役」 と 地域 社会", "「佐賀の役」と地域社会"),
            ("新 総裁 '87 宮沢", "新総裁'87 宮沢"),
            (
                "約束 銀座の人気呉服店を一代で築いた男",
                "約束 銀座の人気呉服店を一代で築いた男",
            ),
            ("한국 漢文學 史", "한국 漢文學史"),
            ("I am a cat", "I am a cat"),
        ] {
            assert_eq!(field_text(divided), title);
        }
    }
}
