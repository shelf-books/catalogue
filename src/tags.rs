// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::dumps::Book;
use Category::{Accolade, Audience, Form, Genre, Theme, Topic};
use serde::Deserialize;
use serde_json::Value;
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Genre,
    Topic,
    Audience,
    Form,
    Accolade,
    Theme,
}

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Genre => "genre",
            Topic => "topic",
            Audience => "audience",
            Form => "form",
            Accolade => "accolade",
            Theme => "theme",
        }
    }
}

#[derive(Deserialize)]
pub struct Rule {
    pub slug: String,
    pub category: Category,
    pub labels: BTreeMap<String, String>,
    include: Vec<String>,
    exclude: Vec<String>,
    #[serde(default)]
    motifs: Vec<String>,
    #[serde(default)]
    fiction: bool,
    #[serde(default)]
    broader: String,
    /// The tag a theme gives stories, and the one it gives other books.
    #[serde(default)]
    story: String,
    #[serde(default)]
    topic: String,
}

#[derive(Deserialize)]
struct Taxonomy {
    rules: Vec<Rule>,
    themes: Vec<Rule>,
    bisac: BTreeMap<String, Vec<String>>,
}

struct Term {
    theme: u16,
    words: Vec<String>,
    excluding: bool,
}

const TAXONOMY_TEXT: &str = include_str!("tags.json");

static TAXONOMY: LazyLock<Taxonomy> =
    LazyLock::new(|| serde_json::from_str(TAXONOMY_TEXT).expect("valid tags.json"));

const MAX_TAGS: usize = 8;
const RARE_SHARE: u32 = 100;
pub const MAX_THEMES: usize = 3;
const WEAK_TAG_FILL: usize = 3;
const BISAC_WEIGHT: u16 = 2;
const MOTIF_WEIGHT: u16 = 2;
const CLASS_WEIGHT: u16 = 2;
const BAND_WEIGHT: u16 = 3;
const TEEN_SUBJECT_WEIGHT: u16 = 2;
const ADULT_MIN_CLASSIFIED: u16 = 5;
const ADULT_JUVENILE_SHARE: f32 = 0.1;
const YOUNG_JUVENILE_SHARE: f32 = 0.2;
const TEEN_MIN_EDITIONS: u16 = 40;
const CLASS_SHARE: f32 = 0.25;
const RELATIVE_FLOOR: f32 = 0.2;
const RICH_SUBJECTS: usize = 25;
const RICH_TOPIC_SUPPORT: u16 = 3;
const MEMO_LIMIT: usize = 200_000;
const AUTHOR_FILL_SHARE: f32 = 0.7;
const AUTHOR_FILL_MINIMUM: usize = 2;

const STORY_TAGS: [&str; 6] =
    ["fiction", "short-stories", "graphic-novel", "drama", "poetry", "picture-book"];

const ADULT_ONLY_TAGS: [&str; 3] = ["horror", "thriller", "true-crime"];
const YOUNG_TAGS: [&str; 2] = ["picture-book", "middle-grade"];
const HISTORY_TAGS: [&str; 3] = ["history", "biography", "war-history"];
const YOUNG_SUBJECT_TAGS: [&str; 3] = ["childrens", "picture-book", "middle-grade"];

const DEWEY_TOPICS: &[(&str, &str)] = &[
    ("004", "technology"),
    ("005", "technology"),
    ("006", "technology"),
    ("03", "reference"),
    ("1", "philosophy"),
    ("13", "spirituality"),
    ("15", "psychology"),
    ("158", "self-help"),
    ("2", "religion"),
    ("30", "society"),
    ("32", "politics"),
    ("33", "economics"),
    ("34", "law"),
    ("35", "politics"),
    ("355", "war-history"),
    ("36", "society"),
    ("364", "society"),
    ("37", "education"),
    ("38", "economics"),
    ("39", "society"),
    ("398", "folklore"),
    ("4", "language"),
    ("5", "science"),
    ("51", "mathematics"),
    ("577", "nature"),
    ("58", "nature"),
    ("59", "nature"),
    ("6", "technology"),
    ("61", "health"),
    ("635", "nature"),
    ("636", "nature"),
    ("639", "nature"),
    ("64", ""),
    ("641", "cooking"),
    ("649", "parenting"),
    ("65", "business"),
    ("7", "art"),
    ("78", "music"),
    ("791", ""),
    ("793", ""),
    ("794", ""),
    ("795", ""),
    ("796", "sports"),
    ("797", "sports"),
    ("798", "sports"),
    ("799", "sports"),
    ("9", "history"),
    ("91", "travel"),
    ("92", "biography"),
    ("929", "history"),
    ("94053", "war-history"),
    ("94054", "war-history"),
    ("97370", "war-history"),
];

const UDC_TOPICS: &[(&str, &str)] = &[
    ("004", "technology"),
    ("03", "reference"),
    ("1", "philosophy"),
    ("13", "spirituality"),
    ("159", "psychology"),
    ("2", "religion"),
    ("30", "society"),
    ("31", "society"),
    ("32", "politics"),
    ("33", "economics"),
    ("34", "law"),
    ("35", "politics"),
    ("355", "war-history"),
    ("36", "society"),
    ("37", "education"),
    ("39", "society"),
    ("398", "folklore"),
    ("5", "science"),
    ("51", "mathematics"),
    ("58", "nature"),
    ("59", "nature"),
    ("6", "technology"),
    ("61", "health"),
    ("635", "nature"),
    ("641", "cooking"),
    ("65", "business"),
    ("7", "art"),
    ("64", ""),
    ("641", "cooking"),
    ("78", "music"),
    ("79", ""),
    ("796", "sports"),
    ("80", "language"),
    ("81", "language"),
    ("91", "travel"),
    ("929", "biography"),
    ("93", "history"),
    ("94", "history"),
];

/// Library of Congress classes. Literature is left out: it holds novels and studies alike.
const LC_TOPICS: &[(&str, &str)] = &[
    ("ae", "reference"),
    ("ag", "reference"),
    ("b", "philosophy"),
    ("bf", "psychology"),
    ("bl", "religion"),
    ("bm", "religion"),
    ("bp", "religion"),
    ("bq", "religion"),
    ("br", "religion"),
    ("bs", "religion"),
    ("bt", "religion"),
    ("bv", "religion"),
    ("bx", "religion"),
    ("c", "history"),
    ("ct", "biography"),
    ("d", "history"),
    ("e", "history"),
    ("f", "history"),
    ("g", "travel"),
    ("gb", "science"),
    ("gc", "science"),
    ("ge", "nature"),
    ("gf", "society"),
    ("gn", "society"),
    ("gr", "folklore"),
    ("gt", "society"),
    ("gv", "sports"),
    ("h", "economics"),
    ("hf5", "business"),
    ("hg", "business"),
    ("hm", "society"),
    ("hn", "society"),
    ("hq", "society"),
    ("hs", "society"),
    ("ht", "society"),
    ("hv", "society"),
    ("hx", "politics"),
    ("j", "politics"),
    ("k", "law"),
    ("l", "education"),
    ("m", "music"),
    ("n", "art"),
    ("p", "language"),
    ("pa", ""),
    ("pg", ""),
    ("ph", ""),
    ("pj", ""),
    ("pk", ""),
    ("pl", ""),
    ("pm", ""),
    ("pn", ""),
    ("pq", ""),
    ("pr", ""),
    ("ps", ""),
    ("pt", ""),
    ("pz", ""),
    ("q", "science"),
    ("qa", "mathematics"),
    ("qa76", "technology"),
    ("qh", "nature"),
    ("qk", "nature"),
    ("ql", "nature"),
    ("qm", "health"),
    ("qp", "health"),
    ("r", "health"),
    ("s", "nature"),
    ("t", "technology"),
    ("tr", "art"),
    ("tt", "art"),
    ("tx", ""),
    ("tx6", "cooking"),
    ("tx7", "cooking"),
    ("tx8", "cooking"),
    ("u", "war-history"),
    ("v", "war-history"),
    ("z", "reference"),
];
const LC_LETTERS: usize = 3;

const BAD_SUBJECTS: &[&str] = &[
    "periodicals",
    "government publications",
    "dissertations",
    "congresses",
    "bibliography",
    "abstracts",
    "statistics",
    "indexes",
    "yearbooks",
    "directories",
    "law reports",
    "legislation",
    "patents",
    "standards",
    "specifications",
    "examinations",
    "outlines, syllabi",
    "notation",
    "registers",
    "tables",
];

const UNREADABLE_FORMATS: &[&str] =
    &["microform", "microfilm", "microfiche", "thesis", "manuscript", "cd-rom"];

const IGNORED_PREFIXES: &[&str] = &[
    "nyt:",
    "award:",
    "series:",
    "collectionid:",
    "reading level",
    "accelerated reader",
    "open library",
    "internet archive",
    "open_syllabus",
    "long now manual",
    "/tags/",
];
const IGNORED_PHRASES: &[&str] =
    &["adaptations", "study guides", "study and teaching", "examinations"];

const SPECIFIC: &[&str] = &[
    "contemporary-romance",
    "historical-romance",
    "regency-romance",
    "epic-fantasy",
    "urban-fantasy",
    "space-opera",
    "dystopian",
    "cozy-mystery",
    "literary-fiction",
    "true-crime",
];

const TEEN_BANDS: &[&str] = &[
    "children: young adult",
    "(young adult)",
    "children's 12-up",
    "children's books - young adult",
    "children's books/young adult",
    "young adult fiction",
    "young adult literature",
    "children's audio - young adult",
    "spanish: young adult",
];
const KID_BANDS: &[&str] = &[
    "children's books/ages",
    "children's books/baby",
    "children: preschool",
    "children's 4-8",
    "children's 9-12",
    "children's baby",
    "preschool picture",
    "children's audio - 4-8",
    "children's audio - 9-12",
    "children: grades",
];
const PICTURE_BANDS: &[&str] = &[
    "picturebooks",
    "baby-preschool",
    "children: preschool",
    "preschool picture",
    "boardbooks",
    "children's baby",
];

thread_local! {
    static MEMO: RefCell<HashMap<String, Vec<u8>>> = RefCell::new(HashMap::new());
}

static THEME_TERMS: LazyLock<HashMap<String, Vec<Term>>> = LazyLock::new(|| {
    let mut index: HashMap<String, Vec<Term>> = HashMap::new();
    for (theme, rule) in themes().iter().enumerate() {
        let included = rule.include.iter().map(|text| (text, false));
        let excluded = rule.exclude.iter().map(|text| (text, true));
        for (text, excluding) in included.chain(excluded) {
            let words = words(text);
            let Some(first) = words.first() else {
                continue;
            };
            let term = Term { theme: theme as u16, words: words.clone(), excluding };
            index.entry(first.clone()).or_default().push(term);
        }
    }
    index
});

pub fn rules() -> &'static [Rule] {
    &TAXONOMY.rules
}

pub fn themes() -> &'static [Rule] {
    &TAXONOMY.themes
}

/// The number of a theme among the tags of a language, which it follows.
pub fn theme_tag(theme: u16) -> u32 {
    rules().len() as u32 + u32::from(theme)
}

pub fn theme_of(tag: u32) -> Option<u16> {
    let theme = tag.checked_sub(rules().len() as u32)?;
    ((theme as usize) < themes().len()).then_some(theme as u16)
}

pub fn tag(slug: &str) -> u8 {
    rules().iter().position(|rule| rule.slug == slug).expect("known slug") as u8
}

pub fn slug(tag: u8) -> &'static str {
    &rules()[tag as usize].slug
}

pub fn category(tag: u8) -> Category {
    rules()[tag as usize].category
}

fn broader(number: u8) -> Option<u8> {
    let slug = &rules()[usize::from(number)].broader;
    (!slug.is_empty()).then(|| tag(slug))
}

/// Gives the broader tag to the books of a language that has few books with a narrow one
/// next to many with the broader, like `middle-grade` beside `childrens`.
pub fn fold_rare(editions: &mut [crate::model::Edition]) {
    let mut counts: HashMap<(u8, u8), u32> = HashMap::new();
    for edition in editions.iter() {
        for &number in &edition.tags {
            *counts.entry((edition.language, number)).or_default() += 1;
        }
    }
    let count = |language: u8, number: u8| counts.get(&(language, number)).copied();
    let folded = |language: u8, number: u8| match broader(number) {
        Some(wider)
            if count(language, number).unwrap_or(0) * RARE_SHARE
                < count(language, wider).unwrap_or(0) =>
        {
            wider
        }
        _ => number,
    };
    for edition in editions {
        let mut kept: Vec<u8> = Vec::with_capacity(edition.tags.len());
        for number in edition.tags.iter().map(|&number| folded(edition.language, number))
        {
            if !kept.contains(&number) {
                kept.push(number);
            }
        }
        edition.tags = kept;
    }
}

pub fn is_genre_like(tag: u8) -> bool {
    matches!(category(tag), Genre | Audience | Form)
        && !matches!(slug(tag), "fiction" | "nonfiction")
}

pub fn is_bad_subject(subject: &str) -> bool {
    let lowered = subject.trim().to_ascii_lowercase();
    BAD_SUBJECTS.iter().any(|bad| lowered.ends_with(bad))
}

pub fn is_unreadable(format: &str) -> bool {
    let lowered = format.to_ascii_lowercase();
    UNREADABLE_FORMATS.iter().any(|bad| lowered.contains(bad))
}

fn genre_pack(slug: &str) -> Option<&'static str> {
    match slug {
        "fantasy" | "epic-fantasy" | "urban-fantasy" | "paranormal" => Some("fantasy"),
        "science-fiction" | "space-opera" | "dystopian" => Some("scifi"),
        "mystery" | "cozy-mystery" | "thriller" | "crime" => Some("mystery"),
        "romance" | "regency-romance" | "contemporary-romance" | "historical-romance" => {
            Some("romance")
        }
        "nonfiction" => Some("nonfiction"),
        _ => None,
    }
}

fn form_pack(slug: &str) -> Option<&'static str> {
    match slug {
        "graphic-novel" => Some("comics"),
        "poetry" | "drama" => Some("poetry"),
        _ => None,
    }
}

pub fn parent_pack(pack: &str) -> Option<&'static str> {
    match pack {
        "comics" | "poetry" | "other" => Some("general"),
        "history" | "science" | "society" | "arts" => Some("nonfiction"),
        _ => None,
    }
}

fn topic_pack(slug: &str) -> Option<&'static str> {
    match slug {
        "science" | "technology" | "mathematics" | "nature" | "health" => Some("science"),
        "society" | "politics" | "economics" | "business" | "law" | "education"
        | "psychology" | "philosophy" | "religion" | "spirituality" | "self-help"
        | "parenting" => Some("society"),
        "art" | "music" | "cooking" | "travel" | "sports" | "language" | "reference"
        | "literary-criticism" | "humor" => Some("arts"),
        _ => None,
    }
}

pub fn pack_slug(tags: &[u8]) -> &'static str {
    let slugs: Vec<&str> = tags.iter().map(|&tag| slug(tag)).collect();
    let adult = slugs.iter().any(|slug| ADULT_ONLY_TAGS.contains(slug));
    let young = slugs.iter().any(|slug| YOUNG_TAGS.contains(slug));
    if young || !adult && slugs.contains(&"childrens") {
        return "kids";
    }
    if slugs.contains(&"young-adult") {
        return "young-adult";
    }
    let pack = slugs
        .iter()
        .find_map(|slug| genre_pack(slug))
        .or_else(|| slugs.iter().find_map(|slug| form_pack(slug)))
        .unwrap_or("general");
    let historical = slugs.iter().any(|slug| HISTORY_TAGS.contains(slug));
    match pack {
        "nonfiction" if historical => "history",
        "nonfiction" => slugs.iter().find_map(|slug| topic_pack(slug)).unwrap_or(pack),
        "general" if slugs.is_empty() => "other",
        _ => pack,
    }
}

pub fn fill_author_tags(books: &mut [Book]) {
    let fiction = tag("fiction");
    let nonfiction = tag("nonfiction");
    let is_shelved = |book: &Book| book.tags.iter().any(|&tag| is_genre_like(tag));
    let mut order: Vec<usize> =
        (0..books.len()).filter(|&index| !books[index].authors.is_empty()).collect();
    order.sort_by_key(|&index| books[index].authors[0]);
    let mut fills: Vec<(usize, Vec<u8>)> = Vec::new();
    for group in order.chunk_by(|&a, &b| books[a].authors[0] == books[b].authors[0]) {
        let shelved: Vec<usize> =
            group.iter().copied().filter(|&i| is_shelved(&books[i])).collect();
        if shelved.len() < AUTHOR_FILL_MINIMUM || shelved.len() == group.len() {
            continue;
        }
        let mut counts: HashMap<u8, usize> = HashMap::new();
        for &index in &shelved {
            let borrowable = books[index].tags.iter().filter(|&&tag| {
                is_genre_like(tag) && category(tag) != Form || tag == fiction
            });
            borrowable.for_each(|&tag| *counts.entry(tag).or_default() += 1);
        }
        let needed = AUTHOR_FILL_SHARE * shelved.len() as f32;
        let mut shared: Vec<(usize, u8)> = counts
            .into_iter()
            .filter(|&(_, count)| count as f32 >= needed)
            .map(|(tag, count)| (count, tag))
            .collect();
        shared.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        for &index in group {
            let book = &books[index];
            let decided =
                book.tags.iter().any(|&tag| tag == fiction || tag == nonfiction);
            if decided || is_shelved(book) {
                continue;
            }
            let borrowed: Vec<u8> = shared
                .iter()
                .map(|&(_, tag)| tag)
                .filter(|&tag| !book.tags.contains(&tag))
                .filter(|&tag| book.tags.is_empty() || category(tag) != Audience)
                .collect();
            if borrowed.iter().any(|&tag| is_genre_like(tag)) {
                fills.push((index, borrowed));
            }
        }
    }
    for (index, borrowed) in fills {
        books[index].tags.extend(borrowed);
    }
}

#[derive(
    Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Classes {
    pub classified: u16,
    pub picture: u16,
    pub juvenile: u16,
    pub comics: u16,
    pub poetry: u16,
    pub drama: u16,
    pub kid: u16,
    pub teen: u16,
    pub young_picture: u16,
    #[serde(default)]
    pub fiction: u16,
    #[serde(default)]
    pub topic: Option<u8>,
}

impl Classes {
    pub fn absorb(&mut self, other: Classes) {
        self.classified = self.classified.saturating_add(other.classified);
        self.picture = self.picture.saturating_add(other.picture);
        self.juvenile = self.juvenile.saturating_add(other.juvenile);
        self.comics = self.comics.saturating_add(other.comics);
        self.poetry = self.poetry.saturating_add(other.poetry);
        self.drama = self.drama.saturating_add(other.drama);
        self.kid = self.kid.saturating_add(other.kid);
        self.teen = self.teen.saturating_add(other.teen);
        self.young_picture = self.young_picture.saturating_add(other.young_picture);
        self.fiction = self.fiction.saturating_add(other.fiction);
        self.topic = self.topic.or(other.topic);
    }

    fn share(&self, count: u16) -> f32 {
        count as f32 / self.classified.max(1) as f32
    }
}

fn lowercase_strings<'a>(
    edition: &'a Value,
    field: &str,
) -> impl Iterator<Item = String> + 'a {
    edition
        .get(field)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|text| text.trim().to_ascii_lowercase())
}

fn class_number(code: &str, prefix: &str) -> Option<u32> {
    let rest = code.strip_prefix(prefix)?.trim_start();
    let digits =
        rest.find(|character: char| !character.is_ascii_digit()).unwrap_or(rest.len());
    rest[..digits].parse().ok()
}

fn longest_prefix(code: &str, topics: &[(&str, &str)]) -> Option<u8> {
    let matching = topics.iter().filter(|(prefix, _)| code.starts_with(prefix));
    let longest = matching.max_by_key(|(prefix, _)| prefix.len());
    longest.filter(|(_, slug)| !slug.is_empty()).map(|&(_, slug)| tag(slug))
}

fn class_topic(code: &str, topics: &[(&str, &str)]) -> Option<u8> {
    let code = code.trim().trim_start_matches(['[', '(']);
    let digits: String = code
        .chars()
        .take_while(|character| *character != ':')
        .filter(char::is_ascii_digit)
        .collect();
    if !code.starts_with(|character: char| character.is_ascii_digit()) {
        return None;
    }
    longest_prefix(&digits, topics)
}

/// The topic of a call number like `QA76.73 .P98`.
pub fn lc_topic(code: &str) -> Option<u8> {
    let code = code.trim().to_ascii_lowercase().replace(' ', "");
    let letters = code.bytes().take_while(u8::is_ascii_lowercase).count();
    let is_numbered = code.as_bytes().get(letters).is_some_and(u8::is_ascii_digit);
    let is_class = (1..=LC_LETTERS).contains(&letters) && is_numbered;
    is_class.then(|| longest_prefix(&code, LC_TOPICS)).flatten()
}

/// Whether a Dewey number like `813.54` is literature of `form`: 1 poetry, 2 drama,
/// 3 fiction. General studies have `09` further on, those of one author do not.
fn is_dewey_literature(code: &str, form: char) -> bool {
    let digits: String = code.chars().filter(char::is_ascii_digit).collect();
    let is_literature =
        code.starts_with('8') && matches!(digits.chars().nth(1), Some('1'..='8'));
    is_literature && digits.chars().nth(2) == Some(form) && !digits[3..].contains("09")
}

pub fn dewey_topic(code: &str) -> Option<u8> {
    class_topic(code, DEWEY_TOPICS)
}

pub fn udc_topic(code: &str) -> Option<u8> {
    class_topic(code, UDC_TOPICS)
}

pub fn classes_of(edition: &Value) -> Classes {
    let mut classes = Classes::default();
    for code in lowercase_strings(edition, "dewey_decimal_class") {
        classes.classified += 1;
        classes.topic = classes.topic.or(dewey_topic(&code));
        classes.picture += u16::from(code == "[e]" || code == "e");
        classes.juvenile += u16::from(code == "[fic]" || code.starts_with('j'));
        classes.comics += u16::from(code.starts_with("741.5"));
        classes.poetry += u16::from(is_dewey_literature(&code, '1'));
        classes.drama += u16::from(is_dewey_literature(&code, '2'));
        classes.fiction += u16::from(is_dewey_literature(&code, '3'));
    }
    for code in lowercase_strings(edition, "lc_classifications") {
        classes.classified += 1;
        classes.topic = classes.topic.or(lc_topic(&code));
        classes.juvenile +=
            u16::from(class_number(&code, "pz").is_some_and(|number| number >= 5));
        let comics = class_number(&code, "pn")
            .is_some_and(|number| (6700..6800).contains(&number));
        classes.comics += u16::from(comics);
    }
    let bands: Vec<String> = lowercase_strings(edition, "subjects").collect();
    let has_band = |markers: &[&str]| {
        bands.iter().any(|band| markers.iter().any(|marker| band.contains(marker)))
    };
    classes.teen = u16::from(has_band(TEEN_BANDS));
    classes.kid = u16::from(classes.teen == 0 && has_band(KID_BANDS));
    classes.young_picture = u16::from(has_band(PICTURE_BANDS));
    classes
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut from = 0;
    while let Some(offset) = haystack[from..].find(needle) {
        let start = from + offset;
        let mut end = start + needle.len();
        if bytes.get(end) == Some(&b's') {
            end += 1;
        }
        let opens = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let closes = end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if opens && closes {
            return true;
        }
        from = start + needle.len();
    }
    false
}

impl Rule {
    fn is_excluded(&self, subject: &str) -> bool {
        self.exclude.iter().any(|bad| contains_word(subject, bad))
    }

    fn matches(&self, subject: &str) -> bool {
        !self.is_excluded(subject)
            && self.include.iter().any(|good| contains_word(subject, good))
    }

    fn matches_motif(&self, subject: &str) -> bool {
        !self.is_excluded(subject)
            && self.motifs.iter().any(|motif| contains_word(subject, motif))
    }
}

fn motif_tags(subject: &str) -> impl Iterator<Item = u8> {
    rules()
        .iter()
        .enumerate()
        .filter(move |(_, rule)| rule.matches_motif(subject))
        .map(|(id, _)| id as u8)
}

fn rule_tags(subject: &str) -> Vec<u8> {
    MEMO.with_borrow_mut(|memo| {
        if let Some(tags) = memo.get(subject) {
            return tags.clone();
        }
        if memo.len() > MEMO_LIMIT {
            memo.clear();
        }
        let tags: Vec<u8> = rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.matches(subject))
            .map(|(id, _)| id as u8)
            .collect();
        memo.insert(subject.to_string(), tags.clone());
        tags
    })
}

fn is_ignored(subject: &str) -> bool {
    IGNORED_PREFIXES.iter().any(|prefix| subject.starts_with(prefix))
        || IGNORED_PHRASES.iter().any(|phrase| subject.contains(phrase))
}

fn is_teen_reading_level(subject: &str) -> bool {
    subject
        .strip_prefix("reading level-grade ")
        .and_then(|grade| grade.trim().parse::<u8>().ok())
        .is_some_and(|grade| (9..=12).contains(&grade))
}

fn bisac_path(subject: &str) -> Option<String> {
    if subject.contains(" / ") {
        return Some(subject.split('/').map(str::trim).collect::<Vec<_>>().join(", "));
    }
    let prefixed = ["fiction, ", "juvenile fiction, ", "young adult fiction, "]
        .iter()
        .any(|prefix| subject.starts_with(prefix));
    prefixed.then(|| subject.split(',').map(str::trim).collect::<Vec<_>>().join(", "))
}

fn bisac_tags(path: &str) -> Vec<u8> {
    let mut tags: Vec<u8> = TAXONOMY
        .bisac
        .iter()
        .filter(|(prefix, _)| {
            path == *prefix
                || path.starts_with(*prefix) && path[prefix.len()..].starts_with(", ")
        })
        .flat_map(|(_, slugs)| slugs.iter().map(|slug| tag(slug)))
        .collect();
    tags.sort_unstable();
    tags.dedup();
    tags
}

#[derive(Default, Clone)]
struct Support(Vec<(u8, u16)>);

impl Support {
    fn add(&mut self, tag: u8, weight: u16) {
        match self.0.iter_mut().find(|(known, _)| *known == tag) {
            Some(entry) => entry.1 += weight,
            None => self.0.push((tag, weight)),
        }
    }

    fn of(&self, slug: &str) -> u16 {
        let wanted = tag(slug);
        self.0.iter().find(|(known, _)| *known == wanted).map_or(0, |entry| entry.1)
    }

    fn add_subject(&mut self, subject: &str) {
        let bisac = bisac_path(subject).map(|path| bisac_tags(&path)).unwrap_or_default();
        if !bisac.is_empty() {
            bisac.into_iter().for_each(|found| self.add(found, BISAC_WEIGHT));
            return;
        }
        let teen = tag("young-adult");
        for found in rule_tags(subject) {
            let weight = if found == teen { TEEN_SUBJECT_WEIGHT } else { 1 };
            self.add(found, weight);
        }
    }
}

#[derive(PartialEq)]
enum Reader {
    Unknown,
    Adult,
    Kids,
    Teens,
}

fn reader_of(classes: &Classes, editions: u16) -> Reader {
    let juvenile_share = classes.share(classes.juvenile);
    if classes.classified >= ADULT_MIN_CLASSIFIED && juvenile_share < ADULT_JUVENILE_SHARE
    {
        return Reader::Adult;
    }
    if classes.classified > 0 && juvenile_share < YOUNG_JUVENILE_SHARE {
        return Reader::Unknown;
    }
    if classes.kid > classes.teen {
        return Reader::Kids;
    }
    let unbanded_teen = classes.kid == 0 && editions >= TEEN_MIN_EDITIONS;
    if classes.teen > classes.kid || unbanded_teen && classes.classified > 0 {
        return Reader::Teens;
    }
    Reader::Unknown
}

fn class_tags(classes: &Classes) -> Vec<u8> {
    [
        (classes.picture, "picture-book"),
        (classes.juvenile, "childrens"),
        (classes.comics, "graphic-novel"),
        (classes.poetry, "poetry"),
        (classes.drama, "drama"),
    ]
    .into_iter()
    .filter(|(count, _)| classes.share(*count) >= CLASS_SHARE)
    .map(|(_, slug)| tag(slug))
    .collect()
}

fn reader_tags(classes: &Classes, reader: &Reader) -> Vec<u8> {
    let picture = classes.young_picture > 0 && classes.young_picture * 4 >= classes.kid;
    match reader {
        Reader::Kids if picture => vec![tag("childrens"), tag("picture-book")],
        Reader::Kids => vec![tag("childrens")],
        Reader::Teens => vec![tag("young-adult")],
        _ => Vec::new(),
    }
}

fn resolve_reader(chosen: Vec<u8>, reader: &Reader, evidence: &Support) -> Vec<u8> {
    let teen_evidence = evidence.of("young-adult") > evidence.of("childrens");
    let dropped: &[&str] = match reader {
        Reader::Adult => &["childrens", "young-adult", "picture-book"],
        Reader::Kids => &["young-adult"],
        Reader::Teens => &["childrens", "picture-book"],
        Reader::Unknown if teen_evidence => &["childrens", "picture-book"],
        Reader::Unknown => &[],
    };
    let mut kept: Vec<u8> =
        chosen.into_iter().filter(|&found| !dropped.contains(&slug(found))).collect();
    let teen = tag("young-adult");
    if *reader == Reader::Unknown && teen_evidence && !kept.contains(&teen) {
        kept.push(teen);
    }
    kept
}

fn with_nonfiction(mut chosen: Vec<u8>) -> Vec<u8> {
    let storytelling = ["fiction", "nonfiction", "poetry", "drama", "graphic-novel"];
    let has_story = chosen.iter().any(|&found| storytelling.contains(&slug(found)));
    let has_topic = chosen.iter().any(|&found| category(found) == Topic);
    if has_topic && !has_story {
        chosen.push(tag("nonfiction"));
    }
    chosen
}

fn is_specific(tag: u8) -> bool {
    SPECIFIC.contains(&slug(tag))
}

fn is_supported(tag: u8, count: u16, fiction: u16, rich: bool) -> bool {
    if category(tag) == Topic && rich && count < RICH_TOPIC_SUPPORT {
        return is_specific(tag) && count >= 2;
    }
    let adaptation = matches!(slug(tag), "graphic-novel" | "drama");
    !(adaptation && fiction >= 3 && count < 3)
}

fn select_supported(mut support: Vec<(u8, u16)>, fiction: u16, rich: bool) -> Vec<u8> {
    support.retain(|&(found, count)| is_supported(found, count, fiction, rich));
    let is_form = |found: u8| matches!(slug(found), "fiction" | "nonfiction");
    let ranked = support.iter().find(|&&(found, _)| !is_form(found));
    let top = ranked.map_or(0, |entry| entry.1);
    let floor = (RELATIVE_FLOOR * top as f32).ceil() as u16;
    support.retain(|&(found, count)| {
        let exempt = matches!(slug(found), "fiction" | "classics") || is_specific(found);
        exempt || count >= floor
    });
    let mut strong: Vec<u8> = support
        .iter()
        .filter(|&&(found, count)| count >= 2 || is_specific(found))
        .map(|&(found, _)| found)
        .collect();
    if strong.len() >= 2 {
        let has_genre = strong.iter().any(|&found| category(found) == Genre);
        let genre = support.iter().find(|&&(found, _)| category(found) == Genre);
        strong.extend(genre.filter(|_| fiction > 0 && !has_genre).map(|entry| entry.0));
        let kept = |found: u8| category(found) == Audience || slug(found) == "fiction";
        let weak = support.iter().map(|entry| entry.0).filter(|&found| kept(found));
        strong.extend(weak.filter(|found| !strong.contains(found)).collect::<Vec<_>>());
        return strong.into_iter().take(MAX_TAGS).collect();
    }
    let fill = strong.len().clamp(WEAK_TAG_FILL, MAX_TAGS);
    support.iter().take(fill).map(|&(found, _)| found).collect()
}

/// What the strongest themes say of a book whose subjects name no genre or topic.
fn implied_tags(themes: &[(u16, u8)], is_story: bool) -> impl Iterator<Item = u8> {
    let rules = themes
        .iter()
        .take(MAX_THEMES)
        .map(|&(theme, _)| &self::themes()[usize::from(theme)]);
    let slugs = rules.map(move |rule| if is_story { &rule.story } else { &rule.topic });
    slugs.filter(|slug| !slug.is_empty()).map(|slug| tag(slug))
}

pub fn confident_tags<'a>(
    subjects: impl Iterator<Item = &'a str>,
    themes: &[(u16, u8)],
    classes: &Classes,
    editions: u16,
) -> Vec<u8> {
    let mut support = Support::default();
    let mut seen: Vec<String> = Vec::new();
    for subject in subjects {
        let normalized = subject.trim().trim_matches('"').to_lowercase();
        if seen.contains(&normalized) {
            continue;
        }
        if is_teen_reading_level(&normalized) {
            support.add(tag("young-adult"), 1);
        }
        if is_ignored(&normalized) {
            continue;
        }
        support.add_subject(&normalized);
        seen.push(normalized);
    }
    let reader = reader_of(classes, editions);
    let young = reader == Reader::Kids
        || classes.picture > 0
        || YOUNG_SUBJECT_TAGS.iter().any(|slug| support.of(slug) > 0);
    if support.of("fiction") > 0 {
        let motifs = seen.iter().flat_map(|subject| motif_tags(subject));
        let fitting =
            motifs.filter(|&found| !young || !ADULT_ONLY_TAGS.contains(&slug(found)));
        fitting.for_each(|found| support.add(found, MOTIF_WEIGHT));
    }
    class_tags(classes).into_iter().for_each(|found| support.add(found, CLASS_WEIGHT));
    let is_studied = support
        .0
        .iter()
        .any(|&(found, _)| category(found) == Topic || slug(found) == "nonfiction");
    if !is_studied && classes.share(classes.fiction) >= CLASS_SHARE {
        support.add(tag("fiction"), CLASS_WEIGHT);
    }
    if support.of("fiction") == 0 {
        classes.topic.into_iter().for_each(|found| support.add(found, CLASS_WEIGHT));
    }
    let is_subject = |found: u8| matches!(category(found), Genre | Topic);
    let is_story = support.of("fiction") > 0;
    let is_unclear = young && !is_story && support.of("nonfiction") == 0;
    if !is_unclear && !support.0.iter().any(|&(found, _)| is_subject(found)) {
        let implied = implied_tags(themes, is_story);
        let fitting =
            implied.filter(|&found| !young || !ADULT_ONLY_TAGS.contains(&slug(found)));
        fitting.for_each(|found| support.add(found, MOTIF_WEIGHT));
    }
    for found in reader_tags(classes, &reader) {
        support.add(found, BAND_WEIGHT);
    }
    support.0.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let fiction = support.of("fiction");
    let chosen =
        select_supported(support.0.clone(), fiction, seen.len() >= RICH_SUBJECTS);
    let chosen = with_nonfiction(resolve_reader(chosen, &reader, &support));
    exclusive(chosen, &support)
}

fn exclusive(chosen: Vec<u8>, support: &Support) -> Vec<u8> {
    let has = |slug: &str| chosen.contains(&tag(slug));
    let mut dropped: Vec<&str> = Vec::new();
    if has("graphic-novel") {
        dropped.push("picture-book");
    }
    if has("fiction") && has("nonfiction") {
        let fictional = support.of("fiction") >= support.of("nonfiction");
        dropped.push(if fictional { "nonfiction" } else { "fiction" });
    }
    chosen.into_iter().filter(|&found| !dropped.contains(&slug(found))).collect()
}

pub fn words(text: &str) -> Vec<String> {
    let folded: String = text
        .nfkd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .map(|character| if character.is_alphanumeric() { character } else { ' ' })
        .collect();
    folded.split_whitespace().map(str::to_string).collect()
}

fn starts_with_term(heading: &[String], term: &[String]) -> bool {
    let Some((last, head)) = term.split_last() else {
        return false;
    };
    let Some(word) = heading.get(head.len()) else {
        return false;
    };
    heading[..head.len()] == *head
        && (word == last || word.strip_suffix('s') == Some(last))
}

pub fn heading_themes(heading: &str) -> Vec<u16> {
    if is_ignored(&heading.trim().to_lowercase()) {
        return Vec::new();
    }
    let words = words(heading);
    let mut found: Vec<(u16, bool)> = Vec::new();
    for start in 0..words.len() {
        let word = words[start].as_str();
        for key in [Some(word), word.strip_suffix('s')].into_iter().flatten() {
            let terms = THEME_TERMS.get(key).into_iter().flatten();
            let matching =
                terms.filter(|term| starts_with_term(&words[start..], &term.words));
            found.extend(matching.map(|term| (term.theme, term.excluding)));
        }
    }
    let excluded: Vec<u16> = found.iter().filter(|hit| hit.1).map(|hit| hit.0).collect();
    let mut themes: Vec<u16> = found
        .into_iter()
        .filter(|&(theme, excluding)| !excluding && !excluded.contains(&theme))
        .map(|(theme, _)| theme)
        .collect();
    themes.sort_unstable();
    themes.dedup();
    themes
}

pub fn themes_of<S: AsRef<str>>(headings: impl IntoIterator<Item = S>) -> Vec<u16> {
    let mut themes: Vec<u16> = headings
        .into_iter()
        .flat_map(|heading| heading_themes(heading.as_ref()))
        .collect();
    themes.sort_unstable();
    themes.dedup();
    themes
}

/// Themes with how many distinct headings or library records name them.
pub fn theme_support<'a>(
    subjects: impl Iterator<Item = &'a str>,
    records: &[u16],
) -> Vec<(u16, u8)> {
    let mut headings: Vec<String> =
        subjects.map(|subject| subject.trim().to_lowercase()).collect();
    headings.sort_unstable();
    headings.dedup();
    let mut support: Vec<(u16, u8)> = Vec::new();
    let found = headings.iter().flat_map(|heading| heading_themes(heading));
    for theme in found.chain(records.iter().copied()) {
        match support.iter_mut().find(|(known, _)| *known == theme) {
            Some(entry) => entry.1 = entry.1.saturating_add(1),
            None => support.push((theme, 1)),
        }
    }
    support
}

/// Orders each book's themes by support, then rarest first across the books.
pub fn rank_themes(books: &mut [Book]) {
    let mut counts = vec![0u32; themes().len()];
    let found = books.iter().flat_map(|book| book.themes.iter());
    found.for_each(|&(theme, _)| counts[theme as usize] += 1);
    for book in books.iter_mut() {
        book.themes.sort_by_key(|&(theme, support)| {
            (Reverse(support), counts[theme as usize], theme)
        });
    }
}

fn is_story(tags: &[u8]) -> bool {
    tags.iter().any(|&tag| category(tag) == Genre || STORY_TAGS.contains(&slug(tag)))
}

/// The themes a book shows: the strongest few, story-only themes only on stories.
pub fn chosen_themes(tags: &[u8], themes: &[(u16, u8)]) -> Vec<u16> {
    let story = is_story(tags);
    themes
        .iter()
        .map(|&(theme, _)| theme)
        .filter(|&theme| story || !self::themes()[theme as usize].fiction)
        .take(MAX_THEMES)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rare_narrow_tags_fold_into_their_broader_tag() {
        let (young, kids) = (tag("middle-grade"), tag("childrens"));
        let edition = |language: u8, tags: Vec<u8>| crate::model::Edition {
            language,
            tags,
            ..crate::model::Edition::default()
        };
        let mut editions: Vec<crate::model::Edition> =
            (0..200).map(|_| edition(1, vec![kids])).collect();
        editions.push(edition(1, vec![young, kids]));
        editions.push(edition(1, vec![young]));
        editions.push(edition(0, vec![young]));
        editions.push(edition(0, vec![kids]));
        fold_rare(&mut editions);
        assert_eq!(editions[200].tags, [kids]);
        assert_eq!(editions[201].tags, [kids]);
        assert_eq!(editions[202].tags, [young]);
        for rule in rules().iter().filter(|rule| !rule.broader.is_empty()) {
            assert!(
                rules().iter().any(|wider| wider.slug == rule.broader),
                "{}",
                rule.slug
            );
        }
    }

    #[test]
    fn every_tag_labelled_in_every_catalogue_language() {
        for rule in rules().iter().chain(themes()) {
            for language in crate::LANGUAGES {
                assert!(rule.labels.contains_key(language), "{} {language}", rule.slug);
            }
        }
    }

    #[test]
    fn class_topics_tag_only_nonfiction() {
        let classes = Classes { topic: dewey_topic("944.04"), ..Classes::default() };
        let history = confident_tags(["France"].into_iter(), &[], &classes, 1);
        assert!(history.contains(&tag("history")));
        let novel = confident_tags(["France -- Fiction"].into_iter(), &[], &classes, 1);
        assert!(!novel.contains(&tag("history")));
        assert_eq!(dewey_topic("641.5945").map(slug), Some("cooking"));
        assert_eq!(dewey_topic("Fic"), None);
        assert_eq!(dewey_topic("793.932"), None);
        assert_eq!(udc_topic("-053.2"), None);
        assert_eq!(lc_topic("QA76.73 .P98").map(slug), Some("technology"));
        assert_eq!(lc_topic("QA 273").map(slug), Some("mathematics"));
        assert_eq!(lc_topic("PS3552.A33"), None);
        assert_eq!(lc_topic("MLCS 92/1234"), None);
    }

    #[test]
    fn dewey_literature_is_fiction_and_its_studies_are_not() {
        for code in ["813/.54", "843.914", "823"] {
            assert!(is_dewey_literature(code, '3'), "{code}");
        }
        for code in ["813.5409", "823/.912/09", "810", "641.3"] {
            assert!(!is_dewey_literature(code, '3'), "{code}");
        }
    }

    #[test]
    fn lives_of_writers_classed_with_their_novels_are_not_fiction() {
        let classes = Classes { classified: 1, fiction: 1, ..Classes::default() };
        let tags = |subject| confident_tags([subject].into_iter(), &[], &classes, 1);
        assert!(tags("Large type books").contains(&tag("fiction")));
        assert!(!tags("Biography").contains(&tag("fiction")));
    }

    #[test]
    fn themes_name_the_genre_or_topic_subjects_leave_open() {
        let tags = |subjects: &[&str]| -> Vec<&str> {
            let themes = theme_support(subjects.iter().copied(), &[]);
            let found =
                confident_tags(subjects.iter().copied(), &themes, &Classes::default(), 1);
            found.into_iter().map(slug).collect()
        };
        assert!(tags(&["Vampiros", "Ficción"]).contains(&"paranormal"));
        assert!(tags(&["Quantenphysik"]).contains(&"science"));
        assert!(tags(&["Rééducation", "Éducation"]).contains(&"education"));
        assert!(!tags(&["Kinderbuch", "Bären"]).contains(&"nature"));
    }

    #[test]
    fn every_slug_names_one_tag() {
        let mut slugs: Vec<&str> =
            rules().iter().chain(themes()).map(|rule| rule.slug.as_str()).collect();
        let count = slugs.len();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), count);
        assert!(themes().iter().all(|rule| rule.category == Theme));
    }

    fn theme(slug: &str) -> u16 {
        let found = themes().iter().position(|rule| rule.slug == slug);
        found.expect("known theme") as u16
    }

    #[test]
    fn headings_in_every_language_merge_into_one_theme() {
        for heading in [
            "Werewolves -- Fiction",
            "Werewolves--Juvenile fiction",
            "Werwolf",
            "Loups-garous",
            "Varulvar",
            "Wilkołaki",
            "vlkodlaci",
            "gnd:4189721-3",
        ] {
            assert_eq!(heading_themes(heading), [theme("werewolves")], "{heading}");
        }
        let shifters = [theme("shapeshifters")];
        assert_eq!(heading_themes("Fiction / Romance / Paranormal / Shifters"), shifters);
        assert_eq!(heading_themes("Gestaltwandler"), shifters);
    }

    #[test]
    fn homonyms_stay_out_of_themes() {
        for heading in [
            "Unternehmen Werwolf",
            "Spoken English",
            "Mars (Planet)",
            "Drake, Francis",
            "Engels, Friedrich",
            "Wales",
            "Magic realism (Literature)",
            "Metamorphes Gestein",
            "/tags/OL177T",
            "Werewolf (Game)",
            "Internet Archive Wishlist",
            "Films",
            "In library",
            "Accessible book",
            "Protected DAISY",
            "Lending library",
            "OverDrive",
            "Large type books",
            "Popular Print Disabled Books",
            "Political corruption",
            "Christian sects",
            "Pastoral letters and charges",
        ] {
            assert!(heading_themes(heading).is_empty(), "{heading}");
        }
    }

    #[test]
    fn support_counts_distinct_headings_and_records() {
        let dragons = theme("dragons");
        let subjects = ["Dragons", "dragons ", "Dragons -- Fiction", "Filler"];
        assert_eq!(theme_support(subjects.into_iter(), &[]), [(dragons, 2)]);
        assert_eq!(theme_support(["Drache"].into_iter(), &[dragons]), [(dragons, 2)]);
        let film = theme_support(["Film adaptations", "Depressions"].into_iter(), &[]);
        assert!(film.is_empty());
    }

    #[test]
    fn monster_picture_books_are_not_horror() {
        let subjects = ["Monsters -- Juvenile fiction", "Picture books for children"];
        let horror = tag("horror");
        let young = confident_tags(subjects.into_iter(), &[], &Classes::default(), 1);
        assert!(!young.contains(&horror));
        let grown = confident_tags(
            ["Monsters -- Fiction"].into_iter(),
            &[],
            &Classes::default(),
            1,
        );
        assert!(grown.contains(&horror));
    }

    #[test]
    fn story_themes_need_a_story_and_few_themes_show() {
        let school = theme("school");
        let slugs = ["school", "dragons", "witches", "pirates", "ghosts"];
        let candidates: Vec<(u16, u8)> =
            slugs.iter().map(|slug| (theme(slug), 1)).collect();
        assert!(!chosen_themes(&[tag("nonfiction")], &candidates).contains(&school));
        let story = chosen_themes(&[tag("fantasy")], &candidates);
        assert_eq!(story.len(), MAX_THEMES);
        assert_eq!(story[0], school);
    }

    fn slugs_of(subjects: &[&str]) -> Vec<&'static str> {
        let found = confident_tags(subjects.iter().copied(), &[], &Classes::default(), 1);
        found.into_iter().map(slug).collect()
    }

    #[test]
    fn many_fiction_headings_keep_a_lone_genre_and_audience() {
        let boxcar = [
            "Fiction",
            "Orphans, fiction",
            "Bees, fiction",
            "Brothers and sisters, fiction",
            "Mystery and detective stories",
            "Children's fiction",
        ];
        assert!(slugs_of(&boxcar).contains(&"mystery"));
        let war = ["Juvenile fiction", "Fiction", "History", "Israel-Arab War, 1973"];
        let found = slugs_of(&war);
        assert!(found.contains(&"historical-fiction") && found.contains(&"childrens"));
    }

    #[test]
    fn lc_fiction_headings_name_their_genre() {
        let war = slugs_of(&["World War, 1939-1945", "Fiction"]);
        assert!(war.contains(&"war-fiction"));
        assert!(slugs_of(&["Humorous stories", "Fiction"]).contains(&"humor"));
        let study = slugs_of(&["History and criticism", "Fiction", "Novelists"]);
        assert!(!study.contains(&"historical-fiction"));
        assert!(slugs_of(&["International law"]).contains(&"law"));
        assert!(slugs_of(&["Foreign relations", "Poland"]).contains(&"politics"));
    }

    fn pack(slugs: &[&str]) -> &'static str {
        pack_slug(&slugs.iter().map(|slug| tag(slug)).collect::<Vec<_>>())
    }

    #[test]
    fn kids_pack_keeps_young_genre_books() {
        assert_eq!(pack(&["crime", "childrens"]), "kids");
        assert_eq!(pack(&["horror", "childrens", "middle-grade"]), "kids");
        assert_ne!(pack(&["horror", "childrens", "classics"]), "kids");
    }

    #[test]
    fn large_packs_split_by_form_and_topic() {
        assert_eq!(pack(&["fiction", "graphic-novel"]), "comics");
        assert_eq!(pack(&["fiction", "poetry"]), "poetry");
        assert_eq!(pack(&["drama"]), "poetry");
        assert_eq!(pack(&["fantasy", "graphic-novel"]), "fantasy");
        assert_eq!(pack(&["nonfiction", "biography"]), "history");
        assert_eq!(pack(&["nonfiction", "science"]), "science");
        assert_eq!(pack(&["nonfiction", "cooking"]), "arts");
        assert_eq!(pack(&["nonfiction", "politics"]), "society");
        assert_eq!(pack(&["nonfiction"]), "nonfiction");
        assert_eq!(pack(&[]), "other");
        assert_eq!(pack(&["fiction", "history"]), "general");
    }
}
