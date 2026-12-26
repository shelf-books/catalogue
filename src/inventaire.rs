// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::catalog::isbn_key;
use crate::dumps;
use crate::libraries::{Record, Source, clean, first_number, normalized_name};
use serde_json::Value;
use std::collections::HashMap;

const EDITION: &str = "wd:Q3331189";
const WORK: &str = "wd:Q47461344";
const NAMED: [&str; 3] = ["wd:Q5", "wd:Q277759", "wd:Q2085381"];
const WIKIDATA: &str = "wd:";
const LANGUAGES: [(&str, &str); 35] = [
    ("Q1860", "en"),
    ("Q188", "de"),
    ("Q150", "fr"),
    ("Q1321", "es"),
    ("Q9072", "et"),
    ("Q9027", "sv"),
    ("Q809", "pl"),
    ("Q9056", "cs"),
    ("Q9176", "ko"),
    ("Q1412", "fi"),
    ("Q5287", "ja"),
    ("Q9078", "lv"),
    ("Q9083", "lt"),
    ("Q5146", "pt"),
    ("Q7737", "ru"),
    ("Q652", "it"),
    ("Q8097", "te"),
    ("Q1568", "hi"),
    ("Q7850", "zh"),
    ("Q7411", "nl"),
    ("Q9035", "da"),
    ("Q9043", "no"),
    ("Q25167", "no"),
    ("Q9067", "hu"),
    ("Q7913", "ro"),
    ("Q256", "tr"),
    ("Q6654", "hr"),
    ("Q7026", "ca"),
    ("Q36510", "el"),
    ("Q9129", "el"),
    ("Q8798", "uk"),
    ("Q7918", "bg"),
    ("Q9299", "sr"),
    ("Q13955", "ar"),
    ("Q9288", "he"),
];

#[derive(Default)]
struct Work {
    authors: Vec<String>,
    series: String,
    volume: u16,
}

struct Edition {
    id: String,
    work: String,
    language: usize,
    isbns: Vec<u32>,
    title: String,
    publisher: String,
    year: u16,
}

enum Entity {
    Named(String, String),
    Work(String, Work),
    Edition(Edition),
}

fn claim<'a>(claims: &'a Value, property: &str) -> impl Iterator<Item = &'a str> {
    let values = claims[property].as_array().into_iter().flatten();
    values.filter_map(Value::as_str)
}

fn first<'a>(claims: &'a Value, property: &str) -> &'a str {
    claim(claims, property).next().unwrap_or_default()
}

fn language(claims: &Value) -> Option<usize> {
    let item = first(claims, "wdt:P407").strip_prefix(WIKIDATA)?;
    let (_, code) = LANGUAGES.iter().find(|(known, _)| *known == item)?;
    Some(crate::language_index(code))
}

fn entity(line: &[u8]) -> Option<Entity> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let id = format!("inv:{}", value["_id"].as_str()?);
    let claims = &value["claims"];
    let kind = first(claims, "wdt:P31");
    if NAMED.contains(&kind) {
        let labels = value["labels"].as_object()?;
        let label = labels.get("en").or_else(|| labels.values().next())?;
        return Some(Entity::Named(id, clean(label.as_str()?)));
    }
    if kind == WORK {
        let work = Work {
            authors: claim(claims, "wdt:P50").map(String::from).collect(),
            series: first(claims, "wdt:P179").to_string(),
            volume: first_number(first(claims, "wdt:P1545")).unwrap_or(0),
        };
        return Some(Entity::Work(id, work));
    }
    if kind != EDITION {
        return None;
    }
    let isbns = ["wdt:P212", "wdt:P957"].iter().flat_map(|code| claim(claims, code));
    let mut isbns: Vec<u32> = isbns.filter_map(isbn_key).collect();
    isbns.dedup();
    Some(Entity::Edition(Edition {
        id,
        work: first(claims, "wdt:P629").to_string(),
        language: language(claims)?,
        isbns,
        title: clean(first(claims, "wdt:P1476")),
        publisher: first(claims, "wdt:P123").to_string(),
        year: dumps::year_of(first(claims, "wdt:P577")),
    }))
}

fn record(edition: Edition, works: &HashMap<String, Work>, names: &Names) -> Record {
    let source = Source::Inventaire;
    let work = works.get(&edition.work);
    let authors = work.map_or(&[][..], |work| work.authors.as_slice());
    let named = authors.iter().find_map(|author| names.get(author));
    let name = named.map_or_else(String::new, |name| normalized_name(name));
    let wikidata = authors.iter().filter_map(|author| author.strip_prefix(WIKIDATA));
    let wikidata = wikidata.filter(|_| name.is_empty());
    let series = work.and_then(|work| names.get(&work.series)).cloned();
    let raw = edition.id.trim_start_matches("inv:");
    Record {
        source,
        id: source.local_id(raw),
        identifier: format!("inventaire:{raw}"),
        language: edition.language,
        isbns: edition.isbns,
        title: edition.title,
        series: series.clone().unwrap_or_default(),
        volume: series.and(work.map(|work| work.volume)).unwrap_or(0),
        author: source.author_id(&name),
        authorities: wikidata.map(|item| format!("wikidata:{item}")).collect(),
        name,
        publisher: names.get(&edition.publisher).cloned().unwrap_or_default(),
        year: edition.year,
        ..Record::default()
    }
}

type Names = HashMap<String, String>;

pub fn records(location: &str) -> Vec<Record> {
    let mut names = Names::new();
    let mut works = HashMap::new();
    let mut editions = Vec::new();
    let reader = dumps::open_location(location, b"\n");
    dumps::scan_records(reader, b"\n", entity, |found| match found {
        Entity::Named(id, label) => {
            names.insert(id, label);
        }
        Entity::Work(id, work) => {
            works.insert(id, work);
        }
        Entity::Edition(edition) => editions.push(edition),
    });
    let titled = editions.into_iter().filter(|edition| !edition.title.is_empty());
    titled.map(|edition| record(edition, &works, &names)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    fn entity(id: &str, labels: Value, claims: Value) -> String {
        json!({ "_id": id, "type": "entity", "labels": labels, "claims": claims })
            .to_string()
    }

    fn dump() -> String {
        let edition = json!({
            "wdt:P31": [EDITION],
            "wdt:P629": ["inv:w1"],
            "wdt:P212": ["978-3-8339-1131-6"],
            "wdt:P957": ["3-8339-1131-3"],
            "wdt:P407": ["wd:Q188"],
            "wdt:P1476": ["Der  Fall"],
            "wdt:P123": ["inv:p1"],
            "wdt:P577": ["2016-03"],
        });
        let work = json!({
            "wdt:P31": [WORK],
            "wdt:P50": ["wd:Q42", "inv:h1"],
            "wdt:P179": ["inv:s1"],
            "wdt:P1545": ["3"],
        });
        let named = |kind: &str| json!({ "wdt:P31": [kind] });
        let unknown_language = json!({
            "wdt:P31": [EDITION],
            "wdt:P407": ["wd:Q34057"],
            "wdt:P1476": ["Untranslated"],
        });
        let untitled = json!({ "wdt:P31": [EDITION], "wdt:P407": ["wd:Q150"] });
        let lines = [
            entity("e1", json!({}), edition),
            entity("w1", json!({ "de": "Der Fall" }), work),
            entity("h1", json!({ "fr": "Moers, Walter" }), named(NAMED[0])),
            entity("s1", json!({ "de": "Zamonien" }), named(NAMED[1])),
            entity("p1", json!({ "de": "Knaus" }), named(NAMED[2])),
            entity("e2", json!({}), unknown_language),
            entity("e3", json!({}), untitled),
            json!({ "type": "removed:placeholder" }).to_string(),
        ];
        lines.join("\n")
    }

    #[test]
    fn editions_take_author_series_and_publisher_from_linked_entities() {
        let directory =
            std::env::temp_dir().join(format!("inventaire-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("entities.ndjson");
        std::fs::write(&path, dump()).unwrap();
        let records = records(&path.to_string_lossy());
        std::fs::remove_dir_all(directory).unwrap();

        let [record] = records.as_slice() else { panic!("one record") };
        assert_eq!(record.language, crate::language_index("de"));
        assert_eq!(record.isbns, [isbn_key("9783833911316").unwrap()]);
        assert_eq!((record.title.as_str(), record.year), ("Der Fall", 2016));
        assert_eq!(record.name, "Walter Moers");
        assert!(record.authorities.is_empty(), "the item is the other author's");
        assert_eq!((record.series.as_str(), record.volume), ("Zamonien", 3));
        assert_eq!(record.publisher, "Knaus");
        assert_eq!(record.identifier, "inventaire:e1");
        assert_eq!(record.id, Source::Inventaire.local_id("e1"));
    }
}
