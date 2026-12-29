// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::catalog;
use crate::dumps;
use crate::libraries;
use crate::libraries::price_of;
use crate::libraries::{COMIC, EBOOK, HARDCOVER, Record, Source, author_name};
use crate::libraries::{
    capitalized, clean, first_number, format_of, is_volume, normalized_name,
};
use crate::marc;
use crate::people;
use crate::release;
use crate::tags::{self, Classes};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};

pub const NLK_SEPARATOR: &[u8] = b"\n  }, {";
const LIBRIS_SKIPPED: [&str; 6] = [
    "ljudböcker",
    "talböcker",
    "läromedel",
    "videoupptagningar",
    "avhandlingar",
    "offentligt tryck",
];
const LIBRIS_SUBJECTS: [(&str, &str); 20] = [
    ("skönlitteratur", "fiction"),
    ("romaner", "fiction"),
    ("noveller", "fiction / short stories"),
    ("deckare", "fiction / mystery & detective"),
    ("kriminal", "fiction / mystery & detective"),
    ("thriller", "fiction / thrillers"),
    ("spänning", "fiction / thrillers"),
    ("fantasy", "fiction / fantasy"),
    ("science fiction", "fiction / science fiction"),
    ("kärleks", "fiction / romance"),
    ("historiska romaner", "fiction / historical"),
    ("skräck", "fiction / horror"),
    ("äventyr", "fiction / action & adventure"),
    ("humor", "humor"),
    ("tecknade serier", "comics & graphic novels"),
    ("poesi", "poetry"),
    ("lyrik", "poetry"),
    ("dramatik", "drama"),
    ("sagor", "fairy tales"),
    ("bilderböcker", "picture books"),
];
const BIOGRAPHY: &str = "biography & autobiography";
const LIBRIS_LIFE_STORIES: [&str; 5] =
    ["biografi", "memoar", "dagböcker", "autobiography", "individualbiography"];
const LIBRIS_KIDS: [&str; 5] = [
    "barn- och ungdomslitteratur",
    "bilderböcker",
    "kapitelböcker",
    "mellanåldersböcker",
    "juvenile",
];
const NLK_SUBJECTS: [(&str, &str); 11] = [
    ("추리", "fiction / mystery & detective"),
    ("판타지", "fiction / fantasy"),
    ("공상과학", "fiction / science fiction"),
    ("로맨스", "fiction / romance"),
    ("연애", "fiction / romance"),
    ("역사소설", "fiction / historical"),
    ("공포", "fiction / horror"),
    ("만화", "comics & graphic novels"),
    ("그림책", "picture books"),
    ("동화", "fairy tales"),
    ("단편", "fiction / short stories"),
];
const NLK_SKIPPED: [&str; 5] = ["문제집", "참고서", "교과서", "학위논문", "보고서"];
const NLK_KIDS: [&str; 4] = ["동화", "그림책", "어린이", "아동"];
const BNB_RESOURCE: &str = "http://bnb.data.bl.uk/id/resource/";
const BNB_SERIES: &str = "http://bnb.data.bl.uk/id/series/";
const BNB_AGENT: &str = "http://bnb.data.bl.uk/id/agent/";
const BNB_SERIES_KINDS: [&str; 6] =
    [" novel", " mystery", " thriller", " story", " adventure", " book"];
const BNB_LIFE_STORIES: [&str; 4] =
    ["biography", "personalnarratives", "diaries", "memoir"];
const BNB_SUBJECTS: [(&str, &str); 11] = [
    ("fantasyfiction", "fiction / fantasy"),
    ("detectiveandmysterystories", "fiction / mystery & detective"),
    ("sciencefiction", "fiction / science fiction"),
    ("lovestories", "fiction / romance"),
    ("horrorfiction", "fiction / horror"),
    ("horrortales", "fiction / horror"),
    ("historicalfiction", "fiction / historical"),
    ("suspensefiction", "fiction / thrillers"),
    ("humorousstories", "fiction / humorous"),
    ("adventurestories", "fiction / action & adventure"),
    ("graphicnovels", "comics & graphic novels"),
];
const NBT_RECORD: &str = "http://data.bibliotheken.nl/id/nbt/p";
const NBT_NODE: &str = "https://data.bibliotheken.nl/.well-known/genid/";
const NBT_GENRES: [(&str, &str, bool); 31] = [
    ("075629410", "fiction", false),
    ("075610744", "fiction", true),
    ("075629402", "fiction", false),
    ("07562947X", "poetry", false),
    ("075619415", "picture books", true),
    ("075623285", "comics & graphic novels", false),
    ("075624354", "drama", false),
    ("075629496", "poetry", false),
    ("075622629", "fairy tales", false),
    ("075671875", "poetry", true),
    ("177201606", "drama", false),
    ("075611899", "poetry", true),
    ("075629429", "poetry", false),
    ("075635550", "humor", false),
    ("075629399", "fiction", false),
    ("075629461", "poetry", false),
    ("075610825", "drama", true),
    ("075616416", "fiction", false),
    ("075621037", "fairy tales", false),
    ("075665077", "fairy tales", false),
    ("075605805", "fairy tales", false),
    ("177201460", "drama", false),
    ("075600765", "fiction", false),
    ("075616076", "fairy tales", false),
    ("075629372", "fiction", false),
    ("075629437", "poetry", false),
    ("353296341", "fiction", false),
    ("177201576", "drama", false),
    ("075629380", "fiction", false),
    ("177201371", "drama", false),
    ("177254076", "drama", false),
];
pub const NCID_RANGES: [(&str, u32, u32); 8] = [
    ("BA", 0, 10_000_000),
    ("BB", 10_000_000, 4_000_000),
    ("BD", 14_000_000, 5_000_000),
    ("BN", 19_000_000, 2_000_000),
    ("BC", 21_000_000, 2_000_000),
    ("AA", 23_000_000, 2_000_000),
    ("AN", 25_000_000, 1_500_000),
    ("AB", 26_500_000, 500_000),
];
const CINII_LITERATURE: [&str; 9] =
    ["小説", "長編", "短編", "物語", "文庫", "ノベル", "童話", "エッセイ", "随筆"];
const CINII_SUBJECTS: [(&str, &str); 16] = [
    ("推理", "fiction / mystery & detective"),
    ("ミステリ", "fiction / mystery & detective"),
    ("ファンタジー", "fiction / fantasy"),
    ("SF", "fiction / science fiction"),
    ("恋愛", "fiction / romance"),
    ("時代小説", "fiction / historical"),
    ("歴史小説", "fiction / historical"),
    ("ホラー", "fiction / horror"),
    ("短編", "fiction / short stories"),
    ("コミック", "comics & graphic novels"),
    ("漫画", "comics & graphic novels"),
    ("絵本", "picture books"),
    ("詩集", "poetry"),
    ("歌集", "poetry"),
    ("句集", "poetry"),
    ("戯曲", "drama"),
];
const JAPANESE_LIFE_STORIES: [&str; 8] =
    ["自伝", "自叙伝", "伝記", "評伝", "回想録", "回顧録", "日記", "手記"];
const JAPANESE_REPORTS: [&str; 6] =
    ["報告書", "論文集", "研究報告", "紀要", "問題集", "調査報告"];
const CINII_KIDS: [&str; 4] = ["絵本", "童話", "児童", "こども"];
const CINII_ROLES: [&str; 20] = [
    "責任編集",
    "編集代表",
    "著者代表",
    "編集",
    "執筆",
    "原案",
    "作・絵",
    "文・絵",
    "監修",
    "原作",
    "編著",
    "著者",
    "共著",
    "著",
    "作",
    "文",
    "絵",
    "訳",
    "編",
    "画",
];

fn items(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(values) => values.iter().collect(),
        Value::Null => Vec::new(),
        value => vec![value],
    }
}

fn text(value: &Value) -> &str {
    match value {
        Value::String(text) => text,
        Value::Array(values) => values.first().map_or("", text),
        _ => "",
    }
}

fn texts(value: &Value) -> Vec<&str> {
    items(value).into_iter().map(text).filter(|text| !text.is_empty()).collect()
}

fn percent_decoded(value: &str) -> String {
    let raw = value.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut index = 0;
    while index < raw.len() {
        let pair =
            raw.get(index + 1..index + 3).and_then(|pair| std::str::from_utf8(pair).ok());
        match (raw[index], pair.and_then(|pair| u8::from_str_radix(pair, 16).ok())) {
            (b'%', Some(decoded)) => {
                bytes.push(decoded);
                index += 3;
            }
            (byte, _) => {
                bytes.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn tail(uri: &str) -> &str {
    uri.trim_end_matches(['/', '.']).rsplit(['/', '#']).next().unwrap_or(uri)
}

fn spaced(camel: &str) -> String {
    let mut words = String::with_capacity(camel.len() + 8);
    let mut previous = ' ';
    for character in camel.chars() {
        if character.is_uppercase()
            && (previous.is_lowercase() || previous.is_ascii_digit())
        {
            words.push(' ');
        }
        words.push(character);
        previous = character;
    }
    words
}

fn libris_themes(work: &Value) -> Vec<u16> {
    let headings = items(&work["subject"]).into_iter().map(|subject| {
        match text(&subject["prefLabel"]) {
            "" => percent_decoded(tail(text(&subject["@id"]))),
            label => label.to_string(),
        }
    });
    tags::themes_of(headings)
}

fn mapped(terms: &[String], table: &[(&str, &'static str)]) -> Vec<&'static str> {
    let hits =
        table.iter().filter(|(stem, _)| terms.iter().any(|term| term.contains(stem)));
    hits.map(|&(_, subject)| subject).collect()
}

fn mentions(terms: &[String], stems: &[&str]) -> bool {
    terms.iter().any(|term| stems.iter().any(|stem| term.contains(stem)))
}

struct Traits {
    kid: bool,
    teen: bool,
    fiction: bool,
}

fn finished(
    mut subjects: Vec<&'static str>,
    traits: &Traits,
) -> (Vec<&'static str>, Classes) {
    let has = |subject| subjects.contains(&subject);
    let comics = has("comics & graphic novels");
    let picture = has("picture books") && !comics;
    let kid = (traits.kid || picture) && !traits.teen;
    let classes = Classes {
        classified: 1,
        picture: u16::from(picture),
        juvenile: u16::from(kid || traits.teen),
        comics: u16::from(comics),
        poetry: u16::from(has("poetry")),
        drama: u16::from(has("drama")),
        kid: u16::from(kid),
        teen: u16::from(traits.teen),
        young_picture: u16::from(picture),
        ..Classes::default()
    };
    let base = match () {
        _ if traits.teen => Some("young adult fiction"),
        _ if kid => Some("juvenile fiction"),
        _ if traits.fiction => Some("fiction"),
        _ => None,
    };
    subjects.extend(base);
    subjects.sort_unstable();
    subjects.dedup();
    (subjects, classes)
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

fn person_name(agent: &Value) -> String {
    let given = text(&agent["givenName"]);
    let family = text(&agent["familyName"]);
    let name = match (given.is_empty(), family.is_empty()) {
        (false, false) => format!("{given} {family}"),
        (true, false) => family.to_string(),
        _ => text(&agent["name"]).to_string(),
    };
    normalized_name(&name)
}

pub fn libris_names(line: &[u8]) -> Option<(String, String)> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let person = *items(&value["@graph"]).get(1)?;
    let name = person_name(person);
    let id = text(&person["@id"]);
    (!name.is_empty() && !id.is_empty()).then(|| (id.to_string(), name))
}

fn libris_terms(work: &Value, instance: &Value) -> Vec<String> {
    let fields = [
        &work["genreForm"],
        &work["category"],
        &work["intendedAudience"],
        &instance["category"],
    ];
    let ids = fields.into_iter().flat_map(items).map(|term| text(&term["@id"]));
    ids.map(|id| percent_decoded(tail(id)).to_lowercase()).collect()
}

fn libris_author(
    work: &Value,
    instance: &Value,
    names: &HashMap<String, String>,
) -> String {
    let contributions = items(&work["contribution"]);
    let primary = contributions
        .iter()
        .find(|contribution| contribution["@type"] == "PrimaryContribution");
    let agent = primary.and_then(|primary| items(&primary["agent"]).first().copied());
    let inline = agent.map(person_name).unwrap_or_default();
    let linked = agent.and_then(|agent| names.get(text(&agent["@id"])));
    match (inline.is_empty(), linked) {
        (false, _) => inline,
        (true, Some(name)) => name.clone(),
        _ => author_name(text(&instance["responsibilityStatement"])),
    }
}

fn libris_credits(
    work: &Value,
    instance: &Value,
    names: &HashMap<String, String>,
) -> Vec<people::Credit> {
    let mut credits = Vec::new();
    for contribution in items(&work["contribution"]) {
        let roles = items(&contribution["role"]);
        let Some(role) =
            roles.iter().find_map(|role| people::role_of(tail(text(&role["@id"]))))
        else {
            continue;
        };
        let Some(agent) = items(&contribution["agent"]).first().copied() else {
            continue;
        };
        let linked = names.get(text(&agent["@id"])).cloned();
        let name = Some(person_name(agent)).filter(|name| !name.is_empty()).or(linked);
        people::push_unique(&mut credits, role, &name.unwrap_or_default());
    }
    if credits.is_empty() {
        return people::statement_credits(text(&instance["responsibilityStatement"]));
    }
    credits
}

fn libris_series(instance: &Value, title: &str) -> (String, u16) {
    let memberships = items(&instance["seriesMembership"]);
    let parsed = memberships.iter().find_map(|membership| {
        let statement = clean(text(&membership["seriesStatement"]));
        let (name, _) = release::parse_series(&[statement.as_str()])?;
        let volume = first_number(text(&membership["seriesEnumeration"]))?;
        is_volume(volume, &name, title).then_some((name, volume))
    });
    parsed.unwrap_or_default()
}

pub fn libris_record(line: &[u8], names: &HashMap<String, String>) -> Option<Record> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let graph = items(&value["@graph"]);
    let (meta, instance) = (*graph.first()?, *graph.get(1)?);
    let work = &instance["instanceOf"];
    let codes = items(&work["language"]).into_iter();
    let codes = codes.map(|language| tail(text(&language["@id"])));
    let languages: Vec<usize> = codes.filter_map(catalog::target_language).collect();
    let swedish = Source::Libris.language();
    let first = languages.first().filter(|&&code| !catalog::has_own_script(code));
    let language = *languages.iter().find(|&&code| code == swedish).or(first)?;
    let terms = libris_terms(work, instance);
    if mentions(&terms, &LIBRIS_SKIPPED) {
        return None;
    }
    let codes =
        items(&work["classification"]).into_iter().map(|class| text(&class["code"]));
    let codes: Vec<&str> = codes.collect();
    let fiction_class = codes.iter().any(|code| code.starts_with('H'));
    let juvenile_class = codes.iter().any(|code| code.starts_with("uH"));
    let mut subjects = mapped(&terms, &LIBRIS_SUBJECTS);
    if terms.iter().any(|term| term == "fiction") {
        subjects.push("fiction");
    }
    let kid = juvenile_class || mentions(&terms, &LIBRIS_KIDS);
    let teen = mentions(&terms, &["ungdomsböcker"]);
    let life_story = mentions(&terms, &LIBRIS_LIFE_STORIES)
        || codes.iter().any(|code| code.starts_with('L'));
    if life_story && !fiction_class && !subjects.contains(&"fiction") {
        subjects.push(BIOGRAPHY);
    }
    let identifiers = items(&instance["identifiedBy"]);
    let isbn_entries = identifiers.iter().filter(|entry| entry["@type"] == "ISBN");
    let isbn_entries: Vec<&&Value> = isbn_entries.collect();
    let isbns = isbn_keys(isbn_entries.iter().map(|entry| text(&entry["value"])));
    if isbns.is_empty() {
        return None;
    }
    let titles = items(&instance["hasTitle"]);
    let main = titles.iter().find(|title| title["@type"] == "Title")?;
    let title = clean(text(&main["mainTitle"]));
    let (series, volume) = libris_series(instance, &title);
    let qualifiers = isbn_entries.iter().flat_map(|entry| texts(&entry["qualifier"]));
    let qualifiers = qualifiers.collect::<Vec<_>>().join(" ");
    let terms = isbn_entries.iter().map(|entry| text(&entry["acquisitionTerms"]));
    let price = terms.map(price_of).find(|price| !price.is_empty()).unwrap_or_default();
    let digital = matches!(text(&instance["@type"]), "Electronic" | "DigitalResource");
    let format = match () {
        _ if digital => EBOOK,
        _ if qualifiers.contains("inb") => HARDCOVER,
        _ => format_of(&qualifiers),
    };
    let originals = items(&work["translationOf"]).into_iter().flat_map(|original| {
        items(&original["hasTitle"]).into_iter().map(|title| text(&title["mainTitle"]))
    });
    let original = originals.into_iter().next().map(clean).unwrap_or_default();
    let published = items(&instance["publication"]);
    let year = published.iter().map(|event| dumps::year_of(text(&event["year"]))).max();
    let publisher = published
        .iter()
        .map(|event| text(&event["agent"]["label"]))
        .find(|label| !label.is_empty());
    let traits =
        Traits { kid, teen, fiction: fiction_class || subjects.contains(&"fiction") };
    let (subjects, classes) = finished(subjects, &traits);
    let name = libris_author(work, instance, names);
    let contributors = libris_credits(work, instance, names);
    let control = text(&meta["controlNumber"]);
    let source = Source::Libris;
    Some(Record {
        source,
        id: match source.is_pooled(language) {
            true => source.pooled_id(control),
            false => source.local_id(control),
        },
        language,
        isbns,
        title,
        original,
        series,
        volume,
        author: source.author_id(&name),
        name,
        year: year.unwrap_or(0),
        publisher: publisher.unwrap_or_default().to_string(),
        translators: people::translators(&contributors),
        contributors,
        format,
        price,
        classes,
        subjects,
        themes: libris_themes(work),
        identifier: format!("libris:{control}"),
        ..Record::default()
    })
    .filter(|record| !record.title.is_empty())
}

pub fn libris_records(location: &str) -> Vec<Record> {
    let (instances, persons) = location.split_once(',').unwrap_or((location, ""));
    let mut names = HashMap::new();
    if !persons.is_empty() {
        let reader = dumps::open_location(persons, b"\n");
        dumps::scan_records(reader, b"\n", libris_names, |(id, name)| {
            names.insert(id, name);
        });
    }
    let mut records = Vec::new();
    let reader = dumps::open_location(instances, b"\n");
    let parse = |line: &[u8]| libris_record(line, &names);
    dumps::scan_records(reader, b"\n", parse, |record| records.push(record));
    records
}

pub fn nlk_record(chunk: &str) -> Option<Record> {
    if !chunk.contains("language/kor") {
        return None;
    }
    let start = chunk.find("\"@id\"")?;
    let body = chunk[start..].trim_end().trim_end_matches(['}', ']', '\n', ' ']);
    let value: Value = serde_json::from_str(&format!("{{{body}}}")).ok()?;
    let language = &value["http://id.loc.gov/ontologies/bibframe/language"];
    if !texts(language).iter().any(|code| code.ends_with("/kor")) {
        return None;
    }
    let kdc = text(&value["kdc"]);
    let literature = kdc.starts_with('8') && !kdc[1..].starts_with('0');
    let form = kdc.chars().nth(2).filter(|_| literature);
    let keywords = texts(&value["keyword"]);
    let themes = tags::themes_of(&keywords);
    let mut terms: Vec<String> =
        keywords.iter().map(|keyword| keyword.to_string()).collect();
    terms.push(text(&value["title"]).to_string());
    let mut subjects = mapped(&terms, &NLK_SUBJECTS);
    subjects.extend(match form {
        Some('1') => Some("poetry"),
        Some('2') => Some("drama"),
        Some('3') => Some("fiction"),
        _ => None,
    });
    let kid = mentions(&terms, &NLK_KIDS);
    let teen = mentions(&terms, &["청소년"]);
    if mentions(&terms, &NLK_SKIPPED) {
        return None;
    }
    let isbns = isbn_keys(texts(&value["isbn"]).into_iter());
    if isbns.is_empty() {
        return None;
    }
    let creators = texts(&value["dc:creator"]);
    let elements = texts(&value["http://purl.org/dc/elements/1.1/creator"]);
    let name =
        normalized_name(creators.into_iter().chain(elements).next().unwrap_or_default());
    let title = clean(text(&value["title"]));
    let title = match title.strip_prefix('(').and_then(|rest| rest.split_once(')')) {
        Some((_, rest)) if !rest.trim().is_empty() => rest.trim().to_string(),
        _ => title,
    };
    let series = clean(text(&value["titleOfSeries"]));
    let volume = first_number(text(&value["volumeOfSeries"]))
        .filter(|&volume| is_volume(volume, &series, &title))
        .unwrap_or(0);
    let statement = text(&value["label"]).split_once(" / ").unwrap_or_default().1;
    let contributors = people::statement_credits(statement);
    let traits = Traits { kid, teen, fiction: form == Some('3') };
    let (subjects, classes) = finished(subjects, &traits);
    let source = Source::Nlk;
    let control = tail(text(&value["@id"]));
    Some(Record {
        source,
        id: source.local_id(control),
        identifier: format!("nlk:{control}"),
        language: source.language(),
        isbns,
        title,
        series: if volume > 0 { series } else { String::new() },
        volume,
        author: source.author_id(&name),
        name,
        year: dumps::year_of(text(&value["issuedYear"])),
        publisher: text(&value["publisher"]).to_string(),
        translators: people::translators(&contributors),
        contributors,
        classes,
        subjects,
        themes,
        ..Record::default()
    })
    .filter(|record| !record.title.is_empty())
}

#[derive(Default)]
struct BnbDraft {
    id: String,
    title: String,
    statement: String,
    isbns: Vec<u32>,
    series: String,
    agent: String,
    year: u16,
    english: bool,
    subjects: Vec<String>,
    headings: Vec<String>,
}

impl BnbDraft {
    fn absorb(&mut self, predicate: &str, object: &str) {
        match tail(predicate) {
            "title" => self.title = literal(object),
            "label" => {
                let label = literal(object);
                self.statement =
                    label.split_once(" / ").map_or(String::new(), |(_, by)| by.into());
            }
            "isbn13" | "isbn10" => self.isbns.extend(catalog::isbn_key(&literal(object))),
            "isPartOf" => {
                self.series = uri(object).trim_start_matches(BNB_SERIES).to_string()
            }
            "language" => self.english |= object.ends_with("/eng>"),
            "subject" => {
                let concept = tail(uri(object));
                self.subjects.push(concept.to_lowercase());
                self.headings.push(spaced(concept));
            }
            _ => {}
        }
    }

    fn form(&self) -> Option<char> {
        let literary =
            |code: &&String| code.starts_with('8') && !code[1..].starts_with('0');
        let code = self.subjects.iter().find(literary)?;
        code.chars().nth(2).filter(|form| "123".contains(*form))
    }

    fn has(&self, stem: &str) -> bool {
        self.subjects.iter().any(|subject| subject.contains(stem))
    }

    fn is_fiction(&self) -> bool {
        self.form() == Some('3') || self.has("fiction") || self.has("stories")
    }

    fn is_life_story(&self) -> bool {
        let dewey = |code: &String| code.starts_with("92") && !code.starts_with("929");
        BNB_LIFE_STORIES.iter().any(|stem| self.has(stem))
            || self.subjects.iter().any(dewey)
    }

    fn is_usable(&self) -> bool {
        self.english && !self.isbns.is_empty() && !self.title.is_empty()
    }

    fn record(self, labels: &Labels) -> Record {
        let form = self.form();
        let has = |stem: &str| self.has(stem);
        let fiction = self.is_fiction();
        let mut subjects = mapped(&self.subjects, &BNB_SUBJECTS);
        let themes = tags::themes_of(&self.headings);
        subjects.extend(match form {
            Some('1') => Some("poetry"),
            Some('2') => Some("drama"),
            _ => None,
        });
        if has("picturebooks") {
            subjects.push("picture books");
        }
        if self.is_life_story() && !fiction {
            subjects.push(BIOGRAPHY);
        }
        let traits = Traits { kid: has("juvenile"), teen: has("youngadult"), fiction };
        let (subjects, classes) = finished(subjects, &traits);
        let label = labels.series.get(&self.series).map(|label| bnb_series(label));
        let (series, _) =
            label.and_then(|label| release::parse_series(&[label])).unwrap_or_default();
        let (main, subtitle) = self.title.split_once(" : ").unwrap_or((&self.title, ""));
        let named = !subtitle.is_empty()
            && catalog::series_key(main) == catalog::series_key(&series);
        let title = clean(&if named { capitalized(subtitle) } else { main.to_string() });
        let name = author_name(&self.statement);
        let contributors = people::statement_credits(&self.statement);
        let source = Source::Bnb;
        Record {
            source,
            id: source.local_id(&self.id),
            identifier: format!("bnb:{}", self.id),
            language: source.language(),
            isbns: self.isbns,
            title,
            series,
            volume: 0,
            author: source.author_id(&name),
            name,
            year: self.year,
            publisher: labels.agents.get(&self.agent).cloned().unwrap_or_default(),
            translators: people::translators(&contributors),
            contributors,
            classes,
            subjects,
            themes,
            ..Record::default()
        }
    }
}

fn bnb_series(label: &str) -> &str {
    let label = label.strip_suffix(" series").unwrap_or(label);
    let Some(named) = label.strip_prefix("A ").or_else(|| label.strip_prefix("An "))
    else {
        return label;
    };
    let kind = BNB_SERIES_KINDS.iter().find_map(|kind| named.strip_suffix(kind));
    kind.unwrap_or(label)
}

/// How well a label names a publisher: like its id, without words torn apart, in most
/// words, shortest. Ids also have labels of other companies, addresses and spellings like
/// `Cambridge UniversityPress`.
type LabelQuality = (bool, Reverse<usize>, usize, Reverse<usize>);

fn label_quality(agent: &str, label: &str) -> LabelQuality {
    let letters = |text: &str| -> String {
        text.chars().filter(char::is_ascii_alphanumeric).collect()
    };
    let mut parts = agent.split('%');
    let head = parts.next().unwrap_or_default().to_string();
    let plain = parts.fold(head, |id, part| id + part.get(2..).unwrap_or_default());
    let is_torn = |word: &&str| {
        word.starts_with('-')
            || word.ends_with('-')
            || word.starts_with(char::is_lowercase) && !LABEL_SMALL_WORDS.contains(word)
    };
    let is_word = |word: &&str| *word == "&" || letters(word).len() > 2;
    let torn = label.split(' ').filter(is_torn).count();
    let words = label.split(' ').filter(is_word).count();
    (letters(&plain) == letters(label), Reverse(torn), words, Reverse(label.len()))
}

const LABEL_SMALL_WORDS: [&str; 8] = ["and", "of", "the", "for", "in", "de", "et", "by"];

fn triple(line: &str) -> Option<(&str, &str, &str)> {
    let (subject, rest) = line.strip_prefix('<')?.split_once("> <")?;
    let (predicate, object) = rest.split_once("> ")?;
    Some((subject, predicate, object.trim_end().strip_suffix(" .")?))
}

fn uri(object: &str) -> &str {
    object.trim_start_matches('<').trim_end_matches('>')
}

fn literal(object: &str) -> String {
    let body = object.strip_prefix('"').unwrap_or_default();
    let end = body.rfind('"').unwrap_or_default();
    let mut decoded = String::with_capacity(end);
    let mut characters = body[..end].chars();
    while let Some(character) = characters.next() {
        let width = match (character, characters.clone().next()) {
            ('\\', Some('u')) => 4,
            ('\\', Some('U')) => 8,
            ('\\', Some(escaped)) => {
                characters.next();
                decoded.push(if escaped == 'n' || escaped == 't' {
                    ' '
                } else {
                    escaped
                });
                continue;
            }
            _ => {
                decoded.push(character);
                continue;
            }
        };
        characters.next();
        let code: String = characters.by_ref().take(width).collect();
        decoded.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
    }
    decoded
}

#[derive(Default)]
struct Labels {
    series: HashMap<String, String>,
    agents: HashMap<String, String>,
}

#[derive(Default)]
struct BnbScan {
    drafts: Vec<BnbDraft>,
    labels: Labels,
    draft: BnbDraft,
}

impl BnbScan {
    fn line(&mut self, subject: &str, predicate: &str, object: &str) {
        if let Some(series) = subject.strip_prefix(BNB_SERIES) {
            if tail(predicate) == "label" {
                self.labels.series.insert(series.to_string(), literal(object));
            }
            return;
        }
        if let Some(agent) = subject.strip_prefix(BNB_AGENT) {
            if tail(predicate) == "label" {
                let label = literal(object).replace("Harper Collins", "HarperCollins");
                let known = self.labels.agents.entry(agent.to_string()).or_default();
                if label_quality(agent, &label) > label_quality(agent, known) {
                    *known = label;
                }
            }
            return;
        }
        let Some(resource) = subject.strip_prefix(BNB_RESOURCE) else {
            return;
        };
        let (id, event) = resource.split_once('/').unwrap_or((resource, ""));
        if id != self.draft.id {
            self.flush(id);
        }
        match event.is_empty() {
            true => self.draft.absorb(predicate, object),
            false if tail(predicate) == "time" => {
                self.draft.year = dumps::year_of(uri(object))
            }
            false if tail(predicate) == "agent" && event.starts_with("publication") => {
                self.draft.agent = uri(object).trim_start_matches(BNB_AGENT).to_string();
            }
            false => {}
        }
    }

    fn flush(&mut self, next: &str) {
        let fresh = BnbDraft { id: next.to_string(), ..BnbDraft::default() };
        let done = std::mem::replace(&mut self.draft, fresh);
        if done.is_usable() {
            self.drafts.push(done);
        }
    }
}

pub fn bnb_records(location: &str) -> Vec<Record> {
    let mut reader = BufReader::new(dumps::open_location(location, b"\n"));
    let mut scan = BnbScan::default();
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
        let parsed = std::str::from_utf8(&line).ok().and_then(triple);
        if let Some((subject, predicate, object)) = parsed {
            scan.line(subject, predicate, object);
        }
        line.clear();
    }
    scan.flush("");
    let labels = &scan.labels;
    scan.drafts.into_iter().map(|draft| draft.record(labels)).collect()
}

#[derive(Default)]
struct NbtDraft {
    ppn: String,
    title: String,
    statement: String,
    isbns: Vec<u32>,
    dutch: bool,
    book: bool,
    series_record: bool,
    series: String,
    volume: u16,
    year: u16,
    author: String,
    publication: String,
    original: String,
    genres: Vec<(&'static str, bool)>,
}

impl NbtDraft {
    fn absorb(&mut self, predicate: &str, object: &str) {
        let node = || uri(object).trim_start_matches(NBT_NODE).to_string();
        match tail(predicate) {
            "name" => self.title = literal(object),
            "label" => {
                let label = literal(object);
                self.statement =
                    label.split_once(" / ").map_or(String::new(), |(_, by)| by.into());
            }
            "isbn" => self.isbns.extend(catalog::isbn_key(&literal(object))),
            "inLanguage" => self.dutch |= literal(object) == "nl",
            "type" => {
                self.book |= object.ends_with("/Book>");
                self.series_record |= object.ends_with("/BookSeries>");
            }
            "issued" => self.year = dumps::year_of(&literal(object)),
            "isPartOf" => self.series = uri(object).trim_start_matches(NBT_RECORD).into(),
            "issueNumber" => self.volume = first_number(&literal(object)).unwrap_or(0),
            "author" if self.author.is_empty() => self.author = node(),
            "publication" if self.publication.is_empty() => self.publication = node(),
            "translationOfWork" if self.original.is_empty() => self.original = node(),
            "genre" => {
                let ppn = tail(uri(object)).trim_start_matches('p');
                let genre = NBT_GENRES.iter().find(|(known, ..)| *known == ppn);
                self.genres.extend(genre.map(|&(_, subject, kid)| (subject, kid)));
            }
            _ => {}
        }
    }

    fn is_usable(&self) -> bool {
        self.book && self.dutch && !self.isbns.is_empty() && !self.title.is_empty()
    }

    fn record(
        self,
        nodes: &HashMap<String, String>,
        series: &HashMap<String, String>,
    ) -> Record {
        let node = |id: &str| nodes.get(id).map_or("", String::as_str);
        let subjects = self.genres.iter().map(|&(subject, _)| subject).collect();
        let traits = Traits {
            kid: self.genres.iter().any(|&(_, kid)| kid),
            teen: false,
            fiction: self.genres.iter().any(|&(subject, _)| subject == "fiction"),
        };
        let (subjects, classes) = finished(subjects, &traits);
        let name = match node(&self.author) {
            "" => author_name(&self.statement),
            name => normalized_name(name),
        };
        let contributors = people::statement_credits(&self.statement);
        let title = clean(main_title(&self.title));
        let series = series.get(&self.series).map_or(String::new(), |name| clean(name));
        let is_volume = is_volume(self.volume, &series, &title);
        let check = self.ppn.len().saturating_sub(1);
        let source = Source::Nbt;
        Record {
            source,
            id: source.local_id(&self.ppn[..check]),
            identifier: format!("ppn:{}", self.ppn),
            language: source.language(),
            isbns: self.isbns,
            title,
            original: clean(main_title(node(&self.original))),
            series,
            volume: if is_volume { self.volume } else { 0 },
            author: source.author_id(&name),
            name,
            year: self.year,
            publisher: nbt_publisher(node(&self.publication)),
            translators: people::translators(&contributors),
            contributors,
            classes,
            subjects,
            ..Record::default()
        }
    }
}

fn main_title(title: &str) -> &str {
    let title = title.split(". - ").next().unwrap_or_default();
    title.split(" : ").next().unwrap_or_default()
}

fn nbt_publisher(label: &str) -> String {
    let first = label.split(" ; ").next().unwrap_or_default();
    let Some((_, rest)) = first.split_once(" : ") else {
        return String::new();
    };
    let dated = rest.rsplit_once(['.', ',']).filter(|(_, year)| {
        let year = year.trim_start();
        year.starts_with(|character: char| character.is_ascii_digit() || character == '[')
    });
    clean(dated.map_or(rest, |(name, _)| name))
}

#[derive(Default)]
struct NbtScan {
    drafts: Vec<NbtDraft>,
    series: HashMap<String, String>,
    wanted: HashSet<String>,
    nodes: HashMap<String, String>,
    draft: NbtDraft,
}

impl NbtScan {
    fn line(&mut self, subject: &str, predicate: &str, object: &str) {
        if let Some(ppn) = subject.strip_prefix(NBT_RECORD) {
            if ppn != self.draft.ppn {
                self.flush(ppn);
            }
            self.draft.absorb(predicate, object);
            return;
        }
        let Some(node) = subject.strip_prefix(NBT_NODE) else {
            return;
        };
        let named = matches!(tail(predicate), "name" | "label");
        if named && self.wanted.contains(node) && !self.nodes.contains_key(node) {
            self.nodes.insert(node.to_string(), literal(object));
        }
    }

    fn flush(&mut self, next: &str) {
        let fresh = NbtDraft { ppn: next.to_string(), ..NbtDraft::default() };
        let done = std::mem::replace(&mut self.draft, fresh);
        if done.series_record && !done.title.is_empty() {
            self.series.insert(done.ppn.clone(), done.title.clone());
        }
        if done.is_usable() {
            let nodes = [&done.author, &done.publication, &done.original];
            self.wanted.extend(nodes.into_iter().filter(|id| !id.is_empty()).cloned());
            self.drafts.push(done);
        }
    }
}

pub fn nbt_records(location: &str) -> Vec<Record> {
    let mut reader = BufReader::new(dumps::open_location(location, b"\n"));
    let mut scan = NbtScan::default();
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
        let parsed = std::str::from_utf8(&line).ok().and_then(triple);
        if let Some((subject, predicate, object)) = parsed {
            scan.line(subject, predicate, object);
        }
        line.clear();
    }
    scan.flush("");
    let (nodes, series) = (&scan.nodes, &scan.series);
    scan.drafts.into_iter().map(|draft| draft.record(nodes, series)).collect()
}

fn ncid_number(ncid: &str) -> Option<u32> {
    let (prefix, digits) = (ncid.get(..2)?, ncid.get(2..9)?);
    let number: u32 = digits.parse().ok()?;
    let (_, offset, size) = NCID_RANGES.iter().find(|(known, ..)| *known == prefix)?;
    (number < *size).then_some(offset + number)
}

fn cinii_clauses(statement: &str) -> (String, Vec<String>) {
    let clauses: Vec<&str> = statement.split(" ; ").map(str::trim).collect();
    let without_role = |clause: &str| {
        let name = clause.split(['、', ',']).next().unwrap_or_default().trim();
        let role = CINII_ROLES.iter().find_map(|role| name.strip_suffix(role));
        normalized_name(role.unwrap_or(name).trim_end_matches([' ', '・']))
    };
    let translators = clauses
        .iter()
        .filter(|clause| clause.ends_with('訳'))
        .map(|clause| without_role(clause));
    let translators = translators.filter(|name| !name.is_empty()).collect();
    let author = clauses.first().map_or_else(String::new, |clause| without_role(clause));
    (author, translators)
}

pub fn cinii_record(line: &str) -> Option<Record> {
    if !line.contains("urn:isbn:") {
        return None;
    }
    let value: Value = serde_json::from_str(line).ok()?;
    let full = clean(text(&value["title"]));
    let publisher = clean(text(&value["dc:publisher"]));
    if !format!("{full}{publisher}").chars().any(catalog::is_kana) {
        return None;
    }
    let ncid = tail(text(&value["@id"]));
    let parts = items(&value["dcterms:hasPart"]).into_iter();
    let isbns =
        isbn_keys(parts.filter_map(|part| text(&part["@id"]).strip_prefix("urn:isbn:")));
    let (title, _) = full.split_once(" : ").unwrap_or((&full, ""));
    let series_title = items(&value["dcterms:isPartOf"])
        .first()
        .map_or("", |series| text(&series["dc:title"]));
    let (series, volume) = release::parse_series(&[series_title])
        .filter(|(name, volume)| is_volume(*volume, name, title))
        .unwrap_or_default();
    let terms = vec![full.clone(), series_title.to_string()];
    let mut subjects = mapped(&terms, &CINII_SUBJECTS);
    let literary = mentions(&terms, &CINII_LITERATURE) || !subjects.is_empty();
    let life_story = !literary && mentions(&terms, &JAPANESE_LIFE_STORIES);
    subjects.extend(life_story.then_some(BIOGRAPHY));
    let joins_only = mentions(&terms, &JAPANESE_REPORTS);
    let traits =
        Traits { kid: mentions(&terms, &CINII_KIDS), teen: false, fiction: literary };
    let (subjects, classes) = finished(subjects, &traits);
    let (name, translators) = cinii_clauses(text(&value["dc:creator"]));
    let source = Source::Cinii;
    Some(Record {
        source,
        id: ncid_number(ncid)?,
        identifier: format!("ncid:{ncid}"),
        language: source.language(),
        isbns,
        title: title.trim().to_string(),
        original_language: String::new(),
        series,
        volume,
        author: source.author_id(&name),
        name,
        translators,
        publisher,
        year: dumps::year_of(text(&value["dc:date"])),
        classes,
        subjects,
        compilation: title.contains(" ; "),
        joins_only,
        ..Record::default()
    })
    .filter(|record| !record.title.is_empty() && !record.isbns.is_empty())
}

const NCL_SKIPPED: [&str; 3] = ["有聲出版品", "考試用書", "教科書"];
const NCL_SUBJECTS: [(&str, &str); 18] = [
    ("漫畫", "comics & graphic novels"),
    ("推理", "fiction / mystery & detective"),
    ("偵探", "fiction / mystery & detective"),
    ("懸疑", "fiction / thrillers"),
    ("奇幻", "fiction / fantasy"),
    ("玄幻", "fiction / fantasy"),
    ("科幻", "fiction / science fiction"),
    ("愛情", "fiction / romance"),
    ("言情", "fiction / romance"),
    ("歷史小說", "fiction / historical"),
    ("恐怖", "fiction / horror"),
    ("驚悚", "fiction / thrillers"),
    ("武俠", "fiction / action & adventure"),
    ("冒險", "fiction / action & adventure"),
    ("短篇", "fiction / short stories"),
    ("繪本", "picture books"),
    ("童話", "fairy tales"),
    ("詩", "poetry"),
];
const NCL_KIDS: [&str; 3] = ["兒童", "幼兒", "嬰幼兒"];
const NCL_AUTHOR_ROLES: [&str; 11] =
    ["編著", "圖文", "繪著", "圖著", "編撰", "原著", "原作", "著", "作", "撰", "文"];
const NCL_TRANSLATOR_ROLES: [&str; 3] = ["編譯", "翻譯", "譯"];

const LONGEST_CHINESE_NAME: usize = 3;

/// `喬治.歐威爾(George Orwell)` → `George Orwell`, but `吳宜錚(Sally Wu)` → `吳宜錚`.
fn ncl_name(name: &str) -> String {
    let written_out = name
        .strip_suffix(')')
        .and_then(|name| name.rsplit_once('('))
        .filter(|(local, original)| {
            let is_foreign =
                local.contains('.') || local.chars().count() > LONGEST_CHINESE_NAME;
            is_foreign && original.contains(' ')
        });
    normalized_name(written_out.map_or(name, |(_, original)| original))
}

fn ncl_credits(statement: &str) -> (String, Vec<String>) {
    let mut author = String::new();
    let mut translators = Vec::new();
    for credit in statement.split([';', '；', ',', '，', '、']) {
        let credit = credit.trim();
        let role =
            |roles: &[&str]| roles.iter().find_map(|role| credit.strip_suffix(role));
        if let Some(name) = role(&NCL_TRANSLATOR_ROLES) {
            translators.push(ncl_name(name));
        } else if let Some(name) = role(&NCL_AUTHOR_ROLES).filter(|_| author.is_empty()) {
            author = ncl_name(name);
        }
    }
    (author, translators)
}

const NCL_HALVES: [&str; 3] = ["上", "中", "下"];

/// `咒術迴戰 (第28冊)` → 28, `地獄反轉 (下冊)` → `下`. `(全一冊)` is a book in one volume.
fn ncl_volume(statement: &str) -> (&str, &str, u16) {
    let Some((name, label)) =
        statement.strip_suffix(')').and_then(|statement| statement.rsplit_once('('))
    else {
        return (statement, "", 0);
    };
    let name = name.trim_end();
    let part =
        label.trim_start_matches(['第', '卷']).trim_end_matches(['冊', '卷', '集']);
    match part.parse() {
        Ok(volume) if is_volume(volume, name, name) => (name, "", volume),
        _ if NCL_HALVES.contains(&part) => (name, part, 0),
        _ if ["全", "全一冊", "全套"].contains(&label) => (name, "", 0),
        _ => (statement, "", 0),
    }
}

pub fn ncl_record(line: &str) -> Option<Record> {
    let value: Value = serde_json::from_str(line).ok()?;
    let field = |key: &str| text(&value[key]);
    let skipped =
        [field("type"), field("shelf")].iter().any(|kind| NCL_SKIPPED.contains(kind));
    if skipped || !field("language").contains("中文") {
        return None;
    }
    let isbns = isbn_keys([field("isbn")].into_iter());
    let statement = field("title").replace("<<", "《").replace(">>", "》");
    let (names, part, volume) = ncl_volume(statement.trim());
    let (full, parallel) = names.split_once('=').unwrap_or((names, ""));
    let mut title = clean(full.split_once(':').map_or(full, |(main, _)| main));
    let mut original = clean(parallel.split_once(':').map_or(parallel, |(main, _)| main));
    // Both halves have the title of the whole book as their original, it would join them.
    let half = title.rsplit_once(". ").filter(|(_, half)| NCL_HALVES.contains(half));
    let (name, part) = half.unwrap_or((&title, part));
    if !part.is_empty() {
        title = format!("{name} {part}");
        original.clear();
    }
    let terms =
        vec![title.clone(), field("shelf").to_string(), field("keywords").to_string()];
    let mut subjects = mapped(&terms, &NCL_SUBJECTS);
    let novel = field("shelf") == "小說";
    subjects.extend(novel.then_some("fiction"));
    let audience = field("audience");
    let traits = Traits {
        kid: NCL_KIDS.iter().any(|kid| audience.contains(kid)),
        teen: audience == "青少年",
        fiction: novel,
    };
    let (subjects, classes) = finished(subjects, &traits);
    let (name, translators) = ncl_credits(field("author"));
    let source = Source::Ncl;
    let isbn = field("isbn");
    Some(Record {
        source,
        id: source.local_id(isbn),
        identifier: format!("isbn:{isbn}"),
        language: source.language(),
        isbns,
        series: if volume > 0 { title.clone() } else { String::new() },
        volume,
        joins_only: statement.trim().ends_with("(全套)"),
        title,
        original,
        author: source.author_id(&name),
        name,
        translators,
        publisher: field("publisher").to_string(),
        year: dumps::year_of(field("date")),
        format: if field("type").contains("電子書") { EBOOK } else { 0 },
        classes,
        subjects,
        ..Record::default()
    })
    .filter(|record| !record.title.is_empty() && !record.isbns.is_empty())
}

/// NDC literature classes end in the form: 9x1 poetry, 9x2 drama, 9x3 fiction.
fn ndc_form(class: &str) -> Option<char> {
    let mut digits = class.chars();
    (digits.next() == Some('9')).then_some(())?;
    digits.nth(1)
}

fn is_ndc_life_story(class: &str) -> bool {
    let biography = class.starts_with("28") && !class.starts_with("288");
    let narrative =
        !class.starts_with("90") && matches!(ndc_form(class), Some('5' | '6'));
    biography || narrative
}

/// The number follows the subtitle and the parallel title, `新宿スワン : 副題. 5`, without a
/// full stop after another mark: `ゆるキャン△ 18`.
fn ndl_title<'a>(full: &'a str, volume: &str) -> (String, bool) {
    let head = full.strip_suffix(volume).filter(|_| !volume.is_empty());
    let after_mark = |head: &'a str| {
        let head = head.strip_suffix(' ')?;
        head.ends_with(|last: char| !last.is_alphanumeric()).then_some(head)
    };
    let numbered =
        head.and_then(|head| head.strip_suffix(". ").or_else(|| after_mark(head)));
    let main = numbered.unwrap_or(full);
    let main = main.split(" = ").next().unwrap_or(main);
    let main = main.split(" : ").next().unwrap_or(main);
    (clean(main), numbered.is_some())
}

pub fn ndl_record(line: &str) -> Option<Record> {
    let value: Value = serde_json::from_str(line).ok()?;
    let first = |key: &str| text(&value[key]);
    if !texts(&value["languages"]).contains(&"jpn") {
        return None;
    }
    let class = first("classes");
    let genres = texts(&value["genres"]);
    let comics = class.starts_with("726.1") || genres.contains(&"漫画");
    let picture = class.starts_with("726.6") || genres.contains(&"絵本");
    let form = ndc_form(class);
    let children = class.starts_with("909");
    let terms: Vec<String> = [&value["subjects"], &value["genres"], &value["series"]]
        .into_iter()
        .flat_map(texts)
        .map(str::to_string)
        .collect();
    let mut subjects = mapped(&terms, &CINII_SUBJECTS);
    subjects.extend(comics.then_some("comics & graphic novels"));
    subjects.extend(picture.then_some("picture books"));
    subjects.extend((form == Some('1')).then_some("poetry"));
    subjects.extend((form == Some('2')).then_some("drama"));
    let fiction = form == Some('3') || children || comics;
    let life_story = !fiction
        && (is_ndc_life_story(class) || mentions(&terms, &JAPANESE_LIFE_STORIES));
    subjects.extend(life_story.then_some(BIOGRAPHY));
    let traits = Traits {
        kid: children || texts(&value["audience"]).contains(&"児童"),
        teen: false,
        fiction,
    };
    let reported = mentions(&[first("title").to_string()], &JAPANESE_REPORTS);
    let joins_only = reported || mentions(&terms, &JAPANESE_REPORTS);
    let (subjects, classes) = finished(subjects, &traits);

    let creators = texts(&value["creators"]).join(" ; ").replace(['[', ']'], "");
    let (name, translators) = cinii_clauses(&creators);
    let original = texts(&value["descriptions"])
        .into_iter()
        .find_map(|description| description.strip_prefix("原タイトル: "))
        .map(|title| clean(title.split(" (").next().unwrap_or(title)));
    let volume = first("volume");
    let (title, numbered) = ndl_title(first("title"), volume);
    let series = if numbered { title.clone() } else { clean(first("series")) };
    let source = Source::Ndl;
    let id = first("id");
    Some(Record {
        source,
        id: source.local_id(id),
        identifier: format!("ndl:{id}"),
        language: source.language(),
        isbns: isbn_keys(texts(&value["isbns"]).into_iter()),
        volume: first_number(volume)
            .filter(|&volume| !series.is_empty() && is_volume(volume, &series, &title))
            .unwrap_or_default(),
        title,
        original: original.unwrap_or_default(),
        original_language: first("originals").to_string(),
        series,
        author: source.author_id(&name),
        name,
        translators,
        publisher: clean(first("publisher")),
        year: dumps::year_of(first("issued")),
        price: price_of(first("price")),
        format: if comics { COMIC } else { 0 },
        classes,
        subjects,
        joins_only,
        ..Record::default()
    })
    .filter(|record| !record.title.is_empty() && !record.isbns.is_empty())
}

const BANQ_FICTION: [&str; 4] =
    ["Romans, nouvelles, etc.", "Romans", "Fiction", "Bandes dessinées"];
const BANQ_SUBJECTS: [(&str, &str); 11] = [
    ("policier", "fiction / mystery & detective"),
    ("Enquêtes policières", "fiction / mystery & detective"),
    ("Science-fiction", "fiction / science fiction"),
    ("Fantastique", "fiction / fantasy"),
    ("Romans d'amour", "fiction / romance"),
    ("Romans historiques", "fiction / historical"),
    ("Horreur", "fiction / horror"),
    ("Bandes dessinées", "comics & graphic novels"),
    ("Albums illustrés", "picture books"),
    ("Poésie", "poetry"),
    ("Théâtre", "drama"),
];

fn csv_fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut quoted = false;
    let mut characters = line.trim_end().chars().peekable();
    while let Some(character) = characters.next() {
        let field = fields.last_mut().expect("field");
        match character {
            '"' if quoted && characters.peek() == Some(&'"') => {
                characters.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(String::new()),
            _ => field.push(character),
        }
    }
    fields
}

pub fn banq_record(line: &str) -> Option<Record> {
    let fields = csv_fields(line);
    let field = |index: usize| fields.get(index).map_or("", |value| value.trim());
    if field(19) != "français" || field(11) != "PUBLIÉ" {
        return None;
    }
    let isbn = field(1);
    let genre = field(15);
    let terms = vec![genre.to_string(), field(9).to_string()];
    let subjects = mapped(&terms, &BANQ_SUBJECTS);
    let fiction = BANQ_FICTION.contains(&genre);
    let traits =
        Traits { kid: genre == "Ouvrages pour la jeunesse", teen: false, fiction };
    let (subjects, classes) = finished(subjects, &traits);
    let name = normalized_name(&format!("{} {}", field(4), field(3)));
    let title = field(2).split(" : ").next().unwrap_or_default();
    let source = Source::Banq;
    Some(Record {
        source,
        id: source.local_id(isbn),
        identifier: format!("banq:{}", field(0)),
        language: source.language(),
        isbns: isbn_keys([isbn].into_iter()),
        title: clean(title.trim_end_matches([' ', ';', ':', '/'])),
        author: source.author_id(&name),
        name,
        publisher: clean(field(10)),
        year: dumps::year_of(field(12)),
        classes,
        subjects,
        ..Record::default()
    })
    .filter(|record| !record.title.is_empty() && !record.isbns.is_empty())
}

const HBZ_GREY_LITERATURE: [&str; 4] = ["thesis", "proceedings", "report", "schoolbook"];
const HBZ_FICTION: [&str; 2] = ["fiktionale darstellung", "erzählende literatur"];

fn hbz_is_in(value: &Value, isbns: &[&str], language: usize) -> bool {
    let codes = items(&value["language"]).into_iter().map(|code| tail(text(&code["id"])));
    let codes: Vec<&str> = codes.collect();
    if !codes.is_empty() {
        return codes.iter().any(|code| catalog::target_language(code) == Some(language));
    }
    let detected = catalog::detect_language(text(&value["title"]));
    isbns.iter().any(|isbn| catalog::isbn_language(isbn) == Some(language))
        && detected.is_none_or(|detected| detected == language)
}

/// `Harry Potter, 1: Der Stein der Weisen` of the series `Harry Potter`.
fn hbz_title(title: &str, parents: &[(&str, u16)]) -> Option<String> {
    let part = parents.iter().find_map(|&(name, volume)| {
        let rest = title.strip_prefix(name)?.strip_prefix(", ")?;
        Some((name, volume, rest.split_once(": ").map_or("", |(_, part)| part)))
    });
    match part {
        None => Some(title.to_string()),
        Some((name, volume, "")) => (volume > 0).then(|| format!("{name} {volume}")),
        Some((.., part)) => Some(part.to_string()),
    }
}

fn hbz_credits(value: &Value) -> (Option<&Value>, Vec<people::Credit>) {
    let credits = items(&value["contribution"]);
    let person = |credit: &&&Value| texts(&credit["agent"]["type"]).contains(&"Person");
    let role = |credit: &Value| tail(text(&credit["role"]["id"])).to_string();
    let author = credits.iter().filter(person).find(|credit| role(credit) == "aut");
    let helping = credits.iter().filter(person).filter_map(|credit| {
        let name = marc::heading_name(text(&credit["agent"]["label"]));
        Some((people::role_of(&role(credit))?, name))
    });
    let contributors = helping.take(people::MAX_CONTRIBUTORS).collect();
    (author.map(|credit| &credit["agent"]), contributors)
}

pub fn hbz_record(line: &str, source: Source) -> Option<Record> {
    let value: Value = serde_json::from_str(line).ok()?;
    let kinds = texts(&value["type"]);
    let numbers = texts(&value["isbn"]);
    let isbns = isbn_keys(numbers.iter().copied());
    let language = source.language();
    if !kinds.contains(&"Book")
        || isbns.is_empty()
        || !hbz_is_in(&value, &numbers, language)
    {
        return None;
    }

    let main = text(&value["title"]).split(", ").next().unwrap_or_default();
    let parents: Vec<(&str, u16)> = items(&value["isPartOf"])
        .into_iter()
        .map(|part| {
            let parent = items(&part["hasSuperordinate"]).into_iter().next();
            let name = parent.map_or("", |parent| text(&parent["label"]));
            let volume = first_number(text(&part["numbering"]));
            (name, volume.filter(|&volume| is_volume(volume, name, main)).unwrap_or(0))
        })
        .filter(|(name, _)| !name.is_empty())
        .collect();
    let (series, volume) = parents
        .iter()
        .filter(|&&(_, volume)| volume > 0)
        .find_map(|&(name, volume)| Some((release::parse_series(&[name])?.0, volume)))
        .unwrap_or_default();
    let title = hbz_title(text(&value["title"]), &parents)?;
    let title = clean(title.split(" : ").next().unwrap_or_default());

    let labels = items(&value["natureOfContent"]).into_iter().map(|term| &term["label"]);
    let terms: Vec<String> =
        labels.map(text).chain(kinds).map(|term| term.to_lowercase()).collect();
    let joins_only =
        mentions(&terms, marc::UNION.skipped) || mentions(&terms, &HBZ_GREY_LITERATURE);
    let mut subjects = mapped(&terms, marc::UNION.subjects);
    if terms.iter().any(|term| matches!(term.as_str(), "biography" | "autobiografie")) {
        subjects.push(BIOGRAPHY);
    }
    let traits = Traits {
        kid: mentions(&terms, marc::UNION.kids),
        teen: mentions(&terms, marc::UNION.teens),
        fiction: mentions(&terms, &HBZ_FICTION),
    };
    let (subjects, classes) = finished(subjects, &traits);
    let dewey = items(&value["subject"])
        .into_iter()
        .filter(|subject| text(&subject["source"]["label"]).starts_with("Dewey"));
    let topic =
        dewey.filter_map(|subject| tags::dewey_topic(text(&subject["notation"]))).next();

    let (author, contributors) = hbz_credits(&value);
    let name = author.map_or("", |agent| text(&agent["label"]));
    let name = marc::heading_name(name);
    let gnd = author.map_or("", |agent| text(&agent["gndIdentifier"]));
    let gnd = (!gnd.is_empty()).then(|| format!("gnd:{gnd}"));
    let original = text(&value["exampleOfWork"]["label"]).strip_suffix(" dt.");
    let publication = items(&value["publication"]).into_iter().next();
    let published = |key: &str| publication.map_or("", |event| text(&event[key]));
    let media = items(&value["medium"]);
    let is_online = |medium: &&Value| text(&medium["label"]) == "Online-Ressource";
    let control = text(&value["almaMmsId"]);
    let number = text(&value["hbzId"]).trim_start_matches("HT");
    Some(Record {
        source,
        id: source.local_id(if number.is_empty() { control } else { number }),
        identifier: format!("hbz:{control}"),
        language,
        isbns,
        title,
        original: original.map(clean).unwrap_or_default(),
        series,
        volume,
        author: source.author_id(&name),
        authority: gnd.as_ref().map_or(0, |id| libraries::hash(&[id.as_bytes()])),
        authorities: gnd.into_iter().collect(),
        name,
        translators: marc::translators(&contributors),
        contributors,
        publisher: clean(published("publishedBy")),
        year: dumps::year_of(published("startDate")),
        format: if media.iter().any(is_online) { EBOOK } else { 0 },
        classes: Classes { topic, ..classes },
        subjects,
        themes: tags::themes_of(texts(&value["subjectslabels"])),
        joins_only,
        ..Record::default()
    })
    .filter(|record| !record.title.is_empty() && !control.is_empty())
}

/// Science publishers of these countries mostly print English books.
const CROSSREF_ENGLISH_PRINTERS: [&str; 5] = ["de", "nl", "sv", "da", "no"];

/// A book in the registry of DOIs, which does not state languages.
pub fn crossref_record(line: &str) -> Option<Record> {
    let value: Value = serde_json::from_str(line).ok()?;
    let numbers = texts(&value["ISBN"]);
    let isbns = isbn_keys(numbers.iter().copied());
    let first =
        |key: &str| clean(texts(&value[key]).into_iter().next().unwrap_or_default());
    let title = first("title");
    let printed_in = numbers.first().and_then(|isbn| catalog::isbn_language(isbn));
    let printed_in = printed_in.filter(|&language| {
        !CROSSREF_ENGLISH_PRINTERS.contains(&crate::LANGUAGES[language])
    });
    let named = format!("{title} {}", first("subtitle"));
    let language = catalog::detect_language(&named).or(printed_in)?;
    let part = |key: &str| text(&value["author"][0][key]);
    let name = marc::heading_name(&format!("{}, {}", part("family"), part("given")));
    let name = if part("family").is_empty() { String::new() } else { name };
    let year = value["published"]["date-parts"][0][0].as_u64().unwrap_or(0);
    let publisher = clean(text(&value["publisher"]));
    // `Oxford University PressNew York`
    let press = publisher.strip_suffix("Oxford").or(publisher.strip_suffix("New York"));
    let press = press.filter(|press| press.ends_with("Press"));
    let doi = text(&value["DOI"]);
    let source = Source::Crossref;
    Some(Record {
        source,
        id: source.pooled_id(doi),
        identifier: format!("crossref:{doi}"),
        language,
        isbns,
        author: source.author_id(&name),
        name,
        publisher: press.map(str::to_string).unwrap_or(publisher),
        year: dumps::year_of(&year.to_string()),
        title,
        ..Record::default()
    })
    .filter(|record| !record.title.is_empty() && !record.isbns.is_empty())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn triples(resource: &str, lines: &[(&str, &str)]) -> String {
        let subject = format!("<{BNB_RESOURCE}{resource}>");
        let line = |(predicate, object): &(&str, &str)| {
            format!("{subject} <{predicate}> {object} .\n")
        };
        lines.iter().map(line).collect()
    }

    #[test]
    fn ncl_volumes_are_cut_off_their_title() {
        assert_eq!(ncl_volume("咒術迴戰 (第28冊)"), ("咒術迴戰", "", 28));
        assert_eq!(ncl_volume("大唐遺案錄 (卷3)"), ("大唐遺案錄", "", 3));
        assert_eq!(ncl_volume("港口的故事(全一冊)"), ("港口的故事", "", 0));
        assert_eq!(ncl_volume("港口: 海 (全套)"), ("港口: 海", "", 0));
        assert_eq!(ncl_volume("地獄反轉= Hell (下冊)"), ("地獄反轉= Hell", "下", 0));
        for title in ["港口 (完全版)", "港口 (2024)", "港口"] {
            assert_eq!(ncl_volume(title), (title, "", 0));
        }
    }

    #[test]
    fn ncl_halves_share_no_title() {
        let half = |title: &str| {
            let line = format!(
                r#"{{"isbn":"9786267406885","title":"{title}","language":"繁體中文"}}"#
            );
            let record = ncl_record(&line).expect("record");
            (record.title, record.original)
        };
        assert_eq!(half("告別命運. 下").0, "告別命運 下");
        assert_eq!(
            half("地獄反轉= Hell bent (上冊)"),
            ("地獄反轉 上".to_string(), String::new())
        );
        assert_eq!(
            half("地獄反轉= Hell bent (第2冊)"),
            ("地獄反轉".to_string(), "Hell bent".to_string())
        );
    }

    #[test]
    fn ncl_compound_roles_leave_no_marker() {
        assert_eq!(ncl_credits("林小瑜編著").0, "林小瑜");
        assert_eq!(ncl_credits("幾米圖文").0, "幾米");
        assert_eq!(ncl_credits("金庸著").0, "金庸");
        assert_eq!(ncl_credits("喬治.歐威爾(George Orwell)著").0, "George Orwell");
        assert_eq!(ncl_credits("吳宜錚(Sally Wu)著").0, "吳宜錚");
        assert_eq!(ncl_credits("(明)馮夢龍著").0, "馮夢龍");
        assert_eq!(ncl_credits("村上春樹著；賴明珠編譯").1, ["賴明珠"]);
    }

    #[test]
    fn bnb_publishers_take_the_label_most_like_their_id() {
        let best = |agent: &str, labels: &[&'static str]| {
            *labels.iter().max_by_key(|label| label_quality(agent, label)).expect("label")
        };
        let glued = ["Vell UniversityPress", "Vell University Press", "distributor"];
        assert_eq!(best("VellUniversityPress", &glued), "Vell University Press");
        let company = ["Harbour House, Oxford OX1 5BP", "V.E.L", "VEL"];
        assert_eq!(best("VEL", &company), "VEL");
        let torn = ["Vell- Brand", "Vell -Brand", "Vell-Brand", "Vell-Bra nd"];
        assert_eq!(best("Vell-Brand", &torn), "Vell-Brand");
        let pair = ["Vell& Brand", "Vell & Brand", "Vell&Brand", "Vell ' Brand"];
        assert_eq!(best("Vell%26Brand", &pair), "Vell & Brand");
    }

    #[test]
    fn bnb_fiction_kept_with_series_and_year() {
        let dc = "http://purl.org/dc/terms";
        let ddc = "<http://bnb.data.bl.uk/id/concept/ddc/e23";
        let event = format!(
            "<{BNB_RESOURCE}011022431/publicationevent/LondonScholastic1997> \
             <http://purl.org/NET/c4dm/event.owl#time> \
             <http://reference.data.gov.uk/id/year/1997> .\n\
             <{BNB_RESOURCE}011022431/publicationevent/LondonScholastic1997> \
             <http://purl.org/NET/c4dm/event.owl#agent> <{BNB_AGENT}Scholastic> .\n\
             <{BNB_AGENT}Scholastic> <http://www.w3.org/2000/01/rdf-schema#label> \
             \"Scholastic\" .\n"
        );
        let fiction = triples(
            "011022431",
            &[
                (&format!("{dc}/title"), "\"The subtle knife\""),
                (
                    "http://www.w3.org/2000/01/rdf-schema#label",
                    "\"The subtle knife / Philip Pullman\"",
                ),
                ("http://purl.org/ontology/bibo/isbn13", "\"9780590542432\""),
                (&format!("{dc}/isPartOf"), &format!("<{BNB_SERIES}Hisdarkmaterials>")),
                (&format!("{dc}/language"), "<http://lexvo.org/id/iso639-3/eng>"),
                (&format!("{dc}/subject"), &format!("{ddc}/823.92>")),
            ],
        );
        let manual = triples(
            "011022432",
            &[
                (&format!("{dc}/title"), "\"Caf\\u00E9 accounts\""),
                ("http://purl.org/ontology/bibo/isbn13", "\"9780141363356\""),
                (&format!("{dc}/language"), "<http://lexvo.org/id/iso639-3/eng>"),
                (&format!("{dc}/subject"), &format!("{ddc}/657.2>")),
            ],
        );
        let label = format!(
            "<{BNB_SERIES}Hisdarkmaterials> <http://www.w3.org/2000/01/rdf-schema#label> \
             \"His dark materials\" .\n"
        );
        let path = std::env::temp_dir().join(format!("bnb-{}.nt", std::process::id()));
        std::fs::write(&path, format!("{event}{fiction}{manual}{label}"))
            .expect("fixture");
        let records = bnb_records(path.to_str().expect("utf-8 path"));
        std::fs::remove_file(&path).ok();
        assert_eq!(records.len(), 2);
        assert!(records[1].subjects.is_empty() && !records[1].joins_only);
        let record = &records[0];
        assert_eq!(record.title, "The subtle knife");
        assert_eq!(record.name, "Philip Pullman");
        assert_eq!(record.series, "His dark materials");
        assert_eq!(record.year, 1997);
        assert_eq!(record.publisher, "Scholastic");
        assert_eq!(record.language, crate::language_index("en"));
    }

    #[test]
    fn bnb_series_phrasing_reduced_to_name() {
        assert_eq!(bnb_series("A Discworld novel"), "Discworld");
        assert_eq!(bnb_series("An Inspector Montalbano mystery"), "Inspector Montalbano");
        assert_eq!(
            bnb_series("The No. 1 Ladies' Detective Agency series"),
            "The No. 1 Ladies' Detective Agency"
        );
        assert_eq!(
            bnb_series("A Series of Unfortunate Events"),
            "A Series of Unfortunate Events"
        );
    }

    #[test]
    fn bnb_title_after_series_name_used() {
        let draft = BnbDraft {
            title: "Red dwarf : infinity welcomes careful drivers".to_string(),
            series: "Reddwarf".to_string(),
            isbns: vec![1],
            english: true,
            ..BnbDraft::default()
        };
        let labels = Labels {
            series: HashMap::from([("Reddwarf".to_string(), "Red dwarf".to_string())]),
            ..Labels::default()
        };
        assert_eq!(draft.record(&labels).title, "Infinity welcomes careful drivers");
    }

    #[test]
    fn libris_and_national_library_of_korea_publishers_read() {
        let libris = serde_json::json!({"@graph": [
            {"controlNumber": "123"},
            {
                "@type": "Print",
                "instanceOf": {
                    "language": [{"@id": "https://id.kb.se/language/swe"}],
                    "genreForm": [{"@id": "https://id.kb.se/term/saogf/Romaner"}],
                    "contribution": [{
                        "role": [{"@id": "https://id.kb.se/relator/illustrator"}],
                        "agent": {"givenName": "Ilon", "familyName": "Wikland"},
                    }],
                },
                "identifiedBy": [{
                    "@type": "ISBN",
                    "value": "9789100123451",
                    "qualifier": ["ny utg.", "häftad"],
                    "acquisitionTerms": ["£4.95 : CIP entry"],
                }],
                "hasTitle": [{"@type": "Title", "mainTitle": "Mio, min Mio"}],
                "publication": [
                    {"year": "1954", "agent": {"label": ["Rabén & Sjögren"]}},
                ],
            },
        ]});
        let line = libris.to_string();
        let names = HashMap::new();
        let record = libris_record(line.as_bytes(), &names).expect("libris record");
        assert_eq!(record.publisher, "Rabén & Sjögren");
        assert_eq!(record.year, 1954);
        assert_eq!(
            (record.format, record.price.as_str()),
            (crate::libraries::PAPERBACK, "£4.95")
        );
        assert_eq!(record.contributors, [("illustrator", "Ilon Wikland".to_string())]);

        let korean = concat!(
            r#"{"@id": "http://lod.nl.go.kr/resource/KMO1","#,
            r#""http://id.loc.gov/ontologies/bibframe/language": "language/kor","#,
            r#""kdc": "813.6", "title": "채식주의자", "isbn": "9788936433598","#,
            r#""label": "채식주의자 / 한강 지음 ; 데보라 스미스 옮김","#,
            r#""publisher": "창비", "issuedYear": "2007"}"#,
        );
        let record = nlk_record(korean).expect("national library of korea record");
        assert_eq!(record.publisher, "창비");
        assert_eq!(record.translators, ["데보라 스미스"]);
    }

    #[test]
    fn bnb_literals_unescaped() {
        assert_eq!(literal("\"Caf\\u00E9 \\\"noir\\\"\"@en"), "Café \"noir\"");
    }

    const CINII_NOVEL: &str = concat!(
        "{",
        r#""title": "ノルウェイの森 : 長編小説","#,
        r#""@id": "https://ci.nii.ac.jp/ncid/BD2121585X","#,
        r#""dc:date": "2004","#,
        r#""dc:creator": "村上春樹著","#,
        r#""dc:publisher": ["講談社"],"#,
        r#""dcterms:isPartOf": [{"@id": "https://ci.nii.ac.jp/ncid/BN00000001","#,
        r#" "dc:title": "講談社文庫"}],"#,
        r#""dcterms:hasPart": [{"@id": "urn:isbn:9784062748681"}],"#,
        r#""cinii:ownerCount": "12""#,
        "}"
    );

    #[test]
    fn cinii_novel_parsed() {
        let record = cinii_record(CINII_NOVEL).expect("record");
        assert_eq!(record.id, 14_000_000 + 2_121_585);
        assert_eq!(record.identifier, "ncid:BD2121585X");
        assert_eq!(record.language, crate::language_index("ja"));
        assert_eq!(record.title, "ノルウェイの森");
        assert_eq!(record.name, "村上春樹");
        assert_eq!(record.publisher, "講談社");
        assert_eq!(record.year, 2004);
        assert!(!record.joins_only);
        assert_eq!(record.subjects, ["fiction"]);
    }

    #[test]
    fn cinii_reports_only_join_and_foreign_books_skipped() {
        let report =
            CINII_NOVEL.replace("ノルウェイの森 : 長編小説", "訪日外国人の消費動向");
        let report = report.replace("講談社文庫", "観光白書");
        let record = cinii_record(&report).expect("record");
        assert!(!record.joins_only && !record.subjects.contains(&"fiction"));
        let survey = report.replace("観光白書", "調査報告書");
        assert!(cinii_record(&survey).expect("record").joins_only);
        let english = CINII_NOVEL.replace("ノルウェイの森 : 長編小説", "What is visible");
        assert!(cinii_record(&english.replace("講談社", "Twelve")).is_none());
        let translated =
            CINII_NOVEL.replace("村上春樹著", "J.K.ローリング作 ; 松岡佑子訳");
        let record = cinii_record(&translated).expect("record");
        assert_eq!(
            (record.name.as_str(), record.translators.as_slice()),
            ("J.K.ローリング", &["松岡佑子".to_string()][..])
        );
        let unknown = CINII_NOVEL.replace("ncid/BD2121585X", "ncid/ZZ2121585X");
        assert!(cinii_record(&unknown).is_none());
    }

    const NDL_NOVEL: &str = concat!(
        r#"{"id": ["000007628340"], "isbns": ["4-562-03848-9"],"#,
        r#" "title": ["ハリー・ポッターと賢者の石 = Harry Potter. 1"],"#,
        r#" "series": ["静山社ペガサス文庫"], "volume": ["1"],"#,
        r#" "creators": ["J.K.ローリング 作", "[松岡佑子] [訳]"],"#,
        r#" "publisher": ["静山社"], "issued": ["2014"], "classes": ["933.7"],"#,
        r#" "subjects": [], "genres": [], "audience": ["児童"], "languages": ["jpn"],"#,
        r#" "originals": ["eng"], "price": ["680円 (税別)"],"#,
        r#" "descriptions": ["原タイトル: Harry Potter and the philosopher's stone"]}"#
    );

    #[test]
    fn ndl_translated_novel_parsed() {
        let record = ndl_record(NDL_NOVEL).expect("record");
        assert_eq!(record.id, 845_000_000 + 7_628_340);
        assert_eq!(record.identifier, "ndl:000007628340");
        assert_eq!(record.title, "ハリー・ポッターと賢者の石");
        let numbered = ("ハリー・ポッターと賢者の石", 1);
        assert_eq!((record.series.as_str(), record.volume), numbered);
        assert_eq!(record.name, "J.K.ローリング");
        assert_eq!(record.translators, ["松岡佑子"]);
        assert_eq!(record.original, "Harry Potter and the philosopher's stone");
        assert_eq!(record.original_language, "eng");
        assert_eq!((record.year, record.price.as_str()), (2014, "680円"));
        assert_eq!(record.subjects, ["juvenile fiction"]);
        assert!(!record.joins_only);
    }

    #[test]
    fn ndl_essays_comics_and_poetry_classed() {
        let essays = ndl_record(&NDL_NOVEL.replace("933.7", "914.6")).expect("record");
        assert!(!essays.joins_only && !essays.subjects.contains(&"fiction"));
        let poems = NDL_NOVEL.replace("933.7", "911.56").replace("児童", "一般");
        assert_eq!(ndl_record(&poems).expect("record").subjects, ["poetry"]);
        let comics = NDL_NOVEL.replace(r#""genres": []"#, r#""genres": ["漫画"]"#);
        let comics = ndl_record(&comics).expect("record");
        assert_eq!((comics.format, comics.classes.comics), (COMIC, 1));
        assert!(ndl_record(&NDL_NOVEL.replace("jpn", "eng")).is_none());
    }

    #[test]
    fn ndl_numbered_titles_are_their_own_series() {
        let manga = NDL_NOVEL
            .replace(
                "ハリー・ポッターと賢者の石 = Harry Potter. 1",
                "ジオブリーダーズ. 13",
            )
            .replace("静山社ペガサス文庫", "コミック ; 821. YKコミックス")
            .replace(r#""volume": ["1"]"#, r#""volume": ["13"]"#);
        let subtitled =
            manga.replace("ジオブリーダーズ. 13", "ジオブリーダーズ : 魍魎. 13");
        for manga in [&manga, &subtitled] {
            let record = ndl_record(manga).expect("record");
            assert_eq!((record.title.as_str(), record.volume), ("ジオブリーダーズ", 13));
        }
        assert_eq!(ndl_title("港です! 2", "2"), ("港です!".to_string(), true));
        assert_eq!(ndl_title("港 2", "2"), ("港 2".to_string(), false));
        let record = ndl_record(&manga).expect("record");
        assert_eq!(record.title, "ジオブリーダーズ");
        assert_eq!((record.series.as_str(), record.volume), ("ジオブリーダーズ", 13));
        let late = manga.replace("ズ. 13", "ズ. 108").replace("[\"13\"]", "[\"108\"]");
        assert_eq!(ndl_record(&late).expect("record").volume, 108);
        let imprint = NDL_NOVEL.replace(r#""volume": ["1"]"#, r#""volume": ["108"]"#);
        assert_eq!(ndl_record(&imprint).expect("record").volume, 0);
    }

    #[test]
    fn japanese_life_stories_kept_as_biographies() {
        let adult = NDL_NOVEL.replace("児童", "一般");
        for class in ["289.1", "916", "915.6"] {
            let memoir = ndl_record(&adult.replace("933.7", class)).expect("record");
            assert!(!memoir.joins_only, "{class}");
            assert_eq!(memoir.subjects, [BIOGRAPHY]);
        }
        let genealogy = ndl_record(&adult.replace("933.7", "288.2")).expect("record");
        assert!(!genealogy.subjects.contains(&BIOGRAPHY));
        let diary = CINII_NOVEL.replace("ノルウェイの森 : 長編小説", "アンネの日記");
        let diary = cinii_record(&diary.replace("講談社文庫", "文春")).expect("record");
        assert_eq!(
            (diary.joins_only, diary.subjects.as_slice()),
            (false, &[BIOGRAPHY][..])
        );
    }

    #[test]
    fn swedish_life_stories_kept_as_biographies() {
        let libris = |work: serde_json::Value| {
            let mut work = work;
            work["language"] =
                serde_json::json!([{"@id": "https://id.kb.se/language/swe"}]);
            let line = serde_json::json!({"@graph": [
                {"controlNumber": "124"},
                {
                    "@type": "Print",
                    "instanceOf": work,
                    "identifiedBy": [{"@type": "ISBN", "value": "9789100123451"}],
                    "hasTitle": [{"@type": "Title", "mainTitle": "Mitt liv"}],
                },
            ]});
            libris_record(line.to_string().as_bytes(), &HashMap::new())
        };
        let society = libris(serde_json::json!({"classification": [{"code": "Oh"}]}));
        assert!(society.expect("nonfiction").subjects.is_empty());
        let saogf = "https://id.kb.se/term/saogf/Sj%C3%A4lvbiografier";
        let memoirs = [
            serde_json::json!({"genreForm": [{"@id": saogf}]}),
            serde_json::json!({"classification": [{"code": "Lz Lindgren, Astrid"}]}),
        ];
        for work in memoirs {
            assert_eq!(libris(work).expect("life story").subjects, [BIOGRAPHY]);
        }
    }

    #[test]
    fn english_life_stories_kept_as_biographies() {
        let dc = "http://purl.org/dc/terms";
        let book = |id: &str, subject: &str| {
            let draft = triples(
                id,
                &[
                    (&format!("{dc}/title"), "\"A life\""),
                    ("http://purl.org/ontology/bibo/isbn13", "\"9780141363356\""),
                    (&format!("{dc}/language"), "<http://lexvo.org/id/iso639-3/eng>"),
                    (&format!("{dc}/subject"), subject),
                ],
            );
            let mut scan = BnbScan::default();
            for (subject, predicate, object) in draft.lines().filter_map(triple) {
                scan.line(subject, predicate, object);
            }
            scan.flush("");
            let labels = Labels::default();
            scan.drafts.into_iter().map(|draft| draft.record(&labels)).next()
        };
        let concept = "http://bnb.data.bl.uk/id/concept";
        let genealogy = book("1", &format!("<{concept}/ddc/e23/929.2>"));
        assert!(genealogy.expect("nonfiction").subjects.is_empty());
        let signals = [
            format!("<{concept}/ddc/e23/920.71>"),
            format!("<{concept}/lcsh/ActressesUnitedStatesBiography>"),
        ];
        for subject in signals {
            let record = book("2", &subject).expect("life story");
            assert_eq!(record.subjects, [BIOGRAPHY]);
        }
    }

    pub fn nbt_fixture() -> String {
        let book = |ppn: &str, lines: &[(&str, &str)]| -> String {
            let subject = format!("<{NBT_RECORD}{ppn}>");
            let line = |(predicate, object): &(&str, &str)| {
                format!("{subject} <{predicate}> {object} .\n")
            };
            lines.iter().map(line).collect()
        };
        let schema = |name: &str| format!("http://schema.org/{name}");
        let node = |id: &str| format!("<{NBT_NODE}{id}>");
        let label = "http://www.w3.org/2000/01/rdf-schema#label";
        let kind = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
        let novel = book(
            "03597530X",
            &[
                ("http://purl.org/dc/terms#issued", "\"1946\""),
                (&schema("genre"), "<http://data.bibliotheken.nl/id/thes/p075629410>"),
                (&schema("inLanguage"), "\"nl\""),
                (&schema("isbn"), "\"90-414-1234-6\""),
                (&schema("isPartOf"), &format!("<{NBT_RECORD}821576313>")),
                (
                    &schema("issueNumber"),
                    "\"3\"^^<http://www.w3.org/2001/XMLSchema#integer>",
                ),
                (&schema("name"), "\"De laatste etappe : roman\""),
                (&schema("publication"), &node("pub")),
                (&schema("translationOfWork"), &node("original")),
                (kind, "<http://schema.org/Book>"),
                (
                    label,
                    "\"De laatste etappe / Ernest Hemingway ; vert. door Nico Rost\"",
                ),
            ],
        );
        let manual = book(
            "035975113",
            &[
                (&schema("inLanguage"), "\"nl\""),
                (&schema("isbn"), "\"907031133X\""),
                (&schema("name"), "\"Handleiding voor de gebruiker\""),
                (kind, "<http://schema.org/Book>"),
            ],
        );
        let series = book(
            "821576313",
            &[
                (&schema("name"), "\"Grote ABC\""),
                (kind, "<http://schema.org/BookSeries>"),
            ],
        );
        let nodes = format!(
            "{} <{label}> \"A farewell to arms\" .\n\
             {} <{label}> \"Antwerpen : De Magneet. 1946\" .\n",
            node("original"),
            node("pub"),
        );
        format!(
            "<http://data.bibliotheken.nl/nbt> {{\n{manual}{novel}{series}{nodes}}}\n"
        )
    }

    pub fn nbt_fixture_records() -> Vec<Record> {
        let path = std::env::temp_dir().join(format!("nbt-{}.trig", std::process::id()));
        std::fs::write(&path, nbt_fixture()).expect("fixture");
        let records = nbt_records(path.to_str().expect("utf-8 path"));
        std::fs::remove_file(&path).ok();
        records
    }

    #[test]
    fn nbt_novel_read_with_series_original_and_translator() {
        let records = nbt_fixture_records();
        assert_eq!(records.len(), 2);
        let manual = &records[0];
        assert!(!manual.joins_only && manual.subjects.is_empty());
        let novel = &records[1];
        assert!(!novel.joins_only);
        assert_eq!(novel.identifier, "ppn:03597530X");
        assert_eq!(novel.title, "De laatste etappe");
        assert_eq!(novel.name, "Ernest Hemingway");
        assert_eq!(novel.translators, ["Nico Rost"]);
        assert_eq!(novel.original, "A farewell to arms");
        assert_eq!((novel.series.as_str(), novel.volume), ("Grote ABC", 3));
        assert_eq!(novel.publisher, "De Magneet");
        assert_eq!(novel.year, 1946);
        assert_eq!(novel.subjects, ["fiction"]);
        assert_eq!(novel.language, crate::language_index("nl"));
        assert_eq!(novel.isbns, [catalog::isbn_key("9789041412348").expect("isbn")]);
    }

    fn hbz_line(changes: Value) -> String {
        let mut value = serde_json::json!({
            "type": ["BibliographicResource", "Book"],
            "medium": [{"label": "Print"}],
            "title": "Harry Potter, 1: Harry Potter und der Stein der Weisen",
            "almaMmsId": "990187345100206441",
            "hbzId": "HT016844757",
            "isbn": ["3551551677", "9783551551672"],
            "publication": [{"startDate": "1998", "publishedBy": ["Carlsen"]}],
            "isPartOf": [{
                "hasSuperordinate": [{"label": "Harry Potter"}],
                "numbering": "1",
            }],
            "language": [{"id": "http://id.loc.gov/vocabulary/iso639-2/ger"}],
            "exampleOfWork": {"label": "Harry Potter and the philosopher's stone dt."},
            "natureOfContent": [{"label": "Jugendbuch"}],
            "contribution": [
                {
                    "agent": {
                        "label": "Rowling, J. K.",
                        "type": ["Person"],
                        "gndIdentifier": "122340469",
                    },
                    "role": {"id": "http://id.loc.gov/vocabulary/relators/aut"},
                },
                {
                    "agent": {"label": "Fritz, Klaus", "type": ["Person"]},
                    "role": {"id": "http://id.loc.gov/vocabulary/relators/trl"},
                },
            ],
        });
        for (key, change) in changes.as_object().expect("changes") {
            value[key] = change.clone();
        }
        value.to_string()
    }

    #[test]
    fn hbz_books_keep_their_part_title_series_and_people() {
        let parsed = |changes| hbz_record(&hbz_line(changes), Source::HbzDe);
        let record = parsed(serde_json::json!({})).expect("novel");
        assert_eq!(record.title, "Harry Potter und der Stein der Weisen");
        assert_eq!((record.series.as_str(), record.volume), ("Harry Potter", 1));
        assert_eq!(record.original, "Harry Potter and the philosopher's stone");
        assert_eq!((record.name.as_str(), record.year), ("J. K. Rowling", 1998));
        assert_eq!(record.translators, ["Klaus Fritz"]);
        assert_eq!(record.authorities, ["gnd:122340469"]);
        assert_eq!(record.identifier, "hbz:990187345100206441");
        assert_eq!(record.isbns.len(), 1);
        assert!(!record.joins_only && record.classes.teen == 1);

        let unnamed = parsed(serde_json::json!({"title": "Harry Potter, 1"}));
        assert_eq!(unnamed.expect("volume").title, "Harry Potter 1");
        let subtitled = serde_json::json!({"title": "Tabus : ein Handbuch"});
        assert_eq!(parsed(subtitled).expect("handbook").title, "Tabus");
    }

    #[test]
    fn hbz_keeps_books_in_the_language_of_the_source() {
        let parsed = |changes| hbz_record(&hbz_line(changes), Source::HbzDe);
        let french = "http://id.loc.gov/vocabulary/iso639-2/fre";
        assert!(parsed(serde_json::json!({"language": [{"id": french}]})).is_none());
        assert!(parsed(serde_json::json!({"language": null})).is_some());
        let english = serde_json::json!({"language": null, "isbn": ["9780747532699"]});
        assert!(parsed(english).is_none());
        assert!(parsed(serde_json::json!({"type": ["Periodical"]})).is_none());
        let thesis = parsed(serde_json::json!({"type": ["Book", "Thesis"]}));
        assert!(thesis.expect("thesis").joins_only);
    }

    #[test]
    fn crossref_books_get_their_language_from_the_title_or_the_isbn() {
        let parsed = |title: &str, isbn: &str| {
            let line = serde_json::json!({
                "ISBN": [isbn], "title": [title], "DOI": "10.1/1",
                "author": [{"given": "Mara", "family": "Vell"}],
                "publisher": "Oxford University PressNew York",
                "published": {"date-parts": [[2026, 3]]},
            });
            crossref_record(&line.to_string())
        };
        let record = parsed("The Tides of the North", "9789004764187").expect("book");
        assert_eq!(record.language, crate::language_index("en"));
        assert_eq!((record.name.as_str(), record.year), ("Mara Vell", 2026));
        assert_eq!(record.publisher, "Oxford University Press");
        let short = parsed("Foreigners", "9781003598237").expect("book");
        assert_eq!(short.language, crate::language_index("en"));
        assert!(parsed("Transformations", "9783031250019").is_none());
        assert!(parsed("Foreigners", "").is_none());
    }
}
