// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

pub mod app;
pub mod authors;
pub mod books;
pub mod catalog;
pub mod cyrillic;
pub mod database;
pub mod dumps;
pub mod duplicates;
pub mod edits;
pub mod enrichment;
pub mod export;
pub mod indic;
pub mod inventaire;
pub mod libraries;
pub mod linked;
pub mod marc;
pub mod model;
pub mod parallel;
pub mod people;
pub mod reader;
pub mod release;
pub mod search;
pub mod segment;
pub mod sidecar;
pub mod sources;
pub mod statistics;
pub mod tags;
pub mod text;
pub mod translations;
pub mod unify;
pub mod works;
pub mod write;

pub const LANGUAGES: [&str; 33] = [
    "en", "de", "fr", "es", "et", "sv", "pl", "cs", "ko", "fi", "ja", "lv", "pt", "ru",
    "it", "te", "hi", "zh", "nl", "da", "no", "hu", "ro", "tr", "hr", "ca", "el", "uk",
    "bg", "sr", "ar", "he", "lt",
];
pub const LANGUAGE_COUNT: usize = LANGUAGES.len();
pub type Built = [bool; LANGUAGE_COUNT];

pub fn language_index(code: &str) -> usize {
    LANGUAGES
        .iter()
        .position(|&known| known == code)
        .unwrap_or_else(|| panic!("unknown language {code}"))
}

fn memory(field: &str) -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix(field));
    let kilobytes: u64 = line
        .and_then(|line| line.split_whitespace().next()?.parse().ok())
        .unwrap_or_default();
    format!("{:.1} GB", kilobytes as f64 / 1e6)
}

pub fn timed<T>(label: &str, task: impl FnOnce() -> T) -> T {
    let start = std::time::Instant::now();
    let result = task();
    let seconds = start.elapsed().as_secs_f64();
    let (now, peak) = (memory("VmRSS:"), memory("VmHWM:"));
    eprintln!("{label}: {seconds:.1} s, memory {now}, peak {peak}");
    result
}
