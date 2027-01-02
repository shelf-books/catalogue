// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::dumps::{
    Authors, Book, FLAG_COVER, FLAG_ISBN, FLAG_PUBLISHER, FLAG_READABLE, FLAG_SCAN,
};
use crate::dumps::{FLAG_CHOSEN, FLAG_TRADE, Facts, Signal, TitleRecord, Titles};
use crate::duplicates::{Tail, Title, are_two_works, known_title};
use crate::indic::indic_script;
use crate::libraries::{self, is_open_library};
use crate::parallel;
use crate::search::{
    HANGUL, edit_distance, is_arabic, is_cyrillic, is_devanagari, is_greek, is_hebrew,
    is_telugu,
};
pub use crate::search::{is_cjk, is_kana, tokenize};
use crate::{LANGUAGE_COUNT, LANGUAGES};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

const MAX_VOLUMES: u16 = 40;
/// In a title that names a known series, where a year is no volume.
const MAX_TITLED_VOLUME: u16 = 400;
pub const SUBTITLE_SEPARATOR: char = '\u{1f}';
pub const OTHER_LANGUAGE: u64 = 1 << 63;

pub const MIN_SCORE: f32 = 150.0;
const NATIVE_BONUS: f32 = 300.0;
const NATIVE_FIRST: [&str; 2] = ["te", "hi"];
const MAX_TITLE_BYTES: usize = 160;
const ARTICLE_SHARE: usize = 4;
const FOREIGN_TITLE_WORDS: usize = 3;
const DESCRIPTION_TARGET: usize = 480;
const DESCRIPTION_LIMIT: usize = 1000;
const MAX_TAG_BYTES: usize = 400;
const MIN_DESCRIPTION_BYTES: usize = 20;
const MIN_DESCRIPTION_WORDS: usize = 4;
const TITLE_MENTION_POINTS: i64 = 200;
const CONTENTS_SEPARATORS: usize = 3;
const CONTENTS_PENALTY: i64 = 600;
const UNFINISHED_BYTES: i64 = 100;
const UNFINISHED_PENALTY: i64 = 700;
const REPEATED_PHRASE_WORDS: usize = 6;
const MAX_PHRASE_REPEATS: usize = 3;
const STUCK_LETTERS: usize = 20;
const MIN_SENTENCE_KEPT_BYTES: usize = 80;
const JUDGED_HEAD_BYTES: usize = 40;
const MIN_PARAGRAPH_BYTES: usize = 60;
const HEADING_WORDS: usize = 6;
const SHORT_LEAD_BYTES: usize = 200;
const MAX_SHOUTED_SHARE: f32 = 0.7;
const COVER_REACH_POINTS: [(u32, i32); 4] =
    [(20_000, 25), (5_000, 20), (1_000, 15), (100, 8)];
const MODERN_EDITION: u16 = 1975;
const VOLUME_LABELS: [&str; 6] = ["Band", "Bd.", "Buch", "Teil", "Folge", "Book"];
const PART_WORDS: [&str; 19] = [
    "band", "bd", "bind", "book", "buch", "czesc", "deel", "folge", "heft", "kotet",
    "level", "osa", "part", "teil", "tom", "tome", "tomo", "vol", "volume",
];
const EDITION_TAGS: [&str; 2] = ["(german edition)", "(deutsche ausgabe)"];
const ABBREVIATIONS: [&str; 5] = ["etc", "ltd", "inc", "usw", "bzw"];
const COVER_EDITION_POINTS: [(u16, i32); 5] =
    [(2010, 15), (2000, 10), (1990, 5), (MODERN_EDITION, 0), (1, -30)];
const COVER_READER_POINTS: [(u16, i32); 4] = [(100, 25), (30, 18), (10, 12), (3, 6)];
const COVER_CURATED_POINTS: i32 = 40;
const COVER_TITLE_POINTS: i32 = 20;
const COVER_SPECIAL_PENALTY: i32 = 25;
const COVER_SCAN_PENALTY: i32 = 20;
const COVER_LISTED_POINTS: i32 = 10;

const PLACEHOLDER_DESCRIPTIONS: &[&str] = &[
    "this is a duplicate",
    "this work:",
    "redirected to",
    "duplicate of",
    "book digitized by google",
    "legends of dune",
    "amazon.com review",
    "innførsel i nasjonalbibliografien",
    "accés directe al registre",
    "includes bibliograph",
    "includes index",
    "contents; ",
    "cover; ",
    "cover -- ",
    "front cover; ",
    "half title; ",
    "intro; ",
    "intro -- ",
    "title page; ",
    "resource added for",
    "special topic volume with",
    "this title is part of uc press",
    "this ebook is a collection of articles from a frontiers",
    "with contributions by numerous",
    "mit beiträgen zahlreicher",
    "mit beiträgen von zahlreichen",
    "unter mitarbeit zahlreicher",
    "svensk resum",
    "sammandrag på",
];
/// Notes that say something about the book only when more follows.
const SHORT_NOTES: &[&str] = &[
    "first published in",
    "with reference to",
    "with special reference",
    "in the indian context",
    "donated by",
];

const LOW_CONTENT_PREFIXES: &[&str] = &[
    "carnet de notes",
    "carnet de mots de passe",
    "diabetes tagebuch",
    "diabetes-tagebuch",
    "schulheft",
    "kalender 20",
    "adult coloring",
    "goal planner",
    "password book",
    "password log",
    "blank lined",
];
const LOW_CONTENT_MARKERS: &[&str] = &[
    "blank lined",
    "college ruled",
    "composition notebook",
    "dot grid",
    "dot-grid",
    "lined journal",
    "lined notebook",
    "lined pages",
    "log book",
    "logbook for",
    "wide ruled",
];
const BLANK_BOOKS: [&str; 6] =
    ["journal", "notebook", "planner", "notizbuch", "carnet", "cuaderno"];
const PAGE_WORDS: [&str; 4] = ["pages", "seiten", "páginas", "sheets"];
const LOW_CONTENT_TITLES: &[&str] =
    &["notebook", "planner", "carnet", "cuaderno", "notizbuch"];
const TRADE_PACKS: [&str; 5] = ["carton", "display", "dumpbin", "prepack", "bin"];
const COUNT_WORDS: [&str; 13] = [
    "one", "single", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    "ten", "twelve", "twenty",
];
const JUNK_TITLES: &[&str] =
    &["hardcover", "paperback", "special edition", "edition", "untitled"];
const NOISE_WORDS: &[&str] = &[
    "imported",
    "paperback",
    "hardcover",
    "książka",
    "ksiazka",
    "microform",
    "polish text",
    "korean translation",
    "sic",
    "audiobook",
    "large print",
    "bestselling backlist",
    "texte imprimé",
    "ksiäĺťka",
    "ebook",
    "e-book",
    "epub",
    "pdf",
    "elevlicens",
    "skollicens",
    "lärarlicens",
    "nedladdningsbar",
    "heftroman",
    "spanish version",
    "em portuguese do brasil",
];
/// Words that count or describe an edition at the end of a title, the latter ones only
/// after a separator.
const EDITION_COUNTS: &[&str] = &[
    "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
    "eleventh", "twelfth", "revised", "updated", "expanded", "enlarged",
];
const EDITION_REMARKS: &[&str] = &[
    "first",
    "new",
    "international",
    "global",
    "special",
    "and",
    "&",
    "fully",
    "completely",
];
/// Words that make a bracket after a title a remark about the edition, the latter ones
/// also at the end of a compound.
const EDITION_WORDS: [&str; 7] =
    ["edition", "édition", "edición", "edicion", "edição", "edicao", "edizione"];
const SERIES_ENDINGS: [&str; 5] =
    [" novels", " series", " mysteries", " trilogy", " saga"];
const EDITION_ENDINGS: [&str; 4] = ["ausgabe", "utgåva", "utgave", "udgave"];
const VOLUME_WORDS: &[&str] =
    &["book", "bk", "bk.", "vol", "vol.", "volume", "no.", "part"];

const TAIL_MARKERS: &[&str] = &[
    "-- back cover",
    "- back cover",
    "--back cover",
    "-- from the publisher",
    "-- publisher description",
    "-- provided by publisher",
    "-- amazon.com",
    "-- goodreads",
];

const JUNK_MARKERS: &[&str] = &[
    "about the author",
    "praise for",
    "translation of",
    "includes index",
    "includes bibliographical",
    "originally published",
    "table of contents",
    "contents:",
    "publisher's note",
    "back cover",
    "source:",
    "wikipedia entry",
];
const SHORT_COMMENT_BYTES: usize = 300;
const TERSE_COMMENT_BYTES: usize = 100;
const QUOTE_MARKS: [char; 6] = ['"', '\u{201c}', '\u{201d}', '\u{201e}', '«', '»'];

const READER_OPENINGS: &[&str] = &[
    " this book is about ",
    " this book was about ",
    " the book is about ",
    " this story is about ",
    " this is about ",
    " it is about ",
    " its about ",
    " it s about ",
];

const READER_VERDICTS: &[&str] = &[
    " must read ",
    " must have ",
    " recommend it ",
    " recommend this ",
    " i recommend ",
    " i highly recommend ",
    " i would recommend ",
    " favorite book ",
    " favourite book ",
    " best book ",
    " great read ",
    " good read ",
    " great book ",
    " good book ",
    " nice book ",
    " awesome book ",
    " amazing book ",
    " five stars ",
    " 5 stars ",
    " i love ",
    " i loved ",
    " i like ",
    " i liked ",
    " i enjoyed ",
    " i hated ",
    " i really ",
    " i want to ",
    " i need ",
    " i wish ",
    " i hope ",
    " i read ",
    " i just ",
    " i think ",
    " my copy ",
    " loved it ",
    " worth reading ",
    " in my opinion ",
    " page turner ",
    " well written ",
    " this book is amazing ",
    " this book is great ",
    " this book is good ",
    " this book is awesome ",
    " this book is the best ",
    " this is a good ",
    " this is a great ",
    " this is an amazing ",
    " it is a good ",
    " it is a great ",
    " very good ",
    " so good ",
    " very boring ",
    " very funny ",
    " so funny ",
    " is cool ",
    " is awesome ",
    " verry ",
];

const JUDGED_WORDS: usize = 25;
const FOREIGN_WORDS: usize = 3;
const FOREIGN_WORD_SHARE: usize = 25;
const ESTONIAN: &str = "äöõüšž";
/// The letters Latin languages add to a to z. Estonian also has no `y`.
const ALPHABETS: [(&str, &str); 19] = [
    ("de", "äöüß"),
    ("fr", "àâæçéèêëîïôœùûüÿ"),
    ("es", "áéíóúñü"),
    ("et", ESTONIAN),
    ("sv", "åäöéàü"),
    ("pl", "ąćęłńóśźż"),
    ("cs", "áčďéěíňóřšťúůýž"),
    ("fi", "äöåšž"),
    ("lv", "āčēģīķļņōŗšūž"),
    ("pt", "áâãàçéêíóôõúü"),
    ("it", "àèéìíîòóùú"),
    ("nl", "éèëêïíóöüáú"),
    ("da", "æøåéü"),
    ("no", "æøåéèêòóô"),
    ("hu", "áéíóöőúüű"),
    ("ro", "ăâîșşțţ"),
    ("tr", "çğıöşüâîû"),
    ("ca", "àçèéíïòóúü"),
    ("lt", "ąčęėįšųūž"),
];
const MIN_STOP_WORD_SHARE: f32 = 0.05;
const MAX_STOP_WORD_BYTES: usize = 16;

pub const SOURCE_LANGUAGES: [&str; 33] = [
    "en", "de", "fr", "es", "et", "sv", "pl", "cs", "ko", "fi", "ja", "lv", "pt", "ru",
    "it", "te", "hi", "zh", "nl", "da", "no", "hu", "ro", "tr", "hr", "ca", "el", "uk",
    "bg", "sr", "ar", "he", "lt",
];

const STOP_WORDS: [&str; SOURCE_LANGUAGES.len()] = [
    "the and of to in is that it was for with as his her he she on but not you this \
     are at by from have had they all one their who been will would there what when \
     which him them my your our does did about into out how where why",
    "der die das und ist nicht sich auf dem den ein eine einer eines im auch werden \
     wird als aus mit zum zur von bei nach über wie sie er ich wir sein seine hat \
     haben wurde oder zu",
    "le les une est dans pour qui sur avec pas plus ce ses cette ils nous au aux du \
     elle mais ou sont être été par lui leur je il avait",
    "el los las que por con para del su sus como pero este esta es al lo más fue \
     sobre entre también cuando muy hay ya",
    "ja ning ei see kui oli mis aga oma nii siis seda kes või veel mida kõik tema nad \
     meie pole olen olid oleks nagu ainult juba väga",
    "och är inte till av ett från efter vid när hennes hade hon säger blev skulle \
     mot jag",
    "się jest przez są był była było oraz tylko już ich jego jej który która które gdy \
     dla bardzo może",
    "jsem pro jako není jsou byl byla bylo jeho její které který také když při jsme \
     však nebo kteří ve svých své svou jejich aby této tento tato mezi až už jen či",
    "",
    "että hän mutta kun niin jos tai myös kuin ovat olla mitä joka jotka sen hänen \
     ole",
    "",
    "arī viņš viņa viņi līdz pēc bija būs tika tiek savu",
    "não uma os com dos são foi ele ela seu sua seus suas ao pelo pela pelos pelas \
     também muito já está têm quando sem nas num numa isso esse essa mesmo ainda depois \
     onde",
    "и в во на не с со по из к ко у за от до о об что это как его она они был была \
     было были для или если уже только когда \
     ещё даже меня тебя себя который которая которые очень потом теперь",
    "gli che di sono alla del della nel nella delle dei degli per non più come questo \
     questa anche suo suoi sue hanno molto tra fra dopo essere stato stata",
    "",
    "",
    "",
    "het een van dat zijn niet wordt naar voor ook maar deze wij zij hun werd waren \
     heeft hebben geen door met bij uit over zich ik",
    "og ikke til på ved når hvor også eller jeg hun fra af hendes havde bliver blev mod \
     efter hvad noget nogle nogen uden mellem gennem været meget sig ud",
    "og ikke til på ved når hvor også eller jeg hun fra av hennes hadde blir ble mot \
     etter hva noe noen uten mellom gjennom vært mye seg deg å ikkje frå eit kva berre",
    "és hogy nem egy az csak már vagy még azt aki amely után között \
     szerint pedig mert majd minden lesz ezt olyan így úgy akkor hanem valamint ebben",
    "și şi în din pentru sau sunt sînt este lui cu pe după despre fără între prin \
     când să această acest foarte fost către dintre până decât numai",
    "ve bir bu için ile olarak çok daha gibi kadar sonra olan değil ise veya ancak \
     bütün tüm zaman önce göre kendi arasında tarafından üzerine karşı nasıl çünkü \
     bile sadece artık hiç böyle oldu olduğu onun onlar",
    "koji koja koje kao što ili bio bila biti će kada već samo još kako tako sve \
     nakon između prema kroz tijekom također tko gdje uvijek vrijeme nije nisu zbog \
     iako jer više godine njegov njegova njezin njihov ovaj",
    "amb és són més aquest aquesta dels pel pels també molt quan després això \
     seva seves perquè així només el les del per com",
    "και το του της την τον των στο στη στην στον από για με που δεν είναι ένα μια οι \
     τα σε ως θα να ένας αυτό πως μας",
    "і й та у в на за з до про не що як це він вона вони його її або але якщо вже \
     тільки коли ще навіть \
     який яка які дуже потім тепер від між під було були буде також щоб",
    "и на в с за от до по не се са като към през това че който която които след във \
     със той тя беше бяха още \
     ако когато защото",
    "и у је да се на за од са су као што или али који која које био била бити ће \
     када већ само још како тако све након између према кроз gde vreme uvek takođe",
    "في من على إلى عن أن هذا هذه التي الذي كان ما لا هو هي مع كل بين قد لم أو ثم بعد \
     عند",
    "של את על לא הוא היא זה אל עם כי גם או אם כל מה אני היה אבל רק עוד בין אחרי לפני",
    "yra kaip jis jie buvo bus apie prie nuo iki savo labai kuris kuri",
];

/// Function words of other languages in `STOP_WORDS` that titles of a language use at
/// least a fifth as often, counted in Open Library editions.
const SHARED_WORDS: [(&str, &str); 15] = [
    ("en", "over plus non see bus pole bio come sue per"),
    ("de", "in was es her will waren"),
    ("fr", "que entre non"),
    ("es", "mis está"),
    ("it", "il in le al con all lo sua su bio tema"),
    ("pt", "para das as sobre que por como ou mais entre este"),
    ("nl", "in der den is als was er wie"),
    ("sv", "den på ved eller per"),
    ("pl", "jako nad je my"),
    ("fi", "ja on ei alla"),
    ("da", "for den er over"),
    ("no", "for den er over"),
    ("tr", "para din iki"),
    ("ca", "al las seda"),
    ("cs", "my"),
];

const ENGLISH_SMALL_WORDS: [&str; 16] = [
    "a", "an", "and", "as", "at", "but", "by", "for", "from", "in", "of", "on", "or",
    "the", "to", "with",
];

/// Capital letters in one word that make a title shouted instead of capitalized.
const SHOUTED_LETTERS: usize = 4;

/// Words written small inside titles of languages that only capitalize names.
const SMALL_WORDS: [(&str, &str); 5] = [
    (
        "fr",
        "le la les un une de du des et ou en au aux à dans sur pour par avec sans \
            qui que elle il",
    ),
    ("es", "el la los las un una de del y e o en a al con por para sin que su sus"),
    (
        "it",
        "il lo la i gli le un una di del della dei delle degli da dal e o in nel \
            nella con per su che non",
    ),
    ("pt", "o a os as um uma de do da dos das e ou em no na nos nas com por para que"),
    ("ca", "el la els les un una de del dels i o en a al amb per que"),
];

const CYRILLIC_LETTERS: [(&str, Option<&str>); 4] =
    [("ўѓќѕ", None), ("ђјљњћџ", Some("sr")), ("іїєґ", Some("uk")), ("ыэё", Some("ru"))];
const SOFT_VOWELS: &str = "еёюя";
const GREEK_UNACCENTED_LETTERS: usize = 6;
const OTHER_ARABIC_SCRIPT_LETTERS: &str = "پچژگکیٹڈڑےںھہەێۆڵڕټډړښ";

type Script = fn(&str) -> bool;

const OWN_SCRIPTS: [(&str, Script); 12] = [
    ("ko", is_mostly_hangul),
    ("ja", is_mostly_japanese),
    ("ru", is_mostly_cyrillic),
    ("te", is_mostly_telugu),
    ("hi", is_mostly_devanagari),
    ("zh", is_mostly_chinese),
    ("el", is_mostly_greek),
    ("uk", is_mostly_cyrillic),
    ("bg", is_mostly_cyrillic),
    ("sr", is_mostly_cyrillic),
    ("ar", is_mostly_arabic),
    ("he", is_mostly_hebrew),
];

const KINDRED_LANGUAGES: [(&str, &str); 3] = [("et", "fi"), ("da", "no"), ("hr", "sr")];

const BUNDLE_READERS: u32 = 5;
const BAD_TITLE_PREFIXES: &[&str] = &[
    "annual report",
    "proceedings of",
    "hearings before",
    "bulletin of",
    "report of the",
    "reports of the",
    "journal of the",
    "transactions of",
    "catalogue of",
    "catalog of",
    "index to",
    "bibliography of",
    "abstracts of",
    "statistical",
    "summary of ",
    "summary and analysis of",
    "summary & analysis of",
    "study guide for ",
    "study guide to ",
    "fiche de lecture",
    "guía de lectura de",
];
const STUDY_AIDS: &[&str] = &[
    "lektürehilfe",
    "lektüreschlüssel",
    "königs erläuterungen",
    "interpretationshilfe",
    "sparknotes",
    "cliffsnotes",
];

const COLLECTION_MARKERS: &[&str] = &[
    "bundle",
    "box set",
    "boxed set",
    "box-set",
    "slipcase",
    "omnibus",
    "bind-up",
    "complete series",
    "complete collection",
    "complete novels",
    "complete saga",
    "complete works",
    "collected works",
    "collected novels",
    "books collection",
    "book collection",
    "book set",
    "books set",
    "volume set",
    "volumes set",
    "trilogy",
    "tetralogy",
    "quartet set",
    "schuber",
    "sammelband",
    "gesamtausgabe",
    "gesamtwerk",
    "gesamtausgaben",
    "trilogie",
    "coffret",
    "intégrale",
    "integrale",
    "estuche",
    "colección completa",
    "obras completas",
    "œuvres complètes",
    "oeuvres completes",
];

/// Publishers that print theses, term papers and Wikipedia articles.
const ESSAY_MILLS: [&str; 21] = [
    "grin verl",
    "grin publishing",
    "diplom.de",
    "diplomarbeiten",
    "diplomica",
    "bachelor + master",
    "examicus",
    "science factory",
    "vdm verl",
    "vdm, müller",
    "lap lambert",
    "akademikerverl",
    "für hochschulschriften",
    "betascript",
    "alphascript",
    "fastbook publishing",
    "universitaires européennes",
    "académiques francophones",
    "académica española",
    "edições acadêmicas",
    "scholars' press",
];

const SELF_PUBLISHERS: &[&str] = &[
    "publishamerica",
    "authorhouse",
    "xlibris",
    "iuniverse",
    "1st books",
    "1stbooks",
    "trafford",
    "writers club press",
    "booksurge",
    "adamant media",
    "lulu.com",
    "g.p.o.",
];

/// These print for the author too, but the books of theirs that are listed stay.
const PAID_PUBLISHERS: &[&str] = &[
    "archway pub",
    "austin macauley",
    "babelcube",
    "balboa press",
    "bookbaby",
    "christian faith pub",
    "covenant books",
    "dorrance",
    "draft2digital",
    "edilivre",
    "epubli",
    "indy pub",
    "newman springs",
    "outskirts press",
    "page publishing",
    "partridge publishing",
    "primedia elaunch",
    "smashwords",
    "speedy publishing",
    "the perfect library",
    "vantage press",
    "westbow",
    "xulon",
    "youcanprint",
];

const OFFICE_WORDS: &[&str] = &[
    "administration",
    "agency",
    "association",
    "board",
    "bureau",
    "commission",
    "committee",
    "congress",
    "council",
    "department",
    "dept",
    "fund",
    "govt",
    "identified",
    "institut",
    "institute",
    "instituto",
    "ministry",
    "nomine",
    "office",
    "service",
    "services",
    "stationery",
    "survey",
    "universidad",
    "university",
];

const PRINT_ON_DEMAND: &[&str] = &[
    "book on demand",
    "books on demand",
    "print on demand",
    "createspace",
    "independently published",
    "valdebooks",
    "bibliolife",
    "bibliobazaar",
    "kessinger",
    "nabu press",
    "general books",
    "dodo press",
    "hansebooks",
    "hardpress",
    "hard press",
    "indypublish",
    "book jungle",
    "filiquarian",
    "creative media partners",
    "simon & brown",
    "icon classics",
    "icon group",
    "librivox",
    "blurb",
    "ad classic",
    "xist publishing",
    "readhowyouwant",
    "engage books",
    "start publishing",
    "ebookslib",
    "floating press",
    "wilder publications",
    "prakash book depot",
    "editorium",
    "standard publications",
    "benediction classics",
    "bibliotech press",
    "mizzou publishing",
    "fredonia",
    "forgotten books",
    "franklin classics",
    "wentworth press",
    "trieste publishing",
    "sagwan press",
    "andesite press",
    "palala press",
    "arkose press",
    "scholar's choice",
    "books llc",
    "alpha edition",
    "lector house",
    "outlook verlag",
    "lulu",
    "echo library",
    "tredition",
    "salzwasser",
    "hofenberg",
    "good press",
    "e-artnow",
    "musaicum",
    "digireads",
    "1st world library",
    "read books",
    "hachette livre",
    "adegi graphics",
    "aegitas",
    "sharp ink",
];

pub const TARGET_CODES: [&str; LANGUAGE_COUNT] = [
    "eng", "ger", "fre", "spa", "est", "swe", "pol", "cze", "kor", "fin", "jpn", "lav",
    "por", "rus", "ita", "tel", "hin", "chi", "dut", "dan", "nor", "hun", "rum", "tur",
    "hrv", "cat", "gre", "ukr", "bul", "srp", "ara", "heb", "lit",
];

const LANGUAGE_CODES: [&str; 35] = [
    "eng", "ger", "fre", "spa", "ita", "rus", "por", "dut", "jpn", "chi", "pol", "swe",
    "ara", "heb", "cze", "dan", "nor", "fin", "tur", "kor", "gre", "hun", "lat", "ind",
    "est", "lav", "lit", "tel", "hin", "rum", "hrv", "cat", "ukr", "bul", "srp",
];

const LANGUAGE_ALIASES: [(&str, &str); 4] =
    [("nob", "nor"), ("nno", "nor"), ("scr", "hrv"), ("scc", "srp")];

const UDC_LANGUAGES: [(&str, &str); 32] = [
    ("821.111", "eng"),
    ("821.112.2", "ger"),
    ("821.113.6", "swe"),
    ("821.131.1", "ita"),
    ("821.133.1", "fre"),
    ("821.134.2", "spa"),
    ("821.134.3", "por"),
    ("821.161.1", "rus"),
    ("821.162.1", "pol"),
    ("821.162.3", "cze"),
    ("821.172", "lit"),
    ("821.174", "lav"),
    ("821.511.111", "fin"),
    ("821.511.113", "est"),
    ("821.521", "jpn"),
    ("821.531", "kor"),
    ("821.581", "chi"),
    ("821.112.5", "dut"),
    ("821.113.4", "dan"),
    ("821.113.5", "nor"),
    ("821.511.141", "hun"),
    ("821.135.1", "rum"),
    ("821.512.161", "tur"),
    ("821.163.42", "hrv"),
    ("821.134.1", "cat"),
    ("821.163.6", "slv"),
    ("821.14", "gre"),
    ("821.161.2", "ukr"),
    ("821.163.2", "bul"),
    ("821.163.41", "srp"),
    ("821.411.21", "ara"),
    ("821.411.16", "heb"),
];

const ISBN_GROUPS: [(&str, usize); 66] = [
    ("9780", 0),
    ("9781", 0),
    ("9798", 0),
    ("9783", 1),
    ("9782", 2),
    ("97910", 2),
    ("97884", 3),
    ("978607", 3),
    ("978612", 3),
    ("978628", 3),
    ("978631", 3),
    ("978950", 3),
    ("978956", 3),
    ("978958", 3),
    ("978968", 3),
    ("978970", 3),
    ("978987", 3),
    ("9789972", 3),
    ("9789974", 3),
    ("9789916", 4),
    ("9789949", 4),
    ("9789985", 4),
    ("97891", 5),
    ("97883", 6),
    ("97880", 7),
    ("97889", 8),
    ("97911", 8),
    ("978951", 9),
    ("978952", 9),
    ("9789935", 9),
    ("9784", 10),
    ("9789934", 11),
    ("9789984", 11),
    ("978972", 12),
    ("978989", 12),
    ("97885", 12),
    ("97865", 12),
    ("9785", 13),
    ("97888", 14),
    ("97912", 14),
    ("9787", 17),
    ("978957", 17),
    ("978986", 17),
    ("978626", 17),
    ("978962", 17),
    ("978988", 17),
    ("97890", 18),
    ("97894", 18),
    ("97887", 19),
    ("97882", 20),
    ("978963", 21),
    ("978615", 21),
    ("978973", 22),
    ("978606", 22),
    ("978630", 22),
    ("978975", 23),
    ("978605", 23),
    ("978625", 23),
    ("978953", 24),
    ("978960", 26),
    ("978618", 26),
    ("978966", 27),
    ("978617", 27),
    ("978954", 28),
    ("978619", 28),
    ("978965", 31),
];

const ISBN_BASE: u64 = 978_000_000_000;
const MIN_SPELLING_WORDS: usize = 3;
/// `Chicken Soup for the Soul` with as many subtitles names no single book.
pub const BRAND_TAILS: usize = 3;
const SPELLING_EDITS: usize = 2;
const ISBN_KEYS: u32 = 2_000_000_000;

const FOREIGN_ISBN_GROUPS: [&str; 17] = [
    "9784", "9785", "9786", "9787", "97880", "97881", "97882", "97883", "97885", "97886",
    "97887", "97888", "97889", "9789", "97911", "97912", "97913",
];

static STOP_WORD_LANGUAGES: LazyLock<HashMap<&'static str, u64>> = LazyLock::new(|| {
    let mut languages = HashMap::new();
    for (language, list) in STOP_WORDS.iter().enumerate() {
        for word in list.split_whitespace() {
            *languages.entry(word).or_default() |= 1 << language;
        }
    }
    languages
});

pub struct Traits {
    pub has_author: bool,
    pub good_title: bool,
    pub has_subjects: bool,
    pub bad_subject: bool,
    pub has_description: bool,
    pub has_cover: bool,
}

/// Books of these years were in bookshops, whether or not anyone here has read them:
/// they have ISBNs, and hardly any are self-published yet.
const SHELVED_YEARS: std::ops::Range<u16> = 1970..2008;

/// Open Library works without an author that fewer people read mostly lack it by mistake.
const NAMELESS_READERS: u32 = 3;

pub fn is_eligible(
    traits: &Traits,
    facts: &Facts,
    signal: &Signal,
    language: usize,
) -> bool {
    let readers = signal.readers();
    let credited =
        traits.has_author || traits.has_subjects && readers >= NAMELESS_READERS;
    let named = credited && traits.good_title;
    let scanned = NATIVE_FIRST.contains(&LANGUAGES[language]) && facts.has(FLAG_SCAN);
    let published = facts.language_editions[language] > 0
        && facts.has(FLAG_READABLE)
        && (facts.has(FLAG_ISBN) || readers > 0 || scanned);
    let described = traits.has_subjects || readers > 0 || scanned;
    let wanted = readers > 0
        || facts.has(FLAG_COVER)
        || traits.has_cover
        || facts.editions >= 2
        || scanned;
    let junk = traits.bad_subject && readers < 3;
    let translated = facts.translated_languages & 1 << language != 0;
    let popular = score(traits, facts, signal, language) >= MIN_SCORE
        || translated && best_score(traits, facts, signal) >= MIN_SCORE;
    let has_cover = facts.has(FLAG_COVER) || traits.has_cover;
    let shelved = has_cover
        && facts.has(FLAG_ISBN)
        && facts.has(FLAG_CHOSEN)
        && SHELVED_YEARS.contains(&facts.first_year);
    let listed = described && wanted && popular || shelved || facts.has(FLAG_TRADE);
    named && published && !junk && listed
}

fn best_score(traits: &Traits, facts: &Facts, signal: &Signal) -> f32 {
    let published = (0..LANGUAGE_COUNT).filter(|&at| facts.language_editions[at] > 0);
    let scores = published.map(|language| score(traits, facts, signal, language));
    scores.fold(0.0, f32::max)
}

pub fn score(traits: &Traits, facts: &Facts, signal: &Signal, language: usize) -> f32 {
    let attention =
        3.0 * signal.finished as f32 + 2.0 * signal.reading as f32 + signal.want as f32;
    let language_editions = facts.language_editions[language] as f32;
    let mut score = 100.0 * attention.ln_1p()
        + 60.0 * (signal.ratings as f32).ln_1p()
        + 20.0 * (facts.editions as f32).ln_1p()
        + 30.0 * language_editions.ln_1p()
        + 45.0 * (facts.language_count().max(1) as f32).ln();
    if signal.ratings >= 5 {
        score += 18.0 * (signal.mean_rating() - 3.6);
    }
    if is_native_only(facts, language) {
        score += NATIVE_BONUS;
    }
    let bonuses = [
        (facts.has(FLAG_COVER) || traits.has_cover, 30.0),
        (traits.has_description, 22.0),
        (traits.has_subjects, 15.0),
        (facts.has(FLAG_ISBN), 10.0),
        (facts.has(FLAG_PUBLISHER), 8.0),
        (facts.first_year >= 1950, 6.0),
    ];
    score
        + bonuses
            .iter()
            .filter(|(earned, _)| *earned)
            .map(|(_, bonus)| bonus)
            .sum::<f32>()
}

fn language_code(key: &str) -> &str {
    let code = key.rsplit('/').next().unwrap_or(key);
    let alias = LANGUAGE_ALIASES.iter().find(|(alias, _)| *alias == code);
    alias.map_or(code, |&(_, known)| known)
}

fn is_native_only(facts: &Facts, language: usize) -> bool {
    NATIVE_FIRST.contains(&LANGUAGES[language])
        && facts.languages == language_bit(TARGET_CODES[language])
}

pub fn language_bit(key: &str) -> u64 {
    LANGUAGE_CODES
        .iter()
        .position(|&known| known == language_code(key))
        .map_or(OTHER_LANGUAGE, |bit| 1 << bit)
}

pub fn target_language(key: &str) -> Option<usize> {
    TARGET_CODES.iter().position(|&known| known == language_code(key))
}

pub fn edition_title(title: &str, subtitle: &str) -> String {
    let title = &libraries::without_advertising(&libraries::sanitized(title));
    let subtitle = &libraries::sanitized(subtitle);
    if title.len() > MAX_TITLE_BYTES {
        return String::new();
    }
    if subtitle.is_empty() || subtitle.len() > MAX_TITLE_BYTES {
        return title.to_string();
    }
    let labelled = format!("{title}{SUBTITLE_SEPARATOR}{subtitle}");
    let fits = labelled.len() <= usize::from(u8::MAX);
    if fits { labelled } else { title.to_string() }
}

/// Splits `Night Tales (Night Shift / Night Shadow)` into the title and its contents. Of
/// `Novels (Night Shift / Night Shadow)` only the contents are a title.
pub fn title_and_contents(title: &str) -> (&str, &str) {
    let (title, contents) = split_contents(title);
    let is_general = !contents.is_empty() && GENERAL_TITLES.contains(&title);
    if is_general { (contents, "") } else { (title, contents) }
}

fn split_contents(title: &str) -> (&str, &str) {
    let parts = title.strip_suffix(')').and_then(|title| title.split_once(" ("));
    let is_list = |contents: &str| {
        contents.contains('/')
            && !contents.contains(|letter: char| letter.is_ascii_digit())
    };
    parts.filter(|(_, contents)| is_list(contents)).unwrap_or((title, ""))
}

const GENERAL_TITLES: [&str; 8] = [
    "Novels",
    "Novellas",
    "Short Stories",
    "Short stories",
    "Stories",
    "Plays",
    "Works",
    "Selections",
];
const ABBREVIATED_LETTERS: usize = 4;
const WHOLE_LETTERS: usize = 3;
const PUBLISHER_ABBREVIATIONS: [&str; 24] = [
    "assn", "bros", "corp", "dept", "druk", "edit", "educ", "impr", "intl", "izd",
    "kiad", "libr", "ltda", "nakl", "pty", "pub", "publ", "pubs", "pvt", "tip", "univ",
    "verl", "wyd", "изд",
];

/// `Routledge.` → `Routledge`, but `Kohlhammer Verl.` and `Wiley & Co.` stay.
fn without_full_stop(name: &str) -> &str {
    let Some(head) = name.strip_suffix('.') else {
        return name;
    };
    let last = head.rsplit(|letter: char| !letter.is_alphabetic()).next();
    let last = last.unwrap_or_default().to_lowercase();
    let letters = last.chars().count();
    let is_whole = letters >= WHOLE_LETTERS
        && last.contains(['a', 'e', 'i', 'o', 'u'])
        && !PUBLISHER_ABBREVIATIONS.contains(&last.as_str());
    if letters > ABBREVIATED_LETTERS || is_whole { head } else { name }
}

const LEGAL_FORMS: [&str; 8] =
    ["gmbh & co. kg", "gmbh", "inc", "incorporated", "limited", "llc", "ltd", "plc"];

/// `Scholastic, Inc.` → `Scholastic`, `Bloomsbury Publishing PLC` → `Bloomsbury Publishing`.
fn without_legal_form(name: &str) -> &str {
    let bare = name.trim_end_matches('.');
    let shorter = LEGAL_FORMS.iter().find_map(|form| {
        let start = bare.len().checked_sub(form.len())?;
        let is_form = bare.get(start..)?.eq_ignore_ascii_case(form);
        let head = bare[..start].strip_suffix([' ', ','])?;
        is_form.then(|| head.trim_end_matches([',', ' ']))
    });
    shorter.filter(|head| !head.is_empty()).unwrap_or(name)
}

const QUOTES: [char; 6] = ['"', '„', '“', '”', '«', '»'];

/// `"Nauka"` → `Nauka`, but `Izdatelʹstvo "Sofii͡a"` and `"Nauka", "Sofii͡a"` stay.
fn without_quotes(name: &str) -> &str {
    let quoted = name.strip_prefix(QUOTES).and_then(|name| name.strip_suffix(QUOTES));
    quoted.filter(|name| !name.contains(QUOTES)).unwrap_or(name)
}

/// `紀伊國屋書店 (発売)` → `紀伊國屋書店`: the note says it sells, makes or prints the book.
fn without_role(name: &str) -> &str {
    let noted = name.strip_suffix(')').and_then(|name| name.rsplit_once('('));
    let is_role = |note: &str| note.chars().all(|sign| ROLE_SIGNS.contains(sign));
    noted.filter(|(_, note)| is_role(note)).map_or(name, |(name, _)| name.trim_end())
}

const ROLE_SIGNS: &str = "発売販制作製行印刷本企画編集著所元者・";

pub fn publisher_name(text: &str) -> String {
    let text = text.replace(";&", " &");
    let name = text.trim().trim_end_matches(",.");
    let name = name.trim_end_matches([',', ':', ';', '/', ' ']);
    let name = without_quotes(without_role(name));
    let name = without_full_stop(without_legal_form(name));
    if is_unknown_publisher(name) { String::new() } else { name.to_string() }
}

/// `s.n.]`, `Verlag nicht ermittelbar` and the word before the name of a distributor.
fn is_unknown_publisher(name: &str) -> bool {
    let words = tokenize(name).join(" ");
    let is_unnamed = UNNAMED_PUBLISHERS.contains(&words.as_str());
    let is_year = words.len() == 4 && crate::dumps::year_of(&words) >= FIRST_PRINTED_YEAR;
    name.starts_with('[') || is_unnamed || is_year
}

const FIRST_PRINTED_YEAR: u16 = 2000;
const UNNAMED_PUBLISHERS: [&str; 17] = [
    "s n",
    "sn",
    "s l",
    "s l s n",
    "distributor",
    "unknown",
    "unknown publisher",
    "publisher unknown",
    "imprint unknown",
    "publisher not identified",
    "publisher not indicated",
    "verlag nicht ermittelbar",
    "editor no identificado",
    "editeur non identifie",
    "editore non identificato",
    "kustantaja tuntematon",
    "utgivare okand",
];

const PUBLISHER_WORDS: [&str; 15] = [
    "and",
    "book",
    "books",
    "co",
    "company",
    "press",
    "pub",
    "publ",
    "publications",
    "publisher",
    "publishers",
    "publishing",
    "pubns",
    "pubs",
    "the",
];

/// One key for `Bantam` and `Bantam Books`, only to compare the printings of one book.
pub fn publisher_key(name: &str) -> String {
    let words = tokenize(name);
    let is_telling = |word: &&String| !PUBLISHER_WORDS.contains(&word.as_str());
    let telling: String = words.iter().filter(is_telling).map(String::as_str).collect();
    if telling.is_empty() { words.concat() } else { telling }
}

pub fn is_essay_mill(publisher: &str) -> bool {
    let publisher = publisher.to_lowercase();
    ESSAY_MILLS.iter().any(|mill| publisher.contains(mill))
}

/// Neither prints on demand nor for the author.
pub fn is_choosing(publisher: &str) -> bool {
    let lowered = publisher.to_ascii_lowercase();
    let is_paid = SELF_PUBLISHERS.iter().any(|paid| lowered.contains(paid));
    !is_paid && !is_reprinter(publisher) && !is_essay_mill(publisher)
}

/// Chooses its books and is no office, whose books are mostly reports.
pub fn is_trade(publisher: &str) -> bool {
    let words = tokenize(publisher);
    let name = words.join(" ");
    let is_paid = PAID_PUBLISHERS.iter().any(|paid| name.contains(paid));
    let has = |known: &[&str]| words.iter().any(|word| known.contains(&word.as_str()));
    let is_office = has(OFFICE_WORDS) && !has(&["press"]);
    is_choosing(publisher) && !is_paid && !is_office
}

pub fn is_reprinter(publisher: &str) -> bool {
    let lowered = publisher.to_ascii_lowercase();
    PRINT_ON_DEMAND.iter().any(|reprinter| lowered.contains(reprinter))
}

fn normalized_isbn(isbn: &str) -> Option<String> {
    let digits: String = isbn.chars().filter(char::is_ascii_digit).collect();
    let normalized = if digits.len() == 10 { format!("978{digits}") } else { digits };
    (normalized.len() == 13).then_some(normalized)
}

fn has_valid_check_digit(isbn13: &str) -> bool {
    let weights = [1, 3].into_iter().cycle();
    let digits = isbn13.bytes().map(|byte| u32::from(byte.wrapping_sub(b'0')));
    let sum: u32 = digits.zip(weights).map(|(digit, weight)| digit * weight).sum();
    isbn13.bytes().all(|byte| byte.is_ascii_digit()) && sum.is_multiple_of(10)
}

pub fn isbn13(key: u32) -> String {
    let twelve = (ISBN_BASE + u64::from(key)).to_string();
    let weights = [1, 3].into_iter().cycle();
    let digits = twelve.bytes().map(|byte| u32::from(byte - b'0'));
    let sum: u32 = digits.zip(weights).map(|(digit, weight)| digit * weight).sum();
    format!("{twelve}{}", (10 - sum % 10) % 10)
}

/// The key of an ISBN, also of one with a note like `9783833911316 (pbk.)`.
pub fn isbn_key(isbn: &str) -> Option<u32> {
    let is_note =
        |letter: char| letter == '(' || letter.is_ascii_lowercase() && letter != 'x';
    let number = isbn.split(is_note).next().unwrap_or_default();
    let cleaned: String = number.chars().filter(char::is_ascii_alphanumeric).collect();
    let twelve = match cleaned.len() {
        10 => format!("978{}", &cleaned[..9]),
        13 if has_valid_check_digit(&cleaned) => cleaned[..12].to_string(),
        _ => return None,
    };
    let key = twelve.parse::<u64>().ok()?.checked_sub(ISBN_BASE)?;
    u32::try_from(key).ok().filter(|&key| key < ISBN_KEYS && !is_filler(key))
}

/// `978-3-16-148410-0`, the ISBN that explains ISBNs.
const EXAMPLE_ISBN: u32 = 316_148_410;

/// Numbers typed to fill a required field: one digit throughout, or counting up or down.
fn is_filler(key: u32) -> bool {
    if key == EXAMPLE_ISBN {
        return true;
    }
    let body = format!("{:09}", key % 1_000_000_000);
    let digits: Vec<i8> = body.bytes().map(|byte| (byte - b'0') as i8).collect();
    let steps: Vec<i8> = digits.windows(2).map(|pair| pair[1] - pair[0]).collect();
    [0, 1, -1].iter().any(|&step| steps.iter().all(|&known| known == step))
}

pub fn isbn_language(isbn: &str) -> Option<usize> {
    let normalized = normalized_isbn(isbn)?;
    ISBN_GROUPS
        .iter()
        .find(|(prefix, _)| normalized.starts_with(prefix))
        .map(|&(_, language)| language)
}

pub fn is_foreign_isbn(isbn: &str) -> bool {
    normalized_isbn(isbn).is_some_and(|normalized| {
        FOREIGN_ISBN_GROUPS.iter().any(|prefix| normalized.starts_with(prefix))
    })
}

fn is_address_or_number(title: &str) -> bool {
    let digits = title.chars().filter(char::is_ascii_digit).count();
    let numeric = title.chars().all(|c| c.is_ascii_digit() || "- xX".contains(c));
    title.starts_with("www.") || title.starts_with("http") || numeric && digits >= 9
}

/// `Notebook: 120 Pages`, but not `Pages from a Notebook`.
fn is_blank_book(lowered: &str) -> bool {
    let words: Vec<&str> =
        lowered.split(|letter: char| !letter.is_alphanumeric()).collect();
    let counted = words.windows(2).any(|pair| {
        pair[0].parse::<u16>().is_ok_and(|count| count > 0)
            && PAGE_WORDS.contains(&pair[1])
    });
    LOW_CONTENT_MARKERS.iter().any(|marker| lowered.contains(marker))
        || counted && words.iter().any(|word| BLANK_BOOKS.contains(word))
}

/// `Partypooper 32-Copy Floor Display`, a stand or carton full of copies for bookshops.
fn is_trade_pack(title: &str) -> bool {
    let words = tokenize(title);
    let is_count = |word: &String| {
        word.bytes().all(|byte| byte.is_ascii_digit())
            || COUNT_WORDS.contains(&word.as_str())
    };
    words.iter().enumerate().filter(|(_, word)| *word == "copy").any(|(at, _)| {
        let mut before = words[..at].iter().rev().take(2);
        before.any(is_count)
            && words[at..].iter().any(|word| TRADE_PACKS.contains(&word.as_str()))
    })
}

/// `The New York Trilogy` is a book once people read it, an unread bundle is none.
pub fn is_unlisted_title(title: &str, readers: u32) -> bool {
    let lowered = title.trim().to_ascii_lowercase();
    is_junk_title(&lowered) || readers < BUNDLE_READERS && is_collection_title(&lowered)
}

pub fn is_bad_title(title: &str) -> bool {
    is_unlisted_title(title, 0)
}

fn is_junk_title(lowered: &str) -> bool {
    let low_content = is_blank_book(lowered)
        || LOW_CONTENT_TITLES.contains(&lowered)
        || LOW_CONTENT_PREFIXES.iter().any(|prefix| lowered.starts_with(prefix));
    if JUNK_TITLES.contains(&lowered)
        || low_content
        || is_trade_pack(lowered)
        || lowered.starts_with("/ ")
        || is_address_or_number(lowered)
    {
        return true;
    }
    let listed = BAD_TITLE_PREFIXES.iter().any(|prefix| lowered.starts_with(prefix));
    let study_aid = STUDY_AIDS.iter().any(|marker| lowered.contains(marker));
    listed || study_aid
}

fn is_collection_title(lowered: &str) -> bool {
    COLLECTION_MARKERS.iter().any(|marker| lowered.contains(marker))
        || has_volume_range(lowered)
}

fn is_volume_range(token: &str) -> bool {
    let Some((first, last)) = token.split_once(['-', '–', '—']) else {
        return false;
    };
    let bounds = first.parse::<u16>().ok().zip(last.parse::<u16>().ok());
    bounds.is_some_and(|(first, last)| first >= 1 && last > first && last <= MAX_VOLUMES)
}

fn has_volume_range(title: &str) -> bool {
    let compact: String = title.chars().filter(|c| !c.is_whitespace()).collect();
    compact
        .split(|c: char| !c.is_ascii_digit() && !matches!(c, '-' | '–' | '—'))
        .any(is_volume_range)
}

/// Names of entities, each followed by its character.
const ENTITIES: &str = "amp& lt< gt> quot\" apos' comma, period. colon: excl! quest? \
    rsquo’ lsquo‘ ldquo“ rdquo” bdquo„ laquo« raquo» mdash\u{2014} ndash– hellip… middot· bull• \
    reg® euro€ oeligœ aeligæ szligß aumlä oumlö uumlü AumlÄ OumlÖ UumlÜ aacuteá eacuteé \
    iacuteí oacuteó uacuteú EacuteÉ agraveà egraveè ecircê ccedilç ntildeñ atildeã scaronš \
    prime′ lsaquo‹ rsaquo› alphaα betaβ gammaγ piπ";

fn entity(name: &str) -> Option<char> {
    if ["nbsp", "NewLine"].contains(&name) {
        return Some(' ');
    }
    let Some(code) = name.strip_prefix('#') else {
        let known = ENTITIES.split(' ').filter_map(|entry| entry.strip_prefix(name));
        return known.filter_map(|rest| rest.parse().ok()).next();
    };
    let code = match code.strip_prefix(['x', 'X']) {
        Some(digits) => u32::from_str_radix(digits, 16).ok()?,
        None => code.parse().ok()?,
    };
    match code {
        0x91 | 0x92 => Some('’'),
        0x96 | 0x97 => Some('–'),
        _ => char::from_u32(code),
    }
}

/// `caf&eacute;`, `&#233;` and `&#xE9;` with their characters.
fn with_entities(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        let name = &rest[start + 1..];
        let end = name.find(';').filter(|&end| end <= MAX_ENTITY_BYTES);
        decoded.push_str(&rest[..start]);
        match end.and_then(|end| Some((entity(&name[..end])?, end))) {
            Some((character, end)) => {
                decoded.push(character);
                rest = &name[end + 1..];
            }
            None => {
                decoded.push('&');
                rest = name;
            }
        }
    }
    decoded + rest
}

const MAX_ENTITY_BYTES: usize = 8;

/// Text without entities, also those escaped twice like `&amp;eacute;`.
pub fn unescaped(text: &str) -> String {
    with_entities(&with_entities(text))
}

fn is_link_definition(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('[') && line.contains("]:")
}

fn is_subject_list(text: &str) -> bool {
    let is_heading = |part: &str| part.split_whitespace().count() <= HEADING_WORDS;
    if text.contains(" | ") && text.split(" | ").all(is_heading) {
        return true;
    }
    let dashes = text.matches(" -- ").count();
    dashes >= 2 || (dashes == 1 && text.matches(';').count() >= 2)
}

fn is_tag_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '/'
}

fn without_tags(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let tag = &rest[start..];
        let end = tag.find('>').filter(|&end| end <= MAX_TAG_BYTES);
        let opens_tag = tag[1..].starts_with(is_tag_start);
        let Some(end) = end.filter(|_| opens_tag) else {
            cleaned.push_str(&rest[..start + 1]);
            rest = &rest[start + 1..];
            continue;
        };
        cleaned.push_str(&rest[..start]);
        rest = &tag[end + 1..];
    }
    cleaned + rest
}

fn without_citations(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let end = rest[start..].find(']').map(|end| start + end);
        let marker = end.filter(|&end| {
            let inside = &rest[start + 1..end];
            !inside.is_empty() && inside.bytes().all(|byte| byte.is_ascii_digit())
        });
        let Some(end) = marker else {
            cleaned.push_str(&rest[..start + 1]);
            rest = &rest[start + 1..];
            continue;
        };
        cleaned.push_str(&rest[..start]);
        rest = &rest[end + 1..];
    }
    cleaned + rest
}

fn without_links(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let label_end = rest[start..].find(']').map(|end| start + end);
        let Some(label_end) = label_end else { break };
        let target = rest[label_end + 1..].starts_with(['(', '[']);
        let closing = if rest[label_end + 1..].starts_with('(') { ')' } else { ']' };
        let end = target
            .then(|| rest[label_end..].find(closing))
            .flatten()
            .map(|end| label_end + end);
        let Some(end) = end else {
            cleaned.push_str(&rest[..label_end + 1]);
            rest = &rest[label_end + 1..];
            continue;
        };
        let image = rest[..start].ends_with('!');
        cleaned.push_str(&rest[..start - usize::from(image)]);
        if !image {
            cleaned.push_str(&rest[start + 1..label_end]);
        }
        rest = &rest[end + 1..];
    }
    cleaned + rest
}

fn without_urls(text: &str) -> String {
    let words = text.split(' ').filter(|word| {
        let bare = word.trim_start_matches(['(', '<']);
        !bare.starts_with("http://")
            && !bare.starts_with("https://")
            && !bare.starts_with("www.")
    });
    words.collect::<Vec<&str>>().join(" ")
}

fn without_label(text: &str) -> &str {
    let label = text.strip_prefix('[').and_then(|rest| rest.split_once(']'));
    match label {
        Some((inside, rest))
            if inside.len() <= 30 && inside.chars().all(char::is_alphabetic) =>
        {
            rest.trim_start()
        }
        _ => text,
    }
}

fn tidy(text: &str) -> String {
    let lines = text.lines().filter(|line| !is_link_definition(line)).map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        words.join(" ").trim_matches(['*', '_', '#', '>']).trim().to_string()
    });
    let mut cleaned = String::new();
    for line in lines {
        let blank = line.is_empty();
        if blank && (cleaned.is_empty() || cleaned.ends_with("\n\n")) {
            continue;
        }
        cleaned.push_str(&line);
        cleaned.push('\n');
        if blank {
            cleaned.push('\n');
        }
    }
    cleaned.replace("\n\n\n", "\n\n").trim().to_string()
}

fn is_junk_paragraph(paragraph: &str) -> bool {
    let lowered = paragraph.to_lowercase();
    let head = &lowered[..lowered.floor_char_boundary(JUDGED_HEAD_BYTES)];
    if JUNK_MARKERS.iter().any(|marker| head.contains(marker)) {
        return true;
    }
    if paragraph.len() < MIN_PARAGRAPH_BYTES && !paragraph.ends_with(['.', '!', '?', '…'])
    {
        return true;
    }
    let letters = paragraph.chars().filter(|character| character.is_alphabetic());
    let (shouted, total) = letters.fold((0, 0), |(shouted, total), character| {
        (shouted + usize::from(character.is_uppercase()), total + 1)
    });
    total > 0 && shouted as f32 > MAX_SHOUTED_SHARE * total as f32
}

fn readable_paragraphs(text: &str) -> Vec<&str> {
    let split: Vec<&str> = text
        .split("\n\n")
        .map(str::trim)
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    let readable: Vec<&str> =
        split.iter().copied().filter(|paragraph| !is_junk_paragraph(paragraph)).collect();
    let mut paragraphs = if readable.is_empty() { split } else { readable };
    let Some(&lead) = paragraphs.first() else {
        return paragraphs;
    };
    let overshadowed =
        paragraphs[1..].iter().any(|paragraph| paragraph.len() >= 2 * lead.len());
    if lead.len() < SHORT_LEAD_BYTES && overshadowed {
        paragraphs.remove(0);
    }
    paragraphs
}

fn without_wrapping_quotes(text: &str) -> &str {
    let opens = ['"', '\u{201c}', '\u{201e}'];
    let closes = ['"', '\u{201d}', '\u{201c}'];
    let Some(first) = text.chars().next().filter(|c| opens.contains(c)) else {
        return text;
    };
    let quotes = text.chars().filter(|c| opens.contains(c) || closes.contains(c)).count();
    let wrapped = quotes == 2 && text.ends_with(closes);
    if quotes.is_multiple_of(2) && !wrapped {
        return text;
    }
    let body = text[first.len_utf8()..].trim_start();
    match wrapped {
        true => body.trim_end_matches(closes).trim_end(),
        false => body,
    }
}

fn truncate(text: String) -> String {
    if text.len() <= DESCRIPTION_LIMIT {
        return text;
    }
    let end = text.floor_char_boundary(DESCRIPTION_LIMIT);
    let window = &text[..end];
    let stop = window.rfind(". ").map_or(end, |position| position + 1);
    format!("{}…", window[..stop].trim())
}

fn without_tail(text: String) -> String {
    let lowered = text.to_lowercase();
    let cut = TAIL_MARKERS.iter().filter_map(|marker| lowered.find(marker)).min();
    match cut {
        Some(cut) => text[..cut].trim_end().trim_end_matches(['-', ' ']).to_string(),
        None => text,
    }
}

fn without_lead_marker(paragraph: &str) -> &str {
    let bare = paragraph.trim_start_matches(['•', '·', '-', '*', ' ']);
    let digits = bare.trim_start_matches(|c: char| c.is_ascii_digit());
    let numbered = digits.len() < bare.len() && digits.starts_with(". ");
    if numbered { digits[2..].trim_start() } else { bare }
}

fn has_repeated_phrase(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut seen: HashMap<&[&str], usize> = HashMap::new();
    words.windows(REPEATED_PHRASE_WORDS).any(|phrase| {
        let count = seen.entry(phrase).or_default();
        *count += 1;
        *count >= MAX_PHRASE_REPEATS
    })
}

fn has_stuck_letter(text: &str) -> bool {
    let letters: Vec<char> = text.chars().collect();
    letters
        .chunk_by(|left, right| left == right)
        .any(|run| run.len() >= STUCK_LETTERS && run[0].is_alphanumeric())
}

fn ends_cleanly(text: &str) -> String {
    let closers = ['.', '!', '?', '…', '"', ')', '»', '”', '“', '’', '。'];
    let unfinished = text.ends_with("...") || !text.ends_with(closers);
    let stop = [". ", "! ", "? "].iter().filter_map(|mark| text.rfind(mark)).max();
    match stop.filter(|&at| unfinished && at + 1 >= MIN_SENTENCE_KEPT_BYTES) {
        Some(at) => text[..=at].to_string(),
        None => text.to_string(),
    }
}

fn is_placeholder(text: &str) -> bool {
    let lowered = text.to_lowercase();
    let opens_with = |notes: &[&str]| notes.iter().any(|note| lowered.starts_with(note));
    text.len() < MIN_DESCRIPTION_BYTES
        || opens_with(PLACEHOLDER_DESCRIPTIONS)
        || text.len() < TERSE_COMMENT_BYTES && opens_with(SHORT_NOTES)
}

pub fn description_score(text: &str, title: &str) -> Option<i64> {
    if text.split_whitespace().count() < MIN_DESCRIPTION_WORDS {
        return None;
    }
    let length = text.chars().count().min(DESCRIPTION_LIMIT) as i64;
    let separators = text.matches(" -- ").count() + text.matches(" ; ").count();
    let title_key = libraries::match_key(title);
    let mut score = length / 3;
    if !title_key.is_empty() && libraries::match_key(text).contains(&title_key) {
        score += TITLE_MENTION_POINTS;
    }
    if separators >= CONTENTS_SEPARATORS {
        score -= CONTENTS_PENALTY;
    }
    if length >= UNFINISHED_BYTES && !text.ends_with(['.', '!', '?', '…', '"', '»', '。'])
    {
        score -= UNFINISHED_PENALTY;
    }
    Some(score)
}

/// The script some publishers sent along: `GBS_insertPreviewButtonPopup('ISBN:978…');`.
static PREVIEW_SCRIPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"GBS_insertPreviewButtonPopup\([^)]*\);?").expect("preview script")
});

pub fn clean_description(text: &str) -> String {
    let text = unescaped(&libraries::unmojibaked(text));
    let text = PREVIEW_SCRIPT.replace_all(&text, " ");
    let garbage = |c: char| c == '\u{fffd}' || ('\u{80}'..='\u{9f}').contains(&c);
    let text: String = text.chars().filter(|&c| !garbage(c)).collect();
    let cut = text.find("----------").unwrap_or(text.len());
    let mut text = without_label(text[..cut].trim()).replace('\r', "");
    for emphasis in ["**", "__"] {
        text = text.replace(emphasis, "");
    }
    let stripped = without_citations(&without_links(&without_tags(&text)));
    let text = tidy(&without_urls(&stripped));
    let scripts = [
        is_mostly_latin,
        is_mostly_hangul,
        is_mostly_japanese,
        is_mostly_cyrillic,
        is_mostly_telugu,
        is_mostly_devanagari,
        is_mostly_greek,
        is_mostly_arabic,
        is_mostly_hebrew,
    ];
    let readable = scripts.iter().any(|script| script(&text));
    if is_subject_list(&text) || !readable {
        return String::new();
    }
    let paragraphs = readable_paragraphs(&text);

    let mut kept = String::new();
    for paragraph in paragraphs {
        let extra = paragraph.len() + "\n\n".len();
        if !kept.is_empty() && kept.len() + extra > DESCRIPTION_TARGET {
            break;
        }
        if !kept.is_empty() {
            kept.push_str("\n\n");
        }
        kept.push_str(paragraph);
    }
    let kept = without_tail(truncate(kept));
    let kept = without_wrapping_quotes(&kept);
    let kept = ends_cleanly(without_lead_marker(kept));
    let is_garbage = has_repeated_phrase(&kept) || has_stuck_letter(&kept);
    if is_reader_comment(&kept) || is_placeholder(&kept) || is_garbage {
        return String::new();
    }
    kept
}

fn without_quotations(text: &str) -> String {
    let mut quoted = false;
    let mut kept = String::with_capacity(text.len());
    for character in text.chars() {
        if QUOTE_MARKS.contains(&character) {
            quoted = !quoted;
            continue;
        }
        if !quoted {
            kept.push(character);
        }
    }
    kept
}

fn spoken_words(text: &str) -> String {
    let lowered = without_quotations(text).to_lowercase();
    let words = lowered
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty());
    format!(" {} ", words.collect::<Vec<&str>>().join(" "))
}

fn is_reader_comment(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    let words = spoken_words(text);
    let has = |phrases: &[&str]| phrases.iter().any(|phrase| words.contains(phrase));
    let opens = |phrases: &[&str]| phrases.iter().any(|phrase| words.starts_with(phrase));
    let is_english = || detect_language(text) == Some(crate::language_index("en"));
    let lowercase_i = without_quotations(text).contains(" i ") && is_english();
    let noise = ["!!", "??", "...."].iter().any(|mark| text.contains(mark));
    let verdict_points = if text.len() < SHORT_COMMENT_BYTES { 2 } else { 1 };
    let points = [
        (first.is_lowercase(), 2),
        (has(READER_VERDICTS), verdict_points),
        (lowercase_i, 2),
        (opens(READER_OPENINGS), 1),
        (noise || has(&[" u ", " ur ", " lol ", " lmao ", " idk "]), 1),
        (text.len() < TERSE_COMMENT_BYTES, 1),
    ];
    let total: u8 =
        points.iter().filter(|(earned, _)| *earned).map(|(_, points)| points).sum();
    total >= 2
}

fn stop_word_languages(word: &str) -> u64 {
    let languages = |word: &str| STOP_WORD_LANGUAGES.get(word).copied().unwrap_or(0);
    if word.len() > MAX_STOP_WORD_BYTES {
        return 0;
    }
    if !word.is_ascii() {
        return languages(&word.to_lowercase());
    }
    let mut lowered = [0u8; MAX_STOP_WORD_BYTES];
    let bytes = &mut lowered[..word.len()];
    bytes.copy_from_slice(word.as_bytes());
    bytes.make_ascii_lowercase();
    languages(str::from_utf8(bytes).expect("ascii stays utf-8"))
}

fn stop_word_hits(text: &str) -> ([usize; SOURCE_LANGUAGES.len()], usize) {
    let words = text
        .split(|character: char| !character.is_alphabetic())
        .filter(|word| !word.is_empty());
    let mut hits = [0usize; SOURCE_LANGUAGES.len()];
    let mut count = 0;
    for word in words {
        count += 1;
        let languages = stop_word_languages(word);
        for (language, hit) in hits.iter_mut().enumerate() {
            *hit += (languages >> language & 1) as usize;
        }
    }
    (hits, count)
}

fn is_kindred(left: usize, right: usize) -> bool {
    let pair = (SOURCE_LANGUAGES[left], SOURCE_LANGUAGES[right]);
    KINDRED_LANGUAGES.contains(&pair) || KINDRED_LANGUAGES.contains(&(pair.1, pair.0))
}

/// Whether a title has function words of other languages only. Words the language of the
/// catalogue uses too (`es` in German, `over` in English) prove nothing.
pub fn is_foreign_title(title: &str, language: usize) -> bool {
    let code = SOURCE_LANGUAGES[language];
    let shared = SHARED_WORDS.iter().find(|(known, _)| *known == code);
    let is_shared = |word: &str| {
        let word = word.to_lowercase();
        shared.is_some_and(|(_, words)| words.split(' ').any(|known| known == word))
    };
    let words: Vec<&str> = title
        .split(|character: char| !character.is_alphabetic())
        .filter(|word| !word.is_empty())
        .collect();
    let is_foreign = |word: &&str| {
        let languages = stop_word_languages(word);
        let mut others =
            (0..SOURCE_LANGUAGES.len()).filter(|&at| languages >> at & 1 == 1);
        others.any(|other| !is_kindred(other, language)) && !is_shared(word)
    };
    let is_own = |word: &&str| stop_word_languages(word) >> language & 1 == 1;
    words.len() >= FOREIGN_TITLE_WORDS
        && !words.iter().any(is_own)
        && words.iter().any(is_foreign)
}

/// The letters of a Latin title that are not plain ones, without a label like `(Großdruck)`.
pub fn accents(title: &str) -> usize {
    let text = title.split(" (").next().unwrap_or(title);
    let letters = text.chars().filter(|letter| letter.is_alphabetic());
    let is_latin = is_mostly_latin(text);
    letters.filter(|letter| is_latin && !letter.is_ascii()).count()
}

/// The name of a Wikidata label, without a trailing `(…)`.
pub fn label_name(label: &str) -> &str {
    let named = label.ends_with(')').then(|| label.rsplit_once(" (")).flatten();
    named.map_or(label, |(name, _)| name).trim()
}

/// A Wikidata label in the catalogue's language for a title that is
/// - still English (`The Hobbit` → `Le Hobbit`) or the `english` label,
/// - in another script, where the language has its own (`Khamlet` → `Хамлет`),
/// - the label without its accents (`Wladca Much`) or with a number (`La peste 42`),
/// - unlike the label and on fewer than two editions (`votes`).
pub fn localized_title(
    title: &str,
    label: &str,
    english: &str,
    votes: usize,
    language: usize,
) -> Option<String> {
    let english_language = crate::language_index("en");
    let label = label_name(label);
    let [key, label_key, english_key] =
        [title, label, label_name(english)].map(|name| title_key(name, &[]));
    if label_key.is_empty() || lacks_own_script(label, language) {
        return None;
    }
    if key == label_key {
        return (accents(label) > accents(title)).then(|| label.to_string());
    }
    let is_number =
        |rest: &str| rest.chars().all(|letter| letter == ' ' || letter.is_ascii_digit());
    let extra = key.strip_prefix(&label_key);
    let numbered = extra.is_some_and(is_number);
    let translates = language != english_language
        && label_key != english_key
        && detect_language(label) != Some(english_language);
    let untranslated =
        key == english_key || detect_language(title) == Some(english_language);
    let doubtful = votes < 2 && extra.is_none();
    let written = lacks_own_script(title, language);
    (written || numbered || translates && (untranslated || doubtful))
        .then(|| label.to_string())
}

/// Whether too many words have a letter that `letters`, the ones a language adds to
/// a to z, lacks. A few are names and quotations.
fn lacks_letters(text: &str, words: usize, letters: &str) -> bool {
    let is_foreign = |letter: char| {
        let accented = ('\u{df}'..'\u{250}').contains(&letter);
        accented && !letters.contains(letter) || letter == 'y' && letters == ESTONIAN
    };
    let lowered = text.to_lowercase();
    let foreign = lowered
        .split(|character: char| !character.is_alphabetic())
        .filter(|word| word.chars().any(is_foreign))
        .count();
    foreign >= FOREIGN_WORDS && foreign * FOREIGN_WORD_SHARE >= words
}

pub fn detect_language(text: &str) -> Option<usize> {
    if is_mostly_hangul(text) {
        return Some(crate::language_index("ko"));
    }
    if text.chars().any(is_kana) {
        return Some(crate::language_index("ja"));
    }
    if is_mostly_cyrillic(text) {
        return cyrillic_language(text);
    }
    let scripts: [(Script, &str); 5] = [
        (is_mostly_telugu, "te"),
        (is_mostly_devanagari, "hi"),
        (is_mostly_greek, "el"),
        (is_arabic_language, "ar"),
        (is_mostly_hebrew, "he"),
    ];
    if let Some((_, code)) = scripts.iter().find(|(script, _)| script(text)) {
        return Some(crate::language_index(code));
    }
    let (mut hits, words) = stop_word_hits(text);
    for (code, letters) in ALPHABETS {
        if lacks_letters(text, words, letters) {
            hits[crate::language_index(code)] = 0;
        }
    }
    let best = (0..hits.len()).max_by_key(|&language| hits[language])?;
    let others = hits.iter().enumerate().filter(|&(language, _)| language != best);
    let runner_up = others.map(|(_, &count)| count).max().unwrap_or(0);
    let thin =
        words >= JUDGED_WORDS && (hits[best] as f32) < MIN_STOP_WORD_SHARE * words as f32;
    (hits[best] > runner_up && !thin).then_some(best)
}

fn is_mostly(text: &str, script: impl Fn(char) -> bool) -> bool {
    let letters = text.chars().filter(|character| character.is_alphabetic());
    let (matching, total) = letters.fold((0, 0), |(matching, total), character| {
        (matching + usize::from(script(character)), total + 1)
    });
    total == 0 || matching * 2 > total
}

pub fn is_mostly_latin(text: &str) -> bool {
    is_mostly(text, |character| (character as u32) < 0x250)
}

pub fn is_mostly_hangul(text: &str) -> bool {
    text.chars().any(char::is_alphabetic)
        && is_mostly(text, |character| HANGUL.contains(&character))
}

pub fn is_mostly_cyrillic(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && is_mostly(text, is_cyrillic)
}

fn is_bulgarian(lowered: &str) -> bool {
    let voiced = |rest: &str| {
        rest.starts_with(|next: char| next.is_alphabetic() && !SOFT_VOWELS.contains(next))
    };
    let (hits, _) = stop_word_hits(lowered);
    let (bulgarian, russian) = (crate::language_index("bg"), crate::language_index("ru"));
    lowered.split('ъ').skip(1).any(voiced) || hits[bulgarian] > hits[russian]
}

/// The language of a Cyrillic text: its own letters decide (Serbian `ј љ њ`, Ukrainian
/// `і ї є ґ`, Russian `ы э ё`), then Bulgarian `ъ` as a vowel or stop words, else
/// Russian. Macedonian and Belarusian have no catalogue.
pub fn cyrillic_language(text: &str) -> Option<usize> {
    let lowered = text.to_lowercase();
    let shown = |letters: &str| lowered.contains(|letter| letters.contains(letter));
    let lettered = CYRILLIC_LETTERS.iter().find(|(letters, _)| shown(letters));
    let code = match lettered {
        Some(&(_, code)) => code?,
        None if is_bulgarian(&lowered) => "bg",
        None => "ru",
    };
    Some(crate::language_index(code))
}

pub fn is_mostly_greek(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && is_mostly(text, is_greek)
}

/// Arabic script without the letters only Persian, Urdu, Pashto and Kurdish use.
fn is_arabic_language(text: &str) -> bool {
    is_mostly_arabic(text)
        && !text.contains(|letter| OTHER_ARABIC_SCRIPT_LETTERS.contains(letter))
}

pub fn is_mostly_arabic(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && is_mostly(text, is_arabic)
}

pub fn is_mostly_hebrew(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && is_mostly(text, is_hebrew)
}

/// Modern Greek as a publisher prints it: every longer word carries an accent, which
/// machine-made original-script fields lack.
pub fn is_accented_greek(text: &str) -> bool {
    let letters = text.chars().filter(|letter| letter.is_alphabetic()).count();
    let accented = text.nfd().any(|mark| ('\u{300}'..='\u{36f}').contains(&mark));
    let misplaced = text.nfc().any(|mark| ('\u{300}'..='\u{36f}').contains(&mark));
    let shouted = !text.chars().any(char::is_lowercase);
    let marked = accented || shouted || letters <= GREEK_UNACCENTED_LETTERS;
    is_mostly_greek(text) && marked && !misplaced
}

pub fn is_mostly_telugu(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && is_mostly(text, is_telugu)
}

pub fn is_mostly_devanagari(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && is_mostly(text, is_devanagari)
}

pub fn is_mostly_chinese(text: &str) -> bool {
    is_mostly_japanese(text) && !text.chars().any(is_kana)
}

pub fn is_mostly_japanese(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && is_mostly(text, is_cjk)
}

pub fn udc_language(udc: &str) -> Option<&'static str> {
    let longest = UDC_LANGUAGES
        .iter()
        .filter(|(prefix, _)| udc.starts_with(prefix))
        .max_by_key(|(prefix, _)| prefix.len());
    longest.map(|&(_, language)| language)
}

pub fn is_romanised_korean(text: &str) -> bool {
    text.contains(['ŭ', 'ŏ', 'Ŭ', 'Ŏ', 'ʻ'])
}

pub fn has_own_script(language: usize) -> bool {
    OWN_SCRIPTS.iter().any(|(code, _)| *code == LANGUAGES[language])
}

pub fn is_own_script(text: &str, language: usize) -> bool {
    let own = OWN_SCRIPTS.iter().find(|(code, _)| *code == LANGUAGES[language]);
    own.is_some_and(|(_, script)| script(text))
}

/// Whether `text` lacks the script of a language that has one; Serbian takes Latin too.
pub fn lacks_own_script(text: &str, language: usize) -> bool {
    has_own_script(language)
        && LANGUAGES[language] != "sr"
        && !is_own_script(text, language)
}

pub fn is_native_script(text: &str, language: usize) -> bool {
    is_own_script(text, language) || is_mostly_latin(text)
}

fn without_article(tokens: &[String]) -> String {
    let skip = matches!(tokens.first().map(String::as_str), Some("the" | "a" | "an"));
    tokens[usize::from(skip)..].join(" ")
}

fn possessive_length(tokens: &[String], author_name: &str) -> Option<usize> {
    let name = tokenize(author_name);
    let possessive = format!("{}s", name.last()?);
    let position = tokens.iter().take(4).position(|token| *token == possessive)?;
    tokens[..position].iter().all(|token| name.contains(token)).then_some(position + 1)
}

pub fn title_key(title: &str, author_names: &[&str]) -> String {
    let main = title.split([':', ';', '(', '/']).next().unwrap_or(title);
    let mut tokens = tokenize(main);
    let possessive =
        author_names.iter().find_map(|name| possessive_length(&tokens, name));
    if let Some(length) = possessive.filter(|&length| length < tokens.len()) {
        tokens.drain(..length);
    }
    without_article(&tokens)
}

pub fn series_key(name: &str) -> String {
    without_article(&tokenize(name))
}

const SERIES_KINDS: [&str; 13] = [
    "book",
    "books",
    "mysteries",
    "mystery",
    "novel",
    "novels",
    "reihe",
    "roman",
    "romane",
    "saga",
    "series",
    "trilogie",
    "trilogy",
];

/// One key for `Harbour`, `The Harbour series` and `A Harbour mystery`.
pub fn series_family(name: &str) -> String {
    let key = series_key(name);
    let mut words: Vec<&str> = key.split(' ').collect();
    while words.len() > 1 && SERIES_KINDS.contains(&words[words.len() - 1]) {
        words.pop();
    }
    words.join(" ")
}

/// A series counts when one of every so many editions of the book states it.
const SERIES_SHARE: usize = 50;
/// Titles of a volume count when one for every few that only name the series says them.
const NAMED_SHARE: usize = 4;

struct Vote<'a> {
    key: String,
    count: usize,
    spelling: &'a str,
    position: u16,
}

const ACCENT_SHARE: usize = 4;

/// Key, spelling and volume number of a title or series name.
type Ballot<'a> = (String, &'a str, u16);

/// The most common name. Reprints often drop its article, so a share of them keeps it.
fn tally(mut ballots: Vec<Ballot>, reach: impl Fn(&str) -> u32) -> Option<Vote> {
    ballots.sort_unstable();
    let groups = ballots.chunk_by(|a, b| a.0 == b.0);
    let is_numbered = |group: &[Ballot]| group.iter().any(|ballot| ballot.2 > 0);
    let best = groups.max_by(|a, b| {
        let rank =
            |group: &[Ballot]| (group.len(), reach(&group[0].0), is_numbered(group));
        rank(a).cmp(&rank(b)).then(b[0].0.cmp(&a[0].0))
    })?;
    let has_article =
        |ballot: &Ballot| series_key(ballot.1) != tokenize(ballot.1).join(" ");
    let articles = best.iter().filter(|ballot| has_article(ballot)).count();
    let wants_article = articles * ARTICLE_SHARE >= best.len();
    let spellings = best.chunk_by(|a, b| a.1 == b.1);
    let spelling = spellings
        .max_by_key(|same| {
            let is_complete = has_article(&same[0]) == wants_article;
            (!is_shouted(same[0].1), is_complete, same.len())
        })
        .map_or("", |same| same[0].1);
    let mut positions: Vec<u16> =
        best.iter().map(|ballot| ballot.2).filter(|&position| position > 0).collect();
    positions.sort_unstable();
    let position = positions.chunk_by(|a, b| a == b).max_by_key(|same| same.len());
    Some(Vote {
        key: best[0].0.clone(),
        count: best.len(),
        spelling,
        position: position.map_or(0, |same| same[0]),
    })
}

fn is_series_label(title: &str, series: &str) -> bool {
    let label = tokenize(title);
    let named: Vec<&String> = label
        .iter()
        .take_while(|token| !token.bytes().all(|byte| byte.is_ascii_digit()))
        .collect();
    let series = tokenize(series);
    !named.is_empty()
        && series.len() > named.len()
        && named.iter().zip(&series).all(|(label, name)| *label == name)
}

fn without_volume_prefix(title: &str, series: &str) -> Option<(String, u16)> {
    let labels = std::iter::once(series).chain(VOLUME_LABELS);
    labels.filter(|label| !label.is_empty()).find_map(|label| {
        let number = title.get(label.len()..)?.trim_start_matches([' ', '.', ',']);
        let after = number.trim_start_matches(|digit: char| digit.is_ascii_digit());
        let volume = number[..number.len() - after.len()].parse().ok()?;
        let separated = after.trim_start().starts_with(['.', ':', '-', '–']);
        let stripped = libraries::without_series(title, label);
        let worded = stripped.starts_with(char::is_alphanumeric);
        (separated && worded && stripped != title).then_some((stripped, volume))
    })
}

fn named_volume(title: &str, names: &[String]) -> Option<(String, String, u16)> {
    names.iter().find_map(|name| {
        let (title, volume) = without_volume_prefix(title, name)?;
        Some((title, name.clone(), volume))
    })
}

fn adopt_series(entries: &mut [Entry], writers: &[String]) {
    let mut known: HashMap<&str, Vec<String>> = HashMap::new();
    for (entry, writer) in entries.iter().zip(writers) {
        let names = known.entry(writer).or_default();
        if !entry.series.is_empty() && !names.contains(&entry.series) {
            names.push(entry.series.clone());
        }
    }
    for (entry, writer) in entries.iter_mut().zip(writers) {
        let names = known.get(writer.as_str()).filter(|_| entry.series.is_empty());
        let found = names.and_then(|names| named_volume(&entry.title, names));
        let Some((title, series, volume)) = found.filter(|_| !writer.is_empty()) else {
            continue;
        };
        if entry.alternate.is_empty() {
            entry.alternate = std::mem::take(&mut entry.title);
        }
        (entry.title, entry.series, entry.series_position) = (title, series, volume);
    }
}

/// `Band 30` or `Part II`, which names no book.
fn is_part_label(title: &str) -> bool {
    let is_number = |word: &str| {
        word.bytes().all(|byte| byte.is_ascii_digit())
            || word.bytes().all(|byte| b"ivxlc".contains(&byte))
    };
    let words = tokenize(title);
    words.len() == 2 && PART_WORDS.contains(&words[0].as_str()) && is_number(&words[1])
}

fn is_volume_number(label: &str) -> bool {
    let Some((marker, number)) = label.rsplit_once(' ') else {
        return false;
    };
    let marker = marker.to_lowercase();
    let numeric = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
    numeric && VOLUME_WORDS.contains(&marker.rsplit(' ').next().unwrap_or_default())
}

fn is_noise(inner: &str) -> bool {
    let lowered = inner.trim().to_lowercase();
    let numbered = lowered.rsplit_once('#').is_some_and(|(name, number)| {
        !name.trim().is_empty() && number.parse::<u16>().is_ok()
    });
    let counted = lowered.contains(' ') && is_volume_number(&lowered);
    let is_edition = |word: &str| {
        EDITION_WORDS.contains(&word)
            || EDITION_ENDINGS.iter().any(|ending| word.ends_with(ending))
    };
    let nested = lowered.find(['(', '[']).map(|start| &lowered[start + 1..]);
    lowered.split(' ').any(is_edition)
        || nested.is_some_and(|inner| is_noise(inner.trim_end_matches([')', ']'])))
        || SERIES_ENDINGS.iter().any(|ending| lowered.ends_with(ending))
        || lowered.ends_with(" text")
        || lowered.ends_with(" ed.")
        || NOISE_WORDS.contains(&lowered.as_str())
        || numbered
        || counted
}

/// Where the bracket `text` starts with is closed, past the pairs inside it.
fn closing(text: &str) -> Option<usize> {
    let (opener, closer) = if text.starts_with('(') { ('(', ')') } else { ('[', ']') };
    let mut depth = 0;
    let at = text.char_indices().find(|&(_, letter)| {
        depth += i32::from(letter == opener) - i32::from(letter == closer);
        depth == 0
    });
    at.map(|(index, _)| index)
}

static PRICE_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[\s-]*\(euros? ?\d+[.,]\d+\)$").expect("price pattern")
});

fn without_noise(title: &str) -> String {
    let title = PRICE_TAIL.replace(title, "");
    let mut kept = String::with_capacity(title.len());
    let mut rest = title.as_ref();
    while let Some(start) = rest.find(['(', '[']) {
        let end = closing(&rest[start..]).map(|end| start + end);
        kept.push_str(&rest[..start]);
        let Some(end) = end else {
            rest = &rest[start + 1..];
            continue;
        };
        if !is_noise(&rest[start + 1..end]) {
            kept.push_str(&rest[start..=end]);
        }
        rest = &rest[end + 1..];
    }
    kept + rest
}

/// `Soil and Water, Third Edition` → `Soil and Water`.
fn without_edition_tail(title: &str) -> &str {
    let (head, last) = title.rsplit_once(' ').unwrap_or_default();
    let last = last.trim_end_matches('.').to_lowercase();
    if !["edition", "ed", "edn"].contains(&last.as_str()) {
        return title;
    }
    let is_count = |word: &str| {
        let ordinal =
            ["st", "nd", "rd", "th"].iter().find_map(|end| word.strip_suffix(end));
        ordinal.is_some_and(|number| number.parse::<u16>().is_ok())
            || EDITION_COUNTS.contains(&word)
    };
    let mut head = head;
    let mut counted = false;
    while let Some((rest, word)) = head.rsplit_once(' ') {
        let word = word.to_lowercase();
        if !is_count(&word) && !EDITION_REMARKS.contains(&word.as_str()) {
            break;
        }
        counted |= is_count(&word);
        head = rest;
    }
    let name = head.trim_end_matches([' ', ',', ':', ';', '-', '–', '.']);
    let before = name.rsplit(' ').next().unwrap_or_default().to_lowercase();
    let is_phrase =
        ENGLISH_SMALL_WORDS.contains(&before.as_str()) || before.ends_with("'s");
    let is_apart = name.len() < head.len() && last == "edition";
    let is_remark = is_apart || counted && !is_phrase;
    if is_remark && name.contains(char::is_alphabetic) { name } else { title }
}

/// `[Letters from the coast]` → `Letters from the coast`.
fn without_outer_brackets(title: &str) -> &str {
    let inner = title.strip_prefix('[').and_then(|title| title.strip_suffix(']'));
    inner.filter(|inner| !inner.contains(['[', ']'])).unwrap_or(title)
}

fn without_volume_tail(title: &str) -> &str {
    let numbered = title.rsplit_once(" #");
    let numbered = numbered.filter(|(_, number)| number.parse::<u16>().is_ok());
    if let Some((head, _)) = numbered {
        return head;
    }
    match title.rsplit_once(", ") {
        Some((head, tail)) if is_volume_number(&tail.to_lowercase()) => head,
        _ => title,
    }
}

fn without_responsibility(title: &str) -> &str {
    let outside = |(at, _): &(usize, &str)| {
        let before = &title[..*at];
        before.matches(['(', '[']).count() == before.matches([')', ']']).count()
    };
    let responsibility = |(at, _): &(usize, &str)| {
        let tail = &title[at + 3..];
        tail.contains(';') || tail.starts_with(char::is_lowercase)
    };
    let mut slashes = title.match_indices(" / ").filter(outside);
    let cut = slashes.find(responsibility);
    let head = cut.map_or(title, |(at, _)| &title[..at]);
    if head.is_empty() { title } else { head }
}

const CREDIT_PHRASES: [&str; 16] = [
    "ed. by ",
    "ed. and tr. by ",
    "ed. and transl. by ",
    "rev. by ",
    "transl. by ",
    "tr. by ",
    "trans. by ",
    "translated by ",
    "illustrated by ",
    "written by ",
    "edited by ",
    "retold by ",
    "adapted by ",
    "narrated by ",
    "read by ",
    "characters created by ",
];
const FORMAT_WORDS: [&str; 27] = [
    "abridged",
    "audio",
    "audiobook",
    "audiobooks",
    "blanda",
    "bolsillo",
    "cassette",
    "cassettes",
    "cd",
    "cds",
    "compact",
    "disc",
    "discs",
    "dura",
    "ebook",
    "gebunden",
    "hardcover",
    "hörbuch",
    "kindle",
    "large",
    "mp3",
    "paperback",
    "poche",
    "print",
    "tapa",
    "taschenbuch",
    "unabridged",
];

/// `Harbour. Tr. by Aro Vale` and `Harbour. by Mara Vell` → `Harbour`.
fn without_credit(title: &str) -> &str {
    let cut = title.match_indices(['.', ',', ';']).find(|&(at, _)| {
        let Some(tail) = title[at + 1..].strip_prefix(' ') else {
            return false;
        };
        if tail.contains(|letter: char| letter.is_ascii_digit()) {
            return false;
        }
        let lowered = tail.to_lowercase();
        let is_written = tail.strip_prefix("by ").is_some_and(|name| {
            title[at..].starts_with('.') && name.starts_with(char::is_uppercase)
        });
        is_written || CREDIT_PHRASES.iter().any(|phrase| lowered.starts_with(phrase))
    });
    cut.filter(|&(at, _)| at > 0).map_or(title, |(at, _)| &title[..at])
}

/// `Harbour. 2 Audio Cassettes` and `Harbour - Bolsillo` → `Harbour`.
fn without_format_tail(title: &str) -> &str {
    let is_number = |word: &&str| word.bytes().all(|byte| byte.is_ascii_digit());
    let heads = [". ", " - ", " – "].iter().filter_map(|separator| {
        let (head, tail) = title.rsplit_once(separator)?;
        let tail = tail.trim_end_matches('.').to_lowercase();
        let mut words = tail.split(' ').skip_while(is_number).peekable();
        let is_format =
            words.peek().is_some() && words.all(|word| FORMAT_WORDS.contains(&word));
        let is_cut_short =
            ["inkl", "incl"].iter().any(|word| head.to_lowercase().ends_with(word));
        (is_format && !is_cut_short && !head.is_empty()).then_some(head)
    });
    heads.min_by_key(|head| head.len()).unwrap_or(title)
}

/// `Quiet Harbour Tales (Quiet Harbour (8x8))` → `Quiet Harbour Tales`.
fn without_repeated_tail(title: &str) -> &str {
    let Some((head, tail)) = title.split_once(" (") else {
        return title;
    };
    let name = title_key(tail.split(['(', ')']).next().unwrap_or_default(), &[]);
    let is_known = name.contains(' ') && title_key(head, &[]).contains(&name);
    if is_known && tail.ends_with(')') { head.trim_end() } else { title }
}

pub fn without_series_prefix<'a>(title: &'a str, series: &str) -> &'a str {
    let head = title.get(..series.len()).unwrap_or_default();
    if series.is_empty() || head.to_lowercase() != series.to_lowercase() {
        return title;
    }
    let rest = &title[head.len()..];
    let remainder = [" - ", " – ", " : ", ": ", ". "]
        .iter()
        .find_map(|separator| rest.strip_prefix(separator))
        .unwrap_or_default()
        .trim_start_matches(['-', '–', ' ']);
    let is_title = remainder.starts_with(char::is_alphabetic) && !is_labelled(remainder);
    if is_title { remainder } else { title }
}

/// `Band 3: Analysis`, `The Deluxe Edition, Vol. 1`, `a novel in cartoons` or `re 4`.
fn is_labelled(title: &str) -> bool {
    let words = tokenize(title);
    let is_label = |word: &str| {
        PART_WORDS.contains(&word) || ["novel", "no", "books"].contains(&word)
    };
    let is_number = |word: &String| word.bytes().all(|byte| byte.is_ascii_digit());
    let labels = words.iter().enumerate().filter(|(_, word)| is_label(word));
    let mut followers = labels.map(|(at, _)| (at, words.get(at + 1)));
    words.iter().all(|word| word.is_ascii() && word.len() < 4)
        || title.to_lowercase().starts_with("a novel")
        || followers.any(|(at, next)| at == 0 || next.is_none_or(is_number))
}

fn without_series_tail<'a>(title: &'a str, series: &str) -> &'a str {
    let bracketed = title.strip_suffix(')').and_then(|head| head.rsplit_once(" ("));
    match bracketed {
        Some((head, inner))
            if !series.is_empty() && series_key(inner) == series_key(series) =>
        {
            head
        }
        _ => title,
    }
}

fn tail_series(title: &str) -> Option<(String, u16)> {
    let bracketed = title.strip_suffix(')').and_then(|head| head.rsplit_once(" ("));
    let inner = bracketed.map_or(title, |(_, inner)| inner);
    let (name, number) = match inner.rsplit_once(" #") {
        Some(numbered) => numbered,
        None if is_volume_number(&inner.to_lowercase()) => {
            let (labelled, number) = inner.rsplit_once(' ')?;
            (labelled.rsplit_once(' ')?.0, number)
        }
        None => return None,
    };
    let number: u16 =
        number.parse().ok().filter(|&number| (1..=MAX_VOLUMES).contains(&number))?;
    let name = name.trim_end_matches(',').trim();
    (name.len() >= 4).then(|| (name.to_string(), number))
}

fn listed_series(alternate: &str, title: &str) -> Option<(String, u16)> {
    let listed = alternate.rsplit(';').next()?.trim();
    let (name, rest) = listed.split_once(". ")?;
    let (name, number) = name.rsplit_once(' ')?;
    let number: u16 =
        number.parse().ok().filter(|&number| (1..=MAX_VOLUMES).contains(&number))?;
    let named = name.trim().len() >= 4 && title_key(rest, &[]) == title_key(title, &[]);
    named.then(|| (name.trim().to_string(), number))
}

fn tidy_title(title: &str) -> String {
    let mut title = without_accession_number(&libraries::without_advertising(
        &libraries::sanitized(title),
    ));
    for tag in EDITION_TAGS {
        if let Some(start) = title.to_ascii_lowercase().find(tag) {
            title.replace_range(start..start + tag.len(), "");
        }
    }
    let title = title.trim_start_matches([':', '=', ';', ' ']);
    let title = without_outer_brackets(title.trim());
    let title = without_credit(without_responsibility(title));
    let title = without_noise(without_repeated_tail(without_format_tail(title)));
    let title = match title.rsplit_once(" - ") {
        Some((head, tail)) if tail.to_lowercase().ends_with("edition") => {
            head.to_string()
        }
        _ => title,
    };
    let title = without_edition_tail(without_volume_tail(title.trim()));
    let title = title.trim_end_matches([' ', ';', '/', ':', '=', ',', '-', '–']);
    let title = title.trim();
    let title = match title.rsplit_once(". ") {
        Some((head, tail)) if libraries::is_genre(tail.trim_end_matches('.')) => head,
        _ => title,
    };
    let last = title.rsplit(' ').next().unwrap_or_default();
    let word = last.strip_suffix('.').unwrap_or_default();
    let abbreviated = ABBREVIATIONS.contains(&word.to_lowercase().as_str());
    let worded = word.chars().count() > 2 && word.chars().any(char::is_lowercase);
    let dotted = worded && !abbreviated && word.chars().all(char::is_alphabetic);
    title.strip_suffix('.').filter(|_| dotted).unwrap_or(title).to_string()
}

/// `Marcher Sur Elle` → `Marcher sur elle`, for titles with every word capitalized.
fn with_small_words(title: &str, code: &str) -> String {
    let small = SMALL_WORDS.iter().find(|(known, _)| *known == code);
    let is_capitalized = |word: &str| {
        let shouted = word.chars().filter(|letter| letter.is_uppercase()).count();
        !word.starts_with(char::is_lowercase) && shouted < SHOUTED_LETTERS
    };
    let words: Vec<&str> = title.split(' ').collect();
    let Some((_, small)) =
        small.filter(|_| words.iter().all(|word| is_capitalized(word)))
    else {
        return title.to_string();
    };
    let mut starts = true;
    let written = words.into_iter().map(|word| {
        let lowered = word.to_lowercase();
        let is_small = !starts && small.split_whitespace().any(|known| known == lowered);
        starts = word.ends_with([':', '.', '!', '?', '-', '–', '/', ';']);
        if is_small { lowered } else { word.to_string() }
    });
    written.collect::<Vec<_>>().join(" ")
}

fn is_shouted(title: &str) -> bool {
    let mut letters = title.chars().filter(|character| character.is_alphabetic());
    title.split_whitespace().count() >= 2 && letters.all(char::is_uppercase)
}

fn is_roman_number(word: &str) -> bool {
    word.len() > 1 && word.chars().all(|letter| "IVXLC".contains(letter))
}

pub fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// A shouted title in the case its language writes titles in. English and German ones get
/// capitals on all but small words, as nouns cannot be told there.
fn recased(title: &str, code: &str) -> String {
    let language = SOURCE_LANGUAGES.iter().position(|&known| known == code);
    let has_capitals = ["en", "de"].contains(&code);
    let is_small = |word: &str| match code {
        "en" => ENGLISH_SMALL_WORDS.contains(&word),
        _ => language.is_some_and(|at| stop_word_languages(word) >> at & 1 == 1),
    };
    let mut starts = true;
    let words = title.split(' ').map(|word| {
        let lowered = word.to_lowercase();
        let is_first =
            std::mem::replace(&mut starts, word.ends_with([':', '.', '!', '?', '-']));
        if is_roman_number(word) {
            return word.to_string();
        }
        match is_first || has_capitals && !is_small(&lowered) {
            true => capitalized(&lowered),
            false => lowered,
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

/// `art de la guerre` → `Art de la guerre`; `iPhone` and `ha-Derekh` stay.
fn with_first_capital(title: &str, code: &str) -> String {
    let first = title.split(' ').next().unwrap_or_default();
    let is_plain = first.chars().skip(1).all(char::is_lowercase);
    let is_word = first.chars().nth(1).is_some() && is_plain;
    let has_case = !["he", "ar", "ja", "ko", "zh"].contains(&code);
    if is_word && has_case { capitalized(title) } else { title.to_string() }
}

/// The title without its number, for `<series> <number>`.
fn series_title(entry: &Entry) -> Option<String> {
    let title = entry.title.strip_suffix(&format!(" {}", entry.series_position))?;
    (title_key(title, &[]) == title_key(&entry.series, &[])).then(|| title.to_string())
}

/// `One Harbour, Vol. 3: Tides` → `one harbour` and 3. Without a label the number ends the
/// title.
fn titled_volume(title: &str) -> Option<(String, u16)> {
    let words = tokenize(title);
    let number = |word: &String| {
        word.parse().ok().filter(|number| (1..=MAX_TITLED_VOLUME).contains(number))
    };
    let labelled = words.windows(2).enumerate().skip(1).find_map(|(at, pair)| {
        let is_label = PART_WORDS.contains(&pair[0].as_str());
        Some((at, number(&pair[1]).filter(|_| is_label)?))
    });
    let last = words.len().checked_sub(1).filter(|&last| last > 0)?;
    let (end, volume) = labelled.or_else(|| Some((last, number(&words[last])?)))?;
    Some((series_family(&words[..end].join(" ")), volume))
}

/// The series most of whose books are by one author, by that author and series family.
fn stated_series(
    entries: &[Entry],
    books: &[Book],
) -> HashMap<u32, BTreeMap<String, String>> {
    let mut families: BTreeMap<String, Vec<(u32, &str)>> = BTreeMap::new();
    for entry in entries.iter().filter(|entry| !entry.series.is_empty()) {
        if let Some(&author) = books[entry.book].authors.first() {
            let members = families.entry(series_family(&entry.series)).or_default();
            members.push((author, &entry.series));
        }
    }
    let mut stated: HashMap<u32, BTreeMap<String, String>> = HashMap::new();
    for (family, mut members) in families {
        members.sort_unstable();
        let theirs = members.chunk_by(|a, b| a.0 == b.0).max_by_key(|same| same.len());
        let Some(theirs) = theirs.filter(|same| same.len() * 2 > members.len()) else {
            continue;
        };
        let (author, name) = theirs[0];
        stated.entry(author).or_default().insert(family, name.to_string());
    }
    stated
}

/// Gives a book the series and number its title states, when the author has that series
/// and no other book has the number. The title may name it last, like `Tides: One Harbour
/// 3`.
pub fn number_titled_volumes(entries: &mut [Entry], books: &[Book]) {
    let known = stated_series(entries, books);
    let names_last = |stated: &str, family: &str| {
        let rest = stated.strip_suffix(family);
        rest.is_some_and(|rest| rest.is_empty() || rest.ends_with(' '))
    };
    let mut taken: HashSet<(u32, String, u16)> = HashSet::new();
    for entry in entries.iter_mut().filter(|entry| !entry.series.is_empty()) {
        let family = series_family(&entry.series);
        let titled = titled_volume(&entry.title);
        if let Some((_, volume)) =
            titled.filter(|(stated, _)| names_last(stated, &family))
        {
            entry.series_position = volume;
        }
        if let Some(&author) = books[entry.book].authors.first() {
            taken.insert((author, family, entry.series_position));
        }
    }
    for entry in entries.iter_mut().filter(|entry| entry.series.is_empty()) {
        let Some(&author) = books[entry.book].authors.first() else { continue };
        let Some(names) = known.get(&author) else { continue };
        let Some((stated, volume)) = titled_volume(&entry.title) else { continue };
        let found = names.iter().filter(|(family, _)| names_last(&stated, family));
        let Some((family, name)) = found.max_by_key(|(family, _)| family.len()) else {
            continue;
        };
        if taken.insert((author, family.clone(), volume)) {
            (entry.series, entry.series_position) = (name.clone(), volume);
        }
    }
}

/// Numbers the volumes of a series that all have its name as their title. Where most
/// volumes have titles of their own, one named like the series needs no number, nor do
/// copies of one volume. Library records number a title like its series themselves.
pub fn number_volumes(entries: &mut [Entry], books: &[Book]) {
    let key = |entry: &Entry| {
        let author = books[entry.book].authors.first().copied();
        (title_key(&entry.title, &[]), series_key(&entry.series), author)
    };
    let mut volumes: HashMap<_, HashSet<u16>> = HashMap::new();
    for entry in entries.iter() {
        volumes.entry(key(entry)).or_default().insert(entry.series_position);
    }
    let series = |entry: &Entry| {
        (series_family(&entry.series), books[entry.book].authors.first().copied())
    };
    let mut members: HashMap<_, HashSet<u16>> = HashMap::new();
    for entry in entries.iter().filter(|entry| entry.series_position > 0) {
        members.entry(series(entry)).or_default().insert(entry.series_position);
    }
    let mut unnamed: HashMap<_, HashSet<u16>> = HashMap::new();
    for entry in entries.iter().filter(|entry| series_title(entry).is_some()) {
        unnamed.entry(series(entry)).or_default().insert(entry.series_position);
    }
    for entry in entries {
        let positions = &volumes[&key(entry)];
        let size = members.get(&series(entry)).map_or(0, HashSet::len);
        let is_usual = positions.len() * 2 > size;
        let numbered = unnamed.get(&series(entry)).map_or(0, HashSet::len);
        let is_named = size > 1 && numbered * 2 <= size;
        if let Some(title) = series_title(entry).filter(|_| is_named) {
            entry.title = title;
            continue;
        }
        if positions.len() > 1 && is_usual && !positions.contains(&0) {
            entry.title = format!("{} {}", entry.title, entry.series_position);
        }
    }
}

fn without_accession_number(title: &str) -> String {
    let Some((number, rest)) = title.split_once(' ') else {
        return title.to_string();
    };
    let numbered = number.len() == 5 && number.bytes().all(|byte| byte.is_ascii_digit());
    let mut letters = rest.chars();
    match letters.next() {
        Some(first) if numbered && first.is_lowercase() => {
            first.to_uppercase().chain(letters).collect()
        }
        _ => title.to_string(),
    }
}

fn award(earned: bool, points: i32) -> i32 {
    if earned { points } else { 0 }
}

fn banded<T: PartialOrd>(value: T, points: &[(T, i32)]) -> i32 {
    points.iter().find(|(start, _)| value >= *start).map_or(0, |(_, points)| *points)
}

type RankedCover = (i32, u16, u32);

fn curated_points(book: &Book, cover: u32, edition_year: u16) -> i32 {
    let year = if edition_year > 0 { edition_year } else { book.year };
    if year < MODERN_EDITION {
        return 0;
    }
    match book.covers.iter().position(|&curated| curated == cover) {
        Some(0) => COVER_CURATED_POINTS,
        Some(_) => COVER_LISTED_POINTS,
        None => 0,
    }
}

#[derive(Default)]
pub struct Entry {
    pub book: usize,
    pub title: String,
    pub cover: u32,
    pub alternate: String,
    pub series: String,
    pub series_position: u16,
    pub score: f32,
    pub local_title: bool,
    pub votes: usize,
}

fn family_hash(name: &str) -> u64 {
    libraries::hash(&[series_family(name).as_bytes()])
}

struct Resolver<'a> {
    titles: &'a Titles,
    language: usize,
    /// How many books of an author state a series.
    series_reach: HashMap<(u32, u64), u32>,
    /// Series of several books, most of them by one author, unlike those of publishers.
    author_series: HashSet<u64>,
}

impl<'a> Resolver<'a> {
    fn new(books: &[Book], titles: &'a Titles, language: usize) -> Resolver<'a> {
        let mut series_reach: HashMap<(u32, u64), u32> = HashMap::new();
        for book in books.iter().filter(|book| !book.authors.is_empty()) {
            let local = titles.of(book.work).iter();
            let local = local.filter(|record| usize::from(record.language) == language);
            let names = local.map(|record| titles.series(record));
            let names = names.filter(|name| !name.is_empty());
            let further = titles.further_series(book.work).iter();
            let further = further.filter(|(at, ..)| usize::from(*at) == language);
            let names = names.chain(further.map(|(_, name, _)| name.as_str()));
            let families: HashSet<u64> = names.map(family_hash).collect();
            for family in families {
                *series_reach.entry((book.authors[0], family)).or_default() += 1;
            }
        }
        let mut books_of: HashMap<u64, (u32, u32)> = HashMap::new();
        for (&(_, family), &books) in &series_reach {
            let (most, all) = books_of.entry(family).or_default();
            (*most, *all) = (books.max(*most), *all + books);
        }
        let is_own = |(most, all): (u32, u32)| most > 1 && most * 2 > all;
        let own = books_of.into_iter().filter(|&(_, books)| is_own(books));
        let author_series = own.map(|(family, _)| family).collect();
        Resolver { titles, language, series_reach, author_series }
    }

    fn title(&self, record: &TitleRecord) -> &'a str {
        self.titles.title(record)
    }

    fn is_local(&self, record: &TitleRecord) -> bool {
        record.language as usize == self.language
            && !is_foreign_title(self.title(record), self.language)
    }

    fn spelling(&self, record: &TitleRecord, series: &str) -> &'a str {
        let title = self.title(record);
        let subtitle = self.titles.subtitle(record);
        let named = subtitle.starts_with(char::is_uppercase) && !is_part_label(subtitle);
        let is_label =
            || is_series_label(title, series) || series_key(title) == series_key(series);
        if named && is_label() { subtitle } else { title }
    }

    fn unshouted(&self, title: String, records: &[&TitleRecord], code: &str) -> String {
        let is_word = !title.contains(' ')
            && title.chars().count() > 1
            && title.chars().all(char::is_uppercase);
        if !is_word && !is_shouted(&title) {
            return title;
        }
        let key = title_key(&title, &[]);
        let cased = records
            .iter()
            .map(|record| tidy_title(self.title(record)))
            .filter(|spelling| spelling.chars().any(char::is_lowercase))
            .find(|spelling| title_key(spelling, &[]) == key);
        match cased {
            Some(spelling) => spelling,
            None if is_word => title,
            None => recased(&title, code),
        }
    }

    /// The title most editions have, or the one of the work, with the accents that a share
    /// of its editions give it.
    fn choose_title(
        &self,
        work_title: &str,
        series: &str,
        records: &[&TitleRecord],
    ) -> (String, String) {
        let mut ballots: Vec<(String, &str, u16)> = records
            .iter()
            .map(|record| self.spelling(record, series))
            .map(|title| title.split(" ; ").next().unwrap_or(title))
            .filter(|title| is_native_script(title, self.language))
            .filter(|title| {
                LANGUAGES[self.language] != "ko" || !is_romanised_korean(title)
            })
            .map(|title| (title_key(title, &[]), title, 0))
            .filter(|ballot| !ballot.0.is_empty())
            .collect();
        let native =
            |ballot: &(String, &str, u16)| is_own_script(ballot.1, self.language);
        if ballots.iter().any(native) {
            ballots.retain(native);
        }
        let contents = split_contents(work_title).1.split('/');
        let contents: Vec<String> = contents.map(|part| title_key(part, &[])).collect();
        ballots.retain(|ballot| ballot.1.contains('/') || !contents.contains(&ballot.0));
        let label = title_key(series, &[]);
        if !series.is_empty() {
            let is_named = |ballot: &&Ballot| ballot.0 != label;
            let named: Vec<Ballot> = ballots.iter().filter(is_named).cloned().collect();
            let unnamed = ballots.len() - named.len();
            let most = tally(named.clone(), |_| 0).map_or(0, |vote| vote.count);
            if most > 0 && most * NAMED_SHARE >= unnamed {
                ballots = named;
            }
        }
        let own_key = title_key(work_title, &[]);
        let own = ballots.iter().filter(|ballot| ballot.0 == own_key).count();
        let accented = libraries::most_common(
            ballots
                .iter()
                .filter(|ballot| ballot.0 == own_key && !is_shouted(ballot.1))
                .filter(|ballot| accents(ballot.1) > accents(work_title))
                .map(|ballot| ballot.1),
        );
        let is_shared = |spelling: &&str| {
            let same = ballots.iter().filter(|ballot| ballot.1 == *spelling).count();
            same * ACCENT_SHARE >= own
        };
        let own_title = accented.filter(is_shared).unwrap_or(work_title);
        let keep = (own_title.to_string(), String::new());
        let Some(best) = tally(ballots, |_| 0) else {
            return keep;
        };
        let retitle = (best.spelling.to_string(), work_title.to_string());
        if best.key == own_key {
            return keep;
        }
        let foreign = |title: &str| {
            is_foreign_title(title, self.language)
                || lacks_own_script(title, self.language)
        };
        if foreign(best.spelling) && !work_title.is_empty() && !foreign(work_title) {
            return keep;
        }
        if own == 0 || own_key.is_empty() || !is_native_script(work_title, self.language)
        {
            return retitle;
        }
        let common = best.count >= 2 && best.count > own * 2;
        if own_key.contains(&best.key) {
            return if common { retitle } else { keep };
        }
        if best.key.contains(&own_key) {
            return keep;
        }
        match (common, best.count >= 2) {
            (true, _) => retitle,
            (false, true) => (work_title.to_string(), best.spelling.to_string()),
            _ => keep,
        }
    }

    fn reach(&self, author: u32, family: &str) -> u32 {
        let known = (author, libraries::hash(&[family.as_bytes()]));
        self.series_reach.get(&known).copied().unwrap_or(0)
    }

    fn choose_series(&self, author: u32, records: &[&TitleRecord]) -> (String, u16) {
        let first =
            records.iter().map(|record| (self.titles.series(record), record.position));
        let is_read =
            |language: u8| records.iter().any(|record| record.language == language);
        let work = records.first().map_or(0, |record| record.work);
        let further = self.titles.further_series(work).iter();
        let further = further.filter(|(language, ..)| is_read(*language));
        let further = further.map(|(_, name, position)| (name.as_str(), *position));
        let is_own = |name| self.author_series.contains(&family_hash(name));
        let own: Vec<_> =
            first.clone().chain(further).filter(|(name, _)| is_own(name)).collect();
        let stated = if own.is_empty() { first.collect() } else { own };
        let ballots = stated
            .into_iter()
            .filter(|(name, _)| !name.is_empty())
            .map(|(name, position)| (series_family(name), name, position))
            .collect();
        tally(ballots, |family| self.reach(author, family))
            .filter(|vote| vote.count * SERIES_SHARE >= records.len())
            .map_or((String::new(), 0), |vote| (vote.spelling.to_string(), vote.position))
    }

    fn cover_score(&self, record: &TitleRecord, title: &str, book: &Book) -> i32 {
        let matching = title_key(self.title(record), &[]) == title;
        banded(record.readers, &COVER_READER_POINTS)
            + award(matching, COVER_TITLE_POINTS)
            + banded(record.year, &COVER_EDITION_POINTS)
            + banded(self.titles.publisher_editions(record), &COVER_REACH_POINTS)
            + curated_points(book, record.cover, record.year)
            - award(record.special, COVER_SPECIAL_PENALTY)
            - award(record.scanned, COVER_SCAN_PENALTY)
    }

    fn best_cover(
        &self,
        records: &[&TitleRecord],
        title: &str,
        language: usize,
        book: &Book,
    ) -> Option<RankedCover> {
        let usable = records
            .iter()
            .filter(|record| record.cover > 0)
            .filter(|record| record.language as usize == language)
            .filter(|record| is_native_script(self.title(record), language))
            .filter(|record| !is_foreign_title(self.title(record), language));
        usable
            .map(|record| {
                (self.cover_score(record, title, book), record.year, record.cover)
            })
            .max()
    }

    fn unclaimed_cover(
        &self,
        records: &[&TitleRecord],
        book: &Book,
    ) -> Option<RankedCover> {
        let usable = book.covers.iter().filter(|&&cover| {
            let held = records.iter().any(|record| record.cover == cover);
            cover > 0 && !held && !self.titles.is_claimed_cover(cover)
        });
        usable.map(|&cover| (curated_points(book, cover, 0), 0, cover)).max()
    }

    fn resolve(&self, index: usize, book: &Book) -> Entry {
        let is_bundle = is_bad_title(&book.title);
        let readers = if is_bundle { book.signal.readers() } else { 0 };
        let records: Vec<&TitleRecord> = self
            .titles
            .of(book.work)
            .iter()
            .filter(|record| !is_unlisted_title(self.title(record), readers))
            .collect();
        let local: Vec<&TitleRecord> =
            records.iter().copied().filter(|record| self.is_local(record)).collect();
        let author = book.authors.first().copied().unwrap_or(0);
        let (series, series_position) = self.choose_series(author, &local);
        let (franchise, franchise_position) = self.choose_series(author, &records);
        let voters = if local.is_empty() { &records } else { &local };
        let (mut title, mut alternate) = self.choose_title(&book.title, "", voters);
        let is_later_volume = franchise_position > 1
            && series_key(&title) == series_key(&franchise)
            && self.reach(author, &series_family(&franchise)) > 1;
        if is_later_volume || is_series_label(&title, &franchise) {
            (title, alternate) = self.choose_title(&book.title, &franchise, voters);
        }
        let stripped = without_volume_prefix(&title, &series);
        let title = stripped.map_or(title, |(title, _)| title);
        let title = without_series_prefix(&title, &series).to_string();
        let raw = libraries::sanitized(&title);
        let tail = tail_series(&raw);
        let tidied = tidy_title(&title);
        let bare =
            |(name, _): &(String, u16)| title_key(name, &[]) == title_key(&tidied, &[]);
        let title = if tail.as_ref().is_some_and(bare) && !raw.ends_with(')') {
            raw
        } else {
            tidied
        };
        alternate = tidy_title(&alternate);
        let mut series = series;
        let mut series_position = series_position;
        if let Some(found) = tail.filter(|_| series.is_empty()) {
            (series, series_position) = found;
        }
        if series.is_empty() {
            let listed = listed_series(&alternate, &title);
            if let Some((name, position)) = listed {
                (series, series_position) = (name, position);
                alternate.clear();
            }
        }
        let words = |text: &str| format!(" {text} ");
        let named =
            words(&title_key(&title, &[])).contains(&words(&series_key(&franchise)));
        if series.is_empty() && !franchise.is_empty() && named {
            (series, series_position) = (franchise, franchise_position);
        }
        let mut title = without_series_tail(&title, &series).to_string();
        if !series.is_empty() && is_part_label(&title) {
            title.clone_from(&series);
        }
        let bare = |candidate: &str| series_key(candidate) == series_key(&series);
        if !series.is_empty() && bare(&title) {
            let serial = |record: &&&TitleRecord| bare(self.titles.series(record));
            let titles =
                voters.iter().filter(serial).map(|record| tidy_title(self.title(record)));
            let (unnamed, named): (Vec<String>, Vec<String>) = titles
                .filter(|candidate| !candidate.is_empty() && !is_part_label(candidate))
                .partition(|candidate| bare(candidate));
            let best = libraries::most_common(named.iter().cloned());
            let votes = named.iter().filter(|name| Some(*name) == best.as_ref()).count();
            let best = best.filter(|_| votes * NAMED_SHARE >= unnamed.len());
            if let Some(best) = best {
                alternate = std::mem::replace(&mut title, best);
            }
        }
        if !series.is_empty() && series_key(&alternate) == series_key(&series) {
            alternate.clear();
        }
        let key = title_key(&title, &[]);
        if title_key(&alternate, &[]) == key
            || alternate.to_lowercase() == title.to_lowercase()
        {
            alternate.clear();
        }
        let is_vote = |record: &&&TitleRecord| title_key(self.title(record), &[]) == key;
        let votes = local.iter().filter(is_vote).count();
        let unnamed = !key.contains(&series_key(&series));
        let touched =
            book.library_cover.is_some_and(|cover| cover.language == self.language);
        if touched && alternate.is_empty() && series_position > 0 && unnamed {
            alternate = format!("{series} {series_position}. {title}");
        }
        let unclaimed = self.unclaimed_cover(&records, book);
        let english = self.best_cover(&records, &key, 0, book).max(unclaimed);
        let native = match self.language {
            0 => english,
            language => self.best_cover(&records, &key, language, book),
        };
        let weak = native.is_some_and(|(_, year, _)| (1..MODERN_EDITION).contains(&year));
        let preferred = if weak { native.max(english) } else { native };
        let fallback = book.covers.iter().copied().find(|&cover| cover > 0);
        let cover = preferred.or(english).map(|(_, _, cover)| cover).or(fallback);
        let code = LANGUAGES[self.language];
        let title = self.unshouted(title, &records, code);
        let title = with_first_capital(&with_small_words(&title, code), code);
        let (title, alternate) = match indic_script(&title, code) {
            Some(script) if alternate.is_empty() => (script, title),
            Some(script) => (script, alternate),
            None => (title, alternate),
        };
        Entry {
            book: index,
            cover: cover.unwrap_or(0),
            title,
            alternate,
            series,
            series_position,
            score: book.scores.of(self.language),
            local_title: !local.is_empty(),
            votes,
        }
    }
}

/// `Orwell` beside `George Orwell` on one title: the only full name there is meant.
fn written_out_writers(
    entries: &[Entry],
    writers: &[String],
    is_bare: impl Fn(&Entry) -> bool,
) -> HashMap<usize, String> {
    let key = |entry: &Entry, writer: &str| {
        let surname = writer.split(' ').next().unwrap_or_default();
        (libraries::match_key(&entry.title), surname.to_string())
    };
    let (bare, full): (Vec<_>, Vec<_>) =
        entries.iter().zip(writers).partition(|(entry, _)| is_bare(entry));
    let mut known: HashMap<_, HashSet<&String>> =
        bare.iter().map(|(entry, writer)| (key(entry, writer), HashSet::new())).collect();
    for (entry, writer) in full {
        if let Some(names) = known.get_mut(&key(entry, writer)) {
            names.insert(writer);
        }
    }
    let written_out = bare.iter().filter_map(|(entry, writer)| {
        let names = &known[&key(entry, writer)];
        let name = names.iter().next().filter(|_| names.len() == 1)?;
        Some((entry.book, name.to_string()))
    });
    written_out.collect()
}

/// One of the books whose titles are the same up to the colon.
struct Volume {
    work: u32,
    position: u16,
    is_named_as_series: bool,
    tail: Tail,
    known_title: Option<Title>,
}

impl Volume {
    fn is_another_work(&self, other: &Volume) -> bool {
        are_two_works(self.known_title.as_ref(), other.known_title.as_ref())
    }

    fn is_twin_of(&self, other: &Volume, is_brand: bool) -> bool {
        let is_unnumbered = self.position == 0 || other.position == 0;
        let is_named = !self.is_named_as_series && !other.is_named_as_series;
        let is_one_volume = self.position == other.position || is_unnumbered && is_named;
        is_one_volume
            && self.tail.is_like(&other.tail, is_brand)
            && !self.is_another_work(other)
    }
}

/// Nothing tells a book without an author from another one of its title, like the hundreds
/// of `Cendrillon`, so it is only listed when no better known or credited book has it.
fn drop_nameless_copies(entries: &mut Vec<Entry>, books: &[Book]) {
    let is_nameless = |entry: &Entry| books[entry.book].authors.is_empty();
    let key = |entry: &Entry| (title_key(&entry.title, &[]), entry.series_position);
    let credited = entries.iter().filter(|entry| !is_nameless(entry));
    let mut taken: HashSet<(String, u16)> = credited.map(key).collect();
    entries.retain(|entry| !is_nameless(entry) || taken.insert(key(entry)));
}

/// The books of a language, and the ids of the copies dropped for one of them.
pub fn candidates(
    books: &[Book],
    titles: &Titles,
    authors: &Authors,
    language: usize,
) -> (Vec<Entry>, Vec<(u32, u32)>) {
    let resolver = Resolver::new(books, titles, language);
    let indexes: Vec<usize> = (0..books.len()).collect();
    let resolved = parallel::map(&indexes, |&index| {
        let book = &books[index];
        if !book.eligible.contains(language) {
            return None;
        }
        let entry = resolver.resolve(index, book);
        let is_untitled = entry.title.is_empty();
        let is_foreign = !has_own_script(language) && !is_mostly_latin(&entry.title);
        let is_unlisted = is_unlisted_title(&entry.title, book.signal.readers());
        if is_untitled || is_foreign || is_unlisted {
            return None;
        }
        entry.local_title.then_some(entry)
    });
    let mut entries: Vec<Entry> = resolved.into_iter().flatten().collect();
    let first_author = |entry: &Entry| {
        let author = books[entry.book].authors.first().and_then(|&id| authors.get(id));
        author.map_or("", |author| author.name)
    };
    let writers: Vec<String> =
        entries.iter().map(|entry| libraries::writer_key(first_author(entry))).collect();
    adopt_series(&mut entries, &writers);
    let written_out = written_out_writers(&entries, &writers, |entry| {
        let name = first_author(entry);
        !name.is_empty() && name.chars().all(char::is_alphabetic)
    });
    entries.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.book.cmp(&b.book)));
    drop_nameless_copies(&mut entries, books);
    let known = parallel::map(&entries, |entry| {
        let book = &books[entry.book];
        let names: Vec<&str> = book
            .authors
            .iter()
            .filter_map(|&id| authors.get(id))
            .map(|author| author.name)
            .collect();
        let writer = written_out.get(&entry.book).cloned();
        let writer =
            writer.or_else(|| names.first().map(|name| libraries::writer_key(name)));
        // Books without an author are not the same for having the same title.
        let own = book.authors.first().unwrap_or(&book.work);
        let author = writer.clone().unwrap_or_else(|| own.to_string());
        let title = title_key(&entry.title, &names);
        let volume = Volume {
            work: book.work,
            position: entry.series_position,
            is_named_as_series: title == series_key(&entry.series),
            tail: Tail::of(&entry.title, &book.subtitle),
            known_title: known_title(book),
        };
        ((title, author), writer, volume)
    });
    let mut tails: HashMap<_, HashSet<&Tail>> = HashMap::new();
    for (key, _, volume) in known.iter().filter(|(.., volume)| !volume.tail.is_empty()) {
        tails.entry(key).or_default().insert(&volume.tail);
    }
    let touched = |entry: &Entry| {
        let cover = books[entry.book].library_cover;
        cover.is_some_and(|cover| cover.language == language)
    };
    let guarded = entries.iter().any(touched);
    let mut seen: HashMap<_, Vec<&Volume>> = HashMap::new();
    let mut matched: HashMap<(String, &String, u16), (bool, &Volume)> = HashMap::new();
    let mut aliases = Vec::new();
    let mut covers: HashMap<u32, u32> = HashMap::new();
    let mut known_entries = known.iter();
    entries.retain(|entry| {
        let Some((key, writer, volume)) = known_entries.next() else { return false };
        let is_brand = tails.get(key).is_some_and(|tails| tails.len() >= BRAND_TAILS);
        let volumes = seen.entry(key).or_default();
        let twin = volumes.iter().find(|other| volume.is_twin_of(other, is_brand));
        let twin = twin.map(|other| other.work);

        let title = libraries::match_key(&entry.title);
        let writer = writer.as_ref().filter(|writer| guarded && !writer.is_empty());
        let writer = writer.filter(|_| !title.is_empty());
        let repeated = writer.and_then(|writer| {
            let own = (touched(entry), volume);
            let first = matched.entry((title, writer, volume.position)).or_insert(own);
            let is_repeated = first.1.work != volume.work
                && (first.0 || own.0)
                && !volume.is_another_work(first.1);
            first.0 |= own.0;
            is_repeated.then_some(first.1.work)
        });

        let Some(kept) = twin.or(repeated) else {
            volumes.push(volume);
            return true;
        };
        aliases.push((volume.work, kept));
        if entry.cover > 0 {
            covers.entry(kept).or_insert(entry.cover);
        }
        false
    });
    for entry in entries.iter_mut().filter(|entry| entry.cover == 0) {
        entry.cover = covers.get(&books[entry.book].work).copied().unwrap_or(0);
    }
    let is_library = |entry: &Entry| !is_open_library(books[entry.book].work);
    let read = entries.iter().filter(|entry| {
        let book = &books[entry.book];
        !is_library(entry) && book.signal.readers() > 0
    });
    let reader_floor = read.map(|entry| entry.score).fold(f32::INFINITY, f32::min);
    let rank = |entry: &Entry| match is_library(entry) {
        true => entry.score.min(reader_floor),
        false => entry.score,
    };
    entries.sort_by(|a, b| {
        let by_rank = rank(b).total_cmp(&rank(a));
        by_rank.then(is_library(a).cmp(&is_library(b))).then(a.book.cmp(&b.book))
    });
    (entries, aliases)
}

fn spelling_key(book: &Book) -> Option<(String, u32)> {
    let author = *book.authors.first()?;
    let key = libraries::match_key(&book.title);
    let distinct = key.split(' ').count() >= MIN_SPELLING_WORDS;
    (is_open_library(book.work) && distinct).then_some((key, author))
}

/// Open Library keeps some books twice, like `Stolz und Vorurteil` beside `Stolz und
/// Vorurtheil`: works of one author, one title of several words in Open Library and
/// nearly one title in the language. The better known keeps the other as an alias.
pub fn merge_spellings(entries: &mut Vec<Entry>, books: &[Book]) -> Vec<(u32, u32)> {
    let mut first: HashMap<(String, u32), usize> = HashMap::new();
    let mut aliases = Vec::new();
    let mut dropped = vec![false; entries.len()];
    for (index, entry) in entries.iter().enumerate() {
        let Some(key) = spelling_key(&books[entry.book]) else {
            continue;
        };
        let kept = *first.entry(key).or_insert(index);
        let other = &entries[kept];
        let titles = [other, entry].map(|entry| libraries::spaceless_key(&entry.title));
        let edits = edit_distance(&titles[0], &titles[1], SPELLING_EDITS);
        if kept != index && edits <= SPELLING_EDITS {
            dropped[index] = true;
            aliases.push((books[entry.book].work, books[other.book].work));
        }
    }
    let mut index = 0;
    entries.retain(|_| {
        index += 1;
        !dropped[index - 1]
    });
    aliases
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_spelt_like_foreign_words_leave_english_titles_english() {
        let english = crate::language_index("en");
        assert!(!is_foreign_title("Al Capone Does My Shirts", english));
        assert!(is_foreign_title("Al Capone me lava la ropa", english));
        let polish = crate::language_index("pl");
        assert!(!is_foreign_title("My dzieci wojny", polish));
        assert!(!is_foreign_title("My děti ze stanice", crate::language_index("cs")));
    }

    #[test]
    fn bundles_are_listed_once_people_read_them() {
        for title in ["The New York Trilogy", "Harbour Tales (Books 1-3)"] {
            assert!(is_bad_title(title) && !is_unlisted_title(title, 5), "{title}");
        }
        assert!(is_unlisted_title("Coast Atlas 12 Copy Floor Display", 5));
    }

    #[test]
    fn english_titles_take_the_wikidata_label_of_their_catalogue() {
        let french = crate::language_index("fr");
        let polish = crate::language_index("pl");
        let english = crate::language_index("en");
        let localized =
            |title, label, language| localized_title(title, label, "", 2, language);
        assert_eq!(
            localized("The Hobbit", "Le Hobbit", french).as_deref(),
            Some("Le Hobbit")
        );
        assert_eq!(
            localized("The years", "Lata (powieść Virginii Woolf)", polish).as_deref(),
            Some("Lata")
        );
        assert_eq!(localized("The Danish Girl", "The Danish Girl", french), None);
        assert_eq!(localized("Le Hobbit", "Bilbo le Hobbit", french), None);
        assert_eq!(localized("The Hobbit", "Le Hobbit", english), None);
    }

    #[test]
    fn doubtful_titles_take_the_label() {
        let polish = crate::language_index("pl");
        let localized = |title, label, votes| {
            localized_title(title, label, "Lord of the Flies", votes, polish)
        };
        let label = "Władca much";
        for (title, votes) in [
            ("Wladca Much", 5),
            ("Władca much 74", 5),
            ("Lord of the Flies", 5),
            ("Dziedzictwo", 1),
        ] {
            assert_eq!(localized(title, label, votes).as_deref(), Some(label), "{title}");
        }
        assert_eq!(localized("Dziedzictwo", label, 2), None);
        assert_eq!(localized("Władca much. Powieść", label, 1), None);
        assert_eq!(localized("Dziedzictwo", "Lord of the Flies", 1), None);
    }

    #[test]
    fn romanised_titles_take_the_label_in_the_catalogues_script() {
        let code = |code: &str| crate::language_index(code);
        let localized =
            |title, label, language| localized_title(title, label, "", 2, language);
        let cases = [
            ("ha-Aḥim Ḳaramazov", "האחים קרמזוב", "he"),
            ("I ha-maṭmon", "אי המטמון", "he"),
            ("Hari Butor Wa Sajin Azkaban", "هاري بوتر وسجين أزكابان", "ar"),
            ("I farma ton zoon", "Η Φάρμα των Ζώων", "el"),
            ("Alisa v kraïni chudes", "Аліса у Дивокраї", "uk"),
            ("Khamlet", "Хамлет", "bg"),
            ("Garri Potter i filosofskii kamen'", "Гарри Поттер", "ru"),
            ("Animal Farm", "動物農場", "ja"),
            ("Tongmul nongjang", "동물 농장", "ko"),
            ("Jin yin dao", "金銀島", "zh"),
            ("Rica daida, puara daida", "रिच डैड पुअर डैड", "hi"),
            ("Macbeth", "మక్బెత్", "te"),
        ];
        for (title, label, language) in cases {
            assert_eq!(localized(title, label, code(language)).as_deref(), Some(label));
        }
        assert_eq!(localized("Остров сокровищ", "Остров Сокровищ", code("ru")), None);
        assert_eq!(localized("Гарри Поттер", "Harry Potter", code("ru")), None);
        assert_eq!(localized("Ostrvo s blagom", "Острво са благом", code("sr")), None);
    }

    #[test]
    fn titles_get_the_accents_a_share_of_their_editions_have() {
        let language = crate::language_index("tr");
        let chosen = |plain: usize| {
            let mut titles = Titles::default();
            for _ in 0..plain {
                titles.add((7, language as u8), "Cilgin Aksamlar", ("", 0), 1990);
            }
            assert!(!titles.lacks_accents(7, language, "Başka akşamlar"));
            titles.sort();
            assert!(titles.lacks_accents(7, language, "Çılgın akşamlar"));
            titles.add((7, language as u8), "Çılgın akşamlar", ("", 0), 1990);
            titles.sort();
            let resolver = Resolver::new(&[], &titles, language);
            let records: Vec<&TitleRecord> = titles.of(7).iter().collect();
            resolver.choose_title("Cilgin Aksamlar", "", &records).0
        };
        assert_eq!(chosen(1), "Çılgın akşamlar");
        assert_eq!(chosen(9), "Cilgin Aksamlar");
        assert_eq!(accents("Die Straße (Großdruck)"), accents("Die Straße"));
    }

    #[test]
    fn romanised_edition_titles_never_replace_one_in_the_catalogues_script() {
        let cases = [
            ("he", "האחים קרמזוב", "ha-Aḥim Ḳaramazov"),
            ("ru", "Братья Карамазовы", "Bratʹi︠a︡ Karamazovy"),
            ("ja", "カラマーゾフの兄弟", "Karamāzofu no kyōdai"),
        ];
        for (code, native, romanised) in cases {
            let language = crate::language_index(code);
            let mut titles = Titles::default();
            for year in [1956, 1971] {
                titles.add((7, language as u8), romanised, ("", 0), year);
            }
            titles.sort();
            let resolver = Resolver::new(&[], &titles, language);
            let records: Vec<&TitleRecord> = titles.of(7).iter().collect();
            let chosen = |title| resolver.choose_title(title, "", &records).0;
            assert_eq!(chosen(native), native);
            assert_eq!(chosen("Brothers Karamazov"), romanised);
        }
    }

    #[test]
    fn omnibus_editions_title_a_work_by_its_first_part() {
        let language = crate::language_index("ru");
        let mut titles = Titles::default();
        let omnibus = "Соляная дорога ; Дети соляной дороги";
        titles.add((7, language as u8), omnibus, ("", 0), 2004);
        titles.sort();
        let resolver = Resolver::new(&[], &titles, language);
        let records: Vec<&TitleRecord> = titles.of(7).iter().collect();
        let (title, _) = resolver.choose_title("The Salt Road", "", &records);
        assert_eq!(title, "Соляная дорога");
    }

    #[test]
    fn statements_and_volume_labels_are_no_titles() {
        assert!(is_bad_title("/ hrsg. von Mara Vell"));
        assert!(
            ["Band 30", "Part II", "Bd. 4", "Tome 1", "Część 2"]
                .into_iter()
                .all(is_part_label)
        );
        assert!(
            !["Band of Brothers", "Level", "Teil 3 Ende"].into_iter().any(is_part_label)
        );
        assert_eq!(tidy_title(": Literacy & Language"), "Literacy & Language");
    }

    #[test]
    fn a_tied_series_takes_the_name_more_books_share() {
        let mut titles = Titles::default();
        titles.add((7, 0), "Long Pier", ("Vell and Aro", 1), 2004);
        titles.add((7, 0), "Long Pier", ("Aro & Vell", 0), 2004);
        titles.add((8, 0), "Short Pier", ("Aro & Vell", 0), 2005);
        titles.sort();
        let books = [7, 8].map(|work| Book { work, authors: vec![5], ..Book::default() });
        let resolver = Resolver::new(&books, &titles, 0);
        let records: Vec<&TitleRecord> = titles.of(7).iter().collect();
        assert_eq!(resolver.choose_series(5, &records).0, "Aro & Vell");
    }

    #[test]
    fn a_series_of_the_author_wins_over_one_of_the_publisher() {
        let mut titles = Titles::default();
        for work in [7, 8, 9] {
            titles.add((work, 0), "Long Pier", ("Harbour Crime", 12), 2004);
            titles.add((work, 0), "Long Pier", ("Harbour Crime", 12), 2005);
        }
        titles.add((10, 0), "Short Pier", ("Mara Vell", 4), 2006);
        titles.add_further_series((7, 0), "Mara Vell", 3);
        titles.add_further_series((8, 0), "Pocket Pier", 1);
        titles.sort();
        let books = [(7, 5), (8, 6), (9, 4), (10, 5)].map(|(work, author)| Book {
            work,
            authors: vec![author],
            ..Book::default()
        });
        let resolver = Resolver::new(&books, &titles, 0);
        let chosen = |work, author| {
            let records: Vec<&TitleRecord> = titles.of(work).iter().collect();
            resolver.choose_series(author, &records)
        };
        assert_eq!(chosen(7, 5), ("Mara Vell".to_string(), 3));
        assert_eq!(chosen(8, 6), ("Harbour Crime".to_string(), 12));
    }

    #[test]
    fn a_series_hardly_any_edition_states_is_not_that_of_the_book() {
        let chosen = |editions: usize| {
            let mut titles = Titles::default();
            titles.add((7, 0), "Long Pier", ("Pier Dialects", 6), 2004);
            (1..editions).for_each(|_| titles.add((7, 0), "Long Pier", ("", 0), 2004));
            let resolver = Resolver::new(&[], &titles, 0);
            let records: Vec<&TitleRecord> = titles.of(7).iter().collect();
            resolver.choose_series(0, &records).0
        };
        assert_eq!((chosen(50).as_str(), chosen(51).as_str()), ("Pier Dialects", ""));
    }

    #[test]
    fn variants_of_a_series_name_are_one_family() {
        for name in
            ["Harbour", "The Harbour series", "A Harbour mystery", "Harbour novels"]
        {
            assert_eq!(series_family(name), "harbour");
        }
        assert_eq!(series_family("Saga"), "saga");
        assert_ne!(series_family("Harbour Lights"), "harbour");
    }

    #[test]
    fn titles_state_the_series_and_number_of_a_volume() {
        let entry = |title: &str, series: &str, series_position| Entry {
            title: title.to_string(),
            series: series.to_string(),
            series_position,
            ..Entry::default()
        };
        let mut entries = [
            entry("Harbour Days 1", "Harbour Days", 1),
            entry("Harbour Days, Vol. 3: Tides", "", 0),
            entry("Harbour Days 04", "Harbour Days", 9),
            entry("Harbour Days 3 in 1", "", 0),
            entry("Lantern 2", "", 0),
            entry("Short Pier: Harbour Days 52", "Harbour Days", 6),
            entry("Harbour Days 1: The Pier", "", 0),
            Entry { book: 1, ..entry("Harbour Days", "Harbour Days", 2) },
            Entry { book: 1, ..entry("Harbour Days 7", "", 0) },
        ];
        let books =
            [5, 6].map(|author| Book { authors: vec![author], ..Book::default() });
        number_titled_volumes(&mut entries, &books);
        let volumes = entries.map(|entry| (entry.series, entry.series_position));
        assert_eq!(volumes[1], ("Harbour Days".to_string(), 3));
        assert_eq!(volumes[2], ("Harbour Days".to_string(), 4));
        assert_eq!(volumes[5].1, 52);
        for without in [3, 4, 6, 8] {
            assert_eq!(volumes[without], (String::new(), 0));
        }
    }

    #[test]
    fn later_volumes_named_like_their_series_take_the_subtitle() {
        let resolved = |volume: u16, others: &[u32]| {
            let mut titles = Titles::default();
            for title in ["Harbour Days\u{1f}The Long Pier", "Harbour Days"] {
                titles.add((7, 0), title, ("Harbour Days", volume), 2004);
            }
            for &work in others {
                titles.add((work, 0), "Short Pier", ("Harbour Days", 9), 2004);
            }
            titles.add((7, 0), "Harbour Days", ("Harbor Days", 0), 2004);
            titles.sort();
            let works = [&[7], others].concat();
            let book = |&work| Book { work, authors: vec![5], ..Book::default() };
            let books: Vec<Book> = works.iter().map(book).collect();
            let resolver = Resolver::new(&books, &titles, 0);
            let title = "Harbour Days".to_string();
            resolver.resolve(0, &Book { title, ..book(&7) }).title
        };
        let mut titles = Titles::default();
        for title in
            [["Harbour Days"; 5].as_slice(), &["Harbour Days, boxed CDs"]].concat()
        {
            titles.add((7, 0), title, ("Harbour Days", 2), 2004);
        }
        titles.sort();
        let resolver = Resolver::new(&[], &titles, 0);
        let title = "Harbour Days".to_string();
        let book = Book { work: 7, title, ..Book::default() };
        assert_eq!(resolver.resolve(0, &book).title, "Harbour Days");

        assert_eq!(resolved(3, &[8]), "The Long Pier");
        assert_eq!(resolved(3, &[]), "Harbour Days");
        assert_eq!(resolved(1, &[8]), "Harbour Days");
    }

    #[test]
    fn filler_isbns_are_no_isbns() {
        for filler in
            ["9780000000002", "0000000000", "9790000000001", "0123456789", "1111111111"]
        {
            assert_eq!(isbn_key(filler), None, "{filler}");
        }
        assert!(isbn_key("9780306406157").is_some());
    }

    #[test]
    fn one_book_kept_twice_in_old_and_new_spelling_merges() {
        let book = |work, title: &str| Book {
            work,
            title: title.to_string(),
            authors: vec![7],
            ..Book::default()
        };
        let books = [
            book(10, "The Quiet Harbour Inn"),
            book(11, "The Quiet Harbour Inn"),
            book(12, "The Quiet Harbour Inn"),
            book(13, "Harbour"),
            book(14, "Harbour"),
        ];
        let entry =
            |book, title: &str| Entry { book, title: title.into(), ..Entry::default() };
        let mut entries = vec![
            entry(0, "Das stille Hafengasthaus"),
            entry(1, "Das stille Hafengasthauß"),
            entry(2, "Am Hafen"),
            entry(3, "Hafen"),
            entry(4, "Hafen"),
        ];
        let aliases = merge_spellings(&mut entries, &books);
        assert_eq!(aliases, [(11, 10)]);
        assert_eq!(entries.len(), 4);
    }

    #[test]
    fn blank_books_are_bad_titles() {
        assert!(is_bad_title("Cat Lover Notebook: 120 Pages, 6x9"));
        assert!(is_bad_title("Fishing Log Book"));
        assert!(!is_bad_title("Pages from a Black radical's notebook"));
        assert!(!is_bad_title("The Golden Notebook"));
    }

    #[test]
    fn publisher_placeholders_dropped() {
        assert_eq!(publisher_name(" Carlsen, "), "Carlsen");
        assert_eq!(publisher_name("Routledge."), "Routledge");
        assert_eq!(publisher_name("Scholastic, Incorporated"), "Scholastic");
        assert_eq!(publisher_name("Bloomsbury Publishing Plc."), "Bloomsbury Publishing");
        assert_eq!(publisher_name("Kodansha Co., Ltd."), "Kodansha Co.");
        assert_eq!(publisher_name("Limited"), "Limited");
        assert_eq!(publisher_name("\"Nauka\""), "Nauka");
        assert_eq!(publisher_name("Dom \"Nauka\""), "Dom \"Nauka\"");
        assert_eq!(publisher_name("Chapman;& Hall"), "Chapman & Hall");
        assert_eq!(publisher_name("Orion,."), "Orion");
        assert_eq!(publisher_name("ポルケ (製作・発売)"), "ポルケ");
        assert_eq!(publisher_name("経営センター(TAC出版)"), "経営センター(TAC出版)");
        assert_eq!(publisher_name("Cape."), "Cape");
        assert_eq!(publisher_name("ISIS."), "ISIS");
        assert_eq!(publisher_name("Wheeler Pub."), "Wheeler Pub.");
        assert_eq!(publisher_key("Bantam"), publisher_key("The Bantam Books"));
        assert_ne!(publisher_key("Bantam"), publisher_key("Bantam Kids"));
        assert_eq!(publisher_key("The Press"), "thepress");
        assert_eq!(
            publisher_name("Fischer-Taschenbuch-Verl."),
            "Fischer-Taschenbuch-Verl."
        );
        assert_eq!(publisher_name("[Verlag nicht ermittelbar]"), "");
        for unknown in ["S.n.", "s.n", "s.n.]", "(s.n.)", "s. n", "Unknown", "2005."] {
            assert_eq!(publisher_name(unknown), "", "{unknown}");
        }
        assert_eq!(publisher_name("publisher not identified]"), "");
        assert_eq!(publisher_name("éditeur non identifié"), "");
        assert_eq!(publisher_name("Editorial 3600"), "Editorial 3600");
        assert_eq!(publisher_name("1984"), "1984");
    }

    #[test]
    fn new_scripts_tokenized_like_the_app() {
        assert_eq!(tokenize("Żółw příliš"), ["zolw", "prilis"]);
        assert_eq!(
            tokenize("Hjælp Őszi Științe Işık Đurđica"),
            ["hjalp", "oszi", "stiinte", "isik", "durdica"]
        );
        assert_eq!(tokenize("채식주의자 - 한강"), ["채식주의자", "한강"]);
        assert_eq!(tokenize(&"a".repeat(30)), ["a".repeat(24), "a".repeat(6)]);
        assert_eq!(detect_language("채식주의자"), Some(crate::language_index("ko")));
        assert_eq!(isbn_language("9788327154491"), Some(crate::language_index("pl")));
        assert_eq!(isbn_language("9789510396358"), Some(crate::language_index("fi")));
    }

    #[test]
    fn japanese_and_baltic_tokenized_like_the_app() {
        assert_eq!(
            tokenize("ノルウェイの森"),
            ["ノル", "ルウ", "ウェ", "ェイ", "イの", "の森"]
        );
        assert_eq!(
            tokenize("ハリー・ポッターと賢者の石"),
            [
                "ハリ", "リー", "ポッ", "ッタ", "ター", "ーと", "と賢", "賢者", "者の",
                "の石"
            ]
        );
        assert_eq!(tokenize("1Q84 村上春樹"), ["1q84", "村上", "上春", "春樹"]);
        assert_eq!(tokenize("Ｈａｒｒｙ 猫"), ["harry", "猫"]);
        assert_eq!(tokenize("Dvēseļu putenis"), ["dveselu", "putenis"]);
        assert_eq!(tokenize("Žalgirio mūšis"), ["zalgirio", "musis"]);
        assert_eq!(tokenize("채식주의자"), ["채식주의자"]);
        assert_eq!(detect_language("海辺のカフカ"), Some(crate::language_index("ja")));
        assert_eq!(isbn_language("9784101001616"), Some(crate::language_index("ja")));
        assert_eq!(isbn_language("9789934151005"), Some(crate::language_index("lv")));
        assert_eq!(isbn_language("9786094661234"), None);
        for (isbn, language) in [
            ("9788702311143", "da"),
            ("9788205142015", "no"),
            ("9789634798279", "hu"),
            ("9786155783715", "hu"),
            ("9789734600007", "ro"),
            ("9786060000006", "ro"),
            ("9789750800009", "tr"),
            ("9786050000009", "tr"),
            ("9786250000007", "tr"),
            ("9789530000001", "hr"),
        ] {
            assert_eq!(isbn_language(isbn), Some(crate::language_index(language)));
        }
        assert_eq!(isbn_language("9788475888989"), Some(crate::language_index("es")));
        let (danish, norwegian) =
            (crate::language_index("da"), crate::language_index("no"));
        assert_eq!(target_language("/languages/nob"), Some(norwegian));
        assert_eq!(target_language("scr"), Some(crate::language_index("hr")));
        assert_eq!(language_bit("nno"), language_bit("nor"));
        assert_ne!(language_bit("cat"), OTHER_LANGUAGE);
        assert!(!is_foreign_title("Hvad nu, lille mand", norwegian));
        assert!(is_foreign_title("Och sen då", danish));
        assert_eq!(detect_language("Jeg ved ikke hvor hun er"), None);
    }

    #[test]
    fn baltic_stop_words_belong_to_one_language() {
        let latvian = crate::language_index("lv");
        let lithuanian = SOURCE_LANGUAGES.iter().position(|&code| code == "lt");
        let lithuanian = lithuanian.expect("lt");
        for (language, list) in STOP_WORDS.iter().enumerate() {
            for word in list.split_whitespace() {
                let owners = stop_word_languages(word);
                if owners & (1 << latvian | 1 << lithuanian) != 0 {
                    assert_eq!(owners, 1 << language, "{word}");
                }
            }
        }
        assert!(!is_foreign_title("Un nouvel ami", crate::language_index("fr")));
    }

    #[test]
    fn titles_with_only_small_words_are_not_foreign() {
        let foreign = |title, code| is_foreign_title(title, crate::language_index(code));
        assert!(!foreign("Чувство и чувствительность", "ru"));
        assert!(!foreign("Цветы на чердаке", "ru"));
        assert!(!foreign("Сніданок у Тіффані", "uk"));
        assert!(!foreign("Старецът и морето", "bg"));
        assert!(!foreign("Storia del cinema italiano", "it"));
        assert!(foreign("Чувство и чувствительность", "uk"));
        assert!(foreign("El amor en los tiempos", "it"));
    }

    #[test]
    fn source_languages_start_with_catalogue_languages() {
        assert_eq!(&SOURCE_LANGUAGES[..crate::LANGUAGE_COUNT], &crate::LANGUAGES[..]);
        let portuguese =
            detect_language("não uma os com dos são foi ele ela").expect("pt");
        assert_eq!(SOURCE_LANGUAGES[portuguese], "pt");
    }

    #[test]
    fn isbn_keys_round_trip_and_udc_names_languages() {
        let key = isbn_key("978-3-8339-1131-6").expect("key");
        assert_eq!(isbn13(key), "9783833911316");
        for written in ["9783833911316 (pbk.)", "9783833911316 :", "3833911310 (v. 2)"] {
            assert_eq!(isbn_key(written), Some(key), "{written}");
        }
        assert_eq!(udc_language("821.111-31"), Some("eng"));
        assert_eq!(udc_language("821.112.2-3"), Some("ger"));
        assert_eq!(udc_language("821.172-93"), Some("lit"));
        assert_eq!(udc_language("94(474.5)"), None);
    }

    #[test]
    fn collections_rejected() {
        for title in [
            "Harry Potter 1-7",
            "Harry Potter Boxed Set",
            "Die Tribute von Panem. Gesamtausgabe",
            "The Lord of the Rings Trilogy",
            "Twilight Saga Complete Collection",
            "Sherlock Holmes 1-4",
        ] {
            assert!(is_bad_title(title), "{title}");
        }
        for title in [
            "Catch-22",
            "Nineteen Eighty-Four",
            "Europe 1914-1918",
            "Brave New World",
            "Harry Potter and the Goblet of Fire",
            "Volume One",
        ] {
            assert!(!is_bad_title(title), "{title}");
        }
    }

    #[test]
    fn volume_prefixes_stripped() {
        for (title, series, expected, volume) in [
            (
                "Gregs Tagebuch 01 . Von Idioten umzingelt!",
                "Gregs Tagebuch",
                "Von Idioten umzingelt!",
                1,
            ),
            (
                "Gregs Tagebuch 02. Gibt's Probleme?",
                "Gregs Tagebuch",
                "Gibt's Probleme?",
                2,
            ),
            ("Beast Quest 52 - Silver", "Beast Quest", "Silver", 52),
            ("Star Trek Voyager. 16. Gestrandet", "Star Trek Voyager", "Gestrandet", 16),
            ("Band 2: Das Geheimnis im Finsterbau", "", "Das Geheimnis im Finsterbau", 2),
            ("Buch 1: Verpestet", "The Extinction Cycle", "Verpestet", 1),
            ("Warriors 3: Forest of Secrets", "warriors", "Forest of Secrets", 3),
        ] {
            let stripped = without_volume_prefix(title, series);
            assert_eq!(stripped, Some((expected.to_string(), volume)), "{title}");
        }
        for (title, series) in [
            ("Gregs Tagebuch Spezial 1. Mach's selbst", "Gregs Tagebuch"),
            ("Eragon: Das Vermächtnis der Drachenreiter", "Eragon"),
            ("Gregs Tagebuch 3", "Gregs Tagebuch"),
            ("Das 8. Geständnis", ""),
            ("Gregs Tagebuch 1 Von Idioten umzingelt!", "Gregs Tagebuch"),
            ("Bandit 2: Rache", ""),
            ("Die Gabel, die Hexe und der Wurm. Band 1 : Eragon", ""),
            ("Band 14: (berührende Pferde-Reihe ab 10 Jahren)", ""),
            ("Band 06 (deutsche Ausgabe)", ""),
        ] {
            assert_eq!(without_volume_prefix(title, series), None, "{title}");
        }
    }

    #[test]
    fn titles_tidied() {
        for (title, expected) in [
            ("Die Darwin-Kinder (German Edition)", "Die Darwin-Kinder"),
            ("Jenseits des Horizonts. Roman.", "Jenseits des Horizonts"),
            (
                "Die Geschichte der Kinder Hurins. Erzählung.",
                "Die Geschichte der Kinder Hurins",
            ),
            (
                "Mord auf Rezept. Ein Fall für Mrs. Murphy.",
                "Mord auf Rezept. Ein Fall für Mrs. Murphy",
            ),
            ("Die  Frau im Dunkel", "Die Frau im Dunkel"),
            ("Flug nach Arras.", "Flug nach Arras"),
            ("Hallo Mr.", "Hallo Mr."),
            ("Ludwig XIV.", "Ludwig XIV."),
            ("Lost Souls Ltd.", "Lost Souls Ltd."),
            ("Mädchen, Frau etc.", "Mädchen, Frau etc."),
            (
                "Lila lässt die Funken fliegen. (Ab 8 J.).",
                "Lila lässt die Funken fliegen. (Ab 8 J.).",
            ),
            ("Wait...", "Wait..."),
            ("Roman eines Schicksallosen", "Roman eines Schicksallosen"),
        ] {
            assert_eq!(tidy_title(title), expected);
        }
    }

    #[test]
    fn isbns_keyed() {
        let key = Some(43_902_348);
        assert_eq!(isbn_key("9780439023481"), key);
        assert_eq!(isbn_key("978-0-439-02348-1"), key);
        assert_eq!(isbn_key("0439023483"), key);
        assert_eq!(isbn_key("043902348X"), key);
        assert_eq!(isbn_key("9791032305690"), Some(1_103_230_569));
        for invalid in ["9780439023482", "1234567890123", "12345", "97804390234AB"] {
            assert_eq!(isbn_key(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn entities_become_their_characters() {
        assert_eq!(unescaped("caf&eacute;&comma; &#233; &#xE9;"), "café, é é");
        assert_eq!(unescaped("l&#x92;été &amp;amp; Vell&nbsp;Co"), "l’été & Vell Co");
        assert_eq!(unescaped("Vell & Brand; &unknown; &;"), "Vell & Brand; &unknown; &;");
    }

    #[test]
    fn descriptions_cleaned() {
        let text = "A keeper of a quiet pier finds letters that nobody ever sent.";
        let script = "GBS_insertPreviewButtonPopup('ISBN:9780306406157);";
        assert_eq!(clean_description(&format!("{script}{text}")), text);
        let lone = "\"Who is Matigari? He is young or old, dead or living. \
                    These are the questions asked by the people of a country.";
        assert!(!clean_description(lone).starts_with('"'));
        let cited = "The Commitments (1987) is a novel by Roddy Doyle.[2] It is \
                     about a band of unemployed young people in Dublin, Ireland.";
        assert!(!clean_description(cited).contains("[2]"));
        let labelled =
            "[contracapa] Uma jardineira encontra no inverno uma chave antiga.";
        assert!(clean_description(labelled).starts_with("Uma jardineira"));
        let emphasis = "**Leaves of Grass** is a poetry collection by the American \
                        poet Walt Whitman, first published in 1855 at his own expense.";
        assert!(!clean_description(emphasis).contains('*'));
        let subjects = "Drug traffic -- Iran - History; Drug control -- Iran - \
                        History; Drug abuse -- Iran -- Prevention.";
        assert!(clean_description(subjects).is_empty());
        let tail = "\"A young man returns to the village of his birth and finds it \
                    changed beyond recognition by the war.\" -- back cover.";
        let cleaned = clean_description(tail);
        assert_eq!(
            cleaned,
            "A young man returns to the village of his birth and finds it changed \
             beyond recognition by the war."
        );
    }

    #[test]
    fn reader_comments_dropped() {
        for comment in [
            "It is verry funny to read and it is cool",
            "this is the only truly psychedelic book I've ever read.",
            "This book is the best! I loved it and I wanted to read more!",
            "This is a very good book I read in the past. I hope to read it again.",
            "Great book about all the facets of sound. The book is a must read.",
            "xix, 442 p., p. of plates : 26 cm",
            "When i was at school we read this and i still think about the ending.",
        ] {
            assert!(clean_description(comment).is_empty(), "{comment}");
        }
        for blurb in [
            "Four teenaged friends go out for a practice drive one night when the driver \
             hits and possibly kills a pedestrian.",
            "I'd always dreamed of my wedding day. But not like this. Not looking \
             into the eyes of the man who betrayed me.",
            "\"I think you have something to say to me, Papa,\" Salena said tautly, and \
             the train pulled out of the Monte Carlo station into the night.",
            "Franklin's favorite blanket is missing. He searches everywhere because he \
             can't sleep without it.",
            "Ogrodniczka znajduje zimą stary klucz i postanawia sprawdzić, które drzwi w \
             mieście można nim otworzyć.",
            "En ung kvinna hittar en nyckel i trädgården och börjar leta efter dörren som \
             den passar till.",
        ] {
            assert!(!clean_description(blurb).is_empty(), "{blurb}");
        }
    }

    #[test]
    fn source_languages_detected() {
        for (language, text) in [
            ("en", "The story of a girl who was lost and found by her father."),
            ("es", "La historia de una niña que fue encontrada por su padre."),
            ("pt", "A história de uma menina que não foi encontrada pelo seu pai."),
            ("it", "La storia di una ragazza che non è stata trovata dal suo papà."),
            ("nl", "Het verhaal van een meisje dat niet werd gevonden door haar vader."),
            (
                "sv",
                "Två väninnor är ute och vandrar när en av dem inte kommer hem till byn.",
            ),
            (
                "da",
                "Hans Thomas og faren rejser til Grækenland, \
                 og han har ikke fortalt hvad de skal efter.",
            ),
            (
                "no",
                "Hans Thomas og faren reiser til Hellas, \
                 og han har ikke fortalt hva de skal etter.",
            ),
            ("hu", "Egy fiú és az apja története, akik nem találják már az utat."),
            (
                "ro",
                "Povestea unui băiat și a tatălui său, care pleacă în Grecia pentru o vară.",
            ),
            (
                "tr",
                "Bir çocuk ve babası için Yunanistan yolculuğu çok uzun bir yaz gibi geçer.",
            ),
            (
                "hr",
                "Priča o dječaku koji je s ocem otputovao u Grčku, ali još nije našao majku.",
            ),
            (
                "ca",
                "La història d'un noi que viatja amb el seu pare i també troba la seva mare.",
            ),
        ] {
            let detected = detect_language(text).map(|index| SOURCE_LANGUAGES[index]);
            assert_eq!(detected, Some(language), "{text}");
        }
    }

    #[test]
    fn titles_stripped_of_catalogue_noise() {
        for (title, expected) in [
            ("\u{98}Le \u{9c}petit sapin", "Le petit sapin"),
            ("Rozkosz / Gabriele d'Annunzio ; z włoskiego przełożył", "Rozkosz"),
            ("Byłem--", "Byłem"),
            ("Framgångens pris ;", "Framgångens pris"),
            ("Just kids [Imported] [Paperback]", "Just kids"),
            ("Kim (Standard Edition)", "Kim"),
            ("Kim - Illustrated Edition", "Kim"),
            ("Waylander (Drenai Tales, Book 4)", "Waylander"),
            ("Sapphique (Incarceron #2)", "Sapphique"),
            ("1Q84, Book 1", "1Q84"),
            ("Mia paket #3", "Mia paket"),
            ("[Dina Rubina", "Dina Rubina"),
            ("Humboldts gÃ¥va", "Humboldts gåva"),
            ("Mia\u{200b}  paket &#63;", "Mia paket ?"),
            ("Das Buch (Band 2)", "Das Buch (Band 2)"),
            ("HARBOUR (Harbour Novels (Paperback))", "HARBOUR"),
            ("Harbour (Lantern Isles Novels)", "Harbour"),
            ("Harbour -(euro 17.46)", "Harbour"),
            ("Harbour (A (Short) Story)", "Harbour (A (Short) Story)"),
        ] {
            assert_eq!(tidy_title(title), expected, "{title}");
        }
    }

    #[test]
    fn one_shouted_word_takes_the_case_another_edition_gives_it() {
        let mut titles = Titles::default();
        titles.add((7, 0), "HARBOUR", ("", 0), 2004);
        titles.add((7, 0), "Harbour", ("", 0), 2006);
        titles.sort();
        let resolver = Resolver::new(&[], &titles, 0);
        let records: Vec<&TitleRecord> = titles.of(7).iter().collect();
        let unshouted = |title: &str| resolver.unshouted(title.into(), &records, "en");
        assert_eq!(unshouted("HARBOUR"), "Harbour");
        assert_eq!(unshouted("NATO"), "NATO");
    }

    #[test]
    fn only_series_without_titles_of_their_own_get_numbers() {
        let book = Book { authors: vec![7], ..Book::default() };
        let numbered = |titles: &[&str]| {
            let entry = |(index, title): (usize, &&str)| Entry {
                title: title.to_string(),
                series: "Lantern".to_string(),
                series_position: index as u16 + 1,
                ..Entry::default()
            };
            let mut entries: Vec<Entry> = titles.iter().enumerate().map(entry).collect();
            number_volumes(&mut entries, std::slice::from_ref(&book));
            entries.into_iter().map(|entry| entry.title).collect::<Vec<_>>()
        };
        assert_eq!(numbered(&["Lantern", "Lantern"]), ["Lantern 1", "Lantern 2"]);
        let named = ["Lantern", "Lantern", "Tide", "Storm"];
        assert_eq!(numbered(&named), named);
    }

    #[test]
    fn descriptions_with_letters_a_language_lacks_are_not_in_it() {
        let code =
            |text: &str| detect_language(text).map(|index| SOURCE_LANGUAGES[index]);
        let czech = "Závěrečný díl příběhu vypráví o zápase rybářů s bouří nad ostrovem.";
        assert_ne!(code(czech), Some("et"));
        let portuguese = "Uma história que emociona: a canção do porto, a solidão e a \
                          paixão que mudará para sempre a região.";
        assert_ne!(code(portuguese), Some("es"));
        let finnish = "Kylän ja meren tarina, jossa ystävyys ja pysyvyys yhdistyvät ja \
                       kysymys menneisyydestä herää.";
        assert_ne!(code(finnish), Some("et"));
        let quoting = "La historia de una niña que vive en São João con su padre y que \
                       para siempre recuerda el mar.";
        assert_eq!(code(quoting), Some("es"));
    }

    #[test]
    fn junk_titles_rejected() {
        for title in ["Hardcover", "www.laska.cz", "9788375780123", "Box Books Bundle"] {
            assert!(is_bad_title(title), "{title}");
        }
        assert!(!is_bad_title("Der Hobbit"));
        for title in [
            "PARTYPOOPER 32 Copy Carton",
            "Jane Austen 36 Copy Dumpbin",
            "6-Copy Counter Display Whiskey Rebels",
            "The Bad Day Book-Five Copy Display",
            "Blade Runner 2 18 x Copy Dumpbin",
        ] {
            assert!(is_bad_title(title), "{title}");
        }
        assert!(!is_bad_title("Forecasts for hard copy and video display terminals"));
        assert!(!is_bad_title("The Copy"));
    }

    #[test]
    fn literature_study_aids_rejected() {
        for title in [
            "Summary of Quiet by Susan Cain",
            "Fiche de lecture Les Hauts de Hurlevent",
            "Guía de lectura de Platero y yo",
            "Lektürehilfen Wolfgang Herrndorf Tschick",
            "Auerhaus. Königs Erläuterungen",
            "Study Guide for Principles of Microeconomics",
        ] {
            assert!(is_bad_title(title), "{title}");
        }
        assert!(!is_bad_title("A Summary of Days"));
    }

    #[test]
    fn description_placeholders_dropped() {
        let sentence =
            "Eine lange Geschichte über zwei Schwestern, die ihr Dorf verlassen. ";
        let truncated = format!("{sentence}{sentence}Und dann kam der Winter mit...");
        let placeholders = [
            "This is a duplicate. Please update your lists. See",
            "Redirected to another work in the catalogue.",
            "Short.",
            "Amazon.com Review A fine tale of two sisters leaving home.",
            "Innførsel i Nasjonalbibliografien: EPUB",
            "Includes bibliographical references and index.",
            "With reference to India.",
            "First published in 2002. Routledge is an imprint of Taylor & Francis.",
            "Cover; Half Title; Contents; 1. The harbour; 2. The tide; Index",
            "الأدب العربي | العصر الحديث | القصص العربية.",
        ];
        for placeholder in placeholders {
            assert!(clean_description(placeholder).is_empty(), "{placeholder}");
        }
        assert!(clean_description(&truncated).ends_with("verlassen."));
        let classic = format!("First published in 1928. {sentence}{sentence}");
        assert!(!clean_description(&classic).is_empty());
        let cut = format!("{sentence}\n\n---------- German-language description: Hallo");
        assert!(!clean_description(&cut).contains("German-language"));
        let looping = "Hän oli vain yksi niistä. ".repeat(6);
        assert!(clean_description(&looping).is_empty());
        let stuck = format!("{sentence}{}", "著".repeat(STUCK_LETTERS));
        assert!(clean_description(&stuck).is_empty());
        let marked = format!("• {sentence}");
        assert!(clean_description(&marked).starts_with("Eine"));
    }

    #[test]
    fn series_listed_in_alternate_title_adopted() {
        let found = listed_series("Pendragon 1. Taliesin", "Taliesin");
        assert_eq!(found, Some(("Pendragon".to_string(), 1)));
        let publisher =
            listed_series("Heyne Reihe 8449; Sprawl 1. Neuromancer", "Neuromancer");
        assert_eq!(publisher, Some(("Sprawl".to_string(), 1)));
        assert_eq!(listed_series("Pendragon 1. Taliesin", "Merlin"), None);
    }

    #[test]
    fn series_prefix_needs_separator_and_real_title() {
        assert_eq!(
            without_series_prefix("Warrior Cats - In die Wildnis", "Warrior Cats"),
            "In die Wildnis"
        );
        for title in [
            "Scott Pilgrim's Precious Little Life",
            "Vinland Saga: Book Twelve",
            "Raider/Border Law",
            "Discworld: 2",
            "Colloquia Attica : Band 2",
            "Harbour: a novel in cartoons",
            "Harbour: The Deluxe Edition, Vol. 1",
            "Harbour: Books 11 & 12",
            "Harbour : re 4",
        ] {
            let series = title.split(['\'', '/', ':']).next().unwrap_or_default().trim();
            assert_eq!(without_series_prefix(title, series), title);
        }
        assert!(!is_labelled("The Book of the Harbour"));
    }

    #[test]
    fn eponymous_opener_loses_bracketed_volume() {
        let title =
            "The Mysterious Benedict Society (The Mysterious Benedict Society #1)";
        let tail = tail_series(title);
        assert_eq!(tail, Some(("The Mysterious Benedict Society".to_string(), 1)));
        assert_eq!(tidy_title(title), "The Mysterious Benedict Society");
    }

    #[test]
    fn series_name_tail_dropped_once_known() {
        let title = "The Lightning Thief (Percy Jackson)";
        assert_eq!(without_series_tail(title, "Percy Jackson"), "The Lightning Thief");
        assert_eq!(without_series_tail(title, "Redwall"), title);
    }

    #[test]
    fn series_kept_from_stripped_title_tails() {
        let drenai = tail_series("Waylander (Drenai Tales, Book 4)");
        assert_eq!(drenai, Some(("Drenai Tales".to_string(), 4)));
        let incarceron = tail_series("Sapphique (Incarceron #2)");
        assert_eq!(incarceron, Some(("Incarceron".to_string(), 2)));
        assert_eq!(tail_series("1Q84, Book 1"), Some(("1Q84".to_string(), 1)));
        let manga = tail_series("Soul Eater, Vol. 3");
        assert_eq!(manga, Some(("Soul Eater".to_string(), 3)));
        let unit = tail_series("Wait for Dark (Bishop/Special Crimes Unit Book 5)");
        assert_eq!(unit, Some(("Bishop/Special Crimes Unit".to_string(), 5)));
        assert_eq!(tail_series("Das Buch (Band 2)"), None);
    }

    #[test]
    fn low_content_titles_spare_real_books() {
        for title in ["Diary", "Tagebuch", "Journal", "Cuaderno gris"] {
            assert!(!is_bad_title(title), "{title}");
        }
        for title in ["Notebook", "Cuaderno", "Carnet de Notes", "Diabetes Tagebuch"] {
            assert!(is_bad_title(title), "{title}");
        }
    }

    #[test]
    fn descriptions_without_sentence_break_kept_whole() {
        let text = "Ein kurzer Klappentext ohne Satzende und mit Auslassung...";
        assert_eq!(clean_description(text), text);
        let quoted = "Sie sagte: „Komm mit, wir gehen jetzt gemeinsam nach Hause.“";
        assert_eq!(clean_description(quoted), quoted);
    }

    #[test]
    fn finnish_titles_with_shared_estonian_words_stay_local() {
        let finnish = crate::language_index("fi");
        assert!(!is_foreign_title("Harry Potter ja viisasten kivi", finnish));
        assert!(is_foreign_title("Harry Potter and the Philosopher's Stone", finnish));
    }

    #[test]
    fn telugu_detected_tokenized_and_titled_natively() {
        let telugu = crate::language_index("te");
        assert_eq!(detect_language("వేయి పడగలు"), Some(telugu));
        assert_eq!(tokenize("వేయి పడగలు - విశ్వనాథ"), ["వేయి", "పడగలు", "విశ్వనాథ"]);
        assert!(is_native_script("వేయి పడగలు", telugu));
        assert!(is_native_script("Veyi padagalu", telugu));
        assert!(!is_native_script("వేయి పడగలు", crate::language_index("en")));
        assert!(!clean_description("విశ్వనాథ సత్యనారాయణ రాసిన నవల.").is_empty());
    }

    #[test]
    fn hindi_detected_and_tokenized() {
        let hindi = crate::language_index("hi");
        assert_eq!(detect_language("बड़े घर की बेटी"), Some(hindi));
        assert_eq!(tokenize("गोदान - प्रेमचंद"), ["गोदान", "प्रेमचंद"]);
        assert!(is_native_script("गोदान", hindi));
        assert!(!clean_description("प्रेमचंद का सबसे प्रसिद्ध उपन्यास।").is_empty());
    }

    #[test]
    fn books_only_in_telugu_ranked_above_translated_classics() {
        let telugu = crate::language_index("te");
        let traits = Traits {
            has_author: true,
            good_title: true,
            has_subjects: true,
            bad_subject: false,
            has_description: false,
            has_cover: false,
        };
        let facts = |code: &str, language: usize, languages: u64| {
            let mut language_editions = [0; LANGUAGE_COUNT];
            language_editions[language] = 1;
            let languages = languages | language_bit(code);
            Facts { languages, language_editions, ..Facts::default() }
        };
        let signal = Signal::default();
        let native = score(&traits, &facts("tel", telugu, 0), &signal, telugu);
        let both_languages = facts("tel", telugu, language_bit("eng"));
        let translated = score(&traits, &both_languages, &signal, telugu);
        assert!(native - translated > NATIVE_BONUS - 45.0);
        let english = crate::language_index("en");
        let english_only = score(&traits, &facts("eng", english, 0), &signal, english);
        assert!(native - english_only > NATIVE_BONUS - 1.0);
    }

    #[test]
    fn translated_editions_with_an_isbn_list_the_book_in_their_language() {
        let (english, german) =
            (crate::language_index("en"), crate::language_index("de"));
        let traits = Traits {
            has_author: true,
            good_title: true,
            has_subjects: true,
            bad_subject: false,
            has_description: false,
            has_cover: false,
        };
        let facts = |translated_languages: u64| {
            let mut language_editions = [0; LANGUAGE_COUNT];
            language_editions[english] = 10;
            language_editions[german] = 1;
            Facts {
                editions: 11,
                languages: language_bit("eng") | language_bit("ger"),
                language_editions,
                translated_languages,
                flags: FLAG_READABLE | FLAG_ISBN,
                ..Facts::default()
            }
        };
        let signal = Signal::default();
        let eligible = |translated_languages: u64, language: usize| {
            is_eligible(&traits, &facts(translated_languages), &signal, language)
        };
        let both = 1 << english | 1 << german;
        assert!(score(&traits, &facts(both), &signal, german) < MIN_SCORE);
        assert!(eligible(both, english));
        assert!(eligible(both, german));
        assert!(!eligible(1 << english, german));
    }

    #[test]
    fn unread_books_of_publishers_with_a_cover_are_eligible() {
        let traits = Traits {
            has_author: true,
            good_title: true,
            has_subjects: false,
            bad_subject: false,
            has_description: false,
            has_cover: true,
        };
        let eligible = |first_year: u16, flags: u16| {
            let mut language_editions = [0; LANGUAGE_COUNT];
            language_editions[0] = 1;
            let flags = FLAG_READABLE | FLAG_ISBN | flags;
            let facts = Facts {
                editions: 1,
                languages: language_bit("eng"),
                first_year,
                language_editions,
                flags,
                ..Facts::default()
            };
            is_eligible(&traits, &facts, &Signal::default(), 0)
        };
        assert!(eligible(1994, FLAG_CHOSEN));
        assert!(!eligible(1994, 0) && !eligible(2015, FLAG_CHOSEN));
        assert!(eligible(2015, FLAG_TRADE) && eligible(1950, FLAG_TRADE));
        assert!(is_choosing("Harbour Press") && !is_choosing("AuthorHouse"));
        assert!(is_trade("Harbour University Press") && is_trade("Officina Edizioni"));
        assert!(!is_trade("Harbour University") && !is_trade("AuthorHouse"));
        assert!(!is_trade("Dorrance Pub. Co.") && is_choosing("Dorrance Pub. Co."));
    }

    #[test]
    fn scanned_telugu_books_without_isbn_eligible() {
        let traits = Traits {
            has_author: true,
            good_title: true,
            has_subjects: false,
            bad_subject: false,
            has_description: false,
            has_cover: false,
        };
        let scanned = |code: &str, language: usize, flags: u16| {
            let mut language_editions = [0; LANGUAGE_COUNT];
            language_editions[language] = 1;
            Facts {
                editions: 1,
                languages: language_bit(code),
                language_editions,
                flags: FLAG_READABLE | flags,
                ..Facts::default()
            }
        };
        let signal = Signal::default();
        let telugu = crate::language_index("te");
        let english = crate::language_index("en");
        let eligible = |code, language, flags| {
            is_eligible(&traits, &scanned(code, language, flags), &signal, language)
        };
        assert!(eligible("tel", telugu, FLAG_SCAN));
        assert!(!eligible("tel", telugu, 0));
        assert!(!eligible("eng", english, FLAG_SCAN));
    }

    #[test]
    fn romanised_korean_detected() {
        assert!(is_romanised_korean("Ŭiryo munje ŭi yullijŏk sŏngchʻal"));
        assert!(!is_romanised_korean("의료 문제의 윤리적 성찰"));
    }

    #[test]
    fn tally_prefers_cased_spelling() {
        let ballot = |spelling| ("dragon island".to_string(), spelling, 0);
        let ballots = vec![
            ballot("DRAGON ISLAND"),
            ballot("DRAGON ISLAND"),
            ballot("Dragon Island"),
        ];
        assert_eq!(tally(ballots, |_| 0).unwrap().spelling, "Dragon Island");
    }

    #[test]
    fn tally_keeps_the_article_reprints_drop() {
        let ballots = |articles: usize| {
            let named = |spelling| ("harbour".to_string(), spelling, 0);
            let mut ballots = vec![named("Harbour"); 10 - articles];
            ballots.extend(vec![named("The Harbour"); articles]);
            ballots
        };
        assert_eq!(tally(ballots(3), |_| 0).unwrap().spelling, "The Harbour");
        assert_eq!(tally(ballots(1), |_| 0).unwrap().spelling, "Harbour");
    }

    #[test]
    fn words_two_languages_share_do_not_make_a_title_foreign() {
        let foreign = |title, code| is_foreign_title(title, crate::language_index(code));
        for (title, code) in [
            ("Bridge over Water", "en"),
            ("Es regnet heute Nacht", "de"),
            ("Sommar eller vinter", "sv"),
            ("Il giardino segreto", "it"),
            ("Cartas para Ana", "pt"),
            ("Wandelen in Utrecht", "nl"),
        ] {
            assert!(!foreign(title, code), "{title}");
        }
        assert!(foreign("The Cat in the Garden", "de"));
        assert!(foreign("Waiting on Him", "it"));
        assert!(foreign("Die Farbe der Nacht", "sv"));
    }

    #[test]
    fn function_words_are_small_where_only_names_are_capitalized() {
        assert_eq!(with_small_words("Marcher Sur Elle", "fr"), "Marcher sur elle");
        assert_eq!(with_small_words("Le Jardin Du Voisin", "fr"), "Le Jardin du Voisin");
        assert_eq!(with_small_words("Ida: Una Vida", "es"), "Ida: Una Vida");
        for (title, code) in [
            ("Viaje a Los Angeles", "es"),
            ("Of Cats And Dogs", "en"),
            ("MARCHER DANS LE JARDIN", "fr"),
        ] {
            assert_eq!(with_small_words(title, code), title);
        }
    }

    #[test]
    fn titles_start_with_a_capital_unless_the_word_is_written_small() {
        assert_eq!(with_first_capital("ligger här", "sv"), "Ligger här");
        for (title, code) in [("iKnow it", "en"), ("ha-Derekh", "he"), ("a", "en")] {
            assert_eq!(with_first_capital(title, code), title);
        }
    }

    #[test]
    fn remarks_about_the_edition_are_not_part_of_a_title() {
        assert_eq!(tidy_title("Det stille hus (jubileumsutgave)"), "Det stille hus");
        assert_eq!(tidy_title("Nordpolen (en expedition)"), "Nordpolen (en expedition)");
        assert_eq!(tidy_title("La casa azul (Edición especial)"), "La casa azul");
        assert_eq!(tidy_title("Det stille hus [Norwegian text]"), "Det stille hus");
        assert_eq!(tidy_title("La casa (azul)"), "La casa (azul)");
        for (title, expected) in [
            ("Soil and Water, Third Edition", "Soil and Water"),
            ("Soil and Water 12th Edition", "Soil and Water"),
            ("Soil and Water: Revised and Updated Edition.", "Soil and Water"),
            ("Soil and Water, 2nd ed.", "Soil and Water"),
            ("Soil and Water, New International Edition", "Soil and Water"),
            ("The Second Edition", "The Second Edition"),
            ("Murder in the First Edition", "Murder in the First Edition"),
            ("Tollander's Second Edition", "Tollander's Second Edition"),
            ("A New Edition", "A New Edition"),
            ("Uncle Ed", "Uncle Ed"),
            ("Rock, Paper, Ed", "Rock, Paper, Ed"),
            ("[Letters from the coast]", "Letters from the coast"),
            ("Quiet Harbour. by M.J. Vell", "Quiet Harbour"),
            ("Quiet Harbour. Tr. by A. Vale", "Quiet Harbour"),
            ("Quiet Harbour. Characters Created by Mara Vell", "Quiet Harbour"),
            ("Quiet Harbour. Ed. by A. Vale", "Quiet Harbour"),
            ("Harbour; edited by A. Vale. Part 2", "Harbour; edited by A. Vale. Part 2"),
            ("Two Towns. by the Sea", "Two Towns. by the Sea"),
            ("Easy Harbour. inkl. CD", "Easy Harbour. inkl. CD"),
            ("Harbour, by Design", "Harbour, by Design"),
            ("Quiet Harbour. 2 Audio Cassettes", "Quiet Harbour"),
            ("Quiet Harbour - Bolsillo", "Quiet Harbour"),
            ("Harbour - 1984", "Harbour - 1984"),
            ("Quiet Harbour Days (Quiet Harbour (8x8))", "Quiet Harbour Days"),
            ("Quiet Harbour (Harbour Street Mysteries)", "Quiet Harbour"),
            ("[Letters] from [the coast]", "[Letters] from [the coast]"),
        ] {
            assert_eq!(tidy_title(title), expected);
        }
    }

    #[test]
    fn volumes_with_one_title_are_told_apart_by_their_number() {
        let book = |author| Book { authors: vec![author], ..Book::default() };
        let books = [book(1), book(1), book(2), book(3), book(3)];
        let entry = |book, title: &str, series_position| Entry {
            book,
            title: title.to_string(),
            series_position,
            ..Entry::default()
        };
        let mut entries = [
            entry(0, "Harbour", 1),
            entry(1, "Harbour", 2),
            entry(2, "Harbour", 1),
            entry(3, "Island", 1),
            entry(4, "Island", 0),
        ];
        number_volumes(&mut entries, &books);
        let titles = entries.each_ref().map(|entry| entry.title.as_str());
        assert_eq!(titles, ["Harbour 1", "Harbour 2", "Harbour", "Island", "Island"]);
    }

    #[test]
    fn read_volumes_under_the_name_of_their_series_stay_apart() {
        let volume = |work, known_title: &str| Volume {
            work,
            position: 0,
            is_named_as_series: false,
            tail: Tail::of("Percy Jackson", ""),
            known_title: Some(Title::of(known_title)),
        };
        let third = volume(1, "The Titan's Curse");
        assert!(!volume(2, "The Last Olympian").is_twin_of(&third, false));
        assert!(volume(3, "Titan's Curse").is_twin_of(&third, false));
    }

    #[test]
    fn copies_of_one_volume_get_no_number() {
        let book = Book { authors: vec![7], ..Book::default() };
        let entry = |title: &str, series_position| Entry {
            title: title.to_string(),
            series: "Lantern".to_string(),
            series_position,
            ..Entry::default()
        };
        let mut entries = [entry("Lantern", 1), entry("Lantern", 1), entry("Tide", 2)];
        number_volumes(&mut entries, std::slice::from_ref(&book));
        let titles = entries.each_ref().map(|entry| entry.title.as_str());
        assert_eq!(titles, ["Lantern", "Lantern", "Tide"]);
    }

    #[test]
    fn a_library_number_goes_where_other_volumes_have_titles() {
        let book = Book { authors: vec![7], ..Book::default() };
        let numbered = |titles: &[&str]| {
            let entry = |(index, title): (usize, &&str)| Entry {
                title: title.to_string(),
                series: "Lantern".to_string(),
                series_position: index as u16 + 1,
                ..Entry::default()
            };
            let mut entries: Vec<Entry> = titles.iter().enumerate().map(entry).collect();
            number_volumes(&mut entries, std::slice::from_ref(&book));
            entries.into_iter().map(|entry| entry.title).collect::<Vec<_>>()
        };
        assert_eq!(
            numbered(&["Lantern 1", "Tide", "Storm"]),
            ["Lantern", "Tide", "Storm"]
        );
        assert_eq!(numbered(&["Lantern 1", "Tide"]), ["Lantern", "Tide"]);
        let manga = ["Lantern 1", "Lantern 2", "Lantern 3"];
        assert_eq!(numbered(&manga), manga);
        assert_eq!(numbered(&["Lantern 1"]), ["Lantern 1"]);
    }

    #[test]
    fn marketing_labels_are_not_part_of_a_title() {
        let title = "The Quiet Harbour (Bestselling Backlist)";
        assert_eq!(tidy_title(title), "The Quiet Harbour");
    }

    #[test]
    fn shouted_titles_sentence_cased() {
        assert!(is_shouted("ANDHRA MAHABHARATAMU (VOL-1)"));
        assert!(!is_shouted("NATO"));
        assert!(!is_shouted("Telugu Bhārati"));
        assert_eq!(recased("ANDHRA MAHABHARATAMU", "te"), "Andhra mahabharatamu");
        assert_eq!(recased("LA CASA AZUL: TOMO II", "es"), "La casa azul: Tomo II");
        assert_eq!(recased("THE HOUSE OF THE WIND", "en"), "The House of the Wind");
        assert_eq!(recased("NOT ALL WITH A CAT", "en"), "Not All with a Cat");
    }

    #[test]
    fn scan_accession_numbers_stripped_from_titles() {
        assert_eq!(tidy_title("10041 vin'ta padyamulu"), "Vin'ta padyamulu");
        assert_eq!(tidy_title("1984 Nineteen eighty-four"), "1984 Nineteen eighty-four");
        assert_eq!(tidy_title("2001 a space odyssey"), "2001 a space odyssey");
        assert_eq!(tidy_title("101 dalmatians"), "101 dalmatians");
    }

    #[test]
    fn omnibus_titles_kept_whole() {
        for title in ["Valloittava vauva / Neiti Järkevä", "Tiloja / Avaruuksia"] {
            assert_eq!(tidy_title(title), title);
        }
        assert_eq!(
            tidy_title("De engelska språkljuden / av Karl S. Hofsø"),
            "De engelska språkljuden"
        );
    }

    #[test]
    fn contents_in_brackets_split_from_the_title() {
        assert_eq!(
            title_and_contents("Night Tales (Night Shift/ Night Shadow)"),
            ("Night Tales", "Night Shift/ Night Shadow")
        );
        let general = title_and_contents("Novels (Night Shift / Night Shadow)");
        assert_eq!(general, ("Night Shift / Night Shadow", ""));
        for title in
            ["Night Tales (Large Print)", "Report (1998/99)", "Either / Or", "Novels"]
        {
            assert_eq!(title_and_contents(title), (title, ""));
        }
    }

    #[test]
    fn slashes_inside_brackets_kept() {
        let title = "A Little Fate (Winter Rose / Witching Hour)";
        assert_eq!(tidy_title(title), title);
    }

    #[test]
    fn cyrillic_languages_told_apart_by_letters_and_words() {
        let detected =
            |text: &str| cyrillic_language(text).map(|language| LANGUAGES[language]);
        assert_eq!(detected("Тіні забутих предків"), Some("uk"));
        assert_eq!(detected("Є люди"), Some("uk"));
        assert_eq!(detected("Българи от старо време"), Some("bg"));
        assert_eq!(detected("Път през годините"), Some("bg"));
        assert_eq!(detected("Човекът, който се смее"), Some("bg"));
        assert_eq!(detected("Тютюн и други разкази"), Some("ru"));
        assert_eq!(detected("Объяснение в любви"), Some("ru"));
        assert_eq!(detected("Подъезд"), Some("ru"));
        assert_eq!(detected("На Дрини ћуприја"), Some("sr"));
        assert_eq!(detected("Проклета авлија"), Some("sr"));
        assert_eq!(detected("Мастер и Маргарита"), Some("ru"));
        assert_eq!(detected("Мёртвые души"), Some("ru"));
        assert_eq!(detected("Бели мугри, ќе дојдат"), None);
        assert_eq!(detected("Шчодры вечар, ўсім"), None);
        let index = |code| Some(crate::language_index(code));
        assert_eq!(detect_language("Тіні забутих предків"), index("uk"));
        assert_eq!(detect_language("На Дрини ћуприја"), index("sr"));
        assert_eq!(detect_language("Ο τελευταίος πειρασμός"), index("el"));
        assert_eq!(detect_language("أولاد حارتنا"), index("ar"));
        assert_eq!(detect_language("بوف کور"), None);
        assert_eq!(detect_language("آگ کا دریا"), None);
        assert_eq!(detect_language("סיפור על אהבה וחושך"), index("he"));
        assert_eq!(detect_language("Na Drini ćuprija"), None);
    }

    #[test]
    fn own_scripts_known_for_the_new_languages() {
        let own =
            |text: &str, code: &str| is_own_script(text, crate::language_index(code));
        let native =
            |text: &str, code: &str| is_native_script(text, crate::language_index(code));
        assert!(
            own("Кобзар", "uk")
                && own("Под игото", "bg")
                && own("На Дрини ћуприја", "sr")
        );
        assert!(own("Ο τελευταίος πειρασμός", "el") && own("أولاد حارتنا", "ar"));
        assert!(own("סיפור על אהבה וחושך", "he"));
        assert!(!own("Kobzar", "uk") && !own("Ho teleutaios peirasmos", "el"));
        assert!(
            !own("Awlād ḥāratinā", "ar") && !own("Кобзар", "el") && !own("Кобзар", "he")
        );
        assert!(!own("Den afrikanske farm", "da"));
        assert!(native("Na Drini ćuprija", "sr") && native("На Дрини ћуприја", "sr"));
        assert!(!native("Кобзар", "ar"));
        for code in ["el", "uk", "bg", "sr", "ar", "he"] {
            assert!(has_own_script(crate::language_index(code)), "{code}");
        }
        assert!(!has_own_script(crate::language_index("hr")));
    }

    #[test]
    fn machine_made_greek_without_accents_recognised() {
        assert!(is_accented_greek("Ο τελευταίος πειρασμός"));
        assert!(is_accented_greek("Ὀδύσσεια"));
        assert!(is_accented_greek("Η ΦΟΝΙΣΣΑ"));
        assert!(is_accented_greek("Το φως"));
        assert!(!is_accented_greek("Ο τελευταιος πειρασμος"));
        assert!(!is_accented_greek("Φ\u{301}ιδια στο σκορπίο"));
        assert!(!is_accented_greek("Ho teleutaios peirasmos"));
    }

    #[test]
    fn registration_groups_and_codes_of_the_new_languages() {
        let language =
            |isbn: &str| isbn_language(isbn).map(|language| LANGUAGES[language]);
        assert_eq!(language("9789600312348"), Some("el"));
        assert_eq!(language("9786181234564"), Some("el"));
        assert_eq!(language("9789660312340"), Some("uk"));
        assert_eq!(language("9786171234567"), Some("uk"));
        assert_eq!(language("9789540901237"), Some("bg"));
        assert_eq!(language("9786191234561"), Some("bg"));
        assert_eq!(language("9789651312342"), Some("he"));
        assert_eq!(language("9788673461236"), None);
        assert_eq!(language("9789770912348"), None);
        assert_eq!(language_bit("scc"), language_bit("srp"));
        assert_ne!(language_bit("srp"), language_bit("hrv"));
        for code in ["gre", "ukr", "bul", "srp", "ara", "heb"] {
            assert!(TARGET_CODES.contains(&code) && language_bit(code) != 0, "{code}");
        }
    }

    #[test]
    fn stop_words_tell_the_new_languages_from_their_neighbours() {
        let foreign = |title: &str, code: &str| {
            is_foreign_title(title, crate::language_index(code))
        };
        assert!(foreign("Война и мир для всех", "uk"));
        assert!(!foreign("Тіні забутих предків та інші твори", "uk"));
        assert!(foreign("The old man and the sea", "el"));
        assert!(!foreign("Ο γέρος και η θάλασσα", "el"));
        assert!(!foreign("Na Drini ćuprija i druge pripovetke", "sr"));
    }

    #[test]
    fn greek_arabic_hebrew_and_ukrainian_tokens_folded() {
        assert_eq!(tokenize("Ο Τελευταίος Πειρασμός"), ["ο", "τελευταιοσ", "πειρασμοσ"]);
        assert_eq!(tokenize("Ὀδύσσεια· ᾠδή"), ["οδυσσεια", "ωδη"]);
        assert_eq!(tokenize("أَوْلَاد حَارَتِنَا"), ["اولاد", "حارتنا"]);
        assert_eq!(tokenize("مدينة مصطفى، إلى"), ["مدينه", "مصطفي", "الي"]);
        assert_eq!(tokenize("كتـــاب"), ["كتاب"]);
        assert_eq!(tokenize("בְּרֵאשִׁית: סיפור"), ["בראשית", "סיפור"]);
        assert_eq!(tokenize("Її Тіні, ґанок"), ["її", "тіні", "ґанок"]);
        assert_eq!(tokenize("На Дрини ћуприја"), ["на", "дрини", "ћуприја"]);
    }
}
